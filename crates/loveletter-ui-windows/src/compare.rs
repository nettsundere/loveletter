//! The Compare With sheet: a reference font, then the distance table. It
//! is the table that `loveletter font distance --against <ttf>` prints:
//! for each quality, the normalised delta, its weighted share of the
//! total, and the command that changes it, with the total last. Under the
//! table, the preview's text is set in this font over the reference, as in
//! the picture that `loveletter render text --against` writes.

use std::path::Path;

use loveletter_render::{Scene, SceneOptions, layout_sha};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::panel::{Action, Open, Panel, Part};
use crate::shell::{Shell, plain_error};

/// The rows of the sheet, in their order.
const PATH: usize = 0;
const TABLE: usize = 1;
const PROOF: usize = 2;

/// What `font distance --against <reference>` prints, with the target's
/// weights: one quality to a line, and the total last.
fn distance_table(
    font: &loveletter_font::Font,
    reference: &Path,
) -> loveletter_font::Result<String> {
    let weights = font
        .target
        .as_ref()
        .map(|t| t.weights.clone())
        .unwrap_or_default();
    let distance = loveletter_compile::distance_to(
        font,
        reference,
        &weights,
        loveletter_font::OpticalSize::from_brief(&font.brief),
    )?;
    let lines: Vec<String> = distance
        .axes
        .iter()
        .map(|a| ids::distance_line(&a.quality, a.delta, a.weighted, &a.lever))
        .collect();
    Ok(ids::distance_value(
        &lines,
        distance.total,
        distance.characters,
    ))
}

/// The preview's text (or its default) in this font over the reference,
/// as `render text <text> --against <reference>` draws it, and the value
/// that names both lines.
fn proof_against(
    font: &loveletter_font::Font,
    text: &str,
    reference: &Path,
) -> loveletter_font::Result<(Scene, String)> {
    let proof =
        loveletter_compile::proof_against(font, text, reference, &SceneOptions::SHAPE, &[], None)?;
    let ours = layout_sha(font, &loveletter_font::layout_text(font, text));
    Ok((
        proof.scene,
        ids::proof_value(&ours, &proof.their_layout_sha),
    ))
}

fn compare(shell: &Shell, open: &Open) {
    let reference = std::path::PathBuf::from(open.text(PATH).trim());
    if reference.as_os_str().is_empty() {
        return open.say(tr!("Name the built font to compare against."));
    }
    let mut text = shell.preview_text();
    if text.is_empty() {
        text = ids::PREVIEW_DEFAULT_TEXT.to_owned();
    }
    let outcome = shell
        .of_font(|font| {
            distance_table(font, &reference)
                .and_then(|table| Ok((table, proof_against(font, &text, &reference)?)))
        })
        .unwrap_or_else(|| {
            Err(loveletter_font::Error::new(
                loveletter_font::ErrorCode::Usage,
                "no font is open",
            ))
        });
    match outcome {
        Ok((table, (scene, value))) => {
            open.say("");
            open.set_text(TABLE, &table);
            open.show_picture(PROOF, Some(scene), value);
        }
        Err(e) => {
            open.say(&plain_error(tr!("Could not compare"), &e));
            open.show_picture(PROOF, None, "-".to_owned());
        }
    }
}

/// Font › Compare With…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to compare it."));
        return;
    }
    // The sheet proposes the target's reference, when the font has one.
    let reference = shell
        .of_font(|font| font.target.as_ref().and_then(|t| t.reference.clone()))
        .flatten()
        .unwrap_or_default();
    let panel = Panel {
        sheet_id: ids::COMPARE_SHEET,
        title: tr!("Compare With").to_owned(),
        parts: vec![
            Part::Path {
                caption: tr!("Reference").to_owned(),
                id: ids::COMPARE_PATH,
                button_id: ids::COMPARE_CHOOSE,
                button_caption: tr!("Choose\u{2026}").to_owned(),
                kind: crate::panel::PathKind::Open,
            },
            Part::Text {
                caption: String::new(),
                id: ids::COMPARE_TABLE,
            },
            Part::Picture {
                id: ids::COMPARE_PROOF,
                words: tr!("This font over the reference").to_owned(),
                height: 150,
            },
        ],
        error_id: ids::COMPARE_ERROR,
        actions: vec![Action {
            id: ids::COMPARE_RUN,
            caption: tr!("Compare").to_owned(),
            help: String::new(),
        }],
        close_id: ids::COMPARE_CLOSE,
        close_caption: tr!("Close").to_owned(),
    };
    let made = crate::panel::show(
        &shell,
        panel,
        move |_, open| {
            open.set_field(PATH, &reference);
            open.show_picture(PROOF, None, "-".to_owned());
        },
        |_, _, _| {},
        |shell, open, _| compare(shell, open),
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Compare With sheet could not be shown: {e}"));
    }
}
