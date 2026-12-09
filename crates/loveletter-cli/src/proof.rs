//! `font proof`: every style of the family set into proof pages, kept in the
//! `.loveletter/proof/` folder of the font, and what moved since the last
//! proof. `--last` prints the report of the last proof without drawing.
//! `--against <built font>` sets the same items in that font and ranks them
//! by how much they differ.

use std::path::Path;

use loveletter_font::session::Session;
use loveletter_font::{Error, ErrorCode, Result};
use loveletter_format::UfoStore;
use loveletter_render::{
    CHANGED_SHARE, ProofReport, ProofStyle, last_proof, proof_folder, run_proof, run_proof_against,
    style_named,
};
use serde_json::Value;

use crate::commands::to_value;

pub(crate) fn proof(
    session: &Session<UfoStore>,
    only_this_style: bool,
    last: bool,
) -> Result<Value> {
    let family = loveletter_format::proof_family(session.store(), session.font(), only_this_style)?;
    let folder = proof_folder(&family.root);
    if last {
        return match last_proof(&folder)? {
            Some(report) => to_value(&report),
            None => Err(Error::new(ErrorCode::NotFound, "the font has no proof yet")
                .with_detail("folder", folder.display().to_string())
                .with_hint("Run `font proof` to draw one.")),
        };
    }
    let styles: Vec<ProofStyle<'_>> = family
        .styles
        .iter()
        .map(|(name, font)| ProofStyle { name, font })
        .collect();
    if styles
        .iter()
        .all(|s| s.font.glyphs.values().all(|g| g.unicodes.is_empty()))
    {
        return Err(Error::new(ErrorCode::Validation, "the font has no characters to proof")
            .with_hint("Add a script with `font add-template`, or glyphs with code points, then proof again."));
    }
    to_value(&run_proof(&styles, &folder)?)
}

/// `font proof --against <built font>`: the items of the proof set in this
/// font and in the built font, ranked by how much of their ink differs, with
/// a picture for each page that differs. The style compared is the one that
/// `--in-style` names, else the one that the name table of the built font
/// names, else the first style of the family.
pub(crate) fn proof_against(
    session: &Session<UfoStore>,
    only_this_style: bool,
    against: &Path,
    top: Option<usize>,
) -> Result<Value> {
    let family = loveletter_format::proof_family(session.store(), session.font(), only_this_style)?;
    let folder = proof_folder(&family.root);
    let styles: Vec<ProofStyle<'_>> = family
        .styles
        .iter()
        .map(|(name, font)| ProofStyle { name, font })
        .collect();
    let named = if only_this_style {
        Some(session.font().info.style_name.clone())
    } else {
        loveletter_compile::built_style_name(against)?
    };
    let style = style_named(&styles, named.as_deref())
        .ok_or_else(|| Error::new(ErrorCode::Validation, "the family has no style to proof"))?;
    let report = run_proof_against(
        style,
        against,
        loveletter_compile::reference_setting,
        &folder,
        top,
    )?;
    let mut value = to_value(&report)?;
    if let Value::Object(m) = &mut value {
        m.insert("next_step".into(), Value::String(next_step(&report)));
    }
    Ok(value)
}

/// What to do with the comparison, in plain words.
fn next_step(report: &ProofReport) -> String {
    let Some(against) = &report.against else {
        return String::new();
    };
    let file = &against.labels[1];
    let missing = match against.missing.len() {
        0 => String::new(),
        n => format!(
            " {n} items could not be set in {file} (characters it lacks: see `against.missing`)."
        ),
    };
    match (report.changed.first(), report.diffs.first()) {
        (Some(first), Some(picture)) => format!(
            "Open {picture}: the items framed on it differ from {file}; of the {} that differ, `{}` differs most ({:.0}% of its ink). Red is ink only {file} has, blue ink only {} has. The ranked list is `changed`, top first.{missing}",
            against.changed_count,
            first.text,
            first.share.unwrap_or(0.0) * 100.0,
            against.labels[0],
        ),
        _ => format!(
            "Nothing differs by more than {:.0}% of its ink: {file} sets every one of the {} items as {} does.{missing}",
            CHANGED_SHARE * 100.0,
            against.items,
            against.labels[0],
        ),
    }
}
