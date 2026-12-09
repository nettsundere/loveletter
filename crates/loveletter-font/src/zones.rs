//! Which metric lines a drawing sits on, and the vertical map from one set of
//! lines onto another. A lowercase letter sits between the baseline and the
//! x-height, with ascenders and descenders beyond. A capital, a figure or a
//! symbol sits between the baseline and the cap height. A ligature is read
//! part by part, left to right, so the а of Га moves with the x-height while
//! the Г moves with the cap height. The parts come from what the ligature is
//! made of (`ligature_of`), measured by their own advances. So nothing is
//! stored that could go stale.

use kurbo::{BezPath, PathEl, Point};

use crate::model::{Font, Glyph, Metrics};

/// The lines that a part of a drawing is built on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// Baseline to x-height.
    Lower,
    /// Baseline to cap height: capitals, figures, symbols.
    Upper,
}

impl Case {
    /// The case of a glyph on its own. It comes from the glyph's first code
    /// point, or its name (up to a dot, so `a.alt` is lowercase), else the
    /// first glyph that it is built from. Without any of these, it is `Upper`.
    pub fn of(font: &Font, glyph: &Glyph) -> Case {
        Self::of_depth(font, glyph, 0)
    }

    fn of_depth(font: &Font, glyph: &Glyph, depth: usize) -> Case {
        if let Some(c) = glyph.unicodes.first() {
            return Self::of_char(*c);
        }
        let base = glyph.name.split('.').next().unwrap_or(&glyph.name);
        if base != glyph.name
            && depth < 4
            && let Some(g) = font.glyphs.get(base)
        {
            return Self::of_depth(font, g, depth + 1);
        }
        if depth < 4
            && let Some(first) = glyph.components.first()
            && let Some(g) = font.glyphs.get(&first.base)
        {
            return Self::of_depth(font, g, depth + 1);
        }
        match base.chars().next() {
            Some(c) if c.is_lowercase() => Case::Lower,
            _ => Case::Upper,
        }
    }

    pub fn of_char(c: char) -> Case {
        if c.is_lowercase() {
            Case::Lower
        } else {
            Case::Upper
        }
    }
}

/// The vertical map from one set of lines onto another for one case. Each
/// zone between two lines is stretched onto the same zone, so the x-height
/// (or cap height) lands on the new one and an ascender reaches the ascender.
#[derive(Debug, Clone)]
pub struct Zones {
    lines: Vec<(f64, f64)>,
}

impl Zones {
    pub fn between(s: &Metrics, t: &Metrics, case: Case) -> Zones {
        let main = match case {
            Case::Lower => (s.x_height, t.x_height),
            Case::Upper => (s.cap_height, t.cap_height),
        };
        let mut lines = vec![
            (s.descender, t.descender),
            (0.0, 0.0),
            main,
            (s.ascender, t.ascender),
        ];
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
        Zones { lines }
    }

    /// The map for a drawing that stands on the em rather than on the
    /// alphabet's lines (an ideograph, kana, hangul). The drawing hangs from
    /// the ascender a whole em deep and moves with it. It is never stretched,
    /// so a longer Latin descender leaves it where it was.
    pub fn em(s: &Metrics, t: &Metrics) -> Zones {
        let em = |m: &Metrics| f64::from(m.upm.max(1));
        Zones {
            lines: vec![
                (s.ascender - em(s), t.ascender - em(t)),
                (s.ascender, t.ascender),
            ],
        }
    }

    pub fn map(&self, y: f64) -> f64 {
        let n = self.lines.len();
        if n < 2 {
            return y;
        }
        // The zone that y is in, or the outermost one that it lies beyond.
        let i = self
            .lines
            .windows(2)
            .position(|w| y <= w[1].0)
            .unwrap_or(n - 2);
        let ((s0, t0), (s1, t1)) = (self.lines[i], self.lines[i + 1]);
        if (s1 - s0).abs() < 1e-9 {
            return t0 + (y - s0);
        }
        t0 + (y - s0) * (t1 - t0) / (s1 - s0)
    }
}

/// A glyph's map, part by part: each part covers a run of x (in the glyph's
/// own units) and has its own zones.
#[derive(Debug, Clone)]
pub struct GlyphZones {
    /// The right edge of each part and its zones, left to right. The last
    /// part reaches every x beyond.
    parts: Vec<(f64, Zones)>,
}

impl GlyphZones {
    /// The map for `glyph` of `font`, from `from` lines onto `to` lines. When
    /// `font` has a ligature's parts, the map splits the ligature at its parts'
    /// advances, scaled to the ligature's own advance.
    pub fn of(font: &Font, glyph: &Glyph, from: &Metrics, to: &Metrics) -> GlyphZones {
        let parts: Vec<&Glyph> = glyph
            .ligature_of
            .iter()
            .filter_map(|n| font.glyphs.get(n))
            .collect();
        if on_the_em(font, glyph) {
            return GlyphZones {
                parts: vec![(f64::INFINITY, Zones::em(from, to))],
            };
        }
        if parts.len() < 2 || parts.len() != glyph.ligature_of.len() {
            let case = Case::of(font, glyph);
            return GlyphZones {
                parts: vec![(f64::INFINITY, Zones::between(from, to, case))],
            };
        }
        let total: f64 = parts.iter().map(|g| g.advance.max(0.0)).sum();
        let scale = if total > 0.0 {
            glyph.advance / total
        } else {
            1.0
        };
        let mut edge = 0.0;
        let mut out = Vec::with_capacity(parts.len());
        for (i, part) in parts.iter().enumerate() {
            edge += part.advance.max(0.0) * scale;
            let right = if i + 1 == parts.len() {
                f64::INFINITY
            } else {
                edge
            };
            out.push((right, Zones::between(from, to, Case::of(font, part))));
        }
        GlyphZones { parts: out }
    }

    /// The cases of the parts, left to right: one for a plain glyph.
    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn map(&self, p: Point) -> Point {
        let zones = self
            .parts
            .iter()
            .find(|(right, _)| p.x <= *right)
            .or(self.parts.last())
            .map(|(_, z)| z);
        match zones {
            Some(z) => Point::new(p.x, z.map(p.y)),
            None => p,
        }
    }
}

/// Whether `glyph` is drawn on the em (see [`Zones::em`]). That holds for a
/// code point set full width, a name that stands for one (`uni5FC3.bottom`,
/// the part of 心 placed under another), or a form of such a glyph of the font.
fn on_the_em(font: &Font, glyph: &Glyph) -> bool {
    if !glyph.unicodes.is_empty() {
        return font.full_width(glyph);
    }
    let base = glyph.name.split('.').next().unwrap_or(&glyph.name);
    let named = base
        .strip_prefix("uni")
        .or_else(|| base.strip_prefix('u'))
        .filter(|hex| (4..=6).contains(&hex.len()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .and_then(char::from_u32);
    if let Some(c) = named {
        return crate::line_setting::full_width_char(c);
    }
    font.glyphs
        .get(base)
        .filter(|g| g.name != glyph.name && !g.unicodes.is_empty())
        .is_some_and(|g| font.full_width(g))
}

/// Every point of `path` through `map`.
pub fn map_path(path: &BezPath, map: impl Fn(Point) -> Point) -> BezPath {
    let els = path.elements().iter().map(|el| match *el {
        PathEl::MoveTo(p) => PathEl::MoveTo(map(p)),
        PathEl::LineTo(p) => PathEl::LineTo(map(p)),
        PathEl::QuadTo(a, p) => PathEl::QuadTo(map(a), map(p)),
        PathEl::CurveTo(a, b, p) => PathEl::CurveTo(map(a), map(b), map(p)),
        PathEl::ClosePath => PathEl::ClosePath,
    });
    BezPath::from_vec(els.collect())
}

// Why not the CLI or the UI: the CLI shows the zone map only as moved coordinates. These tests
// fix its boundaries, and how it splits a ligature into parts, as exact numbers.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn taller() -> (Metrics, Metrics) {
        let s = Metrics::default();
        let t = Metrics {
            x_height: s.x_height * 1.2,
            cap_height: s.cap_height * 1.1,
            ..Metrics::default()
        };
        (s, t)
    }

    #[test]
    fn each_line_lands_on_its_line_for_its_case() {
        let (s, t) = taller();
        let lower = Zones::between(&s, &t, Case::Lower);
        assert!(lower.map(0.0).abs() < 1e-9);
        assert!((lower.map(s.x_height) - t.x_height).abs() < 1e-9);
        assert!((lower.map(s.ascender) - t.ascender).abs() < 1e-9);
        assert!((lower.map(s.descender) - t.descender).abs() < 1e-9);
        let upper = Zones::between(&s, &t, Case::Upper);
        assert!((upper.map(s.cap_height) - t.cap_height).abs() < 1e-9);
        // A capital's crossbar under the x-height follows the cap height,
        // not the x-height.
        let bar = s.x_height * 0.7;
        assert!((upper.map(bar) - bar * t.cap_height / s.cap_height).abs() < 1e-9);
    }

    #[test]
    fn a_mixed_ligature_moves_each_part_with_its_own_lines() {
        let (s, t) = taller();
        let mut font = Font::new("T", "R", Metrics::default());
        font.insert_glyph(Glyph::new("Ge", vec!['Г'], 500.0));
        font.insert_glyph(Glyph::new("a", vec!['а'], 500.0));
        let mut lig = Glyph::new("Ge_a", Vec::new(), 1000.0);
        lig.ligature_of = vec!["Ge".into(), "a".into()];
        let zones = GlyphZones::of(&font, &lig, &s, &t);
        assert_eq!(zones.len(), 2);
        // Г's top at the cap height, а's top at the x-height.
        let top_g = zones.map(Point::new(200.0, s.cap_height));
        let top_a = zones.map(Point::new(700.0, s.x_height));
        assert!((top_g.y - t.cap_height).abs() < 1e-9);
        assert!((top_a.y - t.x_height).abs() < 1e-9);
    }
}
