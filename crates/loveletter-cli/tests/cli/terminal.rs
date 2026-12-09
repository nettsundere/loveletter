//! CLI blackbox test: `font add-template terminal` generates the terminal
//! symbols (box drawing, block elements, braille, Powerline) for the cell
//! and pen of a monospace font. The built TrueType contains every one of
//! them on the cell grid:
//! - a column of `│` and a row of `─` show no seam, when filled at a size
//!   where the cell edges fall between pixels;
//! - every box and block glyph stays inside its cell, plus the overlap that
//!   hides the seams;
//! - the braille dots sit on the 2×4 grid.
//!
//! This test sits below the UI layer because the built outlines and their
//! pixels are not visible through the accessibility tree.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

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
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

const CELL: f64 = 600.0;

/// A monospace font with the terminal symbols added, built.
fn built(dir: &Path) -> (PathBuf, Vec<u8>) {
    ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Term",
            "--monospace",
            "600",
        ],
    );
    let ds = dir.join("Term.designspace");
    let added = ok(Some(&ds), &["font", "add-template", "terminal"]);
    // 160 box and block characters, 256 braille patterns, 8 Powerline.
    assert_eq!(added["added"].as_array().unwrap().len(), 424, "{added}");
    let ttf = dir.join("Term.ttf");
    ok(
        Some(&ds),
        &["font", "build", "--out", ttf.to_str().unwrap(), "--check"],
    );
    (ds, std::fs::read(&ttf).unwrap())
}

fn chars() -> impl Iterator<Item = char> {
    (0x2500..=0x259F_u32)
        .chain(0x2800..=0x28FF)
        .chain(0xE0A0..=0xE0A3)
        .chain(0xE0B0..=0xE0B3)
        .filter_map(char::from_u32)
}

/// The line height that a terminal uses to stack rows, from the built font:
/// the hhea descender and ascender, plus its line gap.
fn line(ttf: &[u8]) -> (f64, f64) {
    let font = FontRef::new(ttf).unwrap();
    let hhea = font.hhea().unwrap();
    (
        f64::from(hhea.descender().to_i16()),
        f64::from(hhea.ascender().to_i16()) + f64::from(hhea.line_gap().to_i16()),
    )
}

/// Each contour of `c`'s outline as its bounds `[x0, y0, x1, y1]`.
fn contours(ttf: &[u8], c: char) -> Vec<[f64; 4]> {
    let font = FontRef::new(ttf).unwrap();
    let gid = font
        .charmap()
        .map(c)
        .unwrap_or_else(|| panic!("{c:?} is in the cmap"));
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

fn bounds(ttf: &[u8], c: char) -> [f64; 4] {
    contours(ttf, c)
        .into_iter()
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .unwrap_or_else(|| panic!("{c:?} has ink"))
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

/// Fill `c` `n` times in a row (or a column), one cell (or one line) apart,
/// at `ppem` pixels per em, as a terminal would set it. The cells start off
/// the pixel grid. Returns the coverage per pixel, row by row.
fn filled(ttf: &[u8], c: char, n: usize, ppem: f64, down: bool) -> (usize, usize, Vec<u8>) {
    let font = FontRef::new(ttf).unwrap();
    let upm = f64::from(font.head().unwrap().units_per_em());
    let (bottom, top) = line(ttf);
    let scale = ppem / upm;
    let gid = font.charmap().map(c).unwrap();
    let mut pen = SkiaPen(tiny_skia::PathBuilder::new());
    font.outline_glyphs()
        .get(gid)
        .unwrap()
        .draw(
            DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
            &mut pen,
        )
        .unwrap();
    let path = pen.0.finish().unwrap();
    let step = if down { top - bottom } else { CELL };
    let margin = 3.3;
    let (w, h) = if down {
        (
            CELL * scale + 2.0 * margin,
            step * n as f64 * scale + 2.0 * margin,
        )
    } else {
        (
            step * n as f64 * scale + 2.0 * margin,
            (top - bottom) * scale + 2.0 * margin,
        )
    };
    let mut pixmap = tiny_skia::Pixmap::new(w.ceil() as u32, h.ceil() as u32).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    for i in 0..n {
        let (dx, dy) = if down {
            (0.0, i as f64 * step)
        } else {
            (i as f64 * step, 0.0)
        };
        let to_pixels = tiny_skia::Transform::from_row(
            scale as f32,
            0.0,
            0.0,
            -scale as f32,
            (margin + dx * scale) as f32,
            (margin + (top + dy) * scale) as f32,
        );
        pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, to_pixels, None);
    }
    let alpha = pixmap.pixels().iter().map(|p| p.alpha()).collect();
    (pixmap.width() as usize, pixmap.height() as usize, alpha)
}

#[test]
fn the_terminal_template_is_listed_and_explains_itself() {
    let listed = ok(None, &["template", "list"]);
    let terminal = listed["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "terminal")
        .cloned()
        .unwrap_or_else(|| panic!("terminal is listed: {listed}"));
    assert_eq!(terminal["glyphs"], 424);
    // The template is generated for a font, so there is nothing to show
    // without one. The error explains how to get one.
    let shown = run(None, &["template", "show", "terminal"]);
    assert_eq!(shown["ok"], false, "{shown}");
    assert!(
        shown["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font add-template terminal"),
        "{shown}"
    );
}

#[test]
fn terminal_symbols_are_built_on_the_cell_grid_without_seams() {
    let dir = tempfile::tempdir().unwrap();
    let (ds, ttf) = built(dir.path());
    let font = FontRef::new(&ttf).unwrap();
    let (bottom, top) = line(&ttf);
    let mid = ((top + bottom) / 2.0).round();

    // Every symbol is in the built font, one cell wide.
    let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    for c in chars() {
        let gid = font
            .charmap()
            .map(c)
            .unwrap_or_else(|| panic!("{c:?} is in the cmap"));
        assert_eq!(metrics.advance_width(gid), Some(CELL as f32), "{c:?}");
    }

    // `│` spans the whole line and runs past it by the same overlap at the
    // top and bottom. `─` runs past the cell by that overlap on each side.
    let bar = bounds(&ttf, '│');
    let overlap = bar[3] - top;
    assert!(overlap > 0.0, "the line runs past the cell: {bar:?}");
    assert_eq!(bar[1], bottom - overlap, "{bar:?}");
    assert_eq!(bar[0] + bar[2], CELL, "centred: {bar:?}");
    let dash = bounds(&ttf, '─');
    assert_eq!([dash[0], dash[2]], [-overlap, CELL + overlap], "{dash:?}");
    assert_eq!(dash[1] + dash[3], 2.0 * mid, "centred: {dash:?}");
    // The cross and the full block fill the cell exactly, overlap included.
    let cell = [-overlap, bottom - overlap, CELL + overlap, top + overlap];
    assert_eq!(bounds(&ttf, '┼'), cell);
    assert_eq!(bounds(&ttf, '╬'), cell);
    assert_eq!(bounds(&ttf, '█'), cell);
    // The upper half block meets the lower half at the middle of the line.
    assert_eq!(bounds(&ttf, '▀')[1], bounds(&ttf, '▄')[3]);
    // No box or block glyph leaves its cell.
    for c in (0x2500..=0x259F_u32).filter_map(char::from_u32) {
        let b = bounds(&ttf, c);
        assert!(
            b[0] >= cell[0] && b[1] >= cell[1] && b[2] <= cell[2] && b[3] <= cell[3],
            "{c:?} leaves its cell: {b:?}"
        );
    }

    // No seams: with the cell edges between pixels, a column of `│` and a
    // row of `─` are as solid where cells meet as inside a cell.
    for ppem in [13.7, 17.3, 31.9] {
        let (w, h, column) = filled(&ttf, '│', 6, ppem, true);
        let x = (0..w).max_by_key(|&x| column[(h / 2) * w + x]).unwrap();
        let inside = column[(h / 2) * w + x];
        assert!(inside >= 200, "the line is ink at {ppem} ppem: {inside}");
        let first = (0..h).find(|&y| column[y * w + x] >= inside).unwrap();
        let last = (0..h).rev().find(|&y| column[y * w + x] >= inside).unwrap();
        for y in first..=last {
            assert!(
                u16::from(column[y * w + x]) + 2 >= u16::from(inside),
                "a seam in the column at {ppem} ppem, row {y}: {} against {inside}",
                column[y * w + x]
            );
        }
        let (w, h, row) = filled(&ttf, '─', 8, ppem, false);
        let y = (0..h).max_by_key(|&y| row[y * w + w / 2]).unwrap();
        let inside = row[y * w + w / 2];
        let first = (0..w).find(|&x| row[y * w + x] >= inside).unwrap();
        let last = (0..w).rev().find(|&x| row[y * w + x] >= inside).unwrap();
        for x in first..=last {
            assert!(
                u16::from(row[y * w + x]) + 2 >= u16::from(inside),
                "a seam in the row at {ppem} ppem, column {x}: {} against {inside}",
                row[y * w + x]
            );
        }
    }

    // Braille: the eight dots of `⣿` sit at the centres of a 2×4 grid
    // over the cell, all the same size.
    let dots = contours(&ttf, '⣿');
    assert_eq!(dots.len(), 8, "{dots:?}");
    let height = top - bottom;
    for d in &dots {
        let (cx, cy) = ((d[0] + d[2]) / 2.0, (d[1] + d[3]) / 2.0);
        let col = [CELL / 4.0, 3.0 * CELL / 4.0]
            .iter()
            .any(|x| (cx - x).abs() <= 1.0);
        let row = (0..4).any(|r| (cy - (top - height * f64::from(2 * r + 1) / 8.0)).abs() <= 1.0);
        assert!(col && row, "dot {d:?} is off the grid");
        assert!(((d[2] - d[0]) - (dots[0][2] - dots[0][0])).abs() <= 1.0);
    }
    // One dot (`⠁`, dot 1) is the top left one.
    let one = contours(&ttf, '⠁');
    assert_eq!(one.len(), 1);
    assert!(((one[0][0] + one[0][2]) / 2.0 - CELL / 4.0).abs() <= 1.0);
    assert!(((one[0][1] + one[0][3]) / 2.0 - (top - height / 8.0)).abs() <= 1.0);

    // The template has nothing left to add. The reply reports that, with a
    // next step.
    let again = run(Some(&ds), &["font", "add-template", "terminal"]);
    assert_eq!(again["ok"], false, "{again}");
    assert!(again["error"]["hint"].as_str().is_some(), "{again}");
    // `check` does not count it as a fault when the symbols reach past the
    // line.
    let problems = ok(Some(&ds), &["check"]);
    let named = problems["problems"].to_string();
    assert!(!named.contains("uni2502"), "{named}");
}

#[test]
fn terminal_symbols_follow_the_pen_and_the_cell_in_the_same_step() {
    let dir = tempfile::tempdir().unwrap();
    let ds = dir.path().join("Term.designspace");
    ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Term",
            "--monospace",
            "600",
        ],
    );
    ok(Some(&ds), &["font", "add-template", "terminal"]);
    let bar = ok(Some(&ds), &["glyph", "show", "uni2502"])["glyph"].clone();
    assert_eq!(bar["terminal_symbol"]["kind"], "box", "{bar}");
    assert_eq!(bar["terminal_symbol"]["up"], "light", "{bar}");
    let line_weight = || {
        let b = ok(Some(&ds), &["glyph", "measure", "uni2502"])["bbox"].clone();
        b[2].as_f64().unwrap() - b[0].as_f64().unwrap()
    };
    let before = line_weight();

    // With a heavier pen, the box line becomes heavier in the same change.
    let mut pen = ok(Some(&ds), &["font", "info"])["style"]["pen"].clone();
    let width = pen["width"].as_f64().unwrap();
    pen["width"] = serde_json::json!(width * 1.5);
    let r = ok(Some(&ds), &["font", "set-style", "--pen", &pen.to_string()]);
    assert!(
        r.to_string().contains("uni2502"),
        "redrawn in the reply: {r}"
    );
    let heavier = line_weight();
    assert!(
        (heavier - before * 1.5).abs() <= 2.0,
        "the line follows the pen: {before} -> {heavier}"
    );

    // With a wider cell, the symbols take the new advance and reach its
    // edge.
    ok(Some(&ds), &["font", "set-monospace", "--advance", "640"]);
    let dash = ok(Some(&ds), &["glyph", "show", "uni2500"])["glyph"].clone();
    assert_eq!(dash["advance"], 640.0);
    let b = ok(Some(&ds), &["glyph", "measure", "uni2500"])["bbox"].clone();
    assert!(
        b[2].as_f64().unwrap() > 640.0,
        "─ reaches past the new cell: {b}"
    );

    // Undo the cell and the pen, named by id. The line goes back with them.
    let history = ok(Some(&ds), &["history"]);
    let ids: Vec<String> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["applied"] == true)
        .take(2)
        .map(|e| e["id"].to_string())
        .collect();
    let mut args = vec!["undo"];
    for id in &ids {
        args.extend(["--id", id.as_str()]);
    }
    ok(Some(&ds), &args);
    assert!(
        (line_weight() - before).abs() <= 0.5,
        "undo brings the line back: {before} -> {}",
        line_weight()
    );
    assert_eq!(
        ok(Some(&ds), &["glyph", "show", "uni2500"])["glyph"]["advance"],
        600.0
    );
    // After a hand edit, the symbol belongs to the designer, and it no
    // longer follows the pen and cell.
    ok(
        Some(&ds),
        &[
            "glyph",
            "set-shapes",
            "uni2502",
            "--shapes",
            r#"[{"kind":"rectangle","cx":300,"cy":350,"width":40,"height":1300}]"#,
        ],
    );
    let edited = ok(Some(&ds), &["glyph", "show", "uni2502"])["glyph"].clone();
    assert!(edited["terminal_symbol"].is_null(), "{edited}");
    pen["width"] = serde_json::json!(width * 2.0);
    ok(Some(&ds), &["font", "set-style", "--pen", &pen.to_string()]);
    assert!((line_weight() - 40.0).abs() <= 1.0, "a hand edit stays");
}
