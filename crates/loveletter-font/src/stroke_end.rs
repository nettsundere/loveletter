//! One stroke end, as a person chooses it. This module finds which end a handle is, lists the
//! kinds of end on offer, and builds the op that sets one. The CLI's `glyph set-end` and the
//! End menu of the editors both call this code, so both make the same op.

use serde::Serialize;

use crate::editing::handles_of;
use crate::model::{BeakSide, Glyph, Stroke, Terminal};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The kinds of end on offer, in the order a menu lists them. `Plain`
/// leaves the end to the font: its serif rule, else its default. `Bare`
/// keeps the end without a serif, whatever the font's rule gives its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndChoice {
    Plain,
    Bare,
    Butt,
    Round,
    Square,
    Flat,
    Ball,
    Serif,
    BracketedSerif,
    WedgeSerif,
    Beak,
    Flare,
}

impl EndChoice {
    pub const ALL: [EndChoice; 12] = [
        EndChoice::Plain,
        EndChoice::Bare,
        EndChoice::Butt,
        EndChoice::Round,
        EndChoice::Square,
        EndChoice::Flat,
        EndChoice::Ball,
        EndChoice::Serif,
        EndChoice::BracketedSerif,
        EndChoice::WedgeSerif,
        EndChoice::Beak,
        EndChoice::Flare,
    ];

    /// The terminal that a choice sets, with the settings that a text face starts
    /// from; `None` for `Plain`. Finer settings go through `glyph
    /// set-skeleton` or `glyph set-end --terminal <json>`.
    pub fn terminal(self) -> Option<Terminal> {
        Some(match self {
            EndChoice::Plain => return None,
            EndChoice::Bare => Terminal::Bare,
            EndChoice::Butt => Terminal::Butt,
            EndChoice::Round => Terminal::Round,
            EndChoice::Square => Terminal::Square,
            EndChoice::Flat => Terminal::Flat { angle_deg: 0.0 },
            EndChoice::Ball => Terminal::Ball { scale: 1.15 },
            EndChoice::Serif => Terminal::Serif {
                reach: 0.42,
                depth: 0.22,
            },
            EndChoice::BracketedSerif => Terminal::BracketedSerif {
                reach: 0.45,
                depth: 0.2,
                bracket: 0.35,
            },
            EndChoice::WedgeSerif => Terminal::WedgeSerif {
                reach: 0.45,
                depth: 0.25,
            },
            EndChoice::Beak => Terminal::Beak {
                reach: 0.5,
                depth: 0.25,
                side: BeakSide::Inside,
            },
            EndChoice::Flare => Terminal::Flare {
                scale: 1.4,
                length: 1.5,
            },
        })
    }

    /// The choice that the menu shows for the own end of a stroke.
    pub fn of(own: Option<Terminal>) -> EndChoice {
        match own {
            None => EndChoice::Plain,
            Some(Terminal::Bare) => EndChoice::Bare,
            Some(Terminal::Butt) => EndChoice::Butt,
            Some(Terminal::Round) => EndChoice::Round,
            Some(Terminal::Square) => EndChoice::Square,
            Some(Terminal::Flat { .. }) => EndChoice::Flat,
            Some(Terminal::Ball { .. }) => EndChoice::Ball,
            Some(Terminal::Serif { .. }) => EndChoice::Serif,
            Some(Terminal::BracketedSerif { .. }) => EndChoice::BracketedSerif,
            Some(Terminal::WedgeSerif { .. }) => EndChoice::WedgeSerif,
            Some(Terminal::Beak { .. }) => EndChoice::Beak,
            Some(Terminal::Flare { .. }) => EndChoice::Flare,
        }
    }

    /// The English name. The apps also use it as the key of the caption.
    pub fn word(self) -> &'static str {
        match self {
            EndChoice::Plain => "Plain (the font decides)",
            EndChoice::Bare => "Bare (no serif)",
            EndChoice::Butt => "Butt",
            EndChoice::Round => "Round",
            EndChoice::Square => "Square",
            EndChoice::Flat => "Flat cut",
            EndChoice::Ball => "Ball",
            EndChoice::Serif => "Slab serif",
            EndChoice::BracketedSerif => "Bracketed serif",
            EndChoice::WedgeSerif => "Wedge serif",
            EndChoice::Beak => "Beak",
            EndChoice::Flare => "Flare",
        }
    }
}

/// Finds which end of which stroke a handle is: `(stroke index, at_start)`. Returns
/// `None` for a point inside a stroke, a control point, a closed ring or an
/// outline point of a baked glyph.
pub fn end_of_handle(glyph: &Glyph, handle: &str) -> Result<Option<(usize, bool)>> {
    if glyph.baked {
        return Ok(None);
    }
    let handles = handles_of(glyph)?;
    let Some(h) = handles.iter().find(|h| h.id == handle) else {
        return Ok(None);
    };
    let path = glyph.strokes[h.path].skeleton.to_bezpath()?;
    if path
        .elements()
        .iter()
        .any(|e| matches!(e, kurbo::PathEl::ClosePath))
    {
        return Ok(None);
    }
    let last = handles
        .iter()
        .filter(|o| o.path == h.path)
        .map(|o| o.index)
        .max()
        .unwrap_or(0);
    Ok(match h.index {
        0 => Some((h.path, true)),
        i if i == last && h.on_curve => Some((h.path, false)),
        _ => None,
    })
}

/// The op that sets one end of stroke `stroke` of `glyph` to `terminal`
/// (`None` leaves it to the font). It is the same `SetStrokes` that a skeleton edit
/// makes, so it is one undo step.
pub fn set_end_op(
    glyph: &Glyph,
    stroke: &str,
    at_start: bool,
    terminal: Option<Terminal>,
) -> Result<Op> {
    if let Some(t) = terminal {
        t.validate()?;
    }
    let Some(i) = glyph.strokes.iter().position(|s| s.id == stroke) else {
        let known: Vec<&str> = glyph.strokes.iter().map(|s| s.id.as_str()).collect();
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("glyph `{}` has no stroke `{stroke}`", glyph.name),
        )
        .with_hint(format!("Its strokes are: {}.", known.join(", "))));
    };
    let mut strokes: Vec<Stroke> = glyph.strokes.clone();
    if at_start {
        strokes[i].start = terminal;
    } else {
        strokes[i].end = terminal;
    }
    Ok(Op::SetStrokes {
        glyph: glyph.name.clone(),
        strokes,
    })
}

// Why not the CLI or the UI: no surface shows which end a handle id names. The CLI takes a
// stroke and a side, and the editors show only an End menu for the selected handle.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::{StrokeRole, SvgPath};

    #[test]
    fn a_handle_is_an_end_only_at_the_first_or_last_point_of_an_open_stroke() {
        let mut g = Glyph::new("n", vec![], 500.0);
        g.strokes = vec![
            Stroke {
                flourish: None,
                id: "stem".into(),
                role: StrokeRole::Stem,
                skeleton: SvgPath::new("M 100 0 L 100 250 L 100 500"),
                start: None,
                end: None,
                width: Default::default(),
            },
            Stroke {
                flourish: None,
                id: "o".into(),
                role: StrokeRole::Bowl,
                skeleton: SvgPath::new("M 300 0 L 400 250 L 300 500 Z"),
                start: None,
                end: None,
                width: Default::default(),
            },
        ];
        assert_eq!(end_of_handle(&g, "handle-stem-0").unwrap(), Some((0, true)));
        assert_eq!(
            end_of_handle(&g, "handle-stem-2").unwrap(),
            Some((0, false))
        );
        assert_eq!(end_of_handle(&g, "handle-stem-1").unwrap(), None);
        assert_eq!(end_of_handle(&g, "handle-o-0").unwrap(), None);
        for choice in EndChoice::ALL {
            assert_eq!(EndChoice::of(choice.terminal()), choice);
        }
    }
}
