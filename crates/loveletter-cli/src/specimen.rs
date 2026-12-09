//! `font specimen --web <dir>`: the font as a browser sets it, from the real
//! built files. It comes with the CSS that a joined script needs and with a
//! page that checks itself. `font specimen --check <file>`: the rules in a
//! site's stylesheet that would space joined letters apart. The compiler
//! crate writes and reads both ([`loveletter_compile::web_specimen`]); this
//! module replies with what the compiler did.

use std::path::Path;

use loveletter_font::{Error, ErrorCode, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::to_value;

pub(crate) fn specimen(
    session: &Session<UfoStore>,
    web: Option<&Path>,
    style: Option<&str>,
    check: Option<&Path>,
) -> Result<Value> {
    let font = session.font();
    if let Some(file) = check {
        let text = std::fs::read_to_string(file).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot read {}: {e}", file.display()),
            )
            .with_detail("file", file.display().to_string())
            .with_hint("Pass a stylesheet (.css) or a page (.html) that exists.")
        })?;
        let findings = loveletter_compile::web_specimen::check_css(&text);
        let joined = loveletter_font::cursive::is_joined(font);
        let next = match (findings.is_empty(), joined) {
            (true, _) => "Nothing in it spaces letters apart or turns their joining features off.".to_owned(),
            (false, true) => format!(
                "Set each `fix` on the rules that hold this font's text ({} of them), or scope them away from it; `font specimen --web <dir>` writes a page that shows the joins as a browser sets them and warns while they are spaced.",
                findings.len()
            ),
            (false, false) => "The font does not join, so spacing only spaces its letters; the ligature findings still stop its ligatures.".to_owned(),
        };
        return Ok(json!({
            "file": file.display().to_string(),
            "joined": joined,
            "ok": findings.is_empty(),
            "findings": to_value(&findings)?,
            "next": next,
        }));
    }
    let Some(dir) = web else {
        return Err(Error::new(ErrorCode::Usage, "say what to do").with_hint(
            "Pass --web <folder> to write a specimen, or --check <site.css> to read a stylesheet.",
        ));
    };
    let specimen =
        loveletter_compile::web_specimen::write_specimen(session.store(), font, style, dir)?;
    let styles = specimen.styles();
    let several = styles.len() > 1;
    // When the folder holds several styles, each finding starts with the
    // name of its style.
    let whose = |s: &loveletter_compile::web_specimen::WebSpecimen| {
        if several {
            format!("{}: ", s.style)
        } else {
            String::new()
        }
    };
    let spaced = styles.iter().find(|s| !s.letter_spacing.is_empty());
    let open: Vec<&str> = styles
        .iter()
        .filter(|s| s.joins.as_ref().is_some_and(|j| !j.open.is_empty()))
        .map(|s| s.style.as_str())
        .collect();
    let page = specimen.page().display().to_string();
    let next = if let Some(s) = spaced {
        format!(
            "{}The font spaces its own joins: {}. Then open {page} in a browser.",
            whose(s),
            s.letter_spacing[0].fix,
        )
    } else if !open.is_empty() {
        format!(
            "Some joins do not meet in HarfBuzz (`joins.open`{}): run `font join check` and fix the pairs it names, then write the specimen again.",
            if several {
                format!(" in {}", open.join(", "))
            } else {
                String::new()
            }
        )
    } else if several {
        format!(
            "Open {page} in a browser: the family's {} styles side by side, each picked by its own @font-face rule as a site picks it, with a page per style beside it; every sample is set by the browser's own engine from these files, and the page warns if a style does not load or its CSS spaces the joined letters. `--style <name>` writes one style alone.",
            styles.len()
        )
    } else {
        format!(
            "Open {page} in a browser: the samples are set by its own engine from these files, as readers see them, and the page warns if its CSS spaces the joined letters. `font specimen --check <site.css>` reads a site's stylesheet the same way."
        )
    };
    let mut v = to_value(&specimen)?;
    if let Value::Object(m) = &mut v {
        m.insert("next".into(), json!(next));
    }
    Ok(v)
}
