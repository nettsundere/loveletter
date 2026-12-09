//! The lab for studying how faithfully the measure kerns each font: one
//! shipping font, its own outlines, and the measure's kerns beside the
//! font's kerns, broken down by the kind of pair. Run in release:
//! `cargo run --release -p loveletter-compile --example kern_fidelity_lab -- "/System/Library/Fonts/Supplemental/Times New Roman.ttf" [knob=value …]`.
//!
//! `-- --tune [cache.json]` is the other lab. It reads every system font's
//! text (see `tests/text_judge`). For each kind of pair, it finds the share
//! and deadband that would leave the least of its error. It fits them on
//! half the fonts and checks them on the other half. With a cache path, the
//! fonts are read once and kept.
//!
//! `-- --ligatures` reads from the fonts' own tables how they kern `ﬁ` and
//! `ﬂ` (see `ligatures`).
//!
//! `-- --looks [cache.json] [font …]` simulates a designer. It reports how
//! much of the text's error is removed after 0, 5, 10, 20 and 40 looks at
//! the Kerning Check. Each look is answered with the font's own value (see
//! `designer`).
//!
//! `-- --figures [knob=value,… …]` checks how the figures of text are
//! kerned, with tabular and proportional figures apart (see `figures`).
//!
//! `-- --learning [cache.json] [font …]` compares ways of fitting the voice
//! from answers: the Check's way, a person who corrects the worst pair
//! first, and one exception alone (see `learning`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;

mod designer;
mod figures;
mod learning;
mod ligatures;
#[allow(dead_code)]
#[path = "../../tests/text_judge/mod.rs"]
mod text_judge;
mod tuning;

use loveletter_compile::import_ttf;
use loveletter_font::{
    KernModel, configuration, fit_voice_with, hand_pair_values, kern_pairs_with, template,
};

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

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a font path, or --tune");
    if path == "--tune" {
        tuning::run(args.next().as_deref());
        return;
    }
    if path == "--ligatures" {
        ligatures::run();
        return;
    }
    if path == "--looks" {
        designer::run(&args.collect::<Vec<_>>());
        return;
    }
    if path == "--figures" {
        figures::run(&args.collect::<Vec<_>>());
        return;
    }
    if path == "--learning" {
        learning::run(&args.collect::<Vec<_>>());
        return;
    }
    let mut model = KernModel::default();
    let mut plain_voice = false;
    for arg in args {
        if arg == "--plain" {
            plain_voice = true;
        } else if let Some((name, value)) = arg.split_once('=') {
            assert!(
                model.set_knob(name, value.parse().unwrap()),
                "no knob {name}"
            );
        }
    }
    let mut chars: Vec<char> = ["latin-basic", "cyrillic-basic"]
        .iter()
        .flat_map(|t| template::builtin(t).unwrap().glyphs)
        .flat_map(|g| g.unicodes)
        .filter(|c| judged(*c))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let bytes = std::fs::read(&path).unwrap();
    let imported = import_ttf(&bytes, 0, Some(&chars), None, None).unwrap();
    let font = imported.font;
    let scale = f64::from(font.metrics.upm) / 1000.0;
    let hand = hand_pair_values(&font);
    let (fit, test): (Vec<_>, Vec<_>) = hand
        .iter()
        .cloned()
        .partition(|(l, r, _)| fnv(&format!("{l} {r}")).is_multiple_of(10));
    let voice = if plain_voice {
        loveletter_font::Voice::default()
    } else {
        fit_voice_with(&model, &font, &fit, None).unwrap().voice
    };
    let model = model.voiced(&voice);
    println!(
        "{} {}: {} pairs, voice {:?}",
        imported.family,
        imported.style,
        hand.len(),
        voice
    );
    if let Ok(probe) = std::env::var("PULLS") {
        let pairs: Vec<(String, String)> = probe
            .split(',')
            .map(|p| {
                let (l, r) = p.split_once(' ').unwrap();
                (l.to_owned(), r.to_owned())
            })
            .collect();
        let pulls = loveletter_font::pull_pairs(&model, &font, &pairs, None).unwrap();
        let mut line = String::new();
        for ((l, r), pull) in pairs.iter().zip(&pulls) {
            let theirs = hand
                .iter()
                .find(|(a, b, _)| a == l && b == r)
                .map_or(0.0, |(_, _, v)| *v / scale);
            let pull = pull.map_or(0.0, |(_, p)| p / scale);
            line += &format!(
                " {l}·{r} {theirs:.0}/{pull:.0}={:.2}",
                if pull > 0.0 { -theirs / pull } else { 0.0 }
            );
        }
        println!(
            "{:<28}{line}",
            format!("{} {}", imported.family, imported.style)
        );
        return;
    }
    if let Ok(probe) = std::env::var("PROBE") {
        for pair in probe.split(',') {
            let (l, r) = pair.split_once(' ').unwrap();
            let theirs = hand
                .iter()
                .find(|(a, b, _)| a == l && b == r)
                .map(|(_, _, v)| *v);
            let ours =
                kern_pairs_with(&model, &font, &[(l.to_owned(), r.to_owned())], None).unwrap();
            println!("{l} {r}: ours {:?} theirs {theirs:?}", ours[0]);
        }
        return;
    }
    let pairs: Vec<(String, String)> = test
        .iter()
        .map(|(l, r, _)| (l.clone(), r.clone()))
        .collect();
    let ours = kern_pairs_with(&model, &font, &pairs, None).unwrap();
    // Kerned pairs by configuration: count, within, missed (ours 0), median ratio.
    let mut by: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    let mut examples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ((l, r, theirs), ours) in test.iter().zip(&ours) {
        let key = configuration(&font, l, r)
            .unwrap()
            .unwrap_or_else(|| "never".into());
        let (t, o) = (*theirs / scale, ours.unwrap_or(0.0) / scale);
        if (o - t).abs() > (0.4 * t.abs()).max(25.0) {
            examples
                .entry(key.clone())
                .or_default()
                .push(format!("{l} {r}:{o:.0}/{t:.0}"));
        }
        by.entry(key).or_default().push((t, o));
    }
    if std::env::var("OFF").is_ok() {
        for (key, rows) in &examples {
            println!(
                "off {key}: {}",
                rows.iter().take(40).cloned().collect::<Vec<_>>().join("  ")
            );
        }
    }
    println!("-- pairs the font kerns (theirs, ours at 1000 upm)");
    let (mut all, mut all_within) = (0, 0);
    for (key, rows) in &by {
        let within = rows
            .iter()
            .filter(|(t, o)| (o - t).abs() <= (0.4 * t.abs()).max(25.0))
            .count();
        let missed = rows
            .iter()
            .filter(|(t, o)| *o == 0.0 && t.abs() >= 30.0)
            .count();
        let mut ts: Vec<f64> = rows.iter().map(|(t, _)| *t).collect();
        let mut os: Vec<f64> = rows.iter().map(|(_, o)| *o).collect();
        ts.sort_by(f64::total_cmp);
        os.sort_by(f64::total_cmp);
        all += rows.len();
        all_within += within;
        println!(
            "{key:<28} n {:>4} within {:>4} missed {:>4} median theirs {:>6.0} ours {:>6.0}",
            rows.len(),
            within,
            missed,
            ts[ts.len() / 2],
            os[os.len() / 2]
        );
    }
    println!(
        "within {all_within}/{all} = {:.1}%",
        100.0 * all_within as f64 / all.max(1) as f64
    );
    // False kerns by configuration.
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
        .filter(|(l, r)| loveletter_compile::same_script(&font, l, r))
        .filter(|(l, r)| fnv(&format!("{l} {r}")).is_multiple_of(4))
        .map(|(l, r)| ((*l).clone(), (*r).clone()))
        .collect();
    let ours_alone = kern_pairs_with(&model, &font, &alone, None).unwrap();
    let mut falses: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
    let mut total_false = 0;
    for ((l, r), o) in alone.iter().zip(&ours_alone) {
        if let Some(v) = o
            && v.abs() >= 25.0 * scale
        {
            total_false += 1;
            let key = configuration(&font, l, r)
                .unwrap()
                .unwrap_or_else(|| "never".into());
            falses
                .entry(key)
                .or_default()
                .push((format!("{l} {r}"), v / scale));
        }
    }
    println!(
        "-- false kerns {total_false}/{} = {:.1}%",
        alone.len(),
        100.0 * total_false as f64 / alone.len().max(1) as f64
    );
    // Where it matters: the pairs that stand together in words.
    if let Ok(words) = loveletter_font::word_pairs(&font, &[]) {
        let occurs = |l: &str, r: &str| words.weight.contains_key(&(l.to_owned(), r.to_owned()));
        let letters = |l: &str, r: &str| {
            [l, r].iter().all(|n| {
                font.glyphs[*n]
                    .unicodes
                    .first()
                    .is_some_and(|c| c.is_alphabetic())
            })
        };
        let (mut seen, mut seen_false, mut unseen, mut unseen_false) = (0, 0, 0, 0);
        for ((l, r), o) in alone.iter().zip(&ours_alone) {
            if !letters(l, r) {
                continue;
            }
            let is_false = o.is_some_and(|v| v.abs() >= 25.0 * scale);
            if occurs(l, r) {
                seen += 1;
                seen_false += usize::from(is_false);
                if is_false && std::env::var("SEEN").is_ok() {
                    print!("{l} {r}:{:.0}  ", o.unwrap_or(0.0) / scale);
                }
            } else {
                unseen += 1;
                unseen_false += usize::from(is_false);
            }
        }
        let (mut kerned_seen, mut kerned_unseen) = (0, 0);
        for (l, r, v) in &hand {
            if letters(l, r) && v.abs() >= 30.0 * scale {
                if occurs(l, r) {
                    kerned_seen += 1;
                } else {
                    kerned_unseen += 1;
                }
            }
        }
        println!(
            "-- letter pairs in words: false {seen_false}/{seen} = {:.1}%; never in words: false {unseen_false}/{unseen} = {:.1}%; the font's big kerns: {kerned_seen} in words, {kerned_unseen} never",
            100.0 * seen_false as f64 / f64::from(seen.max(1)),
            100.0 * unseen_false as f64 / f64::from(unseen.max(1)),
        );
    }
    // Our prediction for pairs that the font kerns, against pairs that it
    // leaves alone, within the glyphs that its own table names, by size of
    // prediction.
    let named: std::collections::HashSet<&str> = hand
        .iter()
        .flat_map(|(l, r, _)| [l.as_str(), r.as_str()])
        .collect();
    let mut buckets = [[0usize; 2]; 8];
    let bucket = |v: f64| ((v.abs() / scale / 15.0) as usize).min(7);
    for ((l, r, theirs), o) in test.iter().zip(&ours) {
        if theirs.abs() >= 15.0 * scale {
            buckets[bucket(o.unwrap_or(0.0))][0] += 1;
        }
        let _ = (l, r);
    }
    let mut alone_named = 0;
    let mut false_named = 0;
    for ((l, r), o) in alone.iter().zip(&ours_alone) {
        if named.contains(l.as_str()) && named.contains(r.as_str()) {
            alone_named += 1;
            let v = o.unwrap_or(0.0);
            buckets[bucket(v)][1] += 1;
            if v.abs() >= 25.0 * scale {
                false_named += 1;
            }
        }
    }
    println!(
        "-- within the table's own glyphs: false kerns {false_named}/{alone_named} = {:.1}%",
        100.0 * false_named as f64 / alone_named.max(1) as f64
    );
    for (i, [k, a]) in buckets.iter().enumerate() {
        println!("|ours| {:>3}..: kerned {k:>4}  alone {a:>5}", i * 15);
    }
    if std::env::var("BRIEF").is_ok() {
        return;
    }
    for (key, rows) in &falses {
        let mut vs: Vec<f64> = rows.iter().map(|(_, v)| *v).collect();
        vs.sort_by(f64::total_cmp);
        let sample: Vec<String> = rows
            .iter()
            .take(8)
            .map(|(p, v)| format!("{p}:{v:.0}"))
            .collect();
        println!(
            "{key:<28} n {:>5} median {:>6.0}  {}",
            rows.len(),
            vs[vs.len() / 2],
            sample.join("  ")
        );
    }
}
