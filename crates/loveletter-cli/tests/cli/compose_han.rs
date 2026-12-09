//! CLI blackbox tests: Han characters composed from their structure.
//! - `glyph compose <name> --ids <sequence>` lays out the parts of an
//!   ideographic description sequence for the glyph's pen and em. It places
//!   them as live parts drawn with that pen.
//! - The glyph remembers its structure and updates with every change to a
//!   part.
//! - A slot takes the font's position form of the part where the font has
//!   one. Otherwise it squeezes the base, and the reply says so.
//! - `font compose --ids-file` composes a set from a file that the person
//!   provides (the tool ships none), as one undo step, and is idempotent.
//!
//! The CLI is its own public surface for agents. So every command has its
//! happy path here, its refusals with a next step, and an undo round trip.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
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

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

/// The pen that the characters are drawn with: round, 80 wide. So every
/// stem in a composed character measures the pen width, however much the
/// part is squeezed.
const PEN: f64 = 80.0;

/// A Han font from the template, drawn with a round pen.
fn han_font() -> (tempfile::TempDir, PathBuf) {
    let pen = json!({ "shape": "round", "width": PEN, "contrast": 0.0 }).to_string();
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["font", "set-style", "--pen", &pen]],
    )
}

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

fn applied_changes(font: &Path) -> usize {
    ok(font, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["applied"] == true)
        .count()
}

/// Undo the latest change, named by its id from `history`.
fn undo_latest(font: &Path) -> Value {
    let history = ok(font, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(font, &["undo", "--id", &id])
}

/// Every stroke of a glyph's skeleton moved down by `dy`.
fn strokes_moved(font: &Path, name: &str, dy: f64) -> String {
    let mut strokes = glyph(font, name)["strokes"].clone();
    for s in strokes.as_array_mut().unwrap() {
        let path = s["skeleton"].as_str().unwrap();
        let mut out = Vec::new();
        let mut y_next = false;
        for (i, tok) in path.split_whitespace().enumerate() {
            let _ = i;
            if tok.chars().all(|c| c.is_ascii_alphabetic()) {
                out.push(tok.to_owned());
                y_next = false;
                continue;
            }
            if y_next {
                let y: f64 = tok.parse().unwrap();
                out.push(format!("{}", y + dy));
            } else {
                out.push(tok.to_owned());
            }
            y_next = !y_next;
        }
        s["skeleton"] = Value::String(out.join(" "));
    }
    strokes.to_string()
}

const FIVE: [(&str, &str, usize); 5] = [
    ("uni6D77", "⿰氵每", 2),
    ("uni660E", "⿰日月", 2),
    ("uni56FD", "⿴囗玉", 2),
    ("uni54C1", "⿱口⿰口口", 3),
    ("uni60F3", "⿱相心", 2),
];

#[test]
fn the_five_compose_at_the_pen_and_remember_their_structure() {
    let (_dir, ds) = han_font();
    for (name, ids, parts) in FIVE {
        let r = ok(&ds, &["glyph", "compose", name, "--ids", ids]);
        assert_eq!(r["status"], "composed", "{name}: {r}");
        assert_eq!(r["structure"], ids);
        assert_eq!(r["parts"].as_array().unwrap().len(), parts, "{name}: {r}");
        // Every part is a live component. A squeezed part is drawn from its
        // skeleton with the glyph's pen. A part that is only moved (a form at
        // the size it was drawn) is placed as its outline where that pen
        // drew it. It is drawn from its skeleton when the glyph's fraction of
        // the pen differs from the part's.
        for (placed, drawing) in r["parts"]
            .as_array()
            .unwrap()
            .iter()
            .zip(r["reply"]["parts"].as_array().unwrap())
        {
            let only_moved = placed["scale"] == json!([1.0, 1.0]);
            let own_pen = drawing["why"]
                .as_str()
                .is_some_and(|why| why.contains("a pen of its own"));
            let expected = if only_moved && !own_pen {
                "outline"
            } else {
                "skeleton"
            };
            assert_eq!(drawing["drawn"], expected, "{name}: {placed} {drawing}");
        }
        let g = glyph(&ds, name);
        assert_eq!(g["structure"], ids, "{name} remembers its structure");
        assert_eq!(g["components"].as_array().unwrap().len(), parts);
        assert_eq!(
            g["strokes"],
            json!([]),
            "{name} is its parts, nothing by hand"
        );
        assert_eq!(g["status"], "designed");
        // No stem is thinner than the pen. A part squeezed to six tenths
        // keeps the font's weight, where a squeezed outline would thin to six
        // tenths of it. Where strokes meet, the ink runs wider. A 撇 or 提
        // that the scan crosses narrows because of its kind. So the bound is
        // three quarters of the pen, not the pen itself.
        let stems = ok(&ds, &["glyph", "measure", name])["vertical_stems"].clone();
        let stems = stems.as_array().unwrap();
        assert!(!stems.is_empty(), "{name} has stems to measure: {stems:?}");
        for stem in stems {
            let w = stem.as_f64().unwrap();
            assert!(
                w >= PEN * 0.75,
                "{name}: a stem of {w} is thinner than the pen ({PEN})"
            );
        }
    }
    // 海: 氵 is a form that Unicode encodes, so it keeps the width that it
    // was drawn at (about three tenths) at full height. 每 is squeezed
    // beside it.
    let r = ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵每"]);
    let left = &r["parts"][0];
    assert_eq!(left["position"], "left");
    assert_eq!(left["glyph"], "uni6C35");
    assert!(
        left["form"].as_str().unwrap().contains("left form of 水"),
        "{left}"
    );
    let share = left["share"].as_f64().unwrap();
    assert!((0.25..=0.35).contains(&share), "氵 share {share}");
    assert_eq!(
        left["scale"][0], left["scale"][1],
        "a form keeps its aspect"
    );
    assert_eq!(r["parts"][1]["squeezed"], true);
    // 国: fully enclosed, drawn smaller than an open character.
    let r = ok(&ds, &["glyph", "compose", "uni56FD", "--ids", "⿴囗玉"]);
    assert_eq!(r["boxy"], true);
    assert_eq!(r["parts"][0]["position"], "outer");
    assert_eq!(r["parts"][1]["position"], "inner");
    // 品: the nested pair is the left and right of the bottom.
    let r = ok(&ds, &["glyph", "compose", "uni54C1", "--ids", "⿱口⿰口口"]);
    let positions: Vec<&str> = r["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["position"].as_str().unwrap())
        .collect();
    assert_eq!(positions, ["top", "left", "right"]);
}

#[test]
fn composing_again_from_the_same_structure_changes_nothing() {
    let (_dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni660E", "--ids", "⿰日月"]);
    let after_first = applied_changes(&ds);
    let components = glyph(&ds, "uni660E")["components"].clone();
    let r = ok(&ds, &["glyph", "compose", "uni660E", "--ids", "⿰日月"]);
    assert_eq!(r["status"], "unchanged", "{r}");
    assert!(r.get("reply").is_none(), "nothing applied: {r}");
    assert_eq!(applied_changes(&ds), after_first);
    assert_eq!(glyph(&ds, "uni660E")["components"], components);
    // One undo step brings the template's drawing back.
    undo_latest(&ds);
    assert!(glyph(&ds, "uni660E")["structure"].is_null());
    assert_eq!(glyph(&ds, "uni660E")["status"], "placeholder");
}

#[test]
fn a_composed_character_follows_its_part() {
    let (_dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵每"]);
    let before = glyph(&ds, "uni6D77")["components"].clone();
    let changes = applied_changes(&ds);
    // An agent redraws 氵 lower, and 海 is laid out again in the same change.
    let moved = strokes_moved(&ds, "uni6C35", -100.0);
    let r = ok(
        &ds,
        &["glyph", "set-skeleton", "uni6C35", "--strokes", &moved],
    );
    assert_eq!(r["reply"], "glyph", "{r}");
    let after = glyph(&ds, "uni6D77");
    assert_ne!(after["components"], before, "海 moved with 氵");
    assert_eq!(after["structure"], "⿰氵每", "and keeps its structure");
    // 海 is now where composing it again would put it.
    let r = ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵每"]);
    assert_eq!(r["status"], "unchanged", "{r}");
    assert_eq!(applied_changes(&ds), changes + 1, "the edit was one change");
    // One undo step: 氵 and 海 both as they were.
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "uni6D77")["components"], before);
    assert_eq!(
        glyph(&ds, "uni6C35")["strokes"][0]["skeleton"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .nth(2)
            .unwrap(),
        "815"
    );
}

#[test]
fn a_form_declared_or_cleared_lays_its_part_users_out_again() {
    let (_dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni76F8", "--ids", "⿰木目"]);
    let parts = |ds: &Path| -> Vec<String> {
        glyph(ds, "uni76F8")["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["base"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(
        parts(&ds).contains(&"uni76EE".to_owned()),
        "{:?}",
        parts(&ds)
    );
    // A form under a name of the font's own, so that only the declaration
    // makes it 目's form for the right.
    ok(&ds, &["glyph", "new", "eye-narrow", "--advance", "1000"]);
    let strokes = json!([
        {"id": "shu1", "role": "shu", "skeleton": "M400,780 L400,-20"},
        {"id": "shu2", "role": "shu", "skeleton": "M600,780 L600,-20"},
        {"id": "heng1", "role": "heng", "skeleton": "M400,780 L600,780"},
        {"id": "heng2", "role": "heng", "skeleton": "M400,380 L600,380"},
        {"id": "heng3", "role": "heng", "skeleton": "M400,-20 L600,-20"}
    ])
    .to_string();
    ok(
        &ds,
        &["glyph", "set-skeleton", "eye-narrow", "--strokes", &strokes],
    );
    ok(
        &ds,
        &[
            "glyph",
            "position-form",
            "eye-narrow",
            "--of",
            "uni76EE",
            "--position",
            "right",
        ],
    );
    assert!(
        parts(&ds).contains(&"eye-narrow".to_owned()),
        "{:?}",
        parts(&ds)
    );
    // `glyph show` lists the glyphs built on a part.
    let shown = ok(&ds, &["glyph", "show", "eye-narrow", "--fields", "used_by"]);
    let users: Vec<&str> = shown["used_by"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["glyph"].as_str().unwrap())
        .collect();
    assert!(users.contains(&"uni76F8"), "{shown}");
    // Cleared, it is no form of 目 any more, and 相 takes 目 again.
    ok(&ds, &["glyph", "position-form", "eye-narrow", "--clear"]);
    assert!(
        parts(&ds).contains(&"uni76EE".to_owned()),
        "{:?}",
        parts(&ds)
    );
    assert!(
        !parts(&ds).contains(&"eye-narrow".to_owned()),
        "{:?}",
        parts(&ds)
    );
    // A form named `<base>.<slot>` stays the form by its name; the clear
    // says so.
    let r = ok(&ds, &["glyph", "position-form", "uni6728.left", "--clear"]);
    let note = r["note"].as_str().unwrap_or_default();
    assert!(note.contains("still the left form of `uni6728`"), "{r}");
}

#[test]
fn a_slot_takes_the_form_the_font_has() {
    let (_dir, ds) = han_font();
    // Written as the base, 水 on the left becomes 氵: a form that Unicode
    // encodes and the font draws.
    let r = ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰水每"]);
    assert_eq!(r["parts"][0]["glyph"], "uni6C35", "{r}");
    assert!(
        r["parts"][0]["form"]
            .as_str()
            .unwrap()
            .contains("氵 U+6C35, the left form of 水 U+6C34"),
        "{r}"
    );
    assert_eq!(r["parts"][0]["squeezed"], false);
    // 木 on the left: the template's own `uni6728.left`.
    let r = ok(&ds, &["glyph", "compose", "uni76F8", "--ids", "⿰木目"]);
    assert_eq!(r["parts"][0]["glyph"], "uni6728.left", "{r}");
    assert_eq!(r["parts"][1]["glyph"], "uni76EE");
    // The font's own declaration takes priority: 氵 is declared as the left
    // form of 水.
    let r = ok(
        &ds,
        &[
            "glyph",
            "position-form",
            "uni6C35",
            "--of",
            "uni6C34",
            "--position",
            "left",
        ],
    );
    assert_eq!(
        r["glyph"]["position_form"],
        json!({"of": "uni6C34", "position": "left"})
    );
    assert_eq!(
        glyph(&ds, "uni6C35")["position_form"],
        json!({"of": "uni6C34", "position": "left"})
    );
    let r = ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰水每"]);
    assert!(
        r["parts"][0]["form"]
            .as_str()
            .unwrap()
            .contains("(glyph position-form)"),
        "{r}"
    );
    // Cleared, and refused where it makes no sense.
    let r = ok(&ds, &["glyph", "position-form", "uni6C35", "--clear"]);
    assert!(r["glyph"]["position_form"].is_null());
    assert!(glyph(&ds, "uni6C35")["position_form"].is_null());
    let e = fails(
        &ds,
        &[
            "glyph",
            "position-form",
            "uni6C35",
            "--of",
            "uni6C35",
            "--position",
            "left",
        ],
    );
    assert!(
        e["message"].as_str().unwrap().contains("form of itself"),
        "{e}"
    );
    let e = fails(&ds, &["glyph", "position-form", "uni6C35"]);
    assert!(
        e["hint"]
            .as_str()
            .unwrap()
            .contains("--of uni6C34 --position left"),
        "{e}"
    );
    let e = fails(
        &ds,
        &[
            "glyph",
            "position-form",
            "uni6C35",
            "--of",
            "uni6C34",
            "--position",
            "sideways",
        ],
    );
    assert!(
        e["hint"]
            .as_str()
            .unwrap()
            .contains("left, right, top, bottom"),
        "{e}"
    );
}

/// cjk-basic carries the position forms that Sea of Love draws, so a fresh
/// font lays characters out with them as Sea of Love does. 丬 stands on the
/// left of 壮 as its narrow form, and 气 wraps 分 in 氛 as its outer form,
/// where the whole part was squeezed before. The template's own 站 places
/// 立's left form.
#[test]
fn a_fresh_han_font_composes_with_the_forms_of_sea_of_love() {
    let (_dir, ds) = han_font();
    let r = ok(&ds, &["glyph", "compose", "uni58EE", "--ids", "⿰丬士"]);
    assert_eq!(r["parts"][0]["glyph"], "uni4E2C.left", "{r}");
    assert_eq!(r["parts"][0]["squeezed"], false, "{r}");
    let r = ok(&ds, &["glyph", "compose", "uni6C1B", "--ids", "⿹气分"]);
    assert_eq!(r["parts"][0]["glyph"], "uni6C14.outer", "{r}");
    assert_eq!(r["parts"][0]["squeezed"], false, "{r}");
    assert_eq!(
        glyph(&ds, "uni7AD9")["components"][0]["base"],
        "uni7ACB.left"
    );
}

#[test]
fn a_base_that_the_structures_write_whole_keeps_its_own_shape() {
    let (_dir, ds) = han_font();
    // The shipped structures write 刂 themselves where a character uses it
    // (列 is ⿰歹刂). So where the shipped structure of a character writes 刀
    // on the right (叨 is ⿰口刀), it means a whole 刀, not the form 刂, even
    // though the font draws 刂.
    let r = ok(&ds, &["glyph", "compose", "uni53E8", "--ids", "⿰口刀"]);
    assert_eq!(r["parts"][1]["glyph"], "uni5200", "{r}");
    let r = ok(&ds, &["glyph", "compose", "uni5217", "--ids", "⿰歹刂"]);
    assert_eq!(r["parts"][1]["glyph"], "uni5202", "{r}");
    // In the same way, 灾 is 宀 over a whole 火: 灬 is written as itself
    // where a character uses it (照).
    let r = ok(&ds, &["glyph", "compose", "uni707E", "--ids", "⿱宀火"]);
    assert_eq!(r["parts"][1]["glyph"], "uni706B", "{r}");
    // A structure that a person writes may name the base and mean the form:
    // ⿰水每 is not the shipped structure of 海 (that is ⿰氵每), so 水 on the
    // left is still drawn as 氵.
    let r = ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰水每"]);
    assert_eq!(r["parts"][0]["glyph"], "uni6C35", "{r}");
}

#[test]
fn a_part_wrapped_from_the_upper_left_stands_below_the_bar() {
    let (_dir, ds) = han_font();
    // 𠂇's bar stands at y 606 under its rising 丿, and 工's top bar at
    // y 710.6. In 左 (⿸𠂇工), 工 goes in below 𠂇's bar with white between
    // the two bars: more than one pen between their middles.
    let r = ok(&ds, &["glyph", "compose", "uni5DE6", "--ids", "⿸𠂇工"]);
    let y = |part: &Value, at: f64| {
        let t = part["transform"].as_array().unwrap();
        t[3].as_f64().unwrap() * at + t[5].as_f64().unwrap()
    };
    let bar = y(&r["parts"][0], 606.2);
    let top = y(&r["parts"][1], 710.6);
    assert!(bar - top > PEN, "𠂇's bar at {bar}, 工's top at {top}: {r}");
}

#[test]
fn a_part_inside_men_stands_below_the_windows() {
    let (_dir, ds) = han_font();
    // 門 closes a window on each side at its top, down to a bar at y 480.
    // Each window covers only one side of the counter. In 閅 (⿵門丁), 丁
    // goes in below both windows, with white between them and its top bar:
    // more than one pen between their middles.
    let mut strokes = vec![
        json!({"id": "shu1", "role": "shu", "skeleton": "M 150 760 L 150 -55"}),
        json!({"id": "shu2", "role": "shu", "skeleton": "M 420 760 L 420 480"}),
        json!({"id": "shu3", "role": "shu", "skeleton": "M 580 760 L 580 480"}),
        json!({"id": "gou1", "role": "gou", "skeleton": "M 850 760 L 850 -40 L 780 10"}),
    ];
    for (side, x0, x1) in [("left", 150, 420), ("right", 580, 850)] {
        for y in [760, 620, 480] {
            strokes.push(json!({
                "id": format!("{side}{y}"),
                "role": "heng",
                "skeleton": format!("M {x0} {y} L {x1} {y}"),
            }));
        }
    }
    let strokes = Value::from(strokes).to_string();
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "uni9580",
            "--unicode",
            "U+9580",
            "--advance",
            "1000",
        ],
    );
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni9580", "--strokes", &strokes],
    );
    let r = ok(&ds, &["glyph", "compose", "uni9585", "--ids", "⿵門丁"]);
    let y = |part: &Value, at: f64| {
        let t = part["transform"].as_array().unwrap();
        t[3].as_f64().unwrap() * at + t[5].as_f64().unwrap()
    };
    let bar = y(&r["parts"][0], 480.0);
    let top = y(&r["parts"][1], 745.4);
    assert!(
        bar - top > PEN,
        "門's window bars at {bar}, 丁's top at {top}: {r}"
    );
}

#[test]
fn a_whole_character_wrapping_from_the_upper_left_opens_for_its_inner_part() {
    let (_dir, ds) = han_font();
    let y = |part: &Value, at: f64| {
        let t = part["transform"].as_array().unwrap();
        t[3].as_f64().unwrap() * at + t[5].as_f64().unwrap()
    };
    // The template draws an outer form of 鹿, as Sea of Love draws it, and
    // 塵 (⿸鹿土) takes it: 土 stands inside, right of 鹿's foot.
    let r = ok(&ds, &["glyph", "compose", "uni5875", "--ids", "⿸鹿土"]);
    assert_eq!(r["parts"][0]["glyph"], "uni9E7F.outer", "{r}");
    // Without that form, 鹿 is drawn whole and fills its own lower right
    // with 比. 土 then stands under it instead of over 比: 土's top (797.6)
    // more than a pen below 鹿's foot (-55).
    ok(&ds, &["glyph", "delete", "uni9E7F.outer", "--recompose"]);
    let r = ok(&ds, &["glyph", "compose", "uni5875", "--ids", "⿸鹿土"]);
    let foot = y(&r["parts"][0], -55.0);
    let top = y(&r["parts"][1], 797.6);
    assert!(
        foot - top > PEN,
        "鹿's foot at {foot}, 土's top at {top}: {r}"
    );
    // 攸 is ⿲亻丨攵. In 倏 (⿸攸犬), 犬 stands under 攵, the last of its
    // parts: four parts, 犬's top (806.3) below 攵's foot (-55).
    ok(&ds, &["glyph", "compose", "uni6538", "--ids", "⿲亻丨攵"]);
    let r = ok(&ds, &["glyph", "compose", "uni500F", "--ids", "⿸攸犬"]);
    let parts = r["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 4, "{r}");
    let foot = y(&parts[2], -55.0);
    let top = y(&parts[3], 806.3);
    assert!(
        foot - top > PEN,
        "攵's foot at {foot}, 犬's top at {top}: {r}"
    );
}

#[test]
fn a_part_wrapped_from_the_upper_right_stands_clear_of_the_left_stroke() {
    let (_dir, ds) = han_font();
    // 勹's 丿 runs from (432, 815) down to (126, 432.2) on its left side.
    // In 句 (⿹勹口), 口 goes in right of it, with white between the 丿
    // and 口's left stroke: more than one pen between their middles.
    let r = ok(&ds, &["glyph", "compose", "uni53E5", "--ids", "⿹勹口"]);
    let t = |part: &Value| -> Vec<f64> {
        part["transform"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let (outer, inner) = (t(&r["parts"][0]), t(&r["parts"][1]));
    let left = inner[0] * 202.5 + inner[4];
    let (bottom, top) = (inner[3] * 14.6 + inner[5], inner[3] * 675.8 + inner[5]);
    let pie = [
        (432.0, 815.0),
        (360.0, 662.0),
        (257.0, 535.0),
        (126.0, 432.2),
    ];
    let nearest = (0..=100)
        .map(|i| {
            let s = f64::from(i) / 100.0;
            let at = |k: usize| {
                let u = 1.0 - s;
                u * u * u * [pie[0].0, pie[0].1][k]
                    + 3.0 * u * u * s * [pie[1].0, pie[1].1][k]
                    + 3.0 * u * s * s * [pie[2].0, pie[2].1][k]
                    + s * s * s * [pie[3].0, pie[3].1][k]
            };
            (outer[0] * at(0) + outer[4], outer[3] * at(1) + outer[5])
        })
        .filter(|(_, y)| *y > bottom && *y < top)
        .map(|(x, _)| x)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(nearest.is_finite(), "the 丿 reaches down beside 口: {r}");
    assert!(
        left - nearest > PEN,
        "勹's 丿 at {nearest}, 口's left at {left}: {r}"
    );
}

#[test]
fn a_part_wrapped_from_the_upper_right_stands_clear_of_the_part_beside_it() {
    let (_dir, ds) = han_font();
    // 𣪊 draws 殳 in its lower right. Beside 口, its nearest stroke is the
    // falling curve of 又, from (900, 397.4) down to (577, -37.6). In 嗀
    // (⿹𣪊口), 口 goes in left of it, with white between the curve and
    // 口's right stroke: more than one pen between their middles.
    let r = ok(&ds, &["glyph", "compose", "uni55C0", "--ids", "⿹𣪊口"]);
    let t = |part: &Value| -> Vec<f64> {
        part["transform"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let (outer, inner) = (t(&r["parts"][0]), t(&r["parts"][1]));
    let right = inner[0] * 797.5 + inner[4];
    let (bottom, top) = (inner[3] * 14.6 + inner[5], inner[3] * 675.8 + inner[5]);
    let curve = [
        (900.0, 397.4),
        (779.6, 292.1),
        (671.9, 147.1),
        (577.0, -37.6),
    ];
    let nearest = (0..=100)
        .map(|i| {
            let s = f64::from(i) / 100.0;
            let at = |k: usize| {
                let u = 1.0 - s;
                u * u * u * [curve[0].0, curve[0].1][k]
                    + 3.0 * u * u * s * [curve[1].0, curve[1].1][k]
                    + 3.0 * u * s * s * [curve[2].0, curve[2].1][k]
                    + s * s * s * [curve[3].0, curve[3].1][k]
            };
            (outer[0] * at(0) + outer[4], outer[3] * at(1) + outer[5])
        })
        .filter(|(_, y)| *y > bottom && *y < top)
        .map(|(x, _)| x)
        .fold(f64::INFINITY, f64::min);
    assert!(nearest.is_finite(), "又 reaches down beside 口: {r}");
    assert!(
        nearest - right > PEN,
        "又's curve at {nearest}, 口's right at {right}: {r}"
    );
}

#[test]
fn a_part_wrapped_by_the_hook_of_yi_stands_left_of_it() {
    let (_dir, ds) = han_font();
    // 弋's 斜钩 starts near the middle at the top and runs down the right
    // half to the foot, in 弋 and in the outer form of 弋 that the template
    // draws to wrap. In ⿹弋口 (as in 式 and 甙), 口 goes in under the bar
    // and left of the hook, with white between the hook and 口's right
    // stroke: more than one pen between their middles.
    let r = ok(&ds, &["glyph", "compose", "uni7519", "--ids", "⿹弋口"]);
    let t = |part: &Value| -> Vec<f64> {
        part["transform"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let (outer, inner) = (t(&r["parts"][0]), t(&r["parts"][1]));
    let right = inner[0] * 797.5 + inner[4];
    let (bottom, top) = (inner[3] * 14.6 + inner[5], inner[3] * 675.8 + inner[5]);
    // The curve of the hook, as the placed glyph draws it: `M x y C x y x y
    // x y`, then the flick.
    let placed = r["parts"][0]["glyph"].as_str().unwrap();
    let strokes = glyph(&ds, placed)["strokes"].clone();
    let skeleton = strokes
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "gou1")
        .expect("弋 has its hook")["skeleton"]
        .as_str()
        .unwrap()
        .to_owned();
    let numbers: Vec<f64> = skeleton
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|n| !n.is_empty())
        .map(|n| n.parse().unwrap())
        .collect();
    let hook = [
        (numbers[0], numbers[1]),
        (numbers[2], numbers[3]),
        (numbers[4], numbers[5]),
        (numbers[6], numbers[7]),
    ];
    let nearest = (0..=100)
        .map(|i| {
            let s = f64::from(i) / 100.0;
            let at = |k: usize| {
                let u = 1.0 - s;
                u * u * u * [hook[0].0, hook[0].1][k]
                    + 3.0 * u * u * s * [hook[1].0, hook[1].1][k]
                    + 3.0 * u * s * s * [hook[2].0, hook[2].1][k]
                    + s * s * s * [hook[3].0, hook[3].1][k]
            };
            (outer[0] * at(0) + outer[4], outer[3] * at(1) + outer[5])
        })
        .filter(|(_, y)| *y > bottom && *y < top)
        .map(|(x, _)| x)
        .fold(f64::INFINITY, f64::min);
    assert!(nearest.is_finite(), "the hook runs down beside 口: {r}");
    assert!(
        nearest - right > PEN,
        "弋's hook at {nearest}, 口's right at {right}: {r}"
    );
}

#[test]
fn the_shipped_structures_stack_a_top_radical_over_its_part() {
    let (_dir, ds) = han_font();
    // The upstream data writes these five side by side (⿰竹肃), which
    // composes a character no one writes. The tool's corrections stack them.
    let r = ok(
        &ds,
        &["font", "compose", "--han", "箫簘簫萧实", "--dry-run"],
    );
    let rows = r["characters"].as_array().unwrap();
    for (c, structure) in [
        ("箫", "⿱竹肃"),
        ("簘", "⿱竹粛"),
        ("簫", "⿱竹肅"),
        ("萧", "⿱艹肃"),
        ("实", "⿱宀头"),
    ] {
        let row = rows.iter().find(|row| row["char"] == c).unwrap();
        assert_eq!(row["structure"], structure, "{row}");
    }
}

#[test]
fn the_shipped_structures_set_the_two_of_er_over_its_shell() {
    let (_dir, ds) = han_font();
    // The upstream data wraps 貝 in 弍 (⿹弍貝), whose 二 fills the corner
    // that 貝 needs. The tool's corrections stand 二 over 貝 inside 弋.
    let r = ok(&ds, &["font", "compose", "--han", "貳贰", "--dry-run"]);
    let rows = r["characters"].as_array().unwrap();
    for (c, structure) in [("貳", "⿹弋⿱二貝"), ("贰", "⿹弋⿱二贝")] {
        let row = rows.iter().find(|row| row["char"] == c).unwrap();
        assert_eq!(row["structure"], structure, "{row}");
    }
}

/// China's 8,105 reach past the main block, and the shipped structures follow
/// them there: 䏝 is in Extension A, 𠳐 in Extension B and 𬉼 in Extension E.
/// 隉, the traditional form of 陧, has no structure: Henry Chan's file gives
/// it a part that Unicode cannot encode. The reply reports it as
/// `no_structure`, not as `atomic`: that word stays for 一, which the
/// structures leave whole on purpose.
#[test]
fn the_shipped_structures_reach_the_extensions_and_say_which_character_has_none() {
    let (_dir, ds) = han_font();
    let r = ok(
        &ds,
        &["--dry-run", "font", "compose", "--han", "䏝𠳐𬉼隉一"],
    );
    let rows = r["characters"].as_array().unwrap();
    let row = |c: &str| {
        rows.iter()
            .find(|row| row["char"] == c)
            .unwrap_or_else(|| panic!("{c} has a row: {r}"))
            .clone()
    };
    for (c, structure) in [("䏝", "⿰⺼专"), ("𠳐", "⿰口邦"), ("𬉼", "⿰火区")] {
        let row = row(c);
        assert_eq!(row["structure"], structure, "{row}");
        assert!(
            matches!(row["status"].as_str(), Some("composed" | "missing_parts")),
            "{row}"
        );
    }
    let none = row("隉");
    assert_eq!(none["status"], "no_structure", "{none}");
    assert_eq!(none["code_point"], "U+9689", "{none}");
    assert!(
        none["hint"]
            .as_str()
            .unwrap()
            .contains("glyph compose uni9689 --ids"),
        "{none}"
    );
    assert_eq!(row("一")["status"], "atomic", "{r}");
    assert_eq!(r["no_structure"], 1, "{r}");
    assert_eq!(r["atomic"], 1, "{r}");
    let hint = r["hint"].as_str().unwrap();
    assert!(
        hint.contains("隉 (U+9689)") && hint.contains("`no_structure`"),
        "{hint}"
    );

    // A block run lists such a character apart from those drawn whole.
    let missing = ok(
        &ds,
        &[
            "--dry-run",
            "font",
            "compose",
            "--han",
            "--missing",
            "--block",
            "隉",
        ],
    );
    assert_eq!(missing["no_structure"]["chars"], "隉", "{missing}");
    assert_eq!(missing["undecomposable"]["count"], 0, "{missing}");
    assert!(
        missing["hint"].as_str().unwrap().contains("`no_structure`"),
        "{missing}"
    );
}

#[test]
fn a_composition_reaches_every_style_with_its_own_pen() {
    let (_dir, ds) = han_font();
    ok(&ds, &["font", "add-style", "Bold"]);
    // 吅 is new to both styles. Composed in the Regular, it is composed in
    // the Bold too, laid out there for the Bold's pen.
    ok(&ds, &["glyph", "compose", "uni5405", "--ids", "⿰口口"]);
    let bold = ok(&ds, &["--in-style", "Bold", "glyph", "show", "uni5405"])["glyph"].clone();
    assert_eq!(bold["structure"], "⿰口口", "{bold}");
    assert_eq!(bold["components"].as_array().unwrap().len(), 2, "{bold}");
    // A form drawn later is taken in both styles when the character is
    // composed again.
    let strokes = r#"[{"id":"shu1","role":"shu","skeleton":"M 600 700 L 600 50"},{"id":"zhe1","role":"zhe","skeleton":"M 600 700 L 900 700 L 900 50"},{"id":"heng1","role":"heng","skeleton":"M 600 50 L 900 50"}]"#;
    ok(&ds, &["glyph", "new", "uni53E3.right", "--advance", "1000"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni53E3.right",
            "--strokes",
            strokes,
        ],
    );
    ok(&ds, &["glyph", "compose", "uni5405", "--ids", "⿰口口"]);
    for style in ["Regular", "Bold"] {
        let g = ok(&ds, &["--in-style", style, "glyph", "show", "uni5405"])["glyph"].clone();
        let bases: Vec<&str> = g["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["base"].as_str().unwrap())
            .collect();
        assert_eq!(bases, ["uni53E3.left", "uni53E3.right"], "{style}: {g}");
    }
}

#[test]
fn a_base_without_a_form_is_squeezed_and_says_so() {
    let (_dir, ds) = han_font();
    // 吅 is not in the template. It is added with its code point, from two
    // 口. The font draws a left form of 口, and no right one.
    let r = ok(&ds, &["glyph", "compose", "uni5405", "--ids", "⿰口口"]);
    assert_eq!(r["status"], "composed", "{r}");
    assert_eq!(r["added"], true);
    assert_eq!(r["char"], "吅");
    assert_eq!(r["code_point"], "U+5405");
    assert_eq!(r["parts"][0]["squeezed"], false);
    assert_eq!(r["parts"][0]["glyph"], "uni53E3.left");
    assert_eq!(r["parts"][1]["squeezed"], true);
    let note = r["parts"][1]["note"].as_str().unwrap();
    assert!(note.contains("no right form of 口"), "{note}");
    assert!(note.contains("`uni53E3.right`"), "{note}");
    assert!(note.contains("glyph position-form"), "{note}");
    assert_eq!(r["notes"].as_array().unwrap().len(), 1);
    let g = &r["reply"]["glyph"];
    assert_eq!(g["unicodes"], json!(["吅"]));
    assert_eq!(g["structure"], "⿰口口");
    assert_eq!(
        glyph(&ds, "uni5405")["components"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Adding and composing was one change: undo removes the glyph.
    undo_latest(&ds);
    assert!(!run(&ds, &["glyph", "show", "uni5405"]).0);
}

#[test]
fn a_hand_drawing_is_left_alone_unless_redrawn() {
    let (_dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵每"]);
    // A hand edit makes the drawing the person's own, and the glyph forgets
    // its structure.
    let strokes = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni6D77", "--strokes", strokes],
    );
    let g = glyph(&ds, "uni6D77");
    assert!(g["structure"].is_null(), "{g}");
    assert_eq!(g["status"], "designed");
    let changes = applied_changes(&ds);
    // Composing it again is refused outright (not a reply that reads like a
    // success with a hint in it), and the refusal names the way round.
    let e = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵每"]);
    assert!(
        e["message"].as_str().unwrap().contains("drawn by hand"),
        "{e}"
    );
    assert!(e["hint"].as_str().unwrap().contains("--redraw"), "{e}");
    assert_eq!(e["details"]["glyph"], "uni6D77", "{e}");
    assert_eq!(applied_changes(&ds), changes, "nothing applied");
    assert_eq!(glyph(&ds, "uni6D77")["strokes"][0]["id"], "heng");
    let r = ok(
        &ds,
        &["glyph", "compose", "uni6D77", "--ids", "⿰氵每", "--redraw"],
    );
    assert_eq!(r["status"], "composed", "{r}");
    assert_eq!(glyph(&ds, "uni6D77")["structure"], "⿰氵每");
    assert_eq!(glyph(&ds, "uni6D77")["strokes"], json!([]));
    // Undo brings the hand drawing back, with no structure.
    undo_latest(&ds);
    let g = glyph(&ds, "uni6D77");
    assert_eq!(g["strokes"][0]["id"], "heng");
    assert!(g["structure"].is_null());
}

#[test]
fn a_radical_takes_its_own_scripts_form_and_a_whole_one_gives_way() {
    let (_dir, ds) = han_font();
    let compose =
        |name: &str, ids: &str| ok(&ds, &["--dry-run", "glyph", "compose", name, "--ids", ids]);
    let share = |r: &Value, i: usize| r["parts"][i]["share"].as_f64().unwrap();
    // 王 is the left form of 玉, but drawn whole it would fill the em. So the
    // template's narrow `uni738B.left` takes the slot, and 元 the rest.
    let r = compose("uni73A9", "⿰王元");
    assert_eq!(r["parts"][0]["glyph"], "uni738B.left", "{r}");
    assert!(share(&r, 1) > 0.6, "{r}");
    // A traditional character keeps its 金: the simplified 钅 is used only
    // where a structure writes it. The whole 金 gives up width as its
    // narrow form would.
    let r = compose("uni9280", "⿰金艮");
    assert_eq!(r["parts"][0]["glyph"], "uni91D1", "{r}");
    assert!(share(&r, 0) < 0.5, "{r}");
    let r = compose("uni94C1", "⿰钅失");
    assert_eq!(r["parts"][0]["glyph"], "uni9485", "{r}");
    assert!(
        r["parts"][0]["form"]
            .as_str()
            .unwrap()
            .contains("left form of 金"),
        "{r}"
    );
    // 辶 is a frame and keeps the slot. 鼠 fills the corner that it would
    // wrap, so 鼫 places it beside 石.
    let r = compose("uni8FB9", "⿺辶力");
    assert!(r["parts"][0]["transform"][0].as_f64().unwrap() > 0.9, "{r}");
    let r = compose("uni9F2B", "⿺鼠石");
    assert!(r["parts"][0]["transform"][0].as_f64().unwrap() < 0.7, "{r}");
    assert!(share(&r, 0) < 0.6 && share(&r, 1) > 0.4, "{r}");
}

#[test]
fn a_character_is_drawn_again_when_a_part_inside_its_part_moves() {
    let (_dir, ds) = han_font();
    // 峻 places 夋, which places 夂. Redrawing 夂 moves 夋's layout. 峻 keeps
    // its own placement of 夋 and is drawn again from it.
    ok(&ds, &["font", "compose", "--han", "夋峻"]);
    let outline = |name: &str| glyph(&ds, name)["outline"].to_string();
    let before = outline("uni5CFB");
    let lower = r#"[{"id":"pie1","role":"pie","skeleton":"M 421 690 C 354 513 275 352 183 207"},{"id":"zhe1","role":"zhe","skeleton":"M 319 501 L 761 501 C 545 373 353 189 183 -31"},{"id":"na1","role":"na","skeleton":"M 421 326 C 604 241 776 122 899 -31"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni5902", "--strokes", lower],
    );
    assert_ne!(outline("uni5CFB"), before);
}

#[test]
fn a_run_composes_its_own_parts_before_the_characters_built_on_them() {
    let (_dir, ds) = han_font();
    ok(&ds, &["font", "compose", "--han", "若"]);
    // The request names 偌 before 若, and the font has 若 already. The run
    // lays out 若 first, so 偌 is laid out on the 若 that the run leaves.
    let r = ok(&ds, &["font", "compose", "--han", "偌若"]);
    let order: Vec<&str> = r["characters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["char"].as_str().unwrap())
        .collect();
    let at = |c: &str| order.iter().position(|o| *o == c).unwrap();
    assert!(at("若") < at("偌"), "{order:?}");
}

#[test]
fn a_heavy_pen_leaves_every_part_room() {
    let (_dir, ds) = han_font();
    // A Bold's pen. The gaps deep in 欳 (丨丨 under 一 inside 冂) once needed
    // more room than the slot had, and the parts were drawn inside out.
    let pen = json!({ "shape": "round", "width": PEN * 1.6, "contrast": 0.0 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    let r = ok(
        &ds,
        &[
            "--dry-run",
            "glyph",
            "compose",
            "uni6B33",
            "--ids",
            "⿰⿱卜⿵冂⿱一⿰丨丨欠",
        ],
    );
    for part in r["parts"].as_array().unwrap() {
        let t = part["transform"].as_array().unwrap();
        assert!(
            t[0].as_f64().unwrap() > 0.0 && t[3].as_f64().unwrap() > 0.0,
            "{part}"
        );
    }
}

/// The white between the ink of a composed character's parts, along `axis`
/// (0 across, 1 down), in units of the glyph's pen: the bands where no
/// contour of the outline reaches, from the first part to the last.
fn white_between_parts(font: &Path, name: &str, axis: usize) -> Vec<f64> {
    use kurbo::Shape;
    let g = ok(
        font,
        &["glyph", "show", name, "--fields", "outline,effective_pen"],
    )["glyph"]
        .clone();
    let pen = g["effective_pen"]["width"].as_f64().unwrap();
    let mut spans: Vec<(f64, f64)> = g["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let r = kurbo::BezPath::from_svg(c["path"].as_str().unwrap())
                .unwrap()
                .bounding_box();
            if axis == 0 {
                (r.x0, r.x1)
            } else {
                (r.y0, r.y1)
            }
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = vec![spans[0]];
    for (a, b) in spans.into_iter().skip(1) {
        let last = merged.last_mut().unwrap();
        if a <= last.1 {
            last.1 = last.1.max(b);
        } else {
            merged.push((a, b));
        }
    }
    merged.windows(2).map(|w| (w[1].0 - w[0].1) / pen).collect()
}

#[test]
fn stacked_parts_keep_a_pen_of_white_between_their_ink() {
    let (_dir, ds) = han_font();
    // Each part here is one piece from top to bottom, so the outline has one
    // band of white, between the two parts. Measured between the skeletons,
    // their ink came out 0.1 to 0.4 of a pen apart (主 0.12, 想 0.38), and
    // 苫 苁 芾 in a font with a taller 艹 read as 苦 夶 带.
    for (name, ids) in [
        ("uni4E3B", "⿱丶王"),
        ("uni60F3", "⿱相心"),
        ("uni601D", "⿱田心"),
        ("uni660C", "⿱日日"),
        ("uni540D", "⿱夕口"),
        ("uni53F0", "⿱厶口"),
        ("uni82EB", "⿱艹占"),
    ] {
        ok(&ds, &["glyph", "compose", name, "--ids", ids]);
        let white = white_between_parts(&ds, name, 1);
        assert_eq!(white.len(), 1, "{ids}: one band of white, {white:?}");
        // A pen, less what the measure of the ink leaves out; and a gap
        // grows only by what is missing, so the parts do not drift apart.
        assert!(
            (0.9..=1.4).contains(&white[0]),
            "{ids}: {:.2} of a pen of white between the parts",
            white[0]
        );
    }
    // Side by side, a quarter of a pen. 矢 reached within 0.15 of a pen of 口.
    ok(&ds, &["glyph", "compose", "uni77E5", "--ids", "⿰矢口"]);
    let white = white_between_parts(&ds, "uni77E5", 0);
    assert_eq!(white.len(), 1, "⿰矢口: {white:?}");
    assert!(white[0] >= 0.25, "⿰矢口: {:.2} of a pen", white[0]);
}

/// A composed character as `glyph show` gives it: its outline, its pen
/// width and the reply's parts, each with its glyph and transform.
fn outline_and_pen(font: &Path, name: &str) -> (Vec<kurbo::BezPath>, f64) {
    let g = ok(
        font,
        &["glyph", "show", name, "--fields", "outline,effective_pen"],
    )["glyph"]
        .clone();
    let outline = g["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| kurbo::BezPath::from_svg(c["path"].as_str().unwrap()).unwrap())
        .collect();
    (outline, g["effective_pen"]["width"].as_f64().unwrap())
}

/// The inked runs of an outline along the vertical line at `x`, from the
/// bottom up.
fn ink_runs_down(outline: &[kurbo::BezPath], x: f64) -> Vec<(f64, f64)> {
    use kurbo::ParamCurve;
    let line = kurbo::Line::new((x, -10_000.0), (x, 10_000.0));
    let mut ys: Vec<f64> = outline
        .iter()
        .flat_map(|path| path.segments())
        .flat_map(|seg| {
            seg.intersect_line(line)
                .into_iter()
                .map(move |hit| line.eval(hit.line_t).y)
        })
        .collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    ys.chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| (c[0], c[1]))
        .collect()
}

/// The least white, in pens, between an enclosure's bars and its inner
/// part: along each vertical line from `x0` to `x1` that crosses a bar, the
/// inner part and (for `below`) another bar, the white under the top bar
/// and over the bottom bar.
fn white_inside(font: &Path, name: &str, x0: f64, x1: f64) -> (f64, f64) {
    let (outline, pen) = outline_and_pen(font, name);
    let (mut above, mut below) = (f64::INFINITY, f64::INFINITY);
    let steps = 40;
    for i in 0..=steps {
        // Off the whole units, so that no line runs along a node.
        let x = x0 + (x1 - x0) * f64::from(i) / f64::from(steps) + 0.37;
        let runs = ink_runs_down(&outline, x);
        if runs.len() < 3 {
            continue;
        }
        let n = runs.len();
        above = above.min(runs[n - 1].0 - runs[n - 2].1);
        below = below.min(runs[1].0 - runs[0].1);
    }
    (above / pen, below / pen)
}

/// The least white, in pens, between an enclosure's stems and its inner
/// part: along each level line from `y0` to `y1`, the white right of the
/// left stem and, where a third run of ink stands, left of the right stem.
fn white_beside(font: &Path, name: &str, y0: f64, y1: f64) -> (f64, f64) {
    let (outline, pen) = outline_and_pen(font, name);
    // Turned about the diagonal, a level line becomes an upright one.
    let turned: Vec<kurbo::BezPath> = outline
        .iter()
        .map(|p| kurbo::Affine::new([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]) * p.clone())
        .collect();
    let (mut left, mut right) = (f64::INFINITY, f64::INFINITY);
    let steps = 40;
    for i in 0..=steps {
        let y = y0 + (y1 - y0) * f64::from(i) / f64::from(steps) + 0.37;
        let runs = ink_runs_down(&turned, y);
        if runs.len() >= 2 {
            left = left.min(runs[1].0 - runs[0].1);
        }
        if runs.len() >= 3 {
            let n = runs.len();
            right = right.min(runs[n - 1].0 - runs[n - 2].1);
        }
    }
    (left / pen, right / pen)
}

#[test]
fn an_enclosed_part_keeps_a_pen_of_white_under_the_top_and_over_the_floor() {
    let (_dir, ds) = han_font();
    // Inset from the skeletons, the inner part of 国 and 区 kept 0.25 to
    // 0.45 of a pen of white from the bars, and so did the part under 广.
    for (name, ids, x0, x1, closed_below) in [
        ("uni56FD", "⿴囗玉", 300.0, 700.0, true),
        ("uni533A", "⿷匸㐅", 330.0, 700.0, true),
        ("uni5E8A", "⿸广木", 400.0, 800.0, false),
    ] {
        ok(&ds, &["glyph", "compose", name, "--ids", ids, "--redraw"]);
        let (above, below) = white_inside(&ds, name, x0, x1);
        assert!(above >= 0.9, "{ids}: {above:.2} of a pen under the top");
        if closed_below {
            assert!(below >= 0.9, "{ids}: {below:.2} of a pen over the floor");
        }
    }
    // Beside a stem, a quarter of a pen, as in a row: the 㐅 of 区 touched
    // the stem of 匚.
    let (left, _) = white_beside(&ds, "uni533A", 50.0, 650.0);
    assert!(left >= 0.2, "⿷匸㐅: {left:.2} of a pen beside the stem");
    let (left, right) = white_beside(&ds, "uni56FD", 50.0, 650.0);
    assert!(
        left >= 0.2 && right >= 0.2,
        "⿴囗玉: {left:.2} and {right:.2} of a pen beside the stems"
    );
}

/// The skeleton bounds of a part glyph that is drawn from its own strokes,
/// placed by `transform`.
fn placed_skeleton(font: &Path, name: &str, transform: &Value) -> kurbo::Rect {
    use kurbo::Shape;
    let strokes = glyph(font, name)["strokes"].as_array().unwrap().clone();
    assert!(!strokes.is_empty(), "{name} is drawn from its own strokes");
    let t: Vec<f64> = transform
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let affine = kurbo::Affine::new([t[0], t[1], t[2], t[3], t[4], t[5]]);
    strokes
        .iter()
        .map(|s| {
            (affine * kurbo::BezPath::from_svg(s["skeleton"].as_str().unwrap()).unwrap())
                .bounding_box()
        })
        .reduce(|a, b| a.union(b))
        .unwrap()
}

/// The ink of each part of a composed character, by the part's glyph: the
/// bounds of the outline's contours that lie around the part's skeleton.
fn ink_of_parts(font: &Path, name: &str, parts: &Value) -> (Vec<(String, kurbo::Rect)>, f64) {
    use kurbo::Shape;
    let (outline, pen) = outline_and_pen(font, name);
    let skeletons: Vec<(String, kurbo::Rect)> = parts
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let glyph = p["glyph"].as_str().unwrap().to_owned();
            let bounds = placed_skeleton(font, &glyph, &p["transform"]);
            (glyph, bounds)
        })
        .collect();
    let mut ink: Vec<Option<kurbo::Rect>> = vec![None; skeletons.len()];
    for contour in &outline {
        let r = contour.bounding_box();
        // The part whose skeleton, widened by a pen, holds most of it.
        let held = |s: &kurbo::Rect| s.inflate(pen, pen).intersect(r).area();
        let (i, _) = skeletons
            .iter()
            .enumerate()
            .max_by(|a, b| held(&a.1.1).total_cmp(&held(&b.1.1)))
            .unwrap();
        ink[i] = Some(ink[i].map_or(r, |e| e.union(r)));
    }
    (
        skeletons
            .into_iter()
            .zip(ink)
            .map(|((g, _), r)| (g, r.expect("every part has ink")))
            .collect(),
        pen,
    )
}

#[test]
fn a_squeezed_part_made_of_parts_keeps_the_white_between_them() {
    let (_dir, ds) = han_font();
    // The template draws 阿 as 阝 and 可 placed side by side. Squeezed whole
    // into the right of 啊, the gap between them shrank with it and the pen
    // did not: they came out a unit apart.
    let r = ok(
        &ds,
        &["glyph", "compose", "uni554A", "--ids", "⿰口阿", "--redraw"],
    );
    let glyphs: Vec<&str> = r["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(
        glyphs,
        ["uni53E3.left", "uni961D.left", "uni53EF.right"],
        "{r}"
    );
    assert!(
        r["parts"][1]["form"]
            .as_str()
            .unwrap()
            .contains("阿 U+963F"),
        "{r}"
    );
    let (ink, pen) = ink_of_parts(&ds, "uni554A", &r["parts"]);
    let white = (ink[2].1.x0 - ink[1].1.x1) / pen;
    assert!(white >= 0.2, "阝 and 可 stand {white:.2} of a pen apart");
    // The two keep the box that 阿 took, so 口 stays clear of 阝.
    assert!(ink[1].1.x0 > ink[0].1.x1, "{ink:?}");
    // A part that keeps its white is placed whole: 阿 alone in a slot as
    // wide as itself.
    let r = ok(
        &ds,
        &["glyph", "compose", "uni963F.test", "--ids", "⿱阿一"],
    );
    assert_eq!(r["parts"][0]["glyph"], "uni963F", "{r}");
}

/// The components of a glyph, as `glyph show` prints them.
fn components(font: &Path, name: &str) -> Value {
    glyph(font, name)["components"].clone()
}

/// A Han font where 啊 (⿰口阿) is drawn apart from 阿: it places the 阝 and
/// the 可 of 阿, not 阿. 阿 is composed from ⿰阝可.
fn drawn_apart_font() -> (tempfile::TempDir, PathBuf) {
    let (dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni963F", "--ids", "⿰阝可"]);
    ok(&ds, &["glyph", "compose", "uni554A", "--ids", "⿰口阿"]);
    let bases: Vec<String> = components(&ds, "uni554A")
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["base"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(bases, ["uni53E3.left", "uni961D.left", "uni53EF.right"]);
    (dir, ds)
}

/// Assert that 啊 stands where composing it again puts it: the follow laid
/// it out again from 阿 as 阿 now stands.
fn laid_out_from_its_parts(font: &Path, style: &str) {
    let r = ok(
        font,
        &[
            "--in-style",
            style,
            "glyph",
            "compose",
            "uni554A",
            "--ids",
            "⿰口阿",
        ],
    );
    assert_eq!(r["status"], "unchanged", "{style}: {r}");
}

/// 可 with a shorter hook: its skeleton ends higher, so 阿 is laid out
/// again around it.
fn shorter_hook(font: &Path) -> String {
    let mut strokes = glyph(font, "uni53EF.right")["strokes"].clone();
    let hook = strokes
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["id"] == "gou1")
        .unwrap();
    hook["skeleton"] = json!("M 671.7 815 L 671.7 100 L 578.4 179.1");
    strokes.to_string()
}

#[test]
fn a_character_drawn_apart_from_a_part_follows_every_change_to_it() {
    let (_dir, ds) = drawn_apart_font();
    // `glyph show` lists 啊 among the glyphs built on 阿, by its structure.
    let shown = ok(&ds, &["glyph", "show", "uni963F", "--fields", "used_by"]);
    assert!(
        shown["used_by"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["glyph"] == "uni554A" && d["kind"] == "structure"),
        "{shown}"
    );

    // 阿 composed from another structure: 啊 places other parts.
    let before = components(&ds, "uni554A");
    ok(&ds, &["glyph", "compose", "uni963F", "--ids", "⿰阝丁"]);
    assert_ne!(components(&ds, "uni554A"), before, "啊 moved with 阿");
    laid_out_from_its_parts(&ds, "Regular");
    ok(&ds, &["glyph", "compose", "uni963F", "--ids", "⿰阝可"]);
    laid_out_from_its_parts(&ds, "Regular");

    // A part of 阿 redrawn. 啊 places that part too, so it is stale in the
    // same round as 阿, and it is laid out after 阿.
    let before = components(&ds, "uni554A");
    let alef = components(&ds, "uni963F");
    let hook = shorter_hook(&ds);
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni53EF.right", "--strokes", &hook],
    );
    assert_ne!(components(&ds, "uni963F"), alef, "阿 was laid out again");
    assert_ne!(components(&ds, "uni554A"), before);
    laid_out_from_its_parts(&ds, "Regular");

    // A pen of its own on 阿 lays 阿 out for that pen, and 啊 after it.
    let before = components(&ds, "uni554A");
    let pen = json!({ "shape": "round", "width": PEN * 2.0, "contrast": 0.0 }).to_string();
    ok(&ds, &["glyph", "set-pen", "uni963F", "--pen", &pen]);
    assert_ne!(components(&ds, "uni554A"), before);
    laid_out_from_its_parts(&ds, "Regular");
    // One undo step puts 啊 back as it was.
    undo_latest(&ds);
    assert_eq!(components(&ds, "uni554A"), before);
    laid_out_from_its_parts(&ds, "Regular");
}

#[test]
fn a_batch_lays_out_a_character_drawn_apart_from_a_part_that_it_changes() {
    let (_dir, ds) = drawn_apart_font();
    let (_dir_one, one_by_one) = drawn_apart_font();
    let before = components(&ds, "uni554A");
    let hook = shorter_hook(&ds);
    let pen = json!({ "shape": "round", "width": PEN * 2.0, "contrast": 0.0 }).to_string();
    let commands = vec![
        vec![
            "glyph",
            "set-skeleton",
            "uni53EF.right",
            "--strokes",
            hook.as_str(),
        ],
        vec!["glyph", "set-pen", "uni963F", "--pen", pen.as_str()],
    ];
    for command in &commands {
        ok(&one_by_one, command);
    }
    let list = serde_json::to_string(&commands).unwrap();
    ok(&ds, &["batch", "--commands", &list]);
    assert_ne!(components(&ds, "uni554A"), before);
    assert_eq!(
        components(&ds, "uni554A"),
        components(&one_by_one, "uni554A"),
        "the batch lays 啊 out as the commands one by one do"
    );
    laid_out_from_its_parts(&ds, "Regular");
    undo_latest(&ds);
    assert_eq!(components(&ds, "uni554A"), before);

    // Raw ops: 阿 placed by hand, its 可 further right.
    let mut alef = components(&ds, "uni963F");
    let x = alef[1]["transform"][4].as_f64().unwrap();
    alef[1]["transform"][4] = json!(x + 40.0);
    let ops = json!([{ "op": "set_components", "glyph": "uni963F", "components": alef }]);
    ok(&ds, &["batch", "--ops", &ops.to_string()]);
    assert_ne!(components(&ds, "uni554A"), before);
    laid_out_from_its_parts(&ds, "Regular");
    undo_latest(&ds);
    assert_eq!(components(&ds, "uni554A"), before);

    // An op on 啊 after a change to 阿 in the same batch finds 啊 laid out
    // from the new 阿, as the same ops one by one do: 啊 is baked as it
    // would then be drawn.
    for _ in &commands {
        undo_latest(&one_by_one);
    }
    let ops = json!([
        { "op": "set_structure", "glyph": "uni963F", "structure": "⿰阝丁" },
        { "op": "bake", "glyph": "uni554A" },
    ]);
    ok(&ds, &["batch", "--ops", &ops.to_string()]);
    ok(
        &one_by_one,
        &["glyph", "compose", "uni963F", "--ids", "⿰阝丁"],
    );
    ok(&one_by_one, &["glyph", "bake", "uni554A"]);
    assert_eq!(glyph(&ds, "uni554A"), glyph(&one_by_one, "uni554A"));
}

#[test]
fn a_change_to_a_part_reaches_the_characters_drawn_apart_from_it_in_every_style() {
    let (_dir, ds) = han_font();
    ok(&ds, &["font", "add-style", "Bold"]);
    ok(&ds, &["glyph", "compose", "uni963F", "--ids", "⿰阝可"]);
    ok(&ds, &["glyph", "compose", "uni554A", "--ids", "⿰口阿"]);
    let bold = |ds: &Path| {
        ok(ds, &["--in-style", "Bold", "glyph", "show", "uni554A"])["glyph"]["components"].clone()
    };
    let before = bold(&ds);
    ok(&ds, &["glyph", "compose", "uni963F", "--ids", "⿰阝丁"]);
    assert_ne!(bold(&ds), before, "the Bold's 啊 moved with its 阿");
    for style in ["Regular", "Bold"] {
        laid_out_from_its_parts(&ds, style);
    }
}

#[test]
fn a_whole_characters_form_fills_its_slot_beside_a_narrow_radical() {
    let (_dir, ds) = han_font();
    // The template draws 至's left form, as Sea of Love draws it. Kept at the
    // width that it was drawn, a left form of 至 left a wide white beside 阝,
    // and 郅 read as 邪.
    let r = ok(&ds, &["glyph", "compose", "uni90C5", "--ids", "⿰至阝"]);
    let parts = r["parts"].as_array().unwrap();
    assert_eq!(parts[0]["glyph"], "uni81F3.left", "{r}");
    assert_eq!(parts[1]["glyph"], "uni961D", "{r}");
    let scale = |p: &Value| {
        (
            p["scale"][0].as_f64().unwrap(),
            p["scale"][1].as_f64().unwrap(),
        )
    };
    let (sx, sy) = scale(&parts[0]);
    assert!(
        sx > 1.2 * sy && sx <= 2.0 * sy + 3e-3,
        "至 grows across: {r}"
    );
    // The radical keeps its own width.
    let (sx, sy) = scale(&parts[1]);
    assert!(
        sx <= 1.15 * sy + 1e-3 && sx <= 1.0 + 1e-3,
        "阝 stays narrow: {r}"
    );
    let (ink, pen) = ink_of_parts(&ds, "uni90C5", &r["parts"]);
    let white = (ink[1].1.x0 - ink[0].1.x1) / pen;
    assert!(
        (0.25..=1.5).contains(&white),
        "至 and 阝 stand {white:.2} of a pen apart"
    );
    // Two narrow radicals side by side keep the widths that they are drawn.
    let r = ok(&ds, &["glyph", "compose", "uni6C4C", "--ids", "⿰氵刂"]);
    for p in r["parts"].as_array().unwrap() {
        let (sx, sy) = scale(p);
        assert!(sx <= 1.0 + 1e-3 && sy <= 1.0 + 1e-3, "{r}");
    }
}

#[test]
fn a_part_wrapped_from_a_corner_takes_the_room_that_the_bar_leaves() {
    let (_dir, ds) = han_font();
    // The room under 广 was a fixed share of the slot, so a bar raised in
    // 广's drawing gave 木 in 床 (⿸广木) only a few units more. The room is
    // read from the bar now: 木 rises with it and keeps a pen of white
    // under it.
    let placed = |ds: &Path| {
        let parts = glyph(ds, "uni5E8A")["components"].clone();
        let t = |i: usize, k: usize| parts[i]["transform"][k].as_f64().unwrap();
        let bar = t(0, 3) * BAR + t(0, 5);
        let top = placed_skeleton(ds, "uni6728", &parts[1]["transform"]).y1;
        (bar, top)
    };
    const BAR: f64 = 693.2;
    const RAISED: f64 = 773.2;
    ok(&ds, &["glyph", "compose", "uni5E8A", "--ids", "⿸广木"]);
    let (bar, top) = placed(&ds);
    // Raise the bar and the 丿 that hangs from it by 80 units, and shorten
    // the dot above so that it stays clear of the bar.
    let strokes: Vec<Value> = glyph(&ds, "uni5E7F")["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let mut s = s.clone();
            let skeleton = if s["role"] == "dian" {
                "M 534 860 L 534 805".to_owned()
            } else {
                s["skeleton"]
                    .as_str()
                    .unwrap()
                    .replace(&BAR.to_string(), &RAISED.to_string())
            };
            s["skeleton"] = Value::from(skeleton);
            s
        })
        .collect();
    let strokes = Value::from(strokes).to_string();
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni5E7F", "--strokes", &strokes],
    );
    // 床 follows its part and is laid out again.
    let parts = glyph(&ds, "uni5E8A")["components"].clone();
    let raised = parts[0]["transform"][3].as_f64().unwrap() * RAISED
        + parts[0]["transform"][5].as_f64().unwrap();
    let (_, risen) = placed(&ds);
    assert!(
        risen - top >= 0.8 * (raised - bar),
        "广's bar rose {:.0} units and 木's top {:.0}",
        raised - bar,
        risen - top
    );
    let (above, _) = white_inside(&ds, "uni5E8A", 400.0, 800.0);
    assert!(above >= 0.9, "{above:.2} of a pen under the raised bar");
}

#[test]
fn a_form_gives_way_to_a_base_squeezed_beside_it() {
    let (_dir, ds) = han_font();
    // 口's left form redrawn wide, 550 units, leaves the 鸟 beside it in 鸣
    // (⿰口鸟) too narrow for its stretch: held to twice as tall as wide, it
    // came out at under half its height. The form gives up width as far as
    // its own stretch lets it keep its height, and 鸟 grows.
    let strokes = json!([
        {"id": "shu1", "role": "shu", "skeleton": "M 100 700 L 100 0"},
        {"id": "zhe1", "role": "zhe", "skeleton": "M 100 700 L 650 700 L 650 0"},
        {"id": "heng1", "role": "heng", "skeleton": "M 100 0 L 650 0"},
    ])
    .to_string();
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni53E3.left",
            "--strokes",
            &strokes,
        ],
    );
    let r = ok(&ds, &["glyph", "compose", "uni9E23", "--ids", "⿰口鸟"]);
    let scale = |i: usize, k: usize| r["parts"][i]["scale"][k].as_f64().unwrap();
    assert_eq!(r["parts"][0]["glyph"], "uni53E3.left", "{r}");
    // The form keeps the height that the row gives it and is narrower by
    // its whole stretch, 15 %.
    assert!((scale(0, 1) - 1.0).abs() < 1e-3, "口 keeps its height: {r}");
    assert!(
        (scale(0, 0) * 1.15 - scale(0, 1)).abs() < 0.01,
        "口 gives up its stretch: {r}"
    );
    // 鸟 takes what 口 gave: more than half of its own height.
    assert!(scale(1, 1) > 0.5, "鸟 stands taller: {r}");
}

#[test]
fn a_part_in_the_middle_of_three_keeps_the_height_of_its_neighbours() {
    let (_dir, ds) = han_font();
    // 撤 is 扌, 育 and 攵 side by side. Held to twice its width, the 育 in
    // the middle came out at half the height, and its seven bars ran
    // together. Written as three in a row, it fared no better.
    for ids in ["⿰扌⿰育攵", "⿲扌育攵"] {
        let r = ok(&ds, &["glyph", "compose", "uni64A4", "--ids", ids]);
        let middle = &r["parts"][1];
        assert_eq!(middle["glyph"], "uni80B2", "{r}");
        let (sx, sy) = (
            middle["scale"][0].as_f64().unwrap(),
            middle["scale"][1].as_f64().unwrap(),
        );
        assert!(
            sy > 2.0 * sx + 1e-3,
            "{ids}: 育 is taller than a lone part: {r}"
        );
        let (ink, _) = ink_of_parts(&ds, "uni64A4", &r["parts"]);
        let height = |r: &kurbo::Rect| r.height();
        assert!(
            height(&ink[1].1) >= 0.8 * height(&ink[0].1),
            "{ids}: 育 is {:.0} units tall beside 扌's {:.0}",
            height(&ink[1].1),
            height(&ink[0].1)
        );
    }
}

#[test]
fn a_set_leaves_a_template_drawing_and_a_part_of_itself_alone() {
    let (dir, ds) = han_font();
    // The template's 实, once accepted, is the font's drawing. A run that
    // composes the shipped structures leaves it alone.
    ok(&ds, &["glyph", "derive", "uni5B9E"]);
    let r = ok(&ds, &["font", "compose", "--han", "实"]);
    assert_eq!(r["characters"][0]["status"], "drawn_by_hand", "{r}");
    assert_eq!(glyph(&ds, "uni5B9E")["components"], json!([]));
    // 口 written from 吅, which is drawn from 口: that line is left as it
    // is, and the rest of the file is composed.
    let file = dir.path().join("structures.txt");
    std::fs::write(
        &file,
        "U+5405\t吅\t⿰口口\nU+53E3\t口\t⿱吅一\nU+660E\t明\t⿰日月\n",
    )
    .unwrap();
    let r = ok(
        &ds,
        &["font", "compose", "--ids-file", file.to_str().unwrap()],
    );
    assert_eq!(r["part_of_itself"], 1, "{r}");
    assert_eq!(r["composed"], 2, "{r}");
    let row = &r["characters"][1];
    assert_eq!(row["status"], "part_of_itself", "{r}");
    assert!(
        row["hint"].as_str().unwrap().contains("keeps its drawing"),
        "{r}"
    );
}

/// Thirty characters: twenty-seven that the template's parts can compose
/// (妇 because the template draws 彐), two that need a part that it lacks,
/// and one atomic.
const THIRTY: &str = "# a structure file: code point, character, structure\n\
U+6D77\t海\t⿰氵每\nU+660E\t明\t⿰日月\nU+56FD\t国\t⿴囗玉\nU+54C1\t品\t⿱口⿰口口\nU+60F3\t想\t⿱相心\n\
U+4E00\t一\t一\nU+597D\t好\t⿰女子\nU+6797\t林\t⿰木木\nU+65F6\t时\t⿰日寸\nU+95EE\t问\t⿵门口\nU+56E0\t因\t⿴囗大\n\
U+8FB9\t边\t⿺辶力\nU+82B1\t花\t⿱艹化\nU+4EEC\t们\t⿰亻门\nU+5BFA\t寺\t⿱土寸\nU+4F60\t你\t⿰亻尔\nU+5FEB\t快\t⿰忄夬\n\
U+5987\t妇\t⿰女彐\nU+6CB3\t河\t⿰氵可\nU+6E56\t湖\t⿰氵胡\nU+676F\t杯\t⿰木不\nU+6628\t昨\t⿰日乍\nU+6674\t晴\t⿰日青\n\
U+8BF4\t说\t⿰讠兑\nU+8BED\t语\t⿰讠吾\nU+94C1\t铁\t⿰钅失\nU+6253\t打\t⿰扌丁\nU+70DF\t烟\t⿰火因\nU+6B4C\t歌\t⿰哥欠\nU+56DE\t回\t⿴囗口\n";

#[test]
fn a_structure_file_composes_a_set_as_one_change_and_once() {
    let (dir, ds) = han_font();
    let file = dir.path().join("structures.txt");
    std::fs::write(&file, THIRTY).unwrap();
    let path = file.to_str().unwrap();
    let changes = applied_changes(&ds);
    let r = ok(&ds, &["font", "compose", "--ids-file", path]);
    assert_eq!(r["lines"], 30, "{r}");
    assert_eq!(r["composed"], 27, "{r}");
    assert_eq!(r["missing_parts"], 2);
    assert_eq!(r["atomic"], 1);
    assert_eq!(r["drawn_by_hand"], 0);
    assert_eq!(r["unchanged"], 0);
    assert!(
        r["added"].as_u64().unwrap() >= 5,
        "the template lacks 湖 语 杯 …: {r}"
    );
    assert_eq!(r["characters"].as_array().unwrap().len(), 30);
    assert_eq!(applied_changes(&ds), changes + 1, "one undo step");
    // Each row reports what became of its line.
    let rows = r["characters"].as_array().unwrap();
    let row = |ch: &str| rows.iter().find(|c| c["char"] == ch).unwrap().clone();
    assert_eq!(row("海")["status"], "composed");
    assert_eq!(row("一")["status"], "atomic");
    let hu = row("湖");
    assert_eq!(hu["status"], "missing_parts");
    assert_eq!(hu["missing"][0]["char"], "胡");
    assert_eq!(hu["missing"][0]["code_point"], "U+80E1");
    assert!(
        hu["missing"][0]["hint"]
            .as_str()
            .unwrap()
            .contains("glyph new uni80E1 --unicode U+80E1"),
        "{hu}"
    );
    assert_ne!(hu["added"], true, "nothing was added for it");
    let hint = r["hint"].as_str().unwrap();
    assert!(
        hint.contains("胡 (U+80E1)") && hint.contains("font compose"),
        "{hint}"
    );
    // 湖 is not in the font; 林, composed from the template's 木, is.
    assert!(!run(&ds, &["glyph", "show", "uni6E56"]).0);
    let lin = glyph(&ds, "uni6797");
    assert_eq!(lin["structure"], "⿰木木");
    assert_eq!(lin["components"][0]["base"], "uni6728.left");
    assert_eq!(lin["components"][1]["base"], "uni6728");
    // A second run composes nothing again and leaves no history entry.
    let r = ok(&ds, &["font", "compose", "--ids-file", path]);
    assert_eq!(r["composed"], 0, "{r}");
    assert_eq!(r["unchanged"], 27);
    assert_eq!(r["missing_parts"], 2);
    assert_eq!(r["added"], 0);
    assert!(r.get("reply").is_none());
    assert_eq!(applied_changes(&ds), changes + 1);
    // A character drawn by hand since then is left alone and counted,
    // unless --redraw is given.
    let strokes = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni6797", "--strokes", strokes],
    );
    let r = ok(&ds, &["font", "compose", "--ids-file", path]);
    assert_eq!(r["drawn_by_hand"], 1, "{r}");
    assert!(r["hint"].as_str().unwrap().contains("--redraw"), "{r}");
    assert_eq!(glyph(&ds, "uni6797")["strokes"][0]["id"], "heng");
    let r = ok(&ds, &["font", "compose", "--ids-file", path, "--redraw"]);
    assert_eq!(r["composed"], 1, "{r}");
    assert_eq!(glyph(&ds, "uni6797")["structure"], "⿰木木");
    // Undo the redraw, the hand edit and the set: back to the template.
    undo_latest(&ds);
    undo_latest(&ds);
    undo_latest(&ds);
    assert_eq!(applied_changes(&ds), changes);
    assert!(glyph(&ds, "uni6797")["structure"].is_null());
    assert!(!run(&ds, &["glyph", "show", "uni6E56"]).0);
}

#[test]
fn the_set_renders_at_text_sizes() {
    let (dir, ds) = han_font();
    for (name, ids, _) in FIVE {
        ok(&ds, &["glyph", "compose", name, "--ids", ids]);
    }
    for size in ["32", "16"] {
        let out = dir.path().join(format!("set-{size}.png"));
        ok(
            &ds,
            &[
                "render",
                "text",
                "海明国品想",
                "--out",
                out.to_str().unwrap(),
                "--size",
                size,
            ],
        );
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.len() > 200, "{size} px: {} bytes", bytes.len());
        assert_eq!(&bytes[1..4], b"PNG");
    }
}

#[test]
fn the_errors_say_what_to_do() {
    let (dir, ds) = han_font();
    // No file: the hint names the structures that the tool ships instead.
    let missing = dir.path().join("nowhere.txt");
    let e = fails(
        &ds,
        &["font", "compose", "--ids-file", missing.to_str().unwrap()],
    );
    assert_eq!(e["code"], "not_found", "{e}");
    let hint = e["hint"].as_str().unwrap();
    assert!(hint.contains("font compose --han"), "{hint}");
    assert!(hint.contains("U+6D77<TAB>海<TAB>⿰氵每"), "{hint}");
    // A malformed line stops the whole file, and the error names it by its
    // number. Nothing is applied.
    let changes = applied_changes(&ds);
    let bad = dir.path().join("bad.txt");
    std::fs::write(&bad, "U+6D77\t海\t⿰氵每\nU+660E\t明\t⿰日\n").unwrap();
    let e = fails(
        &ds,
        &["font", "compose", "--ids-file", bad.to_str().unwrap()],
    );
    assert!(e["message"].as_str().unwrap().contains("line 2"), "{e}");
    assert!(
        e["message"].as_str().unwrap().contains("⿰ takes 2 parts"),
        "{e}"
    );
    assert_eq!(e["details"]["line"], 2);
    assert_eq!(applied_changes(&ds), changes);
    assert!(glyph(&ds, "uni6D77")["structure"].is_null());
    std::fs::write(&bad, "U+ZZZZ\t⿰氵每\n").unwrap();
    let e = fails(
        &ds,
        &["font", "compose", "--ids-file", bad.to_str().unwrap()],
    );
    assert!(
        e["message"].as_str().unwrap().contains("not a code point"),
        "{e}"
    );
    std::fs::write(&bad, "# only a comment\n").unwrap();
    let e = fails(
        &ds,
        &["font", "compose", "--ids-file", bad.to_str().unwrap()],
    );
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("names no character"),
        "{e}"
    );
    // A structure that is not one.
    let e = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵"]);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("⿰ takes 2 parts, but only 1"),
        "{e}"
    );
    let e = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", "海"]);
    assert!(
        e["message"].as_str().unwrap().contains("alone is a part"),
        "{e}"
    );
    assert!(e["hint"].as_str().unwrap().contains("⿰ (2 parts)"), "{e}");
    let e = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰氵每日"]);
    assert!(e["message"].as_str().unwrap().contains("left over"), "{e}");
    let e = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", ""]);
    assert!(e["message"].as_str().unwrap().contains("empty"), "{e}");
    // A character cannot be its own part.
    let e = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰海每"]);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("drawn with `uni6D77` itself"),
        "{e}"
    );
    // A part that the font lacks is not an error: the row says how to add
    // it. (cjk-basic draws every part that the block is built on, 齊 and 鬼
    // among them. So the part named here is one that nothing in the block
    // is built on.)
    let r = ok(&ds, &["glyph", "compose", "uni5291", "--ids", "⿰龘刂"]);
    assert_eq!(r["status"], "missing_parts", "{r}");
    assert_eq!(r["missing"][0]["char"], "龘");
    assert_eq!(r["missing"][0]["glyph"], "uni9F98");
    assert!(r["hint"].as_str().unwrap().contains("龘 (U+9F98)"), "{r}");
    assert!(!run(&ds, &["glyph", "show", "uni5291"]).0, "nothing added");
    // The schema describes the row and lists the commands.
    let schema = crate::schema();
    assert!(
        schema["composition"]["properties"]["status"].is_object(),
        "{schema}"
    );
    let names: Vec<&str> = schema["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("glyph compose <name> --ids")),
        "{names:?}"
    );
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("font compose --ids-file")),
        "{names:?}"
    );
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("glyph position-form <name>")),
        "{names:?}"
    );
}

/// A stroke that draws a glyph: with it, a radical counts as present.
const RADICAL_STROKES: &str = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;

/// A minimal Han font: the latin-basic template (a pen and an em), then
/// only the named radicals, each drawn as one glyph. It has nothing else of
/// Han, so `--han all` composes exactly what these radicals build.
fn radicals_font(dir: &Path, radicals: &[char]) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Han", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.join("Han.designspace");
    for c in radicals {
        let name = format!("uni{:04X}", u32::from(*c));
        let unicode = format!("U+{:04X}", u32::from(*c));
        ok(
            &ds,
            &[
                "glyph",
                "new",
                &name,
                "--unicode",
                &unicode,
                "--advance",
                "1000",
            ],
        );
        ok(
            &ds,
            &["glyph", "set-skeleton", &name, "--strokes", RADICAL_STROKES],
        );
    }
    ds
}

/// `--han all` composes every character that the shipped structures
/// decompose, with each part before the characters that use it. From just
/// 口 and 木, it adds exactly the twelve characters that those radicals
/// build: a part such as 品 or 林 first, then the characters that use it
/// (喿 噪 森 槑 …). It names each of the rest by its missing parts.
#[test]
fn han_all_composes_every_character_the_radicals_make() {
    let dir = tempfile::tempdir().unwrap();
    let ds = radicals_font(dir.path(), &['口', '木']);
    let r = ok(&ds, &["font", "compose", "--han", "all"]);
    assert!(r["source"].as_str().unwrap().contains("MIT License"), "{r}");

    let rows = r["characters"].as_array().unwrap();
    let composed: BTreeSet<String> = rows
        .iter()
        .filter(|row| row["status"] == "composed")
        .map(|row| row["char"].as_str().unwrap().to_owned())
        .collect();
    let expected: BTreeSet<String> = [
        "吅", "呆", "品", "啉", "喿", "噪", "杏", "林", "森", "榀", "槑", "橾",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(composed, expected, "{r}");
    assert_eq!(r["composed"], 12, "{r}");
    assert_eq!(r["added"], 12, "{r}");

    // Parts come before the characters that use them: 林 (⿰木木) is laid
    // out before 森 (⿱木林), and 品 before 喿 (⿱品木), wherever the file
    // lists them.
    let pos = |ch: &str| rows.iter().position(|row| row["char"] == ch).unwrap();
    assert!(pos("林") < pos("森"), "林 before 森: {r}");
    assert!(pos("品") < pos("喿"), "品 before 喿: {r}");

    // A character that the radicals cannot build (明 needs 日月) is named
    // with its first missing part, and nothing is added for it.
    let ming = rows.iter().find(|row| row["char"] == "明").unwrap();
    assert_eq!(ming["status"], "missing_parts", "{ming}");
    assert_eq!(ming["missing"][0]["char"], "日", "{ming}");
    assert!(
        !run(&ds, &["glyph", "show", "uni660E"]).0,
        "明 was not added"
    );

    // The set is idempotent: a second run changes nothing.
    let again = ok(&ds, &["font", "compose", "--han", "all"]);
    assert_eq!(again["composed"], 0, "{again}");
    assert_eq!(again["unchanged"], 12, "{again}");
    assert_eq!(again["added"], 0, "{again}");
}

/// `glyph draw-left-form`: 言 gets a left form drawn from its own strokes,
/// narrower than 言 and as tall as the face. 計, composed with 言 on its
/// left, is composed again with the form. One undo takes both back.
#[test]
fn a_left_form_is_drawn_from_the_part_and_taken_on_the_left() {
    let (_dir, ds) = han_font();
    // The template brings Sea of Love's left form of 言; this test draws one
    // of its own.
    ok(&ds, &["glyph", "delete", "uni8A00.left"]);
    let r = ok(&ds, &["glyph", "compose", "uni8A08", "--ids", "⿰言十"]);
    assert_eq!(r["parts"][0]["glyph"], "uni8A00", "{r}");
    assert_eq!(r["parts"][0]["squeezed"], true, "{r}");
    // The review names the squeezed part and the command that draws its form.
    let squeezed = |ds: &std::path::Path| {
        ok(ds, &["glyph", "review", "uni8A08"])["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["code"] == "part_squeezed_on_left")
            .map(|f| f["fix"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(squeezed(&ds), ["glyph draw-left-form 言"]);

    let r = ok(&ds, &["glyph", "draw-left-form", "言"]);
    assert_eq!(
        r["forms"],
        json!([{"form": "uni8A00.left", "of": "uni8A00", "part": "言"}]),
        "{r}"
    );
    let form = glyph(&ds, "uni8A00.left");
    assert_eq!(
        form["position_form"],
        json!({"of": "uni8A00", "position": "left"})
    );
    // Narrower than the whole part, and drawn with the part's strokes.
    let width = |g: &serde_json::Value| {
        let m = ok(&ds, &["glyph", "measure", g["name"].as_str().unwrap()]);
        m["bbox"][2].as_f64().unwrap() - m["bbox"][0].as_f64().unwrap()
    };
    let whole = glyph(&ds, "uni8A00");
    assert!(width(&form) < 0.6 * width(&whole), "{form}");
    assert_eq!(
        form["strokes"].as_array().unwrap().len(),
        whole["strokes"].as_array().unwrap().len()
    );
    // 計 now takes the form on its left.
    let components: Vec<String> = glyph(&ds, "uni8A08")["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["base"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        components.contains(&"uni8A00.left".to_owned()),
        "{components:?}"
    );

    assert!(squeezed(&ds).is_empty(), "the form stands on the left now");

    // The second time, the form already exists: the command refuses and
    // names it.
    let e = fails(&ds, &["glyph", "draw-left-form", "uni8A00"]);
    assert!(
        e["message"].as_str().unwrap().contains("uni8A00.left"),
        "{e}"
    );

    // One undo takes the form and the recomposition back.
    undo_latest(&ds);
    assert_eq!(
        fails(&ds, &["glyph", "show", "uni8A00.left"])["code"],
        "not_found"
    );
    let components = glyph(&ds, "uni8A08")["components"].to_string();
    assert!(!components.contains("uni8A00.left"), "{components}");
}

/// The findings of `part_squeezed_on_left` about one glyph.
fn squeezed_on_left(ds: &Path, name: &str) -> Vec<Value> {
    ok(ds, &["glyph", "review", name])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "part_squeezed_on_left")
        .cloned()
        .collect()
}

/// Run a fix that is a complete command, word by word.
fn run_fix(ds: &Path, fix: &Value) -> Value {
    let words: Vec<&str> = fix.as_str().unwrap().split(' ').collect();
    ok(ds, &words)
}

/// A part that the font draws a left form of, placed whole on the left of a
/// character that keeps no structure. The template places 将 by hand, with
/// the whole 丬 at 0.35 × 1, though it draws 丬's left form. The review
/// names 将 with the command that composes it from the structure that its
/// parts show, and that command takes the form. 嗣 stacks 册 under 口 on its
/// left, where the composer takes no left form, so its fix places the form
/// by hand. The two 幺 of 幽 stand inside 山, where a left form has no place.
#[test]
fn a_whole_part_beside_its_left_form_is_named_with_the_compose_that_takes_it() {
    let (_dir, ds) = han_font();
    // Accepted, the template's drawing counts as drawn by hand, so the
    // command redraws it.
    ok(&ds, &["glyph", "derive", "uni5C06"]);
    let [jiang] = &squeezed_on_left(&ds, "uni5C06")[..] else {
        panic!("将 is named: {:?}", squeezed_on_left(&ds, "uni5C06"));
    };
    assert_eq!(
        jiang["fix"], "glyph compose uni5C06 --ids ⿰丬⿱夕寸 --redraw",
        "{jiang}"
    );
    let message = jiang["message"].as_str().unwrap();
    assert!(
        message.contains("丬 stands whole on the left, squeezed to 0.3 × 1")
            && message.contains("left form `uni4E2C.left`"),
        "{message}"
    );
    // The fix runs as written: 将 takes the form and keeps the structure.
    let r = run_fix(&ds, &jiang["fix"]);
    assert_eq!(r["parts"][0]["glyph"], "uni4E2C.left", "{r}");
    assert_eq!(glyph(&ds, "uni5C06")["structure"], "⿰丬⿱夕寸");
    assert!(squeezed_on_left(&ds, "uni5C06").is_empty());

    // The whole font's review names the others the same way.
    let review = ok(&ds, &["font", "review"]);
    let fix_of = |name: &str| -> Option<String> {
        review["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|g| g["glyph"] == name)
            .flat_map(|g| g["findings"].as_array().unwrap())
            .find(|f| f["code"] == "part_squeezed_on_left")
            .map(|f| f["fix"].as_str().unwrap().to_owned())
    };
    assert_eq!(
        fix_of("uni5F71").as_deref(),
        Some("glyph compose uni5F71 --ids ⿰景彡")
    );
    assert_eq!(
        fix_of("uni7174").as_deref(),
        Some("glyph compose uni7174 --ids ⿰火⿱日皿")
    );
    let by_hand = fix_of("uni55E3").unwrap();
    assert!(
        by_hand
            .starts_with("glyph set-components uni55E3 with `uni518C.left` in place of `uni518C`"),
        "{by_hand}"
    );
    // `font review --fix` leaves a fix to place by hand to the person.
    assert!(
        loveletter_fix_waits(&ds, "uni55E3"),
        "the fix by hand is not run"
    );
    assert_eq!(fix_of("uni5E7D"), None, "幽's 幺 stand inside 山");
}

/// Whether `glyph review <name> --fix` leaves the part's fix to the person.
fn loveletter_fix_waits(ds: &Path, name: &str) -> bool {
    let r = ok(ds, &["--dry-run", "glyph", "review", name, "--fix"]);
    r["fixes"]["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["code"] == "part_squeezed_on_left")
}

/// A character that keeps its structure and was composed before its part
/// had a left form keeps the whole part. The review names it with the
/// command that lays it out again from its structure, which takes the form.
#[test]
fn a_composed_character_laid_out_before_the_form_came_is_composed_again() {
    let (_dir, ds) = han_font();
    // 言's left form, taken out and kept to add back.
    let form = glyph(&ds, "uni8A00.left");
    ok(&ds, &["glyph", "delete", "uni8A00.left"]);
    ok(&ds, &["glyph", "compose", "uni8A08", "--ids", "⿰言十"]);
    assert_eq!(
        squeezed_on_left(&ds, "uni8A08")[0]["fix"],
        "glyph draw-left-form 言"
    );
    // The form comes back as a glyph named for the position, which lays
    // nothing out again.
    ok(&ds, &["glyph", "new", "uni8A00.left", "--advance", "1000"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni8A00.left",
            "--strokes",
            &form["strokes"].to_string(),
        ],
    );
    let [named] = &squeezed_on_left(&ds, "uni8A08")[..] else {
        panic!("計 is named: {:?}", squeezed_on_left(&ds, "uni8A08"));
    };
    assert_eq!(named["fix"], "glyph compose uni8A08", "{named}");
    let r = run_fix(&ds, &named["fix"]);
    assert_eq!(r["composed"], 1, "{r}");
    let components = glyph(&ds, "uni8A08")["components"].to_string();
    assert!(components.contains("uni8A00.left"), "{components}");
    assert!(squeezed_on_left(&ds, "uni8A08").is_empty());
}

/// A left form turns a free bottom bar into a rising tick (工 as in 功), but
/// keeps the floor of a box as a bar (目 as in 眼): turned, the floor of 且
/// opened into 目, and readers took one for the other.
#[test]
fn a_left_form_keeps_a_boxs_floor_and_ticks_a_free_bar() {
    let (_dir, ds) = han_font();
    // The template brings Sea of Love's left forms of 目 and 工; this test
    // draws its own.
    ok(&ds, &["glyph", "delete", "uni76EE.left", "--detach"]);
    ok(&ds, &["glyph", "delete", "uni5DE5.left"]);
    ok(&ds, &["glyph", "draw-left-form", "目", "工"]);
    let roles = |name: &str| -> Vec<String> {
        glyph(&ds, name)["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["role"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(
        !roles("uni76EE.left").contains(&"ti".to_owned()),
        "{:?}",
        roles("uni76EE.left")
    );
    assert!(
        roles("uni5DE5.left").contains(&"ti".to_owned()),
        "{:?}",
        roles("uni5DE5.left")
    );
}

/// `glyph draw-wide-form`: 目 gets a wide form drawn from its own strokes,
/// as wide as the face and flatter than 目. 督, composed with 目 under 大, is
/// composed again with the form. One undo takes both back.
#[test]
fn a_wide_form_is_drawn_from_the_part_and_taken_in_a_stack() {
    let (_dir, ds) = han_font();
    // The template brings Sea of Love's bottom form of 目, which 督 would
    // take; this test draws a wide form of its own.
    ok(&ds, &["glyph", "delete", "uni76EE.bottom"]);
    let r = ok(&ds, &["glyph", "compose", "uni7763", "--ids", "⿱大目"]);
    assert_eq!(r["parts"][1]["glyph"], "uni76EE", "{r}");
    assert_eq!(r["parts"][1]["squeezed"], true, "{r}");

    let r = ok(&ds, &["glyph", "draw-wide-form", "目"]);
    assert_eq!(
        r["forms"],
        json!([{"form": "uni76EE.wide", "of": "uni76EE", "part": "目"}]),
        "{r}"
    );
    let form = glyph(&ds, "uni76EE.wide");
    assert_eq!(
        form["position_form"],
        json!({"of": "uni76EE", "position": "top"})
    );
    // Wider and flatter than the whole part, and drawn with its strokes.
    let size = |g: &serde_json::Value| {
        let m = ok(&ds, &["glyph", "measure", g["name"].as_str().unwrap()]);
        let b = &m["bbox"];
        (
            b[2].as_f64().unwrap() - b[0].as_f64().unwrap(),
            b[3].as_f64().unwrap() - b[1].as_f64().unwrap(),
        )
    };
    let whole = glyph(&ds, "uni76EE");
    let (form_w, form_h) = size(&form);
    let (whole_w, whole_h) = size(&whole);
    assert!(form_w > whole_w && form_h < 0.6 * whole_h, "{form}");
    assert_eq!(
        form["strokes"].as_array().unwrap().len(),
        whole["strokes"].as_array().unwrap().len()
    );
    // 督 now takes the form under 大.
    let components = glyph(&ds, "uni7763")["components"].to_string();
    assert!(components.contains("uni76EE.wide"), "{components}");

    // The second time, the form already exists: the command refuses and
    // names it.
    let e = fails(&ds, &["glyph", "draw-wide-form", "uni76EE"]);
    assert!(
        e["message"].as_str().unwrap().contains("uni76EE.wide"),
        "{e}"
    );

    // One undo takes the form and the recomposition back.
    undo_latest(&ds);
    assert_eq!(
        fails(&ds, &["glyph", "show", "uni76EE.wide"])["code"],
        "not_found"
    );
    let components = glyph(&ds, "uni7763")["components"].to_string();
    assert!(!components.contains("uni76EE.wide"), "{components}");
}

#[test]
fn composing_with_a_part_the_font_lacks_names_the_part_and_the_structure() {
    let (_dir, ds) = han_font();
    // 𠀀 (U+20000) is in no template: the structure cannot be laid out, and
    // the reply says what is missing and how to add it.
    let r = ok(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰𠀀𠀀"]);
    assert_eq!(r["status"], "missing_parts", "{r}");
    assert_eq!(r["structure"], "⿰𠀀𠀀", "{r}");
    let hint = r["hint"].as_str().unwrap();
    assert!(hint.contains("the font lacks 𠀀 (U+20000)"), "{r}");
    let missing = r["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 1, "{r}");
    assert_eq!(missing[0]["glyph"], "uni20000", "{r}");
    assert!(
        missing[0]["hint"]
            .as_str()
            .unwrap()
            .contains("glyph new uni20000 --unicode U+20000"),
        "{r}"
    );
    // The glyph keeps its drawing.
    let sea = glyph(&ds, "uni6D77");
    assert!(
        !sea["strokes"].as_array().unwrap().is_empty()
            || !sea["components"].as_array().unwrap().is_empty(),
        "{sea}"
    );
}

#[test]
fn composing_with_a_part_that_draws_nothing_yet_says_to_draw_it_first() {
    let (_dir, ds) = han_font();
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "uni20000",
            "--unicode",
            "U+20000",
            "--advance",
            "1000",
        ],
    );
    let err = fails(&ds, &["glyph", "compose", "uni6D77", "--ids", "⿰𠀀𠀀"]);
    assert_eq!(err["code"], "validation", "{err}");
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("has no strokes to place"),
        "{err}"
    );
    assert_eq!(err["details"]["part"], "uni20000", "{err}");
    assert!(
        err["hint"]
            .as_str()
            .unwrap()
            .contains("glyph set-skeleton uni20000"),
        "{err}"
    );
}

/// The `.glif` file of glyph `name` in the font that `ds` names.
fn glif_of(ds: &Path, name: &str) -> PathBuf {
    let wanted = format!("<glyph name=\"{name}\"");
    walk(ds.parent().unwrap())
        .into_iter()
        .find(|p| {
            p.extension().is_some_and(|e| e == "glif")
                && std::fs::read_to_string(p).is_ok_and(|t| t.contains(&wanted))
        })
        .unwrap_or_else(|| panic!("no .glif holds {name}"))
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// Leave a composed character as a build from before layout versions left
/// it: no version in its file. With `lift`, its first part also stands that
/// many units higher, as an older rule might have placed it.
fn as_an_older_rule_left_it(ds: &Path, name: &str, lift: Option<f64>) {
    as_an_older_rule_left_the_file(&glif_of(ds, name), lift);
}

/// [`as_an_older_rule_left_it`], for one `.glif` file.
fn as_an_older_rule_left_the_file(glif: &Path, lift: Option<f64>) {
    let mut text = std::fs::read_to_string(glif).unwrap();
    let start = text
        .find("<key>layout_engine</key>")
        .expect("the layout version in the glyph's lib");
    let end = text[start..].find("</integer>").unwrap() + start + "</integer>".len();
    // Whole lines go, so that the file reads as loveletter writes a glyph
    // without a version.
    let start = text[..start].rfind('\n').map_or(start, |at| at + 1);
    let end = text[end..].find('\n').map_or(end, |at| end + at + 1);
    text.replace_range(start..end, "");
    if let Some(lift) = lift {
        // The sixth number of the first part's transform is its height.
        let at = text.find("<key>transform</key>").unwrap();
        let mut from = at;
        for _ in 0..6 {
            from = text[from..].find("<real>").unwrap() + from + "<real>".len();
        }
        let to = text[from..].find("</real>").unwrap() + from;
        let y: f64 = text[from..to].parse().unwrap();
        text.replace_range(from..to, &format!("{}", y + lift));
    }
    std::fs::write(glif, text).unwrap();
}

/// The ops of the latest change's undo step, as the history beside the font
/// records them, one op on one glyph each.
fn latest_undo_step(ds: &Path) -> Vec<Value> {
    let history =
        std::fs::read_to_string(ds.parent().unwrap().join(".loveletter/history.jsonl")).unwrap();
    let entry: Value = serde_json::from_str(history.lines().last().unwrap()).unwrap();
    fn flat(op: &Value, into: &mut Vec<Value>) {
        match op["ops"].as_array() {
            Some(ops) if op["op"] == "batch" => ops.iter().for_each(|o| flat(o, into)),
            _ => into.push(op.clone()),
        }
    }
    let mut ops = Vec::new();
    flat(&entry["inverse"], &mut ops);
    ops
}

/// A stale character whose part moves in the same run is laid out again in
/// its turn, not only given the version. The characters built on it then
/// follow it, so after the run every composed character stands where this
/// rule puts it.
#[test]
fn a_stale_run_moves_what_is_built_on_a_character_whose_part_moved() {
    let (_dir, ds) = han_font();
    // 苁 as an older rule laid it out, with 艹 higher. 溟 is laid out from
    // that 苁, and 萌 from that 溟.
    ok(&ds, &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"]);
    as_an_older_rule_left_it(&ds, "uni82C1", Some(40.0));
    ok(&ds, &["glyph", "compose", "uni6E9F", "--ids", "⿰氵苁"]);
    ok(&ds, &["glyph", "compose", "uni840C", "--ids", "⿱艹溟"]);
    // An older rule laid 溟 out too, where its parts stood then.
    as_an_older_rule_left_it(&ds, "uni6E9F", None);

    let r = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(r["chosen"], 2, "{r}");
    let all = ok(&ds, &["--dry-run", "glyph", "compose", "--all"]);
    assert_eq!(all["composed"], 0, "{all}");
    assert_eq!(all["version_updated"], 0, "{all}");
}

/// Every glyph file of the font, by its path, with its text.
fn glyph_files(ds: &Path) -> std::collections::BTreeMap<PathBuf, String> {
    walk(ds.parent().unwrap())
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "glif"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            (p, text)
        })
        .collect()
}

/// `name` drawn from its parts as they now stand, as loveletter wrote the
/// glyphs that an older rule laid out: its outline then matches its parts.
fn drawn_from_its_parts(ds: &Path, name: &str) {
    let mut shown = glyph(ds, name);
    shown["outline"] = json!([]);
    ok(ds, &["glyph", "restore", "--glyph", &shown.to_string()]);
}

/// The undo of a stale run puts back every glyph file that the run wrote. 溟
/// is laid out again partway through the run, because the step before it
/// moved 苁, its part. Its undo step must hold 溟 as it was before the run,
/// and 萌, which follows 溟, as well. This holds whether the files' outlines
/// are the ones that their parts draw, or ones that drawing them again would
/// not give (an older drawing engine wrote them).
#[test]
fn undoing_a_stale_run_puts_back_every_glyph_that_it_wrote() {
    for drawn_now in [true, false] {
        let (_dir, ds) = han_font();
        ok(&ds, &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"]);
        as_an_older_rule_left_it(&ds, "uni82C1", Some(40.0));
        if drawn_now {
            drawn_from_its_parts(&ds, "uni82C1");
        }
        ok(&ds, &["glyph", "compose", "uni6E9F", "--ids", "⿰氵苁"]);
        ok(&ds, &["glyph", "compose", "uni840C", "--ids", "⿱艹溟"]);
        // An older rule laid 溟 out too, with 氵 higher.
        as_an_older_rule_left_it(&ds, "uni6E9F", Some(30.0));
        if drawn_now {
            drawn_from_its_parts(&ds, "uni6E9F");
        }
        assert_eq!(glyph(&ds, "uni6E9F")["layout_engine"], 0);
        let before = glyph_files(&ds);

        let r = ok(&ds, &["glyph", "compose", "--stale"]);
        assert_eq!(r["chosen"], 2, "{r}");
        let after = glyph_files(&ds);
        for name in ["uni82C1", "uni6E9F", "uni840C"] {
            let file = glif_of(&ds, name);
            assert_ne!(after[&file], before[&file], "the run left {name} as it was");
        }

        let undone = undo_latest(&ds);
        let now = glyph_files(&ds);
        let differ: Vec<String> = before
            .iter()
            .filter(|(path, text)| now.get(*path) != Some(*text))
            .map(|(path, _)| path.file_name().unwrap().to_string_lossy().into_owned())
            .chain(
                now.keys()
                    .filter(|path| !before.contains_key(*path))
                    .map(|path| path.file_name().unwrap().to_string_lossy().into_owned()),
            )
            .collect();
        assert!(
            differ.is_empty(),
            "the undo left these files otherwise than before the run (outlines drawn now: \
             {drawn_now}): {differ:?}\n{undone}"
        );
    }
}

/// CLI e2e: a stale run in a family of three styles lays the characters out
/// again in every style as one change of the family. One undo puts back every
/// glyph file of every style as it was before the run, and one redo writes
/// every file back as the run wrote it. The blackbox UI cannot read the files
/// of every style, so this layer owns the check.
#[test]
fn a_stale_run_in_a_family_is_one_undo_step_in_every_style() {
    let (_dir, ds) = han_font();
    ok(&ds, &["font", "add-style", "Bold"]);
    ok(&ds, &["font", "add-style", "Italic"]);
    ok(&ds, &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"]);
    ok(&ds, &["glyph", "compose", "uni6E9F", "--ids", "⿰氵苁"]);
    // An older rule laid out both characters in every style, with 艹 and 氵
    // higher than this rule places them.
    let wanted = |name: &str| format!("<glyph name=\"{name}\"");
    let files_of = |name: &str| -> Vec<PathBuf> {
        glyph_files(&ds)
            .into_iter()
            .filter(|(_, text)| text.contains(&wanted(name)))
            .map(|(path, _)| path)
            .collect()
    };
    for (name, lift) in [("uni82C1", 40.0), ("uni6E9F", 30.0)] {
        let files = files_of(name);
        assert_eq!(files.len(), 3, "{name} is in every style: {files:?}");
        for file in files {
            as_an_older_rule_left_the_file(&file, Some(lift));
        }
    }
    let before = glyph_files(&ds);

    let r = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(r["chosen"], 2, "{r}");
    let carried: Vec<&str> = r["styles"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["carried"] == true)
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(carried, ["Bold", "Italic"], "{r}");
    let after = glyph_files(&ds);
    for name in ["uni82C1", "uni6E9F"] {
        for file in files_of(name) {
            assert_ne!(
                after[&file], before[&file],
                "the run left {file:?} as it was"
            );
        }
    }

    undo_latest(&ds);
    let differ = files_that_differ(&before, &glyph_files(&ds));
    assert!(
        differ.is_empty(),
        "one undo left these files otherwise than before the run: {differ:?}"
    );

    // One redo writes back every file of every style as the run wrote it.
    redo_next(&ds);
    let differ = files_that_differ(&after, &glyph_files(&ds));
    assert!(
        differ.is_empty(),
        "one redo left these files otherwise than the run wrote them: {differ:?}"
    );
}

/// The files that are not the same in `a` and `b`, or that only one of them
/// has.
fn files_that_differ(
    a: &std::collections::BTreeMap<PathBuf, String>,
    b: &std::collections::BTreeMap<PathBuf, String>,
) -> Vec<PathBuf> {
    a.keys()
        .chain(b.keys())
        .filter(|path| a.get(*path) != b.get(*path))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Redo the change that waits to be redone, named by its id from `history`.
fn redo_next(font: &Path) -> Value {
    let history = ok(font, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|e| e["applied"] == false)
        .unwrap()["id"]
        .to_string();
    ok(font, &["redo", "--id", &id])
}

/// The history file's length in bytes.
fn history_length(ds: &Path) -> u64 {
    std::fs::metadata(ds.parent().unwrap().join(".loveletter/history.jsonl"))
        .unwrap()
        .len()
}

/// CLI e2e: a glyph without a structure places 溟 squeezed, as a template
/// places a part. The stale run lays 溟 out again partway through, because 苁,
/// its part, moved earlier in the run, and it only draws the glyph again with
/// its transform as it was. Undo gives every file back to the byte: it does
/// not fit 溟's old box into the glyph, which the run never did. The blackbox
/// UI cannot read the bytes of a file, so this layer owns the check.
#[test]
fn undoing_a_stale_run_gives_back_a_glyph_that_places_a_part_squeezed() {
    let (_dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"]);
    as_an_older_rule_left_it(&ds, "uni82C1", Some(40.0));
    ok(&ds, &["glyph", "compose", "uni6E9F", "--ids", "⿰氵苁"]);
    as_an_older_rule_left_it(&ds, "uni6E9F", Some(30.0));
    ok(&ds, &["glyph", "new", "placed", "--advance", "1000"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "placed",
            "--components",
            r#"[{"base":"uni6E9F","transform":[0.9,0,0,0.6,50,20]}]"#,
        ],
    );
    let before = glyph_files(&ds);

    let r = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(r["chosen"], 2, "{r}");
    let placed = glif_of(&ds, "placed");
    assert_ne!(
        std::fs::read_to_string(&placed).unwrap(),
        before[&placed],
        "the run draws the glyph that places 溟 again"
    );

    let undone = undo_latest(&ds);
    let differ = files_that_differ(&before, &glyph_files(&ds));
    assert!(
        differ.is_empty(),
        "the undo left these files otherwise than before the run: {differ:?}\n{undone}"
    );
}

/// CLI e2e: redo writes back the files that a change wrote, even where this
/// build lays the characters out otherwise. The test plays a newer layout
/// rule by moving 苁's 艹 in the file that the stale run wrote: the run, as
/// another build made it. Making the change again would lay 苁 out by this
/// build's rule instead. Bringing 苁 up to this build's rule stays the job of
/// `glyph compose --stale`. The history does not keep the record that redo
/// wrote back, so it is as long after the redo as before the undo.
#[test]
fn redo_writes_back_what_the_change_wrote_after_the_layout_rule_moved() {
    let (_dir, ds) = han_font();
    ok(&ds, &["glyph", "compose", "uni82C1", "--ids", "⿱艹从"]);
    as_an_older_rule_left_it(&ds, "uni82C1", Some(40.0));
    ok(&ds, &["glyph", "compose", "uni6E9F", "--ids", "⿰氵苁"]);
    ok(&ds, &["glyph", "compose", "uni840C", "--ids", "⿱艹溟"]);
    as_an_older_rule_left_it(&ds, "uni6E9F", None);
    let r = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(r["chosen"], 2, "{r}");
    // The run as another rule laid 苁 out: its 艹 25 units higher.
    as_an_older_rule_left_it(&ds, "uni82C1", Some(25.0));
    let written = glyph_files(&ds);
    let length = history_length(&ds);

    undo_latest(&ds);
    assert_ne!(
        glyph_files(&ds)[&glif_of(&ds, "uni82C1")],
        written[&glif_of(&ds, "uni82C1")]
    );
    let redone = redo_next(&ds);
    let differ = files_that_differ(&written, &glyph_files(&ds));
    assert!(
        differ.is_empty(),
        "the redo left these files otherwise than the change wrote them: {differ:?}\n{redone}"
    );
    assert_eq!(
        history_length(&ds),
        length,
        "the history keeps no record of the redo"
    );
    // 苁 is still laid out by the other rule, so `glyph compose --stale`
    // names it.
    let stale = ok(&ds, &["--dry-run", "glyph", "compose", "--stale"]);
    assert_eq!(stale["chosen"], 1, "{stale}");
    assert_eq!(stale["sample"][0]["glyph"], "uni82C1", "{stale}");
}

/// Undoing a position form lays out again only the characters whose structure
/// uses its base. A character that an older rule laid out elsewhere in the
/// font keeps its layout, its version and its file.
#[test]
fn undoing_a_position_form_leaves_stale_characters_elsewhere_alone() {
    let (_dir, ds) = han_font();
    for (name, ids) in [("uni76F8", "⿰木目"), ("uni82C1", "⿱艹从")] {
        ok(&ds, &["glyph", "compose", name, "--ids", ids]);
    }
    // 苁 as an older rule laid it out, with 艹 higher; it uses no 目.
    as_an_older_rule_left_it(&ds, "uni82C1", Some(40.0));
    let stale = std::fs::read_to_string(glif_of(&ds, "uni82C1")).unwrap();
    let eye_right = glyph(&ds, "uni76F8")["components"].clone();

    // A narrow 目 becomes 目's form for the right: 相 takes it.
    ok(&ds, &["glyph", "new", "eye-narrow", "--advance", "1000"]);
    let strokes = json!([
        {"id": "shu1", "role": "shu", "skeleton": "M400,780 L400,-20"},
        {"id": "shu2", "role": "shu", "skeleton": "M600,780 L600,-20"},
        {"id": "heng1", "role": "heng", "skeleton": "M400,780 L600,780"},
        {"id": "heng2", "role": "heng", "skeleton": "M400,380 L600,380"},
        {"id": "heng3", "role": "heng", "skeleton": "M400,-20 L600,-20"}
    ])
    .to_string();
    ok(
        &ds,
        &["glyph", "set-skeleton", "eye-narrow", "--strokes", &strokes],
    );
    let form = [
        "glyph",
        "position-form",
        "eye-narrow",
        "--of",
        "uni76EE",
        "--position",
        "right",
    ];
    let r = ok(&ds, &form);
    assert_ne!(glyph(&ds, "uni76F8")["components"], eye_right, "{r}");
    assert_eq!(
        std::fs::read_to_string(glif_of(&ds, "uni82C1")).unwrap(),
        stale
    );

    // Undone, 相 takes 目 again, and 苁 stays as the older rule left it.
    let undone = undo_latest(&ds);
    assert_eq!(glyph(&ds, "uni76F8")["components"], eye_right, "{undone}");
    assert_eq!(glyph(&ds, "uni82C1")["layout_engine"], 0, "{undone}");
    assert_eq!(
        std::fs::read_to_string(glif_of(&ds, "uni82C1")).unwrap(),
        stale,
        "the undo wrote 苁 again: {undone}"
    );
    // So does the redo.
    let history = ok(&ds, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == false)
        .unwrap()["id"]
        .to_string();
    ok(&ds, &["redo", "--id", &id]);
    assert_ne!(glyph(&ds, "uni76F8")["components"], eye_right);
    assert_eq!(
        std::fs::read_to_string(glif_of(&ds, "uni82C1")).unwrap(),
        stale
    );
}

/// A composed character keeps the version of the layout rule that laid it
/// out. The review counts the characters that an older rule laid out, as
/// one finding, and `glyph compose --stale` lays them out again from the
/// structures that they keep, in one undo step.
#[test]
fn characters_laid_out_by_an_older_rule_are_counted_and_laid_out_again() {
    let (_dir, ds) = han_font();
    let version = ok(&ds, &["version"])["layout_engine"].clone();
    assert!(version.as_u64().unwrap() >= 1, "{version}");
    for (name, ids) in [
        ("uni82C1", "⿱艹从"),
        ("uni660E", "⿰日月"),
        ("uni54C1", "⿱口⿰口口"),
    ] {
        ok(&ds, &["glyph", "compose", name, "--ids", ids]);
        assert_eq!(glyph(&ds, name)["layout_engine"], version, "{name}");
    }
    assert_eq!(ok(&ds, &["font", "review"])["font"], json!([]));
    let laid_out = glyph(&ds, "uni82C1")["components"].clone();

    // 苁 as an older rule laid it out, with 艹 higher; 明 with its parts
    // where this rule puts them, but no version.
    as_an_older_rule_left_it(&ds, "uni82C1", Some(40.0));
    as_an_older_rule_left_it(&ds, "uni660E", None);
    assert_eq!(glyph(&ds, "uni82C1")["layout_engine"], 0);
    assert_ne!(glyph(&ds, "uni82C1")["components"], laid_out);
    let review = ok(&ds, &["font", "review"]);
    let stale: Vec<&Value> = review["font"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "layout_stale")
        .collect();
    assert_eq!(stale.len(), 1, "one finding for all of them: {review}");
    assert_eq!(stale[0]["fix"], "glyph compose --stale");
    let message = stale[0]["message"].as_str().unwrap();
    assert!(
        message.starts_with("2 composed Han characters"),
        "{message}"
    );
    assert!(
        message.contains('苁') && message.contains('明'),
        "{message}"
    );

    // The operator keeps the choice to the stacked ones; a dry run writes
    // nothing.
    let before = applied_changes(&ds);
    let dry = ok(
        &ds,
        &[
            "--dry-run",
            "glyph",
            "compose",
            "--stale",
            "--operator",
            "⿱",
        ],
    );
    assert_eq!(dry["chosen"], 1, "{dry}");
    assert_eq!(dry["composed"], 1, "{dry}");
    assert_eq!(dry["sample"][0]["glyph"], "uni82C1", "{dry}");
    assert_eq!(dry["sample"][0]["char"], "苁", "{dry}");
    assert_eq!(dry["dry_run"], true, "{dry}");
    assert_eq!(applied_changes(&ds), before);
    assert_eq!(glyph(&ds, "uni82C1")["layout_engine"], 0);
    // The same choice by the operator's name.
    let named = ok(
        &ds,
        &[
            "--dry-run",
            "glyph",
            "compose",
            "--stale",
            "--operator",
            "above_to_below",
        ],
    );
    assert_eq!(named["chosen"], 1, "{named}");

    let r = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(r["chosen"], 2, "{r}");
    assert_eq!(r["composed"], 1, "苁's 艹 moves back: {r}");
    assert_eq!(r["unchanged"], 1, "明 stays: {r}");
    assert_eq!(r["version_updated"], 1, "{r}");
    assert_eq!(r["layout_engine"], version);
    assert_eq!(r["changed"], 2, "{r}");
    assert_eq!(r["left"], json!([]));
    assert!(r["next_step"].as_str().unwrap().contains("苁"), "{r}");
    assert_eq!(applied_changes(&ds), before + 1, "one undo step");
    assert_eq!(glyph(&ds, "uni82C1")["components"], laid_out);
    for name in ["uni82C1", "uni660E", "uni54C1"] {
        assert_eq!(glyph(&ds, name)["layout_engine"], version, "{name}");
    }
    // 明 took only the version: its undo step sets the old version back, and
    // holds no drawing of 明. 苁 was laid out, so its undo step holds it whole.
    let undo_step = latest_undo_step(&ds);
    assert!(
        undo_step
            .contains(&json!({"op": "set_layout_engine", "glyph": "uni660E", "layout_engine": 0})),
        "{undo_step:?}"
    );
    let restores: Vec<&str> = undo_step
        .iter()
        .filter(|o| o["op"] == "restore_glyph")
        .filter_map(|o| o["glyph"]["name"].as_str())
        .collect();
    assert!(restores.contains(&"uni82C1"), "{restores:?}");
    assert!(!restores.contains(&"uni660E"), "{restores:?}");
    assert_eq!(ok(&ds, &["font", "review"])["font"], json!([]));
    // A second run finds nothing stale and changes nothing.
    let again = ok(&ds, &["glyph", "compose", "--stale"]);
    assert_eq!(again["chosen"], 0, "{again}");
    assert!(again.get("reply").is_none() && again.get("changed").is_none());
    assert_eq!(applied_changes(&ds), before + 1);

    // Undo puts the older layout and its missing version back.
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "uni82C1")["layout_engine"], 0);
    assert_ne!(glyph(&ds, "uni82C1")["components"], laid_out);
    assert_eq!(glyph(&ds, "uni660E")["layout_engine"], 0);

    // Named, without --ids: each from the structure that it keeps.
    let r = ok(&ds, &["glyph", "compose", "uni82C1", "uni54C1"]);
    assert_eq!(r["chosen"], 2, "{r}");
    assert_eq!(r["composed"], 1, "{r}");
    assert_eq!(r["unchanged"], 1, "{r}");
    assert_eq!(glyph(&ds, "uni82C1")["components"], laid_out);
    // --all takes every composed character, and only those: the template's
    // own drawings keep no structure.
    let all = ok(&ds, &["--dry-run", "glyph", "compose", "--all"]);
    assert_eq!(all["chosen"], 3, "{all}");
    assert_eq!(all["composed"], 0, "{all}");
    assert_eq!(all["version_updated"], 1, "明 is still unversioned: {all}");
}

#[test]
fn composing_again_says_what_to_give_it() {
    let (_dir, ds) = han_font();
    // A glyph that keeps no structure: the template draws 水 whole.
    let e = fails(&ds, &["glyph", "compose", "uni6C34"]);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("keeps no structure"),
        "{e}"
    );
    assert!(e["hint"].as_str().unwrap().contains("--ids"), "{e}");
    let e = fails(&ds, &["glyph", "compose"]);
    assert_eq!(e["code"], "usage", "{e}");
    assert!(e["hint"].as_str().unwrap().contains("--stale"), "{e}");
    let e = fails(&ds, &["glyph", "compose", "--all", "--operator", "x"]);
    assert_eq!(e["code"], "usage", "{e}");
    assert!(e["hint"].as_str().unwrap().contains("⿱⿳"), "{e}");
    let e = fails(
        &ds,
        &["glyph", "compose", "uni660E", "uni6797", "--ids", "⿰日月"],
    );
    assert_eq!(e["code"], "usage", "{e}");
    assert!(e["hint"].as_str().unwrap().contains("one"), "{e}");
}

/// The layout rule's version moves with what it lays out. A fixed set of
/// characters, composed from the template, gives one digest of the placed
/// parts per version. So a change to the layout code that moves a part
/// raises `LAYOUT_ENGINE`, and `font review` reports every character that
/// an older rule laid out.
#[test]
fn the_layouts_and_their_engine_move_together() {
    // Engine 2 set the inner parts of 国 左 句 边 a pen of white from the
    // bars over or under them, and let the 攵 of 攸 (three in a row) grow
    // taller. The digest moved under engine 2 when cjk-basic took Sea of
    // Love's drawings of 心's bottom form and 口's wide form, which 想 and 品
    // place. Engine 3 reads the room of 左 句 边 from the bar, the wall and
    // the floor of 𠂇 勹 辶, and lets the parts reach the slot's edge on their
    // open sides. The digest moved under engine 3 when cjk-basic took Sea of
    // Love's 氵, whose dots are shorter and set wider apart, which 海 places.
    const PINNED: (u64, &str) = (3, "ca9179e22db5cf17");
    // One or more characters for each way that parts meet: side by side
    // (with a form and without), three in a row, stacked, stacked over a
    // nested pair, enclosed, and wrapped from the upper left, the upper
    // right and the lower left.
    const LAYOUTS: [(&str, &str); 10] = [
        ("uni6D77", "⿰氵每"),
        ("uni660E", "⿰日月"),
        ("uni6538", "⿲亻丨攵"),
        ("uni60F3", "⿱相心"),
        ("uni707E", "⿱宀火"),
        ("uni54C1", "⿱口⿰口口"),
        ("uni56FD", "⿴囗玉"),
        ("uni5DE6", "⿸𠂇工"),
        ("uni53E5", "⿹勹口"),
        ("uni8FB9", "⿺辶力"),
    ];
    let (_dir, ds) = han_font();
    let engine = ok(&ds, &["version"])["layout_engine"].as_u64().unwrap();
    let mut layouts = String::new();
    for (name, ids) in LAYOUTS {
        let r = ok(&ds, &["glyph", "compose", name, "--ids", ids]);
        layouts.push_str(name);
        for part in r["parts"].as_array().unwrap() {
            let t: Vec<f64> = part["transform"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect();
            // Scales in thousandths and offsets in whole units: the
            // platforms' maths libraries differ in the last decimals, and a
            // layout change moves a part by far more.
            layouts.push_str(&format!(
                " {} {} {} [{} {} {} {} {} {}]",
                part["position"],
                part["glyph"],
                part["squeezed"],
                (t[0] * 1000.0).round(),
                (t[1] * 1000.0).round(),
                (t[2] * 1000.0).round(),
                (t[3] * 1000.0).round(),
                t[4].round(),
                t[5].round(),
            ));
        }
        layouts.push('\n');
    }
    let digest = layouts
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let digest = format!("{digest:016x}");
    assert!(
        engine != PINNED.0 || digest == PINNED.1,
        "the composed characters' parts moved: if the layout code changed, raise LAYOUT_ENGINE; if only the template did, re-pin under the same engine (under engine {engine} they now digest to {digest})\n{layouts}"
    );
    assert_eq!(
        (engine, digest.as_str()),
        PINNED,
        "LAYOUT_ENGINE was raised: pin it here with the layouts' new digest"
    );
}
