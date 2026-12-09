//! The "Check…" dialog lists every problem that `loveletter check` reports,
//! then every finding that `loveletter font review` reports. The worst come first,
//! each with the command that fixes it. A row opens its glyph in the editor. The
//! list stays up to date as the font changes, whoever changed it. **Release
//! Check** reads the family as a foundry's gate reads it (`font
//! release-check`) and puts the gate's findings at the top of the list.

use loveletter_ui_text::tr;
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::CheckRow;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// The list while the dialog is up; the shell redraws it on every change.
#[derive(Debug)]
pub struct CheckView {
    list: gtk::Box,
    /// Shows "Checking…" while the review runs, "Fixing…" while **Fix**
    /// runs, and is empty once the rows shown match the font as it is now.
    status: gtk::Label,
    shell: Weak<Shell>,
}

impl CheckView {
    /// Say whether the list is being brought up to date.
    /// Show that the fixes are running.
    pub fn set_fixing(&self, fixing: bool) {
        let text = if fixing { tr!("Fixing…") } else { "" };
        self.status.set_label(text);
    }

    /// Show that the release check is building every style.
    pub fn set_releasing(&self, releasing: bool) {
        let text = if releasing {
            tr!("Building every style…")
        } else {
            ""
        };
        self.status.set_label(text);
    }

    pub fn set_checking(&self, checking: bool) {
        let text = if checking { tr!("Checking…") } else { "" };
        self.status.set_label(text);
    }

    /// Show `rows`, one pressable line each, and the whole list as the
    /// list's accessible description.
    pub fn set_rows(&self, rows: &[CheckRow]) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let lines: Vec<String> = rows
            .iter()
            .map(|r| {
                ids::check_line_noted(
                    &ids::check_line(r.kind, &r.glyph, &r.message, &r.fix),
                    &r.notes,
                )
            })
            .collect();
        self.list
            .update_property(&[Property::Description(&ids::check_value(&lines))]);
        if lines.is_empty() {
            let nothing = gtk::Label::builder()
                .label(ids::review_nothing())
                .xalign(0.0)
                .css_classes(vec!["dim-label"])
                .build();
            self.list.append(&nothing);
        }
        for (i, (row, line)) in rows.iter().zip(&lines).enumerate() {
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            // A release row names a style, not a glyph: its tip is its fix.
            let tip = if row.kind == ids::CHECK_RELEASE_KIND {
                row.fix.clone()
            } else {
                format!("{}\n{}", tr!("Open this glyph in the editor"), row.fix)
            };
            let button = gtk::Button::builder()
                .child(&label)
                .css_classes(vec!["flat"])
                .tooltip_text(tip)
                .build();
            identify(&button, &ids::check_row(i));
            let shell = self.shell.clone();
            let glyph = if row.kind == ids::CHECK_RELEASE_KIND {
                String::new()
            } else {
                row.glyph.clone()
            };
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade()
                    && !glyph.is_empty()
                {
                    shell.open_editor(&glyph);
                }
            });
            self.list.append(&button);
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to check it."));
        return;
    }
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::CHECK_TABLE, tr!("Check results"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(380)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Check results"));

    let release = gtk::Button::with_label(tr!("Release Check"));
    identify(&release, ids::CHECK_RELEASE);
    release.set_tooltip_text(Some(tr!(
        "Check the family as a foundry's gate would, as `font release-check` does"
    )));
    let shell_for_release = shell.clone();
    release.connect_clicked(move |_| shell_for_release.check_release());
    let fix = gtk::Button::with_label(tr!("Fix"));
    identify(&fix, ids::CHECK_FIX);
    fix.set_tooltip_text(Some(tr!(
        "Run the fixes that are complete commands on one glyph, as `font review --fix` does"
    )));
    let shell_for_fix = shell.clone();
    fix.connect_clicked(move |_| shell_for_fix.check_fix());
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::CHECK_CLOSE);
    let status = gtk::Label::builder()
        .label(tr!("Checking…"))
        .xalign(0.0)
        .hexpand(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&status, ids::CHECK_STATUS);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    buttons.append(&status);
    buttons.append(&release);
    buttons.append(&fix);
    buttons.append(&close);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&scrolled);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog that GTK presents as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Check"))
        .content_width(760)
        .content_height(520)
        .build();
    identify(&dialog, ids::CHECK_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let view = CheckView {
        list,
        status,
        shell: Rc::downgrade(&shell),
    };
    shell.set_check_view(Some(view));
    shell.request_check();

    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_check_view(None);
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}
