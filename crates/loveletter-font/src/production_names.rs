//! The names that a built font's `post` table gives its glyphs. A glyph's
//! name in the source may be anything that reads well (`a-cy`, `zero-ar`),
//! and PostScript, the Adobe Glyph List and the font stores' gates take only
//! letters, digits, periods and underscores, up to 63, starting with a letter,
//! an underscore or a period. So a glyph whose name is not such a name gets a
//! production name in the build: `uniXXXX` (or `uXXXXX` beyond the first
//! plane) for the code point that it or its base carries, with its suffix
//! kept, as the Glyph List's own rule names glyphs; a glyph with no code point
//! to name it by gets its name with the offending characters made
//! underscores. The source keeps its names; the UFO's `public.postscriptNames`
//! carries the map, and the compiler renames as it writes.

use std::collections::BTreeMap;

use crate::Font;

/// Whether `name` is a glyph name as PostScript and the Adobe Glyph List
/// take it.
pub fn is_postscript_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first = chars.next();
    name.len() <= 63
        && first.is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// The Glyph List's name for a code point: `uni` and four hex digits, or
/// `u` and five or six beyond the first plane.
pub fn name_for_code_point(c: char) -> String {
    let code = c as u32;
    if code <= 0xFFFF {
        format!("uni{code:04X}")
    } else {
        format!("u{code:X}")
    }
}

/// Every glyph whose name is not a PostScript name, with the name that the
/// built font gives it. A glyph the font names properly is not listed.
pub fn production_names(font: &Font) -> BTreeMap<String, String> {
    let mut taken: std::collections::BTreeSet<String> = font.glyphs.keys().cloned().collect();
    let mut out = BTreeMap::new();
    for glyph in font.ordered_glyphs() {
        if is_postscript_name(&glyph.name) {
            continue;
        }
        let (base, suffix) = match glyph.name.split_once('.') {
            Some((base, suffix)) => (base, Some(suffix)),
            None => (glyph.name.as_str(), None),
        };
        let code_point = glyph.unicodes.first().copied().or_else(|| {
            font.glyphs
                .get(base)
                .and_then(|g| g.unicodes.first().copied())
        });
        let mut stem = match code_point {
            Some(c) => name_for_code_point(c),
            None => base
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect::<String>(),
        };
        if !stem
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            stem.insert(0, '_');
        }
        let mut suffix = suffix
            .map(|s| {
                s.chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '.' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>()
            })
            .unwrap_or_default();
        if !suffix.is_empty() {
            suffix.insert(0, '.');
        }
        let mut name = format!("{stem}{suffix}");
        name.truncate(63);
        // Two glyphs may want one production name (a letter and an unencoded
        // twin): the second counts up.
        let mut n = 1;
        while taken.contains(&name) {
            n += 1;
            name = format!("{stem}{suffix}.{n}");
        }
        taken.insert(name.clone());
        out.insert(glyph.name.clone(), name);
    }
    out
}

// Why not the CLI or the UI: the names appear only in a built font, and each case through
// the CLI would need a build of its own; the CLI test builds one font with `a-cy`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Glyph, Metrics};

    #[test]
    fn names_that_postscript_refuses_get_code_point_names_and_keep_their_suffix() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("a", vec!['a'], 500.0));
        font.insert_glyph(Glyph::new("a-cy", vec!['а'], 500.0));
        font.insert_glyph(Glyph::new("a-cy.sc", vec![], 400.0));
        font.insert_glyph(Glyph::new("zero-ar", vec!['٠'], 500.0));
        font.insert_glyph(Glyph::new("odd-name", vec![], 500.0));
        font.insert_glyph(Glyph::new("uni20000.x-y", vec!['𠀀'], 1000.0));
        let names = production_names(&font);
        assert_eq!(names.get("a"), None, "a proper name is kept");
        assert_eq!(names["a-cy"], "uni0430");
        assert_eq!(
            names["a-cy.sc"], "uni0430.sc",
            "the base's code point and the suffix"
        );
        assert_eq!(names["zero-ar"], "uni0660");
        assert_eq!(names["odd-name"], "odd_name");
        assert_eq!(names["uni20000.x-y"], "u20000.x_y");
        assert!(names.values().all(|n| is_postscript_name(n)));
    }

    #[test]
    fn two_glyphs_that_want_one_production_name_are_told_apart() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("uni0430", vec!['а'], 500.0));
        font.insert_glyph(Glyph::new("a-cy", vec!['а'], 500.0));
        let names = production_names(&font);
        assert_eq!(names["a-cy"], "uni0430.2");
    }

    #[test]
    fn a_postscript_name_is_ascii_and_starts_with_a_letter_underscore_or_period() {
        assert!(is_postscript_name(".notdef"));
        assert!(is_postscript_name("uni6D77"));
        assert!(is_postscript_name("a_b.alt1"));
        assert!(!is_postscript_name("1a"));
        assert!(!is_postscript_name("a-cy"));
        assert!(!is_postscript_name("é"));
        assert!(!is_postscript_name(&"a".repeat(64)));
    }
}
