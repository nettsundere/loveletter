//! The lab that fits the kerning constants. It runs `kern auto` under a model
//! on the Latin and Cyrillic templates, and compares the result with what
//! fifteen shipping fonts kern on the same pairs (the fixture of the CLI
//! tests, numbers only). It fits on one half of the pairs and scores on the
//! other half. Run it in release: `cargo run --release -p loveletter-font
//! --example kerning_fit -- serif_reach=1.0` or `--sweep=close_weight=0,0.2,0.4`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;

use loveletter_font::{
    Font, KernModel, Metrics, Op, SpacingRule, apply, auto_kern_with, derive_all_op, layout_text,
    measure_font, sidebearings_for, template,
};
use serde_json::Value;

const JUDGED: &[&str] = &[
    "AV", "VA", "AT", "AY", "To", "Ty", "LT", "Yo", "Va", "Wa", "P.", "F,", "r.", "y.", "T,", "То",
    "Го", "Ту", "Гу", "уд", "од", "ду", "Ад", "Ла", "ЛА",
];

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn script_of(c: char) -> Option<&'static str> {
    if ('\u{400}'..='\u{4ff}').contains(&c) {
        Some("cyrillic")
    } else if c.is_alphabetic() {
        Some("latin")
    } else {
        None
    }
}

struct Row {
    pair: String,
    reference: f64,
    left_alone: bool,
    held_out: bool,
}

fn set(m: &mut KernModel, name: &str, v: f64) {
    assert!(m.set_knob(name, v), "no knob named {name}");
}

fn prepare() -> loveletter_font::Result<(Font, Vec<Row>)> {
    let latin = template::builtin("latin-basic")?;
    let mut font = Font::from_template("Lab", "Regular", Metrics::default(), Some(&latin))?;
    template::builtin("cyrillic-basic")?.seed(&mut font)?;
    let derive = derive_all_op(&font)?;
    apply(&mut font, &derive)?;
    let rule = SpacingRule::default();
    let names: Vec<String> = font.ordered_glyphs().map(|g| g.name.clone()).collect();
    for name in names {
        let g = font.glyph(&name)?;
        if let Some((left, right)) = sidebearings_for(&font, g, &rule)? {
            apply(
                &mut font,
                &Op::SetSidebearings {
                    glyph: name,
                    left: Some(left),
                    right: Some(right),
                },
            )?;
        }
    }
    let stem = measure_font(&font)?.vertical_stem.mean.unwrap_or(80.0);
    let data: Value = serde_json::from_str(include_str!(
        "../../loveletter-cli/tests/data/kern_reference.json"
    ))
    .unwrap();
    let faces = data["faces"].as_array().unwrap();
    let mut rows = Vec::new();
    for (pair, values) in data["pairs"].as_object().unwrap() {
        let scripts: Vec<&str> = pair.chars().filter_map(script_of).collect();
        let mut refs: Vec<f64> = values
            .as_array()
            .unwrap()
            .iter()
            .zip(faces)
            .filter(|(_, face)| {
                let kerns = face["kerns"].as_array().unwrap();
                scripts.iter().all(|s| kerns.contains(&Value::from(*s)))
            })
            .filter_map(|(v, face)| Some(v.as_f64()? * stem / face["stem_em"].as_f64().unwrap()))
            .collect();
        if refs.len() < 3 {
            continue;
        }
        refs.sort_by(f64::total_cmp);
        let n = refs.len();
        let median = if n % 2 == 1 {
            refs[n / 2]
        } else {
            (refs[n / 2 - 1] + refs[n / 2]) / 2.0
        };
        rows.push(Row {
            pair: pair.clone(),
            reference: median,
            left_alone: refs.iter().filter(|v| **v == 0.0).count() * 5 >= refs.len() * 4,
            held_out: fnv(pair) % 2 == 1,
        });
    }
    Ok((font, rows))
}

fn within(reference: f64, ours: f64) -> bool {
    (ours - reference).abs() <= (0.4 * reference.abs()).max(25.0)
}

struct Score {
    kerned: usize,
    within: usize,
    wrong: Vec<String>,
    zeros: usize,
    false_kerns: usize,
    ratio: f64,
}

fn score(rows: &[(&Row, f64)]) -> Score {
    let kerned: Vec<&(&Row, f64)> = rows
        .iter()
        .filter(|(r, _)| r.reference.abs() >= 30.0)
        .collect();
    let mut ratios: Vec<f64> = kerned
        .iter()
        .filter(|(_, o)| *o != 0.0)
        .map(|(r, o)| o / r.reference)
        .collect();
    ratios.sort_by(f64::total_cmp);
    Score {
        kerned: kerned.len(),
        within: kerned
            .iter()
            .filter(|(r, o)| within(r.reference, *o))
            .count(),
        wrong: kerned
            .iter()
            .filter(|(r, o)| *o == 0.0 || (*o < 0.0) != (r.reference < 0.0))
            .map(|(r, _)| r.pair.clone())
            .collect(),
        zeros: rows.iter().filter(|(r, _)| r.left_alone).count(),
        false_kerns: rows
            .iter()
            .filter(|(r, o)| r.left_alone && o.abs() > 20.0)
            .count(),
        ratio: ratios.get(ratios.len() / 2).copied().unwrap_or(0.0),
    }
}

fn evaluate(font: &Font, m: &KernModel, rows: &[Row]) -> loveletter_font::Result<String> {
    let auto = auto_kern_with(m, font, None, None)?;
    let mut kerned = font.clone();
    for op in &auto.ops {
        apply(&mut kerned, op)?;
    }
    let mut ours: BTreeMap<&str, f64> = BTreeMap::new();
    for row in rows {
        let laid = layout_text(&kerned, &row.pair);
        if laid.glyphs.len() == 2 {
            ours.insert(&row.pair, laid.glyphs[1].kern);
        }
    }
    let judged: Vec<(&Row, f64)> = rows
        .iter()
        .filter_map(|r| ours.get(r.pair.as_str()).map(|o| (r, *o)))
        .collect();
    let fitted: Vec<(&Row, f64)> = judged
        .iter()
        .filter(|(r, _)| !r.held_out)
        .copied()
        .collect();
    let held: Vec<(&Row, f64)> = judged.iter().filter(|(r, _)| r.held_out).copied().collect();
    let (f, h) = (score(&fitted), score(&held));
    let first: Vec<String> = JUDGED
        .iter()
        .filter_map(|p| {
            let r = rows.iter().find(|r| r.pair == *p)?;
            let o = ours.get(p)?;
            Some(format!(
                "{p}:{:.0}/{:.0}{}",
                o,
                r.reference,
                if within(r.reference, *o) || r.reference.abs() < 10.0 {
                    ""
                } else {
                    "!"
                }
            ))
        })
        .collect();
    Ok(format!(
        "fitted {}/{} ({:.1}%) wrong {:?} false {}/{} ratio {:.2} | held {}/{} ({:.1}%) wrong {:?} false {}/{} ratio {:.2} | pairs {}\n    {}",
        f.within,
        f.kerned,
        100.0 * f.within as f64 / f.kerned.max(1) as f64,
        f.wrong,
        f.false_kerns,
        f.zeros,
        f.ratio,
        h.within,
        h.kerned,
        100.0 * h.within as f64 / h.kerned.max(1) as f64,
        h.wrong,
        h.false_kerns,
        h.zeros,
        h.ratio,
        auto.pairs,
        first.join(" ")
    ))
}

fn main() -> loveletter_font::Result<()> {
    let mut base = KernModel::default();
    let mut sweep: Option<(String, Vec<f64>)> = None;
    for arg in std::env::args().skip(1) {
        if let Some(rest) = arg.strip_prefix("--sweep=") {
            let (name, values) = rest.split_once('=').expect("--sweep=name=v1,v2");
            sweep = Some((
                name.to_owned(),
                values.split(',').map(|v| v.parse().unwrap()).collect(),
            ));
        } else if let Some((name, value)) = arg.split_once('=') {
            set(&mut base, name, value.parse().unwrap());
        }
    }
    let (font, rows) = prepare()?;
    if std::env::var("UNIT").is_ok() {
        println!("unit {:?}", base.in_font(&font, None)?.unit);
        for n in ["l", "i", "n", "H", "I", "pe-cy", "en-cy"] {
            let g = font.glyph(n)?;
            println!(
                "{n}: advance {} sidebearings {:?}",
                g.advance,
                sidebearings_for(&font, g, &SpacingRule::default())?
            );
        }
    }
    match sweep {
        None => println!("{}", evaluate(&font, &base, &rows)?),
        Some((name, values)) => {
            for v in values {
                let mut m = base;
                set(&mut m, &name, v);
                let started = std::time::Instant::now();
                let line = evaluate(&font, &m, &rows)?;
                println!(
                    "{name}={v}: {line}  [{:.1}s]",
                    started.elapsed().as_secs_f64()
                );
            }
        }
    }
    Ok(())
}
