//! The data inside a joined font that letter-spaces it. A join holds only
//! while nothing is added between the letter that leaves and the letter that
//! it enters. A kern on that pair, or an axis that spaces the letters, opens
//! the join (or crosses it). This happens in every engine that applies them,
//! whatever the preview shows. The other half is the page's own
//! letter-spacing, which only the page can see (`font specimen --check` reads
//! a stylesheet, and the web specimen checks itself in the browser).
//!
//! This module reads only the font's own data, so the check is quick and
//! exact. It reads two things. The first is kerning entries between a glyph
//! that leaves a join and one that is entered at the same height (a pair that
//! joins as it stands). The second is any axis whose purpose is spacing.

use crate::cursive::{ENTRY, EXIT, is_joined};
use crate::layout::{KERN_GROUP_LEFT, KERN_GROUP_RIGHT};
use crate::lint::Problem;
use crate::model::Font;

/// Kerning smaller than this, in font units, makes no change that a reader
/// can see.
const KERN_FELT: f64 = 0.5;
/// How far apart, in font units, an exit and an entry may be in height and
/// still meet.
const MEETS_WITHIN: f64 = 1.0;

/// Every place where the font's own data spaces its joined letters apart.
/// There is one problem per kerning entry that reaches a joined pair
/// (`join_kerned`, on the entry's left side), and one per spacing axis
/// (`join_spacing_axis`). The list is empty for a font that does not join.
pub fn letter_spacing_risks(font: &Font) -> Vec<Problem> {
    if !is_joined(font) {
        return Vec::new();
    }
    // The height at which a glyph leaves or is entered. A pair joins as it
    // stands only where the two heights meet. Otherwise `calt` swaps in the
    // form that is entered at the other height, and the kern does not reach
    // that form.
    let height = |name: &str, anchor: &str| {
        font.glyphs
            .get(name)?
            .anchors
            .iter()
            .find(|a| a.name == anchor)
            .map(|a| a.y)
    };
    let side = |name: &str, prefix: &str| -> Vec<String> {
        match font.groups.get(name) {
            Some(members) if name.starts_with(prefix) => members.clone(),
            _ => vec![name.to_owned()],
        }
    };
    let mut problems = Vec::new();
    for (left, row) in &font.kerning {
        let lefts: Vec<(String, f64)> = side(left, KERN_GROUP_LEFT)
            .into_iter()
            .filter_map(|l| height(&l, EXIT).map(|y| (l, y)))
            .collect();
        if lefts.is_empty() {
            continue;
        }
        for (right, value) in row {
            if value.abs() < KERN_FELT {
                continue;
            }
            let joined: Vec<(String, String)> = side(right, KERN_GROUP_RIGHT)
                .into_iter()
                .filter_map(|r| height(&r, ENTRY).map(|y| (r, y)))
                .flat_map(|(r, entry)| {
                    lefts
                        .iter()
                        .filter(move |(_, exit)| (exit - entry).abs() <= MEETS_WITHIN)
                        .map(move |(l, _)| (l.clone(), r.clone()))
                })
                .collect();
            let Some((l, r)) = joined.first() else {
                continue;
            };
            let does = if *value > 0.0 {
                "opens a gap in"
            } else {
                "pushes the letters across"
            };
            let more = match joined.len() {
                1 => String::new(),
                n => format!(" and {} more joined pairs", n - 1),
            };
            problems.push(Problem {
                glyph: left.clone(),
                code: "join_kerned".into(),
                message: format!(
                    "kerning of {value} between `{left}` and `{right}` {does} the join `{l}`·`{r}`{more}: a joined pair meets at its anchors, and an engine that kerns it letter-spaces it"
                ),
                fix: format!("kern delete {left} {right}"),
            });
        }
    }
    for axis in font.axes.iter().filter(|a| spaces(&a.tag, &a.name)) {
        problems.push(Problem {
            glyph: String::new(),
            code: "join_spacing_axis".into(),
            message: format!(
                "the axis `{}` ({}) spaces the letters of a joined font: away from {} every join opens or crosses",
                axis.name, axis.tag, axis.default
            ),
            fix: "font set-axes without it, or keep the joined letters' spacing the same at every master".into(),
        });
    }
    problems
}

/// Whether any glyph of `lefts` leaves a join at the height at which a
/// glyph of `rights` is entered, in a font that joins. Such a pair joins as
/// it stands, and a kern on it opens or crosses the join. The kerning run
/// asks this of every pair before it writes it, so that it writes no pair
/// that [`letter_spacing_risks`] reports.
pub(crate) fn joins_as_it_stands(font: &Font, lefts: &[String], rights: &[String]) -> bool {
    if !is_joined(font) {
        return false;
    }
    let heights = |names: &[String], anchor: &str| -> Vec<f64> {
        names
            .iter()
            .filter_map(|name| {
                font.glyphs
                    .get(name)?
                    .anchors
                    .iter()
                    .find(|a| a.name == anchor)
                    .map(|a| a.y)
            })
            .collect()
    };
    let entries = heights(rights, ENTRY);
    heights(lefts, EXIT).iter().any(|exit| {
        entries
            .iter()
            .any(|entry| (exit - entry).abs() <= MEETS_WITHIN)
    })
}

/// Whether an axis exists to space letters: the `SPAC` tag (spacing), or a
/// name that contains spacing or tracking.
fn spaces(tag: &str, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    tag == "SPAC" || name.contains("spacing") || name.contains("tracking")
}

// Why not the CLI or the UI: the kerning run forms its classes itself, and no
// template gives it a class that holds a letter that joins beside one that
// does not. A font built by hand states that case exactly.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Anchor, Glyph, Metrics};

    fn glyph(name: &str, anchors: &[(&str, f64)]) -> Glyph {
        let mut g = Glyph::new(name, vec![], 400.0);
        g.anchors = anchors
            .iter()
            .map(|(name, y)| Anchor {
                name: (*name).to_owned(),
                x: 0.0,
                y: *y,
            })
            .collect();
        g
    }

    #[test]
    fn a_class_joins_when_one_of_its_members_does() {
        let mut font = Font::new("Joined", "Regular", Metrics::default());
        // A joined form makes the font a joined one.
        font.insert_glyph(glyph("a.join_out", &[(EXIT, 21.0)]));
        font.insert_glyph(glyph("u", &[]));
        font.insert_glyph(glyph("v", &[(EXIT, 21.0)]));
        font.insert_glyph(glyph("d", &[(ENTRY, 21.0)]));
        font.insert_glyph(glyph("e", &[(ENTRY, 200.0)]));
        let names =
            |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).to_owned()).collect() };
        assert!(is_joined(&font), "the font joins");
        assert!(joins_as_it_stands(
            &font,
            &names(&["u", "v"]),
            &names(&["d"])
        ));
        assert!(!joins_as_it_stands(&font, &names(&["u"]), &names(&["d"])));
        // Entered at another height: `calt` swaps the form in, and the kern
        // never reaches it.
        assert!(!joins_as_it_stands(&font, &names(&["v"]), &names(&["e"])));
    }
}
