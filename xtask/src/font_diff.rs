//! `cargo xtask font-diff <a> <b>`: which glyphs of two loveletter fonts
//! differ, and in which of their fields. Proving that two ways to a font
//! end the same (a replay with a step merged or not, a stamp read or not)
//! is the strongest test a change can have, and comparing two copies with
//! `diff -rq` and a filter for `.loveletter` misled twice on 2026-11-23: a
//! file removed by a redraw read as a difference, and 903 files differed
//! only in the tuning note of each joined form's record, with the same
//! points. The fonts are read through the CLI (`glyph show --all`), so the
//! glyphs compare as the tool holds them, and this crate stays free of the
//! font crates.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Fields that say what a glyph was drawn from or who edited it, rather
/// than what it is: a difference only there is reported apart.
const RECORDS: &[&str] = &["joins_drawn_from", "join_form_by_hand", "ligature_by_hand"];

/// Every glyph of the font at `font`, by name, as `glyph show --all` gives it.
fn glyphs(root: &Path, font: &Path) -> Result<BTreeMap<String, Value>> {
    let out = Command::new("cargo")
        .current_dir(root)
        .args([
            "run",
            "-q",
            "--release",
            "-p",
            "loveletter-cli",
            "--",
            "--font",
        ])
        .arg(font)
        .args(["glyph", "show", "--all"])
        .output()
        .context("run the CLI")?;
    let reply: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("read what the CLI said of {}", font.display()))?;
    if reply["ok"] != true {
        bail!(
            "the CLI could not read {}: {}",
            font.display(),
            reply["error"]
        );
    }
    let list = reply["result"]["glyphs"]
        .as_array()
        .context("`glyph show --all` names no glyphs")?;
    Ok(list
        .iter()
        .filter_map(|g| Some((g["glyph"]["name"].as_str()?.to_owned(), g["glyph"].clone())))
        .collect())
}

/// The fields in which two glyphs differ, by name.
fn fields_that_differ(a: &Value, b: &Value) -> Vec<String> {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return vec!["the whole glyph".into()];
    };
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .map(String::clone)
        .collect()
}

pub fn font_diff(root: &Path, a: &Path, b: &Path, most: usize) -> Result<()> {
    let (left, right) = (glyphs(root, a)?, glyphs(root, b)?);
    let only = |x: &BTreeMap<String, Value>, y: &BTreeMap<String, Value>| -> Vec<String> {
        x.keys().filter(|k| !y.contains_key(*k)).cloned().collect()
    };
    let (only_a, only_b) = (only(&left, &right), only(&right, &left));
    let mut drawing: Vec<(String, Vec<String>)> = Vec::new();
    let mut records: Vec<(String, Vec<String>)> = Vec::new();
    for (name, glyph) in &left {
        let Some(other) = right.get(name) else {
            continue;
        };
        let fields = fields_that_differ(glyph, other);
        if fields.is_empty() {
            continue;
        }
        if fields.iter().all(|f| RECORDS.contains(&f.as_str())) {
            records.push((name.clone(), fields));
        } else {
            drawing.push((name.clone(), fields));
        }
    }
    let same = left.len() - only_a.len() - drawing.len() - records.len();
    println!(
        "font-diff: {} glyphs in {}, {} in {}; {same} the same",
        left.len(),
        a.display(),
        right.len(),
        b.display()
    );
    let list = |title: &str, names: &[String]| {
        if !names.is_empty() {
            let shown: Vec<&str> = names.iter().take(most).map(String::as_str).collect();
            let more = names.len().saturating_sub(most);
            let tail = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            println!("{title} ({}): {}{tail}", names.len(), shown.join(", "));
        }
    };
    list("only in the first", &only_a);
    list("only in the second", &only_b);
    for (title, rows) in [
        ("differ in what they are", &drawing),
        ("differ only in their records", &records),
    ] {
        if rows.is_empty() {
            continue;
        }
        println!("{title} ({}):", rows.len());
        for (name, fields) in rows.iter().take(most) {
            println!("  {name}: {}", fields.join(", "));
        }
        if rows.len() > most {
            println!("  and {} more", rows.len() - most);
        }
    }
    if only_a.is_empty() && only_b.is_empty() && drawing.is_empty() {
        println!("font-diff: the two fonts hold the same glyphs");
        Ok(())
    } else {
        bail!("the two fonts differ (listed above)")
    }
}
