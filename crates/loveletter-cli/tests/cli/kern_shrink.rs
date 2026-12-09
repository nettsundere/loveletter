//! CLI blackbox test: small kerns that are kept shrunk.
//!
//! A kern a little under the smallest kept kern is kept in a shrunk form
//! instead of being dropped. A pair that needs slightly less than its
//! neighbour then does not stand unkerned beside it (A·G and A·O beside a
//! tight A·V). The kerning table still does not fill up with small kerns.
//! `kern explain` reports why a small kern was kept.
//!
//! The apps run `kern auto` and show the sentence from `kern explain`. Only
//! this layer can read the numbers and the size of the table.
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

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn new_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number: {v}"))
}

/// The fraction of the smallest kept kern above which a smaller kern
/// between two letters is kept shrunk (the font crate's `SHRINK_FROM`).
const SHRINK_FROM: f64 = 0.7;

#[test]
fn a_kern_just_under_the_smallest_is_kept_shrunk() {
    let (_dir, ds) = new_font("latin-basic");
    // Kern the capitals looser. The round capitals beside A then need a
    // little less than the smallest kept kern, while A·V still needs far
    // more. This is the case of a heavy or loosely spaced face, whose
    // smallest kern is large. (The voice was 0.6 from 2026-10-23, when the
    // template's round capitals came to stand 26 units clear of their
    // advance. It is 0.7 since 2026-11-14: the template's i, l and j stand
    // 16 units looser on each side, the measure reads its unit from the
    // white beside such a stem, and the smallest kept kern went from 31 to
    // 39 units. At 0.7 the round capitals beside A want about 33.)
    ok(&ds, &["kern", "voice", "set", "--capitals", "0.7"]);
    ok(&ds, &["kern", "auto"]);
    let explain = |l: &str, r: &str| ok(&ds, &["kern", "explain", l, r]);

    let av = explain("A", "V");
    let m = &av["measure"];
    assert_eq!(m["decided"], "kerned_as_wanted", "{av}");
    assert!(number(&m["kern"]) <= -number(&m["smallest"]), "{av}");

    for right in ["G", "O", "C"] {
        let pair = explain("A", right);
        let m = &pair["measure"];
        let (wanted, kern, smallest) = (
            number(&m["wanted"]),
            number(&m["kern"]),
            number(&m["smallest"]),
        );
        // The pair needs less than the smallest kept kern, but enough to keep.
        assert!(wanted.abs() < smallest, "{pair}");
        assert!(wanted.abs() >= SHRINK_FROM * smallest, "{pair}");
        assert_eq!(m["decided"], "shrunk_under_deadband", "{pair}");
        // The kern is kept and stays under the smallest kern. It is never
        // larger than the measured kern. It is never further from that
        // value than the fraction that it is shrunk from. A dropped kern
        // would stand a whole smallest kern away.
        assert!(kern < 0.0 && kern > -smallest, "{pair}");
        assert!(kern >= wanted - 2.5, "{pair}");
        assert!(kern - wanted <= SHRINK_FROM * smallest + 2.5, "{pair}");
        // The table holds the value that the measure gives, and the sentence
        // explains why a kern this small was kept.
        assert_eq!(pair["agrees"], true, "{pair}");
        assert_eq!(number(&pair["effective"]), kern, "{pair}");
        let because = pair["because"].as_str().unwrap();
        assert!(
            because.contains("kept shrunk rather than dropped"),
            "{because}"
        );
        assert!(because.contains("the smallest kern kept"), "{because}");
    }

    // The closer the measured kern comes to the smallest kern, the more of
    // it is kept. A slightly looser A·O needs less and keeps less. (G and O
    // share a class, so the test compares the same pair at two voices.)
    let ao = explain("A", "O");
    ok(&ds, &["kern", "voice", "set", "--capitals", "0.65"]);
    let looser = explain("A", "O");
    assert_eq!(
        looser["measure"]["decided"], "shrunk_under_deadband",
        "{looser}"
    );
    assert!(number(&looser["measure"]["wanted"]) > number(&ao["measure"]["wanted"]));
    assert!(number(&looser["measure"]["kern"]) > number(&ao["measure"]["kern"]));

    // Looser still, the kern that A·G needs falls under the fraction that it
    // is shrunk from. The pair is left unkerned, as before, and the reply
    // says so.
    ok(&ds, &["kern", "voice", "set", "--capitals", "0.4"]);
    let ag = explain("A", "G");
    assert_eq!(ag["measure"]["decided"], "under_deadband", "{ag}");
    assert!(ag["measure"]["kern"].is_null(), "{ag}");
    assert_eq!(ag["effective"], 0.0, "{ag}");
    assert!(
        ag["because"]
            .as_str()
            .unwrap()
            .contains("is not kerned: it wants"),
        "{ag}"
    );
}

/// The kerning table stays small. Only pairs of two letters keep a shrunk
/// kern. A mark of punctuation beside a letter follows the smallest-kern
/// rule as before. The small kerns stay a minority of the table.
#[test]
fn a_whole_font_run_does_not_fill_up_with_small_kerns() {
    for (template, most) in [("latin-basic", 2500), ("cyrillic-basic", 2900)] {
        let (_dir, ds) = new_font(template);
        let run = ok(&ds, &["kern", "auto"]);
        let pairs = run["pairs"].as_u64().unwrap();
        // The history of these counts (Latin and Cyrillic):
        // - 1639 and 2141 pairs when every kern under the smallest was dropped;
        // - 1866 and 2370 once the letters' small kerns were kept shrunk
        //   (2026-10-09);
        // - 1864 and 2738 once the open part became the objective and the
        //   near point a floor (2026-10-13), so more Cyrillic pairs read as
        //   open and keep a kern;
        // - 2094 Latin once latin-basic drew Ħ Ĳ Ŀ Ŋ Ŧ and the Latin-1 signs
        //   (2026-10-15), each with its own pairs;
        // - 2178 once the Mathematical Operators block landed (2026-10-19,
        //   247 more glyphs);
        // - 2425 once a stroke with an explicit terminal kept it over the
        //   line rule (2026-10-20).
        assert!(pairs <= most, "{template}: {pairs} pairs");
        let values: Vec<f64> = ok(&ds, &["kern", "list"])["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| number(&p["value"]))
            .collect();
        let tiny = values
            .iter()
            .filter(|v| **v != 0.0 && v.abs() <= 5.0)
            .count();
        assert!(
            tiny * 10 <= values.len(),
            "{template}: {tiny} kerns of 5 units or less in {}",
            values.len()
        );
    }

    // Beside a mark of punctuation, a kern under the smallest is dropped, as
    // before. Fonts leave these small tucks alone.
    let (_dir, ds) = new_font("latin-basic");
    ok(&ds, &["kern", "auto"]);
    // (W·hyphen and c·hyphen since 2026-11-14: with the smallest kept kern
    // at 39, A·hyphen and c·comma want less than letters would keep.)
    for (left, right) in [("W", "hyphen"), ("c", "hyphen")] {
        let pair = ok(&ds, &["kern", "explain", left, right]);
        let m = &pair["measure"];
        let (wanted, smallest) = (number(&m["wanted"]).abs(), number(&m["smallest"]));
        assert!(
            wanted >= SHRINK_FROM * smallest && wanted < smallest,
            "{left}·{right} wants what two letters would keep shrunk: {pair}"
        );
        assert_eq!(m["decided"], "under_deadband", "{left}·{right}: {pair}");
        assert!(m["kern"].is_null(), "{left}·{right}: {pair}");
    }
    // Since 2026-10-14 the period's dot dips under the baseline as the o
    // does, so o·period needs a little more than the smallest kern. Beside a
    // mark of punctuation the pair is still left unkerned.
    let pair = ok(&ds, &["kern", "explain", "o", "period"]);
    assert_eq!(pair["measure"]["decided"], "under_deadband", "{pair}");
    assert!(pair["measure"]["kern"].is_null(), "{pair}");
}
