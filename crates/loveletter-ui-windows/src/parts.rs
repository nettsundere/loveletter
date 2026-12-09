//! The Parts in Glyph sheet (Glyph › Parts in Glyph…). It lists the other
//! glyphs that the glyph is built from (marks aside) and how each is
//! drawn: its skeleton with this glyph's pen, or its outline as it is. A
//! person can add a glyph as a part at the X and Y given, with the scale
//! and turn asked, or link to a glyph whole. The chosen part can be taken
//! out or detached. Add Part, Link, Remove and Detach make the same ops as
//! `glyph add-part`, `glyph link`, `glyph remove-part` and
//! `glyph detach --part`, one undo step each. The sheet stays up so that a
//! person can build a glyph from several parts.
//!
//! Font › Link Look-alikes is here too: `font link-lookalikes`, one step.

use loveletter_font::Font;
use loveletter_font::parts::{
    PartDrawn, add_part_op, detach_op, is_mark, link_op, part_drawn, remove_part_op,
};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::panel::{Action, Open, Panel, Part, field};
use crate::shell::Shell;

/// The rows of the sheet, in their order.
const LIST: usize = 0;
const SOURCE: usize = 1;
const X: usize = 2;
const Y: usize = 3;
const SCALE: usize = 4;
const ROTATE: usize = 5;

/// The buttons, in the Windows order: what adds comes first.
const ACTIONS: [ids::PartAction; 4] = [
    ids::PartAction::Added,
    ids::PartAction::Linked,
    ids::PartAction::Detached,
    ids::PartAction::Removed,
];

/// One part as the list shows it: the glyph placed, where its origin is,
/// and how it is drawn.
struct Placed {
    base: String,
    x: f64,
    y: f64,
    drawn: PartDrawn,
}

fn placed(font: &Font, glyph: &str) -> Vec<Placed> {
    font.glyph(glyph)
        .map(|g| {
            g.components
                .iter()
                .filter(|c| !is_mark(font, &c.base))
                .map(|c| Placed {
                    base: c.base.clone(),
                    x: c.transform[4],
                    y: c.transform[5],
                    drawn: part_drawn(font, g, c).0,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Show the glyph's parts in the list, and offer Remove and Detach while
/// there is a part to choose.
fn fill(shell: &Shell, open: &Open, glyph: &str) -> Vec<Placed> {
    let parts = shell
        .of_font(|font| placed(font, glyph))
        .unwrap_or_default();
    let items: Vec<String> = if parts.is_empty() {
        vec![tr!("No parts").to_owned()]
    } else {
        parts
            .iter()
            .map(|p| ids::part_item(&p.base, p.x, p.y, p.drawn))
            .collect()
    };
    open.set_items(LIST, &items, 0, !parts.is_empty());
    for (i, action) in ACTIONS.iter().enumerate() {
        if matches!(action, ids::PartAction::Removed | ids::PartAction::Detached) {
            open.offer(i, !parts.is_empty());
        }
    }
    parts
}

/// Read where the part goes, its scale and its turn from the fields. An
/// empty field means 0, or 1 for the scale.
fn read(open: &Open) -> Result<((f64, f64), f64, f64), String> {
    let number = |part: usize, caption: &str| {
        let text = open.text(part);
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        text.replace(',', ".")
            .parse::<f64>()
            .map(Some)
            .map_err(|_| {
                trf!(
                    "Write {} as a number.",
                    caption.trim_end_matches([':', '：'])
                )
            })
    };
    let x = number(X, tr!("X:"))?.unwrap_or(0.0);
    let y = number(Y, tr!("Y:"))?.unwrap_or(0.0);
    let (scale, rotate) =
        ids::part_scale_and_turn(number(SCALE, tr!("Scale:")), number(ROTATE, tr!("Rotate:")))?;
    Ok(((x, y), scale, rotate))
}

fn change(shell: &Shell, open: &Open, glyph: &str, action: ids::PartAction) {
    let failed = tr!("Could not change the parts");
    let (op, part) = match action {
        ids::PartAction::Added | ids::PartAction::Linked => {
            let source = open.text(SOURCE).trim().to_owned();
            if source.is_empty() {
                return open.say(tr!("Name a glyph to add or link to."));
            }
            let op = if action == ids::PartAction::Added {
                let (at, scale, rotate) = match read(open) {
                    Ok(read) => read,
                    Err(words) => return open.say(&words),
                };
                shell.of_font(|font| add_part_op(font, glyph, &source, at, scale, rotate))
            } else {
                shell.of_font(|font| link_op(font, glyph, &source).map(|(op, _)| op))
            };
            (op, source)
        }
        ids::PartAction::Removed | ids::PartAction::Detached => {
            // The list is read from the font as it is now: an agent may
            // have changed the parts since the sheet last showed them.
            let parts = shell
                .of_font(|font| placed(font, glyph))
                .unwrap_or_default();
            let Some(part) = parts.get(open.chosen(LIST)) else {
                return open.say(tr!("Choose a part first."));
            };
            let base = part.base.clone();
            let op = shell.of_font(|font| {
                if action == ids::PartAction::Removed {
                    remove_part_op(font, glyph, &base)
                } else {
                    detach_op(font, glyph, Some(&base))
                }
            });
            (op, base)
        }
    };
    let op = match op {
        Some(Ok(op)) => op,
        Some(Err(e)) => return open.say(&crate::shell::plain_error(failed, &e)),
        None => return,
    };
    match shell.op_execute(op, failed) {
        Ok(()) => {
            shell.set_last_change(&ids::part_line(action, &part, glyph));
            open.say("");
            fill(shell, open, glyph);
        }
        Err(words) => open.say(&words),
    }
}

/// Glyph › Parts in Glyph…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some(glyph) = shell.field_glyph_name() else {
        return;
    };
    // For a look-alike, the sheet suggests the letter that it is drawn like.
    let suggested = shell
        .of_font(|font| {
            font.glyph(&glyph)
                .ok()
                .and_then(|g| loveletter_font::look_alikes::source_glyph(font, g))
                .map(|g| g.name.clone())
        })
        .flatten()
        .unwrap_or_default();
    let mut scale = field(tr!("Scale:"), ids::PARTS_SCALE, "1");
    if let Part::Field { help, .. } = &mut scale {
        *help = tr!(
            "Scaled or turned, a part is drawn from its skeleton with this glyph's pen, at the font's weight"
        )
        .to_owned();
    }
    let action = |id: &'static str, caption: &str, help: &str| Action {
        id,
        caption: caption.to_owned(),
        help: help.to_owned(),
    };
    let panel = Panel {
        sheet_id: ids::PARTS_SHEET,
        title: tr!("Parts in Glyph").to_owned(),
        parts: vec![
            Part::Choice {
                caption: tr!("Parts:").to_owned(),
                id: ids::PARTS_LIST,
            },
            Part::Field {
                caption: tr!("Glyph:").to_owned(),
                id: ids::PARTS_GLYPH,
                start: suggested,
                placeholder: String::new(),
                help: String::new(),
            },
            field(tr!("X:"), ids::PARTS_X, "0"),
            field(tr!("Y:"), ids::PARTS_Y, "0"),
            scale,
            field(tr!("Rotate:"), ids::PARTS_ROTATE, "0"),
        ],
        error_id: ids::PARTS_ERROR,
        actions: vec![
            action(ids::PARTS_ADD, tr!("Add Part"), ""),
            action(
                ids::PARTS_LINK,
                tr!("Link"),
                tr!(
                    "Draw this glyph as the chosen glyph, placed whole; it follows every change to it"
                ),
            ),
            action(
                ids::PARTS_DETACH,
                tr!("Detach"),
                tr!("Copy the chosen part in as this glyph's own strokes, to draw it its own way"),
            ),
            action(ids::PARTS_REMOVE, tr!("Remove"), ""),
        ],
        close_id: ids::PARTS_DONE,
        close_caption: tr!("Done").to_owned(),
    };
    let (shown, named) = (glyph.clone(), glyph);
    let made = crate::panel::show(
        &shell,
        panel,
        move |shell, open| {
            fill(shell, open, &shown);
        },
        |_, _, _| {},
        move |shell, open, pressed| {
            if let Some(action) = ACTIONS.get(pressed) {
                change(shell, open, &named, *action);
            }
        },
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Parts sheet could not be shown: {e}"));
    }
}

/// Font › Link Look-alikes: what `font link-lookalikes` does, one undo
/// step. The status line reports how many were linked and which ones are
/// drawn their own way.
pub fn link_look_alikes() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let failed = tr!("Could not link the look-alikes");
    let Some(found) = shell.of_font(loveletter_font::look_alikes::link_look_alikes) else {
        return;
    };
    let found = match found {
        Ok(found) => found,
        Err(e) => return shell.set_status(&crate::shell::plain_error(failed, &e)),
    };
    let different: Vec<String> = found.different.iter().map(|d| d.glyph.clone()).collect();
    if let Some(op) = found.op
        && let Err(words) = shell.op_execute(op, failed)
    {
        return shell.set_status(&words);
    }
    shell.set_status(&ids::look_alikes_line(found.linked.len(), &different));
}
