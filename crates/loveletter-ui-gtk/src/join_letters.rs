//! The dialog that Font › Join Letters shows while the letters join, or stop
//! joining. It shows the current step, a bar that moves during the work, and
//! Cancel, which leaves the font as it was. The work is `font join on|off`
//! (and the same step in the family's other styles), run off the main
//! thread. Once the app starts to write the font, Cancel no longer works,
//! and the app greys it out to show that.

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::identifier::identify;

/// The dialog, the line that reports the current step, and Cancel.
#[derive(Debug, Clone)]
pub struct JoinLettersDialog {
    dialog: adw::Dialog,
    progress: gtk::Label,
    cancel: gtk::Button,
}

impl JoinLettersDialog {
    /// Build the dialog and show it over `parent`. Cancel, Escape and the
    /// close button all call `cancel`, which decides whether the dialog
    /// may close (see [`Self::close`]).
    pub fn show(parent: &impl IsA<gtk::Widget>, on: bool, cancel: impl Fn() + 'static) -> Self {
        let progress = gtk::Label::builder()
            .label(ids::joining_progress_line(on, false, &[]))
            .xalign(0.0)
            .wrap(true)
            .build();
        identify(&progress, ids::JOIN_LETTERS_PROGRESS);
        // The progress of the work is not known while it runs, so the bar
        // shows only that the work goes on (and that the app has not hung).
        let bar = gtk::ProgressBar::builder().pulse_step(0.1).build();
        bar.update_property(&[Property::Label(tr!("Join Letters"))]);
        let pulsing = bar.downgrade();
        // The bar moves while the dialog is open, and stops once it closes.
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let Some(bar) = pulsing.upgrade().filter(|bar| bar.root().is_some()) else {
                return gtk::glib::ControlFlow::Break;
            };
            bar.pulse();
            gtk::glib::ControlFlow::Continue
        });
        let cancel_button = gtk::Button::builder().label(tr!("Cancel")).build();
        identify(&cancel_button, ids::JOIN_LETTERS_CANCEL);
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .halign(gtk::Align::End)
            .build();
        buttons.append(&cancel_button);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .margin_start(20)
            .margin_end(20)
            .margin_top(20)
            .margin_bottom(20)
            .build();
        content.append(&progress);
        content.append(&bar);
        content.append(&buttons);

        let dialog = adw::Dialog::builder()
            // Always floating, so that a screen reader announces the dialog's name.
            .presentation_mode(adw::DialogPresentationMode::Floating)
            .title(tr!("Join Letters"))
            .content_width(420)
            // Escape and the close button call `cancel`, as Cancel does. The
            // work may already be writing the font, and then the dialog stays.
            .can_close(false)
            .build();
        identify(&dialog, ids::JOIN_LETTERS_SHEET);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        dialog.set_child(Some(&toolbar));
        dialog.set_focus(Some(&cancel_button));

        let cancel = std::rc::Rc::new(cancel);
        let cancel_for_button = cancel.clone();
        cancel_button.connect_clicked(move |_| cancel_for_button());
        dialog.connect_close_attempt(move |_| cancel());

        crate::app::present_named(&dialog, parent);
        JoinLettersDialog {
            dialog,
            progress,
            cancel: cancel_button,
        }
    }

    /// Show the current step of the work. Once the work writes the font,
    /// Cancel no longer works, so the app greys it out instead of offering
    /// what it cannot do.
    pub fn show_progress(&self, line: &str, writing: bool) {
        if self.progress.label() != line {
            self.progress.set_label(line);
        }
        if writing && self.cancel.is_sensitive() {
            self.cancel.set_sensitive(false);
        }
    }

    /// Close the dialog: the work is over, or was cancelled.
    pub fn close(&self) {
        self.dialog.force_close();
    }
}

/// The dialog that Join Letters shows before the letters join
/// (`font join readiness`). It shows:
/// - how many letter ends already plug in, and what joining would result in;
/// - the letters whose ends do not plug in, and why;
/// - Convert to Cursive (`font join convert`), Cancel and Join.
#[derive(Debug, Clone)]
pub struct JoinReadinessDialog {
    dialog: adw::Dialog,
    score: gtk::Label,
    prediction: gtk::Label,
    letters: gtk::Label,
    convert: gtk::Button,
}

/// What the readiness dialog's buttons do.
pub struct ReadinessActions {
    pub convert: Box<dyn Fn()>,
    pub join: Box<dyn Fn()>,
    pub cancel: Box<dyn Fn()>,
}

impl JoinReadinessDialog {
    /// Build the dialog from `readiness` and show it over `parent`. Escape
    /// and the close button cancel, as Cancel does.
    pub fn show(
        parent: &impl IsA<gtk::Widget>,
        readiness: &loveletter_font::join_readiness::Readiness,
        actions: ReadinessActions,
    ) -> Self {
        let label = |id: &str| {
            let l = gtk::Label::builder().xalign(0.0).wrap(true).build();
            identify(&l, id);
            l
        };
        let score = label(ids::JOIN_READINESS_SCORE);
        score.add_css_class("heading");
        let prediction = label(ids::JOIN_READINESS_PREDICTION);
        let letters = label(ids::JOIN_READINESS_LETTERS);
        letters.set_selectable(true);
        letters.set_yalign(0.0);
        // The tooltip says what the list is. A screen reader reads it as the
        // label's description, after the letters themselves.
        letters.set_tooltip_text(Some(tr!("Letters that do not plug in")));
        // The list grows with the font, but the dialog keeps its size.
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&letters)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(160)
            .vexpand(true)
            .build();
        // When the pane takes the focus, a screen reader reads it by what
        // it holds.
        crate::identifier::name_pane(&scrolled, tr!("Letters that do not plug in"));
        let button = |title: &str, id: &str| {
            let b = gtk::Button::builder().label(title).build();
            identify(&b, id);
            b
        };
        let convert = button(tr!("Convert to Cursive"), ids::JOIN_READINESS_CONVERT);
        let cancel = button(tr!("Cancel"), ids::JOIN_READINESS_CANCEL);
        let join = button(tr!("Join"), ids::JOIN_READINESS_JOIN);
        join.add_css_class("suggested-action");
        let ends = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .halign(gtk::Align::End)
            .hexpand(true)
            .build();
        ends.append(&cancel);
        ends.append(&join);
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        buttons.append(&convert);
        buttons.append(&ends);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_start(20)
            .margin_end(20)
            .margin_top(20)
            .margin_bottom(20)
            .build();
        content.append(&score);
        content.append(&prediction);
        content.append(&scrolled);
        content.append(&buttons);

        let dialog = adw::Dialog::builder()
            // Always floating, so that a screen reader announces the dialog's name.
            .presentation_mode(adw::DialogPresentationMode::Floating)
            .title(tr!("Join Letters"))
            .content_width(540)
            .build();
        identify(&dialog, ids::JOIN_READINESS_SHEET);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        dialog.set_child(Some(&toolbar));
        dialog.set_default_widget(Some(&join));
        dialog.set_focus(Some(&join));

        let ReadinessActions {
            convert: on_convert,
            join: on_join,
            cancel: on_cancel,
        } = actions;
        convert.connect_clicked(move |_| on_convert());
        join.connect_clicked(move |_| on_join());
        // Cancel, Escape and the close button all close the dialog, and the
        // close is what cancels. (Join closes the dialog first.)
        let closing = dialog.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(dialog) = closing.upgrade() {
                dialog.close();
            }
        });
        dialog.connect_closed(move |_| on_cancel());

        crate::app::present_named(&dialog, parent);
        let shown = JoinReadinessDialog {
            dialog,
            score,
            prediction,
            letters,
            convert,
        };
        shown.show_readiness(readiness);
        shown
    }

    /// Show `readiness`: the count, what joining would result in, and the
    /// ends that do not plug in. Convert stays available while any end does
    /// not plug in.
    pub fn show_readiness(&self, readiness: &loveletter_font::join_readiness::Readiness) {
        self.score.set_label(&ids::readiness_line(
            readiness.ends_ready,
            readiness.ends,
            readiness.score,
        ));
        let quality = serde_json::to_value(readiness.prediction.quality)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        self.prediction
            .set_label(&ids::readiness_prediction_line(&quality));
        let ends: Vec<(String, String)> = readiness
            .not_ready
            .iter()
            .map(|n| (n.letter.clone(), n.reason.clone()))
            .collect();
        self.letters.set_label(&ids::not_ready_lines(&ends, 8));
        self.convert.set_sensitive(!readiness.not_ready.is_empty());
    }

    /// Close the dialog. Closing calls Cancel's action, which leaves alone
    /// a dialog that the app has already closed (Join).
    pub fn close(&self) {
        self.dialog.force_close();
    }
}
