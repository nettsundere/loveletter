//! CLI blackbox test: `render text --location` draws the text at a point on
//! the font's axes, between its masters, as the apps' axis sliders draw the
//! preview. At a master's own point it draws as `--master` does.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use serde_json::Value;

fn run(font: &Path, args: &[&str]) -> Value {
    let out = assert_cmd::Command::cargo_bin("loveletter")
        .unwrap()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn render_text_draws_between_the_masters_at_a_location() {
    let (dir, ds) = crate::fixtures::font(&["--family", "Located"], &[]);
    let ok = |args: &[&str]| {
        let v = run(&ds, args);
        assert_eq!(v["ok"], true, "{args:?}: {v}");
        v["result"].clone()
    };
    ok(&[
        "font",
        "set-axes",
        "--axes",
        r#"[{"name":"Weight","tag":"wght","minimum":400,"default":400,"maximum":700}]"#,
    ]);
    let mut style = ok(&["font", "info"])["style"].clone();
    style["pen"]["width"] = serde_json::json!(130.0);
    ok(&[
        "font",
        "set-master",
        "--name",
        "Bold",
        "--location",
        r#"{"Weight":700}"#,
        "--style",
        &style.to_string(),
    ]);
    let png = dir.path().join("lo.png");
    let out = png.to_str().unwrap();
    let sha = |extra: &[&str]| {
        let mut args = vec!["render", "text", "lo", "--out", out];
        args.extend_from_slice(extra);
        ok(&args)["layout_sha"].as_str().unwrap().to_owned()
    };
    let own = sha(&[]);
    let between = sha(&["--location", r#"{"Weight":550}"#]);
    let far = sha(&["--location", r#"{"Weight":700}"#]);
    assert_ne!(own, between);
    assert_ne!(between, far);
    // At the master's own point, the location draws as the master does.
    assert_eq!(far, sha(&["--master", "Bold"]));
    // At the default point, it draws the font's own style.
    assert_eq!(own, sha(&["--location", r#"{"Weight":400}"#]));
    // A location that is not JSON says what to pass.
    let refused = run(
        &ds,
        &["render", "text", "lo", "--out", out, "--location", "{"],
    );
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["error"]["hint"].as_str().unwrap().contains("JSON"),
        "{refused}"
    );
}
