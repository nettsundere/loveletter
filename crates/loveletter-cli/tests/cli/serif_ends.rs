//! CLI blackbox tests: which stroke ends a font's serif rule leaves alone.
//! - An end that lies on ink takes no serif and no ball: the bowl of б and
//!   of 6 closes on its own stem, and the tail of Q stops in the counter.
//! - A `bare` end stays without a serif, whatever the rule gives its kind.
//! - A stem that stands on the baseline keeps its foot serif when its bowl
//!   closes on the stem just above the foot.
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

/// The pen of the serif font in which the owner saw the three defects.
const PEN: f64 = 108.0;

/// A font of `template` with a serif rule: a bracketed serif under each
/// foot and on each head, and a ball on each curved end.
fn serif_font(dir: &Path, template: &str) -> PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Ends", "--template", template])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.join("Ends.designspace");
    ok(
        &font,
        &[
            "font",
            "set-style",
            "--pen",
            &json!({"shape": "ellipse", "width": PEN, "contrast": 0.58, "angle_deg": 12, "join": "miter"})
                .to_string(),
            "--rules",
            r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.15,"serifs":{"foot":{"kind":"bracketed_serif","reach":0.6,"depth":0.3,"bracket":0.6},"curved":{"kind":"ball","scale":1.35}}}"#,
        ],
    );
    font
}

/// One end of one stroke of `glyph`, as `glyph show` reports it under
/// `terminals`: its terminal, what decided it and the rule's kind of end.
fn end_of(font: &Path, glyph: &str, stroke: &str, at: &str) -> Value {
    let shown = ok(font, &["glyph", "show", glyph]);
    let ends = shown["terminals"].as_array().expect("terminals");
    let of_stroke = ends
        .iter()
        .find(|t| t["stroke"] == stroke)
        .unwrap_or_else(|| panic!("`{glyph}` has no stroke `{stroke}`: {shown}"));
    of_stroke[at].clone()
}

/// The ink box of `glyph`, drawn again: `[left, bottom, right, top]`.
fn ink_box(font: &Path, glyph: &str) -> [f64; 4] {
    ok(font, &["glyph", "derive", glyph]);
    let measured = ok(font, &["glyph", "measure", glyph]);
    let side = |i: usize| measured["bbox"][i].as_f64().expect("bbox");
    [side(0), side(1), side(2), side(3)]
}

#[test]
fn an_end_on_its_own_strokes_ink_takes_no_ball() {
    let dir = tempfile::tempdir().unwrap();
    let font = serif_font(dir.path(), "cyrillic-basic");
    // б is one stroke: the flag, the stem, and the bowl that closes on the
    // stem. The rule took the bowl's end for a curved end in the air and
    // drew a ball inside the bowl.
    let closing = end_of(&font, "be-cy", "body", "end");
    assert_eq!(closing["kind"], "joined", "{closing}");
    assert_eq!(closing["terminal"], json!({"kind": "butt"}), "{closing}");
    // The flag's end is in the air, and keeps its ball.
    let flag = end_of(&font, "be-cy", "body", "start");
    assert_eq!(flag["kind"], "curved", "{flag}");
    assert_eq!(flag["terminal"]["kind"], "ball", "{flag}");
}

#[test]
fn an_end_on_ink_or_in_a_crossed_counter_takes_no_ball() {
    let dir = tempfile::tempdir().unwrap();
    let font = serif_font(dir.path(), "latin-basic");
    // 6 and 9: the bowl closes on the figure's own stem.
    for figure in ["six", "nine"] {
        let closing = end_of(&font, figure, figure, "end");
        assert_eq!(closing["kind"], "joined", "{figure}: {closing}");
        let open = end_of(&font, figure, figure, "start");
        assert_eq!(open["kind"], "curved", "{figure}: {open}");
        assert_eq!(open["terminal"]["kind"], "ball", "{figure}: {open}");
    }
    // e: the bar starts on the bowl that comes round to it.
    assert_eq!(end_of(&font, "e", "bowl", "start")["kind"], "joined");
    // Q: the tail crosses the bowl and stops in the counter. The end
    // outside the bowl is a free curved end.
    let inner = end_of(&font, "Q", "tail", "start");
    assert_eq!(inner["kind"], "joined", "{inner}");
    assert_eq!(inner["terminal"], json!({"kind": "butt"}), "{inner}");
    assert_eq!(end_of(&font, "Q", "tail", "end")["kind"], "curved");
    // A stroke that only curves keeps both balls: c, and s.
    for (glyph, stroke) in [("c", "bowl"), ("s", "spine")] {
        let shown = ok(&font, &["glyph", "show", glyph]);
        let ends = &shown["terminals"][0];
        assert_eq!(ends["start"]["kind"], "curved", "{glyph} {stroke}: {ends}");
        assert_eq!(ends["end"]["kind"], "curved", "{glyph} {stroke}: {ends}");
    }
}

#[test]
fn a_bare_end_stays_without_a_serif_under_the_rule() {
    let dir = tempfile::tempdir().unwrap();
    let font = serif_font(dir.path(), "latin-basic");
    // The rule stands k's diagonal leg on a serif, as it does a stem.
    let ruled = end_of(&font, "k", "leg", "end");
    assert_eq!(ruled["kind"], "foot", "{ruled}");
    assert_eq!(ruled["terminal"]["kind"], "bracketed_serif", "{ruled}");
    let serifed = ink_box(&font, "k");
    // A butt is no choice: the rule still decides the end.
    ok(
        &font,
        &[
            "glyph", "set-end", "k", "--stroke", "leg", "--at", "end", "--kind", "butt",
        ],
    );
    assert_eq!(end_of(&font, "k", "leg", "end")["from"], "rule");
    // A bare end is the stroke's choice, and the rule leaves it alone.
    ok(
        &font,
        &[
            "glyph", "set-end", "k", "--stroke", "leg", "--at", "end", "--kind", "bare",
        ],
    );
    let bare = end_of(&font, "k", "leg", "end");
    assert_eq!(bare["terminal"], json!({"kind": "bare"}), "{bare}");
    assert_eq!(bare["from"], "stroke", "{bare}");
    assert!(bare.get("kind").is_none(), "{bare}");
    // The stem beside it keeps its serif.
    assert_eq!(end_of(&font, "k", "stem", "end")["kind"], "foot");
    // The serif reached 0.6 of the pen past the leg on the right. The bare
    // leg is cut level on the baseline, so nothing hangs under the line.
    let plain = ink_box(&font, "k");
    assert!(
        plain[2] < serifed[2] - 0.5 * PEN,
        "the leg's serif is gone: the ink ended at {} and now ends at {}",
        serifed[2],
        plain[2]
    );
    assert!(
        plain[1] > -1.0,
        "the bare leg stands on the baseline, and its ink reaches {}",
        plain[1]
    );
    // Plain gives the end back to the rule.
    ok(
        &font,
        &[
            "glyph", "set-end", "k", "--stroke", "leg", "--at", "end", "--kind", "plain",
        ],
    );
    assert_eq!(end_of(&font, "k", "leg", "end")["kind"], "foot");
}

#[test]
fn a_bare_end_is_cut_as_a_butt_in_a_font_without_a_rule() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Ends", "--template", "latin-basic"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.path().join("Ends.designspace");
    let before = ink_box(&font, "l");
    ok(
        &font,
        &[
            "glyph", "set-end", "l", "--stroke", "stem", "--at", "start", "--kind", "bare",
        ],
    );
    let shown = ok(&font, &["glyph", "show", "l"]);
    assert_eq!(
        shown["glyph"]["strokes"][0]["start"],
        json!({"kind": "bare"}),
        "the font keeps the end as it was set: {shown}"
    );
    // The template's ends are not butts: the top of l stood above its
    // skeleton, which ends at 750. The bare end is cut there.
    let after = ink_box(&font, "l");
    assert!(
        before[3] > 751.0 && (after[3] - 750.0).abs() < 0.5,
        "the top of l reached {} and the bare top reaches {}",
        before[3],
        after[3]
    );
}

#[test]
fn a_stem_keeps_its_foot_serif_beside_the_end_of_its_bowl() {
    let dir = tempfile::tempdir().unwrap();
    let font = serif_font(dir.path(), "latin-basic");
    // a and d with the tail taken off: the stem runs straight to the
    // baseline, and the bowl closes on the stem above its foot. The bowl
    // passes within reach of the foot on its way, and the rule took the
    // foot for a join.
    ok(
        &font,
        &[
            "glyph",
            "set-skeleton",
            "a",
            "--strokes",
            r#"[{"id":"stem","role":"stem","skeleton":"M 411 500 L 411 0"},{"id":"bowl","role":"bowl","skeleton":"M 411 298 C 361 298 282 270 199 232 C 135 202 77 172 77 128 C 77 60 134 0 219 0 C 314 0 379 24 411 88"}]"#,
        ],
    );
    ok(
        &font,
        &[
            "glyph",
            "set-skeleton",
            "d",
            "--strokes",
            r#"[{"id":"bowl","role":"bowl","skeleton":"M 489 400 C 450 450 370 462 284 462 C 164 462 84 370 84 250 C 84 130 164 40 284 40 C 369 40 439 60 489 100"},{"id":"stem","role":"stem","skeleton":"M 489 750 L 489 0"}]"#,
        ],
    );
    for letter in ["a", "d"] {
        let foot = end_of(&font, letter, "stem", "end");
        assert_eq!(foot["kind"], "foot", "{letter}: {foot}");
        assert_eq!(
            foot["terminal"]["kind"], "bracketed_serif",
            "{letter}: {foot}"
        );
        // The bowl itself ends on the stem, at both ends.
        for at in ["start", "end"] {
            let on_stem = end_of(&font, letter, "bowl", at);
            assert_eq!(on_stem["kind"], "joined", "{letter} {at}: {on_stem}");
        }
    }
    // The serif stands 0.6 of the pen past the stem on the right.
    let right = ink_box(&font, "a")[2];
    assert!(
        right > 411.0 + PEN / 2.0 + 0.5 * PEN,
        "a's foot serif reaches right of the stem: the ink ends at {right}"
    );
    // True joins stay joins: the arch of n leaves the stem, and the stem of
    // T runs into the bar.
    assert_eq!(end_of(&font, "n", "arch", "start")["kind"], "joined");
    assert_eq!(end_of(&font, "n", "stem", "end")["kind"], "foot");
    assert_eq!(end_of(&font, "n", "arch", "end")["kind"], "foot");
    let t = ok(&font, &["glyph", "show", "T"]);
    let stem = t["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["stroke"] == "stem")
        .expect("T has a stem")
        .clone();
    assert!(
        stem["start"]["kind"] == "joined" || stem["end"]["kind"] == "joined",
        "T's stem runs into the bar: {stem}"
    );
    // A bar that leaves a stem's tip squarely makes a corner with it: the
    // stem of E takes no serif there, as before.
    let e = ok(&font, &["glyph", "show", "E"]);
    let stem = e["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["stroke"] == "stem")
        .expect("E has a stem")
        .clone();
    assert_eq!(stem["start"]["kind"], "joined", "{stem}");
    assert_eq!(stem["end"]["kind"], "joined", "{stem}");
}
