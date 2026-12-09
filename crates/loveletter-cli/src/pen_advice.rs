//! `font pen advice`: loveletter measures a pen from the font's own loops and joins
//! (`loveletter_font::pen_advice`). The apps' Pen Advice sheet shows the same advice.

use loveletter_font::{Result, Session};
use loveletter_format::UfoStore;
use serde_json::Value;

/// The advice as JSON. Changes nothing in the font. The readings are kept
/// beside its history, so the next advice draws only what changed.
pub fn advice(session: &Session<UfoStore>) -> Result<Value> {
    use loveletter_font::FontStore;
    let advice = loveletter_font::pen_advice::advise_kept(
        session.font(),
        &|| false,
        Some(session.store().root()),
    )?;
    crate::commands::to_value(&advice)
}
