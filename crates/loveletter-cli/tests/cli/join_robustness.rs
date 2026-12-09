//! CLI blackbox tests: joins that hold when the drawing is a little off.
//! An exit a few units off its plug still joins in the built font, because
//! the built `curs` groups anchors by level band and snaps them. An entry
//! drawn with a pointed pen keeps its ink on the plug. Two flat-cut strokes
//! that meet at an apex do not pinch. An apex is a setting (round, flat,
//! pointed, the pen's) of one glyph or of the whole style, and the
//! display-size review names it with the command that sets it. The tests sit
//! below the UI layer because a shaper and a measurement produce the
//! positions in the built font and the shape of the outline near a joint;
//! the accessibility tree does not show them.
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
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

/// [`new_font`] with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn anchor(glyph: &Value, name: &str) -> (f64, f64) {
    let a = glyph["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("{} has no {name} anchor", glyph["name"]))
        .clone();
    (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap())
}

/// Every contour of a glyph's outline as a polyline, with curves sampled finely.
fn rings(glyph: &Value) -> Vec<Vec<(f64, f64)>> {
    let mut out = Vec::new();
    for contour in glyph["outline"].as_array().unwrap() {
        let d = contour["path"].as_str().unwrap();
        let mut tokens: Vec<String> = Vec::new();
        let mut number = String::new();
        for c in d.chars() {
            if c.is_ascii_alphabetic() || c == ',' || c.is_whitespace() {
                if !number.is_empty() {
                    tokens.push(std::mem::take(&mut number));
                }
                if c.is_ascii_alphabetic() {
                    tokens.push(c.to_string());
                }
            } else {
                number.push(c);
            }
        }
        if !number.is_empty() {
            tokens.push(number);
        }
        let mut i = 0;
        let mut cmd = 'M';
        let mut at = (0.0, 0.0);
        let mut ring: Vec<(f64, f64)> = Vec::new();
        let num = |i: &mut usize| -> f64 {
            let v = tokens[*i].parse::<f64>().unwrap();
            *i += 1;
            v
        };
        while i < tokens.len() {
            if let Some(c) = tokens[i].chars().next().filter(char::is_ascii_alphabetic) {
                cmd = c;
                i += 1;
                if c == 'Z' || c == 'z' {
                    if ring.len() > 2 {
                        out.push(std::mem::take(&mut ring));
                    }
                    continue;
                }
            }
            match cmd {
                'M' => {
                    if ring.len() > 2 {
                        out.push(std::mem::take(&mut ring));
                    }
                    at = (num(&mut i), num(&mut i));
                    ring = vec![at];
                    cmd = 'L';
                }
                'L' => {
                    at = (num(&mut i), num(&mut i));
                    ring.push(at);
                }
                'Q' => {
                    let c = (num(&mut i), num(&mut i));
                    let p = (num(&mut i), num(&mut i));
                    for k in 1..=32 {
                        let t = f64::from(k) / 32.0;
                        let u = 1.0 - t;
                        ring.push((
                            u * u * at.0 + 2.0 * u * t * c.0 + t * t * p.0,
                            u * u * at.1 + 2.0 * u * t * c.1 + t * t * p.1,
                        ));
                    }
                    at = p;
                }
                'C' => {
                    let c1 = (num(&mut i), num(&mut i));
                    let c2 = (num(&mut i), num(&mut i));
                    let p = (num(&mut i), num(&mut i));
                    for k in 1..=32 {
                        let t = f64::from(k) / 32.0;
                        let u = 1.0 - t;
                        let f = |a: f64, b: f64, c: f64, d: f64| {
                            u * u * u * a
                                + 3.0 * u * u * t * b
                                + 3.0 * u * t * t * c
                                + t * t * t * d
                        };
                        ring.push((f(at.0, c1.0, c2.0, p.0), f(at.1, c1.1, c2.1, p.1)));
                    }
                    at = p;
                }
                other => panic!("unexpected path command {other} in {d}"),
            }
        }
        if ring.len() > 2 {
            out.push(ring);
        }
    }
    out
}

/// Where the outline crosses the level line `y`, left to right.
fn crossings(glyph: &Value, y: f64) -> Vec<f64> {
    let mut xs = Vec::new();
    for ring in rings(glyph) {
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            if (a.1 - y) * (b.1 - y) < 0.0 {
                xs.push(a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1));
            }
        }
    }
    xs.sort_by(f64::total_cmp);
    xs
}

/// How far `p` lies from the outline's ink: 0 inside it.
fn ink_misses(glyph: &Value, p: (f64, f64)) -> f64 {
    let rings = rings(glyph);
    let mut winding = 0;
    let mut nearest = f64::INFINITY;
    for ring in &rings {
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            if (a.1 <= p.1) != (b.1 <= p.1) {
                let x = a.0 + (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1);
                if x > p.0 {
                    winding += if b.1 > a.1 { 1 } else { -1 };
                }
            }
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (qx, qy) = (a.0 + dx * t, a.1 + dy * t);
            nearest = nearest.min(((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt());
        }
    }
    if winding != 0 { 0.0 } else { nearest }
}

fn top(glyph: &Value) -> f64 {
    rings(glyph)
        .iter()
        .flatten()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn an_exit_a_few_units_off_its_plug_still_joins_in_the_built_font() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    // The leaving form of u, with its exit moved 4 units up and 12 in, like a
    // letter whose exit ink is drawn a little high and short.
    let form = ok(&ds, &["glyph", "show", "u.join_out"])["glyph"].clone();
    let (x, y) = anchor(&form, "exit");
    let moved = serde_json::json!([{ "name": "exit", "x": x - 12.0, "y": y + 4.0 }]);
    ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "u.join_out",
            "--anchors",
            &moved.to_string(),
        ],
    );
    let entry = anchor(&ok(&ds, &["glyph", "show", "n"])["glyph"], "entry");

    let shaped = ok(&ds, &["shape", "unu"])["glyphs"].clone();
    let glyphs = shaped.as_array().unwrap();
    assert_eq!(glyphs[0]["glyph"], "u.join_out", "{shaped}");
    assert_eq!(glyphs[1]["glyph"], "n", "{shaped}");
    // Attached: the first letter advances to its exit, the shaper pulls the
    // second back onto it, and the 4 units lift nothing.
    let exit_x = (x - 12.0).round();
    assert_eq!(glyphs[0]["x_advance"].as_f64().unwrap(), exit_x, "{shaped}");
    let n_origin =
        glyphs[0]["x_advance"].as_f64().unwrap() + glyphs[1]["x_offset"].as_f64().unwrap();
    assert_eq!(
        n_origin + entry.0.round(),
        exit_x,
        "the exit and the entry meet: {shaped}"
    );
    for g in glyphs {
        assert_eq!(
            g["y_offset"].as_f64().unwrap(),
            0.0,
            "no letter is lifted: {shaped}"
        );
    }
    // The layout sets the pair the same way.
    let laid = ok(&ds, &["layout", "unu"])["glyphs"].clone();
    let lx = laid[1]["x"].as_f64().unwrap();
    assert!(
        (lx - n_origin).abs() <= 1.0,
        "layout {lx} vs shaped {n_origin}: {laid}"
    );
}

#[test]
fn a_pointed_pen_entry_keeps_its_ink_on_the_plug() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"pointed","width":85.0,"hairline":0.3,"shade":0.5}"#,
        ],
    );
    // A t drawn with a lead-in of its own and a bar, as Lords Connected
    // draws it. It enters high, and its entry is a bridge that starts level:
    // a hairline of a pointed pen, cut flat.
    let strokes = r#"[
        {"id":"entry","role":"stem","skeleton":"M -5.14 23.87 C 151.26 210.17 79.4 402.1 130 640","start":{"kind":"butt"}},
        {"id":"stem","role":"stem","skeleton":"M 130 640 C 130 468.4 130 371.6 130 200","start":{"kind":"round"},"end":{"kind":"round"}},
        {"id":"bar","role":"crossbar","skeleton":"M 55 450 C 121.3 453.5 158.7 456.5 225 460","start":{"kind":"round"},"end":{"kind":"round"}},
        {"id":"foot","role":"stem","skeleton":"M 130 250 C 130 211 130 189 130 150 C 130 89.1 189.95 -17.67 235.15 36.13","start":{"kind":"round"},"end":{"kind":"round"}}
    ]"#;
    ok(&ds, &["glyph", "set-skeleton", "t", "--strokes", strokes]);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    for form in ["t.join_in_high", "t.join_in_high_out"] {
        let glyph = ok(&ds, &["glyph", "show", form])["glyph"].clone();
        let plug = anchor(&glyph, "entry");
        let missed = ink_misses(&glyph, plug);
        assert!(
            missed <= 0.5,
            "{form}: the entry ink stops {missed} units short of its plug {plug:?}"
        );
    }
}

#[test]
fn two_flat_cut_strokes_meeting_at_an_apex_do_not_pinch() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-basic");
    // Л as two legs that meet at the apex, each a single line cut level at
    // the top. Neftyanochka draws its flat-topped л and д in this shape.
    let legs = r#"[
        {"id":"left","role":"arm","skeleton":"M 40 0 L 240 500","start":{"kind":"flat","angle_deg":0},"end":{"kind":"flat","angle_deg":0}},
        {"id":"right","role":"arm","skeleton":"M 440 0 L 240 500","start":{"kind":"flat","angle_deg":0},"end":{"kind":"flat","angle_deg":0}}
    ]"#;
    ok(&ds, &["glyph", "set-skeleton", "el-cy", "--strokes", legs]);
    let glyph = ok(&ds, &["glyph", "show", "el-cy"])["glyph"].clone();
    // The outer edges run straight up to the flat top: measure them low on
    // the legs and extend them upward.
    let left_at = |y: f64| crossings(&glyph, y)[0];
    let right_at = |y: f64| *crossings(&glyph, y).last().unwrap();
    let (l1, l2) = (left_at(100.0), left_at(300.0));
    let (r1, r2) = (right_at(100.0), right_at(300.0));
    for y in [440.0, 480.0, 495.0] {
        let want_left = l1 + (l2 - l1) * (y - 100.0) / 200.0;
        let want_right = r1 + (r2 - r1) * (y - 100.0) / 200.0;
        assert!(
            (left_at(y) - want_left).abs() <= 0.5 && (right_at(y) - want_right).abs() <= 0.5,
            "at {y} the legs pinch: {:?} where straight edges run at {want_left}, {want_right}",
            crossings(&glyph, y)
        );
    }
    // And the top stays flat, at the height that the legs are cut at.
    assert!((top(&glyph) - 500.0).abs() <= 0.5, "top at {}", top(&glyph));
}

#[test]
fn an_apex_is_a_style_setting_and_the_legs_run_straight_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let a = r#"[
        {"id":"legs","role":"arm","skeleton":"M 60 0 L 300 660 L 540 0","start":{"kind":"flat","angle_deg":0},"end":{"kind":"flat","angle_deg":0}},
        {"id":"bar","role":"crossbar","skeleton":"M 170 250 L 430 250"}
    ]"#;
    ok(&ds, &["glyph", "set-skeleton", "A", "--strokes", a]);
    // The joint thins only on its inner side, where ink would clot, so the
    // legs run straight up to the point: the display-size review finds no
    // dent there.
    let review = ok(&ds, &["glyph", "review", "A"]);
    assert!(
        !review["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"].as_str().unwrap().starts_with("junction_")),
        "{review}"
    );
    let mut rules = ok(&ds, &["font", "info"])["style"]["rules"].clone();

    // Each kind of apex, as a setting: flat cuts at the point, round rounds
    // over it, and pointed extends the edges to a point above it.
    let mut tops = Vec::new();
    for kind in ["flat", "round", "pointed"] {
        rules["apex"] = Value::from(kind);
        ok(&ds, &["font", "set-style", "--rules", &rules.to_string()]);
        let info = ok(&ds, &["font", "info"]);
        assert_eq!(info["style"]["rules"]["apex"], kind);
        let glyph = ok(&ds, &["glyph", "show", "A"])["glyph"].clone();
        tops.push(top(&glyph));
        // The legs run straight up to the apex: the review finds no dent.
        let review = ok(&ds, &["glyph", "review", "A"]);
        assert!(
            !review["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"].as_str().unwrap().starts_with("junction_")),
            "{kind}: {review}"
        );
    }
    assert!((tops[0] - 660.0).abs() <= 0.5, "flat top at {}", tops[0]);
    assert!(
        tops[1] > 680.0 && tops[1] < 710.0,
        "round top at {}",
        tops[1]
    );
    assert!(tops[2] > 740.0, "pointed top at {}", tops[2]);
}

#[test]
fn a_glyph_draws_its_apexes_its_own_way_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let a = r#"[
        {"id":"legs","role":"arm","skeleton":"M 60 0 L 300 660 L 540 0","start":{"kind":"flat","angle_deg":0},"end":{"kind":"flat","angle_deg":0}},
        {"id":"bar","role":"crossbar","skeleton":"M 170 250 L 430 250"}
    ]"#;
    ok(&ds, &["glyph", "set-skeleton", "A", "--strokes", a]);
    let a_top = |ds: &Path| top(&ok(ds, &["glyph", "show", "A"])["glyph"]);
    let junctions = |ds: &Path| -> Vec<Value> {
        ok(ds, &["glyph", "review", "A"])["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["code"].as_str().unwrap().starts_with("junction_"))
            .cloned()
            .collect()
    };
    // Round over the point, for this glyph alone.
    let kind = "round";
    ok(&ds, &["glyph", "set-apex", "A", "--kind", kind]);
    assert_eq!(ok(&ds, &["glyph", "show", "A"])["glyph"]["apex"], kind);
    assert!(junctions(&ds).is_empty(), "{:?}", junctions(&ds));

    // Flat on this glyph, whatever the style sets for every apex.
    ok(&ds, &["glyph", "set-apex", "A", "--kind", "flat"]);
    let mut rules = ok(&ds, &["font", "info"])["style"]["rules"].clone();
    rules["apex"] = Value::from("round");
    ok(&ds, &["font", "set-style", "--rules", &rules.to_string()]);
    assert!(
        (a_top(&ds) - 660.0).abs() <= 0.5,
        "flat top at {}",
        a_top(&ds)
    );
    // The review now names only the glyph's own setting.
    ok(&ds, &["glyph", "set-apex", "A", "--kind", "pen"]);
    let pen_top = a_top(&ds);
    // The pen's own join reaches past the point where the flat cut stops.
    assert!(pen_top > 665.0, "the pen's top at {pen_top}");
    for f in junctions(&ds) {
        let fix = f["fix"].as_str().unwrap();
        assert!(
            fix.starts_with("glyph set-apex A") && !fix.contains("set-style"),
            "{fix}"
        );
    }
    // Back to the style's rule: rounded over, and `apex` unset again.
    let set = ok(&ds, &["glyph", "set-apex", "A", "--kind", "style"]);
    assert!(set["glyph"]["apex"].is_null(), "{set}");
    let round_top = a_top(&ds);
    assert!(
        round_top > 680.0 && round_top < 710.0,
        "round top at {round_top}"
    );
    // One undo step puts the pen's apex back.
    let last = ok(&ds, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &last]);
    assert_eq!(ok(&ds, &["glyph", "show", "A"])["glyph"]["apex"], "pen");
    assert!((a_top(&ds) - pen_top).abs() <= 0.5);
    // An older build would drop the setting: the font records that it needs
    // format 17.
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(
        info["format"]["written"],
        crate::format_number::newest(),
        "{info}"
    );
}

/// A pen wider than the x-height leaves no room between two joins: one a pen
/// width above the baseline and one under the x-height. (This happens with a
/// built font read with `render text --against`, or with an odd style.) The
/// command still derives the join style from the letters, with the bounds
/// meeting halfway, and lays out the font instead of stopping.
#[test]
fn a_pen_wider_than_the_x_height_still_reads_a_join_style() {
    let dir = tempfile::tempdir().unwrap();
    let font = derived_font(dir.path(), "latin-cursive");
    ok(
        &font,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"round","width":300}"#,
        ],
    );
    ok(&font, &["font", "set-metrics", "--x-height", "200"]);
    // The style derived from the letters, not one set by hand.
    ok(&font, &["font", "join", "style", "--reset"]);
    let laid = ok(&font, &["layout", "ab"]);
    assert_eq!(laid["glyphs"].as_array().unwrap().len(), 2, "{laid}");
}

/// A stroke that leaves another keeps its weight where it leaves it. Y's stem
/// meets its arms at about 147°, a wedge that cannot clot, and is not thinned
/// there at all. R's leg and k's leg close a wedge on one side only, so only
/// that side is thinned, and the leg's width across a level line stays the
/// width that it has further down. Thinned across, each showed a neck.
#[test]
fn a_stroke_that_leaves_another_keeps_its_weight() {
    let dir = tempfile::tempdir().unwrap();
    let font = derived_font(dir.path(), "latin-basic");
    // The ink width of the rightmost stroke that crosses the level line `y`.
    let width = |name: &str, y: f64| {
        let glyph = ok(&font, &["glyph", "show", name])["glyph"].clone();
        let xs = crossings(&glyph, y);
        assert!(xs.len() >= 2, "{name} at {y}: {xs:?}");
        xs[xs.len() - 1] - xs[xs.len() - 2]
    };
    for (name, near, far) in [
        ("Y", 295.0, 100.0),
        ("R", 320.0, 120.0),
        ("k", 250.0, 100.0),
    ] {
        let (near, far) = (width(name, near), width(name, far));
        assert!(
            (near - far).abs() < 2.0,
            "{name}: {near} where it leaves, {far} further on"
        );
    }
}
