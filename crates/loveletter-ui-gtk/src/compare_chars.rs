//! The "Compare Characters…" dialog: every character beside the same
//! character in installed fonts, most different first, as `loveletter font
//! compare` lists them. The fonts field names the fonts in the order to try
//! them; the drop-down picks the characters (all, a template's or a
//! script's). The picture shows the first pairs side by side, and each row
//! opens its glyph in the editor.

use loveletter_ui_text::tr;
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// The dialog's widgets while it is up; the shell fills them when the
/// command has run.
#[derive(Debug)]
pub struct CompareCharsView {
    fonts: gtk::Entry,
    set: gtk::DropDown,
    /// The sets that the drop-down offers, by item: `None` for all characters.
    sets: Vec<Option<String>>,
    picture: gtk::Picture,
    list: gtk::Box,
    status: gtk::Label,
    shell: Weak<Shell>,
}

impl CompareCharsView {
    /// The fonts named in the field, in order.
    pub fn fonts(&self) -> Vec<String> {
        self.fonts
            .text()
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// The set chosen in the drop-down; `None` for all characters.
    pub fn set(&self) -> Option<String> {
        self.sets
            .get(self.set.selected() as usize)
            .cloned()
            .flatten()
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_label(text);
    }

    /// Show the picture that `font compare --sheet` wrote at `path`.
    pub fn set_picture(&self, path: &str) {
        self.picture.set_filename(Some(path));
    }

    /// Show `rows`, one pressable line each, and the whole list as the
    /// list's accessible description.
    pub fn set_rows(&self, rows: &[loveletter_format::CompareRow]) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let lines: Vec<String> = rows
            .iter()
            .map(|r| ids::compare_chars_line(&r.ch, &r.glyph, &r.reference, r.difference))
            .collect();
        self.list
            .update_property(&[Property::Description(&lines.join("\n"))]);
        for (i, (row, line)) in rows.iter().zip(&lines).enumerate() {
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let button = gtk::Button::builder()
                .child(&label)
                .css_classes(vec!["flat"])
                .tooltip_text(tr!("Open this glyph in the editor"))
                .build();
            identify(&button, &ids::compare_chars_row(i));
            let shell = self.shell.clone();
            let glyph = row.glyph.clone();
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade() {
                    shell.open_editor(&glyph);
                }
            });
            self.list.append(&button);
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to compare it."));
        return;
    }
    let fonts = gtk::Entry::builder()
        .text(loveletter_compile::installed_copies::COMPARE_FONTS.join(", "))
        .hexpand(true)
        .tooltip_text(tr!(
            "The fonts to compare with, tried in this order for each character: installed names or font files, separated by commas"
        ))
        .build();
    identify_named(&fonts, ids::COMPARE_CHARS_FONTS, tr!("Fonts:"));

    let mut sets: Vec<Option<String>> = vec![None];
    let mut titles: Vec<String> = vec![tr!("All characters").to_owned()];
    for t in loveletter_font::template::summaries().unwrap_or_default() {
        titles.push(t.name.clone());
        sets.push(Some(t.name));
    }
    let title_refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let set = gtk::DropDown::from_strings(&title_refs);
    // GTK names the drop-down by the set that it shows.
    identify(&set, ids::COMPARE_CHARS_SET);

    let run = gtk::Button::with_label(tr!("Compare"));
    run.add_css_class("suggested-action");
    identify(&run, ids::COMPARE_CHARS_RUN);

    let form = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(8)
        .build();
    let caption = |text: &str| gtk::Label::builder().label(text).xalign(1.0).build();
    form.attach(&caption(tr!("Fonts:")), 0, 0, 1, 1);
    form.attach(&fonts, 1, 0, 2, 1);
    form.attach(&caption(tr!("Characters:")), 0, 1, 1, 1);
    form.attach(&set, 1, 1, 1, 1);
    form.attach(&run, 2, 1, 1, 1);

    let picture = gtk::Picture::builder()
        .height_request(240)
        .can_shrink(true)
        .build();
    identify_named(
        &picture,
        ids::COMPARE_CHARS_PICTURE,
        tr!("Comparison sheet"),
    );

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::COMPARE_CHARS_TABLE, tr!("Compared characters"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(200)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Compared characters"));

    let status = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .hexpand(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&status, ids::COMPARE_CHARS_STATUS);
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::COMPARE_CHARS_CLOSE);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    buttons.append(&status);
    buttons.append(&close);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&form);
    content.append(&picture);
    content.append(&scrolled);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Compare Characters\u{2026}"))
        .content_width(820)
        .content_height(660)
        .build();
    identify(&dialog, ids::COMPARE_CHARS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    shell.set_compare_chars_view(Some(CompareCharsView {
        fonts,
        set,
        sets,
        picture,
        list,
        status,
        shell: Rc::downgrade(&shell),
    }));
    let shell_for_run = shell.clone();
    run.connect_clicked(move |_| shell_for_run.run_compare_chars());
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_compare_chars_view(None);
        }
    });
    crate::app::present_named(&dialog, &shell.window);
}
