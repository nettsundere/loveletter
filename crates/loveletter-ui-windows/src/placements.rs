//! The Marks in Glyph sheet (Glyph › Marks in Glyph…) shows three things:
//! the glyph's placed marks as items to choose, where the chosen one sits
//! (X, Y, scale, turn), and a mark to place anew. Place, Move and Remove
//! make the same ops that `glyph place-mark`, a moved placement and
//! `glyph remove-mark` make, one undo step each. The sheet stays open so
//! that a person can place several marks.

use loveletter_font::shapes::{
    Placement, mark_list, move_placement_op, place_mark_op, placements, remove_placements_op,
};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::panel::{Action, Open, Panel, Part, field};
use crate::shell::Shell;

/// The rows of the sheet, in their order.
const LIST: usize = 0;
const X: usize = 1;
const Y: usize = 2;
const SCALE: usize = 3;
const ROTATE: usize = 4;
const MARK: usize = 5;

/// The buttons, in their order.
const ACTIONS: [ids::PlacementAction; 3] = [
    ids::PlacementAction::Placed,
    ids::PlacementAction::Moved,
    ids::PlacementAction::Removed,
];

/// The glyph's placed marks and the font's marks, as the font has them now.
fn read_font(shell: &Shell, glyph: &str) -> (Vec<Placement>, Vec<String>) {
    shell
        .of_font(|font| {
            (
                placements(font, glyph).unwrap_or_default(),
                mark_list(font).into_iter().map(|m| m.name).collect(),
            )
        })
        .unwrap_or_default()
}

/// Write where `p` sits into the fields.
fn show_placement(open: &Open, p: &Placement) {
    open.set_field(X, &ids::tidy_number(p.x));
    open.set_field(Y, &ids::tidy_number(p.y));
    open.set_field(SCALE, &ids::tidy_number(p.scale));
    open.set_field(ROTATE, &ids::tidy_number(p.rotate_deg));
}

/// Show the glyph's placed marks and the font's marks. When `select` is
/// given, choose the placement at that component.
fn fill(shell: &Shell, open: &Open, glyph: &str, select: Option<usize>) {
    let before = read_marks_choice(shell, open);
    let (placed, marks) = read_font(shell, glyph);
    let items: Vec<String> = if placed.is_empty() {
        vec![tr!("No marks placed").to_owned()]
    } else {
        placed
            .iter()
            .map(|p| ids::placement_item(&p.mark, p.x, p.y, p.scale, p.rotate_deg))
            .collect()
    };
    let chosen = select
        .and_then(|i| placed.iter().position(|p| p.index == i))
        .unwrap_or(0);
    open.set_items(LIST, &items, chosen, !placed.is_empty());
    // Move and Remove need a placed mark; Place needs a mark to place.
    open.offer(1, !placed.is_empty());
    open.offer(2, !placed.is_empty());
    let kept = before
        .and_then(|name| marks.iter().position(|m| *m == name))
        .unwrap_or(0);
    open.set_items(MARK, &marks, kept, !marks.is_empty());
    open.offer(0, !marks.is_empty());
    if let Some(p) = placed.get(chosen) {
        show_placement(open, p);
    }
    open.say(if marks.is_empty() {
        tr!("Define a mark first with Font \u{203a} Marks\u{2026}")
    } else {
        ""
    });
}

/// The mark that the Mark list shows.
fn read_marks_choice(shell: &Shell, open: &Open) -> Option<String> {
    shell
        .of_font(|font| {
            mark_list(font)
                .into_iter()
                .map(|m| m.name)
                .collect::<Vec<_>>()
        })
        .and_then(|marks| marks.get(open.chosen(MARK)).cloned())
}

fn read(open: &Open) -> Result<((f64, f64), f64, f64), String> {
    let number = |part: usize, caption: &str, empty: Option<f64>| {
        let text = open.text(part);
        let text = text.trim();
        if text.is_empty()
            && let Some(v) = empty
        {
            return Ok(v);
        }
        text.replace(',', ".").parse::<f64>().map_err(|_| {
            trf!(
                "Write {} as a number.",
                caption.trim_end_matches([':', '：'])
            )
        })
    };
    let x = number(X, tr!("X:"), None)?;
    let y = number(Y, tr!("Y:"), None)?;
    let scale = number(SCALE, tr!("Scale:"), Some(1.0))?;
    let rotate = number(ROTATE, tr!("Rotate:"), Some(0.0))?;
    Ok(((x, y), scale, rotate))
}

fn change(shell: &Shell, open: &Open, glyph: &str, action: ids::PlacementAction) {
    let failed = tr!("Could not place the mark");
    let (placed, _) = read_font(shell, glyph);
    let (op, mark, select) = match action {
        ids::PlacementAction::Placed => {
            let Some(mark) = read_marks_choice(shell, open) else {
                return open.say(tr!("Define a mark first with Font \u{203a} Marks\u{2026}"));
            };
            let (at, scale, rotate) = match read(open) {
                Ok(read) => read,
                Err(words) => return open.say(&words),
            };
            let op = shell.of_font(|font| {
                let next = font.glyph(glyph).map_or(0, |g| g.components.len());
                place_mark_op(font, glyph, &mark, at, scale, rotate).map(|op| (op, next))
            });
            match op {
                Some(Ok((op, next))) => (op, mark, Some(next)),
                Some(Err(e)) => return open.say(&crate::shell::plain_error(failed, &e)),
                None => return,
            }
        }
        ids::PlacementAction::Moved | ids::PlacementAction::Removed => {
            let Some(p) = placed.get(open.chosen(LIST)).cloned() else {
                return open.say(tr!("Choose a placed mark first."));
            };
            let op = if action == ids::PlacementAction::Moved {
                let (at, scale, rotate) = match read(open) {
                    Ok(read) => read,
                    Err(words) => return open.say(&words),
                };
                shell.of_font(|font| move_placement_op(font, glyph, p.index, at, scale, rotate))
            } else {
                shell.of_font(|font| remove_placements_op(font, glyph, &[p.index]))
            };
            let select = (action == ids::PlacementAction::Moved).then_some(p.index);
            match op {
                Some(Ok(op)) => (op, p.mark, select),
                Some(Err(e)) => return open.say(&crate::shell::plain_error(failed, &e)),
                None => return,
            }
        }
    };
    match shell.op_execute(op, failed) {
        Ok(()) => {
            shell.set_last_change(&ids::placement_line(action, &mark, glyph));
            fill(shell, open, glyph, select);
        }
        Err(words) => open.say(&words),
    }
}

/// Glyph › Marks in Glyph…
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
    let action = |id: &'static str, caption: &str| Action {
        id,
        caption: caption.to_owned(),
        help: String::new(),
    };
    let panel = Panel {
        sheet_id: ids::PLACEMENTS_SHEET,
        title: tr!("Marks in Glyph").to_owned(),
        parts: vec![
            Part::Choice {
                caption: tr!("Placed:").to_owned(),
                id: ids::PLACEMENTS_LIST,
            },
            field(tr!("X:"), ids::PLACEMENTS_X, ""),
            field(tr!("Y:"), ids::PLACEMENTS_Y, ""),
            field(tr!("Scale:"), ids::PLACEMENTS_SCALE, "1"),
            field(tr!("Rotate:"), ids::PLACEMENTS_ROTATE, "0"),
            Part::Choice {
                caption: tr!("Mark:").to_owned(),
                id: ids::PLACEMENTS_MARK,
            },
        ],
        error_id: ids::PLACEMENTS_ERROR,
        actions: vec![
            action(ids::PLACEMENTS_PLACE, tr!("Place")),
            action(ids::PLACEMENTS_MOVE, tr!("Move")),
            action(ids::PLACEMENTS_REMOVE, tr!("Remove")),
        ],
        close_id: ids::PLACEMENTS_DONE,
        close_caption: tr!("Done").to_owned(),
    };
    let (first, listed, named) = (glyph.clone(), glyph.clone(), glyph);
    let made = crate::panel::show(
        &shell,
        panel,
        move |shell, open| fill(shell, open, &first, None),
        // Choosing a placed mark shows where it sits.
        move |shell, open, part| {
            if part == LIST
                && let Some(p) = read_font(shell, &listed).0.get(open.chosen(LIST))
            {
                show_placement(open, p);
            }
        },
        move |shell, open, pressed| {
            if let Some(action) = ACTIONS.get(pressed) {
                change(shell, open, &named, *action);
            }
        },
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Marks in Glyph sheet could not be shown: {e}"));
    }
}
