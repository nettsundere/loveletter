//! CLI blackbox tests: Korean Hangul.
//!
//! - `hangul-basic` seeds the jamo: the basic letters are drawn, and the
//!   doubles, compound vowels, finals and compatibility jamo are live parts
//!   of them. It also seeds the forms that ㄱ ㅋ ㅅ ㅈ ㅊ take beside a
//!   vertical vowel.
//! - `font compose --hangul` composes the syllables from their jamo by the
//!   rule that Unicode defines. Each jamo is a live part placed for its
//!   layout. The command is one undo step, and running it again changes
//!   nothing.
//! - Editing a jamo reaches every syllable in the same change.
//! - The syllables stand on the em, and the font builds and shapes them.
//!
//! The CLI is a public surface of its own for agents, so the happy paths,
//! the refusals with a next step and the undo round trip are all here.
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

fn reply(font: &Path, args: &[&str], ocr: Option<&Path>) -> Value {
    let mut cmd = loveletter();
    if let Some(ocr) = ocr {
        cmd.env("LOVELETTER_OCR", ocr);
    }
    let out = cmd.arg("--font").arg(font).args(args).output().unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args, None);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args, None);
    assert!(v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

/// A font seeded from `template`, as `font new` makes it.
fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Ko", "--template", template], &[])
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

fn bases(g: &Value) -> Vec<String> {
    g["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["base"].as_str().unwrap().to_owned())
        .collect()
}

/// The box around the ink of an outline, `(x0, y0, x1, y1)`, read off the
/// numbers of its paths.
fn ink_box(outline: &Value) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for contour in outline.as_array().unwrap() {
        let path = contour["path"].as_str().unwrap();
        let numbers: Vec<f64> = path
            .split(|c: char| c.is_ascii_alphabetic() || c == ',' || c.is_whitespace())
            .filter_map(|t| t.parse().ok())
            .collect();
        for p in numbers.chunks(2).filter(|p| p.len() == 2) {
            b = (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]));
        }
    }
    b
}

/// The seeded jamo: the 19 initials, 21 vowels and 27 finals of the
/// conjoining block, the 51 modern compatibility jamo that text uses, and the
/// 42 archaic compatibility jamo (ㆍ ㆎ ㅿ ㆁ ㆆ ㆀ among them). Every one draws
/// ink and is a full em wide. The compound ones are live parts of the basic
/// letters, and the template is listed with its script.
#[test]
fn the_template_seeds_every_jamo_as_strokes_or_live_parts() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    let templates = ok(&ds, &["template", "list"]);
    let hangul = templates["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "hangul-basic")
        .expect("hangul-basic is listed");
    assert_eq!(hangul["script"], "hangul", "{hangul}");
    let codes = (0x1100..=0x1112)
        .chain(0x1161..=0x1175)
        .chain(0x11A8..=0x11C2)
        .chain(0x3131..=0x3163)
        .chain(0x3165..=0x318E);
    let mut count = 0;
    for code in codes {
        let name = format!("uni{code:04X}");
        let g = glyph(&ds, &name);
        let strokes = g["strokes"].as_array().map_or(0, Vec::len);
        assert!(strokes + bases(&g).len() > 0, "{name} draws nothing: {g}");
        assert!(
            !g["outline"].as_array().unwrap().is_empty(),
            "{name} has no ink"
        );
        assert_eq!(g["advance"].as_f64(), Some(1000.0), "{name}");
        count += 1;
    }
    assert_eq!(count, 19 + 21 + 27 + 51 + 42);
    // ㄲ is two ㄱ; ㅘ is ㅗ and ㅏ; the final ㄴ is the initial placed whole;
    // ㄳ is ㄱ and ㅅ; the compatibility ㅎ is the conjoining one.
    assert_eq!(bases(&glyph(&ds, "uni1101")), ["uni1100", "uni1100"]);
    assert_eq!(bases(&glyph(&ds, "uni116A")), ["uni1169", "uni1161"]);
    assert_eq!(bases(&glyph(&ds, "uni11AB")), ["uni1102"]);
    assert_eq!(bases(&glyph(&ds, "uni11AA")), ["uni1100", "uni1109"]);
    assert_eq!(bases(&glyph(&ds, "uni314E")), ["uni1112"]);
    // The archaic letters are drawn: ㆎ is ㆍ and ㅣ, ㆍ is the dot, ㅿ is the
    // half-ㅅ, and ㆁ is the ㅇ with its stem. The Extended-A/B jamo that the
    // template draws are the parts that the old blocks are composed from.
    assert_eq!(bases(&glyph(&ds, "uni318E")), ["uni318D", "uni1175"]);
    assert_eq!(
        glyph(&ds, "uni318D")["strokes"][0]["role"],
        "dian",
        "{:?}",
        glyph(&ds, "uni318D")
    );
    assert_eq!(
        glyph(&ds, "uni317F")["strokes"][0]["role"],
        "pie",
        "{:?}",
        glyph(&ds, "uni317F")
    );
    assert_eq!(bases(&glyph(&ds, "uniD7C5")), ["uni318D", "uni1161"]);
    assert_eq!(bases(&glyph(&ds, "uniA960")), ["uni1103", "uni1106"]);
    // The forms whose shape a layout changes: the leg of ㄱ sweeps beside a
    // vertical vowel.
    let beside = glyph(&ds, "uni1100.beside");
    assert_eq!(beside["strokes"][0]["role"], "pie", "{beside}");
    // Korean uses the Latin punctuation marks and the plain space.
    assert_eq!(glyph(&ds, "period")["unicodes"], json!(["."]));
    assert!(glyph(&ds, "space")["advance"].as_f64().unwrap() < 500.0);
    // Text uses the archaic letters, and it shapes to their glyphs.
    let shaped = ok(&ds, &["shape", "ㆍㅿㆁㆆㆀㆎ"]);
    let shaped: Vec<&str> = shaped["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(
        shaped,
        [
            "uni318D", "uni317F", "uni3181", "uni3186", "uni3180", "uni318E"
        ]
    );
}

/// `font compose --hangul all` composes every one of the 11,172 modern
/// syllables. `--hangul old` composes the 667 old Hangul blocks (the 29
/// Extended-A leading consonants with the 23 Extended-B vowels). Each block
/// is a glyph named after its jamo, with no code point of its own, and with
/// its vowel and initial placed as live parts. A block on ARAEA-A (ㆍㅏ)
/// takes the dot ㆍ from its vowel. A second run changes nothing.
#[test]
fn composing_makes_every_modern_syllable_and_the_old_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    let before = applied_changes(&ds);

    let all = ok(&ds, &["font", "compose", "--hangul", "all"]);
    assert_eq!(all["set"], "all", "{all}");
    assert_eq!(all["syllables"], 11172, "{all}");
    assert_eq!(all["composed"], 11172, "{all}");
    assert_eq!(all["missing_parts"], 0, "{all}");
    assert_eq!(applied_changes(&ds), before + 1, "one undo step for all");

    let old = ok(&ds, &["font", "compose", "--hangul", "old"]);
    assert_eq!(old["set"], "old", "{old}");
    assert_eq!(old["syllables"], 29 * 23, "{old}");
    assert_eq!(old["composed"], 29 * 23, "{old}");
    assert_eq!(old["missing_parts"], 0, "{old}");

    // An old block has no code point. It is named after its jamo, keeps them
    // as its structure, and is laid out from the Extended-A/B jamo glyphs.
    let block = glyph(&ds, "hangul-A960-D7C5");
    assert_eq!(block["unicodes"], json!([]), "{block}");
    assert_eq!(block["structure"], "\u{A960}\u{D7C5}");
    assert_eq!(bases(&block), ["uniA960", "uniD7C5"], "{block}");
    // The vowel is ㆍ (arae-a) and ㅏ, so the block places arae-a itself.
    assert_eq!(bases(&glyph(&ds, "uniD7C5")), ["uni318D", "uni1161"]);
    assert_eq!(block["status"], "designed", "{block}");
    assert_eq!(block["advance"].as_f64(), Some(1000.0));
    let shown = ok(&ds, &["glyph", "show", "hangul-A960-D7C5"]);
    for part in shown["parts"].as_array().unwrap() {
        assert_eq!(part["drawn"], "skeleton", "{shown}");
    }
    assert!(!block["outline"].as_array().unwrap().is_empty(), "{block}");

    // The same jamo through `glyph compose`, as the apps propose them: the
    // structure of the old block reads back as its jamo.
    let one = ok(
        &ds,
        &[
            "glyph",
            "compose",
            "hangul-A960-D7C5",
            "--ids",
            "\u{A960}\u{D7C5}",
        ],
    );
    assert_eq!(one["status"], "unchanged", "{one}");
    assert_eq!(
        glyph(&ds, "hangul-A960-D7C5")["structure"],
        "\u{A960}\u{D7C5}"
    );

    // Run again: nothing changes.
    let again = ok(&ds, &["font", "compose", "--hangul", "old"]);
    assert_eq!(again["composed"], 0, "{again}");
    assert_eq!(again["unchanged"], 29 * 23, "{again}");

    // A wrong set still gets a reply that names the three sets that exist.
    let e = fails(&ds, &["font", "compose", "--hangul", "most"]);
    assert!(e["hint"].as_str().unwrap().contains("old"), "{e}");
}

/// `font compose --hangul` composes the 2,350 syllables of KS X 1001 in one
/// undo step. 한 is ᄒ, ᅡ and ᆫ placed as live parts, with ᄒ beside the vowel
/// and ᆫ at the foot. Every layout is used. A second run changes nothing, and
/// undo takes every syllable away again.
#[test]
fn composing_makes_the_common_syllables_in_one_step_and_again_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    let before = applied_changes(&ds);
    let r = ok(&ds, &["font", "compose", "--hangul"]);
    assert_eq!(r["set"], "common", "{r}");
    assert_eq!(r["syllables"], 2350, "{r}");
    assert_eq!(r["composed"], 2350, "{r}");
    assert_eq!(r["added"], 2350, "{r}");
    assert_eq!(r["missing_parts"], 0, "{r}");
    let layouts = r["layouts"].as_object().unwrap();
    assert_eq!(layouts.len(), 6, "{r}");
    assert_eq!(
        layouts.values().map(|n| n.as_u64().unwrap()).sum::<u64>(),
        2350
    );
    assert!(r["forms"]["uni1100.beside"].as_u64().unwrap() > 0, "{r}");
    assert_eq!(applied_changes(&ds), before + 1, "one undo step");

    // 한: the initial ᄒ, the vowel ᅡ and the final ᆫ. Each is a live part,
    // squeezed into its slot and drawn from its skeleton with the pen.
    let han = glyph(&ds, "uniD55C");
    assert_eq!(han["unicodes"], json!(["한"]));
    assert_eq!(han["structure"], "\u{1112}\u{1161}\u{11AB}");
    assert_eq!(bases(&han), ["uni1112", "uni1161", "uni11AB"]);
    assert_eq!(han["status"], "designed");
    assert_eq!(han["advance"].as_f64(), Some(1000.0));
    let shown = ok(&ds, &["glyph", "show", "uniD55C"]);
    for part in shown["parts"].as_array().unwrap() {
        assert_eq!(part["drawn"], "skeleton", "{shown}");
    }
    let example = &r["example"];
    assert_eq!(example["layout"], "beside_final", "{example}");
    let parts = example["parts"].as_array().unwrap();
    let role = |r: &str| parts.iter().find(|p| p["role"] == r).unwrap();
    let (h, a, n) = (role("initial"), role("vowel"), role("final"));
    // ᄒ stands left of ᅡ, and both stand above ᆫ.
    let (hx, ax) = (
        h["transform"][4].as_f64().unwrap(),
        a["transform"][4].as_f64().unwrap(),
    );
    assert!(hx < ax, "{example}");
    assert!(n["transform"][5].as_f64().unwrap() < h["transform"][5].as_f64().unwrap());
    // 가 takes the form of ㄱ drawn for a vertical vowel; 고 takes the plain ㄱ.
    assert_eq!(bases(&glyph(&ds, "uniAC00"))[0], "uni1100.beside");
    assert_eq!(bases(&glyph(&ds, "uniACE0"))[0], "uni1100");
    // 과 over a final takes the flatter ㅘ.
    assert_eq!(bases(&glyph(&ds, "uniACFD"))[1], "uni116A.final");

    // Run again: nothing changes, and nothing is recorded.
    let again = ok(&ds, &["font", "compose", "--hangul"]);
    assert_eq!(again["composed"], 0, "{again}");
    assert_eq!(again["unchanged"], 2350, "{again}");
    assert_eq!(applied_changes(&ds), before + 1);

    // One undo takes every syllable away.
    undo_latest(&ds);
    assert!(
        fails(&ds, &["glyph", "show", "uniD55C"])["message"]
            .as_str()
            .unwrap()
            .contains("uniD55C")
    );
}

/// A syllable is live. One edit of the skeleton of ᄒ redraws 한 in the same
/// change, and every syllable that places ᄒ itself, 하 too. They are laid out
/// again for the new shape of ᄒ, and one undo brings both back. A hand edit to
/// a syllable makes it the person's: composing again leaves it alone unless
/// --redraw is given.
#[test]
fn editing_hieut_reaches_han_in_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    ok(&ds, &["font", "compose", "--hangul"]);
    let han = glyph(&ds, "uniD55C");
    let ha = glyph(&ds, "uniD558");
    // 호 takes the wide ㅎ drawn for a level vowel, which is a drawing of its own.
    assert_eq!(bases(&glyph(&ds, "uniD638"))[0], "uni1112.above");
    let changes = applied_changes(&ds);

    // ᄒ without its tick: two strokes, the bar and the ring.
    let hieut = glyph(&ds, "uni1112");
    let strokes: Vec<Value> = hieut["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["role"] != "dian")
        .cloned()
        .collect();
    assert_eq!(strokes.len(), 2, "{hieut}");
    let edited = ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni1112",
            "--strokes",
            &Value::Array(strokes).to_string(),
        ],
    );
    assert_eq!(applied_changes(&ds), changes + 1, "one step: {edited}");
    let han_after = glyph(&ds, "uniD55C");
    assert_ne!(han_after["outline"], han["outline"], "한 did not follow ᄒ");
    assert_eq!(han_after["structure"], han["structure"], "still composed");
    // Without its tick, ᄒ is shorter, so it is laid out again to its slot.
    assert_ne!(
        han_after["components"][0]["transform"],
        han["components"][0]["transform"]
    );
    assert_ne!(glyph(&ds, "uniD558")["outline"], ha["outline"], "하 too");

    undo_latest(&ds);
    assert_eq!(glyph(&ds, "uniD55C")["outline"], han["outline"]);

    // A hand edit makes 한 the person's, and composing again leaves it alone.
    let parts = glyph(&ds, "uniD55C")["components"].to_string();
    ok(
        &ds,
        &["glyph", "set-components", "uniD55C", "--components", &parts],
    );
    assert_eq!(glyph(&ds, "uniD55C")["structure"], Value::Null);
    let again = ok(&ds, &["font", "compose", "--hangul"]);
    assert_eq!(again["drawn_by_hand"], 1, "{again}");
    assert_eq!(again["left"][0]["glyph"], "uniD55C", "{again}");
    assert!(
        again["hint"].as_str().unwrap().contains("--redraw"),
        "{again}"
    );
    let redrawn = ok(&ds, &["font", "compose", "--hangul", "--redraw"]);
    assert_eq!(redrawn["composed"], 1, "{redrawn}");
    assert_eq!(glyph(&ds, "uniD55C")["structure"], han["structure"]);

    // One syllable from its jamo, as the Compose from Structure sheet of the
    // apps proposes them: `glyph compose` takes them as a structure.
    ok(
        &ds,
        &["glyph", "set-components", "uniD55C", "--components", &parts],
    );
    let one = ok(
        &ds,
        &[
            "glyph",
            "compose",
            "uniD55C",
            "--ids",
            "\u{1112}\u{1161}\u{11AB}",
            "--redraw",
        ],
    );
    assert_eq!(one["status"], "composed", "{one}");
    assert_eq!(glyph(&ds, "uniD55C")["structure"], han["structure"]);
    let again = ok(
        &ds,
        &[
            "glyph",
            "compose",
            "uniD55C",
            "--ids",
            "\u{1112}\u{1161}\u{11AB}",
        ],
    );
    assert_eq!(again["status"], "unchanged", "{again}");
}

/// The syllables stand on the em, centred and set solid: spacing leaves them
/// full width, and kerning leaves them out. The font builds, and `shape` maps
/// 한 to its glyph.
#[test]
fn syllables_keep_the_em_and_the_font_builds_and_shapes_them() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    ok(&ds, &["font", "compose", "--hangul"]);
    let spaced = ok(&ds, &["font", "space"]);
    assert!(
        spaced["full_width"]["glyphs"].as_u64().unwrap() >= 2350,
        "{spaced}"
    );
    for name in ["uniD55C", "uniAC00", "uniACFD", "uni1112", "uni314E"] {
        assert_eq!(glyph(&ds, name)["advance"].as_f64(), Some(1000.0), "{name}");
    }
    // The ink of 한 sits inside the em, roughly centred.
    let (x0, _, x1, _) = ink_box(&glyph(&ds, "uniD55C")["outline"]);
    assert!(x0 > 0.0 && x1 < 1000.0, "{x0} {x1}");
    assert!(((x0 + x1) / 2.0 - 500.0).abs() < 60.0, "{x0} {x1}");
    let shaped = ok(&ds, &["shape", "한국어"]);
    let names: Vec<&str> = shaped["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["uniD55C", "uniAD6D", "uniC5B4"], "{shaped}");
    let ttf = dir.path().join("Ko.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    assert!(ttf.is_file());
}

/// A font without the jamo composes nothing, and the reply names the jamo to
/// add. A set that does not exist is refused, and the reply names the two
/// that do.
#[test]
fn composing_without_jamo_names_them_and_a_wrong_set_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let r = ok(&ds, &["font", "compose", "--hangul"]);
    assert_eq!(r["composed"], 0, "{r}");
    assert_eq!(r["missing_parts"], 2350, "{r}");
    let missing: Vec<&str> = r["missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["glyph"].as_str().unwrap())
        .collect();
    assert!(
        missing.contains(&"uni1112") && missing.contains(&"uni1161"),
        "{r}"
    );
    assert!(
        r["hint"]
            .as_str()
            .unwrap()
            .contains("font compose --hangul"),
        "{r}"
    );
    assert_eq!(applied_changes(&ds), 0);

    let e = fails(&ds, &["font", "compose", "--hangul", "most"]);
    assert!(e["hint"].as_str().unwrap().contains("common"), "{e}");
    // Adding the template brings the jamo, and then the syllables compose.
    ok(&ds, &["font", "add-template", "hangul-basic"]);
    let r = ok(&ds, &["font", "compose", "--hangul"]);
    assert_eq!(r["composed"], 2350, "{r}");
}

/// A stand-in for the text recogniser of the platform. It reads every Korean
/// picture as 한국어 and anything else as `minimum`.
#[cfg(unix)]
fn stand_in_reader(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
languages=""
pictures=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) languages="$2"; shift 2 ;;
    --timeout) shift 2 ;;
    *) pictures="$pictures
$1"; shift ;;
  esac
done
case "$languages" in
  ko*) word="한국어" ;;
  *) word="minimum" ;;
esac
IFS='
'
for picture in $pictures; do
  [ -r "$picture" ] || { echo "the file could not be read" >&2; exit 1; }
  printf '{"width":100,"height":20,"lines":[{"text":"%s","box":[0,0,100,20]}]}
' "$word"
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// Korean is read as Korean. The built-in Korean words of a composed font are
/// set and read in ko-KR. The stand-in reads every picture as 한국어, so that
/// word reads as written and the rest read as that word. The Hangul
/// confusables (가거고구, 내네, 왜웨외) are set side by side.
#[cfg(unix)]
#[test]
fn a_hangul_font_is_read_as_korean() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    ok(&ds, &["font", "compose", "--hangul"]);
    let reader = stand_in_reader(dir.path());
    let v = reply(&ds, &["font", "legibility"], Some(&reader));
    assert_eq!(v["ok"], true, "{v}");
    let l = &v["result"];
    assert_eq!(l["languages"], json!(["ko-KR"]), "{l}");
    let misread: Vec<&str> = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert!(!misread.contains(&"한국어"), "{l}");
    assert!(misread.contains(&"대한민국"), "{l}");
    assert!(l["words_tested"].as_u64().unwrap() >= 15, "{l}");
    let sets: Vec<&str> = l["confusables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["characters"].as_str().unwrap())
        .collect();
    for set in ["가거고구", "내네", "왜웨외"] {
        assert!(sets.contains(&set), "{set} is not among {sets:?}");
    }
}

/// North Korean text uses the same jamo. A Hangul font read in ko-KP reads the
/// Korean words as written (the stand-in reads every ko-* picture as 한국어),
/// and the reply states which locale it was read in.
#[cfg(unix)]
#[test]
fn a_hangul_font_is_read_as_north_korean() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    ok(&ds, &["font", "compose", "--hangul"]);
    let reader = stand_in_reader(dir.path());
    let v = reply(
        &ds,
        &["font", "legibility", "--languages", "ko-KP"],
        Some(&reader),
    );
    assert_eq!(v["ok"], true, "{v}");
    let l = &v["result"];
    assert_eq!(l["languages"], json!(["ko-KP"]), "{l}");
    let misread: Vec<&str> = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert!(!misread.contains(&"한국어"), "{l}");
    assert!(l["words_tested"].as_u64().unwrap() >= 15, "{l}");
}
