//! `glyph diff`: what moved in a glyph between two revisions, as numbers. An
//! agent reads the points that moved, by how much, and what was added or
//! taken away, instead of two pictures.

use loveletter_font::{Error, ErrorCode, Font, Glyph, Result, Session};
use loveletter_format::UfoStore;
use serde::Serialize;
use serde_json::Value;

/// Below this many units a point has not moved: the file keeps three
/// decimals, and a replay may differ in the last of them.
const STILL: f64 = 0.05;

#[derive(Debug, Serialize)]
pub struct MovedPoint {
    /// The point's place along the skeleton: its index among the path's
    /// points, control points counted.
    pub at: usize,
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// How far it moved, in units.
    pub by: f64,
}

#[derive(Debug, Serialize)]
pub struct StrokeDiff {
    pub id: String,
    /// The skeleton has a different number of pieces: redrawn, not moved.
    pub redrawn: bool,
    pub points: Vec<MovedPoint>,
    /// The stroke's role, width or ends changed.
    pub settings_changed: bool,
}

#[derive(Debug, Serialize)]
pub struct ComponentDiff {
    pub base: String,
    pub from: [f64; 6],
    pub to: [f64; 6],
}

#[derive(Debug, Serialize)]
pub struct AnchorDiff {
    pub name: String,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub by: f64,
}

#[derive(Debug, Serialize)]
pub struct Named<T> {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<T>,
}

#[derive(Debug, Serialize)]
pub struct Range {
    pub before: Value,
    pub after: Value,
}

/// The largest distance between the drawn outline before and after, and
/// where that place lies: `on` says whether it lies on the outline as it is
/// now or as it was.
#[derive(Debug, Serialize)]
pub struct Farthest {
    pub distance: f64,
    pub at: [f64; 2],
    pub on: &'static str,
}

#[derive(Debug, Serialize)]
pub struct GlyphDiff {
    pub glyph: String,
    /// How many changes were taken back to reach the earlier revision; fewer
    /// than asked when the history is shorter.
    pub steps_back: usize,
    /// The glyph did not exist at the earlier revision.
    pub added: bool,
    pub advance: Option<Range>,
    pub strokes: Named<StrokeDiff>,
    pub components: Named<ComponentDiff>,
    pub anchors: Named<AnchorDiff>,
    /// The drawn outline: how many points it has, and its box, before and after.
    pub outline: Range,
    /// The largest distance between the two drawn outlines, and where it lies;
    /// `null` when the glyph is new or when either drawing is empty.
    pub farthest: Option<Farthest>,
    /// One line: what moved.
    pub summary: String,
}

fn points_of(glyph: &Glyph, stroke: &loveletter_font::Stroke) -> Result<Vec<kurbo::Point>> {
    let path = stroke.skeleton.to_bezpath().map_err(|e| {
        Error::new(
            ErrorCode::Validation,
            format!(
                "stroke `{}` of `{}` does not parse: {e}",
                stroke.id, glyph.name
            ),
        )
    })?;
    let mut out = Vec::new();
    for el in path.elements() {
        match el {
            kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => out.push(*p),
            kurbo::PathEl::QuadTo(a, p) => out.extend([*a, *p]),
            kurbo::PathEl::CurveTo(a, b, p) => out.extend([*a, *b, *p]),
            kurbo::PathEl::ClosePath => {}
        }
    }
    Ok(out)
}

fn tidy(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn settings(stroke: &loveletter_font::Stroke) -> Value {
    let mut v = serde_json::to_value(stroke).unwrap_or(Value::Null);
    if let Value::Object(m) = &mut v {
        m.remove("skeleton");
    }
    v
}

fn outline_summary(font: &Font, glyph: &Glyph) -> Value {
    use kurbo::Shape as _;
    let mut points = 0usize;
    let mut bbox: Option<kurbo::Rect> = None;
    for contour in &glyph.outline {
        if let Ok(path) = contour.path.to_bezpath() {
            points += path.elements().len();
            let b = path.bounding_box();
            bbox = Some(bbox.map_or(b, |a| a.union(b)));
        }
    }
    let _ = font;
    serde_json::json!({
        "points": points,
        "box": bbox.map(|b| [tidy(b.x0), tidy(b.y0), tidy(b.x1), tidy(b.y1)]),
    })
}

/// The glyph `name` as it stands against as it stood `steps` changes ago.
pub fn glyph_diff(session: &Session<UfoStore>, name: &str, steps: usize) -> Result<GlyphDiff> {
    let now_font = session.font();
    let now = now_font.glyph(name)?;
    let (before_font, steps_back) = session.font_before(steps)?;
    let then = before_font.glyphs.get(name);

    let mut strokes = Named {
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };
    let mut components = Named {
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };
    let mut anchors = Named {
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };
    if let Some(then) = then {
        for stroke in &now.strokes {
            let Some(old) = then.strokes.iter().find(|s| s.id == stroke.id) else {
                strokes.added.push(stroke.id.clone());
                continue;
            };
            let (a, b) = (points_of(then, old)?, points_of(now, stroke)?);
            let redrawn = a.len() != b.len();
            let points: Vec<MovedPoint> = if redrawn {
                Vec::new()
            } else {
                a.iter()
                    .zip(&b)
                    .enumerate()
                    .filter(|(_, (p, q))| (**q - **p).hypot() > STILL)
                    .map(|(at, (p, q))| MovedPoint {
                        at,
                        from: [tidy(p.x), tidy(p.y)],
                        to: [tidy(q.x), tidy(q.y)],
                        by: tidy((*q - *p).hypot()),
                    })
                    .collect()
            };
            let settings_changed = settings(old) != settings(stroke);
            if redrawn || !points.is_empty() || settings_changed {
                strokes.changed.push(StrokeDiff {
                    id: stroke.id.clone(),
                    redrawn,
                    points,
                    settings_changed,
                });
            }
        }
        for old in &then.strokes {
            if !now.strokes.iter().any(|s| s.id == old.id) {
                strokes.removed.push(old.id.clone());
            }
        }
        // Components are matched in order by base: a glyph places a part
        // once as a rule, and twice (two dots) in the same order.
        let mut used = vec![false; then.components.len()];
        for c in &now.components {
            let Some((i, old)) = then
                .components
                .iter()
                .enumerate()
                .find(|(i, o)| !used[*i] && o.base == c.base)
            else {
                components.added.push(c.base.clone());
                continue;
            };
            used[i] = true;
            if old
                .transform
                .iter()
                .zip(&c.transform)
                .any(|(a, b)| (a - b).abs() > STILL)
            {
                components.changed.push(ComponentDiff {
                    base: c.base.clone(),
                    from: old.transform.map(tidy),
                    to: c.transform.map(tidy),
                });
            }
        }
        for (i, old) in then.components.iter().enumerate() {
            if !used[i] {
                components.removed.push(old.base.clone());
            }
        }
        for a in &now.anchors {
            let Some(old) = then.anchors.iter().find(|o| o.name == a.name) else {
                anchors.added.push(a.name.clone());
                continue;
            };
            let by = ((a.x - old.x).powi(2) + (a.y - old.y).powi(2)).sqrt();
            if by > STILL {
                anchors.changed.push(AnchorDiff {
                    name: a.name.clone(),
                    from: [tidy(old.x), tidy(old.y)],
                    to: [tidy(a.x), tidy(a.y)],
                    by: tidy(by),
                });
            }
        }
        for old in &then.anchors {
            if !now.anchors.iter().any(|a| a.name == old.name) {
                anchors.removed.push(old.name.clone());
            }
        }
    }
    let farthest = then
        .filter(|_| !now.outline.is_empty())
        .and_then(|t| {
            loveletter_font::skeleton_fit::largest_gap(&t.outline, &now.outline)
                .ok()
                .filter(|gap| gap.distance.is_finite())
        })
        .map(|gap| Farthest {
            distance: tidy(gap.distance),
            at: [tidy(gap.at[0]), tidy(gap.at[1])],
            on: if gap.on_first { "before" } else { "after" },
        });
    let advance = then
        .filter(|t| (t.advance - now.advance).abs() > STILL)
        .map(|t| Range {
            before: serde_json::json!(tidy(t.advance)),
            after: serde_json::json!(tidy(now.advance)),
        });
    let moved_points: usize = strokes.changed.iter().map(|s| s.points.len()).sum();
    let summary = match then {
        None => format!("`{name}` was added since"),
        Some(_) => {
            let mut parts = Vec::new();
            if moved_points > 0 {
                parts.push(format!(
                    "{moved_points} points of {} strokes moved",
                    strokes
                        .changed
                        .iter()
                        .filter(|s| !s.points.is_empty())
                        .count()
                ));
            }
            let redrawn = strokes.changed.iter().filter(|s| s.redrawn).count();
            if redrawn > 0 {
                parts.push(format!("{redrawn} strokes redrawn"));
            }
            if !strokes.added.is_empty() || !strokes.removed.is_empty() {
                parts.push(format!(
                    "{} strokes added, {} removed",
                    strokes.added.len(),
                    strokes.removed.len()
                ));
            }
            if !components.changed.is_empty()
                || !components.added.is_empty()
                || !components.removed.is_empty()
            {
                parts.push(format!(
                    "{} parts moved, {} added, {} removed",
                    components.changed.len(),
                    components.added.len(),
                    components.removed.len()
                ));
            }
            if !anchors.changed.is_empty() {
                parts.push(format!("{} anchors moved", anchors.changed.len()));
            }
            if advance.is_some() {
                parts.push("the advance changed".into());
            }
            if let Some(gap) = &farthest
                && gap.distance > STILL
            {
                parts.push(format!("the outlines lie {} units apart", gap.distance));
            }
            if parts.is_empty() {
                format!("`{name}` is as it was {steps_back} changes ago")
            } else {
                parts.join("; ")
            }
        }
    };
    Ok(GlyphDiff {
        glyph: name.to_owned(),
        steps_back,
        added: then.is_none(),
        advance,
        strokes,
        components,
        anchors,
        outline: Range {
            before: then.map_or(Value::Null, |t| outline_summary(&before_font, t)),
            after: outline_summary(now_font, now),
        },
        farthest,
        summary,
    })
}
