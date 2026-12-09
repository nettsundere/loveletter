//! Short forms: a letter drawn without the part that goes below the
//! baseline, for when a mark sits below it. Thai ญ and ฐ end in a tail
//! under the line, and a vowel below (ุ ู ฺ) would run into it. Text then
//! takes ญ and ฐ without their tails.
//!
//! A short form is the glyph named for its letter with `.short` added
//! (`yo_ying.short` for `yo_ying`). A mark below is a glyph that attaches
//! to a base by a `_bottom` anchor. The compiled font gets the rule as
//! `ccmp`, and the layout applies the same rule, so the apps show what a
//! text engine sets.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::Font;

/// The ending that names a letter's short form.
pub const SHORT: &str = ".short";

/// Whether `name` is the short form of a letter that the font draws.
pub fn is_short_form(font: &Font, name: &str) -> bool {
    name.strip_suffix(SHORT)
        .is_some_and(|base| font.glyphs.contains_key(base))
}

/// The short forms of a font, and the marks that call for them.
#[derive(Debug, Default)]
pub struct ShortForms<'a> {
    /// Each letter that has a short form, and that form.
    forms: BTreeMap<&'a str, &'a str>,
    /// The marks that attach below a letter.
    below: BTreeSet<&'a str>,
}

impl<'a> ShortForms<'a> {
    /// The short forms that `font` draws, each for a letter it also draws.
    pub fn of(font: &'a Font) -> ShortForms<'a> {
        let forms: BTreeMap<&str, &str> = font
            .glyphs
            .keys()
            .filter_map(|name| {
                let base = name.strip_suffix(SHORT)?;
                let (base, _) = font.glyphs.get_key_value(base)?;
                Some((base.as_str(), name.as_str()))
            })
            .collect();
        if forms.is_empty() {
            return ShortForms::default();
        }
        let below = font
            .ordered_glyphs()
            .filter(|g| g.anchors.iter().any(|a| a.name == "_bottom"))
            .map(|g| g.name.as_str())
            .collect();
        ShortForms { forms, below }
    }

    /// Whether the font has no short form that a mark below could call for.
    pub fn is_empty(&self) -> bool {
        self.forms.is_empty() || self.below.is_empty()
    }

    /// Put each letter that a mark below follows in its short form.
    pub fn apply(&self, named: &mut [Option<&'a str>]) {
        if self.is_empty() {
            return;
        }
        for i in 0..named.len().saturating_sub(1) {
            let below_next = named[i + 1].is_some_and(|n| self.below.contains(n));
            if let (true, Some(name)) = (below_next, named[i])
                && let Some(short) = self.forms.get(name)
            {
                named[i] = Some(short);
            }
        }
    }
}

/// The `ccmp` code that puts a letter in its short form before a mark
/// below it. Empty when the font has no short form, or no mark below.
pub fn feature_code(font: &Font) -> String {
    let forms = ShortForms::of(font);
    if forms.is_empty() {
        return String::new();
    }
    let below: Vec<&str> = forms.below.iter().copied().collect();
    let mut out = format!(
        "@loveletter_below = [{}];\nfeature ccmp {{\n",
        below.join(" ")
    );
    for (base, short) in &forms.forms {
        out.push_str(&format!("    sub {base}' @loveletter_below by {short};\n"));
    }
    out.push_str("} ccmp;\n");
    out
}

// Why not the CLI or the UI: moves up to the CLI: the CLI can build a blank font with ญ and ุ
// but no short form; no reply yet shows the feature code that the build writes.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Anchor, Glyph, Metrics};

    #[test]
    fn a_font_without_short_forms_writes_no_code() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        let mut mark = Glyph::new("sara_u", vec!['\u{0E38}'], 0.0);
        mark.anchors = vec![Anchor {
            name: "_bottom".into(),
            x: 0.0,
            y: 0.0,
        }];
        font.insert_glyph(mark);
        font.insert_glyph(Glyph::new("yo_ying", vec!['\u{0E0D}'], 790.0));
        assert!(ShortForms::of(&font).is_empty());
        assert_eq!(feature_code(&font), "");
    }
}
