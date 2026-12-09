//! The figures of text kerned against shipping fonts. Each macOS font with the
//! ten figures is imported with its figures, the marks that stand beside them,
//! and the letters that the measure reads its stems from. The measure's kerns
//! of every pair of a figure with a figure or a mark, in the measure's own
//! voice, are compared with the font's own kerns.
//!
//! Fonts whose figures share one width (tabular) and fonts whose figures have
//! widths of their own (proportional) are scored separately, because the
//! measure kerns them differently. It kerns tabular figures only where two
//! padded ones meet (two 1s), and it kerns proportional figures as it kerns
//! capitals.
//!
//! Per font, the test records:
//!
//! - of the pairs that the font kerns, the fraction kerned within tolerance
//!   and with the right sign;
//! - of the pairs that it leaves alone, the fraction that the measure kerns
//!   (false kerns);
//! - a text of numbers (`text_judge::numbers_text`), scored as the text of
//!   the letters is, against the font left unkerned.
//!
//! The numbers go in `tests/data/figure_fidelity.json`. Refresh them on a Mac
//! with:
//!
//! ```sh
//! cargo test --release -p loveletter-compile --test figure_fidelity -- --ignored write_the_figure_fidelity
//! ```

// Why not the CLI or the UI: no command reports how far the measure's kerns of the figures
// stay from a font's own kerns. The numbers come from dozens of macOS system fonts at once.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_compile::import_ttf;
use loveletter_font::{KernModel, kern_pairs_with, kern_value, template};
use serde::{Deserialize, Serialize};

#[allow(dead_code)]
mod text_judge;

const FIXTURE_PATH: &str = "tests/data/figure_fidelity.json";

/// Text punctuation marks that stand beside figures in numbers.
const MARKS: &str = ".,:;-/'’\"”()–—";

/// The figures of one font against the measure.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FigureFidelity {
    font: String,
    /// The ten figures share one width.
    tabular: bool,
    /// Whether the font itself kerns a pair of a figure with a figure or a mark.
    kerns: bool,
    /// Of the pairs that the font kerns: the fraction within max(40 % of its
    /// kern, 25 thousandths of the em).
    within: f64,
    /// Of the pairs that the font kerns by 30 thousandths or more: the fraction
    /// with the right sign.
    sign: f64,
    /// Of the pairs that the font leaves alone: the fraction kerned by 25 or more.
    false_kerns: f64,
    /// The text of numbers, `[unkerned, ours]`: the mean distance per gap from
    /// the font's own kerning, in thousandths of the em.
    text: [f64; 2],
    /// `1·1`, `[ours, theirs]`, in thousandths of the em.
    one_one: [f64; 2],
}

impl FigureFidelity {
    /// The fraction of the error of the unkerned text of numbers that the
    /// measure removes, in percent. Returns `None` where the font's own
    /// kerning leaves the text too close to unkerned to score.
    fn removed(&self) -> Option<f64> {
        (self.text[0] >= text_judge::JUDGED_FROM_ERROR)
            .then(|| 100.0 * (1.0 - self.text[1] / self.text[0]))
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Fixture {
    fonts: Vec<FigureFidelity>,
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The figures of one font, scored. Returns `None` where the font cannot be
/// read or lacks one of the ten figures.
fn figure_fidelity(path: &Path, text: &BTreeMap<(char, char), f64>) -> Option<FigureFidelity> {
    let bytes = std::fs::read(path).ok()?;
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
    let first = font.glyphs[&figures[0].1].advance;
    let tabular = figures
        .iter()
        .all(|(_, n)| (font.glyphs[n].advance - first).abs() <= 0.5);
    let marks: Vec<(char, String)> = MARKS
        .chars()
        .filter_map(|c| glyph_of(c).map(|n| (c, n)))
        .collect();
    let per_mille = 1000.0 / f64::from(font.metrics.upm);
    let sides: Vec<&(char, String)> = figures.iter().chain(&marks).collect();
    let mut pairs = Vec::new();
    let mut gaps = Vec::new();
    for (lc, l) in &sides {
        for (rc, r) in &sides {
            if lc.is_ascii_digit() || rc.is_ascii_digit() {
                pairs.push((l.clone(), r.clone()));
                gaps.push((*lc, *rc));
            }
        }
    }
    let theirs: Vec<f64> = pairs
        .iter()
        .map(|(l, r)| kern_value(&font, l, r) * per_mille)
        .collect();
    let ours: Vec<f64> = kern_pairs_with(&KernModel::default(), &font, &pairs, None)
        .ok()?
        .iter()
        .map(|k| k.unwrap_or(0.0) * per_mille)
        .collect();
    let (mut kerned, mut within, mut big, mut sign, mut alone, mut false_kerns) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut error = [0.0f64; 2];
    let mut one_one = [0.0; 2];
    for ((gap, theirs), ours) in gaps.iter().zip(&theirs).zip(&ours) {
        let weight = text.get(gap).copied().unwrap_or(0.0);
        error[0] += weight * theirs.abs();
        error[1] += weight * (ours - theirs).abs();
        if *gap == ('1', '1') {
            one_one = [*ours, *theirs];
        }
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
            round(100.0 * a as f64 / b as f64)
        }
    };
    Some(FigureFidelity {
        font: path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned(),
        tabular,
        kerns: kerned > 0,
        within: pc(within, kerned),
        sign: pc(sign, big),
        false_kerns: pc(false_kerns, alone),
        text: error.map(|e| (e * 1000.0).round() / 1000.0),
        one_one: one_one.map(round),
    })
}

fn system_fonts() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
    ] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten() {
            out.push(e.path());
        }
    }
    out.sort();
    out
}

fn median(values: &mut [f64]) -> f64 {
    text_judge::median(values)
}

/// What the fixture contains, as the tests and the refresh print it.
fn summary(fonts: &[FigureFidelity]) -> String {
    let mut out = String::new();
    for tabular in [true, false] {
        let rows: Vec<&FigureFidelity> = fonts.iter().filter(|f| f.tabular == tabular).collect();
        let kerning: Vec<&&FigureFidelity> = rows.iter().filter(|f| f.kerns).collect();
        let mut removed: Vec<f64> = kerning.iter().filter_map(|f| f.removed()).collect();
        let worse = removed.iter().filter(|r| **r < 0.0).count();
        let judged = removed.len();
        out += &format!(
            "{} {} fonts, {} kern figures: within {:.1}% sign {:.1}% false {:.1}% | numbers text removed {:.1}% ({judged} judged, {worse} worse than unkerned)\n",
            if tabular { "tabular" } else { "proportional" },
            rows.len(),
            kerning.len(),
            median(&mut kerning.iter().map(|f| f.within).collect::<Vec<_>>()),
            median(&mut kerning.iter().map(|f| f.sign).collect::<Vec<_>>()),
            median(&mut kerning.iter().map(|f| f.false_kerns).collect::<Vec<_>>()),
            median(&mut removed),
        );
    }
    out
}

fn fixture() -> Fixture {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_PATH);
    serde_json::from_str(&std::fs::read_to_string(path).expect("the figure fixture")).unwrap()
}

#[test]
#[ignore = "reads every macOS system font and rewrites the fixture; run in release with --ignored to refresh"]
fn write_the_figure_fidelity() {
    let text = text_judge::numbers_text();
    let fonts: Vec<FigureFidelity> = system_fonts()
        .iter()
        .filter_map(|p| figure_fidelity(p, &text))
        .collect();
    assert!(
        !fonts.is_empty(),
        "no system font with the ten figures read"
    );
    eprint!("{}", summary(&fonts));
    if std::env::var("DRY").is_ok() {
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_PATH);
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&Fixture { fonts }).unwrap() + "\n",
    )
    .unwrap();
}

/// The figures of the shipping fonts that kern their figures, as the fixture
/// holds them.
///
/// Proportional figures are kerned as capitals are. The text of numbers of the
/// median font comes nearer to its own kerning than the unkerned text does
/// (9.6 % of the unkerned error removed on 2026-10-02, over 30 fonts). Still,
/// the text of many fonts comes out worse: 13 of the 30. These fonts kern
/// their figures by small amounts that the measure leaves alone, and they
/// leave alone pairs that it kerns. Every fraction and smallest kern that was
/// tried leaves 6 to 14 of them worse.
///
/// Tabular figures are kerned only where two padded ones meet. Of the 18
/// fonts that kern `1·1`, 9 get a kern within tolerance of their own. The rest
/// mostly get none, where the flag of a bold italic leaves the 1 too little
/// padding to read. The text of numbers of few fonts comes out worse than
/// unkerned (2 of 24 on 2026-10-02).
#[test]
fn figures_are_kerned_as_the_shipping_fonts_that_kern_them() {
    let fonts = fixture().fonts;
    eprint!("{}", summary(&fonts));
    let proportional: Vec<f64> = fonts
        .iter()
        .filter(|f| !f.tabular && f.kerns)
        .filter_map(FigureFidelity::removed)
        .collect();
    assert!(
        proportional.len() >= 20,
        "{} proportional fonts",
        proportional.len()
    );
    let worse = proportional.iter().filter(|r| **r < 0.0).count();
    assert!(median(&mut proportional.clone()) >= 6.0, "{proportional:?}");
    assert!(
        worse * 2 <= proportional.len(),
        "{worse} of {} worse",
        proportional.len()
    );

    let tabular: Vec<&FigureFidelity> = fonts.iter().filter(|f| f.tabular).collect();
    let kern_ones: Vec<&&FigureFidelity> = tabular.iter().filter(|f| f.one_one[1] != 0.0).collect();
    assert!(
        kern_ones.len() >= 12,
        "{} tabular fonts kern 1·1",
        kern_ones.len()
    );
    let near = kern_ones
        .iter()
        .filter(|f| (f.one_one[0] - f.one_one[1]).abs() <= (0.4 * f.one_one[1].abs()).max(25.0))
        .count();
    assert!(
        near * 5 >= kern_ones.len() * 2,
        "1·1 near the font's own in {near} of {}",
        kern_ones.len()
    );
    let judged: Vec<f64> = tabular.iter().filter_map(|f| f.removed()).collect();
    let worse = judged.iter().filter(|r| **r < 0.0).count();
    assert!(
        worse * 4 <= judged.len(),
        "{worse} of {} tabular fonts worse",
        judged.len()
    );
}

/// Helvetica, where it is on disk: its tabular 1s close up as Apple's own
/// table closes them (−151 at 2048 units to the em).
#[test]
fn helvetica_closes_its_ones_as_apple_does() {
    let path = Path::new("/System/Library/Fonts/Helvetica.ttc");
    if !path.exists() {
        eprintln!("skipping: Helvetica is not on this machine");
        return;
    }
    let text = text_judge::numbers_text();
    let helvetica = figure_fidelity(path, &text).expect("Helvetica reads");
    assert!(helvetica.tabular);
    let [ours, theirs] = helvetica.one_one;
    assert!(
        (ours - theirs).abs() <= 15.0,
        "1·1 ours {ours} against Apple's {theirs}"
    );
}
