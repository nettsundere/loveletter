//! Which way of learning the voice serves the person best. As in `designer`,
//! each shipped font stands in for its own designer and answers with its own
//! values. The lab tries each way of learning (see `VoiceLearning`):
//!
//! - the Check: the pair that the Kerning Check asks about first, answered on
//!   the sides that it names (what `designer` runs);
//! - the worst first: the pair whose kern looks wrong most in text (how
//!   often text sets the pair × how far its kern is from the font's), set on
//!   the pair alone. This is a person correcting what they see;
//! - one exception: that worst pair alone, and what learning from it does
//!   to the rest of the text (every gap except the pair's own). The first
//!   pair that a person kerns by hand is often the measure's one mistake,
//!   not a sign of their taste.
//!
//! `-- --learning [cache.json] [font …]`: the fonts whose path contains one
//! of the names, or the default sample (`designer::SAMPLE`). `RULES=a,b`
//! runs only the named ways of learning.
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use loveletter_compile::import_ttf;
use loveletter_font::{
    Font, KernModel, Op, Reading, TextPairs, VoiceLearning, apply, auto_kern_with,
    effective_voice_learned, kern_check_in, kern_value, template, text_pairs,
};
use serde::{Deserialize, Serialize};

use crate::designer::{SAMPLE, error, judged, settings, system_fonts};
use crate::text_judge;

/// The numbers of looks at which the curves are read.
const AT: [usize; 5] = [0, 5, 10, 20, 40];

/// The ways of learning compared, by name.
fn rules() -> Vec<(&'static str, VoiceLearning)> {
    let text = |prior: f64| VoiceLearning {
        by_text: true,
        prior,
        ratio_most: 0.0,
        huber: 0.0,
    };
    let all = vec![
        (
            "never",
            VoiceLearning {
                prior: 1e12,
                ..VoiceLearning::COUNTED
            },
        ),
        ("counted3", VoiceLearning::COUNTED),
        (
            "counted10",
            VoiceLearning {
                prior: 10.0,
                ..VoiceLearning::COUNTED
            },
        ),
        ("text0.02", text(0.02)),
        ("text0.05", text(0.05)),
        ("text0.1", text(0.1)),
        ("text0.2", text(0.2)),
        (
            "text0.05cap2",
            VoiceLearning {
                ratio_most: 2.0,
                ..text(0.05)
            },
        ),
        (
            "text0.05huber",
            VoiceLearning {
                huber: 0.5,
                ..text(0.05)
            },
        ),
        (
            "text0.05huber0.25",
            VoiceLearning {
                huber: 0.25,
                ..text(0.05)
            },
        ),
        (
            "text0.1huber",
            VoiceLearning {
                huber: 0.5,
                ..text(0.1)
            },
        ),
        (
            "text0.2huber",
            VoiceLearning {
                huber: 0.5,
                ..text(0.2)
            },
        ),
        (
            "text0.1cap2huber",
            VoiceLearning {
                ratio_most: 2.0,
                huber: 0.5,
                ..text(0.1)
            },
        ),
        (
            "counted10huber",
            VoiceLearning {
                prior: 10.0,
                huber: 0.5,
                ..VoiceLearning::COUNTED
            },
        ),
        (
            "counted3huber",
            VoiceLearning {
                huber: 0.5,
                ..VoiceLearning::COUNTED
            },
        ),
    ];
    match std::env::var("RULES") {
        Ok(names) => {
            let names: Vec<&str> = names.split(',').collect();
            all.into_iter().filter(|(n, _)| names.contains(n)).collect()
        }
        Err(_) => all,
    }
}

/// One font, one script, one way of learning.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Run {
    face: String,
    family: String,
    script: String,
    rule: String,
    /// Error removed (percent, the three settings in equal parts) at each
    /// of [`AT`] looks: the Check answered on the sides, and the worst
    /// first answered on the pair.
    check: Vec<f64>,
    worst: Vec<f64>,
    /// The error in the rest of the text (every gap except the answered
    /// pair's), in thousandths of the em (the mean over the settings),
    /// before and after one exception was answered.
    exception: [f64; 2],
    seconds: f64,
}

/// `font` kerned again from its shapes, its hand pairs and the voice that
/// `learning` learns from them.
fn kern(font: &mut Font, learning: &VoiceLearning) -> Option<()> {
    let (voice, _) = effective_voice_learned(font, learning).ok()?;
    let model = KernModel::default().voiced(&voice);
    let run = auto_kern_with(&model, font, None, None).ok()?;
    for op in &run.ops {
        apply(font, op).ok()?;
    }
    Some(())
}

fn set_by_hand(font: &mut Font, left: &str, right: &str, value: f64) -> Option<()> {
    apply(
        font,
        &Op::SetKern {
            left: left.to_owned(),
            right: right.to_owned(),
            value: Some(value),
            by_hand: true,
        },
    )
    .ok()
    .map(|_| ())
}

fn removed(settings: &[TextPairs], unkerned: &[f64], reference: &Font, font: &Font) -> f64 {
    let ours = error(settings, reference, Some(font));
    100.0
        * ours
            .iter()
            .zip(unkerned)
            .map(|(o, u)| 1.0 - o / u)
            .sum::<f64>()
        / ours.len() as f64
}

/// The settings' text without one pair: what one answer did to the rest.
fn without(settings: &[TextPairs], pair: &(String, String)) -> Vec<TextPairs> {
    settings
        .iter()
        .map(|t| {
            let mut t = t.clone();
            t.share.remove(pair);
            t
        })
        .collect()
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

/// The curve of the Check, answered on the sides that it names.
fn check_curve(
    blank: &Font,
    reference: &Font,
    script: &str,
    learning: &VoiceLearning,
    (settings, unkerned): (&[TextPairs], &[f64]),
) -> Option<Vec<f64>> {
    let mut font = blank.clone();
    kern(&mut font, learning)?;
    let texts: Vec<TextPairs> = text_pairs(&font, &Reading::MIXED)
        .into_iter()
        .filter(|t| t.script == script)
        .collect();
    let mut out = vec![removed(settings, unkerned, reference, &font)];
    for look in 1..=AT[AT.len() - 1] {
        let check = kern_check_in(&font, &texts, 1).ok()?;
        if let Some(p) = check.pairs.first() {
            let truth = kern_value(reference, &p.left, &p.right);
            set_by_hand(&mut font, &p.answer.left, &p.answer.right, truth)?;
            kern(&mut font, learning)?;
        }
        if AT.contains(&look) {
            out.push(removed(settings, unkerned, reference, &font));
        }
    }
    Some(out)
}

/// The curve of the worst first, answered on the pair alone, and the rest
/// of the text before and after the first answer.
fn worst_curve(
    blank: &Font,
    reference: &Font,
    script: &str,
    learning: &VoiceLearning,
    (settings, unkerned): (&[TextPairs], &[f64]),
) -> Option<(Vec<f64>, [f64; 2])> {
    let mut font = blank.clone();
    kern(&mut font, learning)?;
    // The pairs that text sets, with how often each appears: the candidates
    // that a person sees.
    let texts = text_pairs(&font, &Reading::MIXED);
    let text = texts.iter().find(|t| t.script == script)?;
    let mark = |name: &str| {
        font.glyphs.get(name).is_some_and(|g| {
            !g.unicodes.is_empty() && g.unicodes.iter().all(|c| !c.is_alphabetic())
        })
    };
    let candidates: Vec<(&(String, String), f64)> = text
        .share
        .iter()
        .filter(|((l, r), _)| !(mark(l) && mark(r)))
        .map(|(pair, share)| (pair, *share))
        .collect();
    let mut answered: HashSet<&(String, String)> = HashSet::new();
    let mut out = vec![removed(settings, unkerned, reference, &font)];
    let mut exception = [f64::NAN; 2];
    for look in 1..=AT[AT.len() - 1] {
        let pick = candidates
            .iter()
            .filter(|(pair, _)| !answered.contains(pair))
            .map(|(pair, share)| {
                let off = (kern_value(&font, &pair.0, &pair.1)
                    - kern_value(reference, &pair.0, &pair.1))
                .abs();
                (*pair, share * off)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, seen)| *seen > 0.0)
            .map(|(pair, _)| pair);
        if let Some(pair) = pick {
            let rest = (look == 1).then(|| without(settings, pair));
            if let Some(rest) = &rest {
                exception[0] = mean(&error(rest, reference, Some(&font)));
            }
            let truth = kern_value(reference, &pair.0, &pair.1);
            set_by_hand(&mut font, &pair.0, &pair.1, truth)?;
            kern(&mut font, learning)?;
            if let Some(rest) = &rest {
                exception[1] = mean(&error(rest, reference, Some(&font)));
            }
            answered.insert(pair);
        }
        if AT.contains(&look) {
            out.push(removed(settings, unkerned, reference, &font));
        }
    }
    Some((out, exception))
}

/// Every way of learning on one font, for each script that it kerns enough
/// of. A (face, script, rule) in `done` is not run again.
fn read(path: &Path, chars: &[char], done: &BTreeSet<(String, String, String)>) -> Vec<Run> {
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
    let face = format!("{} {}", imported.family, imported.style);
    let mut out = Vec::new();
    for script in text_judge::SCRIPTS {
        let settings = settings(&reference, script);
        if settings.len() != 3 {
            continue;
        }
        let unkerned = error(&settings, &reference, None);
        let kerned_gaps = settings
            .iter()
            .flat_map(|t| t.share.keys())
            .filter(|(l, r)| kern_value(&reference, l, r) != 0.0)
            .collect::<BTreeSet<_>>()
            .len();
        if kerned_gaps < text_judge::JUDGED_FROM_GAPS
            || unkerned.iter().any(|u| *u < text_judge::JUDGED_FROM_ERROR)
        {
            continue;
        }
        for (rule, learning) in rules() {
            if done.contains(&(face.clone(), script.to_owned(), rule.to_owned())) {
                continue;
            }
            let started = std::time::Instant::now();
            let text = (settings.as_slice(), unkerned.as_slice());
            let (Some(check), Some((worst, exception))) = (
                check_curve(&blank, &reference, script, &learning, text),
                worst_curve(&blank, &reference, script, &learning, text),
            ) else {
                continue;
            };
            let run = Run {
                face: face.clone(),
                family: imported.family.clone(),
                script: script.to_owned(),
                rule: rule.to_owned(),
                check,
                worst,
                exception,
                seconds: started.elapsed().as_secs_f64(),
            };
            eprintln!(
                "{:<34} {:<8} {:<14} check {:?}  worst {:?}  rest {:.3} -> {:.3}  [{:.0}s]",
                run.face,
                run.script,
                run.rule,
                run.check.iter().map(|v| v.round()).collect::<Vec<_>>(),
                run.worst.iter().map(|v| v.round()).collect::<Vec<_>>(),
                run.exception[0],
                run.exception[1],
                run.seconds
            );
            out.push(run);
        }
    }
    out
}

pub fn run(args: &[String]) {
    let (cache, only): (Option<&String>, &[String]) = match args.first() {
        Some(first) if first.ends_with(".json") => (Some(first), &args[1..]),
        _ => (None, args),
    };
    let mut runs: Vec<Run> = cache
        .filter(|c| Path::new(c.as_str()).exists())
        .map(|c| serde_json::from_str(&std::fs::read_to_string(c).unwrap()).unwrap())
        .unwrap_or_default();
    let wanted: Vec<String> = if only.is_empty() {
        SAMPLE.iter().map(|s| (*s).to_owned()).collect()
    } else {
        only.to_vec()
    };
    let fonts: Vec<std::path::PathBuf> = system_fonts()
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
    let done: BTreeSet<(String, String, String)> = runs
        .iter()
        .map(|r| (r.face.clone(), r.script.clone(), r.rule.clone()))
        .collect();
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
                    read_now.lock().unwrap().extend(found);
                }
            });
        }
    });
    runs.extend(read_now.into_inner().unwrap());
    runs.sort_by(|a, b| (&a.script, &a.rule, &a.face).cmp(&(&b.script, &b.rule, &b.face)));
    if let Some(cache) = cache {
        std::fs::write(cache, serde_json::to_string_pretty(&runs).unwrap()).unwrap();
    }
    report(&runs);
}

fn report(runs: &[Run]) {
    let mut by_script: BTreeMap<&str, Vec<&Run>> = BTreeMap::new();
    for r in runs {
        by_script.entry(r.script.as_str()).or_default().push(r);
    }
    let order: Vec<&str> = rules().iter().map(|(n, _)| *n).collect();
    for (script, rows) in by_script {
        let fonts: BTreeSet<&str> = rows.iter().map(|r| r.face.as_str()).collect();
        println!(
            "== {script}: {} fonts; text error removed, median [worst font], the three settings in equal parts",
            fonts.len()
        );
        for rule in &order {
            let of: Vec<&&Run> = rows.iter().filter(|r| r.rule == *rule).collect();
            if of.is_empty() {
                continue;
            }
            let at = |curve: &dyn Fn(&Run) -> &Vec<f64>, i: usize| -> (f64, f64) {
                let mut v: Vec<f64> = of
                    .iter()
                    .filter_map(|r| curve(r).get(i).copied())
                    .filter(|v| v.is_finite())
                    .collect();
                let worst = v.iter().copied().fold(f64::INFINITY, f64::min);
                (text_judge::median(&mut v), worst)
            };
            let line = |label: &str, curve: &dyn Fn(&Run) -> &Vec<f64>| {
                let mut s = format!("  {rule:<14} {label:<6}");
                for (i, look) in AT.iter().enumerate() {
                    let (m, w) = at(curve, i);
                    s += &format!("  {look:>2}: {m:>5.1}% [{w:>7.1}]");
                }
                println!("{s}");
            };
            line("check", &|r: &Run| &r.check);
            line("worst", &|r: &Run| &r.worst);
            // One exception: the rest of the text, after against before.
            let changes: Vec<f64> = of
                .iter()
                .filter(|r| r.exception.iter().all(|e| e.is_finite()) && r.exception[0] > 0.0)
                .map(|r| 100.0 * (r.exception[1] - r.exception[0]) / r.exception[0])
                .collect();
            let worse = changes.iter().filter(|c| **c > 0.05).count();
            let mut sorted = changes.clone();
            let median = text_judge::median(&mut sorted);
            let most = changes.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            println!(
                "  {rule:<14} one exception: the rest of the text {median:+.2}% (median), worst {most:+.1}%, made worse in {worse} of {} fonts",
                changes.len()
            );
        }
    }
}
