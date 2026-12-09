//! CLI blackbox tests: `render rows` sets the same text in labelled rows,
//! one per source: a style of the font, the font some changes ago, another
//! loveletter font, or a built or installed font. Each row's `layout_sha` is
//! the digest that `render text` gives for the same line in the same font,
//! so the tests check what each row drew against `render text`.
//! `LOVELETTER_INSTALLED_FONTS` names the folder that stands for the
//! installed fonts, so the tests never read this machine's own.
//! These tests sit below the UI layer because they check every kind of
//! source and every refusal; the Compare Text scenario shows the same rows.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
use serde_json::Value;

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";
const TEXT: &str = "Hamburgefonstiv";

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, installed: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .env(INSTALLED, installed)
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, installed: &Path, args: &[&str]) -> Value {
    let v = run(font, installed, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn refused(font: &Path, installed: &Path, args: &[&str]) -> Value {
    let v = run(font, installed, args);
    assert!(v["ok"] == false, "{args:?} must be refused: {v}");
    v["error"].clone()
}

/// `render rows` of `TEXT` with these rows, into `dir`.
fn rows(font: &Path, installed: &Path, dir: &Path, sources: &[&str]) -> Value {
    let out = dir.join("rows.png");
    let mut args = vec!["render", "rows", TEXT, "--out", out.to_str().unwrap()];
    for source in sources {
        args.push("--row");
        args.push(source);
    }
    ok(font, installed, &args)
}

/// What `render text` drew for `TEXT` at a size, in the open style or in
/// `style`.
fn text_sha(font: &Path, installed: &Path, dir: &Path, style: Option<&str>) -> String {
    let out = dir.join("text.png");
    let mut args = Vec::new();
    if let Some(style) = style {
        args.extend(["--in-style", style]);
    }
    args.extend([
        "render",
        "text",
        TEXT,
        "--size",
        "48",
        "--out",
        out.to_str().unwrap(),
    ]);
    ok(font, installed, &args)["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn field(rows: &Value, key: &str) -> Vec<String> {
    rows["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| match &r[key] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .collect()
}

/// A drawn font of two styles, Regular and Bold.
fn family(dir: &Path, name: &str) -> std::path::PathBuf {
    crate::fixtures::font_into(
        &dir.join(name),
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
        ],
    )
}

#[test]
fn each_style_is_a_row_under_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    let ds = family(dir.path(), "demo");
    let set = rows(
        &ds,
        &installed,
        dir.path(),
        &["style:Regular", "style:Bold"],
    );
    assert_eq!(field(&set, "label"), ["Regular", "Bold"]);
    assert_eq!(field(&set, "kind"), ["style", "style"]);
    assert_eq!(field(&set, "source"), ["style:Regular", "style:Bold"]);
    // Each row drew what `render text` draws in that style.
    assert_eq!(
        field(&set, "layout_sha"),
        [
            text_sha(&ds, &installed, dir.path(), None),
            text_sha(&ds, &installed, dir.path(), Some("Bold")),
        ]
    );
    // The rows stand one under the other in the picture, at the size asked.
    let baselines: Vec<f64> = set["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["lines"][0]["baseline_px"].as_f64().unwrap())
        .collect();
    assert!(baselines[0] < baselines[1], "{set}");
    assert!(f64::from(u32::try_from(set["height"].as_u64().unwrap()).unwrap()) > baselines[1]);
    assert_eq!(set["size"], 48.0);
    assert!(Path::new(set["path"].as_str().unwrap()).is_file());
    // With no row named, every style of the family is a row.
    let all = rows(&ds, &installed, dir.path(), &[]);
    assert_eq!(field(&all, "source"), ["style:Regular", "style:Bold"]);
    // A copy of the font, in its Bold style, draws what the Bold style draws.
    let copy = family(dir.path(), "copy");
    let spec = format!("font:{}#Bold", copy.display());
    let other = rows(&ds, &installed, dir.path(), &[&spec]);
    assert_eq!(field(&other, "kind"), ["loveletter"]);
    assert_eq!(field(&other, "label"), ["Demo Bold (copy)"]);
    assert_eq!(field(&other, "layout_sha")[0], field(&set, "layout_sha")[1]);
}

#[test]
fn copies_of_a_font_are_captioned_by_their_folders_or_as_given() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    let ds = family(dir.path(), "demo");
    // A before and an after copy: each caption names the folder that holds
    // it, so the pair can be told apart in the picture.
    let before = family(dir.path(), "wlay_before");
    let after = family(dir.path(), "wlay_after");
    let pair = [
        format!("font:{}", before.display()),
        format!("font:{}", after.parent().unwrap().display()),
    ];
    let set = rows(&ds, &installed, dir.path(), &[&pair[0], &pair[1]]);
    assert_eq!(
        field(&set, "label"),
        ["Demo Regular (wlay_before)", "Demo Regular (wlay_after)"]
    );
    assert_eq!(field(&set, "source"), pair);
    // Copies in folders of the same name: the captions name as much of
    // their places as it takes to tell them apart.
    let one = family(&dir.path().join("one"), "copy");
    let two = family(&dir.path().join("two"), "copy");
    let alike = [
        format!("font:{}", one.display()),
        format!("font:{}", two.display()),
        format!("font:{}#Bold", one.display()),
    ];
    let set = rows(
        &ds,
        &installed,
        dir.path(),
        &[&alike[0], &alike[1], &alike[2]],
    );
    assert_eq!(
        field(&set, "label"),
        [
            "Demo Regular (one/copy)",
            "Demo Regular (two/copy)",
            "Demo Bold (copy)"
        ]
    );
    // A caption that the person gives after `=` stands as given, after any
    // source, and the row's source keeps it.
    let named = [
        format!("font:{}=before", before.display()),
        format!("font:{}#Bold=after, bold", after.display()),
        "style:Bold=now".to_owned(),
        "before:1=last".to_owned(),
        "style=open".to_owned(),
    ];
    ok(
        &ds,
        &installed,
        &["glyph", "set-sidebearings", "o", "--left", "40"],
    );
    let set = rows(
        &ds,
        &installed,
        dir.path(),
        &[&named[0], &named[1], &named[2], &named[3], &named[4]],
    );
    assert_eq!(
        field(&set, "label"),
        ["before", "after, bold", "now", "last", "open"]
    );
    assert_eq!(field(&set, "source"), named);
    assert_eq!(
        field(&set, "kind"),
        ["loveletter", "loveletter", "style", "before", "style"]
    );
    // A caption does not change what the row draws.
    let plain = rows(&ds, &installed, dir.path(), &["style:Bold"]);
    assert_eq!(field(&set, "layout_sha")[2], field(&plain, "layout_sha")[0]);
    // An `=` with nothing after it is refused with the way to write one.
    let out = dir.path().join("rows.png");
    let empty = refused(
        &ds,
        &installed,
        &[
            "render",
            "rows",
            TEXT,
            "--out",
            out.to_str().unwrap(),
            "--row",
            "style:Bold=",
        ],
    );
    assert_eq!(empty["code"], "validation");
    assert!(
        empty["hint"].as_str().unwrap().contains("=before"),
        "{empty}"
    );
}

#[test]
fn a_row_before_a_change_draws_the_glyph_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    let (_keep, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let before = text_sha(&ds, &installed, dir.path(), None);
    let left = ok(&ds, &installed, &["glyph", "measure", "o"])["left_sidebearing"]
        .as_f64()
        .unwrap();
    ok(
        &ds,
        &installed,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &(left + 60.0).to_string(),
        ],
    );
    let now = text_sha(&ds, &installed, dir.path(), None);
    assert_ne!(before, now);
    let history = ok(&ds, &installed, &["history"]);
    let set = rows(&ds, &installed, dir.path(), &["style", "before:1"]);
    assert_eq!(field(&set, "layout_sha"), [now, before]);
    assert_eq!(field(&set, "label"), ["Regular", "1 change ago"]);
    assert_eq!(field(&set, "kind"), ["style", "before"]);
    assert_eq!(set["rows"][1]["changes_back"], 1);
    // Further back than the history goes: the row is the font as the
    // history starts, and its caption says how far back that is.
    let far = rows(&ds, &installed, dir.path(), &["before:500"]);
    let taken = far["rows"][0]["changes_back"].as_u64().unwrap();
    assert!((2..500).contains(&taken), "{far}");
    assert_eq!(field(&far, "label"), [format!("{taken} changes ago")]);
    // Reading the font as it was writes nothing: the history and its
    // cursor are as they were.
    assert_eq!(ok(&ds, &installed, &["history"]), history);
}

#[test]
fn a_built_font_row_is_set_by_its_own_tables() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    let alpha = crate::fixtures::font_into(
        &dir.path().join("alpha"),
        &["--family", "Alpha", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let ttf = installed.join("Alpha-Regular.ttf");
    ok(
        &alpha,
        &installed,
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    let (_keep, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let out = dir.path().join("rows.png");
    let set = ok(
        &ds,
        &installed,
        &[
            "render",
            "rows",
            "Hamburg 海",
            "--out",
            out.to_str().unwrap(),
            "--row",
            "font:Alpha",
            "--row",
            &format!("font:{}", ttf.display()),
        ],
    );
    assert_eq!(field(&set, "kind"), ["built", "built"]);
    // An installed font is named as its name table names it; a file is
    // named by its file too.
    assert_eq!(
        field(&set, "label"),
        ["Alpha Regular", "Alpha Regular (Alpha-Regular.ttf)"]
    );
    assert_eq!(field(&set, "face"), ["0", "0"]);
    // Both rows are the same face, set the same way.
    let shas = field(&set, "layout_sha");
    assert_eq!(shas[0], shas[1]);
    // A character that the face lacks is named.
    assert_eq!(field(&set, "missing"), ["海", "海"]);
    assert!(
        set["next_step"].as_str().unwrap().contains("lacks 海"),
        "{set}"
    );
}

#[test]
fn lines_break_at_newlines_and_at_the_width_in_every_row() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    let ds = family(dir.path(), "demo");
    let out = dir.path().join("rows.png");
    let set = ok(
        &ds,
        &installed,
        &[
            "render",
            "rows",
            "Hamburg fonstiv\nquick brown fox",
            "--out",
            out.to_str().unwrap(),
            "--width",
            "200",
            "--row",
            "style:Regular",
            "--row",
            "style:Bold",
        ],
    );
    for row in set["rows"].as_array().unwrap() {
        let lines = row["lines"].as_array().unwrap();
        assert!(lines.len() >= 4, "{row}");
        let baselines: Vec<f64> = lines
            .iter()
            .map(|l| l["baseline_px"].as_f64().unwrap())
            .collect();
        assert!(baselines.windows(2).all(|w| w[0] < w[1]), "{row}");
    }
}

#[test]
fn a_source_that_cannot_be_read_is_refused_with_a_next_step() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    let ds = family(dir.path(), "demo");
    let out = dir.path().join("rows.png");
    let refuse = |row: &str| {
        refused(
            &ds,
            &installed,
            &[
                "render",
                "rows",
                TEXT,
                "--out",
                out.to_str().unwrap(),
                "--row",
                row,
            ],
        )
    };
    let style = refuse("style:Black");
    assert_eq!(style["code"], "not_found");
    assert!(
        style["hint"].as_str().unwrap().contains("Regular, Bold"),
        "{style}"
    );
    let font = refuse("font:No Such Font");
    assert_eq!(font["code"], "not_found");
    assert!(
        font["hint"].as_str().unwrap().contains("installed font"),
        "{font}"
    );
    for bad in ["nope:1", "before:0", "before:many"] {
        let e = refuse(bad);
        assert_eq!(e["code"], "validation", "{bad}: {e}");
        assert!(e["hint"].as_str().unwrap().contains("--row"), "{bad}: {e}");
    }
    let empty = refused(
        &ds,
        &installed,
        &["render", "rows", " ", "--out", out.to_str().unwrap()],
    );
    assert!(
        empty["hint"].as_str().unwrap().contains("render rows"),
        "{empty}"
    );
    assert!(!out.exists(), "a refused run draws nothing");
}
