//! CLI blackbox tests: TrueType hints written from the skeleton. A built
//! font carries `cvt`, `fpgm`, `prep`, `gasp` and glyph programs. The tests
//! run it through skrifa's TrueType interpreter, which ports FreeType's
//! behaviour. At text sizes, the zone edges land on whole pixels. The stems
//! are a whole number of pixels wide where nothing smooths them, and keep the
//! width that was drawn where the rasteriser smooths. At every size from 9 to 24
//! pixels, no glyph program fails or throws a point far away.
//!
//! CLI e2e rather than a blackbox UI scenario: what is checked is the font
//! file and how a rasteriser runs its instructions, which no accessibility
//! tree shows.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::types::{GlyphId, Tag};
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, Target};

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success() && v["ok"] == true, v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success, "{args:?}: {v}");
    v["result"].clone()
}

/// A Latin font with every placeholder accepted, as a designer starts one.
fn derived_font() -> (tempfile::TempDir, PathBuf) {
    // Square ends with a pen of 80: every point of a straight letter lies on
    // a stem edge or a line, and the hints put those on the pixel grid. The
    // curve of a round end is not an edge (see the round-end test below).
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[
            &[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"ellipse","width":80,"contrast":0.1}"#,
                "--rules",
                r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.15}"#,
            ],
            &["glyph", "derive", "--all"],
        ],
    )
}

/// The template's own round ends: the top of a stem lands on a whole pixel,
/// as a square end does, and its sides land on whole columns. Only the curve
/// of the cap lies between them.
#[test]
fn a_round_end_lands_its_top_on_a_pixel() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(&ds, &["glyph", "derive", "--all"]);
    let (_, bytes) = built(dir.path(), &ds, &[]);
    let font = FontRef::new(&bytes).unwrap();
    for ppem in [11.0, 12.0, 13.0] {
        let strong = instance(&font, ppem, STRONG);
        let pts = points(&font, gid(&font, 'l'), ppem, Some(&strong));
        let top = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let bottom = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let left = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let right = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        for edge in [top, bottom, left, right] {
            assert!(whole(edge), "l at {ppem}px: {pts:?}");
        }
    }
}

/// The font built and hinted, as `font build` writes it.
fn built(dir: &Path, ds: &Path, extra: &[&str]) -> (Value, Vec<u8>) {
    let out = dir.join("Demo.ttf");
    let mut args = vec!["font", "build", "--out", out.to_str().unwrap()];
    args.extend(extra);
    let reply = ok(ds, &args);
    (reply, std::fs::read(&out).unwrap())
}

#[derive(Default)]
struct Points(Vec<(f32, f32)>);

impl OutlinePen for Points {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push((x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push((x, y));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.extend([(cx0, cy0), (x, y)]);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.extend([(cx0, cy0), (cx1, cy1), (x, y)]);
    }
    fn close(&mut self) {}
}

/// Full hinting, both directions: what a monochrome or "strong" rasteriser does.
const STRONG: Target = Target::Mono;

/// Grey smoothing as FreeType draws by default: only vertical hints move points.
fn smooth() -> Target {
    Target::Smooth {
        mode: skrifa::outline::SmoothMode::Normal,
        symmetric_rendering: true,
        preserve_linear_metrics: false,
    }
}

fn instance(font: &FontRef, ppem: f32, target: Target) -> HintingInstance {
    let hinter = HintingInstance::new(
        &font.outline_glyphs(),
        Size::new(ppem),
        LocationRef::default(),
        HintingOptions {
            engine: Engine::Interpreter,
            target,
        },
    )
    .unwrap();
    assert!(
        hinter.is_enabled(),
        "the font program and prep ran at {ppem}px"
    );
    hinter
}

/// A glyph's outline points at `ppem`, hinted by `hinter` or not, in pixels.
fn points(
    font: &FontRef,
    gid: GlyphId,
    ppem: f32,
    hinter: Option<&HintingInstance>,
) -> Vec<(f32, f32)> {
    let glyphs = font.outline_glyphs();
    let glyph = glyphs.get(gid).unwrap();
    let mut pen = Points::default();
    let settings = match hinter {
        // Pedantic mode: an instruction that fails is an error, not a silent
        // fall-back to the unhinted outline.
        Some(h) => DrawSettings::hinted(h, true),
        None => DrawSettings::unhinted(Size::new(ppem), LocationRef::default()),
    };
    glyph.draw(settings, &mut pen).unwrap();
    pen.0
}

fn gid(font: &FontRef, c: char) -> GlyphId {
    font.charmap().map(c).unwrap()
}

fn whole(v: f32) -> bool {
    (v - v.round()).abs() < 1e-3
}

fn extent(pts: &[(f32, f32)], y: bool) -> (f32, f32) {
    let vals = pts.iter().map(|p| if y { p.1 } else { p.0 });
    (
        vals.clone().fold(f32::INFINITY, f32::min),
        vals.fold(f32::NEG_INFINITY, f32::max),
    )
}

#[test]
fn a_built_font_carries_hints_written_from_its_skeleton() {
    let (dir, ds) = derived_font();
    let (reply, bytes) = built(dir.path(), &ds, &[]);
    let hinting = &reply["hinting"];
    assert_eq!(hinting["hinted"], true, "{hinting}");
    assert!(hinting["glyphs_hinted"].as_u64().unwrap() > 50, "{hinting}");
    // The zones are the font's own lines, the overshoot the style's.
    let zones = hinting["zones"].as_array().unwrap();
    let x_height = zones.iter().find(|z| z["line"] == "x_height").unwrap();
    assert_eq!(x_height["flat"], 500.0);
    assert_eq!(x_height["overshoot"], 510.0);
    assert!(
        hinting["vertical_stems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_f64() == Some(80.0)),
        "the pen's 80-unit stem is a shared width: {hinting}"
    );

    let font = FontRef::new(&bytes).unwrap();
    for tag in [b"fpgm", b"prep", b"cvt ", b"gasp"] {
        assert!(
            font.table_data(Tag::new(tag)).is_some(),
            "the font has {}",
            String::from_utf8_lossy(tag)
        );
    }
    let glyf = font.glyf().unwrap();
    let loca = font.loca(None).unwrap();
    for c in ['o', 'n', 'H', 'l'] {
        let Some(read_fonts::tables::glyf::Glyph::Simple(g)) =
            loca.get_glyf(gid(&font, c), &glyf).unwrap()
        else {
            panic!("{c} is a simple glyph");
        };
        assert!(!g.instructions().is_empty(), "{c} carries a program");
    }
    // Smoothed only up to 8px, grid-fitted and smoothed from 9px up.
    let gasp = font.gasp().unwrap();
    let ranges: Vec<(u16, u16)> = gasp
        .gasp_ranges()
        .iter()
        .map(|r| (r.range_max_ppem(), r.range_gasp_behavior().bits()))
        .collect();
    assert_eq!(ranges, vec![(8, 0x000A), (0xFFFF, 0x000F)]);
}

#[test]
fn an_unhinted_build_still_ships_gasp() {
    let (dir, ds) = derived_font();
    let (reply, bytes) = built(dir.path(), &ds, &["--no-hint"]);
    assert_eq!(reply["hinting"]["hinted"], false);
    let font = FontRef::new(&bytes).unwrap();
    assert!(font.table_data(Tag::new(b"fpgm")).is_none());
    assert!(font.table_data(Tag::new(b"prep")).is_none());
    let gasp = font.gasp().unwrap();
    let ranges: Vec<(u16, u16)> = gasp
        .gasp_ranges()
        .iter()
        .map(|r| (r.range_max_ppem(), r.range_gasp_behavior().bits()))
        .collect();
    assert_eq!(
        ranges,
        vec![(0xFFFF, 0x000A)],
        "smoothing alone at every size"
    );
}

#[test]
fn hint_check_says_what_the_skeleton_gave_each_glyph() {
    let (_dir, ds) = derived_font();
    let report = ok(&ds, &["font", "hint", "check", "--glyphs", "o,H,l"]);
    assert_eq!(report["hinted"], true);
    let glyphs = report["glyphs"].as_array().unwrap();
    assert_eq!(glyphs.len(), 3, "{report}");
    let row = |name: &str| glyphs.iter().find(|g| g["glyph"] == name).unwrap().clone();

    let o = row("o");
    assert_eq!(o["skeleton"], true);
    assert_eq!(o["state"], "hinted", "{o}");
    let zones = o["zones"].as_array().unwrap();
    for line in ["x_height", "baseline"] {
        let z = zones.iter().find(|z| z["line"] == line).unwrap();
        assert_eq!(z["overshoot"], true, "o overshoots the {line}: {o}");
        assert_eq!(z["hinted"], true, "{o}");
    }
    let stems = o["stems"].as_array().unwrap();
    assert_eq!(
        stems.iter().filter(|s| s["kind"] == "vertical").count(),
        2,
        "{o}"
    );
    assert_eq!(
        stems.iter().filter(|s| s["kind"] == "horizontal").count(),
        2,
        "{o}"
    );
    assert!(stems.iter().all(|s| s["hinted"] == true), "{o}");

    let h = row("H");
    let stems = h["stems"].as_array().unwrap();
    assert_eq!(stems.len(), 3, "two stems and the bar: {h}");
    assert!(stems.iter().all(|s| s["hinted"] == true), "{h}");
    assert!(h["instructions"].as_u64().unwrap() > 0);

    // Plain error with a next step for a glyph the font does not have.
    let (success, v) = run(&ds, &["font", "hint", "check", "--glyphs", "nosuch"]);
    assert!(!success);
    assert_eq!(v["error"]["code"], "not_found", "{v}");
    assert!(
        v["error"]["message"].as_str().unwrap().contains("nosuch"),
        "{v}"
    );
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("glyph list"),
        "{v}"
    );
}

#[test]
fn at_text_sizes_edges_land_on_pixels_and_stems_are_whole_pixels() {
    let (dir, ds) = derived_font();
    let (_, bytes) = built(dir.path(), &ds, &[]);
    let font = FontRef::new(&bytes).unwrap();
    for ppem in [11.0, 12.0, 13.0] {
        let strong = instance(&font, ppem, STRONG);
        let smooth = instance(&font, ppem, smooth());
        // Letters made of stems, bars and lines: every point of the hinted
        // outline sits on the pixel grid. So every stem, bar and line is a
        // whole number of pixels. The same holds for `E` and `T`, except
        // for the free tips of their arms, which are not stem edges.
        for c in ['H', 'l', 'E', 'T'] {
            let pts = points(&font, gid(&font, c), ppem, Some(&strong));
            let rows = pts.iter().all(|p| whole(p.1));
            let columns = matches!(c, 'E' | 'T') || pts.iter().all(|p| whole(p.0));
            assert!(rows && columns, "{c} at {ppem}px: {pts:?}");
            // Where the rasteriser smooths, the letter's top and bottom are
            // on the grid, and its bars keep their width (see the test of
            // the ink below).
            let ys = extent(&points(&font, gid(&font, c), ppem, Some(&smooth)), true);
            assert!(whole(ys.0) && whole(ys.1), "{c} smooth at {ppem}px: {ys:?}");
        }
        // Round and diagonal letters: the edges at the baseline and x-height
        // (with their overshoots) land on pixel rows. At these sizes, round
        // letters sit on the same rows as flat ones.
        let flat = extent(&points(&font, gid(&font, 'x'), ppem, Some(&smooth)), true);
        assert!(whole(flat.0) && whole(flat.1), "x at {ppem}px: {flat:?}");
        assert_eq!(flat.0, 0.0, "x stands on the baseline");
        for c in ['o', 'n', 'e', 'v'] {
            let ys = extent(&points(&font, gid(&font, c), ppem, Some(&smooth)), true);
            assert!(whole(ys.0) && whole(ys.1), "{c} at {ppem}px: {ys:?}");
            assert_eq!(ys.1, flat.1, "{c} reaches the x-height row at {ppem}px");
            assert_eq!(ys.0, flat.0, "{c} stands on the baseline row at {ppem}px");
        }
        // Without hints, the same edges fall between rows.
        let unhinted = extent(&points(&font, gid(&font, 'o'), ppem, None), true);
        assert!(!whole(unhinted.0) || !whole(unhinted.1), "{unhinted:?}");
        // The l's stem is a whole number of pixels, one at least.
        let l = extent(&points(&font, gid(&font, 'l'), ppem, Some(&strong)), false);
        assert!(whole(l.1 - l.0) && l.1 - l.0 >= 1.0, "l at {ppem}px: {l:?}");
    }
}

#[test]
fn every_glyph_program_runs_cleanly_from_nine_to_twenty_four_pixels() {
    let (dir, ds) = derived_font();
    let (_, bytes) = built(dir.path(), &ds, &[]);
    let font = FontRef::new(&bytes).unwrap();
    let count = font.maxp().unwrap().num_glyphs();
    let post = font.post().unwrap();
    let name = |g: u16| {
        post.glyph_name(read_fonts::types::GlyphId16::new(g))
            .map_or_else(|| g.to_string(), |n| n.to_string())
    };
    let mut worst = (0.0f32, String::new());
    for ppem in 9..=24 {
        let ppem = ppem as f32;
        for target in [STRONG, smooth()] {
            let hinter = instance(&font, ppem, target);
            for g in 0..count {
                let gid = GlyphId::new(u32::from(g));
                let hinted = points(&font, gid, ppem, Some(&hinter));
                let plain = points(&font, gid, ppem, None);
                assert_eq!(hinted.len(), plain.len(), "{} keeps its points", name(g));
                for (h, p) in hinted.iter().zip(&plain) {
                    let d = (h.0 - p.0).abs().max((h.1 - p.1).abs());
                    if d > worst.0 {
                        worst = (d, format!("{} at {ppem}px {target:?}", name(g)));
                    }
                }
            }
        }
    }
    // The furthest that the scheme moves a point. A free stem (a crossbar)
    // moves with the anchored edges around it (half a pixel). The hints then
    // round it (half a pixel more) and set its far edge at the rounded width
    // (half a pixel more). Any larger move means that a hint went wrong.
    assert!(worst.0 <= 1.5, "a point moved {} px: {}", worst.0, worst.1);
}

/// One contour's points in pixels, without hints and with them.
struct Contour {
    plain: Vec<(f32, f32)>,
    hinted: Vec<(f32, f32)>,
}

/// Collects a glyph's points contour by contour.
#[derive(Default)]
struct Contours(Vec<Vec<(f32, f32)>>);

impl Contours {
    fn add(&mut self, points: &[(f32, f32)]) {
        self.0
            .last_mut()
            .expect("a contour starts with a move")
            .extend(points);
    }
}

impl OutlinePen for Contours {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(vec![(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(&[(x, y)]);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.add(&[(cx0, cy0), (x, y)]);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.add(&[(cx0, cy0), (cx1, cy1), (x, y)]);
    }
    fn close(&mut self) {}
}

fn contours(font: &FontRef, gid: GlyphId, ppem: f32, hinter: &HintingInstance) -> Vec<Contour> {
    let glyph = font.outline_glyphs().get(gid).unwrap();
    let (mut plain, mut hinted) = (Contours::default(), Contours::default());
    glyph
        .draw(
            DrawSettings::unhinted(Size::new(ppem), LocationRef::default()),
            &mut plain,
        )
        .unwrap();
    glyph
        .draw(DrawSettings::hinted(hinter, true), &mut hinted)
        .unwrap();
    plain
        .0
        .into_iter()
        .zip(hinted.0)
        .map(|(plain, hinted)| Contour { plain, hinted })
        .collect()
}

/// The bowl of an `a` is a contour of its own, and only its lower edge lies
/// on a stem that the hints move. Its upper edge follows the outline around
/// it, so the stroke between the two keeps its thickness. Before, the whole
/// bowl moved with its lower edge, and the stroke above it filled the bowl.
#[test]
fn the_stroke_over_the_bowl_of_an_a_keeps_its_thickness() {
    let (dir, ds) = derived_font();
    let (_, bytes) = built(dir.path(), &ds, &[]);
    let font = FontRef::new(&bytes).unwrap();
    let mut worst = (0.0f32, String::new());
    for step in 0..=60 {
        // Every quarter of a pixel: a page that scales its text with the
        // window asks for sizes between whole pixels.
        let ppem = 9.0 + step as f32 * 0.25;
        let hinter = instance(&font, ppem, smooth());
        let parts = contours(&font, gid(&font, 'a'), ppem, &hinter);
        assert_eq!(parts.len(), 2, "an outline and its bowl");
        let height = |c: &Contour| {
            let (low, high) = extent(&c.plain, true);
            high - low
        };
        let (outer, bowl) = if height(&parts[0]) > height(&parts[1]) {
            (&parts[0], &parts[1])
        } else {
            (&parts[1], &parts[0])
        };
        let top = (0..bowl.plain.len())
            .max_by(|a, b| bowl.plain[*a].1.total_cmp(&bowl.plain[*b].1))
            .unwrap();
        let (x, y) = bowl.plain[top];
        // The point of the outline that is nearest above the bowl's top.
        let above = (0..outer.plain.len())
            .filter(|i| outer.plain[*i].1 > y)
            .min_by(|a, b| {
                let far = |i: usize| (outer.plain[i].0 - x).hypot(outer.plain[i].1 - y);
                far(*a).total_cmp(&far(*b))
            })
            .unwrap();
        let before = outer.plain[above].1 - y;
        let after = outer.hinted[above].1 - bowl.hinted[top].1;
        if (after - before).abs() > worst.0 {
            worst = (
                (after - before).abs(),
                format!("{before} px became {after} px at {ppem} px"),
            );
        }
    }
    // Rounding a stem to whole pixels changes its width by half a pixel at
    // most, so no other stroke may change by more.
    assert!(worst.0 <= 0.5, "the stroke over the bowl: {}", worst.1);
}

/// The area that a glyph's contours enclose, in square pixels: the ink that
/// a smoothing rasteriser draws.
fn ink(contours: &[Vec<(f32, f32)>]) -> f32 {
    contours
        .iter()
        .map(|c| {
            (0..c.len())
                .map(|i| {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    (a.0 * b.1 - b.0 * a.1) / 2.0
                })
                .sum::<f32>()
        })
        .sum::<f32>()
        .abs()
}

/// Hints may make a word darker or lighter, but every letter of it by about
/// as much. Before, they rounded the bars of `E` and `T` down and left the
/// slanted strokes of `A` and `N` alone, and those two stood out as bolder.
#[test]
fn hints_leave_the_letters_of_a_word_equally_dark() {
    let (dir, ds) = derived_font();
    let (_, bytes) = built(dir.path(), &ds, &[]);
    let font = FontRef::new(&bytes).unwrap();
    let mut worst = (0.0f32, String::new());
    for step in 0..=32 {
        let ppem = 12.0 + step as f32 * 0.25;
        let hinter = instance(&font, ppem, smooth());
        let mut shares: Vec<(f32, char)> = "AELNTXV"
            .chars()
            .map(|c| {
                let parts = contours(&font, gid(&font, c), ppem, &hinter);
                let (plain, hinted): (Vec<_>, Vec<_>) =
                    parts.into_iter().map(|p| (p.plain, p.hinted)).unzip();
                (ink(&hinted) / ink(&plain), c)
            })
            .collect();
        shares.sort_by(|a, b| a.0.total_cmp(&b.0));
        let spread = shares[shares.len() - 1].0 - shares[0].0;
        if spread > worst.0 {
            worst = (spread, format!("at {ppem} px: {shares:?}"));
        }
    }
    // A ceiling, to be lowered only. What is left comes from the height of the
    // letters, which the hints still round to whole pixels.
    assert!(worst.0 <= 0.12, "{} {}", worst.0, worst.1);
}

/// A page may ask for 17.4 px. With the flag that forces whole pixels per em,
/// a rasteriser draws the letters of 17 px at the spacing of 17.4 px.
#[test]
fn a_hinted_font_is_drawn_at_the_size_asked_for() {
    let (dir, ds) = derived_font();
    let (_, bytes) = built(dir.path(), &ds, &[]);
    let font = FontRef::new(&bytes).unwrap();
    let flags = font.head().unwrap().flags().bits();
    assert_eq!(flags & (1 << 3), 0, "head.flags: {flags:#018b}");
}

#[test]
fn hint_preview_draws_a_glyph_unhinted_above_and_hinted_below() {
    let (dir, ds) = derived_font();
    let out = dir.path().join("o.png");
    let reply = ok(
        &ds,
        &[
            "font",
            "hint",
            "preview",
            "o",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["glyph"], "o");
    assert_eq!(reply["state"], "hinted");
    assert_eq!(reply["sizes"], serde_json::json!([11, 12, 13, 16]));
    let png = tiny_skia::Pixmap::load_png(&out).unwrap();
    let zoom = u32::try_from(reply["zoom"].as_u64().unwrap()).unwrap();
    assert_eq!(png.width() % zoom, 0);
    assert_eq!(png.height() % (2 * zoom), 0, "two rows of whole pixels");
    // The two rows differ: the hints moved the o's edges onto the grid.
    let half = (png.height() / 2) as usize * png.width() as usize;
    let (top, bottom) = png.pixels().split_at(half);
    assert_ne!(top, bottom);
    // Ink in both rows.
    for row in [top, bottom] {
        assert!(row.iter().any(|p| p.red() < 128), "dark pixels drawn");
    }

    let (success, v) = run(
        &ds,
        &[
            "font",
            "hint",
            "preview",
            "nosuch",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert!(!success);
    assert_eq!(v["error"]["code"], "not_found", "{v}");
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("glyph list"),
        "{v}"
    );
}
