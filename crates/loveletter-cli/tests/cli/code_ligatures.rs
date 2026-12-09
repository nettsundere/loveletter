//! CLI blackbox tests for coding ligatures that keep the monospace grid:
//! `font add-code-ligatures` and `glyph new --code-ligature-of`. Below the
//! UI layer because only the built font can prove the grid: as a text engine
//! shapes it (harfrust, through `shape`), and as its rasterised ink. The
//! apps show the same glyphs and offer the same action.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::DrawSettings;
use skrifa::{GlyphId, MetadataProvider};

const CELL: f64 = 600.0;

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str], code: i32) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .code(code);
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

fn font_from(monospace: Option<&str>) -> (tempfile::TempDir, PathBuf) {
    let mut args = vec!["--family", "Mono", "--style", "Regular"];
    args.extend(["--template", "latin-basic"]);
    if let Some(width) = monospace {
        args.extend(["--monospace", width]);
    }
    crate::fixtures::font(&args, &[&["glyph", "derive", "--all"]])
}

/// The glyphs that a line shapes to in the built font, each with its advance.
fn shaped(ds: &Path, text: &str) -> Vec<(String, f64)> {
    ok(ds, &["shape", "--", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x_advance"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn names(glyphs: &[(String, f64)]) -> Vec<&str> {
    glyphs.iter().map(|(n, _)| n.as_str()).collect()
}

fn build(dir: &Path, ds: &Path) -> Vec<u8> {
    let out = dir.join("Mono.ttf");
    ok(ds, &["font", "build", "--out", out.to_str().unwrap()]);
    std::fs::read(out).unwrap()
}

struct SkiaPen(tiny_skia::PathBuilder);

impl skrifa::outline::OutlinePen for SkiaPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to(cx, cy, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// The line as `shape` set it, filled glyph by glyph from the built font at
/// `ppem`, with its cells starting off the pixel grid. Returns the coverage
/// per pixel, row by row, with the image's width and height.
fn rasterised(ttf: &[u8], ds: &Path, text: &str, ppem: f64) -> (usize, usize, Vec<u8>) {
    let font = FontRef::new(ttf).unwrap();
    let upm = f64::from(font.head().unwrap().units_per_em());
    let scale = ppem / upm;
    let glyphs = ok(ds, &["shape", "--", text])["glyphs"].clone();
    let glyphs = glyphs.as_array().unwrap();
    let width: f64 = glyphs
        .iter()
        .map(|g| g["x_advance"].as_f64().unwrap())
        .sum();
    let margin = 3.3;
    let (w, h) = (width * scale + 2.0 * margin, upm * scale + 2.0 * margin);
    let mut pixmap = tiny_skia::Pixmap::new(w.ceil() as u32, h.ceil() as u32).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    let mut x = 0.0;
    for g in glyphs {
        let id = GlyphId::new(u32::try_from(g["id"].as_u64().unwrap()).unwrap());
        let mut pen = SkiaPen(tiny_skia::PathBuilder::new());
        font.outline_glyphs()
            .get(id)
            .unwrap()
            .draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut pen,
            )
            .unwrap();
        if let Some(path) = pen.0.finish() {
            let to_pixels = tiny_skia::Transform::from_row(
                scale as f32,
                0.0,
                0.0,
                -scale as f32,
                (margin + x * scale) as f32,
                (margin + 0.8 * upm * scale) as f32,
            );
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, to_pixels, None);
        }
        x += g["x_advance"].as_f64().unwrap();
    }
    let alpha = pixmap.pixels().iter().map(|p| p.alpha()).collect();
    (pixmap.width() as usize, pixmap.height() as usize, alpha)
}

/// The longest unbroken stretch of ink along any one row, in pixels, and
/// the widest the ink reaches on that image.
fn longest_ink_row(w: usize, h: usize, alpha: &[u8]) -> (usize, usize) {
    let mut best = 0;
    let (mut left, mut right) = (w, 0);
    for y in 0..h {
        let mut run = 0;
        for x in 0..w {
            if alpha[y * w + x] > 160 {
                run += 1;
                best = best.max(run);
                left = left.min(x);
                right = right.max(x);
            } else {
                run = 0;
            }
        }
    }
    (best, right.saturating_sub(left) + 1)
}

#[test]
fn code_ligatures_shape_one_glyph_per_cell_and_stay_out_of_longer_runs() {
    let (dir, ds) = font_from(Some("600"));
    let added = ok(&ds, &["font", "add-code-ligatures"]);
    let list: Vec<&str> = added["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for name in [
        "ligature_spacer",
        "hyphen_greater.code",
        "exclam_equal_equal.code",
        "greater_equal.code",
        "bar_greater.code",
        "slash_slash.code",
        "less_exclam_hyphen_hyphen.code",
        "hyphen.run_middle",
        "greater.hyphen_run",
        "equal.run_start",
    ] {
        assert!(list.contains(&name), "{name} added: {added}");
    }
    assert_eq!(added["skipped"], serde_json::json!([]), "{added}");
    let lig = ok(&ds, &["glyph", "show", "hyphen_greater.code"])["glyph"].clone();
    assert_eq!(lig["ligature_kind"], "code", "{lig}");
    assert_eq!(lig["advance"], CELL);

    // The monospace grid holds: `check` finds nothing, and every glyph of
    // the built font advances one cell.
    let problems = ok(&ds, &["check"])["problems"].clone();
    assert_eq!(problems, serde_json::json!([]), "{problems}");
    let ttf = build(dir.path(), &ds);
    let font = FontRef::new(&ttf).unwrap();
    let hmtx = font.hmtx().unwrap();
    // Glyph 0 is the `.notdef` that the compiler draws itself.
    for m in hmtx.h_metrics().iter().skip(1) {
        let advance = m.advance();
        assert!(advance == 600 || advance == 0, "advance {advance}");
    }

    // `->` is the ligature and a spacer, one cell each.
    assert_eq!(
        shaped(&ds, "->"),
        vec![
            ("hyphen_greater.code".into(), CELL),
            ("ligature_spacer".into(), CELL)
        ]
    );
    // A longer run takes the run pieces, of any length.
    assert_eq!(
        names(&shaped(&ds, "--->")),
        [
            "hyphen.run_start",
            "hyphen.run_middle",
            "hyphen.run_middle",
            "greater.hyphen_run"
        ]
    );
    assert_eq!(
        names(&shaped(&ds, "<-->")),
        [
            "less.hyphen_run",
            "hyphen.run_middle",
            "hyphen.run_middle",
            "greater.hyphen_run"
        ]
    );
    assert_eq!(
        names(&shaped(&ds, "======")),
        [
            "equal.run_start",
            "equal.run_middle",
            "equal.run_middle",
            "equal.run_middle",
            "equal.run_middle",
            "equal.run_end"
        ]
    );
    // An HTML comment opens as its own ligature; `>=` inside `>>=` stays out.
    assert_eq!(
        names(&shaped(&ds, "<!--")),
        [
            "less_exclam_hyphen_hyphen.code",
            "ligature_spacer",
            "ligature_spacer",
            "ligature_spacer"
        ]
    );
    assert_eq!(names(&shaped(&ds, ">>=")), ["greater", "greater", "equal"]);
    // A whole line of code keeps one cell per character.
    let code = "if (a != b && c >= d) { x => y; } // ---> <!-- -->";
    let line = shaped(&ds, code);
    assert_eq!(line.len(), code.chars().count());
    assert!(line.iter().all(|(_, a)| *a == CELL), "{line:?}");

    // The ink runs unbroken across the cells: the arrow's shaft reaches
    // its head, and a run of any length has no seam, at a size whose cells
    // fall between pixels.
    for (text, cells, one_line) in [
        ("->", 2.0, true),
        ("------>", 7.0, true),
        ("<====>", 6.0, false),
    ] {
        let ppem = 37.3;
        let (w, h, alpha) = rasterised(&ttf, &ds, text, ppem);
        let (run, reach) = longest_ink_row(w, h, &alpha);
        // A single shaft is one unbroken row of ink from its start to the
        // tip. A double shaft meets the arms, so no column may be empty.
        if one_line {
            assert!(
                run + 2 >= reach,
                "{text}: ink breaks along its line ({run} of {reach} pixels)"
            );
        }
        let inked: Vec<usize> = (0..w)
            .filter(|x| (0..h).any(|y| alpha[y * w + x] > 160))
            .collect();
        let (first, last) = (inked[0], inked[inked.len() - 1]);
        assert_eq!(
            inked.len(),
            last - first + 1,
            "{text}: a seam with no ink between the cells"
        );
        let cell_px = CELL / 1000.0 * ppem;
        assert!(
            reach as f64 > (cells - 1.0) * cell_px,
            "{text}: the ink spans its cells ({reach} pixels)"
        );
    }
}

#[test]
fn one_code_ligature_is_drawn_from_the_font_and_follows_the_cell() {
    let (_dir, ds) = font_from(Some("600"));
    let r = ok(
        &ds,
        &["glyph", "new", "--code-ligature-of", "hyphen,greater"],
    );
    assert_eq!(
        r["added"],
        serde_json::json!(["ligature_spacer", "hyphen_greater.code"]),
        "{r}"
    );
    let ink_right = |ds: &Path| {
        let m = ok(ds, &["glyph", "measure", "hyphen_greater.code"]);
        m["bbox"][2].as_f64().or_else(|| m["ink"]["x1"].as_f64())
    };
    let right = ink_right(&ds);
    // With a wider cell, the ligature is drawn again across two of the new
    // cells, and its spacer with it.
    ok(&ds, &["font", "set-monospace", "--advance", "640"]);
    let lig = ok(&ds, &["glyph", "show", "hyphen_greater.code"])["glyph"].clone();
    assert_eq!(lig["advance"], 640.0);
    assert_eq!(lig["composed"], true);
    assert_eq!(
        ok(&ds, &["glyph", "show", "ligature_spacer"])["glyph"]["advance"],
        640.0
    );
    if let (Some(before), Some(after)) = (right, ink_right(&ds)) {
        assert!(
            after > before,
            "the arrow widens with the cell: {before} -> {after}"
        );
        assert!(after > 640.0, "its ink spans two cells: {after}");
    }
    // One undo step for the cell, one for the ligature and its spacer.
    let history = ok(&ds, &["history"]);
    assert!(
        history.to_string().contains("new code ligature"),
        "{history}"
    );
}

#[test]
fn code_ligatures_need_a_monospace_font_and_say_how_to_get_one() {
    let (_dir, ds) = font_from(None);
    let e = fails(&ds, &["font", "add-code-ligatures"], 3);
    assert_eq!(e["code"], "validation", "{e}");
    assert!(
        e["hint"].as_str().unwrap().contains("font set-monospace"),
        "{e}"
    );
    let e = fails(
        &ds,
        &["glyph", "new", "--code-ligature-of", "hyphen,greater"],
        3,
    );
    assert_eq!(e["code"], "validation", "{e}");
}
