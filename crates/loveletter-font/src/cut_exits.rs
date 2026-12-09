//! A joined pair looks broken when the exit of the leaving letter is cut
//! flat. On an upstroke a pointed pen thins the exit to a hairline. A
//! `butt` (or a flat cut) there leaves the thin tip as a sliver that the
//! expander drops. The exit ink then stops short of the plug, and the next
//! letter meets white. `font join check` reports such a pair as broken. This
//! module names the reason and the end that keeps the ink: a round exit terminal.

use kurbo::{BezPath, ParamCurve, ParamCurveNearest, Point, Shape};

use crate::cursive::{EXIT, PairScore};
use crate::model::{Font, Glyph, Terminal};

/// How far short of its plug the ink of an exit may stop and still count as on it,
/// in font units: the refit accuracy of the outline, plus a little.
const ON_THE_PLUG: f64 = 1.0;

/// The stroke by which a form leaves, and how that end is finished.
/// The stroke is the one whose skeleton ends nearest the exit plug (`plug`, upright).
/// The finish is the stroke's own terminal, or else the style's default.
fn exit_end(font: &Font, form: &Glyph, plug: Point) -> Option<(String, Terminal)> {
    form.strokes
        .iter()
        .filter_map(|s| {
            let path = s.skeleton.to_bezpath().ok()?;
            let end = path.segments().last()?.end();
            Some(((end - plug).hypot(), s))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, s)| {
            let end = s.end.unwrap_or(font.style_of(form).rules.terminal_default);
            (s.id.clone(), end)
        })
}

/// How far `p` lies outside the ink of the outline of `form`, in font units:
/// 0 when `p` is on or inside it.
fn short_of(form: &Glyph, p: Point) -> Option<f64> {
    let mut whole = BezPath::new();
    for c in &form.outline {
        whole.extend(c.path.to_bezpath().ok()?.elements().iter().copied());
    }
    if whole.elements().is_empty() {
        return None;
    }
    if whole.winding(p) != 0 {
        return Some(0.0);
    }
    whole
        .segments()
        .map(|seg| seg.nearest(p, 1e-6).distance_sq.sqrt())
        .reduce(f64::min)
}

/// Name the round exit terminal as the fix for a broken pair, when the leaving form
/// (`exit_form`) leaves by a stroke cut flat and its ink stops short of
/// its exit plug. The flat cut lost the tip, and a round end keeps it. A pair
/// that is broken for another reason (no join drawn, halves that miss each other)
/// keeps the fix that it has.
pub(crate) fn name_round_exit(font: &Font, exit_form: &str, pair: &mut PairScore) {
    if !pair.broken {
        return;
    }
    let Some(form) = font.glyphs.get(exit_form) else {
        return;
    };
    let Some(anchor) = form.anchors.iter().find(|a| a.name == EXIT) else {
        return;
    };
    let slanted = Point::new(anchor.x, anchor.y);
    let plug = font.metrics.slant().inverse() * slanted;
    let Some((stroke, end)) = exit_end(font, form, plug) else {
        return;
    };
    if !matches!(end, Terminal::Butt | Terminal::Bare | Terminal::Flat { .. }) {
        return;
    }
    // Count the exit as cut short when the gap is at most what a round cap would
    // add: half the pen width, and a little. An exit that stops further off is
    // drawn short, not cut short.
    let cap = 0.6 * font.pen_of(form).width;
    let Some(short) = short_of(form, slanted).filter(|d| *d > ON_THE_PLUG && *d <= cap) else {
        return;
    };
    let (left, right) = (&pair.left, &pair.right);
    let cut = match end {
        Terminal::Butt => "`butt`",
        Terminal::Bare => "`bare`",
        _ => "flat",
    };
    pair.fix = format!(
        "`{left}` and `{right}` do not join: `{left}` leaves by stroke `{stroke}` of `{exit_form}`, whose end is cut {cut}, and its ink stops {} units short of the exit, so `{right}` meets white (on an upstroke the pen thins there and a cut end loses the thin tip); give that exit a round end: `font join connect {left} {right}` rounds it and lengthens the reach, or `glyph set-skeleton {exit_form}` with `\"end\":{{\"kind\":\"round\"}}` on stroke `{stroke}`",
        short.round()
    );
    pair.at_fault = left.clone();
}
