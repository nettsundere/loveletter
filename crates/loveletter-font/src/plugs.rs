//! Where a joining letter plugs into its neighbours. In a joined font every
//! letter meets the next at the font's [`JoinStyle`]. The stroke enters at
//! the letter's left edge and leaves at its right edge, at the low or the
//! high height. Each edge is crossed at its agreed angle. Those four points
//! are the letter's plugs. The letter's ends are where its pen starts (the
//! first stroke's first point) and stops (the last stroke's last point).
//! When an end sits on a plug and its curve leaves along the plug's angle,
//! the join does not have to bend to reach it.
//!
//! The editors draw the plugs, snap a dragged end onto one and move an end
//! to one from the keyboard. `glyph plugs` and `glyph plug` do the same from
//! the command line. Everything is in the skeleton's own upright units: a
//! leaning font's editor leans the plugs with the drawing.
//!
//! [`JoinStyle`]: crate::cursive::JoinStyle

use kurbo::{BezPath, PathEl, Point, Rect, Shape, Vec2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::{JoinForm, is_joined, join_style};
use crate::editing::{Moved, handles_of};
use crate::model::{Font, Glyph, SvgPath};
use crate::{Error, ErrorCode, Result};

/// Which edge a plug sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlugSide {
    /// The left edge, where the letter is entered.
    Entry,
    /// The right edge, where it leaves.
    Exit,
}

/// One point at which a letter joins its neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Plug {
    pub side: PlugSide,
    /// On the high interface (under the x-height) rather than the low.
    pub high: bool,
    pub x: f64,
    pub y: f64,
    /// The angle at which the join crosses the edge, in degrees from level,
    /// positive when rising: the way the pen moves through the plug.
    pub angle_deg: f64,
}

impl Plug {
    /// The plug's name, as the replies and the canvas value spell it:
    /// `entry-low`, `exit-high`.
    pub fn name(&self) -> &'static str {
        match (self.side, self.high) {
            (PlugSide::Entry, false) => "entry-low",
            (PlugSide::Entry, true) => "entry-high",
            (PlugSide::Exit, false) => "exit-low",
            (PlugSide::Exit, true) => "exit-high",
        }
    }

    /// The way the pen moves through the plug, as a unit vector.
    pub fn direction(&self) -> Vec2 {
        let a = self.angle_deg.to_radians();
        Vec2::new(a.cos(), a.sin())
    }

    pub fn point(&self) -> Point {
        Point::new(self.x, self.y)
    }
}

/// An end of the letter's writing that plugs in: where it is, the handle
/// that moves it, and the plug that it sits on now, if any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlugEnd {
    pub side: PlugSide,
    /// The on-curve handle at the end, as `handles_of` names it.
    pub handle: String,
    pub x: f64,
    pub y: f64,
    /// The plug that the end sits on (`entry-low` …), `None` while it sits on none.
    pub plugged: Option<String>,
}

/// How near to a plug an end must sit to count as on it, in font units.
const ON_PLUG: f64 = 0.5;

/// Whether `glyph` is a letter that joins in a joined font: a lowercase
/// letter of a script written left to right, not itself a joined form.
fn plugs_in(font: &Font, glyph: &Glyph) -> bool {
    is_joined(font)
        && !glyph.baked
        && !glyph.is_mark()
        && JoinForm::of_name(&glyph.name).is_none()
        && glyph.unicodes.iter().any(|c| {
            c.is_alphabetic()
                && c.is_lowercase()
                && !crate::reading_direction::reads_right_to_left(*c)
        })
}

/// The glyph's four plugs, entries first, low before high; none for a glyph
/// that does not join (or a font whose letters do not).
pub fn plugs(font: &Font, glyph: &Glyph) -> Vec<Plug> {
    if !plugs_in(font, glyph) {
        return Vec::new();
    }
    let style = join_style(font);
    let mut out = Vec::with_capacity(4);
    for side in [PlugSide::Entry, PlugSide::Exit] {
        for high in [false, true] {
            out.push(Plug {
                side,
                high,
                x: if side == PlugSide::Entry {
                    0.0
                } else {
                    glyph.advance
                },
                y: if high { style.high } else { style.low },
                angle_deg: if high {
                    style.high_angle_deg
                } else {
                    style.low_angle_deg
                },
            });
        }
    }
    out
}

/// Whether a stroke is a dot (the i's, the j's): no longer than the pen is
/// wide, above the x-height. A dot is not written into the joins.
fn is_dot(font: &Font, path: &BezPath) -> bool {
    let b: Rect = path.bounding_box();
    let pen = font.style.pen.width.max(1.0);
    (b.width().hypot(b.height())) <= pen && b.y0 > font.metrics.x_height
}

/// The letter's ends that plug in: where its first written stroke starts
/// and its last ends. A ring (a closed stroke) has no end there.
pub fn plug_ends(font: &Font, glyph: &Glyph) -> Result<Vec<PlugEnd>> {
    let plugs = plugs(font, glyph);
    if plugs.is_empty() {
        return Ok(Vec::new());
    }
    let mut writing = Vec::new();
    for (i, s) in glyph.strokes.iter().enumerate() {
        let path = s.skeleton.to_bezpath()?;
        // A flourish decorates the letter: the pen never enters or leaves
        // the letter by it.
        if s.role != crate::model::StrokeRole::Flourish && !is_dot(font, &path) {
            writing.push((i, path));
        }
    }
    let (Some((first, first_path)), Some((last, last_path))) = (writing.first(), writing.last())
    else {
        return Ok(Vec::new());
    };
    let open = |p: &BezPath| !p.elements().iter().any(|e| matches!(e, PathEl::ClosePath));
    let handles = handles_of(glyph)?;
    let on = |side: PlugSide, x: f64, y: f64| {
        plugs
            .iter()
            .filter(|p| p.side == side)
            .find(|p| (p.point() - Point::new(x, y)).hypot() <= ON_PLUG)
            .map(|p| p.name().to_owned())
    };
    let mut out = Vec::new();
    if open(first_path)
        && let Some(h) = handles.iter().find(|h| h.path == *first && h.index == 0)
    {
        out.push(PlugEnd {
            side: PlugSide::Entry,
            handle: h.id.clone(),
            x: h.x,
            y: h.y,
            plugged: on(PlugSide::Entry, h.x, h.y),
        });
    }
    if open(last_path)
        && let Some(h) = handles.iter().rfind(|h| h.path == *last && h.on_curve)
    {
        out.push(PlugEnd {
            side: PlugSide::Exit,
            handle: h.id.clone(),
            x: h.x,
            y: h.y,
            plugged: on(PlugSide::Exit, h.x, h.y),
        });
    }
    Ok(out)
}

/// The plug that an end at `at` is nearest to, on its own side.
fn nearest(plugs: &[Plug], side: PlugSide, at: Point) -> Option<Plug> {
    plugs
        .iter()
        .filter(|p| p.side == side)
        .min_by(|a, b| {
            (a.point() - at)
                .hypot()
                .total_cmp(&(b.point() - at).hypot())
        })
        .copied()
}

/// Put the end at `handle` on a plug: the one at `high` when asked, else the
/// nearer one. The end moves onto the plug, and the control beside it turns
/// to the plug's angle and keeps its length. So the curve leaves (or arrives)
/// the way the joins run. `glyph plug` and the editors' jump do this.
pub fn plug_in(
    font: &Font,
    glyph: &Glyph,
    handle: &str,
    high: Option<bool>,
) -> Result<(Plug, Moved)> {
    let ends = plug_ends(font, glyph)?;
    let Some(end) = ends.iter().find(|e| e.handle == handle) else {
        let names: Vec<&str> = ends.iter().map(|e| e.handle.as_str()).collect();
        let hint = if names.is_empty() {
            "Only a letter of a joined font that is written with open strokes plugs in; run `font join on` first."
                .to_owned()
        } else {
            format!("Plug in one of the letter's ends: {}.", names.join(", "))
        };
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{handle}` is not where `{}` is entered or leaves",
                glyph.name
            ),
        )
        .with_detail("handle", handle)
        .with_hint(hint));
    };
    let plugs = plugs(font, glyph);
    let plug = match high {
        Some(high) => plugs
            .iter()
            .find(|p| p.side == end.side && p.high == high)
            .copied(),
        None => nearest(&plugs, end.side, Point::new(end.x, end.y)),
    };
    let Some(plug) = plug else {
        return Err(Error::new(ErrorCode::Validation, "the letter has no plug"));
    };
    Ok((plug, Moved::Strokes(plugged_strokes(glyph, end, &plug)?)))
}

/// Put the end at `handle` on the nearest plug of its side, when it lies
/// within `reach` font units of it. The end is already dragged to where
/// `glyph` has it. `None` when the handle is not an end or no plug is that
/// near: the end stays where the pointer put it.
pub fn snap(font: &Font, glyph: &Glyph, handle: &str, reach: f64) -> Option<(Plug, Moved)> {
    let ends = plug_ends(font, glyph).ok()?;
    let end = ends.iter().find(|e| e.handle == handle)?;
    let plug = nearest(&plugs(font, glyph), end.side, Point::new(end.x, end.y))?;
    if (plug.point() - Point::new(end.x, end.y)).hypot() > reach {
        return None;
    }
    let strokes = plugged_strokes(glyph, end, &plug).ok()?;
    Some((plug, Moved::Strokes(strokes)))
}

/// The glyph's strokes with `end` on `plug` and its control turned along it.
fn plugged_strokes(glyph: &Glyph, end: &PlugEnd, plug: &Plug) -> Result<Vec<crate::model::Stroke>> {
    let handles = handles_of(glyph)?;
    let Some(h) = handles.iter().find(|h| h.id == end.handle) else {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("no handle `{}`", end.handle),
        ));
    };
    let mut strokes = glyph.strokes.clone();
    let stroke = &mut strokes[h.path];
    let path = stroke.skeleton.to_bezpath()?;
    let mut els: Vec<PathEl> = path.elements().to_vec();
    let to = plug.point();
    let dir = plug.direction();
    match end.side {
        PlugSide::Entry => {
            let from = match els.first() {
                Some(PathEl::MoveTo(p)) => *p,
                _ => to,
            };
            if let Some(first) = els.first_mut() {
                *first = PathEl::MoveTo(to);
            }
            // The control that the pen leaves the start along.
            if let Some(PathEl::CurveTo(c1, _, p) | PathEl::QuadTo(c1, p)) = els.get_mut(1) {
                let reach = control_reach(from, *c1, *p);
                *c1 = to + dir * reach;
            }
        }
        PlugSide::Exit => {
            // The last drawing element: a closing path has no end, and
            // `plug_ends` offers none for one.
            let Some(k) = els.iter().rposition(|e| !matches!(e, PathEl::ClosePath)) else {
                return Ok(strokes);
            };
            let previous = if k == 0 {
                to
            } else {
                els[..k]
                    .iter()
                    .rev()
                    .find_map(PathEl::end_point)
                    .unwrap_or(to)
            };
            match &mut els[k] {
                PathEl::CurveTo(_, c2, p) => {
                    let reach = control_reach(*p, *c2, previous);
                    *c2 = to - dir * reach;
                    *p = to;
                }
                PathEl::QuadTo(c, p) => {
                    let reach = control_reach(*p, *c, previous);
                    *c = to - dir * reach;
                    *p = to;
                }
                PathEl::LineTo(p) | PathEl::MoveTo(p) => *p = to,
                PathEl::ClosePath => {}
            }
        }
    }
    stroke.skeleton = SvgPath::from_bezpath(&BezPath::from_vec(els));
    Ok(strokes)
}

/// How long a control turned onto a plug is: as long as it was, or a third
/// of the segment when it sat on its point.
fn control_reach(end: Point, control: Point, other_end: Point) -> f64 {
    let now = (control - end).hypot();
    if now > 1e-6 {
        now
    } else {
        (other_end - end).hypot() / 3.0
    }
}

// Why not the CLI or the UI: the snap reach and the turn of the control point are arithmetic
// that the canvas value cannot show; the CLI tests check the plugs themselves.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_reach_of_nothing_falls_back_to_a_third() {
        let r = control_reach(
            Point::new(0.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(90.0, 0.0),
        );
        assert!((r - 30.0).abs() < 1e-9);
        let r = control_reach(
            Point::new(0.0, 0.0),
            Point::new(3.0, 4.0),
            Point::new(90.0, 0.0),
        );
        assert!((r - 5.0).abs() < 1e-9);
    }

    #[test]
    fn plug_names_read_side_then_height() {
        let p = Plug {
            side: PlugSide::Exit,
            high: true,
            x: 0.0,
            y: 0.0,
            angle_deg: 0.0,
        };
        assert_eq!(p.name(), "exit-high");
    }
}
