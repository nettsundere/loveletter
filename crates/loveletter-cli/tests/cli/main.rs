//! The CLI's blackbox tests, as one test binary. Each module used to be a
//! test file of its own, and each file was a binary that linked the same
//! code again, with its own copy in the build folder. One binary links only
//! once.
//!
//! Every module keeps its own helpers, because the modules differ in what
//! they share. Most give their tests a throwaway config directory of their
//! own, so that one module's list of recent fonts never includes another
//! module's.
//!
//! Run one module's tests with `cargo test -p loveletter-cli --test cli
//! <module>::`.
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod a_left_side;
mod add_style_grid;
mod agent_surface;
mod alternates;
mod arabic;
mod baked_components;
mod baked_marks;
mod bare_hex_code_point;
mod batch_commands;
mod built_on_built;
mod check_italic_and_parts;
mod check_stale_outlines;
mod classification;
mod cli;
mod code_ligatures;
mod command_table;
mod compare;
mod compose_from_letter;
mod compose_han;
mod compose_han_all;
mod compose_han_missing;
mod concurrent;
mod cursive_vietnamese;
mod cut_exits;
mod cut_holds_its_line;
mod cyrillic_cursive_em;
mod dependents;
mod derive_joined;
mod devanagari;
mod doubled_ligatures;
mod drawn_twice;
mod european;
mod exact_undo;
mod exit_ink;
mod fit_leaves_line_ends;
mod fixtures;
mod format_number;
mod full_width;
mod glyph_copy;
mod glyph_diff;
mod glyph_flourish;
mod glyph_pack;
mod glyph_round_trip;
mod glyph_transform;
mod han_balance;
mod han_evenness;
mod han_frequency;
mod han_ids_extra;
mod han_redraw;
mod han_strokes;
mod han_styles;
mod hangul;
mod hinting;
mod history_record;
mod history_size;
mod history_when;
mod indic;
mod installed_copies;
mod japanese_forms;
mod join;
mod join_connect;
mod join_contact;
mod join_glyph;
mod join_layout_anchors;
mod join_low_forms;
mod join_marks;
mod join_mid;
mod join_readiness;
mod join_refuses;
mod join_robustness;
mod join_speed;
mod joined_bars;
mod joined_capitals;
mod joined_hands;
mod joined_ink;
mod joins_without_calt;
mod kana;
mod kazakh_cursive;
mod kept_build;
mod kern_compare;
mod kern_enclosed;
mod kern_list;
mod kern_marks;
mod kern_open_part;
mod kern_other_styles;
mod kern_preview;
mod kern_reference;
mod kern_shrink;
mod kern_try;
mod latin_signs;
mod legibility;
mod letter_evenness;
mod licensing;
mod ligature_kinds;
mod ligature_spacing;
mod likeness;
mod locale_forms;
mod lock_wait;
mod look_alike_advances;
mod marathi;
mod mark_forms;
mod match_family;
mod measure_against;
mod monospace_leaves_what_fits;
mod monospace_sidebearings;
mod monospace_weight;
mod narrow_where_crowded;
mod natural_variation;
mod neighbours;
mod one_side_in_a_cell;
mod outline_overrides;
mod outline_stamps;
mod overhang;
mod override_propagation;
mod overshoot_and_ink_traps;
mod papercuts;
mod paragraph_render;
mod part_ink;
mod parts;
mod pen_advice;
mod pens;
mod percentiles;
mod persian_urdu;
mod pointed;
mod print;
mod production_names;
mod proof;
mod proportional;
mod read_and_undo_shortcuts;
mod reader_turns;
mod reading_never_writes;
mod relatives;
mod render_location;
mod skeleton_fit;
// The readers are shell scripts, and the test signals the command.
#[cfg(unix)]
mod reading_read_stops;
mod reading_sheets;
mod readme;
mod rebuild;
mod rebuild_as_live;
mod rebuild_draws_once;
mod redraw_shows_changes;
mod refit_follows_widths;
mod release;
mod release_check;
mod release_web;
mod render_fixes;
mod render_rows;
mod repeat_variants;
mod review_ends_that_meet;
mod review_faults;
mod review_fix;
mod review_where_used;
mod round_dots;
mod run_seams;
mod save_changed;
mod schema_arguments;
mod score_cache;
mod script_entries;
mod script_spacing;
mod sea_of_love;
mod serif_ends;
mod shape_kinds;
mod size_budget;
mod space_slanted_joined;
mod spacing_parts;
mod speed;
mod steep_cut;
mod stretched_ends;
mod style_changes;
mod style_rejoins;
mod symbols;
mod template_review;
mod terminal;
mod terminals_measured;
mod test_files;
mod text_density;
mod timing_log;
mod undo_restores_exactly;
mod variable_build;
mod version_skew;
mod vertical;
mod vertical_kerning;
mod web_fonts;
mod web_specimen;
mod weight_inversion;
mod word_ligatures_on_grid;

/// The reply of `schema`, read once for every test in this binary: it is
/// the same for every call of one build, and a debug build takes seconds to
/// write it.
pub(crate) fn schema() -> serde_json::Value {
    static SCHEMA: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    SCHEMA
        .get_or_init(|| {
            let out = assert_cmd::Command::cargo_bin("loveletter")
                .expect("binary built by cargo test")
                .arg("schema")
                .assert()
                .success();
            let reply: serde_json::Value = serde_json::from_slice(&out.get_output().stdout)
                .expect("stdout is one JSON document");
            assert_eq!(reply["ok"], true, "{reply}");
            reply["result"].clone()
        })
        .clone()
}
