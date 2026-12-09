//! The figures lab: how the measure kerns the ten figures of text, compared
//! with the own kerning of every system font. Fonts whose figures are tabular
//! (all ten on one advance) and fonts whose figures are proportional are
//! scored separately, pair by pair and as a text of numbers
//! (`text_judge::numbers_text`). Each argument is one setting of knobs
//! (`figure_padding=0.3,share_capitals=0.4`), scored in turn. With no
//! argument, the measure is scored as it is. Fonts are split into two halves
//! by a hash of their file name, so that a setting fitted on one half can be
//! scored on the other.

use std::collections::BTreeMap;
use std::path::PathBuf;

use loveletter_compile::import_ttf;
use loveletter_font::{Font, KernModel, kern_pairs_with, kern_value, template};

use crate::text_judge;

/// Text punctuation marks that stand beside figures in numbers.
const MARKS: &str = ".,:;-/'’\"”()–—";

/// The figures of one font, read once: the pairs scored, the font's own kern
/// of each (in thousandths of the em), and the gaps of the text over those
/// pairs.
struct FontFigures {
    name: String,
    half: usize,
    tabular: bool,
    font: Font,
    pairs: Vec<(String, String)>,
    theirs: Vec<f64>,
    /// Per pair: its fraction of the gaps of the text of numbers (0 for a pair
    /// that the text does not contain).
    weight: Vec<f64>,
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn model_of(setting: &str) -> KernModel {
    let mut m = KernModel::default();
    for knob in setting.split(',').filter(|k| !k.is_empty()) {
        let (name, value) = knob.split_once('=').expect("knob=value");
        assert!(m.set_knob(name, value.parse().unwrap()), "no knob {name}");
    }
    m
}

fn read(path: &PathBuf, text: &BTreeMap<(char, char), f64>) -> Option<FontFigures> {
    let bytes = std::fs::read(path).ok()?;
    // The letters that the measure reads its stems and unit from, the figures,
    // and the marks beside them.
    let mut chars: Vec<char> = template::builtin("latin-basic")
        .ok()?
        .glyphs
        .into_iter()
        .flat_map(|g| g.unicodes)
        .filter(|c| c.is_alphabetic())
        .collect();
    chars.extend('0'..='9');
    chars.extend(MARKS.chars());
    chars.sort_unstable();
    chars.dedup();
    let font = import_ttf(&bytes, 0, Some(&chars), None, None).ok()?.font;
    let glyph_of = |c: char| -> Option<String> {
        font.glyphs
            .values()
            .find(|g| g.unicodes.contains(&c) && !g.outline.is_empty())
            .map(|g| g.name.clone())
    };
    let figures: Vec<(char, String)> = ('0'..='9')
        .filter_map(|c| glyph_of(c).map(|n| (c, n)))
        .collect();
    if figures.len() < 10 {
        return None;
    }
    let advances: Vec<f64> = figures
        .iter()
        .map(|(_, n)| font.glyphs[n].advance)
        .collect();
    let tabular = advances.iter().all(|a| (a - advances[0]).abs() <= 0.5);
    let marks: Vec<(char, String)> = MARKS
        .chars()
        .filter_map(|c| glyph_of(c).map(|n| (c, n)))
        .collect();
    let per_mille = 1000.0 / f64::from(font.metrics.upm);
    let mut pairs = Vec::new();
    let mut theirs = Vec::new();
    let mut weight = Vec::new();
    let sides: Vec<&(char, String)> = figures.iter().chain(&marks).collect();
    for (lc, l) in &sides {
        for (rc, r) in &sides {
            let (lf, rf) = (lc.is_ascii_digit(), rc.is_ascii_digit());
            if !lf && !rf {
                continue;
            }
            pairs.push((l.clone(), r.clone()));
            theirs.push(kern_value(&font, l, r) * per_mille);
            weight.push(text.get(&(*lc, *rc)).copied().unwrap_or(0.0));
        }
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    Some(FontFigures {
        half: (fnv(&name) % 2) as usize,
        name,
        tabular,
        font,
        pairs,
        theirs,
        weight,
    })
}

/// What one setting does to one font.
#[derive(Clone, Copy, Default)]
struct Judged {
    /// Whether the font kerns any of the pairs itself.
    kerns: bool,
    within: f64,
    sign: f64,
    false_kerns: f64,
    /// For the text of numbers: the `[unkerned, ours]` error per gap, in thousandths.
    text: [f64; 2],
}

impl Judged {
    fn removed(&self) -> Option<f64> {
        (self.text[0] >= text_judge::JUDGED_FROM_ERROR)
            .then(|| 100.0 * (1.0 - self.text[1] / self.text[0]))
    }
}

fn judge(f: &FontFigures, ours: &[f64]) -> Judged {
    let (mut kerned, mut within, mut big, mut sign, mut alone, mut false_kerns) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut text = [0.0f64; 2];
    for ((theirs, ours), weight) in f.theirs.iter().zip(ours).zip(&f.weight) {
        text[0] += weight * theirs.abs();
        text[1] += weight * (ours - theirs).abs();
        if *theirs != 0.0 {
            kerned += 1;
            if (ours - theirs).abs() <= (0.4 * theirs.abs()).max(25.0) {
                within += 1;
            }
            if theirs.abs() >= 30.0 {
                big += 1;
                if *ours != 0.0 && (*ours < 0.0) == (*theirs < 0.0) {
                    sign += 1;
                }
            }
        } else {
            alone += 1;
            if ours.abs() >= 25.0 {
                false_kerns += 1;
            }
        }
    }
    let pc = |a: usize, b: usize| {
        if b == 0 {
            0.0
        } else {
            100.0 * a as f64 / b as f64
        }
    };
    Judged {
        kerns: kerned > 0,
        within: pc(within, kerned),
        sign: pc(sign, big),
        false_kerns: pc(false_kerns, alone),
        text,
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    text_judge::median(&mut values)
}

pub fn run(args: &[String]) {
    let settings: Vec<String> = if args.is_empty() {
        vec![String::new()]
    } else {
        args.to_vec()
    };
    let text = text_judge::numbers_text();
    let fonts: Vec<FontFigures> = crate::designer::system_fonts()
        .iter()
        .filter_map(|p| read(p, &text))
        .collect();
    println!(
        "{} fonts with the ten figures: {} tabular, {} proportional",
        fonts.len(),
        fonts.iter().filter(|f| f.tabular).count(),
        fonts.iter().filter(|f| !f.tabular).count()
    );
    if let Ok(probe) = std::env::var("FIGURE_PROBE") {
        for f in fonts.iter().filter(|f| f.name.contains(probe.as_str())) {
            let m = model_of(settings.first().map_or("", String::as_str));
            let pairs: Vec<(String, String)> = [("one", "one"), ("one", "two"), ("seven", "four")]
                .iter()
                .map(|(l, r)| ((*l).to_owned(), (*r).to_owned()))
                .collect();
            let why = loveletter_font::explain_pairs_with(&m, &f.font, &pairs, None).unwrap();
            println!(
                "{} tabular {}: {:?}",
                f.name,
                f.tabular,
                f.font
                    .glyphs
                    .keys()
                    .filter(|n| n.len() < 7)
                    .take(40)
                    .collect::<Vec<_>>()
            );
            for (pair, why) in pairs.iter().zip(why) {
                println!("   {pair:?}: {why:?}");
            }
        }
        return;
    }
    for setting in &settings {
        let m = model_of(setting);
        let judged: Vec<(&FontFigures, Judged, Vec<f64>)> = fonts
            .iter()
            .filter_map(|f| {
                let per_mille = 1000.0 / f64::from(f.font.metrics.upm);
                let ours: Vec<f64> = kern_pairs_with(&m, &f.font, &f.pairs, None)
                    .ok()?
                    .iter()
                    .map(|k| k.unwrap_or(0.0) * per_mille)
                    .collect();
                Some((f, judge(f, &ours), ours))
            })
            .collect();
        println!(
            "== {}",
            if setting.is_empty() {
                "as it is"
            } else {
                setting.as_str()
            }
        );
        for tabular in [true, false] {
            for half in [None, Some(0), Some(1)] {
                let rows: Vec<&(&FontFigures, Judged, Vec<f64>)> = judged
                    .iter()
                    .filter(|(f, _, _)| f.tabular == tabular && half.is_none_or(|h| f.half == h))
                    .collect();
                let kerning: Vec<&Judged> = rows
                    .iter()
                    .filter(|(_, j, _)| j.kerns)
                    .map(|(_, j, _)| j)
                    .collect();
                let leaving: Vec<&Judged> = rows
                    .iter()
                    .filter(|(_, j, _)| !j.kerns)
                    .map(|(_, j, _)| j)
                    .collect();
                let removed: Vec<f64> = kerning.iter().filter_map(|j| j.removed()).collect();
                let worse = removed.iter().filter(|r| **r < 0.0).count();
                // In the fonts that leave their figures alone: how much of
                // their text of numbers we kern, per gap.
                let kerned_alone = median(leaving.iter().map(|j| j.text[1]).collect());
                println!(
                    "  {:<12} {:<6} {:>3} fonts, {:>3} kern figures: within {:>5.1}% sign {:>5.1}% false {:>5.1}% | numbers text removed {:>6.1}% ({} judged, {} worse than unkerned) | fonts that leave figures alone: false {:>5.1}%, text kerned {:.2}/1000 per gap",
                    if tabular { "tabular" } else { "proportional" },
                    match half {
                        None => "all",
                        Some(0) => "half A",
                        _ => "half B",
                    },
                    rows.len(),
                    kerning.len(),
                    median(kerning.iter().map(|j| j.within).collect()),
                    median(kerning.iter().map(|j| j.sign).collect()),
                    median(kerning.iter().map(|j| j.false_kerns).collect()),
                    median(removed.clone()),
                    removed.len(),
                    worse,
                    median(leaving.iter().map(|j| j.false_kerns).collect()),
                    kerned_alone,
                );
            }
        }
        if std::env::var("ONE_ONE").is_ok() {
            for (f, _, ours) in judged.iter().filter(|(f, _, _)| f.tabular) {
                let at = f.pairs.iter().position(|(l, r)| l == "one" && r == "one");
                if let Some(at) = at {
                    println!(
                        "    1·1 {:<34} ours {:>6.1} theirs {:>6.1} {}",
                        f.name, ours[at], f.theirs[at], f.half
                    );
                }
            }
        }
        if std::env::var("FIGURE_ROWS").is_ok() {
            for (f, j, ours) in &judged {
                if !j.kerns {
                    continue;
                }
                let mut shown: Vec<String> = Vec::new();
                for (((l, r), theirs), ours) in f.pairs.iter().zip(&f.theirs).zip(ours) {
                    if *theirs != 0.0 || ours.abs() >= 25.0 {
                        shown.push(format!("{l}·{r} {ours:.0}/{theirs:.0}"));
                    }
                }
                shown.truncate(14);
                println!(
                    "    {:<34} {} removed {:>6.1}%  {}",
                    f.name,
                    if f.tabular { "tab " } else { "prop" },
                    j.removed().unwrap_or(f64::NAN),
                    shown.join("  ")
                );
            }
        }
        // The pairs over the fonts that kern figures, summed: what the font
        // gives each pair, against what we give it.
        if std::env::var("FIGURE_PAIRS").is_ok() {
            for tabular in [true, false] {
                let mut by_pair: BTreeMap<(String, String), (usize, f64, f64, usize)> =
                    BTreeMap::new();
                for (f, j, ours) in &judged {
                    if f.tabular != tabular || !j.kerns {
                        continue;
                    }
                    for ((pair, theirs), ours) in f.pairs.iter().zip(&f.theirs).zip(ours) {
                        let e = by_pair.entry(pair.clone()).or_default();
                        e.0 += 1;
                        e.1 += theirs;
                        e.2 += ours;
                        e.3 += usize::from(*theirs != 0.0);
                    }
                }
                let mut rows: Vec<_> = by_pair.into_iter().collect();
                rows.sort_by(|a, b| {
                    (b.1.1.abs() + b.1.2.abs()).total_cmp(&(a.1.1.abs() + a.1.2.abs()))
                });
                println!(
                    "  {} pairs, mean over the fonts that kern figures (ours/theirs, fonts kerning):",
                    if tabular { "tabular" } else { "proportional" }
                );
                for ((l, r), (n, theirs, ours, kerning)) in rows.iter().take(24) {
                    println!(
                        "     {l}·{r} {:.0}/{:.0} ({kerning}/{n})",
                        ours / *n as f64,
                        theirs / *n as f64
                    );
                }
            }
        }
    }
}
