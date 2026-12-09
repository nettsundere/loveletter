//! CLI blackbox test: the letters of a joined font touch on the page.
//!
//! The test builds the font with `font build`. It shapes a word with `shape`,
//! the same shaper that the browsers use. On macOS it also shapes the word
//! with Core Text, the engine that every Mac app draws with. It then fills
//! the built outlines at the positions that each engine gave. The ink of
//! every two neighbours in a word must meet at the seam.
//!
//! The glyph names and the `curs` anchors can all be right while the letters
//! still do not touch, so this test reads the pixels. It sits below the UI
//! layer because the apps draw with loveletter's own renderer, not with a
//! text engine that reads the built file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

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

/// A glyph at the place where a text engine put it, in font units, y up.
#[derive(Debug, Clone)]
struct Placed {
    name: String,
    x: f64,
    y: f64,
}

/// The glyphs that `shape` places for `text`, as pen positions plus
/// offsets.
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

/// The glyphs that Core Text places for `text` in the built font. The size
/// is one em per font unit, so that the positions are in font units. A
/// small Swift helper calls `CTLine`, which every AppKit text view uses.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str) -> Vec<Placed> {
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
            name: g["glyph"].as_str().unwrap().to_owned(),
            x: g["x"].as_f64().unwrap(),
            y: g["y"].as_f64().unwrap(),
        })
        .collect()
}

/// The ink of each glyph, filled alone at `ppem` pixels per em, as coverage
/// (0–255) on one canvas that fits the whole line.
struct Inked {
    width: usize,
    height: usize,
    glyphs: Vec<Vec<u8>>,
}

fn ink(ttf: &[u8], line: &[Placed], ppem: f64) -> Inked {
    let font = FontRef::new(ttf).unwrap();
    let upm = f64::from(font.head().unwrap().units_per_em());
    let post = font.post().unwrap();
    let count = font.maxp().unwrap().num_glyphs();
    let by_name: std::collections::HashMap<String, GlyphId16> = (0..count)
        .filter_map(|i| {
            let gid = GlyphId16::new(i);
            post.glyph_name(gid).map(|n| (n.to_owned(), gid))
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

/// The coverage at which a reader sees ink: at least half covered.
const SOLID: u8 = 128;

/// How the ink of two neighbours meets. It counts the pixels where both are
/// solid, or where one is solid right beside the other's. It also gives the
/// thickest column of that contact in pixels. The diagnosis prints that
/// column to show how heavy a join looks.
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

/// The contact at every seam inside a word: `(left, right, contact)`.
fn seams(ttf: &[u8], line: &[Placed], ppem: f64) -> Vec<(String, String, Contact)> {
    let inked = ink(ttf, line, ppem);
    (1..line.len())
        .filter(|&i| line[i - 1].name != "space" && line[i].name != "space")
        .map(|i| {
            (
                line[i - 1].name.clone(),
                line[i].name.clone(),
                contact(&inked, i - 1, i),
            )
        })
        .collect()
}

/// The seams inside a word where the solid ink of the two letters does not
/// meet at `ppem`.
fn apart(ttf: &[u8], line: &[Placed], ppem: f64) -> Vec<(String, String, Contact)> {
    seams(ttf, line, ppem)
        .into_iter()
        .filter(|(_, _, c)| c.pixels == 0)
        .collect()
}

/// A diagnosis aid, not a guard: it prints the contact at every seam of a
/// built font that the person names, through each engine.
/// `JOINED_TTF=... JOINED_TEXT=...`
#[test]
#[ignore = "diagnosis: reads a font named by JOINED_TTF"]
fn print_the_seams_of_a_built_font() {
    let ttf_path = PathBuf::from(std::env::var("JOINED_TTF").unwrap());
    let source = PathBuf::from(std::env::var("JOINED_SOURCE").unwrap());
    let text = std::env::var("JOINED_TEXT").unwrap_or_else(|_| "minimum looks loper".into());
    let ppem: f64 = std::env::var("JOINED_PPEM")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(96.0);
    let ttf = std::fs::read(&ttf_path).unwrap();
    let line = shaped(&source, &text);
    for (l, r, c) in seams(&ttf, &line, ppem) {
        println!("shape {l:>28} {r:<28} {c:?}");
    }
    #[cfg(target_os = "macos")]
    for (l, r, c) in seams(&ttf, &core_text(&ttf_path, &text), ppem) {
        println!("ct    {l:>28} {r:<28} {c:?}");
    }
}

/// The words in which the seams are read. They contain every lowercase join
/// that is common in running text, low and high (o, v, w and r leave high).
const WORDS: &str = "minimum looks loper nve chance";

/// The pixels per em at which the seams are read: a heading on screen, and
/// the size at which the joins were reported broken.
const PPEM: f64 = 96.0;

/// A latin-basic font, joined, and written with a broad nib. The edge of
/// the nib runs at the angle at which the joins of a hand rise (35°, the
/// Lords pen).
fn broad_nib_joined_font() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["glyph", "derive", "--all"]);
    let mut pen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    pen["shape"] = "rect".into();
    pen["width"] = 110.0.into();
    pen["contrast"] = 0.85.into();
    pen["angle_deg"] = 35.0.into();
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    // A kerned pair gives the built font a `latn` entry of its own.
    ok(&ds, &["kern", "set", "T", "o", "--", "-40"]);
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    (dir, ds)
}

fn build(ds: &Path, dir: &Path) -> (PathBuf, Vec<u8>) {
    let out = dir.join("Demo.ttf");
    ok(ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let bytes = std::fs::read(&out).unwrap();
    (out, bytes)
}

/// This test checks three things about the built font:
/// - every seam of a joined word meets in solid ink, when set by the shaper
///   that the browsers use and by Core Text;
/// - the joins of a broad nib keep off the nib's own edge, where the pen
///   draws only a hairline;
/// - a Latin run reaches every feature.
///
/// It is one test with one joined font, because joining a font is the slow
/// part.
#[test]
fn joined_letters_meet_in_solid_ink_in_real_text_engines() {
    let (dir, ds) = broad_nib_joined_font();
    let style = ok(&ds, &["font", "join", "style"])["style"].clone();
    let low_angle = style["low_angle_deg"].as_f64().unwrap();
    assert!(
        (low_angle - 35.0).abs() >= 20.0,
        "the low join runs along the nib: {style}"
    );
    let (ttf_path, ttf) = build(&ds, dir.path());
    assert_every_feature_reached_from_latin(&ttf);

    let line = shaped(&ds, WORDS);
    let gaps = apart(&ttf, &line, PPEM);
    assert!(gaps.is_empty(), "seams whose ink does not meet: {gaps:?}");

    #[cfg(target_os = "macos")]
    {
        let line = core_text(&ttf_path, WORDS);
        let gaps = apart(&ttf, &line, PPEM);
        assert!(gaps.is_empty(), "seams Core Text sets apart: {gaps:?}");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ttf_path;

    // The check can detect a gap: the same words with the joins taken out
    // stand apart.
    ok(&ds, &["font", "join", "off"]);
    let (_, ttf) = build(&ds, dir.path());
    let line = shaped(&ds, "nn");
    assert_eq!(apart(&ttf, &line, PPEM).len(), 1, "unjoined n n touch");
}

/// A Latin run reaches the joins of the built font, not only the default
/// script. Once the font has kerning, the compiler gives `kern` a `latn`
/// entry, and a text engine then looks no further than that entry. Every
/// feature of the font (`curs`, `mark`, `calt`) is under that entry too.
fn assert_every_feature_reached_from_latin(ttf: &[u8]) {
    let font = FontRef::new(ttf).unwrap();
    let features_under = |list: &read_fonts::tables::layout::ScriptList,
                          features: &read_fonts::tables::layout::FeatureList,
                          tag: &[u8; 4]| {
        let record = list
            .script_records()
            .iter()
            .find(|r| r.script_tag() == read_fonts::types::Tag::new(tag))?;
        let script = record.script(list.offset_data()).ok()?;
        let lang = script.default_lang_sys()?.ok()?;
        Some(
            lang.feature_indices()
                .iter()
                .map(|i| {
                    features.feature_records()[usize::from(i.get())]
                        .feature_tag()
                        .to_string()
                })
                .collect::<Vec<_>>(),
        )
    };
    let gpos = font.gpos().unwrap();
    let (scripts, features) = (gpos.script_list().unwrap(), gpos.feature_list().unwrap());
    let latin = features_under(&scripts, &features, b"latn").expect("GPOS has a latn entry");
    let default = features_under(&scripts, &features, b"DFLT").expect("GPOS has a DFLT entry");
    assert!(latin.iter().any(|t| t == "curs"), "GPOS latn: {latin:?}");
    for tag in &default {
        assert!(latin.contains(tag), "{tag} is under DFLT only: {latin:?}");
    }
    let gsub = font.gsub().unwrap();
    let (scripts, features) = (gsub.script_list().unwrap(), gsub.feature_list().unwrap());
    let latin = features_under(&scripts, &features, b"latn").expect("GSUB has a latn entry");
    assert!(latin.iter().any(|t| t == "calt"), "GSUB latn: {latin:?}");
}

/// A letter drawn to join still meets its neighbour in solid ink after it
/// is spaced. Its entry and exit strokes stretch or shrink to the new
/// edges. So `nn`, set by the shaper and by Core Text, touches after
/// `glyph set-sidebearings` and `font space`. The anchors can follow the
/// edges while the strokes still stop short of them, so this test reads
/// the pixels.
#[test]
fn a_letter_drawn_to_join_meets_its_neighbour_in_ink_once_spaced() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-cursive"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["glyph", "derive", "--all"]);
    let m = ok(&ds, &["glyph", "measure", "n"]);
    let left = m["left_sidebearing"].as_f64().unwrap() + 20.0;
    let right = m["right_sidebearing"].as_f64().unwrap() - 20.0;
    ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "n",
            "--left",
            &left.to_string(),
            "--right",
            &right.to_string(),
        ],
    );
    for spaced_by in ["glyph set-sidebearings", "font space"] {
        if spaced_by == "font space" {
            ok(&ds, &["font", "space"]);
        }
        let (ttf_path, ttf) = build(&ds, dir.path());
        let line = shaped(&ds, "nnn");
        assert_eq!(seams(&ttf, &line, PPEM).len(), 2, "{line:?}");
        let gaps = apart(&ttf, &line, PPEM);
        assert!(gaps.is_empty(), "after {spaced_by}: {gaps:?}");
        #[cfg(target_os = "macos")]
        {
            let line = core_text(&ttf_path, "nnn");
            let gaps = apart(&ttf, &line, PPEM);
            assert!(gaps.is_empty(), "Core Text, after {spaced_by}: {gaps:?}");
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ttf_path;
    }
}
