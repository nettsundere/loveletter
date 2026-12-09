use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// The tool that a skeleton is drawn with. The style is defined here and in
/// `StrokeRules`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pen {
    pub shape: PenShape,
    /// Widest extent of the pen, in font units.
    pub width: f64,
    /// 0 = monoline, 1 = the thin axis vanishes.
    #[serde(default)]
    pub contrast: f64,
    /// Rotation of the pen's thick axis, degrees counter-clockwise from horizontal.
    #[serde(default)]
    pub angle_deg: f64,
    #[serde(default)]
    pub join: Join,
    /// How much the hand's speed shows in the width, 0 to 1: a quick hand
    /// thins long straight runs and upstrokes, a slow one leaves more ink
    /// in tight turns and at stroke ends. 0 draws the pen as it is.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub speed: f64,
    /// The thinnest line of a pointed pen, as a fraction of its width (0.05
    /// to 1). This is the line that an upstroke or a sideways join leaves with
    /// no pressure on the nib. Only a pointed pen has it; when it is left out,
    /// it is 0.35.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hairline: Option<f64>,
    /// How quickly a pointed pen's width follows the direction of travel,
    /// 0 to 1. A low value swells and fades slowly along a curve; a high value
    /// changes at each turn at once. Only a pointed pen has it; when it is
    /// left out, it is 0.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shade: Option<f64>,
}

/// A pointed pen's hairline and shade when the pen leaves them out.
pub const DEFAULT_HAIRLINE: f64 = 0.35;
pub const DEFAULT_SHADE: f64 = 0.5;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Default for Pen {
    /// A slightly elliptical pen: verticals at full width, horizontals a
    /// tenth lighter, the way the eye expects them.
    fn default() -> Self {
        Pen {
            shape: PenShape::Ellipse,
            width: 80.0,
            contrast: 0.1,
            angle_deg: 0.0,
            join: Join::Round,
            speed: 0.0,
            hairline: None,
            shade: None,
        }
    }
}

impl Pen {
    pub fn validate(&self) -> Result<()> {
        if !(self.width.is_finite() && self.width > 0.0) {
            return Err(
                Error::new(ErrorCode::Validation, "pen width must be greater than 0")
                    .with_detail("width", self.width),
            );
        }
        if !(0.0..=1.0).contains(&self.contrast) {
            return Err(Error::new(
                ErrorCode::Validation,
                "pen contrast must be between 0 and 1",
            )
            .with_detail("contrast", self.contrast));
        }
        if !self.angle_deg.is_finite() {
            return Err(Error::new(
                ErrorCode::Validation,
                "pen angle must be a number",
            ));
        }
        if !(0.0..=1.0).contains(&self.speed) {
            return Err(Error::new(
                ErrorCode::Validation,
                "pen speed must be between 0 (off) and 1",
            )
            .with_detail("speed", self.speed));
        }
        if self.shape != PenShape::Pointed && (self.hairline.is_some() || self.shade.is_some()) {
            return Err(Error::new(
                ErrorCode::Validation,
                "hairline and shade belong to a pointed pen: set the shape to `pointed`, or leave them out",
            ));
        }
        if let Some(h) = self.hairline
            && !(h.is_finite() && (0.05..=1.0).contains(&h))
        {
            return Err(Error::new(
                ErrorCode::Validation,
                "pen hairline must be between 0.05 and 1 (a share of the pen width)",
            )
            .with_detail("hairline", h));
        }
        if let Some(s) = self.shade
            && !(s.is_finite() && (0.0..=1.0).contains(&s))
        {
            return Err(Error::new(
                ErrorCode::Validation,
                "pen shade must be between 0 (slow swell) and 1 (quick swell)",
            )
            .with_detail("shade", s));
        }
        Ok(())
    }

    /// A pointed pen's hairline and shade, with the defaults filled in;
    /// None for every other pen, whose width does not follow pressure.
    pub fn pressure(&self) -> Option<(f64, f64)> {
        (self.shape == PenShape::Pointed).then(|| {
            (
                self.hairline.unwrap_or(DEFAULT_HAIRLINE),
                self.shade.unwrap_or(DEFAULT_SHADE),
            )
        })
    }
}

/// The pen's tip. `round`, `ellipse` and `rect` are broad pens whose width
/// comes from their angle and contrast. `pointed` is a pointed nib or a
/// brush: a round tip whose width comes from pressure. The pressure comes
/// from the direction of travel, so downstrokes swell to the full width, and
/// upstrokes and sideways joins stay at the hairline. Contrast and angle do
/// not apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PenShape {
    Round,
    Ellipse,
    Rect,
    Pointed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Join {
    #[default]
    Round,
    Miter,
    Bevel,
}

/// How a stroke ends.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Terminal {
    #[default]
    Butt,
    /// A butt end that the stroke chooses: the font's serif rule and a serif
    /// default leave it alone. Where the end stands on one of the glyph's
    /// lines, it is cut level along the line, as an end that names no
    /// terminal is. The diagonal leg of k takes it in a serif font.
    Bare,
    Round,
    Square,
    /// Cut straight across along a line at `angle_deg` from horizontal in the
    /// glyph's own space, whatever the pen: 0 cuts level, 90 upright. Where
    /// that line would run along the stroke, or within 30 degrees of it, the
    /// cut goes square across the stroke instead. An end that a stroke
    /// carries itself is then cut by the line too, so it stays on its side
    /// of the line. `{"kind":"flat"}` alone cuts level.
    Flat {
        #[serde(default)]
        angle_deg: f64,
    },
    /// A ball terminal scaled relative to the pen width.
    Ball {
        scale: f64,
    },
    /// A slab serif: a bar across the end, level on a stem and upright on
    /// an arm. `reach` is how far it extends past each side of the stroke
    /// and `depth` how thick it is, both as fractions of the pen width.
    Serif {
        reach: f64,
        depth: f64,
    },
    /// A slab serif whose inside corners run into the stroke along a curve
    /// (the bracket) of radius `bracket` times the pen width, so the serif
    /// grows out of the stem instead of sitting against it.
    BracketedSerif {
        reach: f64,
        depth: f64,
        bracket: f64,
    },
    /// A wedge serif: `depth` thick where it leaves the stroke, thinning to
    /// an edge at its `reach`.
    WedgeSerif {
        reach: f64,
        depth: f64,
    },
    /// A serif on one side only (a beak), such as the one that hangs from the
    /// arm of Т or Е. `side` sets which way it points; `inside` turns it
    /// toward the glyph.
    Beak {
        reach: f64,
        depth: f64,
        #[serde(default)]
        side: BeakSide,
    },
    /// The stroke widens into its end: `scale` times as wide at the tip,
    /// reached over `length` pen widths.
    Flare {
        scale: f64,
        length: f64,
    },
}

/// Which way a beak points. `inside` points toward the middle of the glyph:
/// down from a top arm, up from a foot, right from a left stem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BeakSide {
    #[default]
    Inside,
    Up,
    Down,
    Left,
    Right,
}

impl Terminal {
    pub fn validate(&self) -> Result<()> {
        match self {
            Terminal::Serif { reach, depth } => {
                if !(reach.is_finite() && *reach >= 0.0 && depth.is_finite() && *depth > 0.0) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a serif needs a reach of 0 or more and a depth greater than 0",
                    ));
                }
            }
            Terminal::Ball { scale } => {
                if !(scale.is_finite() && *scale > 0.0) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a ball terminal needs a scale greater than 0",
                    ));
                }
            }
            Terminal::Flat { angle_deg } => {
                if !angle_deg.is_finite() {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a flat cut needs a finite angle",
                    ));
                }
            }
            Terminal::BracketedSerif {
                reach,
                depth,
                bracket,
            } => {
                if !(reach.is_finite()
                    && *reach >= 0.0
                    && depth.is_finite()
                    && *depth > 0.0
                    && bracket.is_finite()
                    && *bracket >= 0.0)
                {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a bracketed serif needs a reach and a bracket of 0 or more and a depth greater than 0",
                    ));
                }
            }
            Terminal::WedgeSerif { reach, depth } | Terminal::Beak { reach, depth, .. } => {
                if !(reach.is_finite() && *reach > 0.0 && depth.is_finite() && *depth > 0.0) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a wedge serif or a beak needs a reach and a depth greater than 0",
                    ));
                }
            }
            Terminal::Flare { scale, length } => {
                if !(scale.is_finite() && *scale >= 1.0 && length.is_finite() && *length > 0.0) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a flare needs a scale of 1 or more and a length greater than 0",
                    ));
                }
            }
            Terminal::Butt | Terminal::Bare | Terminal::Round | Terminal::Square => {}
        }
        Ok(())
    }

    /// Whether this is a serif of any kind: a body across the end, drawn
    /// separately from the stroke, whose ribbon is cut level (or upright)
    /// under it.
    pub fn is_serif(&self) -> bool {
        matches!(
            self,
            Terminal::Serif { .. }
                | Terminal::BracketedSerif { .. }
                | Terminal::WedgeSerif { .. }
                | Terminal::Beak { .. }
        )
    }

    /// Whether the font's serif rule may decide this end: no terminal given,
    /// a butt, or a plain level or upright cut. Any other terminal is the
    /// designer's own choice and takes priority over the rule. A `bare` end
    /// is that choice for an end that must stay without a serif.
    pub fn is_plain(t: Option<Terminal>) -> bool {
        match t {
            None | Some(Terminal::Butt) => true,
            Some(Terminal::Flat { angle_deg }) => {
                let a = angle_deg.rem_euclid(180.0);
                a.abs() < 1e-9 || (a - 90.0).abs() < 1e-9
            }
            Some(_) => false,
        }
    }
}

/// Where serifs go, by the kind of stroke end. A serif font is then one rule
/// rather than a terminal on every stroke. An end that lies on ink (another
/// stroke, or its own stroke further along) never gets a serif. An end
/// whose terminal the stroke itself names keeps that terminal, and a `bare`
/// end stays without a serif.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SerifRule {
    /// A free straight end standing on the baseline or the descender.
    pub foot: Terminal,
    /// A free straight end reaching the x-height, cap height or ascender;
    /// the foot's serif when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Terminal>,
    /// A free end of a level stroke on a metric line (Т's bar, Е's arms).
    #[serde(default = "default_arm_serif")]
    pub arm: Terminal,
    /// A curved free end (c's terminals, r's ear).
    #[serde(default = "default_curved_end")]
    pub curved: Terminal,
}

fn default_arm_serif() -> Terminal {
    Terminal::Beak {
        reach: 0.5,
        depth: 0.25,
        side: BeakSide::Inside,
    }
}

fn default_curved_end() -> Terminal {
    Terminal::Flat { angle_deg: 90.0 }
}

impl SerifRule {
    pub fn validate(&self) -> Result<()> {
        for t in [
            Some(self.foot),
            self.head,
            Some(self.arm),
            Some(self.curved),
        ]
        .into_iter()
        .flatten()
        {
            t.validate()?;
        }
        Ok(())
    }

    /// The head serif: its own, else the foot's.
    pub fn head(&self) -> Terminal {
        self.head.unwrap_or(self.foot)
    }
}

/// Rules that vary the pen by stroke role. Together with the pen, they make
/// up the "style" that passes from the designed glyphs to the rest of the
/// alphabet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeRules {
    #[serde(default)]
    pub terminal_default: Terminal,
    /// Multiplier for stem width relative to the pen width.
    pub stem_scale: f64,
    /// Hairline width as a fraction of the pen width.
    pub hairline_ratio: f64,
    /// How far round shapes overshoot guide lines, in font units.
    pub overshoot: f64,
    /// How much a stroke thins where it meets another or turns a corner,
    /// as a fraction of its width: 0 keeps joins at full weight.
    #[serde(default = "default_join_thinning")]
    pub join_thinning: f64,
    /// Where serifs go, by the kind of stroke end. None: only the strokes'
    /// own terminals (and `terminal_default`) decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serifs: Option<SerifRule>,
    /// How far round shapes overshoot each line, zone by zone. When it is
    /// left out (a font made before zones), every line uses `overshoot`. When
    /// it is present, each zone uses its own number or, if that is unset,
    /// `overshoot` at the usual optical ratio (see [`OvershootZones`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overshoot_zones: Option<OvershootZones>,
    /// Notch the inside corner where a branch leaves a stem (the shoulders
    /// of n, m, h, r; the crotches of k, v, w), sized to the pen, so that ink
    /// that spreads at small sizes or on soft paper does not fill the corner.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ink_traps: bool,
    /// Narrow a stroke where it runs close beside another, so that the white
    /// between them stays open. loveletter narrows only the crowded stretch
    /// and keeps the full width everywhere else. A heavy style needs this:
    /// its skeletons were drawn for a lighter pen.
    #[serde(default, skip_serializing_if = "is_false")]
    pub narrow_where_crowded: bool,
    /// How an apex is drawn: the sharp point where a stroke turns back on
    /// itself (the top of A and Л, the foot of V, the joints of M and N)
    /// or where the ends of two strokes meet at a sharp angle (the legs of a
    /// д drawn as two strokes). None: as the pen draws it (its join at a
    /// corner, the ends' own terminals where two strokes meet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apex: Option<Apex>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// How an apex is drawn (see [`StrokeRules::apex`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Apex {
    /// Rounded over by the pen's own tip: a disc as wide as the strokes.
    Round,
    /// Cut straight across at the point where the skeleton turns: level at a
    /// top or a foot, upright at a side. A flat-topped д or Л is then a
    /// setting, not a redrawn skeleton.
    Flat,
    /// Drawn out to a point: the outer edges are extended until they meet,
    /// however sharp the turn.
    Pointed,
}

/// How one glyph's apexes are drawn when the glyph does not follow its
/// style's rule (see [`crate::Glyph::apex`]). It is one of the style's kinds,
/// or the pen's own drawing even where the style sets a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GlyphApex {
    /// Rounded over, as [`Apex::Round`].
    Round,
    /// Cut level at the point, as [`Apex::Flat`].
    Flat,
    /// Drawn out to a point, as [`Apex::Pointed`].
    Pointed,
    /// As the pen draws it: its join at a corner, the ends' own terminals
    /// where two strokes meet, whatever the style's rule says.
    Pen,
}

impl GlyphApex {
    /// The apex that this glyph is drawn with: its own kind, or none for the
    /// pen's own drawing.
    pub fn apex(self) -> Option<Apex> {
        match self {
            GlyphApex::Round => Some(Apex::Round),
            GlyphApex::Flat => Some(Apex::Flat),
            GlyphApex::Pointed => Some(Apex::Pointed),
            GlyphApex::Pen => None,
        }
    }

    /// The word a person and the CLI use: `round`, `flat`, `pointed`, `pen`.
    pub fn word(self) -> &'static str {
        match self {
            GlyphApex::Round => "round",
            GlyphApex::Flat => "flat",
            GlyphApex::Pointed => "pointed",
            GlyphApex::Pen => "pen",
        }
    }
}

impl From<Apex> for GlyphApex {
    fn from(apex: Apex) -> Self {
        match apex {
            Apex::Round => GlyphApex::Round,
            Apex::Flat => GlyphApex::Flat,
            Apex::Pointed => GlyphApex::Pointed,
        }
    }
}

/// Overshoot per zone, in font units. An unset zone uses `overshoot` at its
/// usual ratio. Shipping faces overshoot more where the shape is bigger or
/// sits lower. Helvetica's o overshoots the x-height by 31 and the baseline
/// by 39, its O the cap height by 40 and the baseline by 43.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OvershootZones {
    /// Above the x-height (o, e, a's bowl): `overshoot` itself when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_height: Option<f64>,
    /// Below the baseline: `overshoot` × 1.25 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<f64>,
    /// Above the cap height (O, C, S): `overshoot` × 1.3 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_height: Option<f64>,
    /// Above the ascender: `overshoot` × 1.3 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ascender: Option<f64>,
    /// Below the descender: `overshoot` × 1.25 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descender: Option<f64>,
}

/// A line of the font that a round shape overshoots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    XHeight,
    Baseline,
    CapHeight,
    Ascender,
    Descender,
}

impl Zone {
    pub const ALL: [Zone; 5] = [
        Zone::XHeight,
        Zone::Baseline,
        Zone::CapHeight,
        Zone::Ascender,
        Zone::Descender,
    ];

    /// The zone's multiple of the single `overshoot` number, used when the
    /// zone is not set.
    pub fn ratio(self) -> f64 {
        match self {
            Zone::XHeight => 1.0,
            Zone::Baseline | Zone::Descender => 1.25,
            Zone::CapHeight | Zone::Ascender => 1.3,
        }
    }

    /// The zone's name as the rules' JSON spells it.
    pub fn key(self) -> &'static str {
        match self {
            Zone::XHeight => "x_height",
            Zone::Baseline => "baseline",
            Zone::CapHeight => "cap_height",
            Zone::Ascender => "ascender",
            Zone::Descender => "descender",
        }
    }

    /// The line's height in `metrics`.
    pub fn line(self, metrics: &super::Metrics) -> f64 {
        match self {
            Zone::XHeight => metrics.x_height,
            Zone::Baseline => 0.0,
            Zone::CapHeight => metrics.cap_height,
            Zone::Ascender => metrics.ascender,
            Zone::Descender => metrics.descender,
        }
    }
}

impl OvershootZones {
    pub fn get(&self, zone: Zone) -> Option<f64> {
        match zone {
            Zone::XHeight => self.x_height,
            Zone::Baseline => self.baseline,
            Zone::CapHeight => self.cap_height,
            Zone::Ascender => self.ascender,
            Zone::Descender => self.descender,
        }
    }

    pub fn set(&mut self, zone: Zone, value: Option<f64>) {
        let slot = match zone {
            Zone::XHeight => &mut self.x_height,
            Zone::Baseline => &mut self.baseline,
            Zone::CapHeight => &mut self.cap_height,
            Zone::Ascender => &mut self.ascender,
            Zone::Descender => &mut self.descender,
        };
        *slot = value;
    }
}

fn default_join_thinning() -> f64 {
    0.15
}

impl Default for StrokeRules {
    fn default() -> Self {
        StrokeRules {
            terminal_default: Terminal::Butt,
            stem_scale: 1.0,
            hairline_ratio: 1.0,
            overshoot: 10.0,
            join_thinning: default_join_thinning(),
            serifs: None,
            // One number for every line until someone asks for zones. A font
            // then keeps the drawing that it had, and an older build can open
            // it.
            overshoot_zones: None,
            ink_traps: false,
            narrow_where_crowded: false,
            apex: None,
        }
    }
}

impl StrokeRules {
    /// How far round shapes overshoot the line of `zone`: the zone's own
    /// number, else `overshoot` at the zone's ratio. For a font made before
    /// zones, `overshoot`.
    pub fn overshoot_at(&self, zone: Zone) -> f64 {
        match &self.overshoot_zones {
            None => self.overshoot,
            Some(z) => z.get(zone).unwrap_or(self.overshoot * zone.ratio()),
        }
    }

    /// The largest overshoot of any zone: how far past a line ink may reach
    /// and still count as standing on it.
    pub fn overshoot_most(&self) -> f64 {
        Zone::ALL
            .iter()
            .map(|z| self.overshoot_at(*z))
            .fold(self.overshoot, f64::max)
    }

    pub fn validate(&self) -> Result<()> {
        for (name, v) in [
            ("stem_scale", self.stem_scale),
            ("hairline_ratio", self.hairline_ratio),
        ] {
            if !(v.is_finite() && v > 0.0) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("stroke rule {name} must be greater than 0"),
                )
                .with_detail(name, v));
            }
        }
        if !(self.overshoot.is_finite() && self.overshoot >= 0.0) {
            return Err(Error::new(
                ErrorCode::Validation,
                "overshoot must be 0 or more",
            ));
        }
        if let Some(z) = &self.overshoot_zones {
            for zone in Zone::ALL {
                if let Some(v) = z.get(zone)
                    && !(v.is_finite() && v >= 0.0)
                {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("the {} overshoot must be 0 or more", zone.key()),
                    )
                    .with_detail(zone.key(), v));
                }
            }
        }
        self.terminal_default.validate()?;
        if !(self.join_thinning.is_finite() && (0.0..=0.9).contains(&self.join_thinning)) {
            return Err(Error::new(
                ErrorCode::Validation,
                "join_thinning must be between 0 and 0.9",
            )
            .with_detail("join_thinning", self.join_thinning));
        }
        if let Some(rule) = &self.serifs {
            rule.validate()?;
        }
        Ok(())
    }
}

/// The font-wide style: what derived glyphs are drawn with.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub pen: Pen,
    #[serde(default)]
    pub rules: StrokeRules,
}

impl Style {
    pub fn validate(&self) -> Result<()> {
        self.pen.validate()?;
        self.rules.validate()
    }
}
