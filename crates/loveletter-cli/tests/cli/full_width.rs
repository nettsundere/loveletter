//! CLI blackbox tests: Han text is set on the em. Every command that would
//! otherwise apply a Latin rule first asks how a glyph stands on a line. The
//! tests use a `cjk-basic` font with `latin-basic` added:
//! - `font space` keeps ideographs and the marks of Han text on the em
//!   (centred where they had fallen off it), and spaces the Latin as a Latin
//!   font would;
//! - `kern auto` leaves them out and says how many;
//! - `font review` gives them Han remarks, not Latin ones;
//! - `font build` hints them by their stems alone;
//! - `font score` names the punctuation that a fresh Han font still lacks;
//! - `font add-template latin-basic` leaves out what the font already draws,
//!   and fits the Latin into the em box.
//!
//! Ideographs stand on the em, not on the Latin lines. When they are added
//! under a longer descender, or moved with `font set-metrics --remap`, they
//! keep their drawing.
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

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Han", "--template", template], &[])
}

/// A font with Sea of Love's lines and pen, from no template: the Han em
/// box (ascender 880) over a Latin descender (-250), an ellipse pen of 60,
/// and Han as the script it is judged on (a template once said so).
fn sea_of_love_lines(dir: &Path) -> PathBuf {
    let ds = crate::fixtures::font_into(dir, &["--family", "Han", "--template", "none"], &[]);
    ok(&ds, &["font", "set-target", "--scripts", "han"]);
    ok(
        &ds,
        &[
            "font",
            "set-metrics",
            "--ascender",
            "880",
            "--descender",
            "-250",
        ],
    );
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":60,"contrast":0.1}"#,
        ],
    );
    ds
}

/// [`new_font`] with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Han", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

fn advance(font: &Path, name: &str) -> f64 {
    glyph(font, name)["advance"].as_f64().unwrap()
}

/// The ink's left and right sidebearings, as `glyph measure` reads them.
fn sides(font: &Path, name: &str) -> (f64, f64) {
    let m = ok(font, &["glyph", "measure", name]);
    (
        m["left_sidebearing"].as_f64().unwrap(),
        m["right_sidebearing"].as_f64().unwrap(),
    )
}

/// Add a full-width mark: `name` for `unicode`, drawn by `strokes`.
fn mark(font: &Path, name: &str, unicode: &str, advance: &str, strokes: &str) {
    ok(
        font,
        &[
            "glyph",
            "new",
            name,
            "--unicode",
            unicode,
            "--advance",
            advance,
        ],
    );
    ok(font, &["glyph", "set-skeleton", name, "--strokes", strokes]);
}

/// A Han font with every glyph accepted (the template brings its punctuation
/// and the ideographic space). The Latin template is then added and accepted
/// too.
fn han_with_latin(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Han", "--template", "cjk-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-template", "latin-basic"],
            &["glyph", "derive", "--all"],
        ],
    )
}

fn full_width_names(ds: &Path) -> Vec<String> {
    let list = ok(ds, &["glyph", "list"]);
    let glyphs = list["glyphs"].as_array().unwrap();
    glyphs
        .iter()
        .filter(|g| {
            g["unicodes"].as_array().unwrap().iter().any(|u| {
                let hex = u.as_str().unwrap().trim_start_matches("U+");
                let n = u32::from_str_radix(hex, 16).unwrap();
                (0x3000..=0x9FFF).contains(&n)
                    || (0xFF01..=0xFF60).contains(&n)
                    || n == 0x201C
                    || n == 0x201D
            })
        })
        .map(|g| g["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn font_space_keeps_han_on_the_em_and_spaces_latin_as_a_latin_font_would() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_with_latin(dir.path());
    // 下 knocked off the em, as a Latin spacing run left it (advance 426),
    // and a period drawn at the default width of a new glyph.
    ok(
        &ds,
        &["glyph", "set-advance", "uni4E0B", "--advance", "426"],
    );
    mark(
        &ds,
        "period.full",
        "U+FF0E",
        "500",
        r#"[{"id":"d","skeleton":"M 120 60 L 140 60"}]"#,
    );
    let ten = sides(&ds, "uni5341");
    let period = sides(&ds, "uni3002");

    let spaced = ok(&ds, &["font", "space"]);
    assert!(
        spaced["full_width"]["glyphs"].as_u64().unwrap() > 300,
        "{spaced}"
    );
    assert_eq!(spaced["full_width"]["advance"], 1000);
    // Every ideograph and mark of Han text stands on the em.
    for name in [
        "uni4E0B", "uni5341", "uni3002", "uni3001", "uniFF0C", "uni201C",
    ] {
        assert_eq!(advance(&ds, name), 1000.0, "{name}");
    }
    assert_eq!(advance(&ds, "period.full"), 1000.0);
    // 下, off the em, is centred in the em box again.
    let (left, right) = sides(&ds, "uni4E0B");
    assert!((left - right).abs() <= 1.0, "{left} {right}");
    // What already stood on the em keeps its place in the box: an
    // ideograph, and a mark in its corner.
    assert_eq!(sides(&ds, "uni5341"), ten);
    assert_eq!(sides(&ds, "uni3002"), period);
    // A new mark keeps its distance from the left edge, which is the corner
    // that it was drawn in.
    assert!(sides(&ds, "period.full").0 < 200.0);

    // The Latin is spaced as in a Latin font with the same pen. Its letters
    // stand on the baseline, and what reaches below the baseline is drawn
    // into the em box.
    let latin_dir = tempfile::tempdir().unwrap();
    let latin = latin_dir.path().join("Latin");
    loveletter()
        .args(["font", "new"])
        .arg(&latin)
        .args(["--family", "Latin"])
        .assert()
        .success();
    let latin = latin.join("Latin.designspace");
    // With the same pen: the Han font's style, whatever style the Latin
    // template seeds.
    let style = ok(&ds, &["font", "info"])["style"].clone();
    ok(
        &latin,
        &[
            "font",
            "set-style",
            "--pen",
            &style["pen"].to_string(),
            "--rules",
            &style["rules"].to_string(),
        ],
    );
    ok(&latin, &["glyph", "derive", "--all"]);
    ok(&latin, &["font", "space"]);
    for name in ["n", "o", "H", "period"] {
        assert_eq!(advance(&ds, name), advance(&latin, name), "{name}");
    }

    // From words: the Chinese list holds ideograph pairs, and none of
    // them moves a side.
    let words = ok(&ds, &["font", "space", "--from-words"]);
    let full = full_width_names(&ds);
    for moved in words["spaced"].as_array().unwrap() {
        let name = moved["glyph"].as_str().unwrap();
        assert!(!full.iter().any(|f| f == name), "{name} moved: {words}");
    }
    assert_eq!(advance(&ds, "uni4E0B"), 1000.0);
}

#[test]
fn kern_auto_leaves_han_out_says_so_and_kerns_the_latin() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_with_latin(dir.path());
    ok(&ds, &["font", "space"]);
    let kerned = ok(&ds, &["kern", "auto"]);
    let full = full_width_names(&ds);
    let left_out = &kerned["left_out"];
    assert_eq!(left_out["policy"], "ideographs", "{kerned}");
    assert!(
        left_out["glyphs"].as_u64().unwrap() as usize >= full.len() - 1,
        "{left_out}"
    );
    assert!(left_out["pairs"].as_u64().unwrap() > 100_000, "{left_out}");
    assert!(
        left_out["because"].as_str().unwrap().contains("set solid"),
        "{left_out}"
    );
    // The Latin is kerned; no pair holds an ideograph or a mark of Han text.
    assert!(kerned["pairs"].as_u64().unwrap() > 0, "{kerned}");
    let groups = ok(&ds, &["group", "list"]);
    let text = groups.to_string();
    for pair in kerned["kerned"].as_array().unwrap() {
        for side in [&pair["left"], &pair["right"]] {
            let side = side.as_str().unwrap();
            assert!(!full.iter().any(|f| f == side), "{side} kerned");
        }
    }
    for name in &full {
        assert!(!text.contains(&format!("\"{name}\"")), "{name} in a class");
    }
    // A typed pair of Han text is named with its rule, and never kerned.
    let typed = ok(&ds, &["kern", "auto", "--pairs", "下。T下"]);
    let alone = typed["left_alone"].as_array().unwrap();
    assert_eq!(alone.len(), 3, "{typed}");
    assert!(alone.iter().all(|p| p["policy"] == "ideographs"), "{typed}");
    let explained = ok(&ds, &["kern", "explain", "uni4E0B", "uni3002"]);
    assert!(explained.to_string().contains("set solid"), "{explained}");
}

#[test]
fn font_review_judges_han_as_han() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_with_latin(dir.path());
    ok(&ds, &["font", "space"]);
    ok(
        &ds,
        &["glyph", "set-advance", "uni4E0B", "--advance", "426"],
    );
    let review = ok(&ds, &["font", "review"]);
    let full = full_width_names(&ds);
    let latin_only = [
        "sidebearings_off_family",
        "mark_off_centre",
        "mark_unlike_siblings",
        "foot_unlike_siblings",
        "terminal_off_rule",
        "stem_off_pen",
        "no_drawing",
    ];
    let mut off_em = Vec::new();
    for row in review["glyphs"].as_array().unwrap() {
        let name = row["glyph"].as_str().unwrap();
        if !full.iter().any(|f| f == name) {
            continue;
        }
        for f in row["findings"].as_array().unwrap() {
            let code = f["code"].as_str().unwrap();
            assert!(!latin_only.contains(&code), "{name}: {f}");
            if code == "advance_off_em" {
                off_em.push(name.to_owned());
                assert!(f["fix"].as_str().unwrap().starts_with("font space uni4E0B"));
            }
        }
    }
    assert_eq!(off_em, ["uni4E0B"]);
    // The middle dot is shared with Latin text by its code point. The Latin
    // template draws it as its period, lifted, so it stands as the period
    // does and no review asks to put it on the em.
    let dot = review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["glyph"] == "middledot");
    if let Some(row) = dot {
        assert!(!row.to_string().contains("advance_off_em"), "{row}");
    }
    assert_eq!(advance(&ds, "middledot"), advance(&ds, "period"));
}

#[test]
fn font_build_hints_han_by_its_stems_alone() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "cjk-basic");
    let out = dir.path().join("han.ttf");
    let built = ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let hinting = &built["hinting"];
    assert_eq!(hinting["hinted"], true, "{hinting}");
    // A font of Han alone has no zones, because no line of the alphabet runs
    // through an ideograph.
    assert_eq!(hinting["zones"], Value::Array(Vec::new()), "{hinting}");
    assert!(hinting["stems_only"].as_u64().unwrap() > 300, "{hinting}");
    assert!(hinting["glyphs_hinted"].as_u64().unwrap() > 0, "{hinting}");

    // With Latin added, the Latin takes the zones and Han still does not.
    ok(&ds, &["font", "add-template", "latin-basic"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    let check = ok(&ds, &["font", "hint", "check", "--glyphs", "uni4E0B,n"]);
    let rows = check["glyphs"].as_array().unwrap();
    let row = |name: &str| rows.iter().find(|g| g["glyph"] == name).unwrap().clone();
    let han = row("uni4E0B");
    assert_eq!(han["zones"], Value::Array(Vec::new()), "{han}");
    assert!(!han["stems"].as_array().unwrap().is_empty(), "{han}");
    assert!(
        han["note"].as_str().unwrap().contains("stems alone"),
        "{han}"
    );
    let n = row("n");
    assert!(!n["zones"].as_array().unwrap().is_empty(), "{n}");
}

#[test]
fn a_fresh_han_font_comes_with_its_punctuation_and_misses_a_mark_taken_out() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cjk-basic");
    let score = ok(&ds, &["font", "score"]);
    let han = &score["coverage"][0];
    assert_eq!(han["script"], "han");
    // The marks come with the template, as placeholders like the ideographs.
    assert_eq!(han["complete"], true, "{han}");
    assert_eq!(han["placeholders"], 1893, "{han}");
    assert!(han.get("punctuation_missing").is_none(), "{han}");
    let prompt = ok(&ds, &["prompt"])["prompt"].as_str().unwrap().to_owned();
    assert!(
        prompt.contains("(1893 still the template's placeholders); punctuation 13 of 13"),
        "{prompt}"
    );
    // Every mark and the space stand on the em before anything is spaced.
    for name in [
        "uniFF0C", "uni3002", "uni201C", "uni201D", "uni300A", "uniFF08", "uni2026", "uni2014",
        "uni3000",
    ] {
        assert_eq!(advance(&ds, name), 1000.0, "{name}");
    }
    assert_eq!(glyph(&ds, "uni3000")["strokes"], serde_json::json!([]));

    // A mark that is taken out is reported missing again, and the font is not
    // done without it.
    ok(&ds, &["glyph", "delete", "uni3002"]);
    let score = ok(&ds, &["font", "score"]);
    assert_eq!(score["done"], false, "{score}");
    let han = &score["coverage"][0];
    assert_eq!(han["complete"], false, "{han}");
    assert_eq!(
        han["punctuation_missing"],
        serde_json::json!(["。"]),
        "{han}"
    );
    let prompt = ok(&ds, &["prompt"])["prompt"].as_str().unwrap().to_owned();
    assert!(prompt.contains("punctuation 12 of 13"), "{prompt}");
    assert!(!prompt.trim_end().ends_with("\nDone"), "{prompt}");
}

#[test]
fn add_template_latin_leaves_out_what_the_han_font_draws_and_fits_its_em() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cjk-basic");
    // The font's own full-width quotes, ellipsis and dash come with the
    // template, under its own names.
    let added = ok(&ds, &["font", "add-template", "latin-basic"]);
    let skipped = added["skipped"].as_array().unwrap();
    let said: Vec<(&str, &str, &str)> = skipped
        .iter()
        .map(|s| {
            (
                s["glyph"].as_str().unwrap(),
                s["unicode"].as_str().unwrap(),
                s["held_by"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("ellipsis", "U+2026", "uni2026"),
            ("emdash", "U+2014", "uni2014"),
            ("quotedblleft", "U+201C", "uni201C"),
            ("quotedblright", "U+201D", "uni201D"),
        ],
        "{added}"
    );
    assert_eq!(skipped[2]["character"], "\u{201C}");
    let names = added["added"].to_string();
    assert!(!names.contains("\"quotedblleft\""), "{names}");
    // The Latin descenders come up into the em box.
    assert_eq!(
        added["fitted_to_lines"]["descender"],
        serde_json::json!({ "template": -250.0, "font": -120.0 }),
        "{added}"
    );
    let problems = ok(&ds, &["check"])["problems"].clone();
    for p in problems.as_array().unwrap() {
        assert_ne!(p["code"], "duplicate_unicode", "{p}");
        assert_ne!(p["code"], "outline_below_descender", "{p}");
    }
    // The full-width marks are still the font's own, on the em.
    assert_eq!(advance(&ds, "uni201C"), 1000.0);
    // The count on the sheet matches: Latin has nothing left to add.
    let again = run(&ds, &["font", "add-template", "latin-basic"]).1;
    assert_eq!(again["ok"], false, "{again}");
}

fn bbox(font: &Path, name: &str) -> Vec<f64> {
    ok(font, &["glyph", "measure", name])["bbox"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

#[test]
fn ideographs_keep_their_drawing_under_a_longer_latin_descender() {
    let (cjk_dir, sea_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let cjk = new_font(cjk_dir.path(), "cjk-basic");
    // Sea of Love's lines: a Latin descender of -250 under an em that
    // still hangs from the ascender at 880.
    let sea = sea_of_love_lines(sea_dir.path());
    ok(&sea, &["font", "add-template", "cjk-basic"]);
    // 思 places the 心 that is drawn for the bottom of a character. When that
    // part was stretched with the descender, it fell below the line. The two
    // styles draw their ends differently, so the test compares the ink by its
    // middle, which a stretch below the baseline moves.
    let mid = |b: &[f64]| (b[1] + b[3]) / 2.0;
    for name in ["uni601D", "uni4E2D", "uni5FC3.bottom"] {
        let (want, got) = (bbox(&cjk, name), bbox(&sea, name));
        assert!(
            (mid(&want) - mid(&got)).abs() < 2.0,
            "{name}: {got:?} drawn as {want:?}"
        );
    }
    let problems = ok(&sea, &["check"])["problems"].clone();
    assert!(
        !problems
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["code"] == "outline_below_descender"),
        "{problems}"
    );
    // A character composed there stands on the same em. 明, laid out under
    // the longer descender, sits where cjk-basic's own lines put it.
    ok(&sea, &["font", "compose", "--han", "明"]);
    ok(&cjk, &["font", "compose", "--han", "明"]);
    let (a, b) = (bbox(&cjk, "uni660E"), bbox(&sea, "uni660E"));
    assert!((mid(&a) - mid(&b)).abs() < 10.0, "{b:?} composed as {a:?}");
    let before = bbox(&cjk, "uni601D");
    ok(
        &cjk,
        &["font", "set-metrics", "--descender", "-250", "--remap"],
    );
    let after = bbox(&cjk, "uni601D");
    for (b, a) in before.iter().zip(&after) {
        assert!((b - a).abs() < 1.0, "remapped {before:?} to {after:?}");
    }
}

#[test]
fn a_han_set_added_after_latin_is_covered_whole() {
    let dir = tempfile::tempdir().unwrap();
    // This is how Sea of Love was made: a Han face, with Latin added before
    // the Han set.
    let ds = sea_of_love_lines(dir.path());
    ok(&ds, &["font", "add-template", "latin-basic"]);
    ok(&ds, &["font", "add-template", "cjk-basic"]);
    // Two named glyphs at once, as one change. The ideographic space is
    // accepted, though it draws nothing.
    ok(&ds, &["glyph", "derive", "uni4E00", "uni3000"]);
    assert_eq!(glyph(&ds, "uni4E00")["status"], "derived");
    assert_eq!(glyph(&ds, "uni3000")["status"], "derived");
    ok(&ds, &["glyph", "derive", "--all"]);
    // The Latin “ ” … — stand in for cjk-basic's, so the characters are there.
    let coverage = ok(&ds, &["font", "coverage"]);
    let han = coverage["scripts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["script"] == "han")
        .unwrap()
        .clone();
    assert_eq!(han["complete"], true, "{han}");
    assert_eq!(han["missing"], serde_json::json!([]), "{han}");
}

#[test]
fn font_space_stands_parts_and_their_characters_on_the_em_in_one_run() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "cjk-basic");
    // 佐 is composed from 亻 and 左. 他 is drawn by hand on 亻.
    ok(&ds, &["font", "compose", "--han", "佐"]);
    let names = ["uni4EBB", "uni5DE6", "uni4F50", "uni4ED6"];
    let ta = sides(&ds, "uni4ED6");
    // A heavier style once left all of them off the em.
    for name in names {
        ok(&ds, &["glyph", "set-advance", name, "--advance", "946"]);
    }
    let mut args = vec!["font", "space"];
    args.extend(names);
    ok(&ds, &args);
    // One run puts each back, though the parts move inside it.
    for name in names {
        assert_eq!(advance(&ds, name), 1000.0, "{name}");
    }
    // 他 keeps its drawing: its 亻 slid within its own em box, and 他 took
    // the slide back, so the ink is as wide as before.
    let after = sides(&ds, "uni4ED6");
    assert!(
        ((1000.0 - after.0 - after.1) - (1000.0 - ta.0 - ta.1)).abs() <= 1.0,
        "{ta:?} {after:?}"
    );
    // One undo puts the run back.
    let history = ok(&ds, &["history", "--limit", "1"]);
    let id = history["entries"][0]["id"].as_u64().unwrap().to_string();
    ok(&ds, &["undo", "--id", &id]);
    for name in names {
        assert_eq!(advance(&ds, name), 946.0, "{name}");
    }
}

/// A font that sets Latin and Han keeps its quotes narrow for the Latin and
/// full width for the Chinese: its target names Latin first, so the shared
/// marks follow the Latin, and a locale form for Chinese is full width
/// whatever the font's script. `font space` keeps both where they belong,
/// and a text engine picks the form by the text's language.
#[test]
fn a_latin_first_font_keeps_narrow_quotes_and_full_width_chinese_ones() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_with_latin(dir.path());
    ok(&ds, &["font", "set-target", "--scripts", "latin,han"]);
    // The full-width quote, kept for Chinese as a locale form of the narrow one.
    let full = ok(&ds, &["glyph", "show", "quoteright"])["glyph"].clone();
    ok(
        &ds,
        &["glyph", "new", "quoteright.loclZHS", "--advance", "1000"],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "quoteright.loclZHS",
            "--strokes",
            &full["strokes"].to_string(),
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-locale-form",
            "quoteright.loclZHS",
            "--of",
            "quoteright",
            "--locale",
            "zh-Hans",
        ],
    );
    ok(&ds, &["font", "space"]);
    assert!(
        advance(&ds, "quoteright") < 500.0,
        "{}",
        advance(&ds, "quoteright")
    );
    assert_eq!(advance(&ds, "quoteright.loclZHS"), 1000.0);
    // The engine sets the narrow one by default and the full one for Chinese.
    let plain = ok(&ds, &["shape", "a’"]);
    assert_eq!(plain["glyphs"][1]["glyph"], "quoteright", "{plain}");
    // In a Chinese run: the quote takes the script of the text around it.
    let chinese = ok(&ds, &["shape", "中’", "--language", "ZHS"]);
    assert_eq!(
        chinese["glyphs"][1]["glyph"], "quoteright.loclZHS",
        "{chinese}"
    );
    assert_eq!(chinese["glyphs"][1]["x_advance"], 1000, "{chinese}");
}
