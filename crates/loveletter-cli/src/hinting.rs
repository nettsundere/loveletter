//! `font hint check` and the hinting step of `font build`.

use std::path::Path;

use loveletter_font::{Error, ErrorCode, Font, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::HintCommand;

/// Hint the font that was just built at `out` from the skeleton of `font`,
/// unless the caller asked not to. Returns the `hinting` part of the reply.
pub fn hint_built(font: &Font, out: &Path, hint: bool) -> Result<Value> {
    if !hint {
        return Ok(json!({
            "hinted": false,
            "note": "left unhinted (--no-hint); smoothing alone draws it at every size",
            "gasp": loveletter_compile::hinting::gasp_steps(false),
        }));
    }
    let report = loveletter_compile::hinting::hint_file(font, out)?;
    to_value(&report.summary())
}

pub fn hint_command(session: &Session<UfoStore>, cmd: HintCommand) -> Result<Value> {
    match cmd {
        HintCommand::Check { glyphs } => {
            let glyphs: Option<Vec<String>> = glyphs.map(crate::arguments::plain);
            let font = session.font();
            if let Some(names) = &glyphs
                && let Some(missing) = names.iter().find(|n| !font.glyphs.contains_key(*n))
            {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("the font has no glyph `{missing}`"),
                )
                .with_detail("glyph", missing.as_str())
                .with_hint("Run `glyph list` for the glyph names, or leave out --glyphs to check every glyph."));
            }
            let never = std::sync::atomic::AtomicBool::new(false);
            let checked = loveletter_compile::hinting::check(
                font,
                session.store().build_path(),
                &never,
                &|_, _| {},
            )?
            .ok_or_else(|| Error::new(ErrorCode::Internal, "the check stopped without a result"))?;
            let mut report = checked.report;
            if let Some(names) = &glyphs {
                report.glyphs.retain(|g| names.contains(&g.glyph));
            }
            to_value(&report)
        }
        HintCommand::Preview { glyph, out } => {
            let font = session.font();
            if !font.glyphs.contains_key(glyph.as_str()) {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("the font has no glyph `{glyph}`"),
                )
                .with_detail("glyph", glyph.as_str())
                .with_hint("Run `glyph list` for the glyph names."));
            }
            let never = std::sync::atomic::AtomicBool::new(false);
            let checked = loveletter_compile::hinting::check(
                font,
                session.store().build_path(),
                &never,
                &|_, _| {},
            )?
            .ok_or_else(|| Error::new(ErrorCode::Internal, "the check stopped without a result"))?;
            let built = loveletter_compile::built_names::BuiltNames::of(font);
            let png = loveletter_compile::hinting::preview_png(&checked.ttf, built.built(&glyph))?;
            std::fs::write(&out, &png).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot write {}: {e}", out.display()),
                )
                .with_hint("Pass --out a path in a folder you can write to.")
            })?;
            let row = checked.report.glyphs.iter().find(|g| g.glyph == glyph);
            Ok(json!({
                "path": out.display().to_string(),
                "glyph": glyph,
                "sizes": loveletter_compile::hinting::PREVIEW_SIZES,
                "zoom": loveletter_compile::hinting::PREVIEW_ZOOM,
                "rows": ["unhinted", "hinted"],
                "state": row.map(|r| r.state),
            }))
        }
    }
}

fn to_value<T: serde::Serialize>(v: &T) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}
