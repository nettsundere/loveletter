//! The structure that a character's placed parts show, read off where the
//! parts stand. The template and a person may place parts by hand, and such
//! a character keeps no structure (将 in cjk-basic). Where its parts stand
//! side by side or stacked, the structure here is what the composer needs
//! to lay them out again: ⿰丬⿱夕寸 for 将. Parts that stand one inside
//! another (山 around the two 幺 of 幽) give no structure here, and a part
//! inside another is told apart.

use kurbo::Rect;

use crate::han_structure::{Node, Operator};
use crate::model::{Font, Glyph, Position};

/// How far two neighbouring groups of parts may overlap and still stand
/// side by side or stacked, as a fraction of the smaller group's extent.
/// The composer leaves a gap between the slots, so ink overlaps only where
/// a person moved a part by hand.
const OVERLAP: f64 = 0.1;

/// A structure read off a character's placed parts.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placed {
    /// The structure as the composer reads it (`⿰丬⿱夕寸`).
    pub(crate) text: String,
    /// The slot of each component in its operator, in component order.
    pub(crate) slots: Vec<Position>,
}

/// One placed part: its component, its character and its ink in the glyph.
#[derive(Debug, Clone, Copy)]
struct Item {
    component: usize,
    ch: char,
    ink: Rect,
}

/// A character's placed parts, each with its ink in the character.
#[derive(Debug, Clone)]
pub(crate) struct PlacedParts {
    items: Vec<Item>,
}

/// How much of a part's ink box must lie in another part's box before the
/// part counts as inside it (古 inside 尸 in 剧).
const INSIDE: f64 = 0.8;

/// The parts of `glyph`, a character drawn from parts alone. `None` when it
/// draws strokes or shapes of its own, which no structure holds, or a part
/// stands for no character or draws no ink.
pub(crate) fn parts(font: &Font, glyph: &Glyph) -> Option<PlacedParts> {
    if !glyph.strokes.is_empty() || !glyph.shapes.is_empty() || glyph.components.is_empty() {
        return None;
    }
    let mut items = Vec::with_capacity(glyph.components.len());
    for (i, component) in glyph.components.iter().enumerate() {
        let base = font.glyphs.get(&component.base)?;
        let ink = ink_box(base)?;
        items.push(Item {
            component: i,
            ch: part_char(font, base)?,
            ink: component.affine().transform_rect_bbox(ink),
        });
    }
    Some(PlacedParts { items })
}

impl PlacedParts {
    /// The structure that the parts show. `None` when they cannot be parted
    /// into rows or columns.
    pub(crate) fn structure(&self) -> Option<Placed> {
        if self.items.len() < 2 {
            return None;
        }
        let mut slots = vec![Position::Outer; self.items.len()];
        let root = node(&self.items, &mut slots)?;
        Some(Placed {
            text: root.to_text(),
            slots,
        })
    }

    /// Whether the part of component `index` stands inside a larger part.
    pub(crate) fn inside_another(&self, index: usize) -> bool {
        let Some(own) = self.items.iter().find(|i| i.component == index) else {
            return false;
        };
        let area = own.ink.area();
        self.items.iter().any(|other| {
            other.component != index
                && other.ink.area() > area
                && own.ink.intersect(other.ink).area() >= INSIDE * area
        })
    }
}

/// The character that a placed glyph stands for in a structure: its own
/// code point, or for a form (`uni53E3.wide`, a glyph that states itself
/// the form of a base) the base's.
fn part_char(font: &Font, glyph: &Glyph) -> Option<char> {
    if let Some(c) = glyph.unicodes.first() {
        return Some(*c);
    }
    let base = match &glyph.position_form {
        Some(form) => form.of.as_str(),
        None => glyph.name.split_once('.')?.0,
    };
    font.glyphs.get(base)?.unicodes.first().copied()
}

/// The box of a glyph's stored outline, in its own units.
fn ink_box(glyph: &Glyph) -> Option<Rect> {
    let path = crate::outline_checks::outline_of(glyph).ok()?;
    let bbox = kurbo::Shape::bounding_box(&path);
    (bbox.width() > 0.0 && bbox.height() > 0.0).then_some(bbox)
}

/// The two ways a group of parts can be parted.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    /// Side by side, left to right.
    Across,
    /// Stacked, top to bottom.
    Down,
}

/// The node for `items`, with the slot of each leaf written into `slots`.
fn node(items: &[Item], slots: &mut [Position]) -> Option<Node> {
    if let [item] = items {
        return Some(Node::Part(item.ch));
    }
    let across = cuts(items, Axis::Across);
    let down = cuts(items, Axis::Down);
    let widest = |cuts: &(Vec<Item>, Vec<(usize, f64)>)| {
        cuts.1
            .iter()
            .map(|(_, gap)| *gap)
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let (axis, (sorted, valid)) = match (across.1.is_empty(), down.1.is_empty()) {
        (true, true) => return None,
        (false, true) => (Axis::Across, across),
        (true, false) => (Axis::Down, down),
        (false, false) if widest(&down) > widest(&across) => (Axis::Down, down),
        (false, false) => (Axis::Across, across),
    };
    // Three groups in a row are one operator of three (⿲ ⿳); any other
    // number is parted at the widest gap, and each side again.
    let at: Vec<usize> = if valid.len() == 2 {
        valid.iter().map(|(k, _)| *k).collect()
    } else {
        let (k, _) = valid.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        vec![k]
    };
    let operator = match (axis, at.len()) {
        (Axis::Across, 1) => Operator::LeftToRight,
        (Axis::Across, _) => Operator::LeftToMiddleAndRight,
        (Axis::Down, 1) => Operator::AboveToBelow,
        (Axis::Down, _) => Operator::AboveToMiddleAndBelow,
    };
    let mut bounds = vec![0];
    bounds.extend(&at);
    bounds.push(sorted.len());
    let mut parts = Vec::with_capacity(bounds.len() - 1);
    for (group, slot) in bounds.windows(2).zip(operator.positions()) {
        let group = &sorted[group[0]..group[1]];
        if let [item] = group {
            slots[item.component] = *slot;
        }
        parts.push(node(group, slots)?);
    }
    Some(Node::Composite { operator, parts })
}

/// `items` in reading order along `axis` (left to right, or top to bottom),
/// and each place where they part into two groups that stand apart along
/// it: the number of items before the place, and the gap there (negative
/// where the groups overlap a little).
fn cuts(items: &[Item], axis: Axis) -> (Vec<Item>, Vec<(usize, f64)>) {
    // Along the axis, in reading order: font units run up, so a stack is
    // read from its highest part down.
    let span = |r: &Rect| match axis {
        Axis::Across => (r.x0, r.x1),
        Axis::Down => (-r.y1, -r.y0),
    };
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| {
        let (a0, a1) = span(&a.ink);
        let (b0, b1) = span(&b.ink);
        (a0 + a1).total_cmp(&(b0 + b1))
    });
    let mut valid = Vec::new();
    for k in 1..sorted.len() {
        let (before, after) = sorted.split_at(k);
        let extent = |group: &[Item]| {
            let lo = group
                .iter()
                .map(|i| span(&i.ink).0)
                .fold(f64::INFINITY, f64::min);
            let hi = group
                .iter()
                .map(|i| span(&i.ink).1)
                .fold(f64::NEG_INFINITY, f64::max);
            (lo, hi)
        };
        let (b0, b1) = extent(before);
        let (a0, a1) = extent(after);
        let gap = a0 - b1;
        let smaller = (b1 - b0).min(a1 - a0);
        if gap >= -OVERLAP * smaller {
            valid.push((k, gap));
        }
    }
    (sorted, valid)
}

// Why not the CLI or the UI: the review reads these structures only where a part is squeezed
// with a form, which the CLI tests cover on cjk-basic; layouts that the template lacks (three
// in a row, an overlap) need boxes made by hand.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn item(component: usize, ch: char, x0: f64, y0: f64, x1: f64, y1: f64) -> Item {
        Item {
            component,
            ch,
            ink: Rect::new(x0, y0, x1, y1),
        }
    }

    fn text(items: &[Item]) -> Option<(String, Vec<Position>)> {
        let mut slots = vec![Position::Outer; items.len()];
        node(items, &mut slots).map(|n| (n.to_text(), slots))
    }

    #[test]
    fn a_left_part_beside_a_stack() {
        // 将: 丬 on the left, 夕 over 寸 on the right, in any order.
        let items = [
            item(0, '夕', 400.0, 450.0, 950.0, 850.0),
            item(1, '丬', 60.0, -50.0, 350.0, 850.0),
            item(2, '寸', 420.0, -60.0, 940.0, 420.0),
        ];
        let (text, slots) = text(&items).unwrap();
        assert_eq!(text, "⿰丬⿱夕寸");
        assert_eq!(slots, [Position::Top, Position::Left, Position::Bottom]);
    }

    #[test]
    fn three_in_a_row_are_one_operator_and_overlap_is_allowed_a_little() {
        let items = [
            item(0, '彳', 40.0, -50.0, 260.0, 850.0),
            item(1, '山', 270.0, -40.0, 600.0, 840.0),
            item(2, '攵', 590.0, -50.0, 960.0, 850.0),
        ];
        let (text, slots) = text(&items).unwrap();
        assert_eq!(text, "⿲彳山攵");
        assert_eq!(slots, [Position::Left, Position::Middle, Position::Right]);
    }

    #[test]
    fn a_part_inside_another_gives_no_structure() {
        let items = [
            item(0, '山', 20.0, -60.0, 980.0, 820.0),
            item(1, '幺', 120.0, 40.0, 450.0, 800.0),
            item(2, '幺', 520.0, 30.0, 880.0, 800.0),
        ];
        assert_eq!(text(&items), None);
    }
}
