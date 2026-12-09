//! Natural variation. A person never writes a letter the same way twice,
//! and a font that repeats each letter exactly looks mechanical ("ll", "mm",
//! "ee", "оо"). Each lowercase letter carries one or two variants, which
//! loveletter draws from the letter's own skeleton. In a variant:
//!
//! - the loop is a little larger or smaller;
//! - the slant is a degree or two either way about the baseline;
//! - the tails are a little longer or shorter;
//! - the free stroke ends are a few units off.
//!
//! loveletter derives the variants; nobody draws them by hand. When the
//! letter changes, loveletter derives its variants again, as it does for
//! the joined forms and for the letters that are built on it. Each
//! derivation gives the same variant every time.
//!
//! In a joined font, every joined form varies too, but its plugs stay
//! exact. A plug is the stretch of a stroke from the `entry` or `exit`
//! anchor out to the edge. The variant keeps that stretch as it is, with
//! the direction in which the pen crosses the anchor, so neighbours still
//! meet. The body moves, and the tail between the body and the plug takes
//! up the difference.
//!
//! OpenType has no randomness, so the font picks each variant by position.
//! This choice is called the rotation. A `calt` lookup runs after the
//! joins. When a letter follows the same letter within [`REACH`] letters
//! of one word, the lookup gives it the variant after the one that the
//! earlier letter took. Any other letter takes the variant that its left
//! neighbour selects through a fixed hash of the two letters. So the same
//! letter twice in a row, or twice in a word, never repeats its form.
//! [`varied_run`] computes the same rotation for the layout and for every
//! preview.
//!
//! A variant is named after the glyph that it varies: `a.v2`, `a.v3`,
//! `a.join_out.v2`. It is kerned exactly like that glyph: the layout reads
//! the glyph's pairs for it, and the build writes those pairs for it.

use std::collections::{BTreeMap, BTreeSet};

use kurbo::{
    BezPath, ParamCurve, ParamCurveArclen, ParamCurveNearest, PathEl, PathSeg, Point, Vec2,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::{ENTRY, EXIT};
use crate::expand::{ExpandOptions, expand_named};
use crate::model::{Contour, Font, Glyph, Stroke, SvgPath};
use crate::ops::{Op, Reply};
use crate::{Error, ErrorCode, Result};

/// How many forms of a letter the rotation cycles through when no count
/// is asked for. The letter as drawn counts as one of them.
pub const DEFAULT_COUNT: u8 = 3;
/// How far the variants stray when no amount is asked for, as a fraction
/// of the largest amount ([`LOOP`], [`SLANT_DEGREES`], [`TAIL`], [`ENDS`]).
/// We tried it on a joined font with a broad pen. The full amount still
/// looks like one writer's hand and not like a wobble, and less hardly shows.
pub const DEFAULT_AMOUNT: f64 = 1.0;
/// How many letters back the rotation looks for the same letter in a word.
pub const REACH: usize = 8;
/// The furthest a loop grows or shrinks, as a fraction of its size.
pub const LOOP: f64 = 0.08;
/// The furthest a variant leans either way about the baseline, in degrees.
pub const SLANT_DEGREES: f64 = 2.0;
/// The furthest a tail grows or shrinks, as a fraction of its length.
pub const TAIL: f64 = 0.06;
/// The furthest a free stroke end moves along its stroke, in units of a
/// 1000-unit em.
pub const ENDS: f64 = 6.0;

/// The natural variation that the font asks for (`font variants on`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NaturalVariation {
    /// How many forms of each letter the rotation cycles through: 2 or 3.
    /// The letter as drawn counts as one of them.
    pub count: u8,
    /// How far the variants stray from the letter, from 0 to 1. At 1, a
    /// loop is 8% larger or smaller and a variant leans by 2°. A tail is 6%
    /// longer or shorter, and a free stroke end moves 6 units (in a
    /// 1000-unit em).
    pub amount: f64,
    /// Vary only a letter that directly follows itself (a doubled letter,
    /// `ll`, `mm`, `бб`), and keep one form for every other letter. When
    /// this is off, every lowercase letter varies everywhere, because a
    /// person never writes a letter the same way twice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat_only: bool,
}

impl Default for NaturalVariation {
    fn default() -> Self {
        NaturalVariation {
            count: DEFAULT_COUNT,
            amount: DEFAULT_AMOUNT,
            repeat_only: false,
        }
    }
}

impl NaturalVariation {
    pub fn validate(&self) -> Result<()> {
        if !(2..=3).contains(&self.count) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "natural variation cycles through 2 or 3 forms of a letter, not {}",
                    self.count
                ),
            )
            .with_hint("Pass `--count 2` or `--count 3`."));
        }
        if !self.amount.is_finite() || !(0.0..=1.0).contains(&self.amount) {
            return Err(Error::new(
                ErrorCode::Validation,
                "the variation amount must be between 0 and 1",
            )
            .with_hint(
                "Pass `--amount 0.6`: 0 draws every variant as the letter, 1 strays the furthest.",
            ));
        }
        Ok(())
    }
}

/// The name of the `k`th form of a glyph (2 or 3): `a.v2`.
pub fn variant_name(glyph: &str, k: u8) -> String {
    format!("{glyph}.v{k}")
}

/// The glyph that a variant's name points to, and which form the variant
/// is: `("a.join_out", 2)` for `a.join_out.v2`. `None` for any other name.
pub fn variant_of(name: &str) -> Option<(&str, u8)> {
    let (base, suffix) = name.rsplit_once('.')?;
    let k = match suffix {
        "v2" => 2,
        "v3" => 3,
        _ => return None,
    };
    (!base.is_empty()).then_some((base, k))
}

/// Whether a glyph is a variant that natural variation derived. That is
/// true when its name marks it as a variant, the glyph that it varies is in
/// the font, and the font has natural variation turned on.
pub fn is_variant(font: &Font, name: &str) -> bool {
    font.natural_variation.is_some_and(|v| {
        variant_of(name).is_some_and(|(base, k)| k <= v.count && font.glyphs.contains_key(base))
    })
}

/// The glyph that a name stands for when its variant suffix is ignored:
/// `a` for `a.v2`, and the name itself for any other glyph.
pub fn unvaried<'a>(font: &Font, name: &'a str) -> &'a str {
    match variant_of(name) {
        Some((base, _)) if is_variant(font, name) => base,
        _ => name,
    }
}

/// The letter at the start of a glyph's name: `a` for `a.join_out.v2`.
fn letter_part(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// Whether a glyph carries a plug of a joined font.
fn is_plugged(glyph: &Glyph) -> bool {
    glyph
        .anchors
        .iter()
        .any(|a| a.name == ENTRY || a.name == EXIT)
}

/// Whether a glyph is drawn from strokes, either its own or those of a
/// letter that it is built on, so that a variant can be drawn from them.
fn drawn_from_strokes(font: &Font, glyph: &Glyph, depth: usize) -> bool {
    !glyph.baked
        && (!glyph.strokes.is_empty()
            || (depth < 4
                && glyph.components.iter().any(|c| {
                    font.glyphs
                        .get(&c.base)
                        .is_some_and(|b| !b.is_mark() && drawn_from_strokes(font, b, depth + 1))
                })))
}

/// Whether a letter varies. A letter varies when it is lowercase, belongs
/// to a script written left to right, and is drawn from strokes. A
/// ligature, a joining or reordering form, and a mark keep their one form.
pub fn varies(font: &Font, glyph: &Glyph) -> bool {
    variant_of(&glyph.name).is_none()
        && !glyph.is_mark()
        && glyph.ligature_of.is_empty()
        && glyph.shaping.is_none()
        && glyph.reordering.is_none()
        && glyph.unicodes.iter().any(|c| {
            c.is_alphabetic()
                && c.is_lowercase()
                && !crate::reading_direction::reads_right_to_left(*c)
        })
        && drawn_from_strokes(font, glyph, 0)
}

/// The joined forms of a letter: the glyphs that are named after it and
/// carry a plug.
fn forms_of<'a>(font: &'a Font, letter: &str) -> Vec<&'a Glyph> {
    let prefix = format!("{letter}.");
    font.ordered_glyphs()
        .filter(|g| g.name.starts_with(&prefix) && variant_of(&g.name).is_none() && is_plugged(g))
        .collect()
}

/// [`forms_of`] in name order. The glyphs that are named after the letter
/// sit together in the font's map. So a caller that keeps its own order
/// does not need to read the whole font again for each letter. The
/// rotation is such a caller: it asks for every letter that varies.
fn forms_named_after<'a>(font: &'a Font, letter: &str) -> impl Iterator<Item = &'a Glyph> {
    let prefix = format!("{letter}.");
    font.glyphs
        .range(prefix.clone()..)
        .take_while(move |(name, _)| name.starts_with(&prefix))
        .map(|(_, g)| g)
        .filter(|g| variant_of(&g.name).is_none() && is_plugged(g))
}

/// The letter that a varying glyph belongs to: the glyph itself, or the
/// letter of which it is a joined form. `None` for a glyph that does not
/// vary.
fn member_letter<'a>(font: &'a Font, name: &str) -> Option<&'a Glyph> {
    let glyph = font.glyphs.get(name)?;
    if variant_of(name).is_some() {
        return None;
    }
    if varies(font, glyph) {
        return Some(glyph);
    }
    let letter = font.glyphs.get(letter_part(name))?;
    (letter.name != name && is_plugged(glyph) && varies(font, letter)).then_some(letter)
}

/// The letters that vary, in display order.
pub fn varied_letters(font: &Font) -> Vec<String> {
    font.ordered_glyphs()
        .filter(|g| varies(font, g))
        .map(|g| g.name.clone())
        .collect()
}

/// A fixed hash of names, the same on every machine and in every build.
fn hash(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for b in part.bytes().chain(std::iter::once(0xff)) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    // A final mixing step, so that similar names get very different hashes.
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// A number in [0, 1) from a hash.
fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// How one variant of one letter strays from the letter. It is the same
/// for every form of the letter, so the joined forms vary as the letter does.
#[derive(Debug, Clone, Copy)]
struct Wobble {
    /// The scale of the loop across its width. Along its height the loop
    /// strays half as far.
    loop_scale: f64,
    /// The lean about the baseline, as the horizontal shift per unit of
    /// height.
    lean: f64,
    entry_tail: f64,
    exit_tail: f64,
    /// How far the free stroke ends move along their stroke: first the
    /// start of a stroke, then its end.
    start_end: f64,
    end_end: f64,
    /// Where a dot moves.
    dot: Vec2,
}

impl Wobble {
    fn of(letter: &str, k: u8, amount: f64, upm: f64) -> Wobble {
        let k_text = k.to_string();
        // Each kind of change goes one way in the second form and the other
        // way in the third. So the two forms differ from each other as much
        // as from the letter. A hash of the letter's name sets how far.
        let draw = |what: &str, furthest: f64| {
            let sign = if hash(&[letter, what]) & 1 == 0 {
                1.0
            } else {
                -1.0
            };
            let sign = if k == 3 { -sign } else { sign };
            let size = 0.55 + 0.45 * unit(hash(&[letter, what, &k_text]));
            sign * size * amount * furthest
        };
        let units = upm / 1000.0;
        Wobble {
            loop_scale: 1.0 + draw("loop", LOOP),
            lean: draw("slant", SLANT_DEGREES).to_radians().tan(),
            entry_tail: 1.0 + draw("entry tail", TAIL),
            exit_tail: 1.0 + draw("exit tail", TAIL),
            start_end: draw("start", ENDS * units),
            end_end: draw("end", ENDS * units),
            dot: Vec2::new(draw("dot x", ENDS * units), draw("dot y", ENDS * units)),
        }
    }

    /// Where the body of the letter moves a point: the point is leaned
    /// about the baseline and moved along it by `shift`.
    fn body(&self, p: Point, shift: f64) -> Point {
        Point::new(p.x + self.lean * p.y + shift, p.y)
    }
}

/// How a point of a skeleton may move.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    /// Moves with the body.
    Free,
    /// Part of a plug: stays exactly where it is.
    Fixed,
    /// In a loop: scaled about its centre, then moves with the body.
    Loop(usize),
}

#[derive(Debug, Clone, Copy)]
enum Seg {
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
}

impl Seg {
    fn end(self) -> Point {
        match self {
            Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => p,
        }
    }

    fn path_seg(self, from: Point) -> PathSeg {
        match self {
            Seg::Line(p) => PathSeg::Line(kurbo::Line::new(from, p)),
            Seg::Quad(a, p) => PathSeg::Quad(kurbo::QuadBez::new(from, a, p)),
            Seg::Cubic(a, b, p) => PathSeg::Cubic(kurbo::CubicBez::new(from, a, b, p)),
        }
    }

    fn of(seg: PathSeg) -> Seg {
        match seg {
            PathSeg::Line(l) => Seg::Line(l.p1),
            PathSeg::Quad(q) => Seg::Quad(q.p1, q.p2),
            PathSeg::Cubic(c) => Seg::Cubic(c.p1, c.p2, c.p3),
        }
    }

    fn points_mut(&mut self) -> Vec<&mut Point> {
        match self {
            Seg::Line(p) => vec![p],
            Seg::Quad(a, p) => vec![a, p],
            Seg::Cubic(a, b, p) => vec![a, b, p],
        }
    }
}

/// One subpath of a skeleton, with how each of its points may move.
#[derive(Debug, Clone)]
struct Sub {
    start: Point,
    segs: Vec<Seg>,
    closed: bool,
    start_hold: Hold,
    /// One per point of each segment, in order (the end last).
    holds: Vec<Vec<Hold>>,
}

impl Sub {
    fn seg_start(&self, i: usize) -> Point {
        if i == 0 {
            self.start
        } else {
            self.segs[i - 1].end()
        }
    }

    fn path_seg(&self, i: usize) -> PathSeg {
        self.segs[i].path_seg(self.seg_start(i))
    }

    fn end(&self) -> Point {
        self.segs.last().map_or(self.start, |s| s.end())
    }

    fn length(&self) -> f64 {
        (0..self.segs.len())
            .map(|i| self.path_seg(i).arclen(0.1))
            .sum()
    }

    /// Cut segment `i` at `t`. After the cut, the new point is the end of
    /// segment `i`. A cut at either end of a segment adds nothing, and the
    /// point that is already there becomes the cut. Returns the cut as a
    /// point index: 0 is the start, and `n` is the end of segment `n - 1`.
    fn cut(&mut self, i: usize, t: f64) -> usize {
        if t <= 1e-6 {
            return i;
        }
        if t >= 1.0 - 1e-6 {
            return i + 1;
        }
        let seg = self.path_seg(i);
        let first = Seg::of(seg.subsegment(0.0..t));
        let second = Seg::of(seg.subsegment(t..1.0));
        self.segs[i] = first;
        self.segs.insert(i + 1, second);
        // Each half keeps the holds of its outer points. The new point is
        // fixed only when the whole segment was fixed.
        let h = self.holds[i].clone();
        let (head, tail) = (h[0], h[h.len() - 1]);
        let new_point = if head == Hold::Fixed && tail == Hold::Fixed {
            Hold::Fixed
        } else {
            Hold::Free
        };
        let near_end = if h.len() >= 2 {
            h[h.len() - 2]
        } else {
            new_point
        };
        let (n1, n2) = (point_count(first), point_count(second));
        self.holds[i] = (0..n1)
            .map(|j| if j + 1 == n1 { new_point } else { head })
            .collect();
        self.holds.insert(
            i + 1,
            (0..n2)
                .map(|j| if j + 1 == n2 { tail } else { near_end })
                .collect(),
        );
        i + 1
    }

    /// The point at index `n` (see [`Sub::cut`]).
    fn point(&self, n: usize) -> Point {
        if n == 0 {
            self.start
        } else {
            self.segs[n - 1].end()
        }
    }

    fn hold_at(&mut self, n: usize) -> &mut Hold {
        if n == 0 {
            &mut self.start_hold
        } else {
            let seg = &mut self.holds[n - 1];
            let last = seg.len() - 1;
            &mut seg[last]
        }
    }

    /// Samples along the subpath. Each sample holds the segment, the
    /// parameter, the point, and the distance from the start.
    fn samples(&self, per_segment: usize) -> Vec<(usize, f64, Point, f64)> {
        let mut out = vec![(0, 0.0, self.start, 0.0)];
        let mut along = 0.0;
        for i in 0..self.segs.len() {
            let seg = self.path_seg(i);
            let mut last = seg.eval(0.0);
            for s in 1..=per_segment {
                let t = s as f64 / per_segment as f64;
                let p = seg.eval(t);
                along += (p - last).hypot();
                last = p;
                out.push((i, t, p, along));
            }
        }
        out
    }

    fn to_path(&self, path: &mut BezPath) {
        path.move_to(self.start);
        for s in &self.segs {
            match *s {
                Seg::Line(p) => path.line_to(p),
                Seg::Quad(a, p) => path.quad_to(a, p),
                Seg::Cubic(a, b, p) => path.curve_to(a, b, p),
            }
        }
        if self.closed {
            path.close_path();
        }
    }
}

fn point_count(seg: Seg) -> usize {
    match seg {
        Seg::Line(_) => 1,
        Seg::Quad(..) => 2,
        Seg::Cubic(..) => 3,
    }
}

fn subs_of(path: &BezPath) -> Vec<Sub> {
    let mut out: Vec<Sub> = Vec::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => out.push(Sub {
                start: p,
                segs: Vec::new(),
                closed: false,
                start_hold: Hold::Free,
                holds: Vec::new(),
            }),
            PathEl::LineTo(p) => push_seg(&mut out, Seg::Line(p)),
            PathEl::QuadTo(a, p) => push_seg(&mut out, Seg::Quad(a, p)),
            PathEl::CurveTo(a, b, p) => push_seg(&mut out, Seg::Cubic(a, b, p)),
            PathEl::ClosePath => {
                if let Some(s) = out.last_mut() {
                    s.closed = true;
                }
            }
        }
    }
    out
}

fn push_seg(out: &mut Vec<Sub>, seg: Seg) {
    if out.is_empty() {
        out.push(Sub {
            start: Point::ZERO,
            segs: Vec::new(),
            closed: false,
            start_hold: Hold::Free,
            holds: Vec::new(),
        });
    }
    if let Some(s) = out.last_mut() {
        s.holds.push(vec![Hold::Free; point_count(seg)]);
        s.segs.push(seg);
    }
}

/// A loop: its centre, and whether it is a closed bowl.
#[derive(Debug, Clone, Copy)]
struct Loop {
    centre: Point,
}

/// A skeleton that is about to be varied: the subpaths of every stroke,
/// and which strokes are dots.
struct Skeleton {
    strokes: Vec<Vec<Sub>>,
    dots: Vec<bool>,
    loops: Vec<Loop>,
}

impl Skeleton {
    fn of(strokes: &[Stroke], pen: f64) -> Result<Skeleton> {
        let mut subs = Vec::new();
        let mut dots = Vec::new();
        for s in strokes {
            let path = s.skeleton.to_bezpath()?;
            let these = subs_of(&path);
            let length: f64 = these.iter().map(Sub::length).sum();
            dots.push(length <= pen);
            subs.push(these);
        }
        Ok(Skeleton {
            strokes: subs,
            dots,
            loops: Vec::new(),
        })
    }

    /// Keep still the stretch of the stroke that runs from `plug` out to
    /// the nearer end, together with the direction in which the pen crosses
    /// `plug`. When the plug lies on a stroke, returns the length of the
    /// tail inside the plug, which is the piece between the plug and the
    /// body.
    fn hold_plug(&mut self, plug: Point, pen: f64) -> Option<f64> {
        let mut best: Option<(usize, usize, usize, f64, f64)> = None;
        for (si, stroke) in self.strokes.iter().enumerate() {
            if self.dots[si] {
                continue;
            }
            for (bi, sub) in stroke.iter().enumerate() {
                if sub.closed {
                    continue;
                }
                for i in 0..sub.segs.len() {
                    let near = sub.path_seg(i).nearest(plug, 1e-6);
                    let d = near.distance_sq.sqrt();
                    if best.is_none_or(|b| d < b.4) {
                        best = Some((si, bi, i, near.t, d));
                    }
                }
            }
        }
        let (si, bi, i, t, d) = best?;
        if d > pen {
            return None;
        }
        let sub = &mut self.strokes[si][bi];
        let n = sub.cut(i, t);
        let last = sub.segs.len();
        let before: f64 = (0..n).map(|j| sub.path_seg(j).arclen(0.1)).sum();
        let after: f64 = (n..last).map(|j| sub.path_seg(j).arclen(0.1)).sum();
        if after <= before {
            // The stretch of the plug runs to the end of the subpath.
            for holds in sub.holds.iter_mut().take(last).skip(n) {
                holds.fill(Hold::Fixed);
            }
            if n > 0 {
                let seg = &mut sub.holds[n - 1];
                let len = seg.len();
                seg[len - 1] = Hold::Fixed;
                if len >= 2 {
                    seg[len - 2] = Hold::Fixed;
                }
            } else {
                sub.start_hold = Hold::Fixed;
            }
            (n > 0).then(|| (sub.point(n) - sub.point(n - 1)).hypot())
        } else {
            sub.start_hold = Hold::Fixed;
            for holds in sub.holds.iter_mut().take(n) {
                holds.fill(Hold::Fixed);
            }
            if n < last {
                let seg = &mut sub.holds[n];
                if seg.len() >= 2 {
                    seg[0] = Hold::Fixed;
                }
            }
            (n < last).then(|| (sub.point(n + 1) - sub.point(n)).hypot())
        }
    }

    /// Find the loop of each subpath. A closed subpath is a loop as a
    /// whole. An open subpath has a loop where it comes back within one pen
    /// width of itself, far enough along to have gone round.
    fn find_loops(&mut self, pen: f64) {
        for si in 0..self.strokes.len() {
            if self.dots[si] {
                continue;
            }
            for bi in 0..self.strokes[si].len() {
                let sub = &mut self.strokes[si][bi];
                if sub.segs.is_empty() {
                    continue;
                }
                let id = self.loops.len();
                if sub.closed {
                    let samples = sub.samples(8);
                    let (mut lo, mut hi) = (sub.start, sub.start);
                    for (_, _, p, _) in &samples {
                        lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
                        hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
                    }
                    self.loops.push(Loop {
                        centre: lo.midpoint(hi),
                    });
                    if sub.start_hold == Hold::Free {
                        sub.start_hold = Hold::Loop(id);
                    }
                    for seg in &mut sub.holds {
                        for h in seg.iter_mut().filter(|h| **h == Hold::Free) {
                            *h = Hold::Loop(id);
                        }
                    }
                    continue;
                }
                let samples = sub.samples(12);
                let total = samples.last().map_or(0.0, |s| s.3);
                let apart = (3.0 * pen).max(0.15 * total);
                let mut best: Option<(usize, usize, f64)> = None;
                for a in 0..samples.len() {
                    for b in a + 1..samples.len() {
                        if samples[b].3 - samples[a].3 < apart {
                            continue;
                        }
                        let d = (samples[b].2 - samples[a].2).hypot();
                        if d < 0.9 * pen && best.is_none_or(|x| d < x.2) {
                            best = Some((a, b, d));
                        }
                    }
                }
                let Some((a, b, _)) = best else {
                    continue;
                };
                let (ia, ta) = (samples[a].0, samples[a].1);
                let (ib, tb) = (samples[b].0, samples[b].1);
                // Cut at the later point first, so that the earlier point
                // keeps its segment. When both are in the same segment, the
                // earlier point now lies on the first half.
                let nb = sub.cut(ib, tb);
                let ta = if ia == ib && tb > 1e-6 && tb < 1.0 - 1e-6 {
                    ta / tb
                } else {
                    ta
                };
                let before = sub.segs.len();
                let na = sub.cut(ia, ta);
                let nb = nb + (sub.segs.len() - before);
                let last = sub.segs.len();
                let centre = if na == 0 {
                    sub.point(nb)
                } else if nb >= last {
                    sub.point(na)
                } else {
                    sub.point(na).midpoint(sub.point(nb))
                };
                self.loops.push(Loop { centre });
                if *sub.hold_at(na) == Hold::Free {
                    *sub.hold_at(na) = Hold::Loop(id);
                }
                for holds in sub.holds.iter_mut().take(nb.min(last)).skip(na) {
                    for h in holds.iter_mut().filter(|h| **h == Hold::Free) {
                        *h = Hold::Loop(id);
                    }
                }
            }
        }
    }

    /// Whether a stroke end is free, which means that no other ink lies
    /// within one pen width of it. The end is the start or the end of
    /// subpath `bi` of stroke `si`.
    fn end_is_free(&self, si: usize, bi: usize, at_end: bool, pen: f64) -> bool {
        let reach = 0.75 * pen;
        let end = &self.strokes[si][bi];
        let p = if at_end { end.end() } else { end.start };
        for (sj, stroke) in self.strokes.iter().enumerate() {
            for (bj, sub) in stroke.iter().enumerate() {
                let samples = sub.samples(12);
                let own = sj == si && bj == bi;
                let total = samples.last().map_or(0.0, |s| s.3);
                for (_, _, q, along) in &samples {
                    // A subpath always runs through its own end. Only a
                    // part of it that has gone well away and come back counts.
                    let from_end = if at_end { total - along } else { *along };
                    if own && from_end < 3.0 * pen {
                        continue;
                    }
                    if (*q - p).hypot() < reach {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// Scale `p` about the centre of a loop: by `s` across the width, and
/// half as far along the height.
fn loop_scaled(p: Point, centre: Point, s: f64) -> Point {
    let sy = 1.0 + (s - 1.0) * 0.5;
    Point::new(
        centre.x + (p.x - centre.x) * s,
        centre.y + (p.y - centre.y) * sy,
    )
}

/// Move the end of a stroke along the stroke's own direction by `by`.
/// The end point and the handle beside it both move, so the end keeps its
/// direction.
fn move_end(sub: &mut Sub, at_end: bool, by: f64) {
    if sub.segs.is_empty() || by == 0.0 {
        return;
    }
    if at_end {
        let i = sub.segs.len() - 1;
        let seg = sub.path_seg(i);
        let d = seg.eval(1.0) - seg.eval(0.999);
        let Some(dir) = unit_vec(d) else { return };
        let mut points = sub.segs[i].points_mut();
        let n = points.len();
        *points[n - 1] += dir * by;
        if n >= 2 {
            *points[n - 2] += dir * by;
        }
    } else {
        let seg = sub.path_seg(0);
        let d = seg.eval(0.0) - seg.eval(0.001);
        let Some(dir) = unit_vec(d) else { return };
        sub.start += dir * by;
        if point_count(sub.segs[0]) >= 2 {
            let mut points = sub.segs[0].points_mut();
            *points[0] += dir * by;
        }
    }
}

fn unit_vec(v: Vec2) -> Option<Vec2> {
    let len = v.hypot();
    (len > 1e-9).then(|| v / len)
}

/// Stretch a tail by `s` about its other end. A tail is the segment at one
/// end of a subpath. The tail keeps its direction where it leaves the body.
fn stretch_tail(sub: &mut Sub, at_end: bool, s: f64) {
    if sub.segs.is_empty() || s == 1.0 {
        return;
    }
    if at_end {
        let i = sub.segs.len() - 1;
        let pivot = sub.seg_start(i);
        for p in sub.segs[i].points_mut() {
            *p = pivot + (*p - pivot) * s;
        }
    } else {
        let pivot = sub.segs[0].end();
        sub.start = pivot + (sub.start - pivot) * s;
        let mut points = sub.segs[0].points_mut();
        let n = points.len();
        for p in points.iter_mut().take(n - 1) {
            **p = pivot + (**p - pivot) * s;
        }
    }
}

/// The `k`th form of a glyph that varies. Its strokes vary in the same way
/// as those of `letter`, and its plugs stay exactly where they were. A glyph
/// that is built on a varying letter is built on that letter's `k`th form.
fn variant(font: &Font, letter: &str, glyph: &Glyph, k: u8, v: NaturalVariation) -> Result<Glyph> {
    let wobble = Wobble::of(letter, k, v.amount, f64::from(font.metrics.upm));
    let pen = font.pen_of(glyph).width.max(1.0);
    let slant = font.metrics.slant();
    let upright = slant.inverse();
    let plugs: Vec<(bool, Point)> = glyph
        .anchors
        .iter()
        .filter(|a| a.name == ENTRY || a.name == EXIT)
        .map(|a| (a.name == EXIT, upright * Point::new(a.x, a.y)))
        .collect();
    let mut out = glyph.clone();
    out.name = variant_name(&glyph.name, k);
    out.unicodes.clear();
    let mut shift = 0.0;
    if !glyph.strokes.is_empty() {
        let mut sk = Skeleton::of(&glyph.strokes, pen)?;
        let mut exit_tail = None;
        let mut entry_tail = None;
        for (exit, p) in &plugs {
            let tail = sk.hold_plug(*p, pen);
            if *exit {
                exit_tail = exit_tail.or(tail);
            } else {
                entry_tail = entry_tail.or(tail);
            }
        }
        // Between two plugs, the body moves along the line. The tail on one
        // side grows and the tail on the other side shrinks, and the plugs
        // stay where they were.
        shift = match (exit_tail, entry_tail) {
            (Some(len), _) => (wobble.exit_tail - 1.0) * len,
            (None, Some(len)) => -(wobble.entry_tail - 1.0) * len,
            _ => 0.0,
        };
        // The free ends are found on the letter as drawn.
        let mut free_ends: Vec<(usize, usize, bool)> = Vec::new();
        for si in 0..sk.strokes.len() {
            if sk.dots[si] {
                continue;
            }
            for bi in 0..sk.strokes[si].len() {
                if sk.strokes[si][bi].closed || sk.strokes[si][bi].segs.is_empty() {
                    continue;
                }
                for at_end in [false, true] {
                    if sk.end_is_free(si, bi, at_end, pen) {
                        free_ends.push((si, bi, at_end));
                    }
                }
            }
        }
        sk.find_loops(pen);
        let loops = sk.loops.clone();
        let place = |p: Point, hold: Hold| match hold {
            Hold::Fixed => p,
            Hold::Free => wobble.body(p, shift),
            Hold::Loop(id) => {
                wobble.body(loop_scaled(p, loops[id].centre, wobble.loop_scale), shift)
            }
        };
        for (si, stroke) in sk.strokes.iter_mut().enumerate() {
            for sub in stroke.iter_mut() {
                if sk.dots[si] {
                    if sub.start_hold != Hold::Fixed {
                        sub.start = wobble.body(sub.start, shift) + wobble.dot;
                    }
                    for (seg, holds) in sub.segs.iter_mut().zip(&sub.holds) {
                        for (p, h) in seg.points_mut().into_iter().zip(holds) {
                            if *h != Hold::Fixed {
                                *p = wobble.body(*p, shift) + wobble.dot;
                            }
                        }
                    }
                    continue;
                }
                sub.start = place(sub.start, sub.start_hold);
                for (seg, holds) in sub.segs.iter_mut().zip(&sub.holds) {
                    for (p, h) in seg.points_mut().into_iter().zip(holds) {
                        *p = place(*p, *h);
                    }
                }
            }
        }
        // The entry and exit tails of the letter, where no plug holds them:
        // the start of the first stroke and the end of the last stroke.
        let writing: Vec<usize> = (0..sk.strokes.len()).filter(|&i| !sk.dots[i]).collect();
        let is_free = |si: usize, bi: usize, at_end: bool| free_ends.contains(&(si, bi, at_end));
        if plugs.is_empty() {
            if let Some(&first) = writing.first()
                && is_free(first, 0, false)
            {
                stretch_tail(&mut sk.strokes[first][0], false, wobble.entry_tail);
            }
            if let Some(&last) = writing.last() {
                let bi = sk.strokes[last].len().saturating_sub(1);
                if is_free(last, bi, true) {
                    stretch_tail(&mut sk.strokes[last][bi], true, wobble.exit_tail);
                }
            }
        }
        for &(si, bi, at_end) in &free_ends {
            let sub = &mut sk.strokes[si][bi];
            let held = if at_end {
                sub.holds.last().and_then(|h| h.last()) == Some(&Hold::Fixed)
            } else {
                sub.start_hold == Hold::Fixed
            };
            if !held {
                move_end(
                    sub,
                    at_end,
                    if at_end {
                        wobble.end_end
                    } else {
                        wobble.start_end
                    },
                );
            }
        }
        for (stroke, subs) in out.strokes.iter_mut().zip(&sk.strokes) {
            let mut path = BezPath::new();
            for sub in subs {
                sub.to_path(&mut path);
            }
            stroke.skeleton = SvgPath::from_bezpath(&path);
        }
    }
    // Anchors move with the body; the plugs stay where they are.
    for a in out.anchors.iter_mut() {
        if a.name == ENTRY || a.name == EXIT {
            continue;
        }
        let p = slant * wobble.body(upright * Point::new(a.x, a.y), shift);
        a.x = p.x;
        a.y = p.y;
    }
    // A glyph that is built on a varying letter is built on that letter's
    // form.
    for c in out.components.iter_mut() {
        if font
            .glyphs
            .get(&c.base)
            .is_some_and(|b| member_letter(font, &b.name).is_some())
        {
            c.base = variant_name(&c.base, k);
        }
    }
    Ok(out)
}

/// The variants that a glyph should carry in the font as it is now. When
/// the glyph varies, these are every form after the first, up to the count.
/// Otherwise the list is empty.
fn wanted(font: &Font, name: &str) -> Vec<Glyph> {
    let Some(v) = font.natural_variation else {
        return Vec::new();
    };
    let Some(letter) = member_letter(font, name) else {
        return Vec::new();
    };
    let Some(glyph) = font.glyphs.get(name) else {
        return Vec::new();
    };
    (2..=v.count)
        .filter_map(|k| variant(font, &letter.name, glyph, k, v).ok())
        .collect()
}

/// Outlines that are already drawn, keyed by everything that shapes them:
/// the variant as derived, its style, the font's lines, and the glyphs that
/// it is built on. loveletter does not draw a variant again when its inputs
/// did not change. So an app that drew the variants in advance (see
/// [`draw_ahead`]) applies them at once. The store lasts for the life of
/// the process.
static OUTLINES: std::sync::Mutex<Option<std::collections::HashMap<u64, Vec<Contour>>>> =
    std::sync::Mutex::new(None);

/// The largest number of outlines kept. Past it, the store is emptied
/// and starts again.
const OUTLINES_KEPT: usize = 50_000;

/// A hash of everything that shapes a glyph's outline.
fn outline_key(font: &Font, glyph: &Glyph) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    fn feed(font: &Font, glyph: &Glyph, depth: usize, h: &mut impl Hasher) -> Option<()> {
        let mut bare = glyph.clone();
        bare.outline.clear();
        serde_json::to_string(&bare).ok()?.hash(h);
        serde_json::to_string(font.style_of(glyph)).ok()?.hash(h);
        if depth < 4 {
            for c in &glyph.components {
                if let Some(base) = font.glyphs.get(&c.base) {
                    feed(font, base, depth + 1, h)?;
                }
            }
        }
        Some(())
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&font.metrics).ok()?.hash(&mut h);
    feed(font, glyph, 0, &mut h)?;
    Some(h.finish())
}

/// The outline of a variant. It comes from the store when the same inputs
/// were drawn before. Otherwise loveletter draws it and keeps it.
fn outline_of(font: &Font, name: &str) -> Result<Vec<Contour>> {
    let glyph = font.glyph(name)?;
    let key = outline_key(font, glyph);
    if let Some(key) = key
        && let Ok(store) = OUTLINES.lock()
        && let Some(outline) = store.as_ref().and_then(|m| m.get(&key))
    {
        return Ok(outline.clone());
    }
    let outline = expand_named(font, name, &ExpandOptions::default())?;
    if let Some(key) = key
        && let Ok(mut store) = OUTLINES.lock()
    {
        let map = store.get_or_insert_with(Default::default);
        if map.len() >= OUTLINES_KEPT {
            map.clear();
        }
        map.insert(key, outline.clone());
    }
    Ok(outline)
}

/// Each glyph that varies, with the variants that it should carry. The
/// glyphs are derived in parallel.
fn plan(font: &Font, names: &[String]) -> Vec<(String, Vec<Glyph>)> {
    use rayon::prelude::*;
    names
        .par_iter()
        .map(|n| (n.clone(), wanted(font, n)))
        .collect()
}

/// Put the planned variants in the font and take out the ones that are no
/// longer wanted. Then draw the new outlines in parallel. `cancelled` stops
/// the drawing between glyphs, and `drawn` counts each glyph drawn. Returns
/// the names that changed, and each variant that it set or took out, as it
/// was before (`None` for a variant that the font did not hold).
fn put(
    font: &mut Font,
    planned: Vec<(String, Vec<Glyph>)>,
    cancelled: &std::sync::atomic::AtomicBool,
    drawn: &std::sync::atomic::AtomicUsize,
) -> (Vec<String>, Vec<AsItWas>) {
    use rayon::prelude::*;
    use std::sync::atomic::Ordering;
    let mut changed = Vec::new();
    let mut taken_out: Vec<AsItWas> = Vec::new();
    let mut before: BTreeMap<String, Option<Glyph>> = BTreeMap::new();
    for (name, new) in planned {
        for k in 2..=3 {
            let vname = variant_name(&name, k);
            if !new.iter().any(|g| g.name == vname) && font.glyphs.contains_key(&vname) {
                let was = font.remove_glyph(&vname);
                taken_out.push((vname.clone(), was));
                changed.push(vname);
            }
        }
        for glyph in new {
            before.insert(glyph.name.clone(), font.glyphs.get(&glyph.name).cloned());
            font.insert_glyph(glyph);
        }
    }
    let names: Vec<String> = before.keys().cloned().collect();
    // Marks are placed on the anchors of their base before anything is
    // drawn.
    for name in &names {
        let _ = crate::ops::seat(font, name);
    }
    let shared: &Font = font;
    let outlines: Vec<(String, Option<Vec<Contour>>)> = names
        .par_iter()
        .map(|name| {
            if cancelled.load(Ordering::Relaxed) {
                return (name.clone(), None);
            }
            let outline = outline_of(shared, name).ok();
            drawn.fetch_add(1, Ordering::Relaxed);
            (name.clone(), outline)
        })
        .collect();
    for (name, outline) in outlines {
        match outline {
            Some(outline) => {
                if let Ok(g) = font.glyph_mut(&name) {
                    g.outline = outline;
                }
            }
            // A variant that cannot be drawn is left out. The rotation
            // skips a letter whose forms are not all there.
            None => {
                font.remove_glyph(&name);
            }
        }
        if font.glyphs.get(&name) != before.get(&name).and_then(Option::as_ref) {
            changed.push(name);
        }
    }
    taken_out.extend(before);
    (changed, taken_out)
}

/// A glyph by name as it was before a follow set it or took it out: `None`
/// when the font did not hold it.
pub(crate) type AsItWas = (String, Option<Glyph>);

/// Bring the variants of these glyphs in line with them. A variant is drawn
/// again, or taken out where its glyph no longer varies. Returns the names
/// that changed.
fn sync(font: &mut Font, names: &[String]) -> Vec<String> {
    sync_keeping(font, names).0
}

/// [`sync`], which also returns each variant that it set or took out, as it
/// was before.
fn sync_keeping(font: &mut Font, names: &[String]) -> (Vec<String>, Vec<AsItWas>) {
    let planned = plan(font, names);
    let never = std::sync::atomic::AtomicBool::new(false);
    let count = std::sync::atomic::AtomicUsize::new(0);
    put(font, planned, &never, &count)
}

/// Draw again the glyphs that place any of `bases` as a component, because
/// a glyph that is built on a variant must follow the variant. Each glyph
/// that changed is added to `was`, as it was before.
fn redraw_users_of(
    font: &mut Font,
    bases: &[String],
    following: &mut crate::dependents::Following,
    was: &mut Vec<AsItWas>,
) -> Vec<String> {
    let users: Vec<String> = following
        .users_of(font, bases.iter().map(String::as_str))
        .into_iter()
        .filter_map(|n| font.glyphs.get(&n))
        .filter(|g| g.components.iter().any(|c| bases.contains(&c.base)))
        .map(|g| g.name.clone())
        .filter(|n| !bases.contains(n))
        .collect();
    let mut changed = Vec::new();
    for user in users {
        let before = font.glyphs.get(&user).cloned();
        if crate::ops::reexpand(font, &user).is_ok() && font.glyphs.get(&user) != before.as_ref() {
            was.push((user.clone(), before));
            changed.push(user);
        }
    }
    changed
}

/// Every glyph that varies or carries variants. Letters that are drawn
/// from their own strokes come first.
fn members(font: &Font) -> Vec<String> {
    let mut members: Vec<(bool, String)> = font
        .ordered_glyphs()
        .filter(|g| member_letter(font, &g.name).is_some())
        .map(|g| (g.strokes.is_empty(), g.name.clone()))
        .collect();
    members.sort_by_key(|(built, _)| *built);
    members.into_iter().map(|(_, n)| n).collect()
}

/// Bring every variant in line with the font as it is now. Variants are
/// drawn for every glyph that varies and taken out where nothing varies.
/// Returns what changed.
pub(crate) fn sync_all(font: &mut Font) -> Vec<String> {
    let names = members(font);
    sync(font, &names)
}

/// Draw in advance, off the main thread, the variants that `variation`
/// asks for. The outlines then wait in the process's store, so applying
/// [`Op::SetNaturalVariation`] afterwards takes no time. `font` is a copy,
/// and the font itself is not touched. So a cancelled task leaves the font
/// exactly as it was. From time to time, `progress` receives how many
/// variants are drawn out of how many. Returns `false` when cancelled.
pub fn draw_ahead(
    mut font: Font,
    variation: NaturalVariation,
    cancelled: &std::sync::atomic::AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> bool {
    use std::sync::atomic::Ordering;
    font.natural_variation = Some(variation);
    let names = members(&font);
    let planned = plan(&font, &names);
    if cancelled.load(Ordering::Relaxed) {
        return false;
    }
    let total: usize = planned.iter().map(|(_, v)| v.len()).sum();
    progress(0, total);
    let drawn = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                progress(drawn.load(Ordering::Relaxed), total);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        let _ = put(&mut font, planned, cancelled, &drawn);
        done.store(true, Ordering::Relaxed);
    });
    progress(drawn.load(Ordering::Relaxed), total);
    !cancelled.load(Ordering::Relaxed)
}

/// What turning natural variation on or off, or changing it, would do. It
/// holds one op, which either surface can apply as one undo step.
#[derive(Debug, Clone, PartialEq)]
pub struct Varying {
    /// `None` when the font is already as asked.
    pub op: Option<Op>,
    /// The setting that the font would have.
    pub variation: Option<NaturalVariation>,
    /// The letters that vary (on), or that stop varying (off).
    pub letters: Vec<String>,
}

/// Vary the font's letters as asked. Returns an error when no letter can
/// vary.
pub fn variants_on(font: &Font, variation: NaturalVariation) -> Result<Varying> {
    variation.validate()?;
    let letters = varied_letters(font);
    if letters.is_empty() {
        return Err(Error::new(ErrorCode::Validation, "no letter of the font can vary")
            .with_hint("Variants are drawn from lowercase letters drawn with strokes: run `glyph derive --all`, then turn variants on again."));
    }
    let op = (font.natural_variation != Some(variation)).then_some(Op::SetNaturalVariation {
        variation: Some(variation),
    });
    Ok(Varying {
        op,
        variation: Some(variation),
        letters,
    })
}

/// Stop varying: every variant is taken out of the font. A font that does
/// not vary is left as it is.
pub fn variants_off(font: &Font) -> Varying {
    let letters = if font.natural_variation.is_some() {
        varied_letters(font)
    } else {
        Vec::new()
    };
    Varying {
        op: font
            .natural_variation
            .is_some()
            .then_some(Op::SetNaturalVariation { variation: None }),
        variation: None,
        letters,
    }
}

/// The label of the step that ends the inverse of a history entry. The
/// step holds the glyphs that the follows of the change drew again or took
/// out, as they stood before the change (see [`as_they_were`]).
pub(crate) const AS_THEY_WERE: &str = "drawn glyphs as they were";

/// The label that the step had when it held only the variants. An entry
/// that an earlier build recorded ends with this label, and loveletter
/// reads it in the same way.
const VARIANTS_AS_THEY_WERE: &str = "variants as they were";

/// Whether `label` is the label of the step that [`as_they_were`] makes.
pub(crate) fn is_as_they_were_label(label: Option<&str>) -> bool {
    matches!(label, Some(l) if l == AS_THEY_WERE || l == VARIANTS_AS_THEY_WERE)
}

/// Whether `op` is the step that [`as_they_were`] makes.
pub(crate) fn is_as_they_were(op: &Op) -> bool {
    matches!(op, Op::Batch { label, .. } if is_as_they_were_label(label.as_deref()))
}

/// The rank of a glyph in the step that [`as_they_were`] makes. The step
/// puts the glyphs back in this order, so each glyph comes back after what
/// it is drawn from:
///
/// - a letter that carries join anchors itself (a letter drawn to join);
/// - a joined form;
/// - a variant;
/// - a letter built on another letter (an accented letter).
///
/// `None` for a glyph that no follow draws on its own.
///
/// Without `joins`, the caller is a join run, which records its own letters
/// and forms. Then the step holds the variants and the letters built on
/// others. The run restores a base letter whole, with its entry rounded and
/// its anchors on its plugs. loveletter then draws the accented letters on
/// it again from that base letter. Undo cannot draw them back to the files
/// that they came from when an older build drew their base: they are drawn
/// from the base's strokes, but the file was drawn from its outline. The
/// glyphs that the run places itself carry its join anchors, and the step
/// leaves them to the run.
fn drawn_by_follows(font: &Font, glyph: &Glyph, joins: bool) -> Option<u8> {
    if is_variant(font, &glyph.name) {
        return Some(2);
    }
    let anchored = || {
        glyph
            .anchors
            .iter()
            .any(|a| a.name == crate::cursive::ENTRY || a.name == crate::cursive::EXIT)
    };
    if !joins {
        let built_on = !glyph.baked && !glyph.components.is_empty();
        return (built_on && !anchored()).then_some(3);
    }
    if crate::cursive::JoinForm::of_glyph(glyph).is_some() {
        return Some(1);
    }
    anchored().then_some(0)
}

/// The glyphs that the follows of the change from `before` to `after` drew
/// again, added or took out, as they stood in `before`. These are the
/// variants, and with `joins` also the joined forms and the letters drawn
/// to join (the follow places their anchors again).
///
/// The step restores each such glyph once, in the order that
/// [`drawn_by_follows`] gives, and takes out again the glyphs that the
/// change added. A history entry ends its inverse with this step. So undo
/// gives back the glyphs that were there, not the ones that this build
/// would draw from the restored letters. Such a glyph is derived, and the
/// code that derives it may have changed since.
///
/// Undo still runs the follows of what it restores first. This step comes
/// after them and overrides them, and it is applied with no follow of its
/// own (see `ops::apply`). `joins` is false for a join run, which records
/// its own forms (see [`drawn_by_follows`]). `None` when nothing changed.
pub(crate) fn as_they_were(before: &Font, after: &Font, joins: bool) -> Option<Op> {
    let tier = |name: &str| {
        before
            .glyphs
            .get(name)
            .and_then(|g| drawn_by_follows(before, g, joins))
            .or_else(|| {
                after
                    .glyphs
                    .get(name)
                    .and_then(|g| drawn_by_follows(after, g, joins))
            })
    };
    let names: Vec<(&String, u8)> = before
        .glyphs
        .keys()
        .chain(after.glyphs.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|n| tier(n).map(|t| (n, t)))
        .collect();
    let mut restored: Vec<((u8, bool), Op)> = Vec::new();
    let mut taken_out: Vec<Op> = Vec::new();
    for (name, tier) in names {
        match (before.glyphs.get(name), after.glyphs.get(name)) {
            (Some(was), Some(now)) if crate::superseded_ops::same_glyph(was, now) => {}
            (Some(was), _) => restored.push((
                (tier, was.strokes.is_empty()),
                Op::RestoreGlyph { glyph: was.clone() },
            )),
            (None, Some(_)) => taken_out.push(Op::DeleteGlyph { name: name.clone() }),
            (None, None) => {}
        }
    }
    if restored.is_empty() && taken_out.is_empty() {
        return None;
    }
    // Each glyph comes after what it is drawn from. Glyphs drawn from
    // strokes come before glyphs built on others.
    restored.sort_by_key(|(key, _)| *key);
    // A glyph that the change took out comes back where it stood in the
    // font's order, not at its end. Each glyph is moved to its place,
    // starting with the first place, so every glyph lands where it was.
    let mut places: Vec<(usize, String)> = restored
        .iter()
        .filter_map(|(_, op)| match op {
            Op::RestoreGlyph { glyph } if !after.glyphs.contains_key(&glyph.name) => before
                .glyph_order
                .iter()
                .position(|n| *n == glyph.name)
                .map(|at| (at, glyph.name.clone())),
            _ => None,
        })
        .collect();
    places.sort();
    let mut ops = taken_out;
    ops.extend(restored.into_iter().map(|(_, op)| op));
    ops.extend(
        places
            .into_iter()
            .map(|(to, name)| Op::MoveGlyph { name, to }),
    );
    Some(Op::Batch {
        label: Some(AS_THEY_WERE.to_owned()),
        ops,
    })
}

/// Every variant the font carries, in display order.
pub fn variants(font: &Font) -> Vec<String> {
    font.ordered_glyphs()
        .filter(|g| is_variant(font, &g.name))
        .map(|g| g.name.clone())
        .collect()
}

/// Draw again the variants of every glyph that a change touched, from the
/// glyph as it is now. Take out the variants of a glyph that no longer
/// varies or is gone. The inverse needs nothing extra, because undoing the
/// change draws the variants again in the same way. `ops::apply` calls this
/// after every op. A batch that only accepts drawings calls
/// [`follow_glyphs_keeping`] instead, once for all the glyphs that its ops
/// drew.
pub(crate) fn follow(
    font: &mut Font,
    op: &Op,
    reply: Reply,
    following: &mut crate::dependents::Following,
) -> Reply {
    if matches!(
        op,
        Op::SetNaturalVariation { .. }
            | Op::Batch { .. }
            | Op::SetInfo { .. }
            | Op::SetClassification { .. }
            | Op::SetBrief { .. }
            | Op::SetSamplePhrases { .. }
            | Op::SetWeightPolicy { .. }
            | Op::SetTarget { .. }
            | Op::SetFrequencyList { .. }
            | Op::SetLayers { .. }
            | Op::SetBackground { .. }
            | Op::SetForeground { .. }
            | Op::SetVoice { .. }
            | Op::SetAutoKerning { .. }
            | Op::SetSpacing { .. }
            | Op::SetKern { .. }
            | Op::SetGroup { .. }
            | Op::SetNote { .. }
            | Op::AddStyle { .. }
            | Op::RemoveStyle { .. }
            | Op::RestoreStyle { .. }
    ) {
        return reply;
    }
    // Turning variation off took every variant out, and nothing else adds
    // one. A run that draws the joined forms restores a letter and then
    // each of its forms, one op after another. That run draws their
    // variants once at its end (see [`follow_glyphs`]), not with every op.
    if font.natural_variation.is_none() || following.draws_joins {
        return reply;
    }
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    let sweeping = matches!(
        op,
        Op::SetStyle { .. }
            | Op::SetScriptStyle { .. }
            | Op::SetMetrics { .. }
            | Op::SetMonospace { .. }
            | Op::SetJoinStyle { .. }
    );
    let mut redrawn: Vec<String> = if sweeping {
        sync_all(font)
    } else {
        follow_glyphs(font, &changed, following)
    };
    let mut seen = BTreeSet::new();
    redrawn.retain(|n| !changed.contains(n) && seen.insert(n.clone()));
    match reply {
        Reply::Changed { mut glyphs } if !redrawn.is_empty() => {
            glyphs.extend(redrawn);
            Reply::Changed { glyphs }
        }
        other => other,
    }
}

/// Draw again the variants of these glyphs:
///
/// - the glyphs in `changed` (letters or joined forms, each named once);
/// - the joined forms of a letter among them;
/// - the letters built on any of them.
///
/// Then draw again the glyphs that are built on those variants. This is the
/// follow of one change, or of a whole batch that draws the joined forms.
/// For such a batch, `ops::apply` calls it once at the end, with every
/// glyph that the batch changed. A batch that only accepts drawings calls
/// it with every glyph that its ops drew (see
/// `ops::follow_drawings_together`). Returns the glyphs drawn again. Returns
/// nothing when the font has no natural variation.
pub(crate) fn follow_glyphs(
    font: &mut Font,
    changed: &[String],
    following: &mut crate::dependents::Following,
) -> Vec<String> {
    follow_glyphs_keeping(font, changed, following).0
}

/// [`follow_glyphs`], which also returns each glyph that it set, drew again
/// or took out, as it was before. A batch that fails after this follow puts
/// those glyphs back (see `ops::take_back`).
pub(crate) fn follow_glyphs_keeping(
    font: &mut Font,
    changed: &[String],
    following: &mut crate::dependents::Following,
) -> (Vec<String>, Vec<AsItWas>) {
    if font.natural_variation.is_none() {
        return (Vec::new(), Vec::new());
    }
    let mut names: Vec<String> = Vec::new();
    let push = |names: &mut Vec<String>, n: &str| {
        if !names.iter().any(|x| x == n) {
            names.push(n.to_owned());
        }
    };
    for name in changed.iter().filter(|n| variant_of(n).is_none()) {
        push(&mut names, name);
        // When a letter starts or stops varying, its joined forms do the
        // same.
        if !name.contains('.') {
            for f in forms_of(font, name) {
                push(&mut names, &f.name);
            }
        }
    }
    // A letter that is built on a changed letter varies with it.
    let users: Vec<String> = following
        .users_of(font, names.iter().map(String::as_str))
        .into_iter()
        .filter_map(|n| font.glyphs.get(&n))
        .filter(|g| g.components.iter().any(|c| names.contains(&c.base)))
        .filter(|g| member_letter(font, &g.name).is_some())
        .map(|g| g.name.clone())
        .collect();
    for u in users {
        push(&mut names, &u);
    }
    // Letters that are drawn from their own strokes come first.
    names.sort_by_key(|n| font.glyphs.get(n).is_some_and(|g| g.strokes.is_empty()));
    let (mut redrawn, mut was) = sync_keeping(font, &names);
    // Read again the variants that were just drawn (or taken out) before
    // looking for the glyphs built on them.
    following.refresh(font, names.iter().chain(&redrawn).map(String::as_str));
    let users = redraw_users_of(font, &redrawn, following, &mut was);
    redrawn.extend(users);
    (redrawn, was)
}

/// Apply [`Op::SetNaturalVariation`]: set the value and draw every variant
/// again, or take every variant out.
pub(crate) fn apply_setting(
    font: &mut Font,
    variation: Option<NaturalVariation>,
) -> Result<(Reply, Op)> {
    if let Some(v) = &variation {
        v.validate()?;
    }
    let prev = std::mem::replace(&mut font.natural_variation, variation);
    let glyphs = sync_all(font);
    Ok((
        Reply::Changed { glyphs },
        Op::SetNaturalVariation { variation: prev },
    ))
}

/// The rotation in the form that the `calt` code and the layout read. It
/// holds the letters that vary with the glyphs that draw each of them, and
/// the glyphs that belong to a word.
#[derive(Debug)]
pub struct Rotation<'a> {
    count: u8,
    /// Vary only a letter that directly follows itself. Every other letter
    /// keeps its one form.
    repeat_only: bool,
    letters: Vec<&'a str>,
    /// Every glyph that varies, in its drawn form (a letter or a joined
    /// form), with the index of its letter.
    members: BTreeMap<&'a str, usize>,
    /// Every glyph that can draw a letter of a word, with the letter that
    /// it draws.
    word: BTreeMap<&'a str, &'a str>,
}

impl<'a> Rotation<'a> {
    /// The rotation of a font. It is empty when nothing varies.
    pub fn of(font: &'a Font) -> Rotation<'a> {
        let count = font.natural_variation.map_or(0, |v| v.count);
        let repeat_only = font.natural_variation.is_some_and(|v| v.repeat_only);
        let mut letters = Vec::new();
        let mut members = BTreeMap::new();
        if count >= 2 {
            for g in font.ordered_glyphs() {
                if !varies(font, g) {
                    continue;
                }
                let complete = |name: &str| {
                    (2..=count).all(|k| font.glyphs.contains_key(&variant_name(name, k)))
                };
                if !complete(&g.name) {
                    continue;
                }
                let li = letters.len();
                letters.push(g.name.as_str());
                members.insert(g.name.as_str(), li);
                for f in forms_named_after(font, &g.name) {
                    if complete(&f.name) {
                        members.insert(f.name.as_str(), li);
                    }
                }
            }
        }
        let mut word = BTreeMap::new();
        if !letters.is_empty() {
            for g in font.ordered_glyphs() {
                if g.is_mark() {
                    continue;
                }
                let letter = letter_part(&g.name);
                let Some((name, base)) = font.glyphs.get_key_value(letter) else {
                    continue;
                };
                if base.unicodes.iter().any(|c| c.is_alphabetic()) && !base.is_mark() {
                    word.insert(g.name.as_str(), name.as_str());
                }
            }
        }
        Rotation {
            count,
            repeat_only,
            letters,
            members,
            word,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// The letter that a glyph is a form of, and which form it is (1 is the
    /// form as drawn).
    fn class_of(&self, name: &str) -> Option<(usize, u8)> {
        if let Some(&li) = self.members.get(name) {
            return Some((li, 1));
        }
        let (base, k) = variant_of(name)?;
        (k <= self.count).then_some(())?;
        self.members.get(base).map(|&li| (li, k))
    }

    /// The bin that a letter on the left falls in.
    fn bin(&self, letter: &str) -> u8 {
        (hash(&[letter, "left"]) % u64::from(self.count)) as u8
    }

    /// The form that a letter takes after a letter in bin `bin`, from 1 to
    /// the count.
    fn after_bin(&self, letter: &str, bin: u8) -> u8 {
        ((u64::from(bin) + hash(&[letter, "right"])) % u64::from(self.count)) as u8 + 1
    }
}

/// The form that each glyph of a run takes, picked in the same way as the
/// `calt` code that [`feature_code`] writes. A varying letter that follows
/// the same letter within [`REACH`] letters of one word takes the form after
/// the earlier letter's form. Any other letter takes the form that the
/// letter on its left selects. Marks are skipped. `run` holds the glyph
/// names after the joins, from left to right. The result has one name per
/// entry, and `None` where the glyph stays as it is.
pub fn varied_run(
    font: &Font,
    rotation: &Rotation<'_>,
    run: &[Option<&str>],
) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = run.iter().map(|n| n.map(str::to_owned)).collect();
    if rotation.is_empty() {
        return out;
    }
    let on_line: Vec<usize> = (0..run.len())
        .filter(|&i| {
            !run[i]
                .and_then(|n| font.glyphs.get(n))
                .is_some_and(Glyph::is_mark)
        })
        .collect();
    for (k, &i) in on_line.iter().enumerate() {
        let Some(here) = run[i] else { continue };
        let Some(&li) = rotation.members.get(here) else {
            continue;
        };
        let mut form = None;
        let reach = if rotation.repeat_only { 1 } else { REACH };
        for d in 1..=reach.min(k) {
            let before = out[on_line[k - d]].as_deref();
            let Some(before) = before.filter(|b| rotation.word.contains_key(b)) else {
                break;
            };
            if let Some((lj, kk)) = rotation.class_of(before)
                && lj == li
            {
                form = Some(kk % rotation.count + 1);
                break;
            }
        }
        if form.is_none()
            && !rotation.repeat_only
            && let Some(left) = k
                .checked_sub(1)
                .and_then(|p| out[on_line[p]].as_deref())
                .and_then(|b| rotation.word.get(b))
        {
            form = Some(rotation.after_bin(rotation.letters[li], rotation.bin(left)));
        }
        if let Some(f) = form.filter(|&f| f >= 2) {
            out[i] = Some(variant_name(here, f));
        }
    }
    out
}

/// The OpenType code that rotates the variants. It is appended to `calt`
/// after the joins, because it reads their result: a joined form varies as
/// its letter does. Empty when nothing varies.
pub fn feature_code(font: &Font) -> String {
    let rotation = Rotation::of(font);
    if rotation.is_empty() {
        return String::new();
    }
    let count = rotation.count;
    let mut out = String::from(
        "# Natural variation: each letter's forms rotate by position, read off its variants.\n",
    );
    let word: Vec<&str> = rotation.word.keys().copied().collect();
    out.push_str(&format!("@loveletter_word = [{}];\n", word.join(" ")));
    for bin in 0..count {
        let members: Vec<&str> = rotation
            .word
            .iter()
            .filter(|(_, letter)| rotation.bin(letter) == bin)
            .map(|(name, _)| *name)
            .collect();
        if !members.is_empty() {
            out.push_str(&format!(
                "@loveletter_left_{bin} = [{}];\n",
                members.join(" ")
            ));
        }
    }
    let bins: Vec<u8> = (0..count)
        .filter(|&bin| rotation.word.values().any(|l| rotation.bin(l) == bin))
        .collect();
    for (li, _) in rotation.letters.iter().enumerate() {
        let members: Vec<&str> = rotation
            .members
            .iter()
            .filter(|(_, l)| **l == li)
            .map(|(name, _)| *name)
            .collect();
        for k in 1..=count {
            let names: Vec<String> = members
                .iter()
                .map(|m| {
                    if k == 1 {
                        (*m).to_owned()
                    } else {
                        variant_name(m, k)
                    }
                })
                .collect();
            out.push_str(&format!(
                "@loveletter_vary_{li}_{k} = [{}];\n",
                names.join(" ")
            ));
        }
    }
    for k in 2..=count {
        out.push_str(&format!("lookup loveletter_variant_{k} {{\n"));
        for m in rotation.members.keys() {
            out.push_str(&format!("    sub {m} by {};\n", variant_name(m, k)));
        }
        out.push_str(&format!("}} loveletter_variant_{k};\n"));
    }
    out.push_str(
        "feature calt {\n    lookup loveletter_variation {\n        lookupflag IgnoreMarks;\n",
    );
    // The same letter again in the word takes the next form, with the
    // nearest repeat checked first. A repeat-only rotation looks just one
    // letter back (a doubled letter).
    let reach = if rotation.repeat_only { 1 } else { REACH };
    for d in 1..=reach {
        let between = vec!["@loveletter_word"; d - 1].join(" ");
        for li in 0..rotation.letters.len() {
            for k in 1..=count {
                let next = k % count + 1;
                let context = if between.is_empty() {
                    format!("@loveletter_vary_{li}_{k}")
                } else {
                    format!("@loveletter_vary_{li}_{k} {between}")
                };
                if next == 1 {
                    out.push_str(&format!(
                        "        ignore sub {context} @loveletter_vary_{li}_1';\n"
                    ));
                } else {
                    out.push_str(&format!(
                        "        sub {context} @loveletter_vary_{li}_1' lookup loveletter_variant_{next};\n"
                    ));
                }
            }
        }
    }
    // Any other letter takes the form that its left neighbour selects. A
    // repeat-only rotation varies only a letter that follows itself.
    if !rotation.repeat_only {
        for (li, letter) in rotation.letters.iter().enumerate() {
            for &bin in &bins {
                let form = rotation.after_bin(letter, bin);
                if form >= 2 {
                    out.push_str(&format!(
                        "        sub @loveletter_left_{bin} @loveletter_vary_{li}_1' lookup loveletter_variant_{form};\n"
                    ));
                }
            }
        }
    }
    out.push_str("    } loveletter_variation;\n} calt;\n");
    out
}

/// The kerning groups and pairs that the built font carries. They are the
/// font's own, with every variant added to the groups and pairs of its
/// glyph. So a variant is kerned exactly like the glyph that it varies.
pub fn kerning_with_variants(font: &Font) -> (crate::model::Groups, crate::model::Kerning) {
    let mut groups = font.groups.clone();
    let mut kerning = font.kerning.clone();
    let variants = variants(font);
    if variants.is_empty() {
        return (groups, kerning);
    }
    let mut of: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for v in &variants {
        if let Some((base, _)) = variant_of(v) {
            of.entry(base).or_default().push(v.as_str());
        }
    }
    for members in groups.values_mut() {
        let extra: Vec<String> = members
            .iter()
            .filter_map(|m| of.get(m.as_str()))
            .flatten()
            .map(|v| (*v).to_owned())
            .collect();
        for e in extra {
            if !members.contains(&e) {
                members.push(e);
            }
        }
    }
    let mut add: Vec<(String, String, f64)> = Vec::new();
    for (left, row) in &font.kerning {
        let lefts: Vec<&str> = std::iter::once(left.as_str())
            .chain(of.get(left.as_str()).into_iter().flatten().copied())
            .collect();
        for (right, value) in row {
            let rights: Vec<&str> = std::iter::once(right.as_str())
                .chain(of.get(right.as_str()).into_iter().flatten().copied())
                .collect();
            for l in &lefts {
                for r in &rights {
                    if (*l, *r) != (left.as_str(), right.as_str()) {
                        add.push(((*l).to_owned(), (*r).to_owned(), *value));
                    }
                }
            }
        }
    }
    for (l, r, value) in add {
        kerning.entry(l).or_default().entry(r).or_insert(value);
    }
    (groups, kerning)
}

/// Take the variants back out of the groups and pairs that were read from
/// a built source (see [`kerning_with_variants`]). In the font, a variant is
/// kerned like its glyph, so only the glyph's own entries are kept.
pub fn strip_variant_kerning(font: &mut Font) {
    if font.natural_variation.is_none() {
        return;
    }
    let names: BTreeSet<String> = variants(font).into_iter().collect();
    if names.is_empty() {
        return;
    }
    for members in font.groups.values_mut() {
        members.retain(|m| !names.contains(m));
    }
    font.kerning.retain(|left, _| !names.contains(left));
    for row in font.kerning.values_mut() {
        row.retain(|right, _| !names.contains(right));
    }
    font.kerning.retain(|_, row| !row.is_empty());
}

// Why not the CLI or the UI: a variant's name and the way each variant strays are internal,
// and replies show only whether a font varies. Through the accessibility tree, a test cannot
// see whether a cancelled task drew anything.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    // The name is the only record of what a variant is, so a variant name
    // must read back as the glyph and form that it was written for. The CLI
    // sees only fonts that vary or do not, never a name that fails to parse.
    #[test]
    fn a_variant_name_reads_back() {
        assert_eq!(
            variant_of(&variant_name("a.join_out", 2)),
            Some(("a.join_out", 2))
        );
        assert_eq!(variant_of("a.v3"), Some(("a", 3)));
        assert_eq!(variant_of("a.v4"), None);
        assert_eq!(variant_of(".v2"), None);
    }

    // The two variants stray in opposite directions, so they differ from
    // each other as much as from the letter. The CLI can only see that they
    // differ.
    #[test]
    fn the_second_and_third_forms_stray_opposite_ways() {
        let two = Wobble::of("m", 2, 1.0, 1000.0);
        let three = Wobble::of("m", 3, 1.0, 1000.0);
        assert!((two.lean > 0.0) != (three.lean > 0.0));
        assert!((two.loop_scale > 1.0) != (three.loop_scale > 1.0));
        assert!(two.lean.abs() <= SLANT_DEGREES.to_radians().tan() + 1e-9);
        assert!((two.loop_scale - 1.0).abs() <= LOOP + 1e-9);
        let none = Wobble::of("m", 2, 0.0, 1000.0);
        assert_eq!(
            none.body(Point::new(10.0, 20.0), 0.0),
            Point::new(10.0, 20.0)
        );
    }

    // The apps draw the variants in advance, and Cancel stops that work. A
    // test through the accessibility tree cannot check two things: that a
    // cancelled task draws nothing, and that the outlines drawn in advance
    // are the ones that applying draws. The timing fails because a font
    // small enough for the test finishes before Cancel can land.
    #[test]
    fn drawing_ahead_is_what_applying_draws_and_a_call_off_stops_it() {
        use std::sync::atomic::AtomicBool;
        let t = crate::template::builtin("latin-basic").expect("latin-basic exists");
        let font = Font::from_template(
            "Test",
            "Regular",
            crate::model::Metrics::default(),
            Some(&t),
        )
        .expect("seeds");
        let v = NaturalVariation::default();
        assert!(!draw_ahead(
            font.clone(),
            v,
            &AtomicBool::new(true),
            &|_, _| {}
        ));
        let heard = std::sync::Mutex::new((0, 0));
        assert!(draw_ahead(
            font.clone(),
            v,
            &AtomicBool::new(false),
            &|d, t| {
                if let Ok(mut h) = heard.lock() {
                    *h = (d, t);
                }
            }
        ));
        let (drawn, total) = heard.into_inner().expect("not poisoned");
        assert!(total > 0 && drawn == total, "{drawn} of {total}");
        let mut varied = font.clone();
        crate::ops::apply(&mut varied, &Op::SetNaturalVariation { variation: Some(v) })
            .expect("applies");
        let fresh = expand_named(&varied, "m.v2", &ExpandOptions::default()).expect("draws");
        assert_eq!(varied.glyph("m.v2").expect("m.v2").outline, fresh);
    }
}
