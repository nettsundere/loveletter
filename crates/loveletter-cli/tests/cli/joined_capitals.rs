//! CLI blackbox test: capitals join the letter that follows them. In a joined
//! font, a capital whose exit meets the lowercase letters cleanly takes a leaving
//! form (`.join_out`) before a letter that joins. In the built font, its ink meets
//! the ink of that letter when the browsers' shaper and Core Text set the text
//! ("Software", "Tolkien", "Москва", "Ярмарка", "Город"). No letter joins into a
//! capital. `glyph join` sets a capital apart, or lets its shape decide again;
//! each change is one undo step. This test sits below the UI layer because the
//! apps draw with loveletter's own renderer, not with a text engine that reads
//! the built file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
use read_fonts::types::GlyphId16;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::DrawSettings;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A glyph where a text engine put it, in font units, y up.
#[derive(Debug, Clone)]
struct Placed {
    name: String,
    x: f64,
    y: f64,
}

/// The glyphs that `shape` places for `text`, as pen positions plus offsets.
fn shaped(font: &Path, text: &str) -> Vec<Placed> {
    let r = ok(font, &["shape", text]);
    let mut pen = 0.0;
    let mut out = Vec::new();
    for g in r["glyphs"].as_array().unwrap() {
        out.push(Placed {
            name: g["glyph"].as_str().unwrap().to_owned(),
            x: pen + g["x_offset"].as_f64().unwrap(),
            y: g["y_offset"].as_f64().unwrap(),
        });
        pen += g["x_advance"].as_f64().unwrap();
    }
    out
}

/// The glyphs that Core Text places for `text` in the built font. The size is
/// one em per font unit, so the positions are in font units. A small Swift
/// helper asks `CTLine`, which is the call that every AppKit text view makes.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str) -> Vec<Placed> {
    // Core Text names a glyph as the built file names it; the CLI speaks
    // of the source's names.
    let source_names = crate::fixtures::built_to_source(ttf);
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let out = std::process::Command::new("xcrun")
        .args(["swift"])
        .arg(&helper)
        .arg(ttf)
        .arg(text)
        .output()
        .expect("xcrun swift runs (Xcode command line tools)");
    assert!(
        out.status.success(),
        "Core Text helper failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("the helper prints JSON");
    v.as_array()
        .unwrap()
        .iter()
        .map(|g| Placed {
            name: crate::fixtures::source_name(&source_names, g["glyph"].as_str().unwrap()),
            x: g["x"].as_f64().unwrap(),
            y: g["y"].as_f64().unwrap(),
        })
        .collect()
}

/// Each glyph's ink, filled alone at `ppem` pixels per em, as coverage
/// (0–255) on one canvas that holds the whole line.
struct Inked {
    width: usize,
    height: usize,
    glyphs: Vec<Vec<u8>>,
}

fn ink(
    ttf: &[u8],
    source_names: &std::collections::BTreeMap<String, String>,
    line: &[Placed],
    ppem: f64,
) -> Inked {
    let font = FontRef::new(ttf).unwrap();
    let upm = f64::from(font.head().unwrap().units_per_em());
    let post = font.post().unwrap();
    let count = font.maxp().unwrap().num_glyphs();
    let by_name: std::collections::HashMap<String, GlyphId16> = (0..count)
        .filter_map(|i| {
            let gid = GlyphId16::new(i);
            post.glyph_name(gid)
                .map(|n| (crate::fixtures::source_name(source_names, n), gid))
        })
        .collect();
    let outlines = font.outline_glyphs();
    let scale = ppem / upm;
    let margin = ppem;
    let right = line.iter().map(|p| p.x).fold(0.0, f64::max) + upm * 1.5;
    let width = (right * scale + 2.0 * margin).ceil() as usize;
    let height = (ppem * 2.5).ceil() as usize;
    let baseline = ppem * 1.5;
    let glyphs = line
        .iter()
        .map(|p| {
            let gid = by_name
                .get(&p.name)
                .unwrap_or_else(|| panic!("{} is in the built font", p.name));
            let mut pen = SkiaPen(tiny_skia::PathBuilder::new());
            outlines
                .get((*gid).into())
                .unwrap()
                .draw(
                    DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                    &mut pen,
                )
                .unwrap();
            let mut pixmap = tiny_skia::Pixmap::new(width as u32, height as u32).unwrap();
            if let Some(path) = pen.0.finish() {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(0, 0, 0, 255);
                paint.anti_alias = true;
                let to_pixels = tiny_skia::Transform::from_row(
                    scale as f32,
                    0.0,
                    0.0,
                    -scale as f32,
                    (margin + p.x * scale) as f32,
                    (baseline - p.y * scale) as f32,
                );
                pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, to_pixels, None);
            }
            pixmap.pixels().iter().map(|c| c.alpha()).collect()
        })
        .collect();
    Inked {
        width,
        height,
        glyphs,
    }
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

/// Ink that a reader sees: a pixel that is at least half covered.
const SOLID: u8 = 128;

/// How the ink of two neighbours meets. It holds the pixels where both are
/// solid (or where one is solid right beside the other), and the thickest
/// column of that contact in pixels. The diagnosis prints that column to show
/// how heavy a join looks.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Contact {
    pixels: usize,
    thickest: usize,
}

fn contact(inked: &Inked, left: usize, right: usize) -> Contact {
    let (w, h) = (inked.width, inked.height);
    let a = &inked.glyphs[left];
    let b = &inked.glyphs[right];
    let solid_near = |x: usize, y: usize| {
        (y.saturating_sub(1)..=(y + 1).min(h - 1))
            .any(|yy| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|xx| b[yy * w + xx] >= SOLID))
    };
    let mut pixels = 0;
    let mut thickest = 0;
    for x in 0..w {
        let mut column = 0;
        for y in 0..h {
            if a[y * w + x] >= SOLID && solid_near(x, y) {
                pixels += 1;
                column += 1;
            }
        }
        thickest = thickest.max(column);
    }
    Contact { pixels, thickest }
}

const PPEM: f64 = 96.0;

fn shown(ds: &Path, name: &str) -> Value {
    ok(ds, &["glyph", "show", name])["glyph"].clone()
}

fn exists(ds: &Path, name: &str) -> bool {
    let out = loveletter()
        .arg("--font")
        .arg(ds)
        .args(["glyph", "show", name])
        .output()
        .unwrap();
    out.status.success()
}

/// The contact at the seam between the first two letters of a word, as the
/// browsers' shaper sets the word and, on macOS, as Core Text sets it.
fn first_seam(ds: &Path, ttf_path: &Path, ttf: &[u8], word: &str) -> Vec<(String, Contact)> {
    let mut out = Vec::new();
    let source_names = crate::fixtures::built_to_source(ttf_path);
    let line = shaped(ds, word);
    out.push((
        line[0].name.clone(),
        contact(&ink(ttf, &source_names, &line, PPEM), 0, 1),
    ));
    #[cfg(target_os = "macos")]
    {
        let line = core_text(ttf_path, word);
        out.push((
            line[0].name.clone(),
            contact(&ink(ttf, &source_names, &line, PPEM), 0, 1),
        ));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ttf_path;
    out
}

#[test]
fn capitals_lead_into_the_next_letter_and_stand_apart_when_set_so() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-cursive"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["font", "add-template", "cyrillic-cursive"]);
    // Join by ink and join score alone. The test below covers what the
    // readings of the capitals decide.
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let letters: Vec<&str> = joined["letters"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // The capitals of the cursive templates end on the low join, so they lead.
    for capital in ["S", "T", "Em-cy", "Ya-cy", "Ge-cy"] {
        assert!(letters.contains(&capital), "{capital} joins: {joined}");
        assert!(exists(&ds, &format!("{capital}.join_out")), "{capital}");
        // Only the leaving form exists: no letter ever enters a capital.
        assert!(!exists(&ds, &format!("{capital}.join_in_low")), "{capital}");
    }

    // The check scores a capital that leaves, and never a letter that joins into one.
    let check = ok(&ds, &["font", "join", "check", "--no-legibility"]);
    let pairs = check["pairs"].as_array().unwrap();
    assert!(
        pairs.iter().any(|p| p["left"] == "T"),
        "T is scored leaving"
    );
    assert!(
        !pairs.iter().any(|p| p["right"] == "T"),
        "nothing joins into T"
    );
    assert!(
        pairs
            .iter()
            .filter(|p| p["left"] == "T")
            .all(|p| p["broken"] == false),
        "T meets every letter after it"
    );

    // In the built font, the ink of the capital meets the ink of the next letter.
    let ttf_path = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf_path.to_str().unwrap()]);
    let ttf = std::fs::read(&ttf_path).unwrap();
    for word in ["Software", "Tolkien", "Москва", "Ярмарка", "Город"] {
        for (first, c) in first_seam(&ds, &ttf_path, &ttf, word) {
            assert!(first.ends_with(".join_out"), "{word} starts with {first}");
            assert!(
                c.pixels > 0,
                "{word}: the capital and the next letter stand apart"
            );
        }
    }

    // Set T apart: T loses its form, the word starts with the plain T, and
    // the glyph reports this. `auto` lets the shape decide again.
    let off = ok(&ds, &["glyph", "join", "T", "off"]);
    assert!(off.is_object(), "{off}");
    assert_eq!(shown(&ds, "T")["joins"], false);
    assert!(!exists(&ds, "T.join_out"));
    ok(&ds, &["font", "build", "--out", ttf_path.to_str().unwrap()]);
    assert_eq!(shaped(&ds, "Tolkien")[0].name, "T");
    ok(&ds, &["glyph", "join", "T", "auto"]);
    assert!(shown(&ds, "T")["joins"].is_null());
    assert!(exists(&ds, "T.join_out"));
    // A figure is not a letter that joins.
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["glyph", "join", "one", "on"])
        .output()
        .unwrap();
    assert!(!out.status.success());
}

/// A stand-in for `loveletter-ocr`. It reads each picture as the word at the
/// end of its name (`<n>-<joined|apart>-<word>.png`). The exception: when
/// `misreads` is set, it reads a joined Глеб as Плеб. It writes every call to
/// `calls.log` beside it.
#[cfg(unix)]
fn stand_in_reader(dir: &Path, misreads: bool) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    let misread = if misreads {
        r#"  if [ "$how" = joined ] && [ "$word" = "Глеб" ]; then word="Плеб"; fi"#
    } else {
        ""
    };
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
echo called >> "$(dirname "$0")/calls.log"
for picture in "$@"; do
  case "$picture" in *.png) ;; *) continue ;; esac
  base=$(basename "$picture" .png)
  rest=${{base#*-}}; how=${{rest%%-*}}; word=${{rest#*-}}
{misread}
  printf '{{"width":100,"height":20,"lines":[{{"text":"%s","box":[0,0,100,20]}}]}}\n' "$word"
done
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A joined Cyrillic hand, as the template draws it.
#[cfg(unix)]
fn cyrillic_cursive() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ds = crate::fixtures::font_into(
        &dir.path().join("font"),
        &["--family", "Demo", "--template", "cyrillic-cursive"],
        &[],
    );
    (dir, ds)
}

fn join_on_read_by(ds: &Path, reader: &Path, config: &Path, extra: &[&str]) -> Value {
    let out = loveletter()
        .env("LOVELETTER_OCR", reader)
        .env("LOVELETTER_CONFIG_DIR", config)
        .arg("--font")
        .arg(ds)
        .args(["font", "join", "on"])
        .args(extra)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(v["ok"] == true, "{v}");
    v["result"].clone()
}

/// Every file of a font folder, by path, with its bytes.
fn files(dir: &Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    std::fs::read(&p).unwrap(),
                );
            }
        }
    }
    out
}

/// Lesson 8: a joined Г made "Глеб" read as "Плеб". A capital stands apart when
/// its join makes a word misread and the word reads right with the capital
/// apart. The reply gives the misreading as the reason. The second `join on`
/// does not read anything again. This test sits below the UI layer because the
/// misreading comes from a stand-in reader, and the apps do not start with it.
#[cfg(unix)]
#[test]
fn a_capital_whose_join_misreads_a_word_stands_apart_and_says_why() {
    let (dir, ds) = cyrillic_cursive();
    let reader = stand_in_reader(dir.path(), true);
    let config = dir.path().join("config");
    let joined = join_on_read_by(&ds, &reader, &config, &[]);
    let capitals = &joined["capitals"];
    assert_eq!(capitals["by"], "legibility", "{capitals}");
    let skipped = joined["skipped"].as_array().unwrap();
    let ge = skipped
        .iter()
        .find(|s| s["glyph"] == "Ge-cy")
        .unwrap_or_else(|| panic!("Г stands apart: {joined}"));
    assert!(
        ge["reason"]
            .as_str()
            .unwrap()
            .starts_with("joined, Глеб read as Плеб"),
        "{ge}"
    );
    assert!(!exists(&ds, "Ge-cy.join_out"), "Г lost its form");
    // Every other capital read right, so it still leads.
    assert!(exists(&ds, "O-cy.join_out"));
    let words = capitals["words"].as_array().unwrap();
    let gleb = words.iter().find(|w| w["word"] == "Глеб").unwrap();
    assert_eq!(gleb["joined"], "Плеб");
    assert_eq!(gleb["apart"], "Глеб");
    assert_eq!(gleb["verdict"], "misread_joined");
    assert!(capitals["read_now"].as_u64().unwrap() > 0);

    // Run it again: every reading comes from the first run, and no new one is made.
    let calls = || std::fs::read_to_string(dir.path().join("calls.log")).unwrap_or_default();
    let before = calls();
    let again = join_on_read_by(&ds, &reader, &config, &[]);
    assert_eq!(calls(), before, "no reader started the second time");
    assert_eq!(again["capitals"]["read_now"], 0);
    assert!(again["capitals"]["from_earlier"].as_u64().unwrap() > 0);
    assert!(
        again["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["glyph"] == "Ge-cy")
    );
    assert!(again["reply"].is_null(), "nothing changed: {again}");

    // `glyph join Ge-cy on` joins it anyway, and the reading leaves it alone.
    ok(&ds, &["glyph", "join", "Ge-cy", "on"]);
    let forced = join_on_read_by(&ds, &reader, &config, &[]);
    assert!(exists(&ds, "Ge-cy.join_out"));
    assert!(
        !forced["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["glyph"] == "Ge-cy")
    );
}

/// Without a reader, `join on` joins the capitals by ink and join score, as
/// before, and reports that. It writes exactly the same files as
/// `--no-legibility`, and the same files as a reader that reads every word
/// right. This test sits below the UI layer because the environment decides
/// whether a reader is present, not the app.
#[test]
fn join_on_without_a_reader_joins_as_before_and_says_so() {
    let fresh = || {
        let dir = tempfile::tempdir().unwrap();
        let out = loveletter()
            .args(["font", "new"])
            .arg(dir.path().join("font"))
            .args(["--family", "Demo", "--template", "cyrillic-basic"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let ds = dir.path().join("font").join("Demo.designspace");
        ok(&ds, &["glyph", "derive", "--all"]);
        (dir, ds)
    };
    let (a, ds_a) = fresh();
    let (b, ds_b) = fresh();
    let without = join_on_read_by(
        &ds_a,
        &a.path().join("nowhere"),
        &a.path().join("config"),
        &["--force"],
    );
    assert_eq!(without["capitals"]["by"], "ink", "{without}");
    assert!(
        without["capitals"]["note"]
            .as_str()
            .unwrap()
            .contains("ink contact and join score alone"),
        "{without}"
    );
    let left_out = join_on_read_by(
        &ds_b,
        &b.path().join("nowhere"),
        &b.path().join("config"),
        &["--force", "--no-legibility"],
    );
    assert_eq!(left_out["capitals"]["by"], "ink");
    assert_eq!(without["letters"], left_out["letters"]);
    assert_eq!(without["skipped"], left_out["skipped"]);
    let ufo = |d: &tempfile::TempDir| files(&d.path().join("font").join("Demo-Regular.ufo"));
    let (fa, fb) = (ufo(&a), ufo(&b));
    assert_eq!(fa.keys().collect::<Vec<_>>(), fb.keys().collect::<Vec<_>>());
    for (path, bytes) in &fa {
        // The history records when each step was made; the rest of the font must match.
        if path.to_string_lossy().contains("history") {
            continue;
        }
        assert!(fb[path] == *bytes, "{} differs", path.display());
    }
    #[cfg(unix)]
    {
        let (c, ds_c) = fresh();
        let reader = stand_in_reader(c.path(), false);
        let read = join_on_read_by(&ds_c, &reader, &c.path().join("config"), &["--force"]);
        // Every word reads as written, so the reading changes nothing.
        assert_eq!(read["capitals"]["by"], "legibility");
        assert_eq!(read["letters"], left_out["letters"]);
        for (path, bytes) in ufo(&c) {
            if path.to_string_lossy().contains("history") {
                continue;
            }
            assert!(fb[&path] == bytes, "{} differs", path.display());
        }
    }
}
