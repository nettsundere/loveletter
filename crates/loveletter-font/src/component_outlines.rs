//! A glyph built from components (a mark, a radical) holds its whole drawing
//! in memory. First comes what its pen draws: its own strokes and the parts
//! drawn from their skeleton (see [`crate::parts::part_drawn`]). Then comes
//! each component placed by its outline. On disk, the UFO keeps the pen's
//! drawing as contours and the outline-placed components as references. So
//! a tool that reads the file draws each mark once, and a change to the base
//! reaches every glyph that places it. A squeezed radical is drawn as the pen
//! drew it, never as its outline scaled. These two functions convert between
//! the two forms.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Contour, Font, Glyph, SvgPath};
use crate::parts::placed_whole;

/// The contours a glyph's pen draws, without those its outline-placed
/// components add: what a `.glif` keeps beside the component references.
pub fn own_contours<'a>(font: &Font, glyph: &'a Glyph) -> &'a [Contour] {
    if glyph.baked || glyph.components.is_empty() {
        return &glyph.outline;
    }
    let placed = placed_whole(font, glyph);
    // A glyph that draws nothing itself (a look-alike linked to its Latin
    // letter) owns no contour, however its parts are drawn.
    if glyph.strokes.is_empty() && glyph.shapes.is_empty() && placed.len() == glyph.components.len()
    {
        return &[];
    }
    let from_components: usize = placed
        .iter()
        .map(|c| font.glyphs.get(&c.base).map_or(0, |b| b.outline.len()))
        .sum();
    let own = glyph.outline.len().saturating_sub(from_components);
    &glyph.outline[..own]
}

/// After loading, give every glyph built from components its whole drawing
/// again: its file contours, then each outline-placed component's base
/// drawing, placed. A file written before components were kept apart already
/// ends with them, and is left as it is. The glyphs named in `drawn_anew`
/// were saved before parts were drawn from their skeleton. Their file holds
/// a squeezed part as a reference, not as the pen drew it, so they are drawn
/// again whole.
pub fn restore_component_contours(font: &mut Font, drawn_anew: &BTreeSet<String>) {
    let names: Vec<String> = font
        .glyphs
        .values()
        .filter(|g| !g.baked && !g.components.is_empty())
        .map(|g| g.name.clone())
        .collect();
    restore_drawings(font, names, drawn_anew);
}

/// As [`restore_component_contours`], for `glyphs` alone: the glyphs read
/// again from their files after another process's change (their files hold
/// their own contours), and the glyphs drawn on them. The rest of the font
/// already holds its whole drawings, and these glyphs are placed from them.
pub fn restore_component_contours_of(
    font: &mut Font,
    glyphs: &BTreeSet<String>,
    drawn_anew: &BTreeSet<String>,
) {
    let names: Vec<String> = glyphs
        .iter()
        .filter(|n| {
            font.glyphs
                .get(*n)
                .is_some_and(|g| !g.baked && !g.components.is_empty())
        })
        .cloned()
        .collect();
    restore_drawings(font, names, drawn_anew);
}

/// Every glyph that places one of `bases` as a component, or places a glyph
/// that does, down the chain: the glyphs that must be drawn again after a
/// change to one of `bases`. Without `bases` themselves.
pub fn placed_on(font: &Font, bases: &BTreeSet<String>) -> BTreeSet<String> {
    let mut on: BTreeSet<String> = BTreeSet::new();
    let mut frontier: BTreeSet<&str> = bases.iter().map(String::as_str).collect();
    while !frontier.is_empty() {
        let next: BTreeSet<&str> = font
            .glyphs
            .values()
            .filter(|g| !bases.contains(&g.name) && !on.contains(&g.name))
            .filter(|g| {
                g.components
                    .iter()
                    .any(|c| frontier.contains(c.base.as_str()))
            })
            .map(|g| g.name.as_str())
            .collect();
        on.extend(next.iter().map(|n| (*n).to_owned()));
        frontier = next;
    }
    on
}

fn restore_drawings(font: &mut Font, names: Vec<String>, drawn_anew: &BTreeSet<String>) {
    let mut whole: BTreeMap<String, Vec<Contour>> = BTreeMap::new();
    for name in names.iter().filter(|n| drawn_anew.contains(*n)) {
        if let Some(glyph) = font.glyphs.get(name)
            && let Ok(drawn) = crate::expand::expand_in(font, glyph, &Default::default())
        {
            whole.insert(name.clone(), drawn);
        }
    }
    for name in &names {
        let mut stack = Vec::new();
        drawing(font, name, &mut whole, &mut stack);
    }
    // A part drawn in the style of the glyph that places it, where the two
    // styles differ (a Cyrillic look-alike of a Latin letter, when Cyrillic
    // has a style of its own), is not the part's outline: draw those again.
    for name in &names {
        let Some(glyph) = font.glyphs.get(name) else {
            continue;
        };
        let style = font.style_of(glyph);
        let restyled = placed_whole(font, glyph).iter().any(|c| {
            font.glyphs
                .get(&c.base)
                .is_some_and(|b| !b.baked && !std::ptr::eq(font.style_of(b), style))
        });
        if restyled && let Ok(drawn) = crate::expand::expand_in(font, glyph, &Default::default()) {
            whole.insert(name.clone(), drawn);
        }
    }
    for name in names {
        if let (Some(full), Some(g)) = (whole.remove(&name), font.glyphs.get_mut(&name)) {
            g.outline = full;
        }
    }
}

/// A glyph's whole drawing as loaded: its file contours plus, unless the file
/// already carries them, its components' drawings placed.
fn drawing(
    font: &Font,
    name: &str,
    whole: &mut BTreeMap<String, Vec<Contour>>,
    stack: &mut Vec<String>,
) -> Vec<Contour> {
    if let Some(done) = whole.get(name) {
        return done.clone();
    }
    let Some(glyph) = font.glyphs.get(name) else {
        return Vec::new();
    };
    if glyph.baked || glyph.components.is_empty() || stack.iter().any(|n| n == name) {
        return glyph.outline.clone();
    }
    stack.push(name.to_owned());
    let mut placed: Vec<Contour> = Vec::new();
    for c in placed_whole(font, glyph) {
        let affine = crate::parts::placed_affine(font, glyph, c);
        for contour in drawing(font, &c.base, whole, stack) {
            if let Ok(path) = contour.path.to_bezpath() {
                placed.push(Contour {
                    path: SvgPath::from_bezpath(&(affine * path)),
                });
            }
        }
    }
    stack.pop();
    let file = &glyph.outline;
    let already = file.len() >= placed.len()
        && file[file.len() - placed.len()..]
            .iter()
            .zip(&placed)
            .all(|(a, b)| same_points(a, b));
    let mut full = file.clone();
    if !already {
        full.extend(placed);
    }
    whole.insert(name.to_owned(), full.clone());
    full
}

fn same_points(a: &Contour, b: &Contour) -> bool {
    let (Ok(a), Ok(b)) = (a.path.to_bezpath(), b.path.to_bezpath()) else {
        return false;
    };
    let points = |p: &kurbo::BezPath| -> Vec<kurbo::Point> {
        p.elements().iter().filter_map(|e| e.end_point()).collect()
    };
    let (pa, pb) = (points(&a), points(&b));
    // A file drops the closing point a path may repeat.
    let trim = |mut v: Vec<kurbo::Point>| {
        if v.len() > 1
            && v.first()
                .zip(v.last())
                .is_some_and(|(f, l)| (*f - *l).hypot() < 1e-3)
        {
            v.pop();
        }
        v
    };
    let (pa, pb) = (trim(pa), trim(pb));
    pa.len() == pb.len() && pa.iter().zip(&pb).all(|(p, q)| (*p - *q).hypot() < 0.01)
}
