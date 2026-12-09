//! CLI blackbox tests: `font compare` sets every character beside the same
//! character in other fonts, most different first. Each character takes the
//! first named font that draws it. The fonts are found by file or by
//! installed name; `LOVELETTER_INSTALLED_FONTS` names the folders that stand
//! for the installed fonts, so the test never reads this machine's own.
//! These tests sit below the UI layer because they check the reply's
//! measures and order; the Compare window scenario shows the same rows.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";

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

/// A font of one template, drawn and built into `installed` under `family`.
fn installed_font(dir: &Path, installed: &Path, family: &str, template: &str) {
    let ds = crate::fixtures::font_into(
        &dir.join(family),
        &["--family", family, "--template", template],
        &[&["glyph", "derive", "--all"]],
    );
    let out = installed.join(format!("{family}-Regular.ttf"));
    ok(
        &ds,
        installed,
        &["font", "build", "--out", out.to_str().unwrap()],
    );
}

fn chars(rows: &Value) -> Vec<(char, String, f64)> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["char"].as_str().unwrap().chars().next().unwrap(),
                r["reference"].as_str().unwrap().to_owned(),
                r["difference"].as_f64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn each_character_takes_the_first_font_that_draws_it_most_different_first() {
    let dir = tempfile::tempdir().unwrap();
    let installed: PathBuf = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    installed_font(dir.path(), &installed, "Alpha", "latin-basic");
    installed_font(dir.path(), &installed, "Beta", "cyrillic-basic");
    let (_font_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["font", "add-template", "cyrillic-basic"],
            &["glyph", "derive", "--all"],
            &[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"ellipse","width":120,"contrast":0.1,"angle_deg":0,"join":"round"}"#,
            ],
        ],
    );

    // Latin comes from Alpha, the first that draws it; Cyrillic from Beta.
    let r = ok(
        &ds,
        &installed,
        &[
            "font",
            "compare",
            "--against",
            "Alpha",
            "--against",
            "Beta",
            "--top",
            "2000",
        ],
    );
    let fonts = r["fonts"].as_array().unwrap();
    assert_eq!(fonts[0]["name"], "Alpha", "{r}");
    assert_eq!(fonts[1]["name"], "Beta", "{r}");
    assert!(fonts[0]["characters"].as_u64().unwrap() > 50, "{r}");
    assert!(fonts[1]["characters"].as_u64().unwrap() > 30, "{r}");
    let rows = chars(&r["rows"]);
    assert_eq!(rows.len() as u64, r["compared"].as_u64().unwrap(), "{r}");
    for (c, reference, _) in &rows {
        let cyrillic = ('\u{400}'..='\u{4ff}').contains(c);
        let expected = if cyrillic { "Beta" } else { "Alpha" };
        assert_eq!(reference, expected, "{c}");
    }
    // Most different first, and each measure between 0 and 1.
    assert!(rows.windows(2).all(|w| w[0].2 >= w[1].2), "{r}");
    for row in r["rows"].as_array().unwrap() {
        for measure in ["difference", "shape", "weight", "proportion", "size"] {
            let v = row[measure].as_f64().unwrap();
            assert!((0.0..=1.0).contains(&v), "{row}");
        }
    }

    // A set narrows the characters, and --least-first turns the order round.
    let r = ok(
        &ds,
        &installed,
        &[
            "font",
            "compare",
            "--against",
            "Alpha",
            "--against",
            "Beta",
            "--set",
            "cyrillic-basic",
            "--least-first",
        ],
    );
    let rows = chars(&r["rows"]);
    assert!(!rows.is_empty(), "{r}");
    // The template's own characters: its letters and the signs that it draws,
    // never the Latin letters of the font.
    assert!(rows.iter().all(|(c, _, _)| !c.is_ascii_alphabetic()), "{r}");
    assert!(rows.windows(2).all(|w| w[0].2 <= w[1].2), "{r}");
    assert_eq!(r["order"], "least_different_first");

    // The sheet holds the listed pairs.
    let sheet = dir.path().join("compare.png");
    let r = ok(
        &ds,
        &installed,
        &[
            "font",
            "compare",
            "--against",
            "Beta",
            "--set",
            "cyrillic",
            "--top",
            "16",
            "--sheet",
            sheet.to_str().unwrap(),
        ],
    );
    assert!(sheet.is_file(), "{r}");
    assert!(
        r["sheet"]["width"].as_u64().unwrap() > r["sheet"]["height"].as_u64().unwrap(),
        "{r}"
    );

    // A name that is no file and no installed font is refused with a way on.
    let e = run(
        &ds,
        &installed,
        &["font", "compare", "--against", "No Such Face"],
    );
    assert_eq!(e["ok"], false, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("No Such Face"),
        "{e}"
    );
}

/// A font compared with a build of itself differs by nothing: the measures
/// read the drawing, not where it came from.
#[test]
fn a_font_compared_with_its_own_build_differs_by_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let installed: PathBuf = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    let (_font_dir, ds) = crate::fixtures::font(
        &["--family", "Same", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let ttf = installed.join("Same-Regular.ttf");
    ok(
        &ds,
        &installed,
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    let r = ok(
        &ds,
        &installed,
        &[
            "font",
            "compare",
            "--against",
            ttf.to_str().unwrap(),
            "--set",
            "latin",
        ],
    );
    assert!(r["median"].as_f64().unwrap() <= 0.02, "{r}");
    assert_eq!(r["no_reference"], 0, "{r}");
}

#[test]
fn a_copy_of_the_font_kept_before_a_change_ranks_the_changed_glyph_first() {
    let dir = tempfile::tempdir().unwrap();
    let installed: PathBuf = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    let new = ["--family", "Demo", "--template", "latin-basic"];
    let steps: &[&[&str]] = &[&["glyph", "derive", "--all"]];
    let ds = crate::fixtures::font_into(&dir.path().join("after"), &new, steps);
    let copy = crate::fixtures::font_into(&dir.path().join("before"), &new, steps);
    ok(
        &ds,
        &installed,
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            r#"[{"id":"bowl","role":"bowl","skeleton":"arc(250,250,120,120,0,360)"}]"#,
        ],
    );
    // The copy is a folder that holds a designspace: a loveletter font.
    let v = ok(
        &ds,
        &installed,
        &[
            "font",
            "compare",
            "--against",
            copy.parent().unwrap().to_str().unwrap(),
            "--top",
            "3",
        ],
    );
    assert_eq!(v["fonts"][0]["style"], "Regular", "{v}");
    // Most characters are unchanged; those built on o lead the list.
    assert_eq!(v["median"], 0.0, "{v}");
    let first = &v["rows"][0];
    assert!(
        first["difference"].as_f64().unwrap() > 0.0
            && first["glyph"].as_str().unwrap().starts_with('o'),
        "{v}"
    );
}

/// An installed face is found by its name wherever its file lies: loveletter
/// asks the platform's font service for the file and the face in it. On
/// macOS, PingFang SC lies in a framework's resources, not in a Fonts
/// folder, and it is one face of a collection. Recent macOS keeps its
/// outlines in Apple's `hvgl` table, which loveletter cannot read; the reply
/// is then a refusal that names the file, the face and the table. Either
/// way the face named is PingFang SC's own.
/// The test reads this Mac's own fonts, so it runs on macOS only.
#[test]
fn an_installed_face_outside_the_font_folders_is_found_by_its_name() {
    if !cfg!(target_os = "macos") {
        eprintln!(
            "skipped: PingFang SC is a macOS face; the unit tests of loveletter-compile read fontconfig's answers"
        );
        return;
    }
    let (_font_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let out = loveletter()
        .env_remove(INSTALLED)
        .arg("--font")
        .arg(&ds)
        .args([
            "font",
            "compare",
            "--against",
            "PingFang SC",
            "--set",
            "latin",
            "--top",
            "1",
        ])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    let (path, face) = if v["ok"] == true {
        let used = &v["result"]["fonts"][0];
        assert_eq!(used["name"], "PingFang SC", "{v}");
        assert!(used["characters"].as_u64().unwrap() > 0, "{v}");
        (used["path"].clone(), used["face"].clone())
    } else {
        let error = &v["error"];
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("PingFang SC") && message.contains("outlines"),
            "{v}"
        );
        assert!(error["hint"].as_str().is_some(), "{v}");
        (
            error["details"]["path"].clone(),
            error["details"]["face"].clone(),
        )
    };
    let bytes = std::fs::read(path.as_str().unwrap()).expect("the file found");
    let font = read_fonts::FontRef::from_index(&bytes, face.as_u64().unwrap() as u32).unwrap();
    let name = read_fonts::TableProvider::name(&font).unwrap();
    // The name table holds the family in several languages; one is English.
    let families: Vec<String> = name
        .name_record()
        .iter()
        .filter(|r| r.name_id() == read_fonts::types::NameId::FAMILY_NAME)
        .filter_map(|r| r.string(name.string_data()).ok().map(|s| s.to_string()))
        .collect();
    assert!(
        families.iter().any(|f| f == "PingFang SC"),
        "{families:?}: {v}"
    );
}

/// On Windows, DirectWrite finds an installed face by its family name in any
/// language. `微软雅黑` is the Chinese name of Microsoft YaHei, which Windows
/// installs everywhere. loveletter reads the English names in the files of
/// the font folders, so only the font service knows that name. The face
/// that the service gives is one of its file's faces, and that face's name
/// table names the family asked for. The UI face of the same collection
/// shows that the place in the collection comes back too.
#[cfg(windows)]
#[test]
fn on_windows_an_installed_face_is_found_by_its_name_in_another_language() {
    let fonts = std::env::var_os("WINDIR")
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("Fonts");
    if !fonts.join("msyh.ttc").is_file() {
        eprintln!("skipped: Microsoft YaHei is not installed on this Windows");
        return;
    }
    let (_font_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    for (asked, family) in [
        ("微软雅黑", "Microsoft YaHei"),
        ("Microsoft YaHei UI", "Microsoft YaHei UI"),
    ] {
        let out = loveletter()
            .env_remove(INSTALLED)
            .arg("--font")
            .arg(&ds)
            .args(["font", "compare", "--against", asked])
            .args(["--set", "latin", "--top", "1"])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        assert_eq!(v["ok"], true, "{asked}: {v}");
        let used = &v["result"]["fonts"][0];
        let path = used["path"].as_str().unwrap();
        assert!(
            path.to_ascii_lowercase().ends_with("msyh.ttc"),
            "{asked}: {v}"
        );
        let bytes = std::fs::read(path).expect("the file found");
        let face = used["face"].as_u64().unwrap() as u32;
        let font = read_fonts::FontRef::from_index(&bytes, face).unwrap();
        let name = read_fonts::TableProvider::name(&font).unwrap();
        let families: Vec<String> = name
            .name_record()
            .iter()
            .filter(|r| r.name_id() == read_fonts::types::NameId::FAMILY_NAME)
            .filter_map(|r| r.string(name.string_data()).ok().map(|s| s.to_string()))
            .collect();
        assert!(
            families.iter().any(|f| f == family),
            "{asked}: {families:?} {v}"
        );
    }
}
