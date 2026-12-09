//! CLI blackbox test: a variable build reads correctly at every weight. The
//! font is built with `font build --variable` from a Light and a Bold master.
//! The built file is then filled at the default weight and at the heaviest
//! weight, as a text engine fills it. The test checks that:
//!
//! - an `o` keeps its counter open;
//! - the glyphs whose parts run together in the bold (`%`, `№`) build and draw;
//! - the masters are offered as named instances;
//! - the outlines ship as curves, not as hundreds of short lines.
//!
//! This test sits below the UI layer because the apps draw with loveletter's
//! own renderer, not from the built variable file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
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

fn run(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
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

/// The glyph for `ch` filled at `weight`, one font unit to a pixel, as rows of
/// coverage from the top, with the box of the ink.
struct Filled {
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

impl Filled {
    fn at(&self, x: usize, y: usize) -> u8 {
        self.alpha[y * self.width + x]
    }
    fn inked(&self) -> usize {
        self.alpha.iter().filter(|a| **a >= 128).count()
    }
}

fn fill(ttf: &[u8], ch: char, weight: f32) -> Filled {
    let font = FontRef::new(ttf).unwrap();
    let location = font.axes().location([("wght", weight)]);
    let gid = font
        .charmap()
        .map(ch)
        .unwrap_or_else(|| panic!("{ch} is mapped"));
    let mut pen = SkiaPen(tiny_skia::PathBuilder::new());
    font.outline_glyphs()
        .get(gid)
        .unwrap()
        .draw(
            DrawSettings::unhinted(Size::unscaled(), LocationRef::from(&location)),
            &mut pen,
        )
        .unwrap();
    let path = pen
        .0
        .finish()
        .unwrap_or_else(|| panic!("{ch} has ink at {weight}"));
    let b = path.bounds();
    let (width, height) = (
        (b.width().ceil() as usize) + 4,
        (b.height().ceil() as usize) + 4,
    );
    let mut pixmap = tiny_skia::Pixmap::new(width as u32, height as u32).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    let to_pixels =
        tiny_skia::Transform::from_row(1.0, 0.0, 0.0, -1.0, 2.0 - b.left(), 2.0 + b.bottom());
    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, to_pixels, None);
    Filled {
        width,
        height,
        alpha: pixmap.pixels().iter().map(|c| c.alpha()).collect(),
    }
}

/// The points of the glyph for `ch` in the built `glyf` table, and whether the
/// glyph marks its contours as overlapping.
fn points(ttf: &[u8], ch: char) -> (usize, bool) {
    let font = FontRef::new(ttf).unwrap();
    let gid = font.charmap().map(ch).unwrap();
    let glyf = font.glyf().unwrap();
    let loca = font.loca(None).unwrap();
    match loca.get_glyf(gid, &glyf).unwrap() {
        Some(read_fonts::tables::glyf::Glyph::Simple(g)) => {
            (g.num_points(), g.has_overlapping_contours())
        }
        _ => (0, false),
    }
}

#[test]
fn a_variable_build_keeps_its_counters_open_and_names_its_masters() {
    let dir = tempfile::tempdir().unwrap();
    run(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    let ds = ds.as_path();
    run(Some(ds), &["font", "add-template", "cyrillic-basic"]);
    run(Some(ds), &["glyph", "derive", "--all"]);
    run(
        Some(ds),
        &[
            "font",
            "set-axes",
            "--axes",
            r#"[{"name":"Weight","tag":"wght","minimum":300,"default":400,"maximum":700}]"#,
        ],
    );
    run(
        Some(ds),
        &[
            "font",
            "set-master",
            "--name",
            "Light",
            "--location",
            r#"{"Weight":300}"#,
            "--pen",
            r#"{"shape":"ellipse","width":50,"contrast":0.1}"#,
        ],
    );
    // Heavy enough that the parts of `%` and `№` run together when every
    // stroke is merged into one outline, and the review reports it.
    run(
        Some(ds),
        &[
            "font",
            "set-master",
            "--name",
            "Bold",
            "--location",
            r#"{"Weight":700}"#,
            "--pen",
            r#"{"shape":"ellipse","width":175,"contrast":0.1}"#,
        ],
    );
    for glyph in ["percent", "numero"] {
        let review = run(Some(ds), &["glyph", "review", glyph]);
        assert!(
            review["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "counter_closes_at_master"),
            "{glyph}: {review}"
        );
    }

    let out = dir.path().join("Demo-VF.ttf");
    let built = run(
        Some(ds),
        &[
            "font",
            "build",
            "--variable",
            "--check",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(built["axes"], 1, "{built}");
    let ttf = std::fs::read(&out).unwrap();

    // Every master is a named instance, lightest first.
    let font = FontRef::new(&ttf).unwrap();
    let names: Vec<String> = font
        .named_instances()
        .iter()
        .map(|i| {
            font.localized_strings(i.subfamily_name_id())
                .english_or_first()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(names, ["Light", "Regular", "Bold"]);

    // The counter of `o` stays empty at the default and at the heaviest
    // weight: its middle is empty, with ink on both sides along the middle row.
    for weight in [400.0, 700.0] {
        let o = fill(&ttf, 'o', weight);
        let (cx, cy) = (o.width / 2, o.height / 2);
        assert_eq!(o.at(cx, cy), 0, "the counter of o is filled at {weight}");
        let row: Vec<u8> = (0..o.width).map(|x| o.at(x, cy)).collect();
        let left = row[..cx].iter().any(|a| *a >= 128);
        let right = row[cx..].iter().any(|a| *a >= 128);
        assert!(left && right, "the o has its ring at {weight}");
        let open = row.iter().filter(|a| **a == 0).count();
        assert!(open > o.width / 5, "the counter of o is a slit at {weight}");
    }
    // `%` and `№` draw at both weights, heavier in the bold.
    for ch in ['%', '№'] {
        let regular = fill(&ttf, ch, 400.0).inked();
        let bold = fill(&ttf, ch, 700.0).inked();
        assert!(regular > 0 && bold > regular, "{ch}: {regular} then {bold}");
    }
    // Curves, not hundreds of short lines: an `o` takes tens of points.
    let (o_points, _) = points(&ttf, 'o');
    assert!(o_points > 0 && o_points < 100, "o ships {o_points} points");
    // The strokes of `x` cross as two contours, and the glyph marks this, so
    // that a rasteriser fills the crossing as one shape.
    let (_, overlaps) = points(&ttf, 'x');
    assert!(overlaps, "x carries the overlap flag");
}
