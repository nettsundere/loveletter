//! Native macOS shell for loveletter. A thin view over `loveletter-font`.
// The delegate's `define_class!` has grown past the default macro depth:
// every menu action is one method in it.
#![recursion_limit = "512"]

#[cfg(target_os = "macos")]
mod about;
#[cfg(target_os = "macos")]
mod add_features;
#[cfg(target_os = "macos")]
mod add_style;
#[cfg(target_os = "macos")]
mod add_template;
#[cfg(target_os = "macos")]
mod advance;
#[cfg(target_os = "macos")]
mod alert;
#[cfg(target_os = "macos")]
mod alternate;
#[cfg(target_os = "macos")]
mod anchors;
#[cfg(target_os = "macos")]
mod aperture;
#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod auto_kern;
#[cfg(target_os = "macos")]
mod auto_layout;
#[cfg(target_os = "macos")]
mod boxes;
#[cfg(target_os = "macos")]
mod cell;
#[cfg(target_os = "macos")]
mod check;
#[cfg(target_os = "macos")]
mod command_sheet;
#[cfg(target_os = "macos")]
mod compare;
#[cfg(target_os = "macos")]
mod compare_chars;
#[cfg(target_os = "macos")]
mod compare_text;
#[cfg(target_os = "macos")]
mod compose_han;
#[cfg(target_os = "macos")]
mod compose_ligatures;
#[cfg(target_os = "macos")]
mod compose_structure;
#[cfg(target_os = "macos")]
mod editor;
#[cfg(target_os = "macos")]
mod even_colour;
#[cfg(target_os = "macos")]
mod export;
#[cfg(target_os = "macos")]
mod form;
#[cfg(target_os = "macos")]
mod glyph_copy;
#[cfg(target_os = "macos")]
mod groups;
#[cfg(target_os = "macos")]
mod hint_check;
#[cfg(target_os = "macos")]
mod history;
#[cfg(target_os = "macos")]
mod import_font;
#[cfg(target_os = "macos")]
mod join_check;
#[cfg(target_os = "macos")]
mod join_letters;
#[cfg(target_os = "macos")]
mod kern;
#[cfg(target_os = "macos")]
mod kern_voice;
#[cfg(target_os = "macos")]
mod kerning_check;
#[cfg(target_os = "macos")]
mod kerning_pairs;
#[cfg(target_os = "macos")]
mod marks;
#[cfg(target_os = "macos")]
mod masters;
#[cfg(target_os = "macos")]
mod metrics;
#[cfg(target_os = "macos")]
mod monospace;
#[cfg(target_os = "macos")]
mod natural_variation;
#[cfg(target_os = "macos")]
mod new_font;
#[cfg(target_os = "macos")]
mod new_glyph;
#[cfg(target_os = "macos")]
mod notes;
#[cfg(target_os = "macos")]
mod overshoot;
#[cfg(target_os = "macos")]
mod overview;
#[cfg(target_os = "macos")]
mod parts;
#[cfg(target_os = "macos")]
mod pen_advice;
#[cfg(target_os = "macos")]
mod placements;
#[cfg(target_os = "macos")]
mod preview;
#[cfg(target_os = "macos")]
mod preview_place;
#[cfg(target_os = "macos")]
mod print_sample;
#[cfg(target_os = "macos")]
mod proof;
#[cfg(target_os = "macos")]
mod reading;
#[cfg(target_os = "macos")]
mod rebuild;
#[cfg(target_os = "macos")]
mod references;
#[cfg(target_os = "macos")]
mod release_web;
#[cfg(target_os = "macos")]
mod rename;
#[cfg(target_os = "macos")]
mod reordering;
#[cfg(target_os = "macos")]
mod sample_phrases;
#[cfg(target_os = "macos")]
mod settings;
#[cfg(target_os = "macos")]
mod shaping;
#[cfg(target_os = "macos")]
mod sidebearings;
#[cfg(target_os = "macos")]
mod spacing;
#[cfg(target_os = "macos")]
mod transform;
#[cfg(target_os = "macos")]
mod unicodes;
#[cfg(target_os = "macos")]
mod web_specimen;
#[cfg(target_os = "macos")]
mod when;

fn main() {
    #[cfg(target_os = "macos")]
    app::run();

    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("The Loveletter AppKit UI only runs on macOS.");
        std::process::exit(2);
    }
}
