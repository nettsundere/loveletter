//! The Kerning Pairs dialog (☰ > Kerning Pairs…): every pair that `kern
//! list` lists, with whether it was set by hand. A search narrows the list
//! by glyph names or characters, and Vertical lists the column pairs, as
//! `kern list --vertical` does.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Font;
use loveletter_font::kern_marks::KernVerdict;
use loveletter_ui_ids::{self as ids, kerning_pairs};
use loveletter_ui_text::tr;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

#[derive(Debug)]
pub struct PairsView {
    search: gtk::SearchEntry,
    by_hand: gtk::CheckButton,
    vertical: gtk::CheckButton,
    summary: gtk::Label,
    list: gtk::Box,
    error: gtk::Label,
    good: gtk::Button,
    clear: gtk::Button,
    /// The pairs listed, top to bottom, and the chosen one by its sides.
    rows: RefCell<Vec<kerning_pairs::Pair>>,
    selected: RefCell<Option<(String, String)>>,
    shell: Weak<Shell>,
}

impl PairsView {
    /// The chosen pair, while it is listed.
    fn chosen(&self) -> Option<kerning_pairs::Pair> {
        let (first, second) = self.selected.borrow().clone()?;
        self.rows
            .borrow()
            .iter()
            .find(|p| p.first == first && p.second == second)
            .cloned()
    }

    /// Mark Good or Clear Mark: the op that `kern mark` makes on the chosen
    /// pair, in one undo step. The list follows through the refresh.
    fn mark(&self, verdict: KernVerdict) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some(pair) = self.chosen() else {
            self.error
                .set_label(tr!("Choose a pair in the list to mark it."));
            return;
        };
        let op = shell.with_session(|session| {
            loveletter_font::kern_marks::mark_op(
                session.font(),
                &pair.first,
                &pair.second,
                verdict,
                session.actor(),
            )
        });
        match op {
            Some(Ok(Some(op))) => match shell.op_execute(op, tr!("Could not mark the pair")) {
                Ok(()) => self.error.set_label(""),
                Err(text) => self.error.set_label(&text),
            },
            Some(Err(e)) => self
                .error
                .set_label(&plain_error(tr!("Could not mark the pair"), &e)),
            Some(Ok(None)) | None => {}
        }
    }

    /// Draw the list for the search and the switches as they stand, from
    /// `font` as it stands: after a change to either.
    pub fn draw(&self, font: &Font) {
        let search = self.search.text().to_string();
        let by_hand_only = self.by_hand.is_active();
        let pairs = kerning_pairs::pairs(font, self.vertical.is_active());
        let by_character = kerning_pairs::glyphs_by_character(font);
        let found = kerning_pairs::matching(&pairs, &by_character, &search, by_hand_only);
        let listed: Vec<kerning_pairs::Pair> = found
            .iter()
            .take(kerning_pairs::LISTED)
            .map(|p| (*p).clone())
            .collect();
        let lines: Vec<String> = listed.iter().map(kerning_pairs::line).collect();
        let by_hand = pairs.iter().filter(|p| p.by_hand).count();
        let searched = !search.trim().is_empty() || by_hand_only;
        self.summary.set_label(&kerning_pairs::summary(
            pairs.len(),
            by_hand,
            found.len(),
            searched,
        ));
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let value = kerning_pairs::value(&lines, pairs.len());
        self.list.update_property(&[Property::Description(&value)]);
        if lines.is_empty() {
            let nothing = gtk::Label::builder()
                .label(&value)
                .xalign(0.0)
                .wrap(true)
                .css_classes(vec!["dim-label"])
                .build();
            self.list.append(&nothing);
        }
        let selected = self.selected.borrow().clone();
        for (i, (pair, line)) in listed.iter().zip(&lines).enumerate() {
            let chosen = selected
                .as_ref()
                .is_some_and(|(first, second)| *first == pair.first && *second == pair.second);
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(if chosen {
                    vec!["heading"]
                } else {
                    Vec::<&str>::new()
                })
                .build();
            let button = gtk::Button::builder()
                .child(&label)
                .css_classes(vec!["flat"])
                .build();
            identify(&button, &ids::pair_row(i));
            button.update_state(&[gtk::accessible::State::Selected(Some(chosen))]);
            let shell = self.shell.clone();
            let sides = (pair.first.clone(), pair.second.clone());
            button.connect_clicked(move |_| {
                let Some(shell) = shell.upgrade() else {
                    return;
                };
                if let Some(view) = shell.pairs_view() {
                    *view.selected.borrow_mut() = Some(sides.clone());
                    view.error.set_label("");
                }
                shell.refresh_pairs_view();
            });
            self.list.append(&button);
        }
        let chosen = selected.and_then(|(first, second)| {
            listed
                .iter()
                .find(|p| p.first == first && p.second == second)
                .cloned()
        });
        self.good
            .set_sensitive(chosen.as_ref().is_some_and(|p| p.can_mark_good()));
        self.clear
            .set_sensitive(chosen.as_ref().is_some_and(|p| p.can_clear_mark()));
        *self.rows.borrow_mut() = listed;
    }
}

/// Draw the list again through the shell, which holds the font.
fn redraw(shell: &Weak<Shell>) {
    if let Some(shell) = shell.upgrade() {
        shell.refresh_pairs_view();
    }
}

pub fn show(shell: Rc<Shell>) {
    if shell.pairs_view().is_some() {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to kern it."));
        return;
    }
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr!("Search pairs"))
        .tooltip_text(tr!(
            "A glyph's name or character, or two of them for one pair (AV or A V)"
        ))
        .build();
    identify_named(&search, ids::PAIRS_SEARCH, tr!("Search pairs"));
    let by_hand = gtk::CheckButton::with_label(tr!("Only Set by Hand"));
    identify(&by_hand, ids::PAIRS_BY_HAND);
    let vertical = gtk::CheckButton::with_label(tr!("Vertical"));
    identify(&vertical, ids::PAIRS_VERTICAL);
    let switches = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    switches.append(&by_hand);
    switches.append(&vertical);
    let summary = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&summary, ids::PAIRS_SUMMARY);
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::PAIRS_TABLE, tr!("Kerning Pairs"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(300)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Kerning Pairs"));
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::PAIRS_CLOSE);
    let good = gtk::Button::with_label(tr!("Mark Good"));
    good.set_tooltip_text(Some(tr!(
        "The voice learns from the pair: an agent's pair, or one the measure kerned, kept at its value"
    )));
    good.set_sensitive(false);
    identify(&good, ids::PAIRS_MARK_GOOD);
    let clear = gtk::Button::with_label(tr!("Clear Mark"));
    clear.set_tooltip_text(Some(tr!("Take back the good mark on an agent's pair")));
    clear.set_sensitive(false);
    identify(&clear, ids::PAIRS_CLEAR_MARK);
    let error = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::PAIRS_ERROR);
    // GNOME puts the button that closes on the left and the actions on the
    // right.
    let spacer = gtk::Box::builder().hexpand(true).build();
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&close);
    buttons.append(&spacer);
    buttons.append(&clear);
    buttons.append(&good);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&search);
    content.append(&switches);
    content.append(&summary);
    content.append(&scrolled);
    content.append(&error);
    content.append(&buttons);
    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Kerning Pairs"))
        .content_width(520)
        .content_height(560)
        .build();
    identify(&dialog, ids::PAIRS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    shell.set_pairs_view(Some(Rc::new(PairsView {
        search: search.clone(),
        by_hand: by_hand.clone(),
        vertical: vertical.clone(),
        summary,
        list,
        error,
        good: good.clone(),
        clear: clear.clone(),
        rows: RefCell::new(Vec::new()),
        selected: RefCell::new(None),
        shell: Rc::downgrade(&shell),
    })));
    for (button, verdict) in [(&good, KernVerdict::Good), (&clear, KernVerdict::Clear)] {
        let weak = Rc::downgrade(&shell);
        button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade().and_then(|shell| shell.pairs_view()) {
                view.mark(verdict);
            }
        });
    }
    shell.refresh_pairs_view();
    let weak = Rc::downgrade(&shell);
    search.connect_search_changed(move |_| redraw(&weak));
    for check in [&by_hand, &vertical] {
        let weak = Rc::downgrade(&shell);
        check.connect_toggled(move |_| redraw(&weak));
    }
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_pairs_view(None);
        }
    });
    crate::app::present_named(&dialog, &shell.window);
    search.grab_focus();
}
