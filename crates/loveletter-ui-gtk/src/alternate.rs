//! The "Make Alternate" dialog makes the selected glyph replace another glyph
//! under a feature. It does what
//! `loveletter glyph alternate <glyph> --of <base> --feature <tag> [--name <text>]`
//! does. Remove Alternate works as `--remove`; the dialog offers it only
//! while the glyph is an alternate.

use loveletter_ui_text::{tr, trf};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::AlternateFeature;
use loveletter_font::alternates::{alternate_op_in, remove_alternate_op};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let start = shell.with_font(|font| {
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
            shell.set_status(&crate::app::plain_error(
                tr!("Could not make the alternate"),
                &e,
            ));
            return;
        }
        None => return,
    };

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    // The glyph that it replaces.
    let of_caption = gtk::Label::builder()
        .label(tr!("Alternate of"))
        .xalign(1.0)
        .build();
    let of = gtk::Entry::builder()
        .text(
            current
                .as_ref()
                .map_or(proposed.as_str(), |a| a.of.as_str()),
        )
        .placeholder_text("U")
        .tooltip_text(tr!("The glyph this one stands in for"))
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&of, ids::ALTERNATE_OF, tr!("Alternate of"));
    form.attach(&of_caption, 0, 0, 1, 1);
    form.attach(&of, 1, 0, 2, 1);
    // The feature that switches it in.
    let feature_caption = gtk::Label::builder()
        .label(tr!("Feature"))
        .xalign(1.0)
        .build();
    let choices = ids::alternate_feature_choices();
    let titles: Vec<String> = choices
        .iter()
        .map(|f| ids::alternate_feature_title(*f))
        .collect();
    let title_refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let feature = gtk::DropDown::from_strings(&title_refs);
    feature.set_tooltip_text(Some(tr!("The feature that switches it in")));
    let selected = current
        .as_ref()
        .and_then(|a| choices.iter().position(|f| *f == a.feature))
        .unwrap_or(0);
    feature.set_selected(selected as u32);
    identify(&feature, ids::ALTERNATE_FEATURE);
    form.attach(&feature_caption, 0, 1, 1, 1);
    form.attach(&feature, 1, 1, 2, 1);
    // A stylistic set's own name, for the menus of the apps that use it.
    let name_caption = gtk::Label::builder()
        .label(tr!("Set name"))
        .xalign(1.0)
        .build();
    let set_name = gtk::Entry::builder()
        .placeholder_text(tr!("Swash capitals"))
        .tooltip_text(tr!("Name of the stylistic set, as apps show it"))
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&set_name, ids::ALTERNATE_SET_NAME, tr!("Set name"));
    form.attach(&name_caption, 0, 2, 1, 1);
    form.attach(&set_name, 1, 2, 2, 1);
    // A form for one language (`locl`): a popup of the locales that it can be
    // for. The person then chooses the Japanese 直 by name, rather than typing
    // a tag that may not exist.
    let language_caption = gtk::Label::builder()
        .label(tr!("Language"))
        .xalign(1.0)
        .build();
    let languages = ids::alternate_language_choices();
    let language_titles: Vec<String> = languages.iter().map(|l| ids::locale_title(l)).collect();
    let language_title_refs: Vec<&str> = language_titles.iter().map(String::as_str).collect();
    let language = gtk::DropDown::from_strings(&language_title_refs);
    language.set_tooltip_text(Some(tr!(
        "The OpenType language whose text takes this form"
    )));
    language.set_hexpand(true);
    let selected_language = current
        .as_ref()
        .and_then(|a| a.language.as_deref())
        .and_then(|l| languages.iter().position(|known| *known == l))
        .unwrap_or(0);
    language.set_selected(selected_language as u32);
    identify(&language, ids::ALTERNATE_LANGUAGE);
    form.attach(&language_caption, 0, 3, 1, 1);
    form.attach(&language, 1, 3, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::ALTERNATE_ERROR);
    form.attach(&error, 1, 4, 2, 1);

    let cancel = button(tr!("Cancel"), ids::ALTERNATE_CANCEL);
    let apply = button(tr!("Make Alternate"), ids::ALTERNATE_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    // Remove sits apart on the left, and appears only while there is
    // something to remove. It is destructive, and undo brings the alternate
    // back.
    let remove = current.as_ref().map(|_| {
        let remove = button(tr!("Remove Alternate"), ids::ALTERNATE_REMOVE);
        remove.add_css_class("destructive-action");
        buttons.append(&remove);
        remove
    });
    let spacer = gtk::Box::builder().hexpand(true).build();
    buttons.append(&spacer);
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 5, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog shown as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Make Alternate"))
        .content_width(460)
        .build();
    identify(&dialog, ids::ALTERNATE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&of));

    let chosen = {
        let feature = feature.clone();
        move || -> AlternateFeature {
            ids::alternate_feature_choices()
                .get(feature.selected() as usize)
                .copied()
                .unwrap_or(AlternateFeature::Salt)
        }
    };

    // The name field is editable only for a stylistic set, and shows the name
    // that the set already has. The language field is editable only for `locl`.
    let feature_changed = {
        let set_name = set_name.clone();
        let language = language.clone();
        let chosen = chosen.clone();
        move || {
            let f = chosen();
            language.set_sensitive(f == AlternateFeature::Locl);
            set_name.set_sensitive(f.is_set());
            let name = set_names
                .get(&f.tag())
                .filter(|_| f.is_set())
                .cloned()
                .unwrap_or_default();
            set_name.set_text(&name);
        }
    };
    feature_changed();
    feature.connect_selected_notify(move |_| feature_changed());

    // The dialog offers Make Alternate only for a glyph that the font has,
    // other than this one. The line under the fields says what is missing.
    let follow = {
        let shell = shell.clone();
        let apply = apply.clone();
        let error = error.clone();
        let name = name.clone();
        Rc::new(move |of: &str| {
            let of = of.trim();
            let hint = if of.is_empty() {
                Some(tr!("Name the glyph this one stands in for.").to_owned())
            } else if of == name {
                Some(tr!("A glyph cannot stand in for itself.").to_owned())
            } else if !shell
                .with_font(|font| font.glyphs.contains_key(of))
                .unwrap_or(false)
            {
                Some(trf!("The font has no glyph {}.", of))
            } else {
                None
            };
            apply.set_sensitive(hint.is_none());
            error.set_label(hint.as_deref().unwrap_or(""));
        })
    };
    follow(&of.text());
    let follow_typing = follow.clone();
    of.connect_changed(move |e| follow_typing(&e.text()));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    // Each button runs one op from the font crate as one undo step, and the
    // status row reports what changed.
    let commit = {
        let dialog = dialog.clone();
        let shell = shell.clone();
        let error = error.clone();
        let name = name.clone();
        let of = of.clone();
        let set_name = set_name.clone();
        let language = language.clone();
        let languages = languages.clone();
        Rc::new(move |make: bool| {
            let failed = if make {
                tr!("Could not make the alternate")
            } else {
                tr!("Could not remove the alternate")
            };
            let feature = chosen();
            let language = (feature == AlternateFeature::Locl)
                .then(|| languages.get(language.selected() as usize))
                .flatten()
                .map(|l| (*l).to_owned());
            let typed_name = set_name.text().trim().to_owned();
            let set_name = (feature.is_set() && !typed_name.is_empty()).then_some(typed_name);
            let built = shell.with_font(|font| {
                if make {
                    alternate_op_in(
                        font,
                        &name,
                        of.text().trim(),
                        feature,
                        language.as_deref(),
                        set_name.as_deref(),
                    )
                } else {
                    remove_alternate_op(font, &name)
                }
            });
            let (op, change) = match built {
                Some(Ok(built)) => built,
                Some(Err(e)) => {
                    error.set_label(&crate::app::plain_error(failed, &e));
                    return;
                }
                None => return,
            };
            match shell.op_execute(op, failed) {
                Ok(()) => {
                    dialog.close();
                    shell.set_status(&ids::alternate_line(&change));
                    // The grid shows the glyph that the change was about,
                    // wherever it is.
                    shell.reveal_in_grid(&name);
                }
                Err(text) => error.set_label(&text),
            }
        })
    };
    let commit_for_apply = commit.clone();
    apply.connect_clicked(move |_| commit_for_apply(true));
    if let Some(remove) = remove {
        remove.connect_clicked(move |_| commit(false));
    }

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
