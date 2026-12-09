//! CLI blackbox tests: vertical text.
//!
//! `font vertical on` derives the vertical form of every full-width bracket
//! and mark that has one (「 turned a quarter clockwise, 。 moved to the
//! upper right of its cell). Each form is a part of the glyph that it
//! stands for. The built font carries `vhea`, `vmtx` (every glyph an em
//! down the column from the top of the em box), and a `vert` feature that
//! maps each glyph to its form.
//!
//! `shape --vertical` and `render text --vertical` set a column with the
//! forms. A second `on` changes nothing. Undo and `off` remove every form.
//! On macOS, Core Text sets the column with the forms an em apart.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::tables::gsub::{SingleSubst, SubstitutionSubtables};
use read_fonts::types::{GlyphId, GlyphId16, Tag};
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;
use skrifa::MetadataProvider;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn reply(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str], code: i32) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .code(code);
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert!(v["ok"] == false, "{v}");
    v["error"].clone()
}

/// A font seeded from `template`, as `font new` makes it.
fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            template,
        ],
        &[],
    )
}

/// Undo the latest applied change the way an agent must: named by its id
/// from `history`.
fn undo_latest(font: &Path) -> Value {
    let history = ok(font, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .map(|e| e["id"].to_string())
        .expect("a change to undo");
    ok(font, &["undo", "--id", &id])
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

/// The vertical forms the font holds, by name.
fn vert_forms(font: &Path) -> Vec<String> {
    let mut names: Vec<String> = ok(font, &["glyph", "list"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap().to_owned())
        .filter(|n| n.ends_with(".vert"))
        .collect();
    names.sort();
    names
}

fn history_summaries(font: &Path) -> Vec<String> {
    ok(font, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["summary"].as_str().unwrap().to_owned())
        .collect()
}

fn build(font: &Path, dir: &Path) -> Vec<u8> {
    let ttf = dir.join("demo.ttf");
    ok(font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    std::fs::read(ttf).unwrap()
}

/// The glyph the built font's `vert` feature substitutes for `c`, by name,
/// read straight off GSUB.
fn vert_mapping(font: &FontRef, c: char) -> Option<String> {
    let gid = font.charmap().map(c)?;
    let gid16 = GlyphId16::new(u16::try_from(gid.to_u32()).unwrap());
    let gsub = font.gsub().unwrap();
    let features = gsub.feature_list().unwrap();
    let lookups = gsub.lookup_list().unwrap();
    let post = font.post().unwrap();
    for record in features.feature_records() {
        if record.feature_tag() != Tag::new(b"vert") {
            continue;
        }
        let feature = record.feature(features.offset_data()).unwrap();
        for index in feature.lookup_list_indices() {
            let lookup = lookups.lookups().get(usize::from(index.get())).unwrap();
            let Ok(SubstitutionSubtables::Single(subtables)) = lookup.subtables() else {
                continue;
            };
            for sub in subtables.iter() {
                let to = match sub.unwrap() {
                    SingleSubst::Format1(f) => f.coverage().unwrap().get(gid16).map(|_| {
                        let moved = i32::from(gid16.to_u16()) + i32::from(f.delta_glyph_id());
                        GlyphId16::new(u16::try_from(moved).unwrap())
                    }),
                    SingleSubst::Format2(f) => f
                        .coverage()
                        .unwrap()
                        .get(gid16)
                        .map(|i| f.substitute_glyph_ids()[usize::try_from(i).unwrap()].get()),
                    _ => panic!("a format 1 or 2 single substitution"),
                };
                if let Some(to) = to {
                    return post.glyph_name(to).map(str::to_owned);
                }
            }
        }
    }
    None
}

#[test]
fn vertical_on_derives_the_forms_and_the_build_carries_vhea_vmtx_and_vert() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "kana-basic");
    let info = ok(&font, &["font", "info"]);
    assert_eq!(info["vertical"], false, "{info}");
    let upm = info["metrics"]["upm"].as_f64().unwrap();
    let ascender = info["metrics"]["ascender"].as_f64().unwrap();

    let on = ok(&font, &["font", "vertical", "on"]);
    assert_eq!(on["vertical"], true, "{on}");
    assert_eq!(on["changed"], true, "{on}");
    let made = strings(&on["made"]);
    for form in [
        "uni300C.vert",
        "uni300D.vert",
        "uni300E.vert",
        "uni300F.vert",
        "uni30FC.vert",
        "uni3002.vert",
        "uni3001.vert",
    ] {
        assert!(made.iter().any(|m| m == form), "{form} not made: {on}");
    }
    // The metrics are the font's own: the em down the column from the
    // top of the em box.
    assert_eq!(on["metrics"]["advance"], upm, "{on}");
    assert_eq!(on["metrics"]["origin"], ascender, "{on}");
    assert_eq!(on["metrics"]["ascender"], upm / 2.0, "{on}");
    assert_eq!(on["metrics"]["descender"], -upm / 2.0, "{on}");
    // Each form records which glyph it stands for and how it differs.
    let kinds: std::collections::BTreeMap<String, String> = on["forms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["glyph"].as_str().unwrap().to_owned(),
                f["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(kinds["uni300C.vert"], "rotated", "{on}");
    assert_eq!(kinds["uni30FC.vert"], "rotated", "{on}");
    assert_eq!(kinds["uni3002.vert"], "upper_right", "{on}");
    assert_eq!(ok(&font, &["font", "info"])["vertical"], true);
    // A form is its glyph placed as a part, an alternate under `vert`,
    // at the glyph's advance.
    let shown = ok(&font, &["glyph", "show", "uni300C.vert"]);
    assert_eq!(shown["glyph"]["alternate"]["of"], "uni300C", "{shown}");
    assert_eq!(shown["glyph"]["alternate"]["feature"], "vert", "{shown}");
    assert_eq!(
        shown["glyph"]["components"][0]["base"], "uni300C",
        "{shown}"
    );
    assert_eq!(shown["glyph"]["advance"], upm, "{shown}");
    assert_eq!(shown["glyph"]["status"], "derived", "{shown}");
    // The form is a part, so it changes with the glyph: a heavier 「 makes
    // a heavier 「.vert in the same change, with no step of its own in the history.
    ok(
        &font,
        &["glyph", "set-pen-scale", "uni300C", "--scale", "1.2"],
    );
    let shown = ok(&font, &["glyph", "show", "uni300C.vert"]);
    assert_eq!(shown["glyph"]["pen_scale"], 1.2, "{shown}");
    assert_eq!(
        history_summaries(&font),
        ["set pen scale of uni300C", "vertical text on"]
    );

    // The built font: vhea half an em either side of the axis, every glyph
    // an em down the column, and `vert` from each glyph to its form.
    let bytes = build(&font, dir.path());
    let built = FontRef::new(&bytes).unwrap();
    let vhea = built.vhea().expect("the build carries vhea");
    assert_eq!(f64::from(vhea.ascender().to_i16()), upm / 2.0);
    assert_eq!(f64::from(vhea.descender().to_i16()), -upm / 2.0);
    assert_eq!(vhea.line_gap().to_i16(), 0);
    let vmtx = built.vmtx().expect("the build carries vmtx");
    let count = built.maxp().unwrap().num_glyphs();
    for gid in 0..count {
        assert_eq!(
            vmtx.advance(GlyphId::new(u32::from(gid))),
            Some(upm as u16),
            "glyph {gid} is not an em down the column"
        );
    }
    assert_eq!(vert_mapping(&built, '「').as_deref(), Some("uni300C.vert"));
    assert_eq!(vert_mapping(&built, '。').as_deref(), Some("uni3002.vert"));
    assert_eq!(vert_mapping(&built, 'ー').as_deref(), Some("uni30FC.vert"));
    assert_eq!(vert_mapping(&built, 'あ'), None, "a letter stands as it is");

    // The shaper sets the column with the forms, each an em further down.
    // It sets the line without them.
    let column = ok(&font, &["shape", "「ー。」", "--vertical"]);
    assert_eq!(column["vertical"], true, "{column}");
    assert_eq!(column["length"], 4.0 * upm, "{column}");
    let glyphs = column["glyphs"].as_array().unwrap();
    let names: Vec<&str> = glyphs
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "uni300C.vert",
            "uni30FC.vert",
            "uni3002.vert",
            "uni300D.vert"
        ],
        "{column}"
    );
    for g in glyphs {
        assert_eq!(g["y_advance"], -upm, "{g}");
        assert_eq!(g["x_advance"], 0.0, "{g}");
    }
    let line = ok(&font, &["shape", "「ー。」"]);
    assert!(line.get("vertical").is_none(), "{line}");
    let names: Vec<&str> = line["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["uni300C", "uni30FC", "uni3002", "uni300D"],
        "{line}"
    );
    let laid = ok(&font, &["layout", "「ー。」"]);
    assert!(!laid.to_string().contains(".vert"), "{laid}");
}

#[test]
fn vertical_is_one_undo_step_each_way_and_a_second_run_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "cjk-basic");
    let on = ok(&font, &["font", "vertical", "on"]);
    let made = strings(&on["made"]);
    for form in [
        "uniFF08.vert",
        "uniFF09.vert",
        "uni300A.vert",
        "uni300B.vert",
        "uni3002.vert",
        "uni3001.vert",
        "uniFF0C.vert",
        "uni2026.vert",
        "uni2014.vert",
    ] {
        assert!(made.iter().any(|m| m == form), "{form} not made: {on}");
    }
    assert_eq!(on["skipped"], Value::Array(vec![]), "{on}");
    let mut expected = made.clone();
    expected.sort();
    assert_eq!(vert_forms(&font), expected);
    assert_eq!(history_summaries(&font), ["vertical text on"]);

    // Already standing so: nothing changes and no undo step is added.
    let again = ok(&font, &["font", "vertical", "on"]);
    assert_eq!(again["changed"], false, "{again}");
    assert_eq!(again["made"], Value::Array(vec![]), "{again}");
    assert_eq!(strings(&again["already"]).len(), made.len(), "{again}");
    assert_eq!(again["reply"], Value::Null, "{again}");
    assert_eq!(history_summaries(&font), ["vertical text on"]);

    // One undo removes every form and the metrics.
    let undone = undo_latest(&font);
    assert_eq!(
        undone["undone"][0]["summary"], "vertical text on",
        "{undone}"
    );
    assert_eq!(vert_forms(&font), Vec::<String>::new());
    assert_eq!(ok(&font, &["font", "info"])["vertical"], false);

    // `off` is the same one step from on, and idempotent.
    ok(&font, &["font", "vertical", "on"]);
    assert_eq!(vert_forms(&font), expected);
    let off = ok(&font, &["font", "vertical", "off"]);
    assert_eq!(off["vertical"], false, "{off}");
    assert_eq!(off["changed"], true, "{off}");
    let mut removed = strings(&off["removed"]);
    removed.sort();
    assert_eq!(removed, expected, "{off}");
    assert!(off.get("metrics").is_none(), "{off}");
    assert_eq!(vert_forms(&font), Vec::<String>::new());
    assert_eq!(ok(&font, &["font", "info"])["vertical"], false);
    let off_again = ok(&font, &["font", "vertical", "off"]);
    assert_eq!(off_again["changed"], false, "{off_again}");
    // The undone `on` left the history when the next change was applied.
    assert_eq!(
        history_summaries(&font),
        ["vertical text off", "vertical text on"]
    );
}

#[test]
fn render_text_vertical_sets_a_column_with_the_full_stop_at_the_upper_right() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "kana-basic");
    ok(&font, &["font", "vertical", "on"]);
    let png = dir.path().join("column.png");
    let v = ok(
        &font,
        &[
            "render",
            "text",
            "「ー。」",
            "--vertical",
            "--out",
            png.to_str().unwrap(),
            "--size",
            "100",
        ],
    );
    assert_eq!(v["vertical"], true, "{v}");
    assert_eq!(v["px_per_em"], 100.0, "{v}");
    let lines = v["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{v}");
    assert_eq!(lines[0]["length"], 4000.0, "{v}");
    assert_eq!(lines[0]["layout_sha"], v["layout_sha"], "{v}");
    let axis = lines[0]["axis_px"].as_f64().unwrap();
    let top = lines[0]["top_px"].as_f64().unwrap();
    // The third cell holds 。: its ink lies in the upper right quarter of
    // the cell, an em (100 px) square centred on the axis.
    let img = image::open(&png).unwrap().to_luma8();
    let cell_top = top + 200.0;
    let mut ink = Vec::new();
    for y in (cell_top as u32)..((cell_top + 100.0) as u32).min(img.height()) {
        for x in 0..img.width() {
            if img.get_pixel(x, y)[0] < 200 {
                ink.push((f64::from(x), f64::from(y)));
            }
        }
    }
    assert!(!ink.is_empty(), "no ink in the 。 cell: {v}");
    for (x, y) in &ink {
        assert!(*x > axis, "ink left of the axis at ({x}, {y}): {v}");
        assert!(
            *y < cell_top + 50.0,
            "ink in the lower half at ({x}, {y}): {v}"
        );
    }
    // Every column stands left of the one before it.
    let two = ok(
        &font,
        &[
            "render",
            "text",
            "「ー。」\nあい",
            "--vertical",
            "--out",
            png.to_str().unwrap(),
            "--size",
            "100",
        ],
    );
    let columns = two["lines"].as_array().unwrap();
    assert_eq!(columns.len(), 2, "{two}");
    assert!(
        columns[0]["axis_px"].as_f64().unwrap() > columns[1]["axis_px"].as_f64().unwrap(),
        "{two}"
    );
    assert_eq!(columns[1]["length"], 2000.0, "{two}");
    // A proof against a reference works on a line, and a column is not a line,
    // so the CLI refuses it.
    let refused = fails(
        &font,
        &[
            "render",
            "text",
            "「ー。」",
            "--vertical",
            "--against",
            "/nowhere.ttf",
            "--out",
            png.to_str().unwrap(),
        ],
        2,
    );
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("--vertical sets a column"),
        "{refused}"
    );
}

/// Core Text, the engine AppKit sets text with, lays the column out with
/// the font's forms, each an em below the one before and all on one axis:
/// what a Mac shows once the font is installed.
#[cfg(target_os = "macos")]
#[test]
fn core_text_sets_the_column_with_the_forms_an_em_apart() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "kana-basic");
    ok(&font, &["font", "vertical", "on"]);
    build(&font, dir.path());
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let out = std::process::Command::new("xcrun")
        .args(["swift"])
        .arg(&helper)
        .arg(dir.path().join("demo.ttf"))
        .arg("「ー。」")
        .arg("--vertical")
        .output()
        .expect("xcrun swift runs (Xcode command line tools)");
    assert!(
        out.status.success(),
        "Core Text helper failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("the helper prints JSON");
    let glyphs = v.as_array().unwrap();
    let names: Vec<&str> = glyphs
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "uni300C.vert",
            "uni30FC.vert",
            "uni3002.vert",
            "uni300D.vert"
        ],
        "{v}"
    );
    let xs: Vec<f64> = glyphs.iter().map(|g| g["x"].as_f64().unwrap()).collect();
    let ys: Vec<f64> = glyphs.iter().map(|g| g["y"].as_f64().unwrap()).collect();
    assert!(xs.iter().all(|x| (x - xs[0]).abs() < 0.5), "one axis: {v}");
    for pair in ys.windows(2) {
        assert!((pair[0] - pair[1] - 1000.0).abs() < 0.5, "an em apart: {v}");
    }
}
