//! Stroke expansion: the expander sweeps a pen along each skeleton path and turns the result
//! into filled outlines.
//!
//! For each glyph, the expander takes these steps:
//! - it resolves the pen of each stroke (role rules, width profile);
//! - it sweeps each piece (kurbo for round and elliptical pens, convex hulls for rectangular pens);
//! - it adds terminals and unions everything with i_overlay;
//! - it refits the polygons to cubic Béziers with kurbo's simplifier.

pub(crate) mod boolean;
mod craft;
pub(crate) mod pressure;
mod serifs;
mod speed;
mod sweep;

use kurbo::BezPath;

use crate::model::{
    Contour, Font, Glyph, Metrics, Pen, Stroke, StrokeRole, Style, SvgPath, Terminal,
};
use crate::{Error, ErrorCode, Result};

pub use boolean::{clip, union};
pub use serifs::{EndKind, EndReport, EndSource, StrokeEnds, stroke_ends};

/// The version of the drawing engine, the code that turns a glyph's strokes, pen and style
/// into an outline. We raise it whenever a change to that code moves an outline drawn from
/// the same strokes. A digest of the templates' outlines in the CLI tests detects such a move.
/// `Font::draw_engine` then shows that a font drawn by an older engine has stale outlines,
/// and the review reports it.
pub const DRAW_ENGINE: u32 = 21;

/// The narrowest that a style which narrows its strokes where they crowd draws a stroke:
/// this fraction of the width that the pen draws there in full. A stroke drawn thinner
/// looks lighter than the rest of its glyph, and the review reports it (see
/// `stroke_width`).
pub const NARROWEST: f64 = 0.75;

/// A stroke's width profile, made ready to be read at many places along the stroke.
pub(crate) struct Profile<'a>(sweep::Widths<'a>);

impl<'a> Profile<'a> {
    pub(crate) fn of(profile: &'a crate::model::WidthProfile) -> Profile<'a> {
        Profile(sweep::Widths::of(profile))
    }

    /// The width at `t` along the stroke, as a fraction of the pen.
    pub(crate) fn at(&self, t: f64) -> f64 {
        self.0.at(t)
    }
}

/// Half the thickness of the mark that `pen`, drawn `width` wide, leaves across a stroke,
/// measured along `normal` (a unit vector).
pub(crate) fn pen_half_mark(pen: &Pen, width: f64, normal: kurbo::Vec2) -> f64 {
    sweep::half_extent(pen, width, normal)
}

/// Expand a glyph as the font holds it: its own strokes, then every
/// component (recursively, with the component's transform). CJK characters are built this
/// way: a character is a few radicals, and each radical is a few strokes. A radical squeezed
/// into its slot is drawn from its skeleton with the character's pen, so it keeps the font's
/// stroke weight (see [`crate::parts::part_drawn`]). A part that is only moved, a mark, or a
/// baked outline is placed as its outline.
pub fn expand_named(font: &Font, name: &str, opts: &ExpandOptions) -> Result<Vec<Contour>> {
    expand_in(font, font.glyph(name)?, opts)
}

/// Expand a glyph as it would be drawn in `font`, whether or not the font
/// holds it yet: its own strokes, then its components from the font. An operation that
/// rebuilds a glyph (linking a look-alike, detaching a part) uses this to draw the result
/// before the change is applied.
///
/// A part placed by its outline is drawn in the style of the glyph that places it, with the
/// part's own pen: a Cyrillic `о` built from the Latin `o` shares its skeleton and is drawn in
/// the Cyrillic style. Within one script the two pens are the same, so nothing changes there.
/// A part drawn from its skeleton is drawn with the pen of the glyph that places it, like that
/// glyph's own strokes.
pub fn expand_in(font: &Font, glyph: &Glyph, opts: &ExpandOptions) -> Result<Vec<Contour>> {
    let mut stack = Vec::new();
    resolve_components(font, glyph, font.style_of(glyph), opts, &mut stack)
}

/// Expand a glyph with `style` in place of the font's own style (for example, a master's
/// weight). Its own strokes and every part that it is built from are drawn with that style;
/// the parts come from `font`.
pub fn expand_with_style(
    font: &Font,
    glyph: &Glyph,
    style: &Style,
    opts: &ExpandOptions,
) -> Result<Vec<Contour>> {
    let mut stack = Vec::new();
    resolve_components(font, glyph, style, opts, &mut stack)
}

fn resolve_components(
    font: &Font,
    glyph: &Glyph,
    style: &Style,
    opts: &ExpandOptions,
    stack: &mut Vec<String>,
) -> Result<Vec<Contour>> {
    let name = glyph.name.as_str();
    // A glyph whose stored outline was drawn from the drawing that it would
    // be drawn from now keeps it (see `stamps`).
    if stack.is_empty()
        && let Some(outline) = still_drawn(font, glyph, style, opts)?
    {
        return Ok(outline);
    }
    if stack.iter().any(|n| n == name) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("the components form a cycle at `{name}`"),
        ));
    }
    // A baked part is placed as its outline: its strokes no longer define its shape.
    if !stack.is_empty() && glyph.baked {
        return Ok(glyph.outline.clone());
    }
    // A part that is squeezed, turned or drawn with another pen is drawn from its skeleton,
    // with this glyph's pen, and placed beside the glyph's own strokes (see `parts`).
    // The other parts are placed by their outline.
    let (drawn, placed) = crate::parts::drawn_and_placed(font, glyph);
    let drawn = drawn.as_ref().unwrap_or(glyph);
    // Stems crowded in a monospace cell get more room (see `crowded_stems`):
    // the inner stems are drawn thinner, and the outer stems further out.
    let relieved = crate::crowded_stems::relieved(font, drawn, style)?;
    let drawing = relieved.as_ref().unwrap_or(drawn);
    let mut contours = expand_glyph(drawing, style, &font.metrics, opts)?;
    // The person's moves of single outline points go on top of the merged
    // drawing (see `outline_overrides`). A variable build keeps each stroke's
    // contours apart, so it has no merged points to move.
    if !glyph.overrides.is_empty() && opts.merge_strokes {
        contours = crate::outline_overrides::apply(font, glyph, drawing, style, contours);
    }
    if glyph.components.is_empty() {
        return Ok(contours);
    }
    stack.push(name.to_owned());
    // First come the marks and baked pieces inside the parts drawn from their skeleton,
    // then the glyph's own components, placed by their outline.
    let whole: Vec<&crate::model::Component> = if std::ptr::eq(drawn, glyph) {
        placed
    } else {
        drawn.components.iter().chain(placed).collect()
    };
    for component in whole {
        let base = resolve_components(font, font.glyph(&component.base)?, style, opts, stack)?;
        let affine = crate::parts::placed_affine(font, glyph, component);
        for contour in base {
            contours.push(Contour {
                path: SvgPath::from_bezpath(&(affine * contour.path.to_bezpath()?)),
            });
        }
    }
    stack.pop();
    Ok(contours)
}

/// How many contours of the outline of `glyph` each part that it places
/// whole supplies, in the order in which the outline holds them: after the
/// contours of the glyph's own drawing. A redraw reads this to say in which
/// piece of a glyph the outline moved.
pub(crate) fn placed_contours(font: &Font, glyph: &Glyph) -> Result<Vec<(String, usize)>> {
    let style = font.style_of(glyph);
    let opts = ExpandOptions::default();
    let (drawn, placed) = crate::parts::drawn_and_placed(font, glyph);
    // The same parts, in the same order, as `resolve_components` places.
    let whole: Vec<&crate::model::Component> = match &drawn {
        Some(drawn) => drawn.components.iter().chain(placed).collect(),
        None => placed,
    };
    let mut stack = vec![glyph.name.clone()];
    whole
        .into_iter()
        .map(|component| {
            let base = font.glyph(&component.base)?;
            let contours = resolve_components(font, base, style, &opts, &mut stack)?;
            Ok((component.base.clone(), contours.len()))
        })
        .collect()
}

/// The drawing of `glyph` when its outline is that drawing alone: no part
/// placed whole (a mark, a baked piece, a part only moved), no point moved
/// by hand. `None` for any other glyph.
fn sole_drawing(font: &Font, glyph: &Glyph, style: &Style) -> Result<Option<Glyph>> {
    if glyph.baked || !glyph.overrides.is_empty() {
        return Ok(None);
    }
    let (drawn, placed) = crate::parts::drawn_and_placed(font, glyph);
    if !placed.is_empty() {
        return Ok(None);
    }
    let drawn = drawn.unwrap_or_else(|| glyph.clone());
    if !drawn.components.is_empty() {
        return Ok(None);
    }
    let relieved = crate::crowded_stems::relieved(font, &drawn, style)?;
    Ok(Some(relieved.unwrap_or(drawn)))
}

/// Lowercase hexadecimal of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A stamp of an outline in the form that the font file stores, so that
/// saving and loading the outline leave its stamp as it was (an outline
/// read back is rounded to the stored digits). Any other change to the
/// outline changes the stamp.
fn outline_stamp(outline: &[Contour]) -> String {
    use sha2::Digest as _;
    let stored = crate::stored_outline::as_stored(outline);
    let outline = stored.as_deref().unwrap_or(outline);
    let mut hash = sha2::Sha256::new();
    for contour in outline {
        hash.update(format!("{:?}", contour.path).as_bytes());
        hash.update(b"|");
    }
    hex(&hash.finalize()[..16])
}

/// Whether reading the stamps is turned off (`LOVELETTER_DRAW_EVERY_OUTLINE`),
/// to measure what they save and to prove that they change nothing.
fn stamps_off() -> bool {
    std::env::var_os("LOVELETTER_DRAW_EVERY_OUTLINE").is_some()
}

/// The stored outline of `glyph`, when its stamp says that drawing it now
/// would give that outline: the drawing is the one that it was drawn from,
/// by this build, and the outline is still the one that the drawing gave.
fn still_drawn(
    font: &Font,
    glyph: &Glyph,
    style: &Style,
    opts: &ExpandOptions,
) -> Result<Option<Vec<Contour>>> {
    let Some(from) = stamps::get(font, &glyph.name) else {
        return Ok(None);
    };
    if stamps_off() {
        return Ok(None);
    }
    if from.outline != outline_stamp(&glyph.outline) {
        NOT_KEPT_OUTLINE.tallied(|| ());
        return Ok(None);
    }
    let Some(drawing) = sole_drawing(font, glyph, style)? else {
        return Ok(None);
    };
    let key = remembered::Key::of(&drawing, style, &font.metrics, opts);
    if key.stamp() != from.drawing {
        NOT_KEPT_DRAWING.tallied(|| ());
        return Ok(None);
    }
    if let Some(share) = from.share {
        remembered::keep_share(key, share);
    }
    KEPT.tallied(|| ());
    Ok(Some(glyph.outline.clone()))
}

/// The stamp for `outline`, just drawn for `glyph` in `font` with the
/// default tolerances, or `None` when the outline is not the glyph's
/// drawing alone. The caller stores it beside the outline.
pub fn outline_drawn_from(
    font: &Font,
    glyph: &Glyph,
    outline: &[Contour],
) -> Result<Option<crate::model::OutlineDrawnFrom>> {
    let style = font.style_of(glyph);
    let Some(drawing) = sole_drawing(font, glyph, style)? else {
        return Ok(None);
    };
    let key = remembered::Key::of(&drawing, style, &font.metrics, &ExpandOptions::default());
    Ok(Some(crate::model::OutlineDrawnFrom {
        drawing: key.stamp(),
        outline: outline_stamp(outline),
        share: remembered::share(&key),
    }))
}

/// What each glyph's stored outline was drawn from, for every font that this
/// process opened: a stamp of the drawing and of the outline in its stored
/// form (see [`still_drawn`]). The stamps are derived, so they live beside
/// the font, never in its glyphs, files or history: a stamp in a glyph made
/// it count as changed when only its stamp moved. A stale or missing entry
/// costs only a drawing, since the outline stamp then no longer matches.
///
/// Each style keeps its stamps in a file of its own in its `.loveletter`
/// folder, one line per glyph, added to at each save, so a one-glyph edit
/// writes one line. The first line names the build; a file of another build
/// is dropped, since its drawings would be another code's.
pub mod stamps {
    use std::collections::HashMap;
    use std::io::Write as _;
    use std::path::Path;
    use std::sync::{Mutex, OnceLock};

    use crate::model::{Font, OutlineDrawnFrom};

    /// The family, the style and the glyph.
    type Name = (String, String, String);

    /// The family and the style.
    type Style = (String, String);

    /// A glyph and its stamp, or `None` for a stamp taken away.
    type Entry = (String, Option<OutlineDrawnFrom>);

    #[derive(Default)]
    struct Memory {
        stamps: HashMap<Name, OutlineDrawnFrom>,
        /// The entries set since the style's file was last written, by
        /// family and style. `None` takes a glyph's stamp away.
        unwritten: HashMap<Style, Vec<Entry>>,
    }

    fn memory() -> &'static Mutex<Memory> {
        static MEMORY: OnceLock<Mutex<Memory>> = OnceLock::new();
        MEMORY.get_or_init(Default::default)
    }

    fn name(font: &Font, glyph: &str) -> Name {
        (
            font.info.family.clone(),
            font.info.style_name.clone(),
            glyph.to_owned(),
        )
    }

    /// The header of a file of stamps: the build whose drawings they are.
    fn header() -> String {
        format!("loveletter outline stamps, build {}", crate::SOURCES)
    }

    pub(crate) fn get(font: &Font, glyph: &str) -> Option<OutlineDrawnFrom> {
        memory()
            .lock()
            .ok()?
            .stamps
            .get(&name(font, glyph))
            .cloned()
    }

    pub(crate) fn set(font: &Font, glyph: &str, from: Option<OutlineDrawnFrom>) {
        let Ok(mut memory) = memory().lock() else {
            return;
        };
        let key = name(font, glyph);
        let same = memory.stamps.get(&key) == from.as_ref();
        if same {
            return;
        }
        match &from {
            Some(from) => memory.stamps.insert(key, from.clone()),
            None => memory.stamps.remove(&key),
        };
        memory
            .unwritten
            .entry((font.info.family.clone(), font.info.style_name.clone()))
            .or_default()
            .push((glyph.to_owned(), from));
    }

    /// Read the stamps of `font`'s style from `file`. A missing file, or one
    /// of another build, holds none.
    pub fn load(font: &Font, file: &Path) {
        let Ok(text) = std::fs::read_to_string(file) else {
            return;
        };
        let mut lines = text.lines();
        if lines.next() != Some(header().as_str()) {
            return;
        }
        let Ok(mut memory) = memory().lock() else {
            return;
        };
        for line in lines {
            let mut fields = line.split('\t');
            let Some(glyph) = fields.next() else {
                continue;
            };
            let key = name(font, glyph);
            match (fields.next(), fields.next(), fields.next()) {
                (Some(drawing), Some(outline), share) => {
                    let share = share.and_then(|s| s.parse().ok());
                    memory.stamps.insert(
                        key,
                        OutlineDrawnFrom {
                            drawing: drawing.to_owned(),
                            outline: outline.to_owned(),
                            share,
                        },
                    );
                }
                _ => {
                    memory.stamps.remove(&key);
                }
            }
        }
    }

    /// Add the stamps of `font`'s style set since the last write to `file`.
    /// A file of another build, or one grown past twice the stamps it holds,
    /// is written anew. A stamp that cannot be written is only lost.
    pub fn save(font: &Font, file: &Path) {
        let Ok(mut memory) = memory().lock() else {
            return;
        };
        let style = (font.info.family.clone(), font.info.style_name.clone());
        let Some(unwritten) = memory.unwritten.remove(&style) else {
            return;
        };
        let line = |glyph: &str, from: &Option<OutlineDrawnFrom>| match from {
            Some(f) => match f.share {
                Some(share) => format!("{glyph}\t{}\t{}\t{share}\n", f.drawing, f.outline),
                None => format!("{glyph}\t{}\t{}\n", f.drawing, f.outline),
            },
            None => format!("{glyph}\n"),
        };
        let held = memory
            .stamps
            .keys()
            .filter(|(family, style_name, _)| *family == style.0 && *style_name == style.1)
            .count();
        let current = std::fs::read_to_string(file).ok();
        let fresh = current.as_ref().is_none_or(|text| {
            text.lines().next() != Some(header().as_str()) || text.lines().count() > 2 * held + 64
        });
        if fresh {
            let mut text = format!("{}\n", header());
            for ((_, _, glyph), from) in memory
                .stamps
                .iter()
                .filter(|((family, style_name, _), _)| *family == style.0 && *style_name == style.1)
            {
                text.push_str(&line(glyph, &Some(from.clone())));
            }
            let partial = file.with_extension("writing");
            if std::fs::write(&partial, text).is_ok() {
                let _ = std::fs::rename(&partial, file);
            }
        } else if let Ok(mut out) = std::fs::OpenOptions::new().append(true).open(file) {
            let text: String = unwritten.iter().map(|(g, f)| line(g, f)).collect();
            let _ = out.write_all(text.as_bytes());
        }
    }
}

/// Tolerances. The defaults are fixed, so every surface produces the same output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpandOptions {
    /// Tolerance in font units for flattening curves in the boolean step.
    pub flatten_tolerance: f64,
    /// Accuracy in font units for fitting curves when polygons are turned back into Béziers.
    pub refit_accuracy: f64,
    /// Tolerance that the expander passes to kurbo's stroker.
    pub stroke_tolerance: f64,
    /// Whether to merge every stroke into one outline. True (the static build) merges them.
    /// False (the variable build) keeps the contours of each stroke, which overlap where
    /// strokes cross. Strokes that touch at one weight and not at another then keep the same
    /// contours in every master.
    pub merge_strokes: bool,
}

impl Default for ExpandOptions {
    fn default() -> Self {
        ExpandOptions {
            flatten_tolerance: 0.05,
            refit_accuracy: 0.25,
            stroke_tolerance: 0.1,
            merge_strokes: true,
        }
    }
}

/// The pen a stroke is actually drawn with, after the font's rules.
pub fn effective_pen(glyph: &Glyph, stroke: &Stroke, style: &Style) -> Pen {
    let mut pen = glyph.pen_under(&style.pen);
    let factor = match stroke.role {
        StrokeRole::Stem | StrokeRole::Join => style.rules.stem_scale,
        StrokeRole::Hairline => style.rules.hairline_ratio,
        StrokeRole::Bowl | StrokeRole::Arm | StrokeRole::Crossbar | StrokeRole::Flourish => 1.0,
        // A Han kind is drawn at the pen's own weight. Its corners follow the pen's style
        // (square under a sans or Song pen, rounded under the brush), whatever the pen's
        // own join.
        _ => {
            pen.join = crate::stroke_role::corner_join(&pen);
            1.0
        }
    };
    pen.width *= factor;
    pen
}

/// Expand every stroke of a glyph into closed outline contours, with the
/// optical corrections that the style's rules set. A glyph with no strokes yields no
/// contours.
///
/// The expander does not expand a recent drawing again. The outline depends only on the
/// glyph (all but its outline), the style, the metrics and the tolerances, and the expander
/// remembers the last few thousand outlines (see [`remembered`]). A change such as
/// `font join on` draws forms and then proves that its record may leave their outlines out;
/// it expands each form only once.
pub fn expand_glyph(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
    opts: &ExpandOptions,
) -> Result<Vec<Contour>> {
    let key = remembered::Key::of(glyph, style, metrics, opts);
    if let Some(outline) = remembered::get(&key) {
        REMEMBERED.tallied(|| ());
        return Ok(outline);
    }
    if DRAWN_ONLY.with(std::cell::Cell::get) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{}` is not drawn yet", glyph.name),
        ));
    }
    let (outline, share) = DRAWN.tallied(|| expand_drawing(glyph, style, metrics, opts))?;
    let outline = grid_outline(outline);
    remembered::keep(key, &outline, share);
    Ok(outline)
}

// What the expander did over the whole process, on every thread: the
// outlines that it drew, with their times added up over the threads, and
// the ones that its memory gave back.
static DRAWN: crate::timing::Tally =
    crate::timing::Tally::new("outlines drawn (time added up over the threads)");
static REMEMBERED: crate::timing::Tally = crate::timing::Tally::new("outlines found already drawn");
// Why a stamped outline was drawn again all the same: the outline changed
// since it was stamped, or the drawing that it would be drawn from (or the
// build that draws it) did. Without these, a stamp that never held (an
// outline stamped before rounding) looked like a change that reached it.
static NOT_KEPT_OUTLINE: crate::timing::Tally =
    crate::timing::Tally::new("stamped outlines drawn again: the outline was changed since");
static NOT_KEPT_DRAWING: crate::timing::Tally = crate::timing::Tally::new(
    "stamped outlines drawn again: the drawing, or the build, is not the one stamped",
);
static KEPT: crate::timing::Tally =
    crate::timing::Tally::new("outlines kept, drawn from what they would be drawn from now");

/// How many outlines the expander drew in this process so far, counted
/// when `LOVELETTER_TIMING` is set. A block that reports how many outlines
/// it drew reads this before and after.
pub(crate) fn outlines_drawn() -> u64 {
    DRAWN.runs()
}

/// Print how many outlines the expander drew and how many it found already
/// drawn, with the time that the drawing took, when `LOVELETTER_TIMING` is
/// set.
pub fn report_drawing() {
    DRAWN.report();
    REMEMBERED.report();
    KEPT.report();
    NOT_KEPT_OUTLINE.report();
    NOT_KEPT_DRAWING.report();
}

/// The fraction of the style's pen width that the glyph is drawn at:
/// - its own `pen_scale`, when a person set one;
/// - else, for an ideograph, the fraction that [`expand_drawing`] derives from its white
///   (remembered beside the drawing, or derived now for a drawing not made yet);
/// - else 1.0, for a glyph that derives nothing.
///
/// Code that measures the drawn ink must start from this value. The stored `pen_scale`
/// alone would give 1.0 for a character drawn at half the pen width.
pub fn drawn_pen_scale(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
    opts: &ExpandOptions,
) -> Result<f64> {
    if let Some(scale) = glyph.pen_scale {
        return Ok(scale);
    }
    if !crate::han_evenness::ideograph(glyph) || crate::han_evenness::pen_is_being_derived() {
        return Ok(1.0);
    }
    let key = remembered::Key::of(glyph, style, metrics, opts);
    if let Some(share) = remembered::share(&key) {
        return Ok(share);
    }
    let share = crate::han_evenness::while_deriving_pen(|| {
        let at_style = expand_drawing_as(glyph, style, metrics, opts)?;
        crate::han_evenness::share_for_white(&at_style, font_pen(glyph, style), metrics)
    })?
    .unwrap_or(1.0);
    remembered::keep_share(key, share);
    Ok(share)
}

thread_local! {
    /// Set while [`if_drawn`] runs: the expander then returns only drawings it already made.
    static DRAWN_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` while the expander returns only drawings that it has already made (see
/// [`expand_glyph`]). A glyph that it would have to draw gives an error instead. A caller
/// that only asks whether drawing a glyph gives back an outline then gets the answer for
/// free when the drawing is in memory, and "not known" when it is not. The setting holds
/// on this thread only.
pub(crate) fn if_drawn<T>(f: impl FnOnce() -> T) -> T {
    let was = DRAWN_ONLY.with(|d| d.replace(true));
    let out = f();
    DRAWN_ONLY.with(|d| d.set(was));
    out
}

/// How close two stroke ends must lie, in units, for one stroke to carry the other on,
/// as when a joined letter's entry is drawn to end where its bowl begins.
const HELD_END: f64 = 1.0;

fn grid_contour(contour: Contour) -> Contour {
    match contour.path.to_bezpath() {
        Ok(path) => Contour {
            path: SvgPath::from_bezpath(&crate::stored_outline::grid_path(&path)),
        },
        Err(_) => contour,
    }
}

fn grid_outline(contours: Vec<Contour>) -> Vec<Contour> {
    contours.into_iter().map(grid_contour).collect()
}

/// The outlines that [`expand_glyph`] drew recently, keyed by everything they are drawn
/// from. Only an exact match counts: the key writes out every number in full (so `-0.0`
/// differs from `0.0`), and the lookup compares the whole key.
mod remembered {
    use std::collections::HashMap;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::{Mutex, OnceLock};

    use super::ExpandOptions;
    use crate::model::{Contour, Glyph, Metrics, Style};

    /// How many outlines the memory keeps. A join over a whole font of 5,600 glyphs draws
    /// about 7,000 outlines, and the proof of its record asks for most of them again, so the
    /// memory holds them all (about 4 kB each). Past this count, the memory empties itself
    /// and starts again.
    const MOST: usize = 16384;

    #[derive(Clone)]
    pub(super) struct Key(String);

    impl Key {
        pub(super) fn of(
            glyph: &Glyph,
            style: &Style,
            metrics: &Metrics,
            opts: &ExpandOptions,
        ) -> Key {
            // The key leaves out the outline: it is the result, not an input. It also
            // leaves out the notes that are set on a glyph once it is drawn: what a joined
            // form was drawn from, and which form or ligature a person edited by hand.
            // The expander reads the anchors only as plugs (entry and exit anchors), which a
            // pacing pen (speed above 0) runs on through (see `speed::paced_profile`).
            // A pen that does not pace draws the same with any anchors. So a form drawn
            // before its anchors are placed has the same key afterwards, and the proof of
            // its record finds the drawing here.
            let paces = glyph.pen_under(&style.pen).speed > 0.0;
            let drawing = Glyph {
                outline: Vec::new(),
                // The overrides are applied after the drawing (see
                // `outline_overrides`), so a glyph with them shares the
                // drawing of the same glyph without them.
                overrides: Vec::new(),
                anchors: if paces {
                    glyph.anchors.clone()
                } else {
                    Vec::new()
                },
                joins_drawn_from: None,
                join_form_by_hand: None,
                ligature_by_hand: None,
                ..glyph.clone()
            };
            Key(format!("{drawing:?}|{style:?}|{metrics:?}|{opts:?}"))
        }

        /// A stamp of the key that holds in every run of this build: the
        /// key itself and the stamp of this crate's sources (build.rs).
        pub(super) fn stamp(&self) -> String {
            use sha2::Digest as _;
            let mut hash = sha2::Sha256::new();
            hash.update(crate::SOURCES.as_bytes());
            hash.update(self.0.as_bytes());
            super::hex(&hash.finalize()[..16])
        }

        fn hash(&self) -> u64 {
            let mut h = DefaultHasher::new();
            self.0.hash(&mut h);
            h.finish()
        }
    }

    /// One kept drawing: its outline, and the fraction of the pen width that it was drawn
    /// at, when the expander derived one (see `drawn_pen_scale`). A fraction may be kept
    /// before the drawing is made (`keep_share`), so the outline is `None` until then: an
    /// empty outline is a drawing too (a glyph with nothing to draw), not a missing one.
    struct Drawing {
        outline: Option<Vec<Contour>>,
        share: Option<f64>,
    }

    type Kept = HashMap<u64, Vec<(String, Drawing)>>;

    fn memory() -> &'static Mutex<(usize, Kept)> {
        static MEMORY: OnceLock<Mutex<(usize, Kept)>> = OnceLock::new();
        MEMORY.get_or_init(|| Mutex::new((0, HashMap::new())))
    }

    fn find<T>(key: &Key, read: impl Fn(&Drawing) -> Option<T>) -> Option<T> {
        let kept = memory().lock().ok()?;
        kept.1
            .get(&key.hash())?
            .iter()
            .find(|(k, _)| *k == key.0)
            .and_then(|(_, drawing)| read(drawing))
    }

    pub(super) fn get(key: &Key) -> Option<Vec<Contour>> {
        find(key, |d| d.outline.clone())
    }

    /// The fraction of the pen width that a kept drawing was drawn at, if one was derived.
    pub(super) fn share(key: &Key) -> Option<f64> {
        find(key, |d| d.share)
    }

    pub(super) fn keep(key: Key, outline: &[Contour], share: Option<f64>) {
        keep_drawing(key, Some(outline), share);
    }

    /// Remember a fraction derived without its drawing. If the expander makes the drawing
    /// later, it finds the fraction kept here, and keeps the drawing beside it.
    pub(super) fn keep_share(key: Key, share: f64) {
        keep_drawing(key, None, Some(share));
    }

    fn keep_drawing(key: Key, outline: Option<&[Contour]>, share: Option<f64>) {
        let Ok(mut kept) = memory().lock() else {
            return;
        };
        let (count, map) = &mut *kept;
        if *count >= MOST {
            map.clear();
            *count = 0;
        }
        let bucket = map.entry(key.hash()).or_default();
        match bucket.iter_mut().find(|(k, _)| *k == key.0) {
            Some((_, drawing)) => {
                if share.is_some() {
                    drawing.share = share;
                }
                if let Some(outline) = outline
                    && drawing.outline.is_none()
                {
                    drawing.outline = Some(outline.to_vec());
                }
            }
            None => {
                bucket.push((
                    key.0,
                    Drawing {
                        outline: outline.map(<[Contour]>::to_vec),
                        share,
                    },
                ));
                *count += 1;
            }
        }
    }
}

/// The pen that a Han character derives from its own structure, when it has no pen of its
/// own: the fraction of the pen width that leaves its narrowest white at the floor (the
/// least white allowed).
///
/// A Han glyph keeps one grey across the set and one white inside itself. For a character
/// of many strokes, these two aims pull the pen in opposite ways. A fraction stored per
/// glyph would settle this once, when `font even` ran, and go stale as soon as a part was
/// redrawn. So this function derives the fraction from the drawing itself: it expands the
/// glyph at the style's pen, measures the white between its strokes, and thins the pen only
/// as far as the floor requires. A glyph with its own `pen_scale` keeps it: that is how a
/// person fixes the pen of one glyph.
///
/// Returns the drawing and the fraction that it derived (`Some(1.0)` when it looked and
/// found room, `None` when it did not derive at all). The fraction is then remembered beside
/// the outline for [`drawn_pen_scale`].
fn expand_drawing(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
    opts: &ExpandOptions,
) -> Result<(Vec<Contour>, Option<f64>)> {
    let derived = crate::han_evenness::ideograph(glyph)
        && glyph.pen_scale.is_none()
        && !crate::han_evenness::pen_is_being_derived();
    if !derived {
        return Ok((expand_drawing_as(glyph, style, metrics, opts)?, None));
    }
    // Both expansions run with the guard set. A part inside the character is drawn with the
    // character's pen and must not derive a pen of its own. Otherwise the expander would
    // measure every part, and every part of every part, to decide one character.
    crate::han_evenness::while_deriving_pen(|| {
        let at_style = expand_drawing_as(glyph, style, metrics, opts)?;
        let Some(share) =
            crate::han_evenness::share_for_white(&at_style, font_pen(glyph, style), metrics)?
        else {
            return Ok((at_style, Some(1.0)));
        };
        let mut thinner = glyph.clone();
        thinner.pen_scale = Some(share);
        Ok((
            expand_drawing_as(&thinner, style, metrics, opts)?,
            Some(share),
        ))
    })
}

/// The skeleton's first two points: its start and the one it runs to.
fn first_two(path: &BezPath) -> Option<(kurbo::Point, kurbo::Point)> {
    let mut points = path.elements().iter().filter_map(|e| match e {
        kurbo::PathEl::MoveTo(p)
        | kurbo::PathEl::LineTo(p)
        | kurbo::PathEl::QuadTo(_, p)
        | kurbo::PathEl::CurveTo(_, _, p) => Some(*p),
        kurbo::PathEl::ClosePath => None,
    });
    Some((points.next()?, points.next()?))
}

/// The skeleton's last two points: the one before the end, and the end.
fn last_two(path: &BezPath) -> Option<(kurbo::Point, kurbo::Point)> {
    let points: Vec<kurbo::Point> = path
        .elements()
        .iter()
        .filter_map(|e| match e {
            kurbo::PathEl::MoveTo(p)
            | kurbo::PathEl::LineTo(p)
            | kurbo::PathEl::QuadTo(_, p)
            | kurbo::PathEl::CurveTo(_, _, p) => Some(*p),
            kurbo::PathEl::ClosePath => None,
        })
        .collect();
    let n = points.len();
    (n >= 2).then(|| (points[n - 2], points[n - 1]))
}

/// The pen width of a glyph's strokes before any per-glyph fraction is applied.
fn font_pen(glyph: &Glyph, style: &Style) -> f64 {
    glyph.pen_under(&style.pen).width
}

/// How far from a metric line a stroke end may stop and still count as on it, as a fraction
/// of the pen width: the unit or two that a hand misses by, not the half pen of a round cap.
pub(crate) const GROUND_TOLERANCE: f64 = 0.05;

/// The lines that a glyph's round extremes overshoot, each with its overshoot: the font's
/// zones, and for a small capital its own height, which overshoots as the x-height does.
fn overshoot_lines_of(
    glyph: &Glyph,
    metrics: &Metrics,
    rules: &crate::model::StrokeRules,
) -> Vec<(f64, f64)> {
    use crate::model::Zone;
    let mut lines: Vec<(f64, f64)> = Zone::ALL
        .iter()
        .map(|z| (z.line(metrics), rules.overshoot_at(*z)))
        .collect();
    if crate::feature_forms::is_small_cap(glyph) {
        lines.push((
            crate::feature_forms::small_cap_height(metrics),
            rules.overshoot_at(Zone::XHeight),
        ));
    }
    lines
}

/// The lines that a glyph is drawn to: the font's metric lines, and for a small capital its
/// own height. Left off that list, a small capital's stem was capped round at its top and
/// bulged over the bowl beside it, where a capital's is cut level at the cap height.
fn lines_of(glyph: &Glyph, metrics: &Metrics) -> Vec<f64> {
    let mut lines = vec![
        metrics.descender,
        0.0,
        metrics.x_height,
        metrics.cap_height,
        metrics.ascender,
    ];
    if crate::feature_forms::is_small_cap(glyph) {
        lines.push(crate::feature_forms::small_cap_height(metrics));
    }
    lines
}

/// Move `upright` skeletons back inside the font's lines by as much as a first drawing
/// reached past them (see [`line_fit`]). The part below the baseline gets that much shorter,
/// and so does the part above the cap height (for an ideograph, above the middle of its em).
fn within_lines(glyph: &Glyph, upright: &mut [BezPath], fit: &LineFit, metrics: &Metrics) {
    use kurbo::Shape;
    if fit.low <= 0.0 && fit.high <= 0.0 {
        return;
    }
    // A stroke that ends on the descender or the ascender line is cut flat
    // there, so a heavier pen takes it no further: it is not what reached
    // past the line, and it stays. Moved off its line with the others, it
    // lost the flat end and reached further out than before. A keyword with a
    // `p` beside a `g` ended 35 units under the line, where each letter by
    // itself ends on it.
    //
    // Only an end counts, and only one that runs into the line upright: a
    // stem. A curve that touches the line, or a slanted stroke that ends on
    // it, is capped by the pen as anywhere else and is drawn back with the
    // rest.
    //
    // And only an end that the first drawing did cut level (`level_ends`).
    // A dot of a Han character that starts on the ascender line takes the
    // end of its kind, which is not cut on the line: the pen reaches past
    // the line there, and the dot is drawn back as before. Left out of the
    // fit, it stood 27 units over the line.
    let ends_on_a_line = |path: &BezPath, cut_level: [bool; 2]| {
        [(true, cut_level[0]), (false, cut_level[1])]
            .into_iter()
            .any(|(at_start, cut_level)| {
                cut_level
                    && sweep::inward_at(path, at_start).is_some_and(|(tip, inward)| {
                        inward.y.abs() > 0.99
                            && ((tip.y - metrics.descender).abs() < 0.5
                                || (tip.y - metrics.ascender).abs() < 0.5)
                    })
            })
    };
    let stays: Vec<bool> = upright
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let cut_level = fit.level_ends.get(i).copied().unwrap_or_default();
            p.elements().is_empty() || ends_on_a_line(p, cut_level)
        })
        .collect();
    let Some(bounds) = upright
        .iter()
        .zip(&stays)
        .filter(|(_, stays)| !**stays)
        .map(|(p, _)| p.bounding_box())
        .reduce(|a, b| a.union(b))
    else {
        return;
    };
    let on_the_em = glyph
        .unicodes
        .iter()
        .any(|c| crate::line_setting::full_width_char(*c));
    let top_line = if on_the_em {
        metrics.ascender - f64::from(metrics.upm) / 2.0
    } else {
        metrics.cap_height
    };
    let mut squash = |line: f64, from: f64, to: f64| {
        // Move every point beyond `line` so that `from` lands on `to`.
        let k = (to - line) / (from - line);
        if !(k.is_finite() && k > 0.0 && k < 1.0) {
            return;
        }
        let map = |p: kurbo::Point| {
            let beyond = if from < line { p.y < line } else { p.y > line };
            if beyond {
                kurbo::Point::new(p.x, line + (p.y - line) * k)
            } else {
                p
            }
        };
        for (path, stays) in upright.iter_mut().zip(&stays) {
            if !stays {
                *path = crate::zones::map_path(path, map);
            }
        }
    };
    if fit.low > 0.0 && bounds.y0 < 0.0 {
        squash(0.0, bounds.y0, bounds.y0 + fit.low);
    }
    if fit.high > 0.0 && bounds.y1 > top_line {
        squash(top_line, bounds.y1, bounds.y1 - fit.high);
    }
}

/// How far ink may reach past a line, beyond the style's overshoot, before the expander
/// draws it back inside. This is the amount that `check` lets pass.
const LINE_SLACK: f64 = 1.0;

/// How much wider than the pen a dot is drawn (the dot of `i`, `!`, `;`, a
/// full stop, a dieresis). A round mark as wide as the stems looks lighter than they do, so
/// type designers make dots a third heavier.
const DOT_SCALE: f64 = 1.3;
/// A stroke shorter than this is a dot: the pen set down and lifted.
const DOT_LENGTH: f64 = 2.0;

/// Whether stroke `i` of `glyph` is a dot to draw heavier (see [`DOT_SCALE`]). Such a dot:
/// - is the pen set down and lifted;
/// - lies more than a pen width from every other stroke (a round end resting on a bar
///   belongs to the bar);
/// - is in a Latin, Greek or Cyrillic glyph, or in a mark of their punctuation.
///
/// The dots of other scripts keep the sizes that their templates give them.
fn heavier_dot(glyph: &Glyph, i: usize, pen: f64) -> bool {
    use kurbo::{ParamCurve, ParamCurveArclen, ParamCurveNearest};
    let alphabetic = !glyph.unicodes.is_empty()
        && glyph.unicodes.iter().all(|c| {
            matches!(u32::from(*c), 0x20..=0x052F | 0x1D00..=0x1FFF | 0x2000..=0x206F | 0xFB00..=0xFB06)
        });
    if !alphabetic {
        return false;
    }
    let Some(path) = glyph
        .strokes
        .get(i)
        .and_then(|s| s.skeleton.to_bezpath().ok())
    else {
        return false;
    };
    let short = path.segments().count() == 1
        && path.segments().map(|seg| seg.arclen(0.1)).sum::<f64>() < DOT_LENGTH;
    let Some(at) = path.segments().next().map(|seg| seg.eval(0.0)) else {
        return false;
    };
    short
        && glyph
            .strokes
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .filter_map(|(_, other)| other.skeleton.to_bezpath().ok())
            .all(|other| {
                other
                    .segments()
                    .all(|seg| seg.nearest(at, 0.1).distance_sq.sqrt() > pen)
            })
}

fn expand_drawing_as(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
    opts: &ExpandOptions,
) -> Result<Vec<Contour>> {
    let mut level_ends = Vec::new();
    let first = LineFit::default();
    let drawn = draw_as(glyph, style, metrics, opts, &first, &mut level_ends)?;
    match line_fit(glyph, style, &drawn, metrics) {
        Some(fit) => {
            let fit = LineFit { level_ends, ..fit };
            draw_as(glyph, style, metrics, opts, &fit, &mut Vec::new())
        }
        None => Ok(drawn),
    }
}

/// What a first drawing tells the second one, which brings it back inside the lines: how
/// far it reached past the descender (`low`) and the ascender (`high`), and which ends of
/// each stroke it cut level (`level_ends`: the start and the end, in the order of the
/// glyph's strokes).
#[derive(Debug, Clone, Default)]
struct LineFit {
    low: f64,
    high: f64,
    level_ends: Vec<[bool; 2]>,
}

/// How far a drawing pokes past the font's lines, when it does so by less than half its pen.
/// An excess that small comes from the growth of a heavier pen (the tail of `g` in a Bold).
/// A larger one is a part drawn past the lines on purpose (an accent over a capital).
/// `None` when the drawing stays inside.
fn line_fit(glyph: &Glyph, style: &Style, drawn: &[Contour], metrics: &Metrics) -> Option<LineFit> {
    use kurbo::Shape;
    let first = glyph.strokes.first()?;
    let most = effective_pen(glyph, first, style).width / 2.0;
    let bounds = drawn
        .iter()
        .filter_map(|c| c.path.to_bezpath().ok())
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))?;
    // A round end dips past a line by the style's overshoot, as a bowl does (the tail of
    // `j`). Only ink that reaches further is drawn back.
    let allowed = style.rules.overshoot_most();
    let past = |over: f64| {
        let excess = over - allowed;
        if excess > LINE_SLACK && excess < most {
            excess
        } else {
            0.0
        }
    };
    let fit = LineFit {
        low: past(metrics.descender - bounds.y0),
        high: past(bounds.y1 - metrics.ascender),
        level_ends: Vec::new(),
    };
    (fit.low > 0.0 || fit.high > 0.0).then_some(fit)
}

/// How one stroke is drawn before the narrowing, as `draw_as` plans it.
struct Planned {
    /// How much the sweep thins the inside of the stroke's own sharp corners.
    inner_thinning: f64,
    /// The width that the pen's speed and pressure give the stroke.
    paced: Option<crate::model::WidthProfile>,
    /// That width, thinned where the stroke crosses others.
    thinned: Option<crate::model::WidthProfile>,
    /// Where the stroke arrives on another, and on which sides it thins there.
    sided: Vec<(f64, bool, bool)>,
}

/// Draw `glyph` in `style`, with its skeletons brought back inside the lines by `fit`.
/// `level_ends` takes, for each stroke, which of its two ends this drawing cuts level.
fn draw_as(
    glyph: &Glyph,
    style: &Style,
    metrics: &Metrics,
    opts: &ExpandOptions,
    fit: &LineFit,
    level_ends: &mut Vec<[bool; 2]>,
) -> Result<Vec<Contour>> {
    // In an italic, the expander slants every skeleton before drawing it, except a Han
    // character's (see `Glyph::stands_upright`). The pen stays as it is, so an oblique keeps
    // the weight of its stems.
    let slant = metrics.slant_of(glyph);
    let plain: Vec<Pen> = glyph
        .strokes
        .iter()
        .map(|s| effective_pen(glyph, s, style))
        .collect();
    let dots: Vec<bool> = (0..glyph.strokes.len())
        .map(|i| heavier_dot(glyph, i, plain[i].width))
        .collect();
    let pens: Vec<Pen> = plain
        .iter()
        .zip(&dots)
        .map(|(pen, dot)| Pen {
            width: pen.width * if *dot { DOT_SCALE } else { 1.0 },
            ..pen.clone()
        })
        .collect();
    // The narrowing where strokes crowd is worked out at the style's pen, not at the
    // glyph's fraction of it. The fraction then scales the narrowed stroke as it scales a
    // plain one. So `font even`, which sets the fraction from the ink, finds the ink in
    // step with the fraction.
    let narrowing_pens: Vec<Pen> = match glyph.pen_scale {
        Some(scale) if glyph.pen.is_none() && scale > 1e-9 => pens
            .iter()
            .map(|p| Pen {
                width: p.width / scale,
                ..p.clone()
            })
            .collect(),
        _ => pens.clone(),
    };
    // Under the brush pen, the level pieces of a Han kind are raised before they are drawn.
    let rises = crate::stroke_role::rises(glyph, &pens);
    // A heavier dot on the baseline grows upward from where its foot was, so it still dips
    // under the line as the pen's own dot did. A dot up in the air (the dot of `i`) grows
    // about its middle, clear of what hangs over it.
    let mut drawn = glyph
        .strokes
        .iter()
        .zip(&rises)
        .zip(plain.iter().zip(&dots))
        .map(|((s, rise), (pen, dot))| {
            let path = s.skeleton.to_bezpath()?;
            let low = path
                .elements()
                .first()
                .and_then(|e| e.end_point())
                .is_some_and(|p| p.y < metrics.x_height / 2.0);
            let up = if *dot && low {
                sweep::half_extent(pen, pen.width, kurbo::Vec2::new(0.0, 1.0)) * (DOT_SCALE - 1.0)
            } else {
                0.0
            };
            Ok(kurbo::Affine::translate((0.0, up)) * *rise * path)
        })
        .collect::<Result<Vec<_>>>()?;
    within_lines(glyph, &mut drawn, fit, metrics);
    for skeleton in &mut drawn {
        *skeleton = slant * skeleton.clone();
    }
    // The flick of a 钩 reaches clear of the stroke that it leaves, whatever the pen.
    for ((s, skeleton), pen) in glyph.strokes.iter().zip(drawn.iter_mut()).zip(&pens) {
        if let Some(longer) = crate::stroke_role::flick_clear(s, skeleton, pen) {
            *skeleton = longer;
        }
    }
    // A row of like marks (the dots of a dieresis, the strokes of a quote) keeps the white
    // between the marks as the pen grows.
    craft::spread_like_strokes(&mut drawn, &glyph.strokes, &pens);
    // A pointed pen is pressed harder on downstrokes; in an italic, down follows the slant.
    let shade_axis = (slant * kurbo::Point::new(0.0, -1.0)) - (slant * kurbo::Point::ZERO);
    // Find which stroke ends meet another stroke. A Han kind's terminal and the press of a
    // brush stop there, so the strokes are drawn flush.
    let meets = crate::stroke_role::meets(&drawn);
    crate::stroke_role::flush_meetings(&mut drawn, &glyph.strokes, &pens, &meets);
    // Each stroke end takes the terminal set on the stroke; else the one that the font's
    // serif rule gives for that kind of end; else the font's default.
    let ends = serifs::resolve(glyph, style, metrics, &drawn, &pens, &meets);
    // The variables of the style, which a width pipeline may follow.
    let face = crate::width_rules::Face {
        weight: if metrics.x_height > 0.0 {
            style.pen.width / metrics.x_height
        } else {
            0.0
        },
        slant: metrics.italic_angle.abs(),
        contrast: style.pen.contrast,
    };
    // A bare end is drawn as a butt. Only the choice differs: no rule
    // reaches it.
    let as_drawn = |t: Terminal| match t {
        Terminal::Bare => Terminal::Butt,
        other => other,
    };
    let resolved: Vec<Stroke> = glyph
        .strokes
        .iter()
        .zip(&ends)
        .zip(&drawn)
        .zip(&pens)
        .enumerate()
        .map(|(i, (((s, [start, end]), skeleton), pen))| Stroke {
            start: Some(as_drawn(start.terminal)),
            end: Some(as_drawn(end.terminal)),
            // A Han kind gets the width of its kind when the stroke sets no width of its
            // own, as far as the pen allows that shape.
            width: crate::stroke_role::kind_width(s, skeleton, pen, shade_axis, meets[i])
                // A width that follows the weight is thinned for a heavy style.
                .unwrap_or_else(|| s.width.drawn_in(&face)),
            ..s.clone()
        })
        .collect();
    // An end in the air takes the style's terminal (round, in a rounded Hei). An end that
    // lands on the ground (the baseline or the descender) is cut level, so a stem stands on
    // the line instead of bulging below it. A stroke that ends running along the line keeps
    // the style's end: cut level, it would make a step against whatever it meets. This runs
    // before the skeletons are extended for flat cuts, so the cut falls on the stroke's own
    // end.
    // A stem that stops on one of the glyph's lines is cut level, so its edge falls on the
    // line (and on a pixel row when hinted), whatever terminal the style draws in open air.
    let lines = lines_of(glyph, metrics);
    let overshoot_lines = overshoot_lines_of(glyph, metrics, &style.rules);
    // An end is on the line when it is within the unit or two that a hand misses by. An end
    // drawn half a pen short of the line is not on it: its round cap was drawn to touch the
    // line (y's arms, Q's tail, dal's top). Cut level at its own end, it would stop half a
    // pen short of the line, which matches neither the style's end nor the line.
    let grounded = |at: f64, pen: f64| {
        lines
            .iter()
            .any(|l| (at - l).abs() <= pen * GROUND_TOLERANCE)
    };
    let downward = |a: kurbo::Point, b: kurbo::Point| (b.y - a.y).abs() * 2.0 >= (b.x - a.x).abs();
    // A style that draws serifs at its stroke ends sets those ends through its serif rule,
    // not by the line.
    // The line rule applies only to an end that the person left unset: a terminal set on
    // the stroke is kept, whatever it is.
    // A bare end follows the line as an unset end does, under a serif rule too: the
    // diagonal leg of k stands on the baseline without a serif.
    let follows_default = |t: Option<Terminal>| match t {
        None => style.rules.serifs.is_none(),
        Some(Terminal::Bare) => true,
        Some(_) => false,
    };
    // A bare end that no line cuts stays a butt, as `resolved` holds it.
    let named = |t: Option<Terminal>| t.filter(|t| *t != Terminal::Bare);
    let round_default =
        style.rules.serifs.is_none() && matches!(style.rules.terminal_default, Terminal::Round);
    // The ends that take the style's end: no terminal of their own, and no Han kind.
    let open_ends: Vec<(bool, bool)> = glyph
        .strokes
        .iter()
        .map(|s| {
            (
                s.start.is_none() && !s.role.is_han(),
                s.end.is_none() && !s.role.is_han(),
            )
        })
        .collect();
    let mut grounded_ends: Vec<(Option<Terminal>, Option<Terminal>)> = Vec::new();
    for (i, ((s, skeleton), pen)) in glyph
        .strokes
        .iter()
        .zip(drawn.iter())
        .zip(&pens)
        .enumerate()
    {
        let mut ends = (s.start, s.end);
        // A stroke that ends in a serif is drawn to the serif, and the serif code makes the
        // cut at the line.
        let serifed = |t: Option<Terminal>| t.is_some_and(|t| t.is_serif());
        // A Han kind sets its own end (the 捺 foot, the round 点), so the line rule does not
        // apply to it.
        // Nothing is added for either. The ribbon (the band that the pen sweeps) keeps the
        // ends that `under` cut. A serif's leg is cut level under the serif. Copying the
        // glyph's own `Serif` back over that cut would cap the leg square, and a slanted
        // leg's corner would hang below its slab again.
        if serifed(ends.0) || serifed(ends.1) || s.role.is_han() {
            grounded_ends.push((None, None));
            continue;
        }
        // In a style that ends its strokes round, an end on a line keeps its round end
        // where another stroke goes on from it past the line (the leg of қ, with the
        // descender under it). The two round ends at one point are the round turn of one
        // stroke. Cut level, a slanted end is wider than the stroke under it, and its
        // corners stand out on both sides.
        let turns = |at_start: bool, end: Option<Terminal>| {
            end.is_none() && round_default && craft::goes_on_past(i, at_start, &drawn, &open_ends)
        };
        if follows_default(ends.0)
            && let Some((a, b)) = first_two(skeleton)
            && grounded(a.y, pen.width)
            && downward(a, b)
            && !turns(true, ends.0)
        {
            ends.0 = Some(Terminal::Flat { angle_deg: 0.0 });
        }
        if follows_default(ends.1)
            && let Some((a, b)) = last_two(skeleton)
            && grounded(b.y, pen.width)
            && downward(a, b)
            && !turns(false, ends.1)
        {
            ends.1 = Some(Terminal::Flat { angle_deg: 0.0 });
        }
        // An end that lands inside another stroke is covered by that stroke, so it is cut
        // square there. The cap that the style draws in open air then never pokes out of the
        // far side of a thinner stroke.
        for (at_start, end) in [(true, &mut ends.0), (false, &mut ends.1)] {
            if follows_default(*end) && craft::lands_in(i, at_start, &drawn, pen.width / 2.0) {
                *end = Some(Terminal::Butt);
            }
        }
        grounded_ends.push((named(ends.0), named(ends.1)));
    }
    // Arms are kept flush with the ends as those ends will be cut. An unset end on a line is
    // cut level below, whatever the style draws in open air, so it counts as a cut end here
    // too.
    // Only an end that arrives square to the line counts. A leg that lands on the line at a
    // slant (the wedge of ⋔) is cut level there too, but it must not move an arm beside it.
    let square = |a: kurbo::Point, b: kurbo::Point| (b.y - a.y).abs() >= (b.x - a.x).abs() * 4.0;
    let cut_ends: Vec<Stroke> = resolved
        .iter()
        .zip(&grounded_ends)
        .zip(&drawn)
        .map(|((s, (start, end)), skeleton)| {
            let start_square = first_two(skeleton).is_some_and(|(a, b)| square(a, b));
            let end_square = last_two(skeleton).is_some_and(|(a, b)| square(a, b));
            Stroke {
                start: start.filter(|_| start_square).or(s.start),
                end: end.filter(|_| end_square).or(s.end),
                ..s.clone()
            }
        })
        .collect();
    craft::flush_joins(&mut drawn, &cut_ends, &pens, &lines);
    // In a style whose ends are round by default, a Han end that stops just short of a
    // stroke that it heads toward is extended to join that stroke or drawn back from it
    // (see `craft::settle_near_ends`). The skeletons were drawn for square ends, so a
    // round cap reaches into the white. A style with square ends keeps its Han ends as
    // they are drawn.
    if matches!(style.rules.terminal_default, Terminal::Round) {
        let han_ends: Vec<(bool, bool)> = resolved
            .iter()
            .map(|s| (s.role.is_han(), s.role.is_han()))
            .collect();
        let round_ends: Vec<(bool, bool)> = resolved
            .iter()
            .map(|s| {
                let round = |t: Option<Terminal>| {
                    matches!(t.unwrap_or(style.rules.terminal_default), Terminal::Round)
                };
                (round(s.start), round(s.end))
            })
            .collect();
        craft::settle_near_ends(&mut drawn, &han_ends, &round_ends, &pens);
    }
    let room = (metrics.descender, metrics.ascender);
    // The ribbon under a serif is cut along the serif through the tip, so a slanted leg
    // stands on its line. The ribbon under a flare ends square.
    let ribbons: Vec<Stroke> = resolved
        .iter()
        .zip(&drawn)
        .zip(&pens)
        .zip(&ends)
        .map(|(((s, skeleton), pen), [start_end, end_end])| {
            let under = |at_start: bool, t: Option<Terminal>| -> Option<Terminal> {
                let t = t?;
                if matches!(t, Terminal::Flare { .. }) {
                    return Some(Terminal::Butt);
                }
                let reach = serifs::reach_of(t, pen.width)?;
                let Some((tip, inward)) = sweep::inward_at(skeleton, at_start) else {
                    return Some(t);
                };
                let kind = if at_start {
                    start_end.kind
                } else {
                    end_end.kind
                };
                let level = serifs::lies_level(kind, tip, inward, pen.width, reach, room);
                Some(Terminal::Flat {
                    angle_deg: if level { 0.0 } else { 90.0 },
                })
            };
            Stroke {
                start: under(true, s.start).or(s.start),
                end: under(false, s.end).or(s.end),
                ..s.clone()
            }
        })
        .collect();
    let ribbons: Vec<Stroke> = ribbons
        .into_iter()
        .zip(&grounded_ends)
        .map(|(s, (start, end))| Stroke {
            start: start.or(s.start),
            end: end.or(s.end),
            ..s
        })
        .collect();
    // The flat ends whose line the drawing names: the stroke carries the terminal itself.
    // A cut that the line rule, a serif rule, the style or a Han kind gives is the shape of
    // the end's face and no more (see `sweep::Ends`).
    let names_line: Vec<[bool; 2]> = glyph
        .strokes
        .iter()
        .zip(&ribbons)
        .map(|(own, ribbon)| {
            let named = |own: Option<Terminal>, cut: Option<Terminal>| {
                matches!(cut, Some(Terminal::Flat { .. })) && own == cut
            };
            [named(own.start, ribbon.start), named(own.end, ribbon.end)]
        })
        .collect();
    // The ends that this drawing cuts level, for the fit to the lines (see `within_lines`).
    let level =
        |t: Option<Terminal>| matches!(t, Some(Terminal::Flat { angle_deg }) if angle_deg == 0.0);
    *level_ends = ribbons
        .iter()
        .map(|s| [level(s.start), level(s.end)])
        .collect();
    let center = drawn
        .iter()
        .map(kurbo::Shape::bounding_box)
        .reduce(|a, b| a.union(b))
        .map_or(kurbo::Point::ZERO, |b| b.center());
    // Skeletons with flat terminals are extended past their cut lines, so the thinning
    // positions and the sweep use the same parameterisation.
    let flat = |t: Option<Terminal>| match t {
        Some(Terminal::Flat { angle_deg }) => Some(angle_deg),
        _ => None,
    };
    let skeletons: Vec<BezPath> = ribbons
        .iter()
        .zip(&drawn)
        .zip(&pens)
        .map(|((s, skeleton), pen)| {
            sweep::extend_for_flats(
                skeleton,
                pen.width * sweep::FLAT_REACH,
                pen,
                flat(s.start),
                flat(s.end),
            )
        })
        .collect();
    // A skeleton pushed past a flat cut has one more segment there. The width profile is
    // laid along the longer skeleton, so that it keeps its place on the stroke (a 捺 swells
    // into its foot, not past it).
    let ribbons: Vec<Stroke> = ribbons
        .into_iter()
        .zip(drawn.iter().zip(&skeletons))
        .map(|(s, (before, after))| Stroke {
            width: sweep::profile_after_extension(&s.width, before, after),
            ..s
        })
        .collect();
    // The plugs: the entry and exit anchors, where the writer passes the pen on to the next
    // letter. A stroke that ends there runs on, so a quick hand does not set the pen down.
    let plugs: Vec<kurbo::Point> = glyph
        .anchors
        .iter()
        .filter(|a| a.name.starts_with("entry") || a.name.starts_with("exit"))
        .map(|a| slant * kurbo::Point::new(a.x, a.y))
        .collect();
    let mut bodies: Vec<BezPath> = Vec::new();
    // Which bodies make up each stroke (or shape), for an unmerged drawing.
    let mut parts: Vec<std::ops::Range<usize>> = Vec::new();
    let narrows = style.rules.narrow_where_crowded;
    // Every stroke's own width, for the narrowing to measure the white between strokes.
    let widths: Vec<crate::model::WidthProfile> = if narrows {
        ribbons.iter().map(|s| s.width.clone()).collect()
    } else {
        Vec::new()
    };
    let terminal_default = style.rules.terminal_default;
    // How each stroke is drawn before the narrowing: its width where it meets others and
    // turns, and the sides of it that thin where it arrives on another stroke.
    let planned: Vec<Planned> = ribbons
        .iter()
        .enumerate()
        .map(|(i, stroke)| {
            // The pen that the stroke was planned with; a dot's pen is wider.
            let pen = &pens[i];
            let skeleton = &skeletons[i];
            // Thin the stroke where it meets others or turns a corner.
            let others: Vec<BezPath> = skeletons
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, s)| s.clone())
                .collect();
            let joins = craft::join_positions(skeleton, &others, pen.width);
            // A stroke's own corners are not thinned across their whole width: the ink
            // clots only inside a sharp corner, so the sweep thins that side alone and the
            // outer edge keeps its curve (see `sweep::sweep_stroke`). Thinned across, the
            // outer edge of the corner of z dented in just before the round join. A Han
            // stroke's own corners are its 折 and 钩, and they keep full weight.
            let corners = craft::corner_positions(skeleton);
            let meetings: Vec<f64> = joins
                .iter()
                .copied()
                .filter(|t| !corners.iter().any(|c| (c - t).abs() < 1e-9))
                .collect();
            let inner_thinning = if stroke.role.is_han() {
                0.0
            } else {
                style.rules.join_thinning
            };
            // The pen's speed draws the stroke as a hand would move the pen: lighter where
            // the hand runs, heavier where it turns or sets down. At speed 0 the stroke
            // keeps its own profile. A pointed pen swells on downstrokes and draws a
            // hairline on upstrokes; every other pen leaves the stroke's own profile.
            let pressed = pen.pressure().and_then(|(hairline, shade)| {
                pressure::pressed_profile(
                    skeleton,
                    &stroke.width,
                    hairline,
                    shade,
                    pen.width,
                    shade_axis,
                )
            });
            let paced = speed::paced_profile(
                skeleton,
                pressed.as_ref().unwrap_or(&stroke.width),
                pen.speed,
                pen.width,
                &joins,
                &plugs,
            )
            .or(pressed);
            // Where a letter's stroke arrives on another (it starts or ends there), it is
            // drawn thinner only on a side that closes a wedge with the other stroke, where
            // ink clots, and its outer edge keeps the full width (see
            // `craft::meeting_sides`). Thinned across, the leg of R and the stem of Y
            // showed a neck where they left the bowl and the arms. Strokes that cross (X)
            // thin evenly, as before, and so does every Han stroke, whose set was measured
            // and evened so.
            let (arriving, crossing): (Vec<f64>, Vec<f64>) = if stroke.role.is_han() {
                (Vec::new(), meetings)
            } else {
                meetings
                    .into_iter()
                    .partition(|t| craft::at_an_end(skeleton, *t, pen.width))
            };
            let thinned = craft::thinned_profile(
                skeleton,
                paced.as_ref().unwrap_or(&stroke.width),
                &crossing,
                style.rules.join_thinning,
                pen.width * 0.9,
            )
            .or_else(|| paced.clone());
            let sided = craft::meeting_sides(skeleton, &others, &arriving, pen.width);
            Planned {
                inner_thinning,
                paced,
                thinned,
                sided,
            }
        })
        .collect();
    // The bodies of one stroke drawn with `width` (its own when `None`): the band that the
    // pen sweeps, its overshoot, and its serifs or flares.
    let draw_stroke = |i: usize, width: Option<&crate::model::WidthProfile>| -> Vec<BezPath> {
        let stroke = &ribbons[i];
        let pen = &pens[i];
        let skeleton = &skeletons[i];
        let plan = &planned[i];
        let stroke_to_sweep = match width {
            Some(width) => Stroke {
                width: width.clone(),
                ..stroke.clone()
            },
            None => stroke.clone(),
        };
        let mut stroke_bodies = sweep::sweep_stroke(
            skeleton,
            &stroke_to_sweep,
            pen,
            sweep::Ends {
                default: terminal_default,
                names_line: names_line[i],
            },
            plan.inner_thinning,
            &plan.sided,
            opts,
        );
        if stroke.role == StrokeRole::Bowl {
            // Where another stroke carries this one on (a joined letter's
            // entry running into its bowl), the two must still meet edge
            // to edge after the bowl overshoots.
            let held = craft::carried_on(i, &drawn, HELD_END);
            craft::overshoot(
                &mut stroke_bodies,
                skeleton,
                &overshoot_lines,
                &style.rules,
                &held,
                pen.width / 2.0,
            );
        } else if !stroke.role.is_han()
            && crate::round_dots::set_in_text(glyph)
            && crate::round_dots::is_dot(&drawn, i, resolved[i].start, resolved[i].end, pen.width)
        {
            // A dot on a line overshoots it as a bowl does (a period beside an `o`). The
            // whole dot moves, so it stays round.
            crate::round_dots::overshoot_dot(&mut stroke_bodies, metrics, &style.rules);
        }
        // Serifs and flares are separate bodies. They are placed at the drawn tip (not at
        // the end of the skeleton pushed past a cut) and checked against the metrics, so an
        // upright slab never pokes past the ascender or descender.
        let own = &resolved[i];
        for (at_start, terminal) in [(true, own.start), (false, own.end)] {
            if let Some(terminal) = terminal
                && (terminal.is_serif() || matches!(terminal, Terminal::Flare { .. }))
                && let Some((tip, inward)) = sweep::inward_at(&drawn[i], at_start)
            {
                let t = if at_start { 0.0 } else { 1.0 };
                let factor = sweep::width_at(&stroke_to_sweep.width, t);
                let kind = ends[i][usize::from(!at_start)].kind;
                // A Han kind's knob sits on the stroke at the width that the pen draws
                // (a hairline 横 under a Song nib), not at the nib's full width. A Latin
                // serif keeps its drawing.
                let stroke_width = if stroke.role.is_han() {
                    let across = kurbo::Vec2::new(-inward.y, inward.x);
                    2.0 * sweep::half_extent(pen, pen.width * factor, across)
                } else {
                    pen.width * factor
                };
                stroke_bodies.extend(serifs::bodies(
                    kind,
                    terminal,
                    tip,
                    inward,
                    stroke_width,
                    pen.width,
                    room,
                    center,
                ));
            }
        }
        stroke_bodies
    };
    let mut unnarrowed: Vec<Vec<BezPath>> = planned
        .iter()
        .enumerate()
        .map(|(i, plan)| draw_stroke(i, plan.thinned.as_ref()))
        .collect();
    // In a style that narrows where strokes crowd, loveletter draws a stroke thinner where
    // it runs too close beside another, and only there (see `craft::relieved_profile`). It
    // judges the white by the ink that every stroke draws before the narrowing, read once
    // for the glyph. How far a stroke may narrow is measured against the width that it is
    // drawn with before the joins thin it: a 捺 that swells into its foot keeps 0.75 of
    // its foot.
    let inks: Vec<craft::Ink> = if narrows {
        unnarrowed.iter().map(|b| craft::Ink::of(b)).collect()
    } else {
        Vec::new()
    };
    // Where each stroke keeps its full width, so a stroke beside it knows whether the white
    // between them can open on both sides or only on its own.
    let holds: Vec<Option<craft::Held>> = if narrows {
        ribbons
            .iter()
            .zip(&planned)
            .enumerate()
            .map(|(i, (stroke, plan))| {
                craft::held_along(
                    i,
                    &skeletons,
                    &narrowing_pens,
                    &widths,
                    plan.paced.as_ref().unwrap_or(&stroke.width),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    for (i, (stroke, plan)) in ribbons.iter().zip(&planned).enumerate() {
        let relieved = narrows
            .then(|| {
                craft::relieved_profile(
                    i,
                    &craft::GlyphStrokes {
                        skeletons: &skeletons,
                        pens: &narrowing_pens,
                        widths: &widths,
                        inks: &inks,
                        holds: &holds,
                    },
                    plan.thinned.as_ref().unwrap_or(&stroke.width),
                    plan.paced.as_ref().unwrap_or(&stroke.width),
                )
            })
            .flatten();
        let stroke_bodies = match relieved {
            Some(width) => draw_stroke(i, Some(&width)),
            None => std::mem::take(&mut unnarrowed[i]),
        };
        let first = bodies.len();
        bodies.extend(stroke_bodies);
        parts.push(first..bodies.len());
    }
    // Shapes are drawn exactly. A shape that stays clear of the strokes keeps its true arcs.
    // A shape that overlaps them joins the union, since the ink must be one outline there.
    // Shapes stay upright: a slant leans the skeletons, not a dot or a drop. But the place
    // of a shape moves with the slant. So a dot drawn as a shape stays over its leaning
    // stem, and a shape in an accent moves to where the accent's strokes and anchor lean.
    // Two kinds of shape stay where they are:
    // - those of a terminal's cell, whose blocks and rounded corners meet the next cell's;
    // - those of a font mark, which is drawn about its origin and placed in a letter at the
    //   point given by the drawing.
    let mut exact: Vec<BezPath> = Vec::new();
    {
        use kurbo::Shape as _;
        let ink: Vec<kurbo::Rect> = bodies.iter().map(|b| b.bounding_box()).collect();
        for shape in &glyph.shapes {
            let mut shape = shape.clone();
            if glyph.terminal_symbol.is_none() && crate::model::mark_of_glyph(&glyph.name).is_none()
            {
                let (x, y) = shape.centre();
                shape.shift_x((slant * kurbo::Point::new(x, y)).x - x);
            }
            let mut contours = crate::shapes::shape_contours(&shape)?;
            // A round shape on a line overshoots it as a bowl does. The shape of a mark, a
            // part or a terminal cell is placed as it is, not set on the lines.
            if glyph.terminal_symbol.is_none() && crate::round_dots::set_in_text(glyph) {
                crate::round_dots::overshoot_shape(&shape, &mut contours, metrics, &style.rules);
            }
            let mut whole = BezPath::new();
            for c in &contours {
                whole.extend(c.iter());
            }
            let bounds = whole.bounding_box();
            if ink.iter().any(|r| !r.intersect(bounds).is_zero_area()) {
                parts.push(bodies.len()..bodies.len() + 1);
                bodies.push(whole);
            } else {
                exact.extend(contours);
            }
        }
    }
    let exact = exact.into_iter().map(|path| Contour {
        path: SvgPath::from_bezpath(&path),
    });
    if bodies.is_empty() {
        return Ok(exact.collect());
    }
    // All of a glyph's strokes use the glyph's pen, so one width serves the whole drawing.
    let pen = glyph.pen_under(&style.pen).width;
    // A merged drawing is the glyph's final ink, so the expander drops the specks that the
    // union leaves. In a style that narrows where strokes crowd, it also fills a hole too
    // small to read: the heavier pen closed that white, and the narrowing could not open it.
    // An unmerged drawing keeps every ring, so each master of a variable build has the same
    // contours.
    let polygons = if opts.merge_strokes {
        let merged = boolean::without_specks(union(&bodies, opts.flatten_tolerance));
        if narrows {
            boolean::without_unreadable_holes(merged, pen)
        } else {
            merged
        }
    } else {
        parts
            .iter()
            .flat_map(|part| union(&bodies[part.clone()], opts.flatten_tolerance))
            .collect()
    };
    // One contour per ring: outer rings and holes are separate UFO contours.
    // The refit receives the pen width, so that its spike pass can tell a sliver (thinner
    // than a pen) from a real corner (a crotch or the end of a stroke, which spans the pen).
    let contours: Vec<Contour> = polygons
        .iter()
        .flat_map(|poly| boolean::refit(poly, opts.refit_accuracy, Some(pen)))
        .map(|path| Contour {
            path: SvgPath::from_bezpath(&path),
        })
        .filter(|c| !c.path.is_empty())
        .chain(exact)
        .collect();
    // Apexes are drawn as the glyph sets them, else as its style sets them (see `apex`).
    // An unmerged drawing keeps the apexes that the pen draws.
    let apex = match glyph.apex {
        Some(own) => own.apex(),
        None => style.rules.apex,
    };
    let contours = match apex.filter(|_| opts.merge_strokes) {
        Some(apex) => crate::apex::shaped(contours, &glyph.strokes, &drawn, &pens, Some(apex))?,
        None => contours,
    };
    // Ink traps, when the style turns them on: a notch in every crotch, sized to the pen.
    // An unmerged drawing has no crotches to notch.
    if style.rules.ink_traps && opts.merge_strokes {
        return crate::ink_traps::notched(contours, glyph.pen_under(&style.pen).width);
    }
    Ok(contours)
}

// Why not the CLI or the UI: moves up to the CLI: `glyph add-stroke`, `glyph set-end` and
// `font set-style` make these strokes and pens, and `glyph show` gives the outline that the
// tests measure. The first two tests stay: they check the expander's private memory and grid.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::model::{Glyph, Stroke, StrokeRole};
    use kurbo::{Point, Shape};

    fn glyph_with(strokes: Vec<Stroke>) -> Glyph {
        let mut g = Glyph::new("n", vec![], 500.0);
        g.strokes = strokes;
        g
    }

    fn stroke(id: &str, d: &str) -> Stroke {
        Stroke {
            flourish: None,
            id: id.into(),
            role: StrokeRole::Stem,
            skeleton: SvgPath::new(d),
            start: None,
            end: None,
            width: Default::default(),
        }
    }

    // Why here: the memory is private to the expander, and the fault it
    // guards against (a fraction kept before the drawing read back as an
    // empty drawing) showed only as `font balance` leaving a glyph alone.
    #[test]
    fn a_fraction_kept_before_the_drawing_does_not_stand_in_for_it() {
        let glyph = glyph_with(vec![stroke("stem", "M 100 0 L 100 500")]);
        let mut style = Style::default();
        style.pen.width = 80.0;
        let metrics = Metrics::default();
        let opts = ExpandOptions::default();
        let key = remembered::Key::of(&glyph, &style, &metrics, &opts);
        remembered::keep_share(key.clone(), 0.9);
        assert_eq!(remembered::share(&key), Some(0.9));
        assert!(
            remembered::get(&key).is_none(),
            "a fraction kept without its drawing leaves the drawing to be made"
        );
        let Ok(drawn) = expand_glyph(&glyph, &style, &metrics, &opts) else {
            panic!("the glyph draws");
        };
        assert!(!drawn.is_empty(), "the glyph is drawn, not read back empty");
        assert_eq!(remembered::get(&key).as_ref(), Some(&drawn));
        assert_eq!(
            remembered::share(&key),
            Some(0.9),
            "the fraction stays beside it"
        );
    }

    #[test]
    fn an_expanded_outline_round_trips_through_the_stored_form_to_the_same_path_text() {
        // Unit layer: one process cannot see the determinism across runs that this test
        // protects, because the expander remembers its own drawing. The round trip through
        // the stored form and the grid are the parts of it that a test can observe.
        let g = glyph_with(vec![stroke("stem", "M 80 0 L 80 500")]);
        let outline = expand_glyph(
            &g,
            &Style::default(),
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        // The save/load serialisation: what a session gives a font before
        // saving, and what a load reads back from the file.
        let stored = crate::stored_outline::as_stored(&outline).expect("stored");
        let loaded = crate::stored_outline::as_stored(&stored).expect("loaded");
        assert_eq!(stored, loaded, "a saved outline loads back byte for byte");
        // Every point the expander handed out sits on the outline grid, so a
        // glyph drawn again (in another process) lands on the same numbers.
        for contour in &outline {
            let path = contour.path.to_bezpath().expect("valid");
            for el in path.elements() {
                let points: Vec<kurbo::Point> = match *el {
                    kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => vec![p],
                    kurbo::PathEl::QuadTo(p1, p2) => vec![p1, p2],
                    kurbo::PathEl::CurveTo(p1, p2, p3) => vec![p1, p2, p3],
                    kurbo::PathEl::ClosePath => vec![],
                };
                for p in points {
                    assert_eq!(
                        crate::stored_outline::on_grid(p.x),
                        p.x,
                        "x {p:?} sits on the grid"
                    );
                    assert_eq!(
                        crate::stored_outline::on_grid(p.y),
                        p.y,
                        "y {p:?} sits on the grid"
                    );
                }
            }
        }
    }

    #[test]
    fn a_straight_stem_expands_to_a_rectangle_of_the_right_area() {
        let g = glyph_with(vec![stroke("stem", "M 80 0 L 80 500")]);
        let style = Style::default(); // slightly elliptical pen, width 80, butt caps
        let contours = expand_glyph(&g, &style, &Metrics::default(), &ExpandOptions::default())
            .expect("expands");
        assert_eq!(contours.len(), 1, "{contours:?}");
        let area = contours[0].path.to_bezpath().expect("valid").area().abs();
        assert!((area - 80.0 * 500.0).abs() < 200.0, "area {area}");
    }

    #[test]
    fn two_crossing_stems_merge_into_one_contour() {
        let g = glyph_with(vec![
            stroke("a", "M 100 0 L 100 500"),
            stroke("b", "M 0 250 L 400 250"),
        ]);
        let contours = expand_glyph(
            &g,
            &Style::default(),
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        assert_eq!(contours.len(), 1, "{contours:?}");
    }

    /// Ink area of the glyph at a given join thinning.
    fn area_with_thinning(g: &Glyph, thinning: f64) -> f64 {
        let mut style = Style::default();
        style.rules.join_thinning = thinning;
        let contours = expand_glyph(g, &style, &Metrics::default(), &ExpandOptions::default())
            .expect("expands");
        contours
            .iter()
            .map(|c| c.path.to_bezpath().expect("valid").area().abs())
            .sum::<f64>()
    }

    #[test]
    fn oblique_crossing_stems_are_thinner_at_the_crossing_than_with_thinning_off() {
        // The two diagonals of an x meet at about 60 degrees and clot.
        let g = glyph_with(vec![
            stroke("a", "M 0 0 L 300 500"),
            stroke("b", "M 300 0 L 0 500"),
        ]);
        let (thinned, full) = (area_with_thinning(&g, 0.3), area_with_thinning(&g, 0.0));
        assert!(thinned < full - 500.0, "{thinned} vs {full}");
    }

    #[test]
    fn right_angle_crossings_keep_full_weight() {
        // A crossbar through a stem, as in t or the plus sign, does not clot.
        let g = glyph_with(vec![
            stroke("a", "M 100 0 L 100 500"),
            stroke("b", "M 0 250 L 400 250"),
        ]);
        let (thinned, full) = (area_with_thinning(&g, 0.3), area_with_thinning(&g, 0.0));
        assert!((thinned - full).abs() < 50.0, "{thinned} vs {full}");
    }

    #[test]
    fn a_bowl_overshoots_the_lines_but_a_flat_end_does_not() {
        let mut g = glyph_with(vec![stroke(
            "bowl",
            "M 90 250 C 90 366 184 460 300 460 C 416 460 510 366 510 250 C 510 134 416 40 300 40 C 184 40 90 134 90 250 Z",
        )]);
        g.strokes[0].role = StrokeRole::Bowl;
        let style = Style::default();
        let contours = expand_glyph(&g, &style, &Metrics::default(), &ExpandOptions::default())
            .expect("expands");
        let bbox = contours
            .iter()
            .map(|c| c.path.to_bezpath().expect("valid").bounding_box())
            .reduce(|a, b| a.union(b))
            .expect("some");
        assert!((bbox.y1 - 510.0).abs() < 1.5, "top {}", bbox.y1);
        assert!((bbox.y0 + 10.0).abs() < 1.5, "bottom {}", bbox.y0);

        // An arch: curved top overshoots, the stem foot stays on the baseline.
        let mut arch = glyph_with(vec![stroke(
            "arch",
            "M 90 300 C 90 400 200 460 300 460 C 400 460 490 400 490 300 L 490 0",
        )]);
        arch.strokes[0].role = StrokeRole::Bowl;
        let contours = expand_glyph(
            &arch,
            &style,
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        let bbox = contours
            .iter()
            .map(|c| c.path.to_bezpath().expect("valid").bounding_box())
            .reduce(|a, b| a.union(b))
            .expect("some");
        assert!((bbox.y1 - 510.0).abs() < 1.5, "top {}", bbox.y1);
        assert!(bbox.y0.abs() < 1.5, "bottom {}", bbox.y0);
    }

    fn bbox_of(contours: &[Contour]) -> kurbo::Rect {
        contours
            .iter()
            .map(|c| c.path.to_bezpath().expect("valid").bounding_box())
            .reduce(|a, b| a.union(b))
            .expect("some")
    }

    #[test]
    fn a_flat_cut_follows_the_stroke_not_a_tilted_pen() {
        // The foot of ш under a 15 degree pen: an upright cut must leave
        // upright ends exactly where the skeleton ends, whatever the pen.
        let mut foot = stroke("foot", "M 100 40 L 400 40");
        foot.role = StrokeRole::Arm;
        foot.start = Some(Terminal::Flat { angle_deg: 90.0 });
        foot.end = Some(Terminal::Flat { angle_deg: 90.0 });
        let g = glyph_with(vec![foot]);
        for shape in [
            crate::model::PenShape::Ellipse,
            crate::model::PenShape::Rect,
        ] {
            let style = Style {
                pen: Pen {
                    shape,
                    width: 90.0,
                    contrast: 0.4,
                    angle_deg: 15.0,
                    join: Default::default(),
                    speed: 0.0,
                    hairline: None,
                    shade: None,
                },
                ..Style::default()
            };
            let contours = expand_glyph(&g, &style, &Metrics::default(), &ExpandOptions::default())
                .expect("expands");
            let bbox = bbox_of(&contours);
            assert!((bbox.x0 - 100.0).abs() < 0.5, "{shape:?} left {}", bbox.x0);
            assert!((bbox.x1 - 400.0).abs() < 0.5, "{shape:?} right {}", bbox.x1);
            // Upright ends leave a rectangle: its area is length times thickness.
            let area: f64 = contours
                .iter()
                .map(|c| c.path.to_bezpath().expect("valid").area().abs())
                .sum();
            let thickness = bbox.height();
            assert!(
                (area - 300.0 * thickness).abs() < 0.01 * area,
                "{shape:?} area {area} vs {}",
                300.0 * thickness
            );
        }
    }

    #[test]
    fn a_level_cut_still_cuts_level_and_a_slanted_one_follows_its_angle() {
        let mut stem = stroke("stem", "M 100 0 L 200 500");
        stem.start = Some(Terminal::Flat { angle_deg: 0.0 });
        stem.end = Some(Terminal::Flat { angle_deg: 0.0 });
        let level = expand_glyph(
            &glyph_with(vec![stem.clone()]),
            &Style::default(),
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        let bbox = bbox_of(&level);
        assert!(
            bbox.y0.abs() < 0.5 && (bbox.y1 - 500.0).abs() < 0.5,
            "{bbox:?}"
        );
        // A vertical stem cut at 45 degrees: its foot reaches lower on one side.
        let mut upright = stroke("stem", "M 100 0 L 100 500");
        upright.start = Some(Terminal::Flat { angle_deg: 45.0 });
        let cut = expand_glyph(
            &glyph_with(vec![upright]),
            &Style::default(),
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        let bbox = bbox_of(&cut);
        let half = 40.0;
        assert!(
            (bbox.y0 + half).abs() < 1.0,
            "a 45 degree cut drops by half the stem: {bbox:?}"
        );
    }

    #[test]
    fn an_arm_lies_flush_with_the_stem_end_whatever_its_pen() {
        // L: the stem stands on the baseline; the foot's skeleton was placed
        // for a pen 80 wide, and the foot is drawn thinner. Its bottom edge
        // must still sit on the baseline, with no step at the corner.
        let mut stem = stroke("stem", "M 90 700 L 90 0");
        stem.start = Some(Terminal::Flat { angle_deg: 0.0 });
        stem.end = Some(Terminal::Flat { angle_deg: 0.0 });
        let mut foot = stroke("foot", "M 90 40 L 460 40");
        foot.role = StrokeRole::Hairline;
        let g = glyph_with(vec![stem, foot]);
        for hairline_ratio in [0.5, 1.0, 1.4] {
            let mut style = Style::default();
            style.rules.hairline_ratio = hairline_ratio;
            let contours = expand_glyph(&g, &style, &Metrics::default(), &ExpandOptions::default())
                .expect("expands");
            assert_eq!(contours.len(), 1, "one body");
            let path = contours[0].path.to_bezpath().expect("valid");
            let bbox = path.bounding_box();
            assert!(
                bbox.y0.abs() < 0.5,
                "ratio {hairline_ratio}: bottom {}",
                bbox.y0
            );
            // Flush: the bottom edge is one level line from the stem's outer
            // side to the foot's end, so ink fills the strip just above it.
            for x in [60.0, 100.0, 200.0, 450.0] {
                assert!(
                    path.winding(Point::new(x, 1.0)) != 0,
                    "ratio {hairline_ratio}: gap at x {x}"
                );
            }
        }
    }

    #[test]
    fn an_arm_meeting_a_stem_inside_it_is_left_alone() {
        // The middle arm of E ends in the stem's middle: nothing moves.
        let stem = stroke("stem", "M 90 700 L 90 0");
        let mut bar = stroke("bar", "M 90 350 L 420 350");
        bar.role = StrokeRole::Crossbar;
        let mut skeletons = vec![
            stem.skeleton.to_bezpath().expect("valid"),
            bar.skeleton.to_bezpath().expect("valid"),
        ];
        let before = skeletons.clone();
        let pens = vec![Pen::default(), Pen::default()];
        let strokes = vec![
            Stroke {
                start: Some(Terminal::Butt),
                end: Some(Terminal::Butt),
                ..stem
            },
            Stroke {
                start: Some(Terminal::Butt),
                end: Some(Terminal::Butt),
                ..bar
            },
        ];
        let lines = lines_of(&Glyph::new("E", Vec::new(), 0.0), &Metrics::default());
        craft::flush_joins(&mut skeletons, &strokes, &pens, &lines);
        assert_eq!(skeletons, before);
    }

    #[test]
    fn a_stem_stopping_in_a_bar_at_the_cap_height_does_not_poke_through() {
        // The Dusha case: a heavy ellipse pen, a bar centred for a lighter
        // one, the stem cut level at the cap height 7.66 above the bar's top.
        let mut stem = stroke("stem", "M 300 0 L 300 700");
        stem.start = Some(Terminal::Flat { angle_deg: 0.0 });
        stem.end = Some(Terminal::Flat { angle_deg: 0.0 });
        let mut bar = stroke("bar", "M 60 643.7 L 540 643.7");
        bar.role = StrokeRole::Arm;
        let style = Style {
            pen: Pen {
                shape: crate::model::PenShape::Ellipse,
                width: 128.0,
                contrast: 0.24,
                angle_deg: 0.0,
                join: Default::default(),
                speed: 0.0,
                hairline: None,
                shade: None,
            },
            ..Style::default()
        };
        let contours = expand_glyph(
            &glyph_with(vec![stem, bar]),
            &style,
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        let path = contours[0].path.to_bezpath().expect("valid");
        assert!(
            (path.bounding_box().y1 - 700.0).abs() < 0.5,
            "{:?}",
            path.bounding_box()
        );
        // One level top from end to end: ink just under it everywhere.
        for x in [70.0, 250.0, 300.0, 350.0, 530.0] {
            assert!(path.winding(Point::new(x, 699.0)) != 0, "notch at x {x}");
        }
    }

    #[test]
    fn a_stem_left_unset_in_a_round_style_still_keeps_its_bar_flush() {
        // Sea of Love's E: a round default terminal, the stem's ends unset
        // (so the cap height cuts them level), the arm centred half a round
        // pen under the line while the ellipse pen draws it thinner. The
        // level cut must count as a cut end when the arm is kept flush,
        // else the stem pokes 4.9 units above the arm.
        let stem = stroke("stem", "M 101 700 L 101 0");
        let mut arm = stroke("top", "M 101 660 L 491 660");
        arm.role = StrokeRole::Arm;
        let style = Style {
            pen: Pen {
                shape: crate::model::PenShape::Ellipse,
                width: 78.0,
                contrast: 0.1,
                angle_deg: 0.0,
                join: Default::default(),
                speed: 0.0,
                hairline: None,
                shade: None,
            },
            rules: crate::model::StrokeRules {
                terminal_default: Terminal::Round,
                ..Default::default()
            },
        };
        let contours = expand_glyph(
            &glyph_with(vec![stem, arm]),
            &style,
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        let path = contours[0].path.to_bezpath().expect("valid");
        // The arm's top lies on the cap height: ink just under the line
        // along the arm, none above it.
        for x in [200.0, 350.0, 480.0] {
            assert!(
                path.winding(Point::new(x, 699.0)) != 0,
                "arm short of the line at x {x}"
            );
        }
        assert!(
            (path.bounding_box().y1 - 700.0).abs() < 0.5,
            "{:?}",
            path.bounding_box()
        );
    }

    #[test]
    fn an_end_set_down_inside_a_thinner_stroke_stays_inside_it() {
        // The tail of Џ: set on the centre of the base from below, in a
        // style whose ends are round. The base is thinner than the tail
        // (the ellipse pen's contrast), so a round cap there would show a
        // bump above the base; the end is cut square inside it instead.
        let mut base = stroke("base", "M 101 40 L 521 40");
        base.role = StrokeRole::Arm;
        let tail = stroke("tail", "M 311 40 L 311 -170");
        let style = Style {
            pen: Pen {
                shape: crate::model::PenShape::Ellipse,
                width: 78.0,
                contrast: 0.1,
                angle_deg: 0.0,
                join: Default::default(),
                speed: 0.0,
                hairline: None,
                shade: None,
            },
            rules: crate::model::StrokeRules {
                terminal_default: Terminal::Round,
                ..Default::default()
            },
        };
        let contours = expand_glyph(
            &glyph_with(vec![base, tail]),
            &style,
            &Metrics::default(),
            &ExpandOptions::default(),
        )
        .expect("expands");
        let path = contours[0].path.to_bezpath().expect("valid");
        let top = path.bounding_box().y1;
        assert!(
            (top - 75.1).abs() < 0.5,
            "the base's top edge is the top of the ink, got {top}"
        );
        // The tail's own end, in the air, keeps the style's round cap.
        assert!(
            path.bounding_box().y0 < -170.0 - 30.0,
            "{:?}",
            path.bounding_box()
        );
    }

    #[test]
    fn an_end_off_every_metric_line_is_the_designers_call() {
        // The bowl of e dives into its bar from below: the bar stays put.
        let mut bowl = stroke(
            "bowl",
            "M 508.8 228 C 519.9 333.2 451.1 430.2 348.1 454.4 C 245.2 478.6 140.3 422.6 103.3 323.5",
        );
        bowl.role = StrokeRole::Bowl;
        let mut bar = stroke("bar", "M 90 250 L 510 250");
        bar.role = StrokeRole::Crossbar;
        let strokes: Vec<Stroke> = [bowl, bar]
            .into_iter()
            .map(|s| Stroke {
                start: Some(Terminal::Butt),
                end: Some(Terminal::Butt),
                ..s
            })
            .collect();
        let mut skeletons: Vec<BezPath> = strokes
            .iter()
            .map(|s| s.skeleton.to_bezpath().expect("valid"))
            .collect();
        let before = skeletons.clone();
        let lines = lines_of(&Glyph::new("e", Vec::new(), 0.0), &Metrics::default());
        craft::flush_joins(
            &mut skeletons,
            &strokes,
            &[Pen::default(), Pen::default()],
            &lines,
        );
        assert_eq!(skeletons, before);
    }
}
