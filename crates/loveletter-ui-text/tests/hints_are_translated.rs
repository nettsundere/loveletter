//! Crate integration test: every hint that the font crates and the CLI make
//! from a constant reaches the apps in the person's language. The apps pass
//! each hint through `message()`, which finds its translation by the English
//! text. So a hint that is edited in its crate, and not in this crate's
//! table, comes back in English. This test reads the constants from the
//! source of those crates, makes each hint as the code makes it, and asks
//! `message()` for it in Russian and in Chinese.
//!
//! A hint is written either from a constant or in the call itself. A hint
//! constant is a `const NAME: &str` that the code passes to `.with_hint(…)`,
//! alone or in a `format!` string, or one whose name ends in `_HINT` (the CLI
//! puts those in its replies as their next step). Every such constant has a
//! row. A hint written inline, as a literal or in a `format!` with no
//! constant, has no row yet for most of the ones there are, so the number of
//! those that still come back in English is kept as a ceiling that only
//! moves down.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the CLI replies in English, and a window shows a
// hint only when its error comes up. This check reads every hint constant at
// once, from the code of the crates that write them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use loveletter_ui_text::{Language, message, set_language};

/// The language that `message` reads is set for the whole process, so the
/// tests that set it take turns. Without this, one test's English leaks
/// into another's reading, and the number of untranslated hints jumps to
/// most of them.
fn language_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The crates whose errors and replies the apps show. The apps call the
/// first four, and they show the CLI's replies in the command sheet.
const CRATES: [&str; 5] = [
    "loveletter-font",
    "loveletter-format",
    "loveletter-compile",
    "loveletter-render",
    "loveletter-cli",
];

/// One Rust file of those crates, named from the crates' folder.
struct Source {
    path: PathBuf,
    text: String,
}

fn sources() -> Vec<Source> {
    fn walk(crates: &Path, dir: &Path, out: &mut Vec<Source>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(crates, &path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let path = path.strip_prefix(crates).unwrap().to_path_buf();
                out.push(Source { path, text });
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut out = Vec::new();
    for name in CRATES {
        walk(crates, &crates.join(name).join("src"), &mut out);
    }
    out
}

/// The Rust string literal that opens at byte `at` (a `"`, or the `r` of a
/// raw string): its value, and the byte after it.
fn literal(text: &str, at: usize) -> (String, usize) {
    let bytes = text.as_bytes();
    if bytes[at] == b'r' {
        let hashes = text[at + 1..].bytes().take_while(|&b| b == b'#').count();
        let open = at + 1 + hashes + 1;
        let close = format!("\"{}", "#".repeat(hashes));
        let end = open + text[open..].find(&close).unwrap();
        return (text[open..end].to_owned(), end + close.len());
    }
    let mut value = String::new();
    let mut chars = text[at + 1..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return (value, at + 1 + i + 1),
            '\\' => {
                let (_, escaped) = chars.next().unwrap();
                match escaped {
                    'n' => value.push('\n'),
                    't' => value.push('\t'),
                    'r' => value.push('\r'),
                    '0' => value.push('\0'),
                    '\\' | '"' | '\'' => value.push(escaped),
                    'x' => {
                        let code: String = (0..2).map(|_| chars.next().unwrap().1).collect();
                        value.push(char::from(u8::from_str_radix(&code, 16).unwrap()));
                    }
                    'u' => {
                        let mut code = String::new();
                        for (_, c) in chars.by_ref() {
                            match c {
                                '{' => {}
                                '}' => break,
                                _ => code.push(c),
                            }
                        }
                        value
                            .push(char::from_u32(u32::from_str_radix(&code, 16).unwrap()).unwrap());
                    }
                    // A line ending in `\` goes on after the next line's
                    // leading white space.
                    '\n' => {
                        let rest = chars.as_str();
                        let skipped = rest.len() - rest.trim_start().len();
                        for _ in rest[..skipped].chars() {
                            chars.next();
                        }
                    }
                    other => {
                        panic!("a string literal has an escape this test does not read: \\{other}")
                    }
                }
            }
            _ => value.push(c),
        }
    }
    panic!("a string literal does not end")
}

/// Whether a string literal opens at byte `at`.
fn opens_literal(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let starts_word = at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
    bytes[at] == b'"'
        || (bytes[at] == b'r'
            && starts_word
            && matches!(
                text[at + 1..].trim_start_matches('#').bytes().next(),
                Some(b'"')
            )
            && bytes.get(at + 1).is_some_and(|&b| b == b'"' || b == b'#'))
}

/// The text inside the brackets that open at byte `at`, read over string and
/// character literals.
fn inside(text: &str, at: usize) -> &str {
    let bytes = text.as_bytes();
    let mut depth = 0;
    let mut i = at;
    while i < bytes.len() {
        if opens_literal(text, i) {
            i = literal(text, i).1;
            continue;
        }
        match bytes[i] {
            // A character literal, which may be a bracket: `'('` or `'\''`.
            b'\'' if bytes.get(i + 1) == Some(&b'\\') => {
                i += 2 + text[i + 2..].find('\'').unwrap() + 1;
                continue;
            }
            b'\'' if bytes.get(i + 2) == Some(&b'\'') => {
                i += 3;
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return &text[at + 1..i];
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("brackets do not close")
}

/// The words in `text`, outside its string literals, that are written as a
/// constant's name is: capitals, digits and underscores.
fn capital_names(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut names = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if opens_literal(text, i) {
            i = literal(text, i).1;
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let end = i + text[i..]
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            let word = &text[i..end];
            if word.len() > 1
                && word.bytes().any(|b| b.is_ascii_uppercase())
                && !word.bytes().any(|b| b.is_ascii_lowercase())
            {
                names.push(word);
            }
            i = end;
            continue;
        }
        i += 1;
    }
    names
}

/// Every `const NAME: &str = "…";` in the sources, by name: the file that
/// holds it, and its value.
fn constants(sources: &[Source]) -> BTreeMap<String, Vec<(usize, String)>> {
    let mut found: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    for (file, source) in sources.iter().enumerate() {
        let text = &source.text;
        let mut from = 0;
        while let Some(at) = text[from..].find("const ") {
            let start = from + at + "const ".len();
            from = start;
            let Some((name, rest)) = text[start..].split_once(':') else {
                continue;
            };
            if name.is_empty() || !capital_names(name).contains(&name) {
                continue;
            }
            let rest = rest.trim_start();
            let Some(rest) = rest
                .strip_prefix("&str")
                .or_else(|| rest.strip_prefix("&'static str"))
            else {
                continue;
            };
            let Some(value) = rest.trim_start().strip_prefix('=') else {
                continue;
            };
            let value = value.trim_start();
            let at = text.len() - value.len();
            if opens_literal(text, at) {
                found
                    .entry(name.to_owned())
                    .or_default()
                    .push((file, literal(text, at).0));
            }
        }
    }
    found
}

/// The value of the constant `name` as the code in `file` sees it: the one
/// in that file, else the only one of that name.
fn value_of<'a>(
    constants: &'a BTreeMap<String, Vec<(usize, String)>>,
    name: &str,
    file: usize,
) -> Option<&'a str> {
    let all = constants.get(name)?;
    if let Some((_, value)) = all.iter().find(|(f, _)| *f == file) {
        return Some(value);
    }
    assert!(
        all.len() == 1,
        "`{name}` is a constant in {} files, and this test cannot tell which one a hint uses; \
         give the hint's constant a name of its own",
        all.len()
    );
    Some(&all[0].1)
}

/// The arguments of a call, split at the commas between them.
fn arguments(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let (mut depth, mut start, mut i) = (0, 0, 0);
    while i < bytes.len() {
        if opens_literal(text, i) {
            i = literal(text, i).1;
            continue;
        }
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(text[start..].trim());
    parts.retain(|p| !p.is_empty());
    parts
}

/// A `format!` call's string with its holes filled: a constant by its
/// value, any other value by a stand-in word. It comes with the names of the
/// constants that took part, which is empty when the call names none. It is
/// `None` when the call does not open with a string literal.
fn formatted(
    call: &str,
    constants: &BTreeMap<String, Vec<(usize, String)>>,
    file: usize,
) -> Option<(String, BTreeSet<String>)> {
    let start = call.find(|c: char| !c.is_whitespace())?;
    if !opens_literal(call, start) {
        return None;
    }
    let (template, end) = literal(call, start);
    let positional = arguments(&call[end..]);
    let constant = |expr: &str| {
        let name = expr.rsplit("::").next()?;
        Some((name.to_owned(), value_of(constants, name, file)?))
    };
    let mut out = String::new();
    let mut used = BTreeSet::new();
    let mut next = 0;
    let mut rest = template.as_str();
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        let close = tail.find('}').unwrap();
        let hole = tail[1..close].split(':').next().unwrap();
        let expr = if hole.is_empty() {
            next += 1;
            positional.get(next - 1).copied()
        } else if let Ok(n) = hole.parse::<usize>() {
            positional.get(n).copied()
        } else {
            Some(hole)
        };
        match expr.and_then(constant) {
            Some((name, value)) => {
                out.push_str(value);
                used.insert(name);
            }
            None => out.push('x'),
        }
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    Some((out, used))
}

/// The hints that the scanned code writes, by their English text.
struct Hints {
    /// Hints made from a constant: the place, and the names of the
    /// constants that took part.
    from_constants: BTreeMap<String, (String, BTreeSet<String>)>,
    /// Hints written in the call itself, as a literal or in a `format!`
    /// with no constant: the place they are written.
    inline: BTreeMap<String, String>,
}

fn hints(sources: &[Source]) -> Hints {
    let constants = constants(sources);
    let mut from_constants: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    let mut inline: BTreeMap<String, String> = BTreeMap::new();
    for (file, source) in sources.iter().enumerate() {
        let text = &source.text;
        let short = source.path.display();
        for (at, _) in text.match_indices(".with_hint(") {
            let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
            if text[line_start..at].trim_start().starts_with("//") {
                continue;
            }
            let argument = inside(text, at + ".with_hint".len());
            let line = text[..at].lines().count();
            let place = format!("{short}:{line}");
            let trimmed = argument.trim_start();
            if trimmed.starts_with("format!(") {
                let call = inside(trimmed, "format!".len());
                if let Some((hint, names)) = formatted(call, &constants, file) {
                    if names.is_empty() {
                        inline.entry(hint).or_insert(place);
                    } else {
                        from_constants.entry(hint).or_insert((place, names));
                    }
                }
                continue;
            }
            if opens_literal(trimmed, 0) {
                let (hint, _) = literal(trimmed, 0);
                inline.entry(hint).or_insert(place);
                continue;
            }
            for name in capital_names(argument) {
                if let Some(value) = value_of(&constants, name, file) {
                    from_constants
                        .entry(value.to_owned())
                        .or_insert((place.clone(), BTreeSet::from([name.to_owned()])));
                }
            }
        }
    }
    for (name, all) in &constants {
        if name.ends_with("_HINT") {
            for (file, value) in all {
                let place = sources[*file].path.display().to_string();
                from_constants
                    .entry(value.clone())
                    .or_insert((place, BTreeSet::from([name.clone()])));
            }
        }
    }
    Hints {
        from_constants,
        inline,
    }
}

#[test]
fn every_hint_made_from_a_constant_is_translated() {
    let _turn = language_turn();
    let sources = sources();
    let hints = hints(&sources).from_constants;
    // The scan finds the hints that it is known to find, so a scan that
    // finds nothing cannot pass.
    let named: BTreeSet<&str> = hints
        .values()
        .flat_map(|(_, names)| names.iter().map(String::as_str))
        .collect();
    for known in [
        "NEEDS_READER",
        "NO_ANSWER",
        "STARTS_OVER",
        "NEWER_FORMAT_HINT",
    ] {
        assert!(
            named.contains(known),
            "the scan did not find {known}: {named:?}"
        );
    }
    let mut untranslated = Vec::new();
    for language in [Language::Ru, Language::ZhHans] {
        set_language(language);
        for (hint, (place, names)) in &hints {
            if message(hint) == *hint {
                untranslated.push(format!("{language:?}, {place} ({names:?}): {hint}"));
            }
        }
    }
    set_language(Language::En);
    assert!(
        untranslated.is_empty(),
        "these hints come back in English; add a row for each to loveletter-ui-text's \
         messages.rs:\n{}",
        untranslated.join("\n")
    );
}

/// The hints written inline that still come back in English in a language
/// that lacks them. Most hints are written straight into the `.with_hint(…)`
/// call, and none of them has a row yet. This is a ceiling that only moves
/// down: a hint given a row lowers the count, and a new hint written in
/// English raises it past the ceiling, which fails. Measured 2026-11-09:
/// 313 of the 475 inline hints come back in English in Russian or in
/// Chinese.
const UNTRANSLATED_INLINE_HINTS: usize = 313;

#[test]
fn every_hint_written_inline_is_translated() {
    let _turn = language_turn();
    let sources = sources();
    let inline = hints(&sources).inline;
    // The scan finds the hints that it is known to find, so a scan that
    // finds nothing cannot pass.
    let known = "Run `font join on` first.";
    assert!(
        inline.contains_key(known),
        "the scan did not find `{known}`"
    );
    let mut untranslated: BTreeMap<&str, (Vec<&str>, &str)> = BTreeMap::new();
    for language in [Language::Ru, Language::ZhHans] {
        set_language(language);
        for (hint, place) in &inline {
            if message(hint) == *hint {
                let name = match language {
                    Language::Ru => "Russian",
                    Language::ZhHans => "Chinese",
                    Language::En => unreachable!("English needs no row"),
                };
                untranslated
                    .entry(hint)
                    .or_insert_with(|| (Vec::new(), place))
                    .0
                    .push(name);
            }
        }
    }
    set_language(Language::En);
    assert!(
        untranslated.len() <= UNTRANSLATED_INLINE_HINTS,
        "{} hints written inline come back in English, past the ceiling of \
         {UNTRANSLATED_INLINE_HINTS}; add a row for each to loveletter-ui-text's \
         messages.rs:\n{}",
        untranslated.len(),
        untranslated
            .iter()
            .map(|(hint, (languages, place))| format!("{place} ({}): {hint}", languages.join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
