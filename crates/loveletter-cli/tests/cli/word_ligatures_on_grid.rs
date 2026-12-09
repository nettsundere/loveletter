//! CLI blackbox tests for a ligature of a word in a monospace font (a
//! keyword of a coding font, `glyph new return.kw --ligature-of r,e,t,u,r,n
//! --whole-word`). It ships as a code ligature does: one glyph of a cell's
//! advance that holds the ink of the whole word, then spacers. It forms only
//! where the word stands as a word. Below the UI layer because only the
//! built font can prove the grid, as a text engine shapes it (harfrust,
//! through `shape`).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::DrawSettings;
use skrifa::{GlyphId, MetadataProvider};

const CELL: f64 = 600.0;
const WORD: &str = "return.kw";
const SPACER: &str = "ligature_spacer";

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

fn font_from(monospace: Option<&str>) -> (tempfile::TempDir, PathBuf) {
    let mut args = vec!["--family", "Mono", "--style", "Regular"];
    args.extend(["--template", "latin-basic"]);
    if let Some(width) = monospace {
        args.extend(["--monospace", width]);
    }
    crate::fixtures::font(&args, &[&["glyph", "derive", "--all"]])
}

fn add_the_word(ds: &Path) -> Value {
    ok(
        ds,
        &[
            "glyph",
            "new",
            WORD,
            "--ligature-of",
            "r,e,t,u,r,n",
            "--whole-word",
        ],
    )
}

/// The glyphs of a line, each with its advance, read from `field` of the
/// reply of `command` (`layout` or `shape`).
fn set_by(ds: &Path, command: &str, advance: &str, text: &str) -> Vec<(String, f64)> {
    ok(ds, &[command, "--", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g[advance].as_f64().unwrap(),
            )
        })
        .collect()
}

/// The line as the tool's own layout sets it.
fn laid_out(ds: &Path, text: &str) -> Vec<(String, f64)> {
    set_by(ds, "layout", "advance", text)
}

/// The line as a text engine shapes the built font.
fn shaped(ds: &Path, text: &str) -> Vec<(String, f64)> {
    set_by(ds, "shape", "x_advance", text)
}

fn names(glyphs: &[(String, f64)]) -> Vec<&str> {
    glyphs.iter().map(|(n, _)| n.as_str()).collect()
}

fn problems_of(ds: &Path, glyph: &str) -> Vec<Value> {
    ok(ds, &["check"])["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["glyph"] == glyph)
        .cloned()
        .collect()
}

/// The word on the grid: its glyph, then a spacer for each further letter.
fn word_cells() -> Vec<&'static str> {
    let mut cells = vec![WORD];
    cells.extend([SPACER; 5]);
    cells
}

/// The glyph of each character of a line where no ligature forms.
fn letters(text: &str) -> Vec<&'static str> {
    text.chars()
        .map(|c| match c {
            'r' => "r",
            'e' => "e",
            't' => "t",
            'u' => "u",
            'n' => "n",
            'd' => "d",
            'x' => "x",
            'v' => "v",
            'a' => "a",
            'l' => "l",
            '2' => "two",
            '_' => "underscore",
            ' ' => "space",
            '(' => "parenleft",
            ')' => "parenright",
            ';' => "semicolon",
            other => panic!("no glyph named for {other:?}"),
        })
        .collect()
}

/// The right edge of a glyph's ink in the built font.
struct RightEdge(f32);

impl skrifa::outline::OutlinePen for RightEdge {
    fn move_to(&mut self, x: f32, _: f32) {
        self.0 = self.0.max(x);
    }
    fn line_to(&mut self, x: f32, _: f32) {
        self.0 = self.0.max(x);
    }
    fn quad_to(&mut self, _: f32, _: f32, x: f32, _: f32) {
        self.0 = self.0.max(x);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, _: f32) {
        self.0 = self.0.max(x);
    }
    fn close(&mut self) {}
}

#[test]
fn a_word_in_a_monospace_font_ships_one_glyph_per_cell_where_it_stands_as_a_word() {
    let (dir, ds) = font_from(Some("600"));
    ok(&ds, &["font", "add-code-ligatures"]);
    add_the_word(&ds);
    // A keyword is drawn heavier than the text around it.
    ok(&ds, &["glyph", "set-pen-scale", WORD, "--scale", "1.25"]);
    let glyph = ok(&ds, &["glyph", "show", WORD])["glyph"].clone();
    assert_eq!(glyph["ligature_kind"], "whole_word", "{glyph}");
    assert_eq!(glyph["advance"], CELL, "the word's glyph has the cell");

    // Where the word stands as a word: alone, at both ends of a line,
    // between spaces and beside punctuation.
    let cells = word_cells();
    let around = |before: &str, after: &str| -> Vec<&str> {
        let mut line = letters(before);
        line.extend(&cells);
        line.extend(letters(after));
        line
    };
    let mut lines: Vec<(&str, Vec<&str>)> = vec![
        ("return", around("", "")),
        ("return x", around("", " x")),
        ("x return", around("x ", "")),
        ("x return x", around("x ", " x")),
        ("return;", around("", ";")),
        ("(return)", around("(", ")")),
    ];
    // Inside a longer word, and beside a digit or an underscore, the
    // letters stay as they are: those are names.
    for name in [
        "returned",
        "xreturn",
        "return2",
        "2return",
        "return_value",
        "_return",
        "returnreturn",
    ] {
        lines.push((name, letters(name)));
    }
    // An operator's ligature still forms beside letters and beside the word.
    lines.push(("a->x", vec!["a", "hyphen_greater.code", SPACER, "x"]));
    let mut after_arrow = vec!["x", "hyphen_greater.code", SPACER];
    after_arrow.extend(&cells);
    lines.push(("x->return", after_arrow));

    // The built font takes the same glyphs as the tool's own layout, and
    // every one of them advances one cell.
    for (text, want) in &lines {
        let (laid, shaped) = (laid_out(&ds, text), shaped(&ds, text));
        assert_eq!(&names(&laid), want, "the layout of {text:?}");
        assert_eq!(&names(&shaped), want, "the built font's {text:?}");
        for (name, advance) in laid.iter().chain(&shaped) {
            assert_eq!(*advance, CELL, "{name} in {text:?} advances one cell");
        }
    }

    // The grid holds: `check` finds nothing, and every glyph of the built
    // font advances one cell.
    let problems = ok(&ds, &["check"])["problems"].clone();
    assert_eq!(problems, serde_json::json!([]), "{problems}");
    let out = dir.path().join("Mono.ttf");
    ok(
        &ds,
        &["font", "build", "--out", out.to_str().unwrap(), "--check"],
    );
    let ttf = std::fs::read(out).unwrap();
    let font = FontRef::new(&ttf).unwrap();
    assert_ne!(
        font.post().unwrap().is_fixed_pitch(),
        0,
        "marked fixed-pitch"
    );
    let hmtx = font.hmtx().unwrap();
    // Glyph 0 is the `.notdef` that the compiler draws itself. A mark has
    // no cell of its own.
    for m in hmtx.h_metrics().iter().skip(1) {
        assert!(
            m.advance.get() == 600 || m.advance.get() == 0,
            "an advance of {} in the built font",
            m.advance.get()
        );
    }
    // The ink of the whole word is in the word's glyph: it reaches into the
    // sixth cell.
    let id = ok(&ds, &["shape", "--", "return"])["glyphs"][0]["id"]
        .as_u64()
        .unwrap();
    let mut edge = RightEdge(0.0);
    font.outline_glyphs()
        .get(GlyphId::new(id as u32))
        .unwrap()
        .draw(
            DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
            &mut edge,
        )
        .unwrap();
    assert!(
        f64::from(edge.0) > 5.0 * CELL,
        "the word's ink ends at {} of 3600",
        edge.0
    );
}

#[test]
fn a_word_follows_its_font_between_one_wide_glyph_and_the_grid() {
    // In a proportional font the word is one glyph as wide as its letters.
    let (_dir, ds) = font_from(None);
    add_the_word(&ds);
    let wide: f64 = laid_out(&ds, "retur")
        .iter()
        .chain(&laid_out(&ds, "n"))
        .map(|(_, advance)| advance)
        .sum();
    for set in [laid_out(&ds, "return x"), shaped(&ds, "return x")] {
        assert_eq!(names(&set), [WORD, "space", "x"]);
        // The built font holds whole units.
        assert!((set[0].1 - wide).abs() < 1.0, "as wide as its letters");
    }
    assert_eq!(names(&laid_out(&ds, "returned")), letters("returned"));
    assert_eq!(names(&shaped(&ds, "returned")), letters("returned"));
    assert_eq!(problems_of(&ds, WORD), Vec::<Value>::new());

    // `font set-monospace` puts it on the grid, with the spacer that the
    // font did not have.
    ok(&ds, &["font", "set-monospace", "--advance", "600"]);
    let mut want = word_cells();
    want.extend(["space", "x"]);
    for set in [laid_out(&ds, "return x"), shaped(&ds, "return x")] {
        assert_eq!(names(&set), want);
        assert!(set.iter().all(|(_, advance)| *advance == CELL), "{set:?}");
    }
    assert_eq!(names(&shaped(&ds, "return_x")), letters("return_x"));
    assert_eq!(problems_of(&ds, WORD), Vec::<Value>::new());

    // `--off` makes it one glyph again, as wide as its six cells.
    ok(&ds, &["font", "set-monospace", "--off"]);
    for set in [laid_out(&ds, "return x"), shaped(&ds, "return x")] {
        assert_eq!(names(&set), [WORD, "space", "x"]);
        assert_eq!(set[0].1, 6.0 * CELL);
    }
    // In prose an underscore is not a character of a word.
    assert_eq!(
        names(&shaped(&ds, "return_")),
        [WORD, "underscore"],
        "a proportional font keeps its rule"
    );
}

#[test]
fn a_word_made_as_wide_as_its_letters_takes_the_grid_from_set_monospace() {
    let (_dir, ds) = font_from(Some("600"));
    add_the_word(&ds);
    ok(&ds, &["glyph", "set-pen-scale", WORD, "--scale", "1.25"]);
    let drawn = ok(&ds, &["glyph", "show", WORD])["glyph"].clone();
    // A font made by an older build holds the word at six cells' advance
    // and has no spacer. The test writes that state into the files.
    ok(&ds, &["glyph", "delete", SPACER]);
    let glyphs = ds.parent().unwrap().join("Mono-Regular.ufo/glyphs");
    let file = std::fs::read_dir(&glyphs)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            std::fs::read_to_string(p)
                .is_ok_and(|text| text.contains(&format!("<glyph name=\"{WORD}\"")))
        })
        .expect("the word's file");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("<advance width=\"600\"/>"), "{text}");
    std::fs::write(
        &file,
        text.replace("<advance width=\"600\"/>", "<advance width=\"3600\"/>"),
    )
    .unwrap();

    // It ships as it did: one wide glyph, which `check` reports with the
    // command that fixes it.
    assert_eq!(laid_out(&ds, "return"), [(WORD.to_owned(), 3600.0)]);
    let problems = problems_of(&ds, WORD);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0]["code"], "advance_mismatch");
    assert_eq!(problems[0]["fix"], "font set-monospace --advance 600");

    // The command moves the advance and nothing of the drawing.
    ok(&ds, &["font", "set-monospace", "--advance", "600"]);
    let now = ok(&ds, &["glyph", "show", WORD])["glyph"].clone();
    assert_eq!(now["advance"], CELL);
    assert_eq!(now["strokes"], drawn["strokes"], "the strokes stay");
    assert_eq!(now["pen_scale"], 1.25, "the word stays heavier");
    assert_eq!(problems_of(&ds, WORD), Vec::<Value>::new());
    for set in [laid_out(&ds, "return"), shaped(&ds, "return")] {
        assert_eq!(names(&set), word_cells());
        assert!(set.iter().all(|(_, advance)| *advance == CELL), "{set:?}");
    }

    // One undo takes the word and the spacer back.
    let id = ok(&ds, &["history"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(laid_out(&ds, "return"), [(WORD.to_owned(), 3600.0)]);
}

#[test]
fn set_ligature_moves_a_word_on_and_off_the_grid() {
    let (_dir, ds) = font_from(Some("600"));
    add_the_word(&ds);
    // No longer a word: one glyph as wide as its letters, everywhere.
    ok(&ds, &["glyph", "set-ligature", WORD, "--of", "r,e,t,u,r,n"]);
    assert_eq!(
        laid_out(&ds, "returned"),
        [
            (WORD.to_owned(), 3600.0),
            ("e".to_owned(), CELL),
            ("d".to_owned(), CELL)
        ]
    );
    // A word again: on the grid.
    ok(
        &ds,
        &[
            "glyph",
            "set-ligature",
            WORD,
            "--of",
            "r,e,t,u,r,n",
            "--whole-word",
        ],
    );
    for set in [laid_out(&ds, "return"), shaped(&ds, "return")] {
        assert_eq!(names(&set), word_cells());
        assert!(set.iter().all(|(_, advance)| *advance == CELL), "{set:?}");
    }
    assert_eq!(names(&shaped(&ds, "returned")), letters("returned"));
}
