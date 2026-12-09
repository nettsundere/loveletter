//! The standard OpenType features that a text face is expected to carry.
//! This module makes them from what the font already knows, rather than
//! drawing them again:
//!
//! - superiors, inferiors, numerators and denominators are the skeletons of
//!   the figures, fitted into their zone;
//! - small capitals are the skeletons of the capitals, fitted to the
//!   x-height and drawn with the lowercase pen, so that they keep its colour;
//! - tabular figures are the figures centred in one common width;
//! - the slashed zero is the zero with a stroke across its counter;
//! - fractions are the numerators, denominators and the fraction slash, with
//!   the `frac` rule;
//! - ordinals are the superior letters, with the `ordn` rule;
//! - the forms of a language are built from the letters that they look like,
//!   where the script calls for it (a Serbian italic т is an m with a bar).
//!
//! Each made glyph is an alternate ([`crate::model::Alternate`]) of the
//! glyph that it replaces, so the feature code, the layout and the apps read
//! it like any other. Making a feature again redraws its forms. A form that
//! the feature made before is replaced; anything else with the same name is
//! left alone and reported.

use kurbo::{Affine, Point, Rect, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{
    Alternate, AlternateFeature, Anchor, Component, Font, Glyph, Stroke, StrokeRole, SvgPath,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The features that `font features add` makes.
pub const MADE: &[AlternateFeature] = &[
    AlternateFeature::Zero,
    AlternateFeature::Frac,
    AlternateFeature::Numr,
    AlternateFeature::Dnom,
    AlternateFeature::Sups,
    AlternateFeature::Subs,
    AlternateFeature::Ordn,
    AlternateFeature::Tnum,
    AlternateFeature::Pnum,
    AlternateFeature::Smcp,
    AlternateFeature::C2sc,
    AlternateFeature::Locl,
];

/// The height of a superior or inferior figure, as a fraction of the cap
/// height. The figures are fitted into this height.
const SUPERIOR: f64 = 0.6;
/// The part of the lost weight that is given back when a figure is fitted
/// smaller. A superior then keeps the colour of the text beside it. Drawn at
/// its size alone it would look pale; at the full pen it would look blotted.
const COLOUR_KEPT: f64 = 0.3;
/// How far a small capital rises over the x-height, as a fraction of the
/// space between the x-height and the cap height.
const SMALL_CAP_RISE: f64 = 0.08;
/// How much wider a small capital is drawn than its height alone would give.
/// A capital scaled down evenly looks narrow beside the lowercase.
const SMALL_CAP_WIDEN: f64 = 1.06;

/// The height of a small capital: a little over the x-height.
pub fn small_cap_height(m: &crate::model::Metrics) -> f64 {
    m.x_height + SMALL_CAP_RISE * (m.cap_height - m.x_height)
}

/// Whether the glyph is a small capital: an alternate under `smcp` or
/// `c2sc`, or a part fitted beside them (`bar.sc`).
pub fn is_small_cap(glyph: &Glyph) -> bool {
    glyph
        .alternate
        .as_ref()
        .is_some_and(|a| matches!(a.feature, AlternateFeature::Smcp | AlternateFeature::C2sc))
        || glyph.name.ends_with(".sc")
}

/// A glyph that a feature left alone, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Skipped {
    pub glyph: String,
    pub reason: String,
}

/// What making one feature did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FeatureAdded {
    /// The feature's tag: `smcp`, `frac`, `tnum`…
    pub feature: String,
    /// Glyphs made for the first time.
    pub made: Vec<String>,
    /// Forms that this feature had made before, now drawn again.
    pub redrawn: Vec<String>,
    /// Glyphs left alone, each with the reason.
    pub skipped: Vec<Skipped>,
    /// Forms that the font's own glyphs cannot provide, to be drawn by hand.
    /// Each comes with the command that turns a drawing into that form.
    pub to_draw: Vec<String>,
}

/// Make `features` from the font's own glyphs, as one change. The reply
/// lists, for each feature, what it made, redrew, left alone and leaves to
/// draw.
pub fn add_features_op(
    font: &Font,
    features: &[AlternateFeature],
) -> Result<(Op, Vec<FeatureAdded>)> {
    if features.is_empty() {
        return Err(Error::new(ErrorCode::Usage, "name the features to make")
            .with_hint("For example `font features add smcp c2sc frac tnum zero`."));
    }
    for f in features {
        if !MADE.contains(f) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`{f}` is drawn by hand, not made from the font's own glyphs"),
            )
            .with_detail("feature", f.tag())
            .with_hint(format!(
                "Draw the form and run `glyph alternate <glyph> --of <base> --feature {f}`; `font features add` makes zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp, c2sc and locl."
            )));
        }
    }
    let mut maker = Maker {
        scratch: font.clone(),
        ops: Vec::new(),
    };
    let mut done: Vec<FeatureAdded> = Vec::new();
    for feature in features {
        // A feature that needs another makes it first, once.
        let needs: &[AlternateFeature] = match feature {
            AlternateFeature::Frac => &[AlternateFeature::Numr, AlternateFeature::Dnom],
            AlternateFeature::C2sc => &[AlternateFeature::Smcp],
            _ => &[],
        };
        for need in needs {
            let made_already = done.iter().any(|d| d.feature == need.tag())
                || features.contains(need)
                || crate::alternates::substitutions(&maker.scratch)
                    .iter()
                    .any(|s| s.feature == *need);
            if !made_already {
                let added = maker.make(*need)?;
                done.push(added);
            }
        }
        if done.iter().any(|d| d.feature == feature.tag()) {
            continue;
        }
        let added = maker.make(*feature)?;
        done.push(added);
    }
    if maker.ops.is_empty() {
        let why: Vec<String> = done
            .iter()
            .flat_map(|d| {
                d.skipped
                    .iter()
                    .map(|s| format!("{}: {}", s.glyph, s.reason))
            })
            .take(3)
            .collect();
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has nothing these features can be made from",
        )
        .with_detail("skipped", why.join("; "))
        .with_hint(
            "Draw the figures and letters first (`glyph derive --all` accepts the template's).",
        ));
    }
    let tags: Vec<String> = done.iter().map(|d| d.feature.clone()).collect();
    Ok((
        Op::Batch {
            label: Some(format!("make {}", tags.join(", "))),
            ops: maker.ops,
        },
        done,
    ))
}

struct Maker {
    scratch: Font,
    ops: Vec<Op>,
}

/// How a glyph is fitted into another zone.
#[derive(Clone, Copy)]
struct Fit {
    sx: f64,
    sy: f64,
    dy: f64,
    /// The fraction of the pen that it is drawn with.
    pen: f64,
    /// The height that the fitted ink reaches, when the fit is to a height rather than by
    /// `sy`. The pen keeps its width while the drawing shrinks, so it reaches further past
    /// the centre lines than it did in the source. The drawing is scaled so that the pen's
    /// growth brings its ink to this height, and raised by that growth at the bottom: a
    /// bowl's top then meets the stem's level cut, as the capital's does. Each glyph is
    /// fitted under its own pen, so the number is found in `fitted`.
    to_height: Option<f64>,
}

impl Maker {
    fn make(&mut self, feature: AlternateFeature) -> Result<FeatureAdded> {
        let mut added = FeatureAdded {
            feature: feature.tag(),
            made: Vec::new(),
            redrawn: Vec::new(),
            skipped: Vec::new(),
            to_draw: Vec::new(),
        };
        let m = self.scratch.metrics.clone();
        let s = SUPERIOR;
        let figure_fit = |dy: f64| Fit {
            sx: s,
            sy: s,
            dy,
            pen: s + (1.0 - s) * COLOUR_KEPT,
            to_height: None,
        };
        match feature {
            AlternateFeature::Numr | AlternateFeature::Sups => {
                self.fit_figures(feature, figure_fit(m.cap_height * (1.0 - s)), &mut added)?;
            }
            AlternateFeature::Dnom => self.fit_figures(feature, figure_fit(0.0), &mut added)?,
            AlternateFeature::Subs => {
                self.fit_figures(feature, figure_fit(-0.25 * s * m.cap_height), &mut added)?;
            }
            AlternateFeature::Frac => self.fraction_slash(&mut added)?,
            AlternateFeature::Ordn => {
                let fit = Fit {
                    sx: s,
                    sy: s,
                    dy: m.cap_height - m.x_height * s,
                    pen: s + (1.0 - s) * COLOUR_KEPT,
                    to_height: None,
                };
                let letters: Vec<String> =
                    ('a'..='z').filter_map(|c| self.plain_glyph_of(c)).collect();
                for name in letters {
                    self.fit_one(&name, &name, AlternateFeature::Sups, fit, &mut added)?;
                }
            }
            AlternateFeature::Smcp => self.small_caps(&mut added)?,
            AlternateFeature::C2sc => self.capitals_to_small_caps(&mut added)?,
            AlternateFeature::Zero => self.slashed_zero(&mut added)?,
            AlternateFeature::Tnum | AlternateFeature::Pnum => {
                self.figure_widths(feature, &mut added)?;
            }
            AlternateFeature::Locl => self.language_forms(&mut added)?,
            _ => {}
        }
        Ok(added)
    }

    /// The name of the glyph that carries `c` and is not an alternate.
    fn plain_glyph_of(&self, c: char) -> Option<String> {
        self.scratch
            .ordered_glyphs()
            .find(|g| g.alternate.is_none() && g.unicodes.contains(&c))
            .map(|g| g.name.clone())
    }

    /// Put `glyph` (an alternate under its own `alternate`) into the font,
    /// drawn, and record it. It replaces a form that the same feature made
    /// before.
    fn put(&mut self, mut glyph: Glyph, added: &mut FeatureAdded) -> Result<bool> {
        let Some(alt) = glyph.alternate.clone() else {
            return Ok(false);
        };
        if let Some(existing) = self.scratch.glyphs.get(&glyph.name)
            && existing.alternate.as_ref() != Some(&alt)
        {
            added.skipped.push(Skipped {
                glyph: glyph.name.clone(),
                reason: "a glyph of this name is already something else; rename or delete it"
                    .into(),
            });
            return Ok(false);
        }
        if let Some(other) = self.scratch.ordered_glyphs().find(|g| {
            g.name != glyph.name
                && g.alternate.as_ref().is_some_and(|a| {
                    a.of == alt.of && a.feature == alt.feature && a.language == alt.language
                })
        }) {
            added.skipped.push(Skipped {
                glyph: glyph.name.clone(),
                reason: format!(
                    "`{}` already has `{}` under {}",
                    alt.of, other.name, alt.feature
                ),
            });
            return Ok(false);
        }
        if let Some(width) = self.scratch.monospace {
            glyph.recentre_in(width)?;
        }
        let name = glyph.name.clone();
        let redrawn = self.scratch.glyphs.contains_key(&name);
        glyph.validate()?;
        self.scratch.insert_glyph(glyph);
        if !self.scratch.glyph(&name)?.baked {
            crate::ops::reexpand(&mut self.scratch, &name)?;
        }
        let drawn = self.scratch.glyph(&name)?.clone();
        self.ops.push(Op::RestoreGlyph { glyph: drawn });
        if redrawn {
            added.redrawn.push(name);
        } else {
            added.made.push(name);
        }
        Ok(true)
    }

    /// Put `glyph` and the matching alternates of the accented letters
    /// built on its base.
    fn put_with_accents(&mut self, glyph: Glyph, added: &mut FeatureAdded) -> Result<()> {
        let Some(alt) = glyph.alternate.clone() else {
            return Ok(());
        };
        let name = glyph.name.clone();
        if !self.put(glyph, added)? {
            return Ok(());
        }
        let original = self.scratch.clone();
        for made in
            crate::alternates::accented_alternates(&mut self.scratch, &original, &name, &alt)?
        {
            added.made.push(made.name.clone());
            self.ops.push(Op::RestoreGlyph { glyph: made });
        }
        Ok(())
    }

    /// The figures fitted into a zone under `feature`.
    fn fit_figures(
        &mut self,
        feature: AlternateFeature,
        fit: Fit,
        added: &mut FeatureAdded,
    ) -> Result<()> {
        let figures: Vec<String> = ('0'..='9').filter_map(|c| self.plain_glyph_of(c)).collect();
        if figures.is_empty() {
            added.skipped.push(Skipped {
                glyph: "zero…nine".into(),
                reason: "the font has no figures".into(),
            });
        }
        for name in figures {
            self.fit_one(&name, &name, feature, fit, added)?;
        }
        Ok(())
    }

    /// The alternate of `of` under `feature`: `drawing` fitted by `fit`,
    /// drawn with the own pen of `of`.
    fn fit_one(
        &mut self,
        of: &str,
        drawing: &str,
        feature: AlternateFeature,
        fit: Fit,
        added: &mut FeatureAdded,
    ) -> Result<()> {
        let name = format!("{of}.{}", suffix(feature));
        let source = resolved(&self.scratch, drawing)?.clone();
        let pen_of = self.scratch.glyph(of)?.clone();
        // A small capital built from parts (Đ is D and a bar) is built from
        // the parts' small capitals, so it follows every change to them.
        let mut parts = std::collections::BTreeMap::new();
        if feature == AlternateFeature::Smcp && !source.baked {
            for c in &source.components {
                if let Some(part) = self.small_cap_part(&c.base, &pen_of, fit, added)? {
                    parts.insert(c.base.clone(), part);
                }
            }
        }
        match fitted(&self.scratch, &source, &pen_of, &name, fit, &parts)? {
            Some(mut glyph) => {
                glyph.alternate = Some(Alternate {
                    of: of.to_owned(),
                    feature,
                    language: None,
                });
                if matches!(feature, AlternateFeature::Smcp) {
                    self.put_with_accents(glyph, added)
                } else {
                    self.put(glyph, added).map(|_| ())
                }
            }
            None => {
                added.skipped.push(Skipped {
                    glyph: name,
                    reason: format!("`{drawing}` has no drawing yet"),
                });
                Ok(())
            }
        }
    }

    /// The small capital that a part of a capital is drawn as. It is the
    /// small capital of the letter that the part is (the D in Đ is `d.sc`),
    /// made first when the font has none yet. Otherwise it is the part,
    /// fitted the same way (`bar.sc`). `None` when the part has no drawing.
    fn small_cap_part(
        &mut self,
        base: &str,
        pen_of: &Glyph,
        fit: Fit,
        added: &mut FeatureAdded,
    ) -> Result<Option<String>> {
        let Some(part) = self.scratch.glyphs.get(base).cloned() else {
            return Ok(None);
        };
        if part.is_mark() {
            return Ok(None);
        }
        let lower = part
            .unicodes
            .iter()
            .find(|c| c.is_uppercase())
            .and_then(|c| {
                let mut l = c.to_lowercase();
                let (Some(l), None) = (l.next(), l.next()) else {
                    return None;
                };
                self.plain_glyph_of(l)
            });
        if let Some(lower) = lower {
            let name = format!("{lower}.{}", suffix(AlternateFeature::Smcp));
            if !self.scratch.glyphs.contains_key(&name) {
                self.fit_one(&lower, base, AlternateFeature::Smcp, fit, added)?;
            }
            return Ok(self.scratch.glyphs.contains_key(&name).then_some(name));
        }
        let name = format!("{base}.{}", suffix(AlternateFeature::Smcp));
        if self.scratch.glyphs.contains_key(&name) {
            return Ok(Some(name));
        }
        let source = resolved(&self.scratch, base)?.clone();
        let no_parts = std::collections::BTreeMap::new();
        let Some(glyph) = fitted(&self.scratch, &source, pen_of, &name, fit, &no_parts)? else {
            return Ok(None);
        };
        glyph.validate()?;
        self.scratch.insert_glyph(glyph);
        if !self.scratch.glyph(&name)?.baked {
            crate::ops::reexpand(&mut self.scratch, &name)?;
        }
        let drawn = self.scratch.glyph(&name)?.clone();
        self.ops.push(Op::RestoreGlyph { glyph: drawn });
        added.made.push(name.clone());
        Ok(Some(name))
    }

    /// Make the fraction slash `⁄` when the font has none: the slash, placed
    /// whole, so that it follows every change to the slash.
    fn fraction_slash(&mut self, added: &mut FeatureAdded) -> Result<()> {
        if self.plain_glyph_of('\u{2044}').is_some() {
            return Ok(());
        }
        let Some(slash) = self.plain_glyph_of('/') else {
            added.to_draw.push(
                "the fraction slash: draw `slash` (/) or `fraction` (U+2044), then make frac again"
                    .into(),
            );
            return Ok(());
        };
        if self.scratch.glyphs.contains_key("fraction") {
            added.skipped.push(Skipped {
                glyph: "fraction".into(),
                reason: "a glyph of this name exists without U+2044".into(),
            });
            return Ok(());
        }
        let advance = self.scratch.glyph(&slash)?.advance;
        let mut glyph = Glyph::new("fraction", vec!['\u{2044}'], advance);
        glyph.status = self.scratch.glyph(&slash)?.status;
        glyph.components = vec![Component {
            base: slash,
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }];
        self.scratch.insert_glyph(glyph);
        crate::ops::reexpand(&mut self.scratch, "fraction")?;
        let drawn = self.scratch.glyph("fraction")?.clone();
        self.ops.push(Op::RestoreGlyph { glyph: drawn });
        added.made.push("fraction".into());
        Ok(())
    }

    /// Small capitals: each lowercase letter's capital fitted to a little
    /// over the x-height, drawn with the lowercase letter's pen.
    fn small_caps(&mut self, added: &mut FeatureAdded) -> Result<()> {
        let m = self.scratch.metrics.clone();
        let height = small_cap_height(&m);
        let k = height / m.cap_height.max(1.0);
        let fit = Fit {
            sx: k * SMALL_CAP_WIDEN,
            sy: k,
            dy: 0.0,
            pen: 1.0,
            to_height: Some(height),
        };
        let pairs: Vec<(String, String)> = self
            .scratch
            .ordered_glyphs()
            .filter(|g| g.alternate.is_none() && !is_accented(&self.scratch, g))
            .filter_map(|g| {
                let lower = g.unicodes.iter().find(|c| c.is_lowercase())?;
                let mut upper = lower.to_uppercase();
                let capital = upper.next()?;
                if upper.next().is_some() || capital == *lower {
                    return None;
                }
                Some((g.name.clone(), self.plain_glyph_of(capital)?))
            })
            .collect();
        if pairs.is_empty() {
            added.skipped.push(Skipped {
                glyph: "a…z".into(),
                reason: "the font has no lowercase letter with a capital".into(),
            });
        }
        for (lower, capital) in pairs {
            self.fit_one(&lower, &capital, AlternateFeature::Smcp, fit, added)?;
        }
        Ok(())
    }

    /// Capitals to small capitals: each capital placed as its lowercase
    /// letter's small capital, so the two never differ.
    fn capitals_to_small_caps(&mut self, added: &mut FeatureAdded) -> Result<()> {
        let small: Vec<(String, String)> = crate::alternates::substitutions(&self.scratch)
            .into_iter()
            .filter(|s| s.feature == AlternateFeature::Smcp)
            .flat_map(|s| {
                s.map
                    .into_iter()
                    .map(|(b, a)| (b.to_owned(), a.to_owned()))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (lower, sc) in small {
            let Some(c) = self
                .scratch
                .glyph(&lower)?
                .unicodes
                .iter()
                .find(|c| c.is_lowercase())
                .copied()
            else {
                continue;
            };
            let mut upper = c.to_uppercase();
            let (Some(capital), None) = (upper.next(), upper.next()) else {
                continue;
            };
            let Some(capital) = self.plain_glyph_of(capital) else {
                continue;
            };
            if is_accented(&self.scratch, self.scratch.glyph(&capital)?) {
                continue;
            }
            let advance = self.scratch.glyph(&sc)?.advance;
            let mut glyph = Glyph::new(format!("{capital}.c2sc"), Vec::new(), advance);
            glyph.status = self.scratch.glyph(&sc)?.status;
            glyph.components = vec![Component {
                base: sc,
                transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            }];
            glyph.alternate = Some(Alternate {
                of: capital,
                feature: AlternateFeature::C2sc,
                language: None,
            });
            self.put_with_accents(glyph, added)?;
        }
        Ok(())
    }

    /// The zero with a stroke across its counter, from the lower left of
    /// the counter to its upper right, drawn with the zero's pen.
    fn slashed_zero(&mut self, added: &mut FeatureAdded) -> Result<()> {
        let Some(zero) = self.plain_glyph_of('0') else {
            added.skipped.push(Skipped {
                glyph: "zero".into(),
                reason: "the font has no zero".into(),
            });
            return Ok(());
        };
        let base = self.scratch.glyph(&zero)?.clone();
        let Some(ink) = ink_of(&base)? else {
            added.skipped.push(Skipped {
                glyph: zero,
                reason: "the zero has no drawing yet".into(),
            });
            return Ok(());
        };
        let (w, h) = (ink.width(), ink.height());
        let from = Point::new(ink.x0 + 0.3 * w, ink.y0 + 0.2 * h);
        let to = Point::new(ink.x1 - 0.3 * w, ink.y1 - 0.2 * h);
        let mut glyph = Glyph::new(format!("{zero}.zero"), Vec::new(), base.advance);
        glyph.status = base.status;
        glyph.pen = base.pen.clone();
        glyph.pen_scale = base.pen_scale;
        glyph.components = vec![Component {
            base: zero.clone(),
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }];
        glyph.strokes = vec![Stroke {
            flourish: None,
            id: "slash".into(),
            role: StrokeRole::Stem,
            skeleton: SvgPath::from_bezpath(&kurbo::Line::new(from, to).to_path(0.1)),
            start: None,
            end: None,
            width: Default::default(),
        }];
        glyph.alternate = Some(Alternate {
            of: zero,
            feature: AlternateFeature::Zero,
            language: None,
        });
        if !self.put(glyph, added)? {
            return Ok(());
        }
        // In a font with tabular (or proportional) figures, the slashed zero
        // gets that form too.
        for widths in [AlternateFeature::Tnum, AlternateFeature::Pnum] {
            let has = crate::alternates::substitutions(&self.scratch)
                .iter()
                .any(|s| s.feature == widths);
            if has {
                self.figure_widths(widths, added)?;
            }
        }
        Ok(())
    }

    /// Tabular figures (each centred in the widest figure's width), or
    /// proportional ones (each as wide as its ink plus the sidebearings of
    /// the tightest figure) for a font whose figures all have one width.
    fn figure_widths(&mut self, feature: AlternateFeature, added: &mut FeatureAdded) -> Result<()> {
        let figures: Vec<Glyph> = ('0'..='9')
            .filter_map(|c| self.plain_glyph_of(c))
            .filter_map(|n| self.scratch.glyphs.get(&n).cloned())
            .collect();
        if figures.is_empty() {
            added.skipped.push(Skipped {
                glyph: "zero…nine".into(),
                reason: "the font has no figures".into(),
            });
            return Ok(());
        }
        let widest = figures.iter().map(|g| g.advance).fold(0.0, f64::max);
        let tabular = figures.iter().all(|g| (g.advance - widest).abs() < 0.5);
        match (feature, tabular) {
            (AlternateFeature::Tnum, true) => {
                added.skipped.push(Skipped {
                    glyph: "zero…nine".into(),
                    reason: "the figures already share one width; `pnum` makes proportional ones"
                        .into(),
                });
                return Ok(());
            }
            (AlternateFeature::Pnum, false) => {
                added.skipped.push(Skipped {
                    glyph: "zero…nine".into(),
                    reason: "the figures are already proportional; `tnum` makes tabular ones"
                        .into(),
                });
                return Ok(());
            }
            _ => {}
        }
        // The tightest sidebearing of any figure: a proportional figure keeps
        // it on both sides.
        let inks: Vec<Option<Rect>> = figures.iter().map(ink_of).collect::<Result<Vec<_>>>()?;
        let tightest = figures
            .iter()
            .zip(&inks)
            .filter_map(|(g, ink)| ink.map(|r| r.x0.min(g.advance - r.x1)))
            .fold(f64::INFINITY, f64::min);
        // The slashed zero takes the same width as the zero, so `zero`
        // and `tnum` together set a tabular slashed zero.
        let slashed: Vec<Glyph> = self
            .scratch
            .ordered_glyphs()
            .filter(|g| {
                g.alternate.as_ref().is_some_and(|a| {
                    a.feature == AlternateFeature::Zero && figures.iter().any(|f| f.name == a.of)
                })
            })
            .cloned()
            .collect();
        let slashed_inks: Vec<Option<Rect>> =
            slashed.iter().map(ink_of).collect::<Result<Vec<_>>>()?;
        let figures: Vec<Glyph> = figures.into_iter().chain(slashed).collect();
        let inks: Vec<Option<Rect>> = inks.into_iter().chain(slashed_inks).collect();
        for (figure, ink) in figures.iter().zip(inks) {
            let (advance, dx) = if feature == AlternateFeature::Tnum {
                (widest, (widest - figure.advance) / 2.0)
            } else {
                let Some(ink) = ink else {
                    added.skipped.push(Skipped {
                        glyph: figure.name.clone(),
                        reason: "the figure has no drawing yet".into(),
                    });
                    continue;
                };
                let side = tightest.max(0.0);
                (ink.width() + 2.0 * side, side - ink.x0)
            };
            let mut glyph = Glyph::new(
                format!("{}.{}", figure.name, suffix(feature)),
                Vec::new(),
                advance,
            );
            glyph.status = figure.status;
            glyph.components = vec![Component {
                base: figure.name.clone(),
                transform: [1.0, 0.0, 0.0, 1.0, dx, 0.0],
            }];
            glyph.alternate = Some(Alternate {
                of: figure.name.clone(),
                feature,
                language: None,
            });
            self.put(glyph, added)?;
        }
        Ok(())
    }

    /// The forms of a language, where letters that they look like can
    /// provide them:
    ///
    /// - the Turkish, Azeri and Crimean Tatar i keeps its dot out of every
    ///   ligature;
    /// - the Serbian and Macedonian italic г, д, п, т are ı, g, u and m with a
    ///   bar;
    /// - the Bulgarian к is a k (and its italic д a g).
    fn language_forms(&mut self, added: &mut FeatureAdded) -> Result<()> {
        let italic = self.scratch.metrics.italic_angle.abs() > 0.5
            || self.scratch.template.contains("cursive");
        let mut forms: Vec<(&str, &str, Vec<&str>)> = Vec::new();
        for language in ["TRK", "AZE", "CRT"] {
            forms.push((language, "i", vec!["i"]));
        }
        forms.push(("BGR", "ka-cy", vec!["k"]));
        if italic {
            forms.push(("BGR", "de-cy", vec!["g"]));
            for language in ["SRB", "MKD"] {
                forms.push((language, "ge-cy", vec!["dotlessi", "macroncomb"]));
                forms.push((language, "de-cy", vec!["g"]));
                forms.push((language, "pe-cy", vec!["u", "macroncomb"]));
                forms.push((language, "te-cy", vec!["m", "macroncomb"]));
            }
        }
        for (language, of, parts) in forms {
            if !self.scratch.glyphs.contains_key(of) {
                continue;
            }
            let name = format!("{of}.locl{language}");
            if let Some(missing) = parts
                .iter()
                .find(|p| !self.scratch.glyphs.contains_key(**p))
            {
                added.skipped.push(Skipped {
                    glyph: name,
                    reason: format!("the font has no `{missing}` to build it from"),
                });
                continue;
            }
            let advance = self.scratch.glyph(parts[0])?.advance;
            let mut glyph = Glyph::new(name, Vec::new(), advance);
            glyph.status = self.scratch.glyph(of)?.status;
            glyph.components = parts
                .iter()
                .map(|p| Component {
                    base: (*p).to_owned(),
                    transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                })
                .collect();
            glyph.alternate = Some(Alternate {
                of: of.to_owned(),
                feature: AlternateFeature::Locl,
                language: Some(language.to_owned()),
            });
            self.put(glyph, added)?;
        }
        if !italic && self.scratch.glyphs.contains_key("de-cy") {
            added.to_draw.push(
                "the Bulgarian forms of в г д ж з и й л п т ц ш щ ю: draw each, then `glyph alternate <name> --of <letter> --feature locl --language BGR`".into(),
            );
        }
        Ok(())
    }
}

/// The suffix that a feature's forms are named with: `a.sc`, `one.sups`.
fn suffix(feature: AlternateFeature) -> String {
    match feature {
        AlternateFeature::Smcp => "sc".into(),
        other => other.tag(),
    }
}

/// Whether the glyph is an accented letter: built on a base and a mark.
fn is_accented(font: &Font, glyph: &Glyph) -> bool {
    glyph
        .components
        .iter()
        .any(|c| font.glyphs.get(&c.base).is_some_and(Glyph::is_mark))
}

/// The glyph whose drawing `name` shows: itself, or the glyph that it places
/// whole when it is a look-alike (Cyrillic А drawn as Latin A).
fn resolved<'a>(font: &'a Font, name: &str) -> Result<&'a Glyph> {
    let mut glyph = font.glyph(name)?;
    for _ in 0..4 {
        match glyph.components.as_slice() {
            [only]
                if glyph.strokes.is_empty()
                    && glyph.shapes.is_empty()
                    && only.transform == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] =>
            {
                glyph = font.glyph(&only.base)?;
            }
            _ => break,
        }
    }
    Ok(glyph)
}

/// Move each end of `path` whose end in `source` stood on one of `lines` (within
/// `tolerance`), arriving steeply, outward along the stroke by `by`. The expander cuts such
/// an end level on the line, so the end lies on the ink's edge, not half a pen inside it as
/// a centre line does.
fn extend_cut_ends(
    path: &mut kurbo::BezPath,
    source: &kurbo::BezPath,
    lines: &[f64],
    tolerance: f64,
    by: f64,
) {
    use kurbo::PathEl;
    let points = |p: &kurbo::BezPath| -> Vec<Point> {
        p.elements()
            .iter()
            .filter_map(|e| match e {
                PathEl::MoveTo(p)
                | PathEl::LineTo(p)
                | PathEl::QuadTo(_, p)
                | PathEl::CurveTo(_, _, p) => Some(*p),
                PathEl::ClosePath => None,
            })
            .collect()
    };
    let was = points(source);
    let n = was.len();
    if n < 2
        || source
            .elements()
            .iter()
            .any(|e| matches!(e, PathEl::ClosePath))
    {
        return;
    }
    let steep = |a: Point, b: Point| (b.y - a.y).abs() * 2.0 >= (b.x - a.x).abs();
    let on_line = |p: Point| lines.iter().any(|l| (p.y - l).abs() <= tolerance);
    let at_start = on_line(was[0]) && steep(was[0], was[1]);
    let at_end = on_line(was[n - 1]) && steep(was[n - 2], was[n - 1]);
    if !(at_start || at_end) {
        return;
    }
    // The tangent at each end, from the end's own handle.
    let elements = path.elements().to_vec();
    let out_at_start = match (elements.first(), elements.get(1)) {
        (
            Some(PathEl::MoveTo(p0)),
            Some(PathEl::LineTo(q) | PathEl::QuadTo(q, _) | PathEl::CurveTo(q, _, _)),
        ) => Some((*p0, *p0 - *q)),
        _ => None,
    };
    let out_at_end = match (
        elements.get(elements.len().wrapping_sub(2)),
        elements.last(),
    ) {
        (Some(before), Some(PathEl::LineTo(q))) => before.end_point().map(|p| (*q, *q - p)),
        (Some(_), Some(PathEl::QuadTo(c, q))) => Some((*q, *q - *c)),
        (Some(_), Some(PathEl::CurveTo(_, c2, q))) => Some((*q, *q - *c2)),
        _ => None,
    };
    let moved = |p: Point, out: kurbo::Vec2| {
        let length = out.hypot();
        if length < 1e-6 {
            p
        } else {
            p + out * (by / length)
        }
    };
    let mut elements = elements;
    if at_start
        && let Some((p0, out)) = out_at_start
        && let Some(PathEl::MoveTo(first)) = elements.first_mut()
    {
        *first = moved(p0, out);
    }
    if at_end
        && let Some((q, out)) = out_at_end
        && let Some(last) = elements.last_mut()
    {
        let to = moved(q, out);
        match last {
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => *p = to,
            _ => {}
        }
    }
    *path = kurbo::BezPath::from_vec(elements);
}

/// The bounds of a glyph's ink, `None` when it has none.
fn ink_of(glyph: &Glyph) -> Result<Option<Rect>> {
    let mut bounds: Option<Rect> = None;
    for c in &glyph.outline {
        let b = c.path.to_bezpath()?.bounding_box();
        bounds = Some(bounds.map_or(b, |r| r.union(b)));
    }
    Ok(bounds)
}

/// `source` fitted by `fit` into a glyph named `name`, drawn with the pen of
/// `pen_of` scaled by `fit.pen`. A glyph drawn from strokes alone keeps its
/// strokes, so the pen draws it again. Any other glyph becomes its outline,
/// fitted and thickened to the same colour, and marked as baked. `None` when
/// the source has nothing drawn.
fn fitted(
    font: &Font,
    source: &Glyph,
    pen_of: &Glyph,
    name: &str,
    fit: Fit,
    parts: &std::collections::BTreeMap<String, String>,
) -> Result<Option<Glyph>> {
    // The pen draws the fitted strokes `grown` wider than the fitted ink would be, half on
    // each side (see `Fit::to_height`).
    let width = font.pen_of(pen_of).width;
    let (sy, dy) = match fit.to_height {
        Some(height) => {
            let sy = (height - fit.pen * width) / (font.metrics.cap_height - width).max(1.0);
            (sy, (fit.pen - sy) * width / 2.0 + fit.dy)
        }
        None => (fit.sy, fit.dy),
    };
    let grown = (fit.pen - sy) * width / 2.0;
    let map = Affine::translate((0.0, dy)) * Affine::scale_non_uniform(fit.sx, sy);
    let mut glyph = Glyph::new(name, Vec::new(), source.advance * fit.sx);
    glyph.status = pen_of.status;
    glyph.anchors = source
        .anchors
        .iter()
        .map(|a| {
            let p = map * Point::new(a.x, a.y);
            Anchor {
                name: a.name.clone(),
                x: p.x,
                y: p.y,
            }
        })
        .collect();
    let all_parts = source
        .components
        .iter()
        .all(|c| parts.contains_key(&c.base));
    let by_strokes = !source.baked
        && (!source.strokes.is_empty() || !source.components.is_empty())
        && all_parts
        && source.shapes.is_empty();
    if by_strokes {
        // Each part is already drawn fitted, so it is placed where the fitted
        // drawing puts it.
        for c in &source.components {
            let t = Affine::new(c.transform);
            let placed = map * t * map.inverse();
            glyph.components.push(crate::model::Component {
                base: parts[&c.base].clone(),
                transform: placed.as_coeffs(),
            });
        }
        // A centre line scales as it is; an end cut level on a line lies on the ink's edge,
        // so it moves out by the pen's growth, and lands on the fitted line.
        let lines = [
            font.metrics.descender,
            0.0,
            font.metrics.x_height,
            font.metrics.cap_height,
            font.metrics.ascender,
        ];
        for stroke in &source.strokes {
            let mut s = stroke.clone();
            let drawn = stroke.skeleton.to_bezpath()?;
            let mut path = map * drawn.clone();
            if grown.abs() > 0.5 {
                extend_cut_ends(
                    &mut path,
                    &drawn,
                    &lines,
                    width * crate::expand::GROUND_TOLERANCE,
                    grown,
                );
            }
            s.skeleton = SvgPath::from_bezpath(&path);
            glyph.strokes.push(s);
        }
        match &pen_of.pen {
            Some(own) => {
                let mut pen = own.clone();
                pen.width *= fit.pen;
                glyph.pen = Some(pen);
            }
            None => {
                let share = pen_of.pen_scale.unwrap_or(1.0) * fit.pen;
                glyph.pen_scale = ((share - 1.0).abs() > 1e-6).then_some(share);
            }
        }
        return Ok(Some(glyph));
    }
    if source.outline.is_empty() {
        return Ok(None);
    }
    let outline: Vec<crate::model::Contour> = source
        .outline
        .iter()
        .map(|c| {
            Ok(crate::model::Contour {
                path: SvgPath::from_bezpath(&(map * c.path.to_bezpath()?)),
            })
        })
        .collect::<Result<_>>()?;
    // When the glyph is fitted smaller, its stems get thinner too. Give back
    // what the pen fraction asks for, half on each side.
    let thicken = (fit.pen - fit.sx.min(sy)) * width / 2.0;
    glyph.outline = if thicken.abs() > 0.5 {
        crate::outline_offset::offset_outline(&outline, thicken)?
    } else {
        outline
    };
    glyph.baked = true;
    Ok(Some(glyph))
}
