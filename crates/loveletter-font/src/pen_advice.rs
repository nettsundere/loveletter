//! Pen advice: what the font's own loops and joins show about its pen, and
//! the pens that would draw them better, each tried on a copy and measured.
//!
//! The pen made the difference for Lords Connected. A broad nib clogged the
//! loops of `b`, `h`, `l` and drew the joins edge-on, as hairlines; a
//! pointed pen fixed both. Three measurements find such problems in the font
//! itself:
//!
//! - **Loops that close up.** Each lowercase letter is drawn with the font's
//!   pen, and with round pens from a hairline up, which show the loops that
//!   its skeleton draws. A loop looks like a blot at text size when its
//!   white keeps less than [`OPEN_AT_LEAST`] of itself, or when it is
//!   nowhere wider than [`LOOP_WHITE_AT_LEAST`] of the em.
//! - **Joins drawn edge-on.** Where a joined letter enters or leaves, the
//!   ink across the stroke is measured a little way in from the end, at a
//!   right angle to its direction. A join thinner than [`JOIN_AT_LEAST`] of
//!   the pen comes from a broad nib that moves along its own thick axis. It
//!   is a hairline that the eye loses between letters.
//! - **Hairlines against stems.** The thinnest horizontal against the
//!   thickest vertical of each letter (`glyph measure`'s contrast). A letter
//!   under [`CONTRAST_AT_LEAST`] loses its hairlines at text size.
//!
//! Each candidate changes one thing (the nib's shape, width, contrast or
//! angle), or two things that go together. The angle is chosen so that no
//! join runs along the nib. Each candidate is drawn on a copy and measured
//! again, side by side. The candidates that leave fewer problems are
//! ranked: fewest problems first, then the smallest change.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use kurbo::{BezPath, Line, ParamCurve, ParamCurveArclen, PathSeg, Point, Vec2};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::{ENTRY, EXIT};
use crate::expand::{ExpandOptions, expand_in};
use crate::measure::measure_glyph;
use crate::model::{Font, Glyph, Pen, PenShape, Style};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// Cells of the lattice that a drawing is read on (see [`holes`]).
type Cells = HashSet<(i32, i32)>;

/// A loop is open while its white keeps at least this fraction of the white
/// that the skeleton draws with a hairline.
pub const OPEN_AT_LEAST: f64 = 0.15;
/// A loop looks open while the white left inside it is, somewhere, at least
/// this fraction of the em across: at 16 pixels to the em, half a pixel.
pub const LOOP_WHITE_AT_LEAST: f64 = 0.032;
/// A join is drawn full while the ink across it is at least this fraction
/// of the pen's width. A pointed pen's hairline (0.35 unless set) passes.
pub const JOIN_AT_LEAST: f64 = 0.3;
/// A letter keeps its hairlines while its thinnest horizontal is at least
/// this fraction of its thickest vertical.
pub const CONTRAST_AT_LEAST: f64 = 0.15;
/// How many ranked candidates the advice lists.
const CANDIDATES_KEPT: usize = 5;

/// Which style holds the pen that the advice is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PenHolder {
    /// The font style (`font set-style`).
    Font,
    /// A script's own style (`font set-script-style <script>`).
    Script { script: String },
}

/// A loop that the pen closes up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ClosedLoop {
    pub glyph: String,
    /// The fraction of the loop's white that the pen leaves, 0 to 1.
    pub open: f64,
    /// The greatest width of the white left inside the loop, in font units.
    pub white: f64,
}

/// A join that the pen draws edge-on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HairlineJoin {
    pub glyph: String,
    /// `entry` (where the letter is entered) or `exit` (where it leaves).
    pub side: String,
    /// The ink across the join, in font units.
    pub thickness: f64,
    /// That ink as a fraction of the pen's width.
    pub share: f64,
    /// The direction of the join, in degrees from level (0 to 180).
    pub travel_deg: f64,
}

/// What the font's loops, joins and hairlines measure under one pen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PenReading {
    /// Lowercase letters read.
    pub letters: usize,
    /// Loops that their skeletons draw.
    pub loops: usize,
    pub closed_loops: Vec<ClosedLoop>,
    /// Joins read (a letter's entry or exit, for each form).
    pub joins: usize,
    pub hairline_joins: Vec<HairlineJoin>,
    /// The median thickest vertical of the letters, in font units.
    pub stem: Option<f64>,
    /// The median thinnest horizontal.
    pub hairline: Option<f64>,
    /// The median of each letter's hairline over its stem.
    pub contrast: Option<f64>,
    /// Letters whose hairline is under [`CONTRAST_AT_LEAST`] of their stem.
    pub faint_hairlines: Vec<String>,
}

impl PenReading {
    /// Closed loops, hairline joins and faint letters, counted together.
    pub fn problems(&self) -> usize {
        self.closed_loops.len() + self.hairline_joins.len() + self.faint_hairlines.len()
    }
}

/// One kind of problem that the measurement found, in words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PenProblem {
    /// `closed_loops`, `hairline_joins` or `faint_hairlines`.
    pub code: String,
    pub count: usize,
    /// The glyphs that have the problem, each once.
    pub glyphs: Vec<String>,
    pub message: String,
}

/// A pen tried on a copy of the font, and what it measures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PenCandidate {
    /// What changes, in words: "a pointed nib", "the nib turned to 135°".
    pub change: String,
    pub pen: Pen,
    pub closed_loops: usize,
    pub hairline_joins: usize,
    pub faint_hairlines: usize,
    /// All three together, against `problems` now.
    pub problems: usize,
    pub stem: Option<f64>,
    pub contrast: Option<f64>,
    /// The command that sets the pen.
    pub command: String,
    /// The change as one undo step: what the apps' Apply records. It is an
    /// op in the form that `op` in the schema describes (`set_style` or
    /// `set_script_style`).
    #[schemars(with = "serde_json::Value")]
    pub op: Op,
}

/// The advice: the pen, what it measures, and the pens that measure better.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PenAdvice {
    pub pen: Pen,
    pub holder: PenHolder,
    pub reading: PenReading,
    /// Problems the pen has now, all kinds together.
    pub problems: usize,
    pub found: Vec<PenProblem>,
    /// Better pens, best first; empty when no pen measures better.
    pub candidates: Vec<PenCandidate>,
    /// Letters drawn with a pen of their own, which the advice does not
    /// cover.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_pens: Vec<String>,
    /// What to do next, in a sentence.
    pub next: String,
}

/// Read the font's pen and propose better ones. Changes nothing.
pub fn advise(font: &Font) -> Result<PenAdvice> {
    advise_until(font, &|| false)
}

/// [`advise`] for a measurement that can be cancelled (a sheet closed while
/// it runs). `called_off` is checked before each letter is read and before
/// each pen is tried. Once it returns true, the measurement stops with an
/// error and frees the processor for whatever comes next.
pub fn advise_until(font: &Font, called_off: &(dyn Fn() -> bool + Sync)) -> Result<PenAdvice> {
    advise_kept(font, called_off, None)
}

/// [`advise_until`], with the readings that the last advice on this font
/// kept beside its history, in the `.loveletter` folder under `root` (see
/// `Readings`). A glyph that is drawn as it was then, under the same pen,
/// is read from there instead of drawn again. So after one edit, the advice
/// draws the edited glyphs and their forms, not the whole font nine times.
/// The advice is the one that drawing everything gives.
pub fn advise_kept(
    font: &Font,
    called_off: &(dyn Fn() -> bool + Sync),
    root: Option<&std::path::Path>,
) -> Result<PenAdvice> {
    let stop = || -> Result<()> {
        if called_off() {
            return Err(Error::new(
                ErrorCode::Conflict,
                "the reading of the pen was called off",
            ));
        }
        Ok(())
    };
    let own_pens: Vec<String> = font
        .ordered_glyphs()
        .filter(|g| is_letter(g) && g.pen.is_some())
        .map(|g| g.name.clone())
        .collect();
    let holder = holder_of(font);
    let pen = held_pen(font, &holder).clone();
    let letters: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| is_letter(g) && g.pen.is_none() && holds(font, g, &holder))
        .collect();
    if letters.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has no lowercase letters drawn with its pen to read",
        )
        .with_hint(
            "Draw or accept some letters first (`glyph derive --all` accepts a template's), then ask again.",
        ));
    }
    let joiners: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| joins_as_lowercase(font, g) && g.pen.is_none() && holds(font, g, &holder))
        .collect();
    let opts = quick();
    // The lattice that white and ink are read on: fine enough that the
    // hairline pen's ring around a loop never slips between two cells.
    let step = (pen.width / 12.0).clamp(2.0, 8.0);
    // The loops that the skeletons draw: each letter drawn with round pens
    // from a hairline up to half the pen. A hairline can leave a loop open
    // at a stroke's free end (a cursive `o` closes where its stroke comes
    // round), and a wider pen closes it. Each loop is kept as the widest
    // white that it shows.
    let least_loop = (pen.width * 0.5).powi(2);
    let mut references: Vec<Font> = [0.1, 0.25, 0.4, 0.55]
        .iter()
        .map(|k| {
            let round = Pen {
                shape: PenShape::Round,
                width: (pen.width * k).max(step * 2.2),
                contrast: 0.0,
                angle_deg: 0.0,
                join: pen.join,
                speed: 0.0,
                hairline: None,
                shade: None,
            };
            with_pen(font, &holder, &round)
        })
        .collect();
    let kept = crate::timing::timed("pen advice: read the kept readings", || {
        Readings::open(root)
    });
    // What each glyph that is read is drawn from: its own drawing and the
    // glyphs that it places. With the font's settings under a pen, this is
    // everything that its reading under that pen depends on.
    let drawings = crate::timing::timed("pen advice: stamp the glyphs", || {
        letters
            .iter()
            .chain(&joiners)
            .collect::<Vec<_>>()
            .par_iter()
            .map(|g| (g.name.clone(), drawing_stamp(font, g)))
            .collect::<BTreeMap<String, String>>()
    });
    let mut looked_for = format!("{step} {least_loop}");
    for reference in &mut references {
        looked_for.push(' ');
        looked_for.push_str(&settings_stamp(reference));
    }
    // The loops that each letter's skeleton draws, worked out when a reading
    // of the letter is not kept.
    let skeleton_loops: Vec<std::sync::OnceLock<Result<Vec<Cells>>>> =
        letters.iter().map(|_| std::sync::OnceLock::new()).collect();
    let loops_of = |i: usize| -> Result<&Vec<Cells>> {
        skeleton_loops[i]
            .get_or_init(|| {
                let g = letters[i];
                let mut loops: Vec<HashSet<(i32, i32)>> = Vec::new();
                for reference in &references {
                    for hole in holes(&drawn(reference, g, &opts)?, step) {
                        let big = hole.len() as f64 * step * step >= least_loop;
                        if big && !loops.iter().any(|l| !l.is_disjoint(&hole)) {
                            loops.push(hole);
                        }
                    }
                }
                Ok(loops)
            })
            .as_ref()
            .map_err(Clone::clone)
    };
    let read = |pen: &Pen| -> Result<PenReading> {
        let mut drawn_font = with_pen(font, &holder, pen);
        let settings = settings_stamp(&mut drawn_font);
        read_with(&Reader {
            font: &drawn_font,
            settings: &settings,
            looked_for: &looked_for,
            letters: &letters,
            joiners: &joiners,
            drawings: &drawings,
            loops_of: &loops_of,
            kept: &kept,
            stop: &stop,
            step,
            opts: &opts,
        })
    };
    let reading = read(&pen)?;
    let problems = reading.problems();
    let found = problems_of(&reading, &pen);
    let mut candidates: Vec<PenCandidate> = if problems == 0 {
        Vec::new()
    } else {
        let travels: Vec<f64> = reading_travels(font, &joiners);
        candidate_pens(&pen, &travels)
            .into_par_iter()
            .map(|(change, candidate)| {
                stop()?;
                let r = read(&candidate)?;
                Ok(PenCandidate {
                    change,
                    closed_loops: r.closed_loops.len(),
                    hairline_joins: r.hairline_joins.len(),
                    faint_hairlines: r.faint_hairlines.len(),
                    problems: r.problems(),
                    stem: r.stem,
                    contrast: r.contrast,
                    command: command_for(&holder, &candidate)?,
                    op: op_for(font, &holder, &candidate),
                    pen: candidate,
                })
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|c| c.problems < problems)
            .collect()
    };
    candidates.sort_by(|a, b| {
        a.problems
            .cmp(&b.problems)
            .then(change_size(&pen, &a.pen).total_cmp(&change_size(&pen, &b.pen)))
    });
    candidates.truncate(CANDIDATES_KEPT);
    crate::timing::timed("pen advice: keep the readings", || kept.keep());
    let next = match candidates.first() {
        _ if problems == 0 => {
            "The pen draws the loops open and the joins full: nothing to change.".to_owned()
        }
        Some(best) => format!(
            "Run `loveletter {}` ({}: {} problems instead of {problems}); undo takes it back.",
            best.command, best.change, best.problems
        ),
        None => "No pen tried reads better; open the loops or turn the joins in the skeletons instead (`glyph set-skeleton`).".to_owned(),
    };
    Ok(PenAdvice {
        pen,
        holder,
        reading,
        problems,
        found,
        candidates,
        own_pens,
        next,
    })
}

/// Expansion settings coarse enough to read white and ink by the unit, and
/// fine enough to keep every loop.
fn quick() -> ExpandOptions {
    ExpandOptions {
        flatten_tolerance: 0.5,
        refit_accuracy: 2.0,
        stroke_tolerance: 0.5,
        merge_strokes: true,
    }
}

/// A lowercase letter drawn from strokes of its own: the glyphs that loops
/// are read on.
fn is_letter(glyph: &Glyph) -> bool {
    !glyph.baked
        && !glyph.strokes.is_empty()
        && glyph.components.is_empty()
        && !glyph.name.contains('.')
        && glyph
            .unicodes
            .iter()
            .any(|c| c.is_lowercase() && c.is_alphabetic())
}

/// A glyph drawn from strokes that enters or leaves a joined run, built on
/// a lowercase letter (the letter itself, or a joined form of it).
fn joins_as_lowercase(font: &Font, glyph: &Glyph) -> bool {
    if glyph.baked || glyph.strokes.is_empty() || !glyph.components.is_empty() {
        return false;
    }
    if !glyph
        .anchors
        .iter()
        .any(|a| a.name == ENTRY || a.name == EXIT)
    {
        return false;
    }
    let base = glyph.name.split('.').next().unwrap_or(&glyph.name);
    font.glyphs.get(base).is_some_and(|b| {
        b.unicodes
            .iter()
            .any(|c| c.is_lowercase() && c.is_alphabetic())
    })
}

/// The style that most of the lowercase letters follow: the font's, or
/// their script's own.
fn holder_of(font: &Font) -> PenHolder {
    let mut counts: BTreeMap<Option<&str>, usize> = BTreeMap::new();
    for g in font.ordered_glyphs().filter(|g| is_letter(g)) {
        *counts.entry(script_held(font, g)).or_default() += 1;
    }
    match counts.into_iter().max_by_key(|(_, n)| *n) {
        Some((Some(script), _)) => PenHolder::Script {
            script: script.to_owned(),
        },
        _ => PenHolder::Font,
    }
}

/// The script whose own style the glyph uses, if any.
fn script_held<'a>(font: &'a Font, glyph: &Glyph) -> Option<&'a str> {
    font.script_of_glyph(glyph)
        .filter(|s| font.script_styles.contains_key(*s))
}

fn holds(font: &Font, glyph: &Glyph, holder: &PenHolder) -> bool {
    match holder {
        PenHolder::Font => script_held(font, glyph).is_none(),
        PenHolder::Script { script } => script_held(font, glyph) == Some(script.as_str()),
    }
}

fn held_style<'a>(font: &'a Font, holder: &PenHolder) -> &'a Style {
    match holder {
        PenHolder::Font => &font.style,
        PenHolder::Script { script } => font.script_styles.get(script).unwrap_or(&font.style),
    }
}

fn held_pen<'a>(font: &'a Font, holder: &PenHolder) -> &'a Pen {
    &held_style(font, holder).pen
}

/// A copy of the font whose holder draws with `pen`; nothing is drawn yet.
fn with_pen(font: &Font, holder: &PenHolder, pen: &Pen) -> Font {
    let mut copy = font.clone();
    match holder {
        PenHolder::Font => copy.style.pen = pen.clone(),
        PenHolder::Script { script } => {
            let mut style = held_style(font, holder).clone();
            style.pen = pen.clone();
            copy.script_styles.insert(script.clone(), style);
        }
    }
    copy
}

/// The glyph's outline as `font` draws it now, made upright again (an
/// italic slants every drawing after the pen has drawn it). This is the
/// space that its skeleton and its pen's angle are in.
fn drawn(font: &Font, glyph: &Glyph, opts: &ExpandOptions) -> Result<BezPath> {
    let mut path = BezPath::new();
    for contour in expand_in(font, glyph, opts)? {
        path.extend(contour.path.to_bezpath()?);
    }
    Ok(font.metrics.slant().inverse() * path)
}

/// What one reading under a pen reads from: the font as that pen draws it,
/// its settings' stamp, and the glyphs that it reads with their stamps.
struct Reader<'a, 'l> {
    font: &'a Font,
    /// The stamp of the font's settings under this pen (see
    /// [`settings_stamp`]).
    settings: &'a str,
    /// The stamp of what the loops are looked for with: the lattice and the
    /// reference pens.
    looked_for: &'a str,
    letters: &'a [&'a Glyph],
    joiners: &'a [&'a Glyph],
    /// Each glyph's drawing stamp, by name (see [`drawing_stamp`]).
    drawings: &'a BTreeMap<String, String>,
    loops_of: &'a (dyn Fn(usize) -> Result<&'l Vec<Cells>> + Sync),
    kept: &'a Readings,
    stop: &'a (dyn Fn() -> Result<()> + Sync),
    step: f64,
    opts: &'a ExpandOptions,
}

/// What one lowercase letter measures under a pen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LetterReading {
    closed: Vec<ClosedLoop>,
    loops: usize,
    stem: Option<f64>,
    hairline: Option<f64>,
    contrast: Option<f64>,
}

/// One join end of a glyph, as measured under a pen: the ink across it
/// (none where the measure finds no ink there), and its direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct EndReading {
    side: String,
    thickness: Option<f64>,
    travel_deg: f64,
}

/// Everything measured under the pen that `r.font` draws with.
fn read_with(r: &Reader<'_, '_>) -> Result<PenReading> {
    let drawn_font = r.font;
    let (step, opts) = (r.step, r.opts);
    let stamp = |g: &Glyph| r.drawings.get(&g.name).map_or("", String::as_str);
    let per_letter: Vec<LetterReading> = r
        .letters
        .par_iter()
        .enumerate()
        .map(|(i, g)| {
            let key = format!("{} {} {}", r.looked_for, r.settings, stamp(g));
            if let Some(kept) = r.kept.letter(&key) {
                return Ok(kept);
            }
            (r.stop)()?;
            let loops = (r.loops_of)(i)?;
            let path = drawn(drawn_font, g, opts)?;
            // How much of each loop's white the pen leaves white, read cell
            // by cell. Then a hairline ring that slips between cells does
            // not make the loop count as gone.
            let ink = ink_cells(&path, step);
            let em = f64::from(drawn_font.metrics.upm);
            let closed = loops
                .iter()
                .filter_map(|l| {
                    let open =
                        l.iter().filter(|c| !ink.contains(c)).count() as f64 / l.len() as f64;
                    let white = widest_white(l, &ink) * step;
                    (open < OPEN_AT_LEAST || white < LOOP_WHITE_AT_LEAST * em).then(|| ClosedLoop {
                        glyph: g.name.clone(),
                        open: (open * 100.0).round() / 100.0,
                        white: tidy(white),
                    })
                })
                .collect();
            let mut redrawn = (*g).clone();
            redrawn.outline = expand_in(drawn_font, g, opts)?;
            let m = measure_glyph(drawn_font, &redrawn)?;
            let reading = LetterReading {
                closed,
                loops: loops.len(),
                stem: m.vertical_stems.iter().copied().reduce(f64::max),
                hairline: m.horizontal_stems.iter().copied().reduce(f64::min),
                contrast: m.contrast,
            };
            r.kept.keep_letter(key, &reading);
            Ok(reading)
        })
        .collect::<Result<_>>()?;
    let joins: Vec<Vec<HairlineJoin>> = r
        .joiners
        .par_iter()
        .map(|g| {
            let key = format!("{} {}", r.settings, stamp(g));
            let ends = match r.kept.ends(&key) {
                Some(ends) => ends,
                None => {
                    let path = drawn(drawn_font, g, opts)?;
                    let width = drawn_font.pen_of(g).width;
                    let ends: Vec<EndReading> = join_ends(drawn_font, g)?
                        .into_iter()
                        .map(|end| EndReading {
                            side: end.side.to_owned(),
                            thickness: across(&path, &end, width),
                            travel_deg: end.travel_deg,
                        })
                        .collect();
                    r.kept.keep_ends(key, &ends);
                    ends
                }
            };
            let width = drawn_font.pen_of(g).width;
            Ok(ends
                .into_iter()
                .filter_map(|end| {
                    let thickness = end.thickness?;
                    let share = thickness / width;
                    Some(HairlineJoin {
                        glyph: g.name.clone(),
                        side: end.side,
                        thickness: tidy(thickness),
                        share: (share * 100.0).round() / 100.0,
                        travel_deg: tidy(end.travel_deg),
                    })
                })
                .collect())
        })
        .collect::<Result<_>>()?;
    let joins: Vec<HairlineJoin> = joins.into_iter().flatten().collect();
    let joins_read = joins.len();
    let faint_hairlines = r
        .letters
        .iter()
        .zip(&per_letter)
        .filter(|(_, l)| l.contrast.is_some_and(|c| c < CONTRAST_AT_LEAST))
        .map(|(g, _)| g.name.clone())
        .collect();
    Ok(PenReading {
        letters: r.letters.len(),
        loops: per_letter.iter().map(|l| l.loops).sum(),
        closed_loops: per_letter.iter().flat_map(|l| l.closed.clone()).collect(),
        joins: joins_read,
        hairline_joins: joins
            .into_iter()
            .filter(|j| j.share < JOIN_AT_LEAST)
            .collect(),
        stem: median(per_letter.iter().filter_map(|l| l.stem)).map(tidy),
        hairline: median(per_letter.iter().filter_map(|l| l.hairline)).map(tidy),
        contrast: median(per_letter.iter().filter_map(|l| l.contrast))
            .map(|c| (c * 100.0).round() / 100.0),
        faint_hairlines,
    })
}

/// A stamp of the font's settings: everything in it but its glyphs. Under a
/// pen, these and a glyph's drawing are all that the glyph's reading depends
/// on. The glyphs are set aside while the stamp is made, and put back.
fn settings_stamp(font: &mut Font) -> String {
    let glyphs = std::mem::take(&mut font.glyphs);
    let stamp = font.content_stamp();
    font.glyphs = glyphs;
    stamp
}

/// A stamp of what a glyph is drawn from: the glyph as it stands, and every
/// glyph that it places, at any depth, as each stands.
fn drawing_stamp(font: &Font, glyph: &Glyph) -> String {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut todo: Vec<&Glyph> = vec![glyph];
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(g) = todo.pop() {
        if !seen.insert(g.name.as_str()) {
            continue;
        }
        match serde_json::to_vec(g) {
            Ok(json) => bytes.extend(json),
            Err(_) => return String::new(),
        }
        for c in &g.components {
            match font.glyphs.get(&c.base) {
                Some(base) => todo.push(base),
                None => bytes.extend(c.base.as_bytes()),
            }
        }
    }
    crate::kept::stamp(&bytes)
}

/// The readings that the pen advice keeps beside a font's history, in
/// `.loveletter/pen-readings.json`: each letter's loops and lines and each
/// glyph's join ends, under each pen that the last advice read. Each is kept
/// under the stamp of what it was read from (the font's settings with that
/// pen, and the glyph's drawing), and the file names the build that read
/// them. A reading is used only under the same stamp, by the same build. So
/// a reading taken from the file is the reading that drawing gives.
///
/// The file holds what the last advice read, and nothing older.
struct Readings {
    file: Option<std::path::PathBuf>,
    build: String,
    kept: KeptReadings,
    read: std::sync::Mutex<KeptReadings>,
}

#[derive(Default, Serialize, Deserialize)]
struct KeptReadings {
    build: String,
    letters: std::collections::HashMap<String, LetterReading>,
    ends: std::collections::HashMap<String, Vec<EndReading>>,
}

const READINGS_FILE: &str = "pen-readings.json";

impl Readings {
    /// The readings kept for the font at `root`. None are kept when there is
    /// no root, or when the program file cannot be read.
    fn open(root: Option<&std::path::Path>) -> Readings {
        let build = crate::kept::this_build();
        let file = root
            .zip(build.as_ref())
            .map(|(root, _)| root.join(crate::session::HISTORY_DIR).join(READINGS_FILE));
        let build = build.unwrap_or_default();
        let kept = file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|bytes| serde_json::from_slice::<KeptReadings>(&bytes).ok())
            .filter(|k| k.build == build)
            .unwrap_or_default();
        Readings {
            file,
            build,
            kept,
            read: Default::default(),
        }
    }

    fn letter(&self, key: &str) -> Option<LetterReading> {
        let reading = self.kept.letters.get(key)?.clone();
        self.keep_letter(key.to_owned(), &reading);
        Some(reading)
    }

    fn ends(&self, key: &str) -> Option<Vec<EndReading>> {
        let ends = self.kept.ends.get(key)?.clone();
        self.keep_ends(key.to_owned(), &ends);
        Some(ends)
    }

    fn keep_letter(&self, key: String, reading: &LetterReading) {
        if self.file.is_some()
            && let Ok(mut read) = self.read.lock()
        {
            read.letters.insert(key, reading.clone());
        }
    }

    fn keep_ends(&self, key: String, ends: &[EndReading]) {
        if self.file.is_some()
            && let Ok(mut read) = self.read.lock()
        {
            read.ends.insert(key, ends.to_vec());
        }
    }

    /// Write what this advice read, in place of what the last one kept.
    fn keep(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let Ok(mut read) = self.read.lock() else {
            return;
        };
        read.build = self.build.clone();
        if let Ok(bytes) = serde_json::to_vec(&*read) {
            crate::kept::write_whole(file, &bytes);
        }
    }
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<f64> = values.filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The ink along the level line at `y`, by the even-odd rule: a merged
/// outline has no overlaps, and its counters may wind either way.
fn runs_across(path: &BezPath, y: f64) -> Vec<(f64, f64)> {
    use kurbo::Shape;
    let b = path.bounding_box();
    let line = Line::new((b.x0 - 10.0, y), (b.x1 + 10.0, y));
    let mut xs: Vec<f64> = path
        .segments()
        .flat_map(|seg| {
            seg.intersect_line(line)
                .into_iter()
                .map(move |hit| line.eval(hit.line_t).x)
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.as_chunks::<2>()
        .0
        .iter()
        .map(|[a, b]| (*a, *b))
        .collect()
}

/// The greatest width, in cells, of the white that `ink` leaves in
/// `region`. It is twice the greatest distance of any white cell from ink or
/// from the region's edge, measured in eight directions.
fn widest_white(region: &HashSet<(i32, i32)>, ink: &HashSet<(i32, i32)>) -> f64 {
    let white: HashSet<(i32, i32)> = region
        .iter()
        .filter(|c| !ink.contains(c))
        .copied()
        .collect();
    let around =
        |(i, j): (i32, i32)| (-1..=1).flat_map(move |di| (-1..=1).map(move |dj| (i + di, j + dj)));
    let mut depth: std::collections::HashMap<(i32, i32), u32> = std::collections::HashMap::new();
    let mut queue = std::collections::VecDeque::new();
    for c in &white {
        if around(*c).any(|n| !white.contains(&n)) {
            depth.insert(*c, 1);
            queue.push_back(*c);
        }
    }
    while let Some(c) = queue.pop_front() {
        let d = depth[&c];
        for n in around(c) {
            if white.contains(&n) && !depth.contains_key(&n) {
                depth.insert(n, d + 1);
                queue.push_back(n);
            }
        }
    }
    depth.values().max().map_or(0.0, |d| f64::from(2 * d - 1))
}

/// The cells of the lattice (see [`holes`]) that the drawing inks.
fn ink_cells(path: &BezPath, step: f64) -> HashSet<(i32, i32)> {
    use kurbo::Shape;
    let mut out = HashSet::new();
    if path.elements().is_empty() {
        return out;
    }
    let b = path.bounding_box();
    for j in (b.y0 / step).floor() as i32..=(b.y1 / step).ceil() as i32 {
        let y = (f64::from(j) + 0.5) * step;
        for (a, z) in runs_across(path, y) {
            let (i0, i1) = (
                (a / step - 0.5).ceil() as i32,
                (z / step - 0.5).floor() as i32,
            );
            for i in i0..=i1 {
                out.insert((i, j));
            }
        }
    }
    out
}

/// The white regions of a drawing that do not reach outside it: its
/// counters and loops. Each is a set of cells of a lattice `step` units
/// square (cell `(i, j)` spans `i·step..(i+1)·step` across and the same
/// up), so that two drawings of one glyph are read on the same cells.
fn holes(path: &BezPath, step: f64) -> Vec<HashSet<(i32, i32)>> {
    use kurbo::Shape;
    if path.elements().is_empty() {
        return Vec::new();
    }
    let b = path.bounding_box();
    let (i0, i1) = (
        (b.x0 / step).floor() as i32 - 1,
        (b.x1 / step).ceil() as i32 + 1,
    );
    let (j0, j1) = (
        (b.y0 / step).floor() as i32 - 1,
        (b.y1 / step).ceil() as i32 + 1,
    );
    let (w, h) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
    let mut ink = vec![false; w * h];
    for row in 0..h {
        let y = (f64::from(j0) + row as f64 + 0.5) * step;
        let runs = runs_across(path, y);
        for col in 0..w {
            let x = (f64::from(i0) + col as f64 + 0.5) * step;
            ink[row * w + col] = runs.iter().any(|(a, b)| *a <= x && x <= *b);
        }
    }
    // The white that reaches the frame is outside; the rest is enclosed.
    let mut seen = vec![false; w * h];
    let flood = |start: usize, seen: &mut Vec<bool>| -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(at) = stack.pop() {
            out.push(at);
            let (r, c) = (at / w, at % w);
            let mut next = Vec::with_capacity(4);
            if r > 0 {
                next.push(at - w);
            }
            if r + 1 < h {
                next.push(at + w);
            }
            if c > 0 {
                next.push(at - 1);
            }
            if c + 1 < w {
                next.push(at + 1);
            }
            for n in next {
                if !ink[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
        out
    };
    for at in 0..w * h {
        let (r, c) = (at / w, at % w);
        let edge = r == 0 || c == 0 || r + 1 == h || c + 1 == w;
        if edge && !ink[at] && !seen[at] {
            flood(at, &mut seen);
        }
    }
    let mut out = Vec::new();
    for at in 0..w * h {
        if !ink[at] && !seen[at] {
            let cells = flood(at, &mut seen)
                .into_iter()
                .map(|i| (i0 + (i % w) as i32, j0 + (i / w) as i32))
                .collect();
            out.push(cells);
        }
    }
    out
}

/// One end of a stroke where a joined letter is entered or left.
struct JoinEnd {
    side: &'static str,
    /// The end segment of the skeleton, turned to run from the end inward.
    seg: PathSeg,
    travel_deg: f64,
}

/// The stroke ends where a joined glyph is entered and left. For each of
/// its `entry` and `exit` anchors, this is the stroke end nearest to where
/// that join crosses the glyph's edge.
fn join_ends(font: &Font, glyph: &Glyph) -> Result<Vec<JoinEnd>> {
    let upright = font.metrics.slant().inverse();
    let mut ends: Vec<(Point, PathSeg)> = Vec::new();
    for stroke in &glyph.strokes {
        let path = stroke.skeleton.to_bezpath()?;
        let segs: Vec<PathSeg> = path.segments().collect();
        if let (Some(first), Some(last)) = (segs.first(), segs.last()) {
            ends.push((first.start(), *first));
            ends.push((last.end(), last.reverse()));
        }
    }
    let mut out = Vec::new();
    for anchor in &glyph.anchors {
        let side = match anchor.name.as_str() {
            ENTRY => "entry",
            EXIT => "exit",
            _ => continue,
        };
        let at = upright * Point::new(anchor.x, anchor.y);
        let Some((_, seg)) = ends
            .iter()
            .min_by(|a, b| a.0.distance(at).total_cmp(&b.0.distance(at)))
        else {
            continue;
        };
        let way = tangent(seg, 0.0);
        if way.hypot() < 1e-9 {
            continue;
        }
        let deg = way.y.atan2(way.x).to_degrees().rem_euclid(180.0);
        out.push(JoinEnd {
            side,
            seg: *seg,
            travel_deg: deg,
        });
    }
    Ok(out)
}

/// The direction of a segment at `t`, read off two points on either side.
fn tangent(seg: &PathSeg, t: f64) -> Vec2 {
    let (a, b) = ((t - 1e-3).max(0.0), (t + 1e-3).min(1.0));
    seg.eval(b) - seg.eval(a)
}

/// The ink across a join, at a right angle to its direction, measured a
/// little in from its end (where the cap is). It is measured at three
/// places, and the thinnest is kept: a measurement that runs into a
/// neighbouring stroke comes out thick, never thin.
fn across(path: &BezPath, end: &JoinEnd, pen: f64) -> Option<f64> {
    use kurbo::{ParamCurveNearest, Shape};
    let length = end.seg.arclen(0.5);
    let mut places: Vec<f64> = [0.25, 0.5, 0.75]
        .iter()
        .map(|k| k * pen)
        .filter(|s| *s <= length * 0.8)
        .collect();
    if places.is_empty() {
        places.push(length * 0.5);
    }
    // The ink across the stroke, at a right angle to its direction: from the
    // nearest edge on one side to the nearest on the other. Where the stroke
    // runs against other ink (a hairline leaving along the foot of a bowl),
    // that cut measures both together. Then the nearest edge is more
    // reliable: twice its distance is the stroke's own width. A cut no more
    // than a few times that width belongs to the stroke (a pointed pen
    // swells to one side).
    places
        .into_iter()
        .filter_map(|s| {
            let t = end.seg.inv_arclen(s, 0.5);
            let p = end.seg.eval(t);
            let way = tangent(&end.seg, t);
            if !path.contains(p) || way.hypot() < 1e-9 {
                return None;
            }
            let normal = Vec2::new(-way.y, way.x) / way.hypot();
            let reach = pen * 2.0;
            let line = Line::new(p - normal * reach, p + normal * reach);
            let (mut below, mut above) = (pen, pen);
            for seg in path.segments() {
                for hit in seg.intersect_line(line) {
                    let d = (hit.line_t - 0.5) * 2.0 * reach;
                    if d < 0.0 {
                        below = below.min(-d);
                    } else {
                        above = above.min(d);
                    }
                }
            }
            let cut = below + above;
            let nearest = 2.0
                * path
                    .segments()
                    .map(|seg| seg.nearest(p, 0.01).distance_sq)
                    .fold(f64::INFINITY, f64::min)
                    .sqrt();
            Some(if cut <= nearest * 2.5 { cut } else { nearest })
        })
        .reduce(f64::min)
}

/// The directions of the font's joins, in degrees (0 to 180), as its own
/// letters draw them.
fn reading_travels(font: &Font, joiners: &[&Glyph]) -> Vec<f64> {
    joiners
        .iter()
        .filter_map(|g| join_ends(font, g).ok())
        .flatten()
        .map(|e| e.travel_deg)
        .collect()
}

/// The problems that a measurement found, in words.
fn problems_of(reading: &PenReading, pen: &Pen) -> Vec<PenProblem> {
    let mut out = Vec::new();
    let names = |it: &mut dyn Iterator<Item = &String>| {
        let mut seen = Vec::<String>::new();
        for n in it {
            if !seen.contains(n) {
                seen.push(n.clone());
            }
        }
        seen
    };
    if !reading.closed_loops.is_empty() {
        let glyphs = names(&mut reading.closed_loops.iter().map(|c| &c.glyph));
        out.push(PenProblem {
            code: "closed_loops".into(),
            count: reading.closed_loops.len(),
            message: format!(
                "{} of the {} loops close up at this pen ({}): less than {}% of the white the skeleton draws is left, and the letter reads as a blot",
                reading.closed_loops.len(),
                reading.loops,
                glyphs.join(" "),
                (OPEN_AT_LEAST * 100.0).round()
            ),
            glyphs,
        });
    }
    if !reading.hairline_joins.is_empty() {
        let glyphs = names(&mut reading.hairline_joins.iter().map(|j| &j.glyph));
        let thinnest = reading
            .hairline_joins
            .iter()
            .map(|j| j.thickness)
            .fold(f64::INFINITY, f64::min);
        let way = median(reading.hairline_joins.iter().map(|j| j.travel_deg)).unwrap_or(0.0);
        let broad = matches!(pen.shape, PenShape::Ellipse | PenShape::Rect) && pen.contrast > 0.0;
        let why = if broad {
            format!(
                "the nib's thick axis lies at {}° and the joins travel at about {}°, so the nib runs edge-on along them",
                tidy(pen.angle_deg.rem_euclid(180.0)),
                tidy(way)
            )
        } else {
            "the pen draws them at its thinnest".to_owned()
        };
        out.push(PenProblem {
            code: "hairline_joins".into(),
            count: reading.hairline_joins.len(),
            message: format!(
                "{} of the {} joins are drawn as hairlines, down to {} units against a pen of {}: {why}",
                reading.hairline_joins.len(),
                reading.joins,
                tidy(thinnest),
                tidy(pen.width)
            ),
            glyphs,
        });
    }
    if !reading.faint_hairlines.is_empty() {
        out.push(PenProblem {
            code: "faint_hairlines".into(),
            count: reading.faint_hairlines.len(),
            message: format!(
                "{} letters draw their hairlines under {}% of their stems ({}): they vanish at text size",
                reading.faint_hairlines.len(),
                (CONTRAST_AT_LEAST * 100.0).round(),
                reading.faint_hairlines.join(" ")
            ),
            glyphs: reading.faint_hairlines.clone(),
        });
    }
    out
}

/// The ink that a broad nib leaves when it moves at `travel` degrees, as a
/// fraction of its width: what turning the nib does to a join.
fn broad_share(pen: &Pen, angle_deg: f64, travel_deg: f64) -> f64 {
    let d = (travel_deg - angle_deg).to_radians();
    let thin = 1.0 - pen.contrast;
    match pen.shape {
        PenShape::Ellipse => ((d.sin()).powi(2) + (thin * d.cos()).powi(2)).sqrt(),
        PenShape::Rect => (d.sin().abs() + thin * d.cos().abs()).min(1.0),
        PenShape::Round | PenShape::Pointed => 1.0,
    }
}

/// The nib angle (in steps of five degrees) whose thinnest join is fullest
/// over the directions of the joins. On a tie, the angle nearer to `pen`'s
/// own wins.
fn best_angle(pen: &Pen, travels: &[f64]) -> Option<f64> {
    if travels.is_empty() {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    for step in 0..36 {
        let angle = f64::from(step) * 5.0;
        let worst = travels
            .iter()
            .map(|t| broad_share(pen, angle, *t))
            .fold(f64::INFINITY, f64::min);
        let off = angle_off(angle, pen.angle_deg);
        let better = match best {
            None => true,
            Some((a, w)) => {
                worst > w + 1e-9 || ((worst - w).abs() <= 1e-9 && off < angle_off(a, pen.angle_deg))
            }
        };
        if better {
            best = Some((angle, worst));
        }
    }
    best.map(|(a, _)| a)
}

/// How far apart two nib angles are. A nib turned 180° is the same nib.
fn angle_off(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

/// The pens worth trying from `pen`, each with what changes in words.
fn candidate_pens(pen: &Pen, travels: &[f64]) -> Vec<(String, Pen)> {
    let mut out: Vec<(String, Pen)> = Vec::new();
    let width = |k: f64| (pen.width * k * 10.0).round() / 10.0;
    let pointed = |w: f64| Pen {
        shape: PenShape::Pointed,
        width: w,
        contrast: 0.0,
        angle_deg: 0.0,
        join: pen.join,
        speed: pen.speed,
        hairline: None,
        shade: None,
    };
    let broad = matches!(pen.shape, PenShape::Ellipse | PenShape::Rect) && pen.contrast > 0.0;
    if pen.shape != PenShape::Pointed {
        out.push(("a pointed nib".into(), pointed(pen.width)));
        out.push((
            "a pointed nib, a fifth narrower".into(),
            pointed(width(0.8)),
        ));
    } else {
        let hairline = pen.hairline.unwrap_or(crate::model::DEFAULT_HAIRLINE);
        if hairline < 0.6 {
            let mut more = pen.clone();
            more.hairline = Some(((hairline + 0.15) * 100.0).round() / 100.0);
            out.push(("a heavier hairline".into(), more));
        }
    }
    if broad {
        if let Some(angle) = best_angle(pen, travels)
            && angle_off(angle, pen.angle_deg) >= 5.0
        {
            let mut turned = pen.clone();
            turned.angle_deg = angle;
            out.push((format!("the nib turned to {angle}°"), turned.clone()));
            turned.width = width(0.85);
            out.push((
                format!("the nib turned to {angle}° and a little narrower"),
                turned,
            ));
        }
        if pen.contrast > 0.2 {
            let mut softer = pen.clone();
            softer.contrast = ((pen.contrast * 0.5) * 100.0).round() / 100.0;
            out.push(("half the contrast".into(), softer));
        }
    }
    for (words, k) in [("a narrower pen", 0.85), ("a much narrower pen", 0.7)] {
        let mut narrower = pen.clone();
        narrower.width = width(k);
        out.push((words.into(), narrower));
    }
    if pen.shape != PenShape::Round {
        out.push((
            "a round pen, a little narrower".into(),
            Pen {
                shape: PenShape::Round,
                width: width(0.85),
                contrast: 0.0,
                angle_deg: 0.0,
                join: pen.join,
                speed: pen.speed,
                hairline: None,
                shade: None,
            },
        ));
    }
    out.retain(|(_, p)| p != pen && p.validate().is_ok());
    out
}

/// How much a candidate changes the pen. A change of shape counts as one.
/// The width counts by its relative change, the contrast by its difference,
/// and the angle by its fraction of 90°.
fn change_size(from: &Pen, to: &Pen) -> f64 {
    let shape = if from.shape == to.shape { 0.0 } else { 1.0 };
    shape
        + (to.width - from.width).abs() / from.width.max(1.0)
        + (to.contrast - from.contrast).abs()
        + angle_off(to.angle_deg, from.angle_deg) / 90.0
}

/// The command that sets `pen` in the style that holds it.
fn command_for(holder: &PenHolder, pen: &Pen) -> Result<String> {
    let json =
        serde_json::to_string(pen).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    Ok(match holder {
        PenHolder::Font => format!("font set-style --pen '{json}'"),
        PenHolder::Script { script } => format!("font set-script-style {script} --pen '{json}'"),
    })
}

/// The change that sets `pen` in the style that holds it, keeping that
/// style's rules.
pub fn op_for(font: &Font, holder: &PenHolder, pen: &Pen) -> Op {
    let style = Style {
        pen: pen.clone(),
        rules: held_style(font, holder).rules.clone(),
    };
    match holder {
        PenHolder::Font => Op::SetStyle { style },
        PenHolder::Script { script } => Op::SetScriptStyle {
            script: script.clone(),
            style: Some(style),
        },
    }
}

// Why not the CLI or the UI: the nib-angle arithmetic that the candidate pens start from has
// no reply of its own; the CLI test measures what the chosen pens draw.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_broad_nib_is_thinnest_travelling_along_its_own_axis() {
        let pen = Pen {
            shape: PenShape::Ellipse,
            width: 100.0,
            contrast: 0.8,
            angle_deg: 50.0,
            ..Pen::default()
        };
        assert!((broad_share(&pen, 50.0, 50.0) - 0.2).abs() < 1e-9);
        assert!((broad_share(&pen, 50.0, 140.0) - 1.0).abs() < 1e-9);
        let best = best_angle(&pen, &[50.0, 0.0]).unwrap();
        assert!(angle_off(best, 50.0) >= 45.0 && angle_off(best, 0.0) >= 45.0);
    }
}
