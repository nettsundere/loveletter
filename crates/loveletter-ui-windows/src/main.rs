//! Native Windows shell for loveletter: WinUI 3, the UI of the Windows App
//! SDK, through Microsoft's `windows-core` crate, with every control built
//! in code. A thin view over `loveletter-font`. On another system it builds
//! to a program that says where it runs.
#![cfg_attr(windows, windows_subsystem = "windows")]

/// The menu items that act at once, with no sheet.
#[cfg(windows)]
mod actions;
#[cfg(windows)]
mod add_features;
#[cfg(windows)]
mod add_template;
#[cfg(windows)]
mod alternate;
#[cfg(windows)]
mod app;
/// A question in a dialog, with a button for each answer.
#[cfg(windows)]
mod ask;
// Written by windows-bindgen from the Windows App SDK's metadata; see
// winappsdk-filter.txt and `cargo xtask winappsdk-bindings`.
#[cfg(windows)]
#[allow(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    dead_code,
    missing_debug_implementations,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unused_imports,
    unused_qualifications
)]
mod bindings;
/// Font › More Commands…: a form for a command, and a view of its reply.
#[cfg(windows)]
mod boxes;
#[cfg(windows)]
mod captions;
#[cfg(windows)]
mod check;
#[cfg(windows)]
mod command_sheet;
#[cfg(windows)]
mod compare;
#[cfg(windows)]
mod compare_chars;
#[cfg(windows)]
mod compare_text;
#[cfg(windows)]
mod compose_han;
/// A small form in a dialog, for the sheets that take one or two values.
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod export;
#[cfg(windows)]
mod form;
#[cfg(windows)]
mod glyph_grid;
#[cfg(windows)]
mod groups;
#[cfg(windows)]
mod hint_check;
#[cfg(windows)]
mod history;
#[cfg(windows)]
mod icon;
#[cfg(windows)]
mod identify;
#[cfg(windows)]
mod import_font;
#[cfg(windows)]
mod join_check;
#[cfg(windows)]
mod join_letters;
#[cfg(windows)]
mod kern_set;
#[cfg(windows)]
mod kern_voice;
#[cfg(windows)]
mod kerning_check;
#[cfg(windows)]
mod kerning_pairs;
#[cfg(windows)]
mod log;
/// Layouts as XAML markup, read at run time.
/// Work that takes seconds and ends in a write, with its dialog.
#[cfg(windows)]
mod long_work;
#[cfg(windows)]
mod marks;
#[cfg(windows)]
mod markup;
#[cfg(windows)]
mod masters;
#[cfg(windows)]
mod menus;
#[cfg(windows)]
mod new_font;
#[cfg(windows)]
mod notes;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod parts;
#[cfg(windows)]
mod pen_advice;
#[cfg(windows)]
mod picture;
#[cfg(windows)]
mod placements;
#[cfg(windows)]
mod preview_place;
#[cfg(windows)]
mod print_interop;
#[cfg(windows)]
mod print_sample;
#[cfg(windows)]
mod proof;
#[cfg(windows)]
mod reading;
#[cfg(windows)]
mod rebuild;
#[cfg(windows)]
mod references;
#[cfg(windows)]
mod release_web;
/// Lists whose rows WinUI builds only while they are in view.
#[cfg(windows)]
mod row_list;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod runtime_release;
#[cfg(windows)]
mod scene;
#[cfg(windows)]
mod settings;
/// The sheets of the menu items that take one or two values.
#[cfg(windows)]
mod sheets;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod spacing;
/// A line of text that Windows cuts where its place is too narrow.
#[cfg(windows)]
mod trimmed_text;
#[cfg(windows)]
mod web_specimen;
/// When a change was made, as Windows writes a time.
#[cfg(windows)]
mod when;

/// The app ends by returning from `main`. On Windows `std::process::exit`
/// ends the process at once (`ExitProcess`), and what the program registered
/// to run at its end is skipped. The coverage profile is written by such a
/// step: the first measured runs of the scenarios counted no line of the app.
fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    {
        // `run` answers 0 or 2.
        std::process::ExitCode::from(u8::try_from(app::run()).unwrap_or(1))
    }

    #[cfg(not(windows))]
    {
        eprintln!("The Loveletter WinUI app runs on Windows.");
        std::process::ExitCode::from(2)
    }
}
