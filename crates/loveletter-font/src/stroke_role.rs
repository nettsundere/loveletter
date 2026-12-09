//! The role of a stroke, as a person picks it, and the shape that a Han
//! stroke kind gives its stroke.
//!
//! A Han kind (横 竖 撇 捺 点 提 折 钩) is data that the expander reads. A
//! stroke whose role is a Han kind, and that names no width profile or end
//! of its own, is drawn with the kind's profile and ends. Every number is
//! relative to the pen, so the font's pen, contrast and per-glyph pen scale
//! still set the weight, and a Bold scales with it. A width or an end that
//! the stroke names takes priority.
//!
//! The pen also decides the style (see [`HanStyle`] and [`han_style`]), and
//! nothing else does. There are three styles.
//!
//! A monoline or low-contrast pen draws a sans (黑体). Its 撇 narrows to half
//! the pen and stops, its 捺 and 点 swell by a third, and its 钩 is a short
//! wedge. A text face needs this restraint at reading sizes.
//!
//! A broad nib of high contrast draws a Song face (宋体, the face of running
//! text). The pen gives hairline horizontals under heavy verticals. The
//! kinds add the cut terminals that a knife gives:
//!
//! - a 顿笔 (the triangular knob) at the right end of every 横;
//! - a level cap on every 竖;
//! - a 撇 cut crisp at its start and run to a point;
//! - a 捺 flaring into its foot;
//! - a teardrop 点;
//! - a short strong 钩.
//!
//! Between sans and Song, the shapes change gradually with the contrast.
//!
//! A pointed pen is the brush, and it draws Kai (楷体). Every stroke enters
//! with a press and leaves with one. A 横 and a 竖 are rounded at both ends,
//! the 撇 and 捺 are fuller, and corners are softened. The whole character is
//! sheared so that its 横 rise five degrees, as an italic is slanted.
//!
//! So one `font set-style --pen` restyles every stroke.
//!
//! A kind names how the stroke ends, as the Chinese names of compound
//! strokes do: 横折钩 is a `gou` whose skeleton turns at the 折, 竖提 a `ti`,
//! 横撇 a `pie`, 撇点 a `dian`. The piece after the last corner (the tail;
//! for a hook, the skeleton's last piece) takes the kind's shape. Everything
//! before it runs at full width. Every corner on a Han stroke turns at full
//! weight: square under a sans or a Song pen, rounded under the brush (see
//! [`corner_join`]).
//!
//! The CLI's `glyph set-role` and the editors' Role menu both set a role
//! through [`set_role_op`], so they make the same op.

use kurbo::{
    Affine, BezPath, ParamCurve, ParamCurveArclen, ParamCurveNearest, PathEl, PathSeg, Point,
    Shape, Vec2,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::expand::pressure::pressed_profile;
use crate::model::{
    BeakSide, Glyph, Join, Pen, PenShape, Stroke, StrokeRole, Terminal, WidthProfile,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// A skeleton turns a corner where its direction changes by more than this
/// (degrees): 横折's right angle and a hook's flick do, the smooth bend of
/// 竖弯钩 (drawn as a curve meeting its lines on their tangents) does not.
const CORNER_DEGREES: f64 = 25.0;

/// How a 捺's foot is cut: this many degrees from its direction of travel,
/// turned toward level, so the foot sits nearly flat with its toe out.
const NA_FOOT_DEGREES: f64 = 50.0;

/// The pen contrast up to which a broad pen draws a sans (黑体)
/// (`SANS_CONTRAST`), and the contrast from which it draws a Song face with
/// the brush's full shapes (`BRUSH_CONTRAST`). Between the two, the shapes
/// blend.
const SANS_CONTRAST: f64 = 0.3;
const BRUSH_CONTRAST: f64 = 0.6;

/// The 顿笔, the knob at the right end of a Song 横: how far it rises above
/// the stroke, and how far back along the stroke its slope runs. Both are
/// fractions of the pen width (the weight of a 竖). It is a triangle with its
/// face upright at the end, as a knife cuts it.
const DUNBI_REACH: f64 = 0.75;
const DUNBI_DEPTH: f64 = 1.0;

/// How far a 横 rises under the brush, in degrees. The whole character is
/// sheared by it (see [`rises`]), as an italic is slanted, so every level
/// piece rises by the same angle and every join holds.
const KAI_RISE_DEGREES: f64 = 5.0;

/// A piece of a stroke counts as level or upright within this many degrees.
/// Under a Song pen, this decides whether an end is a 横's end (a 顿笔) or a
/// 竖's end (a level cap).
const FACING_DEGREES: f64 = 25.0;

/// Which way a piece of a stroke runs, within [`FACING_DEGREES`] of level
/// or upright, else slanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Facing {
    Right,
    Left,
    Down,
    Up,
    Slanted,
}

fn facing(d: Vec2) -> Facing {
    let limit = FACING_DEGREES.to_radians().cos();
    if d.x >= limit {
        Facing::Right
    } else if -d.x >= limit {
        Facing::Left
    } else if -d.y >= limit {
        Facing::Down
    } else if d.y >= limit {
        Facing::Up
    } else {
        Facing::Slanted
    }
}

/// The style that a pen draws the Han kinds in. Only the pen decides: a round
/// pen or a nib of low contrast draws a sans, a nib of high contrast a Song
/// face, and a pointed pen the brush's Kai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HanStyle {
    /// 黑体, the sans: a `round` pen, or an `ellipse` or `rect` pen at contrast up to 0.3. Restrained shapes for reading sizes: a 撇 narrowing to half the pen, a 捺 a third wider at its foot, a 点 swelling by a third, a wedge 钩, plain ends.
    Sans,
    /// 宋体 (明朝), the face of running text in books: an `ellipse` or `rect` pen at contrast 0.6 or more (from 0.3 the Song shapes come in by degrees). The pen gives hairline 横 under heavy 竖; the kinds add the cut terminals: a 顿笔 (a triangular knob, `beak` up) at the right end of every 横, a level cap on every 竖, a 撇 cut crisp at its start and run to a point, a 捺 flaring into its foot, a teardrop 点, a short strong 钩.
    Song,
    /// 楷体, the brush's regular script: a `pointed` pen. Every stroke enters with a press and leaves with one, a 横 and a 竖 rounded at both ends, a fuller 撇 and 捺, softened corners, and the character sheared so its 横 rise five degrees. The pen's `hairline` sets how much lighter a 横 is than a 竖.
    Kai,
}

impl HanStyle {
    /// `sans`, `song` or `kai`, as the JSON says it.
    pub fn word(self) -> &'static str {
        match self {
            HanStyle::Sans => "sans",
            HanStyle::Song => "song",
            HanStyle::Kai => "kai",
        }
    }
}

/// The style that `pen` draws the Han kinds in. A pointed pen is the brush
/// and draws Kai. A round pen, or a nib up to [`SANS_CONTRAST`], draws a
/// sans. A nib past that draws a Song face, fully from [`BRUSH_CONTRAST`] on
/// (see [`brush_share`]).
pub fn han_style(pen: &Pen) -> HanStyle {
    if pen.shape == PenShape::Pointed {
        HanStyle::Kai
    } else if brush_share(pen) > 0.0 {
        HanStyle::Song
    } else {
        HanStyle::Sans
    }
}

/// Three keys of a tail's width, as `(share of the tail's length, factor
/// of the pen width)`.
type Keys = [(f64, f64); 3];

/// The width that a Han kind gives the tail. `alone` is for a stroke with no
/// corner, where the kind is the whole stroke. `after_corner` is for a tail
/// that follows a corner and so starts at full width. Each comes as a sans
/// draws it and as a Song face does (the brush's full shapes, cut by a knife).
struct TailShape {
    sans: Keys,
    song: Keys,
    sans_after_corner: Keys,
    song_after_corner: Keys,
}

fn tail_shape(role: StrokeRole) -> Option<TailShape> {
    Some(match role {
        // Full for its first part, then a taper: a sans stops at half the
        // pen, a Song face runs to a point.
        StrokeRole::Pie => TailShape {
            sans: [(0.0, 1.0), (0.5, 1.0), (1.0, 0.6)],
            song: [(0.0, 1.0), (0.4, 1.0), (1.0, 0.12)],
            sans_after_corner: [(0.0, 1.0), (0.5, 1.0), (1.0, 0.6)],
            song_after_corner: [(0.0, 1.0), (0.4, 1.0), (1.0, 0.12)],
        },
        // Enters light, swells toward the foot and stays wide to the cut:
        // by a third for a sans, by half for a Song face. A Song 捺's head
        // is a narrow exposed tip (露锋) that tucks under the 横 above it,
        // not a wide knob that crowds or steps against it.
        StrokeRole::Na => TailShape {
            sans: [(0.0, 0.8), (0.75, 1.3), (1.0, 1.3)],
            song: [(0.0, 0.3), (0.8, 1.4), (1.0, 1.45)],
            sans_after_corner: [(0.0, 1.0), (0.75, 1.3), (1.0, 1.3)],
            song_after_corner: [(0.0, 1.0), (0.8, 1.4), (1.0, 1.45)],
        },
        // A dot that swells toward its end; a Song face's is a teardrop
        // with a narrow head.
        StrokeRole::Dian => TailShape {
            sans: [(0.0, 1.0), (0.75, 1.25), (1.0, 1.35)],
            song: [(0.0, 0.4), (0.75, 1.3), (1.0, 1.25)],
            sans_after_corner: [(0.0, 1.0), (0.75, 1.25), (1.0, 1.35)],
            song_after_corner: [(0.0, 1.0), (0.75, 1.3), (1.0, 1.25)],
        },
        // A heavy start rising to a point.
        StrokeRole::Ti => TailShape {
            sans: [(0.0, 1.15), (0.5, 0.825), (1.0, 0.5)],
            song: [(0.0, 1.15), (0.5, 0.675), (1.0, 0.2)],
            sans_after_corner: [(0.0, 1.0), (0.5, 0.75), (1.0, 0.5)],
            song_after_corner: [(0.0, 1.0), (0.5, 0.6), (1.0, 0.2)],
        },
        // The flick: the skeleton's last piece, full where it leaves and
        // tapering; a skeleton of one piece hooks over its last fifth.
        StrokeRole::Gou => TailShape {
            sans: [(0.0, 1.0), (0.8, 1.0), (1.0, 0.38)],
            song: [(0.0, 1.0), (0.8, 1.0), (1.0, 0.2)],
            sans_after_corner: [(0.0, 1.0), (0.5, 0.69), (1.0, 0.38)],
            song_after_corner: [(0.0, 1.0), (0.5, 0.6), (1.0, 0.2)],
        },
        _ => return None,
    })
}

/// One key of the brush's width along a tail. A pointed pen already sets its
/// width by the direction of travel (full straight down, the hairline
/// sideways). `Pen(m)` is `m` times that width. `Press(p)` is the writer's
/// own press: `p` times the full pen, whichever way the stroke runs. Examples
/// are the 顿 that a 横 begins and ends with, and the heavy head of a 提.
#[derive(Clone, Copy)]
enum Brush {
    Pen(f64),
    Press(f64),
}

use Brush::{Pen as ByPen, Press};

/// The brush's width along a tail, by key (see [`Brush`]).
type BrushKeys = &'static [(f64, Brush)];

/// The width the brush gives the tail of each kind, alone and after a
/// corner (see [`TailShape`]).
fn kai_shape(role: StrokeRole) -> Option<(BrushKeys, BrushKeys)> {
    Some(match role {
        // A press to start, the hairline body, a heavier press to end.
        StrokeRole::Heng => (
            &[
                (0.0, Press(0.85)),
                (0.12, ByPen(1.0)),
                (0.88, ByPen(1.0)),
                (1.0, Press(0.95)),
            ],
            &[(0.0, ByPen(1.0)), (0.85, ByPen(1.0)), (1.0, Press(0.95))],
        ),
        // A pressed head (藏锋), then the full pen down to a rounded foot
        // (垂露).
        StrokeRole::Shu => (
            &[(0.0, Press(1.05)), (0.12, ByPen(1.0)), (1.0, ByPen(1.0))],
            &[(0.0, ByPen(1.0)), (1.0, ByPen(1.0))],
        ),
        // The piece after the turn runs full and ends with a press.
        StrokeRole::Zhe => (
            &[(0.0, ByPen(1.0)), (0.85, ByPen(1.0)), (1.0, Press(0.95))],
            &[(0.0, ByPen(1.0)), (0.85, ByPen(1.0)), (1.0, Press(0.95))],
        ),
        // Fuller than a Song face's: full past the middle, then to a point.
        StrokeRole::Pie => (
            &[(0.0, Press(1.0)), (0.55, ByPen(1.0)), (1.0, ByPen(0.12))],
            &[(0.0, ByPen(1.0)), (0.5, ByPen(1.0)), (1.0, ByPen(0.12))],
        ),
        // An exposed tip (露锋) swelling to a broad foot.
        StrokeRole::Na => (
            &[(0.0, ByPen(0.3)), (0.78, ByPen(1.4)), (1.0, ByPen(1.45))],
            &[(0.0, ByPen(1.0)), (0.78, ByPen(1.4)), (1.0, ByPen(1.45))],
        ),
        // A teardrop with a narrow head.
        StrokeRole::Dian => (
            &[(0.0, ByPen(0.5)), (0.75, ByPen(1.3)), (1.0, ByPen(1.25))],
            &[(0.0, ByPen(1.0)), (0.75, ByPen(1.3)), (1.0, ByPen(1.25))],
        ),
        // A heavy press rising to a point: the whole stroke is an
        // upstroke, so every key is the writer's press.
        StrokeRole::Ti => (
            &[(0.0, Press(1.15)), (0.5, Press(0.65)), (1.0, Press(0.2))],
            &[(0.0, ByPen(1.0)), (0.5, Press(0.6)), (1.0, Press(0.2))],
        ),
        // The flick: pressed where it leaves, lifted to a point.
        StrokeRole::Gou => (
            &[(0.0, ByPen(1.0)), (0.8, ByPen(1.0)), (1.0, Press(0.2))],
            &[(0.0, ByPen(1.0)), (0.5, Press(0.9)), (1.0, Press(0.15))],
        ),
        _ => return None,
    })
}

/// How much of the brush is in `pen`, from 0 for a sans to 1 for a brush. A
/// round pen is monoline, and a pointed pen is the brush itself. A broad nib
/// (ellipse or rect) draws a sans up to [`SANS_CONTRAST`] and a Song face
/// from [`BRUSH_CONTRAST`].
pub fn brush_share(pen: &Pen) -> f64 {
    match pen.shape {
        PenShape::Round => 0.0,
        PenShape::Pointed => 1.0,
        PenShape::Ellipse | PenShape::Rect => {
            ((pen.contrast - SANS_CONTRAST) / (BRUSH_CONTRAST - SANS_CONTRAST)).clamp(0.0, 1.0)
        }
    }
}

fn blend(sans: &Keys, brush: &Keys, share: f64) -> Keys {
    let mut keys = *sans;
    for (k, (s, b)) in keys.iter_mut().zip(sans.iter().zip(brush)) {
        *k = (s.0 + (b.0 - s.0) * share, s.1 + (b.1 - s.1) * share);
    }
    keys
}

/// The width profile that `stroke` is drawn with. It is the stroke's own
/// profile when it names one. Otherwise it is its Han kind's profile, laid
/// along `skeleton` (the stroke as drawn) as far as `pen` takes the shape
/// (see [`brush_share`] and [`han_style`]). Otherwise it is `None`, for a
/// uniform width.
///
/// `shade_axis` is the direction that a pointed pen presses along (straight
/// down, or down the slant of an italic). The brush's presses are divided by
/// the pressure that the pen will lay down there, so each press reaches the
/// fraction of the pen that it names.
///
/// `meets` says which ends of the stroke meet another stroke (see
/// [`meets`]). A press there is removed, so the strokes run flush at the
/// junction.
pub fn kind_width(
    stroke: &Stroke,
    skeleton: &BezPath,
    pen: &Pen,
    shade_axis: Vec2,
    meets: [bool; 2],
) -> Option<WidthProfile> {
    if !matches!(stroke.width, WidthProfile::Uniform) || is_closed(skeleton) {
        return None;
    }
    let style = han_style(pen);
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let n = segs.len();
    if n == 0 {
        return None;
    }
    // A hook is the skeleton's last piece, whether a corner (横折钩 drawn
    // in lines) or a smooth bend (竖钩 as a line and a curve) leads into it.
    let first = if stroke.role == StrokeRole::Gou {
        n - 1
    } else {
        tail_start(&segs)
    };
    // The expander reads a profile's t as the segment index plus the
    // parameter within it, divided by the segment count. The code converts
    // the tail's fractions of length into that form.
    let lengths: Vec<f64> = segs[first..].iter().map(|s| s.arclen(0.01)).collect();
    let total: f64 = lengths.iter().sum();
    let at = |share: f64| -> f64 {
        let mut left = share * total;
        for (j, (seg, len)) in segs[first..].iter().zip(&lengths).enumerate() {
            if left <= *len || j + 1 == lengths.len() {
                let param = if *len > 1e-9 {
                    seg.inv_arclen(left.clamp(0.0, *len), 0.01)
                } else {
                    1.0
                };
                return ((first + j) as f64 + param.clamp(0.0, 1.0)) / n as f64;
            }
            left -= len;
        }
        1.0
    };
    let keys: Vec<(f64, f64)> = if style == HanStyle::Kai {
        let (alone, after_corner) = kai_shape(stroke.role)?;
        let keys = if first == 0 { alone } else { after_corner };
        // What the pen will lay down along this stroke by itself (full on a
        // downstroke, the hairline sideways, eased between). A press is
        // divided by it, so that the two multiply to the press.
        let laid = pen.pressure().and_then(|(hairline, shade)| {
            pressed_profile(
                skeleton,
                &WidthProfile::Uniform,
                hairline,
                shade,
                pen.width,
                shade_axis,
            )
        });
        keys.iter()
            .map(|(u, brush)| {
                // At a junction the strokes are drawn flush: the press
                // that would swell the stroke there (the 藏锋 head of a
                // 竖 set against a 折, the press of a 横's end) is taken
                // off, so the stroke runs at the full pen through it.
                let brush = if (meets[0] && *u == 0.0) || (meets[1] && *u == 1.0) {
                    ByPen(1.0)
                } else {
                    *brush
                };
                let t = at(*u);
                let factor = match brush {
                    ByPen(m) => m,
                    Press(p) => p / laid.as_ref().map_or(1.0, |l| laid_at(l, t)).max(1e-3),
                };
                (t, factor)
            })
            .collect()
    } else {
        let shape = tail_shape(stroke.role)?;
        let share = brush_share(pen);
        let keys = if first == 0 {
            blend(&shape.sans, &shape.song, share)
        } else {
            blend(&shape.sans_after_corner, &shape.song_after_corner, share)
        };
        keys.iter().map(|(u, f)| (at(*u), *f)).collect()
    };
    Some(WidthProfile::Keyframes { keys })
}

/// The factor that a keyframed profile has at `t`, interpolated between its
/// keys (in the order in which the pressure lays them down).
fn laid_at(profile: &WidthProfile, t: f64) -> f64 {
    let WidthProfile::Keyframes { keys } = profile else {
        return 1.0;
    };
    let Some(first) = keys.first() else {
        return 1.0;
    };
    if t <= first.0 {
        return first.1;
    }
    for w in keys.windows(2) {
        if t <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-9);
            return w[0].1 + (w[1].1 - w[0].1) * ((t - w[0].0) / span);
        }
    }
    keys[keys.len() - 1].1
}

/// The ends that a Han kind gives `stroke` where the stroke names none of
/// its own, as `pen` draws them (see [`han_style`]). Returns `[start, end]`,
/// each `None` where the kind leaves the end to the font. An end that meets
/// another stroke (see [`meets`]) is also left to the font. At a junction the
/// two strokes are drawn flush, so a Song 顿笔 or cap, or a brush's press,
/// stops there instead of stepping or poking past the stroke that it meets.
pub fn kind_ends(
    stroke: &Stroke,
    skeleton: &BezPath,
    pen: &Pen,
    meets: [bool; 2],
) -> [Option<Terminal>; 2] {
    if is_closed(skeleton) {
        return [None, None];
    }
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let (Some(first), Some(last)) = (segs.first(), segs.last()) else {
        return [None, None];
    };
    let alone = tail_start(&segs) == 0;
    let style = han_style(pen);
    // The brush sets down with a press and leaves with one: a rounded end
    // where a knife would cut.
    let brush = (style == HanStyle::Kai).then_some(Terminal::Round);
    let (start, end) = match stroke.role {
        // A point is a point: no cap past it.
        StrokeRole::Pie | StrokeRole::Ti => (brush, Some(Terminal::Butt)),
        StrokeRole::Gou => (
            brush.or_else(|| song_cap(style, facing(direction(first, 0.0)))),
            Some(Terminal::Butt),
        ),
        StrokeRole::Na => {
            let d = direction(last, 1.0);
            let travel = d.y.atan2(d.x).to_degrees();
            let mut cut = travel + NA_FOOT_DEGREES;
            while cut > 90.0 {
                cut -= 180.0;
            }
            while cut <= -90.0 {
                cut += 180.0;
            }
            (None, Some(Terminal::Flat { angle_deg: cut }))
        }
        StrokeRole::Dian => (alone.then_some(Terminal::Round), Some(Terminal::Round)),
        StrokeRole::Heng | StrokeRole::Shu | StrokeRole::Zhe => (
            brush.or_else(|| song_cap(style, facing(direction(first, 0.0)))),
            brush.or_else(|| song_end(pen, facing(direction(last, 1.0)))),
        ),
        _ => (None, None),
    };
    // At a junction the strokes are drawn flush, so the kind's terminal
    // stops there. This applies only in a hairline face, where a cut knob or
    // a press would step or poke against the stroke that it meets. The sans
    // keeps every terminal that it had, junction or not.
    let flush = style != HanStyle::Sans;
    [
        (stroke.start.is_none() && !(flush && meets[0]))
            .then_some(start)
            .flatten(),
        (stroke.end.is_none() && !(flush && meets[1]))
            .then_some(end)
            .flatten(),
    ]
}

/// How a Song face cuts the start of a stroke whose first piece runs
/// `facing`: a 横 begins with an upright cut, a 竖 with a level cap; a
/// sans leaves it to the font.
fn song_cap(style: HanStyle, facing: Facing) -> Option<Terminal> {
    if style != HanStyle::Song {
        return None;
    }
    match facing {
        Facing::Right => Some(Terminal::Flat { angle_deg: 90.0 }),
        Facing::Down => Some(Terminal::Flat { angle_deg: 0.0 }),
        _ => None,
    }
}

/// How a Song face ends a stroke whose last piece runs `facing`. A 横 ends
/// in its 顿笔, the triangular knob on its right end, to the degree that the
/// pen's contrast allows (see [`brush_share`]). A 竖 ends in a level cap.
fn song_end(pen: &Pen, facing: Facing) -> Option<Terminal> {
    let share = brush_share(pen);
    if share <= 0.0 || pen.shape == PenShape::Pointed {
        return None;
    }
    match facing {
        Facing::Right => Some(Terminal::Beak {
            reach: DUNBI_REACH * share,
            depth: DUNBI_DEPTH * share,
            side: BeakSide::Up,
        }),
        Facing::Down => Some(Terminal::Flat { angle_deg: 0.0 }),
        _ => None,
    }
}

/// The join that a Han kind's corners (its 折) turn with. Under a sans or a
/// Song pen it is square, a clean shoulder whatever the pen's own join.
/// Under the brush it is rounded, because a brush turns a corner by pressing
/// and lifting rather than cutting it.
pub fn corner_join(pen: &Pen) -> Join {
    if han_style(pen) == HanStyle::Kai {
        Join::Round
    } else {
        Join::Miter
    }
}

/// The longest that a 钩's flick is drawn to stand clear of its stroke, in
/// pen widths. A flick that leaves at a shallow angle would otherwise run on
/// and on.
const FLICK_CLEAR_MAX: f64 = 3.0;

/// A 钩 drawn as `skeleton` (a straight flick after a corner), with its flick
/// lengthened along its own direction until its tip stands clear of the
/// piece that it leaves, under `pen`. Clear means off that piece's line by
/// the half pen that its ink takes plus the tip's own half width. A flick
/// that stays inside shows as a jog on the stroke's edge, not as a hook. So
/// a hook drawn for one pen still reads as a hook under a heavier one (a
/// Bold, or a light character given more of the pen to even out its colour).
/// `None` when the stroke is not such a 钩, its flick already clears, or it
/// names a width of its own.
pub(crate) fn flick_clear(stroke: &Stroke, skeleton: &BezPath, pen: &Pen) -> Option<BezPath> {
    if stroke.role != StrokeRole::Gou
        || !matches!(stroke.width, WidthProfile::Uniform)
        || is_closed(skeleton)
    {
        return None;
    }
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let n = segs.len();
    let PathSeg::Line(flick) = *segs.get(n.checked_sub(1)?)? else {
        return None;
    };
    if n < 2 {
        return None;
    }
    let leaving = direction(&segs[n - 2], 1.0);
    let length = (flick.p1 - flick.p0).hypot();
    if length < 1e-6 {
        return None;
    }
    let heading = (flick.p1 - flick.p0) / length;
    // How far the tip stands off the line of the piece that it leaves, per unit
    // of the flick's length.
    let off = leaving.cross(heading).abs();
    if off < 15f64.to_radians().sin() {
        return None;
    }
    // The tip's width as the kind draws it: a sans stops at 0.38 of the
    // pen, a Song face at 0.2 (see `tail_shape`).
    let tip = 0.38 + (0.2 - 0.38) * brush_share(pen);
    let need = pen.width * (0.5 + tip / 2.0);
    if length * off >= need {
        return None;
    }
    let reach = (need / off).min(pen.width * FLICK_CLEAR_MAX);
    let mut elements = skeleton.elements().to_vec();
    let end = flick.p0 + heading * reach;
    match elements
        .iter_mut()
        .rev()
        .find(|e| !matches!(e, PathEl::ClosePath))
    {
        Some(PathEl::LineTo(p)) => *p = end,
        _ => return None,
    }
    Some(BezPath::from_vec(elements))
}

/// How each stroke of `glyph` (drawn with `pens`, one per stroke) is lifted
/// before it is drawn. Under the brush, the level pieces of a Han kind rise
/// [`KAI_RISE_DEGREES`]. The whole drawing is sheared about its middle, as an
/// italic is slanted, so every 横 rises by the same angle, every 竖 stays
/// upright and every join holds. Every other stroke keeps its place.
pub fn rises(glyph: &Glyph, pens: &[Pen]) -> Vec<Affine> {
    let rising = |s: &Stroke, pen: &Pen| s.role.is_han() && han_style(pen) == HanStyle::Kai;
    let strokes = || glyph.strokes.iter().zip(pens);
    let frame = strokes()
        .filter(|(s, pen)| rising(s, pen))
        .filter_map(|(s, _)| s.skeleton.to_bezpath().ok())
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b));
    let Some(frame) = frame else {
        return vec![Affine::IDENTITY; glyph.strokes.len()];
    };
    let k = KAI_RISE_DEGREES.to_radians().tan();
    let mid = frame.center().x;
    let shear = Affine::new([1.0, k, 0.0, 1.0, 0.0, -k * mid]);
    strokes()
        .map(|(s, pen)| {
            if rising(s, pen) {
                shear
            } else {
                Affine::IDENTITY
            }
        })
        .collect()
}

/// The index of the first segment after the skeleton's last corner: 0 for
/// a skeleton that never turns one.
fn tail_start(segs: &[PathSeg]) -> usize {
    let limit = CORNER_DEGREES.to_radians().cos();
    (1..segs.len())
        .rev()
        .find(|&i| {
            let (a, b) = (direction(&segs[i - 1], 1.0), direction(&segs[i], 0.0));
            a.dot(b) < limit
        })
        .unwrap_or(0)
}

/// The unit direction of travel at `t` of `seg`, measured along a short
/// chord, so that a control point lying on its end still gives a direction.
fn direction(seg: &PathSeg, t: f64) -> Vec2 {
    let (a, b) = if t >= 0.5 {
        (seg.eval(0.98), seg.eval(1.0))
    } else {
        (seg.eval(0.0), seg.eval(0.02))
    };
    let d = b - a;
    let d = if d.hypot() > 1e-9 {
        d
    } else {
        seg.end() - seg.start()
    };
    d / d.hypot().max(1e-12)
}

fn is_closed(path: &BezPath) -> bool {
    path.elements()
        .iter()
        .any(|e| matches!(e, PathEl::ClosePath))
}

/// Two stroke ends this close are one junction: the strokes are drawn
/// flush there. Composed characters share their corner points exactly;
/// the tolerance only absorbs the curve refit's quarter-unit rounding.
const MEET: f64 = 0.5;

/// Whether each end of every stroke meets another stroke: its endpoint
/// lies on (within [`MEET`] of) another stroke's skeleton, so the two
/// strokes are drawn flush at that junction. A stroke's own ends are never
/// counted against itself.
pub fn meets(skeletons: &[BezPath]) -> Vec<[bool; 2]> {
    (0..skeletons.len())
        .map(|i| {
            let mut out = [false, false];
            for at_start in [true, false] {
                let Some(point) = endpoint(&skeletons[i], at_start) else {
                    continue;
                };
                let met = skeletons.iter().enumerate().any(|(j, other)| {
                    i != j
                        && other
                            .segments()
                            .any(|seg| seg.nearest(point, 1e-3).distance_sq <= MEET * MEET)
                });
                if at_start {
                    out[0] = met;
                } else {
                    out[1] = met;
                }
            }
            out
        })
        .collect()
}

/// A skeleton's first or last point.
fn endpoint(path: &BezPath, at_start: bool) -> Option<Point> {
    if at_start {
        path.segments().next().map(|s| s.start())
    } else {
        path.segments().last().map(|s| s.end())
    }
}

/// Extend each end of a Song stroke that meets another stroke, along its own
/// tangent, to the far edge of the stroke that it meets, so the two are flush
/// at the junction. A heavy 竖 (or the upright of a 折) ends on the bottom
/// edge of a hairline 横, and the start of the 横 runs to the outer edge of
/// the 竖. Neither stops short, where one's ink would step past the other's
/// foot. Only the square box strokes (横 竖 折) meet this way; a 撇 or 捺 set
/// against a stroke's side keeps its own shape. The sans and the brush are
/// left exactly as they are.
pub fn flush_meetings(
    skeletons: &mut [BezPath],
    strokes: &[Stroke],
    pens: &[Pen],
    meets: &[[bool; 2]],
) {
    let extend: Vec<[f64; 2]> = (0..skeletons.len())
        .map(|i| {
            let mut out = [0.0, 0.0];
            if han_style(&pens[i]) != HanStyle::Song || !is_box_stroke(strokes[i].role) {
                return out;
            }
            for at_start in [true, false] {
                let end = usize::from(!at_start);
                if !meets[i][end] {
                    continue;
                }
                let (Some(point), Some(d)) = (
                    endpoint(&skeletons[i], at_start),
                    outward(&skeletons[i], at_start),
                ) else {
                    continue;
                };
                // The far edge of every box stroke that runs through the
                // junction: the ending stroke reaches the furthest one.
                for (j, other) in skeletons.iter().enumerate() {
                    if i == j
                        || !is_box_stroke(strokes[j].role)
                        || !other
                            .segments()
                            .any(|seg| seg.nearest(point, 1e-3).distance_sq <= MEET * MEET)
                    {
                        continue;
                    }
                    out[end] = f64::max(out[end], pen_half_extent(&pens[j], d));
                }
            }
            out
        })
        .collect();
    for (i, by) in extend.iter().enumerate() {
        if by[0] > 0.0 {
            skeletons[i] = extended(&skeletons[i], true, by[0]);
        }
        if by[1] > 0.0 {
            skeletons[i] = extended(&skeletons[i], false, by[1]);
        }
    }
}

/// A 横, 竖 or 折: the square strokes a character's frame is built from,
/// drawn at the pen's full width where they run upright. They are the
/// strokes that a junction is drawn flush for.
fn is_box_stroke(role: StrokeRole) -> bool {
    matches!(role, StrokeRole::Heng | StrokeRole::Shu | StrokeRole::Zhe)
}

/// Half the pen's mark along `direction`: the support function of its shape.
/// The half-thickness of a hairline 横 under a Song nib comes from here.
pub(crate) fn pen_half_extent(pen: &Pen, direction: Vec2) -> f64 {
    let squash = match pen.shape {
        PenShape::Round | PenShape::Pointed => 1.0,
        PenShape::Ellipse | PenShape::Rect => (1.0 - pen.contrast).max(0.02),
    };
    let a = pen.angle_deg.to_radians();
    let (e1, e2) = (Vec2::new(a.cos(), a.sin()), Vec2::new(-a.sin(), a.cos()));
    let (along, across) = (direction.dot(e1), direction.dot(e2) * squash);
    let half = pen.width / 2.0;
    match pen.shape {
        PenShape::Round | PenShape::Pointed => half,
        PenShape::Ellipse => half * along.hypot(across),
        PenShape::Rect => half * (along.abs() + across.abs()),
    }
}

/// The unit tangent out of the stroke at `at_start`.
fn outward(skeleton: &BezPath, at_start: bool) -> Option<Vec2> {
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    if at_start {
        segs.first().map(|s| -direction(s, 0.0))
    } else {
        segs.last().map(|s| direction(s, 1.0))
    }
}

/// The skeleton with the end at `at_start` pushed `by` units further out
/// along its tangent, with the control point beside it moved along, so that
/// the stroke leaves in the same direction.
fn extended(skeleton: &BezPath, at_start: bool, by: f64) -> BezPath {
    let d = outward(skeleton, at_start).unwrap_or(Vec2::ZERO) * by;
    let mut elements = skeleton.elements().to_vec();
    if at_start {
        if let Some(PathEl::MoveTo(p)) = elements.first_mut() {
            *p += d;
        }
        if let Some(PathEl::CurveTo(c, _, _) | PathEl::QuadTo(c, _)) = elements.get_mut(1) {
            *c += d;
        }
    } else {
        let last = elements
            .iter()
            .rposition(|e| !matches!(e, PathEl::ClosePath))
            .unwrap_or(0);
        match elements.get_mut(last) {
            Some(PathEl::CurveTo(_, c, p)) => {
                *c += d;
                *p += d;
            }
            Some(PathEl::QuadTo(_, p) | PathEl::LineTo(p) | PathEl::MoveTo(p)) => *p += d,
            _ => {}
        }
    }
    BezPath::from_vec(elements)
}

/// The op that gives stroke `stroke` of `glyph` the role `role`: the same
/// `SetStrokes` that a skeleton edit makes, so it is one undo step. The
/// stroke's own width and ends stay; a Han kind shapes only what the stroke
/// leaves out.
pub fn set_role_op(glyph: &Glyph, stroke: &str, role: StrokeRole) -> Result<Op> {
    if glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "glyph `{}` is baked; its strokes do not drive it",
                glyph.name
            ),
        )
        .with_hint("Run `glyph unbake` (or `glyph extract-strokes`) first."));
    }
    let Some(i) = glyph.strokes.iter().position(|s| s.id == stroke) else {
        let known: Vec<&str> = glyph.strokes.iter().map(|s| s.id.as_str()).collect();
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("glyph `{}` has no stroke `{stroke}`", glyph.name),
        )
        .with_hint(if known.is_empty() {
            "It has no strokes yet: add one with `glyph add-stroke`.".to_owned()
        } else {
            format!("Its strokes are: {}.", known.join(", "))
        }));
    };
    let mut strokes = glyph.strokes.clone();
    strokes[i].role = role;
    Ok(Op::SetStrokes {
        glyph: glyph.name.clone(),
        strokes,
    })
}

/// A role from what a person typed: the JSON name (`pie`) or the Han
/// kind's character (`撇`), with a plain error listing them all.
pub fn parse_role(text: &str) -> Result<StrokeRole> {
    StrokeRole::parse(text).ok_or_else(|| {
        let names: Vec<&str> = StrokeRole::ALL.iter().map(|r| r.id()).collect();
        Error::new(
            ErrorCode::Usage,
            format!("`{text}` is not a stroke role"),
        )
        .with_hint(format!(
            "Use one of: {}; a Han kind may also be given by its character (横 竖 撇 捺 点 提 折 钩). `loveletter schema` describes each.",
            names.join(", ")
        ))
    })
}

// Why not the CLI or the UI: no reply shows where the tail of a Han stroke starts, where a
// fraction of the tail falls on its curve, or how much brush a pen gives. The CLI tests
// measure the drawn widths themselves.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::SvgPath;

    const DOWN: Vec2 = Vec2::new(0.0, -1.0);

    fn stroke(role: StrokeRole, d: &str) -> (Stroke, BezPath) {
        let s = Stroke {
            flourish: None,
            id: "s".into(),
            role,
            skeleton: SvgPath::new(d),
            start: None,
            end: None,
            width: WidthProfile::Uniform,
        };
        let path = s.skeleton.to_bezpath().unwrap();
        (s, path)
    }

    #[test]
    fn a_hook_after_a_corner_tapers_only_its_last_piece() {
        let (s, p) = stroke(StrokeRole::Gou, "M 100 700 L 800 700 L 800 100 L 700 160");
        let Some(WidthProfile::Keyframes { keys }) =
            kind_width(&s, &p, &Pen::default(), DOWN, [false, false])
        else {
            panic!("a hook has a profile");
        };
        assert!((keys[0].0 - 2.0 / 3.0).abs() < 1e-6, "{keys:?}");
        assert_eq!(keys[0].1, 1.0);
        let last = keys.last().unwrap();
        assert!((last.0 - 1.0).abs() < 1e-6, "{keys:?}");
        assert!(last.1 < 1.0, "{keys:?}");
    }

    // No reply shows the brush share; the CLI tests measure what each pen
    // draws.
    #[test]
    fn the_pen_decides_between_a_sans_and_a_brush() {
        let broad = |contrast: f64| Pen {
            contrast,
            ..Pen::default()
        };
        assert_eq!(brush_share(&broad(0.0)), 0.0);
        assert_eq!(brush_share(&broad(0.25)), 0.0);
        assert!((brush_share(&broad(0.45)) - 0.5).abs() < 1e-9);
        assert_eq!(brush_share(&broad(0.8)), 1.0);
        assert_eq!(
            brush_share(&Pen {
                shape: PenShape::Round,
                contrast: 0.9,
                ..Pen::default()
            }),
            0.0
        );
        assert_eq!(
            brush_share(&Pen {
                shape: PenShape::Pointed,
                contrast: 0.0,
                ..Pen::default()
            }),
            1.0
        );
        // The brush runs the 撇 to a point, the sans stops at half the pen.
        let (s, p) = stroke(StrokeRole::Pie, "M 500 800 L 200 100");
        let tip = |pen: &Pen| match kind_width(&s, &p, pen, DOWN, [false, false]) {
            Some(WidthProfile::Keyframes { keys }) => keys.last().unwrap().1,
            _ => panic!("a 撇 has a profile"),
        };
        assert!(tip(&broad(0.1)) > 0.5, "{}", tip(&broad(0.1)));
        assert!(tip(&broad(0.7)) < 0.2, "{}", tip(&broad(0.7)));
    }

    #[test]
    fn a_smooth_bend_is_no_corner() {
        let segs: Vec<PathSeg> = SvgPath::new("M 0 100 L 0 50 C 0 0 0 0 50 0")
            .to_bezpath()
            .unwrap()
            .segments()
            .collect();
        assert_eq!(tail_start(&segs), 0);
    }

    #[test]
    fn an_own_width_or_end_wins() {
        let (mut s, p) = stroke(StrokeRole::Pie, "M 500 800 L 200 100");
        s.width = WidthProfile::Keyframes {
            keys: vec![(0.0, 1.0), (1.0, 1.0)],
        };
        s.end = Some(Terminal::Round);
        assert!(kind_width(&s, &p, &Pen::default(), DOWN, [false, false]).is_none());
        assert_eq!(
            kind_ends(&s, &p, &Pen::default(), [false, false]),
            [None, None]
        );
    }

    #[test]
    fn roles_parse_by_name_or_character() {
        assert_eq!(StrokeRole::parse("pie"), Some(StrokeRole::Pie));
        assert_eq!(StrokeRole::parse("撇"), Some(StrokeRole::Pie));
        assert_eq!(StrokeRole::parse("Stem"), Some(StrokeRole::Stem));
        assert!(StrokeRole::parse("piě").is_none());
    }
}
