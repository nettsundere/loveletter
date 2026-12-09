//! Trying a kern before setting it, and comparing a pair with other fonts.
//! Three commands live here, and none of them writes to the font:
//!
//! - `render text --kern` draws a text with trial values on top of whatever
//!   the font holds.
//! - `kern try` draws one pair at several values side by side, and reports
//!   what the measure finds at each.
//! - `kern compare` measures the pairs of a text the way the owner compares
//!   them with the fonts on the machine: the white at four percentiles of
//!   the height, divided by the white between the stems. It also reports the
//!   kern that would match the median of the references.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_font::{
    Error, ErrorCode, Font, FontStore, KernModel, PairWhite, Result, kern_meeting, kern_value,
    layout_pair, layout_text, pair_whites_at, pair_whites_at_with,
};
use loveletter_format::UfoStore;
use loveletter_render::{Scene, SceneOptions, layout_sha, text_scene};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

/// One trial kern: a pair and the value to draw it at.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct TrialKern {
    pub left: String,
    pub right: String,
    pub value: f64,
}

/// A side of a pair as typed: a glyph name, or a character that the font draws.
fn side_glyph(font: &Font, side: &str) -> Result<String> {
    if font.glyphs.contains_key(side) {
        return Ok(side.to_owned());
    }
    let mut chars = side.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && let Some(glyph) = font.ordered_glyphs().find(|g| g.unicodes.contains(&c))
    {
        return Ok(glyph.name.clone());
    }
    Err(Error::new(
        ErrorCode::NotFound,
        format!("the font has no glyph `{side}` and draws no such character"),
    )
    .with_detail("side", side)
    .with_hint("Name each side of a pair by its glyph name (`glyph list`) or by one character the font draws."))
}

/// Parse `"T o=-30,A V=-60"` into trial kerns on the font's glyphs. Each
/// entry holds two sides (glyph names or characters) and a value.
pub(crate) fn parse_trial_kerns(font: &Font, spec: &str) -> Result<Vec<TrialKern>> {
    let mut out = Vec::new();
    for entry in spec.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let bad = || {
            Error::new(
                ErrorCode::Validation,
                format!("`{entry}` is not a trial kern"),
            )
            .with_detail("entry", entry)
            .with_hint(
                "Write each trial as two sides and a value, `T o=-30`, several apart by commas: `--kern \"T o=-30,A V=-60\"`.",
            )
        };
        let Some((pair, value)) = entry.rsplit_once('=') else {
            return Err(bad());
        };
        let value: f64 = value.trim().parse().map_err(|_| bad())?;
        let sides: Vec<&str> = pair.split_whitespace().collect();
        let [left, right] = sides.as_slice() else {
            return Err(bad());
        };
        out.push(TrialKern {
            left: side_glyph(font, left)?,
            right: side_glyph(font, right)?,
            value,
        });
    }
    Ok(out)
}

/// The font with the trial kerns added as entries for the pairs themselves,
/// which text layout reads before any class. A layout then shows them, and
/// nothing is written.
pub(crate) fn with_trial_kerns(font: &Font, kerns: &[TrialKern]) -> Font {
    let mut tried = font.clone();
    for k in kerns {
        tried
            .kerning
            .entry(k.left.clone())
            .or_default()
            .insert(k.right.clone(), k.value);
    }
    tried
}

/// One candidate value of `kern try`: what the measure finds at it, and
/// where the pair sits in the picture.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernCandidate {
    pub value: f64,
    /// The white of the pair at the value (see `pair_white` in `schema`).
    pub white: PairWhite,
    /// The name of the layout that draws the pair at this value, in the form
    /// that the apps' preview uses for what it draws.
    pub layout_sha: String,
    /// The left edge of the pair's advance in the picture, in pixels from
    /// the left.
    pub x_px: f64,
    /// Whether the value is the one that text currently shows for the pair.
    pub in_font: bool,
}

/// What `kern try` replies.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernTry {
    pub left: String,
    pub right: String,
    /// The pair as text, where both glyphs have a character.
    pub text: String,
    /// The picture: every candidate side by side, each captioned with its
    /// value in the font's own figures where the font has them.
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub px_per_em: f64,
    /// The kern that text currently shows for the pair, and the kern that the
    /// measure gives it.
    pub effective: f64,
    pub measure_gives: Option<f64>,
    pub candidates: Vec<KernCandidate>,
    /// The next step: how to keep a value.
    pub next: String,
}

/// How far apart the candidates are, in ems, and the scale that the caption
/// under each is drawn at.
const TRY_GAP: f64 = 0.5;
const CAPTION_SCALE: f64 = 0.3;

pub(crate) fn kern_try(
    session: &loveletter_font::Session<UfoStore>,
    left: &str,
    right: &str,
    values: &[f64],
    size: f64,
    out: Option<&Path>,
) -> Result<Value> {
    let font = session.font();
    if !(size.is_finite() && size > 0.0) {
        return Err(
            Error::new(ErrorCode::Validation, "--size must be a number above 0")
                .with_hint("Pass, for example, `--size 96`."),
        );
    }
    let left = side_glyph(font, left)?;
    let right = side_glyph(font, right)?;
    let effective = kern_value(font, &left, &right);
    let values: Vec<f64> = if values.is_empty() {
        (-2..=2)
            .map(|step| effective + 10.0 * f64::from(step))
            .collect()
    } else {
        values.to_vec()
    };
    if let Some(bad) = values.iter().find(|v| !v.is_finite()) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("{bad} is not a kern value"),
        ));
    }
    let Some(whites) = pair_whites_at(font, &left, &right, &values)? else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{left}`·`{right}` is a pair the measure never kerns, or one of them has no outline"),
        )
        .with_hint(format!(
            "Run `kern explain {left} {right}` for the rule that leaves the pair alone."
        )));
    };
    let measure_gives = loveletter_font::explain_pair(font, &left, &right)?
        .measure
        .kern;
    let upm = f64::from(font.metrics.upm.max(1));
    let scale = size / upm;
    // Draw every candidate side by side, a gap apart, with its value under it
    // in the font's own figures where the font has them.
    let mut scene = Scene {
        em: upm,
        ..Scene::default()
    };
    let mut candidates = Vec::new();
    let mut x = 0.0;
    let margin = (size / 4.0).round().max(1.0);
    let m = &font.metrics;
    let mut lowest = m.descender;
    for (value, white) in values.iter().zip(whites) {
        let layout = layout_pair(font, &left, &right, *value);
        let drawn = text_scene(font, &layout, &SceneOptions::SHAPE)?;
        let shift = kurbo::Affine::translate((x, 0.0));
        scene
            .commands
            .extend(drawn.commands.iter().map(|c| c.transformed(shift)));
        let caption = layout_text(font, &trimmed(*value));
        if caption.missing.is_empty() {
            let drawn = text_scene(font, &caption, &SceneOptions::SHAPE)?;
            let y = m.descender - 0.15 * upm;
            let under = kurbo::Affine::translate((x, y)) * kurbo::Affine::scale(CAPTION_SCALE);
            scene
                .commands
                .extend(drawn.commands.iter().map(|c| c.transformed(under)));
            lowest = lowest.min(y + CAPTION_SCALE * m.descender);
        }
        candidates.push(KernCandidate {
            value: *value,
            white,
            layout_sha: layout_sha(font, &layout),
            x_px: ((x * scale) + margin).round(),
            in_font: *value == effective,
        });
        x += layout.width + TRY_GAP * upm;
    }
    let width = (x - TRY_GAP * upm).max(1.0);
    scene.frame = kurbo::Rect::new(0.0, lowest, width, m.ascender);
    let path = match out {
        Some(out) => out.to_path_buf(),
        None => {
            let dir = session
                .store()
                .root()
                .join(loveletter_font::session::HISTORY_DIR)
                .join("kern-try");
            std::fs::create_dir_all(&dir).map_err(|e| {
                Error::new(ErrorCode::Io, format!("cannot make {}: {e}", dir.display()))
            })?;
            dir.join(format!("{left}-{right}.png"))
        }
    };
    let written = crate::render_text::write_scaled_png(&scene, &path, scale, margin as u32, false)?;
    let text = layout_pair(font, &left, &right, 0.0).text;
    let reply = KernTry {
        left: left.clone(),
        right: right.clone(),
        text,
        path: path.display().to_string(),
        width: written["width"].as_u64().unwrap_or(0) as u32,
        height: written["height"].as_u64().unwrap_or(0) as u32,
        px_per_em: (size * 100.0).round() / 100.0,
        effective,
        measure_gives,
        candidates,
        next: format!(
            "look at the picture, then keep a value with `kern set {left} {right} <value>` (`--dry-run` first shows what else the voice would move)"
        ),
    };
    serde_json::to_value(&reply)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot write the reply: {e}")))
}

/// A kern value as a caption shows it: without decimals where it is a whole
/// number.
fn trimmed(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The white of one pair at four percentiles of the height, divided by the
/// white between the stems: `[p10, p25, p50, p75]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
pub struct WhiteOverStems {
    /// The kern that the pair was measured at.
    pub kern: f64,
    pub p10: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
}

impl WhiteOverStems {
    fn of(white: &PairWhite) -> Option<WhiteOverStems> {
        let unit = white.stems_percentiles[2];
        if unit <= 0.0 {
            return None;
        }
        let over = |p: f64| (p / unit * 100.0).round() / 100.0;
        Some(WhiteOverStems {
            kern: white.kern,
            p10: over(white.percentiles[0]),
            p25: over(white.percentiles[1]),
            p50: over(white.percentiles[2]),
            p75: over(white.percentiles[3]),
        })
    }

    fn numbers(&self) -> [f64; 4] {
        [self.p10, self.p25, self.p50, self.p75]
    }
}

/// One pair of `kern compare`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ComparedPair {
    pub left: String,
    pub right: String,
    pub text: String,
    /// This font's pair, at the kern that text currently shows for it.
    pub ours: WhiteOverStems,
    /// The median of the references at each percentile. Each reference is
    /// measured at its own kern, against its own stems. Also how many
    /// references hold the pair.
    pub references: Option<WhiteOverStems>,
    pub voting: usize,
    /// The kern that brings this font's median (p50) to the median of the
    /// references. It is held back where the near point would close past its
    /// floor (`held_by_floor`). A held kern above 0 means that the near point
    /// of the pair crowds even without a kern (an arm over the next letter:
    /// its shape, not its kern, is the problem). `None` without a reference,
    /// or where the pair cannot be measured.
    pub meets_median: Option<f64>,
    pub held_by_floor: bool,
    /// What the measure gives the pair.
    pub measure_gives: Option<f64>,
}

/// A reference that voted, as `kern compare` names it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ComparedReference {
    pub file: String,
    pub family: String,
    pub style: String,
    pub weight: f64,
}

/// What `kern compare` replies.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernCompare {
    pub pairs: Vec<ComparedPair>,
    /// The references that vote, chosen the way `kern reference` chooses
    /// them: text faces that have shown that they space the script well,
    /// weighted by likeness, with the owner's marks deciding. At most `max`
    /// of them, the most alike first.
    pub references: Vec<ComparedReference>,
    /// How many font files the command looked at. It looks at a file but
    /// does not read it in when the file cannot draw the scripts of the pairs,
    /// is a colour or CJK face, or has a name that rules it out. Once `max`
    /// references of full likeness vote, the command looks at no more files.
    pub looked_at: usize,
    /// How many files were read in (their letters, for the pairs), whether
    /// they voted or not.
    pub read: usize,
    /// The largest number of references that vote (`--max`).
    pub max: usize,
    /// What the numbers mean: the white between the two letters, row by row
    /// over the height, at four percentiles. Each is divided by the median
    /// white between two of the font's own stems (Н·Н for capitals, n·n for
    /// lowercase). 1.0 means the letters are as far apart as the stems.
    pub unit: String,
    pub next: String,
}

pub(crate) fn kern_compare(
    session: &loveletter_font::Session<UfoStore>,
    pairs_text: &str,
    with: Option<Vec<PathBuf>>,
    system: bool,
    max: usize,
) -> Result<Value> {
    let font = session.font();
    if max == 0 {
        return Err(
            Error::new(ErrorCode::Validation, "--max must be 1 or more").with_hint(format!(
                "Leave it out for {}, or pass, for example, `--max 8`.",
                loveletter_compile::kern_reference::PAIR_REFERENCES
            )),
        );
    }
    let mut dirs = with.unwrap_or_default();
    if system {
        dirs.extend(loveletter_compile::kern_reference::system_font_dirs());
    }
    if dirs.is_empty() {
        return Err(Error::new(
            ErrorCode::Usage,
            "say which fonts to compare with",
        )
        .with_hint(
            "Pass `--with <font files or folders>`, or `--system` for the fonts installed on the machine (what `kern reference` reads).",
        ));
    }
    // The pairs of the text, each once, in the order typed.
    let layout = layout_text(font, pairs_text);
    let mut pairs: Vec<(String, String)> = Vec::new();
    for w in layout.glyphs.windows(2) {
        if let (Some(l), Some(r)) = (&w[0].glyph, &w[1].glyph)
            && !pairs.iter().any(|(a, b)| a == l && b == r)
        {
            pairs.push((l.clone(), r.clone()));
        }
    }
    if pairs.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the text holds no pair of glyphs the font draws",
        )
        .with_detail("text", pairs_text)
        .with_hint(
            "Pass `--pairs` a text of two letters or more the font has, like `\"ГР РП РА\"`.",
        ));
    }
    // The characters that the references are read for: the characters of
    // the pairs. The stems that the white is divided by are read alongside
    // them.
    let chars: Vec<char> = pairs
        .iter()
        .flat_map(|(l, r)| [l, r])
        .filter_map(|name| font.glyphs.get(name)?.unicodes.first().copied())
        .collect();
    let set = loveletter_font::timing::timed("kern compare: choose the references", || {
        loveletter_compile::kern_reference::pair_references(
            font,
            &dirs,
            &font.reference_marks,
            &chars,
            max,
        )
    });
    let plain = KernModel::default();
    // For each pair: the four ratios of each voting reference, with its
    // weight.
    let mut readings: BTreeMap<usize, Vec<([f64; 4], f64)>> = BTreeMap::new();
    let mut references = Vec::new();
    for loveletter_compile::kern_reference::PairReference {
        reference,
        font: read,
    } in &set.voting
    {
        references.push(ComparedReference {
            file: reference.file.clone(),
            family: reference.family.clone(),
            style: reference.style.clone(),
            weight: reference.weight,
        });
        let glyph_of = |name: &str| -> Option<String> {
            let c = font.glyphs.get(name)?.unicodes.first().copied()?;
            read.ordered_glyphs()
                .find(|g| g.unicodes.contains(&c))
                .map(|g| g.name.clone())
        };
        for (i, (l, r)) in pairs.iter().enumerate() {
            let (Some(tl), Some(tr)) = (glyph_of(l), glyph_of(r)) else {
                continue;
            };
            let kern = kern_value(read, &tl, &tr);
            let Some(white) = pair_whites_at_with(&plain, read, &tl, &tr, &[kern])?
                .and_then(|w| w.into_iter().next())
            else {
                continue;
            };
            if let Some(over) = WhiteOverStems::of(&white) {
                readings
                    .entry(i)
                    .or_default()
                    .push((over.numbers(), reference.weight));
            }
        }
    }
    let mut compared = Vec::new();
    for (i, (l, r)) in pairs.iter().enumerate() {
        let effective = kern_value(font, l, r);
        let Some(ours) = pair_whites_at(font, l, r, &[effective])?
            .and_then(|w| w.into_iter().next())
            .as_ref()
            .and_then(WhiteOverStems::of)
        else {
            continue;
        };
        let read = readings.get(&i).map(Vec::as_slice).unwrap_or(&[]);
        let median = (!read.is_empty()).then(|| {
            let at = |slot: usize| {
                let values: Vec<(f64, f64)> = read.iter().map(|(n, w)| (n[slot], *w)).collect();
                loveletter_compile::kern_reference::weighted_median(&values)
            };
            WhiteOverStems {
                kern: effective,
                p10: at(0),
                p25: at(1),
                p50: at(2),
                p75: at(3),
            }
        });
        let (meets_median, held_by_floor) = match &median {
            Some(m) => match kern_meeting(font, l, r, m.p50)? {
                Some((kern, held)) => (Some(kern), held),
                None => (None, false),
            },
            None => (None, false),
        };
        compared.push(ComparedPair {
            left: l.clone(),
            right: r.clone(),
            text: layout_pair(font, l, r, 0.0).text,
            ours,
            references: median,
            voting: read.len(),
            meets_median,
            held_by_floor,
            measure_gives: loveletter_font::explain_pair(font, l, r)?.measure.kern,
        });
    }
    let none_vote = references.is_empty();
    let reply = KernCompare {
        pairs: compared,
        references,
        looked_at: set.looked_at,
        read: set.read,
        max,
        unit: "the white between the two letters over the height, at its 10th, 25th, 50th and 75th percentile, over the white between two of the font's own stems (Н·Н for capitals, n·n for lowercase) at its median: 1.0 stands as the stems stand".to_owned(),
        next: "a pair whose p50 stands above the references' is looser than they set it; `meets_median` is the kern that brings it to theirs, or as near as the near point's floor allows (`held_by_floor`). Try it with `kern try <left> <right> --values <kern>`, then keep it with `kern set`.".to_owned(),
    };
    let mut v = serde_json::to_value(&reply)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot write the reply: {e}")))?;
    if none_vote {
        v["note"] = json!(
            "no reference votes: run `kern reference show --fonts <the same paths>` to see why each was left out; `kern reference mark <font> good` lets one vote."
        );
    }
    Ok(v)
}
