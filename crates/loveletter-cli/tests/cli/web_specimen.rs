//! CLI blackbox test for the web specimen.
//!
//! - `font specimen --web` writes a folder that a browser opens to show the
//!   font as readers see it. The folder holds the WOFF and TrueType files, a
//!   stylesheet with the features that the font uses (and, for joined
//!   letters, the CSS that keeps them unspaced), and a page that checks
//!   itself.
//! - `font specimen --check` reads the stylesheet of a site for anything that
//!   would space joined letters apart.
//! - `check` names what in the font itself would space them apart.
//!
//! This test sits below the UI layer because the contents of the files and
//! the tables of the built font are not visible through the accessibility
//! tree.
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

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_joined_fonts_specimen_holds_the_font_its_features_and_unspaced_joined_samples() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-cursive");
    let web = dir.path().join("web");
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );

    // The folder holds the page, the stylesheet, the WOFF2, the WOFF and their
    // TrueType.
    for file in [
        "index.html",
        "specimen.css",
        "Demo-Regular.woff2",
        "Demo-Regular.woff",
        "Demo-Regular.ttf",
    ] {
        assert!(web.join(file).is_file(), "{file} written: {reply}");
    }
    assert_eq!(reply["fonts"][0]["format"], "woff2");
    assert_eq!(reply["fonts"][1]["format"], "woff");
    assert_eq!(reply["fonts"][2]["format"], "truetype");
    let woff2 = std::fs::read(web.join("Demo-Regular.woff2")).unwrap();
    assert_eq!(&woff2[..4], b"wOF2");

    // The WOFF holds the tables of the TrueType, compressed: the same flavour,
    // the same number of tables, and the size that the font unpacks to is the
    // size of the TrueType.
    let ttf = std::fs::read(web.join("Demo-Regular.ttf")).unwrap();
    let woff = std::fs::read(web.join("Demo-Regular.woff")).unwrap();
    assert_eq!(&woff[..4], b"wOFF");
    assert_eq!(&woff[4..8], &ttf[..4]);
    assert_eq!(&woff[12..14], &ttf[4..6], "same number of tables");
    let total = u32::from_be_bytes(woff[16..20].try_into().unwrap()) as usize;
    assert_eq!(total, ttf.len(), "the WOFF unpacks to the TrueType's size");
    let length = u32::from_be_bytes(woff[8..12].try_into().unwrap()) as usize;
    assert_eq!(length, woff.len());
    assert!(woff.len() < ttf.len(), "compressed");

    // The built font has these features, and the CSS includes them.
    let features: Vec<&str> = reply["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    for tag in ["calt", "curs"] {
        assert!(features.contains(&tag), "{tag} in {features:?}");
    }
    let css = read(&web.join("specimen.css"));
    assert!(css.contains("@font-face"), "{css}");
    // The browser takes the first source that it can read: WOFF2, then WOFF,
    // then the TrueType.
    assert!(
        css.contains(
            "src: url(\"Demo-Regular.woff2\") format(\"woff2\"),\n       url(\"Demo-Regular.woff\") format(\"woff\"),"
        ),
        "{css}"
    );
    for tag in &features {
        if ["liga", "calt", "curs", "kern"].contains(tag) {
            assert!(css.contains(&format!("\"{tag}\" 1")), "{tag} set in {css}");
        }
    }
    // The font is joined, so the samples are kept unspaced.
    assert_eq!(reply["joined"], true);
    let joined_rule = css
        .split(".joined {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .unwrap_or_else(|| panic!("a .joined rule in {css}"));
    assert!(
        joined_rule.contains("letter-spacing: normal"),
        "{joined_rule}"
    );
    assert!(
        joined_rule.contains("font-variant-ligatures: normal"),
        "{joined_rule}"
    );

    // The page holds the joined samples in the font's own test words, its
    // characters, the stylesheet, and the self-check.
    let html = read(&web.join("index.html"));
    assert!(html.contains("<link rel=\"stylesheet\" href=\"specimen.css\">"));
    assert!(
        html.contains("<p class=\"specimen words joined\" lang=\"en-US\">minimum illumination"),
        "{html}"
    );
    assert!(html.contains("id=\"self-check\""));
    assert!(html.contains("getComputedStyle"));
    assert!(html.contains("style.letterSpacing"));
    let latin = reply["samples"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["script"] == "latin")
        .unwrap();
    assert_eq!(latin["joined"], true);
    assert!(latin["characters"].as_str().unwrap().contains("abc"));

    // HarfBuzz shapes the joined samples from the built file, and they join:
    // every exit meets the next entry.
    assert_eq!(reply["joins"]["engine"], "HarfBuzz");
    assert!(reply["joins"]["pairs"].as_u64().unwrap() > 20, "{reply}");
    assert_eq!(reply["joins"]["open"], serde_json::json!([]), "{reply}");
    // Nothing in the font itself spaces its joins.
    assert_eq!(reply["letter_spacing"], serde_json::json!([]));
    assert!(reply["next"].as_str().unwrap().contains("index.html"));
}

#[test]
fn a_font_that_does_not_join_gets_no_joined_rule() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-basic");
    ok(Some(&font), &["glyph", "derive", "--all"]);
    let web = dir.path().join("web");
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );
    assert_eq!(reply["joined"], false);
    assert!(reply.get("joins").is_none(), "{reply}");
    let css = read(&web.join("specimen.css"));
    assert!(!css.contains(".joined"), "{css}");
    let html = read(&web.join("index.html"));
    assert!(
        html.contains("<p class=\"specimen words\" lang=\"en-US\">minimum illumination"),
        "{html}"
    );
}

#[test]
fn the_check_finds_a_forced_letter_spacing_in_a_sites_css() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-cursive");
    let site = dir.path().join("site.css");
    std::fs::write(
        &site,
        "/* letter-spacing: 1em in a comment is not a rule */\nbody {\n  font-family: \"Demo\";\n  letter-spacing: 0.1em;\n}\n.calm { letter-spacing: normal; }\n.zero { letter-spacing: 0; }\n@media (min-width: 40em) {\n  h1 { font-variant-ligatures: none; }\n}\n.joined { font-feature-settings: \"calt\" 0, \"ss01\" 1; }\n",
    )
    .unwrap();
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--check", site.to_str().unwrap()],
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["joined"], true);
    let findings = reply["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3, "{reply}");
    assert_eq!(findings[0]["line"], 4);
    assert_eq!(findings[0]["selector"], "body");
    assert_eq!(findings[0]["property"], "letter-spacing");
    assert_eq!(findings[0]["value"], "0.1em");
    assert!(findings[0]["why"].as_str().unwrap().contains("join"));
    assert!(
        findings[0]["fix"]
            .as_str()
            .unwrap()
            .contains("letter-spacing: normal")
    );
    assert_eq!(findings[1]["selector"], "h1");
    assert_eq!(findings[1]["property"], "font-variant-ligatures");
    assert_eq!(findings[2]["property"], "font-feature-settings");

    // A page: the check reads its style blocks and style attributes, not its scripts.
    let page = dir.path().join("page.html");
    std::fs::write(
        &page,
        "<html><head><style>p { letter-spacing: normal }</style>\n<script>el.style = \"letter-spacing: 3px\";</script></head>\n<body><p style=\"letter-spacing: 2px\">minimum</p></body></html>\n",
    )
    .unwrap();
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--check", page.to_str().unwrap()],
    );
    let findings = reply["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{reply}");
    assert_eq!(findings[0]["selector"], "style");
    assert_eq!(findings[0]["value"], "2px");
    assert_eq!(findings[0]["line"], 3);

    // The specimen's own stylesheet passes its own check.
    let web = dir.path().join("web");
    ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );
    for file in ["specimen.css", "index.html"] {
        let reply = ok(
            Some(&font),
            &[
                "font",
                "specimen",
                "--check",
                web.join(file).to_str().unwrap(),
            ],
        );
        assert_eq!(reply["ok"], true, "{file}: {reply}");
    }
}

#[test]
fn check_names_a_kern_on_a_joined_pair_and_a_spacing_axis() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-cursive");
    let codes = |font: &Path| -> Vec<Value> {
        ok(Some(font), &["check"])["problems"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["code"].as_str().unwrap().starts_with("join_"))
            .cloned()
            .collect()
    };
    assert_eq!(codes(&font), Vec::<Value>::new());
    // Kerning by the measure leaves joins alone: a letter that exits high is
    // kerned only against forms that `calt` never puts after it.
    ok(Some(&font), &["kern", "auto"]);
    assert_eq!(codes(&font), Vec::<Value>::new());

    // `m` and `i` are drawn to join, so a kern between them opens the join.
    ok(Some(&font), &["kern", "set", "m", "i", "40"]);
    let found = codes(&font);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "join_kerned");
    assert_eq!(found[0]["glyph"], "m");
    assert_eq!(found[0]["fix"], "kern delete m i");
    assert!(
        found[0]["message"]
            .as_str()
            .unwrap()
            .contains("opens a gap")
    );
    // The specimen reply also reports this, and its next step is the fix.
    // HarfBuzz, which sets `minimum` from the built file, opens the join by
    // the kern.
    let web = dir.path().join("web");
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );
    assert_eq!(reply["letter_spacing"][0]["code"], "join_kerned");
    assert!(reply["next"].as_str().unwrap().contains("kern delete m i"));
    let open = &reply["joins"]["open"][0];
    assert_eq!(
        (&open["left"], &open["right"]),
        (&"m".into(), &"i".into()),
        "{reply}"
    );
    assert_eq!(open["gap"], 40.0);
    ok(Some(&font), &["kern", "delete", "m", "i"]);
    assert_eq!(codes(&font), Vec::<Value>::new());

    ok(
        Some(&font),
        &[
            "font",
            "set-axes",
            "--axes",
            r#"[{"name":"Spacing","tag":"SPAC","minimum":0,"default":0,"maximum":100}]"#,
        ],
    );
    let found = codes(&font);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "join_spacing_axis");
}

fn fails(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(!out.status.success() && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The specimen of a family holds every style:
///
/// - one `@font-face` per style, with the weight and style read off its name
///   (Bold 700, Italic italic, Bold Italic both), and Mono under a CSS
///   family of its own;
/// - a page per style;
/// - `index.html`, which sets the styles together, with a self-check over
///   every style.
///
/// `--style` (or `--in-style`) writes one style as before.
#[test]
fn a_familys_specimen_holds_every_style_and_a_page_that_sets_them_together() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-basic");
    ok(Some(&font), &["glyph", "derive", "--all"]);
    for style in ["Bold", "Italic", "Bold Italic"] {
        ok(Some(&font), &["font", "add-style", style]);
    }
    ok(
        Some(&font),
        &["font", "add-style", "Mono", "--location", "Monospace=1"],
    );
    let web = dir.path().join("web");
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );

    // Every style, as CSS picks it.
    let faces: Vec<(String, String, u64, bool)> = reply["styles"]
        .as_array()
        .unwrap_or_else(|| panic!("styles in {reply}"))
        .iter()
        .map(|s| {
            (
                s["style"].as_str().unwrap().to_owned(),
                s["family"].as_str().unwrap().to_owned(),
                s["weight"].as_u64().unwrap(),
                s["italic"].as_bool().unwrap(),
            )
        })
        .collect();
    let face = |style: &str, family: &str, weight: u64, italic: bool| {
        (style.to_owned(), family.to_owned(), weight, italic)
    };
    assert_eq!(
        faces,
        [
            face("Regular", "Demo", 400, false),
            face("Bold", "Demo", 700, false),
            face("Italic", "Demo", 400, true),
            face("Bold Italic", "Demo", 700, true),
            face("Mono", "Demo Mono", 400, false),
        ]
    );
    assert_eq!(reply["family"], "Demo");
    assert!(reply["page"].as_str().unwrap().ends_with("index.html"));
    assert!(
        reply["next"].as_str().unwrap().contains("5 styles"),
        "{reply}"
    );

    // The folder holds the fonts and page of each style, the page of the
    // family, and one stylesheet.
    let mut expected = vec!["index.html".to_owned(), "specimen.css".to_owned()];
    for stem in [
        "Demo-Regular",
        "Demo-Bold",
        "Demo-Italic",
        "Demo-BoldItalic",
        "Demo-Mono",
    ] {
        for ext in ["html", "ttf", "woff2", "woff"] {
            expected.push(format!("{stem}.{ext}"));
        }
    }
    expected.sort();
    assert_eq!(files(&web), expected);
    assert_eq!(
        reply["styles"][1]["page"].as_str().unwrap(),
        web.join("Demo-Bold.html").to_str().unwrap()
    );

    // One @font-face per style, each with its own weight and style.
    let css = read(&web.join("specimen.css"));
    assert_eq!(css.matches("@font-face {").count(), 5, "{css}");
    for (stem, family, weight, style) in [
        ("Demo-Regular", "Demo", 400, "normal"),
        ("Demo-Bold", "Demo", 700, "normal"),
        ("Demo-Italic", "Demo", 400, "italic"),
        ("Demo-BoldItalic", "Demo", 700, "italic"),
        ("Demo-Mono", "Demo Mono", 400, "normal"),
    ] {
        let rule = format!(
            "@font-face {{\n  font-family: \"{family}\";\n  src: url(\"{stem}.woff2\") format(\"woff2\"),\n       url(\"{stem}.woff\") format(\"woff\"),\n       url(\"{stem}.ttf\") format(\"truetype\");\n  font-weight: {weight};\n  font-style: {style};\n"
        );
        assert!(css.contains(&rule), "{rule} in {css}");
    }
    assert!(
        css.contains(".style-mono {\n  font-family: \"Demo Mono\";"),
        "{css}"
    );

    // The family together: a row per style that links its page and shows the
    // words in that style, and a paragraph where <b> and <i> pick the faces.
    let index = read(&web.join("index.html"));
    for (page, class) in [
        ("Demo-Regular.html", "style-regular"),
        ("Demo-Bold.html", "style-bold"),
        ("Demo-Italic.html", "style-italic"),
        ("Demo-BoldItalic.html", "style-bold-italic"),
        ("Demo-Mono.html", "style-mono"),
    ] {
        assert!(index.contains(&format!("href=\"{page}\"")), "{page}");
        assert!(
            index.contains(&format!(
                "<p class=\"specimen words {class}\" lang=\"en-US\">minimum"
            )),
            "{class} in {index}"
        );
    }
    assert!(index.contains("<b>") && index.contains("<i>"), "{index}");
    assert!(index.contains("<b><i>"), "{index}");
    // The self-check covers every style: each face by family, weight and style.
    assert!(index.contains("data-faces=\""), "{index}");
    for name in ["Regular", "Bold", "Italic", "Bold Italic", "Mono"] {
        assert!(
            index.contains(&format!("&quot;name&quot;:&quot;{name}&quot;")),
            "{name} in the self-check"
        );
    }
    assert!(index.contains("document.fonts.load"), "{index}");
    // The page of a style: its samples in its own face, and the link back.
    let bold = read(&web.join("Demo-Bold.html"));
    assert!(
        bold.contains("<p class=\"specimen words style-bold\" lang=\"en-US\">minimum"),
        "{bold}"
    );
    assert!(bold.contains("<a href=\"index.html\">"), "{bold}");
    // The own pages of the family pass the joins check.
    for file in ["specimen.css", "index.html", "Demo-Bold.html"] {
        let check = ok(
            Some(&font),
            &[
                "font",
                "specimen",
                "--check",
                web.join(file).to_str().unwrap(),
            ],
        );
        assert_eq!(check["ok"], true, "{file}: {check}");
    }

    // One style alone, by --style (in any case) or --in-style: the folder looks
    // like the folder of a single font.
    let one = dir.path().join("one");
    let reply = ok(
        Some(&font),
        &[
            "font",
            "specimen",
            "--web",
            one.to_str().unwrap(),
            "--style",
            "bold italic",
        ],
    );
    assert!(reply.get("styles").is_none(), "{reply}");
    assert_eq!(
        (&reply["style"], &reply["weight"], &reply["italic"]),
        (&"Bold Italic".into(), &700.into(), &true.into()),
        "{reply}"
    );
    assert_eq!(
        files(&one),
        [
            "Demo-BoldItalic.ttf",
            "Demo-BoldItalic.woff",
            "Demo-BoldItalic.woff2",
            "index.html",
            "specimen.css"
        ]
    );
    let css = read(&one.join("specimen.css"));
    assert_eq!(css.matches("@font-face {").count(), 1, "{css}");
    assert!(!css.contains(".style-"), "{css}");
    let in_style = dir.path().join("in-style");
    let mut cmd = loveletter();
    let out = cmd
        .arg("--font")
        .arg(&font)
        .args(["--in-style", "Mono", "font", "specimen", "--web"])
        .arg(&in_style)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["result"]["style"], "Mono", "{v}");
    assert_eq!(v["result"]["family"], "Demo Mono", "{v}");

    // A style that the family does not have is refused, and the reply names the ones it has.
    let refused = fails(
        Some(&font),
        &[
            "font",
            "specimen",
            "--web",
            dir.path().join("no").to_str().unwrap(),
            "--style",
            "Heavy",
        ],
    );
    let said = format!("{} {}", refused["message"], refused["hint"]);
    assert!(said.contains("Heavy") && said.contains("Bold"), "{refused}");
    assert!(!dir.path().join("no").exists());
}

/// A mark in the row of characters of the specimen has no letter to sit on. It
/// stands in room of its own (a no-break space on either side, and the font
/// draws no dotted circle), instead of piling onto the character before it.
#[test]
fn a_mark_in_the_row_of_characters_stands_on_a_carrier() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "thai-basic");
    let web = dir.path().join("web");
    ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );
    let html = read(&web.join("index.html"));
    assert!(html.contains("\u{A0}\u{0E34}\u{A0}"), "{html}");
    assert!(!html.contains("\u{25CC}"), "{html}");
}

#[test]
fn a_vertical_fonts_specimen_sets_a_column_and_an_upright_font_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "kana-basic");
    ok(Some(&font), &["font", "vertical", "on"]);
    let web = dir.path().join("web");
    let reply = ok(
        Some(&font),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );
    let column = reply["vertical"]
        .as_str()
        .unwrap_or_else(|| panic!("a vertical sample: {reply}"));
    assert!(!column.trim().is_empty(), "{reply}");
    let page = read(&web.join("index.html"));
    assert!(page.contains("<h2>Vertical</h2>"), "{page}");
    assert!(page.contains(column), "the column is on the page: {page}");
    let css = read(&web.join("specimen.css"));
    assert!(css.contains("writing-mode: vertical-rl"), "{css}");

    let upright = tempfile::tempdir().unwrap();
    let plain = new_font(upright.path(), "kana-basic");
    let web = upright.path().join("web");
    let reply = ok(
        Some(&plain),
        &["font", "specimen", "--web", web.to_str().unwrap()],
    );
    assert!(reply["vertical"].is_null(), "{reply}");
    let page = read(&web.join("index.html"));
    assert!(!page.contains("<h2>Vertical</h2>"), "{page}");
}
