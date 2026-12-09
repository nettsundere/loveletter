//! The simulated designer: how quickly a few looks bring the text of a font
//! to the kerning of its designer.
//!
//! A shipping font stands in for its own designer. Its table is removed, and
//! `kern auto` kerns it in the measure's own voice, with no looks. Then the
//! simulation asks the Kerning Check for the pair most worth a look, and the
//! "designer" answers with the font's own value for that pair. `kern auto`
//! runs again: it refits the voice from the answers so far and kerns
//! everything in that voice. The loop repeats. After 5, 10, 20 and 40 looks,
//! the text is scored as the text judge scores it: the fraction of the
//! unkerned text's error that is removed, with the three settings in equal
//! parts.
//!
//! Three designers answer:
//!
//! - one sets each answer on the sides that the Check names (the classes of
//!   the two glyphs, so every pair that looks alike follows);
//! - one sets it on the pair that was looked at alone;
//! - one sets it on the sides, but only as far as the script of the pair
//!   reaches (a Latin answer is not given to Cyrillic letters that look
//!   alike).
//!
//! A font with two scripts has one voice, and classes that hold look-alikes
//! of both (Latin T beside Cyrillic Г). So looks at one script also move the
//! kerning of the other. Beside each curve stands what the same looks did to
//! the other script of the font: the side effect.
//!
//! `-- --looks [cache.json] [font …]` runs the fonts whose path contains one
//! of the names (`.` for every system font), or the default sample. With a
//! cache path, the curves are kept, and a face that is already in the cache
//! is not run again (`AGAIN=1` runs it again).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_compile::import_ttf;
use loveletter_font::{
    Font, Op, Reading, TextPairs, apply, auto_kern, kern_check_in, kern_value, template, text_pairs,
};
use serde::{Deserialize, Serialize};

use crate::text_judge;

/// The numbers of looks at which the curve is read.
const AT: [usize; 5] = [0, 5, 10, 20, 40];

/// The curves of one font in one script: the error removed (in percent, with
/// the three settings in equal parts) at each of the [`AT`] looks, by designer.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Curve {
    face: String,
    family: String,
    script: String,
    /// Answers set on the sides that the Check names.
    sides: Vec<f64>,
    /// Answers set on the pair that was looked at, alone.
    pair: Vec<f64>,
    /// Answers set on the sides, within the script of the pair (run with
    /// `WITHIN_SCRIPT=1`; otherwise kept from the cache).
    #[serde(default)]
    within_script: Vec<f64>,
    /// The other script of the font, scored after the same looks: with answers
    /// on the sides, and on the pair alone. Empty for a font scored in one
    /// script.
    #[serde(default)]
    other_sides: Vec<f64>,
    #[serde(default)]
    other_pair: Vec<f64>,
    /// The looks that were available (when this is less than 40, the queue ran
    /// out first).
    looks: [usize; 2],
    seconds: f64,
}

/// How a designer sets an answer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    /// On the sides that the Check names.
    Sides,
    /// On the pair that was looked at, alone.
    Pair,
    /// On every pair of the two sides whose glyphs belong to the scripts of the
    /// pair that was looked at (a punctuation mark belongs to every script).
    SidesWithinScript,
}

pub(crate) fn judged(c: char) -> bool {
    c.is_alphabetic() || ".,:;'\"«»()-!?‘’“”…–—".contains(c)
}

/// The gaps of one script in the three settings: each pair of glyphs with its
/// fraction of the gaps of the setting.
pub(crate) fn settings(font: &Font, script: &str) -> Vec<TextPairs> {
    [Reading::AS_WRITTEN, Reading::TITLE_CASE, Reading::CAPITALS]
        .iter()
        .filter_map(|reading| {
            text_pairs(font, reading)
                .into_iter()
                .find(|t| t.script == script)
        })
        .collect()
}

/// The distance of the text from the kerning of the reference per setting, in
/// thousandths of the em: for the kerning of `font`, or for no kerning at all.
pub(crate) fn error(settings: &[TextPairs], reference: &Font, font: Option<&Font>) -> Vec<f64> {
    let per_mille = 1000.0 / f64::from(reference.metrics.upm);
    settings
        .iter()
        .map(|text| {
            text.share
                .iter()
                .map(|((l, r), share)| {
                    let theirs = kern_value(reference, l, r);
                    let ours = font.map_or(0.0, |f| kern_value(f, l, r));
                    share * (ours - theirs).abs() * per_mille
                })
                .sum()
        })
        .collect()
}

/// `font` kerned again from nothing but its shapes, its hand pairs and the
/// voice that they teach.
fn kern(font: &mut Font) -> Option<()> {
    let run = auto_kern(font, None, None).ok()?;
    for op in &run.ops {
        apply(font, op).ok()?;
    }
    Some(())
}

/// The curve of one designer: the error removed at each of the [`AT`] looks,
/// and how many looks were available.
fn curve(
    blank: &Font,
    reference: &Font,
    script: &str,
    on: On,
    (settings, unkerned): (&[TextPairs], &[f64]),
    other: Option<(&[TextPairs], &[f64])>,
) -> Option<(Vec<f64>, usize, Vec<f64>)> {
    let mut font = blank.clone();
    kern(&mut font)?;
    // The Check ranks pairs on text as a font meets it, in this script alone.
    let texts: Vec<TextPairs> = text_pairs(&font, &Reading::MIXED)
        .into_iter()
        .filter(|t| t.script == script)
        .collect();
    let removed_in = |font: &Font, settings: &[TextPairs], unkerned: &[f64]| -> f64 {
        let ours = error(settings, reference, Some(font));
        100.0
            * ours
                .iter()
                .zip(unkerned)
                .map(|(o, u)| 1.0 - o / u)
                .sum::<f64>()
            / ours.len() as f64
    };
    let removed = |font: &Font| removed_in(font, settings, unkerned);
    let collateral =
        |font: &Font| other.map(|(settings, unkerned)| removed_in(font, settings, unkerned));
    let mut out = vec![removed(&font)];
    let mut beside: Vec<f64> = collateral(&font).into_iter().collect();
    let mut taken = 0;
    // `LOOKS=0` stops at the table that `kern auto` gives: what the classes and
    // the measure do before anyone looks.
    let most = std::env::var("LOOKS")
        .ok()
        .and_then(|l| l.parse::<usize>().ok())
        .unwrap_or(AT[AT.len() - 1]);
    for look in 1..=AT[AT.len() - 1] {
        if look > most {
            out.resize(AT.len(), f64::NAN);
            if other.is_some() {
                beside.resize(AT.len(), f64::NAN);
            }
            break;
        }
        let check = kern_check_in(&font, &texts, 1).ok()?;
        if let Some(p) = check.pairs.first() {
            let truth = kern_value(reference, &p.left, &p.right);
            let members = |side: &str| -> Vec<String> {
                font.groups
                    .get(side)
                    .cloned()
                    .unwrap_or_else(|| vec![side.to_owned()])
            };
            let script_of = |name: &str| font.script_of_glyph(&font.glyphs[name]);
            let within = |name: &str, of: &str| {
                let script = script_of(name);
                script.is_none() || script_of(of).is_none() || script == script_of(of)
            };
            let set_on: Vec<(String, String)> = match on {
                On::Sides => vec![(p.answer.left.clone(), p.answer.right.clone())],
                On::Pair => vec![(p.left.clone(), p.right.clone())],
                On::SidesWithinScript => members(&p.answer.left)
                    .into_iter()
                    .filter(|l| within(l, &p.left))
                    .flat_map(|l| {
                        members(&p.answer.right)
                            .into_iter()
                            .filter(|r| within(r, &p.right))
                            .map(move |r| (l.clone(), r))
                    })
                    .collect(),
            };
            for (left, right) in set_on {
                apply(
                    &mut font,
                    &Op::SetKern {
                        left,
                        right,
                        value: Some(truth),
                        by_hand: true,
                    },
                )
                .ok()?;
            }
            kern(&mut font)?;
            taken = look;
        }
        if AT.contains(&look) {
            out.push(removed(&font));
            beside.extend(collateral(&font));
        }
    }
    Some((out, taken, beside))
}

/// The curves of one font, for each script of which it kerns enough. A face
/// whose curves are all in `done` (face, script) is not run again.
fn read(
    path: &Path,
    chars: &[char],
    done: &std::collections::BTreeSet<(String, String)>,
) -> Vec<Curve> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(imported) = import_ttf(&bytes, 0, Some(chars), None, None) else {
        return Vec::new();
    };
    let reference = imported.font;
    let mut blank = reference.clone();
    blank.kerning.clear();
    blank.hand_kerning.clear();
    blank
        .groups
        .retain(|name, _| !name.starts_with("public.kern"));
    blank.voice = None;
    blank.auto_kerning = None;
    // The scripts of which the font kerns enough, each with its three settings
    // and the error of the unkerned text.
    let mut judged: Vec<(&str, Vec<TextPairs>, Vec<f64>)> = Vec::new();
    for script in text_judge::SCRIPTS {
        let settings = settings(&reference, script);
        if settings.len() != 3 {
            continue;
        }
        let unkerned = error(&settings, &reference, None);
        let kerned_gaps = settings[0]
            .share
            .keys()
            .chain(settings[1].share.keys())
            .chain(settings[2].share.keys())
            .filter(|(l, r)| kern_value(&reference, l, r) != 0.0)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        if kerned_gaps < text_judge::JUDGED_FROM_GAPS
            || unkerned.iter().any(|u| *u < text_judge::JUDGED_FROM_ERROR)
        {
            continue;
        }
        judged.push((script, settings, unkerned));
    }
    let face = format!("{} {}", imported.family, imported.style);
    if judged
        .iter()
        .all(|(script, _, _)| done.contains(&(face.clone(), (*script).to_owned())))
    {
        return Vec::new();
    }
    let within = std::env::var("WITHIN_SCRIPT").is_ok();
    let mut out = Vec::new();
    for (script, settings, unkerned) in &judged {
        let started = std::time::Instant::now();
        let other = judged
            .iter()
            .find(|(s, _, _)| s != script)
            .map(|(_, settings, unkerned)| (settings.as_slice(), unkerned.as_slice()));
        let run = |on: On| {
            curve(
                &blank,
                &reference,
                script,
                on,
                (settings.as_slice(), unkerned.as_slice()),
                other,
            )
        };
        let (Some((sides, on_sides, other_sides)), Some((pair, on_pair, other_pair))) =
            (run(On::Sides), run(On::Pair))
        else {
            continue;
        };
        let within_script = if within {
            run(On::SidesWithinScript)
                .map(|(curve, _, _)| curve)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        out.push(Curve {
            face: face.clone(),
            family: imported.family.clone(),
            script: (*script).to_owned(),
            sides,
            pair,
            within_script,
            other_sides,
            other_pair,
            looks: [on_sides, on_pair],
            seconds: started.elapsed().as_secs_f64(),
        });
    }
    out
}

/// The default sample: text and display faces, serif and sans, upright and
/// italic, light and bold, and every family with Cyrillic kerning. A look
/// kerns the whole font again, so all 122 fonts would take hours.
pub(crate) const SAMPLE: [&str; 30] = [
    "Arial.ttf",
    "Arial Bold.ttf",
    "Arial Italic.ttf",
    "Times New Roman.ttf",
    "Times New Roman Bold.ttf",
    "Times New Roman Italic.ttf",
    "PTSans.ttc",
    "PTSerif.ttc",
    "PTSerifCaption.ttc",
    "Baskerville.ttc",
    "Verdana.ttf",
    "Tahoma.ttf",
    "Georgia.ttf",
    "Helvetica.ttc",
    "HelveticaNeue.ttc",
    "Futura.ttc",
    "GillSans.ttc",
    "Optima.ttc",
    "Palatino.ttc",
    "Didot.ttc",
    "Hoefler Text.ttc",
    "Cochin.ttc",
    "Rockwell.ttc",
    "Seravek.ttc",
    "DIN Condensed Bold.ttf",
    "STIXTwoText.ttf",
    "NewYork.ttf",
    "SFNS.ttf",
    "SFNSRounded.ttf",
    "Charter.ttc",
];

pub(crate) fn system_fonts() -> Vec<PathBuf> {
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

pub fn run(args: &[String]) {
    let (cache, only): (Option<&String>, &[String]) = match args.first() {
        Some(first) if first.ends_with(".json") => (Some(first), &args[1..]),
        _ => (None, args),
    };
    let mut curves: Vec<Curve> = cache
        .filter(|c| Path::new(c.as_str()).exists())
        .map(|c| serde_json::from_str(&std::fs::read_to_string(c).unwrap()).unwrap())
        .unwrap_or_default();
    let wanted: Vec<String> = if only.is_empty() {
        SAMPLE.iter().map(|s| (*s).to_owned()).collect()
    } else {
        only.to_vec()
    };
    let fonts: Vec<PathBuf> = system_fonts()
        .into_iter()
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            wanted
                .iter()
                .any(|w| name == w || (!only.is_empty() && name.contains(w.as_str())))
        })
        .collect();
    let mut chars: Vec<char> = ["latin-basic", "cyrillic-basic"]
        .iter()
        .flat_map(|t| template::builtin(t).unwrap().glyphs)
        .flat_map(|g| g.unicodes)
        .filter(|c| judged(*c))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    // What the cache already holds, unless `AGAIN=1` asks to run it again.
    let done: std::collections::BTreeSet<(String, String)> = if std::env::var("AGAIN").is_ok() {
        std::collections::BTreeSet::new()
    } else {
        curves
            .iter()
            .filter(|c| c.sides.len() == AT.len() && c.pair.len() == AT.len())
            .map(|c| (c.face.clone(), c.script.clone()))
            .collect()
    };
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let read_now = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(path) = fonts.get(i) else { break };
                    let found = read(path, &chars, &done);
                    for c in &found {
                        eprintln!(
                            "{:<34} {:<8} sides {:?} ({} looks)  pair {:?} ({} looks)  sides within the script {:?}  [{:.0}s]",
                            c.face,
                            c.script,
                            c.sides.iter().map(|v| v.round()).collect::<Vec<_>>(),
                            c.looks[0],
                            c.pair.iter().map(|v| v.round()).collect::<Vec<_>>(),
                            c.looks[1],
                            c.within_script
                                .iter()
                                .map(|v| v.round())
                                .collect::<Vec<_>>(),
                            c.seconds
                        );
                    }
                    read_now.lock().unwrap().extend(found);
                }
            });
        }
    });
    for mut c in read_now.into_inner().unwrap() {
        if let Some(have) = curves
            .iter()
            .find(|have| have.face == c.face && have.script == c.script)
            && c.within_script.is_empty()
        {
            c.within_script.clone_from(&have.within_script);
        }
        curves.retain(|have| !(have.face == c.face && have.script == c.script));
        curves.push(c);
    }
    curves.sort_by(|a, b| (&a.script, &a.face).cmp(&(&b.script, &b.face)));
    if let Some(cache) = cache {
        std::fs::write(cache, serde_json::to_string_pretty(&curves).unwrap()).unwrap();
    }
    let mut by_script: BTreeMap<&str, Vec<&Curve>> = BTreeMap::new();
    for c in &curves {
        by_script.entry(c.script.as_str()).or_default().push(c);
    }
    for (script, rows) in by_script {
        let mut families: Vec<&str> = rows.iter().map(|c| c.family.as_str()).collect();
        families.sort_unstable();
        families.dedup();
        println!(
            "== {script}: {} fonts in {} families; text error removed (the three settings in equal parts), median [worst font]",
            rows.len(),
            families.len()
        );
        for (label, of) in [
            ("answers on the sides", 0usize),
            ("answers on this pair only", 1),
            ("sides, within the script", 2),
        ] {
            let mut line = format!("  {label:<26}");
            for (i, at) in AT.iter().enumerate() {
                let mut v: Vec<f64> = rows
                    .iter()
                    .filter_map(|c| match of {
                        0 => c.sides.get(i),
                        1 => c.pair.get(i),
                        _ => c.within_script.get(i),
                    })
                    .copied()
                    .collect();
                if v.is_empty() {
                    continue;
                }
                let worst = v.iter().copied().fold(f64::INFINITY, f64::min);
                line += &format!("  {at:>2} looks {:>5.1}% [{worst:>6.1}%]", median(&mut v));
            }
            println!("{line}");
        }
        // What the same looks did to the other script of the fonts.
        let both: Vec<&&Curve> = rows
            .iter()
            .filter(|c| c.other_sides.len() == AT.len() && c.other_pair.len() == AT.len())
            .collect();
        if !both.is_empty() {
            for (label, on_sides) in [("on the sides", true), ("on this pair only", false)] {
                let mut line = format!(
                    "  the other script of {} fonts, answers {label:<18}",
                    both.len()
                );
                for (i, at) in AT.iter().enumerate() {
                    let mut v: Vec<f64> = both
                        .iter()
                        .map(|c| {
                            if on_sides {
                                c.other_sides[i]
                            } else {
                                c.other_pair[i]
                            }
                        })
                        .collect();
                    let worst = v.iter().copied().fold(f64::INFINITY, f64::min);
                    line += &format!("  {at:>2} looks {:>5.1}% [{worst:>6.1}%]", median(&mut v));
                }
                println!("{line}");
            }
        }
        for (label, of) in [("the sides", 0usize), ("the sides within the script", 2)] {
            for at in [2usize, 3, 4] {
                let value = |c: &Curve| -> Option<f64> {
                    if of == 0 {
                        c.sides.get(at).copied()
                    } else {
                        c.within_script.get(at).copied()
                    }
                };
                let ahead = rows
                    .iter()
                    .filter(|c| value(c).is_some_and(|v| v > c.pair[at] + 0.5))
                    .count();
                let behind = rows
                    .iter()
                    .filter(|c| value(c).is_some_and(|v| v < c.pair[at] - 0.5))
                    .count();
                println!(
                    "  after {} looks {label} are ahead of the pair alone in {ahead} fonts and behind in {behind}",
                    AT[at]
                );
            }
        }
    }
}
