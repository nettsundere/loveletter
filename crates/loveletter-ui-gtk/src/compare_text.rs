//! The "Compare Text" window: the same text in labelled rows, one per
//! source, as `loveletter render rows` sets them. A source is a style of the
//! font, the font as it stood some changes ago, or another font (a file or
//! an installed font's name). The person types the text, adds and removes
//! rows, and sees the picture that the command drew. The shell runs the
//! command off the main thread after every change to the rows, the text or
//! the size, and after every change to the font, whoever made it.
//!
//! The window stays open beside the main window, so that a person can edit
//! and watch the rows follow.

use loveletter_ui_text::tr;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// What the source menu offers, item by item.
#[derive(Debug, Clone, PartialEq)]
enum SourceItem {
    /// A style of the family, by name.
    Style(String),
    /// The open style some changes ago; the value field says how many.
    ChangesAgo,
    /// Another font; the value field holds a file or an installed name.
    AnotherFont,
}

/// The window's controls and the rows that it sets.
#[derive(Debug)]
pub struct CompareTextView {
    pub window: adw::Window,
    text: gtk::Entry,
    size: gtk::SpinButton,
    source: gtk::DropDown,
    items: RefCell<Vec<SourceItem>>,
    value: gtk::Entry,
    choose: gtk::Button,
    /// The next row's own caption; empty for the one that the command writes.
    caption: gtk::Entry,
    list: gtk::Box,
    picture: gtk::Picture,
    status: gtk::Label,
    /// The rows, top to bottom, as `render rows --row` names them.
    rows: RefCell<Vec<String>>,
    /// The picture shown now; it is deleted when the next one replaces it.
    shown: RefCell<Option<PathBuf>>,
    /// How many pictures this window has asked for: each goes to a file of
    /// its own, so that a new picture is never read from a cache of the old.
    pictures: Cell<u32>,
    shell: Weak<Shell>,
}

impl CompareTextView {
    /// The text that every row sets.
    pub fn text(&self) -> String {
        self.text.text().to_string()
    }

    /// The em of every row, in pixels.
    pub fn size(&self) -> f64 {
        self.size.value()
    }

    /// The rows, top to bottom, as `render rows --row` names them.
    pub fn rows(&self) -> Vec<String> {
        self.rows.borrow().clone()
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_label(text);
    }

    /// A file of its own for the next picture.
    pub fn next_picture(&self) -> PathBuf {
        let n = self.pictures.get() + 1;
        self.pictures.set(n);
        std::env::temp_dir().join(format!("loveletter-rows-{}-{}.png", std::process::id(), n))
    }

    /// Show what `render rows` set: its picture, what each row drew, and
    /// how many rows were set with the characters that each source lacks.
    pub fn show(&self, run: &loveletter_format::TextRowsRun) {
        let path = PathBuf::from(&run.path);
        self.picture.set_filename(Some(&path));
        let drawn: Vec<(&str, &str, &str)> = run
            .rows
            .iter()
            .map(|r| (r.source.as_str(), r.label.as_str(), r.layout_sha.as_str()))
            .collect();
        self.picture
            .update_property(&[Property::Description(&ids::compare_text_picture_value(
                &drawn,
            ))]);
        let old = self.shown.replace(Some(path.clone()));
        if let Some(old) = old.filter(|old| *old != path) {
            let _ = std::fs::remove_file(old);
        }
        let lacking: Vec<(&str, &str)> = run
            .rows
            .iter()
            .filter(|r| !r.missing.is_empty())
            .map(|r| (r.source.as_str(), r.missing.as_str()))
            .collect();
        self.set_status(&ids::compare_text_status(run.rows.len(), &lacking));
    }

    /// The picture that a run asked for and never showed, when the run
    /// failed: it goes, and the picture shown stays.
    pub fn forget_picture(&self, path: &std::path::Path) {
        if self.shown.borrow().as_deref() != Some(path) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Delete the picture shown, when the window closes.
    fn delete_shown(&self) {
        if let Some(old) = self.shown.borrow_mut().take() {
            let _ = std::fs::remove_file(old);
        }
    }

    /// Show the rows in the list, one line and a Remove button each.
    fn rebuild_list(self: &Rc<Self>) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let lines: Vec<String> = self
            .rows
            .borrow()
            .iter()
            .map(|r| ids::compare_text_row_line(r))
            .collect();
        self.list
            .update_property(&[Property::Description(&lines.join("\n"))]);
        for (i, line) in lines.iter().enumerate() {
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .build();
            let remove = gtk::Button::builder()
                .label(tr!("Remove"))
                .tooltip_text(tr!("Remove this row"))
                .build();
            identify(&remove, &ids::compare_text_remove(i));
            let this = Rc::downgrade(self);
            remove.connect_clicked(move |_| {
                if let Some(this) = this.upgrade() {
                    this.remove_row(i);
                }
            });
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(8)
                .accessible_role(gtk::AccessibleRole::ListItem)
                .build();
            row.update_property(&[Property::Label(line)]);
            row.append(&label);
            row.append(&remove);
            self.list.append(&row);
        }
    }

    fn remove_row(self: &Rc<Self>, index: usize) {
        {
            let mut rows = self.rows.borrow_mut();
            if index >= rows.len() {
                return;
            }
            rows.remove(index);
        }
        self.rebuild_list();
        self.request();
    }

    /// The source chosen in the menu.
    fn chosen(&self) -> Option<SourceItem> {
        self.items
            .borrow()
            .get(self.source.selected() as usize)
            .cloned()
    }

    /// The value field and Choose… serve only the sources that take a value.
    fn follow_source(&self) {
        let chosen = self.chosen();
        let takes_value = matches!(
            chosen,
            Some(SourceItem::ChangesAgo | SourceItem::AnotherFont)
        );
        self.value.set_sensitive(takes_value);
        self.choose
            .set_sensitive(chosen == Some(SourceItem::AnotherFont));
        match chosen {
            Some(SourceItem::ChangesAgo) => {
                if self.value.text().trim().parse::<usize>().is_err() {
                    self.value.set_text("1");
                }
                self.value.set_placeholder_text(Some("1"));
            }
            Some(SourceItem::AnotherFont) => {
                if self.value.text().trim().parse::<usize>().is_ok() {
                    self.value.set_text("");
                }
                self.value
                    .set_placeholder_text(Some(tr!("A font file or an installed font's name")));
            }
            _ => {
                self.value.set_text("");
                self.value.set_placeholder_text(None);
            }
        }
    }

    /// Add Row: the row that the source menu and the value field name, with
    /// the caption typed, at the bottom. A value that names no source says
    /// what to type instead.
    fn add_row(self: &Rc<Self>) {
        let value = self.value.text().trim().to_owned();
        let caption = self.caption.text().trim().to_owned();
        if caption.contains('=') {
            self.set_status(tr!("A caption cannot hold \u{201c}=\u{201d}."));
            return;
        }
        let row = match self.chosen() {
            Some(SourceItem::Style(name)) => format!("style:{name}"),
            Some(SourceItem::ChangesAgo) => match value.parse::<usize>() {
                Ok(n) if n > 0 => format!("before:{n}"),
                _ => {
                    self.set_status(tr!(
                        "Type how many changes ago, a whole number of 1 or more."
                    ));
                    return;
                }
            },
            Some(SourceItem::AnotherFont) => {
                if value.is_empty() {
                    self.set_status(tr!(
                        "Type a font file or the name of an installed font, or press Choose\u{2026}."
                    ));
                    return;
                }
                format!("font:{value}")
            }
            None => return,
        };
        self.rows
            .borrow_mut()
            .push(ids::compare_text_row_source(&row, &caption));
        self.caption.set_text("");
        self.rebuild_list();
        self.request();
    }

    /// Ask the shell to set the rows again.
    fn request(&self) {
        if let Some(shell) = self.shell.upgrade() {
            shell.request_compare_text();
        }
    }
}

/// Show the window, or bring it forward when it is already up.
pub fn show(shell: Rc<Shell>) {
    if let Some(view) = shell.compare_text_view() {
        view.window.present();
        return;
    }
    let Some((styles, text)) = shell.compare_text_start() else {
        shell.set_status(tr!("Open or create a font to compare it."));
        return;
    };
    let view = build(&shell, &styles, &text);
    shell.set_compare_text_view(Some(view.clone()));
    view.window.present();
    shell.request_compare_text();
}

fn build(shell: &Rc<Shell>, styles: &[String], text: &str) -> Rc<CompareTextView> {
    let caption = |text: &str| gtk::Label::builder().label(text).xalign(1.0).build();

    let text_field = gtk::Entry::builder().text(text).hexpand(true).build();
    identify_named(&text_field, ids::COMPARE_TEXT_TEXT, tr!("Text:"));
    let size = gtk::SpinButton::with_range(8.0, 512.0, 1.0);
    size.set_digits(0);
    size.set_value(f64::from(ids::COMPARE_TEXT_DEFAULT_SIZE));
    size.set_tooltip_text(Some(tr!("Pixels per em")));
    identify_named(&size, ids::COMPARE_TEXT_SIZE, tr!("Pixels per em"));

    let mut items: Vec<SourceItem> = styles
        .iter()
        .map(|s| SourceItem::Style(s.clone()))
        .collect();
    items.push(SourceItem::ChangesAgo);
    items.push(SourceItem::AnotherFont);
    let titles: Vec<&str> = items
        .iter()
        .map(|item| match item {
            SourceItem::Style(name) => name.as_str(),
            SourceItem::ChangesAgo => ids::compare_text_changes_item(),
            SourceItem::AnotherFont => ids::compare_text_font_item(),
        })
        .collect();
    let source = gtk::DropDown::from_strings(&titles);
    source.set_tooltip_text(Some(tr!("Source of the next row")));
    identify(&source, ids::COMPARE_TEXT_SOURCE);
    let value = gtk::Entry::builder().hexpand(true).sensitive(false).build();
    identify_named(
        &value,
        ids::COMPARE_TEXT_VALUE,
        tr!("A font file or an installed font's name"),
    );
    let choose = gtk::Button::builder()
        .label(tr!("Choose\u{2026}"))
        .sensitive(false)
        .tooltip_text(tr!(
            "Choose a font to set the row in: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ))
        .build();
    identify(&choose, ids::COMPARE_TEXT_CHOOSE);
    let caption_field = gtk::Entry::builder()
        .hexpand(true)
        .placeholder_text(tr!("Optional: the name over the row"))
        .tooltip_text(tr!(
            "A caption of your own for the next row, such as before; left empty, the caption names the source"
        ))
        .build();
    identify_named(&caption_field, ids::COMPARE_TEXT_CAPTION, tr!("Caption:"));
    let add = gtk::Button::builder()
        .label(tr!("Add Row"))
        .tooltip_text(tr!(
            "The same text in a style, the font some changes ago, or another font, one row each"
        ))
        .build();
    identify(&add, ids::COMPARE_TEXT_ADD);

    let form = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(8)
        .build();
    form.attach(&caption(tr!("Text:")), 0, 0, 1, 1);
    form.attach(&text_field, 1, 0, 3, 1);
    form.attach(&caption(tr!("Size:")), 4, 0, 1, 1);
    form.attach(&size, 5, 0, 1, 1);
    form.attach(&caption(tr!("Add row:")), 0, 1, 1, 1);
    form.attach(&source, 1, 1, 1, 1);
    form.attach(&value, 2, 1, 1, 1);
    form.attach(&choose, 3, 1, 1, 1);
    form.attach(&add, 4, 1, 2, 1);
    form.attach(&caption(tr!("Caption:")), 0, 2, 1, 1);
    form.attach(&caption_field, 1, 2, 3, 1);

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::COMPARE_TEXT_ROWS, tr!("Rows"));
    let list_scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .hexpand(true)
        .min_content_height(110)
        .max_content_height(160)
        .propagate_natural_height(true)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&list_scrolled, tr!("Rows"));
    let rows_caption = gtk::Label::builder()
        .label(tr!("Rows"))
        .xalign(0.0)
        .css_classes(vec!["heading"])
        .build();

    let picture = gtk::Picture::builder()
        .can_shrink(false)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .alternative_text(tr!("Text rows"))
        .build();
    identify_named(&picture, ids::COMPARE_TEXT_PICTURE, tr!("Text rows"));
    picture.update_property(&[Property::Description("-")]);
    let picture_scrolled = gtk::ScrolledWindow::builder()
        .child(&picture)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(240)
        .build();
    // The picture takes no focus, so the pane takes it, and the arrow keys
    // scroll the picture. A screen reader reads the pane by what it holds.
    crate::identifier::name_pane(&picture_scrolled, tr!("Text rows"));

    let status = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&status, ids::COMPARE_TEXT_STATUS);
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::COMPARE_TEXT_CLOSE);
    let bottom = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    bottom.append(&status);
    bottom.append(&close);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(12)
        .margin_bottom(20)
        .build();
    content.append(&form);
    content.append(&rows_caption);
    content.append(&list_scrolled);
    content.append(&picture_scrolled);
    content.append(&bottom);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));

    // A window of its own beside the main window, not a dialog over it: the
    // person keeps editing while the rows follow.
    let window = adw::Window::builder()
        .title(tr!("Compare Text"))
        .default_width(860)
        .default_height(680)
        .transient_for(&shell.window)
        .modal(false)
        .content(&toolbar)
        .build();
    // GTK gives the window its title as its accessible name, and a screen
    // reader announces that.
    identify(&window, ids::COMPARE_TEXT_WINDOW);

    let view = Rc::new(CompareTextView {
        window: window.clone(),
        text: text_field.clone(),
        size: size.clone(),
        source: source.clone(),
        items: RefCell::new(items),
        value: value.clone(),
        choose: choose.clone(),
        caption: caption_field.clone(),
        list,
        picture,
        status,
        rows: RefCell::new(styles.iter().map(|s| format!("style:{s}")).collect()),
        shown: RefCell::new(None),
        pictures: Cell::new(0),
        shell: Rc::downgrade(shell),
    });
    view.rebuild_list();

    // The rows follow the text and the size as they change.
    let this = Rc::downgrade(&view);
    text_field.connect_changed(move |_| {
        if let Some(this) = this.upgrade() {
            this.request();
        }
    });
    let this = Rc::downgrade(&view);
    size.connect_value_changed(move |_| {
        if let Some(this) = this.upgrade() {
            this.request();
        }
    });
    let this = Rc::downgrade(&view);
    source.connect_selected_notify(move |_| {
        if let Some(this) = this.upgrade() {
            this.follow_source();
        }
    });
    let this = Rc::downgrade(&view);
    add.connect_clicked(move |_| {
        if let Some(this) = this.upgrade() {
            this.add_row();
        }
    });
    // Enter in the value field or the caption field adds the row, as Add
    // Row does.
    for field in [&value, &caption_field] {
        let this = Rc::downgrade(&view);
        field.connect_activate(move |_| {
            if let Some(this) = this.upgrade() {
                this.add_row();
            }
        });
    }
    // Choose…: the platform's file dialog fills the value field. A UFO is a
    // folder, so it is typed; a designspace or a built font is chosen here.
    let parent = window.clone();
    let target = value.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!(
                "Choose a font to set the row in: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
            ))
            .build();
        let target = target.clone();
        picker.open(Some(&parent), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
            }
        });
    });
    let window_for_close = window.clone();
    close.connect_clicked(move |_| window_for_close.close());
    // Escape closes the window, as Close does.
    let keys = gtk::EventControllerKey::new();
    let window_for_escape = window.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            window_for_escape.close();
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    window.add_controller(keys);
    // A closed window is gone: the shell forgets it, and the next open
    // builds it afresh.
    let shell_for_close = Rc::downgrade(shell);
    let this = Rc::downgrade(&view);
    window.connect_close_request(move |_| {
        if let Some(this) = this.upgrade() {
            this.delete_shown();
        }
        if let Some(shell) = shell_for_close.upgrade() {
            shell.set_compare_text_view(None);
        }
        gtk::glib::Propagation::Proceed
    });
    view.follow_source();
    view
}
