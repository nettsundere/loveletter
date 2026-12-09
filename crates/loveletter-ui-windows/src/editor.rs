//! The glyph editor window. It shows the glyph's outline and skeleton with a
//! handle on every point, the letters around it on request, and the remarks
//! of the review. Every handle is a control of its own, laid over the
//! canvas, so that a screen reader or a test presses it to select it; its
//! value is where it stands. The arrow keys move the selection, and the
//! mouse drags it. Both paths end in the same op as `glyph set-skeleton`
//! (or `glyph set-outline` on a baked glyph).
//!
//! The window follows the font: after every change, made here or by an
//! agent, the shell has it show the glyph again.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use kurbo::{Affine, Point, Rect};
use loveletter_font::neighbours;
use loveletter_font::plugs;
use loveletter_font::{
    Font, Glyph, Handle, Moved, Op, add_point, delete_point, handles_of, move_handle,
    move_handle_alone, set_segment_curve,
};
use loveletter_render::{Scene, SceneOptions, canvas_frame, glyph_scene, outline_sha};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

mod inspector;

/// Space round the drawing, in pixels.
const PADDING: f64 = 32.0;
/// The side of a handle, in pixels; a press this near a point takes it.
const HANDLE: f64 = 18.0;
/// One zoom step, in or out.
const ZOOM_STEP: f64 = 1.25;
const ZOOM_MIN: f64 = 0.25;
const ZOOM_MAX: f64 = 16.0;
/// How far one notch of the wheel pans, in pixels.
const WHEEL_PAN: f64 = 24.0;
/// How near a dragged end must come to a plug to snap onto it, in pixels.
const SNAP_REACH: f64 = 8.0;
/// The smallest size of the window, in effective pixels: its toolbar, a
/// canvas that can still be drawn on, and the panel beside it, apart from
/// one another.
const MIN_WIDTH: f64 = 1000.0;
const MIN_HEIGHT: f64 = 640.0;

thread_local! {
    /// The editor, once it has opened; it hides rather than closes.
    static EDITOR: RefCell<Option<Rc<Editor>>> = const { RefCell::new(None) };
}

/// A drag of a handle under way: which handle, where the press was, and
/// whether Alt moves the point alone.
#[derive(Debug, Clone, Copy)]
struct Drag {
    index: usize,
    from: (f64, f64),
    alone: bool,
}

/// What an arrow key moves: a skeleton handle (alone, or with the end it
/// drags along), or the chosen mark.
#[derive(Debug, Clone, Copy, PartialEq)]
enum KeyTarget {
    Handle(usize, bool),
    Mark,
}

/// The arrow keys' move while a key is down: what it moves, and how far in
/// font units. The release stores it as one change.
#[derive(Debug, Clone, Copy)]
struct KeyMove {
    target: KeyTarget,
    dx: f64,
    dy: f64,
}

struct Editor {
    /// The move that the arrow keys make while one is down (item 225). A
    /// press shows the move at once, a held key adds to it, and the release
    /// stores it as one change.
    key_move: Cell<Option<KeyMove>>,
    window: Window,
    shown: Cell<bool>,
    drawing: Canvas,
    /// The guides' names and heights, at the left of the canvas.
    labels: Canvas,
    /// The note pins and the placed marks, each a control on the corner of
    /// what it stands for.
    items: Canvas,
    /// The marks placed on the glyph, with their bounds in font units.
    placed: RefCell<Vec<(loveletter_font::shapes::Placement, Rect)>>,
    /// The open notes pinned to the glyph: id, text, place in font units.
    pins: RefCell<Vec<(u64, String, Rect)>>,
    /// The mark that the arrow keys, `[`, `]`, `-` and `=` act on.
    chosen_mark: Cell<Option<usize>>,
    /// One slider per axis, under the canvas.
    axes: StackPanel,
    /// Where the sliders stand: the drawing is the glyph there.
    location: RefCell<BTreeMap<String, f64>>,
    points: Canvas,
    view: UserControl,
    view_value: Rc<RefCell<String>>,
    status: TextBlock,
    review: TextBlock,
    /// How the glyph reads, as the platform's recogniser reads it off the
    /// main thread, and the glyph that the review was measured on.
    legibility: TextBlock,
    reading: RefCell<loveletter_compile::legibility::GlyphReading>,
    measured: RefCell<Option<(String, Vec<loveletter_font::review::Finding>)>>,
    show_neighbours: CheckBox,
    context_field: TextBox,
    font: RefCell<Option<Font>>,
    glyph: RefCell<Option<Glyph>>,
    /// The glyph as a drag has it, drawn until the drag ends.
    dragged: RefCell<Option<Glyph>>,
    handles: RefCell<Vec<Handle>>,
    /// The handles' values, one cell each, which their controls report.
    handle_values: RefCell<Vec<Rc<RefCell<String>>>>,
    selected: Cell<Option<usize>>,
    slant: Cell<Affine>,
    scene: RefCell<Option<Scene>>,
    /// The frame that the drawing is fitted to: the band and all the ink,
    /// growing while the glyph stays open.
    framed: Cell<Option<Rect>>,
    zoom: Cell<f64>,
    pan: Cell<(f64, f64)>,
    /// `editor_value_with_refs` of the shown glyph.
    value: RefCell<String>,
    neighbours_on: Cell<bool>,
    context: RefCell<String>,
    neighbours: RefCell<Option<Scene>>,
    neighbours_value: RefCell<String>,
    plugs_value: RefCell<String>,
    /// True while the window fills its own controls, so that their handlers
    /// do not take that as the person's choice.
    filling: Cell<bool>,
    drag: Cell<Option<Drag>>,
    /// Whether the glyph has plugs that a dragged end snaps to.
    has_plugs: Cell<bool>,
    /// The panel beside the canvas: pen, strokes, ligature, family.
    inspector: RefCell<Option<Rc<inspector::Inspector>>>,
}

fn text_of(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

/// Whether the key is held down now.
fn held(key: VirtualKey) -> bool {
    InputKeyboardSource::GetKeyStateForCurrentThread(key)
        .is_ok_and(|state| (state.0 & CoreVirtualKeyStates::Down.0) != 0)
}

impl Editor {
    fn set_status(&self, text: &str) {
        let _ = self.status.SetText(text);
    }

    fn glyph_name(&self) -> Option<String> {
        self.glyph.borrow().as_ref().map(|g| g.name.clone())
    }

    fn inspector(&self) -> Option<Rc<inspector::Inspector>> {
        self.inspector.borrow().clone()
    }

    /// The id of the selected handle.
    fn selected_handle(&self) -> Option<String> {
        let index = self.selected.get()?;
        self.handles.borrow().get(index).map(|h| h.id.clone())
    }

    /// The id of the stroke that the selected handle belongs to, when a
    /// skeleton handle is selected (a baked glyph's handles name none).
    fn selected_stroke(&self) -> Option<String> {
        let index = self.selected.get()?;
        let handles = self.handles.borrow();
        let handle = handles.get(index)?;
        let glyph = self.glyph.borrow();
        let glyph = glyph.as_ref()?;
        if glyph.baked {
            return None;
        }
        glyph.strokes.get(handle.path).map(|s| s.id.clone())
    }

    /// Select the first point of the stroke `id`, so that a stroke just
    /// added can be moved at once.
    fn select_stroke(&self, id: &str) {
        let index = {
            let glyph = self.glyph.borrow();
            let Some(path) = glyph
                .as_ref()
                .and_then(|g| g.strokes.iter().position(|s| s.id == id))
            else {
                return;
            };
            self.handles
                .borrow()
                .iter()
                .position(|h| h.path == path && h.on_curve)
        };
        if index.is_some() {
            self.select(index);
        }
    }

    /// The canvas's size in pixels.
    fn size(&self) -> (f64, f64) {
        self.view
            .cast::<IFrameworkElement>()
            .map(|f| {
                (
                    f.ActualWidth().unwrap_or(0.0).max(1.0),
                    f.ActualHeight().unwrap_or(0.0).max(1.0),
                )
            })
            .unwrap_or((1.0, 1.0))
    }

    /// Font units to canvas pixels: the drawing fitted to the canvas, then
    /// magnified about its centre and scrolled.
    fn affine(&self) -> Affine {
        let (w, h) = self.size();
        let frame = self
            .framed
            .get()
            .unwrap_or_else(|| Rect::new(0.0, -250.0, 500.0, 750.0));
        let centre = kurbo::Vec2::new(w / 2.0, h / 2.0);
        let (dx, dy) = self.pan.get();
        Affine::translate(kurbo::Vec2::new(dx, dy))
            * Affine::translate(centre)
            * Affine::scale(self.zoom.get())
            * Affine::translate(-centre)
            * crate::scene::fit_affine(frame, w, h, PADDING)
    }

    /// Where a point of the font shows on the canvas, slant and all.
    fn shown_at(&self, x: f64, y: f64) -> Point {
        self.affine() * (self.slant.get() * Point::new(x, y))
    }

    /// A drag of `(dx, dy)` pixels, in font units, upright.
    fn font_delta(&self, dx: f64, dy: f64) -> (f64, f64) {
        let scale = self.affine().as_coeffs()[0].max(1e-9);
        let (fx, fy) = (dx / scale, -dy / scale);
        let shear = self.slant.get().as_coeffs()[2];
        (fx - shear * fy, fy)
    }

    /// Show `glyph` of `font`, keeping the selection when it still exists.
    fn show_glyph(&self, font: &Font, glyph: &Glyph) {
        let _ = self.window.SetTitle(&format!(
            "{} \u{2014} {} {}",
            glyph.name, font.info.family, font.info.style_name
        ));
        let handles = handles_of(glyph).unwrap_or_default();
        if self.selected.get().is_some_and(|i| i >= handles.len()) {
            self.selected.set(None);
        }
        let another = self.glyph_name().as_deref() != Some(glyph.name.as_str());
        if another {
            // A different glyph is fitted again, to its own ink.
            self.framed.set(None);
        }
        *self.handles.borrow_mut() = handles;
        self.slant.set(font.metrics.slant_of(glyph));
        *self.font.borrow_mut() = Some(font.clone());
        *self.glyph.borrow_mut() = Some(glyph.clone());
        *self.dragged.borrow_mut() = None;
        // The neighbours as the person left them for this font.
        self.neighbours_on.set(neighbours::shown_for(font));
        *self.context.borrow_mut() = neighbours::context_for(font, glyph);
        self.filling.set(true);
        let _ = self
            .show_neighbours
            .cast::<IToggleButton>()
            .and_then(|t| t.SetIsChecked(Some(self.neighbours_on.get())));
        if another {
            let _ = self
                .context_field
                .SetPlaceholderText(&neighbours::default_context(font, glyph));
            let _ = self
                .context_field
                .SetText(&neighbours::remembered_context(font).unwrap_or_default());
        }
        self.filling.set(false);
        self.rebuild_axes(font);
        self.rebuild_scene();
        self.rebuild_handles();
        self.rebuild_items(font, glyph);
        // A look-alike linked whole has no points of its own: say what
        // draws it.
        if let Some(source) = loveletter_font::parts::linked_to(font, glyph) {
            self.set_status(&ids::linked_line(source));
        }
        self.show_review(font, glyph);
        if let Some(inspector) = self.inspector() {
            inspector.show(self, font, glyph);
        }
    }

    /// The remarks of the review on the glyph, worst first, as `glyph
    /// review` gives them.
    fn show_review(&self, font: &Font, glyph: &Glyph) {
        // What the review measures shows at once; how the glyph reads is
        // worked out off the main thread and added when its verdict comes.
        let measured = loveletter_font::review_glyph(font, glyph).unwrap_or_default();
        *self.measured.borrow_mut() = Some((glyph.name.clone(), measured));
        self.show_findings(None);
        let _ = self.legibility.SetText(ids::legibility_reading());
        self.reading.borrow_mut().ask(font.clone(), &glyph.name);
    }

    /// The remarks of the review, worst first, with the reading's remarks
    /// once its verdict is in, as `glyph review` gives them.
    fn show_findings(&self, legibility: Option<&loveletter_font::legibility::GlyphLegibility>) {
        let lines = {
            let measured = self.measured.borrow();
            let Some((_, measured)) = measured.as_ref() else {
                return;
            };
            let mut findings = measured.clone();
            if let Some(l) = legibility {
                findings.extend(l.findings());
            }
            findings.sort_by_key(|f| f.severity);
            findings
                .iter()
                .map(|f| ids::review_line(f.severity.word(), &f.message))
                .collect::<Vec<_>>()
        };
        let _ = self.review.SetText(&ids::review_value(&lines));
    }

    /// Build the scene and the value for the glyph as it is.
    fn rebuild_scene(&self) {
        let (scene, value) = {
            let font = self.font.borrow();
            let glyph = self.glyph.borrow();
            let (Some(font), Some(glyph)) = (font.as_ref(), glyph.as_ref()) else {
                return;
            };
            // At the default location the drawing is the glyph; elsewhere
            // the same skeleton expanded with the interpolated style.
            let location = self.location.borrow();
            let shown = if loveletter_font::is_default_location(font, &location) {
                glyph.clone()
            } else {
                loveletter_font::interpolate_glyph(font, glyph, &location)
                    .unwrap_or_else(|_| glyph.clone())
            };
            let opts = SceneOptions {
                outline: true,
                skeleton: !glyph.baked,
                guides: true,
                handles: false,
            };
            let mut scene = glyph_scene(font, &shown, &opts).unwrap_or_default();
            // The reference outline from another font sits under the drawing.
            let reference = loveletter_render::reference_scene(font, &shown);
            reference.commands.into_iter().rev().for_each(|c| {
                scene.commands.insert(0, c);
            });
            let value = ids::editor_value_with_refs(
                &glyph.name,
                &outline_sha(&shown),
                glyph.background.is_some(),
                glyph.foreground.is_some(),
            );
            (scene, value)
        };
        // Fit the frame to the band and all the ink, growing it only while
        // the glyph stays open, so that an accent stays in view.
        self.framed
            .set(Some(canvas_frame(&scene, self.framed.get())));
        *self.scene.borrow_mut() = Some(scene);
        *self.value.borrow_mut() = value;
        self.rebuild_labels();
        self.rebuild_context(None);
        self.redraw();
    }

    /// One line of text a guide of the scene (baseline, x-height and the
    /// rest), which says its name and height, as a screen reader reads it.
    fn rebuild_labels(&self) {
        let _ = (|| -> Result<()> {
            let children = self.labels.cast::<IPanel>()?.Children()?;
            children.Clear()?;
            let guides = self
                .scene
                .borrow()
                .as_ref()
                .map(|s| s.labels.clone())
                .unwrap_or_default();
            for guide in guides {
                let label: TextBlock = crate::markup::load(&format!(
                    r#"<TextBlock {namespaces} Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7"/>"#,
                    namespaces = crate::markup::NAMESPACES
                ))?;
                label.SetText(&ids::guide_value(guide.name, guide.y))?;
                identify(&label, &ids::editor_guide(guide.name))?;
                children.Append(&label)?;
            }
            Ok(())
        })();
    }

    /// The neighbours and the plugs again, from the glyph as a drag has it
    /// (`shown`) or as it is.
    fn rebuild_context(&self, shown: Option<&Glyph>) {
        let font = self.font.borrow();
        let stored = self.glyph.borrow();
        let (Some(font), Some(glyph)) = (font.as_ref(), shown.or(stored.as_ref())) else {
            return;
        };
        let found = plugs::plugs(font, glyph);
        self.has_plugs.set(!found.is_empty());
        *self.plugs_value.borrow_mut() = if found.is_empty() {
            String::new()
        } else {
            let plugged: Vec<String> = plugs::plug_ends(font, glyph)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|e| e.plugged)
                .collect();
            ids::editor_plugged_suffix(&plugged)
        };
        let around = self
            .neighbours_on
            .get()
            .then(|| neighbours::neighbours(font, glyph, &self.context.borrow()).ok())
            .flatten();
        match around {
            Some(around) => {
                *self.neighbours_value.borrow_mut() = ids::editor_neighbours_suffix(
                    &around.context,
                    around.before,
                    around.after,
                    around.joined,
                );
                *self.neighbours.borrow_mut() =
                    loveletter_render::neighbours_scene(font, &around).ok();
            }
            None => {
                self.neighbours_value.borrow_mut().clear();
                *self.neighbours.borrow_mut() = None;
            }
        }
        drop((font, stored));
        self.refresh_value();
    }

    /// The canvas's value: the glyph and its outline's stamp, then what the
    /// canvas shows besides: the neighbours, the plugs, a frame wider than
    /// the band, and the zoom.
    fn refresh_value(&self) {
        let band = self.scene.borrow().as_ref().map(|s| s.frame);
        let frame = match (self.framed.get(), band) {
            (Some(shown), Some(band)) => ids::editor_frame_suffix(
                [shown.x0, shown.y0, shown.x1, shown.y1],
                [band.x0, band.y0, band.x1, band.y1],
            ),
            _ => String::new(),
        };
        *self.view_value.borrow_mut() = format!(
            "{}{}{}{frame}{}",
            self.value.borrow(),
            self.neighbours_value.borrow(),
            self.plugs_value.borrow(),
            ids::editor_zoom_suffix(self.zoom.get())
        );
    }

    /// Paint the drawing again: the neighbours, then the glyph (as a drag
    /// has it), then put the handles where their points show.
    fn redraw(&self) {
        let _ = (|| -> Result<()> {
            let children = self.drawing.cast::<IPanel>()?.Children()?;
            children.Clear()?;
            let affine = self.affine();
            let palette = crate::picture::palette_of(&self.view.cast()?);
            if let Some(scene) = self.neighbours.borrow().as_ref() {
                for shape in crate::scene::shapes_with(scene, affine, &palette)? {
                    children.Append(&shape)?;
                }
            }
            // A drag draws the glyph as it is dragged; otherwise the scene.
            let dragged = self.dragged.borrow().clone();
            let scene = match (dragged, self.font.borrow().as_ref()) {
                (Some(glyph), Some(font)) => {
                    let opts = SceneOptions {
                        outline: true,
                        skeleton: !glyph.baked,
                        guides: true,
                        handles: false,
                    };
                    glyph_scene(font, &glyph, &opts).ok()
                }
                _ => self.scene.borrow().clone(),
            };
            if let Some(scene) = scene {
                for shape in crate::scene::shapes_with(&scene, affine, &palette)? {
                    children.Append(&shape)?;
                }
            }
            Ok(())
        })();
        self.place_handles();
    }

    /// One control a handle, laid over the canvas: pressed, it selects its
    /// point; its value is where the point stands.
    fn rebuild_handles(&self) {
        let _ = (|| -> Result<()> {
            let children = self.points.cast::<IPanel>()?.Children()?;
            children.Clear()?;
            let mut values = Vec::new();
            let handles = self.handles.borrow().clone();
            for (i, h) in handles.iter().enumerate() {
                let value = Rc::new(RefCell::new(h.value()));
                let dot: Border = crate::markup::load(&format!(
                    r#"<Border {namespaces} Width="{side}" Height="{side}" CornerRadius="{round}" BorderThickness="2" Background="Transparent"/>"#,
                    namespaces = crate::markup::NAMESPACES,
                    side = HANDLE,
                    round = if h.on_curve { HANDLE / 2.0 } else { 2.0 },
                ))?;
                let point =
                    crate::picture::pressable(&h.id, &self.name_of(h), value.clone(), move || {
                        if let Some(editor) = EDITOR.with(|e| e.borrow().clone()) {
                            editor.select(Some(i));
                        }
                    })?;
                point.SetContent(&dot)?;
                let frame: IFrameworkElement = point.cast()?;
                frame.SetWidth(HANDLE)?;
                frame.SetHeight(HANDLE)?;
                children.Append(&point)?;
                values.push(value);
            }
            *self.handle_values.borrow_mut() = values;
            Ok(())
        })();
        self.place_handles();
    }

    /// One control for each open note pinned to the glyph, which opens the
    /// Notes sheet, and one for each placed mark, which chooses the mark.
    fn rebuild_items(&self, font: &Font, glyph: &Glyph) {
        use loveletter_font::model::NoteTarget;
        let handles = self.handles.borrow().clone();
        let slant = self.slant.get();
        let mut pins = Vec::new();
        for note in loveletter_font::notes::open(font) {
            let rect = match &note.target {
                NoteTarget::Region {
                    glyph: g,
                    x,
                    y,
                    width,
                    height,
                } if *g == glyph.name => Rect::new(*x, *y, x + width, y + height),
                NoteTarget::Handle { glyph: g, handle } if *g == glyph.name => {
                    let Some(h) = handles.iter().find(|h| &h.id == handle) else {
                        continue;
                    };
                    let p = slant * Point::new(h.x, h.y);
                    Rect::new(p.x - 12.0, p.y - 12.0, p.x + 12.0, p.y + 12.0)
                }
                _ => continue,
            };
            pins.push((note.id, note.text.clone(), rect));
        }
        let placed: Vec<(loveletter_font::shapes::Placement, Rect)> =
            loveletter_font::shapes::placements(font, &glyph.name)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|p| {
                    let rect =
                        loveletter_font::shapes::placement_bounds(font, &glyph.name, p.index)?;
                    Some((p, rect))
                })
                .collect();
        if self
            .chosen_mark
            .get()
            .is_some_and(|i| !placed.iter().any(|(p, _)| p.index == i))
        {
            self.chosen_mark.set(None);
        }
        let _ = (|| -> Result<()> {
            let children = self.items.cast::<IPanel>()?.Children()?;
            children.Clear()?;
            let button = |id: &str, words: &str| -> Result<Button> {
                let button: Button = crate::markup::load(&format!(
                    r#"<Button {namespaces} Width="{side}" Height="{side}" Padding="0" MinWidth="0" MinHeight="0" Opacity="0.6"/>"#,
                    namespaces = crate::markup::NAMESPACES,
                    side = HANDLE,
                ))?;
                identify_named(&button, id, words)?;
                ToolTipService::SetToolTip(&button, &PropertyValue::CreateString(words)?)?;
                Ok(button)
            };
            for (id, text, _) in &pins {
                let pin = button(&ids::editor_note_pin(*id), &ids::note_pin_label(*id, text))?;
                pin.cast::<IButtonBase>()?
                    .Click(|_, _| crate::notes::show())?
                    .forget();
                children.Append(&pin)?;
            }
            for (order, (p, _)) in placed.iter().enumerate() {
                let item = ids::placement_item(&p.mark, p.x, p.y, p.scale, p.rotate_deg);
                let mark = button(&ids::editor_mark(order), &item)?;
                let index = p.index;
                mark.cast::<IButtonBase>()?
                    .Click(move |_, _| {
                        if let Some(editor) = EDITOR.with(|e| e.borrow().clone()) {
                            editor.choose_mark(Some(index));
                        }
                    })?
                    .forget();
                children.Append(&mark)?;
            }
            Ok(())
        })();
        *self.pins.borrow_mut() = pins;
        *self.placed.borrow_mut() = placed;
        self.place_handles();
        // After an edit the chosen mark's line follows the font.
        if let Some(index) = self.chosen_mark.get() {
            self.choose_mark(Some(index));
        }
    }

    /// Choose a placed mark (or none): the keys then act on it.
    fn choose_mark(&self, index: Option<usize>) {
        self.chosen_mark.set(index);
        if index.is_some() {
            self.selected.set(None);
        }
        let line = index.and_then(|i| {
            self.placed
                .borrow()
                .iter()
                .find(|(p, _)| p.index == i)
                .map(|(p, _)| {
                    ids::mark_selected_line(&ids::placement_item(
                        &p.mark,
                        p.x,
                        p.y,
                        p.scale,
                        p.rotate_deg,
                    ))
                })
        });
        if let Some(line) = line {
            self.set_status(&line);
        }
        let _ = self
            .view
            .cast::<IUIElement>()
            .and_then(|e| e.Focus(FocusState::Programmatic));
    }

    /// An arrow key: show the move at once and add it to the move that the
    /// key makes until it is let go. A held key repeats about thirty times
    /// a second, and each press was a change of its own (item 225). A
    /// handle is drawn where it would land; a mark, whose drawing comes
    /// from the font's stored outline, is shown by the status line.
    fn key_nudge(&self, target: KeyTarget, dx: f64, dy: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (dx, dy) = match self.key_move.get() {
            Some(m) if m.target == target => (m.dx + dx, m.dy + dy),
            Some(_) => {
                self.store_key_move();
                (dx, dy)
            }
            None => (dx, dy),
        };
        self.key_move.set(Some(KeyMove { target, dx, dy }));
        match target {
            KeyTarget::Handle(index, alone) => self.preview_move(index, dx, dy, alone),
            KeyTarget::Mark => self.set_status(&ids::mark_key_move_line(dx, dy)),
        }
    }

    /// Store the arrow keys' move as one change: the change that a drag of
    /// the same distance, or the CLI given the whole distance, makes.
    fn store_key_move(&self) {
        let Some(m) = self.key_move.take() else {
            return;
        };
        match m.target {
            KeyTarget::Handle(index, alone) => {
                *self.dragged.borrow_mut() = None;
                self.commit_move(index, m.dx, m.dy, alone, false);
            }
            KeyTarget::Mark => self.nudge_mark(m.dx, m.dy),
        }
    }

    /// Move the chosen mark by `(dx, dy)` font units, as one change. The op
    /// is built from the font as it is on disk, so that an agent's change
    /// made meanwhile stays.
    fn nudge_mark(&self, dx: f64, dy: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(index), Some(name), Some(shell)) =
            (self.chosen_mark.get(), self.glyph_name(), Shell::current())
        else {
            return;
        };
        shell.reload_now();
        let failed = tr!("Could not move the mark");
        match shell.of_font(|font| {
            loveletter_font::shapes::nudge_placement_op(font, &name, index, (dx, dy))
        }) {
            Some(Ok(op)) => {
                if let Err(text) = shell.op_execute(op, failed) {
                    self.set_status(&text);
                }
            }
            Some(Err(e)) => self.set_status(&plain_error(failed, &e)),
            None => {}
        }
    }

    /// Scale the chosen mark by `scale_by` and turn it by `rotate_by`
    /// degrees about its origin, as one change.
    fn turn_mark(&self, scale_by: f64, rotate_by: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(index), Some(name), Some(shell)) =
            (self.chosen_mark.get(), self.glyph_name(), Shell::current())
        else {
            return;
        };
        shell.reload_now();
        let failed = tr!("Could not scale or turn the mark");
        match shell.of_font(|font| {
            loveletter_font::shapes::turn_placement_op(font, &name, index, scale_by, rotate_by)
        }) {
            Some(Ok(op)) => {
                if let Err(text) = shell.op_execute(op, failed) {
                    self.set_status(&text);
                }
            }
            Some(Err(e)) => self.set_status(&plain_error(failed, &e)),
            None => {}
        }
    }

    /// The keys that act on a chosen mark: the arrows move it, `[` and `]`
    /// turn it, `-` and `=` scale it (Shift for fine steps), Escape lets it
    /// go. Returns whether the key was the mark's.
    fn mark_key(&self, key: VirtualKey, control: bool, shift: bool) -> bool {
        if self.chosen_mark.get().is_none() {
            return false;
        }
        let step = if control {
            100.0
        } else if shift {
            10.0
        } else {
            1.0
        };
        match key {
            VirtualKey::Left => self.key_nudge(KeyTarget::Mark, -step, 0.0),
            VirtualKey::Right => self.key_nudge(KeyTarget::Mark, step, 0.0),
            VirtualKey::Up => self.key_nudge(KeyTarget::Mark, 0.0, step),
            VirtualKey::Down => self.key_nudge(KeyTarget::Mark, 0.0, -step),
            // `[` and `]`.
            VirtualKey(219) => self.turn_mark(1.0, if shift { 1.0 } else { 5.0 }),
            VirtualKey(221) => self.turn_mark(1.0, if shift { -1.0 } else { -5.0 }),
            // `-` and `=`.
            VirtualKey(189) if !control => {
                self.turn_mark(1.0 / if shift { 1.01 } else { 1.05 }, 0.0)
            }
            VirtualKey(187) if !control => self.turn_mark(if shift { 1.01 } else { 1.05 }, 0.0),
            VirtualKey::Escape => self.chosen_mark.set(None),
            _ => return false,
        }
        true
    }

    /// Put each handle where its point shows, the selected one in the
    /// accent colour, and each guide's line of text beside its guide.
    fn place_handles(&self) {
        if let Ok(items) = self.items.cast::<IPanel>().and_then(|p| p.Children()) {
            let affine = self.affine();
            let rects: Vec<Rect> = self
                .pins
                .borrow()
                .iter()
                .map(|(_, _, r)| *r)
                .chain(self.placed.borrow().iter().map(|(_, r)| *r))
                .collect();
            for (i, rect) in rects.iter().enumerate() {
                if let Ok(item) = items.GetAt(i as u32) {
                    // On the item's corner, so that its middle stays free.
                    let r = affine.transform_rect_bbox(*rect);
                    let _ = Canvas::SetLeft(&item, r.x0 - HANDLE / 2.0);
                    let _ = Canvas::SetTop(&item, r.y0 - HANDLE / 2.0);
                }
            }
        }
        if let Ok(labels) = self.labels.cast::<IPanel>().and_then(|p| p.Children()) {
            let affine = self.affine();
            let guides = self
                .scene
                .borrow()
                .as_ref()
                .map(|s| s.labels.clone())
                .unwrap_or_default();
            for (i, guide) in guides.iter().enumerate() {
                if let Ok(label) = labels.GetAt(i as u32) {
                    let p = affine * Point::new(0.0, guide.y);
                    let _ = Canvas::SetLeft(&label, 4.0);
                    let _ = Canvas::SetTop(&label, p.y - 16.0);
                }
            }
        }
        let Ok(children) = self.points.cast::<IPanel>().and_then(|p| p.Children()) else {
            return;
        };
        let handles = self.handles.borrow();
        let selected = self.selected.get();
        let palette = self
            .view
            .cast::<IFrameworkElement>()
            .map(|f| crate::picture::palette_of(&f));
        for (i, h) in handles.iter().enumerate() {
            let Ok(element) = children.GetAt(i as u32) else {
                continue;
            };
            let p = self.shown_at(h.x, h.y);
            let _ = Canvas::SetLeft(&element, p.x - HANDLE / 2.0);
            let _ = Canvas::SetTop(&element, p.y - HANDLE / 2.0);
            if let (Ok(palette), Ok(dot)) = (
                palette.as_ref(),
                element
                    .cast::<IContentControl>()
                    .and_then(|c| c.Content())
                    .and_then(|c| c.cast::<Border>()),
            ) {
                let colour = if selected == Some(i) {
                    palette.accent
                } else {
                    palette.guide
                };
                if let Ok(brush) =
                    SolidColorBrush::CreateInstanceWithColor(colour).and_then(|b| b.cast::<Brush>())
                {
                    let _ = dot.SetBorderBrush(&brush);
                }
            }
        }
    }

    /// What a screen reader says for a handle: which point of which stroke.
    fn name_of(&self, h: &Handle) -> String {
        let glyph = self.glyph.borrow();
        let Some(glyph) = glyph.as_ref().filter(|g| !g.baked) else {
            return ids::handle_name(h.on_curve, h.path, h.index);
        };
        let Some(stroke) = glyph.strokes.get(h.path) else {
            return ids::handle_name(h.on_curve, h.path, h.index);
        };
        let ordinal = glyph
            .strokes
            .iter()
            .take(h.path)
            .filter(|s| s.role == stroke.role)
            .count()
            + 1;
        let of_role = glyph
            .strokes
            .iter()
            .filter(|s| s.role == stroke.role)
            .count();
        ids::stroke_handle_name(stroke.role.word(), ordinal, of_role, h.on_curve, h.index)
    }

    /// Select one handle (or none), and say which.
    fn select(&self, index: Option<usize>) {
        self.selected.set(index);
        // A point and a placed mark are never chosen at once.
        if index.is_some() {
            self.chosen_mark.set(None);
        }
        let text = match index.and_then(|i| self.handles.borrow().get(i).cloned()) {
            Some(h) => trf!("Selected {} at {}", self.name_of(&h), h.value()),
            None => tr!("Nothing selected. Press a point, then use the arrow keys.").into(),
        };
        self.set_status(&text);
        self.place_handles();
        if let Some(inspector) = self.inspector() {
            inspector.follow_selection(self);
        }
        let _ = self
            .view
            .cast::<IUIElement>()
            .and_then(|e| e.Focus(FocusState::Programmatic));
    }

    /// The handle nearest to a pixel of the canvas, within a handle's reach.
    fn hit_test(&self, x: f64, y: f64) -> Option<usize> {
        let handles = self.handles.borrow();
        let mut best: Option<(usize, f64)> = None;
        for (i, h) in handles.iter().enumerate() {
            let p = self.shown_at(h.x, h.y);
            let d = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
            if d <= HANDLE && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    fn handle_id(&self, index: usize) -> Option<String> {
        self.handles.borrow().get(index).map(|h| h.id.clone())
    }

    /// One slider per axis of the font. A slider keeps its value across
    /// glyphs; a new one starts at the axis's default.
    fn rebuild_axes(&self, font: &Font) {
        let _ = (|| -> Result<()> {
            let children = self.axes.cast::<IPanel>()?.Children()?;
            let names: Vec<String> = font.axes.iter().map(|a| a.name.clone()).collect();
            // The same axes keep their sliders and the values that they hold.
            let held: Vec<String> = self.location.borrow().keys().cloned().collect();
            let mut wanted = names.clone();
            wanted.sort();
            let same = children.Size()? as usize == names.len() && held == wanted;
            if same {
                return Ok(());
            }
            children.Clear()?;
            let mut location = BTreeMap::new();
            for axis in &font.axes {
                let at = self
                    .location
                    .borrow()
                    .get(&axis.name)
                    .copied()
                    .unwrap_or(axis.default)
                    .clamp(axis.minimum, axis.maximum);
                location.insert(axis.name.clone(), at);
                let slider: Slider = crate::markup::load(&format!(
                    r#"<Slider {namespaces} Minimum="{min}" Maximum="{max}" StepFrequency="1" Header="{name}"/>"#,
                    namespaces = crate::markup::NAMESPACES,
                    min = axis.minimum,
                    max = axis.maximum,
                    name = axis.name.replace('&', "&amp;").replace('"', "&quot;"),
                ))?;
                identify_named(&slider, &ids::editor_axis(&axis.name), &axis.name)?;
                slider.cast::<IRangeBase>()?.SetValue(at)?;
                let name = axis.name.clone();
                slider
                    .cast::<IRangeBase>()?
                    .ValueChanged(move |_, args| {
                        let (Some(editor), Some(args)) =
                            (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
                        else {
                            return;
                        };
                        if editor.filling.get() {
                            return;
                        }
                        let Ok(value) = args.NewValue() else {
                            return;
                        };
                        let mut location = editor.location.borrow().clone();
                        location.insert(name.clone(), value);
                        editor.set_location(location);
                    })?
                    .forget();
                children.Append(&slider)?;
            }
            *self.location.borrow_mut() = location;
            Ok(())
        })();
    }

    /// The sliders moved: draw the glyph there, and say whether it can be
    /// edited there.
    fn set_location(&self, location: BTreeMap<String, f64>) {
        *self.location.borrow_mut() = location;
        *self.dragged.borrow_mut() = None;
        self.rebuild_scene();
        match self.read_only_line() {
            Some(line) => self.set_status(&line),
            None => self.select(self.selected.get()),
        }
    }

    /// Why nothing can move now: the drawing is interpolated, not the
    /// master that a person edits. None at the default location.
    fn read_only_line(&self) -> Option<String> {
        let font = self.font.borrow();
        let font = font.as_ref()?;
        let location = self.location.borrow();
        if loveletter_font::is_default_location(font, &location) {
            return None;
        }
        let shown: Vec<(String, f64)> = font
            .axes
            .iter()
            .map(|a| {
                (
                    a.name.clone(),
                    location.get(&a.name).copied().unwrap_or(a.default),
                )
            })
            .collect();
        let default: Vec<(String, f64)> = font
            .axes
            .iter()
            .map(|a| (a.name.clone(), a.default))
            .collect();
        Some(ids::editor_read_only_line(&shown, &default))
    }

    /// Say why nothing moves, when the drawing is interpolated.
    fn refuse_if_read_only(&self) -> bool {
        match self.read_only_line() {
            Some(line) => {
                self.set_status(&line);
                true
            }
            None => false,
        }
    }

    /// Put a dragged end that comes near a plug on that plug: within a few
    /// pixels on screen the end snaps to it, and its control turns to the
    /// plug's angle. Any other move stays as it is.
    fn snapped(&self, original: &Glyph, id: &str, moved: Moved) -> Moved {
        let Moved::Strokes(strokes) = &moved else {
            return moved;
        };
        if !self.has_plugs.get() {
            return moved;
        }
        let mut shown = original.clone();
        shown.strokes = strokes.clone();
        let reach = SNAP_REACH / self.affine().as_coeffs()[0].max(1e-9);
        match self
            .font
            .borrow()
            .as_ref()
            .and_then(|font| plugs::snap(font, &shown, id, reach))
        {
            Some((_, snapped)) => snapped,
            None => moved,
        }
    }

    /// Scroll the drawing by `(dx, dy)` pixels.
    fn pan_by(&self, dx: f64, dy: f64) {
        let (x, y) = self.pan.get();
        self.pan.set((x + dx, y + dy));
        self.redraw();
    }

    /// Draw the glyph as a drag of `(dx, dy)` font units would leave it.
    fn preview_move(&self, index: usize, dx: f64, dy: f64, alone: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some(original) = self.glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self.handle_id(index) else {
            return;
        };
        let moved = if alone {
            move_handle_alone(&original, &id, dx, dy)
        } else {
            move_handle(&original, &id, dx, dy)
        };
        let moved = moved.map(|m| self.snapped(&original, &id, m));
        let mut shown = original;
        match moved {
            Ok(Moved::Strokes(strokes)) => shown.strokes = strokes,
            Ok(Moved::Outline(outline)) => shown.outline = outline,
            Err(_) => return,
        }
        self.rebuild_context(Some(&shown));
        *self.dragged.borrow_mut() = Some(shown);
        self.redraw();
    }

    /// Move a handle by `(dx, dy)` font units, as one change. A drag is
    /// released where it snapped (`snap`); the arrow keys step freely.
    fn commit_move(&self, index: usize, dx: f64, dy: f64, alone: bool, snap: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some(glyph) = self.glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self.handle_id(index) else {
            return;
        };
        let moved = if alone {
            move_handle_alone(&glyph, &id, dx, dy)
        } else {
            move_handle(&glyph, &id, dx, dy)
        };
        let moved = moved.map(|m| {
            if snap {
                self.snapped(&glyph, &id, m)
            } else {
                m
            }
        });
        match moved {
            Ok(moved) => {
                commit(&glyph.name, moved);
                self.select(Some(index));
            }
            Err(e) => self.set_status(&plain_error(tr!("Could not move"), &e)),
        }
    }

    /// `c` and `l`: the segment that ends at the selected point becomes a
    /// curve or a line.
    fn curve_segment(&self, curve: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(glyph), Some(index)) = (self.glyph.borrow().clone(), self.selected.get()) else {
            return;
        };
        let Some(id) = self.handle_id(index) else {
            return;
        };
        match set_segment_curve(&glyph, &id, curve) {
            Ok(moved) => {
                commit(&glyph.name, moved);
                self.select(Some(index));
            }
            Err(e) => self.set_status(&plain_error(tr!("Could not curve"), &e)),
        }
    }

    /// Add Point: split the segment that ends at the selected point.
    fn add_point(&self) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(glyph), Some(index)) = (self.glyph.borrow().clone(), self.selected.get()) else {
            return self.set_status(tr!("Press a point first."));
        };
        let Some(id) = self.handle_id(index) else {
            return;
        };
        match add_point(&glyph, &id) {
            Ok((moved, new)) => {
                commit(&glyph.name, moved);
                let at = self.handles.borrow().iter().position(|h| h.id == new.id);
                self.select(at);
            }
            Err(e) => self.set_status(&plain_error(tr!("Could not add a point"), &e)),
        }
    }

    /// Delete Point: remove the selected point; its neighbours join with a
    /// line.
    fn delete_point(&self) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(glyph), Some(index)) = (self.glyph.borrow().clone(), self.selected.get()) else {
            return self.set_status(tr!("Press a point first."));
        };
        let Some(id) = self.handle_id(index) else {
            return;
        };
        match delete_point(&glyph, &id) {
            Ok(moved) => {
                self.select(None);
                commit(&glyph.name, moved);
                self.set_status(&trf!("Deleted {}.", id));
            }
            Err(e) => self.set_status(&plain_error(tr!("Could not delete the point"), &e)),
        }
    }

    fn zoom_by(&self, factor: f64) {
        self.zoom
            .set((self.zoom.get() * factor).clamp(ZOOM_MIN, ZOOM_MAX));
        self.refresh_value();
        self.redraw();
    }

    /// Zoom to Fit: fit the drawing to the canvas again, to its ink as it
    /// is now.
    fn zoom_to_fit(&self) {
        self.zoom.set(1.0);
        self.pan.set((0.0, 0.0));
        let fitted = self.scene.borrow().as_ref().map(|s| canvas_frame(s, None));
        self.framed.set(fitted);
        self.refresh_value();
        self.redraw();
    }

    /// Show Neighbours: show or hide the letters around the glyph, and keep
    /// the choice for the font.
    fn set_neighbours_shown(&self, on: bool) {
        self.neighbours_on.set(on);
        if let Some(font) = self.font.borrow().as_ref()
            && let Err(e) = neighbours::remember(font, None, Some(on))
        {
            self.set_status(&plain_error(tr!("Could not remember the neighbours"), &e));
        }
        self.rebuild_context(None);
        self.redraw();
    }

    /// The letters typed round the glyph: kept for the font, and shown.
    fn context_typed(&self) {
        if self.filling.get() {
            return;
        }
        let typed = text_of(&self.context_field).trim().to_owned();
        let (Some(font), Some(glyph)) = (self.font.borrow().clone(), self.glyph.borrow().clone())
        else {
            return;
        };
        if !typed.is_empty()
            && let Err(e) = neighbours::neighbours(&font, &glyph, &typed)
        {
            return self.set_status(&plain_error(tr!("Neighbours"), &e));
        }
        if let Err(e) = neighbours::remember(&font, Some(&typed), None) {
            return self.set_status(&plain_error(tr!("Could not remember the neighbours"), &e));
        }
        *self.context.borrow_mut() = if typed.is_empty() {
            neighbours::context_for(&font, &glyph)
        } else {
            typed
        };
        if !self.neighbours_on.get() {
            self.filling.set(true);
            let _ = self
                .show_neighbours
                .cast::<IToggleButton>()
                .and_then(|t| t.SetIsChecked(Some(true)));
            self.filling.set(false);
            self.set_neighbours_shown(true);
        } else {
            self.rebuild_context(None);
            self.redraw();
        }
    }

    /// Ctrl+Shift and an arrow: put the selected end of a stroke on a plug
    /// of the next letter, the high one (Up), the low one (Down), or the
    /// nearest (Left, Right).
    fn jump_to_plug(&self, high: Option<bool>) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(glyph), Some(index)) = (self.glyph.borrow().clone(), self.selected.get()) else {
            return self.set_status(tr!("Press a point first."));
        };
        let Some(id) = self.handle_id(index) else {
            return;
        };
        let plugged = match self.font.borrow().as_ref() {
            Some(font) => plugs::plug_in(font, &glyph, &id, high),
            None => return,
        };
        match plugged {
            Ok((plug, moved)) => {
                commit(&glyph.name, moved);
                self.select(Some(index));
                self.set_status(&trf!("Plugged in: {}", plug.name()));
            }
            Err(e) => self.set_status(&plain_error(tr!("Could not plug in"), &e)),
        }
    }

    /// A key on the canvas.
    fn key(&self, key: VirtualKey) -> bool {
        let control = held(VirtualKey::Control);
        let shift = held(VirtualKey::Shift);
        let alt = held(VirtualKey::Menu);
        if !(control && shift) && self.mark_key(key, control, shift) {
            return true;
        }
        if control && shift {
            let high = match key {
                VirtualKey::Up => Some(Some(true)),
                VirtualKey::Down => Some(Some(false)),
                VirtualKey::Left | VirtualKey::Right => Some(None),
                _ => None,
            };
            if let Some(high) = high {
                self.jump_to_plug(high);
                return true;
            }
        }
        match key {
            VirtualKey::Left | VirtualKey::Right | VirtualKey::Up | VirtualKey::Down => {
                let Some(index) = self.selected.get() else {
                    self.set_status(tr!("Press a point first."));
                    return true;
                };
                let step = if control {
                    100.0
                } else if shift {
                    10.0
                } else {
                    1.0
                };
                let (dx, dy) = match key {
                    VirtualKey::Left => (-step, 0.0),
                    VirtualKey::Right => (step, 0.0),
                    VirtualKey::Up => (0.0, step),
                    _ => (0.0, -step),
                };
                self.key_nudge(KeyTarget::Handle(index, alt), dx, dy);
                true
            }
            VirtualKey::Tab if !control => {
                let count = self.handles.borrow().len();
                if count > 0 {
                    let next = self.selected.get().map_or(0, |i| (i + 1) % count);
                    self.select(Some(next));
                }
                true
            }
            VirtualKey::C if !control => {
                self.curve_segment(true);
                true
            }
            VirtualKey::L if !control => {
                self.curve_segment(false);
                true
            }
            _ => false,
        }
    }
}

fn is_arrow(key: VirtualKey) -> bool {
    matches!(
        key,
        VirtualKey::Left | VirtualKey::Right | VirtualKey::Up | VirtualKey::Down
    )
}

/// An edit of the editor's glyph, as one change of the font.
fn commit(name: &str, moved: Moved) {
    let Some(shell) = Shell::current() else {
        return;
    };
    let op = match moved {
        Moved::Strokes(strokes) => Op::SetStrokes {
            glyph: name.to_owned(),
            strokes,
        },
        Moved::Outline(outline) => Op::SetOutline {
            glyph: name.to_owned(),
            outline,
        },
    };
    if let Err(text) = shell.op_execute(op, tr!("Could not change the glyph"))
        && let Some(editor) = EDITOR.with(|e| e.borrow().clone())
    {
        editor.set_status(&text);
    }
}

/// The window's tick: show the legibility verdict once it is in, for the
/// glyph that is still shown.
pub fn poll() {
    let Some(editor) = EDITOR.with(|e| e.borrow().clone()) else {
        return;
    };
    let verdict = editor.reading.borrow_mut().poll();
    if let Some(l) = verdict {
        let current = editor
            .measured
            .borrow()
            .as_ref()
            .is_some_and(|(name, _)| *name == l.glyph);
        if current {
            let _ = editor
                .legibility
                .SetText(&ids::legibility_line(&l.said, l.skipped.as_deref()));
            editor.show_findings(Some(&l));
        }
    }
}

/// The font changed, here or in another process: the open editor shows its
/// glyph again, or hides when the glyph is gone.
pub fn refresh(shell: &Shell) {
    let Some(editor) = EDITOR.with(|e| e.borrow().clone()) else {
        return;
    };
    if !editor.shown.get() {
        return;
    }
    let Some(name) = editor.glyph_name() else {
        return;
    };
    let found = shell.of_font(|font| font.glyphs.get(&name).map(|g| (font.clone(), g.clone())));
    match found.flatten() {
        Some((font, glyph)) => editor.show_glyph(&font, &glyph),
        None => {
            editor.shown.set(false);
            let _ = editor.window.Close();
        }
    }
}

/// Close the editor's window, when it is open.
pub fn close() {
    if let Some(editor) = EDITOR.with(|e| e.borrow_mut().take()) {
        let _ = editor.window.Close();
    }
}

/// Edit: open the glyph that the field names, adding it when the font has
/// none of that name.
pub fn open_from_field() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let name = shell.field_text();
    open(&shell, name.trim());
}

/// Open the editor on `name`.
pub fn open(shell: &Shell, name: &str) {
    if name.is_empty() {
        return shell.set_status(tr!("Type a glyph name first."));
    }
    let Some(exists) = shell.of_font(|font| font.glyphs.contains_key(name)) else {
        return shell.set_status(tr!("Open or create a font first."));
    };
    if !exists {
        let op = Op::AddGlyph {
            name: name.to_owned(),
            unicodes: vec![],
            advance: 500.0,
        };
        if let Err(text) = shell.op_execute(op, tr!("Could not add the glyph")) {
            return shell.set_status(&text);
        }
    }
    let editor = match EDITOR.with(|e| e.borrow().clone()) {
        Some(editor) => editor,
        None => match build() {
            Ok(editor) => {
                EDITOR.with(|e| *e.borrow_mut() = Some(editor.clone()));
                editor
            }
            Err(e) => {
                crate::log::line(&format!("the editor could not be shown: {e}"));
                return;
            }
        },
    };
    let found = shell.of_font(|font| font.glyphs.get(name).map(|g| (font.clone(), g.clone())));
    if let Some(Some((font, glyph))) = found {
        // The glyph grid shows the glyph that the editor opens.
        shell.reveal_in_grid(name);
        editor.shown.set(true);
        editor.show_glyph(&font, &glyph);
        editor.set_status(tr!("Press a point, then use the arrow keys, or drag it."));
        let _ = editor.window.Activate();
        let _ = editor
            .view
            .cast::<IUIElement>()
            .and_then(|e| e.Focus(FocusState::Programmatic));
    }
}

/// Previous and Next: the glyph before or after the open one, in the
/// order of the glyph grid.
fn step_glyph(delta: isize) {
    let (Some(shell), Some(editor)) = (Shell::current(), EDITOR.with(|e| e.borrow().clone()))
    else {
        return;
    };
    let current = editor.glyph_name().unwrap_or_default();
    let next = shell.of_font(|font| {
        let names: Vec<String> = ids::grid_glyphs(font)
            .into_iter()
            .map(|g| g.name.clone())
            .collect();
        if names.is_empty() {
            return None;
        }
        let at = names.iter().position(|n| *n == current).unwrap_or(0) as isize;
        let len = names.len() as isize;
        names.get((at + delta).rem_euclid(len) as usize).cloned()
    });
    if let Some(Some(name)) = next {
        shell.name_in_field(&name);
        open(&shell, &name);
    }
}

fn build() -> Result<Rc<Editor>> {
    let root: Grid = crate::markup::load(&format!(
        r#"<Grid {namespaces} Padding="12" RowSpacing="8" ColumnSpacing="12">
  <Grid.RowDefinitions>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="*"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
  </Grid.RowDefinitions>
  <Grid.ColumnDefinitions>
    <ColumnDefinition Width="*"/>
    <ColumnDefinition Width="300"/>
  </Grid.ColumnDefinitions>
  <StackPanel x:Name="Axes" Grid.Row="2" Spacing="4"/>
  <StackPanel Grid.ColumnSpan="2" Orientation="Horizontal" Spacing="8">
    <Button x:Name="Previous"/>
    <Button x:Name="Next"/>
    <Button x:Name="AddPoint"/>
    <Button x:Name="DeletePoint"/>
    <Button x:Name="ZoomFit"/>
    <CheckBox x:Name="ShowNeighbours"/>
    <TextBox x:Name="Context" Width="160"/>
  </StackPanel>
  <ContentControl x:Name="ViewHost" Grid.Row="1" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
  <ScrollViewer Grid.Row="1" Grid.Column="1" VerticalScrollBarVisibility="Auto">
    <StackPanel Spacing="8" Padding="0,0,12,0">
      <ContentControl x:Name="InspectorHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
      <TextBlock x:Name="ReviewHeading" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
      <TextBlock x:Name="Review" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
      <TextBlock x:Name="Legibility" TextWrapping="Wrap" Opacity="0.8"/>
    </StackPanel>
  </ScrollViewer>
  <TextBlock x:Name="Status" Grid.Row="3" Grid.ColumnSpan="2" TextWrapping="Wrap" Opacity="0.8"/>
</Grid>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let button = |name: &str, id: &str, words: &str, help: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&root, name)?;
        identify_named(&button, id, words)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(words)?)?;
        AutomationProperties::SetHelpText(&button, help)?;
        ToolTipService::SetToolTip(&button, &PropertyValue::CreateString(help)?)?;
        Ok(button)
    };
    let previous = button(
        "Previous",
        ids::EDITOR_PREV_GLYPH,
        tr!("Previous"),
        tr!("Previous glyph (Ctrl+Page Up)"),
    )?;
    let next = button(
        "Next",
        ids::EDITOR_NEXT_GLYPH,
        tr!("Next"),
        tr!("Next glyph (Ctrl+Page Down)"),
    )?;
    let add = button(
        "AddPoint",
        ids::EDITOR_ADD_POINT,
        tr!("Add Point"),
        tr!("Split the segment ending at the selected point"),
    )?;
    let delete = button(
        "DeletePoint",
        ids::EDITOR_DELETE_POINT,
        tr!("Delete Point"),
        tr!("Remove the selected point; its neighbours join with a line"),
    )?;
    let fit = button(
        "ZoomFit",
        ids::EDITOR_ZOOM_FIT,
        tr!("Zoom to Fit"),
        tr!(
            "Fit the drawing to the canvas (Ctrl+0); Ctrl+scroll or Ctrl+= and Ctrl+- zoom, scrolling pans"
        ),
    )?;
    let show_neighbours: CheckBox = crate::markup::find(&root, "ShowNeighbours")?;
    identify_named(
        &show_neighbours,
        ids::EDITOR_SHOW_NEIGHBOURS,
        tr!("Neighbours"),
    )?;
    show_neighbours
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Neighbours"))?)?;
    ToolTipService::SetToolTip(
        &show_neighbours,
        &PropertyValue::CreateString(tr!("Show the glyph between context letters (Ctrl+Shift+N)"))?,
    )?;
    let context_field: TextBox = crate::markup::find(&root, "Context")?;
    identify_named(
        &context_field,
        ids::EDITOR_NEIGHBOURS,
        tr!("Letters around the glyph"),
    )?;
    AutomationProperties::SetHelpText(
        &context_field,
        tr!("Letters set around the glyph, _ standing for it (o_e); empty for the default"),
    )?;
    crate::markup::find::<_, TextBlock>(&root, "ReviewHeading")?.SetText(tr!("Review"))?;
    let review: TextBlock = crate::markup::find(&root, "Review")?;
    identify(&review, ids::EDITOR_REVIEW)?;
    let legibility: TextBlock = crate::markup::find(&root, "Legibility")?;
    identify(&legibility, ids::EDITOR_LEGIBILITY)?;
    let status: TextBlock = crate::markup::find(&root, "Status")?;
    identify(&status, ids::EDITOR_STATUS)?;
    let axes: StackPanel = crate::markup::find(&root, "Axes")?;
    identify_named(&axes, ids::EDITOR_AXES, tr!("Axes"))?;

    // The canvas: the drawing, and the handles over it, in one control
    // that a screen reader reads as the glyph's drawing, with its value.
    let layers: Grid = crate::markup::load(&format!(
        r#"<Grid {namespaces} Background="Transparent">
  <Canvas x:Name="Drawing" IsHitTestVisible="False"/>
  <Canvas x:Name="Labels" IsHitTestVisible="False"/>
  <Canvas x:Name="Points"/>
  <Canvas x:Name="Items"/>
</Grid>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let drawing: Canvas = crate::markup::find(&layers, "Drawing")?;
    let labels: Canvas = crate::markup::find(&layers, "Labels")?;
    let items: Canvas = crate::markup::find(&layers, "Items")?;
    let points: Canvas = crate::markup::find(&layers, "Points")?;
    let (view, view_value) =
        crate::picture::shown_file(ids::EDITOR_VIEW, tr!("Glyph drawing"), &layers.cast()?)?;
    view.cast::<IUIElement>()?.SetIsTabStop(true)?;
    ToolTipService::SetToolTip(
        &view,
        &PropertyValue::CreateString(tr!("Press a point, then use the arrow keys, or drag it."))?,
    )?;
    crate::markup::find::<_, ContentControl>(&root, "ViewHost")?
        .cast::<IContentControl>()?
        .SetContent(&view)?;

    let title = tr!("Glyph");
    let window = Window::new()?;
    window.SetTitle(title)?;
    crate::icon::set(&window);
    window.SetContent(&crate::picture::pane(
        ids::EDITOR_WINDOW,
        title,
        &root.cast()?,
    )?)?;

    let editor = Rc::new(Editor {
        window: window.clone(),
        shown: Cell::new(false),
        drawing,
        labels,
        items,
        placed: RefCell::new(Vec::new()),
        pins: RefCell::new(Vec::new()),
        chosen_mark: Cell::new(None),
        axes,
        location: RefCell::new(BTreeMap::new()),
        points: points.clone(),
        view: view.clone(),
        view_value,
        status,
        review,
        legibility,
        reading: RefCell::new(Default::default()),
        measured: RefCell::new(None),
        show_neighbours: show_neighbours.clone(),
        context_field: context_field.clone(),
        font: RefCell::new(None),
        glyph: RefCell::new(None),
        dragged: RefCell::new(None),
        key_move: Cell::new(None),
        handles: RefCell::new(Vec::new()),
        handle_values: RefCell::new(Vec::new()),
        selected: Cell::new(None),
        slant: Cell::new(Affine::IDENTITY),
        scene: RefCell::new(None),
        framed: Cell::new(None),
        zoom: Cell::new(1.0),
        pan: Cell::new((0.0, 0.0)),
        value: RefCell::new(String::new()),
        neighbours_on: Cell::new(false),
        context: RefCell::new(String::new()),
        neighbours: RefCell::new(None),
        neighbours_value: RefCell::new(String::new()),
        plugs_value: RefCell::new(String::new()),
        filling: Cell::new(false),
        drag: Cell::new(None),
        has_plugs: Cell::new(false),
        inspector: RefCell::new(None),
    });
    let panel = inspector::build()?;
    crate::markup::find::<_, ContentControl>(&root, "InspectorHost")?
        .cast::<IContentControl>()?
        .SetContent(&panel.panel)?;
    *editor.inspector.borrow_mut() = Some(panel);

    let on = |act: fn(&Editor)| {
        move || {
            if let Some(editor) = EDITOR.with(|e| e.borrow().clone()) {
                act(&editor);
            }
        }
    };
    for (b, act) in [
        (&add, Editor::add_point as fn(&Editor)),
        (&delete, Editor::delete_point),
        (&fit, Editor::zoom_to_fit),
    ] {
        let pressed = on(act);
        b.cast::<IButtonBase>()?
            .Click(move |_, _| pressed())?
            .forget();
    }
    previous
        .cast::<IButtonBase>()?
        .Click(|_, _| step_glyph(-1))?
        .forget();
    next.cast::<IButtonBase>()?
        .Click(|_, _| step_glyph(1))?
        .forget();
    show_neighbours
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(editor) = EDITOR.with(|e| e.borrow().clone()) {
                let on = editor
                    .show_neighbours
                    .cast::<IToggleButton>()
                    .and_then(|t| t.IsChecked())
                    .unwrap_or(false);
                editor.set_neighbours_shown(on);
            }
        })?
        .forget();
    let typed = on(Editor::context_typed);
    context_field.TextChanged(move |_, _| typed())?.forget();

    // The canvas draws again when its size changes or the theme turns.
    let resized = on(Editor::redraw);
    view.cast::<IFrameworkElement>()?
        .SizeChanged(move |_, _| resized())?
        .forget();
    let themed = on(Editor::redraw);
    view.cast::<IFrameworkElement>()?
        .ActualThemeChanged(move |_, _| themed())?
        .forget();

    // Keys on the canvas: the arrows move the selected point, Tab takes
    // the next, c and l curve or straighten its segment.
    view.cast::<IUIElement>()?
        .KeyDown(|_, args| {
            let (Some(editor), Some(args)) = (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
            else {
                return;
            };
            if let Ok(key) = args.Key() {
                // Any other key stores the arrows' move first, so the
                // changes keep the order in which the person made them.
                if !is_arrow(key) {
                    editor.store_key_move();
                }
                if editor.key(key) {
                    let _ = args.SetHandled(true);
                }
            }
        })?
        .forget();
    // The release of an arrow stores the move that it made.
    view.cast::<IUIElement>()?
        .KeyUp(|_, args| {
            let (Some(editor), Some(args)) = (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
            else {
                return;
            };
            if args.Key().is_ok_and(is_arrow) {
                editor.store_key_move();
            }
        })?
        .forget();
    // Keys anywhere in the window: the glyph before or after, and the zoom.
    for (key, modifiers, act) in [
        (VirtualKey::PageUp, VirtualKeyModifiers::Control, 0u8),
        (VirtualKey::PageDown, VirtualKeyModifiers::Control, 1),
        (VirtualKey::Number0, VirtualKeyModifiers::Control, 2),
        (VirtualKey(187), VirtualKeyModifiers::Control, 3),
        (VirtualKey(189), VirtualKeyModifiers::Control, 4),
        (
            VirtualKey::N,
            VirtualKeyModifiers(VirtualKeyModifiers::Control.0 | VirtualKeyModifiers::Shift.0),
            5,
        ),
    ] {
        let accelerator = KeyboardAccelerator::new()?;
        accelerator.SetKey(key)?;
        accelerator.SetModifiers(modifiers)?;
        accelerator
            .Invoked(move |_, args| {
                let Some(editor) = EDITOR.with(|e| e.borrow().clone()) else {
                    return;
                };
                match act {
                    0 => step_glyph(-1),
                    1 => step_glyph(1),
                    2 => editor.zoom_to_fit(),
                    3 => editor.zoom_by(ZOOM_STEP),
                    4 => editor.zoom_by(1.0 / ZOOM_STEP),
                    _ => {
                        let on = !editor.neighbours_on.get();
                        editor.filling.set(true);
                        let _ = editor
                            .show_neighbours
                            .cast::<IToggleButton>()
                            .and_then(|t| t.SetIsChecked(Some(on)));
                        editor.filling.set(false);
                        editor.set_neighbours_shown(on);
                    }
                }
                if let Some(args) = args.as_ref() {
                    let _ = args.SetHandled(true);
                }
            })?
            .forget();
        root.cast::<IUIElement>()?
            .KeyboardAccelerators()?
            .Append(&accelerator)?;
    }
    root.cast::<IUIElement>()?
        .SetKeyboardAcceleratorPlacementMode(KeyboardAcceleratorPlacementMode::Hidden)?;

    // The pointer: a press takes the handle under it, a drag moves it (Alt
    // moves the point alone), and the release makes the move one change.
    let target = points.clone();
    let at = move |args: &PointerRoutedEventArgs| -> Option<(f64, f64)> {
        let p = args.GetCurrentPoint(&target).ok()?.Position().ok()?;
        Some((f64::from(p.x), f64::from(p.y)))
    };
    let pressed_at = at.clone();
    let pressed_on = points.clone();
    points
        .cast::<IUIElement>()?
        .PointerPressed(move |_, args| {
            let (Some(editor), Some(args)) = (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let Some(from) = pressed_at(args) else {
                return;
            };
            let hit = editor.hit_test(from.0, from.1);
            editor.select(hit);
            if let Some(index) = hit {
                let alone = args
                    .KeyModifiers()
                    .is_ok_and(|m| (m.0 & VirtualKeyModifiers::Menu.0) != 0);
                editor.drag.set(Some(Drag { index, from, alone }));
                if let Ok(pointer) = args.Pointer() {
                    let _ = pressed_on
                        .cast::<IUIElement>()
                        .and_then(|e| e.CapturePointer(&pointer));
                }
            }
            let _ = args.SetHandled(true);
        })?
        .forget();
    let moved_at = at.clone();
    points
        .cast::<IUIElement>()?
        .PointerMoved(move |_, args| {
            let (Some(editor), Some(args)) = (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
            else {
                return;
            };
            if let (Some(drag), Some(to)) = (editor.drag.get(), moved_at(args)) {
                let (dx, dy) = editor.font_delta(to.0 - drag.from.0, to.1 - drag.from.1);
                editor.preview_move(drag.index, dx, dy, drag.alone);
            }
        })?
        .forget();
    let released_on = points.clone();
    points
        .cast::<IUIElement>()?
        .PointerReleased(move |_, args| {
            let (Some(editor), Some(args)) = (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let _ = released_on
                .cast::<IUIElement>()
                .and_then(|e| e.ReleasePointerCaptures());
            let Some(drag) = editor.drag.take() else {
                return;
            };
            *editor.dragged.borrow_mut() = None;
            let Some(to) = at(args) else {
                return;
            };
            let (dx, dy) = editor.font_delta(to.0 - drag.from.0, to.1 - drag.from.1);
            if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
                editor.commit_move(drag.index, dx, dy, drag.alone, true);
            } else {
                editor.rebuild_context(None);
                editor.redraw();
            }
        })?
        .forget();

    // The window keeps to the smallest size at which its controls stay
    // apart, as the other two editors do. Windows takes the size in the
    // screen's pixels, so it is set once the window knows its scale.
    let sized = window.clone();
    root.cast::<IFrameworkElement>()?
        .Loaded(move |_, _| {
            let scale = sized
                .Content()
                .and_then(|c| c.cast::<IUIElement>())
                .and_then(|c| c.XamlRoot())
                .and_then(|r| r.RasterizationScale())
                .unwrap_or(1.0);
            if let Ok(presenter) = sized
                .cast::<IWindow2>()
                .and_then(|w| w.AppWindow())
                .and_then(|a| a.Presenter())
                .and_then(|p| p.cast::<IOverlappedPresenter3>())
            {
                let _ =
                    presenter.SetPreferredMinimumWidth(Some((MIN_WIDTH * scale).round() as i32));
                let _ =
                    presenter.SetPreferredMinimumHeight(Some((MIN_HEIGHT * scale).round() as i32));
            }
        })?
        .forget();
    // The wheel scrolls the drawing (with Shift, sideways); with Ctrl it
    // zooms, a step a notch.
    view.cast::<IUIElement>()?
        .PointerWheelChanged(|sender, args| {
            let (Some(editor), Some(args)) = (EDITOR.with(|e| e.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let Some(on) = sender.as_ref().and_then(|s| s.cast::<UIElement>().ok()) else {
                return;
            };
            let Ok(properties) = args.GetCurrentPoint(&on).and_then(|p| p.Properties()) else {
                return;
            };
            let notches = f64::from(properties.MouseWheelDelta().unwrap_or(0)) / 120.0;
            let modifiers = args.KeyModifiers().map(|m| m.0).unwrap_or(0);
            if modifiers & VirtualKeyModifiers::Control.0 != 0 {
                editor.zoom_by(ZOOM_STEP.powf(notches));
            } else if modifiers & VirtualKeyModifiers::Shift.0 != 0
                || properties.IsHorizontalMouseWheel().unwrap_or(false)
            {
                editor.pan_by(notches * WHEEL_PAN, 0.0);
            } else {
                editor.pan_by(0.0, notches * WHEEL_PAN);
            }
            let _ = args.SetHandled(true);
        })?
        .forget();
    // Closing ends the editor; the next Edit opens a new one.
    window
        .Closed(|_, _| {
            EDITOR.with(|e| e.borrow_mut().take());
        })?
        .forget();
    Ok(editor)
}
