//! CLI blackbox tests for what `glyph review` says where two stroke ends
//! meet:
//! - an end that is cut where it lands on another stroke is not held to the
//!   font's rule for ends (`terminal_off_rule`), so the fix of a
//!   `junction_bump` is not a finding of its own;
//! - in a font that ends strokes round, a leg that ends on the baseline
//!   where a descender goes on from it turns round, with no cut end to set
//!   by hand;
//! - a round end that runs a few units past the end of the stroke that it
//!   was drawn to meet is a lump (`stroke_ends_miss`), and its fix moves
//!   the end onto the other one.
//!
//! These tests sit below the UI layer because the findings are read off the
//! glyphs' skeletons and outlines, not off the accessibility tree. The apps
//! list the same findings in their Check window.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use kurbo::BezPath;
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

/// A font fresh from a template, with its letters accepted. Both templates
/// used here end their strokes round.
fn accepted(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The findings that `glyph review` gives `name` under `code`.
fn findings(font: &Path, name: &str, code: &str) -> Vec<Value> {
    ok(font, &["glyph", "review", name])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == code)
        .cloned()
        .collect()
}

/// The strokes JSON that a fix's `glyph set-skeleton … --strokes '…'` carries.
fn strokes_in(fix: &str) -> String {
    let (_, rest) = fix.split_once("--strokes '").expect("a set-skeleton fix");
    let (json, _) = rest
        .split_once('\'')
        .expect("the strokes close with a quote");
    json.to_owned()
}

/// A қ as a person drew it in a monospace font: the stem, arm and leg of к,
/// and a descender that starts `off` units to the right of the leg's end.
fn ka_with_descender(off: f64) -> String {
    let x = 458.92 + off;
    format!(
        r#"[
        {{"id":"stem","role":"stem","skeleton":"M69.58 500 L69.58 0"}},
        {{"id":"arm","role":"arm","skeleton":"M69.58 240 C163.36 262 260.69 330 331.91 420 C361.59 458 391.26 482 424.5 500"}},
        {{"id":"leg","role":"arm","skeleton":"M204.9 300 C305.8 222 391.26 112 458.92 0"}},
        {{"id":"descender","role":"stem","skeleton":"M{x} 0 L{x} -121 C{x} -143 430 -150 409 -150"}}
    ]"#
    )
}

/// The furthest right that the outline of `name` reaches between the
/// heights `low` and `high`.
fn reach_right(font: &Path, name: &str, low: f64, high: f64) -> f64 {
    let mut most = f64::MIN;
    for contour in ok(font, &["glyph", "show", name])["glyph"]["outline"]
        .as_array()
        .unwrap()
    {
        let path = BezPath::from_svg(contour["path"].as_str().unwrap()).unwrap();
        kurbo::flatten(path.iter(), 0.1, |el| {
            if let kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) = el
                && (low..=high).contains(&p.y)
            {
                most = most.max(p.x);
            }
        });
    }
    most
}

#[test]
fn the_fix_of_a_bump_is_not_an_end_off_the_rule() {
    let (_dir, ds) = accepted("cyrillic-basic");
    // The descender starts a unit beside the leg's end, as a hand misses.
    // The leg's end lands on the descender and stands out of it.
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "kadescender-cy",
            "--strokes",
            &ka_with_descender(1.0),
        ],
    );
    let bumps = findings(&ds, "kadescender-cy", "junction_bump");
    let [bump] = &bumps[..] else {
        panic!("one bump where the leg lands: {bumps:?}");
    };
    let message = bump["message"].as_str().unwrap();
    assert!(
        message.contains("where `leg`'s end lands on `descender`"),
        "{message}"
    );
    let fix = bump["fix"].as_str().unwrap();
    let (command, _) = fix.split_once(" (").unwrap();
    assert_eq!(
        command,
        "glyph set-end kadescender-cy --stroke leg --at end --kind butt"
    );
    // The fix, run as it is written, leaves nothing to say about that end:
    // no bump, and no complaint that the end is cut in a font of round ends.
    let args: Vec<&str> = command.split(' ').collect();
    ok(&ds, &args);
    for code in ["junction_bump", "terminal_off_rule"] {
        let left = findings(&ds, "kadescender-cy", code);
        assert!(left.is_empty(), "{code} after the fix: {left:?}");
    }
    // An end in the open is still held to the rule.
    ok(
        &ds,
        &[
            "glyph",
            "set-end",
            "kadescender-cy",
            "--stroke",
            "arm",
            "--at",
            "end",
            "--kind",
            "butt",
        ],
    );
    let off = findings(&ds, "kadescender-cy", "terminal_off_rule");
    let [open] = &off[..] else {
        panic!("the arm's open end is off the rule: {off:?}");
    };
    assert_eq!(
        open["message"],
        "stroke `arm` ends butt while the font ends strokes round"
    );
}

#[test]
fn a_leg_turns_round_into_the_descender_that_goes_on_from_it() {
    let (_dir, ds) = accepted("cyrillic-basic");
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "kadescender-cy",
            "--strokes",
            &ka_with_descender(0.0),
        ],
    );
    // The descender's right edge stands at 458.92 + 39. A leg cut level on
    // the baseline is wider than the descender and stands 5 units out of
    // it. The round turn stays within the descender's edge.
    let reach = reach_right(&ds, "kadescender-cy", -30.0, 2.0);
    assert!(
        reach <= 458.92 + 39.0 + 0.5,
        "the leg's end stands out of the descender, to {reach}"
    );
    for code in ["junction_bump", "terminal_off_rule"] {
        let said = findings(&ds, "kadescender-cy", code);
        assert!(said.is_empty(), "{code}: {said:?}");
    }
    // A stem that stands on the baseline with nothing under it is still cut
    // level there.
    let stem = reach_right(&ds, "kadescender-cy", -40.0, -0.5);
    assert!(
        stem > 400.0,
        "only the descender lies under the line: {stem}"
    );
    let foot = ok(&ds, &["glyph", "show", "ka-cy"])["glyph"]["outline"].to_string();
    assert!(
        !foot.contains(",-") && !foot.contains(" -"),
        "the stem of к dips under the baseline: {foot}"
    );
}

/// The ё and the ә that the Cyrillic template held until 2026-11-24: a bowl
/// and a bar whose ends lie 22 units apart.
const OLD_IO: &str = r#"[
    {"id":"bowl","role":"bowl","skeleton":"M501.827147,228 C512.927147,333.2 444.127147,430.2 341.127147,454.4 C238.227147,478.6 133.327147,422.6 96.327147,323.5 C59.327147,224.5 101.627147,113.4 195.227147,64.2 C272.231867,23.64089 364.126963,35.401148 428.036342,89.068008"},
    {"id":"bar","role":"crossbar","skeleton":"M83.027147,250 L503.027147,250","width":{"kind":"keyframes","keys":[[0.0,0.8],[1.0,0.8]]}},
    {"id":"dot","role":"stem","skeleton":"M178,655 L178,656","start":{"kind":"round"},"end":{"kind":"round"}},
    {"id":"dot2","role":"stem","skeleton":"M408,655 L408,656","start":{"kind":"round"},"end":{"kind":"round"}}
]"#;
const OLD_SCHWA: &str = r#"[
    {"id":"bowl","role":"bowl","skeleton":"M 81.3 272 C 70.2 166.8 139 69.8 242 45.6 C 344.9 21.4 449.8 77.4 486.8 176.5 C 523.8 275.5 481.5 386.6 387.9 435.8 C 310.9 476.4 219 464.6 155.1 410.9","width":{"kind":"pipeline","steps":[{"rule":"bowl"}]}},
    {"id":"bar","role":"crossbar","skeleton":"M 500.1 250 L 80.1 250","width":{"kind":"pipeline","steps":[{"rule":"bar"}]}}
]"#;

#[test]
fn two_ends_that_miss_are_a_lump_and_the_fix_joins_them() {
    let (_dir, ds) = accepted("cyrillic-basic");
    // The template's own ё and ә show nothing.
    for name in ["io-cy", "schwa-cy", "ie-cy"] {
        let said = findings(&ds, name, "stroke_ends_miss");
        assert!(said.is_empty(), "{name}: {said:?}");
    }
    ok(
        &ds,
        &["glyph", "set-components", "io-cy", "--components", "none"],
    );
    for (name, strokes, lump_at, corner) in [
        ("io-cy", OLD_IO, "(498.4, 189.7)", "(503, 250)"),
        ("schwa-cy", OLD_SCHWA, "(84.8, 310.3)", "(80.1, 250)"),
    ] {
        ok(&ds, &["glyph", "set-skeleton", name, "--strokes", strokes]);
        let said = findings(&ds, name, "stroke_ends_miss");
        let [lump] = &said[..] else {
            panic!("{name}: one lump where the bowl runs past the bar: {said:?}");
        };
        assert_eq!(lump["severity"], "low", "{lump}");
        assert_eq!(
            lump["message"].as_str().unwrap(),
            format!(
                "`{name}` shows a lump at {lump_at}: `bowl`'s round start runs 22 units past `bar`'s end (6.6 px at 300 px a em). The two ends lie 22 units apart, so they were drawn to meet, and the round end stands out beside `bar` where the outline should turn a corner"
            )
        );
        let fix = lump["fix"].as_str().unwrap();
        assert!(
            fix.starts_with(&format!("glyph set-skeleton {name} --strokes '"))
                && fix.ends_with(&format!(
                    "(`bowl`'s start moved onto `bar`'s end at {corner}, so the two strokes meet in one point)"
                )),
            "{fix}"
        );
        // The fix is a whole command, and it clears the finding.
        ok(
            &ds,
            &["glyph", "set-skeleton", name, "--strokes", &strokes_in(fix)],
        );
        let left = findings(&ds, name, "stroke_ends_miss");
        assert!(left.is_empty(), "{name} after the fix: {left:?}");
    }
}

#[test]
fn a_bar_that_overhangs_is_not_a_lump() {
    let (_dir, ds) = accepted("latin-basic");
    // The bar of ∏ and the top of a rook run half a pen width past the stems
    // under them, and the top of t stands a long way over its bar. Each is
    // drawn so.
    for name in ["product", "coproduct", "whiterook", "paragraph", "t", "f"] {
        let said = findings(&ds, name, "stroke_ends_miss");
        assert!(said.is_empty(), "{name}: {said:?}");
    }
    // The letters themselves show none. What the templates still hold is in
    // their signs: the stem of ∃ runs 20 units past its bars, and the bar
    // of √ starts 20 units before the end of its rise. The numbers are
    // ceilings: a drawing pass may clear a sign without changing this test,
    // and none may gain a lump.
    let review = ok(&ds, &["font", "review"]);
    let mut lumps: Vec<(String, usize)> = Vec::new();
    for row in review["glyphs"].as_array().unwrap() {
        let count = row["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["code"] == "stroke_ends_miss")
            .count();
        if count > 0 {
            lumps.push((row["glyph"].as_str().unwrap().to_owned(), count));
        }
    }
    // ∃ ∄ √ ∛ ∜ were drawn again on 2026-11-25 and left this list. The
    // four that stay are whole drawings to do again, not ends to move.
    let allowed = ["uni22E6", "uni22E8", "notelement", "uni220C"];
    for (name, _) in &lumps {
        assert!(
            allowed.contains(&name.as_str()),
            "`{name}` shows ends that miss: {lumps:?}"
        );
    }
    let total: usize = lumps.iter().map(|(_, n)| n).sum();
    assert!(total <= 4, "more lumps than the template held: {lumps:?}");
}
