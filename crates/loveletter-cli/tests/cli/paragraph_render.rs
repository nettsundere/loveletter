//! CLI blackbox tests: `render text` as a specimen and measurement tool.
//! Text is drawn at a size in pixels (the em, as a text engine sets it), or
//! fitted to a picture height as before. A newline starts a line. With a
//! width, Han wraps between any two characters, and spaced scripts wrap at
//! their spaces. The reply gives every line with its baseline in pixels.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, args: &[&str]) -> (i32, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.code().unwrap_or(-1), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (code, v) = run(font, args);
    assert!(code == 0 && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str], code: i32) -> Value {
    let (got, v) = run(font, args);
    assert_eq!(got, code, "{args:?}: {v}");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

fn font_from(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", template], &[])
}

fn lines(reply: &Value) -> Vec<Value> {
    reply["lines"].as_array().unwrap().clone()
}

fn texts(reply: &Value) -> Vec<String> {
    lines(reply)
        .iter()
        .map(|l| l["text"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn han_wraps_between_any_two_characters_at_a_size_in_pixels() {
    let (dir, ds) = font_from("cjk-basic");
    let out = dir.path().join("han.png");
    let out = out.to_str().unwrap();
    // Ten ideographs, each a full em wide, at 20 px: five fit a 100 px line.
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "一二三十口日月木人大",
            "--out",
            out,
            "--size",
            "20",
            "--width",
            "100",
        ],
    );
    assert_eq!(texts(&r), vec!["一二三十口", "日月木人大"], "{r}");
    assert_eq!(r["px_per_em"], 20.0, "{r}");
    // The picture is the column and a margin of a quarter em on each side.
    assert_eq!(r["width"], 110, "{r}");
    // Baseline to baseline is the built font's line: 1.2 em, 24 px.
    let l = lines(&r);
    let step = l[1]["baseline_px"].as_f64().unwrap() - l[0]["baseline_px"].as_f64().unwrap();
    assert!((step - 24.0).abs() < 0.01, "{r}");
    assert_eq!(r["line_height"], 1200.0, "{r}");
    // No line ends with an opening mark or starts with a closing one.
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "一二三。「口」",
            "--out",
            out,
            "--size",
            "20",
            "--width",
            "60",
        ],
    );
    for line in texts(&r) {
        assert!(!line.starts_with(['。', '」']), "{r}");
        assert!(!line.ends_with('「'), "{r}");
    }
    assert_eq!(texts(&r).concat(), "一二三。「口」");
}

#[test]
fn spaced_text_wraps_at_its_spaces_and_newlines_start_lines() {
    let (dir, ds) = font_from("latin-basic");
    let out = dir.path().join("words.png");
    let out = out.to_str().unwrap();
    let words = "the quick brown fox jumps over the lazy dog";
    let r = ok(
        &ds,
        &[
            "render", "text", words, "--out", out, "--size", "24", "--width", "200",
        ],
    );
    let got = texts(&r);
    assert!(got.len() > 1, "{r}");
    // Every line is whole words, no space at either end, and together they
    // are the text again.
    for line in &got {
        assert_eq!(line.trim(), line, "{r}");
    }
    assert_eq!(got.join(" "), words);
    // No line is wider than the column, except a line of a single word.
    for line in lines(&r) {
        let width = line["width"].as_f64().unwrap() * 24.0 / 1000.0;
        assert!(
            width <= 200.0 || !line["text"].as_str().unwrap().contains(' '),
            "{r}"
        );
    }

    // A newline starts a line; --line-height sets baseline to baseline.
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "on\nno",
            "--out",
            out,
            "--size",
            "20",
            "--line-height",
            "1.5",
        ],
    );
    assert_eq!(texts(&r), vec!["on", "no"]);
    let l = lines(&r);
    let step = l[1]["baseline_px"].as_f64().unwrap() - l[0]["baseline_px"].as_f64().unwrap();
    assert!((step - 30.0).abs() < 0.01, "{r}");

    // A word wider than the column is cut between letters, so nothing runs
    // past the edge.
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "nonononono",
            "--out",
            out,
            "--size",
            "20",
            "--width",
            "40",
        ],
    );
    assert!(texts(&r).len() > 1, "{r}");
    assert_eq!(texts(&r).concat(), "nonononono");
}

#[test]
fn a_size_scales_the_picture_and_the_old_height_still_fits_one() {
    let (dir, ds) = font_from("latin-basic");
    let out = dir.path().join("o.png");
    let out = out.to_str().unwrap();
    let small = ok(&ds, &["render", "text", "on", "--out", out, "--size", "20"]);
    let large = ok(&ds, &["render", "text", "on", "--out", out, "--size", "40"]);
    assert_eq!(small["px_per_em"], 20.0);
    assert_eq!(large["px_per_em"], 40.0);
    let h = |v: &Value| v["height"].as_f64().unwrap();
    // Twice the size gives about twice the picture (the margins round
    // differently).
    assert!(
        (h(&large) / h(&small) - 2.0).abs() < 0.15,
        "{small} {large}"
    );
    // A single line keeps the line's layout hash, the same hash that
    // `layout` gives.
    let layout = ok(&ds, &["layout", "on"]);
    assert_eq!(small["layout_sha"], layout["layout_sha"]);
    assert_eq!(lines(&small).len(), 1);

    // --height still makes a picture that tall, and reports the scale at
    // which it drew.
    let fitted = ok(
        &ds,
        &["render", "text", "on", "--out", out, "--height", "100"],
    );
    assert_eq!(fitted["height"], 100);
    assert!(fitted["px_per_em"].as_f64().unwrap() > 0.0);
    let plain = ok(&ds, &["render", "text", "on", "--out", out]);
    assert_eq!(plain["height"], 256);

    // The two sizes cannot both apply, and a width needs a size to be in
    // pixels.
    let e = fails(
        &ds,
        &[
            "render", "text", "on", "--out", out, "--size", "20", "--height", "90",
        ],
        2,
    );
    assert_eq!(e["code"], "usage");
    let e = fails(
        &ds,
        &["render", "text", "on", "--out", out, "--width", "90"],
        2,
    );
    assert!(e["message"].as_str().unwrap().contains("--size"), "{e}");
    let e = fails(
        &ds,
        &["render", "text", "on", "--out", out, "--size", "0"],
        3,
    );
    assert!(e["hint"].as_str().unwrap().contains("--size 16"), "{e}");
    // A reference sets one line beside this font's line; for a paragraph,
    // the error says so.
    let e = fails(
        &ds,
        &[
            "render",
            "text",
            "on\nno",
            "--out",
            out,
            "--against",
            out,
            "--size",
            "20",
        ],
        2,
    );
    assert!(e["hint"].as_str().unwrap().contains("--against"), "{e}");
}

#[test]
fn a_flag_without_its_value_says_the_values_it_takes() {
    let (dir, ds) = font_from("latin-basic");
    let out = dir.path().join("o.png");
    let e = fails(
        &ds,
        &[
            "render",
            "glyph",
            "o",
            "--out",
            out.to_str().unwrap(),
            "--show",
        ],
        2,
    );
    assert_eq!(e["code"], "usage");
    let hint = e["hint"].as_str().unwrap();
    for word in ["outline", "skeleton", "guides", "handles"] {
        assert!(hint.contains(word), "{e}");
    }
    assert_eq!(e["details"]["flag"], "--show");
    // A flag with a fixed set of values lists them, in the details too.
    let e = fails(&ds, &["glyph", "join", "o", "sometimes"], 2);
    assert!(e["hint"].as_str().unwrap().contains("on, off, auto"), "{e}");
    assert_eq!(e["details"]["possible_values"][0], "on");
}

/// A rendered PNG's ink, 0 for paper and 255 for solid, as `ink(x, y)`.
fn ink_of(png: &str) -> impl Fn(u32, u32) -> u8 {
    let img = image::open(png).unwrap().to_luma8();
    move |x, y| 255 - img.get_pixel(x, y)[0]
}

// CLI layer: what a reader sees is the pixels of the picture, and no
// accessibility tree shows them. The apps' canvases place the baseline the
// same way, and the preview scenario checks that they draw the same layout.
#[test]
fn at_a_size_a_stroke_on_the_baseline_is_one_dark_row_and_a_stem_one_dark_column() {
    let (dir, ds) = font_from("latin-basic");
    // A bar lying on the baseline, 72 units thick, and a stem 80 units
    // wide from x = 500: at 12 px, 0.86 of a pixel row and 0.96 of a pixel
    // column, drawn with a flat pen so the ink is exactly that.
    let pen = r#"{"shape":"rect","width":72,"contrast":0,"angle_deg":0}"#;
    let stem_pen = r#"{"shape":"rect","width":80,"contrast":0,"angle_deg":0}"#;
    for (name, skeleton, pen, unicode) in [
        (
            "bar.flat",
            r#"[{"id":"b","skeleton":"M 100 36 L 900 36"}]"#,
            pen,
            "U+E000",
        ),
        (
            "stem.flat",
            r#"[{"id":"s","skeleton":"M 540 0 L 540 700"}]"#,
            stem_pen,
            "U+E001",
        ),
    ] {
        ok(&ds, &["glyph", "new", name, "--advance", "1000"]);
        ok(&ds, &["glyph", "set-skeleton", name, "--strokes", skeleton]);
        ok(&ds, &["glyph", "set-pen", name, "--pen", pen]);
        ok(&ds, &["glyph", "set-unicodes", name, "--unicode", unicode]);
    }
    let bbox = ok(&ds, &["glyph", "measure", "bar.flat"])["bbox"].clone();
    assert!(bbox[1].as_f64().unwrap().abs() < 0.5, "{bbox}");
    assert!((bbox[3].as_f64().unwrap() - 72.0).abs() < 0.5, "{bbox}");

    let out = dir.path().join("bar.png");
    let out = out.to_str().unwrap();
    let r = ok(
        &ds,
        &["render", "text", "\u{E000}", "--out", out, "--size", "12"],
    );
    let baseline = lines(&r)[0]["baseline_px"].as_f64().unwrap();
    // The baseline is a pixel row boundary: the bar fills the row above it
    // (0.86 covered, darkened as this platform's text engine darkens text)
    // and none of the row below, instead of two grey rows either side of it.
    assert_eq!(baseline.fract(), 0.0, "{r}");
    // Solid ink is 235 (the outline's grey on white); 0.86 covered is 203
    // of it as FreeType draws it, 221 with Core Text's smoothing at 12 px.
    let darkened = r["smoothing"] == "core_text";
    let ink = ink_of(out);
    let row = baseline as u32 - 1;
    let x = r["width"].as_u64().unwrap() as u32 / 2;
    let bar = if darkened { 215 } else { 200 };
    assert!(ink(x, row) >= bar, "bar row {row}: {}", ink(x, row));
    assert_eq!(ink(x, row + 1), 0, "the row under the baseline is paper");
    assert!(
        ink(x, row - 1) <= 8,
        "the row above the bar: {}",
        ink(x, row - 1)
    );

    // The line starts on a pixel column: the stem is one near-solid column
    // between two blank ones, not two grey ones.
    let out = dir.path().join("stem.png");
    let out = out.to_str().unwrap();
    let r = ok(
        &ds,
        &["render", "text", "\u{E001}", "--out", out, "--size", "12"],
    );
    let ink = ink_of(out);
    let baseline = lines(&r)[0]["baseline_px"].as_f64().unwrap() as u32;
    let y = baseline - 4;
    let width = r["width"].as_u64().unwrap() as u32;
    // 0.96 covered: 226 of 235 plain, 234 darkened.
    let stem = if r["smoothing"] == "core_text" {
        228
    } else {
        220
    };
    let solid: Vec<u32> = (1..width - 1).filter(|&x| ink(x, y) >= stem).collect();
    assert_eq!(solid.len(), 1, "one solid column: {solid:?}");
    let x = solid[0];
    assert!(
        ink(x - 1, y) <= 30 && ink(x + 1, y) <= 30,
        "beside the stem: {} {}",
        ink(x - 1, y),
        ink(x + 1, y)
    );

    // Lines are a whole number of pixels apart: 1.1 em at 12 px is 13.2,
    // set as 13.
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "\u{E000}\n\u{E000}",
            "--out",
            out,
            "--size",
            "12",
            "--line-height",
            "1.1",
        ],
    );
    let l = lines(&r);
    let step = l[1]["baseline_px"].as_f64().unwrap() - l[0]["baseline_px"].as_f64().unwrap();
    assert_eq!(step, 13.0, "{r}");
}
