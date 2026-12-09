//! The Kerning Pairs sheet (Font > Kerning Pairs…): every pair that `kern
//! list` lists, with whether it was set by hand, and a search that narrows
//! the list. The pairs and the search are `loveletter_font::kern_listing`,
//! which `kern list --search` uses too, so a search finds the same pairs in
//! the CLI and in every app. Here is only what the sheet shows.

pub use loveletter_font::kern_listing::{Pair, glyphs_by_character, matching, pairs};
use loveletter_ui_text::{tr, trf};

/// The sheet: Font › Kerning Pairs….
pub const MENU_KERNING_PAIRS: &str = "menu-kerning-pairs";
pub const PAIRS_SHEET: &str = "pairs-sheet";
/// The search: glyph names or characters, as [`matching`] reads them.
pub const PAIRS_SEARCH: &str = "pairs-search";
/// List only the pairs set by hand.
pub const PAIRS_BY_HAND: &str = "pairs-by-hand";
/// List the column pairs, as `kern list --vertical` does.
pub const PAIRS_VERTICAL: &str = "pairs-vertical";
/// How many pairs there are, and how many the search found.
pub const PAIRS_SUMMARY: &str = "pairs-summary";
/// The pairs that the search found, one per line ([`line`]).
pub const PAIRS_TABLE: &str = "pairs-table";
pub const PAIRS_CLOSE: &str = "pairs-close";
/// Mark the chosen pair good (`kern mark <left> <right> good`), or take an
/// agent's pair's good mark back (`kern mark <left> <right> clear`).
pub const PAIRS_MARK_GOOD: &str = "pairs-mark-good";
pub const PAIRS_CLEAR_MARK: &str = "pairs-clear-mark";
/// Why a mark was refused.
pub const PAIRS_ERROR: &str = "pairs-error";

/// One row of the list: pressing it chooses that pair.
pub fn pair_row(index: usize) -> String {
    format!("pair-row-{index}")
}

/// How many pairs the list shows at most. A font can kern tens of thousands
/// of pairs, which no person reads in a list: a search narrows them.
pub const LISTED: usize = 300;

/// One pair as the list shows it.
pub fn line(pair: &Pair) -> String {
    let value = format!("{}", pair.value);
    let state = match (&pair.actor, &pair.taught_by) {
        // An agent's pair that a person marked good teaches the voice.
        (Some(actor), Some(_)) => Some(trf!("set by {}, marked good", actor)),
        // An agent's pair waits apart from the voice for a person's mark.
        (Some(actor), None) if !pair.teaches => {
            Some(trf!("set by {}, kept apart from the voice", actor))
        }
        _ if pair.by_hand => Some(tr!("set by hand").to_owned()),
        _ => None,
    };
    match state {
        Some(state) => format!("{} {}  {value} \u{b7} {state}", pair.first, pair.second),
        None => format!("{} {}  {value}", pair.first, pair.second),
    }
}

/// The list as its value: one pair per line, or why there is none.
pub fn value(lines: &[String], total: usize) -> String {
    if !lines.is_empty() {
        lines.join("\n")
    } else if total == 0 {
        tr!("No pairs are kerned yet.").to_owned()
    } else {
        tr!("No pair matches the search.").to_owned()
    }
}

/// The line over the list: how many pairs there are and how many are set
/// by hand, or how many the search found; and that only the first ones are
/// listed, when there are more.
pub fn summary(total: usize, by_hand: usize, matching: usize, searched: bool) -> String {
    let mut line = if searched {
        trf!("{} of {} pairs match", matching, total)
    } else {
        trf!("{} pairs, {} set by hand", total, by_hand)
    };
    if matching > LISTED {
        line.push(' ');
        line.push_str(&trf!(
            "The first {} are listed; search to narrow them.",
            LISTED
        ));
    }
    line
}
