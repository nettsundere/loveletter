//! CLI blackbox test: a Devanagari font from `devanagari-basic` can set
//! Marathi.
//!
//! - ळ and ऴ are letters of their own on the shared headline.
//! - Text tagged `mr` gets the Marathi ल and श (`la.loclMAR`, `sha.loclMAR`),
//!   and untagged text gets the Hindi ones.
//! - Inside a cluster, the Marathi form still forms its letter's half form and
//!   conjuncts (ल्या, श्र), as Marathi type draws them.
//!
//! HarfBuzz (`shape`), Core Text and the layout agree on all of this. The
//! test sits below the UI layer because the accessibility tree does not show
//! how a text engine reads the built font.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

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

/// A font created from `devanagari-basic`, with every placeholder accepted.
fn marathi(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "devanagari-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// A glyph at the place where a text engine put it: its name, x and y, in
/// font units.
type Line = Vec<(String, f64, f64)>;

fn shaped(font: &Path, text: &str, language: Option<&str>) -> Line {
    let mut args = vec!["shape", text];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    let mut pen = 0.0;
    let mut out = Vec::new();
    for g in ok(font, &args)["glyphs"].as_array().unwrap() {
        out.push((
            g["glyph"].as_str().unwrap().to_owned(),
            pen + g["x_offset"].as_f64().unwrap(),
            g["y_offset"].as_f64().unwrap(),
        ));
        pen += g["x_advance"].as_f64().unwrap();
    }
    out
}

fn laid_out(font: &Path, text: &str, language: Option<&str>) -> Line {
    let mut args = vec!["layout", text];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    ok(font, &args)["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
            )
        })
        .collect()
}

/// The glyphs Core Text places for `text` in the built font, tagged with
/// `language` when given.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str, language: Option<&str>) -> Vec<String> {
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let mut cmd = std::process::Command::new("xcrun");
    cmd.args(["swift"]).arg(&helper).arg(ttf).arg(text);
    if let Some(language) = language {
        cmd.arg(language);
    }
    let out = cmd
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
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

fn names(line: &Line) -> Vec<&str> {
    line.iter().map(|(n, _, _)| n.as_str()).collect()
}

/// Each word, untagged and tagged `mr`, with the glyphs that draw it.
const WORDS: [(&str, &[&str], &[&str]); 7] = [
    (
        "बाळ",
        &["ba", "aa_matra", "lla"],
        &["ba", "aa_matra", "lla"],
    ),
    ("ऴ", &["llla"], &["llla"]),
    (
        "मुलगा",
        &["ma", "u_matra", "la", "ga", "aa_matra"],
        &["ma", "u_matra", "la.loclMAR", "ga", "aa_matra"],
    ),
    (
        "शाळा",
        &["sha", "aa_matra", "lla", "aa_matra"],
        &["sha.loclMAR", "aa_matra", "lla", "aa_matra"],
    ),
    // The Marathi ल and श still form the half ल and the conjunct श्र.
    (
        "ल्या",
        &["la.half", "ya", "aa_matra"],
        &["la.half", "ya", "aa_matra"],
    ),
    ("श्र", &["sha_ra"], &["sha_ra"]),
    ("ल्ल", &["la.half", "la"], &["la.half", "la.loclMAR"]),
];

#[test]
fn marathi_text_takes_its_la_and_sha_and_keeps_their_clusters() {
    let dir = tempfile::tempdir().unwrap();
    let ds = marathi(dir.path());

    // ळ and ऴ are one glyph each; ळ hangs from the headline.
    let set = ok(&ds, &["layout", "ळऴ"]);
    assert_eq!(set["missing"], serde_json::json!([]), "{set}");
    let lla = ok(&ds, &["glyph", "show", "lla"])["glyph"].clone();
    assert!(
        lla["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["base"] == "headline"),
        "{lla}"
    );
    assert_eq!(
        ok(&ds, &["glyph", "show", "llla"])["glyph"]["components"][0]["base"],
        "lla"
    );

    // The font has a Marathi locale, and its Marathi forms are drawn
    // differently from the Hindi ones.
    let locales = ok(&ds, &["font", "locales"]);
    assert!(
        locales["locales"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["locale"] == "mr"),
        "{locales}"
    );
    let outline = |glyph: &str| ok(&ds, &["glyph", "show", glyph])["glyph"]["outline"].clone();
    assert_ne!(outline("la.loclMAR"), outline("la"));
    assert_ne!(outline("sha.loclMAR"), outline("sha"));

    for (word, hindi, marathi) in WORDS {
        for (language, want) in [(None, hindi), (Some("mr"), marathi)] {
            let by_shape = shaped(&ds, word, language);
            assert_eq!(names(&by_shape), want, "{word} {language:?}");
            let by_layout = laid_out(&ds, word, language);
            assert_eq!(names(&by_layout), want, "{word} {language:?} laid out");
            for (s, l) in by_shape.iter().zip(&by_layout) {
                assert!(
                    (s.1 - l.1).abs() <= 1.0 && (s.2 - l.2).abs() <= 1.0,
                    "{word} {language:?}: shape {by_shape:?} against layout {by_layout:?}"
                );
            }
        }
    }

    // Before a Marathi ल, the i-matra reaches that letter's own neck.
    // HarfBuzz picks the same reach as the layout does.
    let li = shaped(&ds, "लि", Some("mr"));
    assert_eq!(names(&li)[1], "la.loclMAR", "{li:?}");
    assert_eq!(names(&li), names(&laid_out(&ds, "लि", Some("mr"))));

    #[cfg(target_os = "macos")]
    {
        let ttf = ds.with_file_name("Demo.ttf");
        ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
        assert_eq!(
            core_text(&ttf, "शाळा", None),
            ["sha", "aa_matra", "lla", "aa_matra"]
        );
        assert_eq!(
            core_text(&ttf, "शाळा", Some("mr")),
            ["sha.loclMAR", "aa_matra", "lla", "aa_matra"]
        );
        assert_eq!(
            core_text(&ttf, "ल्या", Some("mr")),
            ["la.half", "ya", "aa_matra"]
        );
    }
}
