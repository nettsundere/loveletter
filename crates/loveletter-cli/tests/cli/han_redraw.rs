//! CLI blackbox tests: the rough and guessed Han parts, redrawn against a
//! system reference. On a fresh cjk-basic font, the review finds nothing
//! high or medium in each redrawn glyph. The characters that the IDS
//! structures build on those parts still compose. The counts from
//! `font review` on the fresh font do not rise past the baseline recorded
//! before the redraw.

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

/// A fresh cjk-basic font with every glyph accepted and drawn.
fn han_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The glyphs that this change redrew: the rough full characters (鬱 禽 敻
/// 龜 舜 衞 𠩵) and the parts that were guessed (𠙹 𡨥 𤎭 𠁁 𩰬 𢿐 𭑈 𡕢 𠃉
/// 𡗜), each beside the character that it carries.
const REDRAWN: &[(&str, &str)] = &[
    ("uni9B31", "鬱"),
    ("uni79BD", "禽"),
    ("uni657B", "敻"),
    ("uni9F9C", "龜"),
    ("uni821C", "舜"),
    ("uni885E", "衞"),
    ("uni20A75", "𠩵"),
    ("uni20679", "𠙹"),
    ("uni21A25", "𡨥"),
    ("uni243AD", "𤎭"),
    ("uni20041", "𠁁"),
    ("uni29C2C", "𩰬"),
    ("uni22FD0", "𢿐"),
    ("uni2D448", "𭑈"),
    ("uni21562", "𡕢"),
    ("uni200C9", "𠃉"),
    ("uni215DC", "𡗜"),
];

/// The characters that the shipped structures build on those parts (the IDS
/// of each names a redrawn glyph as a part).
const BUILT_ON: &str = "灪爩噙擒檎蠄瓊矎藑觼讂櫷龞僢橓瞬蕣讏躛暦歴甹畚蔲顲斲竵盭蝅錽鳦昚眘";

/// The counts from `font review` on a fresh cjk-basic font, as last
/// recorded. They are a ceiling that the counts must not rise past. A
/// drawing pass may lower the counts without changing this ceiling. The
/// medium count rose from 64 to 71 because of the narrow position forms
/// (犭 礻 艹 and similar). Inside a character, they are drawn with the host's
/// pen, so their strokes stand close together, and the review reports them
/// as crowded. The cause is the pen fraction per part; the count records
/// it rather than hiding it. It fell to 69 when 艹 was drawn as Sea of Love
/// draws it, which cleared 满 and 落. It rose to 123 when the review began
/// to report a part that stands squeezed on the left for want of a left
/// form (彳 in 得 at 0.3 × 1, and 56 more). It fell to 87 when the template
/// drew left forms for 18 of those parts. The low count rose from 145 to 150
/// with them: a narrow left form moves the ink of 徐, 族 and 須 off the
/// centre a little. The other 16 parts keep no left form in the template,
/// because their narrow forms crowd at the template's pen. It rose to 91
/// when the template took Sea of Love's redrawn characters (飞 数 修 整, 娄's
/// left form and 鬯). They were drawn for Sea of Love's lighter pen, and at
/// the template's pen some of their strokes stand close or poke through.
/// They are owed a drawing for this pen. It fell to 72 when the template
/// took 208 of Sea of Love's position forms. Eight of its characters took
/// them in place of a squeezed part (列 删 刻 站 睛 睡 睁 峥). The review no
/// longer names five more (将 影 煴 幽 嗣): their parts have a form now, but
/// the characters still squeeze the whole part. The medium count rose to 98
/// when the review began to draw each part as its users with the lightest
/// and the heaviest pen draw it. That adds 26 findings on parts
/// (`_where_used`), such as 气 poking through where 汽 draws it. The
/// drawing did not change; the review now sees where the parts are used.
/// It rose to 142 when the review began to name a whole part squeezed on
/// the left of a character although the font draws the part's left form:
/// four of the five above (幽 is not named, because its 幺 stand inside 山)
/// and 40 more of the template's characters placed by hand (的 with the
/// whole 白, 提 with the whole 扌). 38 of the 44 carry the command that
/// composes them with the form; six place it by hand. The drawing did not
/// change; the review now names what it left out.
const BASELINE: (u64, u64, u64) = (0, 142, 150);

fn review(font: &Path) -> Value {
    ok(font, &["font", "review"])
}

#[test]
fn redrawn_parts_review_clean() {
    let (_dir, ds) = han_font();
    let review = review(&ds);
    for (name, ch) in REDRAWN {
        let findings = review["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|g| g["glyph"].as_str() == Some(*name))
            .flat_map(|g| g["findings"].as_array().unwrap().clone());
        for f in findings {
            assert!(
                matches!(f["severity"].as_str(), Some("low") | None),
                "`{ch}` ({name}) has a {} finding: {f}",
                f["severity"].as_str().unwrap_or("none")
            );
        }
    }
}

#[test]
fn redrawn_parts_still_compose() {
    let (_dir, ds) = han_font();
    let result = ok(&ds, &["font", "compose", "--han", BUILT_ON]);
    let rows = result["characters"]
        .as_array()
        .expect("compose lists its characters");
    // The list also holds parts that the structures compose in turn (龞
    // brings 敝). What matters is that nothing built from the parts is left
    // missing or atomic.
    assert!(rows.len() >= BUILT_ON.chars().count(), "{result}");
    for row in rows {
        let status = row["status"].as_str().unwrap();
        assert!(
            matches!(status, "composed" | "unchanged"),
            "`{}` did not compose: {row}",
            row["char"]
        );
    }
}

#[test]
fn review_counts_do_not_rise() {
    let (_dir, ds) = han_font();
    let counts = review(&ds)["counts"].clone();
    let (high, medium, low) = (
        counts["high"].as_u64().unwrap(),
        counts["medium"].as_u64().unwrap(),
        counts["low"].as_u64().unwrap(),
    );
    let (most_high, most_medium, most_low) = BASELINE;
    assert!(
        high <= most_high && medium <= most_medium && low <= most_low,
        "font review counts ({high}, {medium}, {low}) rose past the ceiling ({most_high}, {most_medium}, {most_low})"
    );
}

/// A glyph without a structure places a part by a transform that was worked
/// out from the part's drawing at the time (a template's composition, or
/// `glyph set-components`). When the part is drawn wider, the transform
/// follows, so that the part keeps the box that it filled: the glyph that
/// places it stays where it was, in every style of the family, and undo
/// puts both back. A part placed whole follows the drawing as it is.
#[test]
fn a_part_drawn_wider_keeps_its_box_in_the_glyphs_that_place_it() {
    let (_dir, ds) = crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[],
    );
    let narrow = r#"[{"id":"a","role":"stem","skeleton":"M 400 800 L 400 0"},{"id":"b","role":"stem","skeleton":"M 400 400 L 600 400"}]"#;
    let wide = r#"[{"id":"a","role":"stem","skeleton":"M 200 800 L 200 0"},{"id":"b","role":"stem","skeleton":"M 200 400 L 800 400"}]"#;
    ok(&ds, &["glyph", "new", "part", "--advance", "1000"]);
    ok(&ds, &["glyph", "set-skeleton", "part", "--strokes", narrow]);
    ok(&ds, &["glyph", "new", "user", "--advance", "1000"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "user",
            "--components",
            r#"[{"base":"part","transform":[0.5,0,0,0.5,500,100]}]"#,
        ],
    );
    ok(&ds, &["glyph", "new", "whole", "--advance", "1000"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "whole",
            "--components",
            r#"[{"base":"part","transform":[1,0,0,1,0,0]}]"#,
        ],
    );
    ok(&ds, &["font", "add-style", "Bold"]);
    let bbox = |style: &str, name: &str| -> Vec<f64> {
        ok(&ds, &["--in-style", style, "glyph", "measure", name])["bbox"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    // Each style's own box: the Bold pen draws the same skeleton wider.
    let user_before: Vec<Vec<f64>> = ["Regular", "Bold"]
        .iter()
        .map(|style| bbox(style, "user"))
        .collect();
    let whole_before = bbox("Regular", "whole");

    // The part grows three times as wide.
    ok(&ds, &["glyph", "set-skeleton", "part", "--strokes", wide]);
    for (style, user_before) in ["Regular", "Bold"].iter().zip(&user_before) {
        let user = ok(&ds, &["--in-style", style, "glyph", "show", "user"])["glyph"].clone();
        let t = &user["components"][0]["transform"];
        assert!(
            (t[0].as_f64().unwrap() - 0.5 * 200.0 / 600.0).abs() < 1e-3,
            "{style}: {t}"
        );
        assert!((t[3].as_f64().unwrap() - 0.5).abs() < 1e-3, "{style}: {t}");
        let after = bbox(style, "user");
        for (a, b) in after.iter().zip(user_before) {
            assert!(
                (a - b).abs() < 2.0,
                "{style}: the part keeps its box: {after:?} vs {user_before:?}"
            );
        }
    }
    let whole_after = bbox("Regular", "whole");
    assert!(
        whole_after[0] < whole_before[0] - 100.0 && whole_after[2] > whole_before[2] + 100.0,
        "a part placed whole follows the drawing: {whole_after:?} vs {whole_before:?}"
    );

    // Undo takes the part and the glyph that places it back together.
    let top = ok(&ds, &["history"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &top]);
    assert_eq!(bbox("Regular", "user"), user_before[0]);
    let t = &ok(&ds, &["glyph", "show", "user"])["glyph"]["components"][0]["transform"];
    assert!((t[0].as_f64().unwrap() - 0.5).abs() < 1e-6, "{t}");
}

/// `glyph compose` leaves a character drawn by hand alone, and says so as a
/// refusal that names the way round, not as a reply that reads like a
/// success. A template's own drawing counts as drawn by hand.
#[test]
fn compose_refuses_a_character_drawn_by_hand_and_names_redraw() {
    let (_dir, ds) = crate::fixtures::font(
        &[
            "--family",
            "Han",
            "--style",
            "Regular",
            "--template",
            "cjk-basic",
        ],
        &[],
    );
    // The template's 海 accepted as drawn: a drawing of the person's own.
    ok(&ds, &["glyph", "derive", "uni6D77"]);
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["glyph", "compose", "uni6D77", "--ids", "⿰氵每"])
        .assert()
        .code(3);
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("drawn by hand and was left alone"),
        "{v}"
    );
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("--redraw"),
        "{v}"
    );
    assert_eq!(v["error"]["details"]["glyph"], "uni6D77", "{v}");
    let v = ok(
        &ds,
        &["glyph", "compose", "uni6D77", "--ids", "⿰氵每", "--redraw"],
    );
    assert_eq!(v["status"], "composed", "{v}");
    assert_eq!(v["structure"], "⿰氵每", "{v}");
}
