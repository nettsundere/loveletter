//! CLI blackbox tests: what the review reports about fonts fresh from the
//! built-in templates, measured on their outlines. The tests check that:
//!
//! - an italic's accents and dots sit along its slant, both in a slanted
//!   font and in the joined script that leans in its template;
//! - math signs centre on the middle of the figures, and the review names
//!   a sign drawn off that middle together with the move that fixes it;
//! - the Devanagari below form of ra hangs under the baseline, and its
//!   vowel signs over a stem sit where the script puts them;
//! - Arabic dots keep one gap over their letters, and hamzas and maddas
//!   keep one gap from them;
//! - a Bold keeps its marks clear of their letters and of each other;
//! - a joined letter's bowl overshoots without stepping off its entry;
//! - an f's hook is the top of its ligature with an ascender;
//! - the e and Œ show no step, upright or leaning;
//! - a sharp corner of a stroke (z, N, V) keeps its outer edge whole, in
//!   the Regular and in a Bold;
//! - the Han set sets an even grey with few cracks;
//! - kana leave no slivers and no cracks, their voicing marks sit in the
//!   em's corner, ヲ differs from ラ, and ヱ keeps its middle stroke;
//! - Latvian takes the comma below;
//! - the Latin zero has no stroke across it until the `zero` feature adds
//!   one, and the Kannada ಪ and ಸ differ from ವ and ನ by their right arm,
//!   not by a dot;
//! - the Latin template sets the signs and spaces of ordinary text.
//!
//! The apps only draw these glyphs. Measuring their ink needs the outlines
//! that the CLI reports, so these tests live here rather than in the UI
//! scenarios.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use kurbo::{Affine, BezPath, Rect, Shape};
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

/// A font fresh from `template`, with every glyph accepted into it.
fn accepted(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The codes that `glyph review` reports for `glyph`.
fn review_codes(font: &Path, glyph: &str) -> Vec<String> {
    ok(font, &["glyph", "review", glyph])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap().to_owned())
        .collect()
}

/// Every glyph for which `font review` reports a finding of `code`.
fn reviewed_with(font: &Path, code: &str) -> Vec<String> {
    ok(font, &["font", "review"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| {
            g["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == code)
        })
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The glyph's outline, one path per contour.
fn contours(font: &Path, glyph: &str) -> Vec<BezPath> {
    ok(font, &["glyph", "show", glyph])["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| BezPath::from_svg(c["path"].as_str().unwrap()).unwrap())
        .collect()
}

fn ink(paths: &[BezPath]) -> Rect {
    paths
        .iter()
        .map(Shape::bounding_box)
        .reduce(|a, b| a.union(b))
        .unwrap()
}

/// The transform that sets an italic leaning `angle` degrees upright again
/// (in UFO's sign, a negative angle leans right). It is the inverse of the
/// italic's shear about the middle of the x-height.
fn stand_upright(angle: f64, x_height: f64) -> Affine {
    let t = (-angle).to_radians().tan();
    Affine::new([1.0, 0.0, t, 1.0, -t * x_height / 2.0, 0.0]).inverse()
}

/// The contours wholly above `y`: a mark over its letter.
fn above(paths: &[BezPath], y: f64) -> Vec<BezPath> {
    paths
        .iter()
        .filter(|p| p.bounding_box().y0 > y)
        .cloned()
        .collect()
}

/// The middle of a letter's top, as a reader sees it: the middle of the ink
/// within 12 units (0.15 of the pen) of its very top.
fn top_middle(paths: &[BezPath]) -> f64 {
    // Each contour as a closed polygon that follows the curve closely.
    let mut rings: Vec<Vec<kurbo::Point>> = Vec::new();
    for p in paths {
        kurbo::flatten(p.iter(), 0.25, |el| match el {
            kurbo::PathEl::MoveTo(q) => rings.push(vec![q]),
            kurbo::PathEl::LineTo(q) => rings.last_mut().unwrap().push(q),
            _ => {}
        });
    }
    let top = rings.iter().flatten().map(|q| q.y).fold(f64::MIN, f64::max);
    let floor = top - 12.0;
    // The band's ends include the points where the outline crosses into it,
    // as well as the points inside. So a long flat piece counts as wide as
    // it is.
    let band: Vec<f64> = rings
        .iter()
        .flat_map(|ring| {
            let n = ring.len();
            (0..n).flat_map(move |i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                let inside = (a.y >= floor).then_some(a.x);
                let crossing = ((a.y < floor) != (b.y < floor))
                    .then(|| a.x + (floor - a.y) * (b.x - a.x) / (b.y - a.y));
                inside.into_iter().chain(crossing)
            })
        })
        .collect();
    let lo = band.iter().copied().fold(f64::MAX, f64::min);
    let hi = band.iter().copied().fold(f64::MIN, f64::max);
    (lo + hi) / 2.0
}

/// How far to the right of the middle of its letter's top the centre of an
/// accent's ink lies, measured after `stand` sets both upright.
fn accent_off(font: &Path, letter: &str, accented: &str, stand: Affine) -> f64 {
    let base: Vec<BezPath> = contours(font, letter)
        .into_iter()
        .map(|p| stand * p)
        .collect();
    let top = ink(&base).y1;
    let mark: Vec<BezPath> = above(&contours(font, accented), top)
        .into_iter()
        .map(|p| stand * p)
        .collect();
    ink(&mark).center().x - top_middle(&base)
}

#[test]
fn an_italics_accents_sit_along_its_slant_where_the_upright_has_them() {
    let (_up_dir, upright) = accepted("latin-basic");
    let (_it_dir, italic) = accepted("latin-basic");
    ok(&italic, &["font", "set-metrics", "--italic-angle", "-12"]);
    let stand = stand_upright(-12.0, 500.0);
    // Set upright again, each accent is as far from its letter's middle as
    // in the upright font (a grave leans left by design). The accent is
    // lifted along the slant, not straight up. Lifting it straight up left
    // it 17 units behind.
    for (letter, accented) in [
        ("e", "egrave"),
        ("a", "agrave"),
        ("o", "ograve"),
        ("u", "ugrave"),
        ("e", "eacute"),
        ("o", "oacute"),
    ] {
        let up = accent_off(&upright, letter, accented, Affine::IDENTITY);
        let leaning = accent_off(&italic, letter, accented, stand);
        assert!(
            (leaning - up).abs() <= 3.0,
            "{accented}: {leaning} off its letter's middle, upright {up}"
        );
    }
    let off: Vec<String> = reviewed_with(&italic, "mark_off_centre")
        .into_iter()
        .filter(|g| g.ends_with("grave") || g.ends_with("acute"))
        .collect();
    assert_eq!(off, Vec::<String>::new());
}

#[test]
fn the_joined_scripts_italic_seats_its_accents_along_its_slant() {
    // The joined script is the templates' own italic: its letters lean in
    // the template. Set upright, a grave sits as far left of its letter's
    // middle as an acute sits right of it (each leans its own way by
    // design). Neither is lifted straight up; lifting a grave straight up
    // left it 17 units behind the slant.
    let (_dir, ds) = accepted("latin-cursive");
    let metrics = ok(&ds, &["font", "info"])["metrics"].clone();
    let angle = metrics["italic_angle"].as_f64().unwrap();
    assert!(angle < 0.0, "the joined script leans: {metrics}");
    let stand = stand_upright(angle, metrics["x_height"].as_f64().unwrap());
    for letter in ["a", "e", "o", "u"] {
        let grave = accent_off(&ds, letter, &format!("{letter}grave"), stand);
        let acute = accent_off(&ds, letter, &format!("{letter}acute"), stand);
        assert!(
            grave.abs() <= 8.0 && acute.abs() <= 8.0,
            "{letter}: grave {grave}, acute {acute} off the letter's middle"
        );
        assert!(
            (grave + acute).abs() <= 4.0,
            "{letter}: grave {grave} and acute {acute} lean apart unevenly"
        );
    }
    let off: Vec<String> = reviewed_with(&ds, "mark_off_centre")
        .into_iter()
        .filter(|g| !g.contains('.') && (g.ends_with("grave") || g.ends_with("acute")))
        .filter(|g| g.chars().next().is_some_and(char::is_lowercase))
        .collect();
    assert_eq!(off, Vec::<String>::new());
}

#[test]
fn a_dot_drawn_as_a_shape_leans_over_its_stem() {
    let (_dir, ds) = accepted("latin-basic");
    ok(&ds, &["font", "set-metrics", "--italic-angle", "-12"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "i",
            "--strokes",
            r#"[{"id":"stem","role":"stem","skeleton":"M 90 500 L 90 0","start":{"kind":"flat","angle_deg":0},"end":{"kind":"flat","angle_deg":0}}]"#,
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-shapes",
            "i",
            "--shapes",
            r#"[{"kind":"circle","cx":90,"cy":640,"r":40}]"#,
        ],
    );
    // Set upright, the dot is over the stem's middle, as it was drawn.
    let stand = stand_upright(-12.0, 500.0);
    let paths = contours(&ds, "i");
    let dot = ink(&above(&paths, 520.0));
    let stem = ink(&paths
        .iter()
        .filter(|p| p.bounding_box().y1 <= 520.0)
        .map(|p| stand * p.clone())
        .collect::<Vec<_>>());
    let centre = stand * dot.center();
    assert!(
        (centre.x - stem.center().x).abs() < 1.0,
        "{centre:?} over {stem:?}"
    );
    assert!(
        (dot.height() - 80.0).abs() < 0.5,
        "the dot stays round: {dot:?}"
    );
}

#[test]
fn math_signs_centre_on_the_figures_middle() {
    let (_dir, ds) = accepted("latin-basic");
    // The middle of the figures, measured on the figures themselves.
    let mut tops: Vec<f64> = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ]
    .iter()
    .map(|g| ink(&contours(&ds, g)).y1)
    .collect();
    tops.sort_by(f64::total_cmp);
    let middle = tops[tops.len() / 2] / 2.0;
    for sign in ["plus", "equal", "less", "greater"] {
        let centre = ink(&contours(&ds, sign)).center().y;
        assert!(
            (centre - middle).abs() <= 2.0,
            "{sign} centred at {centre}, figures at {middle}"
        );
        assert!(!review_codes(&ds, sign).contains(&"math_off_axis".to_owned()));
    }
}

#[test]
fn a_math_sign_off_the_figures_middle_is_named_with_the_move() {
    let (_dir, ds) = accepted("latin-basic");
    let centre = ink(&contours(&ds, "plus")).center().y;
    // Draw it 105 units low again, where the template once had it.
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "plus",
            "--strokes",
            r#"[{"id":"v","role":"stem","skeleton":"M 280 40 L 280 460"},{"id":"h","role":"crossbar","skeleton":"M 70 250 L 490 250"}]"#,
        ],
    );
    assert!(ink(&contours(&ds, "plus")).center().y < centre - 100.0);
    let findings = ok(&ds, &["glyph", "review", "plus"])["findings"].clone();
    let off = findings
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "math_off_axis")
        .unwrap_or_else(|| panic!("a low plus is named: {findings}"));
    assert!(
        off["fix"].as_str().unwrap().contains("up"),
        "the fix moves it up: {off}"
    );
}

#[test]
fn the_devanagari_below_form_of_ra_hangs_under_the_baseline() {
    let (_dir, ds) = accepted("devanagari-basic");
    let below = ink(&contours(&ds, "ra.below"));
    // It meets the letter it goes under at the baseline, never above it.
    assert!(below.y1 <= 0.5, "{below:?}");
    assert!(below.y0 < -150.0, "{below:?}");
    assert!(!review_codes(&ds, "ra.below").contains(&"below_form_above_baseline".to_owned()));
}

#[test]
fn arabic_dots_keep_one_gap_over_their_letters() {
    let (_dir, ds) = accepted("arabic-basic");
    let gaps: Vec<(&str, f64)> = [
        "teh",
        "teh.init",
        "teh.medi",
        "theh",
        "noon",
        "noon.medi",
        "thal",
        "zain",
        "zain.fina",
        "khah",
        "sheen",
        "ghain",
        "feh",
        "qaf",
        "tehMarbuta",
    ]
    .into_iter()
    .map(|name| {
        // The letter is the largest contour. Its dots are the contours that
        // lie wholly over its top.
        let paths = contours(&ds, name);
        let body = paths
            .iter()
            .max_by(|a, b| a.area().abs().total_cmp(&b.area().abs()))
            .unwrap()
            .bounding_box();
        let dots = ink(&above(&paths, body.y1 - 1.0));
        (name, dots.y0 - body.y1)
    })
    .collect();
    let (lo, hi) = gaps.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (_, g)| {
        (lo.min(*g), hi.max(*g))
    });
    // The gaps agree within two and a half units of the em. A three-dot
    // group, whose dots are a third wider than the pen, sits two units
    // nearer. That is less than a pixel at any size at which text is read.
    assert!(hi - lo <= 2.5, "{gaps:?}");
    // Each letter's own anchor for a mark over it lies clear of the dots.
    for (name, _) in &gaps {
        let shown = ok(&ds, &["glyph", "show", name])["glyph"].clone();
        let top = shown["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "top")
            .unwrap()["y"]
            .as_f64()
            .unwrap();
        let dots = ink(&contours(&ds, name)).y1;
        assert!(
            top > dots + 50.0,
            "{name}: top anchor {top} under dots reaching {dots}"
        );
    }
    assert_eq!(
        reviewed_with(&ds, "mark_unlike_siblings"),
        Vec::<String>::new()
    );
}

#[test]
fn an_f_hook_is_the_top_of_its_ligature_with_an_ascender() {
    let (_dir, ds) = accepted("latin-basic");
    // Within a unit and a half of the f's own top: less than a proof can
    // show.
    let hook_top = ink(&contours(&ds, "f")).y1;
    for ligature in ["f_l", "f_f_l"] {
        assert!(!review_codes(&ds, ligature).contains(&"stroke_pokes_through".to_owned()));
        let top = ink(&contours(&ds, ligature)).y1;
        assert!(
            (top - hook_top).abs() < 1.5,
            "{ligature}: {top} against the f's {hook_top}"
        );
    }
    // The same holds after the ligatures are composed again from the font's
    // own f and its neighbours.
    ok(&ds, &["font", "add-ligatures", "--compose", "f"]);
    for ligature in ["f_l", "f_f_l", "f_b", "f_h", "f_k"] {
        assert!(
            !review_codes(&ds, ligature).contains(&"stroke_pokes_through".to_owned()),
            "{ligature}: {:?}",
            review_codes(&ds, ligature)
        );
        let top = ink(&contours(&ds, ligature)).y1;
        assert!(
            (top - hook_top).abs() < 1.5,
            "{ligature}: {top} against the f's {hook_top}"
        );
    }
}

/// A stroke that turns a sharp corner (z, N, V, <) is thinned only on the
/// inside of the corner, where ink clots. Thinned across its whole width,
/// the outer edge dipped just before the round join and the edge of z read
/// as a wave, which the review reports as `junction_notch`. The glyphs that
/// still show a notch are bounded here; the bound only moves down.
#[test]
fn a_sharp_corner_keeps_its_outer_edge_whole_in_the_regular_and_a_bold() {
    let (_dir, ds) = accepted("latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    for (style, most) in [("Regular", 5), ("Bold", 2)] {
        let notched: Vec<String> = ok(&ds, &["--in-style", style, "font", "review"])["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|g| {
                g["findings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["code"] == "junction_notch")
            })
            .map(|g| g["glyph"].as_str().unwrap().to_owned())
            .collect();
        for corner in ["z", "Z", "N", "V", "v", "w", "A", "M", "less"] {
            assert!(
                !notched.contains(&corner.to_owned()),
                "{style} {corner}: {notched:?}"
            );
        }
        assert!(notched.len() <= most, "{style}: {notched:?}");
    }
}

#[test]
fn e_and_oe_show_no_step_upright_or_leaning() {
    let (_up_dir, upright) = accepted("latin-basic");
    let (_it_dir, italic) = accepted("latin-basic");
    ok(&italic, &["font", "set-metrics", "--italic-angle", "-12"]);
    for font in [&upright, &italic] {
        for glyph in ["e", "ae", "oe", "OE"] {
            assert!(
                !review_codes(font, glyph).contains(&"outline_step".to_owned()),
                "{glyph}: {:?}",
                review_codes(font, glyph)
            );
        }
    }
    // The same holds for the joined script's e, which leans in its template.
    let (_cursive_dir, cursive) = accepted("latin-cursive");
    assert!(!review_codes(&cursive, "e").contains(&"outline_step".to_owned()));
}

#[test]
fn a_fresh_han_set_sets_an_even_grey_and_its_hooks_are_one_contour() {
    let (_dir, ds) = accepted("cjk-basic");
    // Every character's pen now follows its own structure. Crowded
    // characters are drawn thinner and open ones at the style's weight, so
    // the fresh set has clean white between its strokes. `font even` levels
    // the grey further down. The two demands are separate, and the second
    // does not interfere with the first.
    // A narrow position form (礻, 艹) inside a character is drawn at the
    // pen of the character that holds it, and its strokes then stand close.
    // So 犭 itself and the characters built on 礻 and 艹 look crowded. A pen
    // scale per part would open them: a part inside a heavier character
    // would keep a lighter pen. That work is still owed, and it is recorded
    // here, not hidden.
    // The list is the last recorded set of crowded characters, and it is a
    // ceiling. No character outside it may crowd, and a drawing pass may
    // clear one without changing the list.
    // 鬯 and 飞 are drawn as Sea of Love draws them, with every stroke the
    // character has. At the template's pen their strokes stand close too.
    const CROWDED_FORMS: [&str; 7] = [
        "uni72AD", "uni793E", "uni82B1", "uni8425", "uni8572", "uni9B2F", "uni98DE",
    ];
    let only_the_recorded =
        |crowded: &[String]| crowded.iter().all(|g| CROWDED_FORMS.contains(&g.as_str()));
    let crowded = reviewed_with(&ds, "self_crowding");
    assert!(only_the_recorded(&crowded), "{crowded:?}");
    let even = ok(&ds, &["font", "even"]);
    let evened: Vec<String> = even["evened"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect();
    // `font even` names every glyph that it moved. The template fixes the
    // pen scales of this set, so little is left to move: only the characters
    // built on the narrow position forms, which are drawn again for them. A
    // second run changes nothing.
    assert!(evened.len() <= 30, "{even}");
    // After the levelling, nothing is a light or a dark spot.
    assert!(reviewed_with(&ds, "too_light").is_empty());
    assert!(reviewed_with(&ds, "too_dense").is_empty());
    let again = ok(&ds, &["font", "even"]);
    assert!(again["evened"].as_array().unwrap().is_empty(), "{again}");
    // 月's hook is cut across at its corner. The glyph has one body with
    // the stem and two counters, and no wedge beside the hook as a contour
    // of its own.
    assert_eq!(contours(&ds, "uni6708").len(), 3);
    // The set no longer cracks. It had 304 cracks once, then 75, then 9,
    // and none since 甚 啊 哪 够 验 装 规 外 辶 were drawn again from a Hei
    // face's strokes. The crowded characters are among the same narrow
    // forms as before the levelling, because `font even` takes back a pen
    // scale that would open a crack.
    let crowded = reviewed_with(&ds, "self_crowding");
    assert!(only_the_recorded(&crowded), "{crowded:?}");
    // Every face sits in the set's band. A box is a little smaller (国 日),
    // and a part is as wide as a Hei face draws it (艹 弗). Only 丶, a dot,
    // and ⺮, the bamboo top drawn at the height it takes over a character,
    // may be smaller than any character can be.
    let off = reviewed_with(&ds, "face_off");
    assert!(
        off.iter().all(|g| g == "uni4E36" || g == "uni2EAE"),
        "{off:?}"
    );
}

#[test]
fn kana_strokes_leave_no_slivers() {
    // The corners of a brush stroke and the tip of み's loop once left
    // wedges and specks behind as separate contours.
    let (_dir, ds) = accepted("kana-basic");
    assert_eq!(reviewed_with(&ds, "outline_sliver"), Vec::<String>::new());
}

#[test]
fn kana_keep_their_white_and_their_voicing_marks_keep_the_em_corner() {
    let (_dir, ds) = accepted("kana-basic");
    // No two parts of a kana nearly touch. ゛ stands clear of ヂ's bar and
    // of ブ's corner. ク's second stroke starts on its first. ァ ヶ ゃ keep
    // their white at two thirds of the size.
    assert_eq!(reviewed_with(&ds, "self_crowding"), Vec::<String>::new());
    // ゛ sits by the em's upper right corner, the same height over the tall
    // ト as over the low ヘ, and never above the em box.
    let mark_at = |voiced: &str| {
        ok(&ds, &["glyph", "show", voiced])["glyph"]["components"][1]["transform"].clone()
    };
    assert_eq!(mark_at("uni30C9"), mark_at("uni30D9"), "ド and ベ");
    for voiced in ["uni30C9", "uni30D9", "uni30C2", "uni3062", "uni30D7"] {
        let top = ink(&contours(&ds, voiced)).y1;
        assert!(
            top <= 880.5,
            "{voiced} reaches {top}, over the em's top at 880"
        );
    }
}

#[test]
fn wo_is_not_ra_and_we_keeps_its_middle_stroke() {
    let (_dir, ds) = accepted("kana-basic");
    let strokes = |glyph: &str| -> Vec<String> {
        ok(&ds, &["glyph", "show", glyph])["glyph"]["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_owned())
            .collect()
    };
    // ヲ's top bar turns down at its corner into the long falling stroke,
    // with the short bar across the middle; ラ is a bar over フ.
    assert_eq!(strokes("uni30F2"), ["body", "bar"]);
    assert_ne!(contours(&ds, "uni30F2"), contours(&ds, "uni30E9"));
    let wo = ink(&contours(&ds, "uni30F2"));
    let ra = ink(&contours(&ds, "uni30E9"));
    assert!(
        wo.y1 < ra.y1,
        "ヲ's top is its corner, under ラ's bar: {wo:?} {ra:?}"
    );
    // ヱ stands on its middle stroke between the turned top and the base.
    assert_eq!(strokes("uni30F1"), ["top", "stem", "bottom"]);
}

/// The ids of a glyph's strokes.
fn stroke_ids(font: &Path, glyph: &str) -> Vec<String> {
    ok(font, &["glyph", "show", glyph])["glyph"]["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect()
}

/// A year reads as a year: the zero of text is a plain oval, and the stroke
/// across it belongs to the `zero` feature alone.
#[test]
fn the_zero_is_plain_until_the_zero_feature_slashes_it() {
    let (_dir, ds) = accepted("latin-basic");
    assert_eq!(stroke_ids(&ds, "zero"), ["bowl"]);
    assert_eq!(contours(&ds, "zero").len(), 2, "an oval and its counter");
    ok(&ds, &["font", "features", "add", "zero"]);
    assert_eq!(stroke_ids(&ds, "zero.zero"), ["slash"]);
    let slashed = ink(&contours(&ds, "zero.zero"));
    let plain = ink(&contours(&ds, "zero"));
    assert!(
        (slashed.x0 - plain.x0).abs() < 1.0 && (slashed.x1 - plain.x1).abs() < 1.0,
        "the stroke stays inside the oval: {slashed:?} {plain:?}"
    );
}

/// Kannada tells ಪ from ವ and ಸ from ನ by the right arm: it stops under the
/// headstroke where ವ and ನ run into it. No dot marks the letter. The ra
/// under a consonant is a hook, not an arc, and the sign ಿ is a loop close
/// over the headstroke.
#[test]
fn kannada_pa_and_sa_end_their_arm_under_the_headstroke() {
    let (_dir, ds) = accepted("kannada-basic");
    for (open, closed) in [("knd_pa", "knd_va"), ("knd_sa", "knd_na")] {
        assert!(
            !stroke_ids(&ds, open).contains(&"dot".to_owned()),
            "{open} has no dot"
        );
        // The arm and the headstroke are apart, so the letter's ink has one
        // contour more than its twin's outer edge, or one counter fewer.
        assert_ne!(
            contours(&ds, open).len(),
            contours(&ds, closed).len(),
            "{open} and {closed} differ in how their ink joins"
        );
    }
    // The sign ಿ is one loop that curls back from the hook over the
    // headstroke, no higher than a hook's height above it.
    assert_eq!(stroke_ids(&ds, "knd_i_matra"), ["loop"]);
    let sign = ink(&contours(&ds, "knd_i_matra"));
    assert!(
        sign.y1 < 640.0 + 210.0 && sign.x1 < 45.0 && sign.x0 < -250.0,
        "the loop lies to the left of the hook, close over it: {sign:?}"
    );
    assert_eq!(stroke_ids(&ds, "knd_ra.below"), ["hook"]);
    let hook = ink(&contours(&ds, "knd_ra.below"));
    assert!(
        hook.x1 > 350.0 && hook.x0 < -200.0,
        "the hook falls at the right and runs left: {hook:?}"
    );
}

/// Ordinary text needs more than letters: low quotes, a bullet, primes, the
/// no-break space and the hyphens of Unicode. A fresh Latin font sets them.
#[test]
fn the_latin_template_sets_the_signs_and_spaces_of_text() {
    let (_dir, ds) = accepted("latin-basic");
    let text = "„a“ ‚b‘ ‹c› • † ‡ 5‰ 5′ 6″ ™ ↖↗↘↙\u{a0}\u{2002}\u{2003}\u{2007}\u{2008}\u{2009}\u{200a}\u{202f}a\u{2010}b\u{2011}c";
    let set = ok(&ds, &["layout", text]);
    assert_eq!(set["missing"], serde_json::json!([]), "{set}");
    let glyph_of = |c: &str| -> String {
        set["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["char"] == c)
            .map(|g| g["glyph"].as_str().unwrap().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(glyph_of("\u{a0}"), "space");
    assert_eq!(glyph_of("\u{2011}"), "hyphen");
    assert_eq!(glyph_of("\u{2010}"), "hyphen");
    // The two small letters of ™ keep white between them.
    assert!(
        !review_codes(&ds, "trademark").contains(&"self_crowding".to_owned()),
        "™ shows no crack"
    );
}

#[test]
fn latvian_letters_take_the_comma_below_and_a_bold_keeps_them_clear() {
    let (_dir, ds) = accepted("latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    // Latvian sets Ķ Ļ Ņ Ŗ Ģ with a comma below and ģ with a turned comma
    // over it; Turkish ş keeps its cedilla.
    for (letter, mark) in [
        ("Kcedilla", "commaaccentcomb"),
        ("kcedilla", "commaaccentcomb"),
        ("Lcedilla", "commaaccentcomb"),
        ("lcedilla", "commaaccentcomb"),
        ("Ncedilla", "commaaccentcomb"),
        ("ncedilla", "commaaccentcomb"),
        ("Rcedilla", "commaaccentcomb"),
        ("rcedilla", "commaaccentcomb"),
        ("Gcedilla", "commaaccentcomb"),
        ("gcedilla", "commaturnedabovecomb"),
        ("scedilla", "cedillacomb"),
    ] {
        let shown = ok(&ds, &["glyph", "show", letter]);
        assert_eq!(shown["glyph"]["components"][1]["base"], mark, "{shown}");
    }
    // The comma stands clear of the heavier letter, and Œ, $ and € keep
    // their joins flush and their white open in the Bold.
    for glyph in [
        "Kcedilla", "kcedilla", "Ncedilla", "ncedilla", "Rcedilla", "rcedilla", "Lcedilla",
        "lcedilla", "Gcedilla", "gcedilla", "OE", "dollar", "Euro",
    ] {
        let codes: Vec<String> =
            ok(&ds, &["--in-style", "Bold", "glyph", "review", glyph])["findings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["code"].as_str().unwrap().to_owned())
                .collect();
        for code in ["self_crowding", "outline_step", "junction_bump"] {
            assert!(!codes.contains(&code.to_owned()), "Bold {glyph}: {codes:?}");
        }
    }
}

/// The contours of `glyph` in `style`, one path per contour.
fn styled(font: &Path, style: &str, glyph: &str) -> Vec<BezPath> {
    ok(font, &["--in-style", style, "glyph", "show", glyph])["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| BezPath::from_svg(c["path"].as_str().unwrap()).unwrap())
        .collect()
}

#[test]
fn arabic_marks_stand_one_gap_from_their_letters() {
    let (_dir, ds) = accepted("arabic-basic");
    // A hamza or a madda over the letter: the white between the mark and
    // the ink of the letter under it is the same over an alef and over a
    // lam-alef.
    let over: Vec<(&str, f64)> = [
        "alefHamzaAbove",
        "alefMadda",
        "lam_alefHamzaAbove",
        "lam_alefMadda",
        "wawHamzaAbove",
    ]
    .into_iter()
    .map(|name| {
        let paths = contours(&ds, name);
        // The mark is the highest contour. The letter's ink is the ink that
        // lies under it, across the mark's width.
        let mark_path = paths
            .iter()
            .max_by(|a, b| a.bounding_box().y1.total_cmp(&b.bounding_box().y1))
            .unwrap();
        let mark = mark_path.bounding_box();
        // Every point of the letter's ink under the mark counts, whatever
        // contour it lies on: in a lam-alef the lam's round top rises beside
        // the mark on the same contour as the alef under it.
        let mut under = f64::MIN;
        for p in paths.iter().filter(|p| !std::ptr::eq(*p, mark_path)) {
            kurbo::flatten(p.iter(), 0.25, |el| {
                if let kurbo::PathEl::MoveTo(q) | kurbo::PathEl::LineTo(q) = el
                    && q.x >= mark.x0
                    && q.x <= mark.x1
                    && q.y < mark.y0
                {
                    under = under.max(q.y);
                }
            });
        }
        (name, mark.y0 - under)
    })
    .collect();
    let (lo, hi) = over.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (_, g)| {
        (lo.min(*g), hi.max(*g))
    });
    assert!(hi - lo <= 2.0 && lo > 30.0, "{over:?}");
    // The hamza of final ئ stands over the bowl of its yeh, not in it: it
    // clears the lower of the bowl's two rims.
    let paths = contours(&ds, "yehHamzaAbove.fina");
    let mark_path = paths
        .iter()
        .max_by(|a, b| a.bounding_box().y1.total_cmp(&b.bounding_box().y1))
        .unwrap();
    let mark = mark_path.bounding_box();
    let (mut left, mut right) = (f64::MIN, f64::MIN);
    for p in paths.iter().filter(|p| !std::ptr::eq(*p, mark_path)) {
        kurbo::flatten(p.iter(), 0.25, |el| {
            if let kurbo::PathEl::MoveTo(q) | kurbo::PathEl::LineTo(q) = el {
                if q.x < mark.x0 {
                    left = left.max(q.y);
                } else if q.x > mark.x1 {
                    right = right.max(q.y);
                }
            }
        });
    }
    assert!(
        mark.y0 > left.min(right),
        "the hamza of final ئ sinks to {} between rims at {left} and {right}",
        mark.y0
    );
    // The hamza of إ hangs under the alef, clear of it, not on it.
    for name in ["alefHamzaBelow", "lam_alefHamzaBelow"] {
        let paths = contours(&ds, name);
        let mark = paths
            .iter()
            .min_by(|a, b| a.bounding_box().y0.total_cmp(&b.bounding_box().y0))
            .unwrap()
            .bounding_box();
        assert!(
            mark.y1 < -30.0,
            "{name}: the hamza reaches up to {}",
            mark.y1
        );
    }
}

#[test]
fn a_bold_keeps_its_marks_clear_of_their_letters_and_of_each_other() {
    let (_dir, ds) = accepted("latin-basic");
    let regular_dieresis = ink(&styled(&ds, "Regular", "dieresiscomb"));
    ok(&ds, &["font", "add-style", "Bold"]);
    // The dots of ä, the strokes of ˝ and ", the commas of “, a dot under ẹ
    // and the ring of å. A heavier pen once closed the white between them
    // (or the ring's counter) into a crack.
    for glyph in [
        "adieresis",
        "Udieresis",
        "dieresiscomb",
        "ohungarumlaut",
        "quotedbl",
        "quotedblleft",
        "edotbelow",
        "Odotbelow",
        "idotbelow",
        "aring",
        "ringcomb",
        "cdotaccent",
    ] {
        let bold_codes = |glyph: &str| -> Vec<String> {
            ok(&ds, &["--in-style", "Bold", "glyph", "review", glyph])["findings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["code"].as_str().unwrap().to_owned())
                .collect()
        };
        let codes = bold_codes(glyph);
        // Only the findings that the mark adds count. A finding on the
        // letter itself belongs to the letter, not to the mark: for example,
        // the Bold e's tail closing on its bowl, a drawing fault of the
        // letter at this pen. That finding stays whether or not a dot hangs
        // under the letter.
        let shown = ok(&ds, &["--in-style", "Bold", "glyph", "show", glyph])["glyph"].clone();
        let letter = shown["components"][0]["base"].as_str().map(str::to_owned);
        let letter_codes = letter.as_deref().map(bold_codes).unwrap_or_default();
        for code in ["self_crowding", "outline_sliver", "mark_unlike_siblings"] {
            let added = codes.iter().filter(|c| *c == code).count()
                > letter_codes.iter().filter(|c| *c == code).count();
            assert!(
                !added,
                "Bold {glyph}: {codes:?} (its letter: {letter_codes:?})"
            );
        }
    }
    // The heavier dots stand further apart, at the same height over the
    // letter. The mark is spread out, not lowered onto the letter.
    let bold_dieresis = ink(&styled(&ds, "Bold", "dieresiscomb"));
    assert!(bold_dieresis.width() > regular_dieresis.width() + 40.0);
    assert!(
        bold_dieresis.y0 > regular_dieresis.y0 - 30.0,
        "{bold_dieresis:?} against {regular_dieresis:?}"
    );
    // The Regular is drawn as before, because its marks were already clear.
    assert_eq!(
        ink(&styled(&ds, "Regular", "dieresiscomb")),
        regular_dieresis
    );
}

#[test]
fn a_joined_letters_bowl_overshoots_without_stepping_off_its_entry() {
    // The bowl of a joined z overshoots the x-height. When the whole bowl
    // was stretched, it slid off the entry that runs into it and left a
    // step where the two meet.
    let (_dir, ds) = accepted("latin-cursive");
    for glyph in ["z", "z.join_in_low", "zacute", "z.join_in_high"] {
        assert!(
            !review_codes(&ds, glyph).contains(&"outline_step".to_owned()),
            "{glyph}: {:?}",
            review_codes(&ds, glyph)
        );
    }
    // The bowl still reaches past the x-height as a round top should.
    let z = ink(&contours(&ds, "z"));
    assert!(z.y1 > 508.0, "{z:?}");
}

#[test]
fn a_devanagari_vowel_sign_over_its_stem_is_not_off_centre() {
    // ओ औ ऑ carry their sign over आ's right-hand stem, and ऐ over ए's. ई
    // carries its reph at the place that इ marks. The script puts the signs
    // there, so the review does not ask to centre them on the letter's top.
    let (_dir, ds) = accepted("devanagari-basic");
    let off = reviewed_with(&ds, "mark_off_centre");
    for glyph in ["deva_o", "deva_au", "deva_candra_o", "deva_ai", "deva_ii"] {
        assert!(!off.contains(&glyph.to_owned()), "{glyph}: {off:?}");
    }
}

/// The letters of a template set an even grey beside the rest of their set.
/// The lists are the letters that the review names today, and they are a
/// ceiling: a drawing pass may clear one without touching the test, and no
/// other letter may join.
#[test]
fn template_letters_set_an_even_grey() {
    let recorded: [(&str, &[&str]); 4] = [
        ("latin-basic", &["B", "zero"]),
        (
            "cyrillic-basic",
            &["Ve-cy", "ve-cy", "ge-cy", "te-cy", "sha-cy", "gheupturn-cy"],
        ),
        ("greek-basic", &["Beta", "zeta"]),
        ("thai-basic", &[]),
    ];
    for (template, allowed) in recorded {
        let (_dir, ds) = accepted(template);
        let off = reviewed_with(&ds, "colour_off");
        assert!(
            off.iter().all(|g| allowed.contains(&g.as_str())),
            "{template}: {off:?}"
        );
    }
}

/// A letter drawn with a pen of its own far heavier than its set's sets a
/// dark patch, and the review says so with the pen scale that brings it
/// back. A stroke that swells to more than twice the pen for a stretch fills
/// a disc the width of the pen there, and `glyph measure` says where.
#[test]
fn a_heavy_letter_is_named_and_a_swollen_one_is_measured() {
    let (_dir, ds) = accepted("latin-basic");
    ok(
        &ds,
        &[
            "glyph",
            "set-pen",
            "o",
            "--pen",
            r#"{"shape":"ellipse","width":140}"#,
        ],
    );
    let o = ok(&ds, &["glyph", "review", "o"]);
    let dark = o["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "colour_off")
        .unwrap_or_else(|| panic!("{o}"));
    assert_eq!(dark["severity"], "medium");
    assert!(
        dark["message"].as_str().unwrap().contains("dark patch"),
        "{dark}"
    );
    assert!(
        dark["fix"]
            .as_str()
            .unwrap()
            .starts_with("glyph set-pen-scale o --scale 0."),
        "{dark}"
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "l",
            "--strokes",
            r#"[{"id":"stem","role":"stem","skeleton":"M 101 750 L 101 0","width":{"kind":"keyframes","keys":[[0,1],[0.3,1],[0.4,2.6],[0.6,2.6],[0.7,1],[1,1]]}}]"#,
        ],
    );
    let letter = ok(&ds, &["glyph", "measure", "l"])["letter"].clone();
    assert_eq!(letter["set"]["kind"], "lowercase", "{letter}");
    // The swelling runs from y 225 to 525; the darkest disc lies in it.
    assert!(letter["spot"].as_f64().unwrap() > 0.95, "{letter}");
    let at_y = letter["spot_at"][1].as_f64().unwrap();
    assert!((225.0..=525.0).contains(&at_y), "{letter}");
}
