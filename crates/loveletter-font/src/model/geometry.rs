use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// A path as an SVG `d` string, for example `M 0 0 L 100 500`.
/// Font units, y up. It is the one geometry representation that every
/// surface shares. A skeleton may also use `arc(cx,cy,rx,ry,a0,a1)`: centre,
/// radii and angles in degrees. It is stored as the cubics that it stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct SvgPath(pub String);

impl SvgPath {
    pub fn new(d: impl Into<String>) -> Self {
        SvgPath(d.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parse into a kurbo path. Fails with a validation error naming the path.
    /// `arc(cx,cy,rx,ry,a0,a1)` shorthand is accepted alongside the SVG
    /// commands (see [`expand_arcs`]).
    pub fn to_bezpath(&self) -> Result<kurbo::BezPath> {
        let d = expand_arcs(&self.0)?;
        kurbo::BezPath::from_svg(&d).map_err(|e| {
            Error::new(ErrorCode::Validation, format!("invalid SVG path: {e}"))
                .with_detail("path", self.0.clone())
                .with_hint("Use absolute or relative M, L, C, Q, Z commands, for example `M 0 0 L 100 500`, or `arc(cx,cy,rx,ry,a0,a1)`.")
        })
    }

    /// The same path in plain SVG commands: any `arc(…)` shorthand becomes
    /// the cubic Béziers it stands for, so what is stored is what every
    /// other tool reads.
    pub fn without_shorthand(&self) -> Result<SvgPath> {
        if self.0.contains("arc(") {
            Ok(SvgPath::from_bezpath(&self.to_bezpath()?))
        } else {
            Ok(self.clone())
        }
    }

    pub fn from_bezpath(path: &kurbo::BezPath) -> Self {
        SvgPath(path.to_svg())
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

/// Rewrite every `arc(cx,cy,rx,ry,a0,a1)` in a skeleton path as SVG
/// commands. The arc is elliptical, centred at (`cx`,`cy`) with radii `rx`
/// and `ry`. It runs from angle `a0` to `a1`, in degrees counter-clockwise
/// from the +x axis (y up); an `a1` below `a0` runs clockwise. The arc starts
/// a new subpath when nothing is drawn before it. Otherwise a line joins it
/// to what is drawn before. Each quarter turn or less becomes one cubic.
pub fn expand_arcs(d: &str) -> Result<String> {
    if !d.contains("arc(") {
        return Ok(d.to_owned());
    }
    let mut out = String::with_capacity(d.len() * 2);
    let mut rest = d;
    while let Some(at) = rest.find("arc(") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 4..];
        let close = after
            .find(')')
            .ok_or_else(|| arc_error(d, "is missing its closing `)`"))?;
        let values: Vec<f64> = after[..close]
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f64>())
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| arc_error(d, "has a value that is not a number"))?;
        let [cx, cy, rx, ry, a0, a1] = values[..] else {
            return Err(arc_error(d, "needs six numbers"));
        };
        if !(rx > 0.0 && ry > 0.0) || values.iter().any(|v| !v.is_finite()) {
            return Err(arc_error(d, "needs radii greater than 0"));
        }
        if a0 == a1 {
            return Err(arc_error(d, "starts and ends at the same angle"));
        }
        let point = |a: f64| (cx + rx * a.cos(), cy + ry * a.sin());
        let (start, sweep) = (a0.to_radians(), (a1 - a0).to_radians());
        let (x0, y0) = point(start);
        let drawn_before = !out.trim().is_empty();
        out.push_str(&format!(
            " {} {} {}",
            if drawn_before { "L" } else { "M" },
            num(x0),
            num(y0)
        ));
        let pieces = (sweep.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
        let step = sweep / pieces as f64;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..pieces {
            let (t0, t1) = (start + step * i as f64, start + step * (i + 1) as f64);
            let (p0, p3) = (point(t0), point(t1));
            let c1 = (p0.0 - k * rx * t0.sin(), p0.1 + k * ry * t0.cos());
            let c2 = (p3.0 + k * rx * t1.sin(), p3.1 - k * ry * t1.cos());
            out.push_str(&format!(
                " C {} {} {} {} {} {}",
                num(c1.0),
                num(c1.1),
                num(c2.0),
                num(c2.1),
                num(p3.0),
                num(p3.1)
            ));
        }
        out.push(' ');
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out.trim().to_owned())
}

fn arc_error(d: &str, what: &str) -> Error {
    Error::new(ErrorCode::Validation, format!("an arc in a skeleton {what}"))
        .with_detail("path", d)
        .with_hint("Write `arc(cx,cy,rx,ry,a0,a1)`: centre, radii, and start and end angles in degrees, for example `arc(250,250,200,200,45,315)`.")
}

/// A coordinate to three decimals, without trailing zeros.
fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 {
        "0".to_owned()
    } else {
        format!("{r}")
    }
}

// Why not the CLI or the UI: the CLI's replies round their coordinates, so only a test here
// sees how exactly an arc lies on its circle.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use kurbo::Shape;

    #[test]
    fn a_full_circle_arc_lies_on_the_circle() {
        let path = SvgPath::new("arc(250,250,200,200,0,360)")
            .to_bezpath()
            .unwrap();
        let b = path.bounding_box();
        assert!(
            (b.x0 - 50.0).abs() < 0.5 && (b.x1 - 450.0).abs() < 0.5,
            "{b:?}"
        );
        assert!(
            (b.y0 - 50.0).abs() < 0.5 && (b.y1 - 450.0).abs() < 0.5,
            "{b:?}"
        );
        let mid = kurbo::ParamCurve::eval(&path.segments().next().unwrap(), 0.5);
        let r = ((mid.x - 250.0).powi(2) + (mid.y - 250.0).powi(2)).sqrt();
        assert!((r - 200.0).abs() < 0.1, "{r}");
    }

    #[test]
    fn an_arc_after_drawing_is_joined_by_a_line_and_clockwise_when_reversed() {
        let d = expand_arcs("M 0 0 arc(100,0,100,100,180,90)").unwrap();
        assert!(
            d.starts_with("M 0 0  L 0 0 C") || d.starts_with("M 0 0 L 0 0 C"),
            "{d}"
        );
        assert!(d.ends_with("100 100"), "{d}");
    }

    #[test]
    fn a_malformed_arc_says_how_to_write_one() {
        let e = SvgPath::new("arc(1,2,3)").to_bezpath().unwrap_err();
        assert!(e.to_string().contains("six numbers"), "{e}");
    }
}
