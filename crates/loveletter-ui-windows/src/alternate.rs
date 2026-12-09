//! The Make Alternate sheet makes the field's glyph replace another glyph
//! under a feature, as `loveletter glyph alternate <glyph> --of <base>
//! --feature <tag> [--name <text>]` does. Remove Alternate works as
//! `--remove`; the sheet offers it only while the glyph is an alternate.

use std::rc::Rc;

use loveletter_font::AlternateFeature;
use loveletter_font::alternates::{alternate_op_in, remove_alternate_op};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::panel::{Action, Open, Panel, Part};
use crate::shell::{Shell, plain_error};

/// The rows of the sheet, in their order.
const OF: usize = 0;
const FEATURE: usize = 1;
const SET_NAME: usize = 2;
const LANGUAGE: usize = 3;

/// The feature that the sheet shows.
fn chosen(open: &Open) -> AlternateFeature {
    ids::alternate_feature_choices()
        .get(open.chosen(FEATURE))
        .copied()
        .unwrap_or(AlternateFeature::Salt)
}

/// The set name is for a stylistic set, and shows the name that the set
/// already has; the language is for `locl`.
fn feature_changed(open: &Open, set_names: &std::collections::BTreeMap<String, String>) {
    let f = chosen(open);
    open.enable(LANGUAGE, f == AlternateFeature::Locl);
    open.enable(SET_NAME, f.is_set());
    let name = set_names
        .get(&f.tag())
        .filter(|_| f.is_set())
        .cloned()
        .unwrap_or_default();
    open.set_field(SET_NAME, &name);
}

/// Make Alternate is offered only for a glyph that the font has, other
/// than this one. The line under the fields says what is missing.
fn follow(shell: &Shell, open: &Open, name: &str) {
    let of = open.text(OF);
    let of = of.trim();
    let hint = if of.is_empty() {
        Some(tr!("Name the glyph this one stands in for.").to_owned())
    } else if of == name {
        Some(tr!("A glyph cannot stand in for itself.").to_owned())
    } else if !shell
        .of_font(|font| font.glyphs.contains_key(of))
        .unwrap_or(false)
    {
        Some(trf!("The font has no glyph {}.", of))
    } else {
        None
    };
    open.offer(0, hint.is_none());
    open.say(hint.as_deref().unwrap_or(""));
}

/// Make (or, with `make` false, remove) the alternate, as one undo step.
fn commit(shell: &Shell, open: &Open, name: &str, make: bool) {
    let failed = if make {
        tr!("Could not make the alternate")
    } else {
        tr!("Could not remove the alternate")
    };
    let feature = chosen(open);
    let languages = ids::alternate_language_choices();
    let language = (feature == AlternateFeature::Locl)
        .then(|| languages.get(open.chosen(LANGUAGE)))
        .flatten()
        .map(|l| (*l).to_owned());
    let typed_name = open.text(SET_NAME).trim().to_owned();
    let set_name = (feature.is_set() && !typed_name.is_empty()).then_some(typed_name);
    let of = open.text(OF).trim().to_owned();
    let built = shell.of_font(|font| {
        if make {
            alternate_op_in(
                font,
                name,
                &of,
                feature,
                language.as_deref(),
                set_name.as_deref(),
            )
        } else {
            remove_alternate_op(font, name)
        }
    });
    let (op, change) = match built {
        Some(Ok(built)) => built,
        Some(Err(e)) => return open.say(&plain_error(failed, &e)),
        None => return,
    };
    match shell.op_execute(op, failed) {
        Ok(()) => {
            open.close();
            shell.set_status(&ids::alternate_line(&change));
            // The grid shows the glyph that the change was about, wherever
            // it is.
            shell.reveal_in_grid(name);
        }
        Err(words) => open.say(&words),
    }
}

/// Glyph › Make Alternate…
pub fn show() {
    let Some((shell, name)) = crate::sheets::glyph_in_view() else {
        return;
    };
    let start = shell.of_font(|font| {
        font.glyph(&name).map(|g| {
            // `U.salt` proposes `U`, when the font has one.
            let proposed = name
                .split_once('.')
                .map(|(base, _)| base)
                .filter(|base| font.glyphs.contains_key(*base))
                .unwrap_or_default()
                .to_owned();
            (g.alternate.clone(), proposed, font.feature_names.clone())
        })
    });
    let (current, proposed, set_names) = match start {
        Some(Ok(start)) => start,
        Some(Err(e)) => {
            shell.set_status(&plain_error(tr!("Could not make the alternate"), &e));
            return;
        }
        None => return,
    };
    let field = |caption: &str, id: &'static str, start: String, placeholder: &str, help: &str| {
        Part::Field {
            caption: caption.to_owned(),
            id,
            start,
            placeholder: placeholder.to_owned(),
            help: help.to_owned(),
        }
    };
    let mut actions = vec![Action {
        id: ids::ALTERNATE_APPLY,
        caption: tr!("Make Alternate").to_owned(),
        help: String::new(),
    }];
    // Remove appears only while there is something to remove; undo brings
    // the alternate back.
    if current.is_some() {
        actions.push(Action {
            id: ids::ALTERNATE_REMOVE,
            caption: tr!("Remove Alternate").to_owned(),
            help: String::new(),
        });
    }
    let panel = Panel {
        sheet_id: ids::ALTERNATE_SHEET,
        title: tr!("Make Alternate").to_owned(),
        parts: vec![
            field(
                tr!("Alternate of"),
                ids::ALTERNATE_OF,
                current.as_ref().map_or(proposed.clone(), |a| a.of.clone()),
                "U",
                tr!("The glyph this one stands in for"),
            ),
            Part::Choice {
                caption: tr!("Feature").to_owned(),
                id: ids::ALTERNATE_FEATURE,
            },
            field(
                tr!("Set name"),
                ids::ALTERNATE_SET_NAME,
                String::new(),
                tr!("Swash capitals"),
                tr!("Name of the stylistic set, as apps show it"),
            ),
            Part::Choice {
                caption: tr!("Language").to_owned(),
                id: ids::ALTERNATE_LANGUAGE,
            },
        ],
        error_id: ids::ALTERNATE_ERROR,
        actions,
        close_id: ids::ALTERNATE_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let set_names = Rc::new(set_names);
    let (at_start, on_change) = (set_names.clone(), set_names);
    let (named, followed, made) = (name.clone(), name.clone(), name);
    let current_feature = current.as_ref().map(|a| a.feature);
    let current_language = current.as_ref().and_then(|a| a.language.clone());
    let shown = crate::panel::show(
        &shell,
        panel,
        move |shell, open| {
            let choices = ids::alternate_feature_choices();
            let titles: Vec<String> = choices
                .iter()
                .map(|f| ids::alternate_feature_title(*f))
                .collect();
            let at = current_feature
                .and_then(|f| choices.iter().position(|c| *c == f))
                .unwrap_or(0);
            open.set_items(FEATURE, &titles, at, true);
            let languages = ids::alternate_language_choices();
            let language_titles: Vec<String> =
                languages.iter().map(|l| ids::locale_title(l)).collect();
            let at = current_language
                .as_deref()
                .and_then(|l| languages.iter().position(|known| *known == l))
                .unwrap_or(0);
            open.set_items(LANGUAGE, &language_titles, at, true);
            feature_changed(open, &at_start);
            follow(shell, open, &named);
        },
        move |shell, open, part| match part {
            FEATURE => feature_changed(open, &on_change),
            OF => follow(shell, open, &followed),
            _ => {}
        },
        move |shell, open, pressed| commit(shell, open, &made, pressed == 0),
    );
    if let Err(e) = shown {
        crate::log::line(&format!("the Make Alternate sheet could not be shown: {e}"));
    }
}
