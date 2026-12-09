//! CLI e2e: a baked glyph that was built from components ships as it is
//! drawn. Baking turns a glyph's components into its own outline. That
//! outline is the whole drawing, including the accent that the glyph placed.
//! `render`, `glyph show` and the apps draw that outline. The built font
//! contains exactly that outline, and never the components a second time
//! beside it. The blackbox UI layer reads glyphs, not built fonts, so it
//! cannot see this.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::DrawSettings;
use skrifa::raw::FontRef;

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
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn latin_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// Each contour of `c` in the built font, as its bounds `[x0, y0, x1, y1]`.
fn built_contours(ttf: &[u8], c: char) -> Vec<[f64; 4]> {
    let font = FontRef::new(ttf).unwrap();
    let gid = font.charmap().map(c).unwrap();
    let mut pen = Bounds::default();
    font.outline_glyphs()
        .get(gid)
        .unwrap()
        .draw(
            DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
            &mut pen,
        )
        .unwrap();
    pen.done
}

#[derive(Default)]
struct Bounds {
    current: Option<[f64; 4]>,
    done: Vec<[f64; 4]>,
}

impl Bounds {
    fn add(&mut self, x: f32, y: f32) {
        let (x, y) = (f64::from(x), f64::from(y));
        let b = self.current.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
}

impl skrifa::outline::OutlinePen for Bounds {
    fn move_to(&mut self, x: f32, y: f32) {
        if let Some(b) = self.current.take() {
            self.done.push(b);
        }
        self.add(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.add(cx, cy);
        self.add(x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.add(cx0, cy0);
        self.add(cx1, cy1);
        self.add(x, y);
    }
    fn close(&mut self) {
        if let Some(b) = self.current.take() {
            self.done.push(b);
        }
    }
}

/// The highest point of an SVG outline, with its numbers read in pairs.
fn top(outline: &Value) -> f64 {
    outline
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            let nums: Vec<f64> = c["path"]
                .as_str()
                .unwrap()
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == 'e'))
                .filter_map(|t| t.parse().ok())
                .collect();
            nums.chunks(2).map(|p| p[1]).collect::<Vec<_>>()
        })
        .fold(f64::MIN, f64::max)
}

fn build(dir: &Path, ds: &Path) -> Vec<u8> {
    let out = dir.join("Demo.ttf");
    ok(ds, &["font", "build", "--out", out.to_str().unwrap()]);
    std::fs::read(out).unwrap()
}

#[test]
fn a_baked_glyph_with_components_builds_as_it_is_drawn() {
    let (dir, ds) = latin_font();
    ok(&ds, &["glyph", "bake", "aacute"]);
    let shown = ok(&ds, &["glyph", "show", "aacute"])["glyph"].clone();
    assert!(!shown["components"].as_array().unwrap().is_empty());
    let drawn = shown["outline"].as_array().unwrap().len();
    let built = built_contours(&build(dir.path(), &ds), 'á');
    assert_eq!(built.len(), drawn, "the build draws the accent once");

    // The person moves the accent up in the baked drawing. The build ships
    // the accent where they put it and leaves no copy where the component was.
    let last = drawn - 1;
    let moved: Vec<Value> = shown["outline"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if i != last {
                return c.clone();
            }
            json!({ "path": shift_up(c["path"].as_str().unwrap(), 20.0) })
        })
        .collect();
    ok(
        &ds,
        &[
            "glyph",
            "set-outline",
            "aacute",
            "--outline",
            &Value::Array(moved).to_string(),
        ],
    );
    let shown = ok(&ds, &["glyph", "show", "aacute"])["glyph"].clone();
    let built = built_contours(&build(dir.path(), &ds), 'á');
    assert_eq!(built.len(), shown["outline"].as_array().unwrap().len());
    let built_top = built.iter().map(|b| b[3]).fold(f64::MIN, f64::max);
    assert!(
        (built_top - top(&shown["outline"])).abs() <= 1.0,
        "built top {built_top}, drawn top {}",
        top(&shown["outline"])
    );

    // Unbaking still builds the glyph from its components.
    ok(&ds, &["glyph", "unbake", "aacute"]);
    let shown = ok(&ds, &["glyph", "show", "aacute"])["glyph"].clone();
    assert_eq!(shown["components"].as_array().unwrap().len(), 2);
    let built = built_contours(&build(dir.path(), &ds), 'á');
    assert_eq!(built.len(), shown["outline"].as_array().unwrap().len());
}

/// An SVG path moved up by `dy`: every second number of each command.
fn shift_up(path: &str, dy: f64) -> String {
    let mut out = String::new();
    let mut number = String::new();
    let mut index = 0usize;
    let flush = |number: &mut String, index: &mut usize, out: &mut String| {
        if number.is_empty() {
            return;
        }
        let v: f64 = number.parse().unwrap();
        let v = if *index % 2 == 1 { v + dy } else { v };
        out.push_str(&format!("{v}"));
        *index += 1;
        number.clear();
    };
    for ch in path.chars() {
        if ch.is_ascii_digit() || ch == '.' || ch == 'e' || (ch == '-' && number.is_empty()) {
            number.push(ch);
        } else {
            flush(&mut number, &mut index, &mut out);
            out.push(ch);
        }
    }
    flush(&mut number, &mut index, &mut out);
    out
}
