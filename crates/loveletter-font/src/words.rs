//! The words that people read, by frequency, with one list per script.
//! When loveletter solves spacing and kerning from words rather than from
//! pairs, it measures them on these words. Each list was counted from
//! public-domain texts, and the file names its sources and licence. Each list
//! was trimmed to the entries that matter. The lists ship with the crate,
//! so no font ever depends on a download.
//!
//! Chinese has no words to count, so its list holds character pairs,
//! punctuation included: the characters that stand next to each other on a Chinese line.

use std::sync::OnceLock;

use serde::Deserialize;

const EN: &str = include_str!("words/en.json");
const RU: &str = include_str!("words/ru.json");
const ZH: &str = include_str!("words/zh.json");

/// One script's list: where it came from, and its entries, most frequent
/// first, as `(word, count)`.
#[derive(Debug, Clone, Deserialize)]
pub struct WordList {
    pub about: String,
    pub sources: Vec<String>,
    pub licence: String,
    pub total_tokens: u64,
    pub entries: Vec<(String, u32)>,
}

fn parse(json: &'static str) -> WordList {
    // The files are part of the crate, so a malformed one is a build defect.
    // The unit test below reads every one.
    serde_json::from_str(json).unwrap_or_else(|e| unreachable!("a word list is malformed: {e}"))
}

/// The list for a script, named the way that `script_of_glyph` names it (`latin`,
/// `cyrillic`, `han`), or `None` for a script that has no list.
pub fn frequent(script: &str) -> Option<&'static WordList> {
    static EN_LIST: OnceLock<WordList> = OnceLock::new();
    static RU_LIST: OnceLock<WordList> = OnceLock::new();
    static ZH_LIST: OnceLock<WordList> = OnceLock::new();
    match script {
        "latin" => Some(EN_LIST.get_or_init(|| parse(EN))),
        "cyrillic" => Some(RU_LIST.get_or_init(|| parse(RU))),
        "han" => Some(ZH_LIST.get_or_init(|| parse(ZH))),
        _ => None,
    }
}

/// The short name that reports use for the list (`en`, `ru`, `zh`).
pub fn list_name(script: &str) -> Option<&'static str> {
    match script {
        "latin" => Some("en"),
        "cyrillic" => Some("ru"),
        "han" => Some("zh"),
        _ => None,
    }
}

/// Every script that has a list.
pub const SCRIPTS_WITH_LISTS: [&str; 3] = ["latin", "cyrillic", "han"];

// Why not the CLI or the UI: the CLI only reads the shipped word lists. This test checks once
// that each list parses, runs most frequent first, and names its sources and licence.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_list_parses_is_ordered_and_names_its_sources() {
        for script in SCRIPTS_WITH_LISTS {
            let list = frequent(script).unwrap_or_else(|| unreachable!());
            assert!(list.entries.len() >= 1000, "{script}");
            assert!(!list.sources.is_empty() && list.licence.contains("public domain"));
            assert!(
                list.entries.windows(2).all(|w| w[0].1 >= w[1].1),
                "{script} is not most-frequent first"
            );
        }
        assert_eq!(
            frequent("latin").map(|l| l.entries[0].0.as_str()),
            Some("the")
        );
        assert_eq!(
            frequent("cyrillic").map(|l| l.entries[0].0.as_str()),
            Some("и")
        );
        assert!(frequent("thai").is_none());
    }
}
