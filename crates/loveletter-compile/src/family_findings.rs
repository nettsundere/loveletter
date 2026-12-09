//! The findings about one style beside the other styles of its family. They
//! change when another style changes, so they are worked out apart from the
//! review of the style's own glyphs, whose results are kept by the style's
//! stamp. `font review` replies them under `family`, and the apps' Check
//! window lists them among the findings about the font as a whole.

use std::path::Path;

use loveletter_font::family::{ClosedWhites, WeightInversion, closed_whites, weight_inversion};
use loveletter_font::{Font, FontStore, Result};
use loveletter_format::UfoStore;

use crate::score_cache::StyleMeasures;

/// The findings about the open style beside each other style of its family that has
/// another weight, one finding of each kind for each pair of styles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FamilyReview {
    /// The glyphs that the heavier style of a pair draws with a thinner pen than the
    /// lighter style does (`weight_inverted`).
    pub weight_inverted: Vec<WeightInversion>,
    /// The glyphs in which the heavier style closes whites that the lighter style keeps
    /// open (`whites_closed`).
    pub whites_closed: Vec<ClosedWhites>,
}

impl FamilyReview {
    /// Every finding, those about the pens first.
    pub fn findings(&self) -> Vec<loveletter_font::Finding> {
        self.weight_inverted
            .iter()
            .map(|w| w.finding.clone())
            .chain(self.whites_closed.iter().map(|w| w.finding.clone()))
            .collect()
    }

    /// Every finding with its glyphs, as `font review` replies them under `family`.
    pub fn to_json(&self) -> Result<Vec<serde_json::Value>> {
        let json = |e: serde_json::Error| {
            loveletter_font::Error::new(loveletter_font::ErrorCode::Internal, e.to_string())
        };
        let mut out = Vec::new();
        for w in &self.weight_inverted {
            out.push(serde_json::to_value(w).map_err(json)?);
        }
        for w in &self.whites_closed {
            out.push(serde_json::to_value(w).map_err(json)?);
        }
        Ok(out)
    }
}

/// The findings about the open style beside the other styles of its family:
/// - the glyphs that a heavier style draws with a thinner pen than a lighter style;
/// - the glyphs in which a heavier style closes whites that a lighter style keeps open.
///
/// Only the pairs that include the open style are compared: `open` is its UFO, and `font`
/// is the style as it is now. Two styles of the same weight, such as an italic beside its
/// upright, are not a pair. Empty when `designspace` does not hold the open style. The
/// measures of each other style are kept beside it until one of its files moves (see
/// `score_cache::style_measures`), so a review does not read every style each time.
pub fn family_review(designspace: &Path, open: &Path, font: &Font) -> Result<FamilyReview> {
    let styles = UfoStore::family_styles(designspace)?;
    let Some(this) = styles.iter().find(|s| s.ufo == open) else {
        return Ok(FamilyReview::default());
    };
    let weight = loveletter_format::weight_of_style(this);
    let others: Vec<_> = styles
        .iter()
        .filter(|s| s.ufo != open && loveletter_format::weight_of_style(s) != weight)
        .collect();
    // Reading a style whose measures are not kept takes seconds, and the styles
    // are read apart from each other, so each is read on a thread of its
    // own. The first error in the order of the styles is the one reported.
    let measures: Vec<Result<StyleMeasures>> = std::thread::scope(|scope| {
        let reads: Vec<_> = others
            .iter()
            .map(|other| {
                scope.spawn(move || {
                    let store = UfoStore::open_style(designspace, Some(&other.name))?;
                    loveletter_font::timing::timed("family: the measures of another style", || {
                        let files = store.file_stamps()?.digest();
                        crate::score_cache::style_measures(store.build_path(), &files, || {
                            StyleMeasures::of(&store.load()?)
                        })
                    })
                })
            })
            .collect();
        reads
            .into_iter()
            .map(|read| {
                read.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    let mut here: Option<StyleMeasures> = None;
    let mut found = FamilyReview::default();
    for (other, there) in others.into_iter().zip(measures) {
        let other_weight = loveletter_format::weight_of_style(other);
        let there = there?;
        // The open style's measures are kept by its own files' stamps, as the others'
        // are, and measured from the font in memory when they move.
        let here = match &mut here {
            Some(here) => here,
            None => here.insert(loveletter_font::timing::timed(
                "family: the measures of this style",
                || {
                    let store = UfoStore::open_style(designspace, Some(&this.name))?;
                    let files = store.file_stamps()?.digest();
                    crate::score_cache::style_measures(store.build_path(), &files, || {
                        StyleMeasures::of(font)
                    })
                },
            )?),
        };
        let (mine, theirs) = ((this.name.as_str(), &*here), (other.name.as_str(), &there));
        let (heavier, lighter) = if weight > other_weight {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        found.weight_inverted.extend(weight_inversion(
            (heavier.0, &heavier.1.pens),
            (lighter.0, &lighter.1.pens),
        ));
        found.whites_closed.extend(closed_whites(
            (heavier.0, &heavier.1.whites),
            (lighter.0, &lighter.1.whites),
        ));
    }
    Ok(found)
}

/// The findings of [`family_review`] for the apps' Check window, worked
/// out on the window's own thread for the style as it is then. `None` for a
/// font of one style, which has no designspace.
pub fn for_check(
    designspace: Option<&Path>,
    open: &Path,
) -> Option<loveletter_font::FamilyFindings> {
    let designspace = designspace?.to_path_buf();
    let open = open.to_path_buf();
    Some(Box::new(move |font: &Font| {
        Ok(family_review(&designspace, &open, font)?.findings())
    }))
}
