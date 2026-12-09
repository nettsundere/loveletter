//! The Release for the Web sheet (File › Release for the Web…), which runs
//! `font release-web`. The sheet asks for the languages, more characters, a
//! site's pages, the folder and whether to cut slices. It runs the release
//! off the main thread with a progress bar and Cancel. Then it shows the
//! reply as a table with a row per style. Both apps build the sheet from
//! these descriptions, so it reads the same on every platform. The table
//! reads the reply as the CLI writes it, as JSON.

use loveletter_ui_text::{message, tr, trf};
use serde_json::Value;

/// The check box of each language, by the tag that `--languages` takes.
pub const LANGUAGE_BOXES: [(&str, &str); 3] = [
    ("en", crate::RELEASE_WEB_LANGUAGE_EN),
    ("ru", crate::RELEASE_WEB_LANGUAGE_RU),
    ("zh-Hans", crate::RELEASE_WEB_LANGUAGE_ZH_HANS),
];

/// A language's name, as its check box shows it.
pub fn language_caption(tag: &str) -> &'static str {
    match tag {
        "en" => tr!("English"),
        "ru" => tr!("Russian"),
        "zh-Hans" => tr!("Simplified Chinese"),
        _ => tr!("Another language"),
    }
}

/// What the sheet says under the folder, before anything runs.
pub fn about() -> &'static str {
    tr!(
        "Each style is cut down to these characters and every form that the font's features reach, and written as WOFF2 beside a stylesheet."
    )
}

/// What the Slices check box says under it.
/// What the field for the other characters gives, under the field.
pub fn the_rest_about() -> &'static str {
    tr!(
        "With a word here, the characters that the release leaves out are written too, as one more face named after the word, for a page that shows the whole font."
    )
}

pub fn slices_about() -> &'static str {
    tr!("A page then downloads only the files that hold its characters.")
}

/// The captions of the table's columns.
pub fn columns() -> [&'static str; 5] {
    [
        tr!("Style"),
        tr!("Whole font (TrueType)"),
        tr!("For the web (WOFF2)"),
        tr!("Characters"),
        tr!("Missing"),
    ]
}

/// The most missing characters that a cell lists before it says how many
/// more there are.
const MISSING_SHOWN: usize = 24;

/// The table of a reply: a row for each style, with the columns of
/// [`columns`], and under it a row for the style's rest face when the
/// release wrote one.
pub fn rows(reply: &Value) -> Vec<[String; 5]> {
    styles(reply)
        .iter()
        .flat_map(|style| {
            let rest = rest_of(reply, style).map(|rest| {
                [
                    trf!("{}, the other characters", text(&style["style"])),
                    "\u{2014}".to_owned(),
                    bytes(&rest["web"]["woff2_bytes"]),
                    rest_characters(&rest),
                    tr!("None").to_owned(),
                ]
            });
            std::iter::once(row(style)).chain(rest)
        })
        .collect()
}

/// The row of one style.
fn row(style: &Value) -> [String; 5] {
    let files = style["files"].as_array().map_or(0, Vec::len);
    let web = bytes(&style["web"]["woff2_bytes"]);
    let web = if files > 1 {
        trf!("{} in {} files", web, files)
    } else {
        web
    };
    [
        text(&style["style"]),
        bytes(&style["full"]["ttf_bytes"]),
        web,
        count(&style["web"]["characters"]),
        missing(style),
    ]
}

/// The rest face of `style`: the file of the characters that the cut leaves
/// out. A reply lists the rest faces under `the_rest`, each with its style.
/// A plan keeps the planned file in the style itself.
fn rest_of(reply: &Value, style: &Value) -> Option<Value> {
    if style["the_rest"].is_object() {
        return Some(style["the_rest"].clone());
    }
    reply["the_rest"]
        .as_array()?
        .iter()
        .find(|rest| rest["style"] == style["style"])
        .cloned()
}

/// How many characters a rest face holds, from a reply or from a plan.
fn rest_characters(rest: &Value) -> String {
    match &rest["web"]["characters"] {
        Value::Null => count(&rest["characters"]),
        counted => count(counted),
    }
}

/// What a screen reader and a test read as the table's value: a line for
/// each style with its characters, files and missing characters. It reads
/// a reply or the plan of `--dry-run`, which gives the same counts before
/// anything is built. It leaves the sizes out: the build's date moves a
/// compressed size by a byte or two from one run to the next, and the cells
/// show them.
pub fn table_value(reply: &Value) -> String {
    let lines: Vec<String> = styles(reply)
        .iter()
        .flat_map(|style| {
            let characters = match &style["web"]["characters"] {
                Value::Null => &style["characters"],
                counted => counted,
            };
            let line = trf!(
                "{}: {} characters in {} files, {} missing",
                text(&style["style"]),
                count(characters),
                style["files"].as_array().map_or(0, Vec::len),
                style["missing_count"].as_u64().unwrap_or(0)
            );
            let rest = rest_of(reply, style).map(|rest| {
                trf!(
                    "{}, the other characters: {} characters",
                    text(&style["style"]),
                    rest_characters(&rest)
                )
            });
            std::iter::once(line).chain(rest)
        })
        .collect();
    lines.join("\n")
}

fn styles(reply: &Value) -> Vec<Value> {
    reply["styles"].as_array().cloned().unwrap_or_default()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn count(value: &Value) -> String {
    value.as_u64().map(|n| n.to_string()).unwrap_or_default()
}

fn bytes(value: &Value) -> String {
    value
        .as_u64()
        .map(size)
        .unwrap_or_else(|| "\u{2014}".to_owned())
}

/// The missing characters of a style: none, or how many with the first of
/// them.
fn missing(style: &Value) -> String {
    let count = style["missing_count"].as_u64().unwrap_or(0);
    if count == 0 {
        return tr!("None").to_owned();
    }
    let chars: String = text(&style["missing"])
        .chars()
        .take(MISSING_SHOWN)
        .collect();
    if count as usize > MISSING_SHOWN {
        trf!("{}: {}…", count, chars)
    } else {
        trf!("{}: {}", count, chars)
    }
}

/// A size as a person reads it: `5.1 MB`, `820 KB`, `512 bytes`. A kilobyte
/// is 1,000 bytes, as browsers and file managers count.
pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000 => trf!("{} MB", format!("{:.1}", b as f64 / 1e6)),
        b if b >= 1_000 => trf!("{} KB", (b as f64 / 1e3).round()),
        b => trf!("{} bytes", b),
    }
}

/// The status line while the release runs: the step that it is on, out of
/// how many. `detail` is the step in the words of the release (`building
/// Bold`).
pub fn progress_line(done: usize, of: usize, detail: &str) -> String {
    trf!(
        "{} (step {} of {})",
        message(detail),
        (done + 1).min(of.max(1)),
        of
    )
}

/// The status line before the first step reports.
pub fn starting_line() -> &'static str {
    tr!("Reading the styles and the pages\u{2026}")
}

/// The status line once the release is written.
pub fn done_line(styles: usize, folder: &str) -> String {
    trf!("Released {} styles for the web into {}", styles, folder)
}

/// The status line after Cancel stopped a release.
pub fn stopped_line() -> &'static str {
    tr!("Stopped. Nothing was written.")
}

/// The status line when no language is ticked and no character is given:
/// Release stays off until one is.
pub fn nothing_asked_line() -> &'static str {
    tr!("Tick a language, or type or choose the characters to keep.")
}

/// The status line when the folder is empty.
pub fn no_folder_line() -> &'static str {
    tr!("Say which folder to write the web fonts into.")
}

/// The last-change line once the release is written.
pub fn last_change_line(folder_name: &str) -> String {
    trf!("Released the family for the web into {}", folder_name)
}

/// The words that the CLI's `font release-web` takes for what the sheet
/// holds, for the arguments that the sheet shows it runs.
pub fn command_line(
    languages: &[&str],
    characters: &str,
    pages: &str,
    out: &str,
    slices: bool,
) -> Vec<String> {
    let mut line = vec![
        "font".to_owned(),
        "release-web".to_owned(),
        "--out".to_owned(),
        out.to_owned(),
    ];
    if !languages.is_empty() {
        line.push("--languages".to_owned());
        line.push(languages.join(","));
    }
    if !characters.is_empty() {
        line.push("--characters".to_owned());
        line.push(characters.to_owned());
    }
    if !pages.is_empty() {
        line.push("--characters-from".to_owned());
        line.push(pages.to_owned());
    }
    if slices {
        line.push("--slices".to_owned());
    }
    line
}
