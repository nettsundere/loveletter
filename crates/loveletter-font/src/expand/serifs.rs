//! Serifs: which stroke ends get one (the font's rule, by the kind of end),
//! which way it lies, and the bodies that each kind draws.
//!
//! Every serif is drawn in one frame at the end's tip. `along` runs the
//! length of the serif (level on a stem, upright across an arm), and `into`
//! points from the metric line into the stroke. The ribbon under a serif is
//! cut along `along` through the tip (see `expand_glyph`). So a slanted leg
//! stands on the line, and its pen corner does not hang through it.

use kurbo::{
    BezPath, ParamCurve, ParamCurveArclen, ParamCurveNearest, PathSeg, Point, Shape, Vec2,
};
use serde::Serialize;

use super::sweep::{inward_at, serif_slab};
use crate::model::{BeakSide, Glyph, Metrics, Pen, Stroke, StrokeRole, Style, Terminal};

/// Where an end's terminal came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndSource {
    /// The stroke names the terminal.
    Stroke,
    /// The font's `terminal_default`.
    Default,
    /// The font's serif rule, for this kind of end.
    Rule,
    /// The stroke's Han kind (a 撇's point, a 捺's foot).
    Kind,
}

/// One end as it is drawn: its terminal, where that came from and, under
/// a serif rule, which kind of end the rule took it for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct EndReport {
    pub terminal: Terminal,
    pub from: EndSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<EndKind>,
}

impl EndSource {
    /// `stroke`, `default`, `rule` or `kind`, as the JSON spells it.
    pub fn word(self) -> &'static str {
        match self {
            EndSource::Stroke => "stroke",
            EndSource::Default => "default",
            EndSource::Rule => "rule",
            EndSource::Kind => "kind",
        }
    }
}

impl EndKind {
    /// `foot`, `head`, `arm`, `curved`, `joined` or `free`, as the JSON spells it.
    pub fn word(self) -> &'static str {
        match self {
            EndKind::Foot => "foot",
            EndKind::Head => "head",
            EndKind::Arm => "arm",
            EndKind::Curved => "curved",
            EndKind::Joined => "joined",
            EndKind::Free => "free",
        }
    }
}

/// Both ends of one stroke, as drawn.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StrokeEnds {
    pub stroke: String,
    pub start: EndReport,
    pub end: EndReport,
}

/// Every end of the glyph's strokes as it will be drawn. The terminal is the
/// stroke's own, where the stroke names one that is not plain. Otherwise it
/// is the serif rule for that kind of end, else the font's default. A `bare`
/// end stays as the stroke names it.
/// `skeletons` are the strokes as drawn (leaned by the italic angle), and
/// `pens` are the pens that they are drawn with. `meets` tells which ends
/// meet another stroke (see [`crate::stroke_role::meets`]).
pub(super) fn resolve(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
    skeletons: &[BezPath],
    pens: &[Pen],
    meets: &[[bool; 2]],
) -> Vec<[EndReport; 2]> {
    let default = style.rules.terminal_default;
    let widths: Vec<f64> = pens.iter().map(|p| p.width).collect();
    glyph
        .strokes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let by_kind = crate::stroke_role::kind_ends(s, &skeletons[i], &pens[i], meets[i]);
            let one = |at_start: bool, own: Option<Terminal>| -> EndReport {
                // A Han kind shapes the ends that have no terminal of their
                // own, and a Latin serif rule never reaches a Han stroke.
                // The one serif that a kind gives, a 横's 顿笔, stands across
                // the stroke's end as an arm's does, whatever lines are near.
                if let Some(terminal) = by_kind[usize::from(!at_start)] {
                    return EndReport {
                        terminal,
                        from: EndSource::Kind,
                        kind: terminal.is_serif().then_some(EndKind::Arm),
                    };
                }
                // A bare end is the stroke's own choice of no serif: neither
                // the rule nor a serif default changes it.
                if own == Some(Terminal::Bare) {
                    return EndReport {
                        terminal: Terminal::Bare,
                        from: EndSource::Stroke,
                        kind: None,
                    };
                }
                if let Some(rule) = style.rules.serifs
                    && Terminal::is_plain(own)
                    && !s.role.is_han()
                {
                    let kind = classify(
                        skeletons,
                        &widths,
                        i,
                        at_start,
                        metrics,
                        style.rules.overshoot,
                    );
                    let from_rule = match kind {
                        Some(EndKind::Foot) => Some(rule.foot),
                        Some(EndKind::Head) => Some(rule.head()),
                        Some(EndKind::Arm) => Some(rule.arm),
                        Some(EndKind::Curved) => Some(rule.curved),
                        _ => None,
                    };
                    if let Some(terminal) = from_rule {
                        return EndReport {
                            terminal,
                            from: EndSource::Rule,
                            kind,
                        };
                    }
                    // A joined or a free end never grows a serif under the
                    // rule: it keeps its own plain end.
                    if matches!(kind, Some(EndKind::Joined | EndKind::Free)) {
                        return EndReport {
                            terminal: own.unwrap_or(Terminal::Butt),
                            from: EndSource::Rule,
                            kind,
                        };
                    }
                }
                legacy(s, own, default)
            };
            [one(true, s.start), one(false, s.end)]
        })
        .collect()
}

/// Every stroke end of `glyph` as it is drawn in `style`: its terminal,
/// where that came from, and the kind of end that the serif rule took it for.
pub fn stroke_ends(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
) -> crate::Result<Vec<StrokeEnds>> {
    let slant = metrics.slant_of(glyph);
    let pens: Vec<Pen> = glyph
        .strokes
        .iter()
        .map(|s| super::effective_pen(glyph, s, style))
        .collect();
    let rises = crate::stroke_role::rises(glyph, &pens);
    let drawn = glyph
        .strokes
        .iter()
        .zip(&rises)
        .map(|(s, rise)| Ok(slant * *rise * s.skeleton.to_bezpath()?))
        .collect::<crate::Result<Vec<_>>>()?;
    let meets = crate::stroke_role::meets(&drawn);
    Ok(resolve(glyph, style, metrics, &drawn, &pens, &meets)
        .into_iter()
        .zip(&glyph.strokes)
        .map(|([start, end], s)| StrokeEnds {
            stroke: s.id.clone(),
            start,
            end,
        })
        .collect())
}

/// The ends as fonts without a serif rule have always drawn them: the
/// stroke's own terminal, else the default. Under a serif default, a level
/// cut becomes a serif on stems and arms. A bowl or a hairline never gets a
/// serif.
fn legacy(stroke: &Stroke, own: Option<Terminal>, default: Terminal) -> EndReport {
    let from = if own.is_some() {
        EndSource::Stroke
    } else {
        EndSource::Default
    };
    let t = own.unwrap_or(default);
    let serif_default = default.is_serif();
    let serif_role = matches!(stroke.role, StrokeRole::Stem | StrokeRole::Arm);
    let (terminal, from) = match t {
        Terminal::Flat { .. } if serif_default && serif_role => (default, EndSource::Default),
        t if t.is_serif() && !serif_role => (Terminal::Butt, from),
        other => (other, from),
    };
    EndReport {
        terminal,
        from,
        kind: None,
    }
}

/// What kind of end a stroke end is, for the serif rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndKind {
    /// A free straight end standing on the baseline or the descender.
    Foot,
    /// A free straight end reaching the x-height, cap height or ascender.
    Head,
    /// A free end of a level stroke on a metric line: Т's bar, Е's arms.
    Arm,
    /// A curved free end: c's terminals.
    Curved,
    /// An end that lies on ink: on another stroke, or on its own stroke
    /// further along (б's bowl closes on its stem). Also the end of a stroke
    /// that crosses a closed bowl and stops in its counter (Q's tail).
    Joined,
    /// A free end off every metric line: Е's middle bar.
    Free,
}

/// Classify one end of skeleton `i` among `skeletons` (already leaned by the
/// italic angle). `widths` are the strokes' pen widths. None for a closed
/// ring, which has no ends.
///
/// An end is joined where it lies on ink. A stroke that only ends on this
/// stroke beside the tip does not join the tip (see [`ends_beside`]): a
/// stem that stands on the baseline is a foot, though its bowl closes on
/// the stem just above.
pub(super) fn classify(
    skeletons: &[BezPath],
    widths: &[f64],
    i: usize,
    at_start: bool,
    metrics: &Metrics,
    overshoot: f64,
) -> Option<EndKind> {
    let skeleton = &skeletons[i];
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let (first, last) = (segs.first()?, segs.last()?);
    if (first.start() - last.end()).hypot() < 1e-6 {
        return None;
    }
    let (tip, inward) = inward_at(skeleton, at_start)?;
    let own = widths[i];
    // The end lies on its own stroke's ink, away from the end: б's bowl
    // closes on its stem.
    let length: f64 = segs.iter().map(|s| s.arclen(ARC_ACCURACY)).sum();
    let skip = (own * OWN_STRETCH).max(length / 4.0);
    if within(&beyond(&segs, at_start, skip), tip, own * 0.75) {
        return Some(EndKind::Joined);
    }
    let far_tip = if at_start { last.end() } else { first.start() };
    for (j, other) in skeletons.iter().enumerate() {
        if j == i {
            continue;
        }
        let reach = widths[j] / 2.0 + own * 0.25;
        let other_segs: Vec<PathSeg> = other.segments().collect();
        if !within(&other_segs, tip, reach) {
            // The stub of a stroke that crosses a closed bowl and stops in
            // its counter: the inner end of Q's tail.
            if is_closed(&other_segs) && other.contains(tip) && !other.contains(far_tip) {
                return Some(EndKind::Joined);
            }
            continue;
        }
        // A stroke that ends on this stroke beside the tip does not join the
        // tip by the stretch that arrives there: a's bowl passes the stem's
        // foot on its way to the stem. Only the rest of that stroke counts.
        let beside = if is_closed(&other_segs) {
            None
        } else {
            ends_beside((other, widths[j]), &segs, at_start, (tip, inward), own)
        };
        let body = match beside {
            Some(other_at_start) => {
                let length: f64 = other_segs.iter().map(|s| s.arclen(ARC_ACCURACY)).sum();
                let arrival = (own * BESIDE_STRETCH).min(length / 2.0);
                beyond(&other_segs, other_at_start, arrival)
            }
            None => other_segs,
        };
        if within(&body, tip, reach) {
            return Some(EndKind::Joined);
        }
    }
    let seg = if at_start { first } else { last };
    if !is_straight(seg) {
        return Some(EndKind::Curved);
    }
    let tolerance = overshoot.max(own * 0.15) + 1.0;
    // A level stroke sits on its line by an edge (Т's bar tops out at the
    // cap height); an upright one ends on it.
    let level = inward.y.abs() < 0.5;
    let heights: &[f64] = if level {
        &[tip.y - own / 2.0, tip.y + own / 2.0, tip.y]
    } else {
        &[tip.y]
    };
    let lines = [
        metrics.descender,
        0.0,
        metrics.x_height,
        metrics.cap_height,
        metrics.ascender,
    ];
    let on_line = heights
        .iter()
        .any(|y| lines.iter().any(|line| (y - line).abs() <= tolerance));
    if !on_line {
        return Some(EndKind::Free);
    }
    Some(if level {
        EndKind::Arm
    } else if inward.y > 0.0 {
        EndKind::Foot
    } else {
        EndKind::Head
    })
}

/// The accuracy of an arc length, in font units.
const ARC_ACCURACY: f64 = 0.1;

/// How far along its own path a stroke is always near its end, in pen
/// widths. The serif rule compares an end only with the path beyond this
/// stretch (or beyond a quarter of the stroke, if that is longer).
const OWN_STRETCH: f64 = 1.5;

/// How far short of an end's tip the ink of another stroke must stop, in
/// pen widths of the end's stroke, to end beside the stroke and not at its
/// tip.
const BESIDE_CLEAR: f64 = 0.1;

/// A stroke runs along another, and not across it, when the cosine of the
/// angle between them is at least this: within 60 degrees.
const ALONG: f64 = 0.5;

/// How far from an end's tip another stroke may end and still end beside
/// that end, in pen widths of the end's stroke.
const BESIDE_TO: f64 = 2.0;

/// How much of a stroke that ends beside an end counts as its arrival, in
/// pen widths of the end's stroke. The rule compares the tip only with the
/// stroke before this stretch.
const BESIDE_STRETCH: f64 = 3.0;

/// How far `point` lies from the nearest of `segs`; infinite when there are
/// none.
fn distance(segs: &[PathSeg], point: Point) -> f64 {
    segs.iter()
        .map(|s| s.nearest(point, 1e-3).distance_sq.sqrt())
        .fold(f64::INFINITY, f64::min)
}

/// Whether any of `segs` passes within `reach` of `point`.
fn within(segs: &[PathSeg], point: Point, reach: f64) -> bool {
    distance(segs, point) <= reach
}

/// Whether a path's last point is its first.
fn is_closed(segs: &[PathSeg]) -> bool {
    match (segs.first(), segs.last()) {
        (Some(first), Some(last)) => (first.start() - last.end()).hypot() < 1e-6,
        _ => false,
    }
}

/// The part of a path that lies more than `skip` along the path from one
/// of its ends.
fn beyond(segs: &[PathSeg], from_start: bool, skip: f64) -> Vec<PathSeg> {
    let mut left = skip;
    let mut out = Vec::new();
    let mut take = |seg: &PathSeg| {
        if left <= 0.0 {
            out.push(*seg);
            return;
        }
        let len = seg.arclen(ARC_ACCURACY);
        if len > left {
            // The segment runs from the near end when the walk starts at the
            // path's start, and toward it otherwise.
            let t = if from_start {
                seg.inv_arclen(left, ARC_ACCURACY)
            } else {
                seg.inv_arclen(len - left, ARC_ACCURACY)
            };
            out.push(if from_start {
                seg.subsegment(t..1.0)
            } else {
                seg.subsegment(0.0..t)
            });
        }
        left -= len;
    };
    if from_start {
        segs.iter().for_each(&mut take);
    } else {
        segs.iter().rev().for_each(&mut take);
    }
    out
}

/// Whether the open path `other` ends on the stroke `own` beside its tip:
/// - its end lies on the ink of `own`, and nearer to the skeleton of `own`
///   than the tip lies to `other` (so `other` ends on `own`, and not `own`
///   on `other`);
/// - its ink stops short of the tip (`other_width` is its pen width);
/// - it runs along `own` where it arrives, as a's bowl closes on the stem
///   above the stem's foot. A stroke that leaves the tip squarely makes a
///   corner with it (the bars of E) and does not count.
///
/// `Some(true)` when the end is `other`'s start, `Some(false)` when it is
/// its end. `own_at_start` names the tip of `own`, `inward` points from the
/// tip into `own`, and `width` is the pen width of `own`.
fn ends_beside(
    (other, other_width): (&BezPath, f64),
    own: &[PathSeg],
    own_at_start: bool,
    (tip, inward): (Point, Vec2),
    width: f64,
) -> Option<bool> {
    let body = beyond(own, own_at_start, width * BESIDE_CLEAR);
    let other_segs: Vec<PathSeg> = other.segments().collect();
    let tip_off_other = distance(&other_segs, tip);
    [true, false].into_iter().find(|other_at_start| {
        let Some((end, arrives)) = inward_at(other, *other_at_start) else {
            return false;
        };
        let from_tip = (end - tip).hypot();
        let off_own = distance(&body, end);
        from_tip >= other_width / 2.0 + width * BESIDE_CLEAR
            && from_tip <= width * BESIDE_TO
            && arrives.dot(inward).abs() >= ALONG
            && off_own <= width / 2.0
            && off_own < tip_off_other
    })
}

/// A line, or a curve whose controls sit on its chord.
fn is_straight(seg: &PathSeg) -> bool {
    match seg {
        PathSeg::Line(_) => true,
        PathSeg::Quad(q) => off_chord(q.p0, q.p2, &[q.p1]),
        PathSeg::Cubic(c) => off_chord(c.p0, c.p3, &[c.p1, c.p2]),
    }
}

fn off_chord(a: Point, b: Point, controls: &[Point]) -> bool {
    let chord = b - a;
    let len = chord.hypot();
    if len < 1e-9 {
        return false;
    }
    controls
        .iter()
        .all(|p| ((*p - a).cross(chord) / len).abs() <= len * 0.02)
}

/// Which way a serif at this end lies. It lies level along the line (`true`)
/// on a stem or a diagonal, and upright across a level arm. It lies level
/// again where an upright serif would poke past the font's vertical `room`.
pub(super) fn lies_level(
    kind: Option<EndKind>,
    tip: Point,
    inward: Vec2,
    stroke_width: f64,
    reach: f64,
    room: (f64, f64),
) -> bool {
    // When the rule finds that an end stands on a line, the serif lies along
    // the line, however steep the stroke. An arm's serif stands across it.
    match kind {
        Some(EndKind::Foot | EndKind::Head) => return true,
        Some(EndKind::Arm) => return false,
        _ => {}
    }
    let half = stroke_width / 2.0 + reach;
    let upright_fits = tip.y - half >= room.0 && tip.y + half <= room.1;
    inward.x.abs() < 0.5 || !upright_fits
}

/// How far a serif reaches past the stroke, in font units, for deciding
/// which way it lies.
pub(super) fn reach_of(terminal: Terminal, pen_width: f64) -> Option<f64> {
    match terminal {
        Terminal::Serif { reach, .. }
        | Terminal::BracketedSerif { reach, .. }
        | Terminal::WedgeSerif { reach, .. }
        | Terminal::Beak { reach, .. } => Some(reach * pen_width),
        _ => None,
    }
}

/// The frame at a serif's tip: `along` the serif, `into` the stroke, and
/// the half-extent of the stroke's cut along `along`.
struct Frame {
    tip: Point,
    along: Vec2,
    into: Vec2,
    half: f64,
    /// The stroke's direction in the frame: (along, into) components.
    slope: Vec2,
}

impl Frame {
    fn new(tip: Point, inward: Vec2, stroke_width: f64, level: bool) -> Frame {
        let (along, into) = if level {
            (Vec2::new(1.0, 0.0), Vec2::new(0.0, inward.y.signum()))
        } else {
            (Vec2::new(0.0, 1.0), Vec2::new(inward.x.signum(), 0.0))
        };
        // A slanted stroke cut along the line is wider there than across. A
        // stroke that runs along the serif instead (a level end that had no
        // room to stand upright) is not cut by it: it keeps its own width.
        let across = inward.dot(into).abs();
        let half = if across >= 0.5 {
            stroke_width / 2.0 / across
        } else {
            stroke_width / 2.0
        };
        Frame {
            tip,
            along,
            into,
            half,
            slope: Vec2::new(inward.dot(along), inward.dot(into)),
        }
    }

    fn at(&self, u: f64, v: f64) -> Point {
        self.tip + self.along * u + self.into * v
    }

    fn polygon(&self, uv: &[(f64, f64)]) -> BezPath {
        let mut p = BezPath::new();
        for (k, (u, v)) in uv.iter().enumerate() {
            let q = self.at(*u, *v);
            if k == 0 {
                p.move_to(q);
            } else {
                p.line_to(q);
            }
        }
        p.close_path();
        p
    }
}

/// The bodies that a serif-kind terminal adds at one end. `tip` and `inward`
/// come from the skeleton, `stroke_width` is the stroke's width there, and
/// `center` is the middle of the glyph (for a beak that points inside).
#[allow(clippy::too_many_arguments)]
pub(super) fn bodies(
    kind: Option<EndKind>,
    terminal: Terminal,
    tip: Point,
    inward: Vec2,
    stroke_width: f64,
    pen_width: f64,
    room: (f64, f64),
    center: Point,
) -> Vec<BezPath> {
    if let Terminal::Flare { scale, length } = terminal {
        let n = Vec2::new(-inward.y, inward.x);
        let wide = stroke_width * scale / 2.0;
        let narrow = stroke_width / 2.0;
        let back = tip + inward * (length * pen_width);
        let mut p = BezPath::new();
        p.move_to(tip + n * wide);
        p.line_to(tip - n * wide);
        p.line_to(back - n * narrow);
        p.line_to(back + n * narrow);
        p.close_path();
        return vec![p];
    }
    let Some(reach) = reach_of(terminal, pen_width) else {
        return Vec::new();
    };
    let level = lies_level(kind, tip, inward, stroke_width, reach, room);
    let frame = Frame::new(tip, inward, stroke_width, level);
    let h = frame.half;
    match terminal {
        // The slab keeps its own drawing, so fonts made with it render as
        // they did; only its width follows a slanted cut.
        Terminal::Serif { reach: r, depth } => {
            vec![serif_slab(tip, inward, 2.0 * h, r, depth, pen_width, room)]
        }
        Terminal::BracketedSerif { depth, bracket, .. } => {
            let d = depth * pen_width;
            let mut out = vec![frame.polygon(&[
                (-h - reach, 0.0),
                (h + reach, 0.0),
                (h + reach, d),
                (-h - reach, d),
            ])];
            for side in [-1.0, 1.0] {
                if let Some(fillet) = fillet(&frame, side, d, reach, bracket * pen_width) {
                    out.push(fillet);
                }
            }
            out
        }
        Terminal::WedgeSerif { depth, .. } => {
            let d = depth * pen_width;
            vec![frame.polygon(&[(-h - reach, 0.0), (h + reach, 0.0), (h, d), (-h, d)])]
        }
        Terminal::Beak { depth, side, .. } => {
            let d = depth * pen_width;
            let s = beak_sign(&frame, side, center);
            let uv: Vec<(f64, f64)> = [(-h, 0.0), (h + reach, 0.0), (h, d), (-h, d)]
                .iter()
                .map(|(u, v)| (u * s, *v))
                .collect();
            vec![frame.polygon(&uv)]
        }
        _ => Vec::new(),
    }
}

/// Which way along the frame a beak points: +1 or −1.
fn beak_sign(frame: &Frame, side: BeakSide, center: Point) -> f64 {
    let toward = |dir: Vec2| dir.dot(frame.along).signum();
    let inside = || {
        let d = (center - frame.tip).dot(frame.along);
        if d.abs() < 1e-6 { 1.0 } else { d.signum() }
    };
    let s = match side {
        BeakSide::Inside => inside(),
        BeakSide::Up => toward(Vec2::new(0.0, 1.0)),
        BeakSide::Down => toward(Vec2::new(0.0, -1.0)),
        BeakSide::Left => toward(Vec2::new(-1.0, 0.0)),
        BeakSide::Right => toward(Vec2::new(1.0, 0.0)),
    };
    // A side across the frame (up on a level serif) cannot point along it.
    if s == 0.0 { inside() } else { s }
}

/// The bracket on one side (`side` = ±1 along the frame). It is the curve
/// that runs from the serif's inner face into the stroke's edge, tangent to
/// both. Its radius is `radius`, smaller where the serif's reach is shorter.
fn fillet(frame: &Frame, side: f64, depth: f64, reach: f64, radius: f64) -> Option<BezPath> {
    if radius <= 1e-6 || frame.slope.y.abs() < 1e-6 {
        return None;
    }
    // The stroke's edge on this side, where it meets the serif's face.
    let k = frame.slope.x / frame.slope.y;
    let corner = Vec2::new(side * frame.half + depth * k, depth);
    let a = Vec2::new(side, 0.0);
    let b = Vec2::new(frame.slope.x, frame.slope.y) / frame.slope.hypot();
    let phi = a.dot(b).clamp(-1.0, 1.0).acos();
    if phi <= 1e-3 || phi >= std::f64::consts::PI - 1e-3 {
        return None;
    }
    let tan_half = (phi / 2.0).tan();
    // The face runs `reach` past the stroke, and the bracket must not run past
    // the face.
    let room = ((frame.half + reach) - corner.x.abs()).max(0.0) * 0.95;
    let mut r = radius;
    let mut dist = r / tan_half;
    if dist > room {
        dist = room;
        r = dist * tan_half;
    }
    if r <= 1e-6 {
        return None;
    }
    let t1 = corner + a * dist;
    let t2 = corner + b * dist;
    let bisector = (a + b) / (a + b).hypot();
    let centre = corner + bisector * (r / (phi / 2.0).sin());
    let start = (t1 - centre).atan2();
    let end = (t2 - centre).atan2();
    let mut sweep = end - start;
    while sweep > std::f64::consts::PI {
        sweep -= std::f64::consts::TAU;
    }
    while sweep < -std::f64::consts::PI {
        sweep += std::f64::consts::TAU;
    }
    let mut uv = vec![(corner.x, corner.y), (t1.x, t1.y)];
    let steps = 16;
    for k in 1..steps {
        let angle = start + sweep * k as f64 / steps as f64;
        let q = centre + Vec2::from_angle(angle) * r;
        uv.push((q.x, q.y));
    }
    uv.push((t2.x, t2.y));
    Some(frame.polygon(&uv))
}

/// The area that a set of bodies covers, for tests.
#[cfg(test)]
fn area(bodies: &[BezPath]) -> f64 {
    use kurbo::Shape;
    bodies.iter().map(|b| b.area().abs()).sum()
}

// Why not the CLI or the UI: no reply shows a serif body on its own, before it merges into
// the stem: a fillet tangent to both lines, a wedge that thins, a beak on one side. The tests
// of where the rule puts serifs could move up to the CLI.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use kurbo::Shape;

    const ROOM: (f64, f64) = (-250.0, 800.0);

    fn foot(terminal: Terminal) -> Vec<BezPath> {
        bodies(
            None,
            terminal,
            Point::new(100.0, 0.0),
            Vec2::new(0.0, 1.0),
            80.0,
            80.0,
            ROOM,
            Point::new(300.0, 250.0),
        )
    }

    fn bbox(bodies: &[BezPath]) -> kurbo::Rect {
        bodies
            .iter()
            .map(|b| b.bounding_box())
            .reduce(|a, b| a.union(b))
            .unwrap()
    }

    #[test]
    fn a_bracket_grows_the_slab_into_the_stem_and_stays_within_its_reach() {
        let slab = foot(Terminal::Serif {
            reach: 0.5,
            depth: 0.25,
        });
        let bracketed = foot(Terminal::BracketedSerif {
            reach: 0.5,
            depth: 0.25,
            bracket: 0.3,
        });
        // Same footprint on the line, more ink above the slab's face.
        assert!((bbox(&slab).width() - bbox(&bracketed).width()).abs() < 1e-6);
        assert!(area(&bracketed) > area(&slab) + 10.0);
        // The bracket's curve meets the stem's edge (x = 140) above the face
        // (y = 20) and the face within the reach (x ≤ 180).
        let fillet = &bracketed[2];
        let b = fillet.bounding_box();
        assert!((b.x0 - 140.0).abs() < 1e-6, "{b:?}");
        assert!(b.x1 <= 180.0 + 1e-6, "{b:?}");
        assert!((b.y0 - 20.0).abs() < 1e-6 && b.y1 > 30.0, "{b:?}");
    }

    #[test]
    fn a_bracket_is_tangent_to_the_face_and_the_stem() {
        let frame = Frame::new(Point::new(0.0, 0.0), Vec2::new(0.0, 1.0), 80.0, true);
        let f = fillet(&frame, 1.0, 20.0, 40.0, 24.0).unwrap();
        let pts: Vec<Point> = f.elements().iter().filter_map(|e| e.end_point()).collect();
        // corner, t1 on the face, arc, t2 on the edge
        let (t1, t2) = (pts[1], pts[pts.len() - 1]);
        assert!(
            (t1.y - 20.0).abs() < 1e-9 && (t1.x - 64.0).abs() < 1e-6,
            "{t1:?}"
        );
        assert!(
            (t2.x - 40.0).abs() < 1e-9 && (t2.y - 44.0).abs() < 1e-6,
            "{t2:?}"
        );
        // The arc leaves t1 along the face, and arrives at t2 along the edge.
        let (after, before) = (pts[2], pts[pts.len() - 2]);
        assert!(((after - t1).y / (after - t1).x).abs() < 0.2);
        assert!(((t2 - before).x / (t2 - before).y).abs() < 0.2);
    }

    #[test]
    fn a_wedge_thins_to_an_edge_at_its_reach() {
        let wedge = foot(Terminal::WedgeSerif {
            reach: 0.5,
            depth: 0.25,
        });
        let b = bbox(&wedge);
        assert!((b.x0 - 20.0).abs() < 1e-6 && (b.x1 - 180.0).abs() < 1e-6);
        // Half a slab's worth at each side: a triangle, not a bar.
        let slab = foot(Terminal::Serif {
            reach: 0.5,
            depth: 0.25,
        });
        assert!(area(&wedge) < area(&slab) - 700.0);
    }

    #[test]
    fn a_beak_reaches_one_way_only_toward_the_inside() {
        let beak = foot(Terminal::Beak {
            reach: 0.5,
            depth: 0.25,
            side: BeakSide::Inside,
        });
        let b = bbox(&beak);
        // The glyph's middle is to the right: the beak reaches right only.
        assert!((b.x0 - 60.0).abs() < 1e-6, "{b:?}");
        assert!((b.x1 - 180.0).abs() < 1e-6, "{b:?}");
        let left = foot(Terminal::Beak {
            reach: 0.5,
            depth: 0.25,
            side: BeakSide::Left,
        });
        let b = bbox(&left);
        assert!(
            (b.x0 - 20.0).abs() < 1e-6 && (b.x1 - 140.0).abs() < 1e-6,
            "{b:?}"
        );
    }

    #[test]
    fn an_arm_beak_hangs_down_from_a_top_arm() {
        // Т's bar ending at the right, at the cap height: upright serif.
        let beak = bodies(
            None,
            Terminal::Beak {
                reach: 0.5,
                depth: 0.25,
                side: BeakSide::Inside,
            },
            Point::new(500.0, 660.0),
            Vec2::new(-1.0, 0.0),
            80.0,
            80.0,
            ROOM,
            Point::new(250.0, 350.0),
        );
        let b = bbox(&beak);
        assert!(
            (b.y1 - 700.0).abs() < 1e-6,
            "top stays at the bar's edge: {b:?}"
        );
        assert!((b.y0 - 580.0).abs() < 1e-6, "reaches down: {b:?}");
    }

    use crate::expand::{ExpandOptions, expand_glyph};
    use crate::model::{Pen, PenShape, SerifRule, Stroke, StrokeRole, SvgPath};

    fn stroke(id: &str, role: StrokeRole, d: &str) -> Stroke {
        Stroke {
            flourish: None,
            id: id.into(),
            role,
            skeleton: SvgPath::new(d),
            start: None,
            end: None,
            width: Default::default(),
        }
    }

    fn glyph(strokes: Vec<Stroke>) -> Glyph {
        let mut g = Glyph::new("g", vec![], 600.0);
        g.strokes = strokes;
        g
    }

    fn serif_style(slab: Terminal) -> Style {
        let mut style = Style::default();
        style.rules.serifs = Some(SerifRule {
            foot: slab,
            head: None,
            arm: Terminal::Beak {
                reach: 0.5,
                depth: 0.25,
                side: BeakSide::Inside,
            },
            curved: Terminal::Flat { angle_deg: 90.0 },
        });
        style
    }

    const SLAB: Terminal = Terminal::Serif {
        reach: 0.4,
        depth: 0.22,
    };

    fn ink(g: &Glyph, style: &Style) -> kurbo::Rect {
        expand_glyph(g, style, &Metrics::default(), &ExpandOptions::default())
            .unwrap()
            .iter()
            .map(|c| c.path.to_bezpath().unwrap().bounding_box())
            .reduce(|a, b| a.union(b))
            .unwrap()
    }

    #[test]
    fn a_slanted_leg_stands_on_its_serif_instead_of_hanging_through_it() {
        // я's leg with a tilted text pen: before, the pen's corner hung 85
        // units below the baseline through the serif.
        let mut leg = stroke("leg", StrokeRole::Stem, "M 100 0 L 330 500");
        leg.start = Some(SLAB);
        let style = Style {
            pen: Pen {
                shape: PenShape::Ellipse,
                width: 92.0,
                contrast: 0.4,
                angle_deg: 12.0,
                ..Pen::default()
            },
            ..Style::default()
        };
        // The pen corner used to hang 85 units below the slab. The leg is now
        // cut level under its serif, so nothing of it reaches below the line.
        // (This bound was once relaxed to 3 units, when a merge copied the
        // stroke's own `Serif` end back over that cut and the leg had a
        // square cap again.)
        let b = ink(&glyph(vec![leg]), &style);
        assert!(b.y0 > -1.0, "ink below the baseline: {b:?}");
    }

    #[test]
    fn the_rule_places_serifs_by_the_kind_of_end() {
        // Т: the stem's top runs into the bar, its foot stands on the line,
        // the bar's two ends are arms on the cap height.
        let t = glyph(vec![
            stroke("bar", StrokeRole::Arm, "M 40 660 L 560 660"),
            stroke("stem", StrokeRole::Stem, "M 300 660 L 300 0"),
        ]);
        let style = serif_style(SLAB);
        let ends = stroke_ends(&t, &style, &Metrics::default()).unwrap();
        let bar = &ends[0];
        assert_eq!(bar.start.kind, Some(EndKind::Arm));
        assert!(matches!(bar.start.terminal, Terminal::Beak { .. }));
        assert_eq!(bar.start.from, EndSource::Rule);
        let stem = &ends[1];
        assert_eq!(stem.start.kind, Some(EndKind::Joined));
        assert_eq!(stem.start.terminal, Terminal::Butt);
        assert_eq!(stem.end.kind, Some(EndKind::Foot));
        assert_eq!(stem.end.terminal, SLAB);
        // n: the stem's two ends are a foot and a head. The arch leaves the
        // stem (joined) and ends as a foot. c's ends are curved.
        let n = glyph(vec![
            stroke("stem", StrokeRole::Stem, "M 100 0 L 100 500"),
            stroke(
                "arch",
                StrokeRole::Arm,
                "M 100 380 C 160 500 400 520 400 380 L 400 0",
            ),
            stroke("c", StrokeRole::Bowl, "M 700 420 C 520 560 520 -60 700 80"),
        ]);
        let ends = stroke_ends(&n, &style, &Metrics::default()).unwrap();
        assert_eq!(ends[0].start.kind, Some(EndKind::Foot));
        assert_eq!(ends[0].end.kind, Some(EndKind::Head));
        assert_eq!(ends[1].start.kind, Some(EndKind::Joined));
        assert_eq!(ends[1].end.kind, Some(EndKind::Foot));
        assert_eq!(ends[2].start.kind, Some(EndKind::Curved));
        assert_eq!(ends[2].start.terminal, Terminal::Flat { angle_deg: 90.0 });
    }

    #[test]
    fn a_stroke_that_names_its_own_end_keeps_it_over_the_rule() {
        let mut stem = stroke("stem", StrokeRole::Stem, "M 100 0 L 100 500");
        stem.start = Some(Terminal::Round);
        stem.end = Some(Terminal::Flat { angle_deg: 0.0 });
        let ends =
            stroke_ends(&glyph(vec![stem]), &serif_style(SLAB), &Metrics::default()).unwrap();
        assert_eq!(ends[0].start.terminal, Terminal::Round);
        assert_eq!(ends[0].start.from, EndSource::Stroke);
        // For a plain level cut, the rule decides.
        assert_eq!(ends[0].end.terminal, SLAB);
        assert_eq!(ends[0].end.from, EndSource::Rule);
    }

    #[test]
    fn a_font_without_a_rule_draws_as_it_always_has() {
        let mut stem = stroke("stem", StrokeRole::Stem, "M 100 0 L 100 500");
        stem.start = Some(SLAB);
        let mut ruled = serif_style(SLAB);
        ruled.rules.serifs = None;
        let g = glyph(vec![stem]);
        let ends = stroke_ends(&g, &ruled, &Metrics::default()).unwrap();
        assert_eq!(ends[0].start.terminal, SLAB);
        assert_eq!(ends[0].start.kind, None);
        // A vertical slab under an upright pen: exactly the old footprint.
        let b = ink(&g, &ruled);
        assert!((b.x0 - (100.0 - 40.0 - 0.4 * 80.0)).abs() < 0.5, "{b:?}");
        assert!(b.y0.abs() < 0.5, "{b:?}");
    }

    #[test]
    fn a_flare_widens_the_end() {
        let flare = foot(Terminal::Flare {
            scale: 1.5,
            length: 1.0,
        });
        let b = bbox(&flare);
        assert!((b.width() - 120.0).abs() < 1e-6 && (b.height() - 80.0).abs() < 1e-6);
    }
}
