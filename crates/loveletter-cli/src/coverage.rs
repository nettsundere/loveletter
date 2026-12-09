//! `font coverage`: how much of each target script the font draws. For
//! Han, kana and Hangul, it also reports the bands of the lists that
//! loveletter measures the font's writing against, with their missing
//! characters. Those lists are Chinese frequency and the 通用规范汉字表;
//! Japanese kana, 常用漢字 and 人名用漢字; Korean syllables and 교육용 기초 한자.
//! A person may also give their own frequency list, which `font score` and
//! `font coverage` take instead, for one command or saved with the font.

use std::path::Path;

use loveletter_font::Op;
use loveletter_font::han_frequency::{
    FrequencyList, HanFrequency, SavedFrequencyList, applies, read_frequency_file,
};
use loveletter_font::score::{coverage as script_coverage, effective_target, script_of_char};
use loveletter_font::{Error, ErrorCode, Font, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::execute;

fn to_value<T: serde::Serialize>(v: &T) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// The person's list, when they passed one.
pub(crate) fn frequency_list(path: Option<&Path>) -> Result<Option<FrequencyList>> {
    path.map(read_frequency_file).transpose()
}

/// The list saved with the font, by name and length, for `font info` and
/// for the replies of the commands that change it. The characters
/// themselves stay in the font.
pub(crate) fn saved_summary(font: &Font) -> Option<Value> {
    font.frequency_list
        .as_ref()
        .map(|l| json!({ "name": l.name, "characters": l.characters.chars().count() }))
}

/// What a `font coverage` call asks for besides the report: a list for this
/// command, a list to save with the font, or forgetting the saved list.
pub(crate) struct CoverageRequest<'a> {
    pub frequency_file: Option<&'a Path>,
    pub save_frequency: Option<&'a Path>,
    pub clear_frequency: bool,
    pub limit: usize,
}

/// `font coverage [--frequency-file <path> | --save-frequency <path> |
/// --clear-frequency] [--limit <n>]`.
pub(crate) fn coverage_command(
    session: &mut Session<UfoStore>,
    request: &CoverageRequest,
    dry_run: bool,
) -> Result<Value> {
    let change = if let Some(path) = request.save_frequency {
        let list = read_frequency_file(path)?;
        Some((
            Op::SetFrequencyList {
                list: Some(SavedFrequencyList::from_list(&list)),
            },
            Some(list),
        ))
    } else if request.clear_frequency {
        if session.font().frequency_list.is_none() {
            return Err(Error::new(
                ErrorCode::Validation,
                "the font keeps no frequency list of its own",
            )
            .with_hint(
                "It is judged on the built-in lists already; `font coverage --save-frequency \
                 <file>` saves one.",
            ));
        }
        Some((Op::SetFrequencyList { list: None }, None))
    } else {
        None
    };
    let Some((op, list)) = change else {
        let list = frequency_list(request.frequency_file)?;
        return coverage(session.font(), list.as_ref(), request.limit);
    };
    let reply = execute(session, op, dry_run)?;
    // A dry run leaves the font as it was, but the command still measures on
    // the list that the font would keep.
    let mut v = match (&list, dry_run) {
        (Some(l), true) => coverage(session.font(), Some(l), request.limit)?,
        _ => coverage(session.font(), None, request.limit)?,
    };
    v["reply"] = reply;
    // The list that the font keeps now (or would keep, on a dry run), by name
    // and length. It is null once the list is cleared.
    v["saved"] = list.as_ref().map_or(Value::Null, |l| {
        json!({ "name": SavedFrequencyList::from_list(l).name, "characters": l.characters.len() })
    });
    if let Some(l) = &list
        && l.repeated > 0
    {
        v["repeated"] = json!(l.repeated);
    }
    Ok(v)
}

/// The report on `list`, or on the list that the font keeps, or on the
/// built-in lists for the scripts that the font writes.
pub(crate) fn coverage(font: &Font, list: Option<&FrequencyList>, limit: usize) -> Result<Value> {
    let target = effective_target(font);
    let mut v = json!({ "scripts": to_value(&script_coverage(font, &target.scripts)?)? });
    if list.is_none() && !applies(font, &target.scripts) {
        v["hint"] = json!(
            "The frequency bands are for Chinese, Japanese and Korean: this font neither \
             targets Han, kana or Hangul nor draws them. `font set-target --scripts han` (or \
             kana, or hangul, with the font's other scripts) asks for them, or pass \
             --frequency-file with your own list, most frequent first."
        );
        return Ok(v);
    }
    let frequency = HanFrequency::of(font, list, limit);
    let first = frequency
        .bands
        .iter()
        .flat_map(|b| b.missing.first())
        .min_by_key(|m| m.rank);
    if let Some(m) = first {
        let mut about = vec![m.code_point.clone()];
        if let Some(s) = m.strokes {
            about.push(format!("{s} strokes"));
        }
        if let Some(r) = m.radical {
            about.push(format!("radical {r}"));
        }
        let add = format!(
            "`glyph new {} --unicode {} --advance {}`",
            m.glyph, m.code_point, font.metrics.upm
        );
        v["next"] = json!(match script_of_char(m.ch) {
            Some("hangul") => format!(
                "The first syllable the font lacks is {} ({}): `font compose --hangul common` \
                 composes every missing syllable of KS X 1001 from the font's jamo.",
                m.ch,
                about.join(", ")
            ),
            Some("han") => format!(
                "The first character the font lacks is {} ({}): add it with {add}, then draw \
                 it or `glyph compose {} --ids <structure>`. Each band's `radicals` names the \
                 parts most of its missing characters share: one drawn serves them all \
                 through `font compose`.",
                m.ch,
                about.join(", "),
                m.glyph
            ),
            _ => format!(
                "The first character the font lacks is {} ({}): add it with {add}, then draw \
                 it.",
                m.ch,
                about.join(", ")
            ),
        });
    }
    v["frequency"] = to_value(&frequency)?;
    Ok(v)
}
