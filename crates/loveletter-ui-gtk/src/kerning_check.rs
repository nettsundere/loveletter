//! Font › Kerning Check…: the pairs most worth a look, one at a time, most
//! telling first. These are the pairs that `kern check` lists. Each pair on
//! show is a "look". The sheet draws the pair and the words that hold it in
//! the font, with the kern being tried. Accept sets that kern by hand on the
//! sides that the look names, as `kern set` does, in one undo step. The next
//! look then comes up. The sheet does nothing that the CLI cannot do.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{CheckPair, Font, Op, Reading, TextPairs, VoiceSource, layout_text};
use loveletter_render::{Scene, SceneOptions, text_scene};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::{Shell, plain_error, trim_number};
use crate::draw::{Palette, draw_scene};
use crate::identifier::{identify, identify_named};

/// The sheet while it is open. The shell keeps a weak reference to it and
/// has it read the font again whenever the font changes. So an answer given
/// here, an undo, or a change that another process made all show at once.
#[derive(Debug)]
pub struct Sheet {
    shell: Rc<Shell>,
    /// The word lists of the font's scripts, read once when the sheet opens.
    texts: Vec<TextPairs>,
    /// The sides of the looks skipped while the sheet is open.
    skipped: RefCell<Vec<(String, String)>>,
    /// The look on show.
    look: RefCell<Option<CheckPair>>,
    /// The open font as it was when the look came up. The sheet sets the kern
    /// being tried on a copy of it, never on the font itself.
    base: RefCell<Option<Font>>,
    /// Whether the font has automatic kerning yet (`kerned` of `kern
    /// check`): without it an answer reaches its own pair only.
    kerned: std::cell::Cell<bool>,
    pair_scene: Rc<RefCell<Option<Scene>>>,
    words_scene: Rc<RefCell<Option<Scene>>>,
    progress: gtk::Label,
    /// Everything about one look; hidden when there is none.
    look_box: gtk::Box,
    pair: gtk::DrawingArea,
    words: gtk::DrawingArea,
    names: gtk::Label,
    value: gtk::Entry,
    tighter: gtk::Button,
    looser: gtk::Button,
    measured: gtk::Label,
    alike: gtk::Label,
    this_pair_only: gtk::CheckButton,
    voice: gtk::Label,
    state: gtk::Label,
    empty: gtk::Label,
    error: gtk::Label,
    /// The hand pairs whose ink runs together in this style, and the button
    /// that gives them back to the measure: hidden while there are none.
    collisions: gtk::Label,
    hand_back: gtk::Button,
    accept: gtk::Button,
    skip: gtk::Button,
}

/// Open the sheet on the open font.
pub fn show(shell: Rc<Shell>) {
    shell.warm_kerning();
    let Some(texts) = shell.with_font(|font| loveletter_font::text_pairs(font, &Reading::MIXED))
    else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };

    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_start(20)
        .margin_end(20)
        .margin_top(16)
        .margin_bottom(20)
        .build();

    let progress = line(ids::KERNING_CHECK_PROGRESS);
    progress.add_css_class("dim-label");
    column.append(&progress);

    let look_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .build();
    let pair_scene: Rc<RefCell<Option<Scene>>> = Rc::new(RefCell::new(None));
    let words_scene: Rc<RefCell<Option<Scene>>> = Rc::new(RefCell::new(None));
    let pair = drawn(ids::KERNING_CHECK_PAIR, tr!("Pair"), 120, &pair_scene);
    let words = drawn(
        ids::KERNING_CHECK_WORDS,
        tr!("The pair in words"),
        64,
        &words_scene,
    );
    look_box.append(&pair);
    // The glyphs by name: two letters of different scripts can look alike.
    let names = gtk::Label::builder()
        .label("")
        .css_classes(vec!["dim-label"])
        .build();
    look_box.append(&names);
    look_box.append(&words);

    let tighter = button(tr!("Tighter"), ids::KERNING_CHECK_TIGHTER);
    let looser = button(tr!("Looser"), ids::KERNING_CHECK_LOOSER);
    let value = gtk::Entry::builder()
        .width_chars(7)
        .xalign(0.5)
        .activates_default(true)
        .build();
    identify_named(&value, ids::KERNING_CHECK_VALUE, tr!("Kern value"));
    let kern_caption = gtk::Label::new(Some(tr!("Kern")));
    let nudge = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::Center)
        .build();
    nudge.append(&kern_caption);
    nudge.append(&tighter);
    nudge.append(&value);
    nudge.append(&looser);
    look_box.append(&nudge);

    let measured = line(ids::KERNING_CHECK_MEASURED);
    let alike = line(ids::KERNING_CHECK_ALIKE);
    let this_pair_only = gtk::CheckButton::with_label(tr!("This pair only"));
    identify(&this_pair_only, ids::KERNING_CHECK_THIS_PAIR_ONLY);
    look_box.append(&measured);
    look_box.append(&alike);
    look_box.append(&this_pair_only);
    let hint = gtk::Label::builder()
        .label(ids::kerning_check_hint())
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .css_classes(vec!["dim-label", "caption"])
        .build();
    look_box.append(&hint);
    column.append(&look_box);

    let empty = line(ids::KERNING_CHECK_EMPTY);
    empty.set_visible(false);
    column.append(&empty);

    let voice = line(ids::KERNING_CHECK_VOICE);
    let state = line(ids::KERNING_CHECK_STATE);
    voice.add_css_class("dim-label");
    state.add_css_class("dim-label");
    column.append(&voice);
    column.append(&state);

    // Hand pairs whose ink runs together in this style.
    let collisions = line(ids::KERNING_CHECK_COLLISIONS);
    collisions.add_css_class("warning");
    column.append(&collisions);

    let error = line(ids::KERNING_CHECK_ERROR);
    error.add_css_class("error");
    column.append(&error);

    let hand_back = button(
        tr!("Hand Back Colliding Pairs"),
        ids::KERNING_CHECK_HAND_BACK,
    );
    hand_back.set_tooltip_text(Some(tr!(
        "Clear the hand values of these pairs so the measure kerns them, in one undo step"
    )));
    hand_back.set_visible(false);
    let skip = button(tr!("Skip"), ids::KERNING_CHECK_SKIP);
    let done = button(tr!("Done"), ids::KERNING_CHECK_DONE);
    let accept = button(tr!("Accept"), ids::KERNING_CHECK_ACCEPT);
    accept.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&hand_back);
    buttons.append(&skip);
    buttons.append(&done);
    buttons.append(&accept);
    column.append(&buttons);

    // A click on these leaves the keyboard focus where it was, on Accept, so
    // Return still keeps the kern after the mouse moved it.
    for control in [
        tighter.upcast_ref::<gtk::Widget>(),
        looser.upcast_ref(),
        skip.upcast_ref(),
        hand_back.upcast_ref(),
        this_pair_only.upcast_ref(),
    ] {
        control.set_focus_on_click(false);
    }

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Kerning Check"))
        .content_width(560)
        .build();
    identify(&dialog, ids::KERNING_CHECK_SHEET);
    // In a window too short for the whole look the sheet scrolls rather
    // than spilling over its edge.
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&column)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scrolled));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&accept));
    // The focus does not start on the number field. With the focus anywhere
    // else, the arrow keys move the kern, so the person can keep a hand on
    // the keys while they watch the words.
    dialog.set_focus(Some(&accept));

    let sheet = Rc::new(Sheet {
        shell: shell.clone(),
        texts,
        skipped: RefCell::new(Vec::new()),
        look: RefCell::new(None),
        base: RefCell::new(None),
        kerned: std::cell::Cell::new(false),
        pair_scene,
        words_scene,
        progress,
        look_box,
        pair,
        words,
        names,
        value: value.clone(),
        tighter: tighter.clone(),
        looser: looser.clone(),
        measured,
        alike,
        this_pair_only: this_pair_only.clone(),
        voice,
        state,
        empty,
        error,
        collisions,
        hand_back: hand_back.clone(),
        accept: accept.clone(),
        skip: skip.clone(),
    });

    // The controls hold weak references to the sheet. The dialog holds it
    // until it closes, so a closed sheet is dropped and the shell stops
    // updating it.
    let weak = Rc::downgrade(&sheet);
    let on = move |f: fn(&Sheet)| {
        let weak = weak.clone();
        move || {
            if let Some(sheet) = weak.upgrade() {
                f(&sheet);
            }
        }
    };
    let nudge_tighter = on(|sheet| sheet.nudge(-ids::KERNING_CHECK_STEP));
    tighter.connect_clicked(move |_| nudge_tighter());
    let nudge_looser = on(|sheet| sheet.nudge(ids::KERNING_CHECK_STEP));
    looser.connect_clicked(move |_| nudge_looser());
    let typed = on(Sheet::draw_look);
    value.connect_changed(move |_| typed());
    let toggled = on(|sheet| {
        sheet.say_alike();
        sheet.draw_look();
    });
    this_pair_only.connect_toggled(move |_| toggled());
    let accepted = on(Sheet::accept);
    accept.connect_clicked(move |_| accepted());
    let skipped = on(Sheet::skip);
    skip.connect_clicked(move |_| skipped());
    let handed_back = on(Sheet::hand_back);
    hand_back.connect_clicked(move |_| handed_back());
    let dialog_for_done = dialog.clone();
    done.connect_clicked(move |_| {
        dialog_for_done.close();
    });

    // Left and Right move the kern while the number is not being typed.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak_for_keys = Rc::downgrade(&sheet);
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        let Some(sheet) = weak_for_keys.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let plain = (modifiers
            & (gtk::gdk::ModifierType::CONTROL_MASK
                | gtk::gdk::ModifierType::ALT_MASK
                | gtk::gdk::ModifierType::SUPER_MASK))
            .is_empty();
        let by = match key {
            gtk::gdk::Key::Left => -ids::KERNING_CHECK_STEP,
            gtk::gdk::Key::Right => ids::KERNING_CHECK_STEP,
            _ => return glib::Propagation::Proceed,
        };
        if !plain || sheet.typing() || sheet.look.borrow().is_none() {
            return glib::Propagation::Proceed;
        }
        sheet.nudge(by);
        glib::Propagation::Stop
    });
    dialog.add_controller(keys);

    let keep = RefCell::new(Some(sheet.clone()));
    dialog.connect_closed(move |_| {
        keep.borrow_mut().take();
    });

    shell.watch_kerning_check(&sheet);
    sheet.load();
    crate::app::present_named(&dialog, &shell.window);
}

impl Sheet {
    /// Read the font as it is now and show the first look that was not
    /// skipped, or report that there is none.
    pub fn load(&self) {
        self.read(true);
    }

    fn read(&self, again: bool) {
        let most = self.skipped.borrow().len() + 1;
        let read = self.shell.with_font(|font| {
            loveletter_font::kern_check_in(font, &self.texts, most).and_then(|check| {
                let source = loveletter_font::effective_voice(font)
                    .map(|(_, source)| source)
                    .unwrap_or(VoiceSource::Plain);
                let collisions = loveletter_font::hand_collisions(font)?;
                Ok((
                    check,
                    ids::voice_line(source),
                    ids::kerning_state_line(font),
                    font.clone(),
                    ids::kerning_check_collisions_line(&collisions),
                ))
            })
        });
        let (check, voice, state, font, collisions) = match read {
            Some(Ok(read)) => read,
            Some(Err(e)) => {
                self.show_nothing("");
                self.error
                    .set_label(&plain_error(tr!("Could not read the pairs to check"), &e));
                return;
            }
            // The font was closed under the sheet.
            None => {
                self.show_nothing(tr!("Open or create a font first."));
                return;
            }
        };
        let look = {
            let skipped = self.skipped.borrow();
            check
                .pairs
                .iter()
                .find(|look| {
                    !skipped
                        .iter()
                        .any(|(l, r)| *l == look.answer.left && *r == look.answer.right)
                })
                .cloned()
        };
        // Every remaining look was skipped, so they come round again.
        if look.is_none() && again && !self.skipped.borrow().is_empty() {
            self.skipped.borrow_mut().clear();
            return self.read(false);
        }
        self.error.set_label("");
        self.progress
            .set_label(&ids::kerning_check_progress_line(&check));
        self.voice.set_label(&voice);
        self.state.set_label(&state);
        self.collisions.set_label(&collisions);
        self.hand_back.set_visible(!collisions.is_empty());
        let Some(look) = look else {
            self.show_nothing(&ids::kerning_check_empty_line(&check));
            return;
        };
        self.empty.set_visible(false);
        self.look_box.set_visible(true);
        for control in [&self.accept, &self.skip, &self.tighter, &self.looser] {
            control.set_sensitive(true);
        }
        self.names
            .set_label(&format!("{} \u{b7} {}", look.left, look.right));
        self.measured
            .set_label(&ids::kerning_check_measured_line(&look));
        self.kerned.set(check.kerned);
        // In a font with no classes yet the sides are the pair itself.
        self.this_pair_only
            .set_sensitive(look.answer.left != look.left || look.answer.right != look.right);
        self.pair
            .update_property(&[Property::Description(&look.text)]);
        self.words
            .update_property(&[Property::Description(&ids::kerning_check_words_value(
                &look,
            ))]);
        let kern = trim_number(look.kern);
        *self.base.borrow_mut() = Some(font);
        *self.look.borrow_mut() = Some(look);
        // Each look starts with its own sides. When the toggle changes, it
        // updates the alike line itself; when it does not change, this code
        // updates the line.
        if self.this_pair_only.is_active() {
            self.this_pair_only.set_active(false);
        } else {
            self.say_alike();
        }
        // Setting the field draws the look, through its `changed` handler.
        // When the field already holds the same text, this code draws it.
        if self.value.text() == kern {
            self.draw_look();
        } else {
            self.value.set_text(&kern);
        }
    }

    /// No look to show: `text` in its place, and nothing to accept or skip.
    fn show_nothing(&self, text: &str) {
        *self.look.borrow_mut() = None;
        *self.base.borrow_mut() = None;
        *self.pair_scene.borrow_mut() = None;
        *self.words_scene.borrow_mut() = None;
        self.look_box.set_visible(false);
        self.empty.set_label(text);
        self.empty.set_visible(!text.is_empty());
        for control in [&self.accept, &self.skip, &self.tighter, &self.looser] {
            control.set_sensitive(false);
        }
    }

    /// Show on the alike line what else the answer sets: the pairs on the
    /// look's sides, or nothing more with "This pair only" ticked.
    fn say_alike(&self) {
        let line = match self.look.borrow().as_ref() {
            Some(_) if self.this_pair_only.is_active() => ids::kerning_check_this_pair_line(),
            Some(look) => ids::kerning_check_alike_line(look, self.kerned.get()),
            None => String::new(),
        };
        self.alike.set_label(&line);
    }

    /// The sides that the answer goes on: the look's sides, or its two glyphs
    /// for "This pair only".
    fn sides(&self, look: &CheckPair) -> (String, String) {
        if self.this_pair_only.is_active() {
            (look.left.clone(), look.right.clone())
        } else {
            (look.answer.left.clone(), look.answer.right.clone())
        }
    }

    /// Whether the number field has the keyboard focus.
    fn typing(&self) -> bool {
        self.value
            .root()
            .and_then(|root| root.focus())
            .is_some_and(|focus| focus == self.value || focus.is_ancestor(&self.value))
    }

    /// Draw the pair and its words with the kern in the field, on a copy of
    /// the font: nothing is recorded until Accept.
    fn draw_look(&self) {
        let look = self.look.borrow().clone();
        let (pair, words) = match (look, self.base.borrow().as_ref()) {
            (Some(look), Some(base)) => {
                let mut font = base.clone();
                if let Some(value) = number(&self.value.text()) {
                    let (left, right) = self.sides(&look);
                    // A kern that the font refuses is simply not drawn;
                    // Accept explains why.
                    let _ = loveletter_font::apply(
                        &mut font,
                        &Op::SetKern {
                            left,
                            right,
                            value: Some(value),
                            by_hand: true,
                        },
                    );
                }
                let scene = |text: &str| {
                    text_scene(&font, &layout_text(&font, text), &SceneOptions::SHAPE).ok()
                };
                (scene(&look.text), scene(&look.words.join(" ")))
            }
            _ => (None, None),
        };
        *self.pair_scene.borrow_mut() = pair;
        *self.words_scene.borrow_mut() = words;
        self.pair.queue_draw();
        self.words.queue_draw();
    }

    /// Move the kern being tried.
    fn nudge(&self, by: f64) {
        let Some(shown) = self.look.borrow().as_ref().map(|look| look.kern) else {
            return;
        };
        let from = number(&self.value.text()).unwrap_or(shown);
        self.value.set_text(&trim_number(from + by));
    }

    /// Record the answer. Once the font changes, the shell has the sheet read
    /// it again, which brings the next look up.
    fn accept(&self) {
        let Some(look) = self.look.borrow().clone() else {
            return;
        };
        let Some(value) = number(&self.value.text()) else {
            self.error.set_label(tr!("Kern must be a number."));
            return;
        };
        let (left, right) = self.sides(&look);
        if let Err(text) =
            self.shell
                .set_hand_pair(&left, &right, value, tr!("Could not record the answer"))
        {
            self.error.set_label(&text);
        }
    }

    /// Give every colliding hand pair back to the measure, in one undo step.
    /// Once the font changes, the shell has the sheet read it again.
    fn hand_back(&self) {
        if let Err(text) = self
            .shell
            .hand_back_colliding_pairs(tr!("Could not hand the pairs back"))
        {
            self.error.set_label(&text);
        }
    }

    /// The next look, and nothing recorded for this one.
    fn skip(&self) {
        let Some(sides) = self
            .look
            .borrow()
            .as_ref()
            .map(|look| (look.answer.left.clone(), look.answer.right.clone()))
        else {
            return;
        };
        self.skipped.borrow_mut().push(sides);
        self.load();
    }
}

/// A number as `kern set` takes it.
fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The largest width that a line of the sheet asks for, in characters.
/// Without this bound, a wrapping label asks for the width of its whole
/// text, and GTK then measures the sheet shorter than it turns out.
const LINE_CHARS: i32 = 60;

/// One line of text that wraps and starts at the left.
fn line(id: &str) -> gtk::Label {
    let label = gtk::Label::builder()
        .label("")
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .build();
    identify(&label, id);
    label
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// A strip named `name` that draws `scene` in the font. Its accessible
/// description tells what it shows, the way an image carries its alt text.
fn drawn(
    id: &str,
    name: &str,
    height: i32,
    scene: &Rc<RefCell<Option<Scene>>>,
) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_height(height)
        .hexpand(true)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    identify_named(&area, id, name);
    let scene = scene.clone();
    area.set_draw_func(move |area, cr, width, height| {
        if let Some(scene) = scene.borrow().as_ref() {
            let palette = Palette::from_widget(area);
            draw_scene(cr, scene, f64::from(width), f64::from(height), &palette);
        }
    });
    area
}
