//! A new style drawn at its own weight: what `font add-style` and the Add
//! Style item of the apps do. The weight of the style is its position on the
//! Weight axis (Bold is 700, read off the name when no position is given).
//! When it differs from the weight of the style that it starts from, the copy
//! is drawn at its weight in a separate change of its own history, so that
//! Undo there gives the plain copy back.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use loveletter_font::weight::{WeightChange, at_weight, weight_of_name};
use loveletter_font::{FontStore, Result, Session};

use crate::store::{FamilyStyle, UfoStore};

/// What weight a new style is drawn at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleWeight {
    /// The weight that its position gives: the Weight of the position, or
    /// else the weight of its name.
    FromPlace,
    /// The drawing of the style that it starts from, as it is.
    Keep,
    /// This weight, from 1 to 1000.
    At(u16),
}

/// A style added to the family, and what drawing it at its weight changed.
#[derive(Debug, Clone)]
pub struct AddedStyle {
    pub added: FamilyStyle,
    /// The history entry that undoes the add, in the first style's history.
    pub entry: u64,
    /// The axes that the style brought to the family.
    pub axes: Vec<String>,
    pub weight: Option<WeightChange>,
    /// The italic angle given to a style placed on the Italic axis whose
    /// source stood upright. `None` when it kept the angle of the source.
    pub italic_angle: Option<f64>,
    /// How many ideographs took a new fraction of the pen at the new weight.
    /// When the Han colour of a source was levelled (`font even`), it is
    /// levelled again for the heavier or lighter pen. `None` when nothing was
    /// levelled.
    pub han_evened: Option<usize>,
}

/// The slant that a style placed on the Italic axis takes when the style that
/// it is copied from stands upright: the slant of a text italic, in degrees.
pub const ITALIC_ANGLE: f64 = -10.0;

/// Whether a position on the axes is an italic one.
fn italic_place(location: &BTreeMap<String, f64>) -> bool {
    location
        .iter()
        .any(|(axis, v)| (axis == "Italic" && *v >= 0.5) || (axis == "Slant" && *v != 0.0))
}

/// The weight that a position on the axes stands for, when it names a real one.
fn place_weight(location: &BTreeMap<String, f64>) -> Option<u16> {
    location
        .get("Weight")
        .filter(|w| (1.0..=1000.0).contains(*w))
        .map(|w| w.round() as u16)
}

/// The weight of a style of the family: its place on the Weight axis, or else
/// the weight of its name (Bold is 700). Of two styles, the one with the
/// greater weight is the heavier one.
pub fn weight_of_style(style: &FamilyStyle) -> u16 {
    place_weight(&style.location).unwrap_or_else(|| weight_of_name(style.name.trim()))
}

/// What drawing a style called `name` at `location`, started from `from` (the
/// first style when `None`), at `weight` changes. Returns `None` when it keeps
/// the drawing as it is (the same weight, or [`StyleWeight::Keep`]). Nothing
/// is written.
pub fn weight_change_for(
    designspace: &Path,
    name: &str,
    location: &BTreeMap<String, f64>,
    from: Option<&str>,
    weight: StyleWeight,
) -> Result<Option<WeightChange>> {
    let to = match weight {
        StyleWeight::Keep => return Ok(None),
        StyleWeight::At(w) => w,
        StyleWeight::FromPlace => {
            place_weight(location).unwrap_or_else(|| weight_of_name(name.trim()))
        }
    };
    let styles = UfoStore::family_styles(designspace)?;
    let source = match from {
        Some(f) => styles
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(f.trim())),
        None => styles.iter().find(|s| s.default),
    };
    let from_weight = source.map_or(400, |s| {
        place_weight(&s.location).unwrap_or_else(|| weight_of_name(&s.name))
    });
    if from_weight == to {
        return Ok(None);
    }
    let font = UfoStore::open_style(designspace, from)?.load()?;
    at_weight(&font, from_weight, to).map(Some)
}

/// Add the style as [`UfoStore::add_style`] does (one change in the history of
/// the family), drawn at its weight as one change in its own history. `actor`
/// makes both changes. The weight is worked out before anything is written,
/// so a refusal leaves the family as it was.
///
/// The apps run this off the main thread. When `cancelled` is set before the
/// style is written, the work stops there. When it is set while the style is
/// being drawn (one change that cannot stop halfway), the folder of the style
/// is removed once the drawing is done, before the family ever listed it, and
/// `None` reports that the work was cancelled. A drawing that fails is
/// removed in the same way.
pub fn add_style_at_weight(
    designspace: &Path,
    name: &str,
    location: &BTreeMap<String, f64>,
    from: Option<&str>,
    weight: StyleWeight,
    actor: &str,
    cancelled: &AtomicBool,
) -> Result<Option<AddedStyle>> {
    let change = weight_change_for(designspace, name, location, from, weight)?;
    if cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    // The style is written and drawn before the family lists it. So a drawing
    // that fails or is cancelled leaves the family as it was, and its history
    // without an entry; otherwise adding the style is one change there.
    let prepared = crate::style_changes::prepare(designspace, name, location, from)?;
    if let Some(change) = &change {
        let drawn = Session::open(UfoStore::lone(prepared.added.ufo.clone()), actor)
            .and_then(|mut session| session.execute(change.op.clone()));
        if let Err(e) = drawn {
            std::fs::remove_dir_all(&prepared.folder)?;
            return Err(e);
        }
    }
    // Fractions of the pen levelled for the weight of the source crowd a
    // heavier pen (鱻 and 謈 filled in, in a Bold). So when the style is drawn
    // at another weight, the Han colour is levelled again for its pen.
    let mut han_evened = None;
    if change.is_some() {
        let levelled = Session::open(UfoStore::lone(prepared.added.ufo.clone()), actor).and_then(
            |mut session| {
                let evened =
                    session.font().glyphs.values().any(|g| {
                        g.pen_scale.is_some() && loveletter_font::han_evenness::ideograph(g)
                    });
                // A family that chose one pen for its ideographs keeps it at
                // every weight.
                if !evened || !session.font().weight_policy.is_even_colour() {
                    return Ok(None);
                }
                // Levelled, applied, and levelled again until a run moves
                // nothing: the apply's own follows move the set's median a
                // hair, and a style must come out where a second `font even`
                // finds nothing to do.
                let mut n = 0;
                for _ in 0..3 {
                    let change = loveletter_font::even_colour(session.font())?;
                    n += change.evened.len();
                    match change.op {
                        Some(op) => session.execute(op)?,
                        None => break,
                    };
                }
                Ok(Some(n))
            },
        );
        match levelled {
            Ok(n) => han_evened = n,
            Err(e) => {
                std::fs::remove_dir_all(&prepared.folder)?;
                return Err(e);
            }
        }
    }
    if cancelled.load(Ordering::Relaxed) {
        std::fs::remove_dir_all(&prepared.folder)?;
        return Ok(None);
    }
    // A style placed as an italic slants. When it is copied from an upright
    // style, it takes the slant of a text italic, so that its name and its
    // drawing agree.
    let mut italic_angle = None;
    if italic_place(location) {
        let slanted = Session::open(UfoStore::lone(prepared.added.ufo.clone()), actor).and_then(
            |mut session| {
                let metrics = session.font().metrics.clone();
                if metrics.italic_angle != 0.0 {
                    return Ok(None);
                }
                session.execute(loveletter_font::Op::SetMetrics {
                    metrics: loveletter_font::model::Metrics {
                        italic_angle: ITALIC_ANGLE,
                        ..metrics
                    },
                })?;
                Ok(Some(ITALIC_ANGLE))
            },
        );
        match slanted {
            Ok(angle) => italic_angle = angle,
            Err(e) => {
                std::fs::remove_dir_all(&prepared.folder)?;
                return Err(e);
            }
        }
    }
    if cancelled.load(Ordering::Relaxed) {
        std::fs::remove_dir_all(&prepared.folder)?;
        return Ok(None);
    }
    let added = crate::style_changes::add(designspace, prepared, actor)?;
    Ok(Some(AddedStyle {
        added: added.added,
        entry: added.entry,
        axes: added.axes,
        weight: change,
        italic_angle,
        han_evened,
    }))
}
