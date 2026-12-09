//! Joined script: letters that run into each other the way handwriting
//! does. The variety stays in the letters, and the join is one constant.
//! Every letter that joins meets its neighbours through a standard
//! interface, like a stud on a building brick. A letter leaves at the
//! right edge and is entered at the left edge, at one of two agreed
//! heights: low, near the baseline, and high, under the x-height. Each
//! height is crossed at one agreed angle, with the font's own pen. Two
//! neighbours simply overlap at the edge: there is no connector to draw.
//!
//! The interface is the font's [`JoinStyle`]. Unless one is set, it is read
//! off the font itself: the median way that its letters' last strokes
//! leave, its baseline and x-height, and its pen. Each letter is normalised
//! to it. Its last stroke is carried on to the exit, and its first stroke
//! back to the entry; a hook at either end gives way to the join. A stroke
//! that cannot reach the interface cleanly grows a short tail along its own
//! way. A letter leaves at the height where its last stroke ends (o, r, v,
//! w high, most others low), and the next one is entered at that height.
//!
//! A letter can often meet the interface in more than one way: carrying on
//! its stroke, from its lowest or highest point, or from the ink nearest
//! the edge, with a shorter or longer tail. The tool then scores every pair
//! that each way would make with [`join_check`]'s measure. It keeps the way
//! whose worst pair is best, so the joins are tuned against their own
//! measure.
//!
//! A letter takes five forms: `a.join_out` (first of a run),
//! `a.join_in_low_out` and `a.join_in_high_out` (inside a run, entered low
//! or high), `a.join_in_low` and `a.join_in_high` (last of a run). The
//! letter itself stands alone. The OpenType `calt` feature picks the form
//! from the letters on either side, looking past marks, and `curs`
//! attaches each form's `exit` anchor to the next one's `entry`. A joined
//! form is never kerned: a kern would pull a join apart.

use std::collections::{BTreeMap, BTreeSet};

use kurbo::{BezPath, CubicBez, ParamCurve, ParamCurveNearest, PathSeg, Point, Vec2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Anchor, Component, Font, Glyph, Stroke, StrokeRole, SvgPath, Terminal};
use crate::ops::{Op, Reply};
use crate::{Error, ErrorCode, Result};

/// The anchor that a joined form is entered at, as the compiler names it for `curs`.
pub const ENTRY: &str = "entry";
/// The anchor that a joined form leaves at.
pub const EXIT: &str = "exit";

/// The height that a letter enters or leaves at: the low interface near the
/// baseline, a middle one (the «среднее соединение» of a hand), or the high
/// one under the x-height. A letter joins at its own real height, and is not
/// forced to low or high.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum Level {
    Low,
    Mid,
    High,
}

impl Level {
    /// The three levels, lowest first.
    pub const ALL: [Level; 3] = [Level::Low, Level::Mid, Level::High];

    /// The level's index, for the tables that a letter keeps its ways in.
    pub const fn index(self) -> usize {
        match self {
            Level::Low => 0,
            Level::Mid => 1,
            Level::High => 2,
        }
    }

    /// The level a height sits at, below `low` and above `high`: under a
    /// third of the band is low, over two thirds high, between them middle.
    pub(crate) fn of(y: f64, low: f64, high: f64) -> Level {
        let t = (y - low) / (high - low).max(1e-9);
        if t < 1.0 / 3.0 {
            Level::Low
        } else if t > 2.0 / 3.0 {
            Level::High
        } else {
            Level::Mid
        }
    }

    /// The levels a letter is entered from when it joins at `self`: every
    /// level but its own.
    pub(crate) fn others(self) -> impl Iterator<Item = Level> {
        Level::ALL.into_iter().filter(move |l| *l != self)
    }

    /// The level's word, for the names of the code and the tables.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Mid => "mid",
            Level::High => "high",
        }
    }
}

impl From<Level> for usize {
    fn from(level: Level) -> usize {
        level.index()
    }
}

/// The interface every join meets at: the heights — low, middle, high — the
/// angle each is crossed at, and how far each side runs past the edge into
/// the other.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JoinStyle {
    /// Height of the low interface above the baseline, in font units.
    pub low: f64,
    /// Height of the high interface above the baseline.
    pub high: f64,
    /// Height of the middle interface above the baseline. `0` when the font
    /// keeps none: the middle then sits halfway between low and high.
    #[serde(default)]
    pub mid: f64,
    /// The angle a join crosses the edge at on the low interface, in
    /// degrees from level, rising positive.
    pub low_angle_deg: f64,
    /// The angle on the high interface.
    pub high_angle_deg: f64,
    /// The angle on the middle interface. Unused while `mid` is `0`.
    #[serde(default)]
    pub mid_angle_deg: f64,
    /// How far each side's stroke runs past the edge into its neighbour,
    /// so the two overlap.
    pub overlap: f64,
    /// Chosen by `font join on` from the font's own pairs rather than set
    /// by hand: the low height it scored best with.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chosen: bool,
}

impl JoinStyle {
    pub fn validate(&self) -> Result<()> {
        let finite = [
            self.low,
            self.high,
            self.mid,
            self.low_angle_deg,
            self.high_angle_deg,
            self.mid_angle_deg,
            self.overlap,
        ]
        .iter()
        .all(|v| v.is_finite());
        // `0` means the font keeps no middle interface, so it is allowed;
        // a set one sits strictly under the high interface and over the low.
        let mid_ok = self.mid == 0.0 || (self.low < self.mid && self.mid < self.high);
        if !finite
            || self.low >= self.high
            || !mid_ok
            || self.overlap < 0.0
            || self.low_angle_deg.abs() >= 80.0
            || self.high_angle_deg.abs() >= 80.0
            || self.mid_angle_deg.abs() >= 80.0
        {
            return Err(Error::new(
                ErrorCode::Validation,
                "a join style needs low under mid under high, angles between -80 and 80 degrees and an overlap of 0 or more",
            )
            .with_hint("Run `font join style` to see the style the font uses now."));
        }
        Ok(())
    }

    /// Whether a font keeps a middle interface of its own.
    fn has_mid(&self) -> bool {
        self.mid > 0.0
    }

    fn height(&self, level: Level) -> f64 {
        match level {
            Level::Low => self.low,
            Level::High => self.high,
            Level::Mid => {
                if self.has_mid() {
                    self.mid
                } else {
                    (self.low + self.high) / 2.0
                }
            }
        }
    }

    fn direction(&self, level: Level) -> Vec2 {
        let a = match level {
            Level::Low => self.low_angle_deg,
            Level::High => self.high_angle_deg,
            Level::Mid => {
                if self.has_mid() {
                    self.mid_angle_deg
                } else {
                    self.low_angle_deg
                }
            }
        }
        .to_radians();
        Vec2::new(a.cos(), a.sin())
    }
}

/// The join style the font joins in: its own when one is set, else the one
/// read off the font (see [`derived_style`]).
pub fn join_style(font: &Font) -> JoinStyle {
    font.join_style.unwrap_or_else(|| derived_style(font))
}

/// What the joining code ([`feature_code`]) reads off one glyph's drawing,
/// as [`drawn_ends_read`] gives it. When two glyphs give equal readings,
/// they leave the code as it was, however else their strokes moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnEndsRead {
    /// The heights that the drawn ends enter and leave at. Whether the font
    /// joins at the middle is read off the letters' heights (see
    /// [`mid_in_use`]).
    heights: Option<(Level, Level)>,
    /// Where the exit ends and which way it runs, to the bit: read only
    /// in a font whose join style is read off its letters
    /// ([`derived_style`]).
    exit: Option<(u64, u64)>,
}

/// What the joining code reads off `glyph`'s drawing (its strokes, pen and
/// shapes). `None` for a glyph that is not a letter that joins; the code
/// reads nothing of such a glyph but its name and anchors. The code reads a
/// letter's drawing only as [`mid_in_use`] and [`derived_style`] do, each
/// letter on its own. So when a save finds that every moved glyph reads the
/// same, it keeps the code that the files hold rather than making it
/// again. An edit to a letter's bowl that leaves its ends at their heights
/// costs the code nothing.
pub fn drawn_ends_read(font: &Font, glyph: &Glyph) -> Option<DrawnEndsRead> {
    if !joins_in(font, glyph) {
        return None;
    }
    let d = drawing(font, glyph).ok().flatten();
    let e = d.as_ref().and_then(|d| ends_of(font, d, true).ok());
    let (Some(d), Some(e)) = (d, e) else {
        return Some(DrawnEndsRead {
            heights: None,
            exit: None,
        });
    };
    // As `derived_style` reads the exit, when it is read at all.
    let exit = font
        .join_style
        .is_none()
        .then(|| {
            let path = d.strokes[e.last].skeleton.to_bezpath().ok()?;
            let segs = segments(&path);
            if segs.is_empty() {
                return None;
            }
            let at = point_at(&segs, e.end);
            let t = travel_at(&segs, e.end);
            let angle = if t.x > 0.1 {
                t.y.atan2(t.x).to_degrees()
            } else {
                f64::NAN
            };
            Some((at.y.to_bits(), angle.to_bits()))
        })
        .flatten();
    Some(DrawnEndsRead {
        heights: Some((e.enters, e.leaves)),
        exit,
    })
}

/// What the feature code reads off one anchor, as [`anchors_read`] gives
/// it.
#[derive(Debug, Clone, PartialEq)]
pub struct AnchorRead {
    name: String,
    /// For an `entry` or an `exit`: the band it falls in, and the side it
    /// sits nearer (read against the font's join style; where the style is
    /// read off the letters, the height itself, to the bit).
    plug: Option<(Level, std::result::Result<Level, u64>)>,
}

/// What the feature code reads off `glyph`'s anchors. It reads each
/// anchor's name (for a glyph with anchors at all, a form carrying its
/// plugs, a letter that varies with its forms). For an `entry` or an
/// `exit`, it also reads the band that the anchor falls in and the side
/// that it sits nearer, since [`joined_letters`] picks the forms by them.
/// Where an anchor sits within its band is the compiler's concern (`curs`
/// and `mark` are written from the anchors themselves). So a form drawn
/// again with its exit a hair further along keeps the code.
pub fn anchors_read(font: &Font, glyph: &Glyph) -> Vec<AnchorRead> {
    let slant = font.metrics.slant();
    glyph
        .anchors
        .iter()
        .map(|a| {
            let plug = (a.name == ENTRY || a.name == EXIT).then(|| {
                let y = (slant.inverse() * Point::new(a.x, a.y)).y;
                let side = match &font.join_style {
                    Some(style) => Ok(side_at(Some(y), style)),
                    None => Err(y.to_bits()),
                };
                (Level::of(y, 0.0, font.metrics.x_height), side)
            });
            AnchorRead {
                name: a.name.clone(),
                plug,
            }
        })
        .collect()
}

/// The bands that a joined font's `entry` and `exit` anchors fall into, one
/// per level, and the height at which each band meets. An exit and an
/// entry join when they are in one band, not only when they sit at one
/// exact height. So an exit a few units off its plug (a letter's exit ink
/// drawn a little high, an anchor moved by hand) still joins, at the band's
/// height. The `calt` code picks forms by the same bands (see
/// [`joined_letters`]). The compiler groups and snaps `curs` by them, and
/// the layout sets joined neighbours by them. So the three never disagree
/// about which letters meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JoinBands {
    x_height: f64,
    heights: [f64; 3],
}

impl JoinBands {
    /// The level that an anchor at height `y` joins at: a third of the x-height
    /// each, as [`joined_letters`] reads a letter's ends.
    pub fn level_of(&self, y: f64) -> Level {
        Level::of(y, 0.0, self.x_height)
    }

    /// The height an anchor at `y` meets its neighbour at: its band's
    /// interface height.
    pub fn snapped(&self, y: f64) -> f64 {
        self.heights[self.level_of(y).index()]
    }
}

/// The bands that a joined font's anchors meet in (see [`JoinBands`]); `None`
/// for a font whose letters this tool does not join (an Arabic font's
/// anchors are the designer's, at whatever heights they are drawn).
pub fn join_bands(font: &Font) -> Option<JoinBands> {
    if !is_joined(font) {
        return None;
    }
    let style = join_style(font);
    Some(JoinBands {
        x_height: font.metrics.x_height,
        heights: Level::ALL.map(|level| style.height(level)),
    })
}

/// Whether an exit at height `exit` and an entry at height `entry` are in
/// one band, read off the x-height alone: the cheap test that the layout
/// applies to every joined pair (see [`JoinBands`]).
pub fn meet_in_one_band(exit: f64, entry: f64, x_height: f64) -> bool {
    Level::of(exit, 0.0, x_height) == Level::of(entry, 0.0, x_height)
}

/// The join style that the font's own letters call for. Each interface
/// sits where the letters that leave at it already end: the median height
/// of their last strokes' ends, with a hook cut off. It is crossed at the
/// median way that those ends run. Each angle is kept within a hand's
/// range, so a join rises like an upstroke on the low interface and runs
/// nearly level on the high one. The overlap is a quarter of the pen width.
/// A letter that leaves at the middle height gives the font a middle
/// interface of its own. Where none does, the middle sits at three fifths
/// of the x-height and is kept ready.
pub fn derived_style(font: &Font) -> JoinStyle {
    let pen = font.style.pen.width;
    let xh = font.metrics.x_height;
    let mut by_level: [Vec<(f64, f64)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    // A letter of the font's own carries the script: only such a letter,
    // leaving at the middle, calls for a middle interface (an added
    // alternate does not).
    let mut base_mid = false;
    for g in font.ordered_glyphs().filter(|g| joins_in(font, g)) {
        let Ok(Some(d)) = drawing(font, g) else {
            continue;
        };
        let Ok(e) = ends_of(font, &d, true) else {
            continue;
        };
        let Ok(path) = d.strokes[e.last].skeleton.to_bezpath() else {
            continue;
        };
        let segs = segments(&path);
        if segs.is_empty() {
            continue;
        }
        let at = point_at(&segs, e.end);
        let t = travel_at(&segs, e.end);
        let angle = if t.x > 0.1 {
            t.y.atan2(t.x).to_degrees()
        } else {
            f64::NAN
        };
        if e.leaves == Level::Mid && joins(g) {
            base_mid = true;
        }
        by_level[e.leaves.index()].push((at.y, angle));
    }
    let median = |v: Vec<f64>, fallback: f64| {
        let mut v: Vec<f64> = v.into_iter().filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            return fallback;
        }
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let heights = |v: &[(f64, f64)]| v.iter().map(|p| p.0).collect::<Vec<_>>();
    let angles = |v: &[(f64, f64)]| v.iter().map(|p| p.1).collect::<Vec<_>>();
    let low = within(
        median(heights(&by_level[Level::Low.index()]), pen * 0.5),
        pen * 0.5,
        xh * 0.3,
    );
    let high = within(
        median(heights(&by_level[Level::High.index()]), xh - pen * 0.5),
        xh * 0.7,
        xh - pen * 0.3,
    );
    // A middle interface exists only when a letter of the font leaves at
    // the middle (as `о`, `б`, `ю` do). A font whose letters all leave low or
    // high keeps none, and reads its ends on those two heights alone. The
    // middle is kept at three fifths of the x-height, between the two others.
    let mid: f64 = if base_mid {
        let margin = pen.min((high - low) * 0.25);
        within(xh * 0.6, low + margin, high - margin)
    } else {
        0.0
    };
    let mid_angle: f64 = if base_mid { 40.0 } else { 0.0 };
    JoinStyle {
        low,
        high,
        mid,
        low_angle_deg: off_the_nib(
            font,
            median(angles(&by_level[Level::Low.index()]), 45.0).clamp(35.0, 60.0),
            (35.0, 60.0),
        ),
        high_angle_deg: off_the_nib(
            font,
            median(angles(&by_level[Level::High.index()]), 0.0).clamp(-15.0, 15.0),
            (-15.0, 15.0),
        ),
        mid_angle_deg: off_the_nib(font, mid_angle.clamp(20.0, 55.0), (20.0, 55.0)),
        overlap: pen * 0.25,
        chosen: false,
    }
}

/// `v` held between `lo` and `hi`, as `f64::clamp` holds it. Bounds can
/// cross: a pen wider than the x-height leaves no room between a low join a
/// pen up and a high one under the x-height (a font read from a built file,
/// an odd style). Crossed bounds meet halfway instead of stopping the run.
fn within(v: f64, lo: f64, hi: f64) -> f64 {
    if lo <= hi {
        v.clamp(lo, hi)
    } else {
        (lo + hi) / 2.0
    }
}

/// How far a join's angle keeps from a broad pen's own angle, in degrees.
/// Drawn along the nib's edge, a broad pen leaves its thinnest line: a
/// hairline that a text engine draws a pixel wide or less at reading sizes.
/// The letters meet, but the eye sees a gap. Twenty degrees off the edge,
/// the join carries about half the pen width.
const JOIN_OFF_NIB_DEG: f64 = 20.0;

/// `angle`, moved within `range` to keep [`JOIN_OFF_NIB_DEG`] from the
/// font's pen angle when the pen is a broad one with real contrast. (A round
/// or pointed pen, or a near-monoline one, draws every way alike.) Where
/// the range cannot keep that far, the result is the end of the range
/// farthest from the pen.
fn off_the_nib(font: &Font, angle: f64, range: (f64, f64)) -> f64 {
    let pen = &font.style.pen;
    let broad = matches!(
        pen.shape,
        crate::model::PenShape::Rect | crate::model::PenShape::Ellipse
    );
    if !broad || pen.contrast < 0.5 {
        return angle;
    }
    // The pen's edge as a direction of travel, folded into -90..90.
    let nib = (pen.angle_deg + 90.0).rem_euclid(180.0) - 90.0;
    if (angle - nib).abs() >= JOIN_OFF_NIB_DEG {
        return angle;
    }
    let (lo, hi) = range;
    let above = nib + JOIN_OFF_NIB_DEG;
    let below = nib - JOIN_OFF_NIB_DEG;
    let candidates = [above, below].into_iter().filter(|a| (lo..=hi).contains(a));
    candidates
        .min_by(|a, b| (a - angle).abs().total_cmp(&(b - angle).abs()))
        .unwrap_or(if (hi - nib).abs() >= (lo - nib).abs() {
            hi
        } else {
            lo
        })
}

/// One of the eight forms that a joining letter takes: the height that it
/// is entered at (`None`: not entered, the first of a run) and whether it
/// leaves for the next letter. A form that is neither entered nor leaving
/// stands alone: a word of one letter, with no connector on either side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JoinForm {
    pub from: Option<Level>,
    pub leaves: bool,
    /// 0 for the standard form; a number for an alternate entry generated
    /// for the letters before it that the standard one meets badly.
    #[serde(default)]
    pub alt: u8,
}

impl JoinForm {
    pub const ALL: [JoinForm; 8] = [
        JoinForm::new(None, true),
        JoinForm::ALONE,
        JoinForm::new(Some(Level::Low), true),
        JoinForm::new(Some(Level::Mid), true),
        JoinForm::new(Some(Level::High), true),
        JoinForm::new(Some(Level::Low), false),
        JoinForm::new(Some(Level::Mid), false),
        JoinForm::new(Some(Level::High), false),
    ];

    /// The form a letter takes on its own: no lead-in, no way out.
    pub const ALONE: JoinForm = JoinForm::new(None, false);

    const fn new(from: Option<Level>, leaves: bool) -> JoinForm {
        JoinForm {
            from,
            leaves,
            alt: 0,
        }
    }

    /// The form that a letter takes when it is entered from `from` and
    /// leaves as `leaves`.
    pub const fn entered(from: Level, leaves: bool) -> JoinForm {
        JoinForm::new(Some(from), leaves)
    }

    /// The `n`th alternate of this entered form.
    pub const fn alternate(self, n: u8) -> JoinForm {
        JoinForm { alt: n, ..self }
    }

    /// The form entered from `from` that leaves or not; `None` for a letter
    /// that is neither entered nor leaving: it stands as itself.
    pub fn of(from: Option<Level>, leaves: bool) -> Option<JoinForm> {
        (from.is_some() || leaves).then_some(JoinForm::new(from, leaves))
    }

    /// The part of the form's name after the letter's: `join_in_low_out`.
    pub fn suffix(self) -> String {
        let mut suffix = self.stem().to_owned();
        if self.alt > 0 {
            suffix.push_str(&format!("_alt{}", self.alt));
        }
        suffix
    }

    /// [`JoinForm::suffix`] without the alternate's number, read off a
    /// table. A run tells a form's name from any other glyph's name
    /// thousands of times, so this makes no string.
    const fn stem(self) -> &'static str {
        match (self.from, self.leaves) {
            (None, true) => "join_out",
            (None, false) => "join_alone",
            (Some(Level::Low), true) => "join_in_low_out",
            (Some(Level::Low), false) => "join_in_low",
            (Some(Level::Mid), true) => "join_in_mid_out",
            (Some(Level::Mid), false) => "join_in_mid",
            (Some(Level::High), true) => "join_in_high_out",
            (Some(Level::High), false) => "join_in_high",
        }
    }

    /// The form's glyph name for `letter`: `a.join_in_low_out`.
    pub fn name_for(self, letter: &str) -> String {
        format!("{letter}.{}", self.suffix())
    }

    /// The letter and form that a name gives, or `None` for a name that is
    /// not a joined form's.
    pub fn of_name(name: &str) -> Option<(&str, JoinForm)> {
        let (letter, suffix) = name.rsplit_once('.')?;
        let (suffix, alt) = match suffix.rsplit_once("_alt") {
            Some((rest, n)) => (rest, n.parse::<u8>().ok().filter(|n| *n > 0)?),
            None => (suffix, 0),
        };
        let form = JoinForm::ALL.into_iter().find(|f| f.stem() == suffix)?;
        // Only an entered form has alternates.
        if alt > 0 && form.from.is_none() {
            return None;
        }
        (!letter.is_empty()).then_some((letter, form.alternate(alt)))
    }

    /// The letter and form of a glyph that is a joined form: its name marks
    /// it as one, and it carries the anchors that the joins meet at. `None`
    /// for any other glyph, so a glyph that a designer happened to name
    /// `x.join_out` is left alone.
    pub fn of_glyph(glyph: &Glyph) -> Option<(&str, JoinForm)> {
        let (letter, form) = JoinForm::of_name(&glyph.name)?;
        glyph
            .anchors
            .iter()
            .any(|a| a.name == ENTRY || a.name == EXIT)
            .then_some((letter, form))
    }
}

/// What a letter is drawn from: the strokes of the letter that it is built
/// on (the `e` of an `é`, placed as the component places it) or its own,
/// followed by any strokes of its own beside them (an accent drawn as a
/// stroke); the shapes; the parts placed on it; and the pen width.
struct Drawing {
    strokes: Vec<Stroke>,
    /// Which strokes the pen writes the letter with: all but dots and
    /// flourishes. The letter is entered by the first of them and left by
    /// the last, so a flourish never carries a join, wherever it stands
    /// among the strokes.
    writing: Vec<usize>,
    shapes: Vec<crate::model::Shape>,
    /// Every component but the letter it is built on: the marks (the
    /// accent of an `é`) and the parts that are no mark (the bar of an `ħ`
    /// or `ŧ`, a hyphen placed across the stem; the middle dot of an `ŀ`).
    /// A joined form carries them all, so it reads as its letter.
    parts: Vec<Component>,
    pen: Option<crate::model::Pen>,
    pen_width: f64,
    /// The letter whose strokes these are: the glyph's own name, or the
    /// letter that it is built on.
    source: String,
}

fn drawing(font: &Font, glyph: &Glyph) -> Result<Option<Drawing>> {
    let is_mark = |name: &str| {
        font.glyphs
            .get(name)
            .is_some_and(|g| g.is_mark() || g.name.starts_with(crate::model::MARK_PREFIX))
    };
    let mut strokes = Vec::new();
    let mut shapes = Vec::new();
    let mut pen = glyph.pen.clone();
    let mut source = glyph;
    let mut placed = kurbo::Affine::IDENTITY;
    // The glyph's own component that is the letter it is built on: the
    // body, drawn from that letter's strokes. Every other component is a part.
    let mut body = None;
    // Down the chain of letters that it is built on, to the one with strokes.
    for _ in 0..4 {
        // A letter it is built on carries the body; strokes of its own
        // beside one are an accent's.
        if source.baked {
            break;
        }
        let Some(i) = source.components.iter().position(|c| !is_mark(&c.base)) else {
            break;
        };
        let c = &source.components[i];
        let Some(base) = font.glyphs.get(&c.base) else {
            break;
        };
        if std::ptr::eq(source, glyph) {
            body = Some(i);
        }
        placed *= c.affine();
        source = base;
    }
    if source.baked || source.strokes.is_empty() {
        return Ok(None);
    }
    if !std::ptr::eq(source, glyph) {
        pen = pen.or_else(|| source.pen.clone());
    }
    for s in &source.strokes {
        let mut s = s.clone();
        s.skeleton = SvgPath::from_bezpath(&(placed * s.skeleton.to_bezpath()?));
        strokes.push(s);
    }
    if placed == kurbo::Affine::IDENTITY {
        shapes.extend(source.shapes.iter().cloned());
    }
    if !std::ptr::eq(source, glyph) {
        strokes.extend(glyph.strokes.iter().cloned());
        shapes.extend(glyph.shapes.iter().cloned());
    }
    let parts = glyph
        .components
        .iter()
        .enumerate()
        .filter(|&(i, _)| Some(i) != body)
        .map(|(_, c)| c.clone())
        .collect();
    let pen_width = font.pen_of(source).width;
    let mut writing = Vec::new();
    for (i, s) in strokes.iter().enumerate() {
        if s.role != StrokeRole::Flourish
            && !is_dot(&s.skeleton.to_bezpath()?, pen_width, font.metrics.x_height)
        {
            writing.push(i);
        }
    }
    if writing.is_empty() {
        return Ok(None);
    }
    Ok(Some(Drawing {
        strokes,
        writing,
        shapes,
        parts,
        pen,
        pen_width,
        source: source.name.clone(),
    }))
}

/// A dot: a stroke no longer than the pen width, above the x-height.
pub(crate) fn is_dot(path: &BezPath, pen: f64, x_height: f64) -> bool {
    use kurbo::Shape;
    let b = path.bounding_box();
    b.width().max(b.height()) <= pen && b.y0 > x_height * 0.9
}

/// A skeleton as its segments, the first subpath only.
fn segments(path: &BezPath) -> Vec<PathSeg> {
    let mut first = BezPath::new();
    for (k, el) in path.elements().iter().enumerate() {
        if k > 0 && matches!(el, kurbo::PathEl::MoveTo(_)) {
            break;
        }
        first.push(*el);
    }
    first.segments().collect()
}

fn path_of(segs: &[PathSeg]) -> BezPath {
    let mut path = BezPath::new();
    if let Some(first) = segs.first() {
        path.move_to(first.start());
    }
    for s in segs {
        path.push(s.as_path_el());
    }
    path
}

/// A place along a skeleton: segment index and parameter.
type At = (usize, f64);

fn point_at(segs: &[PathSeg], at: At) -> Point {
    segs[at.0].eval(at.1)
}

/// The way the pen moves at `at`, as a unit vector.
fn travel_at(segs: &[PathSeg], at: At) -> Vec2 {
    let seg = segs[at.0];
    let (a, b) = if at.1 > 0.999 {
        (seg.eval(at.1 - 0.002), seg.eval(at.1))
    } else {
        (seg.eval(at.1), seg.eval(at.1 + 0.002))
    };
    let d = b - a;
    if d.hypot() < 1e-9 {
        Vec2::new(1.0, 0.0)
    } else {
        d.normalize()
    }
}

/// Points along the skeleton, every segment cut in `n`, with where they lie.
fn samples(segs: &[PathSeg], n: usize) -> Vec<(At, Point)> {
    let mut out = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        for k in 0..=n {
            let t = k as f64 / n as f64;
            out.push(((i, t), s.eval(t)));
        }
    }
    out
}

/// The skeleton up to `at`.
fn cut_end(segs: &[PathSeg], at: At) -> Vec<PathSeg> {
    let mut out: Vec<PathSeg> = segs[..at.0].to_vec();
    if at.1 > 1e-6 {
        out.push(segs[at.0].subsegment(0.0..at.1));
    }
    out
}

/// The skeleton from `at` on.
fn cut_start(segs: &[PathSeg], at: At) -> Vec<PathSeg> {
    let mut out = Vec::new();
    if at.1 < 1.0 - 1e-6 {
        out.push(segs[at.0].subsegment(at.1..1.0));
    }
    out.extend(segs[at.0 + 1..].iter().copied());
    out
}

/// Where a hook at one end of a skeleton turns: the lowest point (for an
/// end on the low side) or the highest within a pen and a half of the end,
/// when the end itself turns back from it. `None` when the end runs
/// straight out.
fn hook(segs: &[PathSeg], at_end: bool, high: bool, reach: f64) -> Option<At> {
    let points = samples(segs, 24);
    let end = if at_end {
        points.last()?.1
    } else {
        points.first()?.1
    };
    // The stretch of skeleton near the end, walked from the end inwards.
    let mut walked = 0.0;
    let mut previous = end;
    let mut best: Option<(At, Point)> = None;
    let ordered: Vec<&(At, Point)> = if at_end {
        points.iter().rev().collect()
    } else {
        points.iter().collect()
    };
    for (at, p) in ordered {
        walked += (*p - previous).hypot();
        previous = *p;
        if walked > reach {
            break;
        }
        let better = match best {
            None => true,
            Some((_, b)) => {
                if high {
                    p.y > b.y
                } else {
                    p.y < b.y
                }
            }
        };
        if better {
            best = Some((*at, *p));
        }
    }
    let (at, p) = best?;
    let turns = if high {
        p.y > end.y + 2.0
    } else {
        p.y < end.y - 2.0
    };
    turns.then_some(at)
}

/// A letter's two ends as the joins read them: where its first stroke
/// begins and its last ends, a hook at either cut off, and the level each
/// joins at.
struct Ends {
    first: usize,
    last: usize,
    /// Where the first stroke's skeleton begins once its entry hook is cut.
    start: At,
    enters: Level,
    /// Where the last stroke's skeleton ends once its foot hook is cut.
    end: At,
    leaves: Level,
}

/// A letter's ends. `mid` is whether the style keeps a middle interface. A
/// font that keeps none reads its ends on the low and the high one only, as
/// it always did. So a height that would sit at the middle is read on the
/// nearer of the two.
fn ends_of(font: &Font, d: &Drawing, mid: bool) -> Result<Ends> {
    let reach = d.pen_width * 1.5;
    let first = d.writing[0];
    let last = *d.writing.last().unwrap_or(&first);
    let first_segs = segments(&d.strokes[first].skeleton.to_bezpath()?);
    let last_segs = segments(&d.strokes[last].skeleton.to_bezpath()?);
    if first_segs.is_empty() || last_segs.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "a stroke has no skeleton",
        ));
    }
    let xh = font.metrics.x_height;
    // The drawing sets the height. An end drawn at the middle joins there
    // while the font keeps a middle interface. Otherwise it is read as the
    // nearer of the low and the high, at half the x-height. No letter is
    // carried to a height that it is not drawn to: л, м, я, drawn to the low
    // plug and carried to the middle, met their neighbours as a dash
    // (`мама` read as `нана`).
    let level = |y: f64| match (mid, Level::of(y, 0.0, xh)) {
        (false, Level::Mid) => {
            if y <= xh / 2.0 {
                Level::Low
            } else {
                Level::High
            }
        }
        (_, at) => at,
    };
    // A letter is entered where its first stroke begins, and leaves where
    // its last stroke ends: the plugs of the interfaces that it was drawn to
    // meet.
    let enters = level(first_segs.first().map_or(0.0, |s| s.start().y));
    // A ring has no end to leave from: its last stroke closes on itself, so
    // where it "ends" is where it began, and it joins on the low or the high
    // interface as it always has, never the middle.
    let ring = d.strokes[last]
        .skeleton
        .to_bezpath()?
        .elements()
        .iter()
        .any(|e| matches!(e, kurbo::PathEl::ClosePath));
    let leaves = if ring {
        if last_segs.last().is_some_and(|s| s.end().y > xh / 2.0) {
            Level::High
        } else {
            Level::Low
        }
    } else {
        level(last_segs.last().map_or(0.0, |s| s.end().y))
    };
    // A hook is cut toward the end's own side: the lowest point near a low
    // end, the highest near a middle or high one.
    let start = hook(&first_segs, false, enters != Level::Low, reach).unwrap_or((0, 0.0));
    let end =
        hook(&last_segs, true, leaves != Level::Low, reach).unwrap_or((last_segs.len() - 1, 1.0));
    Ok(Ends {
        first,
        last,
        start,
        enters,
        end,
        leaves,
    })
}

/// One way a half can meet its letter: where, along which way the pen
/// moves there, and whether it carries on the stroke's own skeleton.
#[derive(Debug, Clone, Copy)]
struct Contact {
    point: Point,
    travel: Vec2,
    carries_on: bool,
}

/// The pen's width and the x-height, which every contact is judged by.
#[derive(Clone, Copy)]
struct Hand {
    pen: f64,
    x_height: f64,
}

/// The ways a half may meet a stroke, best first: carrying on the stroke
/// from its cut end, then at the stroke's lowest (or highest) point, then
/// at the ink nearest the edge. A contact in the middle of a stroke is met
/// moving away from (or towards) the edge.
fn contacts(
    segs: &[PathSeg],
    cut: At,
    high: bool,
    ink: &[Vec<PathSeg>],
    edge: Point,
    leaving: bool,
    hand: Hand,
) -> Vec<Contact> {
    let Hand { pen, x_height } = hand;
    let mut out = Vec::new();
    let mut travel = travel_at(segs, cut);
    let here = point_at(segs, cut);
    if !leaving {
        // Arriving at a stroke that turns straight back the way the join
        // came (up to a stem's top, then down it) the pen turns at a
        // point: it arrives along its own way, not the stroke's.
        let onward = samples(segs, 24)
            .into_iter()
            .filter(|(at, _)| *at >= cut)
            .map(|(_, p)| p)
            .find(|p| (*p - here).hypot() > pen);
        let across = here - edge;
        if let Some(onward) = onward
            && (onward - here).dot(across) < 0.0
            && across.hypot() > 1e-9
        {
            travel = across.normalize();
        }
    }
    if travel.x > -0.3 {
        out.push(Contact {
            point: here,
            travel,
            carries_on: true,
        });
    }
    let away = |t: Vec2| if t.x < 0.0 { -t } else { t };
    if let Some((at, p)) = samples(segs, 24).into_iter().max_by(|a, b| {
        let (ya, yb) = (a.1.y, b.1.y);
        if high {
            ya.total_cmp(&yb)
        } else {
            yb.total_cmp(&ya)
        }
    }) {
        out.push(Contact {
            point: p,
            travel: away(travel_at(segs, at)),
            carries_on: false,
        });
    }
    if let Some((p, t)) = ink
        .iter()
        .flat_map(|s| s.iter())
        .map(|seg| {
            let near = seg.nearest(edge, 1e-3);
            let a = seg.eval((near.t - 0.002).max(0.0));
            let b = seg.eval((near.t + 0.002).min(1.0));
            (near.distance_sq, seg.eval(near.t), b - a)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p, d)| {
            (
                p,
                if d.hypot() > 1e-9 {
                    d.normalize()
                } else {
                    Vec2::new(1.0, 0.0)
                },
            )
        })
    {
        out.push(Contact {
            point: p,
            travel: away(t),
            carries_on: false,
        });
    }
    if !leaving {
        // Arriving, the pen moves into the letter: towards it from the edge.
        for c in &mut out {
            if !c.carries_on && c.travel.x < 0.0 {
                c.travel = -c.travel;
            }
        }
        // An ascender is not climbed: a join up to its top would run along
        // the stem it then comes down. A join from the high plug meets the
        // stem under the x-height; one from the low plug meets it low, as a
        // join into the middle of a stem looks like a crossbar (l as t).
        let top = x_height + pen / 2.0;
        out.retain(|c| c.point.y <= top);
        let from_high = edge.y > x_height / 2.0;
        let under = Point::new(edge.x, x_height - pen / 2.0);
        if from_high
            && let Some(p) = ink
                .iter()
                .flat_map(|s| s.iter())
                .map(|seg| {
                    let near = seg.nearest(under, 1e-3);
                    (near.distance_sq, seg.eval(near.t))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, p)| p)
        {
            let across = p - edge;
            if across.hypot() > 1e-9 {
                out.push(Contact {
                    point: p,
                    travel: across.normalize(),
                    carries_on: false,
                });
            }
        }
    }
    out
}

/// The curve a letter's stroke carries on along to reach the interface:
/// from the letter out to `point` (`leaving`) or from `point` in to the
/// letter, tangent to the pen's movement at the letter and to the
/// interface's direction at `point`. `reach` is how far the handles reach,
/// as a fraction of the distance.
fn tail_curve(
    contact: Contact,
    point: Point,
    tangent: Vec2,
    leaving: bool,
    reach: f64,
) -> CubicBez {
    let reach = (point - contact.point).hypot() * reach;
    // Where the pen turns back on itself (up a join, then down the stem it
    // meets) it turns at a point, as a hand does: the tail runs straight at
    // the contact instead of looping round to match the stroke.
    let across = if leaving {
        point - contact.point
    } else {
        contact.point - point
    };
    let across = if across.hypot() > 1e-9 {
        across.normalize()
    } else {
        tangent
    };
    let travel = if contact.travel.dot(across) < -0.1 {
        across
    } else {
        contact.travel
    };
    if leaving {
        CubicBez::new(
            contact.point,
            contact.point + travel * reach,
            point - tangent * reach,
            point,
        )
    } else {
        CubicBez::new(
            point,
            point + tangent * reach,
            contact.point - travel * reach,
            contact.point,
        )
    }
}

/// The handle reaches that a tail is tried with.
const REACHES: [f64; 2] = [0.3, 0.5];

/// One way a letter can meet the interface on one side: the tail, where it
/// meets the letter, and which stroke it carries on (or meets in the middle).
#[derive(Debug, Clone)]
struct Way {
    curve: CubicBez,
    contact: Contact,
    stroke: usize,
    /// Where the stroke is cut for a way that carries it on: the tail
    /// replaces the rest of the stroke beyond.
    cut: At,
    /// The join reaches the letter at the lead-in's own end, so the whole
    /// lead-in is dropped (the bridge into a stem or a bowl).
    drop_lead: bool,
}

/// Everything about one letter that the joins are tuned with, in its own units.
struct Letter {
    name: String,
    advance: f64,
    drawing: Drawing,
    ends: Ends,
    /// Its writing strokes, with the hooks that the joins replace cut off,
    /// ready for the measure.
    measured: std::sync::Arc<Ink>,
    /// The ink's left and right extent in the x-height band.
    left: f64,
    right: f64,
    /// The width that the pen draws its first and last strokes with.
    first_width: f64,
    last_width: f64,
    /// The ways out, and the ways in from the low, the middle and the high
    /// interface.
    exits: Vec<Way>,
    entries: [Vec<Way>; 3],
}

/// Whether a letter is drawn to join. Its first stroke starts at a plug at
/// the left edge and its last ends at one at the right, each running the
/// style's way, as the cursive templates' letters do. Such a letter needs
/// no forms for its own height: it joins as itself, and only an entry from
/// another height gets a form. `Some((enters, leaves))` gives the heights,
/// read by [`ends_of`], of the ends that sit on the plugs.
pub fn drawn_to_join(font: &Font, style: &JoinStyle, glyph: &Glyph) -> Option<(Level, Level)> {
    drawn_to_join_mid(font, style, glyph, mid_in_use(font))
}

/// [`drawn_to_join`], given whether the font joins at the middle (`mid`,
/// [`mid_in_use`]). A run asks it for every letter, and working that out
/// from the font means reading every letter.
fn drawn_to_join_mid(
    font: &Font,
    style: &JoinStyle,
    glyph: &Glyph,
    mid: bool,
) -> Option<(Level, Level)> {
    if !joins_in(font, glyph) || built_on_letter(font, glyph) {
        return None;
    }
    let d = drawing(font, glyph).ok()??;
    let e = ends_of(font, &d, mid).ok()?;
    let first_segs = segments(&d.strokes[e.first].skeleton.to_bezpath().ok()?);
    let last_segs = segments(&d.strokes[e.last].skeleton.to_bezpath().ok()?);
    let pen = d.pen_width;
    let on_plug = |segs: &[PathSeg], at: At, x: f64, leaving: bool| {
        Level::ALL.into_iter().any(|lv| {
            let plug = Point::new(x, style.height(lv));
            at_plug(segs, at, plug, style.direction(lv), pen, leaving).is_some()
        })
    };
    if !on_plug(&first_segs, (0, 0.0), 0.0, false) {
        return None;
    }
    let end = (last_segs.len().checked_sub(1)?, 1.0);
    // An exit whose reach `font join connect` lengthened ends past the plug,
    // its last segment running through it: it still plugs in.
    let exit_ok = on_plug(&last_segs, end, glyph.advance, true)
        || Level::ALL.into_iter().any(|lv| {
            let plug = Point::new(glyph.advance, style.height(lv));
            last_segment_passes_plug(&last_segs, plug, pen)
        });
    if !exit_ok {
        return None;
    }
    Some((e.enters, e.leaves))
}

/// Whether a stroke's last segment runs through `plug` (within half a pen):
/// an exit lengthened past the plug still meets its neighbour there.
fn last_segment_passes_plug(segs: &[PathSeg], plug: Point, pen: f64) -> bool {
    let Some(last) = segs.last() else {
        return false;
    };
    (0..=24).any(|k| (last.eval(k as f64 / 24.0) - plug).hypot() < pen * 0.4)
}

/// A letter's two ends as drawn, before any join touches them: where its
/// pen starts (the first writing stroke's first point, and the way the pen
/// moves there) and where it stops. `None` for an end on a closed stroke:
/// a ring has no end that a join could carry on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DrawnEnds {
    pub start: Option<(Point, Vec2)>,
    pub end: Option<(Point, Vec2)>,
}

/// The letters that `font join on` draws joins for from their own strokes:
/// the lowercase letters that join, except those built on another letter
/// (an `é` joins as its `e` does).
pub(crate) fn own_joining_letters(font: &Font) -> impl Iterator<Item = &Glyph> {
    font.ordered_glyphs()
        .filter(|g| joins(g) && !built_on_letter(font, g))
}

/// A joining letter's [`DrawnEnds`], or `None` when it has no strokes to
/// join from.
pub(crate) fn drawn_ends(font: &Font, glyph: &Glyph) -> Option<DrawnEnds> {
    let d = drawing(font, glyph).ok()??;
    let first = *d.writing.first()?;
    let last = *d.writing.last()?;
    let end_of = |i: usize, at_end: bool| -> Option<(Point, Vec2)> {
        let path = d.strokes[i].skeleton.to_bezpath().ok()?;
        let mut first_path = Vec::new();
        for (k, el) in path.elements().iter().enumerate() {
            if k > 0 && matches!(el, kurbo::PathEl::MoveTo(_)) {
                break;
            }
            first_path.push(*el);
        }
        if first_path
            .iter()
            .any(|e| matches!(e, kurbo::PathEl::ClosePath))
        {
            return None;
        }
        let segs = segments(&path);
        if segs.is_empty() {
            return None;
        }
        let at = if at_end {
            (segs.len() - 1, 1.0)
        } else {
            (0, 0.0)
        };
        Some((point_at(&segs, at), travel_at(&segs, at)))
    };
    Some(DrawnEnds {
        start: end_of(first, false),
        end: end_of(last, true),
    })
}

/// Whether a letter's spacing comes from its joins. In a joined font, such
/// a letter is drawn to join and joins as itself, its strokes ending on the
/// plugs at both edges. Spacing such a letter moves its body, and stretches
/// or trims the stroke that enters it and the one that leaves it. So their
/// ends stay on the plugs of the new edges (see [`body_of`] and
/// [`respaced_by_joins`]).
pub fn spaced_by_joins(font: &Font, glyph: &Glyph) -> bool {
    joins_of(font, glyph).is_some()
}

/// Where a letter drawn to join is joined: the stroke that it is entered by
/// and the one that it leaves by (the same stroke for a letter written in
/// one), and at which heights.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JoinEnds {
    first: usize,
    last: usize,
    enters: Level,
    leaves: Level,
}

/// A letter drawn to join in a joined font: it carries its `entry` or
/// `exit` anchor, and its first stroke starts and its last ends on plugs.
pub(crate) fn joins_of(font: &Font, glyph: &Glyph) -> Option<JoinEnds> {
    if JoinForm::of_glyph(glyph).is_some()
        || !glyph
            .anchors
            .iter()
            .any(|a| a.name == ENTRY || a.name == EXIT)
    {
        return None;
    }
    let (enters, leaves) = drawn_to_join(font, &join_style(font), glyph)?;
    let d = drawing(font, glyph).ok()??;
    Some(JoinEnds {
        first: *d.writing.first()?,
        last: *d.writing.last()?,
        enters,
        leaves,
    })
}

/// A letter drawn to join, without its joins. The segment that its first
/// stroke starts with, and the one that its last stroke ends with, are the
/// joins. They reach the edges whatever the spacing, so what is spaced is
/// the rest. Its outline is drawn again from what is left. `None` for any
/// other glyph, and for a letter that is nothing but its joins.
pub(crate) fn body_of(font: &Font, glyph: &Glyph) -> Result<Option<Glyph>> {
    match joins_of(font, glyph) {
        Some(j) => body_with(font, glyph, j),
        None => Ok(None),
    }
}

/// The white beside `glyph`'s body in `font`, with its joins read where
/// `like`'s joins are in `like_font`. This reads a style's copy of a letter
/// that the family draws to join the family's way, even where the style's
/// copy has come off its plugs. `None` when `like` is not drawn to join, or
/// the two are not drawn with the same strokes.
pub(crate) fn body_sidebearings_like(
    font: &Font,
    glyph: &Glyph,
    like_font: &Font,
    like: &Glyph,
) -> Result<Option<(f64, f64)>> {
    let Some(j) = joins_of(like_font, like) else {
        return Ok(None);
    };
    let same_strokes = glyph.strokes.len() == like.strokes.len()
        && glyph
            .strokes
            .iter()
            .zip(&like.strokes)
            .all(|(a, b)| a.id == b.id);
    if !same_strokes {
        return Ok(None);
    }
    match body_with(font, glyph, j)? {
        Some(body) => body.sidebearings(),
        None => Ok(None),
    }
}

fn body_with(font: &Font, glyph: &Glyph, j: JoinEnds) -> Result<Option<Glyph>> {
    let mut body = glyph.clone();
    let mut kept: Vec<Option<Vec<kurbo::PathEl>>> = Vec::new();
    for (i, s) in body.strokes.iter().enumerate() {
        // A stroke that a flourish reshaped (a longer bar) counts as it was.
        let plain = crate::flourish::plain_stroke(s)?;
        let s = plain.as_ref().unwrap_or(s);
        let mut els = Some(s.skeleton.to_bezpath()?.elements().to_vec());
        if i == j.first {
            els = els.and_then(|e| without_first_segment(&e));
        }
        if i == j.last {
            els = els.and_then(|e| without_last_segment(&e));
        }
        kept.push(els);
    }
    // A stroke that is a flourish is no part of the body: it hangs over the
    // letters beside its letter, and takes no room.
    let strokes: Vec<Stroke> = body
        .strokes
        .iter()
        .zip(kept)
        .filter(|(s, _)| s.role != StrokeRole::Flourish)
        .filter_map(|(s, els)| {
            els.map(|els| Stroke {
                skeleton: SvgPath::from_bezpath(&BezPath::from_vec(els)),
                ..s.clone()
            })
        })
        .collect();
    if strokes.is_empty() {
        return Ok(None);
    }
    body.strokes = strokes;
    body.outline = crate::expand::expand_in(font, &body, &crate::expand::ExpandOptions::default())?;
    Ok(Some(body))
}

/// The path without its first segment; `None` when nothing is left.
fn without_first_segment(els: &[kurbo::PathEl]) -> Option<Vec<kurbo::PathEl>> {
    use kurbo::PathEl;
    let start = els.get(1)?.end_point()?;
    let rest = &els[2..];
    if !rest
        .iter()
        .take_while(|e| !matches!(e, PathEl::MoveTo(_)))
        .any(|e| !matches!(e, PathEl::ClosePath))
    {
        return None;
    }
    let mut out = vec![PathEl::MoveTo(start)];
    out.extend_from_slice(rest);
    Some(out)
}

/// The path without its last segment; `None` when nothing is left. A ring
/// has no end to take off.
fn without_last_segment(els: &[kurbo::PathEl]) -> Option<Vec<kurbo::PathEl>> {
    use kurbo::PathEl;
    if els.iter().any(|e| matches!(e, PathEl::ClosePath)) {
        return Some(els.to_vec());
    }
    let k = els.len().checked_sub(1)?;
    let out = els[..k].to_vec();
    matches!(
        out.last(),
        Some(PathEl::LineTo(_) | PathEl::QuadTo(..) | PathEl::CurveTo(..))
    )
    .then_some(out)
}

/// The white beside a letter drawn to join, as spacing reads it: beside its
/// body ([`body_of`]), with the joins spanning it. `None` for any other glyph.
pub(crate) fn body_sidebearings(font: &Font, glyph: &Glyph) -> Result<Option<(f64, f64)>> {
    match body_of(font, glyph)? {
        Some(body) => body.sidebearings(),
        None => Ok(None),
    }
}

/// A letter drawn to join, spaced to `left` and `right` beside its body
/// (`None` keeps that side). The body slides. The stroke that enters it and
/// the one that leaves it stretch or trim, so that their ends sit on the
/// plugs of the new edges, at the plug's height and angle. Its outline is
/// drawn again. `None` for a glyph that is not drawn to join; such a glyph
/// is spaced by its ink, as every other glyph is.
pub(crate) fn respaced_by_joins(
    font: &Font,
    glyph: &Glyph,
    left: Option<f64>,
    right: Option<f64>,
) -> Result<Option<Glyph>> {
    let Some(j) = joins_of(font, glyph) else {
        return Ok(None);
    };
    let Some((current_left, current_right)) = body_sidebearings(font, glyph)? else {
        return Ok(None);
    };
    let new_left = left.unwrap_or(current_left);
    let new_right = right.unwrap_or(current_right);
    let body = glyph.advance - current_left - current_right;
    let mut g = glyph.clone();
    g.shift_x(new_left - current_left)?;
    g.advance = new_left + body + new_right;
    let style = join_style(font);
    let entry = (
        Point::new(0.0, style.height(j.enters)),
        style.direction(j.enters),
    );
    let exit = (
        Point::new(g.advance, style.height(j.leaves)),
        style.direction(j.leaves),
    );
    for (i, stroke) in g.strokes.iter_mut().enumerate() {
        if i != j.first && i != j.last {
            continue;
        }
        let mut els = stroke.skeleton.to_bezpath()?.elements().to_vec();
        if i == j.first {
            start_on_plug(&mut els, entry.0, entry.1);
        }
        if i == j.last {
            end_on_plug(&mut els, exit.0, exit.1);
        }
        stroke.skeleton = SvgPath::from_bezpath(&BezPath::from_vec(els));
    }
    g.outline = crate::expand::expand_in(font, &g, &crate::expand::ExpandOptions::default())?;
    Ok(Some(g))
}

/// The segment that a drawing element draws from `from`.
fn seg_of(from: Point, el: &kurbo::PathEl) -> Option<PathSeg> {
    use kurbo::PathEl;
    Some(match *el {
        PathEl::LineTo(p) => PathSeg::Line(kurbo::Line::new(from, p)),
        PathEl::QuadTo(c, p) => PathSeg::Quad(kurbo::QuadBez::new(from, c, p)),
        PathEl::CurveTo(a, b, p) => PathSeg::Cubic(CubicBez::new(from, a, b, p)),
        _ => return None,
    })
}

/// A segment as a cubic: a line or a quadratic drawn exactly as one.
fn cubic_of(seg: PathSeg) -> CubicBez {
    match seg {
        PathSeg::Line(l) => CubicBez::new(
            l.p0,
            l.p0.lerp(l.p1, 1.0 / 3.0),
            l.p0.lerp(l.p1, 2.0 / 3.0),
            l.p1,
        ),
        PathSeg::Quad(q) => q.raise(),
        PathSeg::Cubic(c) => c,
    }
}

/// How sharply a cubic bends at its start and at its end, signed.
fn end_curvatures(c: &CubicBez) -> (f64, f64) {
    use kurbo::ParamCurveDeriv;
    let d1 = c.deriv();
    let d2 = d1.deriv();
    let at = |t: f64| {
        let v = d1.eval(t).to_vec2();
        let w = d2.eval(t).to_vec2();
        let speed = v.hypot();
        if speed < 1e-9 {
            0.0
        } else {
            v.cross(w) / speed.powi(3)
        }
    };
    (at(0.0), at(1.0))
}

/// The way a cubic leaves its start and arrives at its end.
fn end_tangents(c: &CubicBez) -> Option<(Vec2, Vec2)> {
    let start = [c.p1, c.p2, c.p3]
        .into_iter()
        .map(|p| p - c.p0)
        .find(|v| v.hypot() > 1e-9)?;
    let end = [c.p2, c.p1, c.p0]
        .into_iter()
        .map(|p| c.p3 - p)
        .find(|v| v.hypot() > 1e-9)?;
    Some((start.normalize(), end.normalize()))
}

/// The cubic from `p0` to `p3` that leaves along `t0` and arrives along
/// `t1` (unit vectors), bending at each end as sharply as `k0` and `k1`
/// require. The reach of its two controls is solved from the two curvature
/// conditions by Newton's method, starting from `guess`. `None` when no
/// such cubic with both controls pointing the right way is found.
fn cubic_keeping_curvature(
    p0: Point,
    t0: Vec2,
    k0: f64,
    p3: Point,
    t1: Vec2,
    k1: f64,
    guess: (f64, f64),
) -> Option<CubicBez> {
    let d = p3 - p0;
    let span = d.hypot();
    if span < 1e-9 {
        return None;
    }
    let c01 = t0.cross(t1);
    let (t0d, t1d) = (t0.cross(d), t1.cross(d));
    // 1.5 k0 a² = t0×d − b (t0×t1); 1.5 k1 b² = −a (t0×t1) − t1×d.
    let residual = |a: f64, b: f64| {
        (
            1.5 * k0 * a * a - t0d + b * c01,
            1.5 * k1 * b * b + a * c01 + t1d,
        )
    };
    let (mut a, mut b) = guess;
    for _ in 0..60 {
        let (f, g) = residual(a, b);
        if f.abs().max(g.abs()) < 1e-9 * span.max(1.0) {
            break;
        }
        let (fa, fb, ga, gb) = (3.0 * k0 * a, c01, c01, 3.0 * k1 * b);
        let det = fa * gb - fb * ga;
        if det.abs() < 1e-12 {
            return None;
        }
        a -= (f * gb - fb * g) / det;
        b -= (fa * g - f * ga) / det;
    }
    let (f, g) = residual(a, b);
    let solved = f.abs().max(g.abs()) < 1e-6 * span.max(1.0);
    (solved && a > 0.0 && b > 0.0 && a < 2.0 * span && b < 2.0 * span)
        .then(|| CubicBez::new(p0, p0 + t0 * a, p3 - t1 * b, p3))
}

/// `c` with its start moved to `start` and leaving along `t0`, or its end
/// moved to `end` and arriving along `t1`, bending at both ends as it did,
/// so the stroke runs on into the rest of the letter as it was drawn and
/// meets the join as it did. When no cubic bends that way, the controls
/// keep their reach and only turn.
fn refit_end(c: CubicBez, start: Option<(Point, Vec2)>, end: Option<(Point, Vec2)>) -> CubicBez {
    let Some((s0, s1)) = end_tangents(&c) else {
        return c;
    };
    let (k0, k1) = end_curvatures(&c);
    let (p0, t0) = start.unwrap_or((c.p0, s0));
    let (p3, t1) = end.unwrap_or((c.p3, s1));
    let reach = ((c.p1 - c.p0).hypot(), (c.p3 - c.p2).hypot());
    let guess = (
        if reach.0 > 1e-9 {
            reach.0
        } else {
            (p3 - p0).hypot() / 3.0
        },
        if reach.1 > 1e-9 {
            reach.1
        } else {
            (p3 - p0).hypot() / 3.0
        },
    );
    cubic_keeping_curvature(p0, t0, k0, p3, t1, k1, guess)
        .unwrap_or_else(|| CubicBez::new(p0, p0 + t0 * guess.0, p3 - t1 * guess.1, p3))
}

/// Put a stroke's start on the plug at `plug`, leaving along `dir`. The
/// segment that it starts with is stretched out to the edge or trimmed back
/// to it, bending as it did at both its ends. So the start lands on the
/// plug at the plug's angle, and the stroke runs on as drawn.
fn start_on_plug(els: &mut [kurbo::PathEl], plug: Point, dir: Vec2) {
    use kurbo::PathEl;
    let Some(PathEl::MoveTo(from)) = els.first().copied() else {
        return;
    };
    let Some(seg) = els.get(1).and_then(|e| seg_of(from, e)) else {
        return;
    };
    let c = refit_end(cubic_of(seg), Some((plug, dir)), None);
    els[0] = PathEl::MoveTo(plug);
    els[1] = PathEl::CurveTo(c.p1, c.p2, c.p3);
}

/// Put a stroke's end on the plug at `plug`, arriving along `dir`: the
/// mirror of [`start_on_plug`] at the right edge. A ring has no end.
fn end_on_plug(els: &mut [kurbo::PathEl], plug: Point, dir: Vec2) {
    use kurbo::PathEl;
    if els.iter().any(|e| matches!(e, PathEl::ClosePath)) || els.len() < 2 {
        return;
    }
    let k = els.len() - 1;
    let Some(before) = els[..k].iter().rev().find_map(PathEl::end_point) else {
        return;
    };
    let Some(seg) = seg_of(before, &els[k]) else {
        return;
    };
    let c = refit_end(cubic_of(seg), None, Some((plug, dir)));
    els[k] = PathEl::CurveTo(c.p1, c.p2, c.p3);
}

/// Whether a letter of the font's own leaves at the middle: the letters that
/// the script is drawn with, not an added alternate or an accented build.
fn base_letter_leaves_mid(font: &Font) -> bool {
    font.ordered_glyphs().filter(|g| joins(g)).any(|g| {
        drawing(font, g)
            .ok()
            .flatten()
            .and_then(|d| ends_of(font, &d, true).ok())
            .is_some_and(|e| e.leaves == Level::Mid)
    })
}

/// Whether the font joins at the middle: its style keeps a middle
/// interface, or the font's own letters call for one (a letter leaves at
/// the middle, as the Cyrillic `о`, `б`, `в`, `ю` do). A font whose letters
/// all leave low or high keeps none, and draws the forms that it always did.
fn mid_in_use(font: &Font) -> bool {
    match font.join_style {
        Some(s) if s.has_mid() => true,
        _ => {
            if let Some(known) = MID_KNOWN.with(|k| k.get())
                && std::ptr::eq(known.0, font)
            {
                return known.1;
            }
            base_letter_leaves_mid(font)
        }
    }
}

thread_local! {
    /// The font that [`with_mid_known`] read once, and whether it joins at
    /// the middle. Otherwise a pass that reads every letter (a review
    /// measuring each joined letter's body) would read the whole font again
    /// for each letter.
    static MID_KNOWN: std::cell::Cell<Option<(*const Font, bool)>> =
        const { std::cell::Cell::new(None) };
}

/// Run `f` with whether `font` joins at the middle ([`mid_in_use`]) read
/// once. Every question about `font` inside `f` (on this thread) uses that
/// reading instead of reading every letter again. `font` is borrowed for
/// the whole of `f`, so it can neither change nor give its place to
/// another font while the reading stands.
pub(crate) fn with_mid_known<T>(font: &Font, f: impl FnOnce() -> T) -> T {
    MidKnown::of(font).within(f)
}

/// Whether a font joins at the middle, read once, to stand on each thread
/// of a batch that works side by side (see [`with_mid_known`]).
#[derive(Clone, Copy)]
pub(crate) struct MidKnown<'a> {
    font: &'a Font,
    mid: bool,
}

impl<'a> MidKnown<'a> {
    /// Read whether `font` joins at the middle ([`mid_in_use`]).
    pub(crate) fn of(font: &'a Font) -> MidKnown<'a> {
        MidKnown {
            font,
            mid: mid_in_use(font),
        }
    }

    /// Whether the font joins at the middle, as read.
    pub(crate) fn joins_at_middle(self) -> bool {
        self.mid
    }

    /// Run `f` with this reading standing for every question about the
    /// font inside `f` on this thread.
    pub(crate) fn within<T>(self, f: impl FnOnce() -> T) -> T {
        let was = MID_KNOWN.with(|k| k.replace(Some((self.font as *const Font, self.mid))));
        struct Restore(Option<(*const Font, bool)>);
        impl Drop for Restore {
            fn drop(&mut self) {
                MID_KNOWN.with(|k| k.set(self.0));
            }
        }
        let _restore = Restore(was);
        f()
    }
}

/// The entry heights a letter's forms are drawn for: the low and the high
/// one always, and the middle one only while the font joins at the middle.
fn levels_in_use(font: &Font) -> Vec<Level> {
    let mut levels = vec![Level::Low, Level::High];
    if mid_in_use(font) {
        levels.push(Level::Mid);
    }
    levels.sort();
    levels
}

/// Every form that a letter takes that is entered from `levels` and leaves
/// or not, with the form that only leaves first.
fn entered_forms(levels: &[Level]) -> Vec<JoinForm> {
    std::iter::once(JoinForm::new(None, true))
        .chain(
            levels
                .iter()
                .flat_map(|lv| [JoinForm::entered(*lv, true), JoinForm::entered(*lv, false)]),
        )
        .collect()
}

/// The forms that a letter drawn to join takes: the ones entered from the
/// heights that it does not start at.
fn drawn_forms(enters: Level, levels: &[Level]) -> Vec<JoinForm> {
    levels
        .iter()
        .filter(|lv| **lv != enters)
        .flat_map(|lv| [JoinForm::entered(*lv, true), JoinForm::entered(*lv, false)])
        .collect()
}

/// Whether a join may round the ends of a letter drawn to join, so that its
/// ink stays on the plugs (see `round_exit_end` and `keep_entry_ink`).
///
/// A letter drawn to join is both the person's drawing and its own joined
/// form. A join run (`font join on`, `font join on --glyph`, a letter set
/// to join) is a change that the person asks for, recorded with its own
/// undo. So it may round a flat-cut end that the ink falls short of. A
/// change to the pen, the lines or the join style makes the same run and
/// records it with the change ([`sweep_joins`]), so it may round such an
/// end too. The follow of an edit to one letter (a skeleton set, an advance
/// moved) only places the letter's anchors anew. It keeps the ends that the
/// person drew. So an edit that leaves the strokes as they are leaves the
/// letter as it is. And its undo has nothing of the letter's to put back
/// that the edit did not record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LetterEnds {
    /// A join run: a flat-cut end that the ink falls short of is rounded.
    KeepInk,
    /// The follow of an edit: the letter keeps the ends that it is drawn with.
    AsDrawn,
}

/// A letter drawn to join as it joins: itself, with the `entry` and `exit`
/// anchors where its ends sit on the plugs.
fn drawn_letter(
    font: &Font,
    style: &JoinStyle,
    glyph: &Glyph,
    enters: Level,
    leaves: Level,
    ends: LetterEnds,
) -> Result<Glyph> {
    let slant = font.metrics.slant();
    let anchor = |name: &str, p: Point| {
        let p = slant * p;
        Anchor {
            name: name.to_owned(),
            x: p.x,
            y: p.y,
        }
    };
    let mut g = glyph.clone();
    // The exit reach (`font join connect`) is a join parameter, not part of
    // the letter's shape: a letter drawn to join is lengthened by it, and a
    // flat-cut exit end is rounded so the upstroke's ink is kept.
    let plug = Point::new(glyph.advance, style.height(leaves));
    // A flat-cut exit end is rounded so a pointed pen's upstroke keeps its
    // ink and the exit reaches the plug (see `round_exit_end`), by a join
    // run only (see [`LetterEnds`]).
    if ends == LetterEnds::KeepInk {
        round_exit_end(&mut g.strokes, plug);
    }
    let reach = font.exit_reaches.get(&glyph.name).copied().unwrap_or(0.0);
    if reach > 0.0 {
        let _ = extend_exit_reach(&mut g.strokes, reach, plug);
    }
    g.anchors.retain(|a| a.name != ENTRY && a.name != EXIT);
    g.anchors
        .push(anchor(ENTRY, Point::new(0.0, style.height(enters))));
    // Its entry keeps its ink on the plug (see `keep_entry_ink`), by a
    // join run only.
    if ends == LetterEnds::KeepInk {
        keep_entry_ink(font, &mut g, Point::new(0.0, style.height(enters)))?;
    }
    // The `exit` sits on the plug or on the ink, whichever is further left.
    // The plug is where the exit stroke is drawn to leave, so a neighbour
    // meets there and the two strokes run on as one. But the pen's flat cut
    // can leave the ink short of the plug. The anchor then drops onto the
    // ink, so that the neighbour's entry meets ink and not empty space. A
    // round cap past the plug keeps the plug, because the join runs along
    // the plug's centreline. The layout sets neighbours by this anchor (see
    // `layout`).
    let plug_x = (slant * Point::new(glyph.advance, style.height(leaves))).x;
    let exit_x = form_outline(font, &g)
        .ok()
        .and_then(|o| ink_max_x(&o))
        .map_or(plug_x, |ink| plug_x.min(ink));
    g.anchors.push(Anchor {
        name: EXIT.to_owned(),
        x: exit_x,
        y: style.height(leaves),
    });
    redraw_if_paced(font, &mut g)?;
    Ok(g)
}

/// Draw `glyph` again once its anchors are final, when its pen slows. Such
/// a pen runs on through the plugs that its `entry` and `exit` anchors mark
/// (see `expand`). So the outline drawn before they moved is not the one
/// that its strokes draw now. Any other pen draws the same with any
/// anchors, and the outline is left as it is.
fn redraw_if_paced(font: &Font, glyph: &mut Glyph) -> Result<()> {
    if glyph.pen_under(&font.style_of(glyph).pen).speed > 0.0 && !glyph.baked {
        glyph.outline =
            crate::expand::expand_in(font, glyph, &crate::expand::ExpandOptions::default())?;
    }
    Ok(())
}

/// Carry a letter's own strokes to the entry plug that it is entered at, when the
/// drawing begins short of it (a middle-height letter drawn to the low plug).
/// A low or high letter already begins on its plug and is left byte-identical.
fn carry_entry(
    style: &JoinStyle,
    l: &Letter,
    choice: Choice,
    strokes: &mut Vec<Stroke>,
) -> Result<()> {
    let level = l.ends.enters;
    let Some(way) = l.entries[level.index()].get(choice.entry[level.index()]) else {
        return Ok(());
    };
    let first_segs = segments(&strokes[way.stroke].skeleton.to_bezpath()?);
    let plug = Point::new(0.0, style.height(level));
    if at_plug(
        &first_segs,
        (0, 0.0),
        plug,
        style.direction(level),
        l.drawing.pen_width,
        false,
    )
    .is_some()
    {
        return Ok(());
    }
    if way.contact.carries_on {
        let path = strokes[way.stroke].skeleton.to_bezpath()?;
        let mut joined = vec![PathSeg::Cubic(way.curve)];
        joined.extend(cut_start(&segments(&path), way.cut));
        strokes[way.stroke].skeleton = SvgPath::from_bezpath(&path_of(&joined));
        strokes[way.stroke].start = Some(Terminal::Butt);
    } else {
        let like = strokes[way.stroke].clone();
        strokes.insert(0, join_stroke("join-in", &like, way.curve));
    }
    Ok(())
}

/// Carry a letter's own strokes to the exit plug that it leaves at, when the
/// drawing ends short of it (a middle-height letter drawn to the low plug).
/// A low or high letter already ends on its plug and is left byte-identical.
fn carry_exit(
    style: &JoinStyle,
    l: &Letter,
    choice: Choice,
    advance: f64,
    strokes: &mut Vec<Stroke>,
) -> Result<()> {
    let Some(way) = l.exits.get(choice.exit) else {
        return Ok(());
    };
    let last_segs = segments(&strokes[way.stroke].skeleton.to_bezpath()?);
    let end = (last_segs.len().saturating_sub(1), 1.0);
    let plug = Point::new(advance, style.height(l.ends.leaves));
    if at_plug(
        &last_segs,
        end,
        plug,
        style.direction(l.ends.leaves),
        l.drawing.pen_width,
        true,
    )
    .is_some()
    {
        return Ok(());
    }
    if way.contact.carries_on {
        let path = strokes[way.stroke].skeleton.to_bezpath()?;
        let mut kept = cut_end(&segments(&path), way.cut);
        kept.push(PathSeg::Cubic(way.curve));
        strokes[way.stroke].skeleton = SvgPath::from_bezpath(&path_of(&kept));
        strokes[way.stroke].end = Some(Terminal::Butt);
    } else {
        let like = strokes[way.stroke].clone();
        strokes.push(join_stroke("join-out", &like, way.curve));
    }
    Ok(())
}

fn x_height_of(font: &Font) -> f64 {
    font.metrics.x_height
}

/// A stroke end that already sits at the plug, running the style's way:
/// the end itself as a contact that carries on, else `None`. `leaving` for
/// the end of a last stroke, else the start of a first.
fn at_plug(
    segs: &[PathSeg],
    at: At,
    plug: Point,
    dir: Vec2,
    pen: f64,
    leaving: bool,
) -> Option<Contact> {
    if segs.is_empty() {
        return None;
    }
    let p = point_at(segs, at);
    let travel = travel_at(segs, at);
    let close = (p - plug).hypot() < pen * 0.4;
    let along = travel.dot(dir) > 15f64.to_radians().cos();
    (close && along)
        .then_some(Contact {
            point: p,
            travel,
            carries_on: true,
        })
        .filter(|_| leaving || at == (0, 0.0))
}

/// Where a lead-in first rises through height `y`, walking the stroke from
/// `from` up to the top that it climbs to. This is the place where a join
/// coming in at that height meets it and runs on up it. `None` when the
/// stroke does not climb through `y` before it turns, or crosses it moving
/// leftwards.
fn rising_through(segs: &[PathSeg], from: At, y: f64, x_height: f64) -> Option<At> {
    let top = lead_in_top(segs, x_height).unwrap_or((segs.len().saturating_sub(1), 1.0));
    let points: Vec<(At, Point)> = samples(segs, 24)
        .into_iter()
        .filter(|(at, _)| *at >= from && *at <= top)
        .collect();
    let (a, b) = points
        .windows(2)
        .map(|w| (w[0], w[1]))
        .find(|(a, b)| a.1.y < y && b.1.y >= y)?;
    // Refine within the segment the crossing falls in.
    let seg = b.0.0;
    let (mut lo, mut hi) = if a.0.0 == seg {
        (a.0.1, b.0.1)
    } else {
        (0.0, b.0.1)
    };
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if segs[seg].eval(mid).y < y {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let at = (seg, hi);
    (travel_at(segs, at).x > -0.3).then_some(at)
}

/// The top that a lead-in climbs to: walking the first stroke from its start,
/// the first point where it stops rising, once it has risen past the
/// middle of the x-height. `None` when it never does.
fn lead_in_top(segs: &[PathSeg], x_height: f64) -> Option<At> {
    let points = samples(segs, 24);
    let mut best: Option<(At, f64)> = None;
    for (at, p) in points {
        match best {
            Some((_, y)) if p.y < y - 1.0 => {
                return best.filter(|b| b.1 > x_height / 2.0).map(|b| b.0);
            }
            Some((_, y)) if p.y <= y => {}
            _ => best = Some((at, p.y)),
        }
    }
    None
}

/// The loop that a high entry draws over a low-entered letter: from the
/// plug, over the top that the lead-in climbs to, flowing down into the
/// letter along the way that it runs on there. `None` when the lead-in
/// meets no ink to flow into. Also `None` when the loop would run through
/// ink that it does not flow into (a crossbar under a tall stem, a flag at
/// the plug); then the letter's own ways stand.
fn bridge_way(
    d: &Drawing,
    e: &Ends,
    point: Point,
    dir: Vec2,
    pen: f64,
) -> Result<Option<(CubicBez, Contact)>> {
    let first = segments(&d.strokes[e.first].skeleton.to_bezpath()?);
    let Some(top) = first.last().map(|s| s.end()) else {
        return Ok(None);
    };
    // A first stroke that climbs to its top and then runs back down it (i,
    // r, v, и, ю, щ's stem, drawn in one stroke up from the low plug and
    // down again) is the letter's body, not a lead-in to bridge over: the
    // bridge would drop the body, so the letter's own ways stand instead.
    let peak = samples(&first, 24)
        .into_iter()
        .map(|(_, p)| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    if top.y < peak - pen {
        return Ok(None);
    }
    // The letter's own ink, stroke by stroke, without the lead-in.
    let mut strokes: Vec<Vec<PathSeg>> = Vec::new();
    for (i, s) in d.strokes.iter().enumerate() {
        if i != e.first {
            strokes.push(segments(&s.skeleton.to_bezpath()?));
        }
    }
    // The segment that begins where the lead-in ends (the stem that
    // descends from the top, or the bowl that sweeps on from its left
    // side), and the stroke that it lies on. The join flows into it along
    // the way that the body leaves that start, so the two run on as one
    // stroke. The body's chord would swing with a curved first segment (e's
    // bowl leaves its start up-right but ends down-left). That would turn
    // the join back against the body at the seam.
    let mut nearest: Option<(f64, usize, usize)> = None;
    for (si, segs) in strokes.iter().enumerate() {
        for (ki, seg) in segs.iter().enumerate() {
            let d2 = (seg.start() - top).hypot2();
            if nearest.is_none_or(|(b, _, _)| d2 < b) {
                nearest = Some((d2, si, ki));
            }
        }
    }
    let Some((distance2, si, ki)) = nearest else {
        return Ok(None);
    };
    if distance2.sqrt() > pen {
        return Ok(None);
    }
    let onward = travel_at(&strokes[si], (ki, 0.0));
    let curve = bridge_curve(point, dir, top, onward, pen);
    // A crossbar or flag lying across the join height would be run through
    // by the loop (t's bar, a flag at the plug): such a letter is entered
    // its own way. A stem, bowl or foot the loop flows into is not.
    let plug_y = point.y;
    for (i, segs) in strokes.iter().enumerate() {
        if i == si {
            continue;
        }
        for seg in segs {
            let run = seg.end() - seg.start();
            let across = run.x.abs() > run.y.abs() * 2.0;
            let at_plug = (seg.start().y - plug_y).abs() < pen * 1.5
                || (seg.end().y - plug_y).abs() < pen * 1.5;
            if across && at_plug {
                return Ok(None);
            }
        }
    }
    Ok(Some((
        curve,
        Contact {
            point: top,
            travel: onward,
            carries_on: false,
        },
    )))
}

/// The loop a high entry draws over a low-entered letter: it leaves the
/// plug along `dir`, arcs over `top`, and flows down into the letter along
/// `onward`. Its reach grows with how far sideways the pen travels, so a
/// long descent (into a foot at the baseline) stays a gentle downstroke
/// instead of swinging wide and crossing the letter.
fn bridge_curve(point: Point, dir: Vec2, top: Point, onward: Vec2, pen: f64) -> CubicBez {
    let side = (top.x - point.x).abs().max(pen);
    let reach = within(side * 0.6, pen * 0.75, pen * 2.5);
    CubicBez::new(point, point + dir * reach, top - onward * reach, top)
}

fn letter_of(font: &Font, style: &JoinStyle, name: &str) -> Result<Letter> {
    letter_of_mid(font, style, name, mid_in_use(font))
}

/// [`letter_of`], given whether the font joins at the middle (`mid`,
/// [`mid_in_use`]). A run reads every letter, and finding whether the font
/// joins at the middle means reading every letter, so a run works it out
/// once.
fn letter_of_mid(font: &Font, style: &JoinStyle, name: &str, mid: bool) -> Result<Letter> {
    let glyph = font.glyph(name)?;
    let Some(d) = drawing(font, glyph)? else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` has no strokes to join from"),
        )
        .with_detail("glyph", name)
        .with_hint("Draw its strokes, or run `glyph extract-strokes` on it, then join again."));
    };
    let mut e = ends_of(font, &d, mid)?;
    // A capital drawn to leave on the plug leaves as drawn: its hook into
    // the join is its way out, not a foot to cut off.
    if leads(glyph) {
        // A capital leaves on the low or the high interface; it is never
        // entered, so it never joins at the middle.
        let last_segs = segments(&d.strokes[e.last].skeleton.to_bezpath()?);
        if e.leaves == Level::Mid {
            let y = point_at(&last_segs, e.end).y;
            e.leaves = if (y - style.low).abs() <= (y - style.high).abs() {
                Level::Low
            } else {
                Level::High
            };
        }
        let end = (last_segs.len().saturating_sub(1), 1.0);
        let on_plug = [Level::Low, Level::High].into_iter().find(|&lv| {
            let plug = Point::new(glyph.advance, style.height(lv));
            at_plug(
                &last_segs,
                end,
                plug,
                style.direction(lv),
                d.pen_width,
                true,
            )
            .is_some()
        });
        if let Some(leaves) = on_plug {
            e.end = end;
            e.leaves = leaves;
        }
    }
    let mut ink: Vec<Vec<PathSeg>> = Vec::new();
    for &i in &d.writing {
        let mut segs = segments(&d.strokes[i].skeleton.to_bezpath()?);
        if i == e.last {
            segs = cut_end(&segs, e.end);
        }
        if i == e.first {
            let mut start = e.start;
            if e.first == e.last && start.0 == e.end.0 && e.end.1 > 1e-6 {
                start.1 = (start.1 / e.end.1).min(1.0);
            }
            if start.0 < segs.len() {
                segs = cut_start(&segs, start);
            }
        }
        ink.push(segs);
    }
    let (left, right) = band_extent(&ink, font.metrics.x_height);
    let style_of = font.style_of(glyph);
    let width_of = |i: usize| crate::expand::effective_pen(glyph, &d.strokes[i], style_of).width;
    let hand = Hand {
        pen: d.pen_width,
        x_height: font.metrics.x_height,
    };
    let original =
        |i: usize| -> Result<Vec<PathSeg>> { Ok(segments(&d.strokes[i].skeleton.to_bezpath()?)) };
    let last_segs = original(e.last)?;
    let first_segs = original(e.first)?;
    let pen = d.pen_width;
    let mut exits = Vec::new();
    {
        let dir = style.direction(e.leaves);
        let plug = Point::new(glyph.advance, style.height(e.leaves));
        let point = plug + dir * style.overlap;
        let last_end = (last_segs.len().saturating_sub(1), 1.0);
        if let Some(c) = at_plug(&last_segs, last_end, plug, dir, pen, true) {
            // The letter already leaves at the plug the style's way: it is
            // left as drawn, only run on past the edge by the overlap.
            exits.push(Way {
                curve: tail_curve(c, point, dir, true, 0.3),
                contact: c,
                stroke: e.last,
                cut: last_end,
                drop_lead: false,
            });
        } else {
            for c in contacts(
                &last_segs,
                e.end,
                e.leaves == Level::High,
                &ink,
                point,
                true,
                hand,
            ) {
                for reach in REACHES {
                    exits.push(Way {
                        curve: tail_curve(c, point, dir, true, reach),
                        contact: c,
                        stroke: e.last,
                        cut: e.end,
                        drop_lead: false,
                    });
                }
            }
        }
    }
    let mut entries: [Vec<Way>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for level in Level::ALL {
        let dir = style.direction(level);
        let plug = Point::new(0.0, style.height(level));
        let point = plug - dir * style.overlap;
        if let Some(c) = at_plug(&first_segs, (0, 0.0), plug, dir, pen, false) {
            entries[level.index()].push(Way {
                curve: tail_curve(c, point, dir, false, 0.3),
                contact: c,
                stroke: e.first,
                cut: (0, 0.0),
                drop_lead: false,
            });
            continue;
        }
        // A letter whose lead-in climbs from the low plug, entered at the
        // middle, is met where the lead-in rises through the middle. The
        // join runs into it there and on up it, as a hand carries one stroke
        // on. It does not loop over the letter's top and drop the lead-in
        // (a slash through h's loop, an s turned inside out).
        if level == Level::Mid
            && e.enters == Level::Low
            && let Some(at) = rising_through(&first_segs, e.start, plug.y, x_height_of(font))
        {
            let meet = point_at(&first_segs, at);
            // The lead-in may climb through the middle only after it has
            // crossed the stem (h, k: up from the foot, across the stem, on
            // into the loop). A join to it there would run across the stem as
            // a crossbar. So the join meets the stem instead, and the lead-in
            // is dropped up to where it leaves the stem.
            let lead = d.writing.iter().position(|&i| i == e.first);
            let others: Vec<PathSeg> = ink
                .iter()
                .enumerate()
                .filter(|(k, _)| Some(*k) != lead)
                .flat_map(|(_, s)| s.iter().copied())
                .collect();
            let nearest = |p: Point| {
                others
                    .iter()
                    .map(|seg| {
                        let near = seg.nearest(p, 1e-3);
                        (near.distance_sq, seg.eval(near.t))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            };
            let across = (0..=40)
                .map(|k| point.lerp(meet, f64::from(k) / 40.0))
                .filter(|p| (*p - meet).hypot() > pen)
                .find_map(|p| {
                    nearest(p)
                        .filter(|(d2, _)| d2.sqrt() < pen * 0.5)
                        .map(|(_, on)| on)
                });
            let c = match across {
                Some(on) => Contact {
                    point: on,
                    travel: (meet - point).normalize(),
                    carries_on: false,
                },
                None => Contact {
                    point: meet,
                    travel: travel_at(&first_segs, at),
                    carries_on: true,
                },
            };
            for reach in REACHES {
                entries[level.index()].push(Way {
                    curve: tail_curve(c, point, dir, false, reach),
                    contact: c,
                    stroke: e.first,
                    cut: if c.carries_on { at } else { e.start },
                    drop_lead: false,
                });
            }
            continue;
        }
        // A letter whose first stroke is a lead-in from the low side,
        // entered from a height above its own, drops the lead-in. The join
        // is a loop that arcs over the top that the lead-in climbs to, and
        // flows down the way that the letter runs on there. So a ring's high
        // exit runs on into the letter instead of doubling its stem. Where
        // the loop would run through the letter's own ink, its own ways stand.
        let above = level.index() > e.enters.index();
        let lead_top = if above {
            lead_in_top(&first_segs, x_height_of(font))
        } else {
            None
        };
        let cut = lead_top.unwrap_or(e.start);
        let ends = if above { Level::High } else { e.enters };
        if above {
            if let Some((curve, contact)) = bridge_way(&d, &e, point, dir, pen)? {
                entries[level.index()].push(Way {
                    curve,
                    contact,
                    stroke: e.first,
                    cut,
                    drop_lead: true,
                });
                continue;
            }
            // A lead-in that climbs straight to the stem's top and never
            // turns (`в`, whose first stroke runs to (120, 640)) gives no
            // top to bridge over, and the bridge's crossbar guard refuses
            // it. A high entry then meets the stem under the x-height, and
            // the lead-in is dropped. It does not dive to the lead-in's base
            // and climb back up it, which draws the V that cuts across the
            // bowl. Its ink is read without the lead-in, so the join lands on
            // the stem, not on the climbing lead-in beside it.
            if lead_top.is_none() {
                let lead = d.writing.iter().position(|&i| i == e.first);
                let without: Vec<Vec<PathSeg>> = ink
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| Some(*k) != lead)
                    .map(|(_, s)| s.clone())
                    .collect();
                // The lead-in is dropped, so the join meets the ink that
                // stays. A contact on the lead-in itself (its top) is empty
                // paper once the lead-in is gone, and a join run down to it
                // doubles the letter's back (с after о).
                let stays = Ink::of(&without);
                for c in contacts(&first_segs, cut, true, &without, point, false, hand) {
                    if c.carries_on || !stays.near(c.point, pen * 0.25) {
                        continue;
                    }
                    for reach in REACHES {
                        entries[level.index()].push(Way {
                            curve: tail_curve(c, point, dir, false, reach),
                            contact: c,
                            stroke: e.first,
                            cut,
                            drop_lead: true,
                        });
                    }
                }
                continue;
            }
        }
        for c in contacts(
            &first_segs,
            cut,
            ends == Level::High,
            &ink,
            point,
            false,
            hand,
        ) {
            for reach in REACHES {
                entries[level.index()].push(Way {
                    curve: tail_curve(c, point, dir, false, reach),
                    contact: c,
                    stroke: e.first,
                    cut,
                    drop_lead: false,
                });
            }
        }
    }
    Ok(Letter {
        name: name.to_owned(),
        advance: glyph.advance,
        first_width: width_of(e.first),
        last_width: width_of(e.last),
        drawing: d,
        ends: e,
        measured: std::sync::Arc::new(Ink::of(&ink)),
        left,
        right,
        exits,
        entries,
    })
}

/// The left and right extent of skeletons in the x-height band.
fn band_extent(ink: &[Vec<PathSeg>], x_height: f64) -> (f64, f64) {
    let mut left = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    for seg in ink.iter().flatten() {
        for k in 0..=16 {
            let p = seg.eval(k as f64 / 16.0);
            if (0.0..=x_height).contains(&p.y) {
                left = left.min(p.x);
                right = right.max(p.x);
            }
        }
    }
    if left > right {
        (0.0, 0.0)
    } else {
        (left, right)
    }
}

/// One side of a seam as the measure reads it: the tail, the ink beside it,
/// where the tail meets the letter, the pen width at the seam, and the
/// letter's ink extent on the seam's side.
#[derive(Debug, Clone)]
struct Half {
    curve: CubicBez,
    contact: Point,
    ink: std::sync::Arc<Ink>,
    width: f64,
    extent: f64,
    /// The whole stroke the join runs out of (or into), start to end, where
    /// it is known: the way the hand moves before the seam.
    stroke: std::sync::Arc<Vec<PathSeg>>,
}

/// A letter's ink as the measure asks about it: every skeleton piece with
/// its bounds, so a point far from a piece is turned away without the
/// exact distance.
#[derive(Debug, Clone)]
struct Ink {
    segs: Vec<PathSeg>,
    boxes: Vec<kurbo::Rect>,
}

impl Ink {
    fn of(strokes: &[Vec<PathSeg>]) -> Ink {
        use kurbo::ParamCurveExtrema;
        let segs: Vec<PathSeg> = strokes.iter().flatten().copied().collect();
        let boxes = segs.iter().map(|s| s.bounding_box()).collect();
        Ink { segs, boxes }
    }

    /// Whether any ink lies within `reach` of `p`.
    fn near(&self, p: Point, reach: f64) -> bool {
        let r2 = reach * reach;
        self.segs.iter().zip(&self.boxes).any(|(seg, b)| {
            b.inflate(reach, reach).contains(p) && seg.nearest(p, 1e-3).distance_sq < r2
        })
    }
}

/// How well one pair joins, by the measure `font join check` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PairScore {
    pub left: String,
    pub right: String,
    /// One number for the pair: 0 is a seamless join, higher is worse.
    pub score: f64,
    /// How far apart, in degrees, the two halves run where they meet.
    pub angle_jump: f64,
    /// How much the bend changes across the seam, in curvature per pen width.
    pub curvature_jump: f64,
    /// How far the second half starts off the first's line, in font units.
    pub offset: f64,
    /// How different the pen is on each side of the seam, in font units.
    pub width_jump: f64,
    /// Points of either half that run through ink away from where they meet it.
    pub crossings: usize,
    /// The white between the two letters' ink, in font units.
    pub gap: f64,
    /// How far that white is from the font's usual white between joined
    /// letters, in pen widths.
    pub rhythm: f64,
    /// What to do about it, in the user's words.
    pub fix: String,
    /// The letter the fix is about: the one to open and redraw.
    pub at_fault: String,
    /// The two letters do not touch at the seam: no join is drawn, or its
    /// halves miss each other or the ink. Such a pair scores [`BROKEN`].
    #[serde(default)]
    pub broken: bool,
    /// Still worse than [`ALTERNATE_ABOVE`] after tuning and alternates:
    /// a pair worth a designed ligature, which then joins like a letter.
    #[serde(default)]
    pub ligature_candidate: bool,
    /// Everything the measure read off the pair, by feature (see
    /// [`crate::join_marks::FEATURES`]): the score is their weighted sum.
    /// Empty for a broken pair.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub features: BTreeMap<String, f64>,
    /// What the person said about the pair by eye, when they marked it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marked: Option<crate::join_marks::JoinVerdict>,
    /// Who marked it: `cli`, `gui-macos`, `gui-gtk`, or the name an agent
    /// gave itself (`unknown` for a mark from before marks carried one).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub marked_by: String,
    /// The correction the mark came from (`kern o k = -40`, `set T apart`),
    /// when it was not made by hand.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark_implied_by: String,
    /// The pair was marked by hand, but a letter was redrawn since: judge
    /// it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mark_stale: bool,
}

/// The score of a pair that does not join at all: worse than any join.
pub const BROKEN: f64 = 100.0;

fn curvature(c: &CubicBez, t: f64) -> f64 {
    let d1 = 3.0 * (1.0 - t) * (1.0 - t) * (c.p1 - c.p0)
        + 6.0 * (1.0 - t) * t * (c.p2 - c.p1)
        + 3.0 * t * t * (c.p3 - c.p2);
    let d2 = 6.0 * (1.0 - t) * (c.p2 - 2.0 * c.p1.to_vec2() + c.p0.to_vec2()).to_vec2()
        + 6.0 * t * (c.p3 - 2.0 * c.p2.to_vec2() + c.p1.to_vec2()).to_vec2();
    let speed = d1.hypot();
    if speed < 1e-9 {
        return 0.0;
    }
    d1.cross(d2) / (speed * speed * speed)
}

fn shifted(c: &CubicBez, dx: f64) -> CubicBez {
    let v = Vec2::new(dx, 0.0);
    CubicBez::new(c.p0 + v, c.p1 + v, c.p2 + v, c.p3 + v)
}

/// Samples of `curve` that run through ink away from `contact`, with each
/// ink set along by its offset.
fn through(curve: &CubicBez, contact: Point, ink: &[(&Ink, f64)], pen: f64) -> usize {
    (1..32)
        .map(|k| curve.eval(k as f64 / 32.0))
        .filter(|p| (*p - contact).hypot() > pen * 1.4)
        .filter(|p| {
            ink.iter()
                .any(|(i, dx)| i.near(*p - Vec2::new(*dx, 0.0), pen * 0.85))
        })
        .count()
}

/// Samples of a tail that run within a pen of the other letter's ink (set
/// along by `dx`), away from the seam at `seam`.
fn crowds(curve: &CubicBez, seam: Point, ink: &Ink, dx: f64, pen: f64) -> usize {
    (1..32)
        .map(|k| curve.eval(k as f64 / 32.0))
        .filter(|p| (*p - seam).hypot() > pen)
        .filter(|p| ink.near(*p - Vec2::new(dx, 0.0), pen * 1.1))
        .count()
}

/// Score the seam that `a` (left, leaving) makes with `b` (right, entered),
/// with the right letter set `advance` along. Returns just the number that
/// [`score`] gives, for tuning.
fn score_value(a: &Half, advance: f64, b: &Half, pen: f64, usual_gap: f64) -> f64 {
    measure(a, advance, b, pen, usual_gap, false).score
}

fn score(a: &Half, advance: f64, b: &Half, pen: f64, usual_gap: f64) -> PairScore {
    measure(a, advance, b, pen, usual_gap, true)
}

/// [`score`], with or without the crowding term: tuning leaves it out,
/// since a tail that only runs close beside its neighbour is better moved
/// by redrawing the letter than by a worse way in.
fn measure(a: &Half, advance: f64, b: &Half, pen: f64, usual_gap: f64, crowded: bool) -> PairScore {
    let bc = shifted(&b.curve, advance);
    let b_contact = b.contact + Vec2::new(advance, 0.0);
    let ta = a.curve.p3 - a.curve.p2;
    let tb = bc.p1 - bc.p0;
    let angle_jump = if ta.hypot() > 1e-9 && tb.hypot() > 1e-9 {
        (ta.normalize().dot(tb.normalize()))
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees()
    } else {
        0.0
    };
    let curvature_jump = (curvature(&a.curve, 1.0) - curvature(&bc, 0.0)).abs() * pen;
    let offset = if ta.hypot() > 1e-9 {
        (bc.p0 - a.curve.p3).cross(ta.normalize()).abs()
    } else {
        (bc.p0 - a.curve.p3).hypot()
    };
    let width_jump = (a.width - b.width).abs();
    let crossings = through(
        &a.curve,
        a.contact,
        &[(&a.ink, 0.0), (&b.ink, advance)],
        pen,
    ) + through(&bc, b_contact, &[(&b.ink, advance), (&a.ink, 0.0)], pen);
    // A join that runs close beside its neighbour's ink crowds it, even
    // where it does not cross: the two look like one.
    let crowding = if crowded {
        crowds(&a.curve, a.curve.p3, &b.ink, advance, pen) + crowds(&bc, bc.p0, &a.ink, 0.0, pen)
    } else {
        0
    };
    let gap = b.extent + advance - a.extent - pen;
    let rhythm = (gap - usual_gap).abs() / pen;
    // The halves must meet each other and the ink they leave and enter.
    let apart = (bc.p0 - a.curve.p3).hypot();
    let reach = (a.curve.p3 - a.curve.p2)
        .hypot()
        .max((bc.p1 - bc.p0).hypot());
    let broken = apart > reach.max(pen) * 3.0
        || !a.ink.near(a.contact, pen * 0.6)
        || !b.ink.near(b.contact, pen * 0.6);
    let terms = [
        ("angle", angle_jump / 10.0 + offset / pen * 2.0),
        ("curvature", (curvature_jump * 2.0).min(3.0)),
        ("width", width_jump / pen * 4.0),
        ("crossing", crossings as f64 * 0.5 + crowding as f64 * 0.25),
        ("rhythm", rhythm),
    ];
    // The same terms, each part on its own, for weights learned from the
    // person's marks: the measure's own score is their plain sum.
    let features: BTreeMap<String, f64> = [
        ("angle", angle_jump / 10.0),
        ("offset", offset / pen * 2.0),
        ("curvature", (curvature_jump * 2.0).min(3.0)),
        ("pen_width", width_jump / pen * 4.0),
        ("crossing", crossings as f64 * 0.5),
        ("crowding", crowding as f64 * 0.25),
        ("too_close", ((usual_gap - gap) / pen).max(0.0)),
        ("too_far", ((gap - usual_gap) / pen).max(0.0)),
    ]
    .into_iter()
    .filter(|_| !broken)
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let score = if broken {
        BROKEN
    } else {
        terms.iter().map(|(_, v)| v).sum::<f64>()
    };
    let worst = if broken {
        "broken"
    } else {
        terms
            .iter()
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .map_or("angle", |(k, _)| *k)
    };
    PairScore {
        left: String::new(),
        right: String::new(),
        score: (score * 1000.0).round() / 1000.0,
        angle_jump: (angle_jump * 10.0).round() / 10.0,
        curvature_jump: (curvature_jump * 1000.0).round() / 1000.0,
        offset: offset.round(),
        width_jump: width_jump.round(),
        crossings,
        gap: gap.round(),
        rhythm: (rhythm * 100.0).round() / 100.0,
        fix: worst.to_owned(),
        at_fault: String::new(),
        broken,
        ligature_candidate: !broken && score > ALTERNATE_ABOVE,
        features,
        marked: None,
        marked_by: String::new(),
        mark_implied_by: String::new(),
        mark_stale: false,
    }
}

/// The fix for a pair, from the term that weighs most.
fn fix_for(term: &str, left: &str, right: &str, gap: f64, usual: f64) -> String {
    match term {
        "crossing" => format!(
            "the join from `{left}` into `{right}` runs through ink: redraw where `{right}`'s first stroke starts or `{left}`'s last ends (`glyph set-skeleton`), then run `font join on` again"
        ),
        "broken" => format!(
            "`{left}` and `{right}` do not join: no ink meets at the seam; redraw where `{left}`'s last stroke ends or `{right}`'s first starts (`glyph set-skeleton`), then run `font join on` again"
        ),
        "width" => format!(
            "`{left}` and `{right}` meet with different pens: let both follow the font's pen (`glyph clear-pen`)"
        ),
        "rhythm" => format!(
            "`{left}` and `{right}` stand {} than joined letters usually do: space them (`glyph set-sidebearings`)",
            if gap > usual {
                "further apart"
            } else {
                "closer"
            }
        ),
        "curvature" => format!(
            "the join between `{left}` and `{right}` bends sharply where its halves meet: set a gentler angle (`font join style --low-angle` or `--high-angle`)"
        ),
        "crowded" => format!(
            "`{left}` and `{right}` crowd each other at the join: the strokes run too close and the seam darkens; space them further apart (`glyph set-sidebearings`) or redraw where `{right}`'s first stroke starts (`glyph set-skeleton`)"
        ),
        "ragged" => format!(
            "where `{left}` meets `{right}` the ink steps or spurs instead of running on as one stroke: redraw where `{left}`'s last stroke ends or `{right}`'s first starts so both run the same way (`glyph set-skeleton`), then run `font join on` again"
        ),
        "underline" => format!(
            "the join from `{left}` into `{right}` runs flat along the baseline and reads as an underline: let `{left}`'s last stroke leave rising (`glyph set-skeleton`), or set a steeper low angle (`font join style --low-angle`)"
        ),
        _ => format!(
            "the halves of the join between `{left}` and `{right}` meet at different angles or heights: run `font join on` again so both follow the join style"
        ),
    }
}

/// The fix that a feature calls for, as [`fix_for`] names it.
fn fix_term(feature: &str) -> &'static str {
    match feature {
        "curvature" | "turn" => "curvature",
        "pen_width" | "weight_dip" => "width",
        "crossing" | "crowding" => "crossing",
        "too_close" | "too_far" | "light_seam" | "join_length" => "rhythm",
        "dark_seam" | "doubled" => "crowded",
        "ragged" => "ragged",
        "underline" => "underline",
        _ => "angle",
    }
}

/// A glyph's rendered ink as straight pieces, upright (the font's slant
/// taken off, as the skeletons are), for scanning across.
#[derive(Debug, Default)]
struct InkLines {
    pieces: Vec<(Point, Point)>,
    /// The pieces each band of x (for columns) and of y (for rows) meets,
    /// `BIN` units wide from the lowest: a scan reads only its own band's pieces.
    columns: Bins,
    rows: Bins,
}

/// How wide a band of [`Bins`] is, in units.
const BIN: f64 = 32.0;

#[derive(Debug, Default)]
struct Bins {
    from: f64,
    bands: Vec<Vec<u32>>,
}

impl Bins {
    fn of(pieces: &[(Point, Point)], along: impl Fn(Point) -> f64) -> Bins {
        let lo = pieces
            .iter()
            .map(|(p, q)| along(*p).min(along(*q)))
            .fold(f64::INFINITY, f64::min);
        let hi = pieces
            .iter()
            .map(|(p, q)| along(*p).max(along(*q)))
            .fold(f64::NEG_INFINITY, f64::max);
        if !(lo.is_finite() && hi.is_finite()) {
            return Bins::default();
        }
        let n = ((hi - lo) / BIN).floor() as usize + 1;
        let mut bands = vec![Vec::new(); n];
        for (i, (p, q)) in pieces.iter().enumerate() {
            let (a, b) = (along(*p).min(along(*q)), along(*p).max(along(*q)));
            let (ka, kb) = (((a - lo) / BIN) as usize, ((b - lo) / BIN) as usize);
            for band in bands.iter_mut().take(kb.min(n - 1) + 1).skip(ka) {
                band.push(i as u32);
            }
        }
        Bins { from: lo, bands }
    }

    fn at(&self, v: f64) -> &[u32] {
        if v < self.from {
            return &[];
        }
        self.bands
            .get(((v - self.from) / BIN) as usize)
            .map_or(&[], Vec::as_slice)
    }
}

/// How much of the x-height band a form's body inks, column by column, by
/// form and side (the leaving letter's or the entered one's).
type BodyInk = std::collections::HashMap<(String, bool), std::rc::Rc<Vec<f64>>>;

/// Each glyph's ink read once per check.
#[derive(Debug, Default)]
struct InkCache {
    glyphs: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<InkLines>>>,
    bodies: std::cell::RefCell<BodyInk>,
}

impl InkCache {
    fn of(&self, font: &Font, name: &str) -> std::rc::Rc<InkLines> {
        if let Some(l) = self.glyphs.borrow().get(name) {
            return l.clone();
        }
        let lines = std::rc::Rc::new(InkLines::of(font, font.glyphs.get(name)));
        self.glyphs
            .borrow_mut()
            .insert(name.to_owned(), lines.clone());
        lines
    }
}

impl InkLines {
    /// The ink of `glyph` as `font` holds it (none for no glyph). A glyph
    /// whose outline is left to its strokes is drawn by its name in `font`.
    fn of(font: &Font, glyph: Option<&Glyph>) -> InkLines {
        let upright = font.metrics.slant().inverse();
        let mut pieces = Vec::new();
        if let Some(g) = glyph {
            let name = g.name.as_str();
            // A glyph whose outline is left to its strokes (a form put back
            // by an undo, or read from a file that does not store what the
            // strokes draw) is drawn here: its ink is not gone.
            let drawn;
            let outline = if g.outline.is_empty() && crate::ops::outline_is_derived(g) {
                drawn = crate::expand::expand_named(
                    font,
                    name,
                    &crate::expand::ExpandOptions::default(),
                )
                .unwrap_or_default();
                &drawn
            } else {
                &g.outline
            };
            for c in outline {
                let Ok(path) = c.path.to_bezpath() else {
                    continue;
                };
                let path = upright * path;
                let mut first = None;
                let mut last = None;
                kurbo::flatten(path.elements().iter().copied(), 1.0, |el| match el {
                    kurbo::PathEl::MoveTo(p) => {
                        if let (Some(f), Some(l)) = (first, last) {
                            pieces.push((l, f));
                        }
                        first = Some(p);
                        last = Some(p);
                    }
                    kurbo::PathEl::LineTo(p) => {
                        if let Some(l) = last {
                            pieces.push((l, p));
                        }
                        last = Some(p);
                    }
                    kurbo::PathEl::ClosePath => {
                        if let (Some(f), Some(l)) = (first, last) {
                            pieces.push((l, f));
                        }
                        last = first;
                    }
                    _ => {}
                });
                if let (Some(f), Some(l)) = (first, last)
                    && f != l
                {
                    pieces.push((l, f));
                }
            }
        }
        let columns = Bins::of(&pieces, |p| p.x);
        let rows = Bins::of(&pieces, |p| p.y);
        InkLines {
            pieces,
            columns,
            rows,
        }
    }
}

impl InkLines {
    /// The ink runs where the line `across == at` crosses this glyph set
    /// `dx` along, by the non-zero rule: along y for a column (`vertical`),
    /// along x for a row.
    fn runs(&self, at: f64, dx: f64, vertical: bool) -> Vec<(f64, f64)> {
        let mut hits: Vec<(f64, i32)> = Vec::new();
        let near = if vertical {
            self.columns.at(at - dx)
        } else {
            self.rows.at(at)
        };
        for (p, q) in near.iter().map(|i| &self.pieces[*i as usize]) {
            let (p, q) = (*p + Vec2::new(dx, 0.0), *q + Vec2::new(dx, 0.0));
            let (pa, qa, pb, qb) = if vertical {
                (p.x, q.x, p.y, q.y)
            } else {
                (p.y, q.y, p.x, q.x)
            };
            if pa == qa || !(pa.min(qa) <= at && at < pa.max(qa)) {
                continue;
            }
            let t = (at - pa) / (qa - pa);
            hits.push((pb + (qb - pb) * t, if qa > pa { 1 } else { -1 }));
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut runs = Vec::new();
        let (mut winding, mut start) = (0, 0.0);
        for (v, d) in hits {
            let before = winding;
            winding += d;
            if before == 0 && winding != 0 {
                start = v;
            } else if before != 0 && winding == 0 && v > start {
                runs.push((start, v));
            }
        }
        runs
    }
}

/// The union of ink runs, sorted, clipped to `lo..hi`.
fn union_runs(mut runs: Vec<(f64, f64)>, lo: f64, hi: f64) -> Vec<(f64, f64)> {
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in runs {
        let (a, b) = (a.max(lo), b.min(hi));
        if b <= a {
            continue;
        }
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Pixels per em at which the seam's ink is read: a heading on screen, the
/// size at which joins were reported apart. The same reading as the real-engine test
/// (`tests/joined_ink.rs` in the command line crate).
const CONTACT_PPEM: f64 = 96.0;

/// How many pixels of the left form's ink touch the right form's, `right`
/// set `advance` along, at [`CONTACT_PPEM`]. A pixel counts where the left
/// glyph's ink covers it, and the right glyph's ink covers it or one of the
/// eight pixels around it. Below one, the two letters stand apart on the
/// page, however their joins are drawn.
fn ink_contact(font: &Font, ink: &InkCache, left: &str, right: &str, advance: f64) -> f64 {
    let (l, r) = (ink.of(font, left), ink.of(font, right));
    let (lg, rg) = (font.glyphs.get(left), font.glyphs.get(right));
    ink_contact_of(font, (&l, lg), (&r, rg), advance)
}

/// [`ink_contact`] of two glyphs' ink that is already read, each with the
/// glyph that its anchors come from: a form being judged need not stand in
/// the font.
fn ink_contact_of(
    font: &Font,
    (l, left): (&InkLines, Option<&Glyph>),
    (r, right): (&InkLines, Option<&Glyph>),
    advance: f64,
) -> f64 {
    // A text engine sets the right letter where its `entry` anchor meets
    // the left one's `exit` (`curs`), not at the left one's advance.
    let upright = font.metrics.slant().inverse();
    let anchor = |glyph: Option<&Glyph>, name: &str| {
        glyph?
            .anchors
            .iter()
            .find(|a| a.name == name)
            .map(|a| upright * Point::new(a.x, a.y))
    };
    let advance = match (anchor(left, EXIT), anchor(right, ENTRY)) {
        (Some(exit), Some(entry)) => exit.x - entry.x,
        _ => advance,
    };
    let px = f64::from(font.metrics.upm.max(1)) / CONTACT_PPEM;
    let span = |lines: &InkLines, dx: f64| {
        lines
            .pieces
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (p, q)| {
                (lo.min(p.x.min(q.x) + dx), hi.max(p.x.max(q.x) + dx))
            })
    };
    let (l_lo, l_hi) = span(l, 0.0);
    let (r_lo, r_hi) = span(r, advance);
    let (lo, hi) = (l_lo.max(r_lo - px), l_hi.min(r_hi + px));
    if hi < lo {
        return 0.0;
    }
    // Pixel centres on the grid a text engine fills, the left glyph's
    // origin on a pixel edge.
    let first = (lo / px).floor();
    let mut touching = 0.0;
    let mut k = first;
    while k * px <= hi {
        let x = (k + 0.5) * px;
        let left_runs = l.runs(x, 0.0, true);
        if !left_runs.is_empty() {
            let mut near = Vec::new();
            for dx in [-px, 0.0, px] {
                near.extend(
                    r.runs(x + dx, advance, true)
                        .into_iter()
                        .map(|(a, b)| (a - px, b + px)),
                );
            }
            let near = union_runs(near, f64::NEG_INFINITY, f64::INFINITY);
            for (a, b) in &left_runs {
                for (c, d) in &near {
                    touching += (b.min(*d) - a.max(*c)).max(0.0) / px;
                }
            }
        }
        k += 1.0;
    }
    touching
}

/// One seam as the ink measure reads it: the two forms side by side, the
/// halves of the join, each letter's body across, and the white between.
struct Seam<'a> {
    left: &'a str,
    right: &'a str,
    advance: f64,
    a: &'a Half,
    b: &'a Half,
    bodies: [(f64, f64); 2],
    gap: f64,
}

/// What the eye reads off the rendered ink at a seam, beyond where the
/// halves meet:
/// - whether the seam is darker or lighter than the letters;
/// - two strokes running side by side within a pen width;
/// - a join that runs flat along the baseline;
/// - how far the connecting stroke turns;
/// - how long the join is for the white that it crosses;
/// - whether the stroke thins along it.
///
/// Every one is 0 for a seam that the eye would not stop at.
fn ink_features(font: &Font, ink: &InkCache, seam: &Seam, pen: f64) -> Vec<(&'static str, f64)> {
    let left = ink.of(font, seam.left);
    let right = ink.of(font, seam.right);
    let xh = font.metrics.x_height.max(1.0);
    let adv = seam.advance;
    let step = (pen / 4.0).max(1.0);
    let column = |x: f64, lo: f64, hi: f64, l: bool, r: bool| -> Vec<(f64, f64)> {
        let mut runs = Vec::new();
        if l {
            runs.extend(left.runs(x, 0.0, true));
        }
        if r {
            runs.extend(right.runs(x, adv, true));
        }
        union_runs(runs, lo, hi)
    };
    let covered = |runs: &[(f64, f64)]| runs.iter().map(|(a, b)| b - a).sum::<f64>();
    let xs = |lo: f64, hi: f64| {
        let n = ((hi - lo) / step).ceil().max(1.0) as usize;
        (0..n).map(move |k| lo + (k as f64 + 0.5) * (hi - lo) / n as f64)
    };
    // The white between the bodies, at least two pen widths across.
    let (mut lo, mut hi) = (seam.a.extent, seam.b.extent + adv);
    if hi - lo < pen * 2.0 {
        let mid = (lo + hi) / 2.0;
        (lo, hi) = (mid - pen, mid + pen);
    }
    let seam_cols: Vec<Vec<(f64, f64)>> = xs(lo, hi)
        .map(|x| column(x, -pen, xh + pen, true, true))
        .collect();
    if left.pieces.is_empty() || right.pieces.is_empty() || seam_cols.is_empty() {
        return Vec::new();
    }
    let in_band = |runs: &[(f64, f64)]| covered(&union_runs(runs.to_vec(), 0.0, xh)) / xh;
    let seam_share = seam_cols.iter().map(|c| in_band(c)).sum::<f64>() / seam_cols.len() as f64;
    let body = |(a, b): (f64, f64), l: bool, dx: f64| -> std::rc::Rc<Vec<f64>> {
        let key = ((if l { seam.left } else { seam.right }).to_owned(), l);
        if let Some(v) = ink.bodies.borrow().get(&key) {
            return v.clone();
        }
        let v: std::rc::Rc<Vec<f64>> = std::rc::Rc::new(
            xs(a + dx, b + dx)
                .map(|x| covered(&column(x, 0.0, xh, l, !l)) / xh)
                .collect(),
        );
        ink.bodies.borrow_mut().insert(key, v.clone());
        v
    };
    let mut letters: Vec<f64> = body(seam.bodies[0], true, 0.0).to_vec();
    letters.extend(body(seam.bodies[1], false, adv).iter());
    let letters_share = if letters.is_empty() {
        seam_share
    } else {
        letters.iter().sum::<f64>() / letters.len() as f64
    };
    let ratio = if letters_share > 1e-9 {
        seam_share / letters_share
    } else {
        1.0
    };
    // Two strokes within a pen width of each other: a sliver of white
    // narrower than half a pen width, down the columns and along the rows of
    // the seam.
    let sliver = pen * 0.5;
    let mut slivers = 0usize;
    for c in &seam_cols {
        slivers += c
            .windows(2)
            .filter(|w| w[1].0 - w[0].1 < sliver && w[1].0 > 0.0 && w[0].1 < xh)
            .count();
    }
    let mut y = step / 2.0;
    while y < xh {
        let mut runs = left.runs(y, 0.0, false);
        runs.extend(right.runs(y, adv, false));
        let runs = union_runs(runs, lo - pen, hi + pen);
        slivers += runs
            .windows(2)
            .filter(|w| w[1].0 - w[0].1 < sliver && w[0].1 >= lo && w[1].0 <= hi)
            .count();
        y += step;
    }
    let doubled = slivers as f64 * step / pen;
    // A join that runs flat along the baseline looks like an underline, not
    // like a letter's stroke. This measures how far the hand runs low and
    // level into the seam, along the leaving letter's last stroke and on
    // along the entered one's first. It counts only the run past the pen
    // width and a half that a plain join takes.
    let level = |segs: &[PathSeg], dx: f64, backwards: bool| -> f64 {
        let mut points: Vec<Point> = segs
            .iter()
            .flat_map(|s| (0..=12).map(move |k| s.eval(k as f64 / 12.0)))
            .map(|p| p + Vec2::new(dx, 0.0))
            .collect();
        if backwards {
            points.reverse();
        }
        // Within the last (or first) three pen widths of the stroke.
        let (mut run, mut walked) = (0.0, 0.0);
        for w in points.windows(2) {
            let d = w[1] - w[0];
            if walked > pen * 3.0 {
                break;
            }
            walked += d.hypot();
            if d.hypot() < 1e-6 {
                continue;
            }
            let flat = (d.y / d.hypot()).abs() < 25f64.to_radians().sin();
            if flat && w[0].y.max(w[1].y) < xh * 0.3 {
                run += d.hypot();
            }
        }
        run
    };
    let underline = ((level(&seam.a.stroke, 0.0, true) + level(&seam.b.stroke, adv, false)) / pen
        - 1.5)
        .max(0.0);
    // The connecting stroke: the way out and the way in.
    let bc = shifted(&seam.b.curve, adv);
    let along =
        |c: &CubicBez| -> Vec<Point> { (0..=16).map(|k| c.eval(k as f64 / 16.0)).collect() };
    let (out_way, in_way) = (along(&seam.a.curve), along(&bc));
    let mut turn = 0.0;
    let mut length = 0.0;
    for way in [&out_way, &in_way] {
        let mut last_dir: Option<Vec2> = None;
        for w in way.windows(2) {
            let d = w[1] - w[0];
            length += d.hypot();
            if d.hypot() < 1e-6 {
                continue;
            }
            if let Some(prev) = last_dir {
                turn += prev.normalize().dot(d.normalize()).clamp(-1.0, 1.0).acos();
            }
            last_dir = Some(d);
        }
    }
    let path: Vec<Point> = out_way.iter().chain(&in_way).copied().collect();
    // Where the halves meet, the ink should run on as one smooth stroke. A
    // step, a notch or a spur in its edges is what the eye stops at. This
    // reads down the columns about the seam, in the stroke that the join
    // runs in: how much its top and bottom edges jerk, and every bit of ink
    // beside it.
    let meet = seam.a.curve.p3.midpoint(bc.p0);
    let fine = (pen / 8.0).max(1.0);
    let y_at = |x: f64| -> f64 {
        path.iter()
            .min_by(|p, q| (p.x - x).abs().total_cmp(&(q.x - x).abs()))
            .map_or(meet.y, |p| p.y)
    };
    let (mut edges, mut spurs) = (Vec::new(), 0usize);
    let mut x = meet.x - pen * 1.5;
    while x <= meet.x + pen * 1.5 {
        let y = y_at(x);
        let runs = column(x, -pen, xh + pen, true, true);
        let near: Vec<&(f64, f64)> = runs
            .iter()
            .filter(|(a, b)| *b > y - pen * 1.2 && *a < y + pen * 1.2)
            .collect();
        spurs += near.len().saturating_sub(1);
        // A stem the join runs into is a letter's, not the join's edge.
        let near: Vec<&(f64, f64)> = near
            .into_iter()
            .filter(|(a, b)| b - a < pen * 2.0)
            .collect();
        edges.push(
            near.iter()
                .min_by(|p, q| {
                    let d = |r: &&&(f64, f64)| (r.0.max(y.min(r.1)) - y).abs();
                    d(p).total_cmp(&d(q))
                })
                .map(|r| (r.0, r.1)),
        );
        x += fine;
    }
    let mut jerk = 0.0;
    for w in edges.windows(3) {
        if let (Some(a), Some(b), Some(c)) = (w[0], w[1], w[2]) {
            jerk += (a.0 - 2.0 * b.0 + c.0).abs() + (a.1 - 2.0 * b.1 + c.1).abs();
        }
    }
    let ragged = jerk / pen + spurs as f64 * fine / pen;
    let join_length = length / (seam.gap.max(0.0) + pen * 2.0);
    // How thick the ink is across the join, where the join crosses the
    // white between the bodies: its thinnest against its thickest. It is
    // read down a column where the stroke runs more along than up, along a
    // row where it runs more up, and turned to lie across the stroke. A run
    // that reaches into a letter's body is not the join's.
    let thick: Vec<f64> = path
        .windows(2)
        .filter(|w| w[0].x > lo && w[0].x < hi && (w[1] - w[0]).hypot() > 1e-6)
        .filter_map(|w| {
            let (p, d) = (w[0], (w[1] - w[0]).normalize());
            let (runs, at, share) = if d.x.abs() >= d.y.abs() {
                (column(p.x, -pen, xh + pen, true, true), p.y, d.x.abs())
            } else {
                let mut r = left.runs(p.y, 0.0, false);
                r.extend(right.runs(p.y, adv, false));
                (
                    union_runs(r, lo - pen * 3.0, hi + pen * 3.0),
                    p.x,
                    d.y.abs(),
                )
            };
            runs.into_iter()
                .find(|(a, b)| *a <= at + 1.0 && at - 1.0 <= *b)
                .map(|(a, b)| (b - a) * share)
                .filter(|t| *t < pen * 2.5)
        })
        .collect();
    let weight_dip = match (
        thick.iter().copied().reduce(f64::min),
        thick.iter().copied().reduce(f64::max),
    ) {
        (Some(min), Some(max)) if max > 1e-9 => 1.0 - min / max,
        _ => 0.0,
    };
    let r = |v: f64| (v * 1000.0).round() / 1000.0;
    vec![
        ("dark_seam", r((ratio - 1.0).max(0.0))),
        ("light_seam", r((1.0 - ratio).max(0.0))),
        ("doubled", r(doubled)),
        ("underline", r(underline)),
        ("ragged", r(ragged)),
        ("turn", r(turn.to_degrees() / 90.0)),
        ("join_length", r(join_length)),
        ("weight_dip", r(weight_dip)),
    ]
}

/// The white between joined letters that is usual in this font: the median
/// over every pair of the letters' ink extents.
fn usual_gap(letters: &[(f64, f64, f64)], pen: f64) -> f64 {
    let mut gaps: Vec<f64> = Vec::new();
    for (_, a_right, a_adv) in letters {
        for (b_left, _, _) in letters {
            gaps.push(b_left + a_adv - a_right - pen);
        }
    }
    if gaps.is_empty() {
        return 0.0;
    }
    gaps.sort_by(f64::total_cmp);
    gaps[gaps.len() / 2]
}

impl Letter {
    fn exit_half(&self, way: usize) -> Option<Half> {
        let w = self.exits.get(way)?;
        Some(Half {
            curve: w.curve,
            contact: w.contact.point,
            ink: self.measured.clone(),
            width: self.last_width,
            extent: self.right,
            stroke: Default::default(),
        })
    }

    fn entry_half(&self, level: Level, way: usize) -> Option<Half> {
        let w = self.entries[level.index()].get(way)?;
        Some(Half {
            curve: w.curve,
            contact: w.contact.point,
            ink: self.measured.clone(),
            width: self.first_width,
            extent: self.left,
            stroke: Default::default(),
        })
    }
}

/// Which way each letter meets the interface: its way out, and its ways in
/// from each of the three heights.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Choice {
    exit: usize,
    entry: [usize; 3],
}

/// Tune every letter's ways against every partner's ways. Each side keeps
/// the way whose worst pair scores best, with the other letters as they
/// stand, over two rounds of the font. `partners` are the letters that
/// every pair is scored against: the letters not built on another.
fn tune(letters: &[Letter], partners: &[usize], pen: f64, rounds: usize) -> Vec<Choice> {
    use rayon::prelude::*;
    let mut choice = vec![Choice::default(); letters.len()];
    let extents: Vec<(f64, f64, f64)> = partners
        .iter()
        .map(|&i| (letters[i].left, letters[i].right, letters[i].advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    for _ in 0..rounds {
        // Every letter's way out, against the partners' ways in as they
        // stand; the letters are tuned side by side.
        let entries: Vec<[Option<Half>; 3]> = partners
            .iter()
            .map(|&b| Level::ALL.map(|lv| letters[b].entry_half(lv, choice[b].entry[lv.index()])))
            .collect();
        let exits: Vec<usize> = (0..letters.len())
            .into_par_iter()
            .map(|a| {
                let leaves = letters[a].ends.leaves.index();
                let opposite: Vec<&Half> =
                    entries.iter().filter_map(|e| e[leaves].as_ref()).collect();
                best_way(
                    letters[a].exits.len(),
                    |way| letters[a].exit_half(way),
                    |ha, cap| {
                        worst_over(
                            cap,
                            opposite
                                .iter()
                                .map(|hb| score_value(ha, letters[a].advance, hb, pen, usual)),
                        )
                    },
                )
                .unwrap_or(choice[a].exit)
            })
            .collect();
        for (c, e) in choice.iter_mut().zip(exits) {
            c.exit = e;
        }
        // Then every letter's ways in, against the partners' ways out.
        let leaving: Vec<(Level, f64, Option<Half>)> = partners
            .iter()
            .map(|&a| {
                (
                    letters[a].ends.leaves,
                    letters[a].advance,
                    letters[a].exit_half(choice[a].exit),
                )
            })
            .collect();
        let ins: Vec<[usize; 3]> = (0..letters.len())
            .into_par_iter()
            .map(|b| {
                Level::ALL.map(|level| {
                    let ways = letters[b].entries[level.index()].len();
                    best_way(
                        ways,
                        |way| letters[b].entry_half(level, way),
                        |hb, cap| {
                            worst_over(
                                cap,
                                leaving.iter().filter(|(h, _, _)| *h == level).filter_map(
                                    |(_, adv, ha)| {
                                        ha.as_ref().map(|ha| score_value(ha, *adv, hb, pen, usual))
                                    },
                                ),
                            )
                        },
                    )
                    .unwrap_or(choice[b].entry[level.index()])
                })
            })
            .collect();
        for (c, e) in choice.iter_mut().zip(ins) {
            c.entry = e;
        }
    }
    choice
}

/// The way (of `ways`) whose worst pair scores best. `worst(half, cap)`
/// gives the worst pair, and may stop early once it passes `cap`, the best
/// worst score found so far: that way cannot win.
fn best_way(
    ways: usize,
    half: impl Fn(usize) -> Option<Half>,
    worst: impl Fn(&Half, f64) -> f64,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for way in 0..ways {
        let Some(h) = half(way) else {
            continue;
        };
        let cap = best.map_or(f64::INFINITY, |b| b.1);
        let w = worst(&h, cap);
        if w < cap {
            best = Some((way, w));
        }
    }
    best.map(|b| b.0)
}

/// The largest of `scores`, stopping as soon as one passes `cap`.
fn worst_over(cap: f64, scores: impl Iterator<Item = f64>) -> f64 {
    let mut worst = 0.0_f64;
    for s in scores {
        worst = worst.max(s);
        if worst >= cap {
            break;
        }
    }
    worst
}

/// Where a stroke that climbs from its start stops climbing and turns back
/// down, with more than a pen width of stroke still to run: a lead-in that
/// runs on as the letter's own body (j, up to the stem's top and down it),
/// and meets no other ink to give way at. `None` for a stroke that only climbs.
fn climb_top(segs: &[PathSeg], pen: f64) -> Option<At> {
    let points = samples(segs, 48);
    let (k, _) = points
        .windows(2)
        .enumerate()
        .find(|(_, w)| w[1].1.y < w[0].1.y - 1e-6)?;
    let (top, p) = points[k];
    let rest: f64 = cut_start(segs, top)
        .iter()
        .map(|s| kurbo::ParamCurveArclen::arclen(s, 0.5))
        .sum();
    (k > 0 && p.y > points[0].1.y + pen && rest > pen).then_some(top)
}

/// A letter that starts with a lead-in from the low side, entered from the
/// high side by a join of its own. The part of the lead-in that runs on its
/// own below the letter would hang under the join with nothing coming into
/// it, so it is dropped. The first stroke is kept from where it first meets
/// the letter's other strokes. An e keeps the stroke that closes its eye,
/// and an o keeps nothing that shows. A lead-in that meets nothing is
/// dropped whole, unless it climbs and turns back down as the letter's body
/// (j).
fn drop_lead_in(strokes: &mut Vec<Stroke>, lead_in: usize, pen: f64, low: f64) -> Result<()> {
    if strokes.len() < 2 || lead_in >= strokes.len() {
        return Ok(());
    }
    // A stroke that the designer marks as a join is dropped whole.
    if strokes[lead_in].role == StrokeRole::Join {
        strokes.remove(lead_in);
        return Ok(());
    }
    let segs = segments(&strokes[lead_in].skeleton.to_bezpath()?);
    // Only a lead-in: a first stroke that starts on the low plug, where a
    // join from the low side comes in. A bowl or stem the letter starts
    // with elsewhere (a's bowl at its middle, ß's stem from its foot) is
    // the letter itself.
    let Some(start) = segs.first().map(|s| s.start()) else {
        return Ok(());
    };
    if (start - Point::new(0.0, low)).hypot() > pen * 0.5 {
        return Ok(());
    }
    let mut others: Vec<PathSeg> = Vec::new();
    for (i, s) in strokes.iter().enumerate() {
        if i != lead_in {
            others.extend(segments(&s.skeleton.to_bezpath()?));
        }
    }
    let other = Ink::of(&[others]);
    let meets = samples(&segs, 48)
        .into_iter()
        .find(|(_, p)| other.near(*p, pen * 0.5))
        .map(|(at, _)| at)
        .or_else(|| climb_top(&segs, pen));
    let rest = meets.map_or_else(Vec::new, |at| cut_start(&segs, at));
    let length: f64 = rest
        .iter()
        .map(|s| kurbo::ParamCurveArclen::arclen(s, 0.5))
        .sum();
    if length < pen * 0.25 {
        strokes.remove(lead_in);
    } else if meets != Some((0, 0.0)) {
        strokes[lead_in].skeleton = SvgPath::from_bezpath(&path_of(&rest));
        strokes[lead_in].start = Some(Terminal::Butt);
    }
    Ok(())
}

/// The part of a letter drawn to join that the last stroke runs past the
/// letter to the exit plug. This is the lead-out: a loop down to the
/// baseline and up to the plug (the closed-ring letters o, b, v, w and о,
/// б, в, ю). It is [`drop_lead_in`]'s counterpart at the end side. It trims
/// the lead-out back to where the loop leaves the letter, so a letter at
/// the end of a run ends where the pen lifts, not with the loop that leads
/// on. A letter whose last stroke ends at the plug as itself (n, m) has no
/// lead-out and is left alone.
fn drop_lead_out(
    strokes: &mut Vec<Stroke>,
    lead_out: usize,
    pen: f64,
    plug: Point,
    high: f64,
) -> Result<()> {
    if strokes.len() < 2 || lead_out >= strokes.len() {
        return Ok(());
    }
    // A stroke that the designer marks as a join is dropped whole (s's tail
    // along the baseline, which no loop climbs to the high plug before).
    if strokes[lead_out].role == StrokeRole::Join {
        strokes.remove(lead_out);
        return Ok(());
    }
    let segs = segments(&strokes[lead_out].skeleton.to_bezpath()?);
    // Only a lead-out: a last stroke that ends on the exit plug. A stem or
    // arch that ends elsewhere is the letter itself.
    let Some(end) = segs.last().map(|s| s.end()) else {
        return Ok(());
    };
    if (end - plug).hypot() > pen * 0.5 {
        return Ok(());
    }
    // The loop's top: the segment that climbs to the high plug on the
    // right edge before the loop descends to the low plug. A letter whose
    // last stroke reaches the x-height in the middle of itself (n's arch)
    // has no such segment at the edge, so nothing is cut.
    let Some(k) = (0..segs.len()).rev().find(|&i| {
        let p = segs[i].end();
        (p - Point::new(plug.x, high)).hypot() <= pen * 0.4
    }) else {
        return Ok(());
    };
    let rest = cut_end(&segs, (k, 0.0));
    let body: f64 = rest
        .iter()
        .map(|s| kurbo::ParamCurveArclen::arclen(s, 0.5))
        .sum();
    if body < pen * 0.25 {
        // The whole stroke is the lead-out: it is dropped whole.
        strokes.remove(lead_out);
    } else {
        strokes[lead_out].skeleton = SvgPath::from_bezpath(&path_of(&rest));
        strokes[lead_out].end = Some(Terminal::Butt);
    }
    Ok(())
}

/// The form `form` of a tuned letter: its own strokes, with the last
/// carried on to the exit and the first back to the entry (or a tail of its
/// own where the way meets a stroke in the middle). It also holds the parts
/// placed on it, and the anchors where its neighbours attach.
fn build_form(
    font: &Font,
    style: &JoinStyle,
    l: &Letter,
    choice: Choice,
    form: JoinForm,
) -> Result<Glyph> {
    let base = font.glyph(&l.name)?;
    let mut strokes = l.drawing.strokes.clone();
    let mut extra: Vec<Stroke> = Vec::new();
    // The height the form leaves at: its `exit` anchor is set on the ink
    // once the outline is drawn (see below), not on the advance.
    let mut leaves_at = None;
    let mut entry_at = None;
    let original = |i: usize| -> Result<Vec<PathSeg>> {
        Ok(segments(&l.drawing.strokes[i].skeleton.to_bezpath()?))
    };
    if form.leaves
        && let Some(way) = l.exits.get(choice.exit)
    {
        if way.contact.carries_on {
            let mut kept = cut_end(&original(way.stroke)?, way.cut);
            kept.push(PathSeg::Cubic(way.curve));
            strokes[way.stroke].skeleton = SvgPath::from_bezpath(&path_of(&kept));
            strokes[way.stroke].end = Some(Terminal::Butt);
        } else {
            extra.push(join_stroke("join-out", &strokes[way.stroke], way.curve));
            trim_past_edge(&mut strokes[way.stroke], way.contact.point, base.advance)?;
        }
        leaves_at = Some(style.height(l.ends.leaves));
    }
    // A form that ends a run (last of a word) leaves nowhere. The lead-out
    // that the letter is drawn with, the loop to the exit plug, has nothing
    // to go into. So it is trimmed, and the letter ends where the pen lifts,
    // as `drawn_end` ends a letter drawn to join.
    if !form.leaves
        && let Some(&last) = l.drawing.writing.last()
    {
        let plug = Point::new(base.advance, style.height(l.ends.leaves));
        drop_lead_out(&mut strokes, last, l.drawing.pen_width, plug, style.high)?;
    }
    if let Some(from) = form.from
        && let Some(way) = l.entries[from.index()].get(choice.entry[from.index()])
    {
        if way.contact.carries_on {
            // When the first stroke is also the last and its end was
            // carried on, the segment both cuts fall in was shortened.
            let now = segments(&strokes[way.stroke].skeleton.to_bezpath()?);
            let mut start = way.cut;
            let exit_cut = l.exits.get(choice.exit).map_or(l.ends.end, |w| w.cut);
            if l.ends.first == l.ends.last
                && form.leaves
                && start.0 == exit_cut.0
                && exit_cut.1 > 1e-6
            {
                start.1 = (start.1 / exit_cut.1).min(1.0);
            }
            let mut joined = vec![PathSeg::Cubic(way.curve)];
            joined.extend(cut_start(&now, start));
            strokes[way.stroke].skeleton = SvgPath::from_bezpath(&path_of(&joined));
            strokes[way.stroke].start = Some(Terminal::Butt);
        } else {
            extra.push(join_stroke("join-in", &strokes[way.stroke], way.curve));
            if way.drop_lead {
                // The bridge reaches the letter at the lead-in's own end,
                // so the whole lead-in is dropped.
                strokes.remove(way.stroke);
            } else if from.index() > l.ends.enters.index() {
                drop_lead_in(&mut strokes, way.stroke, l.drawing.pen_width, style.low)?;
            }
        }
        entry_at = Some(Point::new(0.0, style.height(from)));
    }
    // A form entered nowhere starts a run. A lead-in drawn from the low
    // plug has nothing coming into it, so it is dropped, as when a letter
    // drawn to join starts (`drawn_start`). A letter built on one (`с` on
    // `c`, `а` on `a`, an accented letter on its base) takes this path, and
    // otherwise keeps the lead-in.
    if form.from.is_none()
        && let Some(&first) = l.drawing.writing.first()
    {
        drop_lead_in(&mut strokes, first, l.drawing.pen_width, style.low)?;
    }
    // The anchors lean with the drawing, so an italic's joins meet too.
    let slant = font.metrics.slant();
    let anchor = |name: &str, p: Point| {
        let p = slant * p;
        Anchor {
            name: name.to_owned(),
            x: p.x,
            y: p.y,
        }
    };
    let mut glyph = Glyph::new(form.name_for(&l.name), Vec::new(), base.advance);
    glyph.status = base.status;
    glyph.pen = l.drawing.pen.clone();
    glyph.strokes = strokes;
    glyph.strokes.extend(extra);
    // The exit reach (`font join connect`) is a join parameter, not part of
    // the letter's shape: a form that leaves is lengthened by it, and a
    // flat-cut exit end is rounded so the upstroke's ink is kept.
    if form.leaves {
        let plug = Point::new(base.advance, style.height(l.ends.leaves));
        // A flat-cut exit end is rounded so a pointed pen's upstroke keeps
        // its ink and the exit reaches the plug (see `round_exit_end`).
        round_exit_end(&mut glyph.strokes, plug);
        let reach = font.exit_reaches.get(&l.name).copied().unwrap_or(0.0);
        if reach > 0.0 {
            extend_exit_reach(&mut glyph.strokes, reach, plug)?;
        }
    }
    glyph.shapes = l.drawing.shapes.clone();
    glyph.components = l.drawing.parts.clone();
    glyph.anchors = base
        .anchors
        .iter()
        .filter(|a| a.name != ENTRY && a.name != EXIT)
        .cloned()
        .collect();
    // The form that stands alone is entered by nothing. It carries the entry
    // that it would be entered at, so that it counts as a joined form (see
    // `JoinForm::of_glyph`), and no letter before it leaves to meet it.
    let entry_at = entry_at.or_else(|| {
        (form == JoinForm::ALONE).then(|| Point::new(0.0, style.height(l.ends.enters)))
    });
    if let Some(p) = entry_at {
        glyph.anchors.push(anchor(ENTRY, p));
        // An entry drawn from the plug keeps its ink there (see
        // `keep_entry_ink`); the form that stands alone has none drawn.
        if form != JoinForm::ALONE {
            keep_entry_ink(font, &mut glyph, p)?;
        }
    }
    // The `exit` sits on the plug or on the ink, whichever is further left
    // (see `drawn_letter`): the plug where the exit stroke is drawn to
    // leave, or the ink where a flat cut leaves the ink short of it. The
    // ink is read off a drawing made before the exit is placed. The outline
    // is drawn once every anchor is final, because a pen that slows runs on
    // through its plugs (see `expand`). Drawn again, the form is the drawing
    // that it was saved with.
    if let Some(h) = leaves_at {
        let plug_x = (slant * Point::new(base.advance, h)).x;
        let exit_x = ink_max_x(&form_outline(font, &glyph)?).map_or(plug_x, |ink| plug_x.min(ink));
        glyph.anchors.push(Anchor {
            name: EXIT.to_owned(),
            x: exit_x,
            y: h,
        });
    }
    glyph.outline = form_outline(font, &glyph)?;
    Ok(glyph)
}

/// A form's outline: its own drawing, then the parts placed on it.
fn form_outline(font: &Font, glyph: &Glyph) -> Result<Vec<crate::model::Contour>> {
    let mut outline = crate::expand::expand_glyph(
        glyph,
        font.style_of(glyph),
        &font.metrics,
        &crate::expand::ExpandOptions::default(),
    )?;
    for c in &glyph.components {
        if let Some(mark) = font.glyphs.get(&c.base) {
            for contour in &mark.outline {
                outline.push(crate::model::Contour {
                    path: SvgPath::from_bezpath(&(c.affine() * contour.path.to_bezpath()?)),
                });
            }
        }
    }
    Ok(outline)
}

/// The rightmost x of a form's ink: the tip of its exit stroke, where the
/// pen's flat cut stops the ink short of the plug or its round cap carries
/// it past. A neighbour's `entry` anchor is set to meet this point, so a
/// join closes over the ink and not over the empty space that a taper leaves
/// (the layout reads the anchors back; see `loveletter_font::layout`).
fn ink_max_x(outline: &[crate::model::Contour]) -> Option<f64> {
    use kurbo::Shape;
    outline
        .iter()
        .filter_map(|c| c.path.to_bezpath().ok())
        .map(|p| p.bounding_box().x1)
        .reduce(f64::max)
}

/// Whether the first writing stroke is a lead-in drawn as a piece of its
/// own: it starts on the low plug and ends where the next writing stroke
/// starts.
fn lead_in_piece(strokes: &[Stroke], writing: &[usize], pen: f64, low: f64) -> Result<bool> {
    let (Some(&first), Some(&next)) = (writing.first(), writing.get(1)) else {
        return Ok(false);
    };
    let ends = |i: usize| -> Result<Option<(Point, Point)>> {
        let segs = segments(&strokes[i].skeleton.to_bezpath()?);
        Ok(segs
            .first()
            .zip(segs.last())
            .map(|(a, b)| (a.start(), b.end())))
    };
    let (Some((start, end)), Some((next_start, _))) = (ends(first)?, ends(next)?) else {
        return Ok(false);
    };
    Ok((start - Point::new(0.0, low)).hypot() <= pen * 0.5
        && (end - next_start).hypot() <= pen * 0.5)
}

/// The form that a letter drawn to join takes where it starts a run, with
/// no letter before it to come from (the first letter of a word). It is the
/// letter without the lead-in that it is drawn with from the low plug,
/// leaving as it does, and entered nowhere. `None` for a letter with no
/// lead-in to drop: it starts a run as itself, and no form is made for
/// nothing.
fn drawn_start(
    font: &Font,
    style: &JoinStyle,
    l: &Letter,
    choice: Choice,
    leaves: Level,
) -> Result<Option<Glyph>> {
    let base = font.glyph(&l.name)?;
    let Some(&first) = l.drawing.writing.first() else {
        return Ok(None);
    };
    let mut strokes = l.drawing.strokes.clone();
    let pen = l.drawing.pen_width;
    let drawn = strokes.clone();
    // Carry the exit to its plug before the lead-in is dropped, while the way's
    // stroke index still names the drawing's own strokes. A low or high
    // letter already ends on its plug and is left as drawn.
    carry_exit(style, l, choice, base.advance, &mut strokes)?;
    drop_lead_in(&mut strokes, first, pen, style.low)?;
    if strokes == drawn && lead_in_piece(&strokes, &l.drawing.writing, pen, style.low)? {
        // A lead-in drawn as a piece of its own into where the letter
        // begins, past a foot that curls back by it (л, м): it is dropped whole.
        strokes.remove(first);
    }
    if strokes == drawn {
        return Ok(None);
    }
    let slant = font.metrics.slant();
    let exit_y = style.height(leaves);
    let mut glyph = Glyph::new(
        JoinForm::new(None, true).name_for(&l.name),
        Vec::new(),
        base.advance,
    );
    glyph.status = base.status;
    glyph.pen = l.drawing.pen.clone();
    // A flat-cut exit end is rounded so a pointed pen's upstroke keeps its
    // ink and the exit reaches the plug (see `round_exit_end`).
    round_exit_end(&mut strokes, Point::new(base.advance, exit_y));
    glyph.strokes = strokes;
    glyph.shapes = l.drawing.shapes.clone();
    glyph.components = l.drawing.parts.clone();
    glyph.anchors = base
        .anchors
        .iter()
        .filter(|a| a.name != ENTRY && a.name != EXIT)
        .cloned()
        .collect();
    // The `exit` sits on the plug or on the ink, whichever is further left
    // (see `drawn_letter`), read off a drawing made before it is placed;
    // the outline is drawn with it in place (see `build_form`).
    let plug_x = (slant * Point::new(base.advance, exit_y)).x;
    let exit_x = ink_max_x(&form_outline(font, &glyph)?).map_or(plug_x, |ink| plug_x.min(ink));
    glyph.anchors.push(Anchor {
        name: EXIT.to_owned(),
        x: exit_x,
        y: exit_y,
    });
    glyph.outline = form_outline(font, &glyph)?;
    Ok(Some(glyph))
}

/// The form that a letter drawn to join takes where it ends a run, with no
/// letter after it to leave for (the last letter of a word). It is the
/// letter entered as it is, without the lead-out that it is drawn with to
/// the exit plug, ending where the letter naturally ends. A letter with no
/// lead-out to trim (n, s, m: its last stroke ends at the plug as itself)
/// is left as it is, and `None` is returned for it. The caller can then
/// leave it standing as itself. If `even_without_lead_out` is set, the form
/// is made anyway, without its exit anchor, so a word-final letter keeps no
/// exit even though it has no loop lead-out to cut.
fn drawn_end(
    font: &Font,
    style: &JoinStyle,
    l: &Letter,
    choice: Choice,
    enters: Level,
    leaves: Level,
    even_without_lead_out: bool,
) -> Result<Option<Glyph>> {
    let base = font.glyph(&l.name)?;
    let Some(&last) = l.drawing.writing.last() else {
        return Ok(None);
    };
    let mut strokes = l.drawing.strokes.clone();
    let pen = l.drawing.pen_width;
    let drawn = strokes.clone();
    let plug = Point::new(base.advance, style.height(leaves));
    drop_lead_out(&mut strokes, last, pen, plug, style.high)?;
    // Carry the entry from its plug, after the lead-out is trimmed, so the
    // way's stroke index still names the drawing's own strokes. A low or
    // high letter already begins on its plug and is left as drawn.
    carry_entry(style, l, choice, &mut strokes)?;
    if strokes == drawn && !even_without_lead_out {
        return Ok(None);
    }
    let slant = font.metrics.slant();
    let entry = slant * Point::new(0.0, style.height(enters));
    let mut glyph = Glyph::new(
        JoinForm::entered(enters, false).name_for(&l.name),
        Vec::new(),
        base.advance,
    );
    glyph.status = base.status;
    glyph.pen = l.drawing.pen.clone();
    glyph.strokes = strokes;
    glyph.shapes = l.drawing.shapes.clone();
    glyph.components = l.drawing.parts.clone();
    glyph.anchors = base
        .anchors
        .iter()
        .filter(|a| a.name != ENTRY && a.name != EXIT)
        .cloned()
        .collect();
    glyph.anchors.push(Anchor {
        name: ENTRY.to_owned(),
        x: entry.x,
        y: entry.y,
    });
    // Its entry keeps its ink on the plug (see `keep_entry_ink`).
    keep_entry_ink(font, &mut glyph, Point::new(0.0, style.height(enters)))?;
    glyph.outline = form_outline(font, &glyph)?;
    Ok(Some(glyph))
}

/// Cut a stroke at `from` when what runs on past it reaches beyond the
/// letter's right edge: a tail drawn out into the next letter (L's foot
/// flourish), which a join leaving from `from` replaces. Left whole, it
/// runs on into the next letter's counter beside the join.
fn trim_past_edge(stroke: &mut Stroke, from: Point, advance: f64) -> Result<()> {
    let segs = segments(&stroke.skeleton.to_bezpath()?);
    let Some((at, _)) = samples(&segs, 48)
        .into_iter()
        .min_by(|a, b| (a.1 - from).hypot2().total_cmp(&(b.1 - from).hypot2()))
    else {
        return Ok(());
    };
    let rest = cut_start(&segs, at);
    let past = samples(&rest, 24).iter().any(|(_, p)| p.x > advance);
    let kept = cut_end(&segs, at);
    if past && !kept.is_empty() {
        stroke.skeleton = SvgPath::from_bezpath(&path_of(&kept));
        stroke.end = Some(Terminal::Butt);
    }
    Ok(())
}

/// A join drawn as a stroke of its own, where it meets a stroke in the
/// middle: written like the stroke it meets, square at both ends, so it
/// stops at the stroke's middle without poking out of its far side, and at
/// the edge where the neighbour takes over.
fn join_stroke(id: &str, like: &Stroke, curve: CubicBez) -> Stroke {
    let mut path = BezPath::new();
    path.move_to(curve.p0);
    path.curve_to(curve.p1, curve.p2, curve.p3);
    Stroke {
        flourish: None,
        id: id.to_owned(),
        role: if like.role == StrokeRole::Hairline {
            StrokeRole::Stem
        } else {
            like.role
        },
        skeleton: SvgPath::from_bezpath(&path),
        start: Some(Terminal::Butt),
        end: Some(Terminal::Butt),
        width: Default::default(),
    }
}

/// The stroke whose skeleton ends nearest the exit plug: the stroke that a
/// form leaves by. `None` when no stroke has an end (a closed ring or an empty
/// drawing).
fn exit_stroke(strokes: &[Stroke], plug: Point) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, s) in strokes.iter().enumerate() {
        let Ok(path) = s.skeleton.to_bezpath() else {
            continue;
        };
        let segs = segments(&path);
        if let Some(end) = segs.last().map(|s| s.end()) {
            let d = (end - plug).hypot();
            if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                best = Some((d, i));
            }
        }
    }
    best.map(|(_, i)| i)
}

/// Round a joining form's exit end when it is cut flat (a `butt` or a flat
/// cut, or the font's default). On an upstroke, a pointed pen thins the
/// exit to a hairline, and the expander drops the sub-pen tip. So the exit
/// ink stops short of the plug that the skeleton is drawn to. A round cap
/// keeps the ink, so the exit reaches the plug. A round or square end
/// already carries the ink and is left as it is.
fn round_exit_end(strokes: &mut [Stroke], plug: Point) {
    let Some(i) = exit_stroke(strokes, plug) else {
        return;
    };
    if matches!(
        strokes[i].end,
        None | Some(Terminal::Butt | Terminal::Bare) | Some(Terminal::Flat { .. })
    ) {
        strokes[i].end = Some(Terminal::Round);
    }
}

/// How far the ink of a drawn entry may lie from its plug and still meet
/// the letter before it, in font units: the outline's own refit accuracy.
const ENTRY_INK_SLACK: f64 = 0.5;

/// Keep a joining form's entry ink on its plug (`plug`, upright). The entry
/// stroke is the stroke whose skeleton starts nearest the plug. Where the
/// ink stops short of the plug, that stroke is cut flat and the pen ran
/// thin there (a pointed pen's upstroke, a broad nib travelling along its
/// edge, a tapering profile). The expander then dropped the sub-pen tip as
/// a sliver. So its start is rounded, which keeps the ink: the letter
/// before meets ink, not the gap that the tip left. This is read off the
/// form's own drawing, so a start that keeps its ink is left as it is,
/// whatever the pen.
fn keep_entry_ink(font: &Font, glyph: &mut Glyph, plug: Point) -> Result<()> {
    let slanted = font.metrics.slant() * plug;
    if ink_misses(&form_outline(font, glyph)?, slanted) <= ENTRY_INK_SLACK {
        return Ok(());
    }
    let Some(i) = entry_stroke(&glyph.strokes, plug) else {
        return Ok(());
    };
    if matches!(
        glyph.strokes[i].start,
        None | Some(Terminal::Butt | Terminal::Bare) | Some(Terminal::Flat { .. })
    ) {
        glyph.strokes[i].start = Some(Terminal::Round);
    }
    Ok(())
}

/// The stroke whose skeleton starts nearest the entry plug: the stroke that
/// a form is entered by. `None` when no stroke has a start.
fn entry_stroke(strokes: &[Stroke], plug: Point) -> Option<usize> {
    strokes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let path = s.skeleton.to_bezpath().ok()?;
            let start = segments(&path).first()?.start();
            Some(((start - plug).hypot(), i))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}

/// How far `p` lies outside the ink of `outline`, in font units: 0 inside.
fn ink_misses(outline: &[crate::model::Contour], p: Point) -> f64 {
    use kurbo::{ParamCurveNearest, PathEl, Shape};
    let mut whole = BezPath::new();
    for c in outline {
        if let Ok(path) = c.path.to_bezpath() {
            whole.extend(path);
        }
    }
    if whole.winding(p) != 0 {
        return 0.0;
    }
    let mut nearest = f64::INFINITY;
    let (mut first, mut last) = (None, None);
    let mut reach = |a: Point, b: Point| {
        nearest = nearest.min(kurbo::Line::new(a, b).nearest(p, 1e-9).distance_sq.sqrt());
    };
    kurbo::flatten(whole.elements().iter().copied(), 0.1, |el| match el {
        PathEl::MoveTo(q) => {
            first = Some(q);
            last = Some(q);
        }
        PathEl::LineTo(q) => {
            if let Some(a) = last {
                reach(a, q);
            }
            last = Some(q);
        }
        PathEl::ClosePath => {
            if let (Some(a), Some(b)) = (last, first) {
                reach(a, b);
            }
        }
        _ => {}
    });
    nearest
}

/// Lengthen the exit stroke of a form (the stroke whose skeleton ends
/// nearest `plug`) by `reach` font units along its own way. The caller
/// first rounds a flat-cut end where it may (see `round_exit_end` and
/// [`LetterEnds`]). The reach is a join parameter (`font join connect` sets
/// it), kept apart from the letter's shape: the same strokes, drawn longer
/// at the exit only, and applied once. A letter drawn to join is restored
/// whole with its reach on, and the next run reads it from the font again.
/// So the reach that it already carries (see [`reach_piece`]) is taken off
/// before the reach is put on. A run never lengthens a letter twice, and a
/// reach set anew replaces the old one rather than adding to it.
fn extend_exit_reach(strokes: &mut [Stroke], reach: f64, plug: Point) -> Result<()> {
    if reach <= 0.0 {
        return Ok(());
    }
    let Some(i) = exit_stroke(strokes, plug) else {
        return Ok(());
    };
    let s = &mut strokes[i];
    let mut segs = segments(&s.skeleton.to_bezpath()?);
    if reach_piece(&segs, plug) {
        segs.pop();
    }
    let Some(last) = segs.last() else {
        return Ok(());
    };
    let end = last.end();
    let dir = end_tangent(last);
    let dir = if dir.hypot() > 1e-9 {
        dir.normalize()
    } else {
        Vec2::new(1.0, 0.0)
    };
    let mut p = path_of(&segs);
    p.line_to(end + dir * reach);
    s.skeleton = SvgPath::from_bezpath(&p);
    Ok(())
}

/// The way a piece of a skeleton travels at its end.
fn end_tangent(seg: &PathSeg) -> Vec2 {
    match *seg {
        PathSeg::Cubic(c) => c.p3 - c.p2,
        PathSeg::Quad(q) => q.p2 - q.p1,
        PathSeg::Line(l) => l.p1 - l.p0,
    }
}

/// Whether the last piece of an exit stroke is a reach that an earlier run
/// put on ([`extend_exit_reach`]): a straight piece that carries on the way
/// the piece before it ends, running away from the plug. A letter's own last
/// piece runs onto the plug, where it was drawn to join.
fn reach_piece(segs: &[PathSeg], plug: Point) -> bool {
    let [.., before, PathSeg::Line(line)] = segs else {
        return false;
    };
    let tangent = end_tangent(before);
    let along = line.p1 - line.p0;
    if tangent.hypot() < 1e-9 || along.hypot() < 1e-9 {
        return false;
    }
    let (tangent, along) = (tangent.normalize(), along.normalize());
    tangent.cross(along).abs() < 1e-3
        && tangent.dot(along) > 0.0
        && (line.p1 - plug).hypot() > (line.p0 - plug).hypot()
}

/// Whether a letter is built on another letter (an accented letter): its
/// pairs are its base letter's, so the measure scores the base only.
fn built_on_letter(font: &Font, glyph: &Glyph) -> bool {
    glyph.components.iter().any(|c| {
        font.glyphs
            .get(&c.base)
            .is_some_and(|b| !b.is_mark() && !b.name.starts_with(crate::model::MARK_PREFIX))
    })
}

/// Every letter that can join, read and tuned: the letters, their choices,
/// and the ones that could not join with why.
/// The letters that can join, read; their choices; the ones not built on
/// another letter (the partners every pair is scored with); and the ones
/// that could not join with why.
type Tuned = (Vec<Letter>, Vec<Choice>, Vec<usize>, Vec<Skipped>);

fn tuned(font: &Font, style: &JoinStyle, rounds: usize) -> Tuned {
    crate::timing::timed(
        &format!("tune letters at low {} ({rounds} rounds)", style.low),
        || tuned_at(font, style, rounds),
    )
}

fn tuned_at(font: &Font, style: &JoinStyle, rounds: usize) -> Tuned {
    let mut letters = Vec::new();
    let mut skipped = Vec::new();
    let mid = mid_in_use(font);
    crate::timing::timed("read letters (letter_of)", || {
        for g in font.ordered_glyphs().filter(|g| joins_in(font, g)) {
            match letter_of_mid(font, style, &g.name, mid) {
                Ok(l) => letters.push(l),
                Err(e) => skipped.push(Skipped {
                    glyph: g.name.clone(),
                    reason: e.message.clone(),
                }),
            }
        }
    });
    let partners: Vec<usize> = letters
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            font.glyphs
                .get(&l.name)
                .is_some_and(|g| !built_on_letter(font, g))
        })
        .map(|(i, _)| i)
        .collect();
    let first = vec![Choice::default(); letters.len()];
    let choices = if rounds > 0 {
        // Tuning keeps only what it improves: the first ways stand when
        // they score better over every pair.
        let pen = font.style.pen.width;
        let tuned = crate::timing::timed("tune ways", || tune(&letters, &partners, pen, rounds));
        let (tw, tm) = worst_and_median(&letters, &tuned, &partners, pen);
        let (fw, fm) = worst_and_median(&letters, &first, &partners, pen);
        if tw + tm <= fw + fm { tuned } else { first }
    } else {
        first
    };
    (letters, choices, partners, skipped)
}

/// A pair that still scores worse than this after normalising gets an
/// alternate entry form of its right letter, when one meets that left
/// letter clearly better.
pub const ALTERNATE_ABOVE: f64 = 8.0;

/// How much better an alternate must score than the standard form to be
/// worth a glyph.
const ALTERNATE_GAIN: f64 = 1.5;

/// The alternate entries that the pairs that stay bad call for: for each right
/// letter and entry height, the ways in that meet some left letters
/// clearly better than its standard way, each with those left letters.
fn alternates_wanted(
    letters: &[Letter],
    choices: &[Choice],
    partners: &[usize],
    pen: f64,
) -> BTreeMap<(usize, Level, usize), Vec<usize>> {
    let extents: Vec<(f64, f64, f64)> = partners
        .iter()
        .map(|&i| (letters[i].left, letters[i].right, letters[i].advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let mut wanted: BTreeMap<(usize, Level, usize), Vec<usize>> = BTreeMap::new();
    for &a in partners {
        let Some(ha) = letters[a].exit_half(choices[a].exit) else {
            continue;
        };
        let from = letters[a].ends.leaves;
        for &b in partners {
            let standard = choices[b].entry[from.index()];
            let Some(hb) = letters[b].entry_half(from, standard) else {
                continue;
            };
            let now = score(&ha, letters[a].advance, &hb, pen, usual).score;
            if now <= ALTERNATE_ABOVE {
                continue;
            }
            let best = (0..letters[b].entries[from.index()].len())
                .filter(|&w| w != standard)
                .filter_map(|w| {
                    letters[b]
                        .entry_half(from, w)
                        .map(|hb| (w, score(&ha, letters[a].advance, &hb, pen, usual).score))
                })
                .min_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((w, better)) = best
                && better < now - ALTERNATE_GAIN
            {
                wanted.entry((b, from, w)).or_default().push(a);
            }
        }
    }
    wanted
}

/// An alternate entry form that a run draws, for a pair that stays bad. It
/// holds the letter that it is a form of (an index into the tuned letters),
/// the height that it is entered from and the way, its number (as its name
/// shows), the letters before it that select it, and the letters built on
/// that letter, which take the same alternate after the same letters.
struct AlternatePlan {
    of: usize,
    from: Level,
    way: usize,
    n: u8,
    lefts: Vec<String>,
    followers: Vec<usize>,
}

/// The alternates that a run draws, numbered per letter in the order that
/// the pairs call for them. Their names, and the tuning that their letters
/// carry, are read from this, whether or not they are drawn.
fn alternate_plan(
    font: &Font,
    style: &JoinStyle,
    letters: &[Letter],
    choices: &[Choice],
    partners: &[usize],
    mid: bool,
) -> Vec<AlternatePlan> {
    let wanted = alternates_wanted(letters, choices, partners, font.style.pen.width);
    let mut numbered: BTreeMap<usize, u8> = BTreeMap::new();
    let mut plan = Vec::new();
    for ((b, from, way), lefts) in wanted {
        let drawn = font
            .glyphs
            .get(&letters[b].name)
            .and_then(|g| drawn_to_join_mid(font, style, g, mid));
        if drawn.is_some() {
            continue;
        }
        let n = numbered.entry(b).or_insert(0);
        if *n == u8::MAX {
            continue;
        }
        *n += 1;
        // An accented letter follows its base: it takes the same alternate
        // after the same letters.
        let followers = letters
            .iter()
            .enumerate()
            .filter(|(i, l)| {
                *i != b
                    && l.drawing.source == letters[b].name
                    && way < l.entries[from.index()].len()
            })
            .map(|(i, _)| i)
            .collect();
        plan.push(AlternatePlan {
            of: b,
            from,
            way,
            n: *n,
            lefts: lefts.iter().map(|&a| letters[a].name.clone()).collect(),
            followers,
        });
    }
    plan
}

/// What separates the tuning from the letter's drawing in a form's
/// `letter_drawing` ([`Glyph::joins_drawn_from`]). After it comes the
/// [`tuning_stamp`] that the form was drawn with, or [`JUDGED`] on a
/// capital's form. A form without it was drawn by an older Loveletter,
/// which recorded no tuning. A run draws such a form again, tuned with the
/// whole set.
const WAYS: &str = " ways ";
/// After the tuning of a form drawn alone (`font join on --glyph`, or the
/// forms that follow a letter's edit): tuned against the others as they
/// stood, while the others were not tuned against it. While such a form
/// stands, a run tunes every letter again (nothing counts as final without
/// that). The run leaves the form as it is when its tuning matches the
/// tuning of the whole set. A run that draws nothing writes nothing, not
/// even a record.
const TUNED_ALONE: &str = " alone";
/// The mark on the tuning of a form drawn as the follow of an edit
/// ([`LetterEnds::AsDrawn`]) for a letter drawn to join: the letter's ends
/// were left as drawn, not rounded onto their plugs as a join run rounds
/// them. Such a form stands in for the letter only until the next join run,
/// which draws the letter again however its tuning compares.
const AS_DRAWN: &str = " as drawn";
/// A capital's form is judged against the letters after it rather than
/// tuned, so it carries no tuning: it is judged again whenever a letter's
/// forms are drawn again, or its own drawing changes.
const JUDGED: &str = "judged";

/// The tuning that a form's `letter_drawing` carries, without the mark of a
/// form tuned alone: what a run compares with the tuning that it would give.
fn ways_of(letter_drawing: &str) -> &str {
    letter_drawing
        .strip_suffix(TUNED_ALONE)
        .unwrap_or(letter_drawing)
}

/// The [`AS_DRAWN`] mark when `ends` leaves the ends of `letter` as drawn
/// and that makes a difference: the letter is drawn to join, and drawn
/// with its ends kept it would come out differently (an end falls short of
/// its plug, which a join run rounds). A letter whose ends sit on their
/// plugs draws the same either way, so its forms are as a join run draws
/// them, and the mark would only make the next run draw them again. Nothing
/// for any other letter, or for a join run.
fn as_drawn_mark(
    font: &Font,
    style: &JoinStyle,
    letter: &str,
    ends: LetterEnds,
    mid: bool,
) -> &'static str {
    if ends != LetterEnds::AsDrawn {
        return "";
    }
    let Some(g) = font.glyphs.get(letter) else {
        return "";
    };
    let Some((enters, leaves)) = drawn_to_join_mid(font, style, g, mid) else {
        return "";
    };
    let as_drawn = drawn_letter(font, style, g, enters, leaves, LetterEnds::AsDrawn);
    let kept = drawn_letter(font, style, g, enters, leaves, LetterEnds::KeepInk);
    // A rounded end changes the stroke's terminal as well as the outline,
    // and under a pointed pen the outline alone may hardly move.
    match (as_drawn, kept) {
        (Ok(a), Ok(k))
            if a.strokes == k.strokes
                && a.anchors == k.anchors
                && crate::ops::same_drawing(&a.outline, &k.outline) =>
        {
            ""
        }
        _ => AS_DRAWN,
    }
}

/// The tuning that a letter's forms are drawn with beyond its own drawing,
/// as one fingerprint. It covers its way out and its ways in from each
/// height, the heights in use, and the alternate entries that it gets (each
/// by its height, its way and its number). Its forms are drawn from the
/// letter, the join style and this alone. So a letter whose forms carry the
/// tuning that this run gives it stands, and a run draws only the letters
/// whose tuning moved.
fn tuning_stamp(choice: Choice, levels: &[Level], alternates: &[(Level, usize, u8)]) -> String {
    let heights: Vec<usize> = levels.iter().map(|l| l.index()).collect();
    let alternates: Vec<(usize, usize, u8)> = alternates
        .iter()
        .map(|(from, way, n)| (from.index(), *way, *n))
        .collect();
    let text = format!(
        "{} {:?} {heights:?} {alternates:?}",
        choice.exit, choice.entry
    );
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    crate::join_marks::fnv(&mut h, text.as_bytes());
    format!("{h:016x}")
}

/// A form's `letter_drawing`: its letter's drawing and the tuning that it
/// was drawn with (see [`WAYS`]).
fn drawn_with_ways(letter_drawing: &str, ways: &str) -> String {
    format!("{letter_drawing}{WAYS}{ways}")
}

/// Every form of every letter that can join, tuned together. It includes
/// the alternate entry forms that the pairs that stay bad call for, with
/// the letters before each one that select it, and the letters whose forms
/// stand.
struct AllForms {
    /// Each letter drawn, with its forms.
    drawn: Vec<(String, Vec<Glyph>)>,
    skipped: Vec<Skipped>,
    /// Each alternate by name, with the letters before it that select it.
    alternates: BTreeMap<String, Vec<String>>,
    /// The letters whose forms stand as they are and were not drawn. Their
    /// forms carry the drawing that they were drawn from, the joins as a
    /// whole and the tuning that this run gives the letter. So drawing them
    /// again would draw the same. Only set on a run that leaves forms
    /// standing.
    standing: Vec<String>,
    /// Capitals left apart as they were judged, from their record.
    apart: Vec<Skipped>,
}

fn all_forms(font: &Font, style: &JoinStyle, tune_ways: bool, ends: LetterEnds) -> AllForms {
    all_forms_tuned(font, style, tune_ways, None, false, ends)
}

/// [`all_forms`], with the letters already read and tuned for `style` when
/// `ready` holds them (as [`chosen_style`] tuned them to choose it).
///
/// With `standing_kept`, on a font joined by this engine for these joins, a
/// letter is not drawn (`standing`) when its forms carry its drawing and
/// the tuning that this run gives it. The run tunes every letter, as a
/// whole run does, and draws only the letters whose forms would come out
/// differently. That costs the drawing of those letters, not of the whole
/// font. The capitals are judged against the letters after them, so they
/// are judged again whenever a lowercase letter is drawn. With every
/// lowercase letter standing, a capital whose record carries its own
/// drawing is left as judged.
fn all_forms_tuned(
    font: &Font,
    style: &JoinStyle,
    tune_ways: bool,
    ready: Option<Tuned>,
    standing_kept: bool,
    ends: LetterEnds,
) -> AllForms {
    let style = *style;
    let (letters, choices, partners, mut skipped) =
        ready.unwrap_or_else(|| tuned(font, &style, if tune_ways { 2 } else { 0 }));
    let levels = levels_in_use(font);
    let mid = levels.contains(&Level::Mid);
    let plan = if tune_ways {
        alternate_plan(font, &style, &letters, &choices, &partners, mid)
    } else {
        Vec::new()
    };
    // The tuning each letter's forms carry.
    let tunings: Vec<String> = (0..letters.len())
        .map(|i| {
            let mut alternates: Vec<(Level, usize, u8)> = plan
                .iter()
                .filter(|p| p.of == i || p.followers.contains(&i))
                .map(|p| (p.from, p.way, p.n))
                .collect();
            alternates.sort_by_key(|(from, way, n)| (from.index(), *way, *n));
            alternates.dedup();
            tuning_stamp(choices[i], &levels, &alternates)
        })
        .collect();
    let joins = joins_stamp(font, &style, tune_ways);
    let mut forms_in_font: BTreeMap<&str, Vec<&Glyph>> = BTreeMap::new();
    for g in font.glyphs.values() {
        if let Some((of, _)) = JoinForm::of_glyph(g) {
            forms_in_font.entry(of).or_default().push(g);
        }
    }
    let may_stand = standing_kept && font.join_engine == JOIN_ENGINE && is_joined(font);
    // Whether every form of `name` carries `drawing` (the tuning it was
    // drawn with included, alone or not) and these joins.
    let stands = |name: &str, drawing: &str| -> bool {
        forms_in_font.get(name).is_some_and(|forms| {
            forms.iter().all(|f| {
                f.joins_drawn_from.as_ref().is_some_and(|from| {
                    from.joins == joins && ways_of(&from.letter_drawing) == drawing
                })
            })
        })
    };
    let standing: BTreeSet<usize> = if may_stand {
        (0..letters.len())
            .filter(|&i| {
                font.glyphs.get(&letters[i].name).is_some_and(|g| {
                    stands(
                        &letters[i].name,
                        &drawn_with_ways(&letter_drawn(font, g), &tunings[i]),
                    )
                })
            })
            .collect()
    } else {
        BTreeSet::new()
    };
    let mut out = Vec::new();
    // Every letter's forms are drawn side by side, the standing ones left
    // as they are.
    let drawn: Vec<Option<Result<Vec<Glyph>>>> = crate::timing::timed_sized(
        "draw forms (letter_glyphs)",
        || {
            use rayon::prelude::*;
            letters
                .par_iter()
                .zip(choices.par_iter())
                .enumerate()
                .map(|(i, (l, c))| {
                    (!standing.contains(&i))
                        .then(|| letter_glyphs(font, &style, l, *c, &levels, ends))
                })
                .collect()
        },
        |drawn: &Vec<Option<Result<Vec<Glyph>>>>| {
            format!(
                "{} letters, {} forms; {} letters stand",
                drawn.iter().flatten().count(),
                drawn
                    .iter()
                    .flatten()
                    .map(|f| f.as_ref().map_or(0, Vec::len))
                    .sum::<usize>(),
                standing.len()
            )
        },
    );
    for (l, forms) in letters.iter().zip(drawn) {
        match forms {
            Some(Ok(forms)) => out.push((l.name.clone(), forms)),
            Some(Err(e)) => skipped.push(Skipped {
                glyph: l.name.clone(),
                reason: e.message.clone(),
            }),
            None => {}
        }
    }
    let mut alternates = BTreeMap::new();
    for p in &plan {
        for &i in std::iter::once(&p.of).chain(&p.followers) {
            let name = &letters[i].name;
            // A standing letter keeps the alternates it has, as drawn.
            if standing.contains(&i) {
                for leaves in [true, false] {
                    let form = JoinForm::entered(p.from, leaves)
                        .alternate(p.n)
                        .name_for(name);
                    if font
                        .glyphs
                        .get(&form)
                        .is_some_and(|g| JoinForm::of_glyph(g).is_some())
                    {
                        alternates.insert(form, p.lefts.clone());
                    }
                }
                continue;
            }
            let mut choice = choices[i];
            choice.entry[p.from.index()] = p.way;
            for leaves in [true, false] {
                let form = JoinForm::entered(p.from, leaves).alternate(p.n);
                if let Ok(glyph) = build_form(font, &style, &letters[i], choice, form)
                    && let Some((_, forms)) = out.iter_mut().find(|(x, _)| x == name)
                {
                    alternates.insert(glyph.name.clone(), p.lefts.clone());
                    forms.push(glyph);
                }
            }
        }
    }
    // The capitals, read against the lowercase letters as drawn here. With
    // every lowercase letter standing, the letters after a capital are as
    // they were when it was judged. So a capital whose record carries its
    // own drawing is left as judged, joined or apart.
    let skip: BTreeSet<String> = if may_stand && standing.len() == letters.len() {
        font.ordered_glyphs()
            .filter(|g| leads(g))
            .filter(|g| {
                let drawn = letter_drawn(font, g);
                if forms_in_font.contains_key(g.name.as_str()) {
                    stands(&g.name, &drawn_with_ways(&drawn, JUDGED))
                } else {
                    g.joins_drawn_from.as_ref().is_some_and(|from| {
                        from.joins == joins && from.letter_drawing == drawn && from.apart.is_some()
                    })
                }
            })
            .map(|g| g.name.clone())
            .collect()
    } else {
        BTreeSet::new()
    };
    let (capitals, judged_apart) = crate::timing::timed("draw capital forms", || {
        capital_forms(font, &style, &letters, &choices, &partners, &out, &skip)
    });
    out.extend(capitals);
    skipped.extend(judged_apart);
    let mut standing: Vec<String> = standing.iter().map(|&i| letters[i].name.clone()).collect();
    let mut apart = Vec::new();
    for name in &skip {
        if forms_in_font.contains_key(name.as_str()) {
            standing.push(name.clone());
        } else if let Some(why) = font
            .glyphs
            .get(name)
            .and_then(|g| g.joins_drawn_from.as_ref())
            .and_then(|from| from.apart.clone())
        {
            apart.push(Skipped {
                glyph: name.clone(),
                reason: why,
            });
        }
    }
    // Every form records what it was drawn from: its letter as the font
    // will hold it (a letter drawn to join is restored whole, as drawn
    // here), the joins as a whole, and the tuning that it got (a capital is
    // judged, not tuned).
    let tuning_of: BTreeMap<&str, &str> = letters
        .iter()
        .zip(&tunings)
        .map(|(l, t)| (l.name.as_str(), t.as_str()))
        .collect();
    for (letter, forms) in &mut out {
        let drawn = forms
            .iter()
            .find(|g| &g.name == letter)
            .or_else(|| font.glyphs.get(letter))
            .map(|g| letter_drawn(font, g));
        if let Some(drawn) = drawn {
            let ways = tuning_of.get(letter.as_str()).copied().unwrap_or(JUDGED);
            let ways = format!("{ways}{}", as_drawn_mark(font, &style, letter, ends, mid));
            stamp_forms(forms, &drawn_with_ways(&drawn, &ways), &joins);
        }
    }
    // A letter built on one of the letters that an alternate follows selects it
    // too: an accented letter leaves as its base does.
    for lefts in alternates.values_mut() {
        let more: Vec<String> = letters
            .iter()
            .filter(|l| l.drawing.source != l.name && lefts.contains(&l.drawing.source))
            .map(|l| l.name.clone())
            .collect();
        for m in more {
            if !lefts.contains(&m) {
                lefts.push(m);
            }
        }
    }
    AllForms {
        drawn: out,
        skipped,
        alternates,
        standing,
        apart,
    }
}

/// The worst and the median score over every pair of `partners`, the
/// letters joined as `choices` gives.
fn worst_and_median(
    letters: &[Letter],
    choices: &[Choice],
    partners: &[usize],
    pen: f64,
) -> (f64, f64) {
    let extents: Vec<(f64, f64, f64)> = partners
        .iter()
        .map(|&i| (letters[i].left, letters[i].right, letters[i].advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let mut scores = Vec::new();
    for &a in partners {
        let Some(ha) = letters[a].exit_half(choices[a].exit) else {
            continue;
        };
        let from = letters[a].ends.leaves;
        for &b in partners {
            if let Some(hb) = letters[b].entry_half(from, choices[b].entry[from.index()]) {
                scores.push(score(&ha, letters[a].advance, &hb, pen, usual).score);
            }
        }
    }
    if scores.is_empty() {
        return (f64::INFINITY, f64::INFINITY);
    }
    scores.sort_by(f64::total_cmp);
    (scores[scores.len() - 1], scores[scores.len() / 2])
}

/// The low join height at which the font's own pairs join best. Each
/// candidate (from half a pen width up to a fifth of the x-height) is tuned
/// over every pair, and the one whose worst and median pair together score
/// best is kept. The rest of the style is read off the font.
pub fn chosen_style(font: &Font) -> JoinStyle {
    chosen_style_tuned(font).0
}

/// [`chosen_style`], with the letters as tuned at the chosen height (two
/// rounds, as [`all_forms`] tunes them): `None` when no height was tried.
fn chosen_style_tuned(font: &Font) -> (JoinStyle, Option<Tuned>) {
    let base = derived_style(font);
    let pen = font.style.pen.width;
    let xh = font.metrics.x_height;
    // No higher than a fifth of the x-height: a join that meets a stem
    // higher up crosses it where a crossbar would (t, f) and looks like one.
    let mut lows: Vec<f64> = [pen * 0.5, xh * 0.1, xh * 0.15, xh * 0.2]
        .into_iter()
        .map(|v| v.max(pen * 0.5).round())
        .collect();
    lows.sort_by(f64::total_cmp);
    lows.dedup();
    // Each height is tuned on its own, side by side. The best is picked in
    // order, as a run of one height after another would pick it.
    let measured: Vec<(f64, f64, f64, Tuned)> = {
        use rayon::prelude::*;
        lows.par_iter()
            .map(|&low| {
                let style = JoinStyle { low, ..base };
                let t = tuned(font, &style, 2);
                let (worst, median) = worst_and_median(&t.0, &t.1, &t.2, pen);
                (low, worst, median, t)
            })
            .collect()
    };
    let mut best: Option<(f64, f64, f64, Tuned)> = None;
    for (low, worst, median, t) in measured {
        // The worst pair and the run of ordinary pairs both count.
        let better = best
            .as_ref()
            .is_none_or(|(w, m, _, _)| worst + median < w + m - 1e-6);
        if better {
            best = Some((worst, median, low, t));
        }
    }
    let style = JoinStyle {
        low: best.as_ref().map_or(base.low, |b| b.2),
        chosen: true,
        ..base
    };
    // Whether the style was chosen plays no part in how its letters tune.
    (style, best.map(|b| b.3))
}

/// What a letter joins with: its five forms. For a letter drawn to join,
/// it is the letter itself carrying its anchors, plus its two forms entered
/// from the other height. A letter that was drawn to join and is no longer
/// comes back without its anchors.
fn letter_glyphs(
    font: &Font,
    style: &JoinStyle,
    l: &Letter,
    choice: Choice,
    levels: &[Level],
    ends: LetterEnds,
) -> Result<Vec<Glyph>> {
    let base = font.glyph(&l.name)?;
    // A capital only leaves: its one form.
    if leads(base) {
        return Ok(vec![build_form(
            font,
            style,
            l,
            choice,
            JoinForm::new(None, true),
        )?]);
    }
    if let Some((enters, leaves)) =
        drawn_to_join_mid(font, style, base, levels.contains(&Level::Mid))
    {
        let mut out = vec![drawn_letter(font, style, base, enters, leaves, ends)?];
        for f in drawn_forms(enters, levels) {
            out.push(build_form(font, style, l, choice, f)?);
        }
        out.extend(drawn_start(font, style, l, choice, leaves)?);
        // A low-entry letter drawn to join is the low form that leaves, so
        // the base glyph is its mid-word form. The word-end form (entered
        // low, no exit) is drawn beside it, whether or not there is a loop
        // lead-out to trim, so a word-final letter keeps no exit. The
        // mid-word form is drawn as its own glyph, so that the base letter
        // can stand alone. A letter entered elsewhere keeps its forms as they
        // were: its mid-word form is the form entered at its own height that
        // leaves, drawn beside the base letter.
        if enters == Level::Low {
            out.push(build_form(
                font,
                style,
                l,
                choice,
                JoinForm::entered(Level::Low, true),
            )?);
            out.extend(drawn_end(font, style, l, choice, enters, leaves, true)?);
        } else {
            out.push(build_form(
                font,
                style,
                l,
                choice,
                JoinForm::entered(enters, true),
            )?);
            out.extend(drawn_end(font, style, l, choice, enters, leaves, false)?);
        }
        // A word of one letter: no lead-in, no way out.
        out.push(build_form(font, style, l, choice, JoinForm::ALONE)?);
        return Ok(out);
    }
    // Each form is drawn from the letter alone, so the forms are drawn side
    // by side. They are kept in order, and the first form that fails, in
    // that order, gives the error.
    let mut out = {
        use rayon::prelude::*;
        let forms: Vec<JoinForm> = entered_forms(levels)
            .into_iter()
            .chain([JoinForm::ALONE])
            .collect();
        forms
            .into_par_iter()
            .map(|f| build_form(font, style, l, choice, f))
            .collect::<Vec<Result<Glyph>>>()
            .into_iter()
            .collect::<Result<Vec<Glyph>>>()?
    };
    if base
        .anchors
        .iter()
        .any(|a| a.name == ENTRY || a.name == EXIT)
    {
        let mut plain = base.clone();
        plain.anchors.retain(|a| a.name != ENTRY && a.name != EXIT);
        redraw_if_paced(font, &mut plain)?;
        out.push(plain);
    }
    Ok(out)
}

/// One letter read and tuned against the font's other letters as their
/// forms stand, with what its alternates are scored against.
struct Retuned<'a> {
    style: JoinStyle,
    letter: Letter,
    choice: Choice,
    partners: Vec<&'a DrawnLetter>,
    usual: f64,
}

/// Every letter whose forms are all in the font, as they are drawn: what
/// one letter is tuned against ([`forms_of_among`]). Read once for every
/// letter that a run draws again.
fn drawn_partners_of(font: &Font) -> Vec<DrawnLetter> {
    crate::timing::timed_sized(
        "read partners (drawn_partners)",
        || drawn_partners(font, &join_style(font)),
        |p: &Vec<DrawnLetter>| format!("{} partners", p.len()),
    )
}

fn retune<'a>(font: &Font, letter: &str, drawn: &'a [DrawnLetter]) -> Result<Retuned<'a>> {
    let style = join_style(font);
    let l = letter_of(font, &style, letter)?;
    let pen = font.style.pen.width;
    // The partners as their forms are drawn now, the letter itself left
    // out: it is read fresh from `l`, and its own (stale) forms must not
    // score against themselves while this run redraws them.
    let partners: Vec<&DrawnLetter> = drawn.iter().filter(|p| p.name != letter).collect();
    let extents: Vec<(f64, f64, f64)> = partners
        .iter()
        .filter(|p| !p.leads_only)
        .map(|p| (p.left, p.right, p.advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let mut choice = Choice::default();
    let leaves = l.ends.leaves;
    let worst_exit = |way: usize| {
        let Some(ha) = l.exit_half(way) else {
            return f64::INFINITY;
        };
        partners
            .iter()
            .filter_map(|p| p.entries[leaves.index()].as_ref())
            .map(|hb| score(&ha, l.advance, hb, pen, usual).score)
            .fold(0.0, f64::max)
    };
    if let Some(best) = (0..l.exits.len()).min_by(|&x, &y| worst_exit(x).total_cmp(&worst_exit(y)))
    {
        choice.exit = best;
    }
    for from in Level::ALL {
        let worst_entry = |way: usize| {
            let Some(hb) = l.entry_half(from, way) else {
                return f64::INFINITY;
            };
            partners
                .iter()
                .filter(|p| p.leaves == from && !p.leads_only)
                .filter_map(|p| {
                    p.exit
                        .as_ref()
                        .map(|ha| score(ha, p.advance, &hb, pen, usual).score)
                })
                .fold(0.0, f64::max)
        };
        let ways = l.entries[from.index()].len();
        if let Some(best) = (0..ways).min_by(|&x, &y| worst_entry(x).total_cmp(&worst_entry(y))) {
            choice.entry[from.index()] = best;
        }
    }
    Ok(Retuned {
        style,
        letter: l,
        choice,
        partners,
        usual,
    })
}

/// Every form of one letter, tuned against the font's other letters as
/// their forms stand, including its alternate entries. Each alternate that
/// the font lists meets the letters before it that select it in the best
/// way that the letter can. `ends` says whether a letter drawn to join may
/// have its ends rounded (see [`LetterEnds`]).
fn forms_of(font: &Font, letter: &str, ends: LetterEnds) -> Result<Vec<Glyph>> {
    forms_of_among(font, letter, &drawn_partners_of(font), ends)
}

/// [`forms_of`], with the partners already read (`drawn`,
/// [`drawn_partners_of`]): a run that draws several letters again reads the
/// partners once.
fn forms_of_among(
    font: &Font,
    letter: &str,
    drawn: &[DrawnLetter],
    ends: LetterEnds,
) -> Result<Vec<Glyph>> {
    let Retuned {
        style,
        letter: l,
        choice,
        partners,
        usual,
    } = retune(font, letter, drawn)?;
    let pen = font.style.pen.width;
    let levels = levels_in_use(font);
    let mut out = letter_glyphs(font, &style, &l, choice, &levels, ends)?;
    // The forms record the letter as it stands (a one-letter run leaves the
    // letter itself as it is), the joins that they were drawn for, and the
    // tuning that they got, marked as tuned alone. The next whole run tunes
    // the letter with the whole set, and leaves the forms as they are when
    // that tuning is the same.
    let stamp = |out: &mut Vec<Glyph>, alternates: &[(Level, usize, u8)]| -> Result<()> {
        let joins = joins_stamp(font, &style, true);
        let drawn = letter_drawn(font, font.glyph(letter)?);
        let ways = format!(
            "{}{}{TUNED_ALONE}",
            tuning_stamp(choice, &levels, alternates),
            as_drawn_mark(font, &style, letter, ends, levels.contains(&Level::Mid))
        );
        stamp_forms(out, &drawn_with_ways(&drawn, &ways), &joins);
        Ok(())
    };
    // A letter drawn to join carries its joins itself: no alternates.
    if font
        .glyphs
        .get(letter)
        .and_then(|g| drawn_to_join_mid(font, &style, g, levels.contains(&Level::Mid)))
        .is_some()
    {
        stamp(&mut out, &[])?;
        return Ok(out);
    }
    let mut alternates: Vec<(Level, usize, u8)> = Vec::new();
    for (name, lefts) in &font.join_alternates {
        let Some((of, form)) = JoinForm::of_name(name) else {
            continue;
        };
        let Some(from) = form.from else {
            continue;
        };
        if of != letter {
            continue;
        }
        let worst = |way: usize| {
            let Some(hb) = l.entry_half(from, way) else {
                return f64::INFINITY;
            };
            partners
                .iter()
                .filter(|p| lefts.contains(&p.name))
                .filter_map(|p| {
                    p.exit
                        .as_ref()
                        .map(|ha| score(ha, p.advance, &hb, pen, usual).score)
                })
                .fold(0.0, f64::max)
        };
        let ways = l.entries[from.index()].len();
        let Some(way) = (0..ways).min_by(|&x, &y| worst(x).total_cmp(&worst(y))) else {
            continue;
        };
        let mut alt = choice;
        alt.entry[from.index()] = way;
        out.push(build_form(font, &style, &l, alt, form)?);
        alternates.push((from, way, form.alt));
    }
    alternates.sort_by_key(|(from, way, n)| (from.index(), *way, *n));
    alternates.dedup();
    stamp(&mut out, &alternates)?;
    Ok(out)
}

/// A joined letter as its forms are drawn: its tail out, its tails in from
/// each of the three heights, its ink extent and advance.
struct DrawnLetter {
    name: String,
    advance: f64,
    left: f64,
    right: f64,
    leaves: Level,
    exit: Option<Half>,
    entries: [Option<Half>; 3],
    /// The glyphs of the way out and the three ways in, low, mid and high.
    exit_form: String,
    entry_forms: [String; 3],
    /// A capital: it leaves and is never entered.
    leads_only: bool,
}

/// The half that a form's anchor names: the stroke whose end (`exit`) or
/// start (`entry`) lies past the anchor by the overlap, with its last or
/// first piece as the tail, and the rest of the form's strokes as the ink
/// beside it.
fn half_of(font: &Font, form: &Glyph, exit: bool) -> Option<(Half, f64)> {
    let anchor = form
        .anchors
        .iter()
        .find(|a| a.name == if exit { EXIT } else { ENTRY })?;
    let at = font.metrics.slant().inverse() * Point::new(anchor.x, anchor.y);
    let style_of = font.style_of(form);
    let mut best: Option<(f64, usize, Vec<PathSeg>)> = None;
    let mut ink: Vec<Vec<PathSeg>> = Vec::new();
    for (i, s) in form.strokes.iter().enumerate() {
        let segs = segments(&s.skeleton.to_bezpath().ok()?);
        let end = if exit {
            segs.last().map(|s| s.end())
        } else {
            segs.first().map(|s| s.start())
        };
        if let Some(end) = end {
            let d = (end - at).hypot();
            if best.as_ref().is_none_or(|(bd, _, _)| d < *bd) {
                best = Some((d, i, segs.clone()));
            }
        }
        ink.push(segs);
    }
    let (_, i, segs) = best?;
    let stroke = std::sync::Arc::new(segs.clone());
    let tail = if exit { segs.last()? } else { segs.first()? };
    let curve = match *tail {
        PathSeg::Cubic(c) => c,
        PathSeg::Quad(q) => q.raise(),
        PathSeg::Line(l) => CubicBez::new(
            l.p0,
            l.p0.lerp(l.p1, 1.0 / 3.0),
            l.p0.lerp(l.p1, 2.0 / 3.0),
            l.p1,
        ),
    };
    // A letter drawn to join has no tail of its own: its last (or first)
    // piece is read only near the edge, where a tail would be.
    let pen = font.style.pen.width;
    let length = (curve.p3 - curve.p0).hypot();
    let mut rest: Vec<PathSeg> = if exit {
        segs[..segs.len() - 1].to_vec()
    } else {
        segs[1..].to_vec()
    };
    let curve = if length > pen * 2.0 {
        let share = (pen * 1.5 / length).min(1.0);
        // The rest of the piece stays ink.
        if exit {
            rest.push(PathSeg::Cubic(curve.subsegment(0.0..1.0 - share)));
            curve.subsegment(1.0 - share..1.0)
        } else {
            rest.insert(0, PathSeg::Cubic(curve.subsegment(share..1.0)));
            curve.subsegment(0.0..share)
        }
    } else {
        curve
    };
    ink[i] = rest;
    let (left, right) = band_extent(&ink, font.metrics.x_height);
    let contact = if exit { curve.p0 } else { curve.p3 };
    let width = crate::expand::effective_pen(form, &form.strokes[i], style_of).width;
    Some((
        Half {
            curve,
            contact,
            ink: std::sync::Arc::new(Ink::of(&ink)),
            width,
            extent: if exit { right } else { left },
            stroke,
        },
        at.y,
    ))
}

/// Every letter whose forms are all in the font, as they are drawn.
fn drawn_partners(font: &Font, style: &JoinStyle) -> Vec<DrawnLetter> {
    let mut out = Vec::new();
    for g in font
        .ordered_glyphs()
        .filter(|g| (joins_in(font, g) || leads(g)) && !built_on_letter(font, g))
    {
        let form = |f: JoinForm| {
            font.glyphs
                .get(&f.name_for(&g.name))
                .filter(|x| JoinForm::of_glyph(x).is_some())
        };
        // A capital that leads: its one form, never entered.
        if leads(g) {
            let Some(out_form) = form(JoinForm::new(None, true)) else {
                continue;
            };
            let exit = half_of(font, out_form, true);
            let exit_y = exit.as_ref().map(|h| h.1);
            let exit = exit.map(|h| h.0);
            let (left, right) = band_extent(
                &[g.strokes
                    .iter()
                    .filter_map(|s| s.skeleton.to_bezpath().ok())
                    .flat_map(|p| segments(&p))
                    .collect()],
                font.metrics.x_height,
            );
            out.push(DrawnLetter {
                name: g.name.clone(),
                advance: g.advance,
                left,
                right: exit.as_ref().map_or(right, |h| h.extent),
                leaves: side_at(exit_y, style),
                exit,
                entries: [None, None, None],
                exit_form: out_form.name.clone(),
                entry_forms: [g.name.clone(), g.name.clone(), g.name.clone()],
                leads_only: true,
            });
            continue;
        }
        // A letter drawn to join leaves and is entered as itself at its own
        // height, and through a form from each of the others.
        let xh = font.metrics.x_height;
        let at = |a: &Anchor| {
            Level::of(
                (font.metrics.slant().inverse() * Point::new(a.x, a.y)).y,
                0.0,
                xh,
            )
        };
        let own = g.anchors.iter().find(|a| a.name == ENTRY).map(at);
        let drawn_own = own.filter(|_| g.anchors.iter().any(|a| a.name == EXIT));
        // A letter drawn to the middle plug joins through its mid form (its
        // strokes carried to the middle), not the base glyph drawn at the
        // low plug; a low or high letter joins as itself.
        let own_form = |level: Level| -> Option<&Glyph> {
            if level == Level::Mid {
                form(JoinForm::entered(Level::Mid, true))
            } else {
                Some(g)
            }
        };
        let leaves_own = g.anchors.iter().find(|a| a.name == EXIT).map(at);
        let out_form = match drawn_own {
            Some(level) if leaves_own == Some(Level::Mid) => form(JoinForm::entered(level, true)),
            Some(_) => Some(g),
            None => form(JoinForm::new(None, true)),
        };
        let Some(out_form) = out_form else {
            continue;
        };
        // The glyph that each level is entered by: the letter itself at its own
        // height, else its form entered from that height.
        let entry_glyph = |level: Level| -> Option<&Glyph> {
            if drawn_own == Some(level) {
                own_form(level)
            } else {
                form(JoinForm::entered(level, false))
            }
        };
        // A form whose join cannot be found is kept, and scores as broken.
        let exit = half_of(font, out_form, true);
        let exit_y = exit.as_ref().map(|h| h.1).or_else(|| {
            let a = out_form.anchors.iter().find(|a| a.name == EXIT)?;
            Some((font.metrics.slant().inverse() * Point::new(a.x, a.y)).y)
        });
        let exit = exit.map(|h| h.0);
        let glyphs: [Option<&Glyph>; 3] = Level::ALL.map(entry_glyph);
        let entries = glyphs.map(|gl| gl.and_then(|gl| half_of(font, gl, false).map(|h| h.0)));
        let (left, right) = band_extent(
            &[g.strokes
                .iter()
                .filter_map(|s| s.skeleton.to_bezpath().ok())
                .flat_map(|p| segments(&p))
                .collect()],
            xh,
        );
        out.push(DrawnLetter {
            name: g.name.clone(),
            advance: g.advance,
            left: entries[Level::Low.index()]
                .as_ref()
                .map_or(left, |h| h.extent),
            right: exit.as_ref().map_or(right, |h| h.extent),
            leaves: level_at(exit_y, font),
            exit,
            entries,
            exit_form: out_form.name.clone(),
            entry_forms: glyphs.map(|gl| gl.map_or_else(|| g.name.clone(), |gl| gl.name.clone())),
            leads_only: false,
        });
    }
    out
}

/// The level a height is at, by the font's x-height band.
fn level_at(y: Option<f64>, font: &Font) -> Level {
    y.map_or(Level::Low, |y| Level::of(y, 0.0, font.metrics.x_height))
}

/// The low or the high interface that `y` is nearer: the two that a
/// capital, which is never entered, leaves on.
fn side_at(y: Option<f64>, style: &JoinStyle) -> Level {
    match y {
        Some(y) if (y - style.high).abs() < (y - style.low).abs() => Level::High,
        _ => Level::Low,
    }
}

/// A fault in a letter's own drawing that its joins show: named by `font
/// join check` beside the pairs, and by `glyph review` on the letter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DrawingFault {
    pub glyph: String,
    /// The finding's code, as `glyph review` gives it.
    pub code: String,
    pub message: String,
    pub fix: String,
}

/// A tail that runs further than this past the exit plug and its overlap
/// (half the pen width: a rounded end's own reach) is a flourish that the
/// join replaces.
const TAIL_SLACK: f64 = 0.5;

/// The last stroke of a letter whose join leaves from it (a lowercase
/// letter that joins, or a capital that leads: the font draws its
/// `.join_out` form), when it runs on past the right edge further than the
/// join's own overlap and reach. In a word, the join replaces that tail, as
/// `trim_past_edge` cuts it when the form is drawn. But alone, or last in a
/// word, the letter shows it. `None` for a letter that joins through
/// another (an accented letter joins as its base does), a letter not drawn
/// to leave, or a tail within the plug's reach. The fix cuts the tail at
/// the edge; raising the advance instead takes the tail into the letter.
pub fn tail_past_edge(font: &Font, glyph: &Glyph) -> Option<crate::review::Finding> {
    if glyph.is_mark() || JoinForm::of_glyph(glyph).is_some() || built_on_letter(font, glyph) {
        return None;
    }
    let leaves = font
        .glyphs
        .get(&JoinForm::new(None, true).name_for(&glyph.name))
        .is_some_and(|f| JoinForm::of_glyph(f).is_some());
    if !leaves {
        return None;
    }
    let d = drawing(font, glyph).ok()??;
    let last = *d.writing.last()?;
    let segs = segments(&d.strokes[last].skeleton.to_bezpath().ok()?);
    let style = join_style(font);
    let reach = font.exit_reaches.get(&glyph.name).copied().unwrap_or(0.0);
    let allowed = glyph.advance + style.overlap + reach + d.pen_width * TAIL_SLACK;
    let points = samples(&segs, 24);
    let far = points
        .iter()
        .map(|(_, p)| p.x)
        .fold(f64::NEG_INFINITY, f64::max);
    if far <= allowed {
        return None;
    }
    let past = far - glyph.advance;
    // The tail cut at the last point before the stroke crosses the edge.
    let mut strokes = glyph.strokes.clone();
    let crossing = points.iter().position(|(_, p)| p.x > glyph.advance)?;
    let cut = points
        .get(crossing.checked_sub(1)?)
        .map(|(at, _)| cut_end(&segs, *at))
        .filter(|kept| !kept.is_empty())?;
    let own = glyph
        .strokes
        .iter()
        .position(|s| s.id == d.strokes[last].id)?;
    strokes[own].skeleton = SvgPath::from_bezpath(&path_of(&cut));
    let name = &glyph.name;
    let fix = match serde_json::to_string(&strokes) {
        Ok(json) => format!(
            "glyph set-skeleton {name} --strokes '{json}' (the tail cut at the edge), or glyph set-sidebearings {name} --right 0 to take the tail into the advance"
        ),
        Err(_) => format!(
            "glyph set-skeleton {name} with `{}` cut at the right edge, or glyph set-sidebearings {name} --right 0 to take the tail into the advance",
            d.strokes[last].id
        ),
    };
    Some(crate::review::Finding {
        code: "tail_past_edge".into(),
        severity: crate::review::Severity::Medium,
        message: format!(
            "stroke `{}` runs {} units past the right edge: in a word the join replaces that tail, alone it shows",
            d.strokes[last].id,
            (past * 10.0).round() / 10.0
        ),
        fix,
    })
}

/// The faults in the letters' own drawings that the joins reveal, in glyph
/// order: a tail past the edge that the join replaces ([`tail_past_edge`]), and
/// a lead-in or lead-out ending inside the letter's own counter, where the
/// join into it shows (`stroke_end_in_counter` in `glyph review`).
pub fn drawing_faults(font: &Font) -> Vec<DrawingFault> {
    // Read in the frame the letters were drawn in (see `Font::upright`).
    let upright = font.upright();
    let font: &Font = &upright;
    let mut out = Vec::new();
    let as_fault = |glyph: &Glyph, f: crate::review::Finding| DrawingFault {
        glyph: glyph.name.clone(),
        code: f.code,
        message: f.message,
        fix: f.fix,
    };
    for glyph in font.ordered_glyphs() {
        if !(joins_in(font, glyph) || leads(glyph)) || built_on_letter(font, glyph) {
            continue;
        }
        if let Some(f) = tail_past_edge(font, glyph) {
            out.push(as_fault(glyph, f));
        }
        let pen = font.pen_of(glyph).width;
        if let Ok(ends) = crate::outline_checks::ends_in_counter(font, glyph, pen) {
            out.extend(ends.into_iter().map(|f| as_fault(glyph, f)));
        }
    }
    out
}

/// What `font join check` reports: every pair of joined letters scored,
/// worst first, with the font's usual white between joined letters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JoinCheck {
    pub style: JoinStyle,
    /// The worst pair's score; 0 is seamless.
    pub worst: f64,
    pub median: f64,
    pub usual_gap: f64,
    /// How many pairs were scored.
    pub pairs_scored: usize,
    pub pairs: Vec<PairScore>,
    /// Faults in the letters' own drawings that the joins show: a tail past
    /// the edge the join replaces, a lead-in ending inside the counter.
    #[serde(default)]
    pub drawing_faults: Vec<DrawingFault>,
}

/// Score how every pair of joined letters joins, as the forms in the font
/// are drawn. The score covers where the two halves meet (angle, bend,
/// offset, pen width), whether either half runs through ink, and how the
/// white between the letters compares with the font's usual white. Worst
/// first; `top` keeps that many, plus every marked pair. Refused when the
/// font's letters do not join.
pub fn join_check(font: &Font, top: Option<usize>) -> Result<JoinCheck> {
    let style = join_style(font);
    let letters = drawn_partners(font, &style);
    if letters.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font's letters do not join, so there is no join to check",
        )
        .with_hint("Run `font join on` first."));
    }
    let pen = font.style.pen.width;
    let extents: Vec<(f64, f64, f64)> = letters
        .iter()
        .filter(|l| !l.leads_only)
        .map(|l| (l.left, l.right, l.advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let ink = InkCache::default();
    let weights = crate::join_marks::weights_in_use(font);
    let mut pairs = Vec::new();
    for a in &letters {
        // A capital is never entered.
        for b in letters.iter().filter(|b| !b.leads_only) {
            if let Some(s) = scored(font, a, b, pen, usual, &ink, weights.as_deref()) {
                pairs.push(s);
            }
        }
    }
    // A pair broken because its exit is cut flat gets a fix that names the
    // round end that keeps the ink.
    for p in pairs.iter_mut().filter(|p| p.broken) {
        if let Some(a) = letters.iter().find(|l| l.name == p.left) {
            crate::cut_exits::name_round_exit(font, &a.exit_form, p);
        }
    }
    pairs.sort_by(|x, y| y.score.total_cmp(&x.score));
    let worst = pairs.first().map_or(0.0, |p| p.score);
    let median = pairs.get(pairs.len() / 2).map_or(0.0, |p| p.score);
    let pairs_scored = pairs.len();
    if let Some(top) = top {
        // The cut is for the pairs that nobody judged. A pair that the person
        // (or an agent) marked is their own verdict and stays listed, in its
        // place among the worst first, however well it scores.
        let mut kept = 0;
        pairs.retain(|p| {
            kept += 1;
            kept <= top || p.marked.is_some()
        });
    }
    Ok(JoinCheck {
        style,
        worst,
        median,
        usual_gap: usual.round(),
        pairs_scored,
        pairs,
        drawing_faults: drawing_faults(font),
    })
}

/// Score one pair as the font draws it: `left`'s way out against the way
/// that `right` is entered after it (its alternate, when `calt` picks one).
fn scored(
    font: &Font,
    a: &DrawnLetter,
    b: &DrawnLetter,
    pen: f64,
    usual: f64,
    ink: &InkCache,
    weights: Option<&[f64]>,
) -> Option<PairScore> {
    let mut s = scored_plain(font, a, b, pen, usual, ink, weights)?;
    if let Some(m) = crate::join_marks::mark_of(font, &s.left, &s.right) {
        s.marked = Some(m.verdict);
        s.marked_by = if m.actor.is_empty() {
            "unknown".into()
        } else {
            m.actor.clone()
        };
        s.mark_implied_by = m.implied_by.clone();
        s.mark_stale = m.by_hand() && crate::join_marks::is_stale(font, m);
    }
    Some(s)
}

fn scored_plain(
    font: &Font,
    a: &DrawnLetter,
    b: &DrawnLetter,
    pen: f64,
    usual: f64,
    ink: &InkCache,
    weights: Option<&[f64]>,
) -> Option<PairScore> {
    let alternate_name = alternate_after(font, &b.name, &a.name, false);
    let alternate = alternate_name
        .and_then(|name| font.glyphs.get(name))
        .and_then(|g| half_of(font, g, false))
        .map(|h| h.0);
    let from = a.leaves;
    let entered = if alternate.is_some() {
        alternate_name.unwrap_or_default().to_owned()
    } else {
        b.entry_forms[from.index()].clone()
    };
    let hb = alternate.as_ref().or(b.entries[from.index()].as_ref());
    let (Some(ha), Some(hb)) = (a.exit.as_ref(), hb) else {
        // No join to find on one side: the letters stand apart.
        let missing = if a.exit.is_none() { &a.name } else { &b.name };
        return Some(PairScore {
            left: a.name.clone(),
            right: b.name.clone(),
            score: BROKEN,
            angle_jump: 0.0,
            curvature_jump: 0.0,
            offset: 0.0,
            width_jump: 0.0,
            crossings: 0,
            gap: 0.0,
            rhythm: 0.0,
            broken: true,
            ligature_candidate: false,
            fix: fix_for("broken", &a.name, &b.name, 0.0, usual),
            at_fault: missing.clone(),
            features: BTreeMap::new(),
            marked: None,
            marked_by: String::new(),
            mark_implied_by: String::new(),
            mark_stale: false,
        });
    };
    let mut s = score(ha, a.advance, hb, pen, usual);
    // The halves can sit close enough to look like one stroke while the ink
    // that a text engine fills does not meet. So read it as the page shows it.
    if !s.broken && ink_contact(font, ink, &a.exit_form, &entered, a.advance) < 1.0 {
        s.broken = true;
        s.score = BROKEN;
        s.fix = "broken".to_owned();
        s.features.clear();
        s.ligature_candidate = false;
    }
    if !s.broken {
        let seam = Seam {
            left: &a.exit_form,
            right: &entered,
            advance: a.advance,
            a: ha,
            b: hb,
            bodies: [(a.left, a.right), (b.left, b.right)],
            gap: s.gap,
        };
        for (k, v) in ink_features(font, ink, &seam, pen) {
            s.features.insert(k.to_owned(), v);
        }
        // Weights learned from the person's marks score the pair, and the
        // feature that weighs most in it names the fix.
        if let Some(w) = weights {
            let total = crate::join_marks::weighted(&s.features, w);
            s.score = (total * 1000.0).round() / 1000.0;
            s.ligature_candidate = total > ALTERNATE_ABOVE;
            let heaviest = crate::join_marks::FEATURES
                .iter()
                .zip(w)
                .max_by(|x, y| {
                    let v = |f: &crate::join_marks::Feature, w: f64| {
                        s.features.get(f.key).copied().unwrap_or(0.0) * w
                    };
                    v(x.0, *x.1).total_cmp(&v(y.0, *y.1))
                })
                .map_or("angle", |(f, _)| f.key);
            s.fix = fix_term(heaviest).to_owned();
        }
    }
    // A join that runs through ink or meets badly is for the entered letter
    // to redraw. A pen or spacing out of step, or a way out that runs flat,
    // is for the leaving one.
    s.at_fault = match s.fix.as_str() {
        "width" | "rhythm" | "underline" => a.name.clone(),
        _ => b.name.clone(),
    };
    s.fix = fix_for(&s.fix, &a.name, &b.name, s.gap, usual);
    s.left = a.name.clone();
    s.right = b.name.clone();
    Some(s)
}

/// How one pair joins, by the measure `font join check` reports for every
/// pair: the forms `left` and `right` take side by side in a word.
/// Refused when either letter does not join.
pub fn score_pair(font: &Font, left: &str, right: &str) -> Result<PairScore> {
    let style = join_style(font);
    let letters = drawn_partners(font, &style);
    let pen = font.style.pen.width;
    let extents: Vec<(f64, f64, f64)> = letters
        .iter()
        .filter(|l| !l.leads_only)
        .map(|l| (l.left, l.right, l.advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let find = |name: &str| letters.iter().find(|l| l.name == name);
    let ink = InkCache::default();
    let weights = crate::join_marks::weights_in_use(font);
    let (Some(a), Some(b)) = (find(left), find(right).filter(|b| !b.leads_only)) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{left}` and `{right}` are not both letters that join"),
        )
        .with_hint("Run `font join on`, then name two lowercase letters."));
    };
    scored(font, a, b, pen, usual, &ink, weights.as_deref()).ok_or_else(|| {
        Error::new(
            ErrorCode::Validation,
            format!("`{left}` does not join `{right}`"),
        )
    })
}

/// What `font join connect` replies: the pair connected — the left letter's
/// exit stroke lengthened so its ink overlaps the next letter's bowl, and a
/// flat-cut exit terminal rounded so a pointed pen's upstroke keeps its ink.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct JoinConnect {
    pub left: String,
    pub right: String,
    /// The exit form whose exit stroke was touched up.
    pub exit_form: String,
    /// How far the exit stroke was lengthened, in font units.
    pub extended_by: f64,
    /// Whether the exit terminal was changed from a flat cut to a round cap.
    pub terminal_fixed: bool,
    /// Whether anything changed: a pair already reaching the bowl with a
    /// round cap is left as it is.
    pub changed: bool,
    /// The pair's score before the touch-up (0 is seamless).
    pub before: f64,
    /// The pair's score after the touch-up (0 is seamless).
    pub after: f64,
    /// The pair as `font join check` scores it now.
    pub check: PairScore,
    /// What to do next.
    pub next_step: String,
}

/// The plan that `font join connect` computes before it is applied: the
/// pair that it names, how its exit stroke must change, and the op that
/// changes it. The caller applies `op` (one undo step) and scores the pair
/// again to confirm.
#[derive(Debug)]
pub struct ConnectPlan {
    pub left: String,
    pub right: String,
    pub exit_form: String,
    pub extended_by: f64,
    pub terminal_fixed: bool,
    pub changed: bool,
    pub before: PairScore,
    pub op: Option<Op>,
}

/// Connect a pair of joined letters. Lengthen the left letter's exit stroke
/// so that its ink overlaps the next letter's bowl at mid-thickness, and
/// round a flat-cut exit terminal so that the pointed pen's upstroke keeps
/// its ink (the `e` exit case). The letters' shapes stay put: only the exit
/// *reach* is touched, as a join parameter. So connecting a pair never
/// means redrawing a glyph. Returns the plan; the caller applies `op` and
/// scores the pair again with [`score_pair`] to confirm.
pub fn connect(font: &Font, left: &str, right: &str) -> Result<ConnectPlan> {
    let style = join_style(font);
    let letters = drawn_partners(font, &style);
    let find = |name: &str| letters.iter().find(|l| l.name == name);
    let (Some(a), Some(b)) = (find(left), find(right).filter(|b| !b.leads_only)) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{left}` and `{right}` are not both letters that join"),
        )
        .with_hint(
            "Run `font join on` first, then name two lowercase letters (or a capital that leads, then a lowercase).",
        ));
    };
    let before = score_pair(font, left, right)?;
    let pen = font.style.pen.width;
    // Only a pair that the measure finds weak is touched: broken (the ink
    // does not meet at the seam, as with an exit that tapers to a hairline
    // exactly at the contact), or with a gap of white between the two
    // letters' ink. A pair that already overlaps solidly is left as it is,
    // so connecting never pushes a healthy exit through its neighbour's bowl.
    let weak = before.broken || before.gap > 0.0;
    if !weak {
        return Ok(ConnectPlan {
            left: left.to_owned(),
            right: right.to_owned(),
            exit_form: a.exit_form.clone(),
            extended_by: 0.0,
            terminal_fixed: false,
            changed: false,
            before,
            op: None,
        });
    }
    // The right letter is entered at the height the left letter leaves at.
    if b.entries[a.leaves.index()].is_none() {
        let level = match a.leaves {
            Level::Low => "low",
            Level::Mid => "middle",
            Level::High => "high",
        };
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{left}` leaves at the {level} interface, where `{right}` has no entry"),
        )
        .with_hint("Pick a pair `font join check` lists, so the two letters meet at one height."));
    }
    // Read the exit form's exit stroke, to report whether the reach will
    // round its flat cut (the `e` exit case).
    let terminal_fixed = font
        .glyphs
        .get(&a.exit_form)
        .and_then(|form| {
            let anchor = form.anchors.iter().find(|an| an.name == EXIT)?;
            let at = font.metrics.slant().inverse() * Point::new(anchor.x, anchor.y);
            let mut best: Option<(f64, &Stroke)> = None;
            for s in &form.strokes {
                let Ok(path) = s.skeleton.to_bezpath() else {
                    continue;
                };
                let segs = segments(&path);
                if let Some(end) = segs.last().map(|s| s.end()) {
                    let d = (end - at).hypot();
                    if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                        best = Some((d, s));
                    }
                }
            }
            let (_, stroke) = best?;
            Some(matches!(
                stroke.end,
                None | Some(Terminal::Butt | Terminal::Bare)
            ))
        })
        .unwrap_or(false);
    // Lengthen the exit reach by half a pen width (the cap's radius), so that
    // its round cap overlaps the next letter's bowl at mid-thickness. The reach is
    // a join parameter kept apart from the letter's shape: `font join on`
    // draws the forms with it, and the letter's own strokes stay put.
    let extend = pen * 0.5;
    let reach = font.exit_reaches.get(left).copied().unwrap_or(0.0) + extend;
    Ok(ConnectPlan {
        left: left.to_owned(),
        right: right.to_owned(),
        exit_form: a.exit_form.clone(),
        extended_by: extend,
        terminal_fixed,
        changed: true,
        before,
        op: Some(Op::SetExitReach {
            glyph: left.to_owned(),
            reach: Some(reach),
        }),
    })
}

/// The alternate form that `right` takes after `left`, entered and leaving
/// (`leaves`) or last of its run, when the font lists one.
pub fn alternate_after<'a>(
    font: &'a Font,
    right: &str,
    left: &str,
    leaves: bool,
) -> Option<&'a str> {
    font.join_alternates.iter().find_map(|(name, lefts)| {
        let (of, form) = JoinForm::of_name(name)?;
        (of == right && form.leaves == leaves && lefts.iter().any(|l| l == left))
            .then_some(name.as_str())
    })
}

/// Whether a glyph joins in this font. These glyphs join:
/// - a letter that can join;
/// - a ligature of such letters, which joins like one letter with its own
///   entry and exit;
/// - a letter's alternate of style (a stylistic alternate or set, a swash,
///   a word-initial or word-final form, a language's own form), which joins
///   as the letter does.
///
/// A small capital, a superior or a figure form stands apart, as the
/// capitals and figures do.
fn joins_in(font: &Font, glyph: &Glyph) -> bool {
    joins(glyph)
        || (glyph.ligature_of.len() >= 2
            && glyph
                .ligature_of
                .iter()
                .all(|p| font.glyphs.get(p).is_some_and(joins)))
        || (JoinForm::of_glyph(glyph).is_none()
            && !glyph.is_mark()
            && glyph.alternate.as_ref().is_some_and(|a| {
                use crate::model::AlternateFeature as F;
                matches!(
                    a.feature,
                    F::Salt | F::Set(_) | F::Swsh | F::Init | F::Fina | F::Locl
                ) && font.glyphs.get(&a.of).is_some_and(joins)
            }))
}

/// Whether a glyph is a letter that can join: a lowercase letter of a
/// script written left to right.
fn joins(glyph: &Glyph) -> bool {
    !glyph.is_mark()
        && glyph.joins != Some(false)
        && JoinForm::of_glyph(glyph).is_none()
        && glyph.unicodes.iter().any(|c| {
            c.is_alphabetic()
                && c.is_lowercase()
                && !crate::reading_direction::reads_right_to_left(*c)
        })
}

/// Whether a glyph is a capital that may lead into the letter after it: a
/// capital of a script written left to right, not set to stand apart. A
/// capital is never entered (a word's next letter does not join into one).
/// So it takes one form only, the one that leaves (`.join_out`). It takes
/// that form only when its way out meets the letters after it cleanly, or
/// the person set it to join (`glyph join`).
pub fn leads(glyph: &Glyph) -> bool {
    !glyph.is_mark()
        && glyph.joins != Some(false)
        && JoinForm::of_glyph(glyph).is_none()
        && glyph.alternate.is_none()
        && glyph.unicodes.iter().any(|c| {
            c.is_alphabetic()
                && c.is_uppercase()
                && !crate::reading_direction::reads_right_to_left(*c)
        })
}

/// Whether a glyph is a letter whose joining a person can set (`glyph
/// join`): a lowercase letter or a capital, whatever it is set to now.
pub fn joinable(glyph: &Glyph) -> bool {
    let mut probe = glyph.clone();
    probe.joins = None;
    joins(&probe) || leads(&probe)
}

/// A capital's way out joins by itself when its score over the lowercase
/// letters that it leads into is at most this at the median (the score
/// above which a pair earns an alternate), and its ink meets every one of
/// them.
pub const CAPITAL_JOINS_AT: f64 = ALTERNATE_ABOVE;

/// The form that a letter takes after one that leaves at `from`: its form
/// entered from that height, or the letter itself when it is drawn to be
/// entered there.
fn entered_name(font: &Font, letter: &str, from: Level) -> String {
    let form = JoinForm::entered(from, false).name_for(letter);
    if font
        .glyphs
        .get(&form)
        .is_some_and(|g| JoinForm::of_glyph(g).is_some())
    {
        form
    } else {
        letter.to_owned()
    }
}

/// One lowercase letter that a capital may lead into: the form that it
/// takes after a letter that leaves at the capital's height, and the half
/// of the join that comes into it, with that form's ink. Read once for
/// every capital.
struct Follower {
    entered: String,
    half: Half,
    ink: InkLines,
}

/// What a capital's ways out come to against the letters after it: the
/// best way's form, how many of the letters its ink misses, and its median
/// score. `None` when no way out can be drawn. Each way is set beside every
/// follower in `probe` (the font as the forms are drawn) to read its ink.
/// The way's form is read as it would stand in `probe` without being put
/// there, so all capitals are judged side by side against the same font.
fn judge_capital(
    probe: &Font,
    style: &JoinStyle,
    l: &Letter,
    followers: &[Follower],
    usual: f64,
) -> Option<(usize, f64, Glyph)> {
    let pen = probe.style.pen.width;
    let mut best: Option<(usize, f64, Glyph)> = None;
    for way in 0..l.exits.len() {
        let Some(ha) = l.exit_half(way) else {
            continue;
        };
        // A way out that cuts more off the letter than a hook would takes
        // the capital's own shape with it (П losing its stem).
        let w = &l.exits[way];
        let Ok(path) = l.drawing.strokes[w.stroke].skeleton.to_bezpath() else {
            continue;
        };
        let whole = segments(&path);
        let length = |segs: &[PathSeg]| -> f64 {
            segs.iter()
                .map(|s| kurbo::ParamCurveArclen::arclen(s, 0.5))
                .sum()
        };
        if length(&whole) - length(&cut_end(&whole, w.cut)) > pen * 2.0 {
            continue;
        }
        let choice = Choice {
            exit: way,
            ..Choice::default()
        };
        let Ok(form) = build_form(probe, style, l, choice, JoinForm::new(None, true)) else {
            continue;
        };
        // A form whose outline is left to its strokes is drawn by its name,
        // so for its ink it is put in a font of its own; any other form's
        // ink is its outline, read without the font holding it.
        let form_ink = if form.outline.is_empty() && crate::ops::outline_is_derived(&form) {
            let mut own = probe.clone();
            own.insert_glyph(form.clone());
            InkLines::of(&own, own.glyphs.get(&form.name))
        } else {
            InkLines::of(probe, Some(&form))
        };
        let mut scores = Vec::new();
        let mut apart = 0;
        for f in followers {
            let s = score(&ha, l.advance, &f.half, pen, usual);
            let right = probe.glyphs.get(&f.entered);
            let touch = ink_contact_of(probe, (&form_ink, Some(&form)), (&f.ink, right), l.advance);
            if s.broken || touch < 1.0 {
                apart += 1;
            }
            scores.push(if s.broken { BROKEN } else { s.score });
        }
        if scores.is_empty() {
            continue;
        }
        scores.sort_by(f64::total_cmp);
        let median = scores[scores.len() / 2];
        if best
            .as_ref()
            .is_none_or(|(a, m, _)| (apart, median) < (*a, *m))
        {
            best = Some((apart, median, form));
        }
    }
    best
}

/// Whether a capital joins, from how its best way out came to: its form,
/// or why it stands apart.
fn capital_verdict(
    glyph: &Glyph,
    best: Option<(usize, f64, Glyph)>,
) -> std::result::Result<Glyph, Skipped> {
    let forced = glyph.joins == Some(true);
    let name = &glyph.name;
    match best {
        Some((apart, median, form)) if forced || (apart == 0 && median <= CAPITAL_JOINS_AT) => {
            Ok(form)
        }
        Some((apart, median, _)) => Err(Skipped {
            glyph: name.clone(),
            reason: if apart > 0 {
                format!(
                    "its way out does not meet {apart} of the letters after it in ink, so it stands apart (`glyph join {name} on` joins it anyway)"
                )
            } else {
                format!(
                    "its way out meets the letters after it badly (median score {median:.1}, joins at {CAPITAL_JOINS_AT} or less), so it stands apart (`glyph join {name} on` joins it anyway)"
                )
            },
        }),
        None => Err(Skipped {
            glyph: name.clone(),
            reason: "its last stroke cannot reach the join, so it stands apart".into(),
        }),
    }
}

/// The capitals that lead into the next letter, each with its one form, and
/// those that stand apart, with the reason. Each capital's ways out are
/// tried against the lowercase letters as this run draws them (`drawn`, and
/// the font for the letters that it leaves standing). They are scored by
/// the join measure and by the ink that a text engine fills, and the best
/// is kept. The capitals in `skip` are left as they were judged.
#[allow(clippy::too_many_arguments)]
fn capital_forms(
    font: &Font,
    style: &JoinStyle,
    letters: &[Letter],
    choices: &[Choice],
    partners: &[usize],
    drawn: &[(String, Vec<Glyph>)],
    skip: &BTreeSet<String>,
) -> (Vec<(String, Vec<Glyph>)>, Vec<Skipped>) {
    let pen = font.style.pen.width;
    let extents: Vec<(f64, f64, f64)> = partners
        .iter()
        .map(|&i| (letters[i].left, letters[i].right, letters[i].advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let mut probe = font.clone();
    for (_, forms) in drawn {
        for g in forms {
            probe.insert_glyph(g.clone());
        }
    }
    let followers = |from: Level, probe: &Font| -> Vec<Follower> {
        partners
            .iter()
            .filter_map(|&b| {
                let way = choices[b].entry[from.index()];
                let half = letters[b].entry_half(from, way)?;
                let entered = entered_name(probe, &letters[b].name, from);
                Some(Follower {
                    ink: InkLines::of(probe, probe.glyphs.get(&entered)),
                    entered,
                    half,
                })
            })
            .collect()
    };
    // Every capital is judged against the same followers, none against
    // another's form: side by side, and kept in the font's order.
    let after = Level::ALL.map(|lv| followers(lv, &probe));
    let capitals: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| leads(g) && !skip.contains(&g.name))
        .collect();
    let mid = mid_in_use(font);
    let verdicts: Vec<std::result::Result<Glyph, Skipped>> = {
        use rayon::prelude::*;
        capitals
            .par_iter()
            .map(|g| {
                let l = letter_of_mid(font, style, &g.name, mid).map_err(|e| Skipped {
                    glyph: g.name.clone(),
                    reason: e.message.clone(),
                })?;
                let after = &after[l.ends.leaves.index()];
                capital_verdict(g, judge_capital(&probe, style, &l, after, usual))
            })
            .collect()
    };
    let mut joined = Vec::new();
    let mut standing = Vec::new();
    for (g, verdict) in capitals.iter().zip(verdicts) {
        match verdict {
            Ok(form) => joined.push((g.name.clone(), vec![form])),
            Err(why) => standing.push(why),
        }
    }
    (joined, standing)
}

/// One capital's form in a font whose letters join, judged against the
/// lowercase letters' forms as they stand: `Ok(form)` when it leads, or
/// why it stands apart.
fn capital_form(font: &Font, name: &str) -> Result<std::result::Result<Glyph, Skipped>> {
    let style = join_style(font);
    let g = font.glyph(name)?;
    let l = letter_of(font, &style, name)?;
    let pen = font.style.pen.width;
    let partners = drawn_partners(font, &style);
    let extents: Vec<(f64, f64, f64)> = partners
        .iter()
        .filter(|p| !p.leads_only)
        .map(|p| (p.left, p.right, p.advance))
        .collect();
    let usual = usual_gap(&extents, pen);
    let leaves = l.ends.leaves;
    let after: Vec<Follower> = partners
        .iter()
        .filter(|p| !p.leads_only)
        .filter_map(|p| {
            let half = p.entries[leaves.index()].clone()?;
            let entered = p.entry_forms[leaves.index()].clone();
            Some(Follower {
                ink: InkLines::of(font, font.glyphs.get(&entered)),
                entered,
                half,
            })
        })
        .collect();
    let best = judge_capital(font, &style, &l, &after, usual);
    Ok(capital_verdict(g, best).map(|mut form| {
        form.joins_drawn_from = Some(crate::model::JoinsDrawnFrom {
            letter_drawing: letter_drawn(font, g),
            joins: joins_stamp(font, &style, true),
            apart: None,
        });
        form
    }))
}

/// A letter that could not join, and why, in the user's words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Skipped {
    pub glyph: String,
    pub reason: String,
}

/// What turning joining on or off would do: one batch, ready for either
/// surface to apply as one undo step.
#[derive(Debug, Clone, PartialEq)]
pub struct Joining {
    /// `None` when the font is already as asked: there is nothing to apply.
    pub op: Option<Op>,
    /// The letters that join (on), or that stop joining (off).
    pub letters: Vec<String>,
    /// The form glyphs added or replaced (on), or removed (off).
    pub forms: Vec<String>,
    pub skipped: Vec<Skipped>,
    /// Forms that a person edited by hand and that the run left as they are:
    /// their letter is drawn as it was when they were edited. A run asked to
    /// redraw keeps none.
    pub kept_by_hand: Vec<String>,
    /// Forms that a person edited by hand and that the run drew again anyway: their
    /// letter was drawn again since, so the edit was against a letter the
    /// font no longer has.
    pub redrawn_stale: Vec<String>,
    /// The letters whose forms this run changed (placed, deleted or
    /// anchored anew). When a font is first joined, that is every letter
    /// that joins. On a font already joined by this engine for these joins,
    /// it is only the letters whose forms came out differently: those drawn
    /// again since their forms were drawn from them, those whose ways moved
    /// against them, and the capitals judged apart or joined anew (see
    /// [`Glyph::joins_drawn_from`]).
    pub redrawn: Vec<String>,
    /// The letters whose forms stand as they are (drawn from the letter as
    /// it stands, for the joins as they are, with the tuning of the whole
    /// set), and the ones drawn again and found the same.
    pub unchanged: usize,
}

/// The next step for a font whose joins are stale.
pub const JOINS_STALE_HINT: &str =
    "Run `font join on`: the joined forms were drawn by an older Loveletter.";

/// The version of the join engine: how the joined forms are drawn
/// ([`all_forms`], [`forms_of`], the tuning and the join style chosen from
/// the font) and how [`feature_code`] picks them. A font records the engine
/// that drew its forms ([`Font::join_engine`], recorded by `font join on`).
/// While that engine is not this tool's, the font's joins are stale
/// ([`JoinState::Stale`]). The forms in the font and the code that this
/// build writes for them may no longer agree. The font reports this (`font
/// info`, `font join check`, `font join readiness`, the apps' status line)
/// until `font join on` draws them again. So raise this whenever a change
/// to form generation or to `feature_code` changes what a joined font comes
/// out as. A change that leaves every font's forms and code as they were
/// needs no bump. 0 is forms drawn before versions were kept.
///
/// The forms are not drawn again on open. A whole-font run takes minutes
/// on a large font, and changes the person's font without their asking. So
/// the font reports that it is stale and leaves the run to them.
///
/// 1 (2026-10-14): versions kept, with the forms and code as 11f3c9b draws
/// them (joins follow the drawing, a lone letter stands alone, a stroke of
/// the `join` role is dropped where a word starts or ends).
///
/// 2 (2026-10-14): an entry whose ink stopped short of its plug (a pointed
/// pen's hairline cut flat) is rounded; two flat-cut strokes meeting at an
/// apex no longer thin there.
pub const JOIN_ENGINE: u32 = 2;

/// Whether a font's joined forms were drawn by this tool's join engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum JoinState {
    /// The letters do not join: there are no forms to be stale.
    Apart,
    /// The forms were drawn by this tool's engine.
    Current,
    /// The forms were drawn by another version of the engine (`drawn_by`; 0
    /// is before versions were kept) than this tool's (`engine`): the forms
    /// and the code that picks them may no longer agree, until `font join
    /// on` draws them again.
    Stale { drawn_by: u32, engine: u32 },
}

impl JoinState {
    pub fn of(font: &Font) -> JoinState {
        if !is_joined(font) {
            JoinState::Apart
        } else if font.join_engine == JOIN_ENGINE {
            JoinState::Current
        } else {
            JoinState::Stale {
                drawn_by: font.join_engine,
                engine: JOIN_ENGINE,
            }
        }
    }

    pub fn stale(self) -> bool {
        matches!(self, JoinState::Stale { .. })
    }

    /// Why the joins are stale, in plain words; the next step is
    /// [`JOINS_STALE_HINT`]. `None` unless they are.
    pub fn stale_because(self) -> Option<String> {
        match self {
            JoinState::Stale { drawn_by: 0, .. } => Some(
                "this font's joined forms were drawn by an older Loveletter than this one: the joins may no longer match the code that picks them"
                    .to_owned(),
            ),
            JoinState::Stale { drawn_by, engine } => Some(format!(
                "this font's joined forms were drawn by join engine {drawn_by} and this Loveletter's is {engine}: the joins may no longer match the code that picks them"
            )),
            _ => None,
        }
    }
}

/// The drawing that a letter's forms are drawn from, as a fingerprint that
/// the forms keep ([`Glyph::joins_drawn_from`]). It covers the letter's own
/// drawing ([`crate::join_marks::drawing_of`]), the drawing of the letter
/// that it is built on where it is built on one (the `e` of an `é`), its
/// exit reach (`font join connect`), and whether it was set to join or
/// stand apart. While a letter's fingerprint matches what its forms carry,
/// the forms are drawn from the letter as it stands.
fn letter_drawn(font: &Font, glyph: &Glyph) -> String {
    // What the forms are drawn from, and nothing drawn from it. A letter
    // built on another has no strokes of its own, and its outline is drawn
    // again whenever that letter changes (in the very change that places
    // its forms). So hashing the outline would find the forms stale against
    // their own run.
    let inputs = |g: &Glyph| {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let drawn = (
            &g.strokes,
            &g.shapes,
            &g.components,
            &g.pen,
            g.pen_scale,
            g.advance.to_bits(),
        );
        crate::join_marks::fnv(
            &mut h,
            serde_json::to_string(&drawn).unwrap_or_default().as_bytes(),
        );
        // A baked letter is its outline.
        if g.strokes.is_empty() && g.shapes.is_empty() && g.components.is_empty() {
            for c in &g.outline {
                crate::join_marks::fnv(&mut h, c.path.as_str().as_bytes());
            }
        }
        format!("{h:016x}")
    };
    let mut out = inputs(glyph);
    if let Ok(Some(d)) = drawing(font, glyph)
        && d.source != glyph.name
        && let Some(source) = font.glyphs.get(&d.source)
    {
        out.push('+');
        out.push_str(&inputs(source));
    }
    if let Some(reach) = font.exit_reaches.get(&glyph.name) {
        out.push_str(&format!(" reach {reach}"));
    }
    match glyph.joins {
        Some(true) => out.push_str(" joins"),
        Some(false) => out.push_str(" apart"),
        None => {}
    }
    out
}

/// The joins as a whole that every form is drawn for, as one fingerprint: the
/// engine, the join style, the font's style (its pen and stroke rules) and
/// script styles, its lines, the measure's learned weights, the letters
/// that join, and whether the ways were tuned. A change to any of these
/// changes every form, so a run finds every form stale and draws them all
/// again. The letters are an input because each one is tuned against the
/// others: a letter that stops joining (`glyph join --no`) or is deleted
/// changes what the others' forms should be.
fn joins_stamp(font: &Font, style: &JoinStyle, tuned: bool) -> String {
    let letters: Vec<&str> = font
        .ordered_glyphs()
        .filter(|g| joins_in(font, g) || leads(g))
        .map(|g| g.name.as_str())
        .collect();
    let inputs = (
        JOIN_ENGINE,
        style,
        &font.style,
        &font.script_styles,
        &font.metrics,
        &font.join_weights,
        tuned,
        letters,
    );
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    crate::join_marks::fnv(
        &mut h,
        serde_json::to_string(&inputs)
            .unwrap_or_default()
            .as_bytes(),
    );
    format!("{h:016x}")
}

/// Give every joined form among `forms` (the letter itself, restored
/// beside them, is no form) what it was drawn from.
fn stamp_forms(forms: &mut [Glyph], letter_drawing: &str, joins: &str) {
    for g in forms.iter_mut() {
        if JoinForm::of_name(&g.name).is_some() {
            g.joins_drawn_from = Some(crate::model::JoinsDrawnFrom {
                letter_drawing: letter_drawing.to_owned(),
                joins: joins.to_owned(),
                apart: None,
            });
        }
    }
}

/// A font already joined by this engine for these joins, with every form
/// drawn from its letter as it stands and with the tuning of the whole
/// set. Returns what a run replies when it has nothing to draw, or `None`
/// when something is to be drawn (and tuned: the letters are read then).
/// This is read off what the forms record ([`Glyph::joins_drawn_from`]).
/// These count as stale:
/// - a letter drawn again since its forms were drawn from it;
/// - a letter that joins without forms;
/// - a form drawn alone (marked so after its tuning, [`TUNED_ALONE`]: `font
///   join on --glyph`, or the forms that follow a letter's edit, tuned
///   against the others as they stood, while the others were not tuned
///   against it);
/// - a form drawn as the follow of an edit for a letter drawn to join
///   ([`AS_DRAWN`]): its ends wait for a join run to round them;
/// - a form drawn for another set of letters (a letter set not to join or
///   deleted since, or one that joins since): the letters are part of the
///   joins fingerprint;
/// - a form without a tuning (an older Loveletter's);
/// - a form drawn by another engine or for other joins (another style, pen
///   or lines, or untuned);
/// - a capital never judged, or drawn again since.
///
/// A capital judged apart, and not drawn again since, stands apart as it
/// was judged: the reply reports that, from its record. Reads the forms,
/// draws nothing.
fn forms_stand(font: &Font, tune_ways: bool) -> Option<Joining> {
    if !is_joined(font) || font.join_engine != JOIN_ENGINE {
        return None;
    }
    let joins = joins_stamp(font, &join_style(font), tune_ways);
    let mut forms_of: BTreeMap<&str, Vec<&Glyph>> = BTreeMap::new();
    for g in font.glyphs.values() {
        if let Some((of, _)) = JoinForm::of_glyph(g) {
            forms_of.entry(of).or_default().push(g);
        }
    }
    let mut letters = Vec::new();
    let mut skipped = Vec::new();
    for g in font.ordered_glyphs() {
        let can_join = joins_in(font, g);
        if !can_join && !leads(g) {
            continue;
        }
        let drawn = letter_drawn(font, g);
        let Some(forms) = forms_of.get(g.name.as_str()) else {
            // A letter that joins and has no forms needs them. A capital
            // without one stood apart when it was judged, and carries what
            // it was judged from ([`apart_record`]). A capital never judged,
            // or drawn again since, is judged now.
            let apart = (!can_join)
                .then_some(g.joins_drawn_from.as_ref())
                .flatten()
                .filter(|from| from.joins == joins && from.letter_drawing == drawn)
                .and_then(|from| from.apart.clone())?;
            skipped.push(Skipped {
                glyph: g.name.clone(),
                reason: apart,
            });
            continue;
        };
        for f in forms {
            let from = f.joins_drawn_from.as_ref()?;
            let (drawing, ways) = from.letter_drawing.split_once(WAYS)?;
            if from.joins != joins
                || drawing != drawn
                || ways.ends_with(TUNED_ALONE)
                || ways.contains(AS_DRAWN)
            {
                return None;
            }
        }
        letters.push(g.name.clone());
    }
    let unchanged = letters.len();
    Some(Joining {
        op: None,
        letters,
        forms: Vec::new(),
        skipped,
        kept_by_hand: forms_kept_by_hand(font),
        redrawn_stale: Vec::new(),
        redrawn: Vec::new(),
        unchanged,
    })
}

/// The record of its judgement that a capital standing apart keeps: the
/// capital itself, marked with what it was judged from (its drawing and the
/// joins), as one op for the run's batch. `None` when it carries that
/// already. Without the record, a run could not tell a capital judged apart
/// from one never judged (a capital the font gained since), and would judge
/// every one again.
fn apart_record(font: &Font, name: &str, joins: &str, why: &str) -> Option<Op> {
    let g = font.glyphs.get(name).filter(|g| leads(g))?;
    let from = crate::model::JoinsDrawnFrom {
        letter_drawing: letter_drawn(font, g),
        joins: joins.to_owned(),
        apart: Some(why.to_owned()),
    };
    if g.joins_drawn_from.as_ref() == Some(&from) {
        return None;
    }
    let mut g = g.clone();
    g.joins_drawn_from = Some(from);
    Some(Op::RestoreGlyph { glyph: g })
}

/// Whether `name` is a joined form that a person edited by hand, which the
/// engine leaves as it is (see [`Glyph::join_form_by_hand`]).
fn kept_by_hand(font: &Font, name: &str) -> bool {
    font.glyphs
        .get(name)
        .is_some_and(|g| g.join_form_by_hand.is_some() && JoinForm::of_glyph(g).is_some())
}

/// The joined forms that a person edited by hand and that `font join on`
/// would keep as they are: marked as theirs, with their letter drawn as it
/// was when they edited them. The apps count these before a run ("N forms
/// kept as drawn by hand"), in the font's order.
pub fn forms_kept_by_hand(font: &Font) -> Vec<String> {
    font.ordered_glyphs()
        .filter(|g| kept_by_hand(font, &g.name) && !stale_by_hand(font, &g.name))
        .map(|g| g.name.clone())
        .collect()
}

/// Whether the hand-edited form `name` is stale against its letter: the
/// letter was drawn again since the person edited the form.
fn stale_by_hand(font: &Font, name: &str) -> bool {
    let Some(g) = font.glyphs.get(name) else {
        return false;
    };
    let (Some(mark), Some((letter, _))) = (&g.join_form_by_hand, JoinForm::of_glyph(g)) else {
        return false;
    };
    font.glyphs
        .get(letter)
        .is_none_or(|l| crate::join_marks::drawing_of(l) != mark.letter_drawing)
}

/// The joined form that `op` edits by hand in its ink (its strokes, a
/// segment's curve, its shapes, its outline, its pen, baking or unbaking
/// it), if it edits one. Its spacing does not count, since spacing runs set
/// it.
fn form_edited_by_hand<'a>(font: &Font, op: &'a Op) -> Option<&'a String> {
    let name = match op {
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::SetGlyphPen { glyph, .. }
        | Op::SetGlyphApex { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::SetOutline { glyph, .. } => glyph,
        _ => return None,
    };
    font.glyphs
        .get(name)
        .is_some_and(|g| JoinForm::of_glyph(g).is_some())
        .then_some(name)
}

/// Read before `op` applies: the joined form that it edits by hand, as it
/// is. Once the op has applied, [`mark_hand_form`] can then record the form
/// as it was in the inverse. Nothing while a change is put back (undo): its
/// glyphs come back as recorded, marks and all.
pub(crate) fn hand_form_before(
    font: &Font,
    op: &Op,
    following: &crate::dependents::Following,
) -> Option<Glyph> {
    if following.puts_back {
        return None;
    }
    form_edited_by_hand(font, op).and_then(|name| font.glyphs.get(name).cloned())
}

/// Mark a joined form that a person just edited as theirs, with the drawing
/// of its letter as it stands. `op` is the change that was applied to
/// `font`, and `before` is the form as it was (from [`hand_form_before`]).
/// The inverse puts the form back as it was, with its mark, so undo
/// restores the font as it was. `ops::apply_following` calls this after
/// every op, before the forms follow their letters. Undo puts glyphs back
/// as recorded and marks nothing (see `dependents::Following::puts_back`).
pub(crate) fn mark_hand_form(font: &mut Font, op: &Op, before: Option<Glyph>, inverse: Op) -> Op {
    let Some(was) = before else {
        return inverse;
    };
    let Some(name) = form_edited_by_hand(font, op) else {
        return inverse;
    };
    let Some(letter) = font
        .glyphs
        .get(name)
        .and_then(|g| JoinForm::of_glyph(g).map(|(letter, _)| letter.to_owned()))
    else {
        return inverse;
    };
    let Some(letter_drawing) = font.glyphs.get(&letter).map(crate::join_marks::drawing_of) else {
        return inverse;
    };
    let mark = Some(crate::model::JoinFormByHand { letter_drawing });
    let Some(form) = font.glyphs.get_mut(name) else {
        return inverse;
    };
    form.join_form_by_hand = mark;
    if was.join_form_by_hand == form.join_form_by_hand {
        return inverse;
    }
    Op::Batch {
        label: None,
        ops: vec![inverse, Op::RestoreGlyph { glyph: was }],
    }
}

/// The names that [`join_on`] and [`join_off`] give their one undo step,
/// from which [`joining_run`] reads the decision back.
const JOIN_LABEL: &str = "join letters";
const JOIN_UNTUNED_LABEL: &str = "join letters, each its first way";
const UNJOIN_LABEL: &str = "stop joining letters";
/// The name of the step that takes back a change to the pen, the lines or
/// the join style of a joined font. Such a change decides again which
/// letters join ([`follow_forms`]), and this step holds the joins as they
/// were before it. So the step places every form itself, as a join run
/// does, and no form follows the pen that it puts back.
const JOINS_BACK_LABEL: &str = "put the joins back";
/// What a one-letter run ([`join_glyph`]) names its undo step: `redraw o
/// joined forms`.
const JOIN_GLYPH_LABEL: (&str, &str) = ("redraw ", " joined forms");

/// Whether a batch with this label draws the joined forms itself: a
/// whole-font run, a one-letter run, the step that stops joining, or the
/// undo of any of them (which restores the forms as they were). Inside such
/// a batch, no letter is followed by its forms. The batch places every form
/// that it wants. A follow that drew them from the letter would draw over
/// the run's forms with its own forms, tuned against the partners as they
/// stand rather than all together. The font would then hold forms that the
/// run never recorded, and the next run would find them changed. (See
/// `dependents::Following::draws_joins`.)
pub(crate) fn label_draws_joins(label: Option<&str>) -> bool {
    label.is_some_and(|l| {
        l == JOIN_LABEL
            || l == JOIN_UNTUNED_LABEL
            || l == UNJOIN_LABEL
            || l == JOINS_BACK_LABEL
            || (l.starts_with(JOIN_GLYPH_LABEL.0) && l.ends_with(JOIN_GLYPH_LABEL.1))
    })
}

/// What a whole-font joining step decided: that the letters join (tuned, or
/// each with its first way), or that they stop joining. Joining is the
/// family's decision. The forms belong to each style, drawn from its own
/// letters. So a family carries the decision, and every style draws its
/// forms again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinRun {
    On { tuned: bool },
    Off,
}

/// Whether a batch with this label takes back a change to the pen, the
/// lines or the join style of a joined font, with the joins as they were
/// before it (see [`follow_forms`]).
pub(crate) fn label_puts_joins_back(label: Option<&str>) -> bool {
    label == Some(JOINS_BACK_LABEL)
}

/// The joining decision that `op` is, when it is the step that
/// [`join_on_tuned`] or [`join_off`] made; `None` for any other op.
pub fn joining_run(op: &Op) -> Option<JoinRun> {
    let Op::Batch {
        label: Some(label), ..
    } = op
    else {
        return None;
    };
    match label.as_str() {
        JOIN_LABEL => Some(JoinRun::On { tuned: true }),
        JOIN_UNTUNED_LABEL => Some(JoinRun::On { tuned: false }),
        UNJOIN_LABEL => Some(JoinRun::Off),
        _ => None,
    }
}

/// Whether the font's letters are joined: it carries a joined form.
pub fn is_joined(font: &Font) -> bool {
    is_joined_among(font, font.glyphs.values())
}

/// [`is_joined`], read off `glyphs` only: every glyph that can make a font
/// joined carries a join anchor, so the glyphs that carry one are enough
/// (see [`crate::dependents`]).
pub(crate) fn is_joined_among<'a>(
    font: &Font,
    mut glyphs: impl Iterator<Item = &'a Glyph>,
) -> bool {
    // The anchors first: this is asked after every change, over every glyph,
    // and reading a glyph's letters is the slow half.
    glyphs.any(|g| {
        JoinForm::of_glyph(g).is_some()
            || (g.anchors.iter().any(|a| a.name == ENTRY || a.name == EXIT) && joins_in(font, g))
    })
}

/// Join the font's letters. Every lowercase letter drawn with strokes (or
/// built on one) gets its five forms, and each letter is normalised to the
/// join style and tuned against every other. Running it again is safe and
/// idempotent. On a font joined as it would join it, it changes nothing.
/// After a letter's edit, it tunes every letter again and draws only the
/// forms that would come out differently, so the font ends as a whole run
/// would leave it. A letter with nothing to join from is skipped with a
/// reason. A font where no letter can join is refused. This run does not ask
/// whether the letters are drawn to join: [`join_on_judged`] asks that for
/// the surfaces.
pub fn join_on(font: &Font) -> Result<Joining> {
    join_on_tuned(font, true)
}

/// [`join_on`], with or without tuning. Untuned, each letter meets the
/// interface in its first way (carrying on its own stroke), which is what
/// tuning is measured against.
pub fn join_on_tuned(font: &Font, tune_ways: bool) -> Result<Joining> {
    // The decision to join was made where a person or an agent asked for it
    // (`join_on_judged`). A style that follows its family, a rebuild and a
    // template that joins only carry that decision out.
    join_on_judged(font, tune_ways, None, false, true)
}

/// What a run does with a form that it would draw where a person edited the
/// form by hand (see [`Glyph::join_form_by_hand`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ByHand {
    /// Drawn: nobody edited it, or the run was asked to redraw.
    Drawn,
    /// Kept as the person left it: its letter is drawn as it was then.
    Kept,
    /// Drawn again although the person edited it: its letter was drawn
    /// again since, so the edit was against a letter the font no longer
    /// has. The run names it.
    Stale,
}

fn by_hand(font: &Font, name: &str, redraw: bool) -> ByHand {
    if redraw || !kept_by_hand(font, name) {
        ByHand::Drawn
    } else if stale_by_hand(font, name) {
        ByHand::Stale
    } else {
        ByHand::Kept
    }
}

/// Whether the font holds `glyph` as it is: the same glyph, with its
/// outline compared as a file keeps it (a form drawn again spells its
/// numbers differently from one read back). A run places only what
/// differs. So a font joined as the run would join it gets no op, nothing
/// to save and no step to undo, without applying the run to a copy to find
/// that out.
fn stands_in(font: &Font, glyph: &Glyph) -> bool {
    font.glyphs
        .get(&glyph.name)
        .is_some_and(|g| crate::superseded_ops::same_glyph(g, glyph))
}

/// The forms that a run drew for one letter, sorted into the ops that put
/// them in the font and the lists that the run replies with. A form that a
/// person edited by hand is kept or named as [`by_hand`] decides. A form
/// that the font holds as drawn is neither placed again nor named in
/// `forms` ([`stands_in`]): `forms` are the forms that the run adds or
/// replaces. A letter drawn to join carries its anchors itself. A
/// whole-font run restores it whole, as it drew it (`letter_whole`). A run
/// for the one letter gives it its anchors and leaves the rest of it as it
/// is. Returns whether anything was placed.
#[allow(clippy::too_many_arguments)]
fn place_forms(
    font: &Font,
    letter: &str,
    letter_whole: bool,
    drawn: Vec<Glyph>,
    redraw: bool,
    ops: &mut Vec<Op>,
    forms: &mut Vec<String>,
    kept: &mut Vec<String>,
    stale: &mut Vec<String>,
) -> bool {
    let mut placed = false;
    for form in drawn {
        if form.name == letter {
            if letter_whole {
                if !stands_in(font, &form) {
                    ops.push(Op::RestoreGlyph { glyph: form });
                    placed = true;
                }
            } else if let Some(g) = font.glyphs.get(letter) {
                // Under a pen that slows, the letter's outline follows its
                // anchors (see `redraw_if_paced`), so the letter takes the
                // drawn outline with them; its strokes and the rest stay as
                // they are. Any other pen draws the same with any anchors,
                // and only the anchors are placed.
                let paced = g.pen_under(&font.style_of(g).pen).speed > 0.0 && !g.baked;
                if paced && (g.anchors != form.anchors || g.outline != form.outline) {
                    let mut placed_letter = g.clone();
                    placed_letter.anchors = form.anchors.clone();
                    placed_letter.outline = form.outline.clone();
                    ops.push(Op::RestoreGlyph {
                        glyph: placed_letter,
                    });
                    placed = true;
                } else if !paced && g.anchors != form.anchors {
                    ops.push(Op::SetAnchors {
                        glyph: letter.to_owned(),
                        anchors: form.anchors.clone(),
                    });
                    placed = true;
                }
            } else {
                ops.push(Op::SetAnchors {
                    glyph: letter.to_owned(),
                    anchors: form.anchors.clone(),
                });
                placed = true;
            }
            continue;
        }
        match by_hand(font, &form.name, redraw) {
            ByHand::Kept => {
                kept.push(form.name.clone());
                continue;
            }
            ByHand::Stale => stale.push(form.name.clone()),
            ByHand::Drawn => {}
        }
        if !stands_in(font, &form) {
            if JoinForm::of_name(&form.name).is_some() {
                forms.push(form.name.clone());
            }
            ops.push(Op::RestoreGlyph { glyph: form });
            placed = true;
        }
    }
    placed
}

/// [`join_on_tuned`] for one letter alone: draw its joined forms again,
/// tuned against the other letters' forms as they stand, as one undo step
/// (`font join on --glyph <name>`). The rest of the font is left as it is,
/// so a letter edited after the font joined is brought up to date without
/// running the whole font again. The letter must be one that joins, or a
/// capital that leads; the CLI names them (`font join readiness`, `glyph
/// list`). A form of it that a person edited by hand is kept unless
/// `redraw` is set (or its letter was drawn again since), as a whole-font
/// run keeps it. The engine record belongs to the whole font and is left as
/// it is: one letter's forms drawn again prove nothing about the others'
/// forms. This is the narrower contract. The other letters are not tuned
/// against this one, and its forms carry no tuning of the whole set. So the
/// next `font join on` draws them again, tuned with the whole font (see
/// [`all_forms_tuned`]).
pub fn join_glyph(font: &Font, glyph: &str, redraw: bool) -> Result<Joining> {
    let g = font.glyph(glyph)?;
    if !(joins_in(font, g) || leads(g)) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{glyph}` is not a letter that joins"),
        )
        .with_detail("glyph", glyph)
        .with_hint(
            "Name a letter that joins, such as \"s\": `font join readiness` and `glyph list` name them.",
        ));
    }
    // The letter's forms, tuned against the others as they stand, its
    // alternate entries included — exactly as `follow_forms` draws them.
    let drawn = forms_of(font, glyph, LetterEnds::KeepInk)?;
    let own: Vec<String> = font
        .ordered_glyphs()
        .filter(|f| JoinForm::of_glyph(f).is_some_and(|(of, _)| of == glyph))
        .map(|f| f.name.clone())
        .collect();
    let mut ops = Vec::new();
    let (mut forms, mut kept_by_hand, mut redrawn_stale) = (Vec::new(), Vec::new(), Vec::new());
    // A form from an earlier run that this run no longer draws is removed,
    // unless a person made it theirs.
    for name in own.iter().filter(|n| !drawn.iter().any(|f| &f.name == *n)) {
        if by_hand(font, name, redraw) == ByHand::Kept {
            kept_by_hand.push(name.clone());
        } else {
            ops.push(Op::DeleteGlyph { name: name.clone() });
        }
    }
    place_forms(
        font,
        glyph,
        false,
        drawn,
        redraw,
        &mut ops,
        &mut forms,
        &mut kept_by_hand,
        &mut redrawn_stale,
    );
    // A letter already joined as this run would join it is left alone:
    // only what differs was placed.
    let changed = !ops.is_empty();
    let op = changed.then(|| Op::Batch {
        label: Some(format!(
            "{}{glyph}{}",
            JOIN_GLYPH_LABEL.0, JOIN_GLYPH_LABEL.1
        )),
        ops,
    });
    Ok(Joining {
        op,
        letters: vec![glyph.to_owned()],
        forms,
        skipped: Vec::new(),
        kept_by_hand,
        redrawn_stale,
        redrawn: if changed {
            vec![glyph.to_owned()]
        } else {
            Vec::new()
        },
        unchanged: usize::from(!changed),
    })
}

/// [`join_on_tuned`], with the style already decided rather than chosen
/// again. `font rebuild` replays the decision that the recorded `font join
/// on` made (its low height, chosen then). It draws the forms from the new
/// base's own letters at that style, so a letter drawn the same joins the
/// same.
pub fn join_on_styled(font: &Font, tune_ways: bool, style: JoinStyle) -> Result<Joining> {
    join_on_judged_styled(font, tune_ways, None, Some(style), false, false)
}

/// A capital that a run of `font join on` joins by its shape, put to a
/// judge before the run is kept: the capital, and the form that it leads
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapitalTrial {
    pub capital: String,
    pub form: String,
}

/// What judges the capitals that a run joins. Given the font as the run
/// would join it, and the capitals that join by their shape, it returns
/// the ones that must stand apart, each with the reason (`joined, Глеб read
/// as Плеб`).
pub type CapitalJudge<'a> = dyn FnMut(&Font, &[CapitalTrial]) -> Result<Vec<Skipped>> + 'a;

/// [`join_on_tuned`], with each capital that joins by its shape then put
/// before `judge` (the apps and the CLI read the capitals in words, see
/// `loveletter_compile::joined_capitals`). The capitals that the judge sets
/// apart lose their form in this same step, and are skipped with its
/// reason. A capital set to join (`glyph join`) is never put before it.
/// `None` applies today's rule alone, and changes nothing about the run.
///
/// The run must draw every form again, so the joins stay one system. It
/// must also keep what a person drew by hand. The two demands apply under
/// different conditions. A form that a person edited after it was drawn
/// ([`Glyph::join_form_by_hand`]) is handled this way:
/// - kept as it is while its letter is drawn as it was then
///   (`kept_by_hand`);
/// - drawn again once the letter has been drawn again since
///   (`redrawn_stale`: the edit was against a letter that the font no
///   longer has);
/// - drawn again whatever its letter when `redraw` asks for it (`font join
///   on --redraw`).
///
/// The run records this tool's [`JOIN_ENGINE`] with the forms.
///
/// A font whose letters are not drawn to join is refused before anything is
/// drawn ([`crate::join_readiness::refuse_print_letters`]), unless `force`
/// asks for the joins anyway. A font that already joins is never refused:
/// that decision was made when it first joined.
pub fn join_on_judged(
    font: &Font,
    tune_ways: bool,
    judge: Option<&mut CapitalJudge<'_>>,
    redraw: bool,
    force: bool,
) -> Result<Joining> {
    if !force && !is_joined(font) {
        crate::join_readiness::refuse_print_letters(font)?;
    }
    join_on_judged_styled(font, tune_ways, judge, None, redraw, true)
}

/// [`join_on_tuned`], with the style already decided (a rebuild replays the
/// decision that the recorded run made, instead of choosing a low height
/// again). `decided` is kept and recorded with the forms, and the letters
/// are tuned at it from their own strokes as they are in `font`. With
/// `follow_up`, the run draws once more, on the font as its own batch
/// leaves it, whatever that batch makes stale (see below).
fn join_on_judged_styled(
    font: &Font,
    tune_ways: bool,
    judge: Option<&mut CapitalJudge<'_>>,
    decided: Option<JoinStyle>,
    redraw: bool,
    follow_up: bool,
) -> Result<Joining> {
    // A font already joined by this engine for these joins, with every form
    // drawn from its letter as it stands and with the tuning that it got,
    // has nothing to draw and nothing to tune. The tuning reads the letters,
    // and none changed. Otherwise the letters are read and tuned together,
    // as a whole run tunes them, and only the letters whose forms would come
    // out differently are drawn (`all_forms_tuned`). A run after one
    // letter's edit then costs that letter, the letters whose ways moved
    // against it, and the capitals, which are judged against the letters
    // after them again. It leaves the font as a whole run would. Every form
    // is drawn again on request (`--redraw`) and for a rebuild (`decided`).
    let standing_kept = decided.is_none() && !redraw;
    if standing_kept
        && let Some(mut stands) = crate::timing::timed("join on: does every form stand?", || {
            forms_stand(font, tune_ways)
        })
    {
        // A judge reads the capitals in words, which no form records. So the
        // capitals that lead are still put before it (it keeps its readings,
        // so one that it has read costs it nothing), and the ones that it
        // sets apart lose their form in this step.
        let Some(judge) = judge else {
            return Ok(stands);
        };
        let joins = joins_stamp(font, &join_style(font), tune_ways);
        let leading = stands.letters.clone();
        let mut ops = Vec::new();
        judge_capitals(
            font,
            judge,
            &mut ops,
            &mut stands.letters,
            &mut stands.forms,
            &mut stands.skipped,
            &joins,
        )?;
        if !ops.is_empty() {
            stands.redrawn = leading
                .into_iter()
                .filter(|l| !stands.letters.contains(l))
                .collect();
            stands.unchanged = stands.letters.len();
            stands.op = Some(Op::Batch {
                label: Some(
                    if tune_ways {
                        JOIN_LABEL
                    } else {
                        JOIN_UNTUNED_LABEL
                    }
                    .into(),
                ),
                ops,
            });
        }
        return Ok(stands);
    }
    // A style set by hand is kept; otherwise the low height is chosen from
    // the font's own pairs and recorded with the forms.
    let keep = decided.is_some() || (tune_ways && font.join_style.is_none_or(|s| s.chosen));
    // The letters tuned at the chosen height are the ones that the forms are
    // drawn from: they are not tuned again.
    let (style, ready) = if let Some(style) = decided {
        (style, None)
    } else if keep {
        crate::timing::timed("join on: choose the style (tune at each low)", || {
            chosen_style_tuned(font)
        })
    } else {
        (join_style(font), None)
    };
    // A letter drawn to join is restored whole as the run draws it (see
    // `drawn_letter`: its exit rounded and reached, its anchors on its
    // plugs, its entry's ink kept), and the letters built on it follow it.
    // Forms drawn from the letters as they were would be stale once the
    // batch applied. The follow-up below would then read, tune and draw the
    // whole font again for them. So the letters are drawn first, and the
    // run reads, tunes and draws every form once, on the font as those
    // letters leave it. The batch restores the letters first. A font that
    // this engine joined already has its letters drawn this way, and is
    // left to the follow-up as it was.
    let ahead = if follow_up && standing_kept {
        crate::timing::timed("join on: draw the letters drawn to join first", || {
            letters_drawn_ahead(font, &style)
        })?
    } else {
        None
    };
    let (font, style, ready, mut ops) = match &ahead {
        Some((drawn, first)) => {
            let (style, ready) = if keep && decided.is_none() {
                crate::timing::timed("join on: choose the style (tune at each low)", || {
                    chosen_style_tuned(drawn)
                })
            } else {
                (style, None)
            };
            (drawn, style, ready, first.clone())
        }
        None => (font, style, ready, Vec::new()),
    };
    let drawn_first = ops.len();
    let AllForms {
        drawn: all,
        mut skipped,
        mut alternates,
        standing,
        apart,
    } = crate::timing::timed_sized(
        "join on: draw every form that would change",
        || {
            all_forms_tuned(
                font,
                &style,
                tune_ways,
                ready,
                standing_kept,
                LetterEnds::KeepInk,
            )
        },
        |a| {
            format!(
                "{} letters drawn, {} forms; {} letters stand",
                a.drawn.len(),
                a.drawn.iter().map(|(_, f)| f.len()).sum::<usize>(),
                a.standing.len()
            )
        },
    );
    let joins_any = !all.is_empty() || !standing.is_empty();
    if keep && font.join_style != Some(style) && joins_any {
        ops.push(Op::SetJoinStyle { style: Some(style) });
    }
    let mut letters = Vec::new();
    let mut forms = Vec::new();
    let (mut kept_by_hand, mut redrawn_stale) = (Vec::new(), Vec::new());
    // The forms that the font holds for each letter (its alternates aside),
    // read off the font once rather than once per letter.
    let mut held: BTreeMap<&str, Vec<&Glyph>> = BTreeMap::new();
    for g in font.glyphs.values() {
        if let Some((of, f)) = JoinForm::of_glyph(g)
            && f.alt == 0
        {
            held.entry(of).or_default().push(g);
        }
    }
    for (letter, drawn) in all {
        // Forms from an earlier run that this run no longer draws are
        // removed, unless a person made them theirs.
        for g in held.get(letter.as_str()).into_iter().flatten() {
            if !drawn.iter().any(|d| d.name == g.name) {
                if by_hand(font, &g.name, redraw) == ByHand::Kept {
                    kept_by_hand.push(g.name.clone());
                } else {
                    ops.push(Op::DeleteGlyph {
                        name: g.name.clone(),
                    });
                }
            }
        }
        place_forms(
            font,
            &letter,
            true,
            drawn,
            redraw,
            &mut ops,
            &mut forms,
            &mut kept_by_hand,
            &mut redrawn_stale,
        );
        letters.push(letter);
    }
    letters.extend(standing);
    skipped.extend(apart);
    // A capital that joins now gives up the record of an earlier judgement
    // that set it apart. So the font holds the same records whatever it
    // was before the run.
    for g in letters.iter().filter_map(|l| font.glyphs.get(l)) {
        // The run restores no capital itself, so the capital as the font
        // holds it is the one to keep.
        let restored = ops
            .iter()
            .any(|op| matches!(op, Op::RestoreGlyph { glyph } if glyph.name == g.name));
        if leads(g) && g.joins_drawn_from.is_some() && !restored {
            let mut joined = g.clone();
            joined.joins_drawn_from = None;
            ops.push(Op::RestoreGlyph { glyph: joined });
        }
    }
    // A capital that stands apart keeps what it was judged from, so a
    // later run knows it was judged and leaves it apart.
    let joins = joins_stamp(font, &style, tune_ways);
    for s in &skipped {
        if let Some(record) = apart_record(font, &s.glyph, &joins, &s.reason) {
            ops.push(record);
        }
    }
    // A capital that stands apart now, or a letter set to stand apart,
    // gives up the forms and the anchors that an earlier run gave it.
    for g in font.ordered_glyphs() {
        let Some((of, _)) = JoinForm::of_glyph(g) else {
            continue;
        };
        let stands = font
            .glyphs
            .get(of)
            .is_some_and(|base| base.joins == Some(false) || leads(base));
        if stands && !letters.iter().any(|l| l == of) {
            ops.push(Op::DeleteGlyph {
                name: g.name.clone(),
            });
        }
    }
    for g in font.ordered_glyphs().filter(|g| g.joins == Some(false)) {
        if g.anchors.iter().any(|a| a.name == ENTRY || a.name == EXIT) {
            ops.push(Op::SetAnchors {
                glyph: g.name.clone(),
                anchors: g
                    .anchors
                    .iter()
                    .filter(|a| a.name != ENTRY && a.name != EXIT)
                    .cloned()
                    .collect(),
            });
        }
    }
    // Alternates from an earlier run that are not drawn again are removed,
    // unless a person made them theirs: those stay, selected as they were.
    for (name, lefts) in &font.join_alternates {
        if !alternates.contains_key(name) && font.glyphs.contains_key(name) {
            if by_hand(font, name, redraw) == ByHand::Kept {
                kept_by_hand.push(name.clone());
                alternates.insert(name.clone(), lefts.clone());
            } else {
                ops.push(Op::DeleteGlyph { name: name.clone() });
            }
        }
    }
    if alternates != font.join_alternates {
        ops.push(Op::SetJoinAlternates { alternates });
    }
    // The forms now stand as this engine draws them. The font records which
    // engine, so that a later Loveletter can report when they are stale.
    if joins_any && font.join_engine != JOIN_ENGINE {
        ops.push(Op::SetJoinEngine {
            engine: JOIN_ENGINE,
        });
    }
    // The batch's own follows can change a letter built on one that it
    // restores (an accented letter takes its base's advance). So whatever
    // is stale on the font as the batch leaves it is drawn too, from that
    // font. The run then finishes in one step, rather than leaving a second
    // one to the person.
    if follow_up && standing_kept && !ops.is_empty() && restores_a_base(font, &ops[drawn_first..]) {
        let mut after = font.clone();
        crate::ops::apply(
            &mut after,
            &Op::Batch {
                label: Some(JOIN_LABEL.into()),
                ops: ops.clone(),
            },
        )?;
        crate::ops::restore_derived_outlines(&mut after)?;
        let more = join_on_judged_styled(&after, tune_ways, None, None, false, false)?;
        if let Some(Op::Batch { ops: more_ops, .. }) = more.op {
            ops.extend(more_ops);
        }
        forms.extend(more.forms);
        kept_by_hand.extend(more.kept_by_hand);
        redrawn_stale.extend(more.redrawn_stale);
        skipped.extend(more.skipped);
        letters.extend(more.letters);
    }
    // A letter drawn in both rounds is named once, in the font's order.
    let order: std::collections::HashMap<&str, usize> = font
        .ordered_glyphs()
        .enumerate()
        .map(|(i, g)| (g.name.as_str(), i))
        .collect();
    for list in [
        &mut forms,
        &mut kept_by_hand,
        &mut redrawn_stale,
        &mut letters,
    ] {
        let mut seen = BTreeSet::new();
        list.retain(|n| seen.insert(n.clone()));
    }
    letters.sort_by_key(|l| order.get(l.as_str()).copied());
    skipped.dedup_by(|a, b| a.glyph == b.glyph);
    if let Some(judge) = judge {
        judge_capitals(
            font,
            judge,
            &mut ops,
            &mut letters,
            &mut forms,
            &mut skipped,
            &joins,
        )?;
    }
    if !joins_any && ops.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "no letter of the font can be joined",
        )
        .with_hint("Joining needs lowercase letters drawn with strokes: run `glyph derive --all`, then join again."));
    }
    // The letters whose forms, or which themselves, the batch places,
    // deletes or anchors; the rest stand as they are. If nothing is placed,
    // there is no step at all. A font joined as this run would join it is
    // left alone, with nothing to save and no step to undo (as with `join
    // off` on a font that does not join).
    let redrawn = letters_changed_by(&letters, &ops);
    let unchanged = letters.len().saturating_sub(redrawn.len());
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(
            if tune_ways {
                JOIN_LABEL
            } else {
                JOIN_UNTUNED_LABEL
            }
            .into(),
        ),
        ops,
    });
    crate::timing::note(
        "join on: the batch",
        match &op {
            Some(Op::Batch { ops, .. }) => format!("{} ops", ops.len()),
            _ => "nothing to apply".to_owned(),
        },
    );
    Ok(Joining {
        op,
        letters,
        forms,
        skipped,
        kept_by_hand,
        redrawn_stale,
        redrawn,
        unchanged,
    })
}

/// The letters among `letters` whose forms, or which themselves, `ops`
/// place, delete or anchor.
fn letters_changed_by(letters: &[String], ops: &[Op]) -> Vec<String> {
    let touched: BTreeSet<&str> = ops
        .iter()
        .filter_map(|op| match op {
            Op::RestoreGlyph { glyph } => Some(glyph.name.as_str()),
            Op::DeleteGlyph { name } | Op::SetAnchors { glyph: name, .. } => Some(name.as_str()),
            _ => None,
        })
        .map(|name| JoinForm::of_name(name).map_or(name, |(of, _)| of))
        .collect();
    letters
        .iter()
        .filter(|l| touched.contains(l.as_str()))
        .cloned()
        .collect()
}

/// The letters drawn to join of a font not yet joined by this engine, each
/// as a whole-font run restores it ([`drawn_letter`]). Also the font as
/// restoring them leaves it (with the letters built on them following).
/// The run reads, tunes and draws its forms from these, so no form is drawn
/// from a letter that the batch replaces. `None` when no letter that
/// another is built on changes, or when the font is joined by this engine
/// already. (Its letters are then drawn this way, except one edited since,
/// which the run's follow-up takes.) The run then goes as it always did.
fn letters_drawn_ahead(font: &Font, style: &JoinStyle) -> Result<Option<(Font, Vec<Op>)>> {
    if font.join_engine == JOIN_ENGINE && is_joined(font) {
        return Ok(None);
    }
    let mid = levels_in_use(font).contains(&Level::Mid);
    // As the run reads its letters (`tuned_at`): a letter that it cannot
    // read is skipped there, and so nothing restores it.
    let names: Vec<&str> = font
        .ordered_glyphs()
        .filter(|g| joins_in(font, g) && !leads(g))
        .map(|g| g.name.as_str())
        .collect();
    let drawn: Vec<Option<Glyph>> = {
        use rayon::prelude::*;
        names
            .par_iter()
            .map(|name| {
                let g = font.glyphs.get(*name)?;
                let (enters, leaves) = drawn_to_join_mid(font, style, g, mid)?;
                letter_of_mid(font, style, name, mid).ok()?;
                drawn_letter(font, style, g, enters, leaves, LetterEnds::KeepInk)
                    .ok()
                    .filter(|d| !stands_in(font, d))
            })
            .collect()
    };
    let ops: Vec<Op> = drawn
        .into_iter()
        .flatten()
        .map(|glyph| Op::RestoreGlyph { glyph })
        .collect();
    if ops.is_empty() || !restores_a_base(font, &ops) {
        return Ok(None);
    }
    let mut after = font.clone();
    crate::ops::apply(
        &mut after,
        &Op::Batch {
            label: Some(JOIN_LABEL.into()),
            ops: ops.clone(),
        },
    )?;
    crate::ops::restore_derived_outlines(&mut after)?;
    Ok(Some((after, ops)))
}

/// Whether `ops` restore a letter whole, or anchor one, that other letters
/// are built on (an accented letter on its base). Once they apply, those
/// letters follow it and may need their forms drawn again.
fn restores_a_base(font: &Font, ops: &[Op]) -> bool {
    let restored: BTreeSet<&str> = ops
        .iter()
        .filter_map(|op| match op {
            Op::RestoreGlyph { glyph } if JoinForm::of_glyph(glyph).is_none() => {
                Some(glyph.name.as_str())
            }
            Op::SetAnchors { glyph, .. } => Some(glyph.as_str()),
            _ => None,
        })
        .collect();
    !restored.is_empty()
        && font.glyphs.values().any(|g| {
            g.components
                .iter()
                .any(|c| restored.contains(c.base.as_str()))
        })
}

/// Put the capitals that `ops` joins by their shape before `judge`, on the
/// font as `ops` would join it. Take the form of each capital that the
/// judge sets apart out of `ops` (and out of the font, where an earlier run
/// gave it one).
#[allow(clippy::too_many_arguments)]
fn judge_capitals(
    font: &Font,
    judge: &mut CapitalJudge<'_>,
    ops: &mut Vec<Op>,
    letters: &mut Vec<String>,
    forms: &mut Vec<String>,
    skipped: &mut Vec<Skipped>,
    joins: &str,
) -> Result<()> {
    let candidates: Vec<CapitalTrial> = letters
        .iter()
        .filter(|l| {
            font.glyphs
                .get(l.as_str())
                .is_some_and(|g| leads(g) && g.joins != Some(true))
        })
        .map(|l| CapitalTrial {
            capital: l.clone(),
            form: JoinForm::new(None, true).name_for(l),
        })
        .collect();
    if candidates.is_empty() {
        return Ok(());
    }
    let mut probe = font.clone();
    crate::ops::apply(
        &mut probe,
        &Op::Batch {
            label: Some(JOIN_LABEL.into()),
            ops: ops.clone(),
        },
    )?;
    crate::ops::restore_derived_outlines(&mut probe)?;
    // Every capital that leads once the run is through, whether drawn again
    // now or not. The judge keeps its readings by the glyphs they show, so
    // one that it has read costs it nothing.
    let trials: Vec<CapitalTrial> = candidates
        .into_iter()
        .filter(|t| probe.glyphs.contains_key(&t.form))
        .collect();
    if trials.is_empty() {
        return Ok(());
    }
    for apart in judge(&probe, &trials)? {
        let Some(t) = trials.iter().find(|t| t.capital == apart.glyph) else {
            continue;
        };
        ops.retain(|op| !matches!(op, Op::RestoreGlyph { glyph } if glyph.name == t.form));
        if font.glyphs.contains_key(&t.form) {
            ops.push(Op::DeleteGlyph {
                name: t.form.clone(),
            });
        }
        if let Some(record) = apart_record(font, &t.capital, joins, &apart.reason) {
            ops.push(record);
        }
        letters.retain(|l| *l != t.capital);
        forms.retain(|f| *f != t.form);
        skipped.push(apart);
    }
    Ok(())
}

/// Set whether a letter joins the next one (`Some(true)`), stands apart
/// (`Some(false)`) or joins by its shape (`None`), as one undo step. In a
/// font whose letters join, the joins are drawn again with it, so the
/// letter's forms come or go in the same step. The letter must be one that
/// can join or lead (a lowercase letter or a capital).
pub fn set_join(font: &Font, glyph: &str, choice: Option<bool>) -> Result<Op> {
    let g = font.glyph(glyph)?;
    if !joinable(g) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{glyph}` is not a letter that joins"),
        )
        .with_detail("glyph", glyph)
        .with_hint("Only letters join: name a lowercase letter or a capital."));
    }
    let mut ops = vec![Op::SetGlyphJoins {
        glyph: glyph.to_owned(),
        joins: choice,
    }];
    if is_joined(font) {
        let mut after = font.clone();
        after.glyph_mut(glyph)?.joins = choice;
        let changed = after.glyph(glyph)?.clone();
        // This letter's forms only: the rest of the font stays as it is.
        let own: Vec<String> = font
            .ordered_glyphs()
            .filter(|f| JoinForm::of_glyph(f).is_some_and(|(of, _)| of == glyph))
            .map(|f| f.name.clone())
            .collect();
        let forms: Vec<Glyph> = if choice == Some(false) {
            Vec::new()
        } else if leads(&changed) {
            match capital_form(&after, glyph)? {
                Ok(form) => vec![form],
                Err(_) => Vec::new(),
            }
        } else {
            forms_of(&after, glyph, LetterEnds::KeepInk)?
        };
        // Set apart, the letter gives up every form, a person's too: that
        // is the decision. When joining, a form that the person made theirs
        // stays.
        let apart = choice == Some(false);
        let keeps = |name: &str| !apart && by_hand(font, name, false) == ByHand::Kept;
        for name in own
            .iter()
            .filter(|n| !forms.iter().any(|f| &f.name == *n) && !keeps(n))
        {
            ops.push(Op::DeleteGlyph { name: name.clone() });
        }
        let forms: Vec<Glyph> = forms.into_iter().filter(|f| !keeps(&f.name)).collect();
        // A letter drawn to join carries its anchors itself: set apart, it
        // gives them up; joining again, it takes them back with its forms.
        if choice == Some(false) && g.anchors.iter().any(|a| a.name == ENTRY || a.name == EXIT) {
            ops.push(Op::SetAnchors {
                glyph: glyph.to_owned(),
                anchors: g
                    .anchors
                    .iter()
                    .filter(|a| a.name != ENTRY && a.name != EXIT)
                    .cloned()
                    .collect(),
            });
        }
        for form in forms {
            if form.name == glyph {
                ops.push(Op::SetAnchors {
                    glyph: glyph.to_owned(),
                    anchors: form.anchors.clone(),
                });
            } else {
                ops.push(Op::RestoreGlyph { glyph: form });
            }
        }
    }
    Ok(Op::Batch {
        label: Some(format!(
            "{} {glyph}",
            match choice {
                Some(true) => "join",
                Some(false) => "set apart",
                None => "let the shape join",
            }
        )),
        ops,
    })
}

/// Stop joining: every joined form is removed from the font, as one undo step. A
/// font whose letters do not join is left as it is.
pub fn join_off(font: &Font) -> Joining {
    let mut letters = Vec::new();
    let mut forms = Vec::new();
    for g in font.ordered_glyphs() {
        if let Some((letter, _)) = JoinForm::of_glyph(g) {
            if !letters.iter().any(|l| l == letter) {
                letters.push(letter.to_owned());
            }
            forms.push(g.name.clone());
        }
    }
    // Letters drawn to join carry their anchors themselves.
    let anchored: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| {
            joins_in(font, g) && g.anchors.iter().any(|a| a.name == ENTRY || a.name == EXIT)
        })
        .collect();
    for g in &anchored {
        if !letters.contains(&g.name) {
            letters.push(g.name.clone());
        }
    }
    let op = (!forms.is_empty() || !anchored.is_empty()).then(|| {
        let mut ops: Vec<Op> = forms
            .iter()
            .map(|name| Op::DeleteGlyph { name: name.clone() })
            .collect();
        for g in &anchored {
            ops.push(Op::SetAnchors {
                glyph: g.name.clone(),
                anchors: g
                    .anchors
                    .iter()
                    .filter(|a| a.name != ENTRY && a.name != EXIT)
                    .cloned()
                    .collect(),
            });
        }
        if !font.join_alternates.is_empty() {
            ops.push(Op::SetJoinAlternates {
                alternates: BTreeMap::new(),
            });
        }
        // No forms, so no engine to record.
        if font.join_engine != 0 {
            ops.push(Op::SetJoinEngine { engine: 0 });
        }
        Op::Batch {
            label: Some(UNJOIN_LABEL.into()),
            ops,
        }
    });
    Joining {
        op,
        letters,
        forms,
        skipped: Vec::new(),
        kept_by_hand: Vec::new(),
        redrawn_stale: Vec::new(),
        redrawn: Vec::new(),
        unchanged: 0,
    }
}

/// Draw the joined forms of every letter that a change touched again, from
/// the letter as it now is, tuned against the other letters' forms. A form
/// draws the letter's own strokes, so it is drawn anew whenever they
/// change. For such a change the inverse needs nothing extra: undoing the
/// change draws the forms again the same way. A letter that can no longer
/// join keeps its forms as they were.
///
/// A change to the join style, the lines or the pen (a sweep) decides again
/// which letters join, as `font join on` decides it by ink (see
/// [`sweep_joins`]). That decision adds and removes forms, so it is
/// recorded: the inverse that this returns puts the joins back as they
/// were, and then takes the change back.
///
/// `tuned` says whether the letters were tuned when the font was joined
/// ([`joined_tuned`], read before the op applied). `ops::apply` calls this
/// after every op. A batch that only accepts drawings calls
/// [`follow_forms_together`] instead, once for all the letters that its ops
/// drew.
pub(crate) fn follow_forms(
    font: &mut Font,
    op: &Op,
    reply: Reply,
    inverse: Op,
    tuned: Option<bool>,
    following: &mut crate::dependents::Following,
) -> (Reply, Op) {
    // A style that `font join on` chose comes with the forms that it drew; a run
    // that draws the joins places every form itself.
    if following.draws_joins || matches!(op, Op::SetJoinStyle { style: Some(s) } if s.chosen) {
        return (reply, inverse);
    }
    let sweeping = sweeps_joins(op);
    // Only a change to a drawing, its spacing or the lines and pen it is
    // drawn on reaches the forms; a kern or a note does not.
    let draws = sweeping
        || matches!(
            op,
            Op::SetStrokes { .. }
                | Op::TransformGlyph { .. }
                | Op::SetSegmentCurve { .. }
                | Op::SetGlyphPen { .. }
                // The letter's pen scale reaches its forms as its pen does:
                // putting the letter back drew them at the new scale, and
                // the op did not (item 161).
                | Op::SetPenScale { .. }
                | Op::SetGlyphApex { .. }
                | Op::SetExitReach { .. }
                | Op::SetAdvance { .. }
                | Op::SetSidebearings { .. }
                | Op::SetComponents { .. }
                | Op::SetShapes { .. }
                | Op::SetAnchors { .. }
                | Op::Bake { .. }
                | Op::Unbake { .. }
                | Op::ExtractStrokes { .. }
                | Op::DeriveGlyph { .. }
                | Op::SetOutline { .. }
                | Op::RestoreGlyph { .. }
                | Op::SetMonospace { .. }
        );
    if !draws || !following.is_joined(font) {
        return (reply, inverse);
    }
    // A change that is put back (an undo of a change that an older
    // Loveletter recorded) draws the forms that the font has, as that change
    // drew them. A change that this build records puts its joins back
    // itself (`JOINS_BACK_LABEL`), and does not come here.
    if sweeping && !following.puts_back {
        match sweep_joins(font, tuned.unwrap_or(true), reply.clone(), following) {
            Ok(Some((reply, joins_back))) => {
                return (
                    reply,
                    Op::Batch {
                        label: Some(JOINS_BACK_LABEL.into()),
                        ops: vec![joins_back, inverse],
                    },
                );
            }
            // The run found nothing that differs: the forms stand.
            Ok(None) => return (reply, inverse),
            // No letter can join now, or the run could not be applied: the
            // forms that the font has are drawn with the new pen.
            Err(_) => {}
        }
    }
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    // A form that a person edited by hand is theirs: the following never
    // draws over it, whatever changed. `font join on` reports when it has
    // gone stale against its letter, and draws it again then.
    let mut redrawn: Vec<String> = Vec::new();
    if sweeping {
        let style = join_style(font);
        let AllForms {
            drawn: all,
            mut alternates,
            ..
        } = all_forms(font, &style, true, LetterEnds::AsDrawn);
        for (name, lefts) in font.join_alternates.clone() {
            if let std::collections::btree_map::Entry::Vacant(slot) = alternates.entry(name) {
                if kept_by_hand(font, slot.key()) {
                    slot.insert(lefts);
                } else {
                    let name = slot.into_key();
                    font.remove_glyph(&name);
                }
            }
        }
        font.join_alternates = alternates;
        for (letter, forms) in all {
            if has_forms(font, &letter) {
                for glyph in forms {
                    if kept_by_hand(font, &glyph.name) {
                        continue;
                    }
                    redrawn.push(glyph.name.clone());
                    font.insert_glyph(glyph);
                }
            }
        }
    } else {
        for letter in &changed {
            if !has_forms(font, letter) {
                continue;
            }
            // The font stands still while one letter's forms are worked out,
            // so whether it joins at the middle is read once for them all.
            let forms = crate::timing::timed(&format!("follow forms of {letter}"), || {
                with_mid_known(font, || forms_of(font, letter, LetterEnds::AsDrawn))
            });
            if let Ok(forms) = forms {
                for glyph in forms {
                    if kept_by_hand(font, &glyph.name) {
                        continue;
                    }
                    redrawn.push(glyph.name.clone());
                    font.insert_glyph(glyph);
                }
            }
        }
    }
    let reply = match reply {
        Reply::Changed { mut glyphs } if !redrawn.is_empty() => {
            glyphs.extend(redrawn.into_iter().filter(|n| !changed.contains(n)));
            Reply::Changed { glyphs }
        }
        // The glyph replied with was itself drawn again (a letter drawn to
        // join takes its anchors anew): reply with it as it now stands.
        Reply::Glyph { glyph } if redrawn.contains(&glyph.name) => Reply::Glyph {
            glyph: Box::new(font.glyphs.get(&glyph.name).cloned().unwrap_or(*glyph)),
        },
        other => other,
    };
    (reply, inverse)
}

/// Whether `op` changes what every joined form is drawn for: the join
/// style, the lines or the pen.
pub(crate) fn sweeps_joins(op: &Op) -> bool {
    matches!(
        op,
        Op::SetJoinStyle { .. }
            | Op::SetMetrics { .. }
            | Op::SetStyle { .. }
            | Op::SetScriptStyle { .. }
    )
}

/// Whether the letters of a joined font were tuned when it was joined
/// (`font join on`), or each took its first way (`--untuned`). Every form
/// records the joins that it was drawn for, tuned or not ([`joins_stamp`]).
/// A font whose forms record neither (an older Loveletter drew them) counts
/// as tuned, as a plain `font join on` would join it.
pub fn joined_tuned(font: &Font) -> bool {
    let style = join_style(font);
    let untuned = joins_stamp(font, &style, false);
    let recorded = |stamp: &str| {
        font.glyphs.values().any(|g| {
            JoinForm::of_glyph(g).is_some()
                && g.joins_drawn_from
                    .as_ref()
                    .is_some_and(|from| from.joins == stamp)
        })
    };
    !recorded(&untuned) || recorded(&joins_stamp(font, &style, true))
}

/// Read before a sweep applies ([`sweeps_joins`]): whether the font's
/// letters were tuned when it was joined. Once the sweep has applied, no
/// form records the joins as they then are, so the answer is read first.
/// `None` for any other op, in a font that does not join, and while a
/// change is put back.
pub(crate) fn tuned_before(
    font: &Font,
    op: &Op,
    following: &mut crate::dependents::Following,
) -> Option<bool> {
    if !sweeps_joins(op)
        || following.draws_joins
        || following.puts_back
        || !following.is_joined(font)
    {
        return None;
    }
    Some(joined_tuned(font))
}

/// How the reason starts that a reading gives for a capital that it sets
/// apart (`joined, Глеб read as Плеб`, see [`CapitalJudge`]). The reasons
/// that the ink gives start otherwise.
pub const READ_JOINED: &str = "joined, ";

/// Whether a reading set the capital `glyph` apart: it leads, nobody set it
/// to join, and its record gives a reading as the reason.
fn read_apart(glyph: &Glyph) -> bool {
    leads(glyph)
        && glyph.joins != Some(true)
        && glyph
            .joins_drawn_from
            .as_ref()
            .and_then(|from| from.apart.as_deref())
            .is_some_and(|why| why.starts_with(READ_JOINED))
}

/// Decide again which letters of a joined font join, after a change to the
/// join style, the lines or the pen: make the run that `font join on` makes
/// by ink, on the font as the change left it, and apply it. The run chooses
/// the join height again where a run chose it before, draws every form,
/// gives a form to each letter that joins now, and takes the forms of each
/// letter that stands apart now. A form that a person edited by hand is
/// kept, as the run keeps it. So the font ends as `font join on` would
/// leave it by ink, whatever it was before the change.
///
/// The ink cannot tell how a word reads. So a capital that a reading set
/// apart ([`read_apart`]) stays apart, with the record of that reading as
/// it is. The record names the joins as they were then. So the next `font
/// join on` finds it stale, and judges the capital again, by ink and by
/// reading.
///
/// Returns the reply with the glyphs that the run changed, and the op that
/// puts the joins back as they were; `None` when the run changes nothing.
/// It fails when no letter can join or when the run does not apply; the
/// font is then as it was.
fn sweep_joins(
    font: &mut Font,
    tuned: bool,
    reply: Reply,
    following: &mut crate::dependents::Following,
) -> Result<Option<(Reply, Op)>> {
    let run = crate::timing::timed("joins decided again after the change", || {
        join_on_judged_styled(font, tuned, None, None, false, true)
    })?;
    let Some(Op::Batch { label, mut ops }) = run.op else {
        return Ok(None);
    };
    let read: BTreeSet<&str> = font
        .glyphs
        .values()
        .filter(|g| read_apart(g))
        .map(|g| g.name.as_str())
        .collect();
    if !read.is_empty() {
        ops.retain(|op| match op {
            Op::RestoreGlyph { glyph } => {
                let of = JoinForm::of_name(&glyph.name).map_or(glyph.name.as_str(), |(of, _)| of);
                !read.contains(of)
            }
            _ => true,
        });
    }
    if ops.is_empty() {
        return Ok(None);
    }
    // The run is a change of its own, with its own follows. The index of
    // the change around it is read again afterwards.
    let applied = crate::ops::apply(font, &Op::Batch { label, ops });
    following.refresh_all();
    let (drawn, joins_back) = applied?;
    let Reply::Changed { glyphs: drawn } = drawn else {
        return Ok(Some((reply, joins_back)));
    };
    let reply = match reply {
        Reply::Changed { mut glyphs } => {
            let named: BTreeSet<&str> = glyphs.iter().map(String::as_str).collect();
            let more: Vec<String> = drawn
                .into_iter()
                .filter(|n| !named.contains(n.as_str()))
                .collect();
            glyphs.retain(|n| font.glyphs.contains_key(n));
            glyphs.extend(more);
            Reply::Changed { glyphs }
        }
        other => other,
    };
    Ok(Some((reply, joins_back)))
}

/// Whether the font holds a joined form of `letter`.
pub(crate) fn has_forms(font: &Font, letter: &str) -> bool {
    JoinForm::ALL.into_iter().any(|f| {
        font.glyphs
            .get(&f.name_for(letter))
            .is_some_and(|g| JoinForm::of_glyph(g).is_some())
    })
}

/// [`follow_forms`] for a batch that accepts many drawings and keeps their
/// forms until an op needs them (see
/// `dependents::Following::deferred_drawings`): draw the joined forms of
/// every letter among `changed` again, from the letter as it now is.
///
/// The other letters' forms are read once, as they stand now, and every
/// letter is tuned against that one reading. So the forms of a letter do
/// not depend on its place among `changed`, and the letters are drawn side
/// by side. A form that a person edited by hand stays as it is. Returns the
/// forms drawn, and each of them as it was before.
pub(crate) fn follow_forms_together(
    font: &mut Font,
    changed: &[String],
    following: &mut crate::dependents::Following,
) -> (Vec<String>, Vec<crate::natural_variation::AsItWas>) {
    use rayon::prelude::*;
    if !following.is_joined(font) {
        return (Vec::new(), Vec::new());
    }
    let letters: Vec<&String> = changed
        .iter()
        .filter(|letter| has_forms(font, letter))
        .collect();
    if letters.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let partners = drawn_partners_of(font);
    let shared: &Font = font;
    // Whether the font joins at the middle is read once for every letter.
    let mid = MidKnown::of(shared);
    let drawn: Vec<Result<Vec<Glyph>>> = crate::timing::timed_sized(
        "follow forms of the letters drawn again",
        || {
            letters
                .par_iter()
                .map(|letter| {
                    mid.within(|| forms_of_among(shared, letter, &partners, LetterEnds::AsDrawn))
                })
                .collect()
        },
        |_| format!("{} letters", letters.len()),
    );
    let mut redrawn: Vec<String> = Vec::new();
    let mut was = Vec::new();
    for glyph in drawn.into_iter().flatten().flatten() {
        if kept_by_hand(font, &glyph.name) {
            continue;
        }
        redrawn.push(glyph.name.clone());
        match font.glyphs.get_mut(&glyph.name) {
            Some(held) => was.push((glyph.name.clone(), Some(std::mem::replace(held, glyph)))),
            None => {
                was.push((glyph.name.clone(), None));
                font.insert_glyph(glyph);
            }
        }
    }
    (redrawn, was)
}

/// In a font whose letters join, give a letter that can join now and lacks
/// its forms (one just added, or one that just got its strokes) its forms,
/// as part of the same change. The forms join the reply, and the inverse
/// takes them out again. `ops::apply` calls this after every op.
pub(crate) fn follow_new_letters(
    font: &mut Font,
    op: &Op,
    reply: Reply,
    inverse: Op,
    following: &mut crate::dependents::Following,
) -> Result<(Reply, Op)> {
    // The ops of a batch were each followed as they applied; a run that
    // draws the joins gives every letter its forms itself.
    if matches!(op, Op::Batch { .. }) || following.draws_joins || !following.is_joined(font) {
        return Ok((reply, inverse));
    }
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    let mut added: Vec<String> = Vec::new();
    for name in changed {
        let Some(g) = font.glyphs.get(&name) else {
            continue;
        };
        let has = |form: JoinForm| {
            font.glyphs
                .get(&form.name_for(&name))
                .is_some_and(|f| JoinForm::of_glyph(f).is_some())
        };
        if !joins_in(font, g) || entered_forms(&levels_in_use(font)).into_iter().all(has) {
            continue;
        }
        // A letter with nothing to join from yet waits for its strokes.
        let Ok(forms) = forms_of(font, &name, LetterEnds::AsDrawn) else {
            continue;
        };
        for form in forms {
            if !font.glyphs.contains_key(&form.name) {
                added.push(form.name.clone());
                font.insert_glyph(form);
            }
        }
    }
    if added.is_empty() {
        return Ok((reply, inverse));
    }
    let reply = match reply {
        Reply::Changed { mut glyphs } => {
            glyphs.extend(added.iter().cloned());
            Reply::Changed { glyphs }
        }
        glyph => glyph,
    };
    let mut ops: Vec<Op> = added
        .into_iter()
        .map(|name| Op::DeleteGlyph { name })
        .collect();
    ops.push(inverse);
    Ok((reply, Op::Batch { label: None, ops }))
}

/// A letter that joins, as the feature code and the layout read it.
#[derive(Debug, Clone, PartialEq)]
pub struct JoinedLetter<'a> {
    pub letter: &'a str,
    /// The height that it leaves at.
    pub leaves: Level,
    /// For a letter drawn to join, the height that it is drawn to be entered at: it
    /// joins as itself, and takes a form only when entered from another
    /// height. `None` for a letter that takes all of its forms.
    pub drawn: Option<Level>,
    /// A capital: it leaves (through its `.join_out` form) but is never
    /// entered, so it is not a context that a letter before it leaves for.
    pub leads_only: bool,
}

/// The letters that join, in display order: each carries all of its forms.
/// How a letter leaves is read off its forms' `exit` anchor, so the code
/// that picks the forms and the forms themselves cannot disagree.
pub fn joined_letters(font: &Font) -> Vec<JoinedLetter<'_>> {
    let slant = font.metrics.slant();
    let style = join_style(font);
    let levels = levels_in_use(font);
    font.ordered_glyphs()
        .filter(|g| JoinForm::of_glyph(g).is_none())
        .filter_map(|g| {
            let has = |f: JoinForm| {
                font.glyphs
                    .get(&f.name_for(&g.name))
                    .is_some_and(|f| JoinForm::of_glyph(f).is_some())
            };
            let at = |glyph: &Glyph, name: &str| {
                let a = glyph.anchors.iter().find(|a| a.name == name)?;
                Some((slant.inverse() * Point::new(a.x, a.y)).y)
            };
            // The band each anchor sits in, as the compiler groups `curs`
            // (see `JoinBands`): an exit a few units off its plug is still
            // read at its level.
            let level = |y: f64| Level::of(y, 0.0, font.metrics.x_height);
            let start_form = JoinForm::new(None, true);
            if leads(g) && has(start_form) {
                let start = font.glyphs.get(&start_form.name_for(&g.name))?;
                return Some(JoinedLetter {
                    letter: g.name.as_str(),
                    leaves: side_at(Some(at(start, EXIT)?), &style),
                    drawn: None,
                    leads_only: true,
                });
            }
            // A letter that has every form's name is one that takes all of
            // its forms — unless it carries its own entry and exit anchors,
            // which is how a letter drawn to join joins as itself even now
            // that a low-entry one also draws its low forms beside it.
            if entered_forms(&levels).into_iter().all(has)
                && !g.anchors.iter().any(|a| a.name == ENTRY || a.name == EXIT)
            {
                let start = font
                    .glyphs
                    .get(&JoinForm::new(None, true).name_for(&g.name))?;
                return Some(JoinedLetter {
                    letter: g.name.as_str(),
                    leaves: level(at(start, EXIT)?),
                    drawn: None,
                    leads_only: false,
                });
            }
            // A letter drawn to join carries its anchors itself.
            let enters = level(at(g, ENTRY)?);
            let leaves = level(at(g, EXIT)?);
            drawn_forms(enters, &levels)
                .into_iter()
                .all(has)
                .then_some(JoinedLetter {
                    letter: g.name.as_str(),
                    leaves,
                    drawn: Some(enters),
                    leads_only: false,
                })
        })
        .collect()
}

/// The form that each glyph of a run takes, as the `calt` code that
/// [`feature_code`] writes picks it:
/// - a letter followed by a letter that joins leaves;
/// - a letter after one that leaves is entered at the height where that
///   one leaves;
/// - a letter neither entered nor leaving stands as it is.
///
/// Marks are looked past, as the lookups ignore them. `run` is glyph names
/// after ligatures, left to right; the result has one name per entry.
pub fn joined_run(
    font: &Font,
    letters: &[JoinedLetter<'_>],
    run: &[Option<&str>],
) -> Vec<Option<String>> {
    let find = |name: Option<&str>| letters.iter().find(|l| Some(l.letter) == name);
    // A letter that a leaving one joins into: never a capital.
    let entered = |name: Option<&str>| find(name).filter(|l| !l.leads_only);
    let mut out: Vec<Option<String>> = run.iter().map(|n| n.map(str::to_owned)).collect();
    let on_line: Vec<usize> = (0..run.len())
        .filter(|&i| {
            !run[i]
                .and_then(|n| font.glyphs.get(n))
                .is_some_and(Glyph::is_mark)
        })
        .collect();
    let leaves: Vec<bool> = on_line
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            find(run[i]).is_some() && on_line.get(k + 1).and_then(|&j| entered(run[j])).is_some()
        })
        .collect();
    for (k, &i) in on_line.iter().enumerate() {
        let Some(here) = find(run[i]) else {
            continue;
        };
        if here.leads_only {
            // A capital takes its form that leaves, or stands as it is.
            if leaves[k] {
                out[i] = Some(JoinForm::new(None, true).name_for(here.letter));
            }
            continue;
        }
        let before = k
            .checked_sub(1)
            .filter(|&p| leaves[p])
            .and_then(|p| find(run[on_line[p]]));
        let from = before.map(|p| p.leaves);
        if let Some(own) = here.drawn {
            // Drawn to join: itself, but entered from another height,
            // without its lead-in where nothing comes into it, and without
            // its lead-out where nothing follows it. A middle-height letter
            // drawn to the low plug takes its own mid form mid-word, not the
            // base glyph drawn at the low plug.
            if let Some(h) = from.filter(|h| *h != own) {
                out[i] = Some(JoinForm::entered(h, leaves[k]).name_for(here.letter));
            } else if from.is_none() {
                let start = JoinForm::new(None, leaves[k]).name_for(here.letter);
                if font.glyphs.contains_key(&start) {
                    out[i] = Some(start);
                }
            } else if !leaves[k] {
                let end = JoinForm::entered(own, false).name_for(here.letter);
                if font.glyphs.contains_key(&end) {
                    out[i] = Some(end);
                }
            } else if own == Level::Mid {
                out[i] = Some(JoinForm::entered(own, true).name_for(here.letter));
            }
            continue;
        }
        let alone = JoinForm::ALONE.name_for(here.letter);
        if from.is_none() && !leaves[k] && font.glyphs.contains_key(&alone) {
            out[i] = Some(alone);
        } else if let Some(form) = JoinForm::of(from, leaves[k]) {
            let alternate =
                before.and_then(|p| alternate_after(font, here.letter, p.letter, leaves[k]));
            out[i] = Some(alternate.map_or_else(|| form.name_for(here.letter), str::to_owned));
        }
    }
    out
}

/// Every glyph that a letter drawn to join leaves as: itself, its forms
/// entered from the heights that it does not start at, and its start form
/// where it has one. Only the forms that the font is drawn for.
fn drawn_leaving(font: &Font, letter: &str, own: Level) -> Vec<String> {
    let mut out = vec![letter.to_owned()];
    out.extend(
        own.others()
            .map(|lv| JoinForm::entered(lv, true).name_for(letter)),
    );
    let start = JoinForm::new(None, true).name_for(letter);
    if font.glyphs.contains_key(&start) {
        out.push(start);
    }
    out.retain(|name| font.glyphs.contains_key(name));
    out
}

/// Every form of `letter` that leaves for the next letter: its standard
/// ones and its alternates that leave, the ones that the font is drawn for.
fn leaving_forms(font: &Font, letter: &str) -> Vec<String> {
    let mut out: Vec<String> = std::iter::once(JoinForm::new(None, true))
        .chain(Level::ALL.into_iter().map(|lv| JoinForm::entered(lv, true)))
        .map(|f| f.name_for(letter))
        .filter(|name| font.glyphs.contains_key(name))
        .collect();
    for name in font.join_alternates.keys() {
        if let Some((of, form)) = JoinForm::of_name(name)
            && of == letter
            && form.leaves
            && font.glyphs.contains_key(name)
        {
            out.push(name.clone());
        }
    }
    out
}

/// The OpenType code that joins the letters, called from `calt`. First,
/// every letter followed by a letter that joins takes its form that leaves.
/// Then every letter after one that leaves is entered at the height where
/// that one leaves (a leaving form becomes the entered form that leaves
/// too, and a plain letter becomes the last of the run). Both steps look
/// past marks. Empty when no letter joins. The `entry` and `exit` anchors
/// need no code: the compiler writes `curs` from them.
pub fn feature_code(font: &Font) -> String {
    let letters = joined_letters(font);
    if letters.is_empty() {
        return String::new();
    }
    // The letters that a leaving letter joins into: every one but the capitals.
    let all: Vec<&str> = letters
        .iter()
        .filter(|l| !l.leads_only)
        .map(|l| l.letter)
        .collect();
    // A letter drawn to join takes no form unless entered from the other
    // height; every other letter takes its five, a capital its one.
    let formed: Vec<&str> = letters
        .iter()
        .filter(|l| l.drawn.is_none() && !l.leads_only)
        .map(|l| l.letter)
        .collect();
    let capitals: Vec<&str> = letters
        .iter()
        .filter(|l| l.leads_only)
        .map(|l| l.letter)
        .collect();
    if all.is_empty() {
        return String::new();
    }
    let start = JoinForm::new(None, true);
    let mut out = String::from("# Joined letters, read off each letter's forms.\n");
    out.push_str(&format!("@loveletter_joins = [{}];\n", all.join(" ")));
    if !formed.is_empty() {
        out.push_str(&format!("@loveletter_formed = [{}];\n", formed.join(" ")));
        let starts: Vec<String> = formed.iter().map(|l| start.name_for(l)).collect();
        out.push_str(&format!("@loveletter_starts = [{}];\n", starts.join(" ")));
        out.push_str("lookup loveletter_join_out {\n");
        for l in &formed {
            out.push_str(&format!("    sub {l} by {};\n", start.name_for(l)));
        }
        out.push_str("} loveletter_join_out;\n");
    }
    if !capitals.is_empty() {
        out.push_str(&format!(
            "@loveletter_capitals = [{}];\n",
            capitals.join(" ")
        ));
        out.push_str("lookup loveletter_capital_out {\n");
        for l in &capitals {
            out.push_str(&format!("    sub {l} by {};\n", start.name_for(l)));
        }
        out.push_str("} loveletter_capital_out;\n");
    }
    // A letter drawn to join that ends a run takes its end form, entered at
    // its own height with no exit; the letter before it still leaves into
    // it, so the entry rules read the end forms as letters that join.
    let ending: Vec<(&str, Level)> = letters
        .iter()
        .filter(|l| !l.leads_only)
        .filter_map(|l| l.drawn.map(|own| (l.letter, own)))
        .filter(|(letter, own)| {
            font.glyphs
                .contains_key(&JoinForm::entered(*own, false).name_for(letter))
        })
        .collect();
    // What follows a letter when `loveletter_join_enter` reads it: a
    // letter that joins, or, for one with five forms, the form that starts
    // a run, which `loveletter_join_leave` has already given it.
    let next = if formed.is_empty() {
        "@loveletter_joins"
    } else {
        "[@loveletter_joins @loveletter_starts]"
    };
    // The same, with the end forms that `loveletter_join_end` already made: the
    // letter before a run's last letter still leaves into it.
    let end_forms: Vec<String> = ending
        .iter()
        .map(|(letter, own)| JoinForm::entered(*own, false).name_for(letter))
        .collect();
    let mut next_class = vec!["@loveletter_joins"];
    if !formed.is_empty() {
        next_class.push("@loveletter_starts");
    }
    next_class.extend(end_forms.iter().map(String::as_str));
    let next_or_end = if next_class.len() == 1 {
        "@loveletter_joins".to_owned()
    } else {
        format!("[{}]", next_class.join(" "))
    };
    let mut enter_rules = String::new();
    for level in Level::ALL {
        let w = level.word();
        let leaving: Vec<String> = letters
            .iter()
            .filter(|l| l.leaves == level)
            .flat_map(|l| match l.drawn {
                None if l.leads_only => vec![start.name_for(l.letter)],
                None => leaving_forms(font, l.letter),
                Some(own) => drawn_leaving(font, l.letter, own),
            })
            .collect();
        if leaving.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "@loveletter_leaves_{w} = [{}];\n",
            leaving.join(" ")
        ));
        if !formed.is_empty() {
            out.push_str(&format!("lookup loveletter_join_in_{w} {{\n"));
            for l in &formed {
                out.push_str(&format!(
                    "    sub {} by {};\n    sub {l} by {};\n",
                    start.name_for(l),
                    JoinForm::entered(level, true).name_for(l),
                    JoinForm::entered(level, false).name_for(l)
                ));
            }
            out.push_str(&format!("}} loveletter_join_in_{w};\n"));
            enter_rules.push_str(&format!(
                "        sub @loveletter_leaves_{w} [@loveletter_starts @loveletter_formed]' lookup loveletter_join_in_{w};\n"
            ));
        }
        // Letters drawn to join from another height take their form
        // entered from this one: one that leaves when a letter follows.
        let drawn: Vec<&str> = letters
            .iter()
            .filter(|l| l.drawn.is_some_and(|own| own != level))
            .map(|l| l.letter)
            .collect();
        if !drawn.is_empty() {
            for (suffix, leaves) in [("_out", true), ("", false)] {
                out.push_str(&format!("lookup loveletter_join_drawn_in_{w}{suffix} {{\n"));
                for l in &drawn {
                    out.push_str(&format!(
                        "    sub {l} by {};\n",
                        JoinForm::entered(level, leaves).name_for(l)
                    ));
                }
                out.push_str(&format!("}} loveletter_join_drawn_in_{w}{suffix};\n"));
            }
            enter_rules.push_str(&format!(
                "        sub @loveletter_leaves_{w} [{}]' lookup loveletter_join_drawn_in_{w}_out {next_or_end};\n        sub @loveletter_leaves_{w} [{}]' lookup loveletter_join_drawn_in_{w};\n",
                drawn.join(" "),
                drawn.join(" ")
            ));
        }
        // A middle-height letter drawn to the low plug takes its own mid
        // form mid-word, entered at the middle it leaves at, not the base
        // glyph drawn at the low plug.
        if level == Level::Mid {
            let own_mid: Vec<&str> = letters
                .iter()
                .filter(|l| l.drawn == Some(Level::Mid))
                .map(|l| l.letter)
                .collect();
            if !own_mid.is_empty() {
                out.push_str("lookup loveletter_join_drawn_mid_own {\n");
                for l in &own_mid {
                    out.push_str(&format!(
                        "    sub {l} by {};\n",
                        JoinForm::entered(Level::Mid, true).name_for(l)
                    ));
                }
                out.push_str("} loveletter_join_drawn_mid_own;\n");
                enter_rules.push_str(&format!(
                    "        sub @loveletter_leaves_mid [{}]' lookup loveletter_join_drawn_mid_own {next_or_end};\n",
                    own_mid.join(" ")
                ));
            }
        }
    }
    // Alternates first: a pair that has one takes it before the standard
    // entry is tried.
    let mut alternate_rules = String::new();
    let mut groups: BTreeMap<(String, Level, u8), Vec<String>> = BTreeMap::new();
    for (name, lefts) in &font.join_alternates {
        if !font.glyphs.contains_key(name) {
            continue;
        }
        let Some((of, form)) = JoinForm::of_name(name) else {
            continue;
        };
        let (Some(from), true) = (form.from, formed.contains(&of)) else {
            continue;
        };
        groups
            .entry((of.to_owned(), from, form.alt))
            .or_insert_with(|| lefts.clone());
    }
    for (k, ((right, from, n), lefts)) in groups.iter().enumerate() {
        let entered = |leaves: bool| {
            JoinForm::entered(*from, leaves)
                .alternate(*n)
                .name_for(right)
        };
        if !font.glyphs.contains_key(&entered(true)) || !font.glyphs.contains_key(&entered(false)) {
            continue;
        }
        // What each letter before leaves as: its leaving forms, or, for a
        // letter drawn to join, itself and the forms entered from its other
        // heights (it has no others). Never a form that the font lacks.
        let before: Vec<String> = lefts
            .iter()
            .filter_map(|left| letters.iter().find(|l| !l.leads_only && l.letter == left))
            .flat_map(|l| match l.drawn {
                Some(own) => drawn_leaving(font, l.letter, own),
                None => leaving_forms(font, l.letter),
            })
            .filter(|name| font.glyphs.contains_key(name))
            .collect();
        if before.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "lookup loveletter_join_alternate_{k} {{\n    sub {} by {};\n    sub {right} by {};\n}} loveletter_join_alternate_{k};\n",
            start.name_for(right),
            entered(true),
            entered(false)
        ));
        alternate_rules.push_str(&format!(
            "        sub [{}] [{} {right}]' lookup loveletter_join_alternate_{k};\n",
            before.join(" "),
            start.name_for(right)
        ));
    }
    // Letters that start a run with their start form. A letter drawn to join
    // drops the lead-in that it is drawn with. A letter built on one (an
    // accented letter, a Cyrillic letter built on its Latin base) drops the
    // lead-in that its base is drawn with. So neither starts a word with a
    // connector coming from the left.
    let starting: Vec<&str> = letters
        .iter()
        .filter(|l| !l.leads_only)
        .map(|l| l.letter)
        .filter(|l| font.glyphs.contains_key(&start.name_for(l)))
        .collect();
    let leaving_classes: Vec<String> = Level::ALL
        .into_iter()
        .map(|lv| lv.word())
        .filter(|w| out.contains(&format!("@loveletter_leaves_{w} = [")))
        .map(|w| format!("@loveletter_leaves_{w}"))
        .collect();
    if !starting.is_empty() {
        out.push_str("lookup loveletter_join_drawn_start {\n");
        for l in &starting {
            out.push_str(&format!("    sub {l} by {};\n", start.name_for(l)));
        }
        out.push_str("} loveletter_join_drawn_start;\n");
    }
    // Letters drawn to join that end a run without their lead-out: the
    // counterpart to `starting` at the end side, entered at the height they
    // are drawn to be entered at.
    for level in Level::ALL {
        let names: Vec<&str> = ending
            .iter()
            .filter(|(_, own)| *own == level)
            .map(|(letter, _)| *letter)
            .collect();
        if names.is_empty() {
            continue;
        }
        let w = level.word();
        out.push_str(&format!("lookup loveletter_join_drawn_end_{w} {{\n"));
        for l in &names {
            out.push_str(&format!(
                "    sub {l} by {};\n",
                JoinForm::entered(level, false).name_for(l)
            ));
        }
        out.push_str(&format!("}} loveletter_join_drawn_end_{w};\n"));
    }
    // Letters that stand alone, a word of one letter: no letter leaves into
    // them and none follows, so they drop both the lead-in and the way out.
    let alone: Vec<&str> = letters
        .iter()
        .filter(|l| !l.leads_only)
        .map(|l| l.letter)
        .filter(|l| font.glyphs.contains_key(&JoinForm::ALONE.name_for(l)))
        .collect();
    if !alone.is_empty() {
        out.push_str("lookup loveletter_join_drawn_alone {\n");
        for l in &alone {
            out.push_str(&format!(
                "    sub {l} by {};\n",
                JoinForm::ALONE.name_for(l)
            ));
        }
        out.push_str("} loveletter_join_drawn_alone;\n");
    }
    out.push_str("feature calt {\n");
    if !formed.is_empty() || !capitals.is_empty() {
        out.push_str("    lookup loveletter_join_leave {\n        lookupflag IgnoreMarks;\n");
        if !formed.is_empty() {
            out.push_str(
                "        sub @loveletter_formed' lookup loveletter_join_out @loveletter_joins;\n",
            );
        }
        if !capitals.is_empty() {
            out.push_str(
                "        sub @loveletter_capitals' lookup loveletter_capital_out @loveletter_joins;\n",
            );
        }
        out.push_str("    } loveletter_join_leave;\n");
    }
    // After the leaving forms are picked (the letter before it leaves) and
    // before the entries are (the letter after it is still itself or a
    // start form): a letter drawn to join that no letter follows ends its
    // run without its lead-out.
    if !ending.is_empty() {
        out.push_str("    lookup loveletter_join_end {\n        lookupflag IgnoreMarks;\n");
        for level in Level::ALL {
            let names: Vec<&str> = ending
                .iter()
                .filter(|(_, own)| *own == level)
                .map(|(letter, _)| *letter)
                .collect();
            if names.is_empty() {
                continue;
            }
            let w = level.word();
            let leave = format!("@loveletter_leaves_{w}");
            if out.contains(&format!("{leave} = [")) {
                out.push_str(&format!(
                    "        ignore sub {leave} [{}]' {next};\n        sub {leave} [{}]' lookup loveletter_join_drawn_end_{w};\n",
                    names.join(" "),
                    names.join(" ")
                ));
            }
        }
        out.push_str("    } loveletter_join_end;\n");
    }
    // Before the entries are picked, while what follows a letter is still
    // a letter, a start form or an end form: a letter no letter leaves into
    // and none follows stands alone.
    if !alone.is_empty() {
        out.push_str("    lookup loveletter_join_alone {\n        lookupflag IgnoreMarks;\n");
        if !leaving_classes.is_empty() {
            out.push_str(&format!(
                "        ignore sub [{}] [{}]';\n",
                leaving_classes.join(" "),
                alone.join(" ")
            ));
        }
        out.push_str(&format!(
            "        ignore sub [{}]' {next_or_end};\n        sub [{}]' lookup loveletter_join_drawn_alone;\n",
            alone.join(" "),
            alone.join(" ")
        ));
        out.push_str("    } loveletter_join_alone;\n");
    }
    out.push_str("    lookup loveletter_join_enter {\n        lookupflag IgnoreMarks;\n");
    out.push_str(&alternate_rules);
    out.push_str(&enter_rules);
    out.push_str("    } loveletter_join_enter;\n");
    // After the entries are picked: a letter drawn to join that no letter
    // leaves into starts its run without its lead-in.
    if !starting.is_empty() {
        out.push_str("    lookup loveletter_join_start {\n        lookupflag IgnoreMarks;\n");
        if !leaving_classes.is_empty() {
            out.push_str(&format!(
                "        ignore sub [{}] [{}]';\n",
                leaving_classes.join(" "),
                starting.join(" ")
            ));
        }
        out.push_str(&format!(
            "        sub [{}]' lookup loveletter_join_drawn_start;\n",
            starting.join(" ")
        ));
        out.push_str("    } loveletter_join_start;\n");
    }
    out.push_str("} calt;\n");
    out
}

// Why not the CLI or the UI: the commands no longer make a font joined by an older engine or
// a seam whose ink stands apart, and no reply shows a curvature or a form name that fails to
// read back. Each test says which of these it covers.
#[cfg(test)]
mod tests {
    use super::*;

    // The CLI reaches a stale font only through a file edited to forget its
    // engine. So the three states, and what a form with no record counts as,
    // are tested here on a font built by hand.
    #[test]
    fn join_state_is_apart_without_forms_and_stale_without_this_engine() {
        let mut font = Font::new("Demo", "Regular", crate::model::Metrics::default());
        assert_eq!(JoinState::of(&font), JoinState::Apart);
        assert!(!JoinState::of(&font).stale());
        let mut form = Glyph::new("a.join_out", Vec::new(), 100.0);
        form.anchors = vec![Anchor {
            name: EXIT.to_owned(),
            x: 100.0,
            y: 30.0,
        }];
        font.insert_glyph(form);
        assert_eq!(
            JoinState::of(&font),
            JoinState::Stale {
                drawn_by: 0,
                engine: JOIN_ENGINE
            }
        );
        assert!(
            JoinState::of(&font)
                .stale_because()
                .is_some_and(|why| why.contains("older Loveletter"))
        );
        font.join_engine = JOIN_ENGINE;
        assert_eq!(JoinState::of(&font), JoinState::Current);
        assert_eq!(JoinState::of(&font).stale_because(), None);
    }

    // The names are the whole descriptor, so a name must read back as the
    // form that it was written for. The CLI e2e test cannot see a name that
    // fails to parse, only a font that does not join.
    #[test]
    fn a_form_name_reads_back() {
        for form in JoinForm::ALL {
            assert_eq!(JoinForm::of_name(&form.name_for("a")), Some(("a", form)));
        }
        assert_eq!(JoinForm::of_name("a.alt"), None);
        assert_eq!(JoinForm::of_name(".join_out"), None);
    }

    // The curvature that the measure reports at a seam is a plain number
    // that the CLI cannot check for a known curve. A circle's arc checks it
    // here.
    #[test]
    fn curvature_of_a_quarter_circle_is_one_over_its_radius() {
        let k = 0.5523;
        let c = CubicBez::new(
            (100.0, 0.0),
            (100.0, 100.0 * k),
            (100.0 * k, 100.0),
            (0.0, 100.0),
        );
        assert!((curvature(&c, 0.0) - 0.01).abs() < 0.0005);
    }

    // The editing commands keep a joined letter's ink on its edges (spacing
    // stretches its joins, and the anchors follow the drawing). So the CLI
    // can no longer draw a seam whose ink stands apart, but fonts spaced
    // before that, or made elsewhere, still have such seams. Two bars test
    // the reading.
    #[test]
    fn ink_contact_reads_a_gap_wider_than_a_pixel_as_apart() {
        let mut font = Font::new("Demo", "Regular", crate::model::Metrics::default());
        let bar = |name: &str, anchors: Vec<Anchor>| {
            let mut g = Glyph::new(name, Vec::new(), 100.0);
            g.outline = vec![crate::model::Contour {
                path: SvgPath("M0 0 L100 0 L100 500 L0 500 Z".into()),
            }];
            g.anchors = anchors;
            g
        };
        font.insert_glyph(bar("left", Vec::new()));
        font.insert_glyph(bar("right", Vec::new()));
        let ink = InkCache::default();
        assert!(
            ink_contact(&font, &ink, "left", "right", 100.0) >= 1.0,
            "abutting bars touch"
        );
        assert!(
            ink_contact(&font, &ink, "left", "right", 105.0) >= 1.0,
            "half a pixel apart reads as touching"
        );
        assert!(
            ink_contact(&font, &ink, "left", "right", 130.0) < 1.0,
            "three pixels apart"
        );
        // Set by their anchors, as `curs` sets them, not by the advance.
        let at = |name: &str, x: f64| Anchor {
            name: name.to_owned(),
            x,
            y: 30.0,
        };
        font.insert_glyph(bar("leaving", vec![at(EXIT, 100.0)]));
        font.insert_glyph(bar("entered", vec![at(ENTRY, -30.0)]));
        let ink = InkCache::default();
        assert!(ink_contact(&font, &ink, "leaving", "entered", 100.0) < 1.0);
    }
}
