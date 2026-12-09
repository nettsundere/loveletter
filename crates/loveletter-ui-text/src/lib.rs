//! The captions that both loveletter apps show, in English, Russian and
//! Simplified Chinese.
//!
//! A caption is looked up by its English text, so the source shows the same
//! words as the app, and no caption needs a made-up name. The lookup runs at
//! compile time: `tr!("Cancel")` fails the build if the table has no row for
//! `Cancel`. So every caption that a shell shows has all three languages.
//! The language itself is chosen at run time and can change while the app
//! runs.
//!
//! The CLI does not use this crate: it replies to agents in English JSON.

use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};

pub use loveletter_font::Language;

mod messages;
mod table;

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Use `language` from now on. Captions read after this call use it.
pub fn set_language(language: Language) {
    CURRENT.store(column(language) as u8, Ordering::Relaxed);
}

/// The language that captions are read in now.
pub fn language() -> Language {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Language::Ru,
        2 => Language::ZhHans,
        _ => Language::En,
    }
}

fn column(language: Language) -> usize {
    match language {
        Language::En => 0,
        Language::Ru => 1,
        Language::ZhHans => 2,
    }
}

/// The row of `english` in the table. It is `const`, so that `tr!` resolves
/// it while compiling; a caption with no row stops the build at the call
/// site.
#[doc(hidden)]
pub const fn row(english: &str) -> usize {
    let key = english.as_bytes();
    let mut i = 0;
    while i < table::TABLE.len() {
        let candidate = table::TABLE[i][0].as_bytes();
        if candidate.len() == key.len() {
            let mut j = 0;
            while j < key.len() && candidate[j] == key[j] {
                j += 1;
            }
            if j == key.len() {
                return i;
            }
        }
        i += 1;
    }
    panic!(
        "this caption has no row in loveletter-ui-text's table; add one with all three languages"
    )
}

/// The caption in row `row`, in the current language.
#[doc(hidden)]
pub fn pick(row: usize) -> &'static str {
    table::TABLE[row][column(language())]
}

/// The caption in row `row`, in `language`, for tests and pickers.
pub fn caption_in(language: Language, english: &str) -> Option<&'static str> {
    table::TABLE
        .iter()
        .find(|r| r[0] == english)
        .map(|r| r[column(language)])
}

/// Fill a caption's holes with `args`. English writes `{}` holes, which
/// take the values in order. A translation whose word order differs numbers
/// its holes (`{1}`, `{0}`), and each takes the value of that number.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let values: Vec<String> = args.iter().map(ToString::to_string).collect();
    fill_numbered(template, &values)
}

/// A message from the font crates, in the current language. The font crates
/// write English to every caller (the CLI replies to agents), and the apps
/// pass what they show through here. This function matches the message
/// against each English template. The values in its `{}` holes carry into
/// the translation, which may number them (`{1}`) where its word order
/// differs. When the CLI words a next step as a flag or a command, this
/// function returns it in the apps' words, in English too. A message with
/// no template, or a language with nothing to change, comes back as it was.
pub fn message(english: &str) -> String {
    let column = column(language());
    for row in messages::APP_MESSAGES {
        if let Some(values) = match_template(row[0], english) {
            return fill_numbered(row[column + 1], &values);
        }
    }
    if column == 0 {
        return english.to_owned();
    }
    for row in messages::MESSAGES {
        if let Some(values) = match_template(row[0], english) {
            return fill_numbered(row[column], &values);
        }
    }
    english.to_owned()
}

/// The values in `text`'s holes, if `text` matches `template`.
fn match_template(template: &str, text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = template.split("{}").collect();
    if parts.len() == 1 {
        return (template == text).then(Vec::new);
    }
    let first = parts[0];
    let last = parts[parts.len() - 1];
    let mut rest = text.strip_prefix(first)?;
    rest = rest.strip_suffix(last)?;
    let mut values = Vec::new();
    for middle in &parts[1..parts.len() - 1] {
        let at = rest.find(middle)?;
        values.push(rest[..at].to_owned());
        rest = &rest[at + middle.len()..];
    }
    values.push(rest.to_owned());
    Some(values)
}

/// Fill `{}` holes in order, or `{0}`, `{1}` holes by number.
fn fill_numbered(template: &str, values: &[String]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if after[..close].chars().all(|c| c.is_ascii_digit()) => {
                let index = if close == 0 {
                    next += 1;
                    next - 1
                } else {
                    after[..close].parse().unwrap_or(usize::MAX)
                };
                out.push_str(values.get(index).map_or("", String::as_str));
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A caption in the current language: `tr!("Cancel")`.
#[macro_export]
macro_rules! tr {
    ($english:literal) => {{
        const ROW: usize = $crate::row($english);
        $crate::pick(ROW)
    }};
}

/// A caption with values: `trf!("Imported {} letters.", count)`.
#[macro_export]
macro_rules! trf {
    ($english:literal, $($arg:expr),+ $(,)?) => {
        $crate::fill($crate::tr!($english), &[$(&$arg as &dyn ::std::fmt::Display),+])
    };
}

/// The glyphs built on one glyph, as the apps' Delete Glyph question lists
/// them. Each comes with how it is built on that glyph:
/// `uni3041 (part), o_k (ligature)`. The first few are named and the rest
/// are counted.
pub fn built_on(dependents: &[loveletter_font::dependents::Dependent]) -> String {
    use loveletter_font::dependents::ReferenceKind;
    const NAMED: usize = 8;
    let named: Vec<String> = dependents
        .iter()
        .take(NAMED)
        .map(|d| {
            let how = match d.kind {
                ReferenceKind::Part => tr!("part"),
                ReferenceKind::Ligature => tr!("ligature"),
                ReferenceKind::RunPiece => tr!("run piece"),
                ReferenceKind::Alternate => tr!("alternate"),
                ReferenceKind::PositionForm => tr!("position form"),
                ReferenceKind::Conjunct => tr!("conjunct"),
                ReferenceKind::Form => tr!("form"),
                ReferenceKind::Structure => tr!("composed from it"),
            };
            trf!("{} ({})", d.glyph, how)
        })
        .collect();
    let list = named.join(", ");
    match dependents.len().saturating_sub(NAMED) {
        0 => list,
        more => trf!("{} and {} more", list, more),
    }
}

// Why not the CLI or the UI: these tests read every row of the translation tables at once. A
// window shows one message at a time, and only when its case comes up.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_keeps_its_holes_and_says_something() {
        for r in table::TABLE {
            let holes_in_english = r[0].matches("{}").count();
            for (i, text) in r.iter().enumerate() {
                assert!(!text.trim().is_empty(), "{r:?}");
                assert_eq!(holes(text), holes_in_english, "column {i} of {r:?}");
            }
        }
    }

    #[test]
    fn a_caption_that_numbers_its_holes_takes_each_value_by_its_number() {
        assert_eq!(fill("{} of {}", &[&3, &"nine"]), "3 of nine");
        assert_eq!(fill("{1} 组中 {0} 个", &[&3, &2]), "2 组中 3 个");
        // A brace that is not a hole stays.
        assert_eq!(fill("{a} {}", &[&1]), "{a} 1");
    }

    /// There is one language per process, so tests that change it take
    /// turns.
    static LANGUAGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn holes(text: &str) -> usize {
        let numbered = (0..10)
            .filter(|i| text.contains(&format!("{{{i}}}")))
            .count();
        text.matches("{}").count() + numbered
    }

    #[test]
    fn every_message_keeps_its_holes() {
        for r in messages::MESSAGES {
            let holes_in_english = r[0].matches("{}").count();
            for (i, text) in r.iter().enumerate() {
                assert!(!text.trim().is_empty(), "{r:?}");
                assert_eq!(holes(text), holes_in_english, "column {i} of {r:?}");
            }
        }
    }

    #[test]
    fn messages_are_translated_with_their_values() {
        let _turn = LANGUAGE.lock().unwrap_or_else(|e| e.into_inner());
        set_language(Language::Ru);
        assert_eq!(message("glyph `zed` does not exist"), "глифа `zed` нет");
        assert_eq!(
            message("Run `glyph unbake` first."),
            "Сначала выполните `glyph unbake`."
        );
        // A message with no template comes back as it was.
        assert_eq!(message("something new"), "something new");
        // A comparison remark whose values change places in Russian.
        assert_eq!(
            message(
                "the foot at x 466 of `n` has no flange where 43 of the font's 48 lowercase feet have one"
            ),
            "у ножки `n` на x 466 нет фланца, а у 43 из 48 строчных ножек шрифта он есть"
        );
        set_language(Language::ZhHans);
        assert_eq!(
            message("no handle `s0.p1` on `l`"),
            "`l` 上没有控制点 `s0.p1`"
        );
        // A review remark whose values change places in the translation.
        assert_eq!(
            message("stroke `stem` pokes 7.7 units past the edge of `arm`"),
            "笔画 `stem` 超出 `arm` 的边缘 7.7 个单位"
        );
        set_language(Language::En);
        assert_eq!(
            message("glyph `zed` does not exist"),
            "glyph `zed` does not exist"
        );
    }

    /// A backticked span with a space in it is a command to type, and
    /// `--` starts a flag: neither belongs in a window.
    fn names_cli(text: &str) -> bool {
        text.contains("--")
            || text
                .split('`')
                .skip(1)
                .step_by(2)
                .any(|span| span.contains(' '))
    }

    #[test]
    fn every_app_message_keeps_its_holes_and_names_no_cli() {
        for r in messages::APP_MESSAGES {
            assert!(
                names_cli(r[0]) || r[0].contains('`'),
                "{r:?} is no CLI wording"
            );
            let in_english = holes(r[1]);
            for (i, text) in r.iter().enumerate().skip(1) {
                assert!(!text.trim().is_empty(), "{r:?}");
                assert_eq!(holes(text), in_english, "column {i} of {r:?}");
                assert!(!names_cli(text), "column {i} of {r:?} names the CLI");
            }
        }
    }

    /// The refusals that the Make Alternate and Add Standard Features sheets
    /// show, as the font crates word them, give the next step in the apps'
    /// words in every language.
    #[test]
    fn alternate_errors_in_the_apps_name_no_cli() {
        let _turn = LANGUAGE.lock().unwrap_or_else(|e| e.into_inner());
        let shown = [
            "only a stylistic set carries a name of its own, and `salt` is not one",
            "Name a set ss01 to ss20, or leave --name out.",
            "a stylistic set's name is a short line of text",
            "Use one to 64 characters on one line, as in \"Swash capitals\".",
            "`frac` is a rule over numr and dnom, so no glyph is an alternate under it",
            "`font features add frac` makes what it needs from the font's own glyphs.",
            "a language's own form needs the language",
            "Pass it, as in `glyph alternate ve.loclBGR --of ve --feature locl --language BGR`.",
            "only `locl` takes a language, and `salt` is not it",
            "Leave --language out, or use --feature locl.",
            "glyph `U.salt` cannot be an alternate of itself",
            "Name the glyph it stands in for with --of.",
            "`U.salt` is an alternate itself, so it cannot have one",
            "Make the glyph an alternate of the glyph the text types, under another feature.",
            "`U` has an alternate of its own (`U.salt`), so it cannot be one",
            "Remove that first: `glyph alternate U.salt --remove`.",
            "`U` already has an alternate under salt: `U.alt`",
            "A feature switches one glyph in for each glyph: put this one in a stylistic set (ss01 to ss20) instead.",
            "`U.salt` is not an alternate",
            "`font features` lists the alternates the font has.",
            "`BGX` is not a language whose forms `locl` carries here",
            "Use a language tag, BCP 47 or OpenType: ja (JAN), zh-Hans (ZHS), zh-Hant (ZHT), zh-HK (ZHH), ko (KOR), bg (BGR), sr (SRB), mk (MKD), ru (RUS), uk (UKR), be (BEL), tr (TRK), az (AZE), crh (CRT), kk (KAZ), tt (TAT), ro (ROM), mo (MOL), ca (CAT), nl (NLD), pl (PLK).",
            "`locl` follows the language of the text rather than a switch",
            "Pass the language instead, as in --language BGR.",
            "name the features to make",
            "For example `font features add smcp c2sc frac tnum zero`.",
            "`swsh` is drawn by hand, not made from the font's own glyphs",
            "Draw the form and run `glyph alternate <glyph> --of <base> --feature swsh`; `font features add` makes zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp, c2sc and locl.",
            "Draw the figures and letters first (`glyph derive --all` accepts the template's).",
            "the fraction slash: draw `slash` (/) or `fraction` (U+2044), then make frac again",
            "the Bulgarian forms of в г д ж з и й л п т ц ш щ ю: draw each, then `glyph alternate <name> --of <letter> --feature locl --language BGR`",
        ];
        for language in [Language::En, Language::Ru, Language::ZhHans] {
            set_language(language);
            for english in shown {
                let said = message(english);
                assert!(!names_cli(&said), "{language:?}: {english} -> {said}");
            }
        }
        set_language(Language::En);
        assert_eq!(
            message("Remove that first: `glyph alternate U.salt --remove`."),
            "Select U.salt and use Remove Alternate on it first."
        );
    }

    #[test]
    fn no_english_caption_has_two_rows() {
        let mut seen = std::collections::HashSet::new();
        for r in table::TABLE {
            assert!(seen.insert(r[0]), "{:?} twice", r[0]);
        }
    }

    #[test]
    fn captions_follow_the_language_and_fill_their_holes() {
        let _turn = LANGUAGE.lock().unwrap_or_else(|e| e.into_inner());
        set_language(Language::Ru);
        assert_eq!(tr!("File"), "Файл");
        assert_eq!(trf!("Imported {} letters.", 3), "Импортировано букв: 3.");
        set_language(Language::ZhHans);
        assert_eq!(tr!("File"), "文件");
        set_language(Language::En);
        assert_eq!(tr!("File"), "File");
        assert_eq!(caption_in(Language::Ru, "Cancel"), Some("Отменить"));
    }

    /// Every sentence that `kern explain` writes reaches its own row. No
    /// earlier template matches it, and its values carry over in order.
    #[test]
    fn a_pair_explained_is_said_in_every_language() {
        let _turn = LANGUAGE.lock().unwrap_or_else(|e| e.into_inner());
        let said_by_explain = |english: &str| {
            [
                " is kerned ",
                " is not kerned: ",
                " is never kerned: ",
                " are never kerned",
                " and is never kerned",
                "it is left to its spacing",
                "there is nothing to measure",
                "the font holds ",
                "the font agrees: ",
                "text shows ",
                " back to the measure.",
                " to kern the font again.",
                " to kern the font.",
            ]
            .iter()
            .any(|mark| english.contains(mark))
        };
        let mut rows = 0;
        for row in messages::MESSAGES.iter().filter(|r| said_by_explain(r[0])) {
            rows += 1;
            let values: Vec<String> = (0..row[0].matches("{}").count())
                .map(|i| format!("v{i}"))
                .collect();
            let english = fill_numbered(row[0], &values);
            for (language, column) in [(Language::Ru, 1), (Language::ZhHans, 2)] {
                set_language(language);
                assert_eq!(
                    message(&english),
                    fill_numbered(row[column], &values),
                    "{english}"
                );
            }
        }
        set_language(Language::En);
        assert!(rows >= 40, "only {rows} rows of `kern explain` found");
    }
}
