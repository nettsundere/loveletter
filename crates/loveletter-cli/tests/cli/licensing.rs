//! CLI blackbox tests: what the built font records about who made it and
//! how it may be shared. `font set-info` sets the copyright, licence and
//! version. The build writes them into the name table (IDs 0, 13, 14 and 5)
//! and marks the font installable (fsType 0). `check` warns when a font that
//! is about to be shared records none of this.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::types::NameId;
use read_fonts::{FontRef, TableProvider};
use serde_json::{Value, json};

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo"])
        .assert()
        .success();
    dir.join("Demo.designspace")
}

fn warning_codes(font: &Path) -> Vec<String> {
    ok(font, &["check"])["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap().to_owned())
        .collect()
}

/// The name records of a built font for `id`, as strings.
fn names(ttf: &[u8], id: u16) -> Vec<String> {
    let font = FontRef::new(ttf).unwrap();
    let name = font.name().unwrap();
    name.name_record()
        .iter()
        .filter(|r| r.name_id() == NameId::new(id))
        .filter_map(|r| r.string(name.string_data()).ok())
        .map(|s| s.chars().collect())
        .collect()
}

#[test]
fn the_licence_is_set_and_the_built_font_carries_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["glyph", "derive", "--all"]);

    // A fresh font records none of it, and `check` warns but does not fail.
    let warnings = warning_codes(&ds);
    assert!(
        warnings.contains(&"no_copyright".to_owned()),
        "{warnings:?}"
    );
    assert!(warnings.contains(&"no_license".to_owned()), "{warnings:?}");
    assert!(warnings.contains(&"no_version".to_owned()), "{warnings:?}");
    assert!(
        ok(&ds, &["check"])["problems"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Set it in one undo step, and the warnings go away.
    ok(
        &ds,
        &[
            "font",
            "set-info",
            "--copyright",
            "Copyright (c) 2026, Vladimir Kiselev",
            "--license",
            "SIL Open Font License 1.1",
            "--license-url",
            "https://scripts.sil.org/OFL",
            "--version",
            "1.000",
        ],
    );
    let info = ok(&ds, &["font", "info"])["info"].clone();
    assert_eq!(info["copyright"], "Copyright (c) 2026, Vladimir Kiselev");
    assert_eq!(info["license"], "SIL Open Font License 1.1");
    assert_eq!(info["license_url"], "https://scripts.sil.org/OFL");
    assert_eq!(info["version"], "1.000");
    assert!(warning_codes(&ds).is_empty());
    assert_eq!(
        ok(&ds, &["history", "--limit", "1"])["entries"][0]["summary"],
        "set Demo Regular and its licensing"
    );

    // The built font contains it, and is installable (fsType 0, not 4).
    let out = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let bytes = std::fs::read(&out).unwrap();
    assert!(
        names(&bytes, 0)
            .iter()
            .any(|n| n == "Copyright (c) 2026, Vladimir Kiselev"),
        "{:?}",
        names(&bytes, 0)
    );
    assert!(
        names(&bytes, 13)
            .iter()
            .any(|n| n == "SIL Open Font License 1.1"),
        "{:?}",
        names(&bytes, 13)
    );
    assert!(
        names(&bytes, 14)
            .iter()
            .any(|n| n == "https://scripts.sil.org/OFL"),
        "{:?}",
        names(&bytes, 14)
    );
    let font = FontRef::new(&bytes).unwrap();
    assert_eq!(
        font.os2().unwrap().fs_type(),
        0,
        "installable, not preview-only"
    );

    // Undo puts the licensing back to none.
    ok(
        &ds,
        &[
            "undo",
            "--id",
            &ok(&ds, &["history"])["entries"][0]["id"].to_string(),
        ],
    );
    assert_eq!(ok(&ds, &["font", "info"])["info"]["copyright"], Value::Null);
}

#[test]
fn a_version_is_stored_as_a_person_reads_it_and_reaches_every_style() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["font", "add-style", "Bold"]);
    // `1.1` means 1.100, as the number would be read; three digits are
    // kept exactly.
    let table = [
        ("1.1", "1.100"),
        ("1.10", "1.100"),
        ("1.100", "1.100"),
        ("1.001", "1.001"),
        ("1.5", "1.500"),
        ("2", "2.000"),
    ];
    for (given, stored) in table {
        let reply = ok(&ds, &["font", "set-info", "--version", given]);
        assert_eq!(reply["version"], stored, "{given}: {reply}");
        assert_eq!(
            reply["name_id_5"],
            format!("Version {stored}"),
            "{given}: {reply}"
        );
        // A version belongs to the family, so both styles now record it.
        assert_eq!(
            reply["in_styles"],
            json!(["Regular", "Bold"]),
            "{given}: {reply}"
        );
        assert_eq!(
            ok(&ds, &["font", "info"])["info"]["version"],
            stored,
            "{given}"
        );
        assert_eq!(
            ok(&ds, &["--in-style", "Bold", "font", "info"])["info"]["version"],
            stored,
            "{given} in Bold"
        );
    }
    // `--only` limits the change to one style, as --only does for every
    // family edit.
    let reply = ok(&ds, &["--only", "font", "set-info", "--version", "3.2"]);
    assert_eq!(reply["in_styles"], json!(["Regular"]), "{reply}");
    assert_eq!(ok(&ds, &["font", "info"])["info"]["version"], "3.200");
    assert_eq!(
        ok(&ds, &["--in-style", "Bold", "font", "info"])["info"]["version"],
        "2.000"
    );
    // Bold's own licensing line, kept to Bold with --only, stays after the
    // version is set for the whole family. Only the given field is copied
    // to the other styles.
    let reply = ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "font",
            "set-info",
            "--copyright",
            "Bold only",
        ],
    );
    assert_eq!(reply["in_styles"], json!(["Bold"]), "{reply}");
    assert_eq!(
        reply["next_step"],
        "--only kept the copyright to Bold; the family's other styles say their own.",
        "{reply}"
    );
    let reply = ok(&ds, &["font", "set-info", "--version", "4.0"]);
    assert_eq!(
        reply["next_step"], "Bold took the version. --only keeps a change to this style.",
        "{reply}"
    );
    let bold = ok(&ds, &["--in-style", "Bold", "font", "info"])["info"].clone();
    assert_eq!(bold["version"], "4.000");
    assert_eq!(bold["copyright"], "Bold only");
    assert_eq!(
        ok(&ds, &["font", "info"])["info"]["copyright"],
        Value::Null,
        "Bold's own line stayed Bold's"
    );

    // Setting a copyright alone copies the copyright and nothing else. Bold
    // records a different version, and keeps it.
    ok(&ds, &["--only", "font", "set-info", "--version", "5.0"]);
    let reply = ok(&ds, &["font", "set-info", "--copyright", "Everyone's"]);
    assert_eq!(reply["in_styles"], json!(["Regular", "Bold"]), "{reply}");
    assert_eq!(
        reply["next_step"], "Bold took the copyright. --only keeps a change to this style.",
        "{reply}"
    );
    let bold = ok(&ds, &["--in-style", "Bold", "font", "info"])["info"].clone();
    assert_eq!(bold["copyright"], "Everyone's");
    assert_eq!(
        bold["version"], "4.000",
        "a copyright alone moves no version"
    );
    assert_eq!(ok(&ds, &["font", "info"])["info"]["version"], "5.000");
    // With two fields at once, both are copied, and the reply names them
    // together. The reply also names a style that already records them.
    let reply = ok(
        &ds,
        &[
            "font",
            "set-info",
            "--version",
            "4.0",
            "--designer",
            "A. Designer",
        ],
    );
    assert_eq!(
        reply["next_step"],
        "Bold took the version and designer. --only keeps a change to this style.",
        "{reply}"
    );
    let reply = ok(&ds, &["font", "set-info", "--designer", "A. Designer"]);
    assert_eq!(
        reply["next_step"], "Bold already said the designer. --only keeps a change to this style.",
        "{reply}"
    );
    assert_eq!(reply["in_styles"], json!(["Regular", "Bold"]), "{reply}");

    // A value that is not a version is refused, and the hint gives the rule.
    for bad in ["abc", "1.0001", ".5", "1.1.1"] {
        let v = run(&ds, &["font", "set-info", "--version", bad]);
        assert_eq!(v["ok"], false, "{bad}: {v}");
        assert_eq!(v["error"]["code"], "validation", "{bad}: {v}");
        assert!(
            v["error"]["hint"].as_str().is_some_and(|h| !h.is_empty()),
            "{bad}: {v}"
        );
    }
    assert_eq!(ok(&ds, &["font", "info"])["info"]["version"], "4.000");

    // The version name in the built font matches the stored version. A
    // family built to a .ttf stem writes one file per style, with the style's
    // name added: Demo-Bold.ttf.
    let out = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let bytes = std::fs::read(dir.path().join("Demo-Bold.ttf")).unwrap();
    assert!(
        names(&bytes, 5)
            .iter()
            .any(|n| n.starts_with("Version 4.000")),
        "{:?}",
        names(&bytes, 5)
    );
}

/// The makers' own links: the designer's page (name ID 12), the manufacturer
/// (8) and the manufacturer's page (11). `font set-info` sets them, `font
/// info` shows them, the built font carries them, and undo removes them.
#[test]
fn the_makers_links_are_set_and_the_built_font_carries_them() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["glyph", "derive", "--all"]);
    ok(&ds, &["font", "add-style", "Bold"]);

    // A fresh font has none of them, and `font info` names each field.
    let info = ok(&ds, &["font", "info"]);
    for field in ["designer_url", "manufacturer", "manufacturer_url"] {
        assert!(info["info"].get(field).is_some(), "{field}: {info}");
        assert_eq!(info["info"][field], Value::Null, "{field}: {info}");
    }

    let reply = ok(
        &ds,
        &[
            "font",
            "set-info",
            "--designer",
            "A. Designer",
            "--designer-url",
            "  https://designer.example/about ",
            "--manufacturer",
            "Example Type",
            "--manufacturer-url",
            "http://type.example",
        ],
    );
    // The links belong to the family, so Bold takes them too.
    assert_eq!(reply["in_styles"], json!(["Regular", "Bold"]), "{reply}");
    assert_eq!(
        reply["next_step"],
        "Bold took the designer, designer URL, manufacturer and manufacturer URL. \
         --only keeps a change to this style.",
        "{reply}"
    );
    for style in ["Regular", "Bold"] {
        let info = ok(&ds, &["--in-style", style, "font", "info"]);
        let said = &info["info"];
        assert_eq!(said["designer"], "A. Designer", "{style}");
        // The spaces around a link are dropped.
        assert_eq!(
            said["designer_url"], "https://designer.example/about",
            "{style}"
        );
        assert_eq!(said["manufacturer"], "Example Type", "{style}");
        assert_eq!(said["manufacturer_url"], "http://type.example", "{style}");
        // A build that does not know the links could not read the change
        // in the history, so the font now needs format 26.
        assert_eq!(
            info["format"]["written"],
            crate::format_number::newest(),
            "{style}: {info}"
        );
    }
    assert_eq!(
        ok(&ds, &["history", "--limit", "1"])["entries"][0]["summary"],
        "set Demo Regular and its licensing"
    );

    // The built font carries each of them in its name table.
    let out = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    for file in ["Demo-Regular.ttf", "Demo-Bold.ttf"] {
        let bytes = std::fs::read(dir.path().join(file)).unwrap();
        for (id, text) in [
            (8, "Example Type"),
            (9, "A. Designer"),
            (11, "http://type.example"),
            (12, "https://designer.example/about"),
        ] {
            assert!(
                names(&bytes, id).iter().any(|n| n == text),
                "{file}, name ID {id}: {:?}",
                names(&bytes, id)
            );
        }
    }

    // An empty value clears one link and leaves the others.
    ok(&ds, &["font", "set-info", "--manufacturer-url", ""]);
    let said = ok(&ds, &["font", "info"])["info"].clone();
    assert_eq!(said["manufacturer_url"], Value::Null, "{said}");
    assert_eq!(said["manufacturer"], "Example Type", "{said}");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let bytes = std::fs::read(dir.path().join("Demo-Regular.ttf")).unwrap();
    assert!(names(&bytes, 11).is_empty(), "{:?}", names(&bytes, 11));
    assert!(!names(&bytes, 12).is_empty());

    // Undo brings the cleared link back, and a second undo removes all of
    // the links.
    ok(&ds, &["undo", "--latest"]);
    assert_eq!(
        ok(&ds, &["font", "info"])["info"]["manufacturer_url"],
        "http://type.example"
    );
    ok(&ds, &["undo", "--latest"]);
    let said = ok(&ds, &["font", "info"])["info"].clone();
    for field in [
        "designer",
        "designer_url",
        "manufacturer",
        "manufacturer_url",
    ] {
        assert_eq!(said[field], Value::Null, "{field}: {said}");
    }
}

/// A version that is undone, or cleared with an empty value, leaves the
/// font: `font info` reports none after the font is read again.
#[test]
fn a_version_that_is_undone_or_cleared_leaves_the_font() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["font", "set-info", "--version", "1.1"]);
    assert_eq!(ok(&ds, &["font", "info"])["info"]["version"], "1.100");
    ok(&ds, &["undo", "--latest"]);
    assert_eq!(ok(&ds, &["font", "info"])["info"]["version"], Value::Null);
    ok(&ds, &["font", "set-info", "--version", "2"]);
    ok(&ds, &["font", "set-info", "--version", ""]);
    assert_eq!(ok(&ds, &["font", "info"])["info"]["version"], Value::Null);
}

/// A link that no browser would open is refused, whichever link it is, and
/// the hint shows how an address is written. Nothing is stored.
#[test]
fn a_link_that_is_not_a_web_address_is_refused_with_a_hint() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    for flag in ["--designer-url", "--manufacturer-url", "--license-url"] {
        for bad in [
            "designer.example",
            "www.designer.example/about",
            "ftp://designer.example",
            "mailto:me@designer.example",
            "https://",
            "https://designer.example/a page",
        ] {
            let v = run(&ds, &["font", "set-info", flag, bad]);
            assert_eq!(v["ok"], false, "{flag} {bad}: {v}");
            assert_eq!(v["error"]["code"], "validation", "{flag} {bad}: {v}");
            assert_eq!(
                v["error"]["message"],
                format!("`{bad}` is not a web address"),
                "{flag} {bad}: {v}"
            );
            assert_eq!(
                v["error"]["hint"],
                "Write the whole address, starting with https:// or http://, \
                 as in https://example.com/fonts.",
                "{flag} {bad}: {v}"
            );
        }
    }
    let said = ok(&ds, &["font", "info"])["info"].clone();
    for field in ["designer_url", "manufacturer_url", "license_url"] {
        assert_eq!(said[field], Value::Null, "{field}: {said}");
    }
    assert!(
        ok(&ds, &["history"])["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| !e["summary"]
                .as_str()
                .unwrap_or_default()
                .contains("licensing")),
        "a refused link leaves no change behind"
    );
}

/// With --files, the style is renamed in its files, and what the same
/// command says about the makers is stored as well.
#[test]
fn a_rename_of_the_files_keeps_what_the_command_says_about_the_makers() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(
        &ds,
        &[
            "font",
            "set-info",
            "--style",
            "Book",
            "--files",
            "--manufacturer",
            "Example Type",
        ],
    );
    assert!(dir.path().join("Demo-Book.ufo").exists());
    let said = ok(&ds, &["font", "info"])["info"].clone();
    assert_eq!(said["style_name"], "Book", "{said}");
    assert_eq!(said["manufacturer"], "Example Type", "{said}");
}
