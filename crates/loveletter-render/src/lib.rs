//! A draw list that does not depend on the device (`Scene`). The tiny-skia
//! rasterizer and both native canvases draw from it, so that every surface
//! draws the same picture.

mod ascii;
mod change_sheet;
mod likeness;
mod paragraph;
mod printers;
mod proof;
mod proof_against;
mod proof_pages;
mod raster;
mod rhythm;
mod sample_page;
mod scene;
mod vertical;

pub use ascii::{Counter, GlyphAscii, InkRun, glyph_ascii};
pub use change_sheet::{
    ChangeSheet, ChangedPicture, ReachedPictures, SHOWN_FROM, SheetPage, change_sheet_pages,
};
pub use likeness::{
    Difference, LIKENESS_FLOOR, Likeness, SheetPair, comparison_scene, differences, likeness_of,
};
pub use paragraph::{
    ParagraphLine, break_lines, break_lines_by, natural_line_height, paragraph_scene,
    pixel_line_height,
};
pub use printers::{
    PrinterAlert, PrinterState, PrinterStatus, parse_printer_states, printer_state, printer_states,
};
pub use proof::{Proof, ProofLine, ProofRow, StackedRows, proof_scene, rows_scene};
pub use proof_against::{
    Against, CHANGED_SHARE, MissingItem, ReferenceSetting, SetReference, last_proof_against,
    run_proof_against, style_named,
};
pub use proof_pages::{
    AgainstRequest, Cell, ChangedGlyph, ChangedItem, LARGE_SIZE, PROOF_SIZES, ProofItem, ProofJob,
    ProofPage, ProofReport, ProofRequest, ProofShown, ProofStyle, READING_SIZE, last_proof,
    proof_folder, run_proof,
};
pub use raster::{
    CORE_TEXT_CURVE, Placement, RasterOptions, Smoothing, draw_onto, placement, rasterize,
    rasterize_at, rasterize_png, rasterize_scaled,
};
pub use rhythm::{Evenness, GlyphRhythm, Rhythm, rhythm_of};
pub use sample_page::{
    PRINT_DPI, Paper, SamplePage, SampleRequest, SampleSet, SampleStyle, StyleSample, print_png,
    sample_pages,
};
pub use scene::{
    DrawCmd, GuideLabel, Paint, Role, Scene, SceneOptions, canvas_frame, context_scene,
    glyph_scene, guide_labels, ink_frame, layout_sha, neighbours_scene, outline_sha,
    reference_scene, scene_bounds, text_scene,
};
pub use vertical::{
    Column, break_columns, column_length, column_pair_scene, column_scene, column_sha, columns_sha,
    layouts_sha,
};
