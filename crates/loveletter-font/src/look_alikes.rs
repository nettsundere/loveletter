//! Look-alikes: letters of other scripts that are drawn exactly like a Latin one
//! (Cyrillic `о` and Latin `o`, Greek `Α` and Latin `A`). Shape and identity
//! are kept apart. The look-alike keeps its own code point, name, advance and
//! kerning. It takes its drawing from the Latin letter as a part, so a
//! redrawn `o` also redraws `о` in the same change (`font link-lookalikes`).

use kurbo::{BezPath, PathEl, Point};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::model::{Contour, Font, Glyph, GlyphStatus};
use crate::ops::Op;
use crate::parts::{Link, linked_glyph, linked_to};

/// Every look-alike the tool knows, as `(look-alike, Latin source)`: the
/// Cyrillic and Greek letters a type designer draws the same as a Latin one.
pub const TWINS: &[(char, char)] = &[
    // Cyrillic capitals.
    ('А', 'A'),
    ('В', 'B'),
    ('Е', 'E'),
    ('К', 'K'),
    ('М', 'M'),
    ('Н', 'H'),
    ('О', 'O'),
    ('Р', 'P'),
    ('С', 'C'),
    ('Т', 'T'),
    ('Х', 'X'),
    ('Ѕ', 'S'),
    ('І', 'I'),
    ('Ј', 'J'),
    ('Ү', 'Y'),
    ('Ѵ', 'V'),
    ('Ԛ', 'Q'),
    ('Ԝ', 'W'),
    ('Ӏ', 'I'),
    // Cyrillic lowercase.
    ('а', 'a'),
    ('е', 'e'),
    ('о', 'o'),
    ('р', 'p'),
    ('с', 'c'),
    ('у', 'y'),
    ('х', 'x'),
    ('ѕ', 's'),
    ('і', 'i'),
    ('ј', 'j'),
    ('һ', 'h'),
    ('ѵ', 'v'),
    ('ԛ', 'q'),
    ('ԝ', 'w'),
    ('ӏ', 'l'),
    // Greek capitals.
    ('Α', 'A'),
    ('Β', 'B'),
    ('Ε', 'E'),
    ('Ζ', 'Z'),
    ('Η', 'H'),
    ('Ι', 'I'),
    ('Κ', 'K'),
    ('Μ', 'M'),
    ('Ν', 'N'),
    ('Ο', 'O'),
    ('Ρ', 'P'),
    ('Τ', 'T'),
    ('Υ', 'Y'),
    ('Χ', 'X'),
    // Greek lowercase.
    ('ο', 'o'),
];

/// The Latin letter that `c` is drawn like, when `c` is a known look-alike.
pub fn source_of(c: char) -> Option<char> {
    TWINS.iter().find(|(t, _)| *t == c).map(|(_, s)| *s)
}

/// The glyph of `font` that `glyph` is a known look-alike of (`o` for `о`).
/// The match is found by their code points.
pub fn source_glyph<'a>(font: &'a Font, glyph: &Glyph) -> Option<&'a Glyph> {
    glyph.unicodes.iter().find_map(|&u| {
        let source = source_of(u)?;
        font.ordered_glyphs()
            .find(|g| g.unicodes.contains(&source) && g.name != glyph.name)
    })
}

/// Whether `twin` is a known look-alike of `source`.
pub fn are_twins(twin: char, source: char) -> bool {
    source_of(twin) == Some(source)
}

/// How close two drawings must be, in font units, to count as one.
const SAME: f64 = 0.5;

/// The points of a path, element by element, with the kind of each element:
/// two paths are the same drawing when these match one for one.
fn elements(path: &BezPath) -> Vec<(u8, Vec<Point>)> {
    path.elements()
        .iter()
        .map(|e| match *e {
            PathEl::MoveTo(p) => (0, vec![p]),
            PathEl::LineTo(p) => (1, vec![p]),
            PathEl::QuadTo(a, b) => (2, vec![a, b]),
            PathEl::CurveTo(a, b, c) => (3, vec![a, b, c]),
            PathEl::ClosePath => (4, vec![]),
        })
        .collect()
}

/// Whether `twin` is `source` moved `dx` sideways. When `dx` is not known
/// yet, the function takes it from the first pair of paths.
fn same_paths(twin: &[BezPath], source: &[BezPath], dx: &mut Option<f64>) -> bool {
    if twin.len() != source.len() {
        return false;
    }
    for (t, s) in twin.iter().zip(source) {
        let (t, s) = (elements(t), elements(s));
        if t.len() != s.len() {
            return false;
        }
        for ((tk, tp), (sk, sp)) in t.iter().zip(&s) {
            if tk != sk || tp.len() != sp.len() {
                return false;
            }
            for (a, b) in tp.iter().zip(sp) {
                let shift = *dx.get_or_insert(a.x - b.x);
                if (a.x - b.x - shift).abs() > SAME || (a.y - b.y).abs() > SAME {
                    return false;
                }
            }
        }
    }
    true
}

/// The pen that `part` is drawn with inside `glyph`: the part's own pen, else
/// the pen of the style that `glyph` is drawn in (see [`crate::expand::expand_in`]).
fn drawn_with(font: &Font, glyph: &Glyph, part: &Glyph) -> crate::model::Pen {
    part.pen_under(&font.style_of(glyph).pen)
}

fn paths_of_strokes(glyph: &Glyph) -> Option<Vec<BezPath>> {
    glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath().ok())
        .collect()
}

fn paths_of_outline(outline: &[Contour]) -> Option<Vec<BezPath>> {
    outline.iter().map(|c| c.path.to_bezpath().ok()).collect()
}

/// How far `twin` is drawn sideways of `source`, when the two are the same
/// drawing. The same drawing means the same skeleton, stroke for stroke
/// (role, ends, width, own pen). For glyphs drawn as outlines only, it means
/// the same outline. `None` when they differ, or when either one has no ink.
pub fn drawn_alike(font: &Font, twin: &Glyph, source: &Glyph) -> Option<f64> {
    let mut dx = None;
    let strokes = !twin.strokes.is_empty() || !source.strokes.is_empty();
    if strokes && !twin.baked && !source.baked {
        let same_kind = twin.strokes.len() == source.strokes.len()
            && twin.strokes.iter().zip(&source.strokes).all(|(t, s)| {
                t.role == s.role && t.start == s.start && t.end == s.end && t.width == s.width
            })
            && drawn_with(font, twin, twin) == drawn_with(font, twin, source)
            && twin.components.is_empty()
            && source.components.is_empty();
        if !same_kind
            || !same_paths(
                &paths_of_strokes(twin)?,
                &paths_of_strokes(source)?,
                &mut dx,
            )
        {
            return None;
        }
        let shift = dx.unwrap_or(0.0);
        let shifted: Vec<_> = source
            .shapes
            .iter()
            .map(|s| {
                let mut s = s.clone();
                s.shift_x(shift);
                s
            })
            .collect();
        return (shifted == twin.shapes).then_some(shift);
    }
    // Glyphs read in from a shipping font are outlines with no strokes.
    let outlines_only =
        |g: &Glyph| g.strokes.is_empty() && g.shapes.is_empty() && g.components.is_empty();
    if outlines_only(twin) && outlines_only(source) && !twin.outline.is_empty() {
        let t = paths_of_outline(&twin.outline)?;
        let s = paths_of_outline(&source.outline)?;
        return same_paths(&t, &s, &mut dx).then(|| dx.unwrap_or(0.0));
    }
    None
}

/// Whether `glyph` still has exactly the skeleton that a built-in template
/// seeds for its name (scaled to the font, at most moved sideways). Such a
/// glyph was accepted but never drawn. The templates are read once, when
/// they are first needed.
fn as_seeded(
    font: &Font,
    glyph: &Glyph,
    templates: &mut Option<Vec<crate::template::Template>>,
) -> bool {
    if glyph.strokes.is_empty() || glyph.baked {
        return false;
    }
    let all = templates.get_or_insert_with(|| {
        crate::template::NAMES
            .iter()
            .filter_map(|n| crate::template::builtin(n).ok())
            .collect()
    });
    let Some(mine) = paths_of_strokes(glyph) else {
        return false;
    };
    all.iter().any(|t| {
        let Some(seeded) = t.glyphs.iter().find(|g| g.name == glyph.name) else {
            return false;
        };
        let scale = f64::from(font.metrics.upm) / f64::from(t.frame.upm.max(1));
        let Some(theirs) = seeded
            .strokes
            .iter()
            .map(|s| {
                s.skeleton
                    .to_bezpath()
                    .ok()
                    .map(|p| kurbo::Affine::scale(scale) * p)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        same_paths(&mine, &theirs, &mut None)
    })
}

/// A look-alike and the Latin letter it is drawn like.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Pair {
    pub glyph: String,
    pub source: String,
}

/// A look-alike left as it is, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Unlinked {
    pub glyph: String,
    pub source: String,
    pub reason: String,
}

/// What `font link-lookalikes` does:
/// - the one step that links every look-alike drawn like its Latin letter
///   (`None` when there is none to link);
/// - the links that it makes;
/// - the look-alikes that are already linked;
/// - the look-alikes drawn their own way, which it leaves alone.
#[derive(Debug, Clone, PartialEq)]
pub struct LookAlikes {
    pub op: Option<Op>,
    pub linked: Vec<Link>,
    pub already: Vec<Pair>,
    pub different: Vec<Unlinked>,
}

/// Find every known look-alike pair in the font (by code point). Link the
/// pairs that are drawn the same, and those still a placeholder that nobody
/// has drawn. All of the links form one undo step.
pub fn link_look_alikes(font: &Font) -> Result<LookAlikes> {
    let mut templates: Option<Vec<crate::template::Template>> = None;
    let mut out = LookAlikes {
        op: None,
        linked: Vec::new(),
        already: Vec::new(),
        different: Vec::new(),
    };
    let mut ops = Vec::new();
    for twin in font.ordered_glyphs() {
        let Some(source) = source_glyph(font, twin) else {
            continue;
        };
        let pair = Pair {
            glyph: twin.name.clone(),
            source: source.name.clone(),
        };
        if linked_to(font, twin) == Some(source.name.as_str()) {
            out.already.push(pair);
            continue;
        }
        let unlinked = |reason: &str| Unlinked {
            glyph: twin.name.clone(),
            source: source.name.clone(),
            reason: reason.to_owned(),
        };
        if !twin.components.is_empty() {
            out.different.push(unlinked("built from other glyphs"));
            continue;
        }
        if source.status == GlyphStatus::Placeholder && twin.status != GlyphStatus::Placeholder {
            out.different
                .push(unlinked("drawn, while its source is still a placeholder"));
            continue;
        }
        let offset = match drawn_alike(font, twin, source) {
            Some(dx) => dx,
            // A placeholder, or a glyph still drawn exactly as the template
            // seeded it, shows the template's drawing, not a decision that
            // anyone made. So it takes the drawing of its source as it is.
            None if twin.status == GlyphStatus::Placeholder
                || as_seeded(font, twin, &mut templates) =>
            {
                0.0
            }
            None => {
                out.different.push(unlinked("drawn differently"));
                continue;
            }
        };
        match linked_glyph(font, &twin.name, &source.name, offset) {
            Ok((glyph, link)) => {
                ops.push(Op::RestoreGlyph { glyph });
                out.linked.push(link);
            }
            Err(e) => out.different.push(unlinked(&e.message)),
        }
    }
    if !ops.is_empty() {
        out.op = Some(Op::Batch {
            label: Some("link look-alikes".into()),
            ops,
        });
    }
    Ok(out)
}
