//! `font legibility` and the legibility part of `font join check`. The
//! reading itself happens in `loveletter_compile::legibility`, which the apps
//! also use.

use loveletter_compile::legibility::ReadOptions;
use loveletter_font::legibility::Legibility;
use loveletter_font::{Font, Result};
use serde_json::{Value, json};

/// Set the test words (the built-in ones and `extra`) and every letter of
/// the font on its own, and score how well the recogniser reads them.
pub fn legibility(font: &Font, extra: &[String], opts: &ReadOptions) -> Result<Legibility> {
    loveletter_compile::legibility::read_back_with(font, extra, opts)
}

/// The legibility part of the `font join check` reply. It holds what
/// `font legibility` replies or, where no recogniser can run, the reason.
/// The geometry check never fails because no recogniser is available.
pub fn for_join_check(font: &Font) -> Value {
    match legibility(font, &[], &ReadOptions::default()) {
        Ok(l) => json!(l),
        Err(e) => json!({ "unavailable": e.message, "hint": e.hint }),
    }
}
