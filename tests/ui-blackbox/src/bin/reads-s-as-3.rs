//! A stand-in for the platform's text recogniser, for the scenarios: it
//! reads each picture as the text that the picture's file name shows, with
//! every `s` taken for `3`. It takes the recogniser's arguments
//! (`--languages`, `--timeout`, `--warm`, then the pictures) and prints one
//! reading per picture, as the recogniser does. It is a program of its own
//! so that it runs on every system the scenarios run on; Windows runs no
//! shell script as a program.

use std::path::Path;

/// The file name's text without the prefix that the readings put on it:
/// `w12-` for a test word, `c3-p1-` for a picture of characters.
fn text_of(stem: &str) -> &str {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if let Some(rest) = stem.strip_prefix('w') {
        let n = digits(rest);
        if n > 0
            && let Some(text) = rest[n..].strip_prefix('-')
        {
            return text;
        }
    }
    if let Some(rest) = stem.strip_prefix('c') {
        let n = digits(rest);
        if n > 0
            && let Some(rest) = rest[n..].strip_prefix("-p")
        {
            let m = digits(rest);
            if m > 0
                && let Some(text) = rest[m..].strip_prefix('-')
            {
                return text;
            }
        }
    }
    stem
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut pictures = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--languages" | "--timeout" => {
                args.next();
            }
            "--warm" => {}
            _ => pictures.push(arg),
        }
    }
    for picture in pictures {
        let stem = Path::new(&picture)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = text_of(&stem).replace('s', "3");
        println!(
            "{}",
            serde_json::json!({
                "width": 100,
                "height": 20,
                "lines": [{ "text": text, "box": [0, 0, 100, 20] }],
            })
        );
    }
}
