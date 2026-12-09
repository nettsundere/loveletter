//! Built-in skeleton sets. A template is data: the glyphs that a new font starts
//! with, as placeholders, so the alphabet is a to-do list rather than a blank
//! page. Each template covers one script, and templates add up: a font can be seeded
//! from several, and seeding leaves the names that the font already has alone.

use kurbo::Affine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::expand::{ExpandOptions, expand_named};
use crate::model::{
    Anchor, ColorLayer, Component, Contour, Font, Glyph, GlyphStatus, Gradient, Metrics, Pen,
    Reordering, Shaping, Stroke, StrokeRules, SvgPath,
};
use crate::{Error, ErrorCode, Result};

/// The built-in templates, by name.
pub const NAMES: &[&str] = &[
    "latin-basic",
    "cyrillic-basic",
    "greek-basic",
    "cjk-basic",
    "kana-basic",
    "hangul-basic",
    "emoji-basic",
    "arabic-basic",
    "devanagari-basic",
    "bengali-basic",
    "gurmukhi-basic",
    "gujarati-basic",
    "tamil-basic",
    "telugu-basic",
    "kannada-basic",
    "malayalam-basic",
    "thai-basic",
    "lao-basic",
    "latin-cursive",
    "cyrillic-cursive",
];

/// The scripts that the built-in templates cover, taken from the templates
/// themselves, so a new template brings its script along.
pub fn scripts() -> Vec<String> {
    let mut scripts: Vec<String> = Vec::new();
    for script in NAMES.iter().filter_map(|n| parse(n).ok().map(|t| t.script)) {
        // A script with two hands (print and joined) is named once.
        if !scripts.contains(&script) {
            scripts.push(script);
        }
    }
    scripts
}

/// The template that covers `script`, by name.
pub fn template_for_script(script: &str) -> Option<&'static str> {
    NAMES
        .iter()
        .copied()
        .find(|n| parse(n).is_ok_and(|t| t.script == script))
}

/// The script that a built-in template covers, by name, read once. It is the script
/// of a font that is seeded from the template, and callers ask for it glyph after glyph.
pub fn script_of_builtin(name: &str) -> Option<&'static str> {
    static SCRIPTS: std::sync::OnceLock<Vec<(&'static str, String)>> = std::sync::OnceLock::new();
    SCRIPTS
        .get_or_init(|| {
            NAMES
                .iter()
                .filter_map(|n| Some((*n, parse(n).ok()?.script)))
                .collect()
        })
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, script)| script.as_str())
}

/// The script that a template covers, by name.
pub fn script_of_template(name: &str) -> Option<String> {
    NAMES
        .contains(&name)
        .then(|| parse(name).ok().map(|t| t.script))?
}

/// The lines that the letters of a new font are drawn to. `Template` keeps the
/// template's own frame. `Script` uses the lines of a script face: a small x-height
/// (0.35 of the em) under tall ascenders and capitals (0.72 of the em), and
/// long descenders. Dancing Script, for example, draws 332 and 720 to its thousand.
/// Every letter is carried onto the new lines zone by zone, as
/// `font set-metrics --remap` carries them, before the letters are joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FontProportions {
    #[default]
    Template,
    Script,
}

impl FontProportions {
    /// Read `template` or `script`.
    pub fn parse(name: &str) -> Result<FontProportions> {
        match name.trim() {
            "template" | "" => Ok(FontProportions::Template),
            "script" => Ok(FontProportions::Script),
            other => Err(Error::new(
                ErrorCode::Validation,
                format!("`{other}` is not a set of proportions"),
            )
            .with_detail("proportions", other)
            .with_hint("Use template (the template's own lines) or script (a small x-height under tall ascenders and capitals).")),
        }
    }

    /// The lines that these proportions ask for at `upm`, keeping the italic
    /// angle of `from`; `None` keeps the template's own lines.
    pub fn metrics(self, from: &crate::model::Metrics) -> Option<crate::model::Metrics> {
        match self {
            FontProportions::Template => None,
            FontProportions::Script => {
                let em = f64::from(from.upm);
                Some(crate::model::Metrics {
                    x_height: (0.35 * em).round(),
                    cap_height: (0.72 * em).round(),
                    ascender: (0.74 * em).round(),
                    descender: (-0.28 * em).round(),
                    ..from.clone()
                })
            }
        }
    }
}

const LATIN_BASIC: &str = include_str!("latin-basic.json");
const CYRILLIC_BASIC: &str = include_str!("cyrillic-basic.json");
const GREEK_BASIC: &str = include_str!("greek-basic.json");
const CJK_BASIC: &str = include_str!("cjk-basic.json");
const KANA_BASIC: &str = include_str!("kana-basic.json");
const HANGUL_BASIC: &str = include_str!("hangul-basic.json");
const EMOJI_BASIC: &str = include_str!("emoji-basic.json");
const ARABIC_BASIC: &str = include_str!("arabic-basic.json");
const DEVANAGARI_BASIC: &str = include_str!("devanagari-basic.json");
const BENGALI_BASIC: &str = include_str!("bengali-basic.json");
const GURMUKHI_BASIC: &str = include_str!("gurmukhi-basic.json");
const GUJARATI_BASIC: &str = include_str!("gujarati-basic.json");
const TAMIL_BASIC: &str = include_str!("tamil-basic.json");
const TELUGU_BASIC: &str = include_str!("telugu-basic.json");
const KANNADA_BASIC: &str = include_str!("kannada-basic.json");
const MALAYALAM_BASIC: &str = include_str!("malayalam-basic.json");
const THAI_BASIC: &str = include_str!("thai-basic.json");
const LAO_BASIC: &str = include_str!("lao-basic.json");
const LATIN_CURSIVE: &str = include_str!("latin-cursive.json");
const CYRILLIC_CURSIVE: &str = include_str!("cyrillic-cursive.json");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub name: String,
    /// Which writing system the glyphs belong to, for example `latin`.
    pub script: String,
    pub frame: TemplateFrame,
    /// A new font that is seeded from it joins its letters from the start (`font
    /// join on`): its letters carry their joins, as the letters of a joined hand do.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
    /// The interface that the joins of its letters were drawn to, in the template's
    /// units. A font that is seeded from it joins to this interface, not to the one
    /// that loveletter would measure on the letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_style: Option<crate::cursive::JoinStyle>,
    /// The template that provides a `same_as` glyph which this template lacks;
    /// `latin-basic` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borrows_from: Option<String>,
    /// The pen that the template's glyphs were drawn with. A font that is seeded
    /// from the template takes it as its own pen, so a calm face starts calm without a
    /// `font set-style` step. Its width is scaled with the template's frame, as
    /// [`TemplateFrame::pen_width`] is. Left out, the font keeps its
    /// default pen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen: Option<Pen>,
    /// The stroke rules that shape the template's drawing (round terminals
    /// for a calm Hei). A font that is seeded from the template takes them. Left out,
    /// the font keeps its default rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<StrokeRules>,
    pub glyphs: Vec<TemplateGlyph>,
}

/// The metrics that the skeletons were drawn against. Seeding scales them to the
/// font's units per em.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TemplateFrame {
    pub upm: u16,
    pub x_height: f64,
    pub cap_height: f64,
    pub ascender: f64,
    pub descender: f64,
    /// The pen width that the skeletons assume, so stems land where intended.
    pub pen_width: f64,
    /// The slant that the skeletons take, as the font's italic angle (a negative
    /// angle slants to the right). A joined hand is drawn upright and slants as
    /// a whole, so one number straightens it or makes it steeper.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub italic_angle: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TemplateGlyph {
    pub name: String,
    #[serde(default)]
    pub unicodes: Vec<char>,
    pub advance: f64,
    #[serde(default)]
    pub strokes: Vec<Stroke>,
    /// Take the strokes of this glyph instead (from this template, or from
    /// `latin-basic`), so a look-alike in another script needs no drawing. A known
    /// twin (`о` of `o`) is seeded as that glyph placed whole, so it follows
    /// every later change to it. Any other glyph gets a copy to draw from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as: Option<String>,
    /// Scale those copied strokes by `[x, y]`: a small capital for a
    /// lowercase form, for example.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f64; 2]>,
    /// The glyphs that this one replaces when they run together (`f i` for `f_i`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ligature_of: Vec<String>,
    /// Which of the four contextual forms a joining glyph is (Arabic, and the
    /// scripts that write the same way). `None` for a glyph that does not join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaping: Option<Shaping>,
    /// Which form of a reordered cluster a glyph is (Devanagari, and the
    /// scripts that write the same way). `None` for a glyph that does not
    /// reorder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reordering: Option<Reordering>,
    /// The glyph that this one stands in for, and the feature that switches it
    /// on: a swash capital is `{"of": "A", "feature": "swsh"}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate: Option<crate::model::Alternate>,
    /// The glyphs that this one is built from, each placed by a transform (CJK
    /// characters composed of radicals), on top of any strokes of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Component>,
    /// Where marks attach: `top` on a base for a mark that carries `_top`
    /// (Thai and Lao vowels and tone marks, combining accents). A glyph with
    /// a `_` anchor is a mark. The JSON is the same that `glyph set-anchors` accepts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<Anchor>,
    /// The glyph's colour, each layer a filled shape in a colour. The JSON is the
    /// same that `glyph set-layers` accepts. Empty for a monochrome glyph.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<ColorLayer>,
    /// The fraction of the font's pen width that the glyph is drawn with: the same
    /// number that `glyph set-pen-scale` sets. A Han template carries the fractions
    /// that `font even` worked out for its set (heavier for 一, lighter for 量). A font
    /// that is seeded from it then sets an even grey from the start. Absent, the
    /// whole pen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen_scale: Option<f64>,
}

/// One line about a template, for listing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TemplateSummary {
    pub name: String,
    pub script: String,
    pub glyphs: usize,
}

/// A built-in template by name, with every `same_as` resolved to strokes.
pub fn builtin(name: &str) -> Result<Template> {
    if name == crate::terminal::TEMPLATE {
        return Err(Error::new(
            ErrorCode::Validation,
            "the terminal symbols are generated for each font, not drawn from a template",
        )
        .with_detail("template", name)
        .with_hint("Add them with `font add-template terminal`: they are drawn for the font's cell and pen."));
    }
    let mut template = parse(name)?;
    // The template that the look-alikes come from: the one that this template names
    // (a joined hand borrows the joined Latin), else latin-basic. That template is
    // read with its own look-alikes resolved, so a borrowed glyph that was itself
    // borrowed has strokes.
    let source = match template.borrows_from.as_deref() {
        Some(other) if other != name => Some(builtin(other)?),
        Some(_) => None,
        None if name == "latin-basic" => None,
        None => Some(parse("latin-basic")?),
    };
    resolve_look_alikes(&mut template, source.as_ref())?;
    Ok(template)
}

/// The text of a built-in template as this build ships it, by name. The digest of
/// the template is computed over this text, so `version` shows when a build carries
/// a different drawing of the template.
pub fn source(name: &str) -> Option<&'static str> {
    Some(match name {
        "latin-basic" => LATIN_BASIC,
        "cyrillic-basic" => CYRILLIC_BASIC,
        "greek-basic" => GREEK_BASIC,
        "cjk-basic" => CJK_BASIC,
        "kana-basic" => KANA_BASIC,
        "hangul-basic" => HANGUL_BASIC,
        "emoji-basic" => EMOJI_BASIC,
        "arabic-basic" => ARABIC_BASIC,
        "devanagari-basic" => DEVANAGARI_BASIC,
        "bengali-basic" => BENGALI_BASIC,
        "gurmukhi-basic" => GURMUKHI_BASIC,
        "gujarati-basic" => GUJARATI_BASIC,
        "tamil-basic" => TAMIL_BASIC,
        "telugu-basic" => TELUGU_BASIC,
        "kannada-basic" => KANNADA_BASIC,
        "malayalam-basic" => MALAYALAM_BASIC,
        "thai-basic" => THAI_BASIC,
        "lao-basic" => LAO_BASIC,
        "latin-cursive" => LATIN_CURSIVE,
        "cyrillic-cursive" => CYRILLIC_CURSIVE,
        _ => return None,
    })
}

fn parse(name: &str) -> Result<Template> {
    let text = match source(name) {
        Some(text) => text,
        None => {
            return Err(
                Error::new(ErrorCode::NotFound, format!("no template named `{name}`"))
                    .with_detail("template", name)
                    .with_hint(format!("Use one of: {}.", NAMES.join(", "))),
            );
        }
    };
    serde_json::from_str(text).map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("built-in template `{name}` is not valid: {e}"),
        )
    })
}

/// Fill in the strokes of every `same_as` entry from its source, in the
/// order that the entries appear, so a later entry may copy a look-alike in turn.
fn resolve_look_alikes(template: &mut Template, latin: Option<&Template>) -> Result<()> {
    for i in 0..template.glyphs.len() {
        let Some(source_name) = template.glyphs[i].same_as.clone() else {
            continue;
        };
        let source = template
            .glyphs
            .iter()
            .find(|g| g.name == source_name && !g.strokes.is_empty())
            .or_else(|| latin.and_then(|t| t.glyphs.iter().find(|g| g.name == source_name)))
            .cloned()
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::Internal,
                    format!(
                        "template `{}`: glyph `{}` copies `{source_name}`, which does not exist",
                        template.name, template.glyphs[i].name
                    ),
                )
            })?;
        let scale = template.glyphs[i].scale.unwrap_or([1.0, 1.0]);
        let map = Affine::scale_non_uniform(scale[0], scale[1]);
        let strokes = source
            .strokes
            .iter()
            .map(|s| {
                Ok(Stroke {
                    skeleton: SvgPath::from_bezpath(&(map * s.skeleton.to_bezpath()?)),
                    ..s.clone()
                })
            })
            .collect::<Result<Vec<_>>>()?;
        template.glyphs[i].strokes = strokes;
    }
    Ok(())
}

/// What adding a template to a font brings: the names that it adds, in the order of
/// the template, and the one undoable step that adds them (`font add-template`).
#[derive(Debug, Clone)]
pub struct TemplateAddition {
    pub template: String,
    pub script: String,
    pub added: Vec<String>,
    /// Glyphs of the template that were left out because the font already has a glyph
    /// for their code point (see [`Skipped`]).
    pub skipped: Vec<Skipped>,
    /// The lines that the template's glyphs were carried onto, where the lines of the
    /// font differ from those of the template. Each moved line is `(name, template's,
    /// font's)`, in font units (see [`Template::lines_in`]).
    pub fitted: Vec<(&'static str, f64, f64)>,
    pub op: crate::ops::Op,
}

/// A glyph of the template that was left out because the font already draws its
/// code point under another name. For example, a Han font has its own full-width
/// “ ” … —, and a second glyph for the same character would only shadow one of
/// them.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Skipped {
    /// The template's glyph.
    pub glyph: String,
    /// The character that both glyphs claim.
    pub character: char,
    /// Its code point, as `U+201C`.
    pub unicode: String,
    /// The glyph of the font that already has it.
    pub held_by: String,
}

/// What seeding a template brought: the names that were added, in the order of the
/// template, and the template's glyphs that were left out for a code point that the
/// font already has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seeded {
    pub added: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// The step that adds the built-in template `name` to `font`: every glyph of
/// the template that the font lacks, as placeholders, in one undo step labelled `add
/// template <name>`. Refused when the font already has every glyph.
/// The label that names the change adding a template's glyphs, before the
/// template's name.
const ADDITION: &str = "add template ";

/// The template whose glyphs `op` adds (`font add-template`), if it is such a
/// change. Adding a script is a decision of the family: every style gets it.
pub fn added_template(op: &crate::ops::Op) -> Option<&str> {
    match op {
        crate::ops::Op::Batch {
            label: Some(label), ..
        } => label.strip_prefix(ADDITION),
        _ => None,
    }
}

/// The pen that a template's script takes in `font` when the template's glyphs
/// arrive, as a change; `None` when the script follows the font's own pen.
///
/// A script whose template was drawn with the same pen and rules as this one,
/// and which has a pen of its own in the font, lends it: in a family whose
/// Latin is drawn with that pen at each weight (78 in Regular, 121 in Bold),
/// Thai takes the Latin pen of each style. Left to the font style, Thai added
/// to Sea of Love was drawn with the 60 that its Han sets. A font whose
/// scripts all follow its own pen keeps it for the new one too.
pub fn script_style_op(font: &Font, template: &Template) -> Option<crate::ops::Op> {
    if font.script_styles.contains_key(&template.script) {
        return None;
    }
    let pen = template.pen.as_ref()?;
    let drawn_alike = |t: &Template| t.pen.as_ref() == Some(pen) && t.rules == template.rules;
    let style = font
        .script_styles
        .iter()
        .find(|(script, _)| {
            NAMES
                .iter()
                .filter_map(|n| parse(n).ok())
                .any(|t| &t.script == *script && drawn_alike(&t))
        })
        .map(|(_, style)| style.clone())?;
    (style != font.style).then(|| crate::ops::Op::SetScriptStyle {
        script: template.script.clone(),
        style: Some(style),
    })
}

/// Put the glyphs that `template` added to `seeded` onto the cell of a
/// monospace font. `font` is the font before they entered.
///
/// A font made from the template with `font new --monospace` fits the
/// template's own drawings. The same fits are made here: the template is
/// seeded by itself once more, and each glyph that entered takes the fit
/// that its drawing gets there. A glyph that is built on others is then drawn
/// again from its parts as they stand in the font.
fn fit_entered_to_cell(
    font: &Font,
    seeded: &mut Font,
    template: &Template,
    added: &[String],
    cell: f64,
) -> Result<()> {
    let mut alone = font.clone();
    for name in font.glyph_order.clone() {
        alone.remove_glyph(&name);
    }
    alone.monospace = None;
    template.seed(&mut alone)?;
    let entered: std::collections::BTreeSet<String> = added.iter().cloned().collect();
    let fitted: std::collections::BTreeSet<String> = seeded
        .fit_entered_to_cell(cell, &entered, &alone)?
        .into_iter()
        .collect();
    // Parts first: a glyph that places another is drawn after it. The
    // template names a part before the glyphs built on it at most times,
    // and a few passes settle the rest.
    let mut drawn: std::collections::BTreeSet<&String> = std::collections::BTreeSet::new();
    let built: Vec<&String> = added
        .iter()
        .filter(|name| {
            fitted.contains(*name)
                && seeded
                    .glyphs
                    .get(*name)
                    .is_some_and(|g| !g.components.is_empty())
        })
        .collect();
    for _ in 0..4 {
        for name in &built {
            let waits = seeded.glyphs.get(*name).is_some_and(|g| {
                g.components
                    .iter()
                    .any(|c| built.contains(&&c.base) && !drawn.contains(&c.base))
            });
            if drawn.contains(name) || waits {
                continue;
            }
            // A glyph that cannot be drawn keeps the outline that it has,
            // and `check` names what it lacks.
            let _ = crate::ops::reexpand(seeded, name);
            drawn.insert(name);
        }
    }
    Ok(())
}

pub fn addition(font: &Font, name: &str) -> Result<TemplateAddition> {
    // The terminal symbols are generated for the font's own cell and pen.
    if name == crate::terminal::TEMPLATE {
        return crate::terminal::addition(font);
    }
    let template = builtin(name)?;
    let scale = f64::from(font.metrics.upm) / f64::from(template.frame.upm.max(1));
    let (from, to) = template.lines_in(font, scale);
    let fitted: Vec<(&'static str, f64, f64)> = [
        ("descender", from.descender, to.descender),
        ("x_height", from.x_height, to.x_height),
        ("cap_height", from.cap_height, to.cap_height),
        ("ascender", from.ascender, to.ascender),
    ]
    .into_iter()
    .filter(|(_, a, b)| (a - b).abs() >= 0.01)
    .collect();
    let mut seeded = font.clone();
    let Seeded { added, skipped } = template.seed_reporting(&mut seeded)?;
    if added.is_empty() {
        let mut error = Error::new(
            ErrorCode::Validation,
            format!("every glyph of `{name}` is already in the font"),
        )
        .with_detail("template", name);
        if !skipped.is_empty() {
            error = error.with_hint(format!(
                "{} of its glyphs were left out because the font already draws their code points under other names ({}).",
                skipped.len(),
                skipped
                    .iter()
                    .take(5)
                    .map(|s| format!("{} {} as {}", s.glyph, s.unicode, s.held_by))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        return Err(error);
    }
    // In a monospace font, each glyph that enters stands on the cell, fitted
    // as `font set-monospace` fits a glyph. The glyphs that the font already
    // had are not read again.
    if let Some(cell) = font.monospace {
        fit_entered_to_cell(font, &mut seeded, &template, &added, cell)?;
    }
    // The script takes its pen first, so that its glyphs are drawn with it.
    let ops = script_style_op(font, &template)
        .into_iter()
        .chain(
            added
                .iter()
                .filter_map(|n| seeded.glyphs.get(n).cloned())
                .map(|glyph| crate::ops::Op::RestoreGlyph { glyph }),
        )
        .collect();
    Ok(TemplateAddition {
        template: template.name,
        script: template.script,
        added,
        skipped,
        fitted,
        op: crate::ops::Op::Batch {
            label: Some(format!("{ADDITION}{name}")),
            ops,
        },
    })
}

/// How many glyphs each built-in template would add to `font`, by name, in the
/// order of [`NAMES`], followed by the generated terminal symbols. It only counts
/// and draws nothing, so a picker can show every template at once.
pub fn missing_counts(font: &Font) -> Result<Vec<(String, String, usize)>> {
    // A glyph whose code point the font already draws is left out too.
    let held = held_code_points(font);
    NAMES
        .iter()
        .map(|n| {
            let t = parse(n)?;
            let missing = t
                .glyphs
                .iter()
                .filter(|g| !font.glyphs.contains_key(&g.name))
                .filter(|g| !g.unicodes.iter().any(|c| held.contains_key(c)))
                .count();
            Ok((t.name, t.script, missing))
        })
        .chain(std::iter::once(Ok((
            crate::terminal::TEMPLATE.to_owned(),
            crate::terminal::SCRIPT.to_owned(),
            crate::terminal::missing_count(font),
        ))))
        .collect()
}

/// Every built-in template, summarised.
pub fn summaries() -> Result<Vec<TemplateSummary>> {
    NAMES
        .iter()
        .map(|n| {
            let t = builtin(n)?;
            Ok(TemplateSummary {
                name: t.name,
                script: t.script,
                glyphs: t.glyphs.len(),
            })
        })
        .chain(std::iter::once(Ok(TemplateSummary {
            name: crate::terminal::TEMPLATE.to_owned(),
            script: crate::terminal::SCRIPT.to_owned(),
            glyphs: crate::terminal::count(),
        })))
        .collect()
}

impl Template {
    /// Seed placeholders into `font`, skipping names that it already has. Each
    /// placeholder keeps the pen that the font had when it was seeded. It shows
    /// the same greyed shape whatever style the font takes later: a
    /// placeholder never changes until it is drawn or accepted (`glyph
    /// derive`), which gives it the font's pen. Returns the names that were added,
    /// in the order of the template.
    pub fn seed(&self, font: &mut Font) -> Result<Vec<String>> {
        Ok(self.seed_reporting(font)?.added)
    }

    /// [`Template::seed`], and also reports which glyphs of the template were left
    /// out because the font already has a glyph for their code point. Each
    /// glyph is carried from the template's lines onto the font's, zone by
    /// zone (see [`Template::lines_in`]).
    pub fn seed_reporting(&self, font: &mut Font) -> Result<Seeded> {
        let scale = f64::from(font.metrics.upm) / f64::from(self.frame.upm.max(1));
        let (mut from, mut to) = self.lines_in(font, scale);
        let fit = !same_lines(&from, &to);
        // When the glyphs are drawn into an em box, the ink must stay inside it.
        // The lines mark where ink ends, and a skeleton ends half a pen width
        // short of its ink.
        if self.em_box(font) {
            let half = self.frame.pen_width * scale / 2.0;
            from.descender += half;
            to.descender += half;
            from.ascender -= half;
            to.ascender -= half;
        }
        let mut held = held_code_points(font);
        let mut instead: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        for tg in &self.glyphs {
            if font.glyphs.contains_key(&tg.name) {
                continue;
            }
            if let Some((c, owner)) = tg
                .unicodes
                .iter()
                .find_map(|c| held.get(c).map(|owner| (*c, owner.clone())))
            {
                // Another glyph of the template that is built from the skipped one
                // places the font's own glyph instead.
                instead.insert(tg.name.clone(), owner.clone());
                skipped.push(Skipped {
                    glyph: tg.name.clone(),
                    character: c,
                    unicode: format!("U+{:04X}", u32::from(c)),
                    held_by: owner,
                });
                continue;
            }
            for c in &tg.unicodes {
                held.insert(*c, tg.name.clone());
            }
            let mut glyph = Glyph::new(tg.name.clone(), tg.unicodes.clone(), tg.advance * scale);
            glyph.status = GlyphStatus::Placeholder;
            // Its fraction of the pen width: the placeholder's own pen is drawn at
            // that fraction. Once the glyph is accepted, the fraction applies to the
            // font's pen.
            glyph.pen_scale = tg.pen_scale;
            glyph.pen = Some(glyph.share_of(&font.style_of(&glyph).pen));
            glyph.ligature_of = tg.ligature_of.clone();
            glyph.shaping = tg.shaping;
            glyph.reordering = tg.reordering.clone();
            glyph.alternate = tg.alternate.clone();
            // An anchor is a point in the frame, so it scales like one.
            glyph.anchors = tg
                .anchors
                .iter()
                .map(|a| Anchor {
                    name: a.name.clone(),
                    x: a.x * scale,
                    y: a.y * scale,
                })
                .collect();
            glyph.strokes = tg
                .strokes
                .iter()
                .map(|s| scaled(s, scale))
                .collect::<Result<Vec<_>>>()?;
            // A component transform scales with the template too.
            glyph.components = tg
                .components
                .iter()
                .map(|c| Component {
                    base: instead.get(&c.base).unwrap_or(&c.base).clone(),
                    transform: {
                        let mut t = c.transform;
                        t[4] *= scale;
                        t[5] *= scale;
                        t
                    },
                })
                .collect();
            // Onto the font's lines: the template's x-height, cap height,
            // ascender and descender land on the font's.
            if fit {
                fit_to_lines(font, &mut glyph, &from, &to)?;
            }
            // A colour layer is a finished picture, not a skeleton that the pen
            // redraws. It scales with the template frame, and nothing else changes it.
            glyph.layers = tg
                .layers
                .iter()
                .map(|l| scaled_layer(l, scale))
                .collect::<Result<Vec<_>>>()?;
            // A look-alike of a letter that the font has (Cyrillic `о` of Latin
            // `o`) is that letter placed whole, not a copy of its strokes.
            // Redrawing the letter therefore redraws the look-alike. Its code point,
            // name and kerning stay its own, and it is as wide as the letter.
            if let Some(source) = twin_source(tg, font) {
                glyph.strokes.clear();
                glyph.advance = source.advance;
                glyph.components = vec![Component {
                    base: source.name.clone(),
                    transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                }];
            }
            glyph.validate()?;
            let name = glyph.name.clone();
            font.insert_glyph(glyph);
            // Bases come first in the template, so components resolve now,
            // and loveletter places a mark among them on its base.
            let seated = crate::mark_seating::seated_components(font, font.glyph(&name)?)?;
            font.glyph_mut(&name)?.components = seated;
            // A mark beside the letter (the caron of `ď`) widens the letter by as
            // much as the mark reaches past the base. The template then need not
            // guess how wide the font's pen makes the letter.
            if let Some(advance) = crate::mark_seating::seated_advance(font, font.glyph(&name)?)
                && font.monospace.is_none()
            {
                font.glyph_mut(&name)?.advance = advance;
            }
            if !font.glyph(&name)?.strokes.is_empty() || !font.glyph(&name)?.components.is_empty() {
                let outline = expand_named(font, &name, &ExpandOptions::default())?;
                font.glyph_mut(&name)?.outline = outline;
            }
            added.push(name);
        }
        Ok(Seeded { added, skipped })
    }

    /// Whether this template's glyphs go into the em box of a Han font rather
    /// than onto lines of their own kind (see [`Template::lines_in`]).
    fn em_box(&self, font: &Font) -> bool {
        crate::line_setting::font_script(font) == Some("han") && self.script != "han"
    }

    /// The template's lines scaled to the font's units, and the lines that its
    /// glyphs land on in `font`: the font's x-height and cap height, and its
    /// ascender and descender. In a Han font the ascender and descender are the
    /// ideographic em box, not lines that a Latin letter reaches. There the template
    /// keeps its own ascender and descender, moved in only as far as the em box
    /// needs (Latin descenders of −250 come up to a −120 em).
    pub fn lines_in(&self, font: &Font, scale: f64) -> (Metrics, Metrics) {
        let f = &self.frame;
        let from = Metrics {
            upm: font.metrics.upm,
            ascender: f.ascender * scale,
            descender: f.descender * scale,
            x_height: f.x_height * scale,
            cap_height: f.cap_height * scale,
            italic_angle: font.metrics.italic_angle,
        };
        let m = &font.metrics;
        let em_box = self.em_box(font);
        let to = Metrics {
            ascender: if em_box {
                from.ascender.min(m.ascender)
            } else {
                m.ascender
            },
            descender: if em_box {
                from.descender.max(m.descender)
            } else {
                m.descender
            },
            x_height: m.x_height,
            cap_height: m.cap_height,
            ..from.clone()
        };
        (from, to)
    }
}

/// Every code point that the font draws, and the glyph that draws it.
fn held_code_points(font: &Font) -> std::collections::HashMap<char, String> {
    font.ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().map(move |c| (*c, g.name.clone())))
        .collect()
}

/// Whether two sets of lines are the same, to a hundredth of a unit.
fn same_lines(a: &Metrics, b: &Metrics) -> bool {
    [
        (a.ascender, b.ascender),
        (a.descender, b.descender),
        (a.x_height, b.x_height),
        (a.cap_height, b.cap_height),
    ]
    .iter()
    .all(|(x, y)| (x - y).abs() < 0.01)
}

/// Carry the skeleton and anchors of a seeded glyph, and the placement of its parts,
/// from `from` lines onto `to` lines, zone by zone (see [`crate::zones`]).
fn fit_to_lines(font: &Font, glyph: &mut Glyph, from: &Metrics, to: &Metrics) -> Result<()> {
    // A glyph drawn wholly under the baseline (a Kannada vattu, a Gurmukhi
    // subscript) is a form of its own, not a tail. Fitted line by line, it
    // would be pressed flat into a shallower descender and keep its width;
    // it is scaled whole instead, so it keeps its shape at the size the
    // descender allows.
    if let Some(scale) = whole_scale_under_the_line(glyph, from, to)? {
        let map = |p: kurbo::Point| kurbo::Point::new(p.x * scale, p.y * scale);
        for stroke in &mut glyph.strokes {
            stroke.skeleton =
                SvgPath::from_bezpath(&crate::zones::map_path(&stroke.skeleton.to_bezpath()?, map));
        }
        for anchor in &mut glyph.anchors {
            let p = map(kurbo::Point::new(anchor.x, anchor.y));
            (anchor.x, anchor.y) = (p.x, p.y);
        }
        for component in &mut glyph.components {
            let p = map(kurbo::Point::new(
                component.transform[4],
                component.transform[5],
            ));
            (component.transform[4], component.transform[5]) = (p.x, p.y);
        }
        glyph.advance *= scale;
        // The pen scales with the form, by the square root of the scale: a
        // form half the size keeps seven tenths of the pen, so its strokes
        // stay apart as they were drawn, and the form still reads as a part
        // of the letter above it rather than a hairline under it.
        glyph.pen_scale =
            Some(((glyph.pen_scale.unwrap_or(1.0) * scale.sqrt()) * 1000.0).round() / 1000.0);
        return Ok(());
    }
    let zones = crate::zones::GlyphZones::of(font, glyph, from, to);
    let map = |p: kurbo::Point| zones.map(p);
    for stroke in &mut glyph.strokes {
        stroke.skeleton =
            SvgPath::from_bezpath(&crate::zones::map_path(&stroke.skeleton.to_bezpath()?, map));
    }
    for anchor in &mut glyph.anchors {
        let p = map(kurbo::Point::new(anchor.x, anchor.y));
        anchor.y = p.y;
    }
    for component in &mut glyph.components {
        let p = map(kurbo::Point::new(
            component.transform[4],
            component.transform[5],
        ));
        component.transform[5] = p.y;
    }
    Ok(())
}

/// The scale that fits a glyph drawn wholly under the baseline into the
/// font's descender: the ratio of the descenders, when the font's is the
/// shallower. `None` for a glyph that reaches above the baseline, draws
/// nothing, or already fits.
fn whole_scale_under_the_line(glyph: &Glyph, from: &Metrics, to: &Metrics) -> Result<Option<f64>> {
    use kurbo::Shape as _;
    // A letter with a part (a consonant with its nukta) is not a form under
    // the line, however low its own strokes lie.
    if !glyph.components.is_empty() {
        return Ok(None);
    }
    let mut top = f64::NEG_INFINITY;
    for stroke in &glyph.strokes {
        let b = stroke.skeleton.to_bezpath()?.bounding_box();
        top = top.max(b.y1);
    }
    if !top.is_finite() || top > 0.0 || from.descender >= 0.0 || to.descender >= 0.0 {
        return Ok(None);
    }
    let scale = to.descender / from.descender;
    Ok((scale < 1.0 - 1e-9).then_some(scale))
}

/// The glyph of `font` that a template entry is a look-alike of: its `same_as`,
/// unscaled, when the two code points are known twins
/// ([`crate::look_alikes::TWINS`]). A `same_as` that only provides a starting
/// drawing (`З` from `3`, a small capital from a capital) is copied instead.
fn twin_source<'a>(tg: &TemplateGlyph, font: &'a Font) -> Option<&'a Glyph> {
    let name = tg.same_as.as_deref().filter(|n| *n != tg.name)?;
    if tg.scale.is_some() {
        return None;
    }
    let source = font.glyphs.get(name)?;
    tg.unicodes
        .iter()
        .any(|&u| {
            source
                .unicodes
                .iter()
                .any(|&v| crate::look_alikes::are_twins(u, v))
        })
        .then_some(source)
}

fn scaled(stroke: &Stroke, scale: f64) -> Result<Stroke> {
    if scale == 1.0 {
        return Ok(stroke.clone());
    }
    let path = Affine::scale(scale) * stroke.skeleton.to_bezpath()?;
    Ok(Stroke {
        skeleton: SvgPath::from_bezpath(&path),
        ..stroke.clone()
    })
}

/// A colour layer scales with the template frame the way a skeleton does, so
/// an emoji drawn in one frame lands the same size in a font of another upm.
fn scaled_layer(layer: &ColorLayer, scale: f64) -> Result<ColorLayer> {
    if scale == 1.0 {
        return Ok(layer.clone());
    }
    let map = Affine::scale(scale);
    Ok(ColorLayer {
        color: layer.color,
        gradient: layer.gradient.map(|g| Gradient {
            x0: g.x0 * scale,
            y0: g.y0 * scale,
            x1: g.x1 * scale,
            y1: g.y1 * scale,
            color: g.color,
        }),
        alpha: layer.alpha,
        outline: layer
            .outline
            .iter()
            .map(|c| {
                Ok(Contour {
                    path: SvgPath::from_bezpath(&(map * c.path.to_bezpath()?)),
                })
            })
            .collect::<Result<Vec<_>>>()?,
    })
}

// Why not the CLI or the UI: these tests check the built-in template data where it lives. The
// CLI would see only `font new` fail, not which entry of the JSON is wrong.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    // Kept next to the data: through the CLI a capital without its leg is
    // still a valid glyph. Only a picture shows that it looks like a 9.
    #[test]
    fn the_cursive_capital_ya_keeps_its_leg() {
        use kurbo::Shape;
        let template = builtin("cyrillic-cursive").expect("parses");
        let ya = template
            .glyphs
            .iter()
            .find(|g| g.name == "Ya-cy")
            .expect("Ya-cy is in the template");
        let bounds = |id: &str| {
            ya.strokes.iter().find(|s| s.id == id).map(|s| {
                s.skeleton
                    .to_bezpath()
                    .expect("skeleton parses")
                    .bounding_box()
            })
        };
        let bowl = bounds("body").expect("Я has a bowl");
        let leg = bounds("leg").expect("Я has a leg");
        assert!(leg.min_y() <= 40.0, "the leg reaches the baseline: {leg:?}");
        assert!(
            leg.min_x() < bowl.min_x(),
            "the leg lands left of the bowl: leg {leg:?}, bowl {bowl:?}"
        );
    }

    // Kept next to the data: the CLI would only see `font new` failing, not
    // which entry of the JSON is wrong.
    #[test]
    fn latin_basic_parses_with_unique_names_and_unicodes() {
        for name in NAMES {
            let t = builtin(name).expect("parses");
            assert_eq!(&t.name, name);
            assert!(!t.glyphs.is_empty());
            let mut names = std::collections::BTreeSet::new();
            let mut unicodes = std::collections::BTreeSet::new();
            for g in &t.glyphs {
                assert!(names.insert(g.name.clone()), "duplicate glyph {}", g.name);
                for u in &g.unicodes {
                    assert!(unicodes.insert(*u), "duplicate unicode {u:?} on {}", g.name);
                }
                let space = g.name == "space"
                    || (!g.unicodes.is_empty() && g.unicodes.iter().all(|c| c.is_whitespace()));
                assert!(
                    !g.strokes.is_empty() || space || !g.components.is_empty(),
                    "{name}: {} has no strokes and no components",
                    g.name
                );
                for s in &g.strokes {
                    s.validate()
                        .unwrap_or_else(|e| panic!("{}/{}: {e}", g.name, s.id));
                }
            }
        }
        // 405, the Extended-A letters Ħ Ĳ Ŀ Ŋ Ŧ and the Latin-1 signs (32),
        // the comma accent and turned comma marks (2), the bulk-fill
        // symbols (51), and the Mathematical Operators block (247).
        assert_eq!(builtin("latin-basic").expect("parses").glyphs.len(), 737);
    }

    // The middle dot (·, U+00B7) is the period lifted to mid x-height, not
    // a dot redrawn by hand, so it follows every later change to the period.
    // The lift written here is the template's first guess. When loveletter places
    // the dot, it measures the period's ink and centres the dot on the middle of the
    // x-height in every style (see `mark_seating`), as the CLI tests measure.
    #[test]
    fn middle_dot_reuses_the_period_at_mid_height() {
        for name in ["latin-basic", "latin-cursive"] {
            let template = builtin(name).expect("parses");
            let middledot = template
                .glyphs
                .iter()
                .find(|g| g.name == "middledot")
                .unwrap_or_else(|| panic!("{name} has a middledot"));
            assert_eq!(middledot.unicodes, ['\u{00B7}']);
            let period = template
                .glyphs
                .iter()
                .find(|g| g.name == "period")
                .unwrap_or_else(|| panic!("{name} has a period"));
            assert_eq!(
                middledot.advance, period.advance,
                "{name}: as wide as the period"
            );
            assert!(
                middledot.strokes.is_empty(),
                "{name}: drawn from the period"
            );
            assert_eq!(middledot.components.len(), 1);
            let component = &middledot.components[0];
            assert_eq!(component.base, "period");
            assert_eq!(
                component.transform,
                [1.0, 0.0, 0.0, 1.0, 0.0, 210.0],
                "{name}: the period's dot lifted from the baseline (40) to mid x-height (250)"
            );
        }
    }

    // The CLI reports a base that is missing or added too late as `glyph X
    // does not exist`, without saying which entry asked for it. So this test checks
    // the order of the CJK characters next to the data.
    #[test]
    fn cjk_basic_composes_each_character_from_an_earlier_one() {
        let template = builtin("cjk-basic").expect("parses");
        // 1095 characters and parts, the Japanese forms of twelve (with 骨
        // and 曜 themselves), the 330 parts the block waited on (with 丶's
        // four position forms), six characters that hold 丶 where a centred
        // overlay would not (压 圡 氷 㕚 冭 枣), and the 200 most frequent
        // characters the structures leave whole and 爪, with 彐 and 壳, ⺮
        // drawn as 竹's top form, 走 drawn to wrap, 與 舆 drawn whole, 莫, and
        // the top forms of 雨, 莫, 𡨄 and 角 and the outer form of 虍. 得 行 很
        // 德 往 徐 keep the straight 彳 that 彳's flat form draws. 208 position
        // forms come from Sea of Love (马 立 目 山 on the left, 气 户 鬼 鹿 as
        // outer parts, 穴 山 日 on top).
        assert_eq!(template.glyphs.len(), 1893);
        let mut seen = std::collections::BTreeSet::new();
        for glyph in &template.glyphs {
            for component in &glyph.components {
                assert!(
                    seen.contains(&component.base),
                    "{} uses `{}`, which comes later or is absent",
                    glyph.name,
                    component.base
                );
            }
            seen.insert(glyph.name.clone());
        }
    }

    // Checked next to the data for the same reason: the CLI sees only
    // `font new` failing, not which kana of the JSON is placed before the
    // kana that it is built from. A voiced kana is its base and one voicing
    // mark (か and ゛ for が, は and ゜ for ぱ), and the base offers the mark a
    // `top` anchor. A small kana is its full form placed smaller. The marks
    // take no room of their own.
    #[test]
    fn kana_basic_builds_each_voiced_and_small_kana_from_an_earlier_one() {
        let template = builtin("kana-basic").expect("parses");
        assert_eq!(template.glyphs.len(), 198);
        let mut seen = std::collections::BTreeSet::new();
        for glyph in &template.glyphs {
            for component in &glyph.components {
                assert!(
                    seen.contains(&component.base),
                    "{} uses `{}`, which comes later or is absent",
                    glyph.name,
                    component.base
                );
            }
            seen.insert(glyph.name.clone());
        }
        let by_name: std::collections::BTreeMap<&str, &TemplateGlyph> = template
            .glyphs
            .iter()
            .map(|g| (g.name.as_str(), g))
            .collect();
        let marks = ["uni3099", "uni309A"];
        for mark in marks {
            let m = by_name[mark];
            assert_eq!(m.advance, 0.0, "{mark} takes no room of its own");
            assert!(
                m.anchors.iter().any(|a| a.name == "_top"),
                "{mark} attaches at the top"
            );
        }
        // The voiced kana whose code point is not one past the code point of its
        // base (two past for the semi-voiced): ゔ ヴ and the four of ヷ to ヺ.
        let apart = [
            ('ゔ', 'う'),
            ('ヴ', 'ウ'),
            ('ヷ', 'ワ'),
            ('ヸ', 'ヰ'),
            ('ヹ', 'ヱ'),
            ('ヺ', 'ヲ'),
        ];
        let (mut voiced, mut small) = (0, 0);
        for glyph in &template.glyphs {
            let c = glyph.unicodes[0];
            let placed: Vec<&TemplateGlyph> = glyph
                .components
                .iter()
                .map(|p| by_name[p.base.as_str()])
                .collect();
            match placed.as_slice() {
                [] => {}
                // The spacing ゛ and ゜: the mark alone, moved into the em.
                [mark] if marks.contains(&mark.name.as_str()) => {
                    assert_eq!(
                        u32::from(c),
                        u32::from(mark.unicodes[0]) + 2,
                        "{}",
                        glyph.name
                    );
                }
                [full] => {
                    let t = glyph.components[0].transform;
                    assert!(
                        t[0] < 0.8 && (t[0] - t[3]).abs() < 1e-9,
                        "{}: {t:?}",
                        glyph.name
                    );
                    let full_c = full.unicodes[0];
                    let expected = match c {
                        'ゕ' => 'か',
                        'ゖ' => 'け',
                        'ヵ' => 'カ',
                        'ヶ' => 'ケ',
                        _ => char::from_u32(u32::from(c) + 1).expect("a kana"),
                    };
                    assert_eq!(full_c, expected, "{} is {} small", glyph.name, full.name);
                    small += 1;
                }
                [base, mark] => {
                    assert!(marks.contains(&mark.name.as_str()), "{}", glyph.name);
                    assert!(
                        base.anchors.iter().any(|a| a.name == "top"),
                        "{} offers the mark a place",
                        base.name
                    );
                    let step = if mark.name == "uni3099" { 1 } else { 2 };
                    let expected_base = apart.iter().find(|(v, _)| *v == c).map_or_else(
                        || char::from_u32(u32::from(c) - step).expect("a kana"),
                        |(_, b)| *b,
                    );
                    assert_eq!(
                        base.unicodes[0], expected_base,
                        "{} is {} with {}",
                        glyph.name, base.name, mark.name
                    );
                    voiced += 1;
                }
                more => panic!("{} places {} parts", glyph.name, more.len()),
            }
        }
        // 26 hiragana (ゔ and the five ぱ among them), 30 katakana (ヴ, ヷ to
        // ヺ and the five パ among them), and the voiced iteration marks ゞ ヾ.
        assert_eq!(voiced, 58);
        // 12 small hiragana and 12 small katakana.
        assert_eq!(small, 24);
    }

    // Kept next to the data: the CLI would only see `font new` failing, not
    // which emoji layer of the JSON is wrong. The pen never redraws a colour
    // layer, so no later step would notice a broken one either.
    #[test]
    fn emoji_template_colour_layers_seed_as_filled_shapes() {
        let emoji = builtin("emoji-basic").expect("parses");
        for g in &emoji.glyphs {
            assert!(
                !g.layers.is_empty(),
                "{} is an emoji: it carries its colours",
                g.name
            );
            for layer in &g.layers {
                assert!(!layer.outline.is_empty(), "{}: a layer is a shape", g.name);
                for contour in &layer.outline {
                    contour
                        .path
                        .to_bezpath()
                        .unwrap_or_else(|e| panic!("{}/{}: {e}", g.name, contour.path.as_str()));
                }
            }
        }

        let mut font = Font::new("Demo", "Regular", crate::model::Metrics::default());
        emoji.seed(&mut font).expect("seeds");
        let grinning = font.glyph("grinning").expect("seeded");
        assert!(grinning.layers.len() >= 2, "a face is more than one colour");
        assert!(
            !grinning.strokes.is_empty(),
            "the strokes stay the monochrome fallback"
        );

        // Seeding scales a layer with the frame, like a skeleton.
        let mut small = Font::new(
            "Demo",
            "Regular",
            crate::model::Metrics {
                upm: 500,
                ..crate::model::Metrics::default()
            },
        );
        emoji.seed(&mut small).expect("seeds");
        assert_ne!(
            small.glyph("grinning").expect("seeded").layers[0].outline[0]
                .path
                .as_str(),
            grinning.layers[0].outline[0].path.as_str()
        );
    }

    // A joining template is only useful if every form names a letter that the
    // template ships, and if its letters carry the forms that their joining class
    // allows: a dual-joining letter all four, a right-joining one only the
    // final. The feature generator reads the forms and the compiler reads the pairs,
    // so nothing else would catch a form of a letter that does not exist.
    #[test]
    fn a_joining_template_ships_every_form_and_its_letter() {
        let t = builtin("arabic-basic").expect("parses");
        let names: std::collections::BTreeSet<&str> =
            t.glyphs.iter().map(|g| g.name.as_str()).collect();
        let mut forms: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
            std::collections::BTreeMap::new();
        for g in &t.glyphs {
            let Some(shaping) = &g.shaping else {
                continue;
            };
            let base = crate::model::joining_base(&g.name).expect("a form names its letter");
            assert!(
                names.contains(base),
                "{} is a form of {base}, which the template does not ship",
                g.name
            );
            forms.entry(base).or_default().insert(shaping.feature());
        }
        // Three forms, not four: the isolated position is the letter itself,
        // so a template needs no glyph for it.
        let beh: Vec<&str> = forms
            .get("beh")
            .map(|f| f.iter().copied().collect())
            .unwrap_or_default();
        assert_eq!(beh, ["fina", "init", "medi"], "{forms:?}");
        assert_eq!(
            forms.get("alef"),
            Some(&std::collections::BTreeSet::from(["fina"])),
            "{forms:?}"
        );
    }

    // A mark template is only useful if every mark has a base to land on, and if
    // an above vowel offers the tone mark a place to stack. The compiler
    // writes `mark` and `mkmk` from those anchor pairs, and a mark with no
    // pair silently gets no lookup. The template's own frame must also hold
    // the marks: they are drawn at their height over an imagined base, and
    // take no room of their own.
    #[test]
    fn a_mark_template_ships_a_base_for_every_mark() {
        for name in ["thai-basic", "lao-basic"] {
            let t = builtin(name).expect("parses");
            let marks: Vec<&TemplateGlyph> = t
                .glyphs
                .iter()
                .filter(|g| {
                    g.anchors
                        .iter()
                        .any(|a| crate::model::mark_group(&a.name).is_some())
                })
                .collect();
            assert!(
                marks.len() >= 3,
                "{name}: an above vowel, a below vowel and a tone mark"
            );
            let mut stacks = 0;
            for mark in &marks {
                assert_eq!(mark.advance, 0.0, "{name}: {} takes no room", mark.name);
                for a in &mark.anchors {
                    let Some(group) = crate::model::mark_group(&a.name) else {
                        stacks += 1;
                        continue;
                    };
                    let bases = t
                        .glyphs
                        .iter()
                        .filter(|g| {
                            g.name != mark.name && g.anchors.iter().any(|b| b.name == group)
                        })
                        .count();
                    assert!(
                        bases > 0,
                        "{name}: {} attaches to `{group}`, which nothing offers",
                        mark.name
                    );
                }
            }
            assert!(
                stacks > 0,
                "{name}: no mark offers a place for a tone mark to stack on"
            );
            // Every consonant offers both places.
            let consonants = t.glyphs.iter().filter(|g| {
                g.anchors.iter().any(|a| a.name == "top")
                    && !g.anchors.iter().any(|a| a.name.starts_with('_'))
            });
            for c in consonants {
                assert!(
                    c.anchors.iter().any(|a| a.name == "bottom"),
                    "{name}: {} has no `bottom`",
                    c.name
                );
            }
        }
    }
}
