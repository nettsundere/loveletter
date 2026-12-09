//! A capital whose ink passes its own advance: Г's arm, Т's bar, Ґ's flag
//! reaching past the right edge of the box. Without a kern, such a letter
//! collides with the next capital (Г·Н, Т·П). No kern can repair what it
//! does to Г·Р: a kern moves the whole next letter, and the hole under the
//! arm moves with it. The overhang helps the pairs that should tuck under
//! the arm (Г·о, Т·а). But kerning should handle those, pair by pair. The
//! advance should not, because every neighbour pays for it. So loveletter
//! does three things:
//! - the review names a capital that overhangs by more than a serif's width,
//!   with the sidebearing that puts its ink back inside its advance;
//! - for a pair that contains such a letter, `kern explain` reports that the
//!   letter's shape, not its kern, is the problem;
//! - `font space --from-words` never gives a capital such a sidebearing in
//!   the first place.
//!
//! All of this is measured in the upright frame: an italic's leaning tops
//! cross its advance by design, as `check` measures them.

use serde::Serialize;

use crate::Result;
use crate::model::{Font, Glyph, GlyphStatus};
use crate::review::{Finding, Severity};
use crate::spacing::{KernModel, body_edges, sidebearings_for};

/// A capital's ink past its advance on one side.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Overhang {
    pub glyph: String,
    /// `left` or `right`: the side of the advance that the ink passes.
    pub side: &'static str,
    /// By how much, in font units, in the upright frame.
    pub by: f64,
    /// How far a capital may pass its advance: a serif's width in this font,
    /// and at least a quarter of the pen width (see [`overhang_allowance`]).
    pub allowed: f64,
    /// The command that puts the ink back inside the advance.
    pub fix: String,
}

/// How far a capital's ink may pass its advance before it is an overhang.
/// The allowance is how far a serif stands out of the font's capital stems,
/// as the kerning measure finds it. For a sans, which has no serif, it is at
/// least a quarter of the pen width. In the templates, the open side of a
/// round capital (С, Э, Є) reaches a tenth of a pen width past its
/// sidebearing by design. An arm (Г, Т) reaches half a pen width and more.
pub fn overhang_allowance(font: &Font) -> f64 {
    let serif = KernModel::default()
        .in_font(font, None)
        .map(|m| m.serif[1])
        .unwrap_or(0.0);
    serif.max(font.style.pen.width / 4.0)
}

/// Whether the glyph is a capital letter that the review and the spacing
/// hold to its advance: a drawn letter of its own at an uppercase code point,
/// not a joined form, a variant or a ligature.
pub(crate) fn is_capital_letter(font: &Font, glyph: &Glyph) -> bool {
    glyph.status != GlyphStatus::Placeholder
        && !glyph.outline.is_empty()
        && glyph.ligature_of.is_empty()
        && glyph.unicodes.iter().any(|c| c.is_uppercase())
        && crate::cursive::JoinForm::of_glyph(glyph).is_none()
        && !crate::natural_variation::is_variant(font, &glyph.name)
}

/// The sides on which a capital's body passes its advance by more than
/// the allowance, with the sidebearing that would put it back. That is the
/// sidebearing from the font's own spacing rule, where it keeps the ink
/// inside, else 0. Empty for any other glyph, and for a capital inside its
/// advance.
pub fn capital_overhangs(font: &Font, glyph: &Glyph) -> Result<Vec<Overhang>> {
    if !is_capital_letter(font, glyph) {
        return Ok(Vec::new());
    }
    let upright = font.upright_glyph(glyph);
    let Some((body_left, body_right)) = body_edges(font, &upright)? else {
        return Ok(Vec::new());
    };
    let allowed = overhang_allowance(font);
    // The fix is given in the frame that `glyph set-sidebearings` takes,
    // which is the drawing's. An italic's drawn sidebearing differs from its
    // upright one by a constant per side, because a shear moves nothing
    // sideways at the line that it leans about. So a sidebearing wanted
    // upright is that much more or less as drawn.
    let wanted = sidebearings_for(font, glyph, &crate::spacing::font_rule(font))?;
    let (drawn_left, drawn_right) = glyph.sidebearings()?.unwrap_or((0.0, 0.0));
    let (upright_left, upright_right) = upright.sidebearings()?.unwrap_or((0.0, 0.0));
    let mut out = Vec::new();
    for (side, by, flag, rule_gives, offset) in [
        (
            "left",
            -body_left,
            "--left",
            wanted.map(|w| w.0),
            drawn_left - upright_left,
        ),
        (
            "right",
            body_right - upright.advance,
            "--right",
            wanted.map(|w| w.1),
            drawn_right - upright_right,
        ),
    ] {
        if by <= allowed {
            continue;
        }
        // The spacing rule's own sidebearing where it keeps the ink inside
        // the advance (measured upright), else the edge itself.
        let sidebearing = rule_gives
            .filter(|s| s - offset >= 0.0)
            .unwrap_or(offset)
            .round()
            + 0.0;
        out.push(Overhang {
            glyph: glyph.name.clone(),
            side,
            by: (by * 10.0).round() / 10.0,
            allowed: (allowed * 10.0).round() / 10.0,
            fix: format!("glyph set-sidebearings {} {flag} {sidebearing}", glyph.name),
        });
    }
    Ok(out)
}

/// The review's finding for each side that a capital overhangs on.
pub(crate) fn findings(font: &Font, glyph: &Glyph) -> Result<Vec<Finding>> {
    Ok(capital_overhangs(font, glyph)?
        .into_iter()
        .map(|o| Finding {
            code: "capital_overhang".into(),
            severity: Severity::Medium,
            message: format!(
                "the ink of `{}` passes its advance by {} on the {}, more than a serif's width ({}): unkerned it collides with the next capital, and no kern can fill the hole its arm leaves beside a letter it is pushed apart from; give the side a sidebearing and let kerning tuck the lowercase under the arm pair by pair",
                o.glyph, o.by, o.side, o.allowed
            ),
            fix: o.fix,
        })
        .collect())
}

/// The sentence that `kern explain` adds for a pair whose left glyph
/// overhangs on the right, or whose right glyph overhangs on the left. The
/// sentence says that the shape, not the kern, is the problem. Empty where
/// neither glyph overhangs.
pub(crate) fn explain(font: &Font, left: &str, right: &str) -> Result<(Vec<Overhang>, String)> {
    let mut found = Vec::new();
    for (name, facing) in [(left, "right"), (right, "left")] {
        let Some(glyph) = font.glyphs.get(name) else {
            continue;
        };
        found.extend(
            capital_overhangs(font, glyph)?
                .into_iter()
                .filter(|o| o.side == facing),
        );
    }
    let said: Vec<String> = found
        .iter()
        .map(|o| {
            format!(
                ". `{}` overhangs its advance by {} on the {}: a kern cannot fill a hole its arm makes, it only moves the next letter with the hole; `{}` puts the ink inside the advance, and the pairs that want to tuck under the arm are kerned pair by pair",
                o.glyph, o.by, o.side, o.fix
            )
        })
        .collect();
    Ok((found, said.concat()))
}

// Why not the CLI or the UI: moves up to the CLI: `glyph review` on latin-basic, upright and
// in an italic style, would show the same; the CLI test checks Cyrillic overhangs so far.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    // An italic's leaning top is not an overhang, and a lowercase letter's
    // hook (f, r) is never one.
    use super::*;
    use crate::model::Metrics;
    use crate::ops::apply;
    use crate::template;

    fn latin() -> Font {
        let t = template::builtin("latin-basic").unwrap();
        let mut font =
            Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap();
        let op = crate::ops::derive_all_op(&font).unwrap();
        apply(&mut font, &op).unwrap();
        font
    }

    #[test]
    fn a_lowercase_hook_and_a_capital_inside_its_advance_are_no_overhang() {
        let font = latin();
        for name in ["f", "r", "T", "H"] {
            let glyph = font.glyph(name).unwrap();
            assert!(
                capital_overhangs(&font, glyph).unwrap().is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_capital_whose_bar_passes_its_advance_is_named_with_the_way_back() {
        let mut font = latin();
        // The bar 40 units further past the advance than the allowance.
        let allowance = overhang_allowance(&font);
        let right = font.glyph("T").unwrap().sidebearings().unwrap().unwrap().1;
        let t = font.glyph_mut("T").unwrap();
        t.advance -= right + allowance + 40.0;
        let glyph = font.glyph("T").unwrap();
        let found = capital_overhangs(&font, glyph).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].side, "right");
        assert!(found[0].by > found[0].allowed, "{found:?}");
        assert!(
            found[0]
                .fix
                .starts_with("glyph set-sidebearings T --right ")
        );
        let (_, said) = explain(&font, "T", "H").unwrap();
        assert!(said.contains("`T` overhangs its advance by"), "{said}");
        // On the other side of the pair the bar faces nothing, so the
        // explanation adds nothing.
        let (_, said) = explain(&font, "H", "T").unwrap();
        assert!(said.is_empty(), "{said}");
    }

    #[test]
    fn an_italic_reads_its_capitals_upright() {
        let mut font = latin();
        font.metrics.italic_angle = -12.0;
        let slant = font.metrics.slant();
        for glyph in font.glyphs.values_mut() {
            for c in &mut glyph.outline {
                c.path =
                    crate::model::SvgPath::from_bezpath(&(slant * c.path.to_bezpath().unwrap()));
            }
        }
        for name in ["T", "H", "V"] {
            let glyph = font.glyph(name).unwrap();
            assert!(
                capital_overhangs(&font, glyph).unwrap().is_empty(),
                "{name}: {:?}",
                capital_overhangs(&font, glyph).unwrap()
            );
        }
    }
}
