//! The font itself, platform-neutral: its model, the single `Op` enum that
//! every surface maps onto, the session that applies and records ops, text
//! layout, and the templates that a new font starts from.

pub mod alternates;
pub mod aperture;
pub mod apex;
pub mod auto_kerning;
pub mod background;
pub mod blind_reading;
pub mod blurred_edges;
pub mod code_ligatures;
pub mod component_outlines;
pub mod compose;
pub mod compose_from_letter;
mod consistency;
pub mod crowded_stems;
mod crowding;
pub mod cursive;
mod cut_exits;
pub mod date_bound;
pub mod dependents;
pub mod distance;
pub mod drawn_twice;
pub mod editing;
pub mod ends_that_miss;
pub mod error;
pub mod expand;
pub mod family;
pub mod feature_forms;
pub mod flourish;
pub mod glyph_copy;
pub mod glyph_transform;
pub mod han_balance;
pub mod han_compose;
pub mod han_evenness;
pub mod han_frequency;
pub mod han_ids;
pub mod han_missing;
pub mod han_structure;
pub mod han_variants;
pub mod hangul;
pub mod hinting;
mod history;
pub mod indic_clusters;
pub mod ink_traps;
pub mod join_marks;
pub mod join_readiness;
pub mod join_spacing;
pub mod joining_script;
pub mod junction_bumps;
mod kept;
pub mod kern_check;
pub mod kern_collisions;
pub mod kern_explain;
pub mod kern_listing;
pub mod kern_marks;
pub mod kern_pairs;
pub mod kern_profiles;
pub mod kern_reference;
pub mod layout;
pub mod legibility;
pub mod letter_colour;
pub mod line_setting;
pub mod lint;
pub mod locale_forms;
pub mod look_alikes;
pub mod mark_seating;
pub mod measure;
pub mod model;
pub mod natural_variation;
pub mod neighbours;
pub mod notes;
pub mod ops;
mod outline_checks;
pub mod outline_offset;
pub mod outline_overrides;
pub mod outline_refit;
pub mod overhang;
mod part_in_users;
pub mod part_ink;
pub mod parts;
pub mod pen_advice;
mod placed_structure;
pub mod plugs;
pub mod private_use_scripts;
pub mod production_names;
pub mod progress;
pub mod proof_sheet;
pub mod proportional;
pub mod qualities;
pub mod reading_direction;
pub mod rebuild;
pub mod recent;
pub mod redraw;
pub mod reduced_forms;
pub mod reference;
pub mod relatives;
pub mod remap;
pub mod remembered_review;
pub mod review;
mod round_dots;
pub mod sample_page;
pub mod score;
pub mod session;
pub mod settings;
pub mod shapes;
pub mod sheet;
pub mod short_forms;
pub mod skeleton;
pub mod skeleton_fit;
mod skeleton_smoothing;
pub mod spacing;
pub mod spacing_features;
pub mod stored_outline;
pub mod stroke_end;
pub mod stroke_role;
pub mod stroke_width;
pub mod suggest;
mod superseded_ops;
pub mod template;
pub mod terminal;
pub mod timing;
pub mod trace;
pub mod unihan;
pub mod variation;
pub mod vertical;
pub mod vertical_kerning;
pub mod voice_learning;
pub mod weight;
pub mod weight_policy;
pub mod width_rules;
pub mod word_spacing;
pub mod words;
pub mod zones;

pub use aperture::{ApertureChange, ApertureSkipped, aperture_op};
pub use auto_kerning::{AutoKernRun, KERNING_WAITS_HINT, KerningState, auto_kern_run};
pub use background::{BackgroundTask, Commit, CommittingTask, Polled};
pub use cursive::{JOIN_ENGINE, JOINS_STALE_HINT, JoinState};
pub use distance::{Distance, DistanceAxis, Lever, OpticalSize, distance};
pub use editing::{
    Handle, Moved, add_point, delete_point, handles_of, move_handle, move_handle_alone,
    set_segment_curve,
};
pub use error::{Error, ErrorCode, NEWER_FORMAT_HINT, Result, unknown_member};
pub use expand::{DRAW_ENGINE, ExpandOptions, StrokeEnds, expand_glyph, expand_named, stroke_ends};
pub use han_evenness::{
    EvenChange, HanEvenness, HanGlyphMeasure, even_colour, even_colour_until, even_colour_watched,
    han_evenness,
};
pub use han_structure::LAYOUT_ENGINE;
pub use kern_check::{
    AlikePair, Answer, CheckKind, CheckPair, KernCheck, MarkRate, Reading, TextPairs, kern_check,
    kern_check_in, marks_of, text_pairs,
};
pub use kern_collisions::{HandCollision, collision_said, hand_back_ops, hand_collisions};
pub use kern_explain::{KernEntry, KernExplanation, explain_pair, left_alone_because};
pub use layout::{
    LaidOutGlyph, Layout, Typesetter, kern_entry, kern_value, layout_pair, layout_text,
    layout_text_in, layout_text_with,
};
pub use line_setting::LineSetting;
pub use lint::{Problem, check, licensing_warnings};
pub use measure::{
    FontMeasure, GlyphMeasure, InkAcross, InkRun, PercentileFan, TerminalMeasure, ink_across,
    measure_font, measure_glyph, measure_glyphs,
};
pub use model::*;
pub use ops::{Op, Reply, apply, derive_all_op, script_style_op};
pub use overhang::{Overhang, capital_overhangs, overhang_allowance};
pub use production_names::{is_postscript_name, name_for_code_point, production_names};
pub use qualities::{
    Aperture, Contrast, FontQualities, KerningFigure, MassCenter, Proportions, SetWidth,
    SidebearingRhythm, StemWeight, Stress, Terminals, qualities,
};
pub use reading_direction::{Direction, line_direction, reads_right_to_left};
pub use recent::RecentFonts;
pub use reference::{
    extract_strokes_keeping_reference, keep_reference, reference_dir, reference_file, reference_svg,
};
pub use remembered_review::RememberedReview;
pub use review::{
    CheckJob, CheckRow, FamilyFindings, Finding, FontReview, GlyphReview, GlyphReviews, Severity,
    check_rows, check_rows_of, font_findings, review_font, review_font_remembering, review_glyph,
    review_glyphs,
};
pub use score::{
    Blocker, Coverage, Proof, ProofResult, RhythmOutlier, RhythmSummary, Score, ScriptProofs,
    effective_target,
};
pub use session::{
    AsWritten, CarriedFrom, Change, EditHold, EntrySummary, FileStamps, FontStore, HistoryEntry,
    HistoryHead, KernMove, RecordedOp, Session, WaitNotice, hold_against_edits,
};
pub use settings::{Language, LanguageSource, NeighbourChoice, Settings};
pub use skeleton::{Extracted, extract_strokes, mismatch};
pub use spacing::KERN_MEASURE;
pub use spacing::{
    AutoKern, KernClasses, KernDecision, KernModel, KernPolicy, KernReasons, KernSuggestion,
    KernVote, PairKind, PairWhite, SUGGESTIONS_MOST, Spaced, SpacingRule, VOICE_FIT_MIN, VoiceFit,
    VoiceSource, auto_kern, auto_kern_with, clear_pair_op, configuration, effective_model,
    effective_voice, effective_voice_learned, explain_pairs_with, fit_voice, fit_voice_report,
    fit_voice_weighed, fit_voice_with, fit_voice_with_votes, font_rule, hand_pair_ops,
    hand_pair_values, kern_classes, kern_for, kern_meeting, kern_pairs_with, kern_votes_of,
    learn_voice, pair_whites_at, pair_whites_at_with, propagate_hand_pair, pull_pairs,
    representative, side_shape, sidebearings_for, sidebearings_of, space_font, stem_gap,
};
pub use suggest::{Suggestion, briefing, first_briefing, suggest};
pub use template::{Template, TemplateFrame, TemplateGlyph, TemplateSummary};
pub use trace::{Placement, outline_from_rings};
pub use variation::{
    DEFAULT_MASTER, Incompatible, drawn_as, interpolate, interpolate_glyph, interpolated_style,
    is_default_location, master_font, match_structures, variable_sources,
};
pub use vertical::{VerticalChange, VerticalForm, VerticalMetrics, vertical_metrics};
pub use voice_learning::VoiceLearning;
pub use word_spacing::{
    SidebearingFit, WordFit, WordPairs, count_words, even_sidebearings, even_words, trim_to_words,
    word_pairs,
};

/// Crate version, exposed so every surface reports the same number.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A stamp of this crate's sources and the locked dependencies (build.rs):
/// it moves with any change to the code, with no number raised by hand. A
/// result kept between runs and made by this code (a saved review, an
/// outline's stamp) names it, so another build never takes it for its own.
pub const SOURCES: &str = env!("LOVELETTER_FONT_SOURCES");
