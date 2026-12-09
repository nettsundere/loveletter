//! How faithfully the kerning measure matches shipping fonts, font by font.
//! Each macOS font with kerning that can be read is imported with its own
//! outlines. The voice is fitted on a tenth of its pairs (a fixed hash split),
//! and the measure then predicts the other nine tenths. Three numbers are
//! recorded per font:
//!
//! - the pairs predicted within tolerance;
//! - the big kerns given the right sign;
//! - the false kerns: pairs of one script that the font leaves at 0 and that
//!   the measure kerns.
//!
//! A false kern that the font itself makes on a pair of the same shapes (a
//! twin, see `twins`) is an omission by the font, and it is counted
//! separately. `floor` records how often the font disagrees with itself in
//! that way.
//!
//! That is the table, pair by pair, in a voice fitted to the font. The text
//! is scored beside it (`text_judge`). Every gap is weighted by how often the
//! word list of the script contains it, in the measure's own voice with
//! nothing fitted, and compared against the same text left unkerned. A font
//! with no kerning at all gets nine pairs in ten "right" in prose, so the
//! numbers of the table cannot show whether kerning helps a reader. The
//! fraction of the unkerned text's error that the kerning removes can show
//! it, and a value below 0 means that the kerning did harm.
//!
//! The numbers go in `tests/data/kern_fidelity.json`. The guard test checks
//! today's numbers for three fonts. Two target tests check the medians over
//! the fonts (one for the table, one for the text). The last test states
//! where the measure should get to, and it is ignored until the measure gets
//! there. Refresh the numbers on a Mac with:
//!
//! ```sh
//! cargo test --release -p loveletter-compile --test kern_fidelity -- --ignored write_the_kerning_fidelity
//! ```
//!
//! `FONTS=Arial.ttf,Times` runs only those files, `KERN_KNOBS=touch=0.2`
//! runs the measure with a knob turned, and `DRY=1` prints without writing.
//! None of the three writes the fixture.

// Why not the CLI or the UI: no command reports how far the measure's kerns stay from a
// font's own table. The numbers come from dozens of macOS system fonts at once.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use loveletter_compile::{import_ttf, same_script};
use loveletter_font::{
    KernModel, PairKind, fit_voice_with, hand_pair_values, kern_pairs_with, measure_font, template,
};
use serde::{Deserialize, Serialize};

// Shared with the lab example, which uses the parts that this test does not use.
#[allow(dead_code)]
mod text_judge;
use text_judge::TextJudgement;

const FIXTURE: &str = include_str!("data/kern_fidelity.json");
const FIXTURE_PATH: &str = "tests/data/kern_fidelity.json";

/// The fonts that the guard test checks, on every Mac.
const GUARDED: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/Supplemental/PTSans.ttc",
    "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
];

/// Where the target test wants every font to be: pairs within tolerance.
const TARGET_WITHIN: f64 = 80.0;

/// What the medians over the fonts with [`JUDGED_FROM`] pairs or more must
/// reach, all in percent: at least this many pairs within tolerance and big
/// kerns with the right sign, and at most this many false kerns.
///
/// The floor for the sign fell from 75 on 2026-10-01. On that day the
/// smallest kern kept began to be counted in the stem unit of the font (a
/// third of it for Latin, a fifth elsewhere) instead of a fifth of a pen. In
/// the typical face that is 40 thousandths of the em, where it was 17. So the
/// font's own kerns of 30 to 40, which this number counts, are now left at 0.
///
/// That is the price of the larger gain that the text judge measures, and of
/// halving the false kerns (8.3 % to 4.5 %). Where the measure would kern a
/// Latin pair by a fifth to a third of the unit, the font also kerns it in 18
/// to 49 pairs in 100, depending on how often text contains the pair. Leaving
/// such pairs alone stays nearer to the font's table than kerning them: 17.6
/// against 22.3 thousandths per pair on frequent pairs, and 8.2 against 30.9
/// on pairs that text never contains. With a fifth of the unit for Latin too,
/// the medians are 77.5 %, 69.1 % and 5.3 %, and the text loses a third of
/// its gain in prose (`KERN_KNOBS=smallest_latin=0.2` shows both).
const MEDIAN_WITHIN: f64 = 70.0;
const MEDIAN_SIGN: f64 = 50.0;
const MEDIAN_FALSE: f64 = 6.0;
const JUDGED_FROM: usize = 200;

/// What the text of the median shipping font must gain from the measure's own
/// kerning, per script. The gain is the fraction of the unkerned text's error
/// that is removed, in percent, for text as written, in Title Case and in ALL
/// CAPS. The second triple is the largest fraction of the fonts of the script,
/// in percent, whose text may come out worse than unkerned in each setting.
///
/// On 2026-10-01, over 119 Latin and 27 Cyrillic fonts, the text was read by
/// the reader of the font crate, with the marks of prose beside the words at
/// the rates counted on the sources of the lists. The results were
/// 13.5 / 37.4 / 47.5 with 19 / 8 / 5 % of fonts worse, and 6.2 / 27.6 / 29.2
/// with 30 / 4 / 4 %.
///
/// With only a comma and a full stop after a word (the first reader of the
/// judge, with the same measure), the results were 14.7 / 37.6 / 47.9 and
/// 4.7 / 28.1 / 29.1. The marks that the measure does not kern (parentheses,
/// question and exclamation marks) now count against it, and the Russian
/// comma counts twice as often as it was guessed to.
///
/// The day before, read upright and with the smallest kern counted in pens,
/// the results were 0.2 / 27.7 / 33.5 with 49 / 31 / 19 %, and
/// −3.3 / 20.1 / 23.8 with 52 / 37 / 37 %.
const TEXT_TARGETS: [(&str, [f64; 3], [f64; 3]); 2] = [
    ("latin", [10.0, 32.0, 42.0], [25.0, 13.0, 10.0]),
    ("cyrillic", [2.0, 23.0, 24.0], [40.0, 12.0, 12.0]),
];

/// The smallest kern of the font that still counts as kerned, in units of a
/// font of 1000 upm; and the slack that a prediction may have beyond 40 % of
/// the reference.
const KERNED_FROM: f64 = 30.0;
const SLACK: f64 = 25.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Fidelity {
    font: String,
    face: String,
    /// The pairs predicted (nine tenths of the font's table).
    pairs: usize,
    /// The pairs that the voice was fitted on.
    fitted_on: usize,
    /// Median |ours − theirs|, in the font's units and as a fraction of its stem.
    median_units: f64,
    median_of_stem: f64,
    /// The fraction of pairs within max(40 % of the reference, 25 units at 1000 upm).
    within: f64,
    /// The fraction of pairs with |ref| ≥ 30 whose sign we get right (and that we kern at all).
    sign: f64,
    /// The fraction of pairs that the font leaves alone and that we kern by 25
    /// units or more, without the pairs that the font only omits (`omitted`).
    /// These are the measure's own mistakes, which the targets check.
    false_kerns: f64,
    /// The fraction of pairs that the font leaves alone and that we kern,
    /// where the font kerns a pair of the same shapes in the same way: the same
    /// left glyph before a glyph whose left side is its twin, or the mirror of
    /// that. The font kerned one twin and left the other, so the omission is
    /// the font's, not ours.
    #[serde(default)]
    omitted: f64,
    /// The same, with a twin allowed on both sides at once (a Cyrillic pair
    /// whose Latin twins the font kerns).
    #[serde(default)]
    omitted_either_side: f64,
    /// The font against itself: the fraction of its own big kerns that have a
    /// pair of the same shapes that the font leaves at 0. No measure of shapes
    /// can agree with both, so this is the lower limit of any measure's errors.
    #[serde(default)]
    floor: f64,
    voice: [f64; 5],
    /// The fraction of the pull that each kind of pair is kerned by in that
    /// voice: capitals, capital then lowercase, lowercase, lowercase then
    /// capital.
    #[serde(default)]
    shares: [f64; 4],
    /// The text of the font, scored in the measure's own voice with nothing
    /// fitted: what `kern auto` gives a font that it knows nothing about. There
    /// is one entry per script of which the font kerns enough (see
    /// `text_judge`).
    #[serde(default)]
    text: Vec<TextJudgement>,
}

/// Big kerns by kind of pair over a lab run: how many there are, how many we
/// leave at 0, and how many we kern the other way.
static TALLY: std::sync::Mutex<std::collections::BTreeMap<String, (usize, usize, usize)>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[derive(Debug, Serialize, Deserialize)]
struct Fixture {
    fonts: Vec<Fidelity>,
}

/// Letters, and the text punctuation that a kern table pairs with them.
fn judged(c: char) -> bool {
    c.is_alphabetic() || ".,:;'\"«»()-!?‘’“”…–—".contains(c)
}

/// The letters of the templates that are drawn on their own. A letter that the
/// template builds from others (`á` from `a` and an acute, `Ø` from `O`) is
/// left out. The numbers in the fixture were taken on drawn letters alone.
/// When the templates gained their accented letters (2026-10-03), the right
/// sign of PT Sans moved from 37.2 % to 34.1 % with the measure unchanged,
/// only because of the pairs counted (mostly a letter beside a quote mark).
/// The guard checks the measure, so it reads the same letters that its
/// values were fixed on.
fn chars() -> Vec<char> {
    let mut chars: Vec<char> = ["latin-basic", "cyrillic-basic"]
        .iter()
        .flat_map(|t| template::builtin(t).unwrap().glyphs)
        .filter(|g| g.components.is_empty())
        .flat_map(|g| g.unicodes)
        .filter(|c| judged(*c))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    chars
}

/// FNV-1a, for a fixed split that is the same on every machine.
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// How alike two sides must be to be twins: on nine rows in ten, within this
/// fraction of the stem gap of the font.
const TWIN_TOLERANCE: f64 = 0.12;

/// Two sides have the same shape when, on nine in ten of the rows where
/// either has ink, they are within `tolerance` of each other.
fn alike(a: &[Option<f64>], b: &[Option<f64>], tolerance: f64) -> bool {
    let mut apart: Vec<f64> = a
        .iter()
        .zip(b)
        .filter_map(|(a, b)| match (a, b) {
            (None, None) => None,
            (Some(a), Some(b)) => Some((a - b).abs()),
            _ => Some(f64::INFINITY),
        })
        .collect();
    if apart.is_empty() {
        return false;
    }
    apart.sort_by(f64::total_cmp);
    apart[(apart.len() * 9 / 10).min(apart.len() - 1)] <= tolerance
}

/// For every glyph, the glyphs of its case whose side (`right` or left) has
/// the same shape.
fn twins(
    font: &loveletter_font::Font,
    names: &[&String],
    right: bool,
    tolerance: f64,
) -> std::collections::HashMap<String, Vec<String>> {
    let case = |name: &str| {
        let c = font.glyphs[name].unicodes.first().copied().unwrap_or(' ');
        (c.is_lowercase(), c.is_uppercase())
    };
    let shapes: Vec<Vec<Option<f64>>> = names
        .iter()
        .map(|n| loveletter_font::side_shape(font, &font.glyphs[n.as_str()], right).unwrap())
        .collect();
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let like = names
                .iter()
                .enumerate()
                .filter(|(j, other)| {
                    *j != i
                        && case(other) == case(name)
                        && alike(&shapes[i], &shapes[*j], tolerance)
                })
                .map(|(_, other)| (*other).clone())
                .collect();
            ((*name).clone(), like)
        })
        .collect()
}

/// The measure that the fidelity is taken under: the default, or, for a lab
/// run, the measure with the knobs that `KERN_KNOBS=thin=0.35,touch=0.1` names.
fn lab_model() -> KernModel {
    let mut m = KernModel::default();
    if let Ok(knobs) = std::env::var("KERN_KNOBS") {
        for knob in knobs.split(',').filter(|k| !k.is_empty()) {
            let (name, value) = knob.split_once('=').expect("KERN_KNOBS=name=value,…");
            assert!(
                m.set_knob(name, value.parse().expect("a number")),
                "no knob named {name}"
            );
        }
    }
    m
}

/// The fidelity of one font. Returns `None` where the font cannot be read, or
/// where it kerns too few of our letters to score.
fn fidelity(path: &Path, chars: &[char]) -> Option<Fidelity> {
    let bytes = std::fs::read(path).ok()?;
    let imported = import_ttf(&bytes, 0, Some(chars), None, None).ok()?;
    let font = imported.font;
    let hand = hand_pair_values(&font);
    if hand.len() < 50 {
        return None;
    }
    let scale = f64::from(font.metrics.upm) / 1000.0;
    let (fit, test): (Vec<_>, Vec<_>) = hand
        .iter()
        .cloned()
        .partition(|(l, r, _)| fnv(&format!("{l} {r}")).is_multiple_of(10));
    let base = lab_model();
    let voice = fit_voice_with(&base, &font, &fit, None).ok()?.voice;
    let model = base.voiced(&voice);
    let pairs: Vec<(String, String)> = test
        .iter()
        .map(|(l, r, _)| (l.clone(), r.clone()))
        .collect();
    let ours = kern_pairs_with(&model, &font, &pairs, None).ok()?;
    let stem = measure_font(&font)
        .ok()
        .and_then(|m| m.vertical_stem.mean)
        .unwrap_or(80.0 * scale);
    let mut deltas: Vec<f64> = Vec::new();
    let (mut within, mut kerned, mut right_sign) = (0usize, 0usize, 0usize);
    let kinds = loveletter_font::pull_pairs(&model, &font, &pairs, None).ok()?;
    for (((_, _, theirs), ours), kind) in test.iter().zip(&ours).zip(&kinds) {
        let ours = ours.unwrap_or(0.0);
        if theirs.abs() >= KERNED_FROM * scale {
            let key = match kind {
                None => "never kerned".to_owned(),
                Some((k, pull)) if *pull == 0.0 => format!("{k:?} no pull"),
                Some((k, _)) => format!("{k:?}"),
            };
            let mut tally = TALLY.lock().unwrap();
            let t = tally.entry(key).or_insert((0, 0, 0));
            t.0 += 1;
            if ours == 0.0 {
                t.1 += 1;
            } else if (ours < 0.0) != (*theirs < 0.0) {
                t.2 += 1;
            }
        }
        let delta = (ours - theirs).abs();
        deltas.push(delta);
        if delta <= (0.4 * theirs.abs()).max(SLACK * scale) {
            within += 1;
        }
        if theirs.abs() >= KERNED_FROM * scale {
            kerned += 1;
            if ours != 0.0 && (ours < 0.0) == (*theirs < 0.0) {
                right_sign += 1;
            }
        }
    }
    // The pairs that the font leaves alone: every other ordered pair of its
    // letters, thinned to a few thousand.
    let kerned_set: std::collections::HashSet<(&str, &str)> = hand
        .iter()
        .map(|(l, r, _)| (l.as_str(), r.as_str()))
        .collect();
    let mut names: Vec<&String> = font.glyphs.keys().collect();
    names.sort();
    let alone: Vec<(String, String)> = names
        .iter()
        .flat_map(|l| names.iter().map(move |r| (l, r)))
        .filter(|(l, r)| !kerned_set.contains(&(l.as_str(), r.as_str())))
        // Every font and the measure's policy alike leave pairs across scripts
        // (a Latin letter before a Cyrillic one) alone. The round 5 fixture
        // counted them, and `ACROSS_SCRIPTS` counts them again, so that old
        // numbers can be compared like for like.
        .filter(|(l, r)| std::env::var("ACROSS_SCRIPTS").is_ok() || same_script(&font, l, r))
        .filter(|(l, r)| fnv(&format!("{l} {r}")).is_multiple_of(4))
        .map(|(l, r)| ((*l).clone(), (*r).clone()))
        .collect();
    let ours_alone = kern_pairs_with(&model, &font, &alone, None).ok()?;
    // Twins are glyphs whose side has the same shape, so a pair with one of
    // them behaves as the pair with the other does.
    // A font without a stem letter has no gap to count the tolerance in. It
    // has no twins, so nothing is put down to its omissions.
    let tolerance = loveletter_font::stem_gap(&font)
        .ok()
        .flatten()
        .map_or(-1.0, |gap| TWIN_TOLERANCE * gap);
    let after_like = twins(&font, &names, false, tolerance);
    let before_like = twins(&font, &names, true, tolerance);
    let theirs_of: std::collections::HashMap<(&str, &str), f64> = hand
        .iter()
        .map(|(l, r, v)| ((l.as_str(), r.as_str()), *v))
        .collect();
    let (mut false_kerns, mut omitted, mut omitted_either) = (0usize, 0usize, 0usize);
    for ((l, r), ours) in alone.iter().zip(&ours_alone) {
        let Some(ours) = ours.filter(|v| v.abs() >= SLACK * scale) else {
            continue;
        };
        false_kerns += 1;
        let same_way = |l2: &str, r2: &str| {
            theirs_of
                .get(&(l2, r2))
                .is_some_and(|v| *v != 0.0 && (*v < 0.0) == (ours < 0.0))
        };
        let one_side = after_like[r].iter().any(|r2| same_way(l, r2))
            || before_like[l].iter().any(|l2| same_way(l2, r));
        if one_side {
            omitted += 1;
        }
        if one_side
            || before_like[l]
                .iter()
                .any(|l2| after_like[r].iter().any(|r2| same_way(l2, r2)))
        {
            omitted_either += 1;
        }
    }
    // The font against itself: its own big kerns that have a pair of the same
    // shapes, in one script, that the font leaves at 0.
    let (mut big, mut lonely) = (0usize, 0usize);
    for (l, r, v) in &hand {
        if v.abs() < KERNED_FROM * scale {
            continue;
        }
        big += 1;
        let left_alone =
            |l2: &str, r2: &str| !theirs_of.contains_key(&(l2, r2)) && same_script(&font, l2, r2);
        if after_like[r].iter().any(|r2| left_alone(l, r2))
            || before_like[l].iter().any(|l2| left_alone(l2, r))
        {
            lonely += 1;
        }
    }
    // The text of the font, in the measure's own voice. No pair of the font is
    // read, so this is what a font that nobody has kerned yet would get.
    let per_mille = 1000.0 / f64::from(font.metrics.upm);
    let text: Vec<TextJudgement> = text_judge::SCRIPTS
        .iter()
        .filter_map(|script| {
            let gaps = text_judge::gaps(&font, script);
            let pairs: Vec<(String, String)> = gaps
                .iter()
                .map(|g| (g.left.clone(), g.right.clone()))
                .collect();
            let ours: Vec<f64> = kern_pairs_with(&base, &font, &pairs, None)
                .ok()?
                .iter()
                .map(|k| k.unwrap_or(0.0) * per_mille)
                .collect();
            text_judge::judge(script, &gaps, &ours)
        })
        .collect();
    let n = test.len().max(1) as f64;
    let of_alone = |count: usize| round(100.0 * count as f64 / alone.len().max(1) as f64);
    Some(Fidelity {
        font: path.display().to_string(),
        face: format!("{} {}", imported.family, imported.style),
        pairs: test.len(),
        fitted_on: fit.len(),
        median_units: round(median(&mut deltas.clone())),
        median_of_stem: round(median(&mut deltas) / stem),
        within: round(100.0 * within as f64 / n),
        sign: round(100.0 * right_sign as f64 / kerned.max(1) as f64),
        false_kerns: of_alone(false_kerns - omitted),
        omitted: of_alone(omitted),
        omitted_either_side: of_alone(omitted_either),
        floor: round(100.0 * lonely as f64 / big.max(1) as f64),
        voice: voice.numbers().map(|(_, v)| v),
        shares: [
            PairKind::Capitals,
            PairKind::CapitalLower,
            PairKind::Lowercase,
            PairKind::LowerCapital,
        ]
        .map(|k| round(model.share(k))),
        text,
    })
}

/// Print the text scores of one script over `fonts`: the error removed in each
/// setting (median, mean, and how many fonts come out worse than unkerned),
/// and the error by kind of pair, summed over the fonts.
fn print_text(fonts: &[Fidelity], script: &str) {
    let rows: Vec<&TextJudgement> = fonts
        .iter()
        .flat_map(|f| &f.text)
        .filter(|t| t.script == script)
        .collect();
    if rows.is_empty() {
        return;
    }
    eprintln!("== text, {script} ({} fonts): error removed", rows.len());
    for (setting, name) in text_judge::SETTINGS.iter().enumerate() {
        let mut removed: Vec<f64> = rows.iter().map(|t| t.removed(setting)).collect();
        let mean = removed.iter().sum::<f64>() / removed.len() as f64;
        let worse = removed.iter().filter(|r| **r < 0.0).count();
        eprintln!(
            "   {name:<11} median {:>6.1}%  mean {mean:>6.1}%  worse than unkerned {worse:>3}",
            text_judge::median(&mut removed)
        );
    }
    let mut overall: Vec<f64> = rows.iter().map(|t| t.removed_overall()).collect();
    let worse = overall.iter().filter(|r| **r < 0.0).count();
    eprintln!(
        "   {:<11} median {:>6.1}%  worse than unkerned {worse:>3}",
        "all three",
        text_judge::median(&mut overall)
    );
    for (kind, name) in text_judge::KINDS.iter().enumerate() {
        let unkerned: f64 = rows.iter().map(|t| t.kinds[kind][0]).sum();
        let ours: f64 = rows.iter().map(|t| t.kinds[kind][1]).sum();
        let worse = rows
            .iter()
            .filter(|t| t.kinds[kind][1] > t.kinds[kind][0] + 0.0005)
            .count();
        eprintln!(
            "   {name:<24} unkerned {unkerned:>7.2}  ours {ours:>7.2}  fonts where ours is worse {worse:>3}"
        );
    }
}

fn fixture() -> Fixture {
    serde_json::from_str(FIXTURE).unwrap()
}

/// Every font file that macOS ships.
fn system_fonts() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for dir in [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
    ] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Read every system font and write the fixture. `FONTS=a,b` reads only the
/// fonts whose paths contain one of those names, and writes nothing unless
/// `MERGE` is also set. With `MERGE`, the fonts read replace their own entries
/// in the fixture and the rest stay. Reading the fixture's own fonts by name
/// skips the large system fonts that it never held, which a busy machine may
/// not have the memory for.
#[test]
#[ignore = "reads every macOS system font and rewrites the fixture; run in release with --ignored to refresh"]
fn write_the_kerning_fidelity() {
    let chars = chars();
    let only: Option<Vec<String>> = std::env::var("FONTS")
        .ok()
        .map(|f| f.split(',').map(str::to_owned).collect());
    let mut fonts = Vec::new();
    for path in system_fonts() {
        if let Some(only) = &only
            && !only.iter().any(|o| path.display().to_string().contains(o))
        {
            continue;
        }
        let started = std::time::Instant::now();
        if let Some(f) = fidelity(&path, &chars) {
            eprintln!(
                "{:<40} pairs {:>5} median {:>6.1}u {:.2} stem within {:>5.1}% sign {:>5.1}% false {:>4.1}% (+{:.1}% omitted, {:.1}% either side) floor {:>4.1}% voice {:?} shares {:?}  [{:.1}s]",
                f.face,
                f.pairs,
                f.median_units,
                f.median_of_stem,
                f.within,
                f.sign,
                f.false_kerns,
                f.omitted,
                f.omitted_either_side,
                f.floor,
                f.voice,
                f.shares,
                started.elapsed().as_secs_f64()
            );
            fonts.push(f);
        }
    }
    assert!(!fonts.is_empty(), "no system font with kerning read");
    for (label, least) in [
        ("every font", 0usize),
        ("fonts with 200 pairs or more", 200),
    ] {
        let rows: Vec<&Fidelity> = fonts.iter().filter(|f| f.pairs >= least).collect();
        let med = |f: &dyn Fn(&Fidelity) -> f64| {
            median(&mut rows.iter().map(|r| f(r)).collect::<Vec<_>>())
        };
        eprintln!(
            "== {label} ({}): within {:.1}% sign {:.1}% false {:.1}% (with omitted {:.1}%, net of either side {:.1}%) floor {:.1}% median/stem {:.2} | shares {:.2} {:.2} {:.2} {:.2} | marks ×{:.2}",
            rows.len(),
            med(&|f| f.within),
            med(&|f| f.sign),
            med(&|f| f.false_kerns),
            med(&|f| f.false_kerns + f.omitted),
            med(&|f| f.false_kerns + f.omitted - f.omitted_either_side),
            med(&|f| f.floor),
            med(&|f| f.median_of_stem),
            med(&|f| f.shares[0]),
            med(&|f| f.shares[1]),
            med(&|f| f.shares[2]),
            med(&|f| f.shares[3]),
            med(&|f| f.voice[4]),
        );
    }
    for script in text_judge::SCRIPTS {
        print_text(&fonts, script);
    }
    if std::env::var("TEXT_ROWS").is_ok() {
        for f in &fonts {
            for t in &f.text {
                eprintln!(
                    "text {:<34} {:<8} kerned gaps {:>4}  {}",
                    f.face,
                    t.script,
                    t.kerned_gaps,
                    (0..3)
                        .map(|s| format!(
                            "{} {:.2}->{:.2} ({:+.0}%)",
                            text_judge::SETTINGS[s],
                            t.error[s][0],
                            t.error[s][1],
                            t.removed(s)
                        ))
                        .collect::<Vec<_>>()
                        .join("  ")
                );
            }
        }
    }
    for (key, (big, missed, wrong)) in TALLY.lock().unwrap().iter() {
        eprintln!("big kerns {key:<28} {big:>6}  left at 0 {missed:>6}  other way {wrong:>5}");
    }
    let merge = std::env::var("MERGE").is_ok();
    if std::env::var("DRY").is_ok()
        || (only.is_some() && !merge)
        || std::env::var("KERN_KNOBS").is_ok()
        || std::env::var("ACROSS_SCRIPTS").is_ok()
    {
        return;
    }
    let fonts = if only.is_some() {
        let mut merged = fixture().fonts;
        for fresh in fonts {
            match merged.iter_mut().find(|f| f.font == fresh.font) {
                Some(held) => *held = fresh,
                None => merged.push(fresh),
            }
        }
        merged
    } else {
        fonts
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_PATH);
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&Fixture { fonts }).unwrap() + "\n",
    )
    .unwrap();
}

/// Today's numbers hold: the measure does not drift away from the own tables
/// of the three guarded fonts. Skips where the fonts are not on disk.
#[test]
fn the_measure_stays_as_close_to_shipping_fonts_as_today() {
    let fixture = fixture();
    let chars = chars();
    for path in GUARDED {
        let path = Path::new(path);
        if !path.exists() {
            eprintln!("skipping {}: not on this machine", path.display());
            continue;
        }
        let Some(held) = fixture
            .fonts
            .iter()
            .find(|f| f.font == path.display().to_string())
        else {
            eprintln!("skipping {}: not in the fixture yet", path.display());
            continue;
        };
        let now = fidelity(path, &chars).expect("the guarded font reads");
        assert!(
            now.within >= held.within - 2.0,
            "{}: {:.1}% within, was {:.1}%",
            held.face,
            now.within,
            held.within
        );
        assert!(
            now.sign >= held.sign - 2.0,
            "{}: {:.1}% right sign, was {:.1}%",
            held.face,
            now.sign,
            held.sign
        );
        assert!(
            now.false_kerns <= held.false_kerns + 2.0,
            "{}: {:.1}% false kerns, was {:.1}%",
            held.face,
            now.false_kerns,
            held.false_kerns
        );
        for held_text in &held.text {
            let now_text = now
                .text
                .iter()
                .find(|t| t.script == held_text.script)
                .unwrap_or_else(|| panic!("{}: no {} text", held.face, held_text.script));
            for (setting, name) in text_judge::SETTINGS.iter().enumerate() {
                assert!(
                    now_text.removed(setting) >= held_text.removed(setting) - 3.0,
                    "{} {} text {name}: {:.1}% of the error removed, was {:.1}%",
                    held.face,
                    held_text.script,
                    now_text.removed(setting),
                    held_text.removed(setting)
                );
            }
        }
    }
}

/// Text set in the median shipping font and kerned by the measure in its own
/// voice is nearer to the font's own kerning than the same text unkerned, in
/// every setting and in both scripts. The fonts that it makes worse stay few.
/// The lower limits are [`TEXT_TARGETS`].
#[test]
fn kerning_brings_the_text_of_the_median_shipping_font_nearer_its_own() {
    let fixture = fixture();
    for (script, medians, worse_most) in TEXT_TARGETS {
        let rows: Vec<&TextJudgement> = fixture
            .fonts
            .iter()
            .flat_map(|f| &f.text)
            .filter(|t| t.script == script)
            .collect();
        assert!(rows.len() >= 20, "{} fonts with {script} text", rows.len());
        for (setting, name) in text_judge::SETTINGS.iter().enumerate() {
            let mut removed: Vec<f64> = rows.iter().map(|t| t.removed(setting)).collect();
            let worse =
                100.0 * removed.iter().filter(|r| **r < 0.0).count() as f64 / removed.len() as f64;
            let median = text_judge::median(&mut removed);
            assert!(
                median >= medians[setting],
                "{script} {name}: {median:.1}% of the text's error removed"
            );
            assert!(
                worse <= worse_most[setting],
                "{script} {name}: {worse:.1}% of the fonts worse than unkerned"
            );
        }
    }
}

/// Across the shipping fonts whose tables are large enough to score, the
/// measure typically predicts seven pairs in ten within tolerance. It gives
/// half the big kerns the right sign (see [`MEDIAN_SIGN`] for why not more).
/// It kerns no more than one pair in sixteen of the pairs that the font leaves
/// alone (omissions excluded).
///
/// The history of the medians:
///
/// - 72.7 %, 55.0 % and 4.5 % over 66 fonts with the smallest kern counted in
///   stem units;
/// - 78.2 %, 77.0 % and 8.3 % counted in pens, earlier on 2026-10-01;
/// - 55.9 %, 57.7 % and 25.7 % the day before;
/// - 74.9 %, 62.5 % and 5.4 % on 2026-10-09, when two letters that wanted a
///   little less than the smallest kern kept began to keep it, shrunk. With
///   those kerns dropped, the medians were 73.5 %, 57.0 % and 5.0 %, with the
///   fonts of the fixture read again that day.
#[test]
fn the_measure_meets_its_targets_on_the_median_shipping_font() {
    let fixture = fixture();
    let judged: Vec<&Fidelity> = fixture
        .fonts
        .iter()
        .filter(|f| f.pairs >= JUDGED_FROM)
        .collect();
    assert!(judged.len() >= 50, "{} fonts to judge by", judged.len());
    let over =
        |f: &dyn Fn(&Fidelity) -> f64| median(&mut judged.iter().map(|r| f(r)).collect::<Vec<_>>());
    let (within, sign, false_kerns) = (
        over(&|f| f.within),
        over(&|f| f.sign),
        over(&|f| f.false_kerns),
    );
    assert!(within >= MEDIAN_WITHIN, "{within:.1}% within tolerance");
    assert!(sign >= MEDIAN_SIGN, "{sign:.1}% right sign");
    assert!(false_kerns <= MEDIAN_FALSE, "{false_kerns:.1}% false kerns");
}

/// Where the measure should get to: four in five pairs of every shipping font
/// within tolerance. Ignored until the fixture shows that it is met.
#[test]
#[ignore = "target, not yet met: ≥ 80 % of pairs within tolerance for every font in the fixture (38 of 122 on 2026-10-01; 62 before the smallest kern kept grew)"]
fn the_measure_predicts_four_in_five_pairs_of_every_shipping_font() {
    let fixture = fixture();
    assert!(!fixture.fonts.is_empty());
    let short: Vec<String> = fixture
        .fonts
        .iter()
        .filter(|f| f.within < TARGET_WITHIN)
        .map(|f| format!("{} {:.1}%", f.face, f.within))
        .collect();
    assert!(short.is_empty(), "under {TARGET_WITHIN}%: {short:?}");
}
