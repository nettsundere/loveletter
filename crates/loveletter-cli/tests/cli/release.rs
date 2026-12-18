//! CLI e2e: `font release` builds every style, and sets the licence where a
//! style does not name one yet. It zips each TTF together with OFL.txt, and
//! records the licensing as one undo step. The blackbox UI layer cannot own
//! this test: a release writes files, shows no window, and is a CLI-only
//! command.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::types::NameId;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;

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

/// Read the zip that `font release` writes: each entry by name, inflated.
/// The writer uses DEFLATE and no directories. So this reads the local
/// headers, the central directory and the DEFLATE streams directly.
fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let u16_at = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    // End of central directory, found from the end.
    let mut eocd = bytes.len() - 22;
    while &bytes[eocd..eocd + 4] != b"PK\x05\x06" {
        eocd -= 1;
    }
    let count = u16_at(eocd + 10);
    let mut cd = u32_at(eocd + 16);
    let mut entries = BTreeMap::new();
    for _ in 0..count {
        assert_eq!(&bytes[cd..cd + 4], b"PK\x01\x02", "central directory entry");
        let method = u16_at(cd + 10);
        let compressed = u32_at(cd + 20);
        let name_len = u16_at(cd + 28);
        let extra_len = u16_at(cd + 30);
        let comment_len = u16_at(cd + 32);
        let local = u32_at(cd + 42);
        let name = String::from_utf8(bytes[cd + 46..cd + 46 + name_len].to_vec()).unwrap();
        // The local header gives where the data begins.
        assert_eq!(&bytes[local..local + 4], b"PK\x03\x04", "local file header");
        let lname = u16_at(local + 26);
        let lextra = u16_at(local + 28);
        let data_at = local + 30 + lname + lextra;
        let raw = &bytes[data_at..data_at + compressed];
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(raw)
                    .read_to_end(&mut out)
                    .unwrap();
                out
            }
            _ => panic!("unexpected zip method {method}"),
        };
        entries.insert(name, data);
        cd += 46 + name_len + extra_len + comment_len;
    }
    entries
}

#[test]
fn release_writes_ttf_zip_and_licensing() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["glyph", "derive", "--all"]);
    let out = dir.path().join("release");
    let reply = ok(
        &ds,
        &[
            "font",
            "release",
            "--out",
            out.to_str().unwrap(),
            "--license",
            "ofl",
        ],
    );
    assert_eq!(reply["license"], "ofl");
    assert_eq!(reply["set"], 1);
    let style = &reply["styles"][0];
    assert_eq!(style["style"], "Regular");
    assert_eq!(style["set"], true);
    let ttf = PathBuf::from(style["ttf"].as_str().unwrap());
    let woff2 = PathBuf::from(style["woff2"].as_str().unwrap());
    let woff = PathBuf::from(style["woff"].as_str().unwrap());
    let zip = PathBuf::from(style["zip"].as_str().unwrap());
    assert_eq!(ttf, out.join("Demo-Regular.ttf"));
    assert_eq!(woff2, out.join("Demo-Regular.woff2"));
    assert!(ttf.exists(), "{ttf:?}");
    assert!(woff.exists(), "{woff:?}");
    // The WOFF2 beside it: the smallest of the three.
    let woff2_bytes = std::fs::read(&woff2).unwrap();
    assert_eq!(&woff2_bytes[..4], b"wOF2");
    assert!(woff2_bytes.len() < std::fs::metadata(&woff).unwrap().len() as usize);
    assert!(zip.exists(), "{zip:?}");

    // The built TTF contains the licence, its URL, the version and a
    // copyright. It also allows installable embedding (fsType 0, not
    // preview-only).
    let bytes = std::fs::read(&ttf).unwrap();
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
    // fontc appends its own version to name ID 5, so the record reads
    // "Version 1.000;fontc …". The version that we set is part of it.
    assert!(
        names(&bytes, 5).iter().any(|n| n.contains("1.000")),
        "{:?}",
        names(&bytes, 5)
    );
    assert!(
        names(&bytes, 0)
            .iter()
            .any(|n| n.starts_with("Copyright (c) ")),
        "{:?}",
        names(&bytes, 0)
    );
    let font = FontRef::new(&bytes).unwrap();
    assert_eq!(
        font.os2().unwrap().fs_type(),
        0,
        "installable, not preview-only"
    );

    // The zip holds that TTF and the SIL Open Font License's OFL.txt.
    let entries = unzip(&std::fs::read(&zip).unwrap());
    let names_in_zip: Vec<&str> = entries.keys().map(String::as_str).collect();
    assert_eq!(names_in_zip, vec!["Demo-Regular.ttf", "OFL.txt"]);
    assert_eq!(entries["Demo-Regular.ttf"], bytes, "the zip holds the TTF");
    let ofl = String::from_utf8(entries["OFL.txt"].clone()).unwrap();
    assert!(ofl.contains("SIL OPEN FONT LICENSE Version 1.1"), "{ofl}");
    assert!(ofl.contains("PREAMBLE"), "{ofl}");
    // Its first line is the font's own copyright, not the form that the
    // licence prints for a holder to fill in.
    let info = ok(&ds, &["font", "info"])["info"].clone();
    assert_eq!(ofl.lines().next(), info["copyright"].as_str(), "{ofl}");
    assert!(!ofl.contains('<'), "no blank of the form is left: {ofl}");

    // The font now names the licence, recorded as one undo step.
    let info = ok(&ds, &["font", "info"])["info"].clone();
    assert_eq!(info["license"], "SIL Open Font License 1.1");
    assert_eq!(info["version"], "1.000");
    let history = ok(&ds, &["history", "--limit", "1"]);
    assert_eq!(
        history["entries"][0]["summary"],
        "set Demo Regular and its licensing"
    );
    assert_eq!(
        reply["undo"]["summary"],
        "set Demo Regular and its licensing"
    );

    // A second release into a fresh folder sets nothing new. There is no
    // second undo step, and the files are written again.
    let out2 = dir.path().join("release2");
    let again = ok(
        &ds,
        &[
            "font",
            "release",
            "--out",
            out2.to_str().unwrap(),
            "--license",
            "ofl",
        ],
    );
    assert_eq!(again["set"], 0);
    assert!(again["undo"] == Value::Null);
    // The reply spells the path as the system does (`\` on Windows), so it
    // is compared as a path.
    assert_eq!(
        PathBuf::from(again["styles"][0]["ttf"].as_str().unwrap()),
        out2.join("Demo-Regular.ttf")
    );
    assert_eq!(
        ok(&ds, &["history", "--limit", "1"])["entries"][0]["summary"],
        "set Demo Regular and its licensing"
    );
}

#[test]
fn release_zips_the_family_once_and_counts_each_style() {
    use skrifa::MetadataProvider;
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["glyph", "derive", "--all"]);
    ok(&ds, &["font", "add-style", "Bold"]);
    let out = dir.path().join("release");
    // The plan names the family's zip before anything is written.
    let plan = ok(
        &ds,
        &[
            "font",
            "release",
            "--out",
            out.to_str().unwrap(),
            "--license",
            "ofl",
            "--dry-run",
        ],
    );
    assert_eq!(
        PathBuf::from(plan["family_zip"].as_str().unwrap()),
        out.join("demo.zip")
    );
    assert!(!out.exists());

    let reply = ok(
        &ds,
        &[
            "font",
            "release",
            "--out",
            out.to_str().unwrap(),
            "--license",
            "ofl",
        ],
    );
    // One zip named after the family holds the TTF of every style, as
    // written to the folder, with OFL.txt beside them.
    let family_zip = PathBuf::from(reply["family_zip"].as_str().unwrap());
    assert_eq!(family_zip, out.join("demo.zip"));
    let entries = unzip(&std::fs::read(&family_zip).unwrap());
    let names_in_zip: Vec<&str> = entries.keys().map(String::as_str).collect();
    assert_eq!(
        names_in_zip,
        vec!["Demo-Bold.ttf", "Demo-Regular.ttf", "OFL.txt"]
    );
    assert!(
        String::from_utf8(entries["OFL.txt"].clone())
            .unwrap()
            .contains("SIL OPEN FONT LICENSE Version 1.1")
    );
    assert!(
        reply["next"].as_str().unwrap().contains("demo.zip"),
        "{}",
        reply["next"]
    );
    let styles = reply["styles"].as_array().unwrap();
    assert_eq!(styles.len(), 2);
    for row in styles {
        let style = row["style"].as_str().unwrap();
        let ttf = std::fs::read(row["ttf"].as_str().unwrap()).unwrap();
        assert_eq!(
            entries[&format!("Demo-{style}.ttf")],
            ttf,
            "{style} in the zip"
        );
        // Each style reports the counts that a page about it would quote:
        // the characters that it maps and the glyphs that it contains.
        let font = FontRef::new(&ttf).unwrap();
        let characters = font.charmap().mappings().count() as u64;
        let glyphs = u64::from(font.maxp().unwrap().num_glyphs());
        assert_eq!(row["characters"], characters, "{style}: {row}");
        assert_eq!(row["glyphs"], glyphs, "{style}: {row}");
        assert!(characters > 50 && glyphs > characters, "{style}: {row}");
    }

    // The folder describes itself. release.json names every file with its
    // size, and gives each style's counts. So a site can read the folder
    // instead of the reply.
    assert_eq!(
        PathBuf::from(plan["manifest"].as_str().unwrap()),
        out.join("release.json")
    );
    assert_eq!(
        PathBuf::from(reply["manifest"].as_str().unwrap()),
        out.join("release.json")
    );
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(out.join("release.json")).unwrap()).unwrap();
    assert_eq!(manifest["family"], "Demo");
    assert_eq!(manifest["version"], "1.000", "{manifest}");
    assert_eq!(manifest["family_zip"]["file"], "demo.zip");
    assert_eq!(
        manifest["family_zip"]["bytes"],
        std::fs::metadata(&family_zip).unwrap().len()
    );
    let described = manifest["styles"].as_array().unwrap();
    assert_eq!(described.len(), 2);
    for (entry, row) in described.iter().zip(styles) {
        let style = row["style"].as_str().unwrap();
        assert_eq!(entry["style"], row["style"]);
        assert_eq!(entry["version"], "1.000", "{style}: {entry}");
        for kind in ["ttf", "woff2", "woff", "zip"] {
            let path = PathBuf::from(row[kind].as_str().unwrap());
            assert_eq!(
                entry[kind]["file"],
                path.file_name().unwrap().to_str().unwrap(),
                "{style} {kind}"
            );
            assert_eq!(
                entry[kind]["bytes"],
                std::fs::metadata(&path).unwrap().len(),
                "{style} {kind}"
            );
        }
        assert_eq!(entry["characters"], row["characters"], "{style}");
        assert_eq!(entry["glyphs"], row["glyphs"], "{style}");
        assert_eq!(entry["license"]["name"], "SIL Open Font License 1.1");
        assert_eq!(entry["license"]["url"], "https://scripts.sil.org/OFL");
        assert!(
            entry["license"]["copyright"].is_string(),
            "{style}: {entry}"
        );
    }

    // Without --license ofl nothing is zipped, not even the family, and
    // release.json records that.
    let plain = dir.path().join("plain");
    let reply = ok(&ds, &["font", "release", "--out", plain.to_str().unwrap()]);
    assert_eq!(reply["family_zip"], Value::Null);
    assert!(!plain.join("demo.zip").exists());
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(plain.join("release.json")).unwrap()).unwrap();
    assert_eq!(manifest["family_zip"], Value::Null);
    assert_eq!(manifest["styles"][0]["zip"], Value::Null);
    assert_eq!(manifest["styles"][0]["ttf"]["file"], "Demo-Regular.ttf");
}
