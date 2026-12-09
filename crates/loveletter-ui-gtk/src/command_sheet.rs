//! Font › More Commands…: the command sheet. It runs the commands that have
//! no control of their own. Its first page lists them as rows, each titled by
//! the first sentence of its description, with the CLI's name for it under
//! the title. A row opens the command's page. The fields there are the
//! command's arguments, as `loveletter schema` lists them, each in the
//! libadwaita row for its kind (`loveletter_ui_ids::command_sheet`). A field
//! for a glyph starts with the glyph that the window shows. The reply shows
//! under the fields as rows, tables and pictures.
//!
//! The sheet runs the `loveletter` command on the open font, as an agent
//! does. A command that changes the font saves it as one change, so Undo
//! takes it back, and Preview runs it with `--dry-run` first.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_format::CommandRun;
use loveletter_ui_ids as ids;
use loveletter_ui_ids::command_sheet::{
    CommandForm, Field, FieldKind, FieldValue, ReplyPart, ReplyView,
};
use loveletter_ui_text::tr;

use crate::app::Shell;
use crate::identifier::{identify, identify_named, identify_row};

/// The control of one field, by its kind.
#[derive(Debug, Clone)]
enum Control {
    Entry(adw::EntryRow),
    Switch(adw::SwitchRow),
    Menu(gtk::DropDown),
}

impl Control {
    fn widget(&self) -> gtk::Widget {
        match self {
            Control::Entry(c) => c.clone().upcast(),
            Control::Switch(c) => c.clone().upcast(),
            Control::Menu(c) => c.clone().upcast(),
        }
    }
}

/// A command that runs off the main thread.
#[derive(Debug)]
struct Running {
    stop: Arc<AtomicBool>,
    done: mpsc::Receiver<loveletter_font::Result<CommandRun>>,
    line: Vec<String>,
    preview: bool,
    changes_font: bool,
    command: String,
    /// The last progress line that the command reported.
    progress: Arc<Mutex<Option<String>>>,
}

/// The page of one command: its fields, its reply and its buttons.
#[derive(Debug)]
struct CommandPage {
    form: CommandForm,
    controls: Vec<Control>,
    /// The row that shows each field: the control itself, or for a choice
    /// the row that holds its drop-down. A field that a filled field rules
    /// out is greyed out as a whole row.
    rows: Vec<gtk::Widget>,
    reply: adw::PreferencesPage,
    /// The groups that show the reply, so the next reply replaces them.
    reply_groups: RefCell<Vec<adw::PreferencesGroup>>,
    status: gtk::Label,
    next_step: gtk::Label,
    error: gtk::Label,
    spinner: gtk::Spinner,
    progress: gtk::Label,
    run: gtk::Button,
    preview: gtk::Button,
    close: gtk::Button,
}

/// The sheet while it is up.
#[derive(Debug)]
struct Sheet {
    shell: Rc<Shell>,
    dialog: adw::Dialog,
    navigation: adw::NavigationView,
    page: RefCell<Option<Rc<CommandPage>>>,
    running: RefCell<Option<Running>>,
    /// The glyph that the window shows, which a glyph field starts with.
    glyph: String,
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let schema = match loveletter_format::command_schema() {
        Ok(schema) => schema,
        Err(e) => {
            shell.set_status(&crate::app::plain_error(
                tr!("Could not read the commands"),
                &e,
            ));
            return;
        }
    };
    let forms = ids::command_sheet::served_forms(&schema);
    let glyph = shell.glyph_in_view();

    let navigation = adw::NavigationView::new();
    let dialog = adw::Dialog::builder()
        // Always floating. A dialog presented as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("More Commands"))
        .content_width(680)
        .content_height(640)
        .build();
    identify(&dialog, ids::COMMAND_SHEET);
    dialog.set_child(Some(&navigation));
    let sheet = Rc::new(Sheet {
        shell: shell.clone(),
        dialog: dialog.clone(),
        navigation: navigation.clone(),
        page: RefCell::new(None),
        running: RefCell::new(None),
        glyph,
    });

    // The first page: every command, as a row that opens its page.
    let list = adw::PreferencesGroup::new();
    identify_named(&list, ids::COMMAND_SHEET_COMMAND, tr!("Command"));
    for form in &forms {
        let row = adw::ActionRow::builder()
            .title(&form.title)
            .subtitle(format!("loveletter {}", form.command))
            .activatable(true)
            .tooltip_text(&form.description)
            .build();
        // The row opens the command's page through the arrow at its end, so
        // a click and Enter on the row do the same.
        let go = gtk::Button::builder()
            .icon_name("go-next-symbolic")
            .valign(gtk::Align::Center)
            .focusable(false)
            .css_classes(vec!["flat"])
            .build();
        go.update_property(&[Property::Label(&form.title)]);
        row.add_suffix(&go);
        row.set_activatable_widget(Some(&go));
        // The arrow carries the row's identifier: a press through the
        // accessibility tree clicks it, as Enter on the row does.
        identify(
            &go,
            &ids::command_sheet::command_sheet_command_row(&form.command),
        );
        // The widgets hold the sheet weakly: the dialog keeps it alive while
        // it is up (see `connect_closed`), and nothing keeps it after.
        let sheet = Rc::downgrade(&sheet);
        let form = form.clone();
        go.connect_clicked(move |_| {
            if let Some(sheet) = sheet.upgrade() {
                sheet.open(form.clone());
            }
        });
        list.add(&row);
    }
    let commands = adw::PreferencesPage::new();
    commands.add(&list);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&commands));
    let first = adw::NavigationPage::builder()
        .title(tr!("More Commands"))
        .child(&toolbar)
        .build();
    navigation.add(&first);

    // Esc and the close button stop a command that runs instead of closing.
    {
        let sheet = Rc::downgrade(&sheet);
        dialog.connect_close_attempt(move |_| {
            if let Some(sheet) = sheet.upgrade() {
                sheet.stop();
            }
        });
    }
    // The tick: how far a command got, and its reply once it ends.
    {
        let weak = Rc::downgrade(&sheet);
        gtk::glib::timeout_add_local(Duration::from_millis(100), move || match weak.upgrade() {
            Some(sheet) => {
                sheet.poll();
                gtk::glib::ControlFlow::Continue
            }
            None => gtk::glib::ControlFlow::Break,
        });
    }
    {
        let keep = RefCell::new(Some(sheet.clone()));
        dialog.connect_closed(move |_| {
            keep.borrow_mut().take();
        });
    }
    crate::app::present_named(&dialog, &shell.window);
}

impl Sheet {
    /// A command's row was chosen: its page, with its fields.
    fn open(self: &Rc<Self>, form: CommandForm) {
        if self.running.borrow().is_some() {
            return;
        }
        let start = form.start_values(Some(&self.glyph));
        let fields = adw::PreferencesGroup::new();
        let mut controls = Vec::new();
        let mut rows = Vec::new();
        for (i, field) in form.fields.iter().enumerate() {
            let control = self.control_for(field, start.get(i));
            let row: gtk::Widget = match &control {
                Control::Menu(menu) => menu_row(field, menu).upcast(),
                other => other.widget(),
            };
            fields.add(&row);
            rows.push(row);
            controls.push(control);
        }

        // What the command is: its name in the CLI and its description.
        let name = gtk::Label::builder()
            .label(format!("loveletter {}", form.command))
            .xalign(0.0)
            .selectable(true)
            .css_classes(vec!["dim-label", "monospace"])
            .build();
        identify(&name, ids::COMMAND_SHEET_NAME);
        let about = gtk::Label::builder()
            .label(&form.description)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .css_classes(vec!["dim-label"])
            .build();
        identify(&about, ids::COMMAND_SHEET_ABOUT);
        let head = gtk::Box::new(gtk::Orientation::Vertical, 6);
        head.append(&name);
        head.append(&about);
        let head_group = adw::PreferencesGroup::new();
        head_group.add(&head);

        let reply = adw::PreferencesPage::new();
        identify_named(&reply, ids::COMMAND_SHEET_REPLY, tr!("Reply"));
        reply.add(&head_group);
        if !form.fields.is_empty() {
            reply.add(&fields);
        }

        let label = |id: &str, classes: Vec<&str>| {
            let l = gtk::Label::builder()
                .label("")
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(true)
                .css_classes(classes)
                .build();
            identify(&l, id);
            l
        };
        let status = label(ids::COMMAND_SHEET_STATUS, vec!["dim-label"]);
        let next_step = label(ids::COMMAND_SHEET_NEXT_STEP, vec![]);
        let error = label(ids::COMMAND_SHEET_ERROR, vec!["error"]);
        let spinner = gtk::Spinner::builder().visible(false).build();
        let progress = gtk::Label::builder()
            .label("")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .visible(false)
            .css_classes(vec!["dim-label"])
            .build();
        identify(&progress, ids::COMMAND_SHEET_PROGRESS);
        let button = |title: &str, id: &str| {
            let b = gtk::Button::with_label(title);
            identify(&b, id);
            b
        };
        let close = button(tr!("Close"), ids::COMMAND_SHEET_CLOSE);
        let preview = button(tr!("Preview"), ids::COMMAND_SHEET_PREVIEW);
        preview.set_tooltip_text(Some(tr!("Run it without saving, to see what it would do")));
        preview.set_visible(form.changes_font);
        let run = button(tr!("Run"), ids::COMMAND_SHEET_RUN);
        run.add_css_class("suggested-action");
        // The GNOME order: Close on the left, the action on the right.
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        // What runs, at the left, takes the room that the buttons leave, so
        // the buttons stay at the right while nothing runs.
        let working = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .hexpand(true)
            .build();
        working.append(&spinner);
        working.append(&progress);
        buttons.append(&working);
        buttons.append(&close);
        buttons.append(&preview);
        buttons.append(&run);
        let bottom = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_start(16)
            .margin_end(16)
            .margin_top(8)
            .margin_bottom(12)
            .build();
        bottom.append(&error);
        bottom.append(&next_step);
        bottom.append(&status);
        bottom.append(&buttons);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&reply));
        toolbar.add_bottom_bar(&bottom);
        let page = adw::NavigationPage::builder()
            .title(&form.title)
            .child(&toolbar)
            .build();
        page.set_tooltip_text(Some(&form.description));

        let command_page = Rc::new(CommandPage {
            form,
            controls,
            rows,
            reply,
            reply_groups: RefCell::new(Vec::new()),
            status,
            next_step,
            error,
            spinner,
            progress,
            run: run.clone(),
            preview: preview.clone(),
            close: close.clone(),
        });
        *self.page.borrow_mut() = Some(command_page.clone());
        {
            let sheet = Rc::downgrade(self);
            run.connect_clicked(move |_| {
                if let Some(sheet) = sheet.upgrade() {
                    sheet.start(false);
                }
            });
        }
        {
            let sheet = Rc::downgrade(self);
            preview.connect_clicked(move |_| {
                if let Some(sheet) = sheet.upgrade() {
                    sheet.start(true);
                }
            });
        }
        {
            let sheet = Rc::downgrade(self);
            close.connect_clicked(move |_| {
                let Some(sheet) = sheet.upgrade() else {
                    return;
                };
                if sheet.running.borrow().is_some() {
                    sheet.stop();
                } else {
                    sheet.dialog.close();
                }
            });
        }
        // Every change to a field greys out the fields that it rules out,
        // and brings back the ones that it no longer does.
        for control in &command_page.controls {
            let sheet = Rc::downgrade(self);
            let follow = move || {
                if let Some(sheet) = sheet.upgrade() {
                    sheet.follow_fields();
                }
            };
            match control {
                Control::Entry(row) => {
                    row.connect_changed(move |_| follow());
                }
                Control::Switch(row) => {
                    row.connect_active_notify(move |_| follow());
                }
                Control::Menu(menu) => {
                    menu.connect_selected_notify(move |_| follow());
                }
            }
        }
        self.follow_fields();
        self.dialog.set_default_widget(Some(&run));
        self.navigation.push(&page);
        // The keyboard starts in the first field, or on Run when the
        // command takes nothing.
        match command_page.controls.first() {
            Some(control) => {
                control.widget().grab_focus();
            }
            None => {
                run.grab_focus();
            }
        }
    }

    /// The row for one field, filled with its start value.
    fn control_for(self: &Rc<Self>, field: &Field, start: Option<&FieldValue>) -> Control {
        let text = match start {
            Some(FieldValue::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let caption = field.caption.trim_end_matches(':');
        let control = match field.kind {
            FieldKind::Flag => {
                let row = adw::SwitchRow::builder().title(caption).build();
                if !field.help.is_empty() {
                    row.set_subtitle(&field.name);
                }
                // The row's name is its caption and its description is the
                // argument's help, which says what the switch does; the
                // relations that libadwaita builds from the title and the
                // subtitle would hide both.
                identify_row(&row, &field.identifier(), caption, &field.help);
                Control::Switch(row)
            }
            FieldKind::Choice => {
                let items = field.menu_items();
                let refs: Vec<&str> = items.iter().map(String::as_str).collect();
                let menu = gtk::DropDown::from_strings(&refs);
                menu.set_selected(u32::try_from(field.menu_start()).unwrap_or(0));
                Control::Menu(menu)
            }
            _ => {
                let row = adw::EntryRow::builder()
                    .title(caption)
                    .text(&text)
                    .activates_default(true)
                    .build();
                // libadwaita labels the row by both of its title labels, so
                // a screen reader said the title twice. The row takes the
                // argument's help alone.
                row.upcast_ref::<gtk::Widget>()
                    .reset_relation(gtk::AccessibleRelation::LabelledBy);
                match field.kind {
                    FieldKind::Number => row.set_input_purpose(gtk::InputPurpose::Number),
                    FieldKind::Json => row.add_css_class("monospace"),
                    _ => {}
                }
                if field.kind.is_path() {
                    row.add_suffix(&self.choose_button(field, &row));
                }
                Control::Entry(row)
            }
        };
        let widget = control.widget();
        identify_named(&widget, &field.identifier(), &field.name);
        let tip = field.tooltip();
        if !tip.is_empty() {
            widget.set_tooltip_text(Some(&tip));
            widget.update_property(&[Property::Description(&tip)]);
        }
        control
    }

    /// Grey out each field that a filled field rules out, with the reason
    /// first in its tooltip and its description, so a screen reader says
    /// why. A field that nothing rules out any more comes back.
    fn follow_fields(&self) {
        let Some(page) = self.page.borrow().clone() else {
            return;
        };
        let values = Self::values(&page);
        let reasons = page.form.ruled_out(&values);
        for (((field, control), row), reason) in page
            .form
            .fields
            .iter()
            .zip(&page.controls)
            .zip(&page.rows)
            .zip(reasons)
        {
            let tip = match &reason {
                Some(reason) if field.tooltip().is_empty() => reason.clone(),
                Some(reason) => format!("{reason}\n{}", field.tooltip()),
                None => field.tooltip(),
            };
            if row.is_sensitive() == reason.is_none()
                && control
                    .widget()
                    .tooltip_text()
                    .as_deref()
                    .unwrap_or_default()
                    == tip
            {
                continue;
            }
            row.set_sensitive(reason.is_none());
            let widget = control.widget();
            widget.set_tooltip_text((!tip.is_empty()).then_some(tip.as_str()));
            widget.update_property(&[Property::Description(&tip)]);
        }
    }

    /// Choose… at the end of a path row: the platform's file dialog fills it.
    fn choose_button(&self, field: &Field, row: &adw::EntryRow) -> gtk::Button {
        let asks = match field.kind {
            FieldKind::Folder => tr!("Choose a folder"),
            FieldKind::SavePath => tr!("Choose where to save"),
            _ => tr!("Choose a file"),
        };
        let b = gtk::Button::builder()
            .label(tr!("Choose\u{2026}"))
            .valign(gtk::Align::Center)
            .tooltip_text(asks)
            .css_classes(vec!["flat"])
            .build();
        identify(&b, &field.choose_identifier());
        let parent = self.shell.window.clone();
        let kind = field.kind;
        let many = field.many;
        let row = row.clone();
        b.connect_clicked(move |_| {
            let picker = gtk::FileDialog::builder().title(asks).build();
            let row = row.clone();
            let fill = move |r: Result<gtk::gio::File, gtk::glib::Error>| {
                if let Ok(file) = r
                    && let Some(p) = file.path()
                {
                    let path = p.display().to_string();
                    if many && !row.text().trim().is_empty() {
                        row.set_text(&format!("{}; {path}", row.text()));
                    } else {
                        row.set_text(&path);
                    }
                }
            };
            let none = gtk::gio::Cancellable::NONE;
            match kind {
                FieldKind::Folder => picker.select_folder(Some(&parent), none, fill),
                FieldKind::SavePath => picker.save(Some(&parent), none, fill),
                _ => picker.open(Some(&parent), none, fill),
            }
        });
        b
    }

    /// What the fields hold now, in the order of the form's fields.
    fn values(page: &CommandPage) -> Vec<FieldValue> {
        page.controls
            .iter()
            .enumerate()
            .map(|(i, control)| match control {
                Control::Entry(row) => FieldValue::Text(row.text().to_string()),
                Control::Switch(row) => FieldValue::On(row.is_active()),
                Control::Menu(menu) => FieldValue::Text(
                    page.form
                        .fields
                        .get(i)
                        .map(|f| f.menu_value(menu.selected() as usize))
                        .unwrap_or_default(),
                ),
            })
            .collect()
    }

    /// Run (or Preview): run the command with the fields as they are, off
    /// the main thread. A field that the command would refuse is named
    /// first, with the keyboard put in it.
    fn start(&self, preview: bool) {
        if self.running.borrow().is_some() {
            return;
        }
        let Some(page) = self.page.borrow().clone() else {
            return;
        };
        let Some(place) = self.shell.with_session(|s| s.place()) else {
            return;
        };
        let line = match page.form.command_line(&Self::values(&page)) {
            Ok(line) => line,
            Err(problem) => {
                page.error.set_label(&problem.message);
                if let Some(i) = page
                    .form
                    .fields
                    .iter()
                    .position(|f| f.identifier() == problem.field)
                    && let Some(control) = page.controls.get(i)
                {
                    control.widget().grab_focus();
                }
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let (tx, done) = mpsc::channel();
        {
            let line = line.clone();
            let stop = stop.clone();
            let progress = progress.clone();
            std::thread::spawn(move || {
                let ran = place.run_command(&line, preview, &stop, move |said| {
                    if let Ok(mut last) = progress.lock() {
                        *last = Some(said);
                    }
                });
                let _ = tx.send(ran);
            });
        }
        page.error.set_label("");
        page.next_step.set_label("");
        page.status.set_label("");
        let working = ids::command_sheet::running_line(&page.form.command);
        page.progress.set_label(&working);
        page.progress.set_visible(true);
        page.spinner.set_visible(true);
        page.spinner.set_spinning(true);
        page.spinner.update_property(&[Property::Label(&working)]);
        page.run.set_sensitive(false);
        page.preview.set_sensitive(false);
        page.close.set_label(tr!("Cancel"));
        // While it runs, Esc stops the command, rather than closing the
        // dialog or going back to the list.
        self.dialog.set_can_close(false);
        self.navigation.set_pop_on_escape(false);
        *self.running.borrow_mut() = Some(Running {
            stop,
            done,
            line,
            preview,
            changes_font: page.form.changes_font,
            command: page.form.command.clone(),
            progress,
        });
    }

    /// Cancel or Esc while a command runs: it stops, unless it is saving.
    fn stop(&self) {
        if let Some(running) = self.running.borrow().as_ref() {
            running.stop.store(true, Ordering::Relaxed);
            if let Some(page) = self.page.borrow().as_ref() {
                page.progress.set_label(tr!("Stopping\u{2026}"));
                page.close.set_sensitive(false);
            }
        }
    }

    /// Show how far the command got, and its reply once it ends.
    fn poll(&self) {
        let ended = {
            let guard = self.running.borrow();
            let Some(running) = guard.as_ref() else {
                return;
            };
            if let Some(page) = self.page.borrow().as_ref()
                && let Ok(last) = running.progress.lock()
                && let Some(line) = last.as_ref()
                && !running.stop.load(Ordering::Relaxed)
            {
                page.progress.set_label(line);
            }
            match running.done.try_recv() {
                Ok(ran) => ran,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    "the command stopped answering",
                )),
            }
        };
        let Some(running) = self.running.borrow_mut().take() else {
            return;
        };
        self.dialog.set_can_close(true);
        self.navigation.set_pop_on_escape(true);
        let Some(page) = self.page.borrow().clone() else {
            return;
        };
        page.spinner.set_spinning(false);
        page.spinner.set_visible(false);
        page.progress.set_visible(false);
        page.run.set_sensitive(true);
        page.preview.set_sensitive(true);
        page.close.set_sensitive(true);
        page.close.set_label(tr!("Close"));
        match ended {
            Ok(CommandRun::Replied(reply)) if reply["ok"] == true => {
                show_reply(&page, &ids::command_sheet::reply_view(&reply["result"]));
                page.status.set_label(&ids::command_sheet::ran_line(
                    &running.line,
                    running.preview,
                ));
                if running.changes_font && !running.preview {
                    // The window takes the change in at once, and Undo names it.
                    self.shell.reload_now();
                }
            }
            Ok(CommandRun::Replied(reply)) => {
                let (message, next_step) = ids::command_sheet::error_view(&reply["error"]);
                page.error.set_label(&message);
                page.next_step.set_label(&next_step.unwrap_or_default());
            }
            Ok(CommandRun::Stopped) => {
                page.status
                    .set_label(&ids::command_sheet::stopped_line(&running.command));
            }
            Err(e) => {
                page.error.set_label(&crate::app::plain_error(
                    tr!("Could not run the command"),
                    &e,
                ));
            }
        }
    }
}

/// A choice: a drop-down at the end of a row titled by its caption. The
/// drop-down is the one stop for the keyboard, and a screen reader names it
/// by the argument's help, then reads the item that it shows.
fn menu_row(field: &Field, menu: &gtk::DropDown) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(field.caption.trim_end_matches(':'))
        .focusable(false)
        .build();
    menu.set_valign(gtk::Align::Center);
    row.add_suffix(menu);
    row
}

/// Show a reply: its values as rows, each object inside it as a group of
/// its own, its lists of records as tables, and its pictures with words that
/// say what they show.
fn show_reply(page: &CommandPage, view: &ReplyView) {
    for group in page.reply_groups.borrow_mut().drain(..) {
        page.reply.remove(&group);
    }
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();
    let new_group = |title: &str, groups: &mut Vec<adw::PreferencesGroup>| {
        let group = adw::PreferencesGroup::builder().title(title).build();
        page.reply.add(&group);
        groups.push(group.clone());
        group
    };
    let mut group = new_group(tr!("Reply"), &mut groups);
    for part in &view.parts {
        match part {
            ReplyPart::Row {
                identifier,
                label,
                value,
                ..
            } => {
                let row = adw::ActionRow::builder()
                    .title(label)
                    .focusable(true)
                    .build();
                let shown = gtk::Label::builder()
                    .label(value)
                    .xalign(1.0)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .selectable(true)
                    .max_width_chars(48)
                    .build();
                identify(&shown, identifier);
                row.add_suffix(&shown);
                // A screen reader reads the row by its label, then its value.
                row.upcast_ref::<gtk::Widget>()
                    .update_property(&[Property::Description(value)]);
                group.add(&row);
            }
            ReplyPart::Heading { label, .. } => {
                group = new_group(label, &mut groups);
            }
            ReplyPart::Table {
                identifier,
                label,
                columns,
                rows,
            } => {
                group = new_group(label, &mut groups);
                group.add(&table(identifier, label, columns, rows));
            }
            ReplyPart::Picture {
                identifier,
                label,
                path,
                alt,
            } => {
                group = new_group(label, &mut groups);
                let picture = gtk::Picture::for_filename(path);
                picture.set_alternative_text(Some(alt));
                picture.set_can_shrink(true);
                picture.set_content_fit(gtk::ContentFit::ScaleDown);
                picture.set_height_request(240);
                identify_named(&picture, identifier, alt);
                group.add(&picture);
            }
        }
    }
    if view.left_out > 0 {
        let more = gtk::Label::builder()
            .label(ids::command_sheet::left_out_line(view.left_out))
            .xalign(0.0)
            .wrap(true)
            .css_classes(vec!["dim-label"])
            .build();
        group.add(&more);
    }
    page.next_step
        .set_label(view.next_step.as_deref().unwrap_or_default());
    *page.reply_groups.borrow_mut() = groups;
}

/// A list of records as a table: one column for each key, one row each.
fn table(identifier: &str, label: &str, columns: &[String], rows: &[Vec<String>]) -> gtk::Widget {
    described_table(identifier, label, columns, rows, None)
}

/// [`table`], and what a screen reader reads as the table's value: its
/// rows in words (`description`).
pub(crate) fn described_table(
    identifier: &str,
    label: &str,
    columns: &[String],
    rows: &[Vec<String>],
    description: Option<&str>,
) -> gtk::Widget {
    let cells = Rc::new(rows.to_vec());
    let numbers: Vec<String> = (0..rows.len()).map(|i| i.to_string()).collect();
    let refs: Vec<&str> = numbers.iter().map(String::as_str).collect();
    let model = gtk::NoSelection::new(Some(gtk::StringList::new(&refs)));
    let view = gtk::ColumnView::builder()
        // Tab leaves the table after one row, and the arrow keys move from
        // row to row.
        .tab_behavior(gtk::ListTabBehavior::Item)
        .model(&model)
        .show_row_separators(true)
        .build();
    view.add_css_class("data-table");
    for (c, title) in columns.iter().enumerate() {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(Some(
                    &gtk::Label::builder()
                        .xalign(0.0)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .build(),
                ));
            }
        });
        let cells = cells.clone();
        factory.connect_bind(move |_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>()
                && let Some(cell) = item.child().and_downcast::<gtk::Label>()
                && let Some(row) = item
                    .item()
                    .and_downcast::<gtk::StringObject>()
                    .and_then(|s| s.string().parse::<usize>().ok())
            {
                let text = cells
                    .get(row)
                    .and_then(|r| r.get(c))
                    .cloned()
                    .unwrap_or_default();
                cell.set_label(&text);
                cell.set_tooltip_text(Some(&text));
            }
        });
        let column = gtk::ColumnViewColumn::builder()
            .title(title)
            .factory(&factory)
            .resizable(true)
            .expand(c + 1 == columns.len())
            .build();
        view.append_column(&column);
    }
    identify_named(&view, identifier, label);
    if let Some(description) = description {
        view.update_property(&[Property::Description(description)]);
    }
    let scroller = gtk::ScrolledWindow::builder()
        .child(&view)
        .min_content_height(i32::try_from(rows.len().min(8) * 28 + 32).unwrap_or(256))
        .max_content_height(256)
        .propagate_natural_height(true)
        .build();
    scroller.add_css_class("card");
    // With no row to take the focus, the pane takes it; it then reads as
    // the table that it holds.
    crate::identifier::name_pane(&scroller, label);
    scroller.upcast()
}
