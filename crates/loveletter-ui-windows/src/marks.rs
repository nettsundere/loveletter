//! The Marks sheet (Font › Marks…): choose a mark or start a new one, set
//! its kind and the kind's numbers, and see the glyphs that place it.
//! Apply makes the same op that `loveletter font mark set` makes. Every
//! glyph that places the mark then changes with it, in one undo step. For
//! a mark with several shapes, the sheet shows and edits the first shape;
//! the others stay as they are.

use std::rc::Rc;

use loveletter_font::Shape;
use loveletter_font::shapes::{MarkInfo, mark_delete_op, mark_list, mark_set_op, placed_in};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::panel::{Action, Open, Panel, Part, field};
use crate::shell::Shell;

/// The rows of the sheet, in their order. The kind's numbers follow the
/// kind, four of them.
const MARK: usize = 0;
const NAME: usize = 1;
const KIND: usize = 2;
const PARAMS: usize = 3;
const USED: usize = 7;

/// The sheet's buttons, in their order: Apply, then Delete Mark.
const APPLY: usize = 0;
const DELETE: usize = 1;

fn kind(open: &Open) -> &'static str {
    ids::MARK_KINDS
        .get(open.chosen(KIND))
        .copied()
        .unwrap_or("drop")
}

/// Caption the four number fields for the kind that the sheet shows. A
/// field that the kind has no number for is greyed out and emptied.
fn show_kind(open: &Open) {
    for (i, caption) in ids::mark_param_captions(kind(open)).into_iter().enumerate() {
        open.recaption(PARAMS + i, caption.unwrap_or(""), caption.is_some());
        if caption.is_none() {
            open.set_field(PARAMS + i, "");
        }
    }
}

/// Show `mark` in the fields, or a new mark's empty fields.
fn fill(open: &Open, mark: Option<&MarkInfo>) {
    open.set_field(NAME, mark.map_or("", |m| m.name.as_str()));
    let shape = mark.and_then(|m| m.shapes.first());
    let (kind, values) = shape.map_or(("drop", [None; 4]), Shape::params);
    open.choose(
        KIND,
        ids::MARK_KINDS.iter().position(|k| *k == kind).unwrap_or(0),
    );
    show_kind(open);
    for (i, v) in values.into_iter().enumerate() {
        open.set_field(PARAMS + i, &v.map(ids::tidy_number).unwrap_or_default());
    }
    let used: &[String] = mark.map_or(&[], |m| m.placed_in.as_slice());
    open.set_text(USED, &ids::mark_used_in(used));
    // Only a mark that exists and that no glyph places can go.
    open.offer(DELETE, mark.is_some() && used.is_empty());
    open.say("");
}

/// The mark that the Mark list shows; the first item is a new mark.
fn chosen<'a>(open: &Open, marks: &'a [MarkInfo]) -> Option<&'a MarkInfo> {
    let i = open.chosen(MARK);
    (i > 0).then(|| marks.get(i - 1)).flatten()
}

fn read(open: &Open) -> Result<(String, &'static str, [Option<f64>; 4]), String> {
    let name = open.text(NAME).trim().to_owned();
    if name.is_empty() {
        return Err(tr!("Name the mark.").to_owned());
    }
    let mut values = [None; 4];
    for (i, caption) in ids::mark_param_captions(kind(open)).into_iter().enumerate() {
        let Some(caption) = caption else {
            continue;
        };
        let text = open.text(PARAMS + i);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        values[i] = Some(text.replace(',', ".").parse::<f64>().map_err(|_| {
            trf!(
                "Write {} as a number.",
                caption.trim_end_matches([':', '：'])
            )
        })?);
    }
    Ok((name, kind(open), values))
}

fn apply(shell: &Shell, open: &Open) {
    let (name, kind, values) = match read(open) {
        Ok(read) => read,
        Err(words) => return open.say(&words),
    };
    let failed = tr!("Could not set the mark");
    let op = shell.of_font(|font| {
        let existing: Vec<Shape> = mark_list(font)
            .into_iter()
            .find(|m| m.name == name)
            .map(|m| m.shapes)
            .unwrap_or_default();
        Shape::with_params(kind, values, existing.first()).and_then(|first| {
            let mut shapes = existing.clone();
            match shapes.first_mut() {
                Some(s) => *s = first,
                None => shapes.push(first),
            }
            mark_set_op(font, &name, shapes)
        })
    });
    let outcome = match op {
        Some(Ok(op)) => shell.op_execute(op, failed),
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
        None => return,
    };
    match outcome {
        Ok(()) => {
            let users = shell
                .of_font(|font| placed_in(font, &loveletter_font::mark_glyph_name(&name)))
                .unwrap_or_default();
            shell.set_last_change(&ids::mark_set_line(&name, &users));
            open.close();
        }
        Err(words) => open.say(&words),
    }
}

/// Delete Mark: the op that `font mark delete` makes, for the chosen mark,
/// which no glyph places.
fn delete(shell: &Shell, open: &Open, marks: &[MarkInfo]) {
    let Some(name) = chosen(open, marks).map(|m| m.name.clone()) else {
        return;
    };
    let failed = tr!("Could not delete the mark");
    let outcome = match shell.of_font(|font| mark_delete_op(font, &name)) {
        Some(Ok(op)) => shell.op_execute(op, failed),
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
        None => return,
    };
    match outcome {
        Ok(()) => {
            shell.set_last_change(&ids::mark_deleted_line(&name));
            open.close();
        }
        Err(words) => open.say(&words),
    }
}

/// Font › Marks…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some(marks) = shell.of_font(mark_list) else {
        return;
    };
    let marks = Rc::new(marks);
    let mut parts = vec![
        Part::Choice {
            caption: tr!("Mark:").to_owned(),
            id: ids::MARKS_MARK,
        },
        field(tr!("Name:"), ids::MARKS_NAME, ""),
        Part::Choice {
            caption: tr!("Kind:").to_owned(),
            id: ids::MARKS_KIND,
        },
    ];
    // The captions of the four numbers follow the kind.
    parts.extend(ids::MARKS_PARAMS.iter().map(|id| field("", id, "")));
    parts.push(Part::Text {
        caption: tr!("Used in:").to_owned(),
        id: ids::MARKS_USED,
    });
    let panel = Panel {
        sheet_id: ids::MARKS_SHEET,
        title: tr!("Marks").to_owned(),
        parts,
        error_id: ids::MARKS_ERROR,
        actions: vec![
            Action {
                id: ids::MARKS_APPLY,
                caption: tr!("Apply").to_owned(),
                help: String::new(),
            },
            Action {
                id: ids::MARKS_DELETE,
                caption: tr!("Delete Mark").to_owned(),
                help: tr!("Delete this mark, which no glyph places").to_owned(),
            },
        ],
        close_id: ids::MARKS_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let (at_start, on_choice, on_act) = (marks.clone(), marks.clone(), marks);
    let made = crate::panel::show(
        &shell,
        panel,
        move |_, open| {
            let mut choices = vec![tr!("New mark").to_owned()];
            choices.extend(at_start.iter().map(|m| m.name.clone()));
            // The first mark that the font has is shown; a font without
            // marks starts a new one.
            let first = usize::from(!at_start.is_empty());
            open.set_items(MARK, &choices, first, true);
            let kinds: Vec<String> = ids::MARK_KINDS
                .iter()
                .map(|k| ids::mark_kind_caption(k).to_owned())
                .collect();
            open.set_items(KIND, &kinds, 0, true);
            fill(open, chosen(open, &at_start));
        },
        move |_, open, part| match part {
            MARK => fill(open, chosen(open, &on_choice)),
            KIND => show_kind(open),
            _ => {}
        },
        move |shell, open, action| match action {
            APPLY => apply(shell, open),
            DELETE => delete(shell, open, &on_act),
            _ => {}
        },
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Marks sheet could not be shown: {e}"));
    }
}
