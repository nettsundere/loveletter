//! CLI blackbox tests: `print printers`, `print phrases` and `print sample`.
//!
//! The sample page sets the font's phrases at a ladder of sizes, on pages
//! the exact size of the paper at 300 dpi. A font's own phrases replace the
//! built-in ones, belong to the whole family, and come back with undo. A
//! page in columns takes the phrases of the scripts read in columns, and
//! says so when the font draws none of them. Printing goes through CUPS's
//! `lpstat` and `lp`, found on PATH. These tests put stand-ins for both
//! first on PATH, so no page ever reaches a real printer.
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

/// The reply of a command run with `path` as the whole PATH (the CUPS
/// stand-ins), or with the usual PATH when `None`.
fn reply_on(font: Option<&Path>, path: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    if let Some(path) = path {
        cmd.env("PATH", path);
    }
    let out = cmd.args(args).output().unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok_on(font: Option<&Path>, path: Option<&Path>, args: &[&str]) -> Value {
    let v = reply_on(font, path, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    ok_on(Some(font), None, args)
}

fn error(font: &Path, path: Option<&Path>, args: &[&str]) -> Value {
    let v = reply_on(Some(font), path, args);
    assert!(v["ok"] == false, "{args:?} should fail: {v}");
    v["error"].clone()
}

fn new_font(dir: &Path, family: &str, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", family, "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The width, height and resolution (pixels per metre) of a PNG file.
fn png_size(file: &Path) -> (u32, u32, Option<u32>) {
    let bytes = std::fs::read(file).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{}", file.display());
    let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let per_metre = bytes
        .windows(4)
        .position(|w| w == b"pHYs")
        .map(|at| be(at + 4));
    (be(16), be(20), per_metre)
}

fn texts(phrases: &Value) -> Vec<String> {
    phrases["phrases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["text"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_sample_page_sets_the_built_in_phrases_at_every_size_on_true_size_paper() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");

    // Without --out, the pages go to the font's own folder.
    let sample = ok(&ds, &["print", "sample"]);
    let folder = dir.path().join(".loveletter").join("sample");
    assert_eq!(Path::new(sample["folder"].as_str().unwrap()), folder);
    assert_eq!(sample["dpi"], 300);
    assert_eq!(sample["paper"]["name"], "a4");
    assert_eq!(
        sample["sizes"],
        serde_json::json!([72.0, 48.0, 36.0, 24.0, 18.0, 14.0, 12.0, 10.0, 9.0])
    );
    let style = &sample["styles"][0];
    assert_eq!(style["own"], false);
    let set = texts(style);
    assert!(
        set.iter().any(|t| t.contains("quick brown fox")),
        "the Latin pangram: {set:?}"
    );
    assert!(set.contains(&"0123456789".to_owned()), "{set:?}");
    // A Latin font draws no Cyrillic or Han: those phrases are left out.
    assert!(!set.iter().any(|t| t.contains("天地")), "{set:?}");
    let pages = sample["pages"].as_array().unwrap();
    // Nine sizes of three phrases fill more than one page, each numbered.
    assert!(pages.len() > 1, "{sample}");
    for (i, page) in pages.iter().enumerate() {
        assert_eq!(page["page"], i + 1);
        assert_eq!(page["of"], pages.len());
        let (w, h, dpi) = png_size(Path::new(page["path"].as_str().unwrap()));
        // A4 at 300 dpi, and the file says so.
        assert_eq!((w, h), (2480, 3508));
        assert_eq!(dpi, Some(11811));
    }

    // Fewer sizes take fewer pages, on Letter paper, into the file named.
    let out = dir.path().join("page.png");
    let small = ok(
        &ds,
        &[
            "print",
            "sample",
            "--sizes",
            "12,9",
            "--paper",
            "letter",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(small["pages"].as_array().unwrap().len(), 1, "{small}");
    assert_eq!(small["pages"][0]["path"], out.display().to_string());
    let (w, h, _) = png_size(&out);
    assert_eq!((w, h), (2550, 3300));
    // The same request draws the same page.
    let again = ok(
        &ds,
        &[
            "print",
            "sample",
            "--sizes",
            "12,9",
            "--paper",
            "letter",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(again["pages"][0]["sha256"], small["pages"][0]["sha256"]);
    // Larger sizes draw a different page.
    let large = ok(
        &ds,
        &[
            "print",
            "sample",
            "--sizes",
            "14,9",
            "--paper",
            "letter",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_ne!(large["pages"][0]["sha256"], small["pages"][0]["sha256"]);
}

#[test]
fn the_fonts_own_phrases_replace_the_built_in_ones_in_every_style_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);

    let shown = ok(&ds, &["print", "phrases"]);
    assert_eq!(shown["own"], serde_json::json!([]));
    assert_eq!(shown["lines"]["own"], false);

    let set = ok(
        &ds,
        &[
            "print",
            "phrases",
            "--set",
            "  Hamburgefonstiv  ",
            "Love letters, 1987",
            "Ж",
        ],
    );
    let own = serde_json::json!(["Hamburgefonstiv", "Love letters, 1987", "Ж"]);
    assert_eq!(set["own"], own, "trimmed and kept in order: {set}");
    assert_eq!(set["lines"]["own"], true);
    // The page shows a box for each character that the font lacks.
    assert_eq!(
        set["lines"]["phrases"][2]["missing"],
        serde_json::json!(["Ж"])
    );
    // The phrases belong to the family: Bold has them too.
    let bold = ok(&ds, &["--in-style", "Bold", "print", "phrases"]);
    assert_eq!(bold["own"], own, "{bold}");

    let sample = ok(&ds, &["print", "sample", "--sizes", "24"]);
    let styles: Vec<&str> = sample["styles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(styles, ["Regular", "Bold"]);
    for style in sample["styles"].as_array().unwrap() {
        assert_eq!(texts(style), ["Hamburgefonstiv", "Love letters, 1987", "Ж"]);
    }
    assert!(sample["next"].as_str().unwrap().contains("empty boxes"));
    // --in-style sets one style alone.
    let one = ok(
        &ds,
        &["--in-style", "Bold", "print", "sample", "--sizes", "24"],
    );
    assert_eq!(one["styles"].as_array().unwrap().len(), 1);
    assert_eq!(one["styles"][0]["style"], "Bold");

    // The same phrases again change nothing and record nothing.
    let same = ok(
        &ds,
        &[
            "print",
            "phrases",
            "--set",
            "Hamburgefonstiv",
            "Love letters, 1987",
            "Ж",
        ],
    );
    assert_eq!(same["reply"], "unchanged");

    // Undo takes them back; --clear forgets them.
    let history = ok(&ds, &["history", "--limit", "1"]);
    assert_eq!(history["entries"][0]["summary"], "set 3 sample phrases");
    let id = history["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(ok(&ds, &["print", "phrases"])["own"], serde_json::json!([]));
    let bold = ok(&ds, &["--in-style", "Bold", "print", "phrases"]);
    assert_eq!(bold["own"], serde_json::json!([]), "undone in Bold too");
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(ok(&ds, &["print", "phrases"])["own"], own);
    let cleared = ok(&ds, &["print", "phrases", "--clear"]);
    assert_eq!(cleared["own"], serde_json::json!([]));
    assert_eq!(cleared["lines"]["own"], false);

    // A phrase is one line.
    let refused = error(&ds, None, &["print", "phrases", "--set", "one\ntwo"]);
    assert_eq!(refused["code"], "validation");
    assert!(
        refused["hint"]
            .as_str()
            .unwrap()
            .contains("line of its own")
    );
}

#[test]
fn a_page_in_columns_sets_the_scripts_read_in_columns_and_says_when_there_are_none() {
    let dir = tempfile::tempdir().unwrap();
    let kana = new_font(&dir.path().join("kana"), "Kana", "kana-basic");
    let columns = ok(
        &kana,
        &["print", "sample", "--vertical", "--sizes", "36,12"],
    );
    assert_eq!(columns["vertical"], true);
    assert!(columns.get("note").is_none(), "{columns}");
    let style = &columns["styles"][0];
    let scripts: Vec<&str> = style["phrases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["script"].as_str().unwrap())
        .collect();
    assert_eq!(scripts, ["kana", "kana"], "{style}");
    let (w, h, _) = png_size(Path::new(columns["pages"][0]["path"].as_str().unwrap()));
    assert_eq!((w, h), (2480, 3508));
    // In lines, the same font sets the same kana phrases, on other pages.
    let lines = ok(&kana, &["print", "sample", "--sizes", "36,12"]);
    assert_eq!(texts(&lines["styles"][0]), texts(style));
    assert_ne!(lines["pages"][0]["sha256"], columns["pages"][0]["sha256"]);

    // A Latin font draws nothing read in columns: its own phrases go
    // upright into the columns, and the reply says so.
    let latin = new_font(&dir.path().join("latin"), "Demo", "latin-basic");
    let upright = ok(&latin, &["print", "sample", "--vertical", "--sizes", "24"]);
    assert!(
        upright["note"]
            .as_str()
            .unwrap()
            .contains("no Han, kana or Hangul"),
        "{upright}"
    );
    assert!(
        texts(&upright["styles"][0])
            .iter()
            .any(|t| t.contains("quick brown fox"))
    );
    let phrases = ok(&latin, &["print", "phrases"]);
    assert!(phrases["columns"]["note"].is_string(), "{phrases}");
    assert!(phrases["lines"].get("note").is_none(), "{phrases}");
}

#[test]
fn a_sample_page_refuses_sizes_and_paper_that_cannot_print() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");
    let zero = error(&ds, None, &["print", "sample", "--sizes", "12,0"]);
    assert_eq!(zero["code"], "validation");
    assert!(zero["hint"].as_str().unwrap().contains("--sizes"));
    let paper = error(&ds, None, &["print", "sample", "--paper", "legal"]);
    assert_eq!(paper["code"], "usage");
    assert!(paper["hint"].as_str().unwrap().contains("--paper letter"));
}

#[test]
fn one_style_and_some_of_its_pages_print_alone() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    let whole = ok(&ds, &["print", "sample"]);
    let count = |style: &str| {
        whole["styles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["style"] == style)
            .unwrap()["pages"]
            .as_u64()
            .unwrap() as usize
    };
    let bold_pages = count("Bold");
    assert!(bold_pages > 2, "{whole}");
    // A long sample says how to print less.
    assert!(
        whole["next"].as_str().unwrap().contains("--pages 1"),
        "{whole}"
    );

    // One style, in any case: only its pages, numbered as in the whole
    // sample.
    let bold = ok(&ds, &["print", "sample", "--styles", "bold"]);
    let styles: Vec<&str> = bold["styles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(styles, ["Bold"]);
    assert_eq!(bold["pages"].as_array().unwrap().len(), bold_pages);
    assert!(
        bold["pages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["style"] == "Bold")
    );

    // One page of one style, into the file named: the first page of Bold,
    // the same page that the whole sample draws.
    let out = dir.path().join("test-page.png");
    let one = ok(
        &ds,
        &[
            "print",
            "sample",
            "--styles",
            "Bold",
            "--pages",
            "1",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    let pages = one["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1, "{one}");
    assert_eq!(pages[0]["style"], "Bold");
    assert_eq!(pages[0]["page"], 1);
    assert_eq!(pages[0]["of"], bold_pages);
    assert_eq!(pages[0]["path"], out.display().to_string());
    let first_bold = whole["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["style"] == "Bold" && p["page"] == 1)
        .unwrap();
    assert_eq!(pages[0]["sha256"], first_bold["sha256"]);

    // Pages are counted within each style: `1,3` is two pages of each.
    let some = ok(&ds, &["print", "sample", "--pages", "1,3"]);
    let set: Vec<(String, u64)> = some["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["style"].as_str().unwrap().to_owned(),
                p["page"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        set,
        [
            ("Regular".to_owned(), 1),
            ("Regular".to_owned(), 3),
            ("Bold".to_owned(), 1),
            ("Bold".to_owned(), 3),
        ]
    );

    // A style that the family lacks is refused, with the family's styles.
    let unknown = error(&ds, None, &["print", "sample", "--styles", "Italic"]);
    assert_eq!(unknown["code"], "not_found");
    assert_eq!(unknown["details"]["styles"], "Regular, Bold");
    assert!(unknown["hint"].as_str().unwrap().contains("Regular, Bold"));
    // A page past the end is refused, with the number of pages.
    let past = bold_pages + 1;
    let beyond = error(
        &ds,
        None,
        &[
            "print",
            "sample",
            "--styles",
            "Bold",
            "--pages",
            &past.to_string(),
        ],
    );
    assert_eq!(beyond["code"], "validation");
    assert!(
        beyond["message"]
            .as_str()
            .unwrap()
            .contains(&format!("Bold has {bold_pages} pages")),
        "{beyond}"
    );
    assert!(
        beyond["hint"]
            .as_str()
            .unwrap()
            .contains(&format!("--pages 1-{bold_pages}"))
    );
    // A list that is not one of pages is refused, with examples.
    let backward = error(&ds, None, &["print", "sample", "--pages", "3-1"]);
    assert_eq!(backward["code"], "usage");
    assert!(backward["hint"].as_str().unwrap().contains("--pages 1-3"));
}

/// A folder with stand-ins for CUPS's `lpstat` and `lp`. `lpstat -e` lists
/// `printers`, `lpstat -d` names `default`, `lpstat -l -p` reports each
/// printer idle, and `lp` writes its arguments to `lp.log` beside them and
/// answers as CUPS does.
#[cfg(unix)]
fn cups_stand_ins(dir: &Path, printers: &[&str], default: Option<&str>) -> PathBuf {
    let idle: String = printers
        .iter()
        .map(|p| {
            format!(
                "printer {p} is idle.  enabled since Tue Oct 27 21:13:59 2026\n\tDescription: {p}\n"
            )
        })
        .collect();
    cups_stand_ins_reporting(dir, printers, default, &idle)
}

/// The stand-ins of [`cups_stand_ins`], with `lpstat -l -p` printing
/// `report`.
#[cfg(unix)]
fn cups_stand_ins_reporting(
    dir: &Path,
    printers: &[&str],
    default: Option<&str>,
    report: &str,
) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("cups");
    std::fs::create_dir_all(&bin).unwrap();
    // Only the shell's own commands: PATH holds nothing else.
    let listed: String = printers.iter().map(|p| format!(" echo '{p}';")).collect();
    let default_line = match default {
        Some(name) => format!("system default destination: {name}"),
        None => "no system default destination".to_owned(),
    };
    let states = bin.join("states.txt");
    std::fs::write(&states, report).unwrap();
    // `cat` is not a command of the shell: the loop prints the file.
    let lpstat = format!(
        "#!/bin/sh\ncase \"$1\" in\n  -e) :;{listed} ;;\n  -d) echo '{default_line}' ;;\n  -l) while IFS= read -r l; do printf '%s\\n' \"$l\"; done < '{}' ;;\nesac\n",
        states.display()
    );
    let log = bin.join("lp.log");
    let lp = format!(
        "#!/bin/sh\nfor a in \"$@\"; do echo \"$a\" >> '{}'; done\necho \"request id is {}-42 (1 file(s))\"\n",
        log.display(),
        default.or(printers.first().copied()).unwrap_or("none"),
    );
    for (name, text) in [("lpstat", lpstat), ("lp", lp)] {
        let file = bin.join(name);
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

#[cfg(unix)]
#[test]
fn printers_are_listed_and_the_pages_go_to_one_as_a_single_job() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");
    let cups = cups_stand_ins(dir.path(), &["Office", "Studio"], Some("Office"));
    let log = cups.join("lp.log");

    let listed = ok_on(None, Some(&cups), &["print", "printers"]);
    assert_eq!(listed["default"], "Office");
    assert_eq!(
        listed["printers"],
        serde_json::json!([
            { "name": "Office", "default": true, "description": "Office", "status": "idle", "alerts": [] },
            { "name": "Studio", "default": false, "description": "Studio", "status": "idle", "alerts": [] },
        ])
    );

    // --dry-run writes the pages and sends nothing.
    let dry = ok_on(
        Some(&ds),
        Some(&cups),
        &["--dry-run", "print", "sample", "--sizes", "12", "--printer"],
    );
    assert_eq!(dry["printer"]["name"], "Office");
    assert_eq!(dry["printer"]["sent"], false);
    assert!(!log.exists(), "--dry-run ran lp");

    // --printer alone sends to the default printer, every page in one job,
    // at 300 pixels to the inch on A4.
    let sent = ok_on(
        Some(&ds),
        Some(&cups),
        &["print", "sample", "--sizes", "12", "--printer"],
    );
    assert_eq!(sent["printer"]["sent"], true);
    assert_eq!(sent["printer"]["job"], "Office-42");
    let args: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(args[..2], ["-d", "Office"]);
    for option in ["ppi=300", "media=A4"] {
        assert!(args.iter().any(|a| a == option), "{args:?}");
    }
    let pages: Vec<String> = sent["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["path"].as_str().unwrap().to_owned())
        .collect();
    assert!(args.ends_with(&pages), "{args:?} ends with {pages:?}");
    assert_eq!(sent["printer"]["command"][0], "lp");

    // The printer takes only the chosen pages: one page, one file.
    std::fs::remove_file(&log).unwrap();
    let one = ok_on(
        Some(&ds),
        Some(&cups),
        &["print", "sample", "--pages", "1", "--printer"],
    );
    let path = one["pages"][0]["path"].as_str().unwrap().to_owned();
    assert_eq!(one["pages"].as_array().unwrap().len(), 1, "{one}");
    let args: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(args.last(), Some(&path), "{args:?}");
    assert_eq!(args.iter().filter(|a| a.ends_with(".png")).count(), 1);
    assert!(
        one["next"]
            .as_str()
            .unwrap()
            .starts_with("Sent 1 page to Office")
    );

    // A printer by name, in any case.
    std::fs::remove_file(&log).unwrap();
    let named = ok_on(
        Some(&ds),
        Some(&cups),
        &["print", "sample", "--sizes", "12", "--printer", "studio"],
    );
    assert_eq!(named["printer"]["name"], "Studio");

    // A printer that CUPS does not know is refused before anything is drawn.
    std::fs::remove_file(&log).unwrap();
    let unknown = error(
        &ds,
        Some(&cups),
        &["print", "sample", "--printer", "Basement"],
    );
    assert_eq!(unknown["code"], "not_found");
    assert_eq!(unknown["details"]["printers"], "Office, Studio");
    assert!(unknown["hint"].as_str().unwrap().contains("print printers"));
    assert!(!log.exists());
}

#[cfg(unix)]
#[test]
fn printing_without_cups_or_without_a_printer_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");

    // No CUPS on PATH at all.
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let missing = reply_on(None, Some(&empty), &["print", "printers"]);
    assert_eq!(missing["ok"], false);
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("needs CUPS"),
        "{missing}"
    );
    assert!(missing["error"]["hint"].as_str().unwrap().contains("--out"));

    // CUPS with no printer set up.
    let none = cups_stand_ins(dir.path(), &[], None);
    let listed = ok_on(None, Some(&none), &["print", "printers"]);
    assert_eq!(listed["printers"], serde_json::json!([]));
    assert!(
        listed["next"]
            .as_str()
            .unwrap()
            .contains("No printer is set up")
    );
    let refused = error(&ds, Some(&none), &["print", "sample", "--printer"]);
    assert_eq!(refused["message"], "no printer is set up");

    // Printers, but none is the default: `--printer` alone names one.
    let no_default = cups_stand_ins(&dir.path().join("two"), &["Office"], None);
    let refused = error(&ds, Some(&no_default), &["print", "sample", "--printer"]);
    assert_eq!(refused["message"], "no printer is the default");
    assert!(
        refused["hint"]
            .as_str()
            .unwrap()
            .contains("--printer Office")
    );
}

#[cfg(unix)]
#[test]
fn a_printer_that_is_out_of_paper_says_so_before_and_after_the_pages_go() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic");
    // As CUPS reports a printer that waits for paper: the alerts that keep
    // the job back, among others that do not matter here.
    let report = "printer Office now printing Office-41.  enabled since Tue Oct 27 21:13:59 2026\n\
        \tForm mounted:\n\
        \tDescription: HP LaserJet in the office\n\
        \tAlerts: cups-ipp-conformance-failure-report cups-waiting-for-job-completed media-empty-error media-needed-error\n\
        \tLocation: \n\
        printer Studio disabled since Tue Oct 27 21:13:59 2026 -\n\
        \tPaused\n\
        \tDescription: Studio\n";
    let cups = cups_stand_ins_reporting(dir.path(), &["Office", "Studio"], Some("Office"), report);

    let listed = ok_on(None, Some(&cups), &["print", "printers"]);
    let office = &listed["printers"][0];
    assert_eq!(office["status"], "printing");
    assert_eq!(office["description"], "HP LaserJet in the office");
    // One alert for the two that mean the same; the others are left out.
    assert_eq!(
        office["alerts"],
        serde_json::json!([{ "alert": "media-empty-error", "says": "out of paper: load paper" }])
    );
    assert_eq!(listed["printers"][1]["status"], "stopped");
    let next = listed["next"].as_str().unwrap();
    assert!(next.contains("Office: out of paper: load paper."), "{next}");
    assert!(next.contains("Studio: the printer is stopped"), "{next}");

    // Before anything is sent, and after: the reply says why the job waits.
    let dry = ok_on(
        Some(&ds),
        Some(&cups),
        &["--dry-run", "print", "sample", "--pages", "1", "--printer"],
    );
    assert!(
        dry["next"]
            .as_str()
            .unwrap()
            .contains("Office reports: out of paper: load paper."),
        "{dry}"
    );
    let sent = ok_on(
        Some(&ds),
        Some(&cups),
        &["print", "sample", "--pages", "1", "--printer"],
    );
    assert_eq!(sent["printer"]["sent"], true);
    assert_eq!(
        sent["printer"]["alerts"][0]["says"],
        "out of paper: load paper"
    );
    let next = sent["next"].as_str().unwrap();
    assert!(
        next.contains("The job waits, because Office reports: out of paper: load paper."),
        "{next}"
    );

    // A printer with nothing to report adds nothing.
    let quiet = cups_stand_ins(&dir.path().join("quiet"), &["Office"], Some("Office"));
    let idle = ok_on(None, Some(&quiet), &["print", "printers"]);
    assert_eq!(idle["printers"][0]["status"], "idle");
    assert_eq!(idle["printers"][0]["alerts"], serde_json::json!([]));
    let sent = ok_on(
        Some(&ds),
        Some(&quiet),
        &["print", "sample", "--pages", "1", "--printer"],
    );
    assert!(!sent["next"].as_str().unwrap().contains("waits, because"));
}
