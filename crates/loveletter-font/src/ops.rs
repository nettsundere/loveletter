//! Every change to a font is one `Op`. The CLI maps one subcommand to one
//! `Op`; the GUIs map one control to one `Op`. `apply` performs it and
//! returns the inverse, so undo is just another `apply`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::dependents::Following;
use crate::expand::expand_named;
use crate::model::{
    Anchor, AutoKerning, Axis, Classification, ColorLayer, Component, Contour, Font, FontInfo,
    Glyph, GlyphApex, GlyphStatus, HalfForm, LigatureKind, Master, Metrics, Pen, Reordering,
    Shaping, Stroke, Style, SvgPath, Target, Voice,
};
use crate::model::{glyph_not_found, joining_base, validate_advance, validate_glyph_name};
use crate::{Error, ErrorCode, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
// `RestoreGlyph` carries a whole `Glyph`, which is far larger than any other
// variant. The batches that hold thousands of ops (a join run, a rebuild) are
// made of `RestoreGlyph`s themselves. Boxing the glyph would only move the same
// bytes behind a pointer. Every place that builds or reads one would then pay for
// a box, and nothing would be saved.
#[allow(clippy::large_enum_variant)]
pub enum Op {
    /// Family and style names.
    SetInfo {
        info: FontInfo,
    },
    /// Vertical metrics and units per em.
    SetMetrics {
        metrics: Metrics,
    },
    /// The pen and stroke rules of the whole font. Derived glyphs follow them.
    SetStyle {
        style: Style,
    },
    /// The pen and stroke rules that one script follows instead of the font
    /// style (`cyrillic`, `latin`, …). Glyphs of that script without a pen
    /// of their own follow them. `None` returns the script to the font
    /// style.
    SetScriptStyle {
        script: String,
        #[serde(default)]
        style: Option<Style>,
    },
    /// Category, Vox class and tags.
    SetClassification {
        classification: Classification,
    },
    /// The free-text brief.
    SetBrief {
        brief: String,
    },
    /// The person's own phrases for the printed sample page, one line each
    /// (`print phrases --set`). An empty list returns the page to the
    /// built-in phrases (see `loveletter_font::sample_page`).
    SetSamplePhrases {
        #[serde(default)]
        phrases: Vec<String>,
    },
    /// What the font aims at in the weight of its ideographs: an even
    /// colour or one pen (`font weight-policy`, see
    /// `loveletter_font::weight_policy`).
    SetWeightPolicy {
        policy: crate::weight_policy::WeightPolicy,
    },
    /// What "done" means: distance to a reference, review tolerance and
    /// scripts. `None` clears it.
    SetTarget {
        #[serde(default)]
        target: Option<Target>,
    },
    /// Measure coverage against the person's own frequency list, saved with the
    /// font (`font coverage --save-frequency`); `None` goes back to the
    /// built-in order.
    SetFrequencyList {
        #[serde(default)]
        list: Option<crate::han_frequency::SavedFrequencyList>,
    },
    /// Set the axes of variation.
    SetAxes {
        axes: Vec<Axis>,
    },
    /// Add or replace a master by name.
    SetMaster {
        master: Master,
    },
    /// Remove a master.
    RemoveMaster {
        name: String,
    },
    /// Give every glyph the same advance (`Some`), with the drawing recentred, or let
    /// advances vary again (`None`).
    SetMonospace {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        advance: Option<f64>,
    },
    /// Add an empty glyph.
    AddGlyph {
        name: String,
        #[serde(default)]
        unicodes: Vec<char>,
        advance: f64,
    },
    /// Remove a glyph. The inverse restores it whole.
    DeleteGlyph {
        name: String,
    },
    /// Put a whole glyph back (used by undo, and by agents that hold a full glyph).
    RestoreGlyph {
        glyph: Glyph,
    },
    /// Move a glyph to a place in the display order, 0 first. Undoing a delete
    /// does this after it restores the glyph, so the glyph comes back where it
    /// stood rather than at the end.
    MoveGlyph {
        name: String,
        to: usize,
    },
    /// Replace the skeleton strokes. Promotes the glyph to `designed`.
    SetStrokes {
        glyph: String,
        strokes: Vec<Stroke>,
    },
    /// Turn the segment that ends at a handle into a curve, or back into a line.
    SetSegmentCurve {
        glyph: String,
        handle: String,
        curve: bool,
    },
    /// Set or clear the glyph's own pen. Clearing it makes the glyph
    /// follow the pen of its style again. Its status stays what it was, except for a
    /// placeholder that has strokes: that one is accepted (`derived`).
    SetGlyphPen {
        glyph: String,
        #[serde(default)]
        pen: Option<Pen>,
    },
    /// Set the fraction of its style's pen width that a glyph is drawn with while it
    /// follows that pen (see `Glyph::pen_scale`); `None` is the whole pen.
    /// When loveletter draws a style at another weight, it sets this fraction for
    /// the glyphs whose counters cannot take the whole gain in weight.
    SetPenScale {
        glyph: String,
        #[serde(default)]
        scale: Option<f64>,
        /// The scale is the most that the glyph may be drawn at (see
        /// `Glyph::pen_scale_at_most`). False clears that mark, and a
        /// history from before the field reads as false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        at_most: bool,
    },
    /// Set how the apexes of one glyph are drawn (see `Glyph::apex`): a kind of
    /// its own, or the pen's, whatever the rule of its style sets. `None`
    /// follows the rule of the style again.
    SetGlyphApex {
        glyph: String,
        #[serde(default)]
        apex: Option<GlyphApex>,
    },
    /// Set whether a letter joins the next one in a joined font: `Some(true)`
    /// joins, `Some(false)` stands apart, and with `None` the shape of the letter
    /// decides.
    SetGlyphJoins {
        glyph: String,
        #[serde(default)]
        joins: Option<bool>,
    },
    SetAdvance {
        glyph: String,
        advance: f64,
    },
    /// Scale the glyph's drawing by `scale_x` across and `scale_y` up, about
    /// `about`: its strokes, its parts, its anchors and the places of its
    /// shapes and marks (a mark keeps its size, as the pen keeps its width).
    /// Both sidebearings stay: the advance changes by as much as the width of
    /// the ink. A style that draws the glyph from the same skeleton scales its
    /// own drawing and keeps its own sidebearings.
    TransformGlyph {
        glyph: String,
        #[serde(default = "one")]
        scale_x: f64,
        #[serde(default = "one")]
        scale_y: f64,
        #[serde(default)]
        about: crate::glyph_transform::TransformOrigin,
    },
    /// Set the white space on either side of the ink. The drawing slides, and the
    /// advance changes to match. A side left out keeps its current value.
    SetSidebearings {
        glyph: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        right: Option<f64>,
    },
    SetUnicodes {
        glyph: String,
        unicodes: Vec<char>,
    },
    SetAnchors {
        glyph: String,
        anchors: Vec<Anchor>,
    },
    /// Make the glyph a ligature of `components` (in order), or an ordinary
    /// glyph again with an empty list. `kind` chooses `liga` or `calt`.
    SetLigature {
        glyph: String,
        components: Vec<String>,
        #[serde(default)]
        kind: LigatureKind,
    },
    /// Build the glyph from other glyphs (radicals, for CJK), each placed
    /// with an affine transform, on top of any strokes of its own.
    SetComponents {
        glyph: String,
        components: Vec<Component>,
    },
    /// Build a glyph from the strokes of another letter with mechanical
    /// tweaks (mirror, open/close a bowl, add a bar, lengthen a tail). When the
    /// font does not have the glyph, it is added with the advance of the source.
    /// An existing glyph keeps its code points and advance and gets the
    /// new strokes. One undo step.
    ComposeFromLetter {
        glyph: String,
        from: String,
        tweaks: crate::compose_from_letter::ComposeTweaks,
    },
    /// Compose a Han character from its structure, an ideographic
    /// description sequence (`⿰氵每` for 海). Its parts are laid out for
    /// the glyph's em and pen and placed as live components. The glyph keeps the
    /// sequence, so the character is composed again whenever a part
    /// changes. `None` forgets the structure and leaves the drawing as it
    /// is, to be edited by hand from then on.
    SetStructure {
        glyph: String,
        #[serde(default)]
        structure: Option<String>,
    },
    /// Record the version of the layout rule that a composed character is
    /// laid out by (`layout_engine` in `glyph show`), without laying it out or
    /// drawing it again. Composing a character whose parts stay where they
    /// are records this rule's version this way, and undo puts the older
    /// version back the same way.
    SetLayoutEngine {
        glyph: String,
        layout_engine: u32,
    },
    /// Say which position form of another glyph this one is (氵 is the
    /// `left` form of 水). Composition uses it for that slot instead of
    /// squeezing the base. `None` makes it the form of no glyph.
    SetPositionForm {
        glyph: String,
        #[serde(default)]
        form: Option<crate::model::PositionForm>,
    },
    /// Replace the shapes in a glyph that are drawn exactly from their numbers
    /// (circles, drops, flames). Empty clears them. A mark is a glyph of shapes that
    /// other glyphs place as a component. Changing its shapes therefore redraws every
    /// glyph that places it, in the same change.
    SetShapes {
        glyph: String,
        shapes: Vec<crate::model::Shape>,
    },
    /// Which of the four contextual forms of a joining letter this glyph is
    /// (Arabic and its relatives): the sides on which its shape carries the join.
    /// `None` makes it an ordinary glyph again.
    SetShaping {
        glyph: String,
        #[serde(default)]
        shaping: Option<Shaping>,
    },
    /// Which form of a reordered cluster this glyph is (Devanagari and its
    /// relatives): a conjunct of consonants, a reduced form in a position, or
    /// the reph. `None` makes it an ordinary glyph again.
    SetReordering {
        glyph: String,
        #[serde(default)]
        reordering: Option<Reordering>,
    },
    /// Make the glyph an alternate of another under a feature (`salt`,
    /// `ss01`–`ss20`, `swsh`, `init`, `fina`, `case`), or an ordinary glyph
    /// again with `None`.
    SetAlternate {
        glyph: String,
        #[serde(default)]
        alternate: Option<crate::model::Alternate>,
    },
    /// Name a stylistic set for the menus of the apps that use the font
    /// ("Swash capitals" for `ss01`); `None` takes the name away.
    SetFeatureName {
        feature: crate::model::AlternateFeature,
        #[serde(default)]
        name: Option<String>,
    },
    /// Set the font vertically too, or stop doing so (`font vertical on|off`).
    /// While it is on, the built font carries vertical metrics. The vertical forms
    /// arrive as the glyphs of the same batch (see `loveletter_font::vertical`).
    SetVertical {
        on: bool,
    },
    /// The proportional advance of a glyph, on a line and down a column
    /// (`font proportional on`, see `loveletter_font::proportional`); `None`
    /// removes it.
    SetProportional {
        glyph: String,
        #[serde(default)]
        advance: Option<crate::proportional::ProportionalAdvance>,
    },
    /// Kern the glyph `lower` under `upper` in a column (`kern auto
    /// --vertical`, `kern set --vertical`, see
    /// `loveletter_font::vertical_kerning`); `None` removes the kern.
    /// `by_hand` marks the pair as set on purpose, so the measure keeps it;
    /// false removes the mark.
    SetVerticalKern {
        upper: String,
        lower: String,
        #[serde(default)]
        value: Option<f64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_hand: bool,
    },
    /// Freeze the outline: it becomes the source, and the strokes no longer drive it.
    Bake {
        glyph: String,
    },
    /// Let strokes drive the outline again (re-expands; hand edits are lost, undo restores them).
    Unbake {
        glyph: String,
    },
    /// Recover strokes from the baked outline and let them drive it again.
    /// The pen learns from the example instead of copying it. One step; undo
    /// brings the outline back.
    ExtractStrokes {
        glyph: String,
    },
    /// Accept a placeholder into the font: the skeleton stays, the pen becomes the
    /// pen of the font style, and the glyph follows the style from now on.
    DeriveGlyph {
        glyph: String,
    },
    /// Several ops as one change: all apply or none, one history entry.
    Batch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        ops: Vec<Op>,
    },
    /// Replace the outline of a baked glyph.
    SetOutline {
        glyph: String,
        outline: Vec<Contour>,
    },
    /// Replace the glyph's outline overrides: the moves of single points of
    /// its drawn outline that are applied after every drawing (`glyph
    /// override add`). Empty takes them all away. The glyph is drawn again
    /// with them.
    SetOverrides {
        glyph: String,
        overrides: Vec<crate::model::OutlineOverride>,
    },
    /// Replace the glyph's colour layers (painted over its outline). Empty
    /// makes it monochrome again.
    SetLayers {
        glyph: String,
        layers: Vec<ColorLayer>,
    },
    /// Set or clear the reference image shown behind the glyph for tracing.
    SetBackground {
        glyph: String,
        background: Option<String>,
    },
    /// Set or clear the reference outline (an SVG from another font) drawn
    /// under the glyph's own drawing for tracing.
    SetForeground {
        glyph: String,
        foreground: Option<String>,
    },
    /// The interface that joined letters meet at; `None` measures it on the font.
    SetJoinStyle {
        style: Option<crate::cursive::JoinStyle>,
    },
    /// The alternate entry forms of joined letters, and for each form the letters
    /// before it that select it.
    SetJoinAlternates {
        alternates: std::collections::BTreeMap<String, Vec<String>>,
    },
    /// The version of the join engine that drew the joined forms (see
    /// `loveletter_font::cursive::JOIN_ENGINE`): `font join on` records
    /// its own, and `font join off` clears it (0).
    SetJoinEngine {
        #[serde(default)]
        engine: u32,
    },
    /// The version of the drawing engine that last drew every glyph as
    /// a whole (see `loveletter_font::expand::DRAW_ENGINE`). A new font and
    /// a rebuild record the version that they used.
    SetDrawEngine {
        #[serde(default)]
        engine: u32,
    },
    /// Mark a pair of joined letters good or bad by eye; `None` removes the
    /// mark.
    SetJoinMark {
        left: String,
        right: String,
        #[serde(default)]
        mark: Option<crate::join_marks::JoinMark>,
    },
    /// The weights of the join measure, fitted to the marks; `None` goes back to
    /// the default weights of the measure.
    SetJoinWeights {
        #[serde(default)]
        weights: Option<crate::join_marks::JoinWeights>,
    },
    /// Who kerned a pair by hand (see `kern_marks`); `None` removes the
    /// mark.
    SetKernMark {
        left: String,
        right: String,
        #[serde(default)]
        mark: Option<crate::kern_marks::KernMark>,
    },
    /// Mark a reference font good or bad for `kern reference`; `None` removes
    /// the mark.
    SetReferenceMark {
        font: String,
        #[serde(default)]
        mark: Option<crate::kern_reference::ReferenceMark>,
    },
    /// Lengthen the exit reach of a letter (a join parameter that `font join connect`
    /// sets), kept apart from the letter's shape; `None` removes it.
    SetExitReach {
        glyph: String,
        #[serde(default)]
        reach: Option<f64>,
    },
    /// Natural variation: each lowercase letter carries variants drawn from
    /// its own skeleton, which take turns by position (`font variants on`); `None`
    /// removes every variant.
    SetNaturalVariation {
        #[serde(default)]
        variation: Option<crate::natural_variation::NaturalVariation>,
    },
    /// Set or clear the kerning voice (`kern voice set`): how much of the pull that
    /// the measure finds is kerned in this font. `None` goes back to the measure's
    /// own values.
    SetVoice {
        voice: Option<Voice>,
    },
    /// Make kerning follow the font's shapes, the way that this run of `kern auto`
    /// over the whole font kerned it. With `None`, kerning stops following the
    /// shapes, and the table then stays as it is.
    SetAutoKerning {
        run: Option<AutoKerning>,
    },
    /// Remember the rule that `font space` used to space the whole font, or with
    /// `None` forget it. A rebuild then copies the sidebearings as they
    /// were set, instead of spacing the redrawn letters again.
    SetSpacing {
        run: Option<crate::model::SpacingRun>,
    },
    /// Set a kerning pair; `None` removes it. `by_hand` marks a value that a
    /// person or an agent chose, and `kern auto` keeps such a value. Removing a pair
    /// clears the mark.
    SetKern {
        left: String,
        right: String,
        #[serde(default)]
        value: Option<f64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_hand: bool,
    },
    /// Set the members of a group; an empty list removes the group.
    SetGroup {
        name: String,
        members: Vec<String>,
    },
    /// Write, change or (with no note) delete the note with this id. A note is
    /// text that a person or an agent attached to the font to steer the next change.
    SetNote {
        id: u64,
        #[serde(default)]
        note: Option<crate::model::Note>,
    },
    /// Add a style to the family that the font heads (`font add-style`). Its
    /// source and instance join the designspace, with the axes that it brings,
    /// and its files are already written. The op is recorded in the history of the
    /// first style, so undo takes the style out again. The font itself is not
    /// changed; its store carries out the change.
    AddStyle {
        style: crate::family::StyleInFamily,
    },
    /// Take a style out of the family that the font heads (`font remove-style`).
    /// Its source and instance leave the designspace, together with the axes on which
    /// no other style places a source. Its files stay in the history folder of the
    /// family. The op is recorded in the history of the first style, so undo puts
    /// the style back. The font itself is not changed; its store carries out the
    /// change.
    RemoveStyle {
        style: crate::family::StyleInFamily,
    },
    /// Put a removed style back in the family. Undoing
    /// [`Op::RemoveStyle`] does this.
    RestoreStyle {
        style: crate::family::StyleInFamily,
    },
}

/// The position that a joining letter takes in a run, in the words that a designer
/// uses, from the feature tag that the form ships in.
fn position_in_words(form: Shaping) -> &'static str {
    match form.feature() {
        "init" => "initial",
        "medi" => "medial",
        "fina" => "final",
        _ => "isolated",
    }
}

/// Which form of a cluster a reordering glyph is, in the words that a designer
/// uses: the conjunct of its consonants, a reduced form of its letter in a
/// position, or the reph of its letter.
fn reordering_in_words(glyph: &str, reordering: &Reordering) -> String {
    let letter = joining_base(glyph).unwrap_or(glyph);
    if !reordering.conjunct_of.is_empty() {
        return format!(
            "{glyph} is the conjunct of {}",
            reordering.conjunct_of.join(" ")
        );
    }
    if reordering.reph {
        return format!("{glyph} is the reph of {letter}");
    }
    let position = match reordering.half_form {
        Some(HalfForm::Half) => "half",
        Some(HalfForm::Below) => "below-base",
        Some(HalfForm::Above) => "above-base",
        Some(HalfForm::Post) => "post-base",
        Some(HalfForm::Pre) => "pre-base",
        None => return format!("{glyph} is a form of {letter}"),
    };
    format!("{glyph} is the {position} form of {letter}")
}

impl Op {
    /// One line in the user's words, for history and toasts.
    pub fn summary(&self) -> String {
        match self {
            Op::SetInfo { info } => {
                if info.copyright.is_some()
                    || info.license.is_some()
                    || info.license_url.is_some()
                    || info.version.is_some()
                    || info.designer.is_some()
                    || info.designer_url.is_some()
                    || info.manufacturer.is_some()
                    || info.manufacturer_url.is_some()
                {
                    format!("set {} {} and its licensing", info.family, info.style_name)
                } else {
                    format!("rename to {} {}", info.family, info.style_name)
                }
            }
            Op::SetMetrics { .. } => "set metrics".into(),
            Op::SetStyle { .. } => "set font style".into(),
            Op::SetScriptStyle {
                script,
                style: Some(_),
            } => format!("set {script} style"),
            Op::SetScriptStyle {
                script,
                style: None,
            } => format!("clear {script} style"),
            Op::SetClassification { classification } => {
                format!("classify as {:?}", classification.category).to_lowercase()
            }
            Op::SetBrief { .. } => "edit brief".into(),
            Op::SetSamplePhrases { phrases } if phrases.is_empty() => {
                "use the built-in sample phrases".into()
            }
            Op::SetSamplePhrases { phrases } => match phrases.len() {
                1 => "set 1 sample phrase".into(),
                n => format!("set {n} sample phrases"),
            },
            Op::SetWeightPolicy {
                policy: crate::weight_policy::WeightPolicy::OnePen,
            } => "draw every ideograph with one pen".into(),
            Op::SetWeightPolicy {
                policy: crate::weight_policy::WeightPolicy::EvenColour,
            } => "aim at an even colour for the ideographs".into(),
            Op::SetTarget { target: Some(_) } => "set target".into(),
            Op::SetTarget { target: None } => "clear target".into(),
            Op::SetFrequencyList { list: Some(l) } => format!(
                "use the frequency list {} ({} characters)",
                l.name,
                l.characters.chars().count()
            ),
            Op::SetFrequencyList { list: None } => "clear the frequency list".into(),
            Op::SetAxes { axes } => format!("set {} axes", axes.len()),
            Op::SetMaster { master } => format!("set master {}", master.name),
            Op::RemoveMaster { name } => format!("remove master {name}"),
            Op::SetMonospace {
                advance: Some(width),
            } => format!("make monospace at {width}"),
            Op::SetMonospace { advance: None } => "make proportional".into(),
            Op::AddGlyph { name, .. } => format!("add glyph {name}"),
            Op::DeleteGlyph { name } => format!("delete glyph {name}"),
            Op::RestoreGlyph { glyph } => format!("restore glyph {}", glyph.name),
            Op::MoveGlyph { name, to } => format!("move glyph {name} to place {to}"),
            Op::SetStrokes { glyph, .. } => format!("edit strokes of {glyph}"),
            Op::SetSegmentCurve {
                glyph,
                handle,
                curve: true,
            } => format!("curve {handle} of {glyph}"),
            Op::SetSegmentCurve {
                glyph,
                handle,
                curve: false,
            } => format!("straighten {handle} of {glyph}"),
            Op::SetGlyphPen {
                glyph,
                pen: Some(_),
            } => format!("set pen of {glyph}"),
            Op::SetGlyphPen { glyph, pen: None } => format!("clear pen of {glyph}"),
            Op::SetPenScale { glyph, .. } => format!("set pen scale of {glyph}"),
            Op::SetGlyphApex {
                glyph,
                apex: Some(apex),
            } => format!("draw the apexes of {glyph} {}", apex.word()),
            Op::SetGlyphApex { glyph, apex: None } => {
                format!("draw the apexes of {glyph} as its style does")
            }
            Op::SetGlyphJoins { glyph, joins } => match joins {
                Some(true) => format!("join {glyph} to the next letter"),
                Some(false) => format!("set {glyph} apart"),
                None => format!("let {glyph}'s shape decide whether it joins"),
            },
            Op::SetAdvance { glyph, advance } => format!("set advance of {glyph} to {advance}"),
            Op::SetSidebearings { glyph, .. } => format!("space {glyph}"),
            Op::TransformGlyph {
                glyph,
                scale_x,
                scale_y,
                ..
            } => match (*scale_x == 1.0, *scale_y == 1.0) {
                (false, true) => format!("scale {glyph} across by {scale_x}"),
                (true, false) => format!("scale {glyph} up by {scale_y}"),
                _ => format!("scale {glyph} by {scale_x} across and {scale_y} up"),
            },
            Op::SetUnicodes { glyph, .. } => format!("set unicodes of {glyph}"),
            Op::SetAnchors { glyph, .. } => format!("set anchors of {glyph}"),
            Op::SetLigature {
                glyph,
                components,
                kind: _,
            } if components.is_empty() => {
                format!("{glyph} is no ligature")
            }
            Op::SetLigature {
                glyph,
                components,
                kind: _,
            } => {
                format!("{glyph} is the ligature of {}", components.join(" "))
            }
            Op::SetStructure {
                glyph,
                structure: Some(structure),
            } => format!("compose {glyph} from {structure}"),
            Op::SetStructure {
                glyph,
                structure: None,
            } => format!("{glyph} is drawn by hand, not composed"),
            Op::SetLayoutEngine {
                glyph,
                layout_engine,
            } => format!("{glyph} is laid out by layout rule {layout_engine}"),
            Op::SetPositionForm {
                glyph,
                form: Some(form),
            } => format!(
                "{glyph} is the {} form of {}",
                form.position.name(),
                form.of
            ),
            Op::SetPositionForm { glyph, form: None } => format!("{glyph} is no glyph's form"),
            Op::SetComponents { glyph, components } if components.is_empty() => {
                format!("{glyph} is built from no components")
            }
            Op::SetComponents { glyph, components } => {
                format!(
                    "{glyph} is built from {}",
                    components
                        .iter()
                        .map(|c| match crate::model::mark_of_glyph(&c.base) {
                            Some(mark) => format!("mark {mark}"),
                            None => c.base.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            }
            Op::ComposeFromLetter { glyph, from, .. } => {
                format!("compose {glyph} from {from}")
            }
            Op::SetShapes { glyph, shapes } if shapes.is_empty() => {
                format!("clear the shapes of {glyph}")
            }
            Op::SetShapes { glyph, shapes } => match crate::model::mark_of_glyph(glyph) {
                Some(mark) => format!("set mark {mark}"),
                None => format!(
                    "{glyph} draws {}",
                    shapes
                        .iter()
                        .map(|s| s.kind())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            },
            Op::SetShaping {
                glyph,
                shaping: Some(form),
            } => format!("{glyph} is its {} form", position_in_words(*form)),
            Op::SetShaping {
                glyph,
                shaping: None,
            } => {
                format!("{glyph} is not a joining form")
            }
            Op::SetReordering {
                glyph,
                reordering: Some(form),
            } => reordering_in_words(glyph, form),
            Op::SetReordering {
                glyph,
                reordering: None,
            } => {
                format!("{glyph} takes no part in reordering")
            }
            Op::SetAlternate {
                glyph,
                alternate: Some(a),
            } => format!("{glyph} is the {} alternate of {}", a.feature, a.of),
            Op::SetAlternate {
                glyph,
                alternate: None,
            } => format!("{glyph} is no alternate"),
            Op::SetFeatureName {
                feature,
                name: Some(name),
            } => format!("name {feature} \"{name}\""),
            Op::SetFeatureName {
                feature,
                name: None,
            } => format!("clear the name of {feature}"),
            Op::SetVertical { on: true } => "vertical text on".into(),
            Op::SetVertical { on: false } => "vertical text off".into(),
            Op::SetProportional {
                glyph,
                advance: Some(a),
            } => format!("{glyph} sets proportionally at {}", a.advance),
            Op::SetProportional {
                glyph,
                advance: None,
            } => format!("{glyph} sets on the em only"),
            Op::SetVerticalKern {
                upper,
                lower,
                value: Some(v),
                ..
            } => format!("kern {upper} over {lower} = {v}"),
            Op::SetVerticalKern {
                upper,
                lower,
                value: None,
                ..
            } => format!("unkern {upper} over {lower}"),
            Op::Bake { glyph } => format!("bake {glyph}"),
            Op::Unbake { glyph } => format!("unbake {glyph}"),
            Op::ExtractStrokes { glyph } => format!("extract strokes {glyph}"),
            Op::DeriveGlyph { glyph } => format!("derive glyph {glyph}"),
            Op::Batch {
                label: Some(label), ..
            } => label.clone(),
            Op::Batch { label: None, ops } => match ops.len() {
                1 => ops[0].summary(),
                n => format!("{n} changes"),
            },
            Op::SetOutline { glyph, .. } => format!("edit outline of {glyph}"),
            Op::SetOverrides { glyph, overrides } if overrides.is_empty() => {
                format!("clear the overrides of {glyph}")
            }
            Op::SetOverrides { glyph, .. } => format!("set the overrides of {glyph}"),
            Op::SetLayers { glyph, layers } if layers.is_empty() => {
                format!("clear colour of {glyph}")
            }
            Op::SetLayers { glyph, layers } => {
                format!(
                    "set {} colour layer{} of {glyph}",
                    layers.len(),
                    if layers.len() == 1 { "" } else { "s" }
                )
            }
            Op::SetBackground {
                glyph,
                background: None,
            } => {
                format!("clear background of {glyph}")
            }
            Op::SetBackground {
                glyph,
                background: Some(_),
            } => {
                format!("set background of {glyph}")
            }
            Op::SetForeground {
                glyph,
                foreground: None,
            } => {
                format!("clear foreground of {glyph}")
            }
            Op::SetForeground {
                glyph,
                foreground: Some(_),
            } => {
                format!("set foreground of {glyph}")
            }
            Op::SetJoinStyle { style: Some(_) } => "set join style".into(),
            Op::SetJoinStyle { style: None } => "clear join style".into(),
            Op::SetJoinAlternates { .. } => "set join alternates".into(),
            Op::SetJoinEngine { engine: 0 } => "forget which join engine drew the forms".into(),
            Op::SetJoinEngine { engine } => format!("joined forms drawn by join engine {engine}"),
            Op::SetDrawEngine { engine } => format!("every glyph drawn by drawing engine {engine}"),
            Op::SetJoinMark {
                left,
                right,
                mark: Some(m),
            } => format!(
                "mark join {left} {right} {}",
                match m.verdict {
                    crate::join_marks::JoinVerdict::Good => "good",
                    crate::join_marks::JoinVerdict::Bad => "bad",
                }
            ),
            Op::SetJoinMark {
                left,
                right,
                mark: None,
            } => format!("unmark join {left} {right}"),
            Op::SetJoinWeights { weights: Some(_) } => "learn joins from marks".into(),
            Op::SetJoinWeights { weights: None } => "forget learned join weights".into(),
            Op::SetReferenceMark {
                font,
                mark: Some(m),
            } => format!(
                "mark reference {font} {}",
                match m.verdict {
                    crate::kern_reference::ReferenceVerdict::Good => "good",
                    crate::kern_reference::ReferenceVerdict::Bad => "bad",
                }
            ),
            Op::SetReferenceMark { font, mark: None } => format!("unmark reference {font}"),
            Op::SetKernMark {
                left,
                right,
                mark: Some(m),
            } if !m.taught_by.is_empty() => format!("mark kern {left} {right} good"),
            Op::SetKernMark {
                left,
                right,
                mark: Some(m),
            } => format!("kerned {left} {right} by {}", m.actor),
            Op::SetKernMark {
                left,
                right,
                mark: None,
            } => format!("unmark kern {left} {right}"),
            Op::SetExitReach {
                glyph,
                reach: Some(r),
            } => format!("lengthen exit reach of {glyph} to {r}"),
            Op::SetExitReach { glyph, reach: None } => {
                format!("clear exit reach of {glyph}")
            }
            Op::SetNaturalVariation { variation: Some(_) } => "vary letters naturally".into(),
            Op::SetNaturalVariation { variation: None } => "stop varying letters".into(),
            Op::SetVoice { voice: Some(_) } => "set kerning voice".into(),
            Op::SetVoice { voice: None } => "clear kerning voice".into(),
            Op::SetAutoKerning { run: Some(_) } => "kerning follows the shapes".into(),
            Op::SetAutoKerning { run: None } => "kerning stops following the shapes".into(),
            Op::SetSpacing { run: Some(run) } => {
                format!("spaced as a whole at tightness {}", run.tightness)
            }
            Op::SetSpacing { run: None } => "forget how the font was spaced".into(),
            Op::SetKern {
                left,
                right,
                value: Some(v),
                ..
            } => format!("kern {left} {right} = {v}"),
            Op::SetKern {
                left,
                right,
                value: None,
                ..
            } => format!("remove kern {left} {right}"),
            Op::SetGroup { name, members } if members.is_empty() => format!("remove group {name}"),
            Op::SetGroup { name, .. } => format!("set group {name}"),
            Op::SetNote { id, note: None } => format!("delete note {id}"),
            Op::SetNote {
                id,
                note: Some(note),
            } => match note.status {
                crate::model::NoteStatus::Resolved => format!("resolve note {id}"),
                crate::model::NoteStatus::Open => {
                    format!("note {id}: {}", crate::notes::short(&note.text))
                }
            },
            Op::AddStyle { style } => format!("add style {}", style.style),
            Op::RemoveStyle { style } => format!("remove style {}", style.style),
            Op::RestoreStyle { style } => format!("restore style {}", style.style),
        }
    }
}

/// Add to `names` every glyph that `ops` put back, at any depth of batches.
fn note_put_back(ops: &[Op], names: &mut std::collections::BTreeSet<String>) {
    for op in ops {
        match op {
            Op::RestoreGlyph { glyph } => {
                names.insert(glyph.name.clone());
            }
            Op::Batch { ops, .. } => note_put_back(ops, names),
            _ => {}
        }
    }
}

/// A scale that leaves its axis as it is.
fn one() -> f64 {
    1.0
}

/// What a surface gets back from applying an `Op`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    /// The font changed; these glyphs were affected (may be empty for font-level changes).
    Changed { glyphs: Vec<String> },
    /// A glyph after the change.
    Glyph { glyph: Box<Glyph> },
}

/// Apply `op` to `font`. Returns the reply and the op that undoes it.
/// Validation happens before any change, so a failed apply leaves `font` untouched.
/// Composed ligatures follow their letters as part of the same change.
/// A change that deletes a glyph that others are still built on is refused, as
/// `glyph delete` refuses it (see [`crate::dependents::delete_op`]).
pub fn apply(font: &mut Font, op: &Op) -> Result<(Reply, Op)> {
    apply_in(font, op, &mut Following::default())
}

/// [`apply`], with the index of which glyph is drawn on which kept in `following`
/// across ops. It serves ops that are applied one after another outside a batch
/// (a rebuild that replays an entry step by step), so the font is read once, not
/// once per op.
pub(crate) fn apply_in(font: &mut Font, op: &Op, following: &mut Following) -> Result<(Reply, Op)> {
    let (reply, inverse) = apply_following(font, op, following)?;
    if let Err(e) = crate::dependents::refuse_left_built_on(font, op) {
        put_back_following(font, &inverse)?;
        following.refresh_all();
        return Err(e);
    }
    Ok((reply, inverse))
}

/// [`apply`] for `inverse`, an op that [`apply`] returned, which steps `font` back
/// to what it was (undo). The glyphs that it puts back come back as recorded. A
/// letter that is put back therefore marks no ligature as left behind, whatever
/// order the batch uses (the ligature's own restore carries its mark). Undo also
/// brings the files back to what they were.
pub(crate) fn put_back(font: &mut Font, inverse: &Op) -> Result<(Reply, Op)> {
    let (reply, redo) = put_back_following(font, inverse)?;
    if let Err(e) = crate::dependents::refuse_left_built_on(font, inverse) {
        put_back_following(font, &redo)?;
        return Err(e);
    }
    Ok((reply, redo))
}

fn put_back_following(font: &mut Font, inverse: &Op) -> Result<(Reply, Op)> {
    let mut following = Following::default();
    following.puts_back = true;
    apply_following(font, inverse, &mut following)
}

/// [`apply`], with the glyphs that are built on the changed ones looked up in the
/// index of `following`. A batch keeps one index for all its ops, and each op
/// reports to it what it touched. Following a change therefore reads only the
/// glyphs that the change reaches, not every glyph of the font (see
/// [`crate::dependents`]).
pub(crate) fn apply_following(
    font: &mut Font,
    op: &Op,
    following: &mut Following,
) -> Result<(Reply, Op)> {
    let (hand_edited, composed_by_hand, terminal, letter_before, form_before) = STAGE_BEFORE
        .tallied(|| {
            (
                crate::compose::hand_edited(font, op),
                crate::han_compose::hand_edited(font, op),
                crate::terminal::before(font, op),
                crate::compose::letter_before(font, op, following),
                crate::cursive::hand_form_before(font, op, following),
            )
        });
    // The strokes that the op may reshape, for the overrides anchored to them.
    let anchored = crate::outline_overrides::before_change(font, op);
    // In a run that defers the follows, a glyph that this op names is brought
    // up to date first. It is drawn again where a part of it moved earlier in
    // the run, and laid out again where it is composed from such a part, as it
    // would have been after that op. The op then reads and writes the same glyph
    // that it would have without the deferral.
    // Each glyph that is brought up to date is kept as it was, so that the
    // op's inverse puts it back too.
    // A glyph that an undo or a redo puts back is set whole, as recorded, so
    // it is not brought up to date first. A redo puts parts back before the
    // characters built on them: laying each character out from its new parts
    // only to replace it took 5 to 50 ms a character.
    let mut settled: Vec<Glyph> = Vec::new();
    if !matches!(op, Op::Batch { .. })
        && !(following.puts_back && matches!(op, Op::RestoreGlyph { .. }))
        && (following.deferred_users.is_some() || following.deferred_han.is_some())
    {
        for name in crate::dependents::glyphs_of(op) {
            settled.extend(settle_before(font, following, name));
        }
    }
    // Whether a joined font was joined tuned, for the change that decides
    // its joins again.
    let tuned = crate::cursive::tuned_before(font, op, following);
    let applied = STAGE_APPLY.tallied(|| apply_one(font, op, following));
    let (reply, inverse) = match applied {
        Ok(applied) => applied,
        Err(e) => {
            let names: Vec<String> = settled.iter().map(|g| g.name.clone()).collect();
            for was in settled.into_iter().rev() {
                font.insert_glyph(was);
            }
            following.refresh(font, names.iter().map(String::as_str));
            return Err(e);
        }
    };
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    if following.puts_back
        && let Op::RestoreGlyph { glyph } = op
    {
        if glyph.outline.is_empty() {
            following.kept_as_recorded.remove(&glyph.name);
        } else {
            following.kept_as_recorded.insert(glyph.name.clone());
        }
    }
    // A character that took only the layout version was not drawn again, so
    // nothing that is drawn from it moves. One that was just laid out again
    // because its part moved earlier in the run did move, so its follows run.
    if settled.is_empty() && only_versions(op, &inverse) {
        let inverse = without_unanchored(font, anchored, following, inverse);
        return Ok((reply, inverse));
    }
    // A joined form that a person edits by hand belongs to that person from then on.
    // So does a ligature of letters, which stays in step with its letters as they
    // stand.
    let inverse = crate::cursive::mark_hand_form(font, op, form_before, inverse);
    let (reply, inverse) =
        crate::compose::mark_hand_ligature(font, letter_before, following, reply, inverse);
    let (reply, inverse) = STAGE_LETTERS.tallied(|| {
        crate::compose::follow_letters(font, op, hand_edited, reply, inverse, following)
    })?;
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    // A character that is composed from its structure is laid out again when a
    // part, its pen or its em changes. A hand edit makes it the person's own.
    let (reply, inverse) = STAGE_HAN.tallied(|| {
        crate::han_compose::follow(font, op, composed_by_hand, reply, inverse, following)
    })?;
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    // Terminal symbols follow the cell, the line and the pen.
    let (reply, inverse) = STAGE_TERMINAL
        .tallied(|| crate::terminal::follow_font(font, op, terminal, reply, inverse))?;
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    // In a joined font, a letter that can now join gets its forms.
    let (reply, inverse) = STAGE_NEW_LETTERS
        .tallied(|| crate::cursive::follow_new_letters(font, op, reply, inverse, following))?;
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    // Each op of a batch was already followed when it was applied.
    if matches!(op, Op::Batch { .. }) {
        return Ok((reply, inverse));
    }
    let reply = STAGE_USERS.tallied(|| redraw_users(font, reply, following));
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    // A vertical form is its glyph, placed under a transform that is measured on the
    // glyph. The form is placed again from the glyph as it now stands.
    let reply = STAGE_VERTICAL.tallied(|| crate::vertical::follow(font, op, reply));
    STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
    // In a batch that only accepts drawings, the joined forms and the variants
    // of what the ops drew wait, and are drawn together (see
    // `follow_drawings_together`). The batch notes what each op drew.
    let (reply, inverse) = if following.deferred_drawings.is_some() {
        (reply, inverse)
    } else {
        // A joined form uses the strokes of its letter, so it is drawn again with them.
        let (reply, inverse) = STAGE_FORMS
            .tallied(|| crate::cursive::follow_forms(font, op, reply, inverse, tuned, following));
        STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
        // A letter's variants are drawn from it, and from its joined forms.
        let reply =
            STAGE_VARIANTS.tallied(|| crate::natural_variation::follow(font, op, reply, following));
        STAGE_TOUCHED.tallied(|| following.touched(font, op, &reply, &inverse));
        (reply, inverse)
    };
    draw_what_is_owed(font, following)?;
    let inverse = without_unanchored(font, anchored, following, inverse);
    Ok((reply, with_settled_put_back(inverse, settled)))
}

/// An outline override goes with its stroke: once a change and everything
/// that follows it have applied, the overrides whose stroke it reshaped are
/// taken away (see [`crate::outline_overrides::drop_unanchored`]). Their
/// restores come last in `inverse`, after the restores of the follows, so
/// the undo puts them back once the strokes are back.
fn without_unanchored(
    font: &mut Font,
    anchored: Option<crate::outline_overrides::Anchored>,
    following: &mut Following,
    inverse: Op,
) -> Op {
    let restores = crate::outline_overrides::drop_unanchored(font, anchored, following);
    crate::outline_overrides::with_overrides_put_back(inverse, restores)
}

/// `inverse`, followed by the restores of the glyphs that were brought up to
/// date before the op (see [`settle_before`]), the last one first. Undo takes
/// the op back first, then each of those glyphs back to the state it had
/// before the op, as the history does for an op that follows its parts at once.
fn with_settled_put_back(inverse: Op, settled: Vec<Glyph>) -> Op {
    if settled.is_empty() {
        return inverse;
    }
    let mut ops = Vec::with_capacity(settled.len() + 1);
    ops.push(inverse);
    ops.extend(
        settled
            .into_iter()
            .rev()
            .map(|glyph| Op::RestoreGlyph { glyph }),
    );
    Op::Batch { label: None, ops }
}

/// Whether `op`, applied with `inverse` as its undo, changed only the layout
/// version of a composed character: an op that sets the version, or a
/// composition that found the character laid out as it stands (see
/// [`crate::han_compose::set_structure`]).
fn only_versions(op: &Op, inverse: &Op) -> bool {
    matches!(op, Op::SetLayoutEngine { .. })
        || matches!(
            (op, inverse),
            (Op::SetStructure { .. }, Op::SetLayoutEngine { .. })
        )
}

/// The glyphs among `restyled` that a new pen need not draw, because the
/// follows of the change replace them with glyphs that they draw from new
/// strokes: in a joined font, its joined forms (but those that a person
/// edited by hand, which no follow touches), and where the letters vary,
/// their variants. Drawn first with the strokes that they had, they were
/// drawn twice: a run over a joined hand drew 4,600 outlines that the
/// follows replaced at once.
fn owed_to_follows<'a>(
    font: &Font,
    restyled: &'a [String],
    following: &mut Following,
) -> std::collections::BTreeSet<&'a str> {
    if following.draws_joins {
        return Default::default();
    }
    let forms = following.is_joined(font);
    let variants = font.natural_variation.is_some();
    restyled
        .iter()
        .filter(|n| {
            let Some(g) = font.glyphs.get(*n) else {
                return false;
            };
            let form = forms
                && crate::cursive::JoinForm::of_glyph(g).is_some()
                && g.join_form_by_hand.is_none();
            let variant = variants && crate::natural_variation::variant_of(n).is_some();
            form || variant
        })
        .map(String::as_str)
        .collect()
}

/// Draw each glyph that a new pen left to the follows (see
/// [`owed_to_follows`]) and that no follow replaced: it still stands as it
/// did, with the outline of the pen before. It is drawn as the new pen
/// would have drawn it in the first place.
fn draw_what_is_owed(font: &mut Font, following: &mut Following) -> Result<()> {
    if following.owed.is_empty() {
        return Ok(());
    }
    let owed = std::mem::take(&mut following.owed);
    let left: Vec<String> = owed
        .into_iter()
        .filter(|was| font.glyphs.get(&was.name) == Some(was))
        .map(|was| was.name)
        .collect();
    crate::timing::note("pen change: glyphs that no follow drew", left.len());
    reexpand_all(font, &left)
}

// The stages of applying one op, each totalled over a batch. They are printed once
// per batch when `LOVELETTER_TIMING` is set, and show which follow takes the time
// of a slow batch.
static STAGE_BEFORE: crate::timing::Tally =
    crate::timing::Tally::new("before the op (what was by hand)");
static STAGE_AHEAD: crate::timing::Tally = crate::timing::Tally::new("drawn ahead");
static STAGE_APPLY: crate::timing::Tally = crate::timing::Tally::new("the op itself");
static STAGE_TOUCHED: crate::timing::Tally =
    crate::timing::Tally::new("index of who is drawn on whom");
static STAGE_LETTERS: crate::timing::Tally =
    crate::timing::Tally::new("ligatures follow their letters");
static STAGE_HAN: crate::timing::Tally = crate::timing::Tally::new("composed characters follow");
static STAGE_TERMINAL: crate::timing::Tally = crate::timing::Tally::new("terminal symbols follow");
static STAGE_NEW_LETTERS: crate::timing::Tally = crate::timing::Tally::new("new letters get forms");
static STAGE_USERS: crate::timing::Tally =
    crate::timing::Tally::new("glyphs built on it are drawn again");
static STAGE_VERTICAL: crate::timing::Tally = crate::timing::Tally::new("vertical forms follow");
static STAGE_FORMS: crate::timing::Tally = crate::timing::Tally::new("joined forms follow");
static STAGE_VARIANTS: crate::timing::Tally = crate::timing::Tally::new("variants follow");

/// Print the total of each stage over the batch that was just applied.
fn report_stages() {
    for stage in [
        &STAGE_BEFORE,
        &STAGE_AHEAD,
        &STAGE_APPLY,
        &STAGE_TOUCHED,
        &STAGE_LETTERS,
        &STAGE_HAN,
        &STAGE_TERMINAL,
        &STAGE_NEW_LETTERS,
        &STAGE_USERS,
        &STAGE_VERTICAL,
        &STAGE_FORMS,
        &STAGE_VARIANTS,
    ] {
        stage.report();
    }
}

/// Glyphs that place a changed glyph as a component (a mark, a radical) are
/// drawn again from it in the same change, and so are the glyphs that place
/// those. The inverse needs nothing extra: undoing the change redraws them
/// the same way. A user that cannot be drawn keeps its outline, and `check`
/// names what it lacks.
fn redraw_users(font: &mut Font, reply: Reply, following: &mut Following) -> Reply {
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    // In a run of ops that are applied one after another, the users are drawn
    // again once at the end of the run, from the parts as they all stand then.
    if let Some(deferred) = &mut following.deferred_users {
        following.ops_applied += 1;
        let at = following.ops_applied;
        for name in changed {
            deferred.insert(name, at);
        }
        return reply;
    }
    // Every glyph that places a changed glyph, and every glyph that places
    // one of those, is found first. Then they are drawn once each, a letter
    // before the letters built on it. Drawn as the walk met them, ѐ (a grave
    // on е, which is built on e) was reached through its grave first and
    // seated on the е of the old pen; when е was drawn again later, ѐ had
    // been visited and stayed a unit off. Setting the same pen a second time
    // then moved its grave from 270 to 269.
    let changed_set: std::collections::BTreeSet<String> = changed.iter().cloned().collect();
    let mut queue = changed;
    let mut found: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut users: Vec<String> = Vec::new();
    while let Some(base) = queue.pop() {
        for user in following.users_of(font, [base.as_str()]) {
            let places_it = font
                .glyphs
                .get(&user)
                .is_some_and(|g| !g.baked && g.components.iter().any(|c| c.base == base));
            if places_it && !changed_set.contains(&user) && found.insert(user.clone()) {
                queue.push(user.clone());
                users.push(user);
            }
        }
    }
    let mut redrawn: Vec<String> = Vec::new();
    for user in by_depth_of_parts(font, users).into_iter().flatten() {
        let before = font.glyphs.get(&user).cloned();
        if reexpand(font, &user).is_ok() {
            following.refresh(font, [user.as_str()]);
            // A user that is drawn in a style of its own (a Cyrillic look-alike
            // of a Latin letter whose font style changed) may come out
            // the same. Such a user is not reported as changed.
            if font.glyphs.get(&user) != before.as_ref() {
                redrawn.push(user);
            }
        }
    }
    match reply {
        Reply::Changed { mut glyphs } if !redrawn.is_empty() => {
            glyphs.extend(redrawn);
            Reply::Changed { glyphs }
        }
        other => other,
    }
}

/// Draw again, once and together, the users of every glyph that a run of ops
/// changed while `following` deferred them (see [`redraw_users`]). These are all
/// glyphs that are built on what changed, directly or through others. Each is
/// drawn after the parts that it places (parts first, then what places them).
/// The glyphs of each level are drawn side by side (see [`reexpand_all`]).
///
/// A user that the run set itself after the last change to what it places
/// stays as that op left it. For example, an undo puts a letter back, and then
/// puts back the accented letter on it as it was. A user that cannot be drawn
/// keeps its outline, as it always did. Returns the users whose drawing changed.
/// The deferral ends here.
pub(crate) fn redraw_deferred_users(font: &mut Font, following: &mut Following) -> Vec<String> {
    use rayon::prelude::*;
    let Some(changed) = following.deferred_users.take() else {
        return Vec::new();
    };
    let kept = std::mem::take(&mut following.kept_as_recorded);
    // Everything built on what changed, however far up.
    let mut affected: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut frontier: Vec<String> = changed.keys().cloned().collect();
    while !frontier.is_empty() {
        let bases: std::collections::BTreeSet<&str> = frontier.iter().map(String::as_str).collect();
        let users: Vec<String> = following
            .users_of(font, frontier.iter().map(String::as_str))
            .into_iter()
            .filter(|n| !affected.contains(n))
            .filter(|n| {
                font.glyphs.get(n).is_some_and(|g| {
                    !g.baked && g.components.iter().any(|c| bases.contains(c.base.as_str()))
                })
            })
            .collect();
        affected.extend(users.iter().cloned());
        frontier = users;
    }
    // When each glyph last moved: the op that set it, or, once it is drawn again,
    // the latest move among the parts that it places.
    let mut moved_at: std::collections::BTreeMap<String, usize> = changed.clone();
    // The glyphs are drawn in levels: a glyph is drawn once every affected part
    // that it places has been drawn. The ops refuse a cycle. If one existed anyway,
    // it would be drawn in one level and read as it always was.
    let mut redrawn: Vec<String> = Vec::new();
    let mut remaining = affected;
    while !remaining.is_empty() {
        let mut ready: Vec<String> = remaining
            .iter()
            .filter(|n| {
                font.glyphs
                    .get(n.as_str())
                    .is_none_or(|g| !g.components.iter().any(|c| remaining.contains(&c.base)))
            })
            .cloned()
            .collect();
        if ready.is_empty() {
            ready = remaining.iter().cloned().collect();
        }
        // The move that reaches each glyph: the latest move among its parts. A
        // glyph that an op set after that move stays as the op left it.
        let mut to_draw: Vec<String> = Vec::new();
        for name in &ready {
            let cause = font
                .glyphs
                .get(name.as_str())
                .map(|g| {
                    g.components
                        .iter()
                        .filter_map(|c| moved_at.get(&c.base).copied())
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            match changed.get(name.as_str()) {
                Some(&own) if own >= cause => {
                    moved_at.insert(name.clone(), own);
                }
                // An undo put it back with its outline, as the files held it.
                _ if kept.contains(name) => {
                    moved_at.insert(name.clone(), cause);
                }
                _ => {
                    moved_at.insert(name.clone(), cause);
                    to_draw.push(name.clone());
                }
            }
        }
        for batch in to_draw.chunks(DRAWN_AHEAD) {
            let ahead: &Font = font;
            batch.par_iter().for_each(|name| {
                let _ = expand_named(ahead, name, &crate::expand::ExpandOptions::default());
            });
            for name in batch {
                let before = font.glyphs.get(name).cloned();
                if reexpand(font, name).is_ok() && font.glyphs.get(name) != before.as_ref() {
                    redrawn.push(name.clone());
                }
            }
        }
        following.refresh(font, to_draw.iter().map(String::as_str));
        for name in &ready {
            remaining.remove(name);
        }
    }
    redrawn
}

/// Draw in advance what the steps in `chunk` will draw. These are the glyphs that a
/// step composes, accepts, or gives a pen scale or new strokes. They are laid out
/// and expanded side by side from the font as it stands before the chunk. When its
/// turn comes, each step finds its outline already remembered. The chunk then takes
/// the time that the cores need together, not one glyph after another.
///
/// `name_in_base` gives the name of the glyph in this font (a rebuild maps names).
/// A glyph that the chunk itself adds is drawn on the glyph that its step makes.
/// A glyph whose parts the chunk still composes is drawn again by its own step, as
/// it always was.
pub(crate) fn draw_ahead(font: &Font, chunk: &[Op], name_in_base: impl Fn(&str) -> String) {
    draw_ahead_with(font, chunk, name_in_base, None);
}

/// Whether every op of `chunk` only lays a character out from a structure.
/// Such ops change no statement of a form and no code point, so the parts
/// read before them still hold after them.
pub(crate) fn lays_out_only(chunk: &[Op]) -> bool {
    chunk.iter().all(|op| matches!(op, Op::SetStructure { .. }))
}

/// [`draw_ahead`], where `parts`, when given, holds the parts of `font` read
/// once for the chunk (see [`crate::han_structure::read_parts`]).
fn draw_ahead_with(
    font: &Font,
    chunk: &[Op],
    name_in_base: impl Fn(&str) -> String,
    parts: Option<&std::sync::Arc<crate::han_structure::PartIndex>>,
) {
    use rayon::prelude::*;
    // The steps that redraw one glyph from a change to that glyph alone: a
    // composition, an accepted placeholder, a pen scale, new strokes. A
    // step that is itself a batch (a character added and composed as one)
    // is opened, and its ops are read one by one.
    fn flat<'a>(step: &'a Op, into: &mut Vec<&'a Op>) {
        match step {
            Op::Batch { ops, .. } => {
                for op in ops {
                    flat(op, into);
                }
            }
            other => into.push(other),
        }
    }
    let mut steps: Vec<&Op> = Vec::with_capacity(chunk.len());
    for step in chunk {
        flat(step, &mut steps);
    }
    let drawn: Vec<(String, &Op)> = steps
        .iter()
        .copied()
        .filter_map(|step| match step {
            Op::SetStructure {
                glyph,
                structure: Some(_),
            }
            | Op::DeriveGlyph { glyph }
            | Op::SetPenScale { glyph, .. }
            | Op::SetStrokes { glyph, .. } => Some((name_in_base(glyph), step)),
            _ => None,
        })
        .collect();
    if drawn.len() < 2 {
        return;
    }
    let added: std::collections::BTreeMap<&str, &Op> = steps
        .iter()
        .filter_map(|step| match step {
            Op::AddGlyph { name, .. } => Some((name.as_str(), *step)),
            _ => None,
        })
        .collect();
    drawn.par_iter().for_each(|(name, step)| {
        let host = match font.glyphs.get(name) {
            Some(g) => g.clone(),
            None => match added.get(name.as_str()) {
                Some(Op::AddGlyph {
                    name,
                    unicodes,
                    advance,
                }) => Glyph::new(name.clone(), unicodes.clone(), *advance),
                _ => return,
            },
        };
        if host.baked {
            return;
        }
        let glyph = match step {
            // A character that already stands as laid out takes only the
            // layout version, and nothing is drawn for it.
            Op::SetStructure {
                structure: Some(text),
                ..
            } => {
                let laid = || crate::han_compose::predicted(font, host, text);
                let laid = match parts {
                    Some(parts) => crate::han_structure::with_parts_read(parts, font, laid),
                    None => laid(),
                };
                laid.filter(|laid| {
                    !font
                        .glyphs
                        .get(name)
                        .is_some_and(|was| crate::han_compose::laid_as_it_stands(was, laid))
                })
            }
            Op::DeriveGlyph { .. } => Some(Glyph {
                pen: None,
                status: GlyphStatus::Derived,
                ..host
            }),
            Op::SetPenScale { scale, at_most, .. } => Some(Glyph {
                pen_scale: scale.filter(|s| (s - 1.0).abs() > 1e-9),
                pen_scale_at_most: *at_most,
                ..host
            }),
            Op::SetStrokes { strokes, .. } => {
                let strokes: Result<Vec<_>> = strokes
                    .iter()
                    .map(|s| {
                        Ok(Stroke {
                            skeleton: s.skeleton.without_shorthand()?,
                            ..s.clone()
                        })
                    })
                    .collect();
                strokes.ok().map(|strokes| {
                    let mut g = Glyph { strokes, ..host };
                    mark_designed(&mut g);
                    g
                })
            }
            _ => None,
        };
        if let Some(glyph) = glyph {
            // The outline is only remembered here. A glyph that cannot be drawn fails
            // in its own step, where it always did.
            let _ =
                crate::expand::expand_in(font, &glyph, &crate::expand::ExpandOptions::default());
        }
    });
}

/// Bring `name` up to date in a run that defers the follows, before an op
/// on it. First come the glyphs that it places and that a change earlier in the
/// run reached (down through what those glyphs place). Then comes its own layout,
/// if it is a composed character whose part moved, and then its own drawing. What is
/// drawn here counts as moved now. The end of the run therefore does not draw it
/// again unless something that it places moves later. Returns each glyph that
/// was drawn or laid out again, as it was before, in the order of the changes.
///
/// In an undo, a glyph that the undo already put back stays as recorded (see
/// `dependents::DeferredHan::put_back`).
fn settle_before(font: &mut Font, following: &mut Following, name: &str) -> Vec<Glyph> {
    // The parts to bring up to date first, deepest first: those that a change reached.
    let mut to_settle: Vec<String> = Vec::new();
    let mut stack: Vec<(String, usize)> = vec![(name.to_owned(), 0)];
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    while let Some((g, depth)) = stack.pop() {
        if depth > 8 || !seen.insert(g.clone()) {
            continue;
        }
        // A character drawn apart from a part reads that part when it is laid
        // out, so the part comes first too.
        let bases: Vec<String> = font
            .glyphs
            .get(&g)
            .map(|glyph| {
                let mut bases: Vec<String> =
                    glyph.components.iter().map(|c| c.base.clone()).collect();
                bases.extend(crate::han_compose::drawn_apart_parts(font, glyph));
                bases
            })
            .unwrap_or_default();
        for b in bases {
            stack.push((b, depth + 1));
        }
        to_settle.push(g);
    }
    // Parts come before the glyphs that place them. The walk listed each glyph
    // before its parts, so the list is reversed.
    to_settle.reverse();
    // The run's records of what moved are read where they are, not copied.
    // They grow with every op: copying them for each op took 40% of the time
    // that a style spent working out its part of a layout of 19,486
    // characters. The loop below adds only the glyphs that it settles, and it
    // reads those from `settled_now` first, so it reads the records as they
    // stood before the loop.
    let mut settled_now: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut was: Vec<Glyph> = Vec::new();
    let now = following.ops_applied + 1;
    for g in to_settle {
        let han = following.deferred_han.as_ref();
        if han.is_some_and(|d| d.put_back.contains(&g)) {
            continue;
        }
        let Some(glyph) = font.glyphs.get(&g) else {
            continue;
        };
        let moved = following.deferred_users.as_ref();
        let own = moved.and_then(|m| m.get(&g)).copied();
        // A part of the glyph moved after the glyph was last set, or this function
        // brought that part up to date. A part that a character is drawn apart
        // from counts as one that it places.
        let apart = crate::han_compose::drawn_apart_parts(font, glyph);
        let reached = han.is_some_and(|d| d.own.contains(&g))
            || glyph
                .components
                .iter()
                .map(|c| c.base.as_str())
                .chain(apart.iter().map(String::as_str))
                .any(|base| {
                    settled_now.contains(base)
                        || moved
                            .and_then(|m| m.get(base))
                            .is_some_and(|at| own.is_none_or(|o| o < *at))
                        || han.is_some_and(|d| d.moved.contains(base))
                });
        if !reached {
            continue;
        }
        let before = font.glyphs.get(&g).cloned();
        if let Some(structure) = glyph.structure.clone()
            && !glyph.baked
        {
            if crate::han_compose::compose_into(font, &g, &structure).is_err()
                && let Some(b) = before.clone()
            {
                font.insert_glyph(b);
            }
        } else if reexpand(font, &g).is_err() {
            continue;
        }
        if font.glyphs.get(&g) != before.as_ref() {
            settled_now.insert(g.clone());
            following.refresh(font, [g.as_str()]);
            if let Some(deferred) = &mut following.deferred_users {
                deferred.insert(g.clone(), now);
            }
            was.extend(before);
        }
    }
    was
}

/// Whether `ops` are the ops of a batch that only accepts drawings: two or
/// more glyphs, each drawn again from what it has (`glyph derive --all`,
/// `glyph derive` with several names).
fn accepts_drawings_only(ops: &[Op]) -> bool {
    ops.len() > 1 && ops.iter().all(|op| matches!(op, Op::DeriveGlyph { .. }))
}

/// The glyph that a follow draws the glyph `name` from: its letter for a
/// joined form, the glyph that it varies for a variant. `None` for a glyph
/// that no follow draws.
fn drawn_from<'a>(font: &'a Font, name: &'a str) -> Option<&'a str> {
    if font.natural_variation.is_some()
        && let Some((varied, _)) = crate::natural_variation::variant_of(name)
    {
        return Some(varied);
    }
    let glyph = font.glyphs.get(name)?;
    crate::cursive::JoinForm::of_glyph(glyph).map(|(letter, _)| letter)
}

/// Whether a follow draws the glyph `name` from another glyph (see
/// [`drawn_from`]).
fn drawn_by_a_follow(font: &Font, name: &str) -> bool {
    drawn_from(font, name).is_some()
}

/// How many follows stand between the glyph `name` and a glyph that no
/// follow draws: 0 for a letter, 1 for its joined form or its variant, 2 for
/// a variant of that form.
fn follows_deep(font: &Font, name: &str) -> usize {
    let mut deep = 0;
    let mut name = name;
    while deep < 8
        && let Some(from) = drawn_from(font, name)
    {
        name = from;
        deep += 1;
    }
    deep
}

/// Whether `op` accepts the drawing of a glyph that a follow draws (see
/// [`drawn_by_a_follow`]).
fn accepts_a_followed_drawing(font: &Font, op: &Op) -> bool {
    matches!(op, Op::DeriveGlyph { glyph } if drawn_by_a_follow(font, glyph))
}

/// The ops of a batch that only accepts drawings, cut before each op on a
/// glyph that a follow draws when the op before it is on a glyph of another
/// kind. The forms and the variants that wait are drawn at such a cut (see
/// [`follow_drawings_together`]). So the ops after the cut are drawn in
/// advance from the glyphs that the follow left, not from the ones that it
/// replaces. Any other batch is one run.
fn runs_up_to_followed<'a>(font: &Font, ops: &'a [Op], cut: bool) -> Vec<&'a [Op]> {
    if !cut {
        return vec![ops];
    }
    let followed: Vec<bool> = ops
        .iter()
        .map(|op| accepts_a_followed_drawing(font, op))
        .collect();
    let mut runs = Vec::new();
    let mut start = 0;
    for at in 1..ops.len() {
        if followed[at] && !followed[at - 1] {
            runs.push(&ops[start..at]);
            start = at;
        }
    }
    runs.push(&ops[start..]);
    runs
}

/// Whether an op of a batch that only accepts drawings moved something that
/// joined forms or variants are drawn from, given the op's `inverse`:
///
/// - a glyph that no follow draws: always, as when the op is applied alone;
/// - a joined form or a variant: when the op changed it, or when the glyph
///   was brought up to date for the op (see [`settle_before`]). One that the
///   follow of its letter just drew comes out the same, and what was drawn
///   from it then still stands;
/// - a variant that has joined forms of its own: always. The follow that
///   drew the variant did not draw its forms.
fn moved_what_follows(font: &Font, op: &Op, inverse: &Op) -> bool {
    let Op::DeriveGlyph { glyph } = op else {
        return true;
    };
    if !drawn_by_a_follow(font, glyph) || crate::cursive::has_forms(font, glyph) {
        return true;
    }
    let Some(now) = font.glyphs.get(glyph) else {
        return true;
    };
    // The glyph as the undo leaves it: the last restore of it in the inverse.
    fn restored<'a>(inverse: &'a Op, name: &str) -> Option<&'a Glyph> {
        match inverse {
            Op::RestoreGlyph { glyph } if glyph.name == name => Some(glyph),
            Op::Batch { ops, .. } => ops.iter().rev().find_map(|op| restored(op, name)),
            _ => None,
        }
    }
    restored(inverse, glyph).is_none_or(|was| was != now)
}

/// Whether `op` accepted the drawing of a joined form or a variant and
/// left the glyph exactly as it stood, so that `inverse` puts back the
/// glyph that the font already holds. A follow drew the glyph just before,
/// as an accepted glyph: the op had nothing left to change. The history
/// then need not keep that inverse. On a joined hand of 5,606 glyphs, the
/// inverses of this kind held 5,021 glyphs with their outlines, 25 MB of
/// an entry of 43 MB.
fn left_what_a_follow_drew(font: &Font, op: &Op, inverse: &Op) -> bool {
    accepts_a_followed_drawing(font, op)
        && matches!(inverse, Op::RestoreGlyph { glyph } if font.glyphs.get(&glyph.name) == Some(glyph))
}

/// What one run of [`follow_drawings_together`] drew, kept while its batch
/// applies.
struct Followed {
    /// How many inverses the batch held when it ran: it ran after the op
    /// that the last of them takes back.
    after: usize,
    /// The forms and the variants that it drew, for the reply.
    names: Vec<String>,
    /// Each glyph that it set or took out, as it was before.
    was: Vec<crate::natural_variation::AsItWas>,
    /// The order of the font's glyphs before it ran.
    order: Vec<String>,
}

/// Draw the joined forms and the variants that wait in a batch that only
/// accepts drawings (see `dependents::Following::deferred_drawings`). The
/// batch runs this before an op on a form or a variant, and once more when
/// its ops are through.
///
/// The forms of every letter that the ops drew since the last run are drawn
/// together, from the letters as they now stand, each tuned against one
/// reading of the other letters' forms. Then the variants of those letters
/// and forms are drawn together. Before, each op drew the forms and the
/// variants of its own glyph, one glyph after another.
///
/// A glyph that places one of these forms or variants as a part may have
/// been drawn earlier in the batch, from the part as it then stood. So each
/// form and variant drawn here counts as moved now, and the batch draws its
/// users again at its end (see [`redraw_deferred_users`]). `after` is the
/// number of inverses that the batch holds so far. `None` when nothing
/// waits.
fn follow_drawings_together(
    font: &mut Font,
    following: &mut Following,
    after: usize,
) -> Option<Followed> {
    let waiting = std::mem::take(following.deferred_drawings.as_mut()?);
    let mut seen = std::collections::BTreeSet::new();
    let mut drawn: Vec<String> = waiting
        .into_iter()
        .filter(|name| seen.insert(name.clone()))
        .collect();
    if drawn.is_empty() {
        return None;
    }
    let order = font.glyph_order.clone();
    let (forms, mut was) =
        STAGE_FORMS.tallied(|| crate::cursive::follow_forms_together(font, &drawn, following));
    following.refresh(font, forms.iter().map(String::as_str));
    drawn.extend(
        forms
            .iter()
            .filter(|name| seen.insert((*name).clone()))
            .cloned(),
    );
    let mut names = forms;
    // The variants of a letter that is built on another letter place the
    // variants of that letter, and their marks are seated on its ink. So the
    // letters drawn from their own strokes are varied first, then the
    // letters built on them, as when each op was followed in turn.
    for level in by_depth_of_parts(font, drawn) {
        let (variants, varied) = STAGE_VARIANTS
            .tallied(|| crate::natural_variation::follow_glyphs_keeping(font, &level, following));
        following.refresh(font, variants.iter().map(String::as_str));
        was.extend(varied);
        names.extend(variants);
    }
    // The op that applies next gets the same number (see `settle_before`).
    let now = following.ops_applied + 1;
    if let Some(deferred) = &mut following.deferred_users {
        for name in &names {
            deferred.insert(name.clone(), now);
        }
    }
    Some(Followed {
        after,
        names,
        was,
        order,
    })
}

/// `names` in groups: first the glyphs that place no letter, then the glyphs
/// that place a letter of the first group, and so on. A mark is not a
/// letter. Each group keeps the order of `names`.
fn by_depth_of_parts(font: &Font, names: Vec<String>) -> Vec<Vec<String>> {
    fn depth(font: &Font, name: &str, left: usize) -> usize {
        let Some(glyph) = font.glyphs.get(name) else {
            return 0;
        };
        if left == 0 {
            return 0;
        }
        glyph
            .components
            .iter()
            .filter(|c| font.glyphs.get(&c.base).is_some_and(|b| !b.is_mark()))
            .map(|c| 1 + depth(font, &c.base, left - 1))
            .max()
            .unwrap_or(0)
    }
    let mut levels: Vec<Vec<String>> = Vec::new();
    for name in names {
        let at = depth(font, &name, 4);
        if levels.len() <= at {
            levels.resize(at + 1, Vec::new());
        }
        levels[at].push(name);
    }
    levels.retain(|level| !level.is_empty());
    levels
}

/// Take back the ops of a batch that failed part way, the last one first,
/// so that the font is as it was before the batch. `inverses` holds the
/// inverse of each op that applied. `followed` holds what each run of
/// [`follow_drawings_together`] drew between them: its glyphs are put back
/// as they were, at the place where it ran. While the ops are taken back,
/// no form and no variant follows them, so each stays as it was put back.
fn take_back(
    font: &mut Font,
    inverses: &[Op],
    mut followed: Vec<Followed>,
    following: &mut Following,
) -> Result<()> {
    let put_back = |font: &mut Font, following: &mut Following, run: Followed| {
        for (name, was) in run.was.into_iter().rev() {
            match was {
                Some(glyph) => font.insert_glyph(glyph),
                None => {
                    font.remove_glyph(&name);
                }
            }
        }
        font.glyph_order = run.order;
        following.refresh_all();
    };
    let waited = following.deferred_drawings.is_some();
    if !followed.is_empty() {
        following.deferred_drawings.get_or_insert_default();
    }
    for (at, inverse) in inverses.iter().enumerate().rev() {
        while followed.last().is_some_and(|run| run.after > at) {
            if let Some(run) = followed.pop() {
                put_back(font, following, run);
            }
        }
        apply_following(font, inverse, following)?;
    }
    while let Some(run) = followed.pop() {
        put_back(font, following, run);
    }
    if !waited {
        following.deferred_drawings = None;
    }
    Ok(())
}

/// Runs after the deferred follows of a run. The users of what moved are drawn
/// again, among them the composed characters that were laid out again (`relaid`
/// holds their restores). Then everything that follows a drawing follows them, as
/// it would have after each op: the vertical form, the joined forms (not in a run
/// that draws the joins itself), the variants and a proportional advance.
/// Returns every glyph that was drawn again, for the reply.
pub(crate) fn follow_late(
    font: &mut Font,
    relaid: &[Op],
    following: &mut Following,
    draws_joins: bool,
) -> Vec<String> {
    let mut late: Vec<String> = relaid
        .iter()
        .filter_map(|op| match op {
            Op::RestoreGlyph { glyph } => Some(glyph.name.clone()),
            _ => None,
        })
        .collect();
    if let Some(deferred) = &mut following.deferred_users {
        // These glyphs were laid out again at the end of the run, so theirs is the
        // latest move of all.
        following.ops_applied += 1;
        let at = following.ops_applied;
        for name in &late {
            deferred.insert(name.clone(), at);
        }
    }
    let redrawn = STAGE_USERS.tallied(|| redraw_deferred_users(font, following));
    late.extend(redrawn);
    let Some(first) = late.first().cloned() else {
        return late;
    };
    // The follows read the glyphs that the reply names and the kind of change. Here
    // the kind is a drawing that was drawn again, which is what happened to these glyphs.
    let drawn_again = Op::DeriveGlyph { glyph: first };
    let reply = Reply::Changed {
        glyphs: late.clone(),
    };
    let reply = STAGE_VERTICAL.tallied(|| crate::vertical::follow(font, &drawn_again, reply));
    let was = std::mem::replace(&mut following.draws_joins, draws_joins);
    // A drawing drawn again is no sweep, so its inverse comes back as given.
    let (reply, _) = STAGE_FORMS.tallied(|| {
        crate::cursive::follow_forms(
            font,
            &drawn_again,
            reply,
            Op::Batch {
                label: None,
                ops: Vec::new(),
            },
            None,
            following,
        )
    });
    following.draws_joins = was;
    let reply = STAGE_VARIANTS
        .tallied(|| crate::natural_variation::follow(font, &drawn_again, reply, following));
    let Reply::Changed { glyphs } = reply else {
        return late;
    };
    following.refresh(font, glyphs.iter().map(String::as_str));
    glyphs
}

/// Spacing a full-width glyph slides its drawing inside its own em box. A
/// character that places it as a component (他 places 亻) would see that
/// part slide by as much, away from or into its other parts. So each such
/// character takes the slide back in its own placement and keeps its
/// drawing. Returns the characters as they were, for the undo. A letter
/// that is seated on its base (é on e) follows the base's spacing, and only
/// full-width glyphs are held.
fn hold_users_in_place(
    font: &mut Font,
    name: &str,
    shift: f64,
    following: &mut Following,
) -> Result<Vec<Glyph>> {
    if shift == 0.0 || !font.full_width(font.glyph(name)?) {
        return Ok(Vec::new());
    }
    let mut held = Vec::new();
    for user in following.users_of(font, [name]) {
        let Some(g) = font.glyphs.get(&user) else {
            continue;
        };
        // A composed character is laid out again from its parts anyway.
        if g.baked
            || g.structure.is_some()
            || !font.full_width(g)
            || !g.components.iter().any(|c| c.base == name)
        {
            continue;
        }
        let prev = g.clone();
        let g = font.glyph_mut(&user)?;
        // The slide is in the part's own units; the placement may scale or
        // turn it.
        for c in g.components.iter_mut().filter(|c| c.base == name) {
            c.transform[4] =
                crate::stored_outline::on_grid(c.transform[4] - c.transform[0] * shift);
            c.transform[5] =
                crate::stored_outline::on_grid(c.transform[5] - c.transform[1] * shift);
        }
        held.push(prev);
    }
    Ok(held)
}

fn apply_one(font: &mut Font, op: &Op, following: &mut Following) -> Result<(Reply, Op)> {
    match op {
        Op::SetInfo { info } => {
            if info.family.trim().is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "family name must not be empty",
                ));
            }
            let mut info = info.clone();
            // The version as name ID 5 writes it (`1.1` is `1.100`). A version
            // that fits no known form is kept as written, so an old
            // history still replays.
            if let Some(name) = info
                .version
                .as_deref()
                .and_then(|v| FontInfo::version_name(v).ok())
            {
                info.version = Some(name);
            }
            let prev = std::mem::replace(&mut font.info, info);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetInfo { info: prev },
            ))
        }
        Op::SetMetrics { metrics } => {
            metrics.validate()?;
            let prev = std::mem::replace(&mut font.metrics, metrics.clone());
            // A new slant redraws every stroked glyph; other metrics only
            // move the guides.
            let redrawn: Vec<String> = if metrics.italic_angle != prev.italic_angle {
                font.glyphs
                    .values()
                    .filter(|g| !g.baked && !g.strokes.is_empty())
                    .map(|g| g.name.clone())
                    .collect()
            } else {
                Vec::new()
            };
            if let Err(e) = reexpand_all(font, &redrawn) {
                font.metrics = prev;
                return Err(e);
            }
            // A baked outline is the source, but the slant belongs to the font. So the
            // outline is slanted from the old angle to the new one together with the
            // stroked glyphs, and undo slants it back the same way.
            let mut redrawn = redrawn;
            if metrics.italic_angle != prev.italic_angle {
                let mut leaned = Vec::new();
                for g in font
                    .glyphs
                    .values()
                    .filter(|g| g.baked && !g.outline.is_empty() && !g.stands_upright())
                {
                    let lean = metrics.slant() * prev.slant().inverse();
                    let outline = g
                        .outline
                        .iter()
                        .map(|c| {
                            let mut path = c.path.to_bezpath()?;
                            path.apply_affine(lean);
                            Ok(Contour {
                                path: SvgPath::from_bezpath(&path),
                            })
                        })
                        .collect::<Result<Vec<_>>>();
                    match outline {
                        Ok(outline) => leaned.push((g.name.clone(), outline)),
                        Err(e) => {
                            font.metrics = prev;
                            return Err(e);
                        }
                    }
                }
                for (name, outline) in leaned {
                    font.glyph_mut(&name)?.outline = outline;
                    redrawn.push(name);
                }
            }
            Ok((
                Reply::Changed { glyphs: redrawn },
                Op::SetMetrics { metrics: prev },
            ))
        }
        Op::SetStyle { style } => {
            style.validate()?;
            let prev = std::mem::replace(&mut font.style, style.clone());
            let restyled: Vec<String> = font
                .glyphs
                .values()
                .filter(|g| g.pen.is_none() && !g.baked && !g.strokes.is_empty())
                .filter(|g| std::ptr::eq(font.style_of(g), &font.style))
                .map(|g| g.name.clone())
                .collect();
            let owed = owed_to_follows(font, &restyled, following);
            let drawn: Vec<String> = restyled
                .iter()
                .filter(|n| !owed.contains(n.as_str()))
                .cloned()
                .collect();
            following.owed = owed
                .iter()
                .filter_map(|n| font.glyphs.get(*n).cloned())
                .collect();
            if let Err(e) = reexpand_all(font, &drawn) {
                font.style = prev;
                following.owed.clear();
                return Err(e);
            }
            Ok((
                Reply::Changed { glyphs: restyled },
                Op::SetStyle { style: prev },
            ))
        }
        Op::SetScriptStyle { script, style } => {
            let known = crate::template::scripts();
            if !known.iter().any(|k| k == script) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("unknown script `{script}`"),
                )
                .with_hint(format!("Known scripts: {}.", known.join(", "))));
            }
            if let Some(s) = style {
                s.validate()?;
            }
            let prev = match style {
                Some(s) => font.script_styles.insert(script.clone(), s.clone()),
                None => font.script_styles.remove(script),
            };
            let following: Vec<String> = font
                .glyphs
                .values()
                .filter(|g| {
                    g.pen.is_none()
                        && !g.baked
                        && (!g.strokes.is_empty() || !g.components.is_empty())
                })
                .filter(|g| font.script_of_glyph(g) == Some(script.as_str()))
                .map(|g| g.name.clone())
                .collect();
            if let Err(e) = reexpand_all(font, &following) {
                match prev {
                    Some(p) => font.script_styles.insert(script.clone(), p),
                    None => font.script_styles.remove(script),
                };
                return Err(e);
            }
            Ok((
                Reply::Changed { glyphs: following },
                Op::SetScriptStyle {
                    script: script.clone(),
                    style: prev,
                },
            ))
        }
        Op::SetClassification { classification } => {
            let prev = std::mem::replace(&mut font.classification, classification.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetClassification {
                    classification: prev,
                },
            ))
        }
        Op::SetBrief { brief } => {
            let prev = std::mem::replace(&mut font.brief, brief.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetBrief { brief: prev },
            ))
        }
        Op::SetSamplePhrases { phrases } => {
            let phrases = crate::sample_page::clean_phrases(phrases)?;
            let prev = std::mem::replace(&mut font.sample_phrases, phrases);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetSamplePhrases { phrases: prev },
            ))
        }
        Op::SetWeightPolicy { policy } => {
            let prev = std::mem::replace(&mut font.weight_policy, *policy);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetWeightPolicy { policy: prev },
            ))
        }
        // The family around the font changes, not the font. Its store
        // carries out the change (`FontStore::change_family`).
        Op::AddStyle { style } | Op::RestoreStyle { style } => Ok((
            Reply::Changed { glyphs: vec![] },
            Op::RemoveStyle {
                style: style.clone(),
            },
        )),
        Op::RemoveStyle { style } => Ok((
            Reply::Changed { glyphs: vec![] },
            Op::RestoreStyle {
                style: style.clone(),
            },
        )),
        Op::SetTarget { target } => {
            if let Some(t) = target {
                t.validate()?;
            }
            let prev = std::mem::replace(&mut font.target, target.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetTarget { target: prev },
            ))
        }
        Op::SetFrequencyList { list } => {
            if let Some(l) = list {
                l.validate()?;
            }
            let prev = std::mem::replace(&mut font.frequency_list, list.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetFrequencyList { list: prev },
            ))
        }
        Op::SetAxes { axes } => {
            for a in axes {
                a.validate()?;
            }
            let mut names = std::collections::BTreeSet::new();
            for a in axes {
                if !names.insert(a.name.as_str()) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("two axes are called `{}`", a.name),
                    ));
                }
            }
            for m in &font.masters {
                m.validate(axes)?;
            }
            let prev = std::mem::replace(&mut font.axes, axes.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetAxes { axes: prev },
            ))
        }
        Op::SetMaster { master } => {
            master.validate(&font.axes)?;
            let inverse = match font.masters.iter().position(|m| m.name == master.name) {
                Some(i) => {
                    let prev = std::mem::replace(&mut font.masters[i], master.clone());
                    Op::SetMaster { master: prev }
                }
                None => {
                    font.masters.push(master.clone());
                    Op::RemoveMaster {
                        name: master.name.clone(),
                    }
                }
            };
            Ok((Reply::Changed { glyphs: vec![] }, inverse))
        }
        Op::RemoveMaster { name } => {
            let Some(i) = font.masters.iter().position(|m| &m.name == name) else {
                return Err(
                    Error::new(ErrorCode::NotFound, format!("no master called `{name}`"))
                        .with_hint("Run `font masters` to see them."),
                );
            };
            let prev = font.masters.remove(i);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetMaster { master: prev },
            ))
        }
        Op::SetMonospace { advance } => {
            let previous = font.monospace;
            // An undo or a redo sets the cell and fits nothing: the record
            // puts back every glyph that the change moved, as the font held
            // it. Fitted first, the 1,650 glyphs of a coding font were drawn
            // for 23 s and then replaced by the record.
            if following.puts_back {
                font.monospace = *advance;
                return Ok((
                    Reply::Changed { glyphs: vec![] },
                    Op::SetMonospace { advance: previous },
                ));
            }
            let glyphs_before: Vec<Glyph> = font.glyphs.values().cloned().collect();
            let fitted = |font: &mut Font| -> Result<()> {
                let moved: std::collections::BTreeSet<String> =
                    font.set_monospace(*advance)?.into_iter().collect();
                if advance.is_some() {
                    // A narrowed skeleton is drawn again with the pen, so its
                    // stems keep their weight. A narrowed outline stays as it
                    // is, and so does every glyph that the fit left alone.
                    for name in font.glyph_order.clone() {
                        if !moved.contains(&name) || font.glyph(&name)?.strokes.is_empty() {
                            continue;
                        }
                        reexpand(font, &name)?;
                    }
                }
                // The glyphs that span several cells follow a cell that
                // changed. In the cell that the font already had, they stand
                // as they are: the drawing that a person packed by hand too.
                if advance.is_some() && previous != *advance {
                    // Coding ligatures are drawn again from their letters in
                    // the new cell.
                    crate::code_ligatures::redraw_all(font)?;
                    // A ligature of a word that follows its letters is drawn
                    // again from them, each in its new cell. One that a
                    // person drew was widened with its cells.
                    let words: Vec<Glyph> = font
                        .ordered_glyphs()
                        .filter(|g| g.composed && crate::code_ligatures::is_word_ligature(g))
                        .cloned()
                        .collect();
                    for prev in words {
                        // When a letter can no longer be drawn, the
                        // ligature stays as it was.
                        if let Ok(mut glyph) = crate::compose::redraw_ligature(font, &prev) {
                            // The weight that a person gave the word stays.
                            glyph.pen_scale = prev.pen_scale;
                            glyph.pen_scale_at_most = prev.pen_scale_at_most;
                            font.insert_glyph(glyph);
                            reexpand(font, &prev.name)?;
                        }
                    }
                }
                Ok(())
            };
            let had_spacer = font.glyphs.contains_key(crate::code_ligatures::SPACER);
            let spacer_added = |font: &Font| {
                !had_spacer && font.glyphs.contains_key(crate::code_ligatures::SPACER)
            };
            if let Err(e) = fitted(font) {
                font.monospace = previous;
                if spacer_added(font) {
                    font.remove_glyph(crate::code_ligatures::SPACER);
                }
                for glyph in glyphs_before {
                    font.insert_glyph(glyph);
                }
                return Err(e);
            }
            // Only what the fit moved is reported, so only what is built
            // on those glyphs is drawn again.
            let changed: Vec<String> = {
                let before: std::collections::BTreeMap<&str, &Glyph> =
                    glyphs_before.iter().map(|g| (g.name.as_str(), g)).collect();
                font.ordered_glyphs()
                    .filter(|now| before.get(now.name.as_str()) != Some(now))
                    .map(|now| now.name.clone())
                    .collect()
            };
            let mut inverse = vec![Op::SetMonospace { advance: previous }];
            // A run that moved nothing has no glyph to put back.
            if !changed.is_empty() {
                inverse.extend(
                    glyphs_before
                        .into_iter()
                        .map(|glyph| Op::RestoreGlyph { glyph }),
                );
            }
            if spacer_added(font) {
                inverse.push(Op::DeleteGlyph {
                    name: crate::code_ligatures::SPACER.to_owned(),
                });
            }
            Ok((
                Reply::Changed { glyphs: changed },
                Op::Batch {
                    label: Some(match previous {
                        Some(width) => format!("make monospace at {width}"),
                        None => "make proportional".into(),
                    }),
                    ops: inverse,
                },
            ))
        }
        Op::AddGlyph {
            name,
            unicodes,
            advance,
        } => {
            validate_glyph_name(name)?;
            validate_advance(*advance)?;
            // In a monospace font every glyph gets the shared advance, except
            // a mark, which has no cell of its own.
            let advance = &match font.monospace {
                Some(width) if !name.starts_with(crate::model::MARK_PREFIX) => width,
                _ => *advance,
            };
            if font.glyphs.contains_key(name) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{name}` already exists"),
                )
                .with_detail("glyph", name.as_str()));
            }
            let glyph = Glyph::new(name.clone(), unicodes.clone(), *advance);
            font.insert_glyph(glyph.clone());
            Ok((
                Reply::Glyph {
                    glyph: Box::new(glyph),
                },
                Op::DeleteGlyph { name: name.clone() },
            ))
        }
        Op::DeleteGlyph { name } => {
            font.glyph(name)?;
            // The glyph also leaves the kerning: a class or pair that still
            // names it would stop every later kerning run. For the same reason it
            // leaves the contexts of the joined letters, which name the letters
            // before them.
            let mut inverses = Vec::new();
            let mut forgets = unkern_ops(font, name);
            forgets.extend(unjoin_op(font, name));
            for op in forgets {
                match apply_one(font, &op, following) {
                    Ok((_, inverse)) => inverses.push(inverse),
                    Err(e) => {
                        for inverse in inverses.iter().rev() {
                            apply_one(font, inverse, following)?;
                        }
                        return Err(e);
                    }
                }
            }
            let at = font.glyph_order.iter().position(|n| n == name);
            let last = at.is_some_and(|i| i + 1 == font.glyph_order.len());
            let removed = font
                .remove_glyph(name)
                .ok_or_else(|| glyph_not_found(name))?;
            let restore = Op::RestoreGlyph { glyph: removed };
            // A restored glyph goes to the end of the order. A glyph that stood
            // elsewhere is moved back to its place.
            let back = at.filter(|_| !last).map(|to| Op::MoveGlyph {
                name: name.clone(),
                to,
            });
            let inverse = if inverses.is_empty() && back.is_none() {
                restore
            } else {
                // The glyph comes first, so its classes may name it again.
                inverses.reverse();
                inverses.insert(0, restore);
                if let Some(back) = back {
                    inverses.insert(1, back);
                }
                Op::Batch {
                    label: Some(format!("restore glyph {name}")),
                    ops: inverses,
                }
            };
            Ok((
                Reply::Changed {
                    glyphs: vec![name.clone()],
                },
                inverse,
            ))
        }
        Op::RestoreGlyph { glyph } => {
            glyph.validate()?;
            let previous = font.glyphs.get(&glyph.name).cloned();
            font.insert_glyph(glyph.clone());
            // Some restored glyphs have a drawing source that changed (strokes or
            // shapes edited in `glyph show`), and a stored outline that no longer
            // matches what that source draws. Such a glyph is drawn again from the
            // source. A glyph whose source is unchanged keeps its outline exactly:
            // a hand-set or baked outline, a fitted outline, or one that an older
            // expander drew. A show/restore round trip then stays byte-identical, and
            // an undone outline refit comes back as stored.
            //
            // Components are left out of the comparison. When a glyph and its base
            // are restored in the same batch, loveletter places its marks again. That
            // is a passing move that the glyph's own restore then puts back, not an
            // edit to redraw from.
            let source_changed = previous.as_ref().is_some_and(|prev| {
                // A sidebearing change shifts a whole glyph (its strokes and
                // outline together). That is not an edit to redraw from.
                !same_strokes_up_to_shift(&prev.strokes, &glyph.strokes)
                    || prev.shapes != glyph.shapes
            });
            // When undo puts back a glyph that was recorded with its outline, the
            // glyph comes back exactly so: the outline is what the font held. A glyph
            // recorded without its outline is drawn now, during the batch, because
            // later ops of the batch read it to draw what comes from it (its variants).
            if source_changed
                && (!following.puts_back || glyph.outline.is_empty())
                && outline_is_derived(glyph)
                && !outline_redraws(font, glyph, same_drawing)
                && let Err(e) = reexpand(font, &glyph.name)
            {
                if let Some(prev) = &previous {
                    font.insert_glyph(prev.clone());
                } else {
                    font.remove_glyph(&glyph.name);
                }
                return Err(e);
            }
            let inverse = match previous {
                Some(prev) => Op::RestoreGlyph { glyph: prev },
                None => Op::DeleteGlyph {
                    name: glyph.name.clone(),
                },
            };
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(&glyph.name)?.clone()),
                },
                inverse,
            ))
        }
        Op::MoveGlyph { name, to } => {
            let Some(from) = font.glyph_order.iter().position(|n| n == name) else {
                return Err(glyph_not_found(name));
            };
            let moved = font.glyph_order.remove(from);
            let to = (*to).min(font.glyph_order.len());
            font.glyph_order.insert(to, moved);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::MoveGlyph {
                    name: name.clone(),
                    to: from,
                },
            ))
        }
        Op::SetStrokes { glyph, strokes } => {
            for s in strokes {
                s.validate()?;
            }
            let mut ids = std::collections::BTreeSet::new();
            for s in strokes {
                if !ids.insert(&s.id) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("duplicate stroke id `{}`", s.id),
                    ));
                }
            }
            let g = font.glyph_mut(glyph)?;
            if g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is baked; its outline is the truth"),
                )
                .with_hint("Run `glyph unbake` first to edit strokes again."));
            }
            let prev = g.clone();
            // Shorthand such as `arc(…)` is stored as the curves that it stands for.
            g.strokes = strokes
                .iter()
                .map(|s| {
                    Ok(Stroke {
                        skeleton: s.skeleton.without_shorthand()?,
                        ..s.clone()
                    })
                })
                .collect::<Result<_>>()?;
            mark_designed(g);
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetSegmentCurve {
            glyph,
            handle,
            curve,
        } => {
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            match crate::editing::set_segment_curve(g, handle, *curve)? {
                crate::editing::Moved::Strokes(strokes) => {
                    g.strokes = strokes;
                    mark_designed(g);
                    if let Err(e) = reexpand(font, glyph) {
                        font.insert_glyph(prev);
                        return Err(e);
                    }
                }
                crate::editing::Moved::Outline(outline) => {
                    g.outline = outline;
                }
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetGlyphPen { glyph, pen } => {
            if let Some(p) = pen {
                p.validate()?;
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.pen = pen.clone();
            // Choosing a pen is a design decision. Clearing one only chooses
            // which pen draws, so the drawing keeps its status. The pen of a
            // placeholder comes from the template, so clearing it accepts the
            // placeholder, as `glyph derive` does.
            if pen.is_some() {
                g.status = GlyphStatus::Designed;
            } else if g.status == GlyphStatus::Placeholder && !g.strokes.is_empty() {
                g.status = GlyphStatus::Derived;
            }
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetGlyphJoins { glyph, joins } => {
            let g = font.glyph_mut(glyph)?;
            let prev = g.joins;
            g.joins = *joins;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::SetGlyphJoins {
                    glyph: glyph.clone(),
                    joins: prev,
                },
            ))
        }
        Op::SetGlyphApex { glyph, apex } => {
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.apex = *apex;
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetPenScale {
            glyph,
            scale,
            at_most,
        } => {
            if let Some(s) = scale {
                crate::model::validate_pen_scale(*s)?;
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            // A whole pen is stored as no scale at all, so there is only one way to
            // write it.
            g.pen_scale = scale.filter(|s| (s - 1.0).abs() > 1e-9);
            g.pen_scale_at_most = *at_most;
            // A ligature that follows its letters sets them by the white
            // that its pen needs, so a new pen places them again.
            let follows = g.composed
                && g.ligature_of.len() > 1
                && !crate::code_ligatures::is_code_glyph(g)
                && crate::compose::ligature_drawing(g)
                    == crate::compose::LigatureDrawing::SideBySide;
            if follows {
                let now = g.clone();
                if let Ok(mut placed) = crate::compose::redraw_ligature(font, &now) {
                    placed.pen_scale = now.pen_scale;
                    placed.pen_scale_at_most = now.pen_scale_at_most;
                    font.insert_glyph(placed);
                }
            }
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::TransformGlyph {
            glyph,
            scale_x,
            scale_y,
            about,
        } => {
            let prev = font.glyph(glyph)?.clone();
            if let Err(e) =
                crate::glyph_transform::transform(font, glyph, *scale_x, *scale_y, *about)
            {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetSidebearings { glyph, left, right } => {
            let before = font.glyph(glyph)?;
            // A letter that is drawn to join is spaced beside its body. The strokes
            // that enter and leave it are stretched or trimmed to the new edges.
            if let Some(mut g) = crate::cursive::respaced_by_joins(font, before, *left, *right)? {
                if let Some(width) = font.monospace {
                    let sides = crate::spacing::sidebearings_of(font, before)?;
                    g.advance = in_cell(width, before.advance, g.advance, sides, *left)?;
                }
                g.advance = crate::stored_outline::on_grid(g.advance);
                width_of(glyph, g.advance)?;
                let prev = before.clone();
                *font.glyph_mut(glyph)? = g;
                if let Err(e) = reexpand(font, glyph) {
                    font.insert_glyph(prev);
                    return Err(e);
                }
                return Ok((
                    Reply::Glyph {
                        glyph: Box::new(font.glyph(glyph)?.clone()),
                    },
                    Op::RestoreGlyph { glyph: prev },
                ));
            }
            let Some((current_left, current_right)) = before.sidebearings()? else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` has no outline to space"),
                )
                .with_hint("Derive or draw it first."));
            };
            // In a monospace font the two sides add up to what the cell
            // leaves beside the ink. So one side given names the other, and
            // the glyph moves in its cell.
            let beside = current_left + current_right;
            let (new_left, new_right) = match (font.monospace, left, right) {
                (Some(_), Some(l), None) => (*l, beside - l),
                (Some(_), None, Some(r)) => (beside - r, *r),
                _ => (left.unwrap_or(current_left), right.unwrap_or(current_right)),
            };
            // The advance moves by as much as each side moves, so a side that stays
            // as it is leaves the advance exact. Summing up an ink box measured in
            // fractions (a part placed scaled, as ゃ places や) would move a
            // full-width glyph off the em by a rounding error.
            let mut advance =
                before.advance + (new_left - current_left) + (new_right - current_right);
            // In a monospace font the sides only move the glyph in its cell.
            if let Some(width) = font.monospace {
                let sides = Some((current_left, current_right));
                advance = in_cell(width, before.advance, advance, sides, *left)?;
            }
            // A fractional sidebearing (from a spacing step that scaled each side)
            // adds up to a fractional advance. The advance is put on the outline grid,
            // as the drawing inside it is, so the file holds no floating-point noise.
            advance = crate::stored_outline::on_grid(advance);
            width_of(glyph, advance)?;
            let shift = new_left - current_left;
            let held = hold_users_in_place(font, glyph, shift, following)?;
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.shift_x(shift)?;
            g.advance = advance;
            let reply = Reply::Glyph {
                glyph: Box::new(g.clone()),
            };
            let inverse = if held.is_empty() {
                Op::RestoreGlyph { glyph: prev }
            } else {
                Op::Batch {
                    label: None,
                    ops: std::iter::once(prev)
                        .chain(held)
                        .map(|glyph| Op::RestoreGlyph { glyph })
                        .collect(),
                }
            };
            Ok((reply, inverse))
        }
        Op::SetAdvance { glyph, advance } => {
            if let Some(width) = font.monospace
                && *advance != width
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("the font is monospace: every glyph advances {width}"),
                )
                .with_hint("Run `font set-monospace --off` to change advances one by one, or `font set-monospace --advance <width>` to change all of them."));
            }
            validate_advance(*advance)?;
            let g = font.glyph_mut(glyph)?;
            let prev = g.advance;
            g.advance = *advance;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::SetAdvance {
                    glyph: glyph.clone(),
                    advance: prev,
                },
            ))
        }
        Op::SetUnicodes { glyph, unicodes } => {
            let g = font.glyph_mut(glyph)?;
            let prev = std::mem::replace(&mut g.unicodes, unicodes.clone());
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::SetUnicodes {
                    glyph: glyph.clone(),
                    unicodes: prev,
                },
            ))
        }
        Op::SetComponents { glyph, components } => {
            for c in components {
                c.validate()?;
                if !font.glyphs.contains_key(&c.base) {
                    return Err(glyph_not_found(&c.base));
                }
                if c.base == *glyph {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("glyph `{glyph}` cannot contain itself"),
                    ));
                }
            }
            let g = font.glyph_mut(glyph)?;
            if g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is baked; unbake it to build it from components"),
                ));
            }
            let prev = g.clone();
            g.components = components.clone();
            // A placeholder that is built from other glyphs is drawn now. It no
            // longer waits, greyed out, for strokes that it does not need.
            if g.status == GlyphStatus::Placeholder
                && g.strokes.is_empty()
                && !components.is_empty()
            {
                g.status = GlyphStatus::Designed;
            }
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::ComposeFromLetter {
            glyph,
            from,
            tweaks,
        } => {
            let (strokes, source_advance) = {
                let source = crate::compose_from_letter::source_of(font, from)?;
                (
                    crate::compose_from_letter::tweaked_strokes(font, source, tweaks)?,
                    source.advance,
                )
            };
            // The same checks that SetStrokes makes: unique ids and valid strokes.
            for s in &strokes {
                s.validate()?;
            }
            let mut ids = std::collections::BTreeSet::new();
            for s in &strokes {
                if !ids.insert(&s.id) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("duplicate stroke id `{}`", s.id),
                    ));
                }
            }
            let added = !font.glyphs.contains_key(glyph);
            let prev = if added {
                validate_advance(source_advance)?;
                font.insert_glyph(Glyph::new(glyph.clone(), Vec::new(), source_advance));
                None
            } else {
                let g = font.glyph(glyph)?;
                if g.baked {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("glyph `{glyph}` is baked; its outline is the truth"),
                    )
                    .with_hint("Run `glyph unbake` first, so strokes draw it again."));
                }
                Some(g.clone())
            };
            let g = font.glyph_mut(glyph)?;
            g.strokes = strokes
                .iter()
                .map(|s| {
                    Ok(Stroke {
                        skeleton: s.skeleton.without_shorthand()?,
                        ..s.clone()
                    })
                })
                .collect::<Result<_>>()?;
            mark_designed(g);
            if let Err(e) = reexpand(font, glyph) {
                match (added, prev) {
                    (true, _) => {
                        font.remove_glyph(glyph);
                    }
                    (false, Some(prev)) => {
                        font.insert_glyph(prev);
                    }
                    (false, None) => {}
                }
                return Err(e);
            }
            let inverse = match (added, prev) {
                (true, _) => Op::DeleteGlyph {
                    name: glyph.clone(),
                },
                (false, Some(prev)) => Op::RestoreGlyph { glyph: prev },
                (false, None) => unreachable!("a replaced glyph always keeps its previous drawing"),
            };
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                inverse,
            ))
        }
        Op::SetStructure { glyph, structure } => {
            let prev = font.glyph(glyph)?.clone();
            let inverse = match structure {
                Some(text) => match crate::han_compose::set_structure(font, glyph, text)? {
                    // Only the version moved, so only the version goes back.
                    crate::han_compose::Laid::VersionOnly => Op::SetLayoutEngine {
                        glyph: glyph.clone(),
                        layout_engine: prev.layout_engine,
                    },
                    crate::han_compose::Laid::Drawn => Op::RestoreGlyph { glyph: prev },
                },
                None => {
                    let g = font.glyph_mut(glyph)?;
                    g.structure = None;
                    g.layout_engine = 0;
                    Op::RestoreGlyph { glyph: prev }
                }
            };
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                inverse,
            ))
        }
        Op::SetLayoutEngine {
            glyph,
            layout_engine,
        } => {
            let g = font.glyph_mut(glyph)?;
            let prev = std::mem::replace(&mut g.layout_engine, *layout_engine);
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::SetLayoutEngine {
                    glyph: glyph.clone(),
                    layout_engine: prev,
                },
            ))
        }
        Op::SetPositionForm { glyph, form } => {
            if let Some(form) = form {
                if !font.glyphs.contains_key(&form.of) {
                    return Err(glyph_not_found(&form.of));
                }
                if form.of == *glyph {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("glyph `{glyph}` cannot be a form of itself"),
                    )
                    .with_hint("Name the glyph this one is a form of, e.g. `glyph position-form uni6C35 --of uni6C34 --position left`."));
                }
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.position_form.take();
            g.position_form = form.clone();
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::SetPositionForm {
                    glyph: glyph.clone(),
                    form: prev,
                },
            ))
        }
        Op::SetShapes { glyph, shapes } => {
            crate::shapes::validate_all(shapes)?;
            let g = font.glyph_mut(glyph)?;
            if g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is baked; its outline is the truth"),
                )
                .with_hint("Run `glyph unbake` first, so its strokes and shapes draw it."));
            }
            let prev = g.clone();
            g.shapes = shapes.clone();
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetLigature {
            glyph,
            components,
            kind,
        } => {
            if components.len() == 1 {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "a ligature replaces at least two glyphs",
                )
                .with_hint("Name two or more glyphs, or none to make it an ordinary glyph."));
            }
            if components.is_empty() && *kind == LigatureKind::WholeWord {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "a whole-word ligature needs the glyphs it replaces",
                )
                .with_hint(format!(
                    "Name the word's glyphs in order, as in `glyph set-ligature {glyph} --of ge-cy,a-cy,ze-cy --whole-word`."
                )));
            }
            for c in components {
                if !font.glyphs.contains_key(c) {
                    return Err(glyph_not_found(c));
                }
                if c == glyph {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("glyph `{glyph}` cannot be a ligature of itself"),
                    ));
                }
            }
            let cell = font.monospace;
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.ligature_of = components.clone();
            g.ligature_kind = *kind;
            let mut inverse = Op::RestoreGlyph {
                glyph: prev.clone(),
            };
            // In a monospace font a ligature of a word ships on the grid:
            // its advance is the cell, and spacers follow it. A glyph that
            // stops being one is as wide as its letters again.
            if let Some(cell) = cell {
                let (was, is) = (
                    crate::code_ligatures::is_word_ligature(&prev),
                    crate::code_ligatures::is_word_ligature(g),
                );
                if is {
                    g.advance = cell;
                } else if was && prev.advance == cell {
                    g.advance = cell * prev.ligature_of.len() as f64;
                }
                let reply = g.clone();
                if is && !font.glyphs.contains_key(crate::code_ligatures::SPACER) {
                    font.insert_glyph(crate::code_ligatures::spacer(cell));
                    inverse = Op::Batch {
                        label: None,
                        ops: vec![
                            inverse,
                            Op::DeleteGlyph {
                                name: crate::code_ligatures::SPACER.to_owned(),
                            },
                        ],
                    };
                }
                return Ok((
                    Reply::Glyph {
                        glyph: Box::new(reply),
                    },
                    inverse,
                ));
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                inverse,
            ))
        }
        Op::SetAlternate { glyph, alternate } => {
            if let Some(alternate) = alternate {
                crate::alternates::validate_alternate(font, glyph, alternate)?;
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.alternate = alternate.clone();
            // An unencoded glyph that becomes an alternate is now set on the lines
            // (or no longer is), so its round dots follow the overshoot. A drawing
            // that fails leaves the glyph as it was, as in every other arm.
            if crate::round_dots::set_in_text(g) != crate::round_dots::set_in_text(&prev)
                && let Err(e) = reexpand(font, glyph)
            {
                font.insert_glyph(prev);
                return Err(e);
            }
            let g = font.glyph(glyph)?;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetFeatureName { feature, name } => {
            if let Some(name) = name {
                crate::alternates::validate_feature_name(*feature, name)?;
            }
            let tag = feature.tag();
            let prev = match name {
                Some(name) => font.feature_names.insert(tag, name.trim().to_owned()),
                None => font.feature_names.remove(&tag),
            };
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetFeatureName {
                    feature: *feature,
                    name: prev,
                },
            ))
        }
        Op::SetVertical { on } => Ok(crate::vertical::set_vertical(font, *on)),
        Op::SetProportional { glyph, advance } => {
            crate::proportional::apply_set(font, glyph, advance.as_ref())
        }
        Op::SetVerticalKern {
            upper,
            lower,
            value,
            by_hand,
        } => crate::vertical_kerning::apply_set(font, upper, lower, *value, *by_hand),
        Op::SetAnchors { glyph, anchors } => {
            for a in anchors {
                if a.name.trim().is_empty() {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "anchor name must not be empty",
                    ));
                }
            }
            // The marks of a baked glyph are found among its shapes, so an anchor
            // that names one moves the mark (see `mark_seating::baked_marks`).
            if let Some((prev, _)) = crate::mark_seating::set_baked_anchors(font, glyph, anchors)? {
                return Ok((
                    Reply::Glyph {
                        glyph: Box::new(font.glyph(glyph)?.clone()),
                    },
                    Op::RestoreGlyph { glyph: prev },
                ));
            }
            let g = font.glyph_mut(glyph)?;
            let prev = std::mem::replace(&mut g.anchors, anchors.clone());
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::SetAnchors {
                    glyph: glyph.clone(),
                    anchors: prev,
                },
            ))
        }
        Op::SetShaping { glyph, shaping } => {
            // A descriptor on a name with no letter before a dot never reaches
            // the feature code. The op reports that here rather than write a value
            // that nothing reads.
            if shaping.is_some() && joining_base(glyph).is_none() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{glyph}` names no letter to join from"),
                )
                .with_hint(
                    "Name the form `<letter>.init`, `<letter>.medi`, `<letter>.fina` or `<letter>.isol`, or leave it off.",
                ));
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.shaping = *shaping;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetReordering { glyph, reordering } => {
            // The descriptor's own rules are checked before anything is written:
            // one kind of form, a letter that it is a form of, and two consonants for
            // a conjunct. A refused form therefore leaves the glyph as it was.
            // Whether the letters are in the font is for `check` to report.
            if let Some(form) = reordering {
                form.validate(glyph)?;
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.reordering = reordering.clone();
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::Bake { glyph } => {
            let g = font.glyph_mut(glyph)?;
            if g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is already baked"),
                ));
            }
            let prev = g.clone();
            g.baked = true;
            if g.status != GlyphStatus::Designed {
                g.status = GlyphStatus::Designed;
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::Unbake { glyph } => {
            let g = font.glyph_mut(glyph)?;
            if !g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is not baked"),
                ));
            }
            let prev = g.clone();
            g.baked = false;
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::ExtractStrokes { glyph } => {
            let g = font.glyph(glyph)?;
            if !g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is not baked; its strokes already drive it"),
                )
                .with_hint(
                    "Run `glyph bake` first if the outline is what you mean to learn from.",
                ));
            }
            let pen = g.pen.clone().unwrap_or_else(|| font.style.pen.clone());
            let strokes: Vec<Stroke> = crate::skeleton::extract_strokes(&g.outline, &pen)?
                .into_iter()
                .map(|e| e.stroke)
                .collect();
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.strokes = strokes;
            g.baked = false;
            g.status = if g.pen.is_some() {
                GlyphStatus::Designed
            } else {
                GlyphStatus::Derived
            };
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::DeriveGlyph { glyph } => {
            let g = font.glyph_mut(glyph)?;
            if g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is baked; its outline is the truth"),
                )
                .with_hint("Run `glyph unbake` first."));
            }
            // Strokes, other glyphs placed as components, or shapes: each
            // of these draws the glyph, so a glyph with any of them can be accepted.
            // A space has nothing that draws it, and it is accepted as it is.
            if g.strokes.is_empty()
                && g.components.is_empty()
                && g.shapes.is_empty()
                && !blank_by_nature(g)
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` has nothing to derive from"),
                )
                .with_hint(
                    "Run `glyph set-skeleton` to draw it, or `glyph set-components` to build it from other glyphs.",
                ));
            }
            let prev = g.clone();
            g.pen = None;
            g.status = GlyphStatus::Derived;
            reexpand(font, glyph)?;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::Batch { label, ops } => {
            let mut inverses = Vec::with_capacity(ops.len());
            let mut glyphs = std::collections::BTreeSet::new();
            // A run that draws the joined forms places every form itself. While
            // its ops apply, loveletter does not update the forms of any letter.
            let followed_joins = following.draws_joins;
            let draws_joins =
                !followed_joins && crate::cursive::label_draws_joins(label.as_deref());
            following.draws_joins = followed_joins || draws_joins;
            // Such a run restores a letter and then each of its forms. The
            // variants of what it changed are drawn once, at the end of the run, not
            // with every op (see `natural_variation::follow_glyphs`). A
            // glyph that is restored unchanged needs no new variants.
            let mut changed_drawings: Vec<String> = Vec::new();
            // The inverse of a recorded change ends with a step that restores the glyphs
            // that its follows drew, as they were (see `natural_variation::as_they_were`).
            // That step applies last, after everything that the rest draws.
            let (ops, as_they_were) = match ops.split_last() {
                Some((last, rest)) if crate::natural_variation::is_as_they_were(last) => {
                    (rest, Some(last))
                }
                _ => (&ops[..], None),
            };
            // In that step, a variant that should be taken out but is not there (the
            // rest of the undo already took it out) is left as it is.
            let takes_out_only_what_is_there =
                crate::natural_variation::is_as_they_were_label(label.as_deref());
            // A batch that puts recorded glyphs back names them all here,
            // before its first op applies: a follow of an early op then
            // leaves alone a glyph that a later op puts back.
            if following.puts_back {
                note_put_back(ops, &mut following.put_back_by_the_batch);
                if let Some(step) = as_they_were {
                    note_put_back(
                        std::slice::from_ref(step),
                        &mut following.put_back_by_the_batch,
                    );
                }
            }
            // The composed characters that the ops move, and the users of what
            // they change, are followed once at the end of the batch, not after
            // every op. Otherwise a batch that sets a pen scale on thousands of parts
            // would lay out every user again after each part (see `han_compose::
            // follow_deferred` and `redraw_deferred_users`). An outer batch,
            // or a rebuild, that already defers them keeps the deferral.
            let owns_deferral = following.deferred_han.is_none();
            if owns_deferral {
                following.deferred_han = Some(Default::default());
                following.deferred_users = Some(Default::default());
            }
            // A batch that only accepts drawings (`glyph derive --all`) also
            // lets the joined forms and the variants wait. They are drawn
            // together before the first op that reads one, and at the batch's
            // end, not after every op (see `follow_drawings_together`). An op
            // of such a batch reads only its own glyph and the glyphs that
            // this glyph places:
            // - before an op on a form or a variant, the ones that wait are
            //   drawn, so the op finds its glyph as it would have without
            //   the wait;
            // - a glyph that places a form or a variant drawn after it is
            //   drawn again at the batch's end, as a user of a changed glyph.
            // Any other batch follows each op at once, as before: an op of it
            // may edit a form by hand.
            let defers_drawings = owns_deferral
                && !following.draws_joins
                && following.deferred_drawings.is_none()
                && accepts_drawings_only(ops);
            if defers_drawings {
                following.deferred_drawings = Some(Vec::new());
            }
            // What the forms and the variants drawn on the way replaced, for
            // taking the batch back when an op fails.
            let mut followed: Vec<Followed> = Vec::new();
            let applied = crate::timing::timed_sized(
                &format!("apply batch {}", label.as_deref().unwrap_or("")),
                || -> Result<()> {
                    for chunk in runs_up_to_followed(font, ops, defers_drawings)
                        .into_iter()
                        .flat_map(|run| run.chunks(DRAWN_AHEAD))
                    {
                        // The forms and the variants that wait are drawn before
                        // the chunk draws its own glyphs in advance.
                        if defers_drawings
                            && chunk
                                .first()
                                .is_some_and(|op| accepts_a_followed_drawing(font, op))
                            && let Some(run) =
                                follow_drawings_together(font, following, inverses.len())
                        {
                            glyphs.extend(run.names.iter().cloned());
                            followed.push(run);
                        }
                        // A chunk that only lays characters out changes no
                        // statement of a form and no code point. So the parts
                        // are read once for the chunk, not once per character.
                        let parts =
                            lays_out_only(chunk).then(|| crate::han_structure::read_parts(font));
                        STAGE_AHEAD.tallied(|| {
                            draw_ahead_with(font, chunk, str::to_owned, parts.as_ref())
                        });
                        for op in chunk {
                            if takes_out_only_what_is_there
                                && matches!(op, Op::DeleteGlyph { name } if !font.glyphs.contains_key(name))
                            {
                                continue;
                            }
                            if defers_drawings
                                && accepts_a_followed_drawing(font, op)
                                && let Some(run) =
                                    follow_drawings_together(font, following, inverses.len())
                            {
                                glyphs.extend(run.names.iter().cloned());
                                followed.push(run);
                            }
                            if draws_joins {
                                match op {
                                    Op::RestoreGlyph { glyph }
                                        if font.glyphs.get(&glyph.name) == Some(glyph) => {}
                                    Op::RestoreGlyph { glyph } => {
                                        changed_drawings.push(glyph.name.clone());
                                    }
                                    Op::DeleteGlyph { name }
                                    | Op::SetAnchors { glyph: name, .. } => {
                                        changed_drawings.push(name.clone());
                                    }
                                    _ => {}
                                }
                            }
                            let at: *const Font = font;
                            let applied = match &parts {
                                Some(parts) => {
                                    crate::han_structure::with_parts_read_in(parts, at, || {
                                        apply_following(font, op, following)
                                    })
                                }
                                None => apply_following(font, op, following),
                            };
                            match applied {
                                Ok((reply, inverse)) => {
                                    let names = match reply {
                                        Reply::Changed { glyphs: names } => names,
                                        Reply::Glyph { glyph } => vec![glyph.name],
                                    };
                                    // The forms and the variants of what the op
                                    // drew wait.
                                    if following.deferred_drawings.is_some()
                                        && moved_what_follows(font, op, &inverse)
                                        && let Some(waiting) = &mut following.deferred_drawings
                                    {
                                        waiting.extend(names.iter().cloned());
                                    }
                                    glyphs.extend(names);
                                    // An op that found a form or a variant
                                    // just as the follow of its letter drew
                                    // it changed nothing. Its inverse would
                                    // put the glyph back as it already
                                    // stands, so the batch's inverse leaves
                                    // it out.
                                    if !(defers_drawings
                                        && left_what_a_follow_drew(font, op, &inverse))
                                    {
                                        inverses.push(inverse);
                                    }
                                }
                                Err(e) => {
                                    // Undo the ops that already applied, so the font is untouched.
                                    take_back(
                                        font,
                                        &inverses,
                                        std::mem::take(&mut followed),
                                        following,
                                    )?;
                                    return Err(e);
                                }
                            }
                        }
                    }
                    // The forms and the variants of the last ops.
                    if defers_drawings
                        && let Some(run) = follow_drawings_together(font, following, inverses.len())
                    {
                        glyphs.extend(run.names.iter().cloned());
                        followed.push(run);
                    }
                    Ok(())
                },
                |_| format!("{} ops", ops.len()),
            );
            following.draws_joins = followed_joins;
            if !followed_joins && owns_deferral {
                report_stages();
            }
            if let Err(e) = applied {
                if owns_deferral {
                    following.deferred_han = None;
                    following.deferred_users = None;
                }
                if defers_drawings {
                    following.deferred_drawings = None;
                }
                return Err(e);
            }
            // From here on, what is drawn late is followed by its forms and
            // its variants at once.
            if defers_drawings {
                following.deferred_drawings = None;
            }
            // Everything that the ops moved is followed once here:
            // - the characters that are laid out again join the reply, and the
            //   inverse puts them back;
            // - the users that are drawn again join the reply (undoing the change
            //   draws them the same way);
            // - what follows a drawing (its vertical form, its joined forms, its
            //   variants) follows those glyphs too.
            let mut relaid: Vec<Op> = Vec::new();
            if owns_deferral {
                relaid = STAGE_HAN.tallied(|| crate::han_compose::follow_deferred(font, following));
                let late = follow_late(font, &relaid, following, followed_joins || draws_joins);
                glyphs.extend(late);
                if !followed_joins {
                    STAGE_HAN.report();
                    STAGE_USERS.report();
                    STAGE_VERTICAL.report();
                    STAGE_FORMS.report();
                    STAGE_VARIANTS.report();
                }
            }
            if draws_joins {
                let varied = STAGE_VARIANTS.tallied(|| {
                    crate::natural_variation::follow_glyphs(font, &changed_drawings, following)
                });
                glyphs.extend(varied);
                STAGE_VARIANTS.report();
            }
            // The step puts back what the follows drew, as recorded, and nothing
            // follows it again. Otherwise a joined letter that the step restores would
            // have its forms and variants drawn over the ones that the step restores
            // after it.
            let put_back = as_they_were.map(|step| {
                let followed = std::mem::replace(&mut following.draws_joins, true);
                let applied = apply_following(font, step, following);
                following.draws_joins = followed;
                applied
            });
            let last_word = match put_back {
                Some(applied) => match applied {
                    Ok((reply, inverse)) => {
                        match reply {
                            Reply::Changed { glyphs: names } => glyphs.extend(names),
                            Reply::Glyph { glyph } => {
                                glyphs.insert(glyph.name);
                            }
                        }
                        Some(inverse)
                    }
                    Err(e) => {
                        take_back(font, &inverses, followed, following)?;
                        return Err(e);
                    }
                },
                None => None,
            };
            // The check runs once the batch is through, not after each op. The batch
            // of a run sets thousands of pairs, and reading the whole font after
            // each one took a third of the time of `kern auto` in a debug build.
            following.debug_check(font);
            // Undo takes the run back in the opposite order. First come the
            // characters that the follows laid out again at the run's end, then
            // each op, the last one first. So each glyph comes back to the state
            // that it had before the run, even one that an op set and the end
            // laid out again. An undo leaves a glyph that it put back as
            // recorded (see `dependents::DeferredHan::put_back`): the parts
            // that it puts back afterwards do not lay that glyph out again.
            let mut back = relaid;
            back.extend(inverses.into_iter().rev());
            // The inverse of the step comes last. Whatever is put back before
            // it, the variants that it set win again.
            back.extend(last_word);
            Ok((
                Reply::Changed {
                    glyphs: glyphs.into_iter().collect(),
                },
                Op::Batch {
                    label: label.clone(),
                    ops: back,
                },
            ))
        }
        Op::SetBackground { glyph, background } => {
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.background = background.clone();
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetForeground { glyph, foreground } => {
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.foreground = foreground.clone();
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetLayers { glyph, layers } => {
            // Contours in canonical form, so the reply matches a reload from disk.
            let layers = layers
                .iter()
                .map(|l| {
                    Ok(ColorLayer {
                        color: l.color,
                        gradient: l.gradient,
                        alpha: l.alpha,
                        outline: l
                            .outline
                            .iter()
                            .map(|c| {
                                Ok(Contour {
                                    path: SvgPath::from_bezpath(&c.path.to_bezpath()?),
                                })
                            })
                            .collect::<Result<Vec<_>>>()?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            for layer in &layers {
                layer.validate()?;
            }
            let g = font.glyph_mut(glyph)?;
            let prev = g.clone();
            g.layers = layers;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetOutline { glyph, outline } => {
            // Store the canonical serialization so the reply matches what a
            // reload from disk reports, whatever spacing the caller used.
            let outline = outline
                .iter()
                .map(|c| {
                    Ok(Contour {
                        path: SvgPath::from_bezpath(&c.path.to_bezpath()?),
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            let g = font.glyph_mut(glyph)?;
            if !g.baked {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is not baked; strokes drive its outline"),
                )
                .with_hint("Run `glyph bake` first, or edit the strokes instead."));
            }
            let prev = g.clone();
            g.outline = outline;
            g.status = GlyphStatus::Designed;
            Ok((
                Reply::Glyph {
                    glyph: Box::new(g.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetOverrides { glyph, overrides } => {
            crate::outline_overrides::validate(overrides)?;
            let g = font.glyph_mut(glyph)?;
            if g.baked && !overrides.is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("glyph `{glyph}` is baked; its outline is the source"),
                )
                .with_hint(format!(
                    "Edit the outline with `glyph set-outline {glyph}`, or run `glyph unbake {glyph}` first."
                )));
            }
            let prev = g.clone();
            g.overrides = overrides.clone();
            if let Err(e) = reexpand(font, glyph) {
                font.insert_glyph(prev);
                return Err(e);
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::RestoreGlyph { glyph: prev },
            ))
        }
        Op::SetNaturalVariation { variation } => {
            crate::natural_variation::apply_setting(font, *variation)
        }
        Op::SetJoinAlternates { alternates } => {
            let prev = std::mem::replace(&mut font.join_alternates, alternates.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetJoinAlternates { alternates: prev },
            ))
        }
        Op::SetDrawEngine { engine } => {
            let prev = std::mem::replace(&mut font.draw_engine, *engine);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetDrawEngine { engine: prev },
            ))
        }
        Op::SetJoinEngine { engine } => {
            let prev = std::mem::replace(&mut font.join_engine, *engine);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetJoinEngine { engine: prev },
            ))
        }
        Op::SetJoinStyle { style } => {
            if let Some(s) = style {
                s.validate()?;
            }
            let prev = std::mem::replace(&mut font.join_style, *style);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetJoinStyle { style: prev },
            ))
        }
        Op::SetJoinMark { left, right, mark } => {
            if let Some(m) = mark
                && (m.left != *left || m.right != *right)
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "a mark on `{}`·`{}` cannot be set on `{left}`·`{right}`",
                        m.left, m.right
                    ),
                ));
            }
            let at = font
                .join_marks
                .iter()
                .position(|m| m.left == *left && m.right == *right);
            let prev = match (at, mark) {
                (Some(i), Some(m)) => Some(std::mem::replace(&mut font.join_marks[i], m.clone())),
                (Some(i), None) => Some(font.join_marks.remove(i)),
                (None, Some(m)) => {
                    font.join_marks.push(m.clone());
                    None
                }
                (None, None) => None,
            };
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetJoinMark {
                    left: left.clone(),
                    right: right.clone(),
                    mark: prev,
                },
            ))
        }
        Op::SetKernMark { left, right, mark } => {
            crate::kern_marks::apply_mark(font, left, right, mark.as_ref())
        }
        Op::SetReferenceMark { font: file, mark } => {
            if let Some(m) = mark
                && m.font != *file
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("a mark on `{}` cannot be set on `{file}`", m.font),
                ));
            }
            let at = font.reference_marks.iter().position(|m| m.font == *file);
            let prev = match (at, mark) {
                (Some(i), Some(m)) => {
                    Some(std::mem::replace(&mut font.reference_marks[i], m.clone()))
                }
                (Some(i), None) => Some(font.reference_marks.remove(i)),
                (None, Some(m)) => {
                    font.reference_marks.push(m.clone());
                    None
                }
                (None, None) => None,
            };
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetReferenceMark {
                    font: file.clone(),
                    mark: prev,
                },
            ))
        }
        Op::SetJoinWeights { weights } => {
            if let Some(w) = weights {
                w.validate()?;
            }
            let prev = std::mem::replace(&mut font.join_weights, weights.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetJoinWeights { weights: prev },
            ))
        }
        Op::SetExitReach { glyph, reach } => {
            if reach.is_some_and(|r| !(r.is_finite() && r >= 0.0)) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "an exit reach must be a finite number of 0 or more font units",
                ));
            }
            let g = font.glyph(glyph)?;
            if !crate::cursive::joinable(g) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{glyph}` is not a letter that joins"),
                )
                .with_hint("Name a lowercase letter or a capital that leads."));
            }
            let prev = font.exit_reaches.get(glyph).copied();
            match reach {
                Some(r) if *r > 0.0 => {
                    font.exit_reaches.insert(glyph.clone(), *r);
                }
                _ => {
                    font.exit_reaches.remove(glyph);
                }
            }
            Ok((
                Reply::Glyph {
                    glyph: Box::new(font.glyph(glyph)?.clone()),
                },
                Op::SetExitReach {
                    glyph: glyph.clone(),
                    reach: prev,
                },
            ))
        }
        Op::SetVoice { voice } => {
            if let Some(v) = voice {
                v.validate()?;
            }
            let prev = std::mem::replace(&mut font.voice, *voice);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetVoice { voice: prev },
            ))
        }
        Op::SetSpacing { run } => {
            if let Some(run) = run {
                run.validate()?;
            }
            let prev = std::mem::replace(&mut font.spacing, *run);
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetSpacing { run: prev },
            ))
        }
        Op::SetAutoKerning { run } => {
            if let Some(run) = run {
                run.validate()?;
            }
            let prev = std::mem::replace(&mut font.auto_kerning, run.clone());
            Ok((
                Reply::Changed { glyphs: vec![] },
                Op::SetAutoKerning { run: prev },
            ))
        }
        Op::SetKern {
            left,
            right,
            value,
            by_hand,
        } => {
            for side in [left, right] {
                if !side.starts_with("public.kern") {
                    font.glyph(side)?;
                }
            }
            if let Some(v) = value
                && !v.is_finite()
            {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "kern value must be a number",
                ));
            }
            let prev = font.kerning.get(left).and_then(|r| r.get(right)).copied();
            let prev_by_hand = font.kerned_by_hand(left, right);
            match value {
                Some(v) => {
                    font.kerning
                        .entry(left.clone())
                        .or_default()
                        .insert(right.clone(), *v);
                }
                None => {
                    if let Some(row) = font.kerning.get_mut(left) {
                        row.remove(right);
                        if row.is_empty() {
                            font.kerning.remove(left);
                        }
                    }
                }
            }
            if value.is_some() && *by_hand {
                font.hand_kerning
                    .entry(left.clone())
                    .or_default()
                    .insert(right.clone());
            } else if let Some(rights) = font.hand_kerning.get_mut(left) {
                rights.remove(right);
                if rights.is_empty() {
                    font.hand_kerning.remove(left);
                }
            }
            Ok((
                Reply::Changed {
                    glyphs: vec![left.clone(), right.clone()],
                },
                Op::SetKern {
                    left: left.clone(),
                    right: right.clone(),
                    value: prev,
                    by_hand: prev_by_hand,
                },
            ))
        }
        Op::SetGroup { name, members } => {
            if name.trim().is_empty() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "group name must not be empty",
                ));
            }
            for m in members {
                font.glyph(m)?;
            }
            let prev = font.groups.get(name).cloned().unwrap_or_default();
            if members.is_empty() {
                font.groups.remove(name);
            } else {
                font.groups.insert(name.clone(), members.clone());
            }
            Ok((
                Reply::Changed {
                    glyphs: members.clone(),
                },
                Op::SetGroup {
                    name: name.clone(),
                    members: prev,
                },
            ))
        }
        Op::SetNote { id, note } => {
            if let Some(note) = note {
                if note.id != *id {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("the note says it is {}, not {id}", note.id),
                    ));
                }
                note.validate()?;
            }
            let at = font.notes.iter().position(|n| n.id == *id);
            let prev = at.map(|i| font.notes[i].clone());
            if note.is_none() && prev.is_none() {
                return Err(crate::notes::not_found(*id));
            }
            match (at, note) {
                (Some(i), Some(note)) => font.notes[i] = note.clone(),
                (Some(i), None) => {
                    font.notes.remove(i);
                }
                (None, Some(note)) => {
                    // Notes are kept in id order, so a restored note returns to its place.
                    let i = font.notes.partition_point(|n| n.id < *id);
                    font.notes.insert(i, note.clone());
                }
                (None, None) => {}
            }
            let glyphs = prev
                .iter()
                .chain(note.iter())
                .filter_map(|n| n.target.glyph().map(str::to_owned))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            Ok((
                Reply::Changed { glyphs },
                Op::SetNote {
                    id: *id,
                    note: prev,
                },
            ))
        }
    }
}

/// The width that new sides leave a glyph, checked. The error names the
/// glyph, because a run over the whole font fails on one glyph of thousands.
fn width_of(glyph: &str, advance: f64) -> Result<()> {
    validate_advance(advance).map_err(|e| {
        e.with_detail("glyph", glyph).with_hint(format!(
            "These sides leave `{glyph}` a width below zero. Give it a larger side, or set its width with `glyph set-advance {glyph} --advance 0`."
        ))
    })
}

/// A new ligature in one step: the glyph `name`, made of `parts` in order.
/// It starts as the drawings of the parts side by side, with every piece of each
/// part: strokes, shapes and marks. Stroke ids get the place of the part as a
/// prefix, as in `p1-stem` (see [`crate::compose::side_by_side_ligature`]).
/// The ligature is as wide as the parts put together (or `advance` when given),
/// carries `unicodes`, and is substituted under `kind`. A part without strokes (a
/// baked one) leaves its place empty.
///
/// The ligature follows the pen of the first part, so it draws at the same weight
/// as its letters. It also follows its letters: it is drawn again whenever one of
/// them changes, until a hand edit makes it independent. A width given here counts
/// as such an edit, so the ligature is independent from the start. One undo
/// removes it.
pub fn new_ligature_op(
    font: &Font,
    name: &str,
    parts: &[String],
    kind: crate::model::LigatureKind,
    unicodes: Vec<char>,
    advance: Option<f64>,
) -> Result<Op> {
    validate_glyph_name(name)?;
    if font.glyphs.contains_key(name) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` already exists"),
        )
        .with_detail("glyph", name)
        .with_hint("Pick another name, or `glyph set-ligature` to make the existing glyph one."));
    }
    if parts.len() < 2 {
        return Err(Error::new(
            ErrorCode::Validation,
            "a ligature is made of two or more glyphs",
        )
        .with_hint("Pass the glyphs it replaces in order, e.g. `--ligature-of f,i`."));
    }
    let mut glyph = crate::compose::side_by_side_ligature(font, parts)?;
    glyph.name = name.to_owned();
    if let Some(advance) = advance {
        validate_advance(advance)?;
        glyph.advance = advance;
        glyph.composed = false;
    }
    glyph.unicodes = unicodes;
    glyph.ligature_kind = kind;
    let mut ops = Vec::new();
    // In a monospace font a ligature of a word ships on the grid: its
    // advance is the cell, and spacers follow it.
    if let Some(cell) = font.monospace
        && crate::code_ligatures::is_word_ligature(&glyph)
    {
        glyph.advance = cell;
        if !font.glyphs.contains_key(crate::code_ligatures::SPACER) {
            ops.push(Op::RestoreGlyph {
                glyph: crate::code_ligatures::spacer(cell),
            });
        }
    }
    ops.push(Op::RestoreGlyph { glyph });
    Ok(Op::Batch {
        label: Some(format!("new ligature {name} of {}", parts.join(" "))),
        ops,
    })
}

/// Add or keep: drop every add whose glyph the font already has with the
/// same code points. Sending a batch that adds glyphs a second time (a redrawing
/// script run twice) then keeps what is there instead of failing the whole batch.
/// Returns the remaining ops and the kept names, in order. The ops inside batches
/// are checked too. An add that follows a delete of the same glyph in the same
/// batch is left alone. An add whose name exists with other code points is also
/// left, so it still fails and reports why.
pub fn keep_existing(font: &Font, ops: Vec<Op>) -> (Vec<Op>, Vec<String>) {
    let mut kept = Vec::new();
    let mut deleted = std::collections::BTreeSet::new();
    let ops = keep_existing_in(font, ops, &mut kept, &mut deleted);
    (ops, kept)
}

fn keep_existing_in(
    font: &Font,
    ops: Vec<Op>,
    kept: &mut Vec<String>,
    deleted: &mut std::collections::BTreeSet<String>,
) -> Vec<Op> {
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        match op {
            Op::AddGlyph {
                ref name,
                ref unicodes,
                ..
            } if !deleted.contains(name)
                && font.glyphs.get(name).is_some_and(|g| {
                    let mut have = g.unicodes.clone();
                    let mut want = unicodes.clone();
                    have.sort_unstable();
                    want.sort_unstable();
                    have == want
                }) =>
            {
                kept.push(name.clone());
            }
            Op::DeleteGlyph { ref name } => {
                deleted.insert(name.clone());
                out.push(op);
            }
            Op::Batch { label, ops } => {
                let inner = keep_existing_in(font, ops, kept, deleted);
                if !inner.is_empty() {
                    out.push(Op::Batch { label, ops: inner });
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// A glyph whose every character is a space (U+0020, the ideographic
/// space U+3000). Nothing draws it, so it is finished as it is.
fn blank_by_nature(g: &crate::model::Glyph) -> bool {
    !g.unicodes.is_empty() && g.unicodes.iter().all(|c| c.is_whitespace())
}

/// Accept every placeholder that has strokes into the font, as one change.
/// `glyph derive --all` and Derive All Glyphs in the apps make this same op.
///
/// Each glyph comes after the glyph that a follow draws it from: the letters
/// first, then their joined forms and their variants, then the variants of
/// those forms. Within each of these, the glyphs keep the font's order. The
/// batch then draws the forms and the variants of all the letters together
/// (see `follow_drawings_together`), not those of one letter at a time.
pub fn derive_all_op(font: &Font) -> Result<Op> {
    let mut names: Vec<String> = font
        .ordered_glyphs()
        .filter(|g| {
            g.status == GlyphStatus::Placeholder
                && (!(g.strokes.is_empty() && g.components.is_empty() && g.shapes.is_empty())
                    || blank_by_nature(g))
        })
        .map(|g| g.name.clone())
        .collect();
    if names.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "no placeholder has strokes to derive from",
        )
        .with_hint("Run `glyph list --status placeholder`; draw them with `glyph set-skeleton`."));
    }
    names.sort_by_cached_key(|name| follows_deep(font, name));
    Ok(Op::Batch {
        label: Some(format!("derive {} glyphs", names.len())),
        ops: names
            .into_iter()
            .map(|glyph| Op::DeriveGlyph { glyph })
            .collect(),
    })
}

/// What "Cyrillic uses this pen" in the editors does, for the script of
/// `glyph`. With a pen, the script takes that pen (and keeps the rules that it
/// follows now), and the glyph drops its own pen to follow the script, as one
/// undo step. With no pen, the script follows the font style again.
pub fn script_style_op(font: &Font, glyph: &str, pen: Option<Pen>) -> Result<Op> {
    let g = font.glyph(glyph)?;
    let Some(script) = font.script_of_glyph(g) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{glyph}` belongs to no script"),
        )
        .with_hint("Give it a code point, or set its own pen with `glyph set-pen`."));
    };
    let Some(pen) = pen else {
        return Ok(Op::SetScriptStyle {
            script: script.to_owned(),
            style: None,
        });
    };
    let style = Style {
        pen,
        rules: font.style_of(g).rules.clone(),
    };
    let mut ops = vec![Op::SetScriptStyle {
        script: script.to_owned(),
        style: Some(style),
    }];
    if g.pen.is_some() {
        ops.push(Op::SetGlyphPen {
            glyph: glyph.to_owned(),
            pen: None,
        });
    }
    Ok(Op::Batch {
        label: Some(format!("set {script} style")),
        ops,
    })
}

/// The advance that new sides give a glyph whose advance is `current`, in a
/// monospace font with cell `width`. Sides that move the glyph within its cell (or
/// within the cells that a coding ligature spans) keep its advance, to the half
/// unit that the width of the ink leaves. Any other sides are refused, and the
/// error names the right side that goes with the requested left side.
fn in_cell(
    width: f64,
    current: f64,
    advance: f64,
    sides: Option<(f64, f64)>,
    left: Option<f64>,
) -> Result<f64> {
    for cell in [width, current] {
        if (advance - cell).abs() <= 0.5 {
            return Ok(cell);
        }
    }
    let refused = Error::new(
        ErrorCode::Validation,
        format!("the font is monospace: every glyph advances {width}"),
    );
    Err(match sides {
        Some((current_left, current_right)) => {
            let ink = current - current_left - current_right;
            let left = left.unwrap_or(current_left);
            refused.with_hint(format!(
                "To keep the cell of {current}, this glyph's sides add up to {}: left {left} goes with right {}. Or run `font set-monospace --off` first.",
                (current - ink).round(),
                (current - ink - left).round()
            ))
        }
        None => refused.with_hint("Run `font set-monospace --off` first."),
    })
}

/// The changes that take a glyph out of the kerning before it is deleted. The
/// glyph leaves every class. Every pair that names it, or names a class that held
/// only this glyph, is removed (whether set by hand or not). Pairs go first, so
/// each class still holds the glyph when its pairs are removed.
fn unkern_ops(font: &Font, name: &str) -> Vec<Op> {
    let mut emptied = std::collections::BTreeSet::new();
    let mut classes = Vec::new();
    for (group, members) in &font.groups {
        if members.iter().any(|m| m == name) {
            let left: Vec<String> = members.iter().filter(|m| *m != name).cloned().collect();
            if left.is_empty() {
                emptied.insert(group.as_str());
            }
            classes.push(Op::SetGroup {
                name: group.clone(),
                members: left,
            });
        }
    }
    let gone = |side: &str| side == name || emptied.contains(side);
    let mut pairs = Vec::new();
    for (left, rights) in &font.kerning {
        for right in rights.keys() {
            if gone(left) || gone(right) {
                pairs.push(Op::SetKern {
                    left: left.clone(),
                    right: right.clone(),
                    value: None,
                    by_hand: false,
                });
            }
        }
    }
    pairs.extend(classes);
    pairs
}

/// The alternate entries of the joined letters without `name`, whether it was an
/// entry form or one of the letters before a form. `None` when it is in none.
fn unjoin_op(font: &Font, name: &str) -> Option<Op> {
    let names_it = font
        .join_alternates
        .iter()
        .any(|(form, before)| form == name || before.iter().any(|l| l == name));
    if !names_it {
        return None;
    }
    let alternates = font
        .join_alternates
        .iter()
        .filter(|(form, _)| *form != name)
        .map(|(form, before)| {
            let left: Vec<String> = before.iter().filter(|l| *l != name).cloned().collect();
            (form.clone(), left)
        })
        .filter(|(_, before)| !before.is_empty())
        .collect();
    Some(Op::SetJoinAlternates { alternates })
}

/// Recompute the outline of an unbaked glyph from its strokes.
pub(crate) fn reexpand(font: &mut Font, name: &str) -> Result<()> {
    if font.glyph(name)?.baked {
        return Ok(());
    }
    seat(font, name)?;
    // A run that plans its ops on a working copy reads structures, never
    // outlines. The drawing waits until the ops apply for real.
    if PLANNING.with(std::cell::Cell::get) {
        return Ok(());
    }
    let outline = expand_named(font, name, &crate::expand::ExpandOptions::default())?;
    let from = crate::expand::outline_drawn_from(font, font.glyph(name)?, &outline)?;
    crate::expand::stamps::set(font, name, from);
    font.glyph_mut(name)?.outline = outline;
    Ok(())
}

thread_local! {
    /// Whether the ops that apply on this thread are a plan on a working
    /// copy (see [`planning`]). If so, their glyphs are not drawn.
    static PLANNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` as a plan: the ops that it applies change structures, components
/// and the records of the glyphs, and leave out the expansion of each glyph's
/// own outline, the costly part of drawing. Some runs work out their ops on a
/// copy of the font. `font compose --han` is one: it lays out each character
/// on the font as the characters before it left the font, so drawing every
/// step there was wasted work. A plan still reads ink where an op does: a
/// glyph's marks are seated on its base's stored outline before the check
/// (`reexpand`), and some follow-ups expand parts themselves (a ligature's
/// letters, vertical forms, variants). The ops of the batch that the run
/// returns are drawn for real once, in advance and side by side, and that
/// application seats and reads again, so no result depends on the plan's
/// reading.
pub(crate) fn planning<T>(f: impl FnOnce() -> T) -> T {
    let was = PLANNING.with(|p| p.replace(true));
    let out = f();
    PLANNING.with(|p| p.set(was));
    out
}

/// How many glyphs a sweep draws in advance at a time. The number is large enough
/// to keep every core busy, and small enough that the glyphs drawn in advance are
/// still remembered when the ordered pass asks for them.
pub(crate) const DRAWN_AHEAD: usize = 256;

/// [`reexpand`] each of `names`, in order, stopping at the first that
/// cannot be drawn. A sweep (a new pen, slant or script style) draws
/// thousands of glyphs that do not depend on one another. The outline depends
/// only on the glyph, its style, the lines and its parts, and
/// [`crate::expand::expand_glyph`] remembers it by all of them. So each
/// batch is drawn side by side first. Then the ordered pass seats each glyph and
/// takes its outline from that memory. The same glyphs are drawn the same way, in
/// the time that the cores need together.
pub(crate) fn reexpand_all(font: &mut Font, names: &[String]) -> Result<()> {
    use rayon::prelude::*;
    for batch in names.chunks(DRAWN_AHEAD) {
        let ahead: &Font = font;
        batch.par_iter().for_each(|name| {
            if ahead.glyphs.get(name).is_some_and(|g| !g.baked) {
                // The outline is only remembered here. A glyph that cannot be drawn
                // fails in the pass below, where it always did.
                let _ = expand_named(ahead, name, &crate::expand::ExpandOptions::default());
            }
        });
        for name in batch {
            reexpand(font, name)?;
        }
    }
    Ok(())
}

/// Seat the marks of a glyph where its base puts them, and give an accented letter
/// the width of its base. Drawing a glyph again does this before the outline.
pub(crate) fn seat(font: &mut Font, name: &str) -> Result<()> {
    // A glyph may be built from components as well as strokes. A mark among
    // them sits where its base puts it, wherever the base has moved to.
    let seated = crate::mark_seating::seated_components(font, font.glyph(name)?)?;
    if seated != font.glyph(name)?.components {
        font.glyph_mut(name)?.components = seated;
    }
    // An accented letter is as wide as its base, however the base is spaced.
    if let Some(advance) = crate::mark_seating::seated_advance(font, font.glyph(name)?)
        && font.monospace.is_none()
    {
        font.glyph_mut(name)?.advance = advance;
    }
    Ok(())
}

/// Whether the outline of a glyph is only what its strokes and components draw,
/// so a record of the glyph need not carry it. This holds for an unbaked glyph
/// that has something to draw from.
pub(crate) fn outline_is_derived(glyph: &crate::model::Glyph) -> bool {
    !glyph.baked
        && (!glyph.strokes.is_empty() || !glyph.components.is_empty() || !glyph.shapes.is_empty())
}

/// Whether `glyph`, standing in `font` as recorded except for its outline,
/// would be drawn again to exactly the outline that `font` holds for it, to the
/// last digit that the file keeps. Only then may a record leave the outline
/// out: replaying the record draws it again, and undo and redo must write the
/// files back byte for byte.
///
/// An outline that an older expander drew (a hair off what this one draws), or one
/// set by hand on an unbaked glyph, is kept. The recorded outline itself may be
/// written differently from the font's (in the file's form), or the change may
/// have drawn over it. A replay must reach the outline of the font.
pub(crate) fn outline_redraws_as_recorded(font: &Font, glyph: &crate::model::Glyph) -> bool {
    outline_redraws(font, glyph, same_file) && seated_as_recorded(font, glyph)
}

/// Whether `glyph`, standing in `font`, is drawn again to the outline that
/// `font` holds for it, with the two outlines compared by `same`.
fn outline_redraws(
    font: &Font,
    glyph: &crate::model::Glyph,
    same: fn(&[crate::model::Contour], &[crate::model::Contour]) -> bool,
) -> bool {
    outline_is_derived(glyph)
        && font.glyphs.get(&glyph.name).is_some_and(|now| {
            same_but_outline(now, glyph)
                && expand_named(font, &glyph.name, &crate::expand::ExpandOptions::default())
                    .is_ok_and(|outline| same(&outline, &now.outline))
        })
}

/// Whether drawing `glyph` again (see [`reexpand`]) leaves its marks and
/// its width where they are. A glyph that a record keeps without its outline is
/// seated before it is drawn. Some glyphs have marks that sit a unit away from
/// where their base now puts them, because they were seated before the anchors of
/// the base were rounded into the file. Such a glyph keeps its outline in the
/// record, and comes back exactly as it was.
fn seated_as_recorded(font: &Font, glyph: &crate::model::Glyph) -> bool {
    crate::mark_seating::seated_components(font, glyph).is_ok_and(|c| c == glyph.components)
        && (font.monospace.is_some()
            || crate::mark_seating::seated_advance(font, glyph)
                .is_none_or(|advance| advance == glyph.advance))
}

/// Whether a `.glif` keeps two outlines as the same points, every number to its
/// last digit. A record may leave the outline out only when this holds. A
/// difference only in spelling (subpaths, the line back to the start) gives the
/// same file.
fn same_file(a: &[crate::model::Contour], b: &[crate::model::Contour]) -> bool {
    let points = |outline: &[crate::model::Contour]| {
        let mut out = Vec::new();
        for contour in outline {
            out.extend(crate::stored_outline::to_points(contour).ok()?);
        }
        Some(out)
    };
    matches!((points(a), points(b)), (Some(a), Some(b)) if a == b)
}

/// Whether two glyphs are the same in everything but their outlines.
fn same_but_outline(a: &crate::model::Glyph, b: &crate::model::Glyph) -> bool {
    a == b
        || (a.outline != b.outline
            && crate::model::Glyph {
                outline: Vec::new(),
                ..a.clone()
            } == crate::model::Glyph {
                outline: Vec::new(),
                ..b.clone()
            })
}

/// Whether two outlines draw the same points, compared the way a `.glif`
/// keeps them. A path read back from the file writes its numbers in its own
/// way and has no line back to its start (closing implies it), and the file
/// that it saves to is the same either way. Points within a millionth of a unit
/// count as the same. The caller asks whether an outline is a drawing of its
/// strokes at all, not whether a file is the same to the digit (see
/// [`outline_redraws_as_recorded`]). An outline that an older expander drew is
/// such a drawing, a hair off what this one draws.
pub(crate) fn same_drawing(a: &[crate::model::Contour], b: &[crate::model::Contour]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            let (Ok(a), Ok(b)) = (a.path.to_bezpath(), b.path.to_bezpath()) else {
                return false;
            };
            let (a, b) = (as_stored(&a), as_stored(&b));
            a.len() == b.len()
                && a.iter().zip(&b).all(|((ka, pa), (kb, pb))| {
                    ka == kb && pa.len() == pb.len() && pa.iter().zip(pb).all(|(p, q)| near(*p, *q))
                })
        })
}

fn near(p: kurbo::Point, q: kurbo::Point) -> bool {
    (p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6
}

/// Whether two stroke lists are the same drawing up to a uniform shift. A
/// sidebearing change shifts a whole glyph (its strokes and outline together),
/// which is not an edit to redraw from. Compares the role, terminals and width of
/// every stroke exactly, and its skeleton up to a common translation.
fn same_strokes_up_to_shift(a: &[crate::model::Stroke], b: &[crate::model::Stroke]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).all(|(sa, sb)| {
        sa.role == sb.role
            && sa.start == sb.start
            && sa.end == sb.end
            && sa.width == sb.width
            && same_skeleton_up_to_shift(&sa.skeleton, &sb.skeleton)
    })
}

/// The first point of a skeleton, where the translation between two
/// drawings of the same stroke is measured.
pub(crate) fn skeleton_start(path: &crate::model::SvgPath) -> Option<kurbo::Point> {
    path.to_bezpath()
        .ok()?
        .elements()
        .first()
        .and_then(|el| match el {
            kurbo::PathEl::MoveTo(p) => Some(*p),
            _ => None,
        })
}

/// Whether two skeletons are the same curve up to a common translation.
fn same_skeleton_up_to_shift(a: &crate::model::SvgPath, b: &crate::model::SvgPath) -> bool {
    let (Some(pa), Some(pb)) = (skeleton_start(a), skeleton_start(b)) else {
        return a == b;
    };
    same_skeleton_shifted(a, b, pa - pb)
}

/// Whether skeleton `b`, moved by `by`, is the same curve as `a`.
pub(crate) fn same_skeleton_shifted(
    a: &crate::model::SvgPath,
    b: &crate::model::SvgPath,
    by: kurbo::Vec2,
) -> bool {
    let (Ok(a), Ok(b)) = (a.to_bezpath(), b.to_bezpath()) else {
        return a == b;
    };
    let b = kurbo::Affine::translate(by) * b;
    let (ea, eb) = (a.elements(), b.elements());
    ea.len() == eb.len()
        && ea.iter().zip(eb.iter()).all(|(a, b)| {
            use kurbo::PathEl::*;
            match (a, b) {
                (MoveTo(p), MoveTo(q)) => near(*p, *q),
                (LineTo(p), LineTo(q)) => near(*p, *q),
                (QuadTo(p1, p2), QuadTo(q1, q2)) => near(*p1, *q1) && near(*p2, *q2),
                (CurveTo(p1, p2, p3), CurveTo(q1, q2, q3)) => {
                    near(*p1, *q1) && near(*p2, *q2) && near(*p3, *q3)
                }
                (ClosePath, ClosePath) => true,
                _ => false,
            }
        })
}

/// The segments of a path as (kind, points), without lines of zero length and
/// without the line that closes a contour back to its start.
fn as_stored(path: &kurbo::BezPath) -> Vec<(u8, Vec<kurbo::Point>)> {
    use kurbo::PathEl::*;
    let mut out: Vec<(u8, Vec<kurbo::Point>)> = Vec::new();
    let mut start = kurbo::Point::ZERO;
    let mut at = kurbo::Point::ZERO;
    for el in path.elements() {
        match *el {
            MoveTo(p) => {
                (start, at) = (p, p);
                out.push((0, vec![p]));
            }
            LineTo(p) => {
                if !near(p, at) {
                    out.push((1, vec![p]));
                }
                at = p;
            }
            QuadTo(p, q) => {
                out.push((2, vec![p, q]));
                at = q;
            }
            CurveTo(p, q, r) => {
                out.push((3, vec![p, q, r]));
                at = r;
            }
            ClosePath => {
                if out.last().is_some_and(|(kind, pts)| {
                    *kind == 1 && pts.first().is_some_and(|p| near(*p, start))
                }) {
                    out.pop();
                }
                out.push((4, Vec::new()));
                at = start;
            }
        }
    }
    out
}

/// Draw again every glyph whose derived outline is missing. History keeps
/// such glyphs without their outline, and this function puts the outline back
/// once a whole change has applied, when style, metrics and component bases are
/// final.
pub(crate) fn restore_derived_outlines(font: &mut Font) -> Result<()> {
    let missing: Vec<String> = font
        .glyphs
        .values()
        .filter(|g| g.outline.is_empty() && outline_is_derived(g))
        .map(|g| g.name.clone())
        .collect();
    // A glyph that is built on a part that the font does not have keeps what it
    // has, so the font still accepts changes. This happens in a font that was saved
    // before loveletter began to refuse a delete that leaves such a part. `check`
    // names the part and the fix.
    // Drawing adds and removes no glyph, so these glyphs are known before any
    // glyph is drawn.
    let drawable: Vec<String> = missing
        .into_iter()
        .filter(|name| !reaches_missing_part(font, name, 0))
        .collect();
    reexpand_all(font, &drawable)
}

/// Whether `name`, or a part that it is built from, places a glyph that the font
/// does not have.
fn reaches_missing_part(font: &Font, name: &str, depth: usize) -> bool {
    let Some(g) = font.glyphs.get(name) else {
        return true;
    };
    depth < 32
        && g.components
            .iter()
            .any(|c| reaches_missing_part(font, &c.base, depth + 1))
}

/// A glyph whose drawing the user touched belongs to the designer. Its pen stays
/// whatever it was: a glyph that followed the pen of its style still does, so a
/// later change of that pen reaches it. The pen of a placeholder comes from the
/// template and is kept, so the placeholder never changes. Drawing the placeholder
/// gives it the font's pen (or its script's pen), as accepting it with `glyph
/// derive` does.
pub(crate) fn mark_designed(g: &mut Glyph) {
    if g.status == GlyphStatus::Placeholder {
        g.pen = None;
    }
    g.status = GlyphStatus::Designed;
}

// Why not the CLI or the UI: moves up to the CLI: `batch --ops` can send a `restore_glyph`
// with a glyph made by hand, and `glyph show` reads its outline back; no CLI test does yet.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::model::{StrokeRole, Terminal};

    /// A font with one unbaked glyph `a`: a stem drawn from its skeleton,
    /// its outline derived from those strokes.
    fn stem_font() -> Font {
        let mut font = Font::new("Probe", "Regular", Metrics::default());
        let mut glyph = Glyph::new("a", vec!['a'], 500.0);
        glyph.strokes = vec![Stroke {
            flourish: None,
            id: "stem".into(),
            role: StrokeRole::Stem,
            skeleton: SvgPath::new("M 100 0 L 100 500"),
            start: Some(Terminal::Flat { angle_deg: 0.0 }),
            end: Some(Terminal::Flat { angle_deg: 0.0 }),
            width: Default::default(),
        }];
        glyph.status = GlyphStatus::Derived;
        font.insert_glyph(glyph);
        let outline = crate::expand::expand_named(&font, "a", &Default::default()).unwrap();
        font.glyph_mut("a").unwrap().outline = outline;
        font
    }

    // A batch that fails leaves the font in memory as it was before the
    // batch. No surface shows that font: the CLI's process ends without
    // saving it, and its files were never written. A batch that only accepts
    // drawings draws the forms and the variants of its letters on the way,
    // before the op that fails. So the test checks here that those glyphs
    // are put back too.
    #[test]
    fn a_failed_batch_of_derives_puts_back_the_forms_and_variants_that_it_drew() {
        let template = crate::template::builtin("latin-cursive").unwrap();
        let mut font =
            Font::from_template("Test", "Regular", Metrics::default(), Some(&template)).unwrap();
        let vary = Op::SetNaturalVariation {
            variation: Some(Default::default()),
        };
        apply(&mut font, &vary).unwrap();
        assert!(
            font.glyphs.contains_key("n.join_out.v2"),
            "joined and varied"
        );
        let before = font.clone();
        let derive = |glyph: &str| Op::DeriveGlyph {
            glyph: glyph.to_owned(),
        };
        // The op on `n.join_out` makes the batch draw the forms and the
        // variants of `n` and `eacute` first. Those of `o` still wait when the
        // last op fails.
        let mut ops = vec![
            derive("n"),
            derive("eacute"),
            derive("n.join_out"),
            derive("o"),
        ];
        let mut accepted = before.clone();
        let whole = Op::Batch {
            label: None,
            ops: ops.clone(),
        };
        apply(&mut accepted, &whole).unwrap();
        for name in [
            "n.join_in_low",
            "n.join_in_low.v2",
            "eacute.v2",
            "o.join_out",
        ] {
            assert_ne!(
                accepted.glyphs.get(name),
                before.glyphs.get(name),
                "the batch draws {name} again"
            );
        }
        ops.push(derive("no-such-glyph"));
        let failing = Op::Batch { label: None, ops };
        assert!(apply(&mut font, &failing).is_err());
        let moved: Vec<&String> = before
            .glyphs
            .keys()
            .chain(font.glyphs.keys())
            .filter(|name| before.glyphs.get(*name) != font.glyphs.get(*name))
            .collect();
        assert_eq!(moved, Vec::<&String>::new(), "glyphs left changed");
        assert!(font == before, "the font is as it was");
    }

    // Undoing a stroke edit goes through the same RestoreGlyph as its
    // inverse, so the glyph that is drawn again must still be the exact glyph that
    // the edit replaced: both strokes and outline.
    #[test]
    fn restore_glyph_undo_returns_the_previous_glyph_whole() {
        let mut font = stem_font();
        let before = font.glyph("a").unwrap().clone();
        let moved = Op::SetStrokes {
            glyph: "a".into(),
            strokes: {
                let mut strokes = font.glyph("a").unwrap().strokes.clone();
                strokes[0].skeleton = SvgPath::new("M 200 0 L 200 500");
                strokes
            },
        };
        let (_, inverse) = apply(&mut font, &moved).unwrap();
        apply(&mut font, &inverse).unwrap();
        assert_eq!(
            font.glyph("a").unwrap(),
            &before,
            "undo restores the exact previous glyph, outline included"
        );
    }

    // The outline of a baked glyph is the source. Restoring one keeps the outline
    // as it is, whatever its strokes would draw, since `reexpand` leaves it alone.
    #[test]
    fn restore_glyph_keeps_a_baked_outline() {
        let mut font = stem_font();
        apply(&mut font, &Op::Bake { glyph: "a".into() }).unwrap();
        let baked = font.glyph("a").unwrap().clone();
        let mut edited = baked.clone();
        edited.strokes[0].skeleton = SvgPath::new("M 200 0 L 200 500");
        apply(&mut font, &Op::RestoreGlyph { glyph: edited }).unwrap();
        assert_eq!(
            font.glyph("a").unwrap().outline,
            baked.outline,
            "a baked outline is kept as the truth"
        );
    }

    // Some restored glyphs have a stored outline that no longer matches what
    // their strokes draw (a base glyph edited in `glyph show` and restored). Such a
    // glyph is drawn again from those strokes, so the stale outline does not
    // survive the restore.
    #[test]
    fn restore_glyph_redraws_a_stale_outline_from_its_strokes() {
        let mut font = stem_font();
        let mut edited = font.glyph("a").unwrap().clone();
        let stale = edited.outline.clone();
        // A shape change (a slant), not a shift. A sidebearing change makes a shift,
        // and that is not an edit to redraw from.
        edited.strokes[0].skeleton = SvgPath::new("M 100 0 L 200 500");
        assert_eq!(
            edited.outline, stale,
            "the edited glyph still carries its stale outline"
        );
        apply(&mut font, &Op::RestoreGlyph { glyph: edited }).unwrap();
        let redrawn = expand_named(&font, "a", &Default::default()).unwrap();
        assert_eq!(
            font.glyph("a").unwrap().outline,
            redrawn,
            "a stale outline is drawn again from the edited strokes"
        );
        assert_ne!(
            font.glyph("a").unwrap().outline,
            stale,
            "the redrawn outline is not the stale one"
        );
    }

    // A glyph with no drawing source (an outline set by hand) keeps its
    // outline exactly: restoring it must not redraw it to nothing.
    #[test]
    fn restore_glyph_keeps_a_hand_set_outline() {
        let mut font = stem_font();
        let mut hand = Glyph::new("b", vec!['b'], 500.0);
        hand.outline = vec![Contour {
            path: SvgPath::new("M 100 100 L 100 400 L 400 400 L 400 100 Z"),
        }];
        hand.status = GlyphStatus::Designed;
        apply(
            &mut font,
            &Op::RestoreGlyph {
                glyph: hand.clone(),
            },
        )
        .unwrap();
        assert_eq!(
            font.glyph("b").unwrap().outline,
            hand.outline,
            "an outline-only glyph keeps its outline"
        );
    }
}
