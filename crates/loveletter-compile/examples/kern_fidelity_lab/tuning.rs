//! Tuning the shares and deadbands of the kern measure on text, with
//! cross-validation across fonts.
//!
//! The lab reads the text of each shipping font (see `text_judge`) once and
//! breaks it into ingredients. For every gap these are: the kern that the
//! measure wants before any deadband, the kern at which its clearance stops,
//! and the push of touching ink. From those, the lab rebuilds the kern under
//! any share and deadband without reading the font again. A check against a
//! real run confirms this: `rebuilt wrong` should be close to 0. So a grid
//! over both, one kind of pair at a time, costs nothing.
//!
//! The lab splits the fonts in two by a hash of their family name, so that a
//! fit is never tested on a face whose bold or italic it saw. It fits the
//! grid on one half and tests it on the other, both ways round. The number
//! reported beside the in-sample number is what an unseen family gets.
//!
//! A fit leaves the least error summed over fonts. Each font's error is
//! divided by its own unkerned error or by the typical font's, whichever is
//! larger. Divided by its own error alone, the few faces whose designers
//! kerned almost nothing would decide everything, because any kern at all
//! is large next to nothing.

use std::path::Path;

use loveletter_compile::import_ttf;
use loveletter_font::{KernModel, PairKind, kern_pairs_with, pull_pairs, template};
use serde::{Deserialize, Serialize};

use crate::text_judge::{self, Gap};

/// One gap of one font's text, with what the lab needs to rebuild its kern.
/// Kerns are in font units; the font's own kern is in thousandths of the em.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cell {
    text: String,
    /// Which voice number scales the gap: capitals, capital then lowercase,
    /// lowercase, lowercase then capital, a mark; 5 for a gap never kerned.
    slot: usize,
    weight: [f64; 3],
    theirs: f64,
    /// The measure's own share of the pull, at least 0.
    wanted: f64,
    /// The kern at which the clearance stops, where it stops one within four
    /// times the wanted kern.
    limit: Option<f64>,
    /// How far touching ink is pushed apart, above 0 where ink touches.
    touch: f64,
    /// The unit in which the smallest kern worth keeping is counted: the
    /// font's stem unit or, where the font has no stem letter, the pens of
    /// the two glyphs.
    unit: f64,
    /// What the measure gives the gap as shipped.
    shipped: f64,
}

/// One font's text in one script.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Text {
    face: String,
    /// The family that the face belongs to. The lab splits the fonts by
    /// family, so that a fit is never tested on a face whose bold or italic
    /// it saw.
    family: String,
    script: String,
    upm: f64,
    /// The font's stem-to-stem distance, where it has a stem letter.
    gap: Option<f64>,
    cells: Vec<Cell>,
}

/// A share scale and a deadband (in pens) per voice number.
type Tuning = [(f64, f64); 5];

const SLOTS: [&str; 5] = [
    "capitals",
    "capital then lowercase",
    "lowercase",
    "lowercase then capital",
    "letter and mark",
];

fn slot_of(kind: PairKind) -> usize {
    match kind {
        PairKind::Capitals => 0,
        PairKind::CapitalLower => 1,
        PairKind::Lowercase => 2,
        PairKind::LowerCapital => 3,
        PairKind::MarkLow | PairKind::MarkMid | PairKind::MarkHigh => 4,
    }
}

fn round5(v: f64) -> f64 {
    (v / 5.0).round() * 5.0
}

impl Cell {
    /// The kern, in font units, with `scale` times the measure's own share
    /// and a deadband of `deadband` pens. This replays `kern_between`.
    fn rebuilt(&self, scale: f64, deadband: f64, upm: f64) -> f64 {
        if self.touch > 0.0 {
            return self.touch;
        }
        let wanted = -scale * self.wanted;
        let kern = match self.limit {
            Some(limit) if wanted < limit - 2.5 => limit,
            _ => round5(wanted.min(0.0)),
        };
        if kern.abs() < self.unit * deadband {
            return 0.0;
        }
        kern.clamp(-0.3 * upm, 0.1 * upm)
    }
}

impl Text {
    /// The error of the text per setting under a tuning, or as shipped
    /// (`None`). Unkerned needs no `Some(None)`: see [`Text::unkerned`].
    fn error(&self, tuning: Option<&Tuning>) -> [f64; 3] {
        let per_mille = 1000.0 / self.upm;
        let mut out = [0.0; 3];
        for c in &self.cells {
            let ours = match tuning {
                Some(t) if c.slot < 5 => c.rebuilt(t[c.slot].0, t[c.slot].1, self.upm),
                Some(_) => 0.0,
                None => c.shipped,
            } * per_mille;
            for (s, e) in out.iter_mut().enumerate() {
                *e += c.weight[s] * (ours - c.theirs).abs();
            }
        }
        out
    }

    fn unkerned(&self) -> [f64; 3] {
        let mut out = [0.0; 3];
        for c in &self.cells {
            for (s, e) in out.iter_mut().enumerate() {
                *e += c.weight[s] * c.theirs.abs();
            }
        }
        out
    }

    fn removed(&self, tuning: Option<&Tuning>) -> [f64; 3] {
        let (ours, unkerned) = (self.error(tuning), self.unkerned());
        [0, 1, 2].map(|s| 100.0 * (1.0 - ours[s] / unkerned[s]))
    }
}

fn judged(c: char) -> bool {
    c.is_alphabetic() || ".,:;'\"«»()-!?‘’“”…–—".contains(c)
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The measure that the lab reads the fonts with: the default, or the
/// default with the knobs set in `KERN_KNOBS` (such as
/// `KERN_KNOBS=upright_marks=1,touch=0.1`).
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

/// The measure with every share multiplied by `scale`, and no deadband.
fn scaled(scale: f64) -> KernModel {
    let mut m = lab_model();
    for share in [
        &mut m.share_capitals,
        &mut m.share_capital_lower,
        &mut m.share_lowercase,
        &mut m.share_lower_capital,
        &mut m.share_mark_low,
        &mut m.share_mark_mid,
        &mut m.share_mark_high,
    ] {
        *share *= scale;
    }
    m.smallest = 0.0;
    m.smallest_latin = 0.0;
    m
}

/// How far the wanted kern is scaled to find the limit of the clearance.
const FAR: f64 = 4.0;

/// Two stems are this many stem units apart (the measure's own
/// `STEMS_APART`). Dividing `stem_gap` by it gives the unit.
const STEMS_APART: f64 = 1.2;

/// The ingredients of `pairs`, each with its two characters, its weight in
/// text and the font's own kern (`about`). `None` where the measure fails.
fn cells(
    font: &loveletter_font::Font,
    gap: Option<f64>,
    pairs: &[(String, String)],
    about: Vec<(String, [f64; 3], f64)>,
) -> Option<Vec<Cell>> {
    let upm = f64::from(font.metrics.upm);
    let plain = lab_model();
    let run = |m: &KernModel| -> Option<Vec<f64>> {
        Some(
            kern_pairs_with(m, font, pairs, None)
                .ok()?
                .iter()
                .map(|k| k.unwrap_or(0.0))
                .collect(),
        )
    };
    let (shipped, far, still) = (run(&plain)?, run(&scaled(FAR))?, run(&scaled(0.0))?);
    let pulls = pull_pairs(&plain, font, pairs, None).ok()?;
    Some(
        about
            .into_iter()
            .enumerate()
            .map(|(i, (text, weight, theirs))| {
                let (slot, wanted) = match pulls[i] {
                    Some((kind, pull)) => (slot_of(kind), plain.share(kind) * pull),
                    None => (5, 0.0),
                };
                let unit = gap.map_or_else(
                    || {
                        (font.pen_of(&font.glyphs[&pairs[i].0]).width
                            + font.pen_of(&font.glyphs[&pairs[i].1]).width)
                            / 2.0
                    },
                    |gap| gap / STEMS_APART,
                );
                Cell {
                    text,
                    slot,
                    weight,
                    theirs,
                    wanted,
                    // The kern stopped short of what four times the share
                    // wants: that is the kern of the clearance.
                    limit: (far[i] > round5((-FAR * wanted).max(-0.3 * upm)) + 2.5)
                        .then_some(far[i]),
                    touch: still[i].max(0.0),
                    unit,
                    shipped: shipped[i],
                }
            })
            .collect(),
    )
}

/// One font's texts, one for each script that it kerns enough of. Beside
/// each, as script `table:<script>`, comes the font's own table in that
/// script: every pair that it kerns and a quarter of those that it leaves
/// alone. Each pair has its weight in text (nothing for a pair that the word
/// list never holds).
fn read(path: &Path, chars: &[char]) -> Vec<Text> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(imported) = import_ttf(&bytes, 0, Some(chars), None, None) else {
        return Vec::new();
    };
    let font = imported.font;
    let upm = f64::from(font.metrics.upm);
    let gap = loveletter_font::stem_gap(&font).ok().flatten();
    let face = format!("{} {}", imported.family, imported.style);
    let mut out = Vec::new();
    for script in text_judge::SCRIPTS {
        let gaps: Vec<Gap> = text_judge::gaps(&font, script);
        let pairs: Vec<(String, String)> = gaps
            .iter()
            .map(|g| (g.left.clone(), g.right.clone()))
            .collect();
        let Some(cells_of_text) = cells(
            &font,
            gap,
            &pairs,
            gaps.iter()
                .map(|g| (g.text.clone(), g.weight, g.theirs))
                .collect(),
        ) else {
            continue;
        };
        let ours: Vec<f64> = cells_of_text
            .iter()
            .map(|c| c.shipped * 1000.0 / upm)
            .collect();
        if text_judge::judge(script, &gaps, &ours).is_none() {
            continue;
        }
        // The table: pairs of this script's glyphs, with punctuation.
        let weight_of: std::collections::HashMap<(&str, &str), [f64; 3]> = gaps
            .iter()
            .map(|g| ((g.left.as_str(), g.right.as_str()), g.weight))
            .collect();
        let of_script = |name: &str| {
            let s = font.script_of_glyph(&font.glyphs[name]);
            s == Some(script) || s.is_none()
        };
        let letter_of_script =
            |name: &str| font.script_of_glyph(&font.glyphs[name]) == Some(script);
        let shown = |name: &str| {
            font.glyphs[name]
                .unicodes
                .first()
                .map_or_else(|| name.to_owned(), char::to_string)
        };
        let mut names: Vec<&String> = font
            .glyphs
            .values()
            .filter(|g| !g.outline.is_empty() && !g.unicodes.is_empty())
            .map(|g| &g.name)
            .collect();
        names.sort();
        let table_pairs: Vec<(String, String)> = names
            .iter()
            .flat_map(|l| names.iter().map(move |r| (*l, *r)))
            .filter(|(l, r)| {
                of_script(l) && of_script(r) && (letter_of_script(l) || letter_of_script(r))
            })
            .filter(|(l, r)| {
                loveletter_font::kern_value(&font, l, r) != 0.0
                    || fnv(&format!("{l} {r}")).is_multiple_of(4)
            })
            .map(|(l, r)| (l.clone(), r.clone()))
            .collect();
        let about = table_pairs
            .iter()
            .map(|(l, r)| {
                (
                    format!("{}{}", shown(l), shown(r)),
                    weight_of
                        .get(&(l.as_str(), r.as_str()))
                        .copied()
                        .unwrap_or([0.0; 3]),
                    loveletter_font::kern_value(&font, l, r) * 1000.0 / upm,
                )
            })
            .collect();
        let table = cells(&font, gap, &table_pairs, about);
        out.push(Text {
            face: face.clone(),
            family: imported.family.clone(),
            script: script.to_owned(),
            upm,
            gap,
            cells: cells_of_text,
        });
        if let Some(table) = table {
            out.push(Text {
                face: face.clone(),
                family: imported.family.clone(),
                script: format!("table:{script}"),
                upm,
                gap,
                cells: table,
            });
        }
    }
    out
}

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

fn read_all() -> Vec<Text> {
    let mut chars: Vec<char> = ["latin-basic", "cyrillic-basic"]
        .iter()
        .flat_map(|t| template::builtin(t).unwrap().glyphs)
        .flat_map(|g| g.unicodes)
        .filter(|c| judged(*c))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let fonts = system_fonts();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(path) = fonts.get(i) else { break };
                    let texts = read(path, &chars);
                    out.lock().unwrap().extend(texts);
                }
            });
        }
    });
    let mut texts = out.into_inner().unwrap();
    texts.sort_by(|a, b| (&a.face, &a.script).cmp(&(&b.face, &b.script)));
    // A face in two files (a .ttc and a .ttf) is one font.
    texts.dedup_by(|a, b| a.face == b.face && a.script == b.script);
    texts
}

/// The grid: share scales, and deadbands in stem units.
fn scales() -> Vec<f64> {
    let mut out: Vec<f64> = (0..=20).map(|i| f64::from(i) / 10.0).collect();
    out.extend([2.5, 3.0]);
    out
}
const DEADBANDS: [f64; 11] = [0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.8, 1.0, 1.5];

/// The measure as shipped: its own shares, and the deadband of the script
/// (`SMALLEST_LATIN`, `SMALLEST`).
fn shipped(script: &str) -> (f64, f64) {
    (1.0, if script == "latin" { 0.3 } else { 0.2 })
}

/// What a fit may move.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Move {
    /// One deadband for every kind of pair.
    OneDeadband,
    /// A deadband per kind.
    Deadbands,
    /// A share and a deadband per kind.
    Both,
}

impl Text {
    /// The part of the error under a tuning that comes from one voice number.
    /// Each setting is divided by the larger of the font's unkerned error and
    /// `typical`, and the three settings count equally. A fit sums these
    /// parts.
    fn part(&self, slot: usize, scale: f64, deadband: f64, typical: &[f64; 3]) -> f64 {
        let per_mille = 1000.0 / self.upm;
        let unkerned = self.unkerned();
        let mut out = 0.0;
        for c in self.cells.iter().filter(|c| c.slot == slot) {
            let ours = c.rebuilt(scale, deadband, self.upm) * per_mille;
            for s in 0..3 {
                out += c.weight[s] * (ours - c.theirs).abs() / unkerned[s].max(typical[s]) / 3.0;
            }
        }
        out
    }
}

/// The tuning that leaves the least error over `texts` (see the module's
/// note on what is summed). Each voice number is fitted on its own, since
/// each scales its own gaps. Ties go to what is shipped, then to the smaller
/// change.
fn fit(texts: &[&Text], what: Move, typical: &[f64; 3], shipped: (f64, f64)) -> Tuning {
    let scales = if what == Move::Both {
        scales()
    } else {
        vec![shipped.0]
    };
    let nearer = |a: (f64, f64), b: (f64, f64)| {
        (a.0 - shipped.0).abs() + (a.1 - shipped.1).abs()
            < (b.0 - shipped.0).abs() + (b.1 - shipped.1).abs()
    };
    let cost = |slot: usize, scale: f64, deadband: f64| -> f64 {
        texts
            .iter()
            .map(|t| t.part(slot, scale, deadband, typical))
            .sum()
    };
    let mut out = [shipped; 5];
    if what == Move::OneDeadband {
        let mut least = f64::INFINITY;
        for deadband in DEADBANDS {
            let all: f64 = (0..5).map(|slot| cost(slot, shipped.0, deadband)).sum();
            if all < least - 1e-9
                || ((all - least).abs() <= 1e-9 && nearer((shipped.0, deadband), out[0]))
            {
                least = all;
                out = [(shipped.0, deadband); 5];
            }
        }
        return out;
    }
    for (slot, best) in out.iter_mut().enumerate() {
        let mut least = f64::INFINITY;
        for scale in &scales {
            for deadband in DEADBANDS {
                let cost = cost(slot, *scale, deadband);
                if cost < least - 1e-9
                    || ((cost - least).abs() <= 1e-9 && nearer((*scale, deadband), *best))
                {
                    least = cost;
                    *best = (*scale, deadband);
                }
            }
        }
    }
    out
}

fn median(values: &mut [f64]) -> f64 {
    text_judge::median(values)
}

/// Print one line: the error removed per setting and over all three, as the
/// median, and the number of fonts that come out worse than unkerned.
fn line(label: &str, removed: &[[f64; 3]]) {
    let mut parts = String::new();
    for s in 0..3 {
        let mut v: Vec<f64> = removed.iter().map(|r| r[s]).collect();
        let worse = v.iter().filter(|r| **r < 0.0).count();
        parts += &format!(
            "  {} {:>5.1}% (worse {:>2})",
            text_judge::SETTINGS[s],
            median(&mut v),
            worse
        );
    }
    let mut overall: Vec<f64> = removed
        .iter()
        .map(|r| r.iter().sum::<f64>() / 3.0)
        .collect();
    let worse = overall.iter().filter(|r| **r < 0.0).count();
    println!(
        "  {label:<34}{parts}  all three {:>5.1}% (worse {worse:>2})",
        median(&mut overall)
    );
}

fn show(tuning: &Tuning) -> String {
    SLOTS
        .iter()
        .zip(tuning)
        .enumerate()
        .filter(|(slot, _)| *slot != 3)
        .map(|(_, (name, (scale, deadband)))| format!("{name} ×{scale} from {deadband}"))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn run(cache: Option<&str>) {
    let texts: Vec<Text> = match cache.filter(|c| Path::new(c).exists()) {
        Some(cache) => serde_json::from_str(&std::fs::read_to_string(cache).unwrap()).unwrap(),
        None => {
            let texts = read_all();
            if let Some(cache) = cache {
                std::fs::write(cache, serde_json::to_string(&texts).unwrap()).unwrap();
            }
            texts
        }
    };
    // The fonts' own tables are kept in the cache for other studies.
    let texts: Vec<Text> = texts
        .into_iter()
        .filter(|t| !t.script.starts_with("table:"))
        .collect();
    // Compare the rebuilt kern with the real run, as shipped.
    let (mut cells, mut wrong) = (0usize, 0usize);
    for t in &texts {
        let (scale, deadband) = shipped(&t.script);
        for c in &t.cells {
            cells += 1;
            let rebuilt = if c.slot < 5 {
                c.rebuilt(scale, deadband, t.upm)
            } else {
                0.0
            };
            if (rebuilt - c.shipped).abs() > 5.0 {
                wrong += 1;
            }
        }
    }
    println!("{} texts, {cells} gaps, rebuilt wrong {wrong}", texts.len());
    for script in text_judge::SCRIPTS {
        let of: Vec<&Text> = texts.iter().filter(|t| t.script == script).collect();
        if of.is_empty() {
            continue;
        }
        let shipped = shipped(script);
        let halves: [Vec<&Text>; 2] = [0u64, 1].map(|h| {
            of.iter()
                .copied()
                .filter(|t| fnv(&t.family) % 2 == h)
                .collect()
        });
        let typical: [f64; 3] =
            [0, 1, 2].map(|s| median(&mut of.iter().map(|t| t.unkerned()[s]).collect::<Vec<_>>()));
        let mut families: Vec<&str> = of.iter().map(|t| t.family.as_str()).collect();
        families.sort_unstable();
        families.dedup();
        println!(
            "== {script}: {} fonts in {} families ({} and {} fonts in the halves); the typical font's unkerned error {:.2} / {:.2} / {:.2}",
            of.len(),
            families.len(),
            halves[0].len(),
            halves[1].len(),
            typical[0],
            typical[1],
            typical[2]
        );
        line(
            "as shipped",
            &of.iter().map(|t| t.removed(None)).collect::<Vec<_>>(),
        );
        for (label, what) in [
            ("one deadband", Move::OneDeadband),
            ("a deadband per kind", Move::Deadbands),
            ("share and deadband per kind", Move::Both),
        ] {
            let all = fit(&of, what, &typical, shipped);
            line(
                &format!("{label}, fitted on all"),
                &of.iter().map(|t| t.removed(Some(&all))).collect::<Vec<_>>(),
            );
            let fits = [
                fit(&halves[0], what, &typical, shipped),
                fit(&halves[1], what, &typical, shipped),
            ];
            let held: Vec<[f64; 3]> = halves[1]
                .iter()
                .map(|t| t.removed(Some(&fits[0])))
                .chain(halves[0].iter().map(|t| t.removed(Some(&fits[1]))))
                .collect();
            line(&format!("{label}, held out"), &held);
            println!("      all: {}", show(&all));
            println!("      one half: {}", show(&fits[0]));
            println!("      the other: {}", show(&fits[1]));
        }
        // By voice number: unkerned and shipped, summed over the fonts.
        for (slot, name) in SLOTS.iter().enumerate() {
            let mut sums = [0.0f64; 2];
            let mut share = 0.0;
            let mut worse = 0usize;
            for t in &of {
                let per_mille = 1000.0 / t.upm;
                let mut font = [0.0f64; 2];
                for c in t.cells.iter().filter(|c| c.slot == slot) {
                    let w = c.weight.iter().sum::<f64>() / 3.0;
                    share += w;
                    font[0] += w * c.theirs.abs();
                    font[1] += w * (c.shipped * per_mille - c.theirs).abs();
                }
                worse += usize::from(font[1] > font[0] + 0.0005);
                for (s, f) in sums.iter_mut().zip(font) {
                    *s += f;
                }
            }
            println!(
                "  {name:<24} {:>5.1}% of gaps  unkerned {:>7.2}  shipped {:>7.2} (worse in {worse:>2} fonts)",
                100.0 * share / of.len() as f64,
                sums[0],
                sums[1],
            );
        }
    }
    if let Ok(probe) = std::env::var("TUNING") {
        // TUNING="latin:1,0.3;1,0.3;1,0.3;1,0.3;1,0.3" evaluates one tuning.
        for part in probe.split('|') {
            let (script, numbers) = part.split_once(':').unwrap();
            let mut tuning = [shipped(script); 5];
            for (slot, pair) in numbers.split(';').enumerate() {
                let (scale, deadband) = pair.split_once(',').unwrap();
                tuning[slot] = (scale.parse().unwrap(), deadband.parse().unwrap());
            }
            let of: Vec<&Text> = texts.iter().filter(|t| t.script == script).collect();
            line(
                &format!("{script}, {numbers}"),
                &of.iter()
                    .map(|t| t.removed(Some(&tuning)))
                    .collect::<Vec<_>>(),
            );
        }
    }
    if std::env::var("ROWS").is_ok() {
        for t in &texts {
            let removed = t.removed(None);
            println!(
                "{:<36} {:<8} {:>6.1} {:>6.1} {:>6.1}",
                t.face, t.script, removed[0], removed[1], removed[2]
            );
        }
    }
}
