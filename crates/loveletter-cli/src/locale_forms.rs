//! Regional forms: the CLI half of `glyph set-locale-form` and `font
//! locales`. The ops come from the font crate
//! (`loveletter_font::locale_forms`), so the apps make exactly the same ops.
//! A form is an alternate under `locl`, like any other alternate.

use loveletter_font::locale_forms::{coverage, known, remove_locale_form_op, set_locale_form_op};
use loveletter_font::{Error, ErrorCode, Font, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::execute;

/// `glyph set-locale-form <glyph> --of <base> --locale <tag>`, or
/// `glyph set-locale-form <glyph> --remove`.
pub(crate) fn set_locale_form(
    session: &mut Session<UfoStore>,
    glyph: &str,
    of: Option<&str>,
    locale: Option<&str>,
    remove: bool,
    dry_run: bool,
) -> Result<Value> {
    let (op, change) = if remove {
        remove_locale_form_op(session.font(), glyph)?
    } else {
        let (Some(of), Some(locale)) = (of, locale) else {
            return Err(Error::new(
                ErrorCode::Usage,
                "say which glyph this one is a form of, and for which locale",
            )
            .with_detail("glyph", glyph)
            .with_hint(format!(
                "Pass both, as in `glyph set-locale-form {glyph} --of uni76F4 --locale ja`, or --remove to make it an ordinary glyph."
            )));
        };
        set_locale_form_op(session.font(), glyph, of, locale)?
    };
    let reply = execute(session, op, dry_run)?;
    let form = loveletter_font::locale_forms::form_of(session.font(), glyph);
    Ok(json!({
        "locale_form": form,
        "alternate": change,
        "reply": reply,
    }))
}

/// `font locales`: what the font covers for each locale, and every locale
/// that a form can be for.
pub(crate) fn locales_reply(font: &Font) -> Value {
    let covered = coverage(font);
    let hint = covered.is_empty().then_some(
        "The font has no regional forms yet: copy a glyph, change it, then `glyph set-locale-form <copy> --of <glyph> --locale ja` makes it the Japanese form.",
    );
    json!({
        "locales": covered,
        "known": known(),
        "hint": hint,
    })
}
