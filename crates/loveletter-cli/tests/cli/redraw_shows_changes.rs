//! CLI blackbox test: `font redraw` shows what it changes. The reply has a
//! row for each glyph that comes out different, with how far it moved, in
//! which piece, and how many glyphs are built on it. A letter whose picture
//! follows a changed part or mark has a row of its own that names the part. `--sheet` draws those
//! glyphs before and after, cut into pages, and a dry run of it writes the
//! sheet and leaves the font as it was. To see what a redraw would do to a
//! font of 27,000 glyphs a style, a person used to read each outline out of
//! two copies of the font and draw the pictures by hand.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A font from `latin-basic` with every glyph drawn.
fn drawn_font(dir: &Path) -> PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo", "--template", "latin-basic"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.join("Demo.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    font
}

/// The file of the glyph `name` in the font of `dir`.
fn glyph_file(dir: &Path, name: &str) -> PathBuf {
    let wanted = format!(r#"<glyph name="{name}""#);
    std::fs::read_dir(dir.join("Demo-Regular.ufo/glyphs"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains(&wanted)))
        .unwrap_or_else(|| panic!("the font has a file for {name}"))
}

/// Give `name` the stored outline that an older engine might have left: a
/// square of 100 units, unlike what its strokes draw.
fn store_a_square(dir: &Path, name: &str) {
    let file = glyph_file(dir, name);
    let text = std::fs::read_to_string(&file).unwrap();
    let (start, end) = (
        text.find("<outline>").unwrap(),
        text.find("</outline>").unwrap() + "</outline>".len(),
    );
    let square = r#"<outline><contour><point x="0" y="0" type="line"/><point x="0" y="100" type="line"/><point x="100" y="100" type="line"/><point x="100" y="0" type="line"/></contour></outline>"#;
    std::fs::write(&file, format!("{}{square}{}", &text[..start], &text[end..])).unwrap();
}

fn row<'a>(reply: &'a Value, glyph: &str) -> &'a Value {
    reply["changed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["glyph"] == glyph)
        .unwrap_or_else(|| panic!("{glyph} is among the changed: {}", reply["changed"]))
}

/// The width and the height that a PNG states, after a check that it is one.
fn png_size(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{}", path.display());
    let be =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    (be(16), be(20))
}

/// Every glyph of the reply's `changed`, in its order.
fn changed_names(reply: &Value) -> Vec<String> {
    reply["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// A letter and a mark whose stored outlines differ from what the engine
/// draws. The reply says how far each moved, and names the letters whose
/// picture follows them, each with the piece in which it moved.
#[test]
fn a_redraw_says_how_far_each_glyph_moved_and_what_is_built_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let font = drawn_font(dir.path());
    store_a_square(dir.path(), "l");
    store_a_square(dir.path(), "dieresiscomb");
    let stored = std::fs::read(glyph_file(dir.path(), "l")).unwrap();
    let history = ok(&font, &["history"])["entries"].as_array().unwrap().len();

    let dry = ok(&font, &["--dry-run", "font", "redraw"]);
    let names = changed_names(&dry);
    // The glyph that moved furthest comes first.
    let moved: Vec<f64> = dry["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["moved"].as_f64().unwrap())
        .collect();
    assert!(moved.windows(2).all(|w| w[0] >= w[1]), "{dry}");

    let l = row(&dry, "l");
    assert_eq!(l["characters"], "l", "{l}");
    // A stem of a whole ascender against a square of 100 units.
    assert!(l["moved"].as_f64().unwrap() > 300.0, "{l}");
    assert!(l["box_moved"].as_f64().unwrap() > 300.0, "{l}");
    assert_eq!(l["moved_in"], json!(["own"]), "{l}");
    // A letter that places l moved in that piece, and nowhere else.
    let lcedilla = row(&dry, "lcedilla");
    assert_eq!(lcedilla["moved_in"], json!(["l"]), "{lcedilla}");
    assert!(lcedilla["moved"].as_f64().unwrap() > 300.0, "{lcedilla}");
    assert!(l["reaches"].as_u64().unwrap() >= 5, "{l}");
    assert!(l["reaches_changed"].as_u64().unwrap() >= 5, "{l}");
    assert!(
        l["reaches_changed"].as_u64() <= l["reaches"].as_u64(),
        "{l}"
    );

    // The mark reaches the letters that place it, and the reply names each
    // of them: the dieresis of ä moved though the strokes of ä are the same.
    let mark = row(&dry, "dieresiscomb");
    assert!(mark["moved"].as_f64().unwrap() > 1.0, "{mark}");
    let users: Vec<String> = ok(&font, &["glyph", "show", "dieresiscomb"])["used_by"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["glyph"].as_str().unwrap().to_owned())
        .collect();
    assert!(users.iter().any(|u| u == "adieresis"), "{users:?}");
    assert!(
        mark["reaches"].as_u64().unwrap() >= users.len() as u64,
        "{mark}"
    );
    assert!(mark["reaches_changed"].as_u64().unwrap() >= 4, "{mark}");
    for letter in ["adieresis", "odieresis", "udieresis", "edieresis"] {
        assert!(names.iter().any(|n| n == letter), "{letter}: {names:?}");
        assert!(row(&dry, letter)["moved"].as_f64().unwrap() > 1.0, "{dry}");
    }
    // Nothing else changed: every row is one of the two glyphs, or is built
    // on one of them.
    let l_users: Vec<String> = ok(&font, &["glyph", "show", "l"])["used_by"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["glyph"].as_str().unwrap().to_owned())
        .collect();
    for name in &names {
        assert!(
            name == "l" || name == "dieresiscomb" || users.contains(name) || l_users.contains(name),
            "{name} changed, and is built on neither glyph: {dry}"
        );
    }
    assert!(dry["reached"].is_array(), "{dry}");
    assert!(dry["same_again"].is_array(), "{dry}");

    // The reply holds one list of what changed, not the op's second one.
    assert!(dry["reply"].get("glyphs").is_none(), "{dry}");
    assert_eq!(dry["reply"]["dry_run"], true, "{dry}");
    assert!(
        dry["next_step"].as_str().unwrap().contains("--sheet"),
        "{dry}"
    );

    // The dry run wrote nothing.
    assert_eq!(std::fs::read(glyph_file(dir.path(), "l")).unwrap(), stored);
    assert_eq!(
        ok(&font, &["history"])["entries"].as_array().unwrap().len(),
        history
    );

    // The real run replies the same rows, and then nothing is left to draw.
    let real = ok(&font, &["font", "redraw"]);
    assert_eq!(real["changed"], dry["changed"], "{real}");
    assert!(real["reply"].get("glyphs").is_none(), "{real}");
    assert!(real.get("next_step").is_none(), "{real}");
    let again = ok(&font, &["--dry-run", "font", "redraw"]);
    assert_eq!(again["changed"], json!([]), "{again}");
    assert_eq!(again["reply"], "unchanged", "{again}");
}

/// The glyphs on the pages of a sheet, in page order, after a check of
/// each page: its file is the one named, it is a PNG of the size that the
/// reply gives, and it holds eight rows at most.
fn glyphs_on_pages(sheet: &Value, first: &Path) -> Vec<String> {
    let stem = first.file_stem().unwrap().to_str().unwrap();
    let mut glyphs = Vec::new();
    for (i, page) in sheet["pages"].as_array().unwrap().iter().enumerate() {
        let path = PathBuf::from(page["path"].as_str().unwrap());
        let expected = if i == 0 {
            first.to_path_buf()
        } else {
            first.with_file_name(format!("{stem}-{}.png", i + 1))
        };
        assert_eq!(path, expected);
        let (width, height) = png_size(&path);
        assert_eq!(json!(width), page["width"], "{page}");
        assert_eq!(json!(height), page["height"], "{page}");
        assert!((900..1100).contains(&width), "{width}");
        assert!((300..1900).contains(&height), "{height}");
        assert!(std::fs::metadata(&path).unwrap().len() > 5_000);
        let on_page = page["glyphs"].as_array().unwrap();
        let rows = on_page.len().div_ceil(2) + page["reached_rows"].as_array().unwrap().len();
        assert!((1..=8).contains(&rows), "{page}");
        glyphs.extend(on_page.iter().map(|g| g.as_str().unwrap().to_owned()));
    }
    glyphs
}

/// `--sheet` writes the glyphs that moved, before and after, and a row of
/// the letters that are built on each changed part. A dry run writes the
/// sheet and leaves the font as it was; the real run draws the same sheet
/// from the outlines that it replaces.
#[test]
fn the_sheet_of_a_redraw_shows_each_glyph_before_and_after() {
    let dir = tempfile::tempdir().unwrap();
    let font = drawn_font(dir.path());
    store_a_square(dir.path(), "l");
    store_a_square(dir.path(), "dieresiscomb");
    let stored = std::fs::read(glyph_file(dir.path(), "l")).unwrap();
    let out = dir.path().join("changes.png");

    let dry = ok(
        &font,
        &[
            "--dry-run",
            "font",
            "redraw",
            "--sheet",
            out.to_str().unwrap(),
        ],
    );
    let sheet = &dry["sheet"];
    let names = changed_names(&dry);
    assert_eq!(sheet["path"], out.to_str().unwrap(), "{sheet}");
    // Every glyph moved by more than a unit, so each has its pictures, in
    // the order of the reply.
    assert_eq!(sheet["shown"], names.len(), "{sheet}");
    assert_eq!(sheet["too_small"], 0, "{sheet}");
    assert_eq!(glyphs_on_pages(sheet, &out), names, "{sheet}");
    // After them, a row for each of the two glyphs with the letters that
    // the row draws.
    let rows: Vec<&Value> = sheet["pages"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|page| page["reached_rows"].as_array().unwrap())
        .collect();
    for part in ["l", "dieresiscomb"] {
        let row = rows
            .iter()
            .find(|row| row["glyph"] == part)
            .unwrap_or_else(|| panic!("a row for {part}: {sheet}"));
        let drawn = row["shown"].as_array().unwrap();
        assert!(!drawn.is_empty() && drawn.len() <= 6, "{row}");
    }
    // The sheet says in words what it shows.
    let shows = sheet["shows"].as_str().unwrap();
    assert!(
        shows.contains("filled grey") && shows.contains("black line"),
        "{shows}"
    );
    // The font is as it was.
    assert_eq!(std::fs::read(glyph_file(dir.path(), "l")).unwrap(), stored);

    // The real run draws the same pages from the outlines that it replaces.
    let kept = dir.path().join("kept.png");
    let real = ok(
        &font,
        &["font", "redraw", "--sheet", kept.to_str().unwrap()],
    );
    assert_eq!(glyphs_on_pages(&real["sheet"], &kept), names, "{real}");
    let pages = |sheet: &Value| -> Vec<Vec<u8>> {
        sheet["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|page| std::fs::read(page["path"].as_str().unwrap()).unwrap())
            .collect()
    };
    assert_eq!(pages(&real["sheet"]), pages(sheet));

    // With nothing left to draw, no sheet is written, and the reply says so.
    let none = dir.path().join("none.png");
    let again = ok(
        &font,
        &["font", "redraw", "--sheet", none.to_str().unwrap()],
    );
    assert_eq!(again["sheet"]["pages"], json!([]), "{again}");
    assert!(
        again["sheet"]["shows"]
            .as_str()
            .unwrap()
            .contains("no sheet"),
        "{again}"
    );
    assert!(!none.exists());
}

/// A sheet of more rows than a page holds goes on in files named after the
/// first, and every glyph that moved is on one of them.
#[test]
fn a_long_sheet_is_cut_into_pages() {
    let dir = tempfile::tempdir().unwrap();
    let font = drawn_font(dir.path());
    let letters: Vec<String> = ('a'..='t').map(String::from).collect();
    for letter in &letters {
        store_a_square(dir.path(), letter);
    }
    let out = dir.path().join("many.png");
    let dry = ok(
        &font,
        &[
            "--dry-run",
            "font",
            "redraw",
            "--sheet",
            out.to_str().unwrap(),
        ],
    );
    let names = changed_names(&dry);
    for letter in &letters {
        assert!(names.contains(letter), "{letter}: {names:?}");
    }
    let sheet = &dry["sheet"];
    assert!(sheet["pages"].as_array().unwrap().len() >= 2, "{sheet}");
    let shown = sheet["shown"].as_u64().unwrap() as usize;
    assert_eq!(
        shown + sheet["too_small"].as_u64().unwrap() as usize,
        names.len(),
        "{sheet}"
    );
    // The glyphs with pictures are the ones that moved furthest, in order.
    assert_eq!(glyphs_on_pages(sheet, &out), names[..shown], "{sheet}");
}
