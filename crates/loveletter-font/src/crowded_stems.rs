//! Stems crowded side by side in a fixed cell: a monospace m, w or ш at a
//! heavy weight.
//!
//! The contradiction: every stem should be as heavy as the n's, so that the
//! letter is as dark as its neighbours. The counters between the stems should
//! also stay open, but the cell is no wider at Bold than at Regular. With
//! three full stems, an m clogs. With three thinner stems, it turns pale.
//!
//! The module resolves this stem by stem, as monospace designs do. (Cascadia's
//! Bold m draws its middle stem at three quarters of the outer ones and sets
//! the outer ones a little further out.)
//!
//! - The outer stems keep the full pen width, so the letter's edges match
//!   the n's.
//! - The inner stems get thinner. Nothing beside the letter shows them.
//! - The outer stems move into the room between their ink and the cell's
//!   edge.
//!
//! Nothing is stored. The relief is worked out from the shape every time the
//! glyph is drawn. So it follows the pen, the weight and every master of a
//! variable font, and a glyph that does not crowd is drawn as it always was.
//! The relief applies only in a monospace font. A proportional letter has the
//! room of its own advance, and `add-style --weight` and spacing take care of
//! that.

use kurbo::{BezPath, ParamCurve, PathSeg, Point, Shape};
use serde::Serialize;

use crate::model::{Font, Glyph, Style, SvgPath, Terminal, WidthProfile};
use crate::{Result, expand};

/// A counter between parallel stems (m, ш) is crowded below this fraction of
/// the n's counter (the H's for a capital). Published monospace Bolds keep
/// their m's counters at about two fifths of the n's (Cascadia Mono Bold
/// 0.39, Regular 0.42). A Regular drawn from the templates sits near half.
pub const PARALLEL_SHARE: f64 = 0.4;
/// A wedge between slanted stems (the two V's of a w) is crowded below this
/// fraction of the v's wedge (the V's for a capital). Both wedges are measured
/// half way up, where the stems overlap. Cascadia Mono keeps its w near 0.4.
/// A w that is drawn from the templates and squeezed into a monospace cell
/// sits near a quarter at Regular, and closes at Bold. A floor of 0.18, below
/// where those Regulars sit, keeps them as drawn and opens the wedges that close.
pub const WEDGE_SHARE: f64 = 0.18;
/// The thinnest width of an inner stem, as a fraction of the pen width. In
/// Cascadia Mono Bold, the middle stem of m is 0.75 of its outer ones.
pub const INNER_LEAST: f64 = 0.75;
/// The smallest fraction of the pen width for the whole letter. It applies
/// when the letter is still crowded after the inner stems are thinned and the
/// room in the cell is used.
pub const WHOLE_LEAST: f64 = 0.8;
/// The white kept between the outer stems and the cell's edge, as a fraction
/// of the n's own. The sidebearing of a monospace m is about half the n's.
pub const EDGE_SHARE: f64 = 0.5;

/// A stem is a straight run of a skeleton that is at least this fraction of
/// the glyph's skeleton height tall.
const STEM_HEIGHT: f64 = 0.5;
/// Two stems face each other over a counter when they overlap by at least
/// this fraction of the glyph's skeleton height.
const OVERLAP: f64 = 0.3;
/// Two stems closer in direction than this are parallel (m), not a wedge (w).
const PARALLEL_DEG: f64 = 12.0;

/// How a crowded glyph is drawn:
///
/// - the fraction of the pen width for its inner stems;
/// - how far its outer stems spread (a scale about the cell's middle);
/// - the fraction of the pen width for the whole letter, when the first two
///   are not enough.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Relief {
    pub inner_share: f64,
    pub spread: f64,
    pub whole_share: f64,
    /// The narrowest counter before and after, as a fraction of the
    /// reference counter.
    pub counter_before: f64,
    pub counter_after: f64,
}

#[derive(Debug, Clone, Copy)]
struct Stem {
    a: Point,
    b: Point,
    width: f64,
}

impl Stem {
    fn low(&self) -> f64 {
        self.a.y.min(self.b.y)
    }
    fn high(&self) -> f64 {
        self.a.y.max(self.b.y)
    }
    fn mid(&self) -> Point {
        self.a.midpoint(self.b)
    }
    fn x_at(&self, y: f64) -> f64 {
        let dy = self.b.y - self.a.y;
        if dy.abs() < 1e-9 {
            return self.mid().x;
        }
        self.a.x + (self.b.x - self.a.x) * (y - self.a.y) / dy
    }
    /// The ink's width along a horizontal line. On a slant it is wider than
    /// the pen.
    fn across(&self, width: f64) -> f64 {
        let d = self.b - self.a;
        width * d.hypot() / d.y.abs().max(1e-9)
    }
    fn angle(&self) -> f64 {
        let d = if self.b.y >= self.a.y {
            self.b - self.a
        } else {
            self.a - self.b
        };
        d.y.atan2(d.x).to_degrees()
    }
}

/// The stems of a glyph drawn with `style`, left to right.
fn stems_of(glyph: &Glyph, style: &Style) -> Result<Vec<Stem>> {
    let mut paths = Vec::with_capacity(glyph.strokes.len());
    for s in &glyph.strokes {
        paths.push(s.skeleton.to_bezpath()?);
    }
    let Some(bbox) = paths
        .iter()
        .map(Shape::bounding_box)
        .reduce(|a, b| a.union(b))
    else {
        return Ok(Vec::new());
    };
    let tall = bbox.height() * STEM_HEIGHT;
    let mut stems: Vec<Stem> = Vec::new();
    for (stroke, path) in glyph.strokes.iter().zip(&paths) {
        let width = expand::effective_pen(glyph, stroke, style).width;
        for seg in path.segments() {
            let (a, b) = (seg.start(), seg.end());
            let d = b - a;
            if d.y.abs() < tall || d.y.abs() < d.x.abs() || !straight(&seg) {
                continue;
            }
            let stem = Stem { a, b, width };
            if stems
                .iter()
                .all(|s| (s.mid() - stem.mid()).hypot() > width / 2.0)
            {
                stems.push(stem);
            }
        }
    }
    stems.sort_by(|a, b| a.mid().x.total_cmp(&b.mid().x));
    Ok(stems)
}

fn straight(seg: &PathSeg) -> bool {
    let (a, b) = (seg.start(), seg.end());
    let line = kurbo::Line::new(a, b);
    let len = line.length().max(1e-9);
    let off = |p: Point| {
        let d = b - a;
        ((p - a).cross(d) / len).abs()
    };
    match seg {
        PathSeg::Line(_) => true,
        PathSeg::Quad(q) => off(q.p1) < 0.08 * len,
        PathSeg::Cubic(c) => off(c.p1) < 0.08 * len && off(c.p2) < 0.08 * len,
    }
}

/// The white between two neighbouring stems, measured half way up where they
/// overlap, with the stems drawn `widths` wide. `None` when they do not face
/// each other.
fn counter(left: &Stem, right: &Stem, height: f64, widths: (f64, f64)) -> Option<(f64, bool)> {
    let (low, high) = (left.low().max(right.low()), left.high().min(right.high()));
    if high - low < height * OVERLAP {
        return None;
    }
    let y = (low + high) / 2.0;
    let gap = right.x_at(y) - left.x_at(y);
    let white = gap - (left.across(widths.0) + right.across(widths.1)) / 2.0;
    let parallel = (left.angle() - right.angle()).abs() < PARALLEL_DEG;
    Some((white, parallel))
}

/// The reference counters that a glyph is compared with: the n's (or the H's)
/// between parallel stems, and the v's (or the V's) in a wedge.
struct Reference {
    parallel: Option<f64>,
    wedge: Option<f64>,
    edge: Option<f64>,
}

fn first_of<'a>(font: &'a Font, chars: &[char]) -> Option<&'a Glyph> {
    chars.iter().find_map(|c| {
        font.glyphs
            .values()
            .find(|g| g.unicodes.contains(c) && !g.strokes.is_empty())
    })
}

fn reference(font: &Font, glyph: &Glyph, style: &Style) -> Result<Reference> {
    let letter = glyph.unicodes.iter().find(|c| c.is_alphabetic());
    let capital = letter.is_some_and(|c| c.is_uppercase());
    let cyrillic = letter.is_some_and(|c| ('\u{400}'..='\u{52f}').contains(c));
    let (n, v): (&[char], &[char]) = match (capital, cyrillic) {
        (false, false) => (&['n', 'н', 'H'], &['v', 'V']),
        (false, true) => (&['н', 'n', 'Н'], &['v', 'V']),
        (true, false) => (&['H', 'Н', 'n'], &['V', 'v']),
        (true, true) => (&['Н', 'H', 'н'], &['V', 'v']),
    };
    let two = |g: &Glyph| -> Result<Option<(f64, f64)>> {
        let stems = stems_of(g, style)?;
        let [left, right] = stems.as_slice() else {
            return Ok(None);
        };
        let height = skeleton_height(g)?;
        let Some((white, _)) = counter(left, right, height, (left.width, right.width)) else {
            return Ok(None);
        };
        let ink_left = left.a.x.min(left.b.x) - left.width / 2.0;
        let ink_right = right.a.x.max(right.b.x) + right.width / 2.0;
        let edge = ink_left.min(g.advance - ink_right);
        Ok(Some((white, edge)))
    };
    let parallel = first_of(font, n).map(two).transpose()?.flatten();
    let wedge = first_of(font, v).map(two).transpose()?.flatten();
    Ok(Reference {
        parallel: parallel.map(|p| p.0).filter(|w| *w > 0.0),
        wedge: wedge.map(|w| w.0).filter(|w| *w > 0.0),
        edge: parallel.map(|p| p.1).filter(|e| *e > 0.0),
    })
}

fn skeleton_height(glyph: &Glyph) -> Result<f64> {
    let mut h: Option<kurbo::Rect> = None;
    for s in &glyph.strokes {
        let b = s.skeleton.to_bezpath()?.bounding_box();
        h = Some(h.map_or(b, |h| h.union(b)));
    }
    Ok(h.map_or(0.0, |r| r.height()))
}

/// The layout of a crowded glyph's stems, for trying reliefs on.
struct Crowd {
    stems: Vec<Stem>,
    height: f64,
    centre: f64,
    /// How far the glyph's skeleton reaches, left and right, and the widest
    /// pen.
    reach: (f64, f64),
    widest: f64,
    advance: f64,
    targets: Vec<Option<f64>>,
}

impl Crowd {
    fn moved(&self, s: &Stem, spread: f64) -> Stem {
        let map = |p: Point| Point::new(self.centre + (p.x - self.centre) * spread, p.y);
        Stem {
            a: map(s.a),
            b: map(s.b),
            width: s.width,
        }
    }

    /// The narrowest counter under a relief, as a fraction of its target.
    fn worst(&self, inner: f64, spread: f64, whole: f64) -> f64 {
        let last = self.stems.len() - 1;
        let width = |i: usize| {
            let k = if i == 0 || i == last { 1.0 } else { inner };
            self.stems[i].width * k * whole
        };
        let mut worst = f64::INFINITY;
        for i in 0..last {
            let Some(target) = self.targets[i] else {
                continue;
            };
            let (a, b) = (
                self.moved(&self.stems[i], spread),
                self.moved(&self.stems[i + 1], spread),
            );
            if let Some((white, _)) = counter(&a, &b, self.height, (width(i), width(i + 1))) {
                worst = worst.min(white / target);
            }
        }
        worst
    }

    /// The widest spread that keeps `least` white at the cell's edges.
    fn spread_for_edge(&self, least: f64, whole: f64) -> f64 {
        let half = self.widest * whole / 2.0;
        let room_left = self.centre - least - half;
        let room_right = self.advance - least - half - self.centre;
        let (l, r) = (self.centre - self.reach.0, self.reach.1 - self.centre);
        let mut s = f64::INFINITY;
        if l > 1e-9 {
            s = s.min(room_left / l);
        }
        if r > 1e-9 {
            s = s.min(room_right / r);
        }
        if s.is_finite() { s.max(0.5) } else { 1.0 }
    }
}

/// Search `lo..=hi` for the value nearest `start` at which `ok` holds,
/// with `ok` monotone from `start` toward `end`.
fn settle(start: f64, end: f64, ok: impl Fn(f64) -> bool) -> Option<f64> {
    if ok(start) {
        return Some(start);
    }
    if !ok(end) {
        return None;
    }
    let (mut bad, mut good) = (start, end);
    for _ in 0..30 {
        let mid = (bad + good) / 2.0;
        if ok(mid) {
            good = mid;
        } else {
            bad = mid;
        }
    }
    Some(good)
}

/// How `glyph` is relieved when it is drawn with `style` in `font`. `None`
/// when it does not crowd. It is also `None` when the font is not monospace,
/// when the glyph has fewer than three stems side by side, or when there is
/// nothing to compare it with.
pub fn relief(font: &Font, glyph: &Glyph, style: &Style) -> Result<Option<Relief>> {
    if font.monospace.is_none() || glyph.baked || glyph.strokes.is_empty() || spans_cells(glyph) {
        return Ok(None);
    }
    let stems = stems_of(glyph, style)?;
    if stems.len() < 3 {
        return Ok(None);
    }
    let height = skeleton_height(glyph)?;
    let reference = reference(font, glyph, style)?;
    let mut targets = Vec::with_capacity(stems.len() - 1);
    let mut facing = 0;
    for pair in stems.windows(2) {
        let target = counter(&pair[0], &pair[1], height, (pair[0].width, pair[1].width)).and_then(
            |(_, parallel)| {
                if parallel {
                    reference.parallel.map(|r| r * PARALLEL_SHARE)
                } else {
                    reference.wedge.map(|r| r * WEDGE_SHARE)
                }
            },
        );
        facing += usize::from(target.is_some());
        targets.push(target);
    }
    if facing < 2 {
        return Ok(None);
    }
    let mut reach = (f64::INFINITY, f64::NEG_INFINITY);
    let mut widest: f64 = 0.0;
    for s in &glyph.strokes {
        let b = s.skeleton.to_bezpath()?.bounding_box();
        reach = (reach.0.min(b.x0), reach.1.max(b.x1));
        widest = widest.max(expand::effective_pen(glyph, s, style).width);
    }
    let crowd = Crowd {
        stems,
        height,
        centre: glyph.advance / 2.0,
        reach,
        widest,
        advance: glyph.advance,
        targets,
    };
    let before = crowd.worst(1.0, 1.0, 1.0);
    if before >= 1.0 {
        return Ok(None);
    }
    // The white kept at the cell's edges: half the n's. When the glyph has
    // less than that now, it keeps what it has, unless the relief needs that
    // room.
    let least_edge = reference.edge.map_or(0.0, |e| e * EDGE_SHARE);
    let fits = |inner: f64, spread: f64, whole: f64| crowd.worst(inner, spread, whole) >= 1.0;
    let widest_spread = |whole: f64| crowd.spread_for_edge(least_edge, whole);
    // An m that already reaches past its edge moves back inside it first.
    let base = widest_spread(1.0).min(1.0);
    let (inner, spread, whole) = if let Some(k) = settle(1.0, INNER_LEAST, |k| fits(k, base, 1.0)) {
        (k, base, 1.0)
    } else if let Some(s) = (widest_spread(1.0) > base)
        .then(|| settle(base, widest_spread(1.0), |s| fits(INNER_LEAST, s, 1.0)))
        .flatten()
    {
        (INNER_LEAST, s, 1.0)
    } else {
        let at = |h: f64| widest_spread(h).max(base);
        let h = settle(1.0, WHOLE_LEAST, |h| fits(INNER_LEAST, at(h), h)).unwrap_or(WHOLE_LEAST);
        (INNER_LEAST, at(h), h)
    };
    let tidy = |v: f64| (v * 1000.0).round() / 1000.0;
    Ok(Some(Relief {
        inner_share: tidy(inner),
        spread: tidy(spread),
        whole_share: tidy(whole),
        counter_before: tidy(before),
        counter_after: tidy(crowd.worst(inner, spread, whole)),
    }))
}

/// `glyph` as it is drawn in `font` with `style`, relieved when its stems
/// crowd. `None` otherwise: then the caller draws it as it is.
pub(crate) fn relieved(font: &Font, glyph: &Glyph, style: &Style) -> Result<Option<Glyph>> {
    let Some(r) = relief(font, glyph, style)? else {
        return Ok(None);
    };
    let stems = stems_of(glyph, style)?;
    let centre = glyph.advance / 2.0;
    let spread = |p: Point| Point::new(centre + (p.x - centre) * r.spread, p.y);
    let inner: Vec<(Point, Point, f64)> = stems[1..stems.len() - 1]
        .iter()
        .map(|s| (spread(s.a), spread(s.b), s.width))
        .collect();
    let ends = expand::stroke_ends(glyph, style, &font.metrics)?;
    let mut out = glyph.clone();
    for (i, stroke) in out.strokes.iter_mut().enumerate() {
        let path = stroke.skeleton.to_bezpath()?;
        let moved = if (r.spread - 1.0).abs() > 1e-9 {
            let mut els = path.elements().to_vec();
            for el in &mut els {
                map_points(el, spread);
            }
            BezPath::from_vec(els)
        } else {
            path
        };
        if r.inner_share < 1.0 {
            // The sweep reads a width profile along the skeleton as it draws
            // it. That skeleton is one segment longer at each end that the
            // sweep cuts flat (see `expand::sweep::extend_for_flats`), so the
            // keys are placed on the longer skeleton.
            let extended = |t: Option<Terminal>| {
                t.is_some_and(|t| matches!(t, Terminal::Flat { .. }) || t.is_serif())
            };
            let (head, tail) = ends.get(i).map_or((false, false), |e| {
                (
                    extended(Some(e.start.terminal)),
                    extended(Some(e.end.terminal)),
                )
            });
            if let Some(width) = thinned(&moved, &stroke.width, &inner, r.inner_share, head, tail) {
                stroke.width = width;
            }
        }
        stroke.skeleton = SvgPath::from_bezpath(&moved);
    }
    if r.whole_share < 1.0 {
        match out.pen.as_mut() {
            Some(own) => own.width *= r.whole_share,
            None => out.pen_scale = Some(out.pen_scale.unwrap_or(1.0) * r.whole_share),
        }
    }
    Ok(Some(out))
}

fn map_points(el: &mut kurbo::PathEl, f: impl Fn(Point) -> Point) {
    use kurbo::PathEl::*;
    match el {
        MoveTo(p) | LineTo(p) => *p = f(*p),
        QuadTo(a, b) => {
            *a = f(*a);
            *b = f(*b);
        }
        CurveTo(a, b, c) => {
            *a = f(*a);
            *b = f(*b);
            *c = f(*c);
        }
        ClosePath => {}
    }
}

fn factor_at(profile: &WidthProfile, t: f64) -> f64 {
    match profile {
        WidthProfile::Uniform => 1.0,
        WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. }
            if keys.is_empty() =>
        {
            1.0
        }
        WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. } => {
            let mut keys = keys.clone();
            keys.sort_by(|a, b| a.0.total_cmp(&b.0));
            if t <= keys[0].0 {
                return keys[0].1;
            }
            for w in keys.windows(2) {
                if t <= w[1].0 {
                    let u = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-9);
                    return w[0].1 + (w[1].1 - w[0].1) * u;
                }
            }
            keys[keys.len() - 1].1
        }
    }
}

fn distance_to(p: Point, a: Point, b: Point) -> f64 {
    let d = b - a;
    let len2 = d.hypot2();
    if len2 < 1e-12 {
        return (p - a).hypot();
    }
    let u = ((p - a).dot(d) / len2).clamp(0.0, 1.0);
    (p - (a + d * u)).hypot()
}

/// The stroke's width profile, with every part near an inner stem thinned to
/// `share`. The width eases back to full one pen width away. So a stroke that
/// runs into the stem (the next arch of m) meets the stem at the stem's own
/// width. `None` when the stroke passes no inner stem.
fn thinned(
    path: &BezPath,
    base: &WidthProfile,
    inner: &[(Point, Point, f64)],
    share: f64,
    head: bool,
    tail: bool,
) -> Option<WidthProfile> {
    let segs: Vec<PathSeg> = path.segments().collect();
    if segs.is_empty() {
        return None;
    }
    let lead = usize::from(head);
    let n = (segs.len() + lead + usize::from(tail)) as f64;
    const SAMPLES: usize = 24;
    let mut keys: Vec<(f64, f64)> = Vec::new();
    let mut touched = false;
    let mut first = None;
    let mut last = 1.0;
    for (i, seg) in segs.iter().enumerate() {
        for k in 0..=SAMPLES {
            let u = k as f64 / SAMPLES as f64;
            let p = seg.eval(u);
            let near = inner
                .iter()
                .map(|(a, b, w)| {
                    let x = (1.0 - distance_to(p, *a, *b) / w).clamp(0.0, 1.0);
                    x * x * (3.0 - 2.0 * x)
                })
                .fold(0.0_f64, f64::max);
            let relief = 1.0 - (1.0 - share) * near;
            touched |= near > 1e-3;
            let t = (i as f64 + lead as f64 + u) / n;
            first.get_or_insert(relief);
            last = relief;
            keys.push((t, relief));
        }
    }
    if !touched {
        return None;
    }
    if head {
        keys.insert(0, (0.0, first.unwrap_or(1.0)));
    }
    if tail {
        keys.push((1.0, last));
    }
    keys.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    let keys = keys
        .into_iter()
        .map(|(t, f)| (t, factor_at(base, t) * f))
        .collect();
    Some(WidthProfile::Keyframes { keys })
}

/// Whether `glyph` is drawn across several cells: a ligature of letters or of
/// operators. Its stems belong to several letters, each with a cell of its
/// own, so they do not crowd one cell. A keyword of six letters drawn with a
/// pen scale of 1.25 was read as one letter with eleven stems, and the relief
/// drew the whole word into half its width.
fn spans_cells(glyph: &Glyph) -> bool {
    glyph.ligature_of.len() > 1
}

/// Whether `glyph` has three or more stems side by side in a monospace cell.
/// If so, the drawing relieves the stems when they crowd. `add-style
/// --weight` then gives such a glyph the whole gain in weight rather than
/// holding back all of its stems, because the relief opens its counters where
/// they crowd.
pub fn relieves_itself(font: &Font, glyph: &Glyph) -> Result<bool> {
    if font.monospace.is_none() || glyph.baked || glyph.strokes.is_empty() || spans_cells(glyph) {
        return Ok(false);
    }
    let style = font.style_of(glyph);
    let stems = stems_of(glyph, style)?;
    if stems.len() < 3 {
        return Ok(false);
    }
    let height = skeleton_height(glyph)?;
    let facing = stems
        .windows(2)
        .filter(|p| counter(&p[0], &p[1], height, (p[0].width, p[1].width)).is_some())
        .count();
    Ok(facing >= 2)
}
