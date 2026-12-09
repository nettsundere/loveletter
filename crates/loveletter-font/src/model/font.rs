use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Axis, Classification, Glyph, IndicScript, Master, Pen, Reordering, Style, Target};
use crate::template::Template;
use crate::{Error, ErrorCode, Result};

/// Kerning: left side, right side, value. Sides are glyph names or group names.
pub type Kerning = BTreeMap<String, BTreeMap<String, f64>>;
/// Kerning pairs set by hand: left side to the right sides.
pub type HandKerning = BTreeMap<String, std::collections::BTreeSet<String>>;
/// Groups: group name to member glyph names.
pub type Groups = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Font {
    pub info: FontInfo,
    pub metrics: Metrics,
    #[serde(default)]
    pub style: Style,
    /// A style per script (`cyrillic`, `latin`, …) that the glyphs of that
    /// script follow instead of the font style; a glyph's own pen still
    /// comes first. Empty when every script follows the font style.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub script_styles: BTreeMap<String, Style>,
    #[serde(default)]
    pub classification: Classification,
    /// Free text the user typed about what the font should feel like.
    #[serde(default)]
    pub brief: String,
    /// The built-in skeleton set that placeholders come from.
    #[serde(default = "default_template")]
    pub template: String,
    /// When set, every glyph shares this advance: a monospace font. Glyph
    /// advances cannot be changed one by one while it is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monospace: Option<f64>,
    /// What "done" means for this font, written by `font set-target`; `None`
    /// until the brief defines it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    /// The person's own frequency list, most frequent first (`font coverage
    /// --save-frequency`). `font score`, `font coverage` and the briefing
    /// measure coverage against it instead of the built-in order. `None` for
    /// the built-in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency_list: Option<crate::han_frequency::SavedFrequencyList>,
    /// Axes of variation; empty for a single static font.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axes: Vec<Axis>,
    /// Extra masters, drawn from the same skeletons with their own style.
    /// The font's own style is the default master.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masters: Vec<Master>,
    /// Display order of glyphs.
    #[serde(default)]
    pub glyph_order: Vec<String>,
    #[serde(default)]
    pub glyphs: BTreeMap<String, Glyph>,
    #[serde(default)]
    pub kerning: Kerning,
    /// The kerning pairs that a person or an agent set on purpose (`kern
    /// set`, the Kern sheet, an import), left to rights. `kern auto` keeps them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hand_kerning: HandKerning,
    /// Who kerned each hand pair, and whether an agent's pair was marked
    /// good, so that it teaches the voice (see `kern_marks`). A hand pair
    /// without a record dates from before pairs recorded who set them, and
    /// counts as the person's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kern_marks: Vec<crate::kern_marks::KernMark>,
    /// The kerning voice that `kern auto` kerns in (`kern voice set`, or
    /// fitted from a font that it should kern like). `None` means the
    /// measure's own voice, or a voice fitted on the fly from the hand pairs
    /// when there are enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<crate::model::Voice>,
    /// While set, kerning follows the font's shapes. Every change that moves
    /// ink or kerning policy kerns what it affects again, in the way that
    /// `kern auto` last kerned the whole font. `kern auto` sets it, and `kern
    /// auto --off` clears it. `None` leaves the table as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_kerning: Option<crate::model::AutoKerning>,
    /// The rule by which `font space` last spaced the whole font. A rebuild
    /// spaces the redrawn letters again by it, and the review measures each
    /// glyph's white against it. `None` for a font never spaced as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<crate::model::SpacingRun>,
    #[serde(default)]
    pub groups: Groups,
    /// Notes that people and agents attached to the font, open and resolved,
    /// in the order that they were written. Never compiled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<crate::model::Note>,
    /// The interface at which joined letters meet, when one is set
    /// (`font join style`). With `None`, loveletter reads it off the font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_style: Option<crate::cursive::JoinStyle>,
    /// The alternate entry forms that joining generated, each with the
    /// letters before it that select it (`calt`). Empty when every pair meets
    /// the standard way.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub join_alternates: BTreeMap<String, Vec<String>>,
    /// The version of the join engine that drew the joined forms (`font join
    /// on`; see `loveletter_font::cursive::JOIN_ENGINE`). 0 for forms drawn
    /// before versions were kept. While it differs from this tool's version,
    /// the joins are stale: the forms and the `calt` code that picks them may
    /// no longer agree, and `font join on` draws them again.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub join_engine: u32,
    /// The version of the drawing engine that last drew every glyph as a
    /// whole (a new font, a rebuild; see `loveletter_font::expand::DRAW_ENGINE`).
    /// 0 for a font drawn before versions were kept. While it differs from
    /// this tool's version, an outline drawn from a glyph's strokes may differ
    /// from what this tool draws from the same strokes, and `font rebuild`
    /// draws them again.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub draw_engine: u32,
    /// Pairs of joined letters that the person marked good or bad by eye
    /// (`font join mark`), each with the drawings that the mark is about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub join_marks: Vec<crate::join_marks::JoinMark>,
    /// The join measure's weights fitted to those marks (`font join learn`).
    /// With `None`, joins are scored with the measure's own weights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_weights: Option<crate::join_marks::JoinWeights>,
    /// Reference fonts that the owner marked good or bad for `kern reference`
    /// (`kern reference mark`): which installed fonts may vote on the
    /// default voice. Never compiled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_marks: Vec<crate::kern_reference::ReferenceMark>,
    /// How far each letter's exit stroke is lengthened beyond the plug, in
    /// font units, set by `font join connect`. It is a join parameter kept
    /// apart from the letter's shape, so a touched-up join survives `font
    /// join on`. A letter not listed keeps its drawn reach.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub exit_reaches: BTreeMap<String, f64>,
    /// Natural variation (`font variants on`): each lowercase letter carries
    /// variants drawn from its own skeleton, used in turn by position.
    /// `None` when every letter keeps its one form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natural_variation: Option<crate::natural_variation::NaturalVariation>,
    /// The names that stylistic sets show in the menus of the apps that use
    /// the font, by tag: `ss01` is "Swash capitals". A set without a name
    /// shows as "Stylistic set 1".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub feature_names: BTreeMap<String, String>,
    /// Whether the font is set vertically too (`font vertical on`). The
    /// built font then carries vertical metrics (every glyph an em tall,
    /// its origin at the top of the em box). It also carries the vertical
    /// forms of its brackets and punctuation under `vert`. See
    /// [`crate::vertical`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vertical: bool,
    /// The proportional advance of each glyph that stands on the em and
    /// takes one (kana, the punctuation of Han and Japanese text), by name.
    /// It is the room that the glyph takes on a line set proportionally
    /// (`palt`) and down such a column (`vpal`). It is derived from the
    /// glyph's ink by the style's rule (`font proportional on`). See
    /// [`crate::proportional`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub proportional: BTreeMap<String, crate::proportional::ProportionalAdvance>,
    /// Vertical kerning: a map from the glyph above in a column, to the
    /// glyph below, to the kern between them. The keys are the names of the
    /// glyphs that a column holds (`kern auto --vertical`, built as `vkrn`).
    /// See [`crate::vertical_kerning`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vertical_kerning: Kerning,
    /// The column pairs that a person or an agent kerned on purpose (`kern
    /// set --vertical`, or a measured pair cleared to 0 by `kern delete
    /// --vertical`), upper to lowers. `kern auto --vertical` and an edit that
    /// measures a glyph's pairs again keep them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vertical_hand_kerning: HandKerning,
    /// The person's own phrases for the printed sample page (`print phrases
    /// --set`), one line each. Empty means the built-in phrase of each
    /// script that the font draws. See [`crate::sample_page`]. Never
    /// compiled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sample_phrases: Vec<String>,
    /// What the font aims at in the weight of its ideographs: an even
    /// colour (the default) or one pen for all of them (`font
    /// weight-policy`). Under one pen the review reports no dark or light
    /// spot. See [`crate::weight_policy`].
    #[serde(
        default,
        skip_serializing_if = "crate::weight_policy::WeightPolicy::is_even_colour"
    )]
    pub weight_policy: crate::weight_policy::WeightPolicy,
}

fn default_template() -> String {
    "latin-basic".into()
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Font {
    /// Whether the pair was kerned by hand, so that `kern auto` leaves it.
    pub fn kerned_by_hand(&self, left: &str, right: &str) -> bool {
        self.hand_kerning
            .get(left)
            .is_some_and(|rights| rights.contains(right))
    }

    /// Whether the column pair `upper` over `lower` was kerned by hand, so
    /// that `kern auto --vertical` and the measure after an edit leave it.
    pub fn vertically_kerned_by_hand(&self, upper: &str, lower: &str) -> bool {
        self.vertical_hand_kerning
            .get(upper)
            .is_some_and(|lowers| lowers.contains(lower))
    }

    /// The font's content as one stamp: FNV-1a over the font written as
    /// JSON. It is the same on every machine, so the next process finds a
    /// cache keyed by it, and the cache misses once the font changes. Empty
    /// when the font cannot be written (never for a font that a store read),
    /// which matches no saved stamp.
    pub fn content_stamp(&self) -> String {
        let Ok(bytes) = serde_json::to_vec(self) else {
            return String::new();
        };
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{hash:016x}")
    }

    pub fn new(family: impl Into<String>, style_name: impl Into<String>, metrics: Metrics) -> Self {
        Font {
            info: FontInfo {
                family: family.into(),
                style_name: style_name.into(),
                ..Default::default()
            },
            metrics,
            style: Style::default(),
            script_styles: BTreeMap::new(),
            classification: Classification::default(),
            brief: String::new(),
            template: default_template(),
            monospace: None,
            target: None,
            frequency_list: None,
            axes: Vec::new(),
            masters: Vec::new(),
            glyph_order: Vec::new(),
            glyphs: BTreeMap::new(),
            kerning: Kerning::new(),
            hand_kerning: HandKerning::new(),
            kern_marks: Vec::new(),
            voice: None,
            auto_kerning: None,
            spacing: None,
            groups: Groups::new(),
            notes: Vec::new(),
            join_style: None,
            join_alternates: BTreeMap::new(),
            join_engine: 0,
            draw_engine: crate::expand::DRAW_ENGINE,
            join_marks: Vec::new(),
            join_weights: None,
            reference_marks: Vec::new(),
            exit_reaches: BTreeMap::new(),
            natural_variation: None,
            feature_names: BTreeMap::new(),
            vertical: false,
            proportional: BTreeMap::new(),
            vertical_kerning: Kerning::new(),
            vertical_hand_kerning: HandKerning::new(),
            sample_phrases: Vec::new(),
            weight_policy: crate::weight_policy::WeightPolicy::EvenColour,
        }
    }

    /// A new font seeded from a template, or empty when `template` is `None`.
    pub fn from_template(
        family: impl Into<String>,
        style_name: impl Into<String>,
        metrics: Metrics,
        template: Option<&Template>,
    ) -> Result<Self> {
        Self::from_template_in(
            family,
            style_name,
            metrics,
            template,
            crate::template::FontProportions::Template,
        )
    }

    /// [`Font::from_template`] drawn to `proportions`. With `Script`, every
    /// letter from the template is carried onto a script face's lines, and
    /// the joins are made on the letters as they stand there.
    pub fn from_template_in(
        family: impl Into<String>,
        style_name: impl Into<String>,
        metrics: Metrics,
        template: Option<&Template>,
        proportions: crate::template::FontProportions,
    ) -> Result<Self> {
        let mut font = Font::new(family, style_name, metrics);
        match template {
            Some(t) => {
                // The skeletons were drawn against the template's frame, so
                // take its vertical metrics, scaled to the font's units per em.
                let k = f64::from(font.metrics.upm) / f64::from(t.frame.upm.max(1));
                font.metrics.x_height = t.frame.x_height * k;
                font.metrics.cap_height = t.frame.cap_height * k;
                font.metrics.ascender = t.frame.ascender * k;
                font.metrics.descender = t.frame.descender * k;
                font.metrics.italic_angle = t.frame.italic_angle;
                font.metrics.validate()?;
                font.template = t.name.clone();
                // A joined hand's letters carry their joins, drawn for the
                // template's pen (the joins' heights are read off it). The
                // font takes that pen, and joins the letters from the start,
                // as `font join on` would.
                if t.joined {
                    font.style.pen.width = t.frame.pen_width * k;
                    font.join_style = t.join_style.map(|j| crate::cursive::JoinStyle {
                        low: j.low * k,
                        mid: j.mid * k,
                        high: j.high * k,
                        overlap: j.overlap * k,
                        ..j
                    });
                }
                // A template that names its pen and rules passes them to the
                // font. The placeholders are drawn with them from the start,
                // so a calm face needs no `font set-style` after `font new`.
                // The pen's width scales with the frame, as a joined
                // template's does.
                if let Some(pen) = &t.pen {
                    let mut pen = pen.clone();
                    pen.width *= k;
                    font.style.pen = pen;
                }
                if let Some(rules) = &t.rules {
                    // The overshoot and its zones are in font units, and they
                    // scale with the frame like the pen. Terminals are
                    // fractions of the pen width, so they stay as they are.
                    let mut rules = rules.clone();
                    rules.overshoot *= k;
                    if let Some(zones) = &mut rules.overshoot_zones {
                        for v in [
                            &mut zones.x_height,
                            &mut zones.baseline,
                            &mut zones.cap_height,
                            &mut zones.ascender,
                            &mut zones.descender,
                        ]
                        .into_iter()
                        .flatten()
                        {
                            *v *= k;
                        }
                    }
                    font.style.rules = rules;
                }
                t.seed(&mut font)?;
                if let Some(to) = proportions.metrics(&font.metrics) {
                    font.redraw_to_lines(&to)?;
                }
                if t.joined {
                    let joining = crate::cursive::join_on(&font)?;
                    if let Some(op) = joining.op {
                        crate::ops::apply(&mut font, &op)?;
                    }
                }
            }
            None => font.template = String::new(),
        }
        Ok(font)
    }

    /// Carry every glyph onto new lines, zone by zone, and draw it again
    /// there. A new font drawn to other proportions does this once it is
    /// filled from the template. Placeholders are included, because they are
    /// the template's drawing, and the template is being drawn to these
    /// lines. The join interface moves with the x-height that it sits under.
    fn redraw_to_lines(&mut self, to: &Metrics) -> Result<()> {
        to.validate()?;
        let from = self.metrics.clone();
        let names: Vec<String> = self.glyph_order.clone();
        for name in &names {
            if crate::model::mark_of_glyph(name).is_some() {
                continue;
            }
            let moved = crate::remap::remap_glyph(self, self.glyph(name)?, &from, to)?;
            self.insert_glyph(moved);
        }
        self.metrics = to.clone();
        let k = to.x_height / from.x_height.max(1.0);
        if let Some(style) = &mut self.join_style {
            style.low *= k;
            style.high *= k;
        }
        for name in &names {
            let g = self.glyph(name)?;
            if g.strokes.is_empty() && g.components.is_empty() && g.shapes.is_empty() {
                continue;
            }
            crate::ops::reexpand(self, name)?;
        }
        Ok(())
    }

    pub fn glyph(&self, name: &str) -> Result<&Glyph> {
        self.glyphs.get(name).ok_or_else(|| glyph_not_found(name))
    }

    pub fn glyph_mut(&mut self, name: &str) -> Result<&mut Glyph> {
        self.glyphs
            .get_mut(name)
            .ok_or_else(|| glyph_not_found(name))
    }

    /// Insert a glyph, keeping `glyph_order` in step. The order names the
    /// glyphs that the font holds. Reading a font makes it so, and this
    /// function and [`Font::remove_glyph`] keep it so. So a glyph is added to
    /// the order when the font did not hold it yet, without a scan of the
    /// order: a batch of thousands of new glyphs would scan it once per glyph.
    pub fn insert_glyph(&mut self, glyph: Glyph) {
        if !self.glyphs.contains_key(&glyph.name) {
            self.glyph_order.push(glyph.name.clone());
        }
        self.glyphs.insert(glyph.name.clone(), glyph);
    }

    pub fn remove_glyph(&mut self, name: &str) -> Option<Glyph> {
        self.glyph_order.retain(|n| n != name);
        self.glyphs.remove(name)
    }

    /// The script that a glyph is written in. It is read from the glyph's
    /// code points, else from the letters that it is made from (the base of
    /// an alternate `a.alt`, the parts of a ligature, its components). `None`
    /// for a glyph that belongs to no script (punctuation, symbols); such a
    /// glyph follows the font style.
    pub fn script_of_glyph(&self, glyph: &Glyph) -> Option<&'static str> {
        self.script_of_glyph_within(glyph, 4)
    }

    fn script_of_glyph_within(&self, glyph: &Glyph, depth: u8) -> Option<&'static str> {
        if let Some(script) = glyph
            .unicodes
            .iter()
            .find_map(|c| crate::score::script_of_char(*c))
        {
            return Some(script);
        }
        if depth == 0 {
            return None;
        }
        let base = glyph.name.split_once('.').map(|(b, _)| b);
        base.into_iter()
            .chain(glyph.ligature_of.iter().map(String::as_str))
            .chain(glyph.components.iter().map(|c| c.base.as_str()))
            .filter(|n| *n != glyph.name)
            .filter_map(|n| self.glyphs.get(n))
            .find_map(|g| self.script_of_glyph_within(g, depth - 1))
    }

    /// The style that a glyph follows: its script's, when the font has one,
    /// else the font style. The glyph's own pen, when it has one, still takes
    /// precedence over this style's pen (see [`Font::pen_of`]).
    ///
    /// A glyph of no script (a period, a comma, a hyphen) that stands on a
    /// line of letters follows the style that the font's proportional scripts
    /// share, when they share one. In a Han font whose Latin and Cyrillic are
    /// drawn with a pen of their own, the period beside them was drawn with
    /// the lighter pen of the ideographs and was barely seen.
    pub fn style_of(&self, glyph: &Glyph) -> &Style {
        match self.script_of_glyph(glyph) {
            Some(script) => self.script_styles.get(script).unwrap_or(&self.style),
            None => self
                .shared_letter_style()
                .filter(|_| !self.full_width(glyph))
                .unwrap_or(&self.style),
        }
    }

    /// The style that every proportional script with a style of its own
    /// shares (Latin, Cyrillic, Greek, Thai drawn with one pen), if there is
    /// one such style.
    fn shared_letter_style(&self) -> Option<&Style> {
        let mut styles = self
            .script_styles
            .iter()
            .filter(|(script, _)| !matches!(script.as_str(), "han" | "kana" | "hangul"))
            .map(|(_, style)| style);
        let first = styles.next()?;
        styles.all(|s| s == first).then_some(first)
    }

    /// The pen that a glyph is drawn with: its own, else its script's, else
    /// the font's, scaled to the glyph's fraction of it (see
    /// [`Glyph::pen_under`]).
    pub fn pen_of(&self, glyph: &Glyph) -> Pen {
        glyph.pen_under(&self.style_of(glyph).pen)
    }

    /// The fraction of its style's pen width that the glyph is drawn at: the
    /// one that a person set (`pen_scale`), else the one that the expander
    /// derives for an ideograph from its white, else 1.0. `pen_of` knows only
    /// the fraction that a person set. A measure of the drawn ink uses this
    /// one.
    pub fn drawn_pen_scale(&self, glyph: &Glyph) -> crate::Result<f64> {
        crate::expand::drawn_pen_scale(
            glyph,
            self.style_of(glyph),
            &self.metrics,
            &crate::expand::ExpandOptions::default(),
        )
    }

    /// The pen that the glyph's ink was drawn with: its own or its style's,
    /// at the fraction that it is drawn at ([`Self::drawn_pen_scale`]).
    pub fn drawn_pen_of(&self, glyph: &Glyph) -> crate::Result<Pen> {
        let scale = self.drawn_pen_scale(glyph)?;
        let mut pen = match &glyph.pen {
            Some(own) => own.clone(),
            None => self.style_of(glyph).pen.clone(),
        };
        pen.width = (pen.width * scale * 100.0).round() / 100.0;
        Ok(pen)
    }

    /// The pen that a glyph would be drawn with if it followed its style: its
    /// script's or the font's, at the glyph's fraction. A pen of the glyph's
    /// own is measured against it when it travels to another style of the
    /// family.
    pub fn following_pen(&self, glyph: &Glyph) -> Pen {
        glyph.share_of(&self.style_of(glyph).pen)
    }

    /// Make every drawn glyph whose own pen is only a copy of its style's
    /// pen follow that pen again, and return their names. In older versions,
    /// before a pen was a person's choice alone, editing a glyph's skeleton
    /// froze a copy of the style's pen on it. A later change of the style then
    /// never reached that glyph. A font saved then is now read as following.
    /// Nothing draws differently. A glyph is left as it is wherever
    /// following would change a drawing: a part placed in a glyph of another
    /// style, or a master whose pen differs in more than its width.
    pub fn follow_copied_pens(&mut self) -> Vec<String> {
        let masters_alike = self.masters.iter().all(|m| {
            let (a, b) = (&m.style.pen, &self.style.pen);
            a.shape == b.shape
                && a.contrast == b.contrast
                && a.angle_deg == b.angle_deg
                && a.join == b.join
                && a.speed == b.speed
                && a.hairline == b.hairline
                && a.shade == b.shade
        });
        // Each glyph and the pens of the glyphs that place it as a part.
        let mut placed_under: BTreeMap<&str, Vec<&Pen>> = BTreeMap::new();
        for g in self.glyphs.values() {
            let pen = &self.style_of(g).pen;
            let mut todo: Vec<&str> = g.components.iter().map(|c| c.base.as_str()).collect();
            let mut seen = std::collections::BTreeSet::new();
            while let Some(name) = todo.pop() {
                if !seen.insert(name) {
                    continue;
                }
                placed_under.entry(name).or_default().push(pen);
                if let Some(part) = self.glyphs.get(name) {
                    todo.extend(part.components.iter().map(|c| c.base.as_str()));
                }
            }
        }
        let copied: Vec<String> = self
            .glyphs
            .values()
            .filter(|g| g.status != super::GlyphStatus::Placeholder && g.pen_scale.is_none())
            .filter(|g| {
                let Some(own) = &g.pen else {
                    return false;
                };
                own == &self.style_of(g).pen
                    && placed_under
                        .get(g.name.as_str())
                        .is_none_or(|pens| pens.iter().all(|p| *p == own))
                    && (self.masters.is_empty() || (masters_alike && own == &self.style.pen))
            })
            .map(|g| g.name.clone())
            .collect();
        for name in &copied {
            if let Some(g) = self.glyphs.get_mut(name) {
                g.pen = None;
            }
        }
        copied
    }

    /// Glyphs in display order.
    pub fn ordered_glyphs(&self) -> impl Iterator<Item = &Glyph> {
        self.glyph_order.iter().filter_map(|n| self.glyphs.get(n))
    }

    /// Whether `glyph` exists only to be placed in other glyphs: a tail that
    /// several letters share, the side caron of `ď`, a defined mark. Such a
    /// glyph meets three conditions:
    /// - it has no code point;
    /// - nothing in the layout sets it on the line (no ligature, joining,
    ///   reordering, alternate or positional form);
    /// - another glyph places it as a component.
    ///
    /// A defined mark, `_mark.…`, counts as a part even before its first
    /// placement. So does a Han part's form named for its slot,
    /// `uni4E36.bottom`, which composition takes by that name (see
    /// [`Font::is_named_position_form`]). A part takes no room of its own:
    /// its advance, sidebearings and cell are those of the letter that places
    /// it. So `check` asks it for none, and `font space` leaves it where its
    /// letters put it.
    pub fn is_part(&self, glyph: &Glyph) -> bool {
        glyph.unicodes.is_empty()
            && glyph.ligature_of.is_empty()
            && glyph.shaping.is_none()
            && glyph.reordering.is_none()
            && glyph.alternate.is_none()
            && glyph.position_form.is_none()
            && glyph.run_piece.is_none()
            && !glyph.name.starts_with('.')
            && (glyph.name.starts_with(super::MARK_PREFIX)
                || self.is_named_position_form(glyph)
                || self.glyphs.values().any(|other| {
                    other.name != glyph.name
                        && other.components.iter().any(|c| c.base == glyph.name)
                }))
    }

    /// Whether `glyph` is named as a position form of an ideograph that the
    /// font draws: `<base>.<position>`, or the templates' own `.roof` and
    /// `.wide` (see [`crate::han_structure::form_names`]). Composition
    /// (`glyph compose`, `font add-han`) chooses it for that slot by its
    /// name. So the characters composed from it reach it, as they reach a
    /// form stated with `glyph position-form`, even while no character
    /// places it yet.
    pub fn is_named_position_form(&self, glyph: &Glyph) -> bool {
        let Some((base, slot)) = glyph.name.rsplit_once('.') else {
            return false;
        };
        let named = super::Position::ALL.iter().any(|p| p.name() == slot)
            || matches!(slot, "roof" | "wide");
        named
            && glyph.unicodes.is_empty()
            && self
                .glyphs
                .get(base)
                .is_some_and(crate::han_evenness::ideograph)
    }

    /// The font as it stands before its italic angle leans it: every
    /// outline stood upright again (see [`Metrics::slant`]) and the angle
    /// zero. Code that compares ink with the advance, the sidebearings or a
    /// letter's own middle measures here, in the frame that the letters were
    /// drawn in. A slanted T's bar crossing its advance, or an accent placed
    /// along the slant, is part of the italic, not a fault. When the font
    /// does not lean, this is the font itself, as it is.
    pub fn upright(&self) -> std::borrow::Cow<'_, Font> {
        if self.metrics.italic_angle == 0.0 {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut upright = self.clone();
        let metrics = self.metrics.clone();
        // Each glyph is stood upright on its own, so the work runs in parallel.
        use rayon::prelude::*;
        upright.glyphs.par_iter_mut().for_each(|(_, glyph)| {
            if !glyph.stands_upright() {
                stand_upright(self, glyph, metrics.slant().inverse());
            }
        });
        upright.metrics.italic_angle = 0.0;
        std::borrow::Cow::Owned(upright)
    }

    /// One glyph of this font as [`Font::upright`] shows it.
    pub fn upright_glyph<'g>(&self, glyph: &'g Glyph) -> std::borrow::Cow<'g, Glyph> {
        if self.metrics.italic_angle == 0.0 || glyph.stands_upright() {
            return std::borrow::Cow::Borrowed(glyph);
        }
        let mut upright = glyph.clone();
        stand_upright(self, &mut upright, self.metrics.slant().inverse());
        std::borrow::Cow::Owned(upright)
    }

    /// Which Indic script a glyph's reordering form belongs to, read from the
    /// letter that it is built from. A code point already implies its script,
    /// so the descriptor never stores one. `None` when the font does not have
    /// that letter, or the letter carries no Indic code point. The form is
    /// then unreachable, and `check` reports that.
    pub fn reordering_script(&self, name: &str, reordering: &Reordering) -> Option<IndicScript> {
        let letter = reordering.letters(name).first().copied()?;
        self.glyphs
            .get(letter)?
            .unicodes
            .iter()
            .find_map(|c| IndicScript::of_char(*c))
    }

    /// The glyph that a script writes a cluster with: its virama (halant).
    /// `None` when the font has none, which makes a reordering form
    /// unreachable.
    pub fn virama(&self, script: IndicScript) -> Option<&str> {
        // Read the glyphs as they are stored, not in order: walking the order
        // looks every name up again, and a family of 27,000 glyphs paid that
        // for every reordering form of every line it set. The order decides
        // only between two glyphs that draw the same virama.
        let mut drawn: Vec<&Glyph> = self
            .glyphs
            .values()
            .filter(|g| g.unicodes.contains(&script.virama()))
            .collect();
        if drawn.len() > 1 {
            let order = |name: &str| self.glyph_order.iter().position(|n| n == name);
            drawn.sort_by_key(|g| order(&g.name).unwrap_or(usize::MAX));
        }
        drawn.first().map(|g| g.name.as_str())
    }

    /// Make every glyph share `advance`, keeping each shape centred in its
    /// new box, or `None` to let advances vary again (they keep their values).
    /// Returns the glyphs that it changed, in no order.
    ///
    /// A glyph that already stands on the cell is left exactly as it is (see
    /// [`Glyph::stands_on_cell`]). So the same width set twice changes
    /// nothing the second time, and a width that a person gave a letter
    /// inside its cell stays.
    ///
    /// A ligature of a word is not fitted into one cell. Its drawing spans
    /// one cell for each of its letters and its advance is one cell, so it
    /// ships on the grid (see [`crate::code_ligatures::is_word_on_grid`]).
    /// The font gets the spacer that follows such a glyph when it has none.
    /// When the advances vary again, the ligature is as wide as its letters.
    ///
    /// A coding glyph (a code ligature, a run piece, the spacer) spans its
    /// cells too. It is never narrowed into one cell: it widens with its
    /// cells when their width changes, and stays as it is when it does not.
    pub fn set_monospace(&mut self, advance: Option<f64>) -> Result<Vec<String>> {
        let previous = self.monospace;
        let word = crate::code_ligatures::is_word_ligature;
        let code = crate::code_ligatures::is_code_glyph;
        // How wide the letters of a ligature of a word are together.
        let letters_width = |g: &Glyph| match previous {
            Some(cell) if g.advance == cell => cell * g.ligature_of.len() as f64,
            _ => g.advance,
        };
        let mut changed = Vec::new();
        if advance.is_none() {
            for g in self.glyphs.values_mut().filter(|g| word(g)) {
                let wide = letters_width(g);
                if g.advance != wide {
                    g.advance = wide;
                    changed.push(g.name.clone());
                }
            }
        }
        if let Some(width) = advance {
            validate_monospace(width)?;
            changed.extend(self.fit_to_cell(width)?);
            let mut words = false;
            for g in self.glyphs.values_mut().filter(|g| word(g)) {
                let was = letters_width(g);
                let factor = width * g.ligature_of.len() as f64 / was;
                if factor != 1.0 || g.advance != width {
                    g.widen_from_origin(factor)?;
                    g.advance = width;
                    changed.push(g.name.clone());
                }
                words = true;
            }
            // A coding glyph advances one cell, whatever its ink spans.
            for g in self
                .glyphs
                .values_mut()
                .filter(|g| code(g) && !word(g) && g.advance != width)
            {
                if g.advance > 0.0 {
                    g.widen_from_origin(width / g.advance)?;
                }
                g.advance = width;
                changed.push(g.name.clone());
            }
            if words && !self.glyphs.contains_key(crate::code_ligatures::SPACER) {
                self.insert_glyph(crate::code_ligatures::spacer(width));
                changed.push(crate::code_ligatures::SPACER.to_owned());
            }
        }
        self.monospace = advance;
        Ok(changed)
    }

    /// Fit to a cell of `width` each glyph that does not stand on it yet, and
    /// return the names of the glyphs that changed.
    ///
    /// The fit narrows ink that is wider than the cell, with a margin the
    /// size of a stem on each side, and centres the drawing as it was centred
    /// in its old advance (see [`Font::cell_fits`]).
    pub fn fit_to_cell(&mut self, width: f64) -> Result<Vec<String>> {
        let fits = self.cell_fits(width)?;
        self.make_cell_fits(width, &fits, None)
    }

    /// Fit to the cell of `width` the glyphs that have just entered the
    /// font from a template (`font add-template`), and no other glyph.
    /// `alone` holds the template's glyphs by themselves, as the template
    /// draws them. Each glyph that entered takes the fit that its drawing
    /// gets there, so it stands as it does in a monospace font that was made
    /// from the template (`font new --monospace`).
    pub fn fit_entered_to_cell(
        &mut self,
        width: f64,
        entered: &std::collections::BTreeSet<String>,
        alone: &Font,
    ) -> Result<Vec<String>> {
        let mut fits = alone.cell_fits(width)?;
        fits.retain(|name, _| self.glyphs.contains_key(name));
        // A glyph that the template draws at the cell's own advance has no
        // move there. Here it may still stand off the cell.
        for name in entered {
            let Some(g) = self.glyphs.get(name) else {
                continue;
            };
            if !fits.contains_key(name) && Self::has_a_cell(g) && g.advance != width {
                fits.insert(name.clone(), g.cell_fit(self.room_in(width), width)?);
            }
        }
        self.make_cell_fits(width, &fits, Some(entered))
    }

    /// Whether the monospace fit gives the glyph a cell of its own.
    ///
    /// A mark is drawn about its own origin and placed by it. It has no
    /// cell, and moving it would move every placement. A ligature of a word
    /// and a coding glyph span several cells. A terminal symbol is generated
    /// for the cell and meets its neighbours past it.
    fn has_a_cell(g: &Glyph) -> bool {
        !g.name.starts_with(crate::model::MARK_PREFIX)
            && !g.is_mark()
            && !crate::code_ligatures::is_word_ligature(g)
            && !crate::code_ligatures::is_code_glyph(g)
            && g.terminal_symbol.is_none()
    }

    /// The room that ink has in a cell of `width`: the cell less a margin
    /// the size of a stem on each side.
    fn room_in(&self, width: f64) -> f64 {
        (width - self.style.pen.width).max(width * 0.5)
    }

    /// The move that the monospace fit makes of each glyph that does not
    /// stand on a cell of `width` yet, by name. A glyph that stands on the
    /// cell has no move and is not named (see [`Glyph::stands_on_cell`]).
    pub fn cell_fits(&self, width: f64) -> Result<BTreeMap<String, crate::model::CellFit>> {
        validate_monospace(width)?;
        let room = self.room_in(width);
        let mut fits = BTreeMap::new();
        for g in self.glyphs.values().filter(|g| Self::has_a_cell(g)) {
            if !g.stands_on_cell(width)? {
                fits.insert(g.name.clone(), g.cell_fit(room, width)?);
            }
        }
        Ok(fits)
    }

    /// Make `fits` of the glyphs that they name, and return the names of the
    /// glyphs that changed. With `entered`, only those glyphs are read and
    /// moved.
    ///
    /// A part fits its own cell. A glyph built from it (the `O` of `Ø`, the
    /// `a` and `e` of `æ`) places it so that the move is undone. The part is
    /// moved once, and the whole fits as its drawing did.
    fn make_cell_fits(
        &mut self,
        width: f64,
        fits: &BTreeMap<String, crate::model::CellFit>,
        entered: Option<&std::collections::BTreeSet<String>>,
    ) -> Result<Vec<String>> {
        let marks: std::collections::BTreeSet<String> = self
            .glyphs
            .values()
            .filter(|g| g.name.starts_with(crate::model::MARK_PREFIX) || g.is_mark())
            .map(|g| g.name.clone())
            .collect();
        let mut changed = Vec::new();
        for g in self.glyphs.values_mut().filter(|g| Self::has_a_cell(g)) {
            if entered.is_some_and(|names| !names.contains(&g.name)) {
                continue;
            }
            let own = fits.get(&g.name).copied();
            if own.is_none() && !g.components.iter().any(|c| fits.contains_key(&c.base)) {
                continue;
            }
            let placed: Vec<kurbo::Affine> = g.components.iter().map(|c| c.affine()).collect();
            if let Some(own) = &own {
                g.fit_to_cell(own, width)?;
            }
            let own = own.unwrap_or(crate::model::CellFit::NONE).affine();
            // A part without a move stands where it stood, and a whole that
            // is fitted carries it along. A glyph that enters the font is
            // another case. It places its parts as its template did, and a
            // part that the template does not draw already stands on the
            // cell. That part is read as fitted the way the whole is, so it
            // stays where it stands.
            let stood = if entered.is_some() {
                own
            } else {
                kurbo::Affine::IDENTITY
            };
            for (c, before) in g.components.iter_mut().zip(placed) {
                // A mark is seated by its base when the glyph is drawn.
                if marks.contains(&c.base) {
                    continue;
                }
                let part = fits.get(&c.base).map_or(stood, |fit| fit.affine());
                c.transform = (own * before * part.inverse()).as_coeffs();
            }
            changed.push(g.name.clone());
        }
        Ok(changed)
    }

    /// Where the default master sits: every axis at its default.
    pub fn default_location(&self) -> std::collections::BTreeMap<String, f64> {
        self.axes
            .iter()
            .map(|a| (a.name.clone(), a.default))
            .collect()
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(width) = self.monospace {
            validate_monospace(width)?;
        }
        for axis in &self.axes {
            axis.validate()?;
        }
        for master in &self.masters {
            master.validate(&self.axes)?;
        }
        if let Some(target) = &self.target {
            target.validate()?;
        }
        self.metrics.validate()?;
        self.style.validate()?;
        for g in self.glyphs.values() {
            g.validate()?;
        }
        Ok(())
    }
}

/// Stand `glyph` upright again under `stand`, the inverse of the font's
/// slant. What is stored where the italic put it comes back to where the
/// skeleton has it: the drawn outline, the anchors that a mark or a join
/// lands on, and where a seated mark is placed. A mark's own anchor
/// (`_top`), the skeleton, and the place of every other part (see
/// [`crate::parts::placed_as_drawn`]) are stored upright already. A
/// contour that does not parse is left as it is, and the next code that
/// reads it reports the error.
fn stand_upright(font: &Font, glyph: &mut Glyph, stand: kurbo::Affine) {
    for contour in &mut glyph.outline {
        if let Ok(path) = contour.path.to_bezpath() {
            contour.path = super::SvgPath::from_bezpath(&(stand * path));
        }
    }
    for anchor in glyph
        .anchors
        .iter_mut()
        .filter(|a| !a.name.starts_with('_'))
    {
        let at = stand * kurbo::Point::new(anchor.x, anchor.y);
        (anchor.x, anchor.y) = (at.x, at.y);
    }
    // A part is placed on the leaning drawing of its base. The upright
    // placement is the same placement between leaning and standing up: the
    // part is leaned, placed as before, and then stood upright.
    let lean = stand.inverse();
    for component in &mut glyph.components {
        if crate::parts::placed_as_drawn(font, component) {
            continue;
        }
        component.transform = (stand * component.affine() * lean).as_coeffs();
    }
}

fn validate_monospace(width: f64) -> Result<()> {
    if !(width.is_finite() && width > 0.0) {
        return Err(Error::new(
            ErrorCode::Validation,
            "a monospace advance must be a positive number",
        )
        .with_detail("advance", width));
    }
    Ok(())
}

pub fn glyph_not_found(name: &str) -> Error {
    Error::new(
        ErrorCode::NotFound,
        format!("glyph `{name}` does not exist"),
    )
    .with_detail("glyph", name)
    .with_hint("Run `glyph list` to see the glyphs in this font.")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FontInfo {
    pub family: String,
    pub style_name: String,
    /// The copyright line (name ID 0); a font about to be shared should have
    /// one.
    #[serde(default)]
    pub copyright: Option<String>,
    /// The licence, as a person reads it (name ID 13); a font about to be
    /// shared should name one (SIL OFL 1.1, for example).
    #[serde(default)]
    pub license: Option<String>,
    /// Where the licence text is published (name ID 14).
    #[serde(default)]
    pub license_url: Option<String>,
    /// The version, as `major.minor` (name ID 5), e.g. `1.000`.
    #[serde(default)]
    pub version: Option<String>,
    /// Who designed the font (name ID 9): the author, as a person reads it.
    #[serde(default)]
    pub designer: Option<String>,
    /// The designer's page on the web (name ID 12). A font without this
    /// link stores nothing for it, so that an older build still reads the
    /// font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub designer_url: Option<String>,
    /// Who makes or publishes the font (name ID 8): a foundry, a studio or a
    /// person. A font without one stores nothing for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// The manufacturer's page on the web (name ID 11). A font without this
    /// link stores nothing for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer_url: Option<String>,
}

/// The next step when a link is not a web address.
pub const WEB_ADDRESS_HINT: &str =
    "Write the whole address, starting with https:// or http://, as in https://example.com/fonts.";

/// What a person or an agent typed for a font's names, its version and what
/// it states about who made it and how it is shared (`font set-info`, the
/// apps' Names and Licence sheet). A field that is `None` was not given.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InfoEdit {
    pub family: Option<String>,
    pub style: Option<String>,
    pub version: Option<String>,
    pub copyright: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub designer: Option<String>,
    pub designer_url: Option<String>,
    pub manufacturer: Option<String>,
    pub manufacturer_url: Option<String>,
}

impl InfoEdit {
    /// The edit with only the fields whose text differs from what `shown`
    /// has. A sheet shows a font's info and gives back every field when the
    /// person applies it. Only what the person changed is an edit: a field
    /// that another session set while the sheet was open stays as that
    /// session left it.
    #[must_use]
    pub fn only_changed_from(self, shown: &FontInfo) -> InfoEdit {
        fn changed(typed: Option<String>, shown: Option<&str>) -> Option<String> {
            typed.filter(|text| text.trim() != shown.unwrap_or_default())
        }
        InfoEdit {
            family: changed(self.family, Some(&shown.family)),
            style: changed(self.style, Some(&shown.style_name)),
            version: changed(self.version, shown.version.as_deref()),
            copyright: changed(self.copyright, shown.copyright.as_deref()),
            license: changed(self.license, shown.license.as_deref()),
            license_url: changed(self.license_url, shown.license_url.as_deref()),
            designer: changed(self.designer, shown.designer.as_deref()),
            designer_url: changed(self.designer_url, shown.designer_url.as_deref()),
            manufacturer: changed(self.manufacturer, shown.manufacturer.as_deref()),
            manufacturer_url: changed(self.manufacturer_url, shown.manufacturer_url.as_deref()),
        }
    }

    /// The font's info once the edit is made. A field that was not given
    /// keeps what `current` has. Empty text clears a statement or a link, so
    /// the built font leaves that name out. The version is written as name
    /// ID 5 has it ([`FontInfo::version_name`]), and each link must be a web
    /// address ([`FontInfo::web_address`]).
    pub fn applied_to(self, current: &FontInfo) -> Result<FontInfo> {
        // Empty text clears a field; any other text is kept without the
        // spaces around it.
        fn text(given: Option<String>, current: &Option<String>) -> Option<String> {
            match given {
                None => current.clone(),
                Some(text) => Some(text.trim().to_owned()).filter(|t| !t.is_empty()),
            }
        }
        fn link(given: Option<String>, current: &Option<String>) -> Result<Option<String>> {
            match given {
                None => Ok(current.clone()),
                Some(text) if text.trim().is_empty() => Ok(None),
                Some(text) => FontInfo::web_address(&text).map(Some),
            }
        }
        let version = match self.version {
            None => current.version.clone(),
            Some(text) if text.trim().is_empty() => None,
            Some(text) => Some(FontInfo::version_name(&text)?),
        };
        Ok(FontInfo {
            family: self.family.unwrap_or_else(|| current.family.clone()),
            style_name: self.style.unwrap_or_else(|| current.style_name.clone()),
            copyright: text(self.copyright, &current.copyright),
            license: text(self.license, &current.license),
            license_url: link(self.license_url, &current.license_url)?,
            version,
            designer: text(self.designer, &current.designer),
            designer_url: link(self.designer_url, &current.designer_url)?,
            manufacturer: text(self.manufacturer, &current.manufacturer),
            manufacturer_url: link(self.manufacturer_url, &current.manufacturer_url)?,
        })
    }
}

impl FontInfo {
    /// A link as the name table stores it: an address that a browser opens,
    /// which starts with `https://` or `http://` and names a host. Spaces
    /// around it are dropped. Anything else is refused, because a program
    /// that shows the font's names offers the text as a link to follow.
    pub fn web_address(text: &str) -> Result<String> {
        let text = text.trim();
        let rest = ["https://", "http://"].iter().find_map(|scheme| {
            let head = text.get(..scheme.len())?;
            head.eq_ignore_ascii_case(scheme)
                .then(|| &text[scheme.len()..])
        });
        let host = rest.map(|rest| rest.split(['/', '?', '#']).next().unwrap_or_default());
        let whole = host.is_some_and(|host| !host.is_empty())
            && !text.chars().any(|c| c.is_whitespace() || c.is_control());
        if whole {
            Ok(text.to_owned())
        } else {
            Err(Error::new(
                ErrorCode::Validation,
                format!("`{text}` is not a web address"),
            )
            .with_detail("address", text)
            .with_hint(WEB_ADDRESS_HINT))
        }
    }

    /// The version that a person means, written in the form of name ID 5:
    /// `major.minor` with the minor in three digits. The digits after the
    /// point are a decimal fraction, as a person reads a number: `1.1` is
    /// `1.100`, `1.10` is `1.100`, and three digits are exact (`1.001`
    /// stays `1.001`); `1` alone is `1.000`. A fourth digit is refused: a
    /// version name carries three, and `1.0001` would be read as `1.000`.
    pub fn version_name(text: &str) -> Result<String> {
        let text = text.trim();
        let (major, minor) = text.split_once('.').unwrap_or((text, ""));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(major) || !(minor.is_empty() || digits(minor)) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`{text}` is not a version: write it as major.minor, digits only"),
            )
            .with_detail("version", text)
            .with_hint("Pass a version such as 1.1 (stored as 1.100) or 1.001."));
        }
        if minor.len() > 3 {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{text}` has {} digits after the point; a version name carries three",
                    minor.len()
                ),
            )
            .with_detail("version", text)
            .with_hint(format!(
                "Pass {major}.{} to mean that, or fewer digits.",
                &minor[..3]
            )));
        }
        let major: u32 = major.parse().map_err(|_| {
            Error::new(
                ErrorCode::Validation,
                format!("`{text}` is not a version: the major part is too large"),
            )
            .with_detail("version", text)
        })?;
        Ok(format!("{major}.{minor:0<3}"))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Metrics {
    pub upm: u16,
    pub ascender: f64,
    pub descender: f64,
    pub x_height: f64,
    pub cap_height: f64,
    #[serde(default)]
    pub italic_angle: f64,
}

impl Metrics {
    /// The shear that leans every drawing by `italic_angle` (negative leans
    /// right, as UFO counts it). It leans about the middle of the x-height,
    /// so that a letter leans within its box instead of sliding out of it.
    /// Identity for an upright font.
    pub fn slant(&self) -> kurbo::Affine {
        let t = (-self.italic_angle).to_radians().tan();
        let mid = self.x_height / 2.0;
        kurbo::Affine::new([1.0, 0.0, t, 1.0, -t * mid, 0.0])
    }

    /// The shear that leans `glyph`: [`Metrics::slant`], or none for a
    /// glyph that stands upright in an italic (see
    /// [`super::Glyph::stands_upright`]).
    pub fn slant_of(&self, glyph: &super::Glyph) -> kurbo::Affine {
        if glyph.stands_upright() {
            kurbo::Affine::IDENTITY
        } else {
            self.slant()
        }
    }
}

impl Default for Metrics {
    fn default() -> Self {
        Metrics {
            upm: 1000,
            ascender: 750.0,
            descender: -250.0,
            x_height: 500.0,
            cap_height: 700.0,
            italic_angle: 0.0,
        }
    }
}

impl Metrics {
    pub fn validate(&self) -> Result<()> {
        if self.upm == 0 {
            return Err(Error::new(
                ErrorCode::Validation,
                "units per em must be greater than 0",
            ));
        }
        if !(self.descender < 0.0
            && 0.0 < self.x_height
            && self.x_height <= self.cap_height
            && self.cap_height <= self.ascender)
        {
            return Err(Error::new(
                ErrorCode::Validation,
                "metrics must satisfy descender < 0 < x_height <= cap_height <= ascender",
            )
            .with_detail("ascender", self.ascender)
            .with_detail("cap_height", self.cap_height)
            .with_detail("x_height", self.x_height)
            .with_detail("descender", self.descender));
        }
        Ok(())
    }
}
