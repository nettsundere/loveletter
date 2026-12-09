//! What a Han part can be drawn from when the font lacks it: another
//! character that looks like it. `font compose --han --missing` composes such
//! a part from the one that the font draws (戶 from 户, ⻀ from 艹, 氺 from 水)
//! instead of adding a placeholder cross.
//!
//! Only alternatives that look like the part count, never those that only
//! mean the same. A simplified 贝 standing for 貝 would change how every
//! character built on it reads. The alternatives come from two places:
//!
//! - the position forms that the tool knows
//!   ([`crate::han_structure::BUILT_IN_FORMS`]: 氵 氺 and 水 are one part in
//!   three places);
//! - the Unicode Character Database (`han_variants.txt`, under the Unicode
//!   License v3, with its notice at the top). It gives the unified ideograph
//!   that a radical or a stroke is drawn as (`EquivalentUnifiedIdeograph.txt`),
//!   the same character in another glyph (Unihan `kZVariant`), and a
//!   character that looks the same (`kSpoofingVariant`). `cargo xtask
//!   han-variants` writes the file again.

use std::collections::HashMap;
use std::sync::OnceLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::han_structure::BUILT_IN_FORMS;

const DATA: &str = include_str!("han_variants.txt");

/// Where the alternatives come from, for a reply.
pub const SOURCE: &str = "the tool's position forms (氵 氺 水), and the Unicode Character Database 18.0.0 (Unicode License v3): EquivalentUnifiedIdeograph.txt, Unihan kZVariant and kSpoofingVariant";

/// How an alternative is related to the part it stands in for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlternativeKind {
    /// One part in another place (氺 below, 氵 on the left, 水 whole).
    PositionForm,
    /// The unified ideograph that a radical or a stroke is drawn as (⻀ is 艹).
    Equivalent,
    /// The same character in another glyph (戶 户).
    SameCharacter,
    /// A character that looks the same (𡈼 壬).
    LooksTheSame,
}

impl AlternativeKind {
    /// The relation in words, for a reply: `<part> is …`.
    pub fn words(self) -> &'static str {
        match self {
            AlternativeKind::PositionForm => "the same part in another place",
            AlternativeKind::Equivalent => {
                "the ideograph Unicode draws it as (EquivalentUnifiedIdeograph)"
            }
            AlternativeKind::SameCharacter => "the same character in another glyph (kZVariant)",
            AlternativeKind::LooksTheSame => "a character that looks the same (kSpoofingVariant)",
        }
    }
}

fn table() -> &'static HashMap<char, Vec<(char, AlternativeKind)>> {
    static TABLE: OnceLock<HashMap<char, Vec<(char, AlternativeKind)>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut out: HashMap<char, Vec<(char, AlternativeKind)>> = HashMap::new();
        for line in DATA.lines().filter(|l| !l.starts_with('#')) {
            let mut fields = line.split('\t');
            let (Some(from), Some(to), Some(kind)) = (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let (Some(from), Some(to)) = (from.chars().next(), to.chars().next()) else {
                continue;
            };
            let kind = match kind {
                "equivalent" => AlternativeKind::Equivalent,
                "z" => AlternativeKind::SameCharacter,
                "spoofing" => AlternativeKind::LooksTheSame,
                _ => continue,
            };
            out.entry(from).or_default().push((to, kind));
        }
        // Put the nearer kinds first.
        for alternatives in out.values_mut() {
            alternatives.sort_by_key(|(_, k)| *k as u8);
        }
        out
    })
}

/// What `part` can be drawn from, nearest first: the other places of the same
/// part (the base before its forms), then the alternatives from Unicode.
pub fn alternatives(part: char) -> Vec<(char, AlternativeKind)> {
    let mut out: Vec<(char, AlternativeKind)> = Vec::new();
    let mut push = |c: char, kind: AlternativeKind| {
        if c != part && !out.iter().any(|(o, _)| *o == c) {
            out.push((c, kind));
        }
    };
    // The bases that this part is a form of, or the part itself as a base. A
    // simplified form (钅) means its base, but it does not look like it.
    let bases: Vec<char> = BUILT_IN_FORMS
        .iter()
        .filter(|k| k.form == part && !k.simplified)
        .map(|k| k.of)
        .chain(BUILT_IN_FORMS.iter().any(|k| k.of == part).then_some(part))
        .collect();
    for base in &bases {
        push(*base, AlternativeKind::PositionForm);
    }
    for base in &bases {
        for k in BUILT_IN_FORMS
            .iter()
            .filter(|k| k.of == *base && !k.simplified)
        {
            push(k.form, AlternativeKind::PositionForm);
        }
    }
    for (c, kind) in table().get(&part).into_iter().flatten() {
        push(*c, *kind);
    }
    out
}

// Why not the CLI or the UI: that the shipped file reads whole and holds its licence notice
// is a fact about the file, which no reply shows.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_alternatives_read_and_the_licence_travels() {
        assert!(DATA.contains("UNICODE LICENSE V3"));
        let rows = DATA.lines().filter(|l| !l.starts_with('#')).count();
        let read: usize = table().values().map(Vec::len).sum();
        assert_eq!(rows, read, "a line of han_variants.txt was not read");
        assert_eq!(
            alternatives('戶').first(),
            Some(&('户', AlternativeKind::SameCharacter))
        );
        assert_eq!(
            alternatives('⻀').first(),
            Some(&('艸', AlternativeKind::PositionForm))
        );
        let water = alternatives('氺');
        assert_eq!(water.first(), Some(&('水', AlternativeKind::PositionForm)));
        assert!(water.iter().any(|(c, _)| *c == '氵'), "{water:?}");
        // A simplified form is not a stand-in, because it reads as another character.
        assert!(alternatives('貝').iter().all(|(c, _)| *c != '贝'));
    }
}
