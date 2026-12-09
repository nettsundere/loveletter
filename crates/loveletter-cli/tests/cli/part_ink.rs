//! CLI blackbox tests: `glyph measure` says how much room each part of a
//! composed character gets. Each part gives its ink box as the glyph draws
//! it, in em and in font units, with the character and slot that its
//! structure gives it. `--against` measures the same character in another
//! face: a loveletter font or a built font file, whose outline loveletter
//! splits into the same parts contour by contour.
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

fn fails(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == false, "{args:?} should fail: {v}");
    v["error"].clone()
}

/// A font of two parts, 厂 and 口, drawn with Han strokes at a pen of 60,
/// and 历 composed from them as ⿸厂口: 口 inside the corner of 厂.
fn corner() -> (tempfile::TempDir, PathBuf) {
    let (dir, ds) = crate::fixtures::font(&["--family", "Room", "--template", "none"], &[]);
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":60,"contrast":0.1}"#,
        ],
    );
    for (name, code, strokes) in [
        (
            "uni5382",
            "U+5382",
            json!([
                { "id": "heng1", "role": "heng", "skeleton": "M 150 760 L 880 760" },
                { "id": "pie1", "role": "pie", "skeleton": "M 150 760 L 150 300 C 140 150 110 40 60 -60" }
            ]),
        ),
        (
            "uni53E3",
            "U+53E3",
            json!([
                { "id": "shu1", "role": "shu", "skeleton": "M 200 650 L 200 100" },
                { "id": "zhe1", "role": "zhe", "skeleton": "M 200 650 L 800 650 L 800 100" },
                { "id": "heng1", "role": "heng", "skeleton": "M 200 140 L 800 140" }
            ]),
        ),
    ] {
        ok(
            &ds,
            &["glyph", "new", name, "--unicode", code, "--advance", "1000"],
        );
        ok(
            &ds,
            &[
                "glyph",
                "set-skeleton",
                name,
                "--strokes",
                &strokes.to_string(),
            ],
        );
    }
    ok(&ds, &["glyph", "compose", "uni5386", "--ids", "⿸厂口"]);
    (dir, ds)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// A box as `[x0, y0, x1, y1]`.
fn corners(ink: &Value) -> [f64; 4] {
    let (x, y) = (f(&ink["x"]), f(&ink["y"]));
    [x, y, x + f(&ink["width"]), y + f(&ink["height"])]
}

#[test]
fn each_part_of_a_composed_character_gives_its_ink_box_and_slot() {
    let (_dir, ds) = corner();
    let measured = ok(&ds, &["glyph", "measure", "uni5386"]);
    let parts = measured["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2, "{measured}");
    let (outer, inner) = (&parts[0], &parts[1]);
    assert_eq!(outer["component"], 0);
    assert_eq!(outer["glyph"], "uni5382");
    assert_eq!(outer["char"], "厂");
    assert_eq!(outer["slot"], "outer");
    assert_eq!(inner["glyph"], "uni53E3");
    assert_eq!(inner["char"], "口");
    assert_eq!(inner["slot"], "inner");
    // The em box is the unit box divided by the units per em (1000 here).
    for part in parts {
        let units = corners(&part["ink_units"]);
        let em = corners(&part["ink"]);
        for (u, e) in units.iter().zip(em) {
            assert!((u / 1000.0 - e).abs() < 0.002, "{part}");
        }
    }
    // 口 sits inside the corner of 厂: right of its stroke down, below its
    // bar. Together the two parts are all the ink that the glyph draws.
    let [ox0, _, ox1, oy1] = corners(&outer["ink_units"]);
    let [ix0, iy0, ix1, iy1] = corners(&inner["ink_units"]);
    assert!(ix0 > ox0 + 60.0 && iy1 < oy1 - 60.0, "{measured}");
    let [_, oy0, _, _] = corners(&outer["ink_units"]);
    let whole = [ox0.min(ix0), oy0.min(iy0), ox1.max(ix1), oy1.max(iy1)];
    for (side, at) in whole.iter().zip(measured["bbox"].as_array().unwrap()) {
        assert!((side - f(at)).abs() < 1.0, "{whole:?}: {measured}");
    }
    // A glyph drawn on its own places no parts and gives none.
    assert!(
        ok(&ds, &["glyph", "measure", "uni53E3"])
            .get("parts")
            .is_none()
    );
    // Several names give the same parts in each row. The table of the whole
    // font leaves them out, because each part is drawn to measure it.
    let rows = ok(&ds, &["glyph", "measure", "uni5386", "uni53E3"]);
    assert_eq!(rows["glyphs"][0]["parts"], measured["parts"], "{rows}");
    let all = ok(&ds, &["glyph", "measure", "--all"]);
    let row = all["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["glyph"] == "uni5386")
        .unwrap();
    assert!(row.get("parts").is_none(), "{row}");
}

#[test]
fn another_face_is_split_into_the_same_parts() {
    let (dir, ds) = corner();
    let mine = ok(&ds, &["glyph", "measure", "uni5386"]);
    // A copy of the font as another loveletter font: its outline splits back
    // into the same two boxes.
    let copy = dir.path().join("copy");
    std::fs::create_dir_all(&copy).unwrap();
    for entry in std::fs::read_dir(ds.parent().unwrap()).unwrap().flatten() {
        let name = entry.file_name();
        if name == "copy" {
            continue;
        }
        copy_tree(&entry.path(), &copy.join(name));
    }
    let against = format!("font:{}", copy.display());
    let measured = ok(&ds, &["glyph", "measure", "uni5386", "--against", &against]);
    assert_eq!(measured["against"]["glyph"], "uni5386", "{measured}");
    assert_eq!(measured["against"]["units_per_em"], 1000.0);
    // The colour numbers stand beside ours, read the same way. The same face
    // in both gives the same numbers.
    let ours = &measured["han"]["ours"];
    let theirs = &measured["han"]["against"];
    assert!(f(&ours["ink"]) > 0.0, "{measured}");
    assert!(
        (f(&theirs["ink"]) - f(&ours["ink"])).abs() < 0.02,
        "{measured}"
    );
    assert!(
        (f(&theirs["white"]) - f(&ours["white"])).abs() < 0.01,
        "{measured}"
    );
    assert_eq!(theirs["boxy"], ours["boxy"], "{measured}");
    for (part, ours) in measured["parts"]
        .as_array()
        .unwrap()
        .iter()
        .zip(mine["parts"].as_array().unwrap())
    {
        let theirs = &part["against"];
        assert!(theirs["why"].is_null(), "{part}");
        assert!(f(&theirs["contours"]) >= 1.0, "{part}");
        for (a, b) in corners(&theirs["ink_units"])
            .iter()
            .zip(corners(&ours["ink_units"]))
        {
            assert!((a - b).abs() < 1.5, "{part} against {ours}");
        }
    }
    // The same face built: its TrueType outline splits the same way.
    let ttf = dir.path().join("Room.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let against = format!("font:{}", ttf.display());
    let built = ok(&ds, &["glyph", "measure", "uni5386", "--against", &against]);
    assert_eq!(built["against"]["face"], 0, "{built}");
    for (part, ours) in built["parts"]
        .as_array()
        .unwrap()
        .iter()
        .zip(mine["parts"].as_array().unwrap())
    {
        for (a, b) in corners(&part["against"]["ink_units"])
            .iter()
            .zip(corners(&ours["ink_units"]))
        {
            assert!((a - b).abs() < 2.5, "{part} against {ours}");
        }
    }
    // Several names: each row gives its own. A glyph that places no parts
    // gives the whole ink there, and says that is all.
    let rows = ok(
        &ds,
        &[
            "glyph",
            "measure",
            "uni5382",
            "uni5386",
            "--against",
            &against,
        ],
    );
    let alone = &rows["glyphs"][0]["against"];
    assert!(
        alone["note"].as_str().unwrap().contains("places no parts"),
        "{rows}"
    );
    assert!(f(&alone["ink"]["width"]) > 0.5, "{rows}");
    assert_eq!(rows["glyphs"][1]["parts"], built["parts"], "{rows}");
    // The refusals are plain and name the next step.
    let missing = fails(
        &ds,
        &[
            "glyph",
            "measure",
            "uni5386",
            "--against",
            "font:/no/such/face.ttf",
        ],
    );
    assert_eq!(missing["code"], "not_found", "{missing}");
    assert!(
        missing["hint"].as_str().unwrap().contains("font:"),
        "{missing}"
    );
    let style = fails(
        &ds,
        &["glyph", "measure", "uni5386", "--against", "style:Bold"],
    );
    assert_eq!(style["code"], "usage", "{style}");
    assert!(
        style["hint"].as_str().unwrap().contains("render rows"),
        "{style}"
    );
}

#[test]
fn the_part_box_is_in_the_schema() {
    let schema = crate::schema();
    let part = &schema["part_ink"];
    for field in ["component", "glyph", "slot", "ink", "ink_units", "against"] {
        assert!(!part["properties"][field].is_null(), "{field}: {part}");
    }
}

fn copy_tree(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            copy_tree(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        std::fs::copy(from, to).unwrap();
    }
}
