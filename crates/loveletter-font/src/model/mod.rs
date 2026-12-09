//! The font model. Plain data, JSON-friendly, with SVG path strings for
//! geometry so humans and agents can read and write every field.

mod alternate;
mod auto_kerning;
mod classification;
mod color;
mod font;
mod geometry;
mod glyph;
mod note;
mod outline_override;
mod pen;
mod run_piece;
mod shape;
mod spacing_run;
mod stroke;
mod target;
mod terminal_symbol;
mod variation;
mod voice;

pub use alternate::{
    Alternate, AlternateFeature, Locale, feature_order, language_bcp47, language_name,
    language_script, language_scripts, locale, locales, parse_language, validate_language,
};
pub use auto_kerning::{AutoKerning, OWN_WORDS_MOST};
pub use classification::{Category, Classification, VoxClass};
pub use color::{Color, ColorLayer, Gradient};
pub use font::glyph_not_found;
pub use font::{Font, FontInfo, Groups, HandKerning, InfoEdit, Kerning, Metrics, WEB_ADDRESS_HINT};
pub use geometry::SvgPath;
pub use glyph::{
    Anchor, CellFit, Component, Contour, Glyph, GlyphStatus, HalfForm, IndicScript, JoinFormByHand,
    JoinsDrawnFrom, LigatureByHand, LigatureKind, OutlineDrawnFrom, Position, PositionForm,
    Reordering, Shaping, Squeeze, glyph_name_for, joining_base, mark_group, parse_code_point,
    parse_code_points, validate_advance, validate_glyph_name, validate_pen_scale,
};
pub use note::{Note, NoteStatus, NoteTarget};
pub use outline_override::{OutlineOverride, OverrideAnchor, OverrideHandle, OverrideSide};
pub use pen::{
    Apex, BeakSide, DEFAULT_HAIRLINE, DEFAULT_SHADE, GlyphApex, Join, OvershootZones, Pen,
    PenShape, SerifRule, StrokeRules, Style, Terminal, Zone,
};
pub use run_piece::{RunPiece, RunPlace};
pub use shape::{MARK_PREFIX, Shape, mark_glyph_name, mark_of_glyph, polygon_area};
pub use spacing_run::SpacingRun;
pub use stroke::{Flourish, FlourishKind, Stroke, StrokeRole, WidthProfile};
pub use target::{RemarkTolerance, Target, Weights, validate_weights};
pub use terminal_symbol::{BoxLine, PowerlineSymbol, TerminalSymbol};
pub use variation::{Axis, Master};
pub use voice::{VOICE_RANGE, Voice};
