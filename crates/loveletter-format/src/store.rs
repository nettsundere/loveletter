use std::path::{Path, PathBuf};

use loveletter_font::{
    Anchor, Classification, ColorLayer, Component, Contour, Error, ErrorCode, FileStamps, Font,
    FontStore, Glyph, GlyphStatus, LigatureKind, Metrics, OutlineOverride, Pen, Reordering, Result,
    Shaping, Stroke, Style, joining_base,
};
use norad::designspace::{Axis, DesignSpaceDocument, Dimension, Source};
use norad::{Name, Plist};
use serde::{Deserialize, Serialize};

use crate::{
    FONT_LIB_KEY, FORMAT_KEY, FORMAT_VERSION, GLYPH_CATEGORIES_KEY, GLYPH_LIB_KEY, GLYPH_ORDER_KEY,
    POSTSCRIPT_NAMES_KEY, contour_to_svg, svg_to_contours,
};

/// A font on disk as `<Family>.designspace` + `<Family>-<Style>.ufo`.
#[derive(Debug, Clone)]
pub struct UfoStore {
    root: PathBuf,
    designspace: Option<PathBuf>,
    ufo: PathBuf,
}

/// Whether a style's kerning follows its shapes (see
/// [`UfoStore::other_styles_kerning`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KerningOfStyle {
    /// Kerned by this tool's measure: an edit kerns what it moves again.
    Follows,
    /// Kerned by an older measure: it waits for `kern auto`.
    Waits,
    /// Never kerned by measure, or turned off.
    Stopped,
}

impl KerningOfStyle {
    /// The word that the reply of `kern auto` uses.
    pub fn word(self) -> &'static str {
        match self {
            KerningOfStyle::Follows => "follows",
            KerningOfStyle::Waits => "waits",
            KerningOfStyle::Stopped => "stopped",
        }
    }
}

/// A style of the family and whether its kerning follows its shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleKerning {
    pub style: String,
    pub state: KerningOfStyle,
}

/// Font-level data that UFO has no field for.
#[derive(Debug, Default, Serialize, Deserialize)]
struct FontLib {
    style: Style,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    script_styles: std::collections::BTreeMap<String, Style>,
    classification: Classification,
    brief: String,
    template: String,
    #[serde(default)]
    monospace: Option<f64>,
    #[serde(default)]
    target: Option<loveletter_font::Target>,
    #[serde(default)]
    axes: Vec<loveletter_font::Axis>,
    #[serde(default)]
    masters: Vec<loveletter_font::Master>,
    /// Kerning pairs set by hand, which `kern auto` keeps.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    hand_kerning: loveletter_font::model::HandKerning,
    /// Who kerned each hand pair (see `loveletter_font::kern_marks`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    kern_marks: Vec<loveletter_font::kern_marks::KernMark>,
    /// The kerning voice that `kern auto` uses; absent means the measure's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    voice: Option<loveletter_font::model::Voice>,
    /// How `kern auto` last kerned the whole font, while kerning follows
    /// the shapes; absent when it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto_kerning: Option<loveletter_font::model::AutoKerning>,
    /// The rule by which `font space` last spaced the whole font; absent for
    /// a font never spaced as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spacing: Option<loveletter_font::model::SpacingRun>,
    /// Written by every save since kerning could follow the shapes. A font
    /// saved earlier has no flag. When such a font holds automatic pairs, its
    /// kerning counts as one that follows, because back then an edit kerned
    /// such a font again. Its table was made before the measure had versions,
    /// so it waits for `kern auto`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto_kerning_decided: bool,
    /// Written by every save since a glyph's own pen became only ever a
    /// person's choice. A font saved earlier has no flag. Back then, a
    /// skeleton edit froze a copy of the style's pen on the glyph. So a glyph
    /// pen identical to its style's pen is read as following that pen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    own_pens_chosen: bool,
    /// Written by every save since outlines are drawn as curves, except an
    /// undo or a redo in a font that still needs the curves. A font saved
    /// earlier holds the lines that an older expander drew. A session that
    /// reads it draws them again in memory, and its next change writes them
    /// (see `loveletter_font::outline_refit`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    outlines_as_curves: bool,
    /// Notes that people and agents pinned to the font. They are stored in
    /// the source, so they move with it and share its history; no compiler
    /// reads them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<loveletter_font::model::Note>,
    /// The interface at which joined letters meet, when one is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    join_style: Option<loveletter_font::cursive::JoinStyle>,
    /// The alternate entry forms of joined letters, each with the letters
    /// before it that select it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    join_alternates: std::collections::BTreeMap<String, Vec<String>>,
    /// The version of the join engine that drew the joined forms; absent
    /// (0) for forms drawn before versions were kept.
    #[serde(default, skip_serializing_if = "is_zero")]
    join_engine: u32,
    /// The version of the drawing engine that last drew every glyph as a
    /// whole; absent (0) for a font drawn before versions were kept.
    #[serde(default, skip_serializing_if = "is_zero")]
    draw_engine: u32,
    /// Pairs of joined letters the person marked good or bad by eye.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    join_marks: Vec<loveletter_font::join_marks::JoinMark>,
    /// The join measure's weights fitted to those marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    join_weights: Option<loveletter_font::join_marks::JoinWeights>,
    /// Reference fonts the owner marked good or bad for `kern reference`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reference_marks: Vec<loveletter_font::kern_reference::ReferenceMark>,
    /// How far each letter's exit stroke is lengthened (`font join connect`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    exit_reaches: std::collections::BTreeMap<String, f64>,
    /// Natural variation, when the letters vary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    natural_variation: Option<loveletter_font::natural_variation::NaturalVariation>,
    /// The names of the stylistic sets, by tag.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    feature_names: std::collections::BTreeMap<String, String>,
    /// Whether the font is set vertically too (`font vertical on`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    vertical: bool,
    /// The person's own frequency list, saved with the font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    frequency_list: Option<loveletter_font::han_frequency::SavedFrequencyList>,
    /// Each glyph's proportional advance (`font proportional on`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    proportional:
        std::collections::BTreeMap<String, loveletter_font::proportional::ProportionalAdvance>,
    /// Vertical kerning, the glyph above to the glyph below (`kern auto
    /// --vertical`). UFO's kerning is for a line; a column's kerning is
    /// stored here.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    vertical_kerning: loveletter_font::Kerning,
    /// The column pairs kerned by hand (`kern set --vertical`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    vertical_hand_kerning: loveletter_font::model::HandKerning,
    /// The person's own phrases for the printed sample page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sample_phrases: Vec<String>,
    /// What the font aims at in the weight of its ideographs (`font
    /// weight-policy`); left out for even colour.
    #[serde(
        default,
        skip_serializing_if = "loveletter_font::weight_policy::WeightPolicy::is_even_colour"
    )]
    weight_policy: loveletter_font::weight_policy::WeightPolicy,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Whether the font holds a kerning pair that nobody set by hand.
fn holds_automatic_pairs(font: &Font) -> bool {
    font.kerning
        .iter()
        .any(|(left, row)| row.keys().any(|right| !font.kerned_by_hand(left, right)))
}

/// The format that this build writes a font in: always its newest
/// ([`crate::FORMAT_VERSION`]). A font that an older build wrote is read as
/// it is, and its first save by this build writes it in the newest format:
/// that is the whole migration, and nothing is asked of the person. An
/// older build then refuses the font and names the build that it needs.
///
/// Until 2026-11-15 a font was written in the lowest format that its
/// content needed, so that an older build could still open a font that
/// used nothing newer. That made every new kind of data a reason to keep
/// it out of the templates.
pub fn format_needed(_font: &Font) -> u32 {
    crate::FORMAT_VERSION
}

/// Glyph-level data that UFO has no field for.
#[derive(Debug, Default, Serialize, Deserialize)]
struct GlyphLib {
    status: GlyphStatus,
    strokes: Vec<Stroke>,
    pen: Option<Pen>,
    /// The glyph's share of its style's pen; absent for the whole pen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pen_scale: Option<f64>,
    /// Whether the share is the most that the glyph may be drawn at; absent
    /// when the share may move either way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pen_scale_at_most: bool,
    /// How the glyph's apexes are drawn, as the person set it; absent when
    /// they follow the style's rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    apex: Option<loveletter_font::GlyphApex>,
    baked: bool,
    #[serde(default)]
    ligature_of: Vec<String>,
    #[serde(default)]
    ligature_kind: LigatureKind,
    /// The piece of a run of any length that the glyph is, for the coding
    /// ligatures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_piece: Option<loveletter_font::RunPiece>,
    /// What a generated terminal symbol is, to draw it again from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal_symbol: Option<loveletter_font::TerminalSymbol>,
    #[serde(default)]
    composed: bool,
    #[serde(default)]
    shaping: Option<Shaping>,
    #[serde(default)]
    reordering: Option<Reordering>,
    #[serde(default)]
    layers: Vec<ColorLayer>,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    foreground: Option<String>,
    /// Shapes drawn exactly from their numbers. Their outline is also in
    /// the glyph's contours, so a tool that does not read this lib still
    /// sees the drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shapes: Vec<loveletter_font::Shape>,
    /// What the glyph is an alternate of, and under which feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alternate: Option<loveletter_font::Alternate>,
    /// Whether the letter joins the next one, as the person set it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    joins: Option<bool>,
    /// A joined form the person edited by hand, with its letter's drawing
    /// at the time, which `font join on` keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    join_form_by_hand: Option<loveletter_font::JoinFormByHand>,
    /// What the join engine drew a joined form from (its letter's drawing
    /// and the joins at that time). `font join on` reads it to leave alone a
    /// form that already matches its letter as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    joins_drawn_from: Option<loveletter_font::JoinsDrawnFrom>,
    /// A ligature of letters that the person edited by hand, with the
    /// drawing of each letter that it was last in step with. `glyph review`
    /// uses it to decide `ligature_stale`. The field is additive: a build
    /// from before it reads the font as before and drops the mark on save,
    /// so the format number stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ligature_by_hand: Option<loveletter_font::LigatureByHand>,
    /// The ideographic description sequence a Han character was composed
    /// from, and which position form of another glyph this one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    structure: Option<String>,
    /// The version of the Han layout rule that laid the character out; absent
    /// for one laid out before versions were kept. The field is additive: a
    /// build from before it reads the font as before and drops it on save.
    #[serde(default, skip_serializing_if = "is_zero")]
    layout_engine: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position_form: Option<loveletter_font::PositionForm>,
    /// Every component, in order, when a part is drawn from its skeleton.
    /// The `.glif` holds such a part as the pen drew it, so every tool sees
    /// the drawing. It keeps only the outline-placed components as
    /// references. So the whole list of placements is kept here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    components: Option<Vec<Component>>,
    /// The moves of single outline points that are applied after the
    /// drawing. The contours already hold them, so a tool that does not
    /// read this lib sees the drawing as corrected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    outline_overrides: Option<StoredOverrides>,
}

/// A glyph's outline overrides as its lib stores them: in a format of their
/// own (see `loveletter_font::outline_overrides::OVERRIDES_FORMAT`), so a
/// build that knows an older format refuses them instead of misreading them.
#[derive(Debug, Serialize, Deserialize)]
struct StoredOverrides {
    format: u32,
    overrides: plist::Value,
}

/// The overrides that `stored` holds, for the glyph `name`.
fn overrides_from(name: &str, stored: StoredOverrides) -> Result<Vec<OutlineOverride>> {
    let known = loveletter_font::outline_overrides::OVERRIDES_FORMAT;
    if stored.format > known {
        return Err(Error::new(
            ErrorCode::NewerFormat,
            format!(
                "glyph `{name}`: its outline overrides were written by a newer Loveletter (format {}); this one reads format {known}",
                stored.format
            ),
        )
        .with_hint(loveletter_font::NEWER_FORMAT_HINT));
    }
    plist::from_value(&stored.overrides)
        .map_err(|e| lib_value_error(&format!("{GLYPH_LIB_KEY} of glyph `{name}`"), &e))
}

/// `overrides` in the form that a glyph's lib stores them; `None` for none.
fn overrides_stored(overrides: &[OutlineOverride]) -> Result<Option<StoredOverrides>> {
    if overrides.is_empty() {
        return Ok(None);
    }
    let value =
        plist::to_value(&overrides).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    Ok(Some(StoredOverrides {
        format: loveletter_font::outline_overrides::OVERRIDES_FORMAT,
        overrides: value,
    }))
}

/// The folder that holds `path`. A bare file name (`Demo.designspace`) has an
/// empty parent, which names no folder, so its folder is the current one.
pub(crate) fn folder_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The error for a path that holds no font. It names the path as the person
/// typed it. For a relative path it also names the folder that loveletter
/// looked in, which is the folder that the command ran in.
fn no_font_at(path: &Path) -> Error {
    let looked_in = if path.is_relative() {
        std::env::current_dir().ok()
    } else {
        None
    };
    let message = match looked_in {
        Some(folder) => format!(
            "no font at {} (looked in {})",
            path.display(),
            folder.display()
        ),
        None => format!("no font at {}", path.display()),
    };
    Error::new(ErrorCode::NotFound, message)
        .with_hint("Pass a .designspace, a .ufo, or a directory that holds one designspace.")
}

impl UfoStore {
    /// Open from a `.designspace`, a `.ufo`, or a directory holding one designspace.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let not_found = || no_font_at(path);
        if !path.exists() {
            return Err(not_found());
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext == "designspace" {
            return Self::open_style(path, None);
        }
        if ext == "ufo" {
            let root = folder_of(path);
            return Ok(UfoStore {
                root,
                designspace: None,
                ufo: path.to_path_buf(),
            });
        }
        if path.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(path)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("designspace"))
                .collect();
            found.sort();
            if let Some(ds) = found.first() {
                return Self::open(ds);
            }
        }
        Err(not_found())
    }

    /// Open one style of a family: the designspace source whose style name
    /// is `style` (any case), or the first source when `style` is `None`.
    /// A path that is not a designspace has one style, its own. Each source
    /// keeps its history beside its own UFO, so a style kept in a folder of
    /// its own has its own undo.
    pub fn open_style(path: impl AsRef<Path>, style: Option<&str>) -> Result<Self> {
        let path = path.as_ref();
        if path.extension().and_then(|e| e.to_str()) != Some("designspace") {
            let store = Self::open(path)?;
            if store.designspace.is_some() {
                // A directory holding a designspace: pick the style there.
                if let Some(ds) = store.designspace.clone() {
                    return Self::open_style(ds, style);
                }
            }
            return match style {
                None => Ok(store),
                Some(name) => {
                    let own = store.load()?.info.style_name;
                    if own.eq_ignore_ascii_case(name) {
                        Ok(store)
                    } else {
                        Err(no_style(name, &[own]))
                    }
                }
            };
        }
        if !path.exists() {
            return Err(no_font_at(path));
        }
        let ds = load_designspace(path)?;
        let dir = folder_of(path);
        let source = match style {
            None => ds.sources.first(),
            Some(name) => ds
                .sources
                .iter()
                .find(|s| source_style(s).eq_ignore_ascii_case(name)),
        };
        let Some(source) = source else {
            return match style {
                None => Err(Error::new(ErrorCode::Format, "designspace has no sources")),
                Some(name) => Err(no_style(
                    name,
                    &ds.sources.iter().map(source_style).collect::<Vec<_>>(),
                )),
            };
        };
        let ufo = dir.join(&source.filename);
        let root = ufo.parent().unwrap_or(&dir).to_path_buf();
        Ok(UfoStore {
            ufo,
            designspace: Some(path.to_path_buf()),
            root,
        })
    }

    /// The styles of the family at `path`, one per designspace source, the
    /// default (first) source first. A lone UFO is a family of one.
    pub fn family_styles(path: impl AsRef<Path>) -> Result<Vec<FamilyStyle>> {
        let store = Self::open(path)?;
        let Some(ds_path) = store.designspace.clone() else {
            let font = store.load()?;
            return Ok(vec![FamilyStyle {
                name: font.info.style_name,
                ufo: store.ufo.clone(),
                location: Default::default(),
                default: true,
            }]);
        };
        let ds = load_designspace(&ds_path)?;
        let dir = folder_of(&ds_path);
        Ok(ds
            .sources
            .iter()
            .enumerate()
            .map(|(i, s)| FamilyStyle {
                name: source_style(s),
                ufo: dir.join(&s.filename),
                location: s
                    .location
                    .iter()
                    .filter_map(|d| d.xvalue.map(|v| (d.name.clone(), v)))
                    .collect(),
                default: i == 0,
            })
            .collect())
    }

    /// Whether changing this font's style name from `current` to `new` is a
    /// rename of one of its family's styles: the font opens through a
    /// designspace that lists `current`, and `new` differs. Returns the
    /// designspace then, so the rename can reach the designspace and the
    /// files too (`rename_style`); `None` means a plain name change.
    pub fn style_rename_target(&self, current: &str, new: &str) -> Option<PathBuf> {
        let ds = self.designspace.as_ref()?;
        if current == new.trim() {
            return None;
        }
        let styles = Self::family_styles(ds).ok()?;
        styles
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(current))
            .then(|| ds.clone())
    }

    /// Rename the style `old` to `new` everywhere it is named: the font's
    /// own style name (recorded in that style's history as `actor`, so it is
    /// not a silent edit), the designspace source and its named instance, and
    /// the files: `styles/<Old>/<Family>-<Old>.ufo` becomes
    /// `styles/<New>/<Family>-<New>.ufo` with its history folder, and a
    /// first style's `<Family>-<anything>.ufo` becomes `<Family>-<New>.ufo`.
    /// A file named some other way keeps its name. The files and the
    /// designspace are outside history: renaming back undoes them.
    pub fn rename_style(
        designspace: &Path,
        old: &str,
        new: &str,
        actor: &str,
    ) -> Result<FamilyStyle> {
        let new = new.trim();
        if new.is_empty() {
            return Err(Error::new(ErrorCode::Validation, "a style needs a name")
                .with_hint("Pass a name such as Bold, Italic or Bold Italic."));
        }
        let mut ds = load_designspace(designspace)?;
        let names: Vec<String> = ds.sources.iter().map(source_style).collect();
        let Some(index) = names.iter().position(|n| n.eq_ignore_ascii_case(old)) else {
            return Err(no_style(old, &names));
        };
        if names
            .iter()
            .enumerate()
            .any(|(i, n)| i != index && n.eq_ignore_ascii_case(new))
        {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("the family already has a style called `{new}`"),
            )
            .with_hint("Choose another name."));
        }
        let dir = folder_of(designspace);
        let old_relative = PathBuf::from(&ds.sources[index].filename);
        let (old_part, new_part) = (file_safe(&names[index]), file_safe(new));
        // Where the files go: the style's own folder, then the UFO in it.
        let mut new_relative = old_relative.clone();
        let components: Vec<String> = old_relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        if components.len() == 3 && components[0] == "styles" && components[1] == old_part {
            new_relative = PathBuf::from("styles").join(&new_part).join(&components[2]);
        }
        // `<Family>-<anything>.ufo` takes the new style's name, which also
        // fixes a file still named after another style (`rename-style Regular
        // Regular` does only that).
        let family_part = file_safe(ds.sources[index].familyname.as_deref().unwrap_or(""));
        if let Some(file) = new_relative
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            && !family_part.is_empty()
            && file.ends_with(".ufo")
            && file.starts_with(&format!("{family_part}-"))
        {
            new_relative.set_file_name(format!("{family_part}-{new_part}.ufo"));
        }
        let (old_ufo, new_ufo) = (dir.join(&old_relative), dir.join(&new_relative));
        if new_ufo != old_ufo && new_ufo.exists() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("{} already exists", new_ufo.display()),
            )
            .with_hint("Move it away or choose another style name."));
        }
        // The font's own name first, under its lock and in its history.
        {
            let mut session =
                loveletter_font::Session::open(Self::open_style(designspace, Some(old))?, actor)?;
            let mut info = session.font().info.clone();
            info.style_name = new.to_owned();
            session.execute(loveletter_font::Op::SetInfo { info })?;
        }
        // Then the folder (with its history) and the UFO inside it.
        let (old_folder, new_folder) = (
            old_relative.parent().map(|p| dir.join(p)),
            new_relative.parent().map(|p| dir.join(p)),
        );
        if let (Some(from), Some(to)) = (&old_folder, &new_folder)
            && from != to
        {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(from, to)?;
        }
        let moved_ufo = new_folder
            .as_ref()
            .map(|f| f.join(old_relative.file_name().unwrap_or_default()))
            .unwrap_or_else(|| old_ufo.clone());
        if moved_ufo != new_ufo {
            std::fs::rename(&moved_ufo, &new_ufo)?;
        }
        let family = ds.sources[index].familyname.clone().unwrap_or_default();
        let source = &mut ds.sources[index];
        source.stylename = Some(new.to_owned());
        source.name = Some(format!("{family} {new}").trim().to_owned());
        source.filename = crate::style_changes::slashed(&new_relative);
        let location = source
            .location
            .iter()
            .filter_map(|d| d.xvalue.map(|v| (d.name.clone(), v)))
            .collect();
        sync_instances(&mut ds);
        ds.save(designspace)
            .map_err(|e| Error::new(ErrorCode::Io, format!("cannot write designspace: {e}")))?;
        Ok(FamilyStyle {
            name: new.to_owned(),
            ufo: new_ufo,
            location,
            default: index == 0,
        })
    }

    /// Create `<dir>/<Family>.designspace` and `<dir>/<Family>-<Style>.ufo` holding `font`.
    pub fn create(dir: impl AsRef<Path>, font: &Font) -> Result<Self> {
        let dir = dir.as_ref();
        let family = font.info.family.as_str();
        let style_name = font.info.style_name.as_str();
        if family.trim().is_empty() || style_name.trim().is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                "family and style names must not be empty",
            ));
        }
        font.validate()?;
        std::fs::create_dir_all(dir)?;
        let ufo_name = format!("{}-{}.ufo", file_safe(family), file_safe(style_name));
        let ds_path = dir.join(format!("{}.designspace", file_safe(family)));
        if ds_path.exists() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("{} already exists", ds_path.display()),
            )
            .with_hint("Choose another directory or family name."));
        }
        let store = UfoStore {
            root: dir.to_path_buf(),
            designspace: Some(ds_path.clone()),
            ufo: dir.join(&ufo_name),
        };
        store.save(font)?;

        let mut ds = DesignSpaceDocument {
            format: 5.0,
            ..Default::default()
        };
        ds.axes.push(Axis {
            name: "Weight".into(),
            tag: "wght".into(),
            default: 400.0,
            minimum: Some(400.0),
            maximum: Some(400.0),
            ..Default::default()
        });
        ds.sources.push(Source {
            familyname: Some(family.to_owned()),
            stylename: Some(style_name.to_owned()),
            name: Some(format!("{family} {style_name}")),
            filename: ufo_name,
            location: vec![Dimension {
                name: "Weight".into(),
                xvalue: Some(400.0),
                ..Default::default()
            }],
            ..Default::default()
        });
        ds.save(&ds_path)
            .map_err(|e| Error::new(ErrorCode::Io, format!("cannot write designspace: {e}")))?;
        Ok(store)
    }

    /// A store for the UFO at `ufo` alone, which need not exist yet.
    pub(crate) fn lone(ufo: PathBuf) -> UfoStore {
        UfoStore {
            root: folder_of(&ufo),
            designspace: None,
            ufo,
        }
    }

    /// Whether the kerning of each of the family's other styles follows its
    /// shapes, as each style's save recorded it (its `lib.plist` alone, not
    /// its glyphs). `kern auto` kerns the style that it runs in, and a person
    /// who changed letters in a family and ran it once believed the family
    /// was kerned (item 328). Empty for a font of one style.
    pub fn other_styles_kerning(&self) -> Result<Vec<StyleKerning>> {
        let Some(path) = self.designspace_path() else {
            return Ok(Vec::new());
        };
        let mut rows = Vec::new();
        for style in UfoStore::family_styles(path)? {
            if style.ufo == self.ufo_path() {
                continue;
            }
            let saved = UfoStore::open_style(path, Some(&style.name))?.saved_auto_kerning();
            let state = match saved {
                None => KerningOfStyle::Stopped,
                Some(run) if run.measure == loveletter_font::KERN_MEASURE => {
                    KerningOfStyle::Follows
                }
                Some(_) => KerningOfStyle::Waits,
            };
            rows.push(StyleKerning {
                style: style.name,
                state,
            });
        }
        Ok(rows)
    }

    /// How `kern auto` last kerned this style, as its save recorded it,
    /// read from the package's lib alone, without its glyphs. `None` when
    /// its kerning does not follow its shapes. `kern auto` names the
    /// family's other styles by it, and a whole load of each took seconds.
    pub fn saved_auto_kerning(&self) -> Option<loveletter_font::model::AutoKerning> {
        let lib = plist::Value::from_file(self.ufo.join("lib.plist")).ok()?;
        let run = lib
            .as_dictionary()?
            .get(FONT_LIB_KEY)?
            .as_dictionary()?
            .get("auto_kerning")?
            .clone();
        plist::from_value(&run).ok()
    }

    pub fn ufo_path(&self) -> &Path {
        &self.ufo
    }

    pub fn designspace_path(&self) -> Option<&Path> {
        self.designspace.as_deref()
    }

    /// The format in which the font on disk is written (`com.loveletter.format`
    /// in its lib; see [`FORMAT_VERSION`]). `font info` reports it beside the
    /// format that this build reads. 0 for a font saved before formats were
    /// numbered, which every build reads.
    pub fn format_written(&self) -> Result<u32> {
        let lib = plist::Value::from_file(self.ufo.join("lib.plist")).map_err(|e| {
            Error::new(
                ErrorCode::Format,
                format!("cannot read {}: {e}", self.ufo.join("lib.plist").display()),
            )
        })?;
        Ok(lib
            .as_dictionary()
            .and_then(|lib| lib.get(FORMAT_KEY))
            .and_then(plist::Value::as_unsigned_integer)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0))
    }

    /// What a static build compiles: this style's own UFO. Never the
    /// designspace, which with several sources is a family to build as a
    /// variable font, not one font.
    pub fn build_path(&self) -> &Path {
        &self.ufo
    }
}

/// What one edit did in another style of the family.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StyleCarry {
    pub style: String,
    /// Whether the edit reached the style.
    pub carried: bool,
    /// Glyphs that the style kept as it draws them, and why.
    pub kept: Vec<loveletter_font::family::Kept>,
    /// Why the style could not be reached (it was locked, say), in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Carry an edit made in the style that `store` opens (whose font was
/// `before`) to the family's other styles. Each style records it in its own
/// history under `actor`. Nothing is carried for an edit to one style's own
/// look, or in a family of one. With `dry_run` nothing is saved.
pub fn carry_to_family(
    store: &UfoStore,
    op: &loveletter_font::Op,
    before: &Font,
    actor: &str,
    dry_run: bool,
    entry: Option<u64>,
) -> Result<Vec<StyleCarry>> {
    if !loveletter_font::family::is_shared(op) {
        return Ok(Vec::new());
    }
    let Some(ds) = store.designspace_path() else {
        return Ok(Vec::new());
    };
    let (here, others): (Vec<FamilyStyle>, Vec<FamilyStyle>) = UfoStore::family_styles(ds)?
        .into_iter()
        .partition(|style| style.ufo == store.ufo_path());
    // A change carried to the family is one change of the family. Each
    // style records where it came from (the change `entry` in this style).
    // So undoing it here reverts every style's part from that style's own
    // record (see `crate::family::FamilySession::undo`). That holds for a
    // join, a skeleton, the anchors, anything carried.
    let carried_from = entry
        .zip(here.first())
        .map(|(entry, style)| loveletter_font::CarriedFrom {
            style: style.name.clone(),
            entry,
        });
    let reach = |style: &FamilyStyle| -> StyleCarry {
        let reached = (|| -> Result<(bool, Vec<loveletter_font::family::Kept>)> {
            let mut other = loveletter_font::Session::open(
                UfoStore::open_style(ds, Some(&style.name))?,
                actor,
            )?;
            // A correction is a judgement on the pairs that the person looked
            // at: the edited style's pairs, not this one's.
            other.set_implied_marks(false);
            if let Some(from) = &carried_from {
                other.carry_from(from.clone());
            }
            let carried = loveletter_font::family::carry(op, before, other.font())?;
            let applied = match carried.op {
                Some(op) if dry_run => {
                    other.preview(&op)?;
                    true
                }
                Some(carried_op) => {
                    // Working out a style's part can take seconds (each style
                    // joins its own letters). For a style edited meanwhile,
                    // the part is worked out again from what the style is
                    // now. So that edit is kept, never written over.
                    other.execute_worked_out(carried_op, |now| {
                        loveletter_font::family::carry(op, before, now)?
                            .op
                            .ok_or_else(|| {
                                Error::new(
                                    ErrorCode::Conflict,
                                    "the style changed meanwhile and has nothing left to take",
                                )
                            })
                    })?;
                    true
                }
                None => false,
            };
            Ok((applied, carried.kept))
        })();
        match reached {
            Ok((carried, kept)) => StyleCarry {
                style: style.name.clone(),
                carried,
                kept,
                error: None,
            },
            Err(e) => StyleCarry {
                style: style.name.clone(),
                carried: false,
                kept: Vec::new(),
                error: Some(e.message),
            },
        }
    };
    let items = others.iter().map(|style| (style.ufo.as_path(), style));
    // A weight policy goes side by side, however many steps it takes. Each
    // style removes a pen scale from hundreds of ideographs, and its
    // characters drew again; since each outline keeps a stamp of what it
    // was drawn from, those characters keep their outlines, and a style's
    // part takes a quarter of the cores. On Sea of Love's four styles
    // (2026-11-23) the family run took 23.5 s one after another and
    // 16.6 s side by side, holding 2.3 GB and 4.3 GB at most.
    let one_after_another = sets_info(op)
        || (steps(op) >= STYLE_BY_STYLE && loveletter_font::weight_policy::chosen_by(op).is_none());
    if one_after_another {
        loveletter_font::timing::note("carry: one style after another", others.len());
    }
    Ok(in_parallel(items.collect(), one_after_another, reach))
}

/// Whether choosing `policy` would change a style of the family other than
/// `store`'s own: one with another policy, or one that still stores the pen
/// scales that choosing one pen removes (see `weight_policy::choose`). A
/// style that has nothing left to change itself still carries such a choice
/// to the others. Each other style is read from its files, so this costs a
/// load of every style; the commands ask only when their own style has
/// nothing to change.
pub fn family_takes_policy(
    store: &UfoStore,
    policy: loveletter_font::weight_policy::WeightPolicy,
) -> Result<bool> {
    let Some(ds) = store.designspace_path() else {
        return Ok(false);
    };
    for style in UfoStore::family_styles(ds)? {
        if style.ufo == store.ufo_path() {
            continue;
        }
        let font = UfoStore::open_style(ds, Some(&style.name))?.load()?;
        if loveletter_font::weight_policy::choose(&font, policy)
            .op
            .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A change of at least this many steps reaches the family's other styles
/// one after another, and each style's font and its part of the change are
/// dropped once the style has saved. From this size on, the part of each
/// style keeps every core busy by itself (`glyph compose` lays characters out
/// in runs of this size for that reason). Side by side, the styles then shorten
/// the wait only by the steps that use one core, and they hold every style's
/// part at once. A layout of 19,486 characters in four styles of Sea of Love
/// held 9.4 GB side by side, and 2.7 GB one after another, in about the same
/// time.
const STYLE_BY_STYLE: usize = 256;

/// How many steps `op` takes: one for each op that is not a batch.
fn steps(op: &loveletter_font::Op) -> usize {
    match op {
        loveletter_font::Op::Batch { ops, .. } => ops.iter().map(steps).sum(),
        _ => 1,
    }
}

/// Whether `op` changes the font's info. A family renamed in one style is
/// renamed in the designspace that every style shares, when that style saves.
fn sets_info(op: &loveletter_font::Op) -> bool {
    match op {
        loveletter_font::Op::SetInfo { .. } => true,
        loveletter_font::Op::Batch { ops, .. } => ops.iter().any(sets_info),
        _ => false,
    }
}

/// The stack of a thread that works on one style: the stack of a main thread,
/// because the work is the work of a whole command.
const STYLE_STACK: usize = 8 << 20;

/// `work` on each item, the results in the order of the items. Each item is
/// a style, keyed by its UFO. A style reads, changes and writes only its own
/// files, so the styles are worked on in parallel: a change carried to three
/// styles waits for the slowest of them, not for all three in turn. Styles
/// whose UFOs share a folder share its history and lock, so they go one after
/// another. With `one_after_another` (a change that writes a file every style
/// shares, or a large one), every style goes in turn.
pub(crate) fn in_parallel<I: Send, T: Send>(
    items: Vec<(&Path, I)>,
    one_after_another: bool,
    work: impl Fn(I) -> T + Sync,
) -> Vec<T> {
    if one_after_another {
        return items.into_iter().map(|(_, item)| work(item)).collect();
    }
    let mut groups: Vec<(&Path, Vec<(usize, I)>)> = Vec::new();
    for (i, (ufo, item)) in items.into_iter().enumerate() {
        let folder = ufo.parent().unwrap_or(ufo);
        match groups.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, members)) => members.push((i, item)),
            None => groups.push((folder, vec![(i, item)])),
        }
    }
    if groups.len() < 2 {
        return groups
            .into_iter()
            .flat_map(|(_, members)| members)
            .map(|(_, item)| work(item))
            .collect();
    }
    let work = &work;
    let group = move |members: Vec<(usize, I)>| -> Vec<(usize, T)> {
        members
            .into_iter()
            .map(|(i, item)| (i, work(item)))
            .collect()
    };
    let mut rows: Vec<(usize, T)> = std::thread::scope(|scope| {
        let mut done = Vec::new();
        let mut running = Vec::new();
        for (_, members) in groups {
            // The members reach the thread once it runs, so that they are
            // still here when no thread can be made.
            let (tx, rx) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new()
                .stack_size(STYLE_STACK)
                .spawn_scoped(scope, move || {
                    let members: Vec<(usize, I)> = rx.recv().unwrap_or_default();
                    group(members)
                });
            match spawned {
                Ok(handle) => {
                    let _ = tx.send(members);
                    running.push(handle);
                }
                // No thread to be had: the style is worked on here.
                Err(_) => done.extend(group(members)),
            }
        }
        for handle in running {
            done.extend(
                handle
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            );
        }
        done
    });
    rows.sort_by_key(|(i, _)| *i);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// One style of a family: a designspace source, a complete font of its own.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FamilyStyle {
    pub name: String,
    pub ufo: PathBuf,
    /// Where the source sits on the family's axes, axis name to value.
    pub location: std::collections::BTreeMap<String, f64>,
    /// The first source: the one that a path without `--in-style` opens.
    pub default: bool,
}

/// A source's style name: its own `stylename`, else the part of its `name`
/// after the family, else its file name.
pub(crate) fn source_style(s: &Source) -> String {
    if let Some(style) = s.stylename.as_deref().filter(|n| !n.trim().is_empty()) {
        return style.to_owned();
    }
    if let Some(name) = s.name.as_deref() {
        let family = s.familyname.as_deref().unwrap_or("");
        let rest = name.strip_prefix(family).unwrap_or(name).trim();
        if !rest.is_empty() {
            return rest.to_owned();
        }
    }
    s.filename.trim_end_matches(".ufo").to_owned()
}

/// The OS/2 weight class that a style name implies: the usual weight words,
/// longest first so `ExtraBold` is not read as `Bold`.
/// Where a style called `name` usually sits in a family. Its weight is read
/// off the name (Bold 700, Light 300; the same words from which the font's
/// weight class comes) and set on `Weight` when it is not 400. `Italic` is 1
/// when the name contains italic or oblique. The apps' Add Style sheet offers
/// this location, and `font add-style` uses it when no location is given.
pub fn suggested_style_location(name: &str) -> std::collections::BTreeMap<String, f64> {
    let mut location = std::collections::BTreeMap::new();
    let weight = weight_class(name);
    if weight != 400 {
        location.insert("Weight".to_owned(), f64::from(weight));
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("italic") || lower.contains("oblique") {
        location.insert("Italic".to_owned(), 1.0);
    }
    location
}

/// A location as people write it: `Weight=700, Italic=1` (also `Weight 700;
/// Italic 1`). Refused in plain words when a part has no number.
pub fn parse_style_location(text: &str) -> Result<std::collections::BTreeMap<String, f64>> {
    let mut location = std::collections::BTreeMap::new();
    for part in text
        .split([',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let (axis, value) = match part.split_once('=') {
            Some((a, v)) => (a.trim(), v.trim()),
            None => match part.rsplit_once(char::is_whitespace) {
                Some((a, v)) => (a.trim(), v.trim()),
                None => ("", part),
            },
        };
        let value: f64 = value
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::Validation,
                    format!("`{part}` is not an axis and a number"),
                )
                .with_hint(
                    "Write the style's place as axis=value pairs, e.g. Weight=700, Italic=1.",
                )
            })?;
        if axis.is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`{part}` is not an axis and a number"),
            )
            .with_hint("Write the style's place as axis=value pairs, e.g. Weight=700, Italic=1."));
        }
        location.insert(axis.to_owned(), value);
    }
    Ok(location)
}

/// A location written the way [`parse_style_location`] reads it.
pub fn style_location_text(location: &std::collections::BTreeMap<String, f64>) -> String {
    location
        .iter()
        .map(|(axis, value)| format!("{axis}={value}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn weight_class(style: &str) -> u32 {
    u32::from(loveletter_font::weight::weight_of_name(style))
}

/// PANOSE's weight digit for an OS/2 weight class: 100 is Very Light (2),
/// 400 Book (5), 700 Bold (8), 900 Black (10).
fn panose_weight(class: u32) -> u32 {
    match class {
        0..=150 => 2,
        151..=250 => 3,
        251..=350 => 4,
        351..=450 => 5,
        451..=550 => 6,
        551..=650 => 7,
        651..=750 => 8,
        751..=850 => 9,
        _ => 10,
    }
}

/// The registered tag for an axis name that people use, or else its first
/// four letters, in lower case.
pub(crate) fn axis_tag(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "weight" => "wght".into(),
        "width" => "wdth".into(),
        "italic" => "ital".into(),
        "slant" => "slnt".into(),
        "optical size" | "optical" => "opsz".into(),
        other => {
            let mut tag: String = other
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(4)
                .collect();
            while tag.len() < 4 {
                tag.push('_');
            }
            tag
        }
    }
}

/// Read a designspace, and explain in plain words what is wrong when it
/// cannot be read. A source with no place on the axes (`<location/>`, which
/// an older `font add-style` wrote for a style whose name implies no place)
/// is named, with the edit that fixes it.
pub(crate) fn load_designspace(path: &Path) -> Result<DesignSpaceDocument> {
    let ds = DesignSpaceDocument::load(path).map_err(|e| {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        match placeless_style(&text) {
            Some((style, axis, default)) => placeless_error(path, &style, &axis, &default),
            None => Error::new(ErrorCode::Format, format!("cannot read designspace: {e}"))
                .with_detail("path", path.display().to_string()),
        }
    })?;
    // norad 0.19 reads an empty `<location/>` as a source with no dimensions
    // where the older reader refused the file; the style still has no place.
    if !ds.axes.is_empty() && ds.sources.iter().any(|s| s.location.is_empty()) {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        if let Some((style, axis, default)) = placeless_style(&text) {
            return Err(placeless_error(path, &style, &axis, &default));
        }
    }
    Ok(ds)
}

/// The error for a style whose source holds an empty `<location/>`, with the
/// edit that fixes it.
fn placeless_error(path: &Path, style: &str, axis: &str, default: &str) -> Error {
    Error::new(
        ErrorCode::Format,
        format!(
            "the designspace gives the style {style} no place on its axes (an empty `<location/>`), so it cannot be read"
        ),
    )
    .with_hint(format!(
        "Open {} in a text editor and replace that `<location/>` with `<location><dimension name=\"{axis}\" xvalue=\"{default}\"/></location>`; then `loveletter font remove-style {style}` and `loveletter font add-style {style}`, which gives every new style a place of its own.",
        path.display()
    ))
    .with_detail("path", path.display().to_string())
}

/// The style whose source or instance holds an empty `<location/>`, with
/// the designspace's first axis and its default, which together fix it.
fn placeless_style(text: &str) -> Option<(String, String, String)> {
    let at = text
        .find("<location/>")
        .or_else(|| text.find("<location />"))?;
    let before = &text[..at];
    let element = before.rfind("<source").max(before.rfind("<instance"))?;
    let attribute = |tag: &str, name: &str| -> Option<String> {
        let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
        let end = tag[start..].find('"')?;
        Some(tag[start..start + end].to_owned())
    };
    let style = attribute(&before[element..], "stylename")
        .or_else(|| attribute(&before[element..], "filename"))
        .unwrap_or_else(|| "?".into());
    let axis_at = text.find("<axis ")?;
    let axis_tag_text = &text[axis_at..axis_at + text[axis_at..].find('>')?];
    Some((
        style,
        attribute(axis_tag_text, "name")?,
        attribute(axis_tag_text, "default")?,
    ))
}

pub(crate) fn no_style(name: &str, known: &[String]) -> Error {
    Error::new(
        ErrorCode::NotFound,
        format!("the family has no style called `{name}`"),
    )
    .with_hint(format!(
        "Its styles are: {}. Run `font styles` to list them.",
        known.join(", ")
    ))
    .with_detail("style", name)
}

/// The four styles that link as one family in every app (the RIBBI set):
/// what a style name maps to, or `None` for any other style, which gets its
/// own style-link family.
fn style_map(style: &str) -> Option<norad::fontinfo::StyleMapStyle> {
    use norad::fontinfo::StyleMapStyle;
    match style.to_ascii_lowercase().as_str() {
        "regular" => Some(StyleMapStyle::Regular),
        "bold" => Some(StyleMapStyle::Bold),
        "italic" => Some(StyleMapStyle::Italic),
        "bold italic" | "bolditalic" => Some(StyleMapStyle::BoldItalic),
        _ => None,
    }
}

/// Write the family's named instances: one per style, at the style's own
/// place, named and style-linked as the style's UFO is, so other tools
/// (fontmake, a type designer's editor) see Regular, Bold, Italic and Bold
/// Italic by name. Rebuilt from the sources whenever the styles change, so
/// the two lists never drift.
pub(crate) fn sync_instances(ds: &mut DesignSpaceDocument) {
    let axes: Vec<(String, f64)> = ds
        .axes
        .iter()
        .map(|a| (a.name.clone(), a.default))
        .collect();
    ds.instances = ds
        .sources
        .iter()
        .map(|source| {
            let family = source.familyname.clone().unwrap_or_default();
            let style = source_style(source);
            let (map_family, map_style) = match style_map(&style) {
                Some(map) => (family.clone(), map),
                None => (
                    format!("{family} {style}"),
                    norad::fontinfo::StyleMapStyle::Regular,
                ),
            };
            let map_style = match map_style {
                norad::fontinfo::StyleMapStyle::Regular => "regular",
                norad::fontinfo::StyleMapStyle::Bold => "bold",
                norad::fontinfo::StyleMapStyle::Italic => "italic",
                norad::fontinfo::StyleMapStyle::BoldItalic => "bold italic",
            };
            // Every axis gets a value: the source's, else the axis default.
            let location = axes
                .iter()
                .map(|(axis, default)| Dimension {
                    name: axis.clone(),
                    xvalue: Some(
                        source
                            .location
                            .iter()
                            .find(|d| &d.name == axis)
                            .and_then(|d| d.xvalue)
                            .unwrap_or(*default),
                    ),
                    ..Default::default()
                })
                .collect();
            norad::designspace::Instance {
                familyname: Some(family.clone()),
                stylename: Some(style.clone()),
                name: Some(format!("{family} {style}")),
                postscriptfontname: Some(format!("{}-{}", file_safe(&family), file_safe(&style))),
                stylemapfamilyname: Some(map_family),
                stylemapstylename: Some(map_style.to_owned()),
                location,
                ..Default::default()
            }
        })
        .collect();
}

impl UfoStore {
    /// Keep the designspace telling the truth about this source: a family
    /// renamed in the font is renamed in its source entry, and in the named
    /// instances made from the sources. Written only when the name differs,
    /// so an ordinary save leaves the designspace file alone, and an undo of
    /// the rename writes the old name back the same way.
    fn sync_family_name(&self, font: &Font) -> Result<()> {
        let Some(path) = self.designspace.as_ref().filter(|p| p.exists()) else {
            return Ok(());
        };
        let mut ds = load_designspace(path)?;
        let dir = folder_of(path);
        let own = |filename: &str| {
            let there = dir.join(filename);
            there == self.ufo
                || matches!(
                    (there.canonicalize(), self.ufo.canonicalize()),
                    (Ok(a), Ok(b)) if a == b
                )
        };
        let Some(source) = ds.sources.iter_mut().find(|s| own(&s.filename)) else {
            return Ok(());
        };
        let family = font.info.family.as_str();
        if source.familyname.as_deref() == Some(family) {
            return Ok(());
        }
        let style = source_style(source);
        source.familyname = Some(family.to_owned());
        if source.name.is_some() {
            source.name = Some(format!("{family} {style}"));
        }
        if !ds.instances.is_empty() {
            sync_instances(&mut ds);
        }
        ds.save(path)
            .map_err(|e| Error::new(ErrorCode::Io, format!("cannot write designspace: {e}")))
    }
}

pub(crate) fn file_safe(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

fn format_err(e: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Format, e.to_string())
}

fn name(s: &str) -> Result<Name> {
    Name::new(s).map_err(|e| {
        Error::new(
            ErrorCode::Validation,
            format!("`{s}` is not a valid UFO name: {e}"),
        )
    })
}

fn lib_get<T: for<'de> Deserialize<'de> + Default>(lib: &Plist, key: &str) -> Result<T> {
    match lib.get(key) {
        Some(v) => plist::from_value(v).map_err(|e| lib_value_error(key, &e)),
        None => Ok(T::default()),
    }
}

/// A lib value that cannot be read back into this build's structs. An
/// unknown field means the font was written by a newer build, which knew a
/// field this one does not; that is a version skew, named as such. Any other
/// serde error is the value itself being wrong (a corrupt font), and it is
/// reported as it is rather than blamed on the build.
fn lib_value_error(key: &str, e: &plist::Error) -> Error {
    let text = e.to_string();
    // A field or a variant this build does not know (`unknown field
    // `repeat_only``, `unknown variant `join``): either means a newer
    // build wrote the font. The history is read the same way (see
    // `loveletter_font::Session`), so every place where a skew can appear
    // reports the same thing.
    match loveletter_font::unknown_member(&text) {
        Some(member) => Error::new(
            ErrorCode::NewerFormat,
            format!(
                "the font was likely written by a newer Loveletter: this build does not know the member `{member}` in {key}"
            ),
        )
        .with_hint(loveletter_font::NEWER_FORMAT_HINT)
        .with_detail("serde", text),
        None => Error::new(ErrorCode::Format, format!("lib key {key} is not valid: {text}")),
    }
}

fn lib_set<T: Serialize>(lib: &mut Plist, key: &str, value: &T) -> Result<()> {
    let v = plist::to_value(value).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    lib.insert(key.to_owned(), v);
    Ok(())
}

/// A glyph as its `.glif` holds it, in the stored form (see
/// [`FontStore::load`]), and whether its whole list of components is in its
/// lib.
fn glyph_from_file(g: &norad::Glyph) -> Result<(Glyph, bool)> {
    let glyph_lib: GlyphLib = lib_get(&g.lib, GLYPH_LIB_KEY).map_err(|e| {
        // Name the glyph, but keep the underlying error whole: its
        // message already reports version skew for an unknown field, and
        // corruption for anything else, with the fitting next step.
        let mut err = Error::new(e.code, format!("glyph `{}`: {}", g.name(), e.message));
        err.hint = e.hint;
        err.details = e.details;
        err
    })?;
    let mut glyph = Glyph::new(g.name().as_str(), g.codepoints.iter().collect(), g.width);
    glyph.status = glyph_lib.status;
    glyph.strokes = glyph_lib.strokes;
    glyph.pen = glyph_lib.pen;
    glyph.pen_scale = glyph_lib.pen_scale;
    glyph.pen_scale_at_most = glyph_lib.pen_scale_at_most;
    glyph.apex = glyph_lib.apex;
    glyph.baked = glyph_lib.baked;
    glyph.ligature_of = glyph_lib.ligature_of;
    glyph.ligature_kind = glyph_lib.ligature_kind;
    glyph.run_piece = glyph_lib.run_piece;
    glyph.terminal_symbol = glyph_lib.terminal_symbol;
    glyph.composed = glyph_lib.composed;
    glyph.joins = glyph_lib.joins;
    glyph.join_form_by_hand = glyph_lib.join_form_by_hand;
    glyph.joins_drawn_from = glyph_lib.joins_drawn_from;
    glyph.ligature_by_hand = glyph_lib.ligature_by_hand;
    glyph.structure = glyph_lib.structure;
    glyph.layout_engine = glyph_lib.layout_engine;
    glyph.position_form = glyph_lib.position_form;
    glyph.shaping = glyph_lib.shaping;
    glyph.reordering = glyph_lib.reordering;
    glyph.layers = glyph_lib.layers;
    glyph.background = glyph_lib.background;
    glyph.foreground = glyph_lib.foreground;
    glyph.shapes = glyph_lib.shapes;
    glyph.alternate = glyph_lib.alternate;
    if let Some(stored) = glyph_lib.outline_overrides {
        glyph.overrides = overrides_from(g.name().as_str(), stored)?;
    }
    glyph.outline = g
        .contours
        .iter()
        .map(contour_to_svg)
        .collect::<Result<Vec<Contour>>>()?;
    // A contour with no points (another tool's) draws nothing and is
    // not kept: the stored form has none.
    glyph.outline.retain(|c| !c.path.is_empty());
    glyph.anchors = g
        .anchors
        .iter()
        // A place read off the ink is the build's, not the glyph's.
        .filter(|a| {
            !a.identifier().is_some_and(|i| {
                i.as_str()
                    .starts_with(loveletter_font::mark_seating::DERIVED_ANCHOR)
            })
        })
        .map(|a| Anchor {
            name: a.name.as_ref().map(|n| n.to_string()).unwrap_or_default(),
            x: a.x,
            y: a.y,
        })
        .collect();
    let mut listed = false;
    glyph.components = match glyph_lib.components {
        Some(all) => {
            listed = true;
            all
        }
        None => g
            .components
            .iter()
            .map(|c| {
                let t = c.transform;
                Component {
                    base: c.base.to_string(),
                    transform: [
                        t.x_scale, t.xy_scale, t.yx_scale, t.y_scale, t.x_offset, t.y_offset,
                    ],
                }
            })
            .collect(),
    };
    Ok((glyph, listed))
}

/// The kerning and groups as the package holds them, into `font`. A variant
/// is kerned as its glyph: the pairs that the build wrote for it belong to
/// its glyph.
fn take_kerning(font: &mut Font, ufo: &norad::Font) {
    for (left, row) in &ufo.kerning {
        for (right, v) in row {
            font.kerning
                .entry(left.to_string())
                .or_default()
                .insert(right.to_string(), *v);
        }
    }
    for (g, members) in &ufo.groups {
        font.groups.insert(
            g.to_string(),
            members.iter().map(|m| m.to_string()).collect(),
        );
    }
    loveletter_font::natural_variation::strip_variant_kerning(font);
}

/// The files of a package that the loader reads besides the glyphs. A
/// session notices when one of them moves, file by file (see
/// [`FontStore::file_stamps`]).
const READ_FILES: [&str; 5] = [
    "fontinfo.plist",
    "lib.plist",
    "groups.plist",
    "kerning.plist",
    "layercontents.plist",
];

/// The glyphs read again from their files after another process's change
/// (see [`FontStore::load_changed`]): their names, and which of them list
/// their components whole in their lib.
#[derive(Default)]
struct ReadAgain {
    changed: std::collections::BTreeSet<String>,
    listed: std::collections::BTreeSet<String>,
}

impl ReadAgain {
    /// Read the glyph at `path` into `font` in place of the glyph of that
    /// name; `false` when the file holds a name that the font does not have
    /// (the glyph list changed, and the font is read whole).
    fn take(&mut self, font: &mut Font, path: &Path) -> Result<bool> {
        let g = norad::Glyph::load(path).map_err(|e| {
            Error::new(
                ErrorCode::Format,
                format!("cannot read {}: {e}", path.display()),
            )
        })?;
        let (glyph, lists_components) = glyph_from_file(&g)?;
        if !font.glyphs.contains_key(&glyph.name) {
            return Ok(false);
        }
        if lists_components {
            self.listed.insert(glyph.name.clone());
        }
        self.changed.insert(glyph.name.clone());
        font.glyphs.insert(glyph.name.clone(), glyph);
        Ok(true)
    }
}

/// Each glyph's file, by the glyph's name, as the layer's index lists them.
fn glyph_files(glyphs_dir: &Path) -> Result<std::collections::BTreeMap<String, String>> {
    let path = glyphs_dir.join("contents.plist");
    plist::from_file(&path).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("cannot read {}: {e}", path.display()),
        )
    })
}

/// Every glyph of the layer in `glyphs_dir`, as the font holds it, and
/// whether its lib lists all its components; in the order of the layer's
/// index. Each file is read and turned into the font's glyph on its own, side
/// by side, and its parsed form is dropped right away. Reading the whole
/// layer in norad's form first held about a gigabyte more than the font
/// itself for a style of 27,000 glyphs, and a change carried to three styles
/// held that three times at once.
///
/// A glyph whose file is as the packed copy recorded it comes from the pack
/// at `pack` (see `glyph_pack`); every other file is read, and its record
/// is added to the pack.
fn read_glyph_files(glyphs_dir: &Path, pack: &Path) -> Result<Vec<Result<(Glyph, bool)>>> {
    use crate::glyph_pack::{self, FileStamp, Record, ToWrite};
    use rayon::prelude::*;
    let files: Vec<(String, String)> = glyph_files(glyphs_dir)?.into_iter().collect();
    let (mut packed, lines) =
        loveletter_font::timing::timed("open: read the glyph pack", || glyph_pack::read(pack))
            .map_or(
                (std::collections::HashMap::new(), None),
                |(records, lines)| (records, Some(lines)),
            );
    // Each file with its packed record, moved out of the pack's map.
    let work: Vec<(String, String, Option<Record>)> = files
        .into_iter()
        .map(|(name, file)| {
            let record = packed.remove(&file);
            (name, file, record)
        })
        .collect();
    drop(packed);
    // Each glyph, its file and the file's stamp, and whether the file was read.
    type Read = (Result<(Glyph, bool)>, String, Option<FileStamp>, bool);
    let read: Vec<Read> = loveletter_font::timing::timed_sized(
        "open: read the glyph files",
        || {
            work.into_par_iter()
                .map(|(name, file, record)| {
                    let path = glyphs_dir.join(&file);
                    let stamp = glyph_pack::stamp_of(&path);
                    if let (Some(stamp), Some(record)) = (stamp, record)
                        && record.stamp == stamp
                    {
                        let mut glyph = record.glyph;
                        // The layer's index names the glyph, whatever its file says.
                        glyph.name.clone_from(&name);
                        return (
                            Ok((glyph, record.lists_components)),
                            file,
                            Some(stamp),
                            false,
                        );
                    }
                    let read = norad::Glyph::load(&path)
                        .map_err(|e| {
                            Error::new(
                                ErrorCode::Format,
                                format!("cannot read {}: {e}", path.display()),
                            )
                        })
                        .and_then(|g| glyph_from_file(&g))
                        .map(|(mut glyph, lists_components)| {
                            glyph.name.clone_from(&name);
                            (glyph, lists_components)
                        });
                    (read, file, stamp, true)
                })
                .collect()
        },
        |read: &Vec<Read>| {
            let from_files = read.iter().filter(|r| r.3).count();
            format!(
                "{} glyphs, {from_files} of them from their files",
                read.len()
            )
        },
    );
    // The pack takes what was read from the files: as an addition, or written
    // anew when it is missing or has grown past twice the glyphs it holds.
    let whole = lines.is_none_or(|lines| lines > 2 * read.len() + 64);
    // Only a session's open keeps the pack: a font read to compare with is
    // left as it was.
    let keep = loveletter_font::session::opening_to_work();
    loveletter_font::timing::timed("open: keep the glyph pack", || {
        if !keep {
            return;
        }
        let records: Vec<ToWrite<'_>> = read
            .iter()
            .filter(|(_, _, _, from_file)| whole || *from_file)
            .filter_map(|(glyph, file, stamp, _)| match (glyph, stamp) {
                (Ok((glyph, lists_components)), Some(stamp)) => Some(ToWrite {
                    file,
                    stamp: *stamp,
                    glyph,
                    lists_components: *lists_components,
                }),
                _ => None,
            })
            .collect();
        if whole {
            glyph_pack::write_whole(pack, &records);
        } else {
            glyph_pack::append(pack, &records);
        }
    });
    Ok(read.into_iter().map(|(glyph, ..)| glyph).collect())
}

impl FontStore for UfoStore {
    fn root(&self) -> &Path {
        &self.root
    }

    fn stamp_paths(&self) -> Vec<PathBuf> {
        // A save writes only the files that changed, each renamed into
        // place, so the package folder and its glyph folder move on every
        // change (see `package`); the three files move on a change to the
        // font's info, its lib, or which glyphs it has.
        vec![
            self.ufo.clone(),
            self.ufo.join("glyphs"),
            self.ufo.join("fontinfo.plist"),
            self.ufo.join("lib.plist"),
            self.ufo.join("glyphs").join("contents.plist"),
        ]
    }

    fn file_stamps(&self) -> Result<FileStamps> {
        let mut stamps = std::collections::BTreeMap::new();
        let mut stamp = |path: PathBuf, meta: std::io::Result<std::fs::Metadata>| {
            if let Ok(meta) = meta
                && let Ok(modified) = meta.modified()
            {
                #[cfg(unix)]
                let ino = {
                    use std::os::unix::fs::MetadataExt;
                    meta.ino()
                };
                #[cfg(not(unix))]
                let ino = 0;
                stamps.insert(path, (modified, meta.len(), ino));
            }
        };
        for name in READ_FILES {
            let path = self.ufo.join(name);
            stamp(path.clone(), std::fs::metadata(&path));
        }
        let glyphs = self.ufo.join("glyphs");
        let contents = glyphs.join("contents.plist");
        stamp(contents.clone(), std::fs::metadata(&contents));
        if let Ok(entries) = std::fs::read_dir(&glyphs) {
            // Skip the file that a save is writing beside its old version
            // (renamed into place in a moment), and a Finder's file: neither
            // belongs to the font.
            for entry in entries
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            {
                stamp(entry.path(), entry.metadata());
            }
        }
        Ok(FileStamps(stamps))
    }

    /// The glyphs whose files moved are read again, together with every
    /// glyph drawn on one of them. (Such a glyph's file holds its own
    /// contours, and its drawing in memory held the old part.) Their drawings
    /// are restored as a whole read restores them. A moved kerning or groups
    /// file is read again whole. A glyph that was added or removed, or a
    /// moved font info or lib, means a whole read.
    fn load_changed(
        &self,
        font: &Font,
        before: &FileStamps,
        after: &FileStamps,
    ) -> Result<Option<Font>> {
        let glyphs_dir = self.ufo.join("glyphs");
        let mut moved_glyphs: Vec<&PathBuf> = Vec::new();
        let mut kerning = false;
        for path in before.0.keys().chain(after.0.keys()) {
            if before.0.get(path) == after.0.get(path) {
                continue;
            }
            let in_glyphs = path.parent() == Some(glyphs_dir.as_path());
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if in_glyphs && name.ends_with(".glif") {
                if !(before.0.contains_key(path) && after.0.contains_key(path)) {
                    return Ok(None);
                }
                moved_glyphs.push(path);
            } else if !in_glyphs && (name == "kerning.plist" || name == "groups.plist") {
                kerning = true;
            } else {
                return Ok(None);
            }
        }
        moved_glyphs.sort();
        moved_glyphs.dedup();
        let mut font = font.clone();
        if !moved_glyphs.is_empty() {
            let mut read = ReadAgain::default();
            for path in moved_glyphs {
                if !read.take(&mut font, path)? {
                    return Ok(None);
                }
            }
            let placed_on = loveletter_font::component_outlines::placed_on(&font, &read.changed);
            if !placed_on.is_empty() {
                let files = glyph_files(&glyphs_dir)?;
                for name in &placed_on {
                    let Some(file) = files.get(name) else {
                        return Ok(None);
                    };
                    if !read.take(&mut font, &glyphs_dir.join(file))? {
                        return Ok(None);
                    }
                }
            }
            let ReadAgain { changed, listed } = read;
            let drawn_anew: std::collections::BTreeSet<String> = changed
                .iter()
                .filter(|n| {
                    !listed.contains(*n)
                        && font
                            .glyphs
                            .get(*n)
                            .is_some_and(|g| loveletter_font::parts::draws_any_skeleton(&font, g))
                })
                .cloned()
                .collect();
            loveletter_font::component_outlines::restore_component_contours_of(
                &mut font,
                &changed,
                &drawn_anew,
            );
        }
        if kerning {
            let request = norad::DataRequest::none().kerning(true).groups(true);
            let ufo = norad::Font::load_requested_data(&self.ufo, request).map_err(format_err)?;
            font.kerning.clear();
            font.groups.clear();
            take_kerning(&mut font, &ufo);
        }
        Ok(Some(font))
    }

    fn outlines_predate_curves(&self) -> bool {
        // Only the font's own lib is read: the flag is there, and the
        // whole package was just read by `load`.
        let Ok(lib) = plist::Value::from_file(self.ufo.join("lib.plist")) else {
            return false;
        };
        let font_lib = lib
            .as_dictionary()
            .and_then(|lib| lib.get(FONT_LIB_KEY))
            .and_then(plist::Value::as_dictionary);
        // A package without loveletter's lib is not a loveletter font yet.
        font_lib.is_some_and(|font_lib| {
            !font_lib
                .get("outlines_as_curves")
                .and_then(plist::Value::as_boolean)
                .unwrap_or(false)
        })
    }

    fn load(&self) -> Result<Font> {
        use loveletter_font::timing::timed;
        // The package's info, lib, kerning and groups come from norad. The
        // glyphs are read further down, one file at a time.
        let request = norad::DataRequest::none()
            .lib(true)
            .kerning(true)
            .groups(true);
        let ufo = timed("open: read the package's info, lib and kerning", || {
            norad::Font::load_requested_data(&self.ufo, request)
        })
        .map_err(|e| {
            Error::new(
                ErrorCode::Format,
                format!("cannot read {}: {e}", self.ufo.display()),
            )
        })?;
        let written: u32 = lib_get(&ufo.lib, FORMAT_KEY)?;
        if written > FORMAT_VERSION {
            return Err(Error::new(
                ErrorCode::NewerFormat,
                format!(
                    "this font was saved by a newer Loveletter (format {written}); this one reads format {FORMAT_VERSION}"
                ),
            )
            .with_hint("Update Loveletter, then open the font again."));
        }
        let info = &ufo.font_info;
        let metrics = Metrics {
            upm: info.units_per_em.map(|u| u.as_f64() as u16).unwrap_or(1000),
            ascender: info.ascender.unwrap_or(750.0),
            descender: info.descender.unwrap_or(-250.0),
            x_height: info.x_height.unwrap_or(500.0),
            cap_height: info.cap_height.unwrap_or(700.0),
            italic_angle: info.italic_angle.unwrap_or(0.0),
        };
        let font_lib: FontLib = lib_get(&ufo.lib, FONT_LIB_KEY)?;
        let mut font = Font::new(
            info.family_name
                .clone()
                .unwrap_or_else(|| "Untitled".into()),
            info.style_name.clone().unwrap_or_else(|| "Regular".into()),
            metrics,
        );
        font.info.copyright = info.copyright.clone();
        font.info.license = info.open_type_name_license.clone();
        font.info.license_url = info.open_type_name_license_url.clone();
        font.info.designer = info.open_type_name_designer.clone();
        font.info.designer_url = info.open_type_name_designer_url.clone();
        font.info.manufacturer = info.open_type_name_manufacturer.clone();
        font.info.manufacturer_url = info.open_type_name_manufacturer_url.clone();
        font.info.version = match (info.version_major, info.version_minor) {
            (Some(major), Some(minor)) => Some(format!("{major}.{minor:03}")),
            (Some(major), None) => Some(format!("{major}.000")),
            _ => None,
        };
        font.style = font_lib.style;
        font.script_styles = font_lib.script_styles;
        font.classification = font_lib.classification;
        font.brief = font_lib.brief;
        // Empty means the font was started without a template; keep it so.
        font.template = font_lib.template;
        font.monospace = font_lib.monospace;
        font.target = font_lib.target;
        font.axes = font_lib.axes;
        font.masters = font_lib.masters;
        font.hand_kerning = font_lib.hand_kerning;
        font.kern_marks = font_lib.kern_marks;
        font.voice = font_lib.voice;
        font.auto_kerning = font_lib.auto_kerning;
        font.spacing = font_lib.spacing;
        let auto_kerning_decided = font_lib.auto_kerning_decided;
        let own_pens_chosen = font_lib.own_pens_chosen;
        font.notes = font_lib.notes;
        font.join_style = font_lib.join_style;
        font.join_alternates = font_lib.join_alternates;
        font.join_engine = font_lib.join_engine;
        font.draw_engine = font_lib.draw_engine;
        font.join_marks = font_lib.join_marks;
        font.join_weights = font_lib.join_weights;
        font.reference_marks = font_lib.reference_marks;
        font.exit_reaches = font_lib.exit_reaches;
        font.natural_variation = font_lib.natural_variation;
        font.feature_names = font_lib.feature_names;
        font.vertical = font_lib.vertical;
        font.frequency_list = font_lib.frequency_list;
        font.proportional = font_lib.proportional;
        font.vertical_kerning = font_lib.vertical_kerning;
        font.vertical_hand_kerning = font_lib.vertical_hand_kerning;
        font.sample_phrases = font_lib.sample_phrases;
        font.weight_policy = font_lib.weight_policy;

        let order: Vec<String> = lib_get(&ufo.lib, GLYPH_ORDER_KEY)?;
        // Glyphs whose whole list of components is in their lib.
        let mut listed = std::collections::BTreeSet::new();
        let pack = self
            .root
            .join(loveletter_font::session::HISTORY_DIR)
            .join(crate::glyph_pack::FILE);
        for read in read_glyph_files(&self.ufo.join("glyphs"), &pack)? {
            let (glyph, lists_components) = read?;
            if lists_components {
                listed.insert(glyph.name.clone());
            }
            font.glyphs.insert(glyph.name.clone(), glyph);
        }
        let mut seen = std::collections::BTreeSet::new();
        for n in order.into_iter().filter(|n| font.glyphs.contains_key(n)) {
            if seen.insert(n.clone()) {
                font.glyph_order.push(n);
            }
        }
        for n in font.glyphs.keys() {
            if seen.insert(n.clone()) {
                font.glyph_order.push(n.clone());
            }
        }
        take_kerning(&mut font, &ufo);
        // A font saved before kerning could follow its shapes. It follows
        // when it holds a pair that nobody set by hand, because back then an
        // edit kerned such a font again. That holds once `kern auto` has
        // kerned it with this build's measure. Its table was made before the
        // measure had versions, so until then it waits as it is.
        if !auto_kerning_decided && holds_automatic_pairs(&font) {
            font.auto_kerning = Some(loveletter_font::model::AutoKerning::default());
        }
        // A `.glif` keeps a glyph's own contours beside its component
        // references; in memory the glyph holds its whole drawing. A glyph
        // saved before parts were drawn from their skeleton holds a squeezed
        // part as a reference, so it is drawn again.
        let drawn_anew: std::collections::BTreeSet<String> = font
            .glyphs
            .values()
            .filter(|g| {
                !listed.contains(&g.name) && loveletter_font::parts::draws_any_skeleton(&font, g)
            })
            .map(|g| g.name.clone())
            .collect();
        timed("open: draw the parts into the glyphs built on them", || {
            loveletter_font::component_outlines::restore_component_contours(&mut font, &drawn_anew)
        });
        // A font saved while a skeleton edit froze a copy of the style's pen
        // on the glyph: such a copy is read as following the style's pen.
        // Since then, a glyph's own pen is a person's choice and stays one.
        if !own_pens_chosen {
            font.follow_copied_pens();
        }
        Ok(font)
    }

    fn save(&self, font: &Font) -> Result<()> {
        self.save_as(font, true, None)
    }

    /// The glyph files that `after` moves are the files of the glyphs that
    /// differ from `before`, and of every glyph drawn on one of them. (Such a
    /// file holds the glyph's own contours, told apart by its parts'
    /// drawings.) Only those files are made and compared, the mirror of
    /// [`FontStore::load_changed`]. The font's own files are made whole as
    /// always, except for the two that are read off every glyph. The win box
    /// follows from the box that the files hold and the moved glyphs' ink
    /// (see [`win_box_moved`]). The feature code is kept as the files hold it
    /// when nothing that it is made from moved (see [`feature_code_moved`]).
    /// When something that every glyph's file depends on moved (see
    /// [`glyphs_moved`]), the package is written whole.
    fn save_changed(&self, before: &Font, after: &Font) -> Result<()> {
        let moved = loveletter_font::timing::timed_sized(
            "save: tell the glyphs the change moved",
            || glyphs_moved(before, after),
            |m| {
                m.as_ref()
                    .map_or("every glyph".to_owned(), |m| format!("{} glyphs", m.len()))
            },
        );
        let change = moved.map(|moved| Change {
            before,
            moved,
            ink: None,
        });
        self.save_as(after, true, change.as_ref())
    }

    /// Read the ink places off the moved glyphs' files, and set them side by
    /// side with what this build reads off `before` (see
    /// [`loveletter_font::mark_seating::derived_anchors`]). Only the glyphs
    /// whose files differ are kept.
    fn ink_places_as_written(&self, before: &Font, after: &Font) -> Result<InkPlaces> {
        use rayon::prelude::*;
        let groups = loveletter_font::mark_seating::accent_groups(before);
        let glyphs_dir = self.ufo.join("glyphs");
        if groups.is_empty() || !glyphs_dir.is_dir() {
            return Ok(InkPlaces::new());
        }
        let names: Vec<String> = match glyphs_moved(before, after) {
            Some(moved) => moved.into_iter().collect(),
            None => before.glyphs.keys().cloned().collect(),
        };
        let files = glyph_files(&glyphs_dir)?;
        Ok(names
            .par_iter()
            .filter_map(|name| {
                let glyph = before.glyphs.get(name)?;
                let text = std::fs::read_to_string(glyphs_dir.join(files.get(name)?)).ok()?;
                let written = ink_places_in(&text);
                let drawn: Vec<_> =
                    loveletter_font::mark_seating::derived_anchors(before, glyph, &groups)
                        .ok()?
                        .into_iter()
                        .map(|mut a| {
                            // As the save writes them: whole, never `-0`.
                            a.x = unsigned_zero(a.x.round());
                            a.y = unsigned_zero(a.y.round());
                            a
                        })
                        .collect();
                (!same_places(&written, &drawn)).then(|| (name.clone(), written))
            })
            .collect())
    }

    fn save_changed_keeping_ink(&self, before: &Font, after: &Font, ink: &InkPlaces) -> Result<()> {
        if ink.is_empty() {
            return self.save_changed(before, after);
        }
        let moved = glyphs_moved(before, after);
        let change = moved.map(|moved| Change {
            before,
            moved,
            ink: Some(ink),
        });
        self.save_as(after, true, change.as_ref())
    }

    fn save_owing_curves(&self, font: &Font) -> Result<()> {
        self.save_as(font, false, None)
    }

    fn change_family(&self, op: &loveletter_font::Op) -> Result<()> {
        crate::style_changes::change_family(self, op)
    }
}

/// The glyphs whose files `after` moves from what `before`'s files hold:
/// each glyph that differs, and every glyph drawn on one of them. (Such a
/// file keeps its own contours, told apart from its parts' contours by
/// their drawings.) `None` when something that every glyph's file depends
/// on moved, so every file may differ. That is the metrics with which its
/// derived anchors are placed, the column down which every glyph advances,
/// the pens with which its parts are drawn, or which accents the letters
/// take.
fn glyphs_moved(before: &Font, after: &Font) -> Option<std::collections::BTreeSet<String>> {
    if before.metrics != after.metrics
        || before.vertical != after.vertical
        || before.style != after.style
        || before.script_styles != after.script_styles
        || before.masters != after.masters
        || loveletter_font::mark_seating::accent_groups(before)
            != loveletter_font::mark_seating::accent_groups(after)
    {
        return None;
    }
    let mut moved: std::collections::BTreeSet<String> = after
        .glyphs
        .iter()
        .filter(|(name, glyph)| before.glyphs.get(*name) != Some(glyph))
        .map(|(name, _)| name.clone())
        .collect();
    moved.extend(
        before
            .glyphs
            .keys()
            .filter(|name| !after.glyphs.contains_key(*name))
            .cloned(),
    );
    let on = loveletter_font::component_outlines::placed_on(after, &moved);
    moved.extend(on);
    Some(moved)
}

/// The input of a save that writes only what a change moved: the font as
/// the files hold it, and the glyphs whose files the change moves.
struct Change<'a> {
    before: &'a Font,
    moved: std::collections::BTreeSet<String>,
    /// Places read off the ink to write as they are, not read again (see
    /// [`FontStore::save_changed_keeping_ink`]).
    ink: Option<&'a InkPlaces>,
}

/// Places read off the ink, by glyph.
type InkPlaces = std::collections::BTreeMap<String, Vec<loveletter_font::model::Anchor>>;

/// The places read off the ink that a `.glif`'s text holds (its anchors
/// marked [`loveletter_font::mark_seating::DERIVED_ANCHOR`]), in its order,
/// each number as written (a `-0` stays `-0`). They are read off the text,
/// not parsed as a glyph, because only the anchors are needed, from
/// thousands of files.
fn ink_places_in(glif: &str) -> Vec<loveletter_font::model::Anchor> {
    let attr = |el: &str, name: &str| -> Option<String> {
        let key = format!(" {name}=\"");
        let at = el.find(&key)? + key.len();
        let end = at + el[at..].find('"')?;
        Some(el[at..end].to_owned())
    };
    let mut out = Vec::new();
    let mut rest = glif;
    while let Some(at) = rest.find("<anchor ") {
        let el = &rest[at..];
        let end = el.find('>').map_or(el.len(), |e| e + 1);
        let el = &el[..end];
        rest = &rest[at + end..];
        let derived = attr(el, "identifier")
            .is_some_and(|i| i.starts_with(loveletter_font::mark_seating::DERIVED_ANCHOR));
        if !derived {
            continue;
        }
        let number = |n: &str| {
            attr(el, n)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        out.push(loveletter_font::model::Anchor {
            name: attr(el, "name")
                .map(|n| unescape_xml(&n))
                .unwrap_or_default(),
            x: number("x"),
            y: number("y"),
        });
    }
    out
}

/// An XML attribute's text with its escapes resolved.
fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Whether two lists of places are the same to the bit (a `-0` is not a
/// `0`: the file shows which).
fn same_places(a: &[loveletter_font::model::Anchor], b: &[loveletter_font::model::Anchor]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.name == b.name && a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
        })
}

/// The feature code that a save writes: the code that the files hold, when
/// nothing that it is made from moved, or the code being made alongside the
/// save.
enum Features<'scope> {
    AsTheFilesHoldIt,
    Making(std::thread::ScopedJoinHandle<'scope, String>),
}

/// Whether the feature code that `after` implies may differ from `before`'s,
/// with `moved` being the glyphs that differ (see [`glyphs_moved`]). `false`
/// only when every input that [`features_from`] reads is as it was, so the
/// code that the files hold is still the code.
///
/// What the code is never made from is ignored: kerning, classes, and the
/// marks and notes kept beside them (the compiler reads kerning from the
/// package's own fields). So are a glyph's status, colour layers and the
/// records that its hand edits keep. A glyph's strokes, pen and outline are
/// ignored too, except where the code reads them:
/// - in a font that joins or varies its letters, the strokes and pen,
///   through what the code reads of them: the heights of a joining letter's
///   ends (see `cursive::drawn_ends_read`), and whether a letter varies
///   (only a letter drawn from strokes does);
/// - in a font that picks a vowel sign's reach by the stem that it lands on,
///   the strokes and outlines whole, and the anchors whole too (where a sign
///   lands).
///
/// Anywhere else, anchors are read for their names and, for the plugs, the
/// band that each one is in (`cursive::anchors_read`). So a form drawn again
/// with its exit slightly further along keeps the code. A glyph added or
/// removed, and anything else of the font's own, moves the code.
fn feature_code_moved(
    before: &Font,
    after: &Font,
    moved: &std::collections::BTreeSet<String>,
) -> bool {
    // Every field is named, so a field that the font gains is considered
    // here first.
    fn font_view(font: &Font) -> impl PartialEq + '_ {
        let Font {
            info,
            metrics,
            style,
            script_styles,
            classification,
            brief,
            template,
            monospace,
            target,
            frequency_list,
            axes,
            masters,
            glyph_order,
            glyphs: _,
            kerning: _,
            hand_kerning: _,
            kern_marks: _,
            voice: _,
            auto_kerning: _,
            spacing: _,
            groups: _,
            notes: _,
            join_style,
            join_alternates,
            join_engine,
            draw_engine: _,
            join_marks: _,
            join_weights: _,
            reference_marks: _,
            exit_reaches,
            natural_variation,
            feature_names,
            vertical,
            proportional,
            vertical_kerning,
            vertical_hand_kerning,
            // Printed, never compiled.
            sample_phrases: _,
            // Read by the review, never compiled.
            weight_policy: _,
        } = font;
        (
            (info, metrics, style, script_styles, classification, brief),
            (template, monospace, target, frequency_list, axes, masters),
            (glyph_order, join_style, join_alternates, join_engine),
            (exit_reaches, natural_variation, feature_names, vertical),
            (proportional, vertical_kerning, vertical_hand_kerning),
        )
    }
    fn glyph_view(glyph: &Glyph, read: Drawings) -> impl PartialEq + '_ {
        let Glyph {
            name,
            unicodes,
            // Read only for a glyph set full width (see below).
            advance: _,
            status: _,
            strokes,
            pen,
            pen_scale,
            // Read only by `font even` and `font review`, never by the code.
            pen_scale_at_most: _,
            // Drawn into the outline, which the code reads when it reads
            // outlines.
            apex: _,
            outline,
            // Drawn into the outline too.
            overrides: _,
            baked,
            // Read through what the code reads of them (see below).
            anchors: _,
            ligature_of,
            ligature_kind,
            run_piece,
            terminal_symbol,
            composed,
            shaping,
            reordering,
            alternate,
            components,
            shapes,
            layers: _,
            background: _,
            foreground: _,
            joins,
            join_form_by_hand: _,
            joins_drawn_from: _,
            ligature_by_hand: _,
            structure,
            layout_engine: _,
            position_form,
        } = glyph;
        // The drawing whole only where the outlines are read too. The code
        // of a font that joins or varies reads it only through each letter's
        // ends and strokes (see `drawings_read_alike`).
        let drawing = read.outlines.then_some((strokes, pen, pen_scale, shapes));
        let outline = read.outlines.then_some(outline);
        // The glyphs that it is built on. Where they are placed is read only
        // through the drawing (placing a mark again does not change it).
        let bases: Vec<&String> = components.iter().map(|c| &c.base).collect();
        let components = read.outlines.then_some(components);
        (
            (name, unicodes, baked, ligature_of),
            (ligature_kind, run_piece, terminal_symbol, composed, shaping),
            (reordering, alternate, components, joins, structure),
            (position_form, drawing, outline, bases),
        )
    }
    /// Which parts of the glyphs' drawings the code reads.
    #[derive(Clone, Copy)]
    struct Drawings {
        /// The strokes, pens and shapes: the letters' ends set the heights
        /// by which joined forms are picked, and a letter varies only when it
        /// is drawn from strokes.
        drawn: bool,
        /// The outlines: a vowel sign's reach is picked by the stem that it
        /// lands on.
        outlines: bool,
    }
    if font_view(before) != font_view(after) {
        return true;
    }
    let reads = |font: &Font| {
        let outlines = !loveletter_font::indic_clusters::reach_feature_code(font).is_empty();
        Drawings {
            drawn: outlines
                || font.natural_variation.is_some()
                || loveletter_font::cursive::is_joined(font),
            outlines,
        }
    };
    let (was, now) = (reads(before), reads(after));
    let read = Drawings {
        drawn: was.drawn || now.drawn,
        outlines: was.outlines || now.outlines,
    };
    // What the joining and the varying code read off a drawing: the heights
    // at which a letter's ends enter and leave (and where its exit runs, in
    // a font whose join style is read off its letters), and whether a letter
    // varies. A letter's bowl redrawn with its ends where they were leaves
    // both unchanged, and the code with them.
    let drawings_read_alike = |was: &Glyph, now: &Glyph| {
        (was.strokes == now.strokes
            && was.pen == now.pen
            && was.pen_scale == now.pen_scale
            && was.shapes == now.shapes
            && was.components == now.components)
            || (loveletter_font::cursive::drawn_ends_read(before, was)
                == loveletter_font::cursive::drawn_ends_read(after, now)
                && loveletter_font::natural_variation::varies(before, was)
                    == loveletter_font::natural_variation::varies(after, now))
    };
    moved.iter().any(
        |name| match (before.glyphs.get(name), after.glyphs.get(name)) {
            (Some(was), Some(now)) => {
                glyph_view(was, read) != glyph_view(now, read)
                    // The advance halved for full-width punctuation (`halt`,
                    // `chws`), and where a vowel sign's reach is read; any
                    // other glyph's width matters only to the compiler.
                    // A ligature of a word ships on the grid once its
                    // advance is the cell.
                    || (was.advance != now.advance
                        && (read.outlines
                            || before.full_width(was)
                            || after.full_width(now)
                            || loveletter_font::code_ligatures::is_word_ligature(now)))
                    || (was.anchors != now.anchors
                        && (read.outlines
                            || loveletter_font::cursive::anchors_read(before, was)
                                != loveletter_font::cursive::anchors_read(after, now)))
                    || (read.drawn && !read.outlines && !drawings_read_alike(was, now))
            }
            _ => true,
        },
    )
}

impl UfoStore {
    /// Write the package: every glyph from the font, or, given a `change`,
    /// only the files of the glyphs it moved (the rest are as they are,
    /// and only their names go to the layer's index), with the win box and
    /// the feature code read off what moved (see [`FontStore::save_changed`]).
    /// `outlines_as_curves` tells whether its outlines are this build's
    /// curves or still an older build's lines.
    fn save_as(
        &self,
        font: &Font,
        outlines_as_curves: bool,
        change: Option<&Change<'_>>,
    ) -> Result<()> {
        // The feature code is read off the whole font, and nothing else the
        // save makes needs it until its file is written: when it is made
        // again, it is made alongside the rest of the save, not before it.
        std::thread::scope(|scope| {
            let features = match change {
                Some(c)
                    if self.ufo.exists()
                        && !loveletter_font::timing::timed(
                            "save: tell whether the feature code moved",
                            || feature_code_moved(c.before, font, &c.moved),
                        ) =>
                {
                    Features::AsTheFilesHoldIt
                }
                _ => Features::Making(scope.spawn(|| {
                    loveletter_font::timing::timed("save: feature code", || features_from(font))
                })),
            };
            self.save_with(font, outlines_as_curves, change, features)
        })
    }

    fn save_with(
        &self,
        font: &Font,
        outlines_as_curves: bool,
        change: Option<&Change<'_>>,
        features: Features<'_>,
    ) -> Result<()> {
        use loveletter_font::timing::timed;
        // (see `features_from` for the feature code written alongside)
        // The package is written whole, every glyph from the font. Of what
        // is there, only the font's info and lib (keys other tools keep
        // there, and the format the font was saved with), any layer besides
        // the glyphs, and the data and image stores are read: the glyphs
        // would be parsed only to be written over.
        let mut ufo = if self.ufo.exists() {
            let request = norad::DataRequest::none()
                .lib(true)
                .data(true)
                .images(true)
                .filter_layers(|_, path| path != Path::new("glyphs"));
            timed("save: read the package's info and lib", || {
                norad::Font::load_requested_data(&self.ufo, request).map_err(format_err)
            })?
        } else {
            norad::Font::new()
        };
        // A package that this writer does not fully cover goes to norad's
        // writer, which writes every glyph that it is given, so it is given
        // all of them. With no package there, there is nothing to keep.
        let change = change.filter(|_| self.ufo.exists() && crate::package::fits_in_place(&ufo));
        let moved = change.map(|c| &c.moved);
        let info = &mut ufo.font_info;
        // The box that the files hold, from the last save: read before it is
        // set.
        let win_on_disk = (
            info.open_type_os2_win_ascent,
            info.open_type_os2_win_descent,
        );
        info.family_name = Some(font.info.family.clone());
        info.style_name = Some(font.info.style_name.clone());
        info.copyright = font.info.copyright.clone();
        info.open_type_name_license = font.info.license.clone();
        info.open_type_name_license_url = font.info.license_url.clone();
        info.open_type_name_designer = font.info.designer.clone();
        info.open_type_name_designer_url = font.info.designer_url.clone();
        info.open_type_name_manufacturer = font.info.manufacturer.clone();
        info.open_type_name_manufacturer_url = font.info.manufacturer_url.clone();
        if let Some(version) = &font.info.version
            && let Some((major, minor)) = version.split_once('.')
            && let (Ok(major), Ok(minor)) = (major.parse::<i32>(), minor.parse::<u32>())
        {
            info.version_major = Some(major);
            info.version_minor = Some(minor);
        } else if font.info.version.is_none() {
            // A version that was cleared or undone leaves the file too.
            info.version_major = None;
            info.version_minor = None;
        }
        // Installable by default: an open font is for installing, not for
        // preview and print only (fsType 0).
        info.open_type_os2_type = Some(Vec::new());
        info.units_per_em = Some(
            norad::fontinfo::NonNegativeIntegerOrFloat::try_from(f64::from(font.metrics.upm))
                .map_err(format_err)?,
        );
        info.ascender = Some(font.metrics.ascender);
        info.descender = Some(font.metrics.descender);
        info.x_height = Some(font.metrics.x_height);
        info.cap_height = Some(font.metrics.cap_height);
        info.italic_angle = Some(font.metrics.italic_angle);
        // Set vertically too: the column's metrics, all three of which the
        // compiler needs before it writes `vhea` and `vmtx` (see
        // `loveletter_font::vertical`).
        let vertical = font
            .vertical
            .then(|| loveletter_font::vertical_metrics(font));
        info.open_type_vhea_vert_typo_ascender = vertical.map(|v| v.ascender.round() as i32);
        info.open_type_vhea_vert_typo_descender = vertical.map(|v| v.descender.round() as i32);
        info.open_type_vhea_vert_typo_line_gap = vertical.map(|_| 0);
        // Windows clips every glyph to the win box, which the compiler sets to
        // the ascender and its line gap: an accent on a capital rises above
        // that. Where the ink goes further, the box follows the ink.
        let (win_ascent, win_descent) = loveletter_font::timing::timed_sized(
            "save: win box",
            || {
                change
                    .and_then(|c| {
                        win_box_moved(c.before, font, &c.moved, win_on_disk)
                            .map(|b| (b, c.moved.len()))
                    })
                    .unwrap_or_else(|| (win_box(font), font.glyphs.len()))
            },
            |(_, read)| format!("{read} glyphs read"),
        )
        .0;
        info.open_type_os2_win_ascent = win_ascent;
        info.open_type_os2_win_descent = win_descent;
        // The win box is for clipping, and it follows the tallest glyph. A
        // Windows program that also took the line from it would set every
        // text as tall as one stacked Vietnamese capital (1,574 units where
        // the Mac sets 1,200). Bit 7 of the selection flags tells Windows
        // to take the line from the typographic values, as the Mac takes it
        // from `hhea`, and the build keeps those two equal.
        info.open_type_os2_selection = Some(vec![USE_TYPO_METRICS]);
        // The weight by which an app sorts and matches the style, read off the
        // style's name (`Bold Italic` is 700, `Light` 300); a name without a
        // weight word is 400.
        info.open_type_os2_weight_class = Some(weight_class(&font.info.style_name));
        // A monospace font declares itself where font pickers look: `post`'s fixed
        // pitch (macOS, FreeType and fontconfig) and PANOSE's proportion
        // (Windows and the older pickers), so a terminal or an editor lists it.
        if font.monospace.is_some() {
            info.postscript_is_fixed_pitch = Some(true);
            info.open_type_os2_panose = Some(norad::fontinfo::Os2Panose {
                // Latin text, monospaced; everything else "any".
                family_type: 2,
                proportion: 9,
                weight: panose_weight(weight_class(&font.info.style_name)),
                ..Default::default()
            });
        } else {
            info.postscript_is_fixed_pitch = None;
            info.open_type_os2_panose = None;
        }
        // Style linking: Regular, Bold, Italic and Bold Italic of one family
        // are one family to an app's Bold and Italic buttons; any other style
        // (Light, Black…) is a Regular of its own family name.
        match style_map(&font.info.style_name) {
            Some(map) => {
                info.style_map_family_name = Some(font.info.family.clone());
                info.style_map_style_name = Some(map);
            }
            None => {
                info.style_map_family_name =
                    Some(format!("{} {}", font.info.family, font.info.style_name));
                info.style_map_style_name = Some(norad::fontinfo::StyleMapStyle::Regular);
            }
        }

        lib_set(
            &mut ufo.lib,
            FONT_LIB_KEY,
            &FontLib {
                style: font.style.clone(),
                script_styles: font.script_styles.clone(),
                classification: font.classification.clone(),
                brief: font.brief.clone(),
                template: font.template.clone(),
                monospace: font.monospace,
                target: font.target.clone(),
                axes: font.axes.clone(),
                masters: font.masters.clone(),
                hand_kerning: font.hand_kerning.clone(),
                kern_marks: font.kern_marks.clone(),
                voice: font.voice,
                auto_kerning: font.auto_kerning.clone(),
                spacing: font.spacing,
                auto_kerning_decided: true,
                own_pens_chosen: true,
                outlines_as_curves,
                notes: font.notes.clone(),
                join_style: font.join_style,
                join_alternates: font.join_alternates.clone(),
                join_engine: font.join_engine,
                draw_engine: font.draw_engine,
                join_marks: font.join_marks.clone(),
                join_weights: font.join_weights.clone(),
                reference_marks: font.reference_marks.clone(),
                exit_reaches: font.exit_reaches.clone(),
                natural_variation: font.natural_variation,
                feature_names: font.feature_names.clone(),
                vertical: font.vertical,
                frequency_list: font.frequency_list.clone(),
                proportional: font.proportional.clone(),
                vertical_kerning: font.vertical_kerning.clone(),
                vertical_hand_kerning: font.vertical_hand_kerning.clone(),
                sample_phrases: font.sample_phrases.clone(),
                weight_policy: font.weight_policy,
            },
        )?;
        lib_set(&mut ufo.lib, GLYPH_ORDER_KEY, &font.glyph_order)?;
        // The oldest format that reads the font as it now is, and never an
        // older one than it was saved with: its history may still hold what
        // made it need the newer one (a `kern auto` since undone).
        let saved_with: u32 = lib_get(&ufo.lib, FORMAT_KEY)?;
        lib_set(
            &mut ufo.lib,
            FORMAT_KEY,
            &saved_with.max(format_needed(font)),
        )?;

        let layer = ufo.default_layer_mut();
        let existing: Vec<String> = layer.iter().map(|g| g.name().to_string()).collect();
        for n in existing {
            if !font.glyphs.contains_key(&n) {
                layer.remove_glyph(&n);
            }
        }
        // The places where combining accents land, read off the ink. They are
        // written for the compiler's `mark` and `mkmk`, and marked so that a
        // read leaves them out (see
        // `loveletter_font::mark_seating::derived_anchors`).
        let accent_groups = loveletter_font::mark_seating::accent_groups(font);
        let started = loveletter_font::timing::wanted().then(std::time::Instant::now);
        let mut made = 0usize;
        for glyph in font.glyphs.values() {
            if moved.is_some_and(|moved| !moved.contains(&glyph.name)) {
                // Its file is as it is: its name alone goes to the index.
                layer.insert_glyph(norad::Glyph::new(glyph.name.as_str()));
                continue;
            }
            made += 1;
            let mut g = norad::Glyph::new(glyph.name.as_str());
            g.width = glyph.advance;
            // Down the column, every glyph advances one em from the top of
            // the em box. The compiler reads that from here.
            if let Some(v) = vertical {
                g.height = v.advance;
                g.lib.insert(
                    "public.verticalOrigin".to_owned(),
                    plist::Value::Real(v.origin),
                );
            }
            g.codepoints = glyph.unicodes.iter().copied().collect();
            // Only the glyph's own contours: what its components draw stays a
            // reference, so a mark is drawn once and changes everywhere.
            g.contours = loveletter_font::component_outlines::own_contours(font, glyph)
                .iter()
                .map(svg_to_contours)
                .collect::<Result<Vec<Vec<_>>>>()?
                .into_iter()
                .flatten()
                .collect();
            g.anchors = glyph
                .anchors
                .iter()
                .map(|a| {
                    Ok(norad::Anchor::new(
                        unsigned_zero(a.x),
                        unsigned_zero(a.y),
                        Some(name(&a.name)?),
                        None,
                        None,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            // Places that a record kept as the file held them are written as
            // they were (see `FontStore::save_changed_keeping_ink`).
            let kept_ink = change
                .and_then(|c| c.ink)
                .and_then(|ink| ink.get(&glyph.name));
            if let Some(kept) = kept_ink {
                for a in kept {
                    let id = format!(
                        "{}.{}",
                        loveletter_font::mark_seating::DERIVED_ANCHOR,
                        a.name
                    );
                    g.anchors.push(norad::Anchor::new(
                        a.x,
                        a.y,
                        Some(name(&a.name)?),
                        None,
                        Some(norad::Identifier::new(&id).map_err(format_err)?),
                    ));
                }
            } else if !accent_groups.is_empty() {
                for a in
                    loveletter_font::mark_seating::derived_anchors(font, glyph, &accent_groups)?
                {
                    // One identifier per anchor, as a glyph's must be.
                    let id = format!(
                        "{}.{}",
                        loveletter_font::mark_seating::DERIVED_ANCHOR,
                        a.name
                    );
                    g.anchors.push(norad::Anchor::new(
                        unsigned_zero(a.x.round()),
                        unsigned_zero(a.y.round()),
                        Some(name(&a.name)?),
                        None,
                        Some(norad::Identifier::new(&id).map_err(format_err)?),
                    ));
                }
            }
            // A part drawn from its skeleton is in the contours, as the pen
            // drew it; only the parts placed by their outline are references,
            // and a baked glyph has none: its contours are its whole drawing.
            let placed = loveletter_font::parts::placed_whole(font, glyph);
            let listed = (placed.len() != glyph.components.len()).then(|| glyph.components.clone());
            g.components = placed
                .into_iter()
                .map(|c| {
                    let [a, b, cc, d, dx, dy] = c.transform;
                    Ok(norad::Component::new(
                        name(&c.base)?,
                        norad::AffineTransform {
                            x_scale: a,
                            xy_scale: b,
                            yx_scale: cc,
                            y_scale: d,
                            x_offset: dx,
                            y_offset: dy,
                        },
                        None,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            lib_set(
                &mut g.lib,
                GLYPH_LIB_KEY,
                &GlyphLib {
                    status: glyph.status,
                    strokes: glyph.strokes.clone(),
                    pen: glyph.pen.clone(),
                    pen_scale: glyph.pen_scale,
                    pen_scale_at_most: glyph.pen_scale_at_most,
                    apex: glyph.apex,
                    baked: glyph.baked,
                    ligature_of: glyph.ligature_of.clone(),
                    ligature_kind: glyph.ligature_kind,
                    run_piece: glyph.run_piece.clone(),
                    terminal_symbol: glyph.terminal_symbol.clone(),
                    composed: glyph.composed,
                    shaping: glyph.shaping,
                    reordering: glyph.reordering.clone(),
                    layers: glyph.layers.clone(),
                    background: glyph.background.clone(),
                    foreground: glyph.foreground.clone(),
                    shapes: glyph.shapes.clone(),
                    alternate: glyph.alternate.clone(),
                    joins: glyph.joins,
                    join_form_by_hand: glyph.join_form_by_hand.clone(),
                    joins_drawn_from: glyph.joins_drawn_from.clone(),
                    ligature_by_hand: glyph.ligature_by_hand.clone(),
                    structure: glyph.structure.clone(),
                    layout_engine: glyph.layout_engine,
                    position_form: glyph.position_form.clone(),
                    components: listed,
                    outline_overrides: overrides_stored(&glyph.overrides)?,
                },
            )?;
            layer.insert_glyph(g);
        }
        if let Some(started) = started {
            eprintln!(
                "timing: save: glyphs to the file's form {:.1} ms ({made} of {} glyphs)",
                started.elapsed().as_secs_f64() * 1e3,
                font.glyphs.len()
            );
        }
        // Features are generated from data, never written by hand: ligatures
        // become a `liga` lookup. Kerning and mark anchors need no code;
        // the compiler builds those from the UFO's own fields. They are made
        // alongside the rest of the save (see `save_as`), and the save waits
        // for them only when their file is written.
        let features = match features {
            Features::AsTheFilesHoldIt => crate::package::Features::AsTheFilesHoldIt,
            // A panic while making it belongs to the save, as it did when
            // the code was made inline.
            Features::Making(making) => crate::package::Features::Making(Box::new(move || {
                Ok(making
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            })),
        };
        // Which glyphs are marks and which are bases is read off the same
        // anchors, and written where the compiler reads glyph classes from.
        match categories_from(font) {
            Some(categories) => lib_set(&mut ufo.lib, GLYPH_CATEGORIES_KEY, &categories)?,
            None => {
                ufo.lib.remove(GLYPH_CATEGORIES_KEY);
            }
        }
        // A glyph whose name PostScript refuses (`a-cy`) is renamed in the
        // build by its code point (`uni0430`); the compiler reads the map
        // from here (see `loveletter_font::production_names`).
        let production = loveletter_font::production_names(font);
        if production.is_empty() {
            ufo.lib.remove(POSTSCRIPT_NAMES_KEY);
        } else {
            lib_set(&mut ufo.lib, POSTSCRIPT_NAMES_KEY, &production)?;
        }

        ufo.kerning.clear();
        let pairs = loveletter_font::timing::wanted().then(std::time::Instant::now);
        // A variant is kerned as the glyph that it varies: the build reads
        // its pairs and groups from the source.
        let (groups, kerning) = loveletter_font::natural_variation::kerning_with_variants(font);
        // An alternate is kerned as the glyph that it replaces, unless it
        // has kerning of its own.
        let (groups, kerning) =
            loveletter_font::alternates::kerning_with_alternates(font, groups, kerning);
        let mut pair_count = 0usize;
        for (left, row) in &kerning {
            let mut r = std::collections::BTreeMap::new();
            for (right, v) in row {
                r.insert(name(right)?, *v);
                pair_count += 1;
            }
            ufo.kerning.insert(name(left)?, r);
        }
        ufo.groups.clear();
        for (g, members) in &groups {
            ufo.groups.insert(
                name(g)?,
                members
                    .iter()
                    .map(|m| name(m))
                    .collect::<Result<Vec<_>>>()?,
            );
        }
        if let Some(started) = pairs {
            eprintln!(
                "timing: save: kerning and groups to the file's form {:.1} ms ({pair_count} pairs, {} groups)",
                started.elapsed().as_secs_f64() * 1e3,
                groups.len()
            );
        }
        timed("save: write the package (files that changed)", || {
            crate::package::write_package(&mut ufo, &self.ufo, moved, features)
        })?;
        self.sync_family_name(font)
    }
}

/// `v`, with a zero below it (`-0`, as rounding a small negative gives)
/// written as the zero it is, so no file contains `y="-0"`.
fn unsigned_zero(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

/// The OpenType script tags of the scripts in which the font's encoded
/// letters are written, in the order in which each first appears in the
/// font. Punctuation, symbols
/// and scripts with no OpenType tag of their own (Tengwar in the Private Use
/// Area) belong to `DFLT` and add nothing. Devanagari and Bengali are
/// declared under both of their tags (see [`with_new_spec`]).
fn opentype_scripts(font: &Font) -> Vec<&'static str> {
    let mut tags: Vec<&'static str> = Vec::new();
    for g in font.ordered_glyphs() {
        for &c in &g.unicodes {
            let tag = match loveletter_font::score::script_of_char(c) {
                Some("latin") => "latn",
                Some("greek") => "grek",
                Some("cyrillic") => "cyrl",
                Some("armenian") => "armn",
                Some("hebrew") => "hebr",
                Some("georgian") => "geor",
                Some("arabic") => "arab",
                Some("devanagari") => "deva",
                Some("bengali") => "beng",
                Some("gurmukhi") => "guru",
                Some("gujarati") => "gujr",
                Some("tamil") => "taml",
                Some("telugu") => "telu",
                Some("kannada") => "knda",
                Some("malayalam") => "mlym",
                Some("thai") => "thai",
                Some("lao") => "lao",
                Some("han") => "hani",
                _ => continue,
            };
            for tag in with_new_spec(tag) {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
    }
    tags
}

/// A script tag, and the tag of the new Indic specification beside it where
/// the script has one (`dev2` beside `deva`, `bng2` beside `beng`). An
/// engine shapes by the new specification when the font lists its tag, and
/// by the old one otherwise. The reordering code reaches each form under
/// both (see `loveletter_font::indic_clusters`). The build gives every
/// declared tag every feature, so both specifications shape one font alike.
fn with_new_spec(tag: &'static str) -> Vec<&'static str> {
    match tag {
        "deva" => vec!["deva", "dev2"],
        "beng" => vec!["beng", "bng2"],
        "guru" => vec!["guru", "gur2"],
        "gujr" => vec!["gujr", "guj2"],
        "taml" => vec!["taml", "tml2"],
        "telu" => vec!["telu", "tel2"],
        "knda" => vec!["knda", "knd2"],
        "mlym" => vec!["mlym", "mlm2"],
        other => vec![other],
    }
}

/// OpenType feature code the font's data implies. Empty when it implies none.
///
/// Ligatures become `liga` and `calt` lookups. Joining forms become `init`,
/// `medi`, `fina` and `isol`, which is how a text engine picks the form that
/// a letter takes in the run around it. Both are read off the glyphs: nothing
/// here is written by hand, and nothing here is font-specific.
pub fn features_from(font: &Font) -> String {
    let mut ligatures: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| g.ligature_of.len() >= 2)
        .collect();
    // Longer sequences first, so `f_f_i` wins over `f_i` where both apply.
    ligatures.sort_by_key(|g| std::cmp::Reverse(g.ligature_of.len()));
    // Joining forms, each with the letter it is a form of. A form whose
    // letter the font does not have can never be reached, so it is left out
    // of the code and `check` names it instead of the build failing.
    let joins: Vec<(&str, &str, &Glyph)> = font
        .ordered_glyphs()
        .filter_map(|g| {
            let feature = g.shaping?.feature();
            let base = joining_base(&g.name)?;
            font.glyphs.contains_key(base).then_some((feature, base, g))
        })
        .collect();
    let reorderings = loveletter_font::indic_clusters::substitutions(font);
    // A pre-base vowel sign drawn in several reaches: `pres` picks the one
    // that lands on the stem of the letters after it.
    let reach = loveletter_font::indic_clusters::reach_feature_code(font);
    // Joined (cursive) letters: their `calt` code comes last, so it picks
    // forms from the glyphs the ligatures left.
    let joined = loveletter_font::cursive::feature_code(font);
    // Natural variation rotates after the joins, reading the forms they pick.
    let varied = loveletter_font::natural_variation::feature_code(font);
    // Alternates: `aalt` must come before every other feature, and their
    // lookups before the ligatures, so a small capital or a language's own
    // form takes no part in a ligature of the plain letters.
    let alternates = loveletter_font::alternates::feature_code(font);
    // Coding ligatures and runs: their own `calt` lookups, after the plain
    // ligatures, one glyph per character.
    let code_rules = loveletter_font::code_ligatures::CodeRules::of(font);
    let code = code_rules.feature_code();
    // Ligatures of words in a monospace font: one glyph per character too,
    // where the word stands as a word.
    let words_on_grid = code_rules.word_feature_code();
    // Per-script spacing: Han punctuation compression (`halt`, `chws`) and
    // its column counterpart (`vhal`), read off the glyphs.
    let spacing = loveletter_font::spacing_features::feature_code(font);
    // Short forms: a letter without its tail before a mark below it (`ccmp`).
    let short = loveletter_font::short_forms::feature_code(font);
    if ligatures.is_empty()
        && code.is_empty()
        && words_on_grid.is_empty()
        && joins.is_empty()
        && reorderings.is_empty()
        && reach.is_empty()
        && joined.is_empty()
        && varied.is_empty()
        && alternates.body.is_empty()
        && spacing.is_empty()
        && short.is_empty()
        && !font.glyphs.values().any(|g| !g.anchors.is_empty())
    {
        return String::new();
    }
    let mut out = String::from(
        "# Generated by loveletter from each glyph's `ligature_of`, `shaping` and `reordering`.\n# Derived, not written by hand: regenerated on every save and by the build.\n",
    );
    // A text engine finds a feature through the script of the run. It falls
    // back to `DFLT` only when the font has no entry for that script at all.
    // The compiler gives `kern` an entry for every script in which the
    // font's letters are written. So once the font kerns, a feature
    // registered under `DFLT` alone is lost in a Latin or Cyrillic run. That
    // applies to `curs` and `mark` (which the compiler writes from the
    // anchors under these same declarations) and to this file's own `calt`.
    // Every script that the font uses is declared, so each feature is
    // reached from each of them. Joining happens under the Arabic script,
    // and a reordered cluster under its own script tag. These declarations
    // are the built font's script list. The build also gives each one the
    // same kerning, and drops any entry that the compiler adds beyond them
    // (`language_systems` in loveletter-compile).
    let mut scripts: Vec<&'static str> = opentype_scripts(font);
    if !joins.is_empty() && !scripts.contains(&"arab") {
        scripts.push("arab");
    }
    for r in &reorderings {
        for tag in with_new_spec(r.script.tag()) {
            if !scripts.contains(&tag) {
                scripts.push(tag);
            }
        }
    }
    // A language's own forms (`locl`) are reached through its own entry
    // under its script.
    for (script, _) in &alternates.languages {
        if !scripts.contains(script) {
            scripts.push(script);
        }
    }
    if !scripts.is_empty() {
        out.push_str("languagesystem DFLT dflt;\n");
        for script in scripts {
            out.push_str(&format!("languagesystem {script} dflt;\n"));
            for (_, language) in alternates.languages.iter().filter(|(s, _)| *s == script) {
                out.push_str(&format!("languagesystem {script} {language};\n"));
            }
        }
    }
    out.push_str(&alternates.aalt);
    out.push_str(&alternates.body);
    out.push_str(&short);
    // Whole-word ligatures first, then `calt`: each is a standalone ligature
    // lookup, called from a chained context in `calt` that ignores the run
    // where the context does not hold. `calt` is on by default in HarfBuzz and
    // Core Text alike, and lookups apply in the order they are written, so
    // this comes ahead of `liga`: a plain `га` cannot break the word `газ`
    // first, and still applies inside `газета`.
    let whole_words: Vec<&Glyph> = ligatures
        .iter()
        .copied()
        .filter(|g| g.effective_ligature_kind() == loveletter_font::LigatureKind::WholeWord)
        // In a monospace font a word keeps one glyph per character
        // (`words_on_grid`).
        .filter(|g| !loveletter_font::code_ligatures::is_word_on_grid(font, g))
        .collect();
    // The arrows (`->`, `<-`, `<->`): plain `calt` ligatures, so they
    // substitute wherever their glyphs appear — `a->b` ligates too.
    let arrows: Vec<&Glyph> = ligatures
        .iter()
        .copied()
        .filter(|g| g.effective_ligature_kind() == loveletter_font::LigatureKind::Calt)
        .filter(|g| !loveletter_font::joining_script::is_required_ligature(font, g))
        .collect();
    // An emoticon (`:)`) applies only at the start of a token. It forms only
    // where no word character comes before its first glyph, whatever follows
    // it. So `34:)` keeps its digits while `:)` still forms.
    let emoticons: Vec<&Glyph> = ligatures
        .iter()
        .copied()
        .filter(|g| g.effective_ligature_kind() == loveletter_font::LigatureKind::Emoticon)
        .filter(|g| !loveletter_font::joining_script::is_required_ligature(font, g))
        .collect();
    // The glyphs that the contexts treat as a word character. A punctuation
    // ligature, such as the emoticon itself, does not count. So `:):)` is two
    // faces, not one face and a colon.
    let word = loveletter_font::code_ligatures::word_glyphs(font, false);
    // A whole-word ligature is itself a word ligature, so the class is never
    // empty when whole words need it; emoticons alone may leave it empty (a
    // font with nothing but punctuation), in which case there is nothing to
    // guard against and the plain substitution ships.
    let guard = !word.is_empty();
    if guard && (!whole_words.is_empty() || !emoticons.is_empty()) {
        out.push_str(&format!("@loveletter_word = [{}];\n", word.join(" ")));
    }
    // The words on the grid come where the whole words come: ahead of
    // every plain ligature.
    out.push_str(&words_on_grid);
    if !whole_words.is_empty() {
        for (i, g) in whole_words.iter().enumerate() {
            out.push_str(&format!(
                "lookup loveletter_whole_word_{i} {{\n    sub {} by {};\n}} loveletter_whole_word_{i};\n",
                g.ligature_of.join(" "),
                g.name
            ));
        }
        out.push_str("feature calt {\n");
        for (i, g) in whole_words.iter().enumerate() {
            let marked: Vec<String> = g.ligature_of.iter().map(|c| format!("{c}'")).collect();
            let marked = marked.join(" ");
            let (first, rest) = g.ligature_of.split_at(1);
            let rest: Vec<String> = rest.iter().map(|c| format!("{c}'")).collect();
            out.push_str(&format!(
                "    lookup loveletter_whole_word_context_{i} {{\n        ignore sub @loveletter_word {marked};\n        ignore sub {marked} @loveletter_word;\n        sub {}' lookup loveletter_whole_word_{i} {};\n    }} loveletter_whole_word_context_{i};\n",
                first[0],
                rest.join(" ")
            ));
        }
        out.push_str("} calt;\n");
    }
    // The standard ligatures are always on, in `liga`.
    let liga: Vec<&Glyph> = ligatures
        .iter()
        .copied()
        .filter(|g| g.ligature_kind == loveletter_font::LigatureKind::Liga)
        .filter(|g| !loveletter_font::joining_script::is_required_ligature(font, g))
        .collect();
    if !liga.is_empty() {
        out.push_str("feature liga {\n");
        for g in &liga {
            out.push_str(&format!(
                "    sub {} by {};\n",
                g.ligature_of.join(" "),
                g.name
            ));
        }
        out.push_str("} liga;\n");
    }
    // The arrows: plain substitutions in `calt`, no guard, so they fire
    // wherever the sequence appears.
    if !arrows.is_empty() {
        out.push_str("feature calt {\n");
        for g in &arrows {
            out.push_str(&format!(
                "    sub {} by {};\n",
                g.ligature_of.join(" "),
                g.name
            ));
        }
        out.push_str("} calt;\n");
    }
    // The emoticons: each a standalone ligature lookup reached from a chained
    // context in `calt` that ignores the run where a word character precedes
    // the first glyph. Where no word character exists at all (a punctuation
    // only font), there is nothing to guard against and the plain
    // substitution ships.
    if !emoticons.is_empty() {
        if guard {
            for (i, g) in emoticons.iter().enumerate() {
                out.push_str(&format!(
                    "lookup loveletter_emoticon_{i} {{\n    sub {} by {};\n}} loveletter_emoticon_{i};\n",
                    g.ligature_of.join(" "),
                    g.name
                ));
            }
        }
        out.push_str("feature calt {\n");
        for (i, g) in emoticons.iter().enumerate() {
            if !guard {
                out.push_str(&format!(
                    "    sub {} by {};\n",
                    g.ligature_of.join(" "),
                    g.name
                ));
                continue;
            }
            let marked: Vec<String> = g.ligature_of.iter().map(|c| format!("{c}'")).collect();
            let marked = marked.join(" ");
            let (first, rest) = g.ligature_of.split_at(1);
            let rest: Vec<String> = rest.iter().map(|c| format!("{c}'")).collect();
            out.push_str(&format!(
                "    lookup loveletter_emoticon_context_{i} {{\n        ignore sub @loveletter_word {marked};\n        sub {}' lookup loveletter_emoticon_{i} {};\n    }} loveletter_emoticon_context_{i};\n",
                first[0],
                rest.join(" ")
            ));
        }
        out.push_str("} calt;\n");
    }
    out.push_str(&code);
    // The four forms of a joining letter. A text engine runs the joining
    // state machine over the run and applies the feature that names the
    // position; the font only declares which glyph is which form.
    for feature in ["init", "medi", "fina", "isol"] {
        let own: Vec<(&str, &Glyph)> = joins
            .iter()
            .filter(|(f, _, _)| *f == feature)
            .map(|(_, base, g)| (*base, *g))
            .collect();
        if own.is_empty() {
            continue;
        }
        out.push_str(&format!("feature {feature} {{\n"));
        for (base, g) in own {
            out.push_str(&format!("    sub {base} by {};\n", g.name));
        }
        out.push_str(&format!("}} {feature};\n"));
    }
    out.push_str(&required_ligature_code(font, &ligatures));
    // The reordering features, in the order in which a text engine applies them.
    // Which script's forms land in which feature never depends on this order:
    // the code a run needs is the code for its own script.
    for feature in loveletter_font::indic_clusters::FEATURES {
        let own: Vec<_> = reorderings
            .iter()
            .filter(|r| r.feature == feature)
            .collect();
        if own.is_empty() {
            continue;
        }
        out.push_str(&format!("feature {feature} {{\n"));
        for r in own {
            out.push_str(&format!("    sub {} by {};\n", r.from.join(" "), r.to));
        }
        out.push_str(&format!("}} {feature};\n"));
    }
    out.push_str(&reach);
    out.push_str(&joined);
    out.push_str(&varied);
    out.push_str(&spacing);
    out
}

/// The required ligatures of a joining script (lam-alef) as `rlig`: a
/// ligature of joining forms is never left as its parts, so it ships where
/// no reader can switch it off, after the forms are picked (the engine
/// applies `rlig` after `init`, `medi` and `fina`). Its lookup ignores
/// marks, as the joining does, so a vowel on the lam keeps the ligature.
/// Empty when the font has none (see `joining_script`).
fn required_ligature_code(font: &Font, ligatures: &[&Glyph]) -> String {
    let required: Vec<&Glyph> = ligatures
        .iter()
        .copied()
        .filter(|g| loveletter_font::joining_script::is_required_ligature(font, g))
        .collect();
    if required.is_empty() {
        return String::new();
    }
    let mut out = String::from("feature rlig {\n    lookupflag IgnoreMarks;\n");
    for g in required {
        out.push_str(&format!(
            "    sub {} by {};\n",
            g.ligature_of.join(" "),
            g.name
        ));
    }
    out.push_str("} rlig;\n");
    out
}

/// The OpenType glyph class of every glyph that has one, as UFO's
/// `public.openTypeCategories` spells them: `mark` for a glyph that attaches
/// through a `_` anchor, `base` for a glyph that has an anchor to attach to.
/// The classes are read off the anchors, so they cannot disagree with the
/// `mark`/`mkmk` lookups that the compiler writes from the same anchors. The
/// compiler must be told this. On its own, it recognises a mark only by a
/// name in its own table. So a mark named for its script and not for that
/// table would silently get no lookup. `None` when no glyph carries an
/// anchor.
pub fn categories_from(font: &Font) -> Option<std::collections::BTreeMap<String, String>> {
    // A letter over which combining accents are typed is a base too, once the
    // font has such an accent: the build gives it anchors read off its ink.
    let accents = !loveletter_font::mark_seating::accent_groups(font).is_empty();
    let categories: std::collections::BTreeMap<String, String> = font
        .ordered_glyphs()
        .filter_map(|g| {
            if g.is_mark() {
                Some((g.name.clone(), "mark".to_owned()))
            } else if !g.anchors.is_empty()
                || (accents && loveletter_font::mark_seating::takes_accents(font, g))
            {
                Some((g.name.clone(), "base".to_owned()))
            } else {
                None
            }
        })
        .collect();
    (!categories.is_empty()).then_some(categories)
}

/// Write a designspace with one UFO per master into `dir` (emptied first),
/// for a variable build. `fonts[0]` is the default master, already drawn;
/// the others are drawn masters with matched structures. Returns the
/// designspace path.
pub fn write_variable_sources(
    dir: &Path,
    fonts: &[(String, Font, std::collections::BTreeMap<String, f64>)],
) -> Result<PathBuf> {
    let Some((_, default, _)) = fonts.first() else {
        return Err(Error::new(ErrorCode::Validation, "no masters to write"));
    };
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    let family = default.info.family.as_str();
    let mut ds = DesignSpaceDocument {
        format: 5.0,
        ..Default::default()
    };
    let axes: Vec<loveletter_font::Axis> = if default.axes.is_empty() {
        vec![loveletter_font::Axis {
            name: "Weight".into(),
            tag: "wght".into(),
            minimum: 400.0,
            default: 400.0,
            maximum: 400.0,
        }]
    } else {
        default.axes.clone()
    };
    for a in &axes {
        ds.axes.push(Axis {
            name: a.name.clone(),
            tag: a.tag.clone(),
            default: a.default,
            minimum: Some(a.minimum),
            maximum: Some(a.maximum),
            ..Default::default()
        });
    }
    for (name, font, location) in fonts {
        let ufo_name = format!("{}-{}.ufo", file_safe(family), file_safe(name));
        let store = UfoStore {
            root: dir.to_path_buf(),
            designspace: None,
            ufo: dir.join(&ufo_name),
        };
        store.save(font)?;
        ds.sources.push(Source {
            familyname: Some(family.to_owned()),
            stylename: Some(name.clone()),
            name: Some(format!("{family} {name}")),
            filename: ufo_name,
            location: axes
                .iter()
                .map(|a| Dimension {
                    name: a.name.clone(),
                    xvalue: Some(location.get(&a.name).copied().unwrap_or(a.default)),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }
    // A named instance at every master (they become the font's fvar
    // instances, the styles a menu offers), lightest first along the axes.
    sync_instances(&mut ds);
    let at = |i: &norad::designspace::Instance| -> Vec<f64> {
        i.location.iter().map(|d| d.xvalue.unwrap_or(0.0)).collect()
    };
    ds.instances.sort_by(|a, b| {
        at(a)
            .partial_cmp(&at(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let ds_path = dir.join(format!("{}.designspace", file_safe(family)));
    ds.save(&ds_path)
        .map_err(|e| Error::new(ErrorCode::Io, format!("cannot write designspace: {e}")))?;
    Ok(ds_path)
}

/// The bit of the OS/2 selection flags that tells a Windows program to take
/// the line height from the typographic values and not from the clip box.
const USE_TYPO_METRICS: u8 = 7;

/// The Windows clip box, where the font's ink goes beyond the box that the
/// compiler would give (the ascender plus the line gap that makes the line
/// 1.2 em, and the descender). `None` on a side that the ink stays within.
fn win_box(font: &Font) -> (Option<u32>, Option<u32>) {
    use rayon::prelude::*;
    // Every glyph's outline is parsed for its bounds, on every core, because
    // thousands of glyphs are read for one change.
    let (top, bottom) = font
        .glyphs
        .par_iter()
        .map(|(_, g)| ink_reach(g))
        .reduce(no_ink, farther);
    win_sides(&font.metrics, top, bottom)
}

/// The reach of no ink at all, top and bottom.
fn no_ink() -> (f64, f64) {
    (f64::MIN, f64::MAX)
}

/// The farther reach of two, top and bottom.
fn farther(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0.max(b.0), a.1.min(b.1))
}

/// How high and how low a glyph's ink reaches.
fn ink_reach(glyph: &Glyph) -> (f64, f64) {
    let (mut top, mut bottom) = no_ink();
    for c in &glyph.outline {
        if let Ok(path) = c.path.to_bezpath() {
            let b = kurbo::Shape::bounding_box(&path);
            top = top.max(b.y1);
            bottom = bottom.min(b.y0);
        }
    }
    (top, bottom)
}

/// The win box for ink reaching from `top` down to `bottom` (see
/// [`win_box`]). Each side only grows as the ink reaches farther, so the
/// box of a font is the larger of the boxes of any split of its glyphs.
fn win_sides(m: &Metrics, top: f64, bottom: f64) -> (Option<u32>, Option<u32>) {
    let line_gap = (1.2 * f64::from(m.upm) - (m.ascender - m.descender)).max(0.0);
    let ascent = m.ascender + line_gap;
    let descent = -m.descender;
    let above = (top > ascent).then(|| top.ceil() as u32);
    let below = (bottom.is_finite() && -bottom > descent).then(|| (-bottom).ceil() as u32);
    (above, below)
}

/// [`win_box`] of `after`, read off the box that the files hold (`on_disk`,
/// which the last save wrote from `before`) and the ink of the `moved`
/// glyphs alone. A side that the moved glyphs did not set in `before` was
/// set by glyphs that did not move, and they still set it. So that side
/// stays as it is, or grows to where the moved glyphs reach now. `None` when
/// a moved glyph set a side: it may have shrunk, and only reading all the
/// rest shows how far they reach. Also `None` when the box that the files
/// hold is not one that `before` can have.
fn win_box_moved(
    before: &Font,
    after: &Font,
    moved: &std::collections::BTreeSet<String>,
    on_disk: (Option<u32>, Option<u32>),
) -> Option<(Option<u32>, Option<u32>)> {
    if before.metrics != after.metrics {
        return None;
    }
    // Each moved glyph's outline is read on its own, side by side: a layout
    // of 19,000 characters took 0.6 seconds of one core here, in each style.
    let reach = |font: &Font| {
        use rayon::prelude::*;
        let (top, bottom) = moved
            .par_iter()
            .filter_map(|name| font.glyphs.get(name))
            .map(ink_reach)
            .reduce(no_ink, farther);
        win_sides(&font.metrics, top, bottom)
    };
    let ((was_above, was_below), (now_above, now_below)) =
        rayon::join(|| reach(before), || reach(after));
    // `None` (within the box) is the least of the sides.
    let side = |was: Option<u32>, on_disk: Option<u32>, now: Option<u32>| {
        (was < on_disk || (was.is_none() && on_disk.is_none())).then(|| on_disk.max(now))
    };
    Some((
        side(was_above, on_disk.0, now_above)?,
        side(was_below, on_disk.1, now_below)?,
    ))
}

// Why not the CLI or the UI: moves up to the CLI: a CLI test could make these fonts with
// `glyph add` and `glyph set-reordering`, read the `features.fea` that a command saves, and
// write a newer glyph lib by hand as `version_skew.rs` does. None does yet.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use loveletter_font::HalfForm;

    /// A Devanagari font reduced to what `features_from` reads: two
    /// consonants, the reph's letter, and the script's virama.
    fn devanagari() -> Font {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        for (name, unicode) in [
            ("ka", 'क'),
            ("ssa", 'ष'),
            ("ra", 'र'),
            ("halant", '\u{094D}'),
        ] {
            font.insert_glyph(Glyph::new(name, vec![unicode], 560.0));
        }
        font
    }

    fn reordering_glyph(font: &mut Font, name: &str, reordering: Reordering) {
        let mut glyph = Glyph::new(name, Vec::new(), 560.0);
        glyph.reordering = Some(reordering);
        font.insert_glyph(glyph);
    }

    // The feature code is read off the descriptors: nothing here is written by
    // hand, so this is what a text engine applies. A cluster is written with
    // the script's own virama, which is the glyph that the font has for it.
    #[test]
    fn reordering_features_are_generated_from_the_glyphs() {
        let mut font = devanagari();
        reordering_glyph(
            &mut font,
            "ka_ssa",
            Reordering {
                conjunct_of: vec!["ka".into(), "ssa".into()],
                half_form: None,
                reph: false,
            },
        );
        reordering_glyph(
            &mut font,
            "ka.half",
            Reordering {
                conjunct_of: Vec::new(),
                half_form: Some(HalfForm::Half),
                reph: false,
            },
        );
        reordering_glyph(
            &mut font,
            "ra.reph",
            Reordering {
                conjunct_of: Vec::new(),
                half_form: None,
                reph: true,
            },
        );

        let fea = features_from(&font);
        assert!(fea.contains("sub ka halant ssa by ka_ssa;"), "{fea}");
        assert!(fea.contains("sub ka halant by ka.half;"), "{fea}");
        assert!(fea.contains("sub ra halant by ra.reph;"), "{fea}");
        for feature in ["akhn", "half", "rphf"] {
            assert!(fea.contains(&format!("feature {feature} {{")), "{fea}");
        }
        // The features ship under the script of the letters, and DFLT keeps
        // them reachable from a run of any script.
        assert!(fea.contains("languagesystem DFLT dflt;"), "{fea}");
        assert!(fea.contains("languagesystem deva dflt;"), "{fea}");
        assert!(!fea.contains("languagesystem arab dflt;"), "{fea}");
    }

    // Every position that a reduced form can take is a feature of its own. A
    // pre-base form is the one whose virama is in front of its letter.
    #[test]
    fn each_position_a_form_sits_in_ships_in_its_own_feature() {
        for (form, feature, name, sequence) in [
            (
                HalfForm::Half,
                "half",
                "ka.half",
                "sub ka halant by ka.half;",
            ),
            (
                HalfForm::Below,
                "blwf",
                "ka.blwf",
                "sub ka halant by ka.blwf;",
            ),
            (
                HalfForm::Above,
                "abvf",
                "ka.abvf",
                "sub ka halant by ka.abvf;",
            ),
            (
                HalfForm::Post,
                "pstf",
                "ka.pstf",
                "sub ka halant by ka.pstf;",
            ),
            (
                HalfForm::Pre,
                "pref",
                "ka.pref",
                "sub halant ka by ka.pref;",
            ),
        ] {
            let mut font = devanagari();
            reordering_glyph(
                &mut font,
                name,
                Reordering {
                    conjunct_of: Vec::new(),
                    half_form: Some(form),
                    reph: false,
                },
            );
            let fea = features_from(&font);
            assert!(fea.contains(&format!("feature {feature} {{")), "{fea}");
            assert!(fea.contains(sequence), "{fea}");
        }
    }

    // An emoticon ligature is a `calt` ligature whose parts are all emoticon
    // punctuation. It ships as a standalone ligature lookup, reached from a
    // chained context in `calt`. That context ignores the run when a word
    // character comes before its first glyph, so `:)` forms only at the start
    // of a token.
    #[test]
    fn an_emoticon_ligature_is_guarded_by_the_word_before_it() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("colon", vec![':'], 300.0));
        font.insert_glyph(Glyph::new("parenright", vec![')'], 300.0));
        font.insert_glyph(Glyph::new("three", vec!['3'], 600.0));
        let mut smiley = Glyph::new("colon_parenright", Vec::new(), 600.0);
        smiley.ligature_of = vec!["colon".into(), "parenright".into()];
        smiley.ligature_kind = LigatureKind::Calt;
        font.insert_glyph(smiley);

        let fea = features_from(&font);
        assert!(fea.contains("@loveletter_word = ["), "{fea}");
        assert!(
            fea.contains("sub colon parenright by colon_parenright;"),
            "{fea}"
        );
        assert!(
            fea.contains("ignore sub @loveletter_word colon' parenright';"),
            "{fea}"
        );
        assert!(
            fea.contains("sub colon' lookup loveletter_emoticon_0 parenright';"),
            "{fea}"
        );
        assert!(fea.contains("feature calt {"), "{fea}");
    }

    // An arrow ligature is a `calt` ligature whose parts include the
    // direction marks. It substitutes everywhere, so it ships as a plain
    // substitution in `calt` with no word guard: `a->b` ligates as `a` +
    // `hyphen_greater` + `b`.
    #[test]
    fn an_arrow_ligature_substitutes_without_a_guard() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("hyphen", vec!['-'], 300.0));
        font.insert_glyph(Glyph::new("greater", vec!['>'], 300.0));
        font.insert_glyph(Glyph::new("a", vec!['a'], 600.0));
        let mut arrow = Glyph::new("hyphen_greater", Vec::new(), 600.0);
        arrow.ligature_of = vec!["hyphen".into(), "greater".into()];
        arrow.ligature_kind = LigatureKind::Calt;
        font.insert_glyph(arrow);

        let fea = features_from(&font);
        assert!(
            fea.contains("sub hyphen greater by hyphen_greater;"),
            "{fea}"
        );
        // No chained context and no word guard: the arrow fires everywhere.
        assert!(!fea.contains("loveletter_emoticon_"), "{fea}");
        assert!(!fea.contains("@loveletter_word"), "{fea}");
        assert!(fea.contains("feature calt {"), "{fea}");
    }

    // A second script is a second tag and a second virama, and both come from
    // the script in which the form's letter is written: no script is
    // hard-coded.
    #[test]
    fn a_second_script_ships_under_its_own_tag() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("ka", vec!['\u{0995}'], 560.0));
        font.insert_glyph(Glyph::new("halant", vec!['\u{09CD}'], 0.0));
        reordering_glyph(
            &mut font,
            "ka.half",
            Reordering {
                conjunct_of: Vec::new(),
                half_form: Some(HalfForm::Half),
                reph: false,
            },
        );

        let fea = features_from(&font);
        assert!(fea.contains("languagesystem beng dflt;"), "{fea}");
        assert!(fea.contains("sub ka halant by ka.half;"), "{fea}");
        assert!(!fea.contains("deva"), "{fea}");
    }

    // A form whose letters, or whose virama, the font does not have can never
    // be reached. It is left out of the code rather than making the build
    // fail, and `check` reports it.
    #[test]
    fn an_unreachable_form_is_left_out_of_the_code() {
        let mut font = devanagari();
        // A reph of a letter the font does not have.
        reordering_glyph(
            &mut font,
            "gha.reph",
            Reordering {
                conjunct_of: Vec::new(),
                half_form: None,
                reph: true,
            },
        );
        // A conjunct of two consonants, one of which is missing.
        reordering_glyph(
            &mut font,
            "ka_gha",
            Reordering {
                conjunct_of: vec!["ka".into(), "gha".into()],
                half_form: None,
                reph: false,
            },
        );
        let fea = features_from(&font);
        assert!(!fea.contains("gha"), "{fea}");

        // No virama: no cluster can be written, so there is no code at all.
        let mut no_virama = Font::new("Demo", "Regular", Metrics::default());
        no_virama.insert_glyph(Glyph::new("ka", vec!['क'], 560.0));
        reordering_glyph(
            &mut no_virama,
            "ka.half",
            Reordering {
                conjunct_of: Vec::new(),
                half_form: Some(HalfForm::Half),
                reph: false,
            },
        );
        assert_eq!(features_from(&no_virama), "");
    }

    // The stored `features.fea` is the code that the build ships. Saving a
    // font writes it from `features_from` (the same function that the build
    // uses). So a glyph's stored fea is the fea that the built font compiles,
    // not a stale copy that an older loveletter left. It also round-trips:
    // loading the saved font regenerates the same code, byte for byte.
    #[test]
    fn the_stored_feature_code_matches_the_build() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.insert_glyph(Glyph::new("f", vec!['f'], 300.0));
        font.insert_glyph(Glyph::new("i", vec!['i'], 300.0));
        let mut fi = Glyph::new("f_i", Vec::new(), 600.0);
        fi.ligature_of = vec!["f".into(), "i".into()];
        font.insert_glyph(fi);

        let dir = tempfile::tempdir().unwrap();
        let store = UfoStore {
            root: dir.path().to_path_buf(),
            designspace: None,
            ufo: dir.path().join("Demo-Regular.ufo"),
        };
        store.save(&font).unwrap();

        let fea_path = dir.path().join("Demo-Regular.ufo").join("features.fea");
        let stored = std::fs::read_to_string(&fea_path).unwrap();
        assert_eq!(stored, features_from(&font), "save writes the built code");

        // The build regenerates the code from what a load reads back, so the
        // stored file must equal that too: a round trip changes nothing.
        let loaded = store.load().unwrap();
        assert_eq!(stored, features_from(&loaded));
    }

    // A mark is a mark because of its `_` anchor, and the compiler must be
    // told so in the class table it reads, or its mark writer skips the glyph.
    // The same anchors show which glyphs are bases; a glyph with no anchor has
    // no class, and a font with no anchors writes no table.
    #[test]
    fn glyph_classes_are_read_off_the_anchors() {
        let anchor = |name: &str, x: f64, y: f64| Anchor {
            name: name.into(),
            x,
            y,
        };
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        assert_eq!(categories_from(&font), None);

        let mut ko_kai = Glyph::new("ko_kai", vec!['ก'], 600.0);
        ko_kai.anchors = vec![anchor("top", 300.0, 620.0)];
        font.insert_glyph(ko_kai);
        let mut sara_i = Glyph::new("sara_i", vec!['ิ'], 0.0);
        sara_i.anchors = vec![anchor("_top", 0.0, 620.0), anchor("top", 0.0, 800.0)];
        font.insert_glyph(sara_i);
        font.insert_glyph(Glyph::new("space", vec![' '], 300.0));

        let categories = categories_from(&font).expect("anchored glyphs have classes");
        assert_eq!(
            categories,
            std::collections::BTreeMap::from([
                ("ko_kai".to_owned(), "base".to_owned()),
                // A mark that also has a place for another mark to stack on
                // is still a mark.
                ("sara_i".to_owned(), "mark".to_owned()),
            ])
        );
    }

    /// A lib dict holding one entry, `key` to `value`.
    fn lib_with(key: &str, value: plist::Value) -> Plist {
        let mut lib = Plist::new();
        lib.insert(key.to_owned(), value);
        lib
    }

    // A font written by a newer build carries a field this one does not know
    // inside the font's `com.loveletter.font` lib. The error names it as a
    // version skew with the field, so the owner upgrades instead of suspecting a
    // corrupt font; the raw serde detail is kept as a secondary line.
    #[test]
    fn an_unknown_field_in_the_font_lib_is_named_as_version_skew() {
        let mut natural_variation = plist::Dictionary::new();
        natural_variation.insert("count".to_owned(), plist::Value::Integer(2.into()));
        natural_variation.insert("amount".to_owned(), plist::Value::Real(0.6));
        natural_variation.insert("jitter".to_owned(), plist::Value::Boolean(true));
        let mut font_lib = plist::Dictionary::new();
        font_lib.insert(
            "natural_variation".to_owned(),
            plist::Value::Dictionary(natural_variation),
        );
        let lib = lib_with(FONT_LIB_KEY, plist::Value::Dictionary(font_lib));

        let err = lib_get::<FontLib>(&lib, FONT_LIB_KEY).unwrap_err();
        assert_eq!(err.code, ErrorCode::NewerFormat);
        assert!(err.message.contains("newer Loveletter"), "{}", err.message);
        assert!(err.message.contains("`jitter`"), "{}", err.message);
        assert_eq!(
            err.hint.as_deref(),
            Some(
                "The font may have been saved by a newer Loveletter: update the app, then open it again."
            )
        );
        assert!(
            err.details
                .get("serde")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.contains("unknown field")),
            "{:?}",
            err.details
        );
    }

    // The same in a glyph's `com.loveletter.glyph` lib: an unknown nested
    // field is the same version skew, named with the field.
    #[test]
    fn an_unknown_field_in_a_glyph_lib_is_named_as_version_skew() {
        let mut pen = plist::Dictionary::new();
        pen.insert(
            "shape".to_owned(),
            plist::Value::String("ellipse".to_owned()),
        );
        pen.insert("width".to_owned(), plist::Value::Real(80.0));
        pen.insert("future_field".to_owned(), plist::Value::Boolean(true));
        let mut glyph_lib = plist::Dictionary::new();
        glyph_lib.insert("pen".to_owned(), plist::Value::Dictionary(pen));
        let lib = lib_with(GLYPH_LIB_KEY, plist::Value::Dictionary(glyph_lib));

        let err = lib_get::<GlyphLib>(&lib, GLYPH_LIB_KEY).unwrap_err();
        assert_eq!(err.code, ErrorCode::NewerFormat);
        assert!(err.message.contains("newer Loveletter"), "{}", err.message);
        assert!(err.message.contains("`future_field`"), "{}", err.message);
    }

    // A glyph whose stroke is of a role this build does not know (a newer
    // build added one, as the `join` role was added): serde refuses the
    // variant, and that is the same version skew, named with the variant
    // and with the same next step as an unknown field, not a serde dump.
    #[test]
    fn an_unknown_variant_in_a_glyph_lib_is_named_as_version_skew() {
        let mut stroke = plist::Dictionary::new();
        stroke.insert("id".to_owned(), plist::Value::String("tail".to_owned()));
        stroke.insert(
            "role".to_owned(),
            plist::Value::String("from_the_future".to_owned()),
        );
        stroke.insert(
            "skeleton".to_owned(),
            plist::Value::String("M 0 0 L 100 100".to_owned()),
        );
        let mut glyph_lib = plist::Dictionary::new();
        glyph_lib.insert(
            "strokes".to_owned(),
            plist::Value::Array(vec![plist::Value::Dictionary(stroke)]),
        );
        let lib = lib_with(GLYPH_LIB_KEY, plist::Value::Dictionary(glyph_lib));

        let err = lib_get::<GlyphLib>(&lib, GLYPH_LIB_KEY).unwrap_err();
        assert_eq!(err.code, ErrorCode::NewerFormat);
        assert!(err.message.contains("newer Loveletter"), "{}", err.message);
        assert!(err.message.contains("`from_the_future`"), "{}", err.message);
        assert_eq!(
            err.hint.as_deref(),
            Some(loveletter_font::NEWER_FORMAT_HINT)
        );
        assert!(
            err.details
                .get("serde")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.contains("unknown variant")),
            "{:?}",
            err.details
        );
    }

    // A value that is wrong rather than newer stays a serde error: it is not
    // blamed on the build, so real corruption is not masked as version skew.
    #[test]
    fn a_corrupt_lib_value_reports_the_serde_error() {
        let mut natural_variation = plist::Dictionary::new();
        natural_variation.insert("count".to_owned(), plist::Value::String("two".to_owned()));
        natural_variation.insert("amount".to_owned(), plist::Value::Real(0.6));
        let mut font_lib = plist::Dictionary::new();
        font_lib.insert(
            "natural_variation".to_owned(),
            plist::Value::Dictionary(natural_variation),
        );
        let lib = lib_with(FONT_LIB_KEY, plist::Value::Dictionary(font_lib));

        let err = lib_get::<FontLib>(&lib, FONT_LIB_KEY).unwrap_err();
        assert!(!err.message.contains("newer Loveletter"), "{}", err.message);
        assert!(err.message.contains("is not valid"), "{}", err.message);
    }

    // A value this build knows reads back whole, unchanged.
    #[test]
    fn a_known_lib_value_reads_back() {
        let mut natural_variation = plist::Dictionary::new();
        natural_variation.insert("count".to_owned(), plist::Value::Integer(3.into()));
        natural_variation.insert("amount".to_owned(), plist::Value::Real(0.8));
        natural_variation.insert("repeat_only".to_owned(), plist::Value::Boolean(true));
        let lib = lib_with(FONT_LIB_KEY, plist::Value::Dictionary(natural_variation));

        let variation =
            lib_get::<loveletter_font::natural_variation::NaturalVariation>(&lib, FONT_LIB_KEY)
                .unwrap();
        assert_eq!(variation.count, 3);
        assert_eq!(variation.amount, 0.8);
        assert!(variation.repeat_only);
    }
}
