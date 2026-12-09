//! CLI blackbox tests: which pen a glyph is drawn with. Drawing a glyph never
//! copies the style's pen onto it, so a change to that pen reaches every
//! glyph that follows the style. Only a person ever gives a glyph a pen of
//! its own. A heavier style holds back its crowded letters (m, w) at a
//! fraction of its own pen, so changing that pen moves them in step. A
//! glyph's own pen, chosen in one style, reaches the other styles scaled by
//! how heavy each style draws the glyph. A new style drawn at another weight
//! draws its placeholders at that weight too.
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
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A Latin font with every placeholder accepted, as a designer starts one.
fn derived_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

fn glyph(font: &Path, style: &str, name: &str) -> Value {
    ok(font, &["--in-style", style, "glyph", "show", name])["glyph"].clone()
}

fn drawn_width(font: &Path, style: &str, name: &str) -> f64 {
    glyph(font, style, name)["effective_pen"]["width"]
        .as_f64()
        .unwrap()
}

/// Set the style's pen to `width`, and keep everything else as it is.
fn set_style_width(font: &Path, style: &str, width: f64) {
    let mut pen = ok(font, &["--in-style", style, "font", "info"])["style"]["pen"].clone();
    pen["width"] = json!(width);
    ok(
        font,
        &[
            "--in-style",
            style,
            "font",
            "set-style",
            "--pen",
            &pen.to_string(),
        ],
    );
}

fn style_width(font: &Path, style: &str) -> f64 {
    ok(font, &["--in-style", style, "font", "info"])["style"]["pen"]["width"]
        .as_f64()
        .unwrap()
}

fn pen(width: f64) -> String {
    json!({"shape": "ellipse", "width": width, "contrast": 0.1}).to_string()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.25
}

#[test]
fn a_glyph_drawn_by_hand_follows_a_later_change_of_the_font_pen() {
    let (_dir, ds) = derived_font();
    let n = glyph(&ds, "Regular", "n");
    // The designer's drawing now, even where it lands as it was.
    let strokes = n["strokes"].clone();
    let drawn = ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "n",
            "--strokes",
            &strokes.to_string(),
        ],
    )["glyph"]
        .clone();
    assert_eq!(drawn["status"], "designed", "{drawn}");
    assert!(drawn["pen"].is_null(), "drawing pins no pen: {drawn}");

    set_style_width(&ds, "Regular", 120.0);
    let after = glyph(&ds, "Regular", "n");
    assert_eq!(after["effective_pen"]["width"], 120.0, "{after}");
    assert_ne!(after["outline"], drawn["outline"], "the new pen redrew it");
    assert_eq!(after["status"], "designed");

    // A pen that a person chooses belongs to the glyph, even when it equals
    // the style's pen. It survives the next open and the next change of the
    // style.
    let chosen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    ok(
        &ds,
        &["glyph", "set-pen", "n", "--pen", &chosen.to_string()],
    );
    set_style_width(&ds, "Regular", 90.0);
    assert_eq!(drawn_width(&ds, "Regular", "n"), 120.0);
    // Once the pen is cleared, the glyph follows the style again; the drawing
    // stays the designer's.
    let cleared = ok(&ds, &["glyph", "clear-pen", "n"])["glyph"].clone();
    assert_eq!(cleared["status"], "designed", "{cleared}");
    assert_eq!(drawn_width(&ds, "Regular", "n"), 90.0);
}

#[test]
fn a_heavier_style_holds_back_m_and_w_as_a_share_of_its_pen() {
    let (dir, ds) = derived_font();
    let regular = style_width(&ds, "Regular");
    let added = ok(&ds, &["font", "add-style", "Bold", "--weight", "bold"]);
    let held = added["weight"]["held_back"].as_array().unwrap().clone();
    let bold = style_width(&ds, "Bold");
    assert!(bold > regular, "{added}");
    for name in ["m", "w"] {
        let row = held
            .iter()
            .find(|h| h["glyph"] == name)
            .unwrap_or_else(|| panic!("{name} is held back: {added}"));
        let scale = row["pen_scale"].as_f64().unwrap();
        assert!(scale < 1.0, "{row}");
        let g = glyph(&ds, "Bold", name);
        assert!(g["pen"].is_null(), "{name} follows Bold's pen: {g}");
        assert_eq!(g["pen_scale"], row["pen_scale"], "{g}");
        assert!(close(drawn_width(&ds, "Bold", name), bold * scale), "{g}");
    }
    assert!(glyph(&ds, "Bold", "n")["pen_scale"].is_null());

    // Bold's pen grows: m and w follow at the same fraction, and n takes the
    // whole pen.
    set_style_width(&ds, "Bold", bold + 20.0);
    for name in ["m", "w"] {
        let scale = glyph(&ds, "Bold", name)["pen_scale"].as_f64().unwrap();
        let width = drawn_width(&ds, "Bold", name);
        assert!(close(width, (bold + 20.0) * scale), "{name}: {width}");
    }
    assert_eq!(drawn_width(&ds, "Bold", "n"), bold + 20.0);
    // Regular never moved.
    assert_eq!(drawn_width(&ds, "Regular", "m"), regular);

    // An older build would draw such a fraction at the whole pen. So the Bold
    // records that it needs a newer format than the Regular. The Regular has
    // no fraction and stays open to every build. The held-back Ø, ø, Ł and ł
    // of the Bold draw their O, o, L and l at that fraction too: one pen draws
    // a whole glyph, as `effective_pen` documents. An older build would draw
    // those parts at the whole pen and lose the link on save. So the Bold
    // needs the format that keeps such a part drawn at the fraction. As a
    // heavier style, the Bold also narrows its strokes where they crowd, and
    // no build before format 21 reads that rule.
    let format = |lib: &str| -> u64 {
        let key = "<key>com.loveletter.format</key>\n\t<integer>";
        let from = lib.find(key).expect("the format key") + key.len();
        let to = lib[from..].find("</integer>").unwrap() + from;
        lib[from..to].parse().unwrap()
    };
    // The Regular's own format is the family's format. Its history holds the
    // added Bold, a family change that no build before format 14 can read.
    let regular =
        std::fs::read_to_string(dir.path().join("Demo-Regular.ufo").join("lib.plist")).unwrap();
    assert_eq!(
        format(&regular),
        crate::format_number::newest(),
        "{regular}"
    );
    let lib = std::fs::read_to_string(
        std::fs::read_dir(dir.path().join("styles"))
            .unwrap()
            .flatten()
            .find_map(|e| {
                std::fs::read_dir(e.path())
                    .unwrap()
                    .flatten()
                    .find(|u| u.path().extension().is_some_and(|x| x == "ufo"))
            })
            .expect("the Bold's UFO")
            .path()
            .join("lib.plist"),
    )
    .unwrap();
    assert_eq!(format(&lib), crate::format_number::newest(), "{lib}");
    let oslash = ok(&ds, &["--in-style", "Bold", "glyph", "show", "oslash"]);
    assert!(
        oslash["glyph"]["pen_scale"].as_f64().unwrap() < 1.0,
        "{oslash}"
    );
    assert_eq!(oslash["parts"][0]["drawn"], "skeleton", "{oslash}");
}

#[test]
fn a_glyph_pen_set_in_regular_reaches_bold_scaled_and_a_bold_pen_stays_bold() {
    let (_dir, ds) = derived_font();
    ok(&ds, &["font", "add-style", "Bold", "--weight", "bold"]);
    let (regular, bold) = (style_width(&ds, "Regular"), style_width(&ds, "Bold"));

    // o takes Bold's whole pen: its pen from Regular reaches Bold much heavier.
    let set = ok(&ds, &["glyph", "set-pen", "o", "--pen", &pen(100.0)]);
    assert_eq!(set["styles"][0]["carried"], true, "{set}");
    let o = glyph(&ds, "Bold", "o");
    assert!(
        close(o["pen"]["width"].as_f64().unwrap(), 100.0 * bold / regular),
        "{o}"
    );

    // m is held back in Bold: its pen arrives held back by the same fraction.
    let scale = glyph(&ds, "Bold", "m")["pen_scale"].as_f64().unwrap();
    ok(&ds, &["glyph", "set-pen", "m", "--pen", &pen(90.0)]);
    let m = glyph(&ds, "Bold", "m");
    assert!(
        close(
            m["pen"]["width"].as_f64().unwrap(),
            90.0 * bold * scale / regular
        ),
        "{m}"
    );
    // Clearing it in Regular returns m in both styles to the style's pen.
    ok(&ds, &["glyph", "clear-pen", "m"]);
    assert!(glyph(&ds, "Bold", "m")["pen"].is_null());

    // A pen set in Bold belongs to Bold. A change to Bold's pen leaves it
    // alone, and a pen chosen later in Regular does not reach it.
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-pen",
            "n",
            "--pen",
            &pen(150.0),
        ],
    );
    set_style_width(&ds, "Bold", bold + 30.0);
    assert_eq!(drawn_width(&ds, "Bold", "n"), 150.0);
    let set = ok(&ds, &["glyph", "set-pen", "n", "--pen", &pen(70.0)]);
    assert_eq!(set["styles"][0]["carried"], false, "{set}");
    assert_eq!(
        set["styles"][0]["kept"][0]["reason"], "this style gives the glyph a pen of its own",
        "{set}"
    );
    assert_eq!(drawn_width(&ds, "Bold", "n"), 150.0);
    assert_eq!(drawn_width(&ds, "Regular", "n"), 70.0);
}

/// How wide the ink of a glyph's outline is, from its leftmost point to its
/// rightmost.
fn ink_width(glyph: &Value) -> f64 {
    let xs: Vec<f64> = glyph["outline"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            c["path"]
                .as_str()
                .unwrap()
                .split(|ch: char| ch.is_ascii_alphabetic() || ch.is_whitespace())
                .filter_map(|pair| pair.split_once(','))
                .map(|(x, _)| x.parse::<f64>().unwrap())
                .collect::<Vec<_>>()
        })
        .collect();
    let (min, max) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
    max - min
}

#[test]
fn a_fresh_bold_draws_its_placeholders_heavier() {
    // Every glyph of a fresh template font is a placeholder. The template
    // gives each one a copy of the style's pen, so that a later change of
    // that pen leaves the placeholder as the template drew it.
    let (_dir, ds) = crate::fixtures::font(&["--family", "Demo", "--template", "latin-basic"], &[]);
    ok(&ds, &["font", "add-style", "Bold", "--weight", "bold"]);
    let (regular, bold) = (style_width(&ds, "Regular"), style_width(&ds, "Bold"));
    assert!(bold > regular, "{bold} against {regular}");
    // (Not `a`: its bowl follows the weight, so its left side gains less
    // than the pen does. That is the rule's purpose.)
    for name in ["n", "l", "o", "H"] {
        let (r, b) = (glyph(&ds, "Regular", name), glyph(&ds, "Bold", name));
        assert_eq!(b["status"], "placeholder", "{b}");
        let (rw, bw) = (
            r["pen"]["width"].as_f64().unwrap(),
            b["pen"]["width"].as_f64().unwrap(),
        );
        assert!(close(bw, rw * bold / regular), "{name}: {bw} against {rw}");
        // The outline is drawn with that pen: the ink of the Bold is wider by
        // about the gain of the pen.
        let gain = ink_width(&b) - ink_width(&r);
        assert!(gain > (bw - rw) * 0.9, "{name}: the ink grew by {gain}");
    }

    // The Bold's pen is the Regular's carried to the Bold, so a pen chosen
    // later in the Regular reaches the Bold.
    let set = ok(&ds, &["glyph", "set-pen", "o", "--pen", &pen(100.0)]);
    assert_eq!(set["styles"][0]["carried"], true, "{set}");
    let o = glyph(&ds, "Bold", "o");
    assert!(
        close(o["pen"]["width"].as_f64().unwrap(), 100.0 * bold / regular),
        "{o}"
    );
}

#[test]
fn a_font_saved_with_frozen_copies_of_the_pen_reads_them_as_following() {
    let (dir, ds) = derived_font();
    // What a skeleton edit used to leave behind: the style's own pen copied
    // onto the glyph. The font was saved before a glyph's own pen could come
    // only from a person's choice.
    let style_pen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    ok(
        &ds,
        &["glyph", "set-pen", "n", "--pen", &style_pen.to_string()],
    );
    let before = glyph(&ds, "Regular", "n");
    assert!(before["pen"].is_object());
    let lib_path = dir.path().join("Demo-Regular.ufo").join("lib.plist");
    let lib = std::fs::read_to_string(&lib_path).unwrap();
    let old = lib.replacen("<key>own_pens_chosen</key>\n\t\t<true/>", "", 1);
    assert_ne!(old, lib, "the font lib's shape changed; update this test");
    std::fs::write(&lib_path, old).unwrap();

    let read = glyph(&ds, "Regular", "n");
    assert!(read["pen"].is_null(), "the copy follows: {read}");
    assert_eq!(
        read["outline"], before["outline"],
        "nothing draws differently"
    );
    set_style_width(&ds, "Regular", 110.0);
    assert_eq!(drawn_width(&ds, "Regular", "n"), 110.0);
}
