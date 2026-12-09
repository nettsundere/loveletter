//! CLI blackbox tests: the `kana-basic` template and Japanese reading. A
//! font seeded from it draws every hiragana and katakana with its small
//! form. It builds the voiced forms from the base kana and a placed voicing
//! mark, and keeps every kana on the em (never kerned). The font builds, and
//! the platform's recogniser reads it as Japanese: a font that draws kana is
//! Japanese, kanji included. A stand-in reader checks the measure's own
//! choices. One real reading runs through Apple Vision on macOS, in turn
//! with the other real readings. It is skipped with a message where Vision
//! cannot read at the moment.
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

#[cfg(unix)]
fn ok_read_by(font: &Path, args: &[&str], ocr: &Path) -> Value {
    let v = reply(font, args, Some(ocr));
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A font seeded from `template`, as `font new` makes it.
fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &[
            "--family",
            "Kana",
            "--style",
            "Regular",
            "--template",
            template,
        ],
        &[],
    )
}

/// [`new_font`] with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &[
            "--family",
            "Kana",
            "--style",
            "Regular",
            "--template",
            template,
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

trait PathStr {
    fn path_str(&self) -> &str;
}

impl PathStr for Path {
    fn path_str(&self) -> &str {
        self.to_str().unwrap()
    }
}

/// The box round an outline's ink, as `(x0, y0, x1, y1)`: every point of
/// its paths, control points included.
fn ink_box(outline: &Value) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for contour in outline.as_array().unwrap() {
        let numbers: Vec<f64> = contour["path"]
            .as_str()
            .unwrap()
            .split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace() || c == ',')
            .filter_map(|t| t.parse().ok())
            .collect();
        for pair in numbers.chunks(2) {
            b.0 = b.0.min(pair[0]);
            b.2 = b.2.max(pair[0]);
            b.1 = b.1.min(pair[1]);
            b.3 = b.3.max(pair[1]);
        }
    }
    b
}

/// The glyph name a kana takes: `uni3042` for あ.
fn uni(c: char) -> String {
    format!("uni{:04X}", u32::from(c))
}

/// Every code point the template must cover: the hiragana and katakana
/// blocks' letters, the voicing marks, ー, 々 and the punctuation.
fn wanted() -> Vec<char> {
    let mut all: Vec<char> = (0x3041..=0x3096)
        .chain(0x3099..=0x309E)
        .chain(0x30A1..=0x30FE)
        .filter_map(char::from_u32)
        .collect();
    all.extend("々。、〃「」『』・！？…\u{3000}".chars());
    all
}

/// A stand-in for `loveletter-ocr` that reads every picture as one word of
/// the language it is asked for (ひらがな in Japanese, 中国 in Chinese,
/// minimum otherwise). So the "read" text shows which language each picture
/// was read in.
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
  ja*) word="ひらがな" ;;
  zh*) word="中国" ;;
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

#[test]
fn the_kana_template_seeds_every_kana_with_ink_or_parts_and_builds() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let templates = ok(&ds, &["template", "list"]);
    let kana = templates["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "kana-basic")
        .expect("kana-basic is listed");
    assert_eq!(kana["script"], "kana", "{kana}");
    let list = ok(&ds, &["glyph", "list"]);
    let glyphs = list["glyphs"].as_array().unwrap();
    assert_eq!(glyphs.len(), kana["glyphs"].as_u64().unwrap() as usize);
    let names: Vec<&str> = glyphs.iter().map(|g| g["name"].as_str().unwrap()).collect();
    for c in wanted() {
        assert!(
            names.contains(&uni(c).as_str()),
            "{c} (U+{:04X}) is missing",
            u32::from(c)
        );
    }
    // Every glyph but the ideographic space has ink: its own strokes, or
    // placed parts. A small kana is its full form placed smaller, and a
    // voiced kana is its base and a mark. The parts are glyphs that came before.
    let mut seen: Vec<&str> = Vec::new();
    for name in &names {
        let shown = ok(&ds, &["glyph", "show", name]);
        let glyph = &shown["glyph"];
        let strokes = glyph["strokes"].as_array().map_or(0, Vec::len);
        let components = glyph["components"].as_array().cloned().unwrap_or_default();
        if *name == "uni3000" {
            assert_eq!(strokes + components.len(), 0, "{shown}");
        } else {
            assert!(strokes + components.len() > 0, "{name} draws nothing");
            assert!(
                !glyph["outline"].as_array().unwrap().is_empty(),
                "{name} has no ink"
            );
        }
        for c in &components {
            let base = c["base"].as_str().unwrap();
            assert!(
                seen.contains(&base),
                "{name} places {base} before it exists"
            );
        }
        let advance = glyph["advance"].as_f64().unwrap();
        let is_mark = glyph["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"].as_str().unwrap().starts_with('_'));
        if is_mark {
            assert_eq!(
                advance, 0.0,
                "{name} is a mark: it takes no room of its own"
            );
        } else {
            assert_eq!(advance, 1000.0, "{name} is a full em wide");
        }
        seen.push(name);
    }
    // A small kana is its full form, placed smaller.
    let small = ok(&ds, &["glyph", "show", "uni3083"]);
    let placed = &small["glyph"]["components"][0];
    assert_eq!(placed["base"], "uni3084", "{small}");
    assert!(placed["transform"][0].as_f64().unwrap() < 0.8, "{small}");
    // The font builds.
    let ttf = dir.path().join("Kana.ttf");
    ok(&ds, &["font", "build", "--out", ttf.path_str()]);
    assert!(ttf.is_file());
}

#[test]
fn a_voiced_kana_is_its_base_with_the_dakuten_placed_and_follows_the_base() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let ka = ok(&ds, &["glyph", "show", "uni304B"]);
    let top = ka["glyph"]["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "top")
        .expect("か offers the voicing marks a place");
    let ga = ok(&ds, &["glyph", "show", "uni304C"]);
    let parts = ga["glyph"]["components"].as_array().unwrap();
    assert_eq!(parts.len(), 2, "{ga}");
    assert_eq!(parts[0]["base"], "uni304B", "{ga}");
    assert_eq!(
        parts[0]["transform"],
        json!([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        "{ga}"
    );
    // Each time が is drawn, loveletter places the mark at か's anchor: the
    // mark's `_top` sits on か's `top`. So が's ink reaches past か's at the
    // top right, up to the anchor.
    assert_eq!(parts[1]["base"], "uni3099", "{ga}");
    let (top_x, top_y) = (top["x"].as_f64().unwrap(), top["y"].as_f64().unwrap());
    let ka_ink = ink_box(&ka["glyph"]["outline"]);
    let ga_ink = ink_box(&ga["glyph"]["outline"]);
    assert!(
        ga_ink.2 > ka_ink.2 && ga_ink.3 > ka_ink.3,
        "the mark adds ink at the top right: か {ka_ink:?}, が {ga_ink:?}"
    );
    assert!(
        (ga_ink.2 - top_x).abs() < 150.0 && (ga_ink.3 - top_y).abs() < 150.0,
        "the mark's ink ends near the anchor ({top_x}, {top_y}): {ga_ink:?}"
    );
    assert!(
        ga["glyph"]["strokes"].as_array().is_none_or(Vec::is_empty),
        "{ga}"
    );
    let dakuten = ok(&ds, &["glyph", "show", "uni3099"]);
    assert!(
        dakuten["glyph"]["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "_top"),
        "{dakuten}"
    );
    assert_eq!(dakuten["glyph"]["advance"].as_f64(), Some(0.0), "{dakuten}");
    // が is drawn from か's skeleton: redraw か, and が changes with it.
    let before = ga["glyph"]["outline"].clone();
    let mut strokes = ka["glyph"]["strokes"].clone();
    strokes[1]["skeleton"] = json!("M 420 640 L 420 60");
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni304B",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let after = ok(&ds, &["glyph", "show", "uni304C"])["glyph"]["outline"].clone();
    assert_ne!(before, after, "が follows か");
    assert!(
        after.as_array().unwrap().len() >= 3,
        "か's strokes and the two strokes of the mark: {after}"
    );
}

#[test]
fn kana_keep_the_em_and_are_never_kerned() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "kana-basic");
    let spaced = ok(&ds, &["font", "space"]);
    // Every kana with strokes of its own stands on the em (the small and
    // voiced forms follow the kana they place).
    assert!(
        spaced["full_width"]["glyphs"].as_u64().unwrap() >= 130,
        "{spaced}"
    );
    assert_eq!(
        spaced["full_width"]["advance"].as_f64(),
        Some(1000.0),
        "{spaced}"
    );
    for c in "あいシツンソぬめわねれるろはほがぱゃッ。「ー".chars() {
        let shown = ok(&ds, &["glyph", "show", &uni(c)]);
        assert_eq!(
            shown["glyph"]["advance"].as_f64(),
            Some(1000.0),
            "{c} left the em: {shown}"
        );
    }
    let kerned = ok(&ds, &["kern", "auto"]);
    let left_out = &kerned["left_out"];
    assert_eq!(left_out["policy"], "ideographs", "{kerned}");
    assert!(left_out["glyphs"].as_u64().unwrap() >= 130, "{left_out}");
    let pairs = ok(&ds, &["kern", "list"]);
    let kana_pairs = pairs["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p.to_string().contains("uni30") || p.to_string().contains("uni31"))
        .count();
    assert_eq!(kana_pairs, 0, "{pairs}");
}

/// Japanese is read as Japanese: the kana font's words and characters are
/// all read in ja-JP. The stand-in reads every Japanese picture as ひらがな,
/// so that word reads as written and the rest read as ひらがな. The kana
/// confusables (シ ツ, ン ソ, ぬ め, わ ね れ, る ろ) are set side by side. A
/// Han font with kana added is Japanese too: its ideographs are read as
/// kanji, not as Chinese.
#[cfg(unix)]
#[test]
fn a_font_with_kana_is_read_as_japanese() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let reader = stand_in_reader(dir.path());
    let l = ok_read_by(
        &ds,
        &["font", "legibility", "--words", "ひらがな", "カタカナ"],
        &reader,
    );
    assert_eq!(l["languages"], json!(["ja-JP"]), "{l}");
    let misread: Vec<&str> = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert!(!misread.contains(&"ひらがな"), "{l}");
    assert!(misread.contains(&"カタカナ"), "{l}");
    assert!(l["words_tested"].as_u64().unwrap() >= 10, "{l}");
    // Every full-size kana is read alone; the small forms are not.
    let characters = &l["characters"];
    let tested = characters["characters_tested"].as_u64().unwrap();
    assert!((80..=200).contains(&tested), "{characters}");
    let sets: Vec<&str> = l["confusables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["characters"].as_str().unwrap())
        .collect();
    for set in ["シツ", "ンソ", "ぬめ", "わねれ", "るろ", "はほ"] {
        assert!(sets.contains(&set), "{set} is not among {sets:?}");
    }
    assert!(!sets.contains(&"土士"), "{sets:?}");

    // A Han font that gains kana is Japanese: the CLI asks the reader for
    // ja-JP for its ideographs too, and never for zh-Hans.
    let han = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(han.path().path_str())
        .args(["--family", "Han", "--template", "cjk-basic"])
        .assert()
        .success();
    let han_ds = han.path().join("Han.designspace");
    let chinese = ok_read_by(&han_ds, &["font", "legibility", "--words", "中国"], &reader);
    assert_eq!(chinese["languages"], json!(["zh-Hans"]), "{chinese}");
    let added = ok(&han_ds, &["font", "add-template", "kana-basic"]);
    assert!(added["added"].as_array().unwrap().len() >= 180, "{added}");
    let japanese = ok_read_by(&han_ds, &["font", "legibility", "--words", "中国"], &reader);
    assert_eq!(japanese["languages"], json!(["ja-JP"]), "{japanese}");
    let read_as = |word: &str| -> Option<String> {
        japanese["misread"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["word"] == word)
            .map(|m| m["read"].as_str().unwrap().to_owned())
    };
    assert_eq!(read_as("中国").as_deref(), Some("ひらがな"), "{japanese}");
    assert_eq!(read_as("ひらがな"), None, "{japanese}");
}

/// Apple Vision reads the template's kana as Japanese. ひらがな set in the
/// font reads as written, and most words are read. Of the kana alone, at
/// least two in five are read (one reading each, in an order that no word
/// has, where Vision drops a line now and then). The CLI asks the reader
/// for ja-JP.
#[cfg(target_os = "macos")]
#[test]
fn vision_reads_the_kana_font_as_japanese() {
    let _turn = crate::legibility::VISION
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "kana-basic");
    let v = reply(
        &ds,
        &["font", "legibility", "--words", "ひらがな", "カタカナ"],
        None,
    );
    if crate::legibility::reader_away(&v) {
        return;
    }
    assert_eq!(v["ok"], true, "{v}");
    let l = &v["result"];
    assert!(
        l["languages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "ja-JP"),
        "{l}"
    );
    let misread: Vec<&str> = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    assert!(!misread.contains(&"ひらがな"), "{l}");
    let characters = &l["characters"];
    assert!(
        characters["characters_tested"].as_u64().unwrap() >= 80,
        "{characters}"
    );
    assert!(characters["score"].as_f64().unwrap() >= 0.4, "{characters}");
    assert!(l["score"].as_f64().unwrap() >= 0.5, "{l}");
}
