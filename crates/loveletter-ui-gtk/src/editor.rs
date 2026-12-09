//! The glyph editor window. It shows the skeleton with a handle on every
//! point, the outline that the skeleton produces, guides, and the glyph's pen.
//! Every handle is a real button laid over the canvas, so a screen reader or a
//! test presses it to select it. The arrow keys move the selection, and the
//! mouse drags it. Both paths end in the same op as `glyph set-skeleton`.
//! Under the canvas, one slider per axis draws the glyph interpolated between
//! the masters. Away from the default location the drawing is read-only.

use loveletter_ui_text::{tr, trf};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::gdk::prelude::GdkCairoContextExt;
use gtk4 as gtk;
use kurbo::{Affine, Point};
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::model::NoteTarget;
use loveletter_font::neighbours;
use loveletter_font::plugs::{self, Plug};
use loveletter_font::{
    Font, Glyph, Handle, Moved, Pen, PenShape, add_point, delete_point, handles_of,
    interpolate_glyph, is_default_location, move_handle, move_handle_alone, set_segment_curve,
};
use loveletter_render::{
    Scene, SceneOptions, canvas_frame, glyph_scene, neighbours_scene, outline_sha, reference_scene,
};
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::draw::{Palette, draw_scene_with, fit_affine};
use crate::identifier::{identify, identify_named};
use crate::preview::AxisSliders;

/// The glyph that the editor shows and the remarks that the review measured on it.
type ShownReview = Option<(String, Vec<loveletter_font::review::Finding>)>;

const PADDING: f64 = 32.0;
const HANDLE: f64 = 18.0;
/// One zoom step, in or out: Ctrl with = or -, or Ctrl and one notch of the wheel.
const ZOOM_STEP: f64 = 1.25;
const ZOOM_MIN: f64 = 0.25;
const ZOOM_MAX: f64 = 16.0;
/// How far one notch of the wheel pans, in pixels.
const WHEEL_PAN: f64 = 24.0;
/// How near an end that is dragged to a plug must come to snap onto it, in pixels.
const SNAP_REACH: f64 = 8.0;

/// An open note pinned on the canvas: its id, its text, and its position in
/// font units (a region, or a small square around a point).
#[derive(Debug, Clone)]
struct Pin {
    id: u64,
    text: String,
    rect: kurbo::Rect,
}

/// A placed mark on the canvas: which mark it is, and its position in font units.
#[derive(Debug, Clone)]
struct Placed {
    placement: loveletter_font::shapes::Placement,
    rect: kurbo::Rect,
}

/// Which handle of the frame of a chosen mark a drag holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum TurnKind {
    /// The corner handle: the mark grows or shrinks about its origin.
    Scale,
    /// The handle above the frame: the mark turns about its origin.
    Rotate,
}

/// A drag of one of the handles of the chosen mark: where on the canvas it
/// started, and how it has changed the mark so far.
#[derive(Debug, Clone, Copy)]
struct MarkTurn {
    kind: TurnKind,
    from: (f64, f64),
    scale_by: f64,
    rotate_by: f64,
}

/// How far above its frame the turn handle of a chosen mark sits, in pixels.
const TURN_HANDLE_RISE: f64 = 16.0;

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

#[derive(Debug)]
pub struct Editor {
    shell: std::rc::Weak<Shell>,
    pub window: adw::Window,
    area: gtk::DrawingArea,
    fixed: gtk::Fixed,
    buttons: RefCell<Vec<gtk::Button>>,
    /// One caption per guide line, laid over the canvas beside its line.
    labels: RefCell<Vec<(gtk::Label, f64)>>,
    scene: Rc<RefCell<Option<Scene>>>,
    /// The box that the drawing is fitted in, in font units: the line band,
    /// grown to hold the ink of the glyph. It only grows while the same glyph
    /// stays open, and a drag never changes it, so the drawing does not jump
    /// under the pointer. Opening a glyph or Zoom to Fit fits it again.
    framed: Cell<Option<kurbo::Rect>>,
    handles: Rc<RefCell<Vec<Handle>>>,
    /// The reference image behind the glyph, when one is set for tracing.
    background: Rc<RefCell<Option<gtk::gdk_pixbuf::Pixbuf>>>,
    /// The slant of the font as a shear, so that handles sit on the slanted drawing.
    slant: Rc<RefCell<Affine>>,
    /// The font that the glyph belongs to. Its axes and masters are used to
    /// draw the interpolation.
    font: RefCell<Option<Font>>,
    glyph: Rc<RefCell<Option<Glyph>>>,
    /// One slider per axis, under the canvas.
    axes: Rc<AxisSliders>,
    /// Where on the axes the canvas draws. The default location shows the
    /// glyph as it is, and it is the only place where a handle moves.
    location: RefCell<BTreeMap<String, f64>>,
    /// True while `show_glyph` rebuilds the sliders, so that the values set by
    /// the program are not taken for a person moving them.
    filling: Cell<bool>,
    /// The glyph as a drag currently shows it, before the release commits it.
    dragged: Rc<RefCell<Option<Glyph>>>,
    selected: Rc<Cell<Option<usize>>>,
    /// How far the drawing is magnified beyond fitting the canvas (1 when
    /// fitted), and how far it is scrolled from the centre, in pixels.
    zoom: Cell<f64>,
    pan: Cell<(f64, f64)>,
    /// The accessible description of the canvas before the zoom tag.
    value: RefCell<String>,
    /// Where a shift-drag marking a region for a note started, in pixels.
    region_start: Cell<Option<(f64, f64)>>,
    /// The region being marked or last marked for a note, in font units.
    marked_region: Cell<Option<kurbo::Rect>>,
    /// The open notes pinned to this glyph, and the one that N reached last.
    pins: RefCell<Vec<Pin>>,
    pin_focus: Cell<Option<usize>>,
    /// The placed marks of the glyph, the chosen one (a component index), and
    /// a drag of it in progress, with how far it has gone.
    placed: RefCell<Vec<Placed>>,
    chosen_mark: Cell<Option<usize>>,
    mark_drag: Cell<bool>,
    mark_offset: Cell<(f64, f64)>,
    /// The move that the arrow keys make while one is down (item 225). A
    /// press shows the move at once, a held key adds to it, and the release
    /// stores it as one change.
    key_move: Cell<Option<KeyMove>>,
    /// A drag of the scale or turn handle of the chosen mark, in progress.
    mark_turn: Cell<Option<MarkTurn>>,
    /// One button per pin and per placed mark, laid over the canvas like the
    /// handles, so that Tab and a screen reader reach them.
    item_buttons: RefCell<Vec<(gtk::Button, kurbo::Rect)>>,
    shape: gtk::DropDown,
    width: gtk::Entry,
    contrast: gtk::Entry,
    angle: gtk::Entry,
    /// How much the speed of the hand shows in the width, from 0 to 1.
    speed: gtk::Scale,
    /// The hairline and shade of a pointed pen. While the shape is Pointed,
    /// they are shown in the rows that contrast and angle use for a broad pen.
    hairline: gtk::Scale,
    shade: gtk::Scale,
    follow: gtk::CheckButton,
    /// The glyph's share of its style's pen, in percent, and its Set.
    pen_share: gtk::Entry,
    pen_share_set: gtk::Button,
    /// Active while the script of the glyph has a style of its own.
    /// Insensitive for a glyph that belongs to no script.
    script_style: gtk::CheckButton,
    /// Keep edits in the open style of the family (`--only`).
    style_only: gtk::CheckButton,
    /// Draw the glyph the family's way again in the open style.
    match_family: gtk::Button,
    bake: gtk::Button,
    /// Sensitive only while the glyph is baked. Otherwise there is no outline
    /// to extract strokes from, so the button shows that instead of an error.
    extract_strokes: gtk::Button,
    ligature: gtk::Label,
    pub ligature_field: gtk::Entry,
    /// "Whole word only", shown as the glyph has it. Set Ligature reads it.
    ligature_whole_word: gtk::CheckButton,
    /// What the selected stroke is (`glyph set-role`): a Latin role or a Han
    /// kind, which also gives the stroke its shape.
    role: gtk::DropDown,
    /// True while `show_role` sets the menu, so that it is not taken for a person choosing.
    role_filling: Cell<bool>,
    /// How the selected stroke end is drawn (`glyph set-end`).
    end: gtk::DropDown,
    /// What the selected end is drawn as, and who decided it.
    end_source: gtk::Label,
    /// True while `show_end` sets the menu, so that it is not taken for a person choosing.
    end_filling: Cell<bool>,
    /// Whether the letter joins the next one (`glyph join`).
    join: gtk::DropDown,
    /// True while `show_join` sets the menu, so that it is not taken for a person choosing.
    join_filling: Cell<bool>,
    /// How the apexes of the glyph are drawn (`glyph set-apex`).
    apex: gtk::DropDown,
    /// True while `show_apex` sets the menu, so that it is not taken for a person choosing.
    apex_filling: Cell<bool>,
    review: gtk::Label,
    /// How the glyph reads, as the `legibility` field of `glyph review` reports it.
    legibility: gtk::Label,
    /// The glyph shown and what the review measured on it, so that a verdict
    /// that arrives later adds its remarks to the remarks of the same glyph.
    shown_review: RefCell<ShownReview>,
    /// The reading of the shown glyph, made off the main thread, and whether
    /// a tick is looking for its verdict.
    reading: RefCell<loveletter_compile::legibility::GlyphReading>,
    reading_polled: Cell<bool>,
    status: gtk::Label,
    /// Whether the glyph is set between context letters, the context that it
    /// is set in, and the letters drawn lighter around it (`glyph context`).
    neighbours_on: Cell<bool>,
    context: RefCell<String>,
    neighbours: RefCell<Option<Scene>>,
    /// Show Neighbours and the field that the context is typed in, over the
    /// canvas. `context_filling` is true while the editor sets them.
    show_neighbours: gtk::CheckButton,
    context_field: gtk::Entry,
    context_filling: Cell<bool>,
    /// The end of the canvas value that describes the neighbours and the plugs.
    neighbours_value: RefCell<String>,
    plugs_value: RefCell<String>,
    /// Where the glyph plugs into its neighbours in a joined font, and the
    /// plugs that its ends sit on (as dragged, while a drag is in progress).
    plugs: RefCell<Vec<Plug>>,
    plugged: RefCell<Vec<String>>,
}

impl Editor {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .accessible_role(gtk::AccessibleRole::Img)
            .focusable(true)
            .build();
        identify_named(&area, ids::EDITOR_VIEW, tr!("Glyph drawing"));
        area.set_tooltip_text(Some(tr!(
            "N reaches the next note, Return opens it; M chooses the next placed mark: the arrow keys move it, [ and ] turn it, - and = scale it (Shift for fine steps); Ctrl+Shift with an arrow puts a stroke's end on a plug"
        )));
        let fixed = gtk::Fixed::new();
        fixed.set_can_target(true);
        let overlay = gtk::Overlay::builder().child(&area).build();
        overlay.add_overlay(&fixed);
        // The interpolation sliders sit under the canvas, with one row per axis
        // and none when the font has no axes. Moving a slider redraws the glyph
        // at that location. The editor does not exist yet, so the callback
        // reaches it through a slot that is filled below.
        let editor_slot: Rc<RefCell<Option<std::rc::Weak<Editor>>>> = Rc::default();
        let slot_for_axes = editor_slot.clone();
        let axes = AxisSliders::new_named(ids::EDITOR_AXES, ids::editor_axis, move |sliders| {
            if let Some(editor) = slot_for_axes.borrow().as_ref().and_then(|w| w.upgrade())
                && !editor.filling.get()
            {
                editor.set_location(sliders.location());
            }
        });
        let strip = axes.widget();
        strip.set_margin_start(16);
        strip.set_margin_end(16);
        strip.set_margin_bottom(8);
        // The canvas tools form a row along the top of the drawing. They act
        // on the drawing and its selection, so they sit with it and not in the
        // pen panel. Every tool also has a key, and its tooltip names the key.
        let tools = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_start(16)
            .margin_end(16)
            .margin_top(8)
            .margin_bottom(8)
            .build();
        let tool = |title: &str, tip: &str, id: &str| {
            let button = gtk::Button::with_label(title);
            button.set_tooltip_text(Some(tip));
            identify(&button, id);
            tools.append(&button);
            button
        };
        let prev_glyph = tool(
            tr!("Previous"),
            tr!("Previous glyph (Ctrl+Page Up)"),
            ids::EDITOR_PREV_GLYPH,
        );
        let next_glyph = tool(
            tr!("Next"),
            tr!("Next glyph (Ctrl+Page Down)"),
            ids::EDITOR_NEXT_GLYPH,
        );
        let add_point_button = tool(
            tr!("Add Point"),
            tr!("Split the segment ending at the selected point"),
            ids::EDITOR_ADD_POINT,
        );
        let delete_point_button = tool(
            tr!("Delete Point"),
            tr!("Remove the selected point; its neighbours join with a line"),
            ids::EDITOR_DELETE_POINT,
        );
        let zoom_fit = tool(
            tr!("Zoom to Fit"),
            tr!(
                "Fit the drawing to the canvas (Ctrl+0); Ctrl+scroll or Ctrl+= and Ctrl+- zoom, scrolling pans"
            ),
            ids::EDITOR_ZOOM_FIT,
        );
        // The letters that the glyph is set between: shown or hidden, and
        // typed with `_` for the glyph. An empty field shows the default of
        // the glyph, as the placeholder.
        let show_neighbours = gtk::CheckButton::with_label(tr!("Neighbours"));
        show_neighbours.set_tooltip_text(Some(tr!(
            "Show the glyph between context letters (Ctrl+Shift+N)"
        )));
        identify(&show_neighbours, ids::EDITOR_SHOW_NEIGHBOURS);
        tools.append(&show_neighbours);
        let context_field = gtk::Entry::builder().width_chars(8).build();
        context_field.set_tooltip_text(Some(tr!(
            "Letters set around the glyph, _ standing for it (o_e); empty for the default"
        )));
        identify_named(
            &context_field,
            ids::EDITOR_NEIGHBOURS,
            tr!("Letters around the glyph"),
        );
        tools.append(&context_field);
        let canvas_column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        canvas_column.set_hexpand(true);
        canvas_column.set_vexpand(true);
        canvas_column.append(&tools);
        canvas_column.append(&overlay);
        canvas_column.append(&strip);

        let panel = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .width_request(220)
            .margin_start(16)
            .margin_end(16)
            .margin_top(16)
            .margin_bottom(16)
            .build();
        panel.append(
            &gtk::Label::builder()
                .label(tr!("Pen"))
                .xalign(0.0)
                .css_classes(vec!["heading"])
                .build(),
        );
        // Every row has a right-aligned caption, then its control, on one line.
        let rows = gtk::Grid::builder()
            .row_spacing(8)
            .column_spacing(8)
            .build();
        let caption = |title: &str, row: i32| {
            let label = gtk::Label::builder().label(title).xalign(1.0).build();
            rows.attach(&label, 0, row, 1, 1);
            label
        };
        let shape = gtk::DropDown::from_strings(&[
            tr!("Round"),
            tr!("Ellipse"),
            tr!("Rect"),
            tr!("Pointed (pressure)"),
        ]);
        shape.set_hexpand(true);
        identify(&shape, ids::EDITOR_PEN_SHAPE);
        caption(tr!("Shape"), 0);
        rows.attach(&shape, 1, 0, 1, 1);
        let entry = |title: &str, placeholder: &str, id: &str, row: i32| {
            let label = caption(title, row);
            let e = gtk::Entry::builder()
                .text("0")
                .placeholder_text(placeholder)
                .hexpand(true)
                .build();
            identify_named(&e, id, title);
            rows.attach(&e, 1, row, 1, 1);
            (label, e)
        };
        let (_, width) = entry(tr!("Width"), "font units", ids::EDITOR_PEN_WIDTH, 1);
        let (contrast_label, contrast) =
            entry(tr!("Contrast"), "0 to 1", ids::EDITOR_PEN_CONTRAST, 2);
        let (angle_label, angle) = entry(tr!("Angle"), "degrees", ids::EDITOR_PEN_ANGLE, 3);
        // Speed is a fraction from 0 to 1, so a slider shows its range. The
        // value is drawn beside it, so that the number `glyph show` reports is
        // visible.
        caption(tr!("Speed"), 4);
        let speed = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
        speed.set_digits(2);
        speed.set_draw_value(true);
        speed.set_hexpand(true);
        speed.set_tooltip_text(Some(tr!(
            "How fast the hand moves: at 0 the pen draws as it is; more thins upstrokes and long straight runs and leaves more ink in tight turns and at stroke ends"
        )));
        identify_named(&speed, ids::EDITOR_PEN_SPEED, tr!("Speed"));
        rows.attach(&speed, 1, 4, 1, 1);
        // A pointed pen has no angle or contrast. Its hairline and shade take
        // their rows, and one pair is shown at a time.
        let share = |title: &str, tip: &str, id: &str, row: i32, min: f64, value: f64| {
            let label = caption(title, row);
            let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, 1.0, 0.05);
            scale.set_digits(2);
            scale.set_draw_value(true);
            scale.set_hexpand(true);
            scale.set_value(value);
            scale.set_tooltip_text(Some(tip));
            identify_named(&scale, id, title);
            rows.attach(&scale, 1, row, 1, 1);
            (label, scale)
        };
        let (hairline_label, hairline) = share(
            tr!("Hairline"),
            tr!(
                "How thin upstrokes and joins run, as a share of the pen: the nib with no pressure on it"
            ),
            ids::EDITOR_PEN_HAIRLINE,
            2,
            0.05,
            loveletter_font::DEFAULT_HAIRLINE,
        );
        let (shade_label, shade) = share(
            tr!("Shade"),
            tr!(
                "How quickly the width follows the stroke's direction: low swells and fades slowly along a curve, high answers each turn at once"
            ),
            ids::EDITOR_PEN_SHADE,
            3,
            0.0,
            loveletter_font::DEFAULT_SHADE,
        );
        let broad: Vec<gtk::Widget> = vec![
            contrast_label.upcast(),
            contrast.clone().upcast(),
            angle_label.upcast(),
            angle.clone().upcast(),
        ];
        let pointed: Vec<gtk::Widget> = vec![
            hairline_label.upcast(),
            hairline.clone().upcast(),
            shade_label.upcast(),
            shade.clone().upcast(),
        ];
        let show_rows = move |shape: &gtk::DropDown| {
            let is_pointed = shape.selected() == 3;
            for w in &broad {
                w.set_visible(!is_pointed);
            }
            for w in &pointed {
                w.set_visible(is_pointed);
            }
        };
        show_rows(&shape);
        shape.connect_selected_notify(show_rows);
        panel.append(&rows);
        let apply = gtk::Button::with_label(tr!("Apply Pen"));
        apply.add_css_class("suggested-action");
        identify(&apply, ids::EDITOR_PEN_APPLY);
        // Beside Apply Pen: the pen read off the font's own loops and joins,
        // and better pens to choose from (`font pen advice`).
        let pen_advice = gtk::Button::with_label(tr!("Pen Advice\u{2026}"));
        identify(&pen_advice, ids::EDITOR_PEN_ADVICE);
        let shell_for_advice = shell.clone();
        pen_advice.connect_clicked(move |button| {
            crate::pen_advice::show(shell_for_advice.clone(), button);
        });
        let pen_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        pen_buttons.append(&apply);
        pen_buttons.append(&pen_advice);
        panel.append(&pen_buttons);
        let follow = gtk::CheckButton::with_label(tr!("Follow font style"));
        identify(&follow, ids::EDITOR_FOLLOW_STYLE);
        panel.append(&follow);
        // The share of the style's pen that the glyph is drawn with, as
        // `glyph set-pen-scale` sets it, in percent; Set applies it.
        let pen_share = gtk::Entry::builder()
            .width_chars(6)
            .hexpand(true)
            .placeholder_text("100")
            .tooltip_text(tr!(
                "The share of the style's pen that this glyph is drawn with, in percent: 90 lighter, 110 heavier; empty for the whole pen"
            ))
            .build();
        identify_named(
            &pen_share,
            ids::EDITOR_PEN_SHARE,
            tr!("Pen share (percent)"),
        );
        let pen_share_set = gtk::Button::with_label(tr!("Set"));
        identify(&pen_share_set, ids::EDITOR_PEN_SHARE_SET);
        let share_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        share_row.append(&gtk::Label::new(Some(tr!("Pen share:"))));
        share_row.append(&pen_share);
        share_row.append(&pen_share_set);
        panel.append(&share_row);
        // The whole script of the glyph takes the pen of the panel, or goes
        // back to the font style: `font set-script-style` and
        // `font clear-script-style`. The caption names the script.
        let script_style = gtk::CheckButton::with_label(&ids::script_style_caption(None));
        identify(&script_style, ids::EDITOR_SCRIPT_STYLE);
        panel.append(&script_style);
        let bake = gtk::Button::with_label(tr!("Bake Outline"));
        identify(&bake, ids::EDITOR_BAKE);
        panel.append(&bake);
        // Extract strokes from the baked outline and keep the outline
        // underneath as the reference, as `glyph extract-strokes
        // --keep-reference` does in the CLI. It is wired here, beside Bake, so
        // that the row is one block.
        let extract_strokes = gtk::Button::with_label(tr!("Extract Strokes"));
        identify(&extract_strokes, ids::EDITOR_EXTRACT_STROKES);
        panel.append(&extract_strokes);
        let shell_for_extract = shell.clone();
        extract_strokes.connect_clicked(move |_| shell_for_extract.editor_extract_strokes());
        let trace_picture = gtk::Button::with_label(tr!("From a Picture\u{2026}"));
        identify(&trace_picture, ids::EDITOR_TRACE_PICTURE);
        panel.append(&trace_picture);
        let add_stroke = gtk::Button::with_label(tr!("Add Stroke"));
        identify(&add_stroke, ids::EDITOR_ADD_STROKE);
        panel.append(&add_stroke);
        let delete_stroke = gtk::Button::with_label(tr!("Delete Stroke"));
        delete_stroke.add_css_class("destructive-action");
        identify(&delete_stroke, ids::EDITOR_DELETE_STROKE);
        panel.append(&delete_stroke);
        // What the selected stroke is: `glyph set-role` from the CLI. A Han
        // kind (撇 捺 点 钩 …) also gives the stroke its shape, which the pen draws.
        let role_titles: Vec<String> = loveletter_font::StrokeRole::ALL
            .iter()
            .map(|r| ids::stroke_role_caption(r.word()))
            .collect();
        let role_refs: Vec<&str> = role_titles.iter().map(String::as_str).collect();
        let role = gtk::DropDown::from_strings(&role_refs);
        role.set_hexpand(true);
        role.set_sensitive(false);
        identify_named(&role, ids::EDITOR_STROKE_ROLE, tr!("Stroke kind"));
        let role_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        role_row.append(
            &gtk::Label::builder()
                .label(tr!("Stroke:"))
                .xalign(1.0)
                .build(),
        );
        role_row.append(&role);
        panel.append(&role_row);
        // How the selected stroke end is drawn: `glyph set-end` from the CLI.
        // Plain leaves it to the serif rule or the default of the font. The
        // line under the menu shows what the end is drawn as and who decided.
        let end_titles: Vec<String> = loveletter_font::stroke_end::EndChoice::ALL
            .iter()
            .map(|c| ids::end_choice_caption(c.word()))
            .collect();
        let end_refs: Vec<&str> = end_titles.iter().map(String::as_str).collect();
        let end = gtk::DropDown::from_strings(&end_refs);
        end.set_hexpand(true);
        end.set_sensitive(false);
        identify(&end, ids::EDITOR_END);
        let end_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        end_row.append(&gtk::Label::builder().label(tr!("End:")).xalign(1.0).build());
        end_row.append(&end);
        panel.append(&end_row);
        let end_source = gtk::Label::builder()
            .label(ids::end_source_line(None))
            .xalign(0.0)
            .wrap(true)
            .css_classes(vec!["dim-label"])
            .build();
        identify(&end_source, ids::EDITOR_END_SOURCE);
        panel.append(&end_source);
        // Whether the letter joins the next one in a joined font: `glyph join`
        // from the CLI. The shape decides unless the person chooses.
        let join_titles: Vec<String> = ids::JOIN_CHOICES
            .iter()
            .map(|c| ids::join_choice_caption(*c))
            .collect();
        let join_refs: Vec<&str> = join_titles.iter().map(String::as_str).collect();
        let join = gtk::DropDown::from_strings(&join_refs);
        join.set_hexpand(true);
        join.set_sensitive(false);
        identify(&join, ids::EDITOR_JOIN);
        let join_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        join_row.append(
            &gtk::Label::builder()
                .label(tr!("Joins the next:"))
                .xalign(1.0)
                .build(),
        );
        join_row.append(&join);
        panel.append(&join_row);
        // How the apexes of the glyph are drawn: `glyph set-apex` from the CLI.
        // As the style says follows the `apex` rule of the style.
        let apex_titles: Vec<String> = ids::APEX_CHOICES
            .iter()
            .map(|c| ids::apex_choice_caption(*c))
            .collect();
        let apex_refs: Vec<&str> = apex_titles.iter().map(String::as_str).collect();
        let apex = gtk::DropDown::from_strings(&apex_refs);
        apex.set_hexpand(true);
        apex.set_sensitive(false);
        apex.set_tooltip_text(Some(tr!(
            "How the glyph's apexes are drawn, whatever its style's rule says"
        )));
        identify(&apex, ids::EDITOR_APEX);
        let apex_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        apex_row.append(
            &gtk::Label::builder()
                .label(tr!("Apex:"))
                .xalign(1.0)
                .build(),
        );
        apex_row.append(&apex);
        panel.append(&apex_row);
        let ligature = gtk::Label::builder()
            .label("")
            .xalign(0.0)
            .css_classes(vec!["dim-label"])
            .build();
        identify(&ligature, ids::EDITOR_LIGATURE);
        panel.append(&ligature);
        let ligature_field = gtk::Entry::builder()
            .placeholder_text(tr!("Ligature of, e.g. f,i"))
            .hexpand(true)
            .build();
        identify_named(
            &ligature_field,
            ids::EDITOR_LIGATURE_FIELD,
            tr!("Ligature of"),
        );
        panel.append(&ligature_field);
        // Whole word only: Set Ligature reads it, so that the flag and the
        // letters go in as one change (`glyph set-ligature --whole-word`).
        let ligature_whole_word = gtk::CheckButton::with_label(tr!("Whole word only"));
        identify(&ligature_whole_word, ids::EDITOR_LIGATURE_WHOLE_WORD);
        panel.append(&ligature_whole_word);
        let set_ligature = gtk::Button::with_label(tr!("Set Ligature"));
        identify(&set_ligature, ids::EDITOR_LIGATURE_APPLY);
        panel.append(&set_ligature);
        // How far an edit reaches in a family: this style only (`--only`), and
        // a way to bring a glyph that this style draws its own way back to the
        // family.
        let style_only = gtk::CheckButton::with_label(tr!("This style only"));
        identify(&style_only, ids::EDITOR_STYLE_ONLY);
        style_only.set_sensitive(false);
        let match_family = gtk::Button::with_label(tr!("Match Family"));
        identify(&match_family, ids::EDITOR_MATCH_FAMILY);
        match_family.set_sensitive(false);
        let family_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        family_row.append(&style_only);
        family_row.append(&match_family);
        panel.append(&family_row);
        // The remarks that a designer would make, as `glyph review` reports them.
        let review = gtk::Label::builder()
            .label(ids::review_nothing())
            .xalign(0.0)
            .wrap(true)
            .css_classes(vec!["caption"])
            .build();
        identify(&review, ids::EDITOR_REVIEW);
        // How the glyph reads, over the review. The reading runs off the main
        // thread, so the line shows that it is reading until the verdict
        // arrives.
        let legibility = gtk::Label::builder()
            .label(ids::legibility_reading())
            .xalign(0.0)
            .wrap(true)
            .css_classes(vec!["caption", "dim-label"])
            .build();
        identify(&legibility, ids::EDITOR_LEGIBILITY);
        panel.append(&legibility);
        // As on macOS, the review is as long as its remarks, so it scrolls in a
        // box of its own instead of pushing the status off the panel.
        let review_scroll = gtk::ScrolledWindow::builder()
            .child(&review)
            .vexpand(true)
            .min_content_height(80)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        // The review takes no focus, so the pane takes it, and the arrow
        // keys scroll the remarks. A screen reader reads the pane by name.
        crate::identifier::name_pane(&review_scroll, tr!("Review"));
        panel.append(&review_scroll);
        let status = gtk::Label::builder()
            .label("")
            .wrap(true)
            .xalign(0.0)
            .valign(gtk::Align::End)
            .css_classes(vec!["dim-label"])
            .build();
        identify(&status, ids::EDITOR_STATUS);
        panel.append(&status);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        content.append(&canvas_column);
        content.append(&panel);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        let window = adw::Window::builder()
            .title(tr!("Glyph"))
            .default_width(760)
            .default_height(540)
            .content(&toolbar)
            .transient_for(&shell.window)
            .build();
        identify(&window, ids::EDITOR_WINDOW);
        window.set_hide_on_close(true);

        let editor = Rc::new(Editor {
            shell: Rc::downgrade(shell),
            window,
            area: area.clone(),
            fixed,
            buttons: RefCell::new(Vec::new()),
            labels: RefCell::new(Vec::new()),
            scene: Rc::new(RefCell::new(None)),
            framed: Cell::new(None),
            handles: Rc::new(RefCell::new(Vec::new())),
            background: Rc::new(RefCell::new(None)),
            slant: Rc::new(RefCell::new(Affine::IDENTITY)),
            font: RefCell::new(None),
            glyph: Rc::new(RefCell::new(None)),
            axes,
            location: RefCell::new(BTreeMap::new()),
            filling: Cell::new(false),
            dragged: Rc::new(RefCell::new(None)),
            selected: Rc::new(Cell::new(None)),
            zoom: Cell::new(1.0),
            pan: Cell::new((0.0, 0.0)),
            value: RefCell::new(String::new()),
            region_start: Cell::new(None),
            marked_region: Cell::new(None),
            pins: RefCell::new(Vec::new()),
            pin_focus: Cell::new(None),
            placed: RefCell::new(Vec::new()),
            chosen_mark: Cell::new(None),
            mark_drag: Cell::new(false),
            mark_offset: Cell::new((0.0, 0.0)),
            key_move: Cell::new(None),
            mark_turn: Cell::new(None),
            item_buttons: RefCell::new(Vec::new()),
            shape,
            width,
            contrast,
            angle,
            speed,
            hairline,
            shade,
            follow,
            pen_share,
            pen_share_set,
            script_style,
            style_only: style_only.clone(),
            match_family: match_family.clone(),
            bake,
            extract_strokes,
            ligature,
            ligature_field: ligature_field.clone(),
            ligature_whole_word,
            role,
            role_filling: Cell::new(false),
            end,
            end_source,
            end_filling: Cell::new(false),
            join,
            join_filling: Cell::new(false),
            apex,
            apex_filling: Cell::new(false),
            review,
            legibility,
            shown_review: RefCell::new(None),
            reading: RefCell::new(Default::default()),
            reading_polled: Cell::new(false),
            status,
            neighbours_on: Cell::new(false),
            context: RefCell::new(String::new()),
            neighbours: RefCell::new(None),
            show_neighbours: show_neighbours.clone(),
            context_field: context_field.clone(),
            context_filling: Cell::new(false),
            neighbours_value: RefCell::new(String::new()),
            plugs_value: RefCell::new(String::new()),
            plugs: RefCell::new(Vec::new()),
            plugged: RefCell::new(Vec::new()),
        });
        *editor_slot.borrow_mut() = Some(Rc::downgrade(&editor));

        // Drawing.
        let for_draw = editor.clone();
        area.set_draw_func(move |area, cr, w, h| {
            for_draw.draw(area, cr, f64::from(w), f64::from(h))
        });
        let for_resize = editor.clone();
        area.connect_resize(move |_, _, _| for_resize.place_handles());

        // Keys: arrows move the selection, unless a text field has focus.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let for_keys = editor.clone();
        keys.connect_key_pressed(move |_, key, _, state| {
            // Any other key stores the arrows' move first, so the changes
            // keep the order in which the person made them.
            if !matches!(
                key,
                gtk::gdk::Key::Left
                    | gtk::gdk::Key::Right
                    | gtk::gdk::Key::Up
                    | gtk::gdk::Key::Down
            ) {
                for_keys.store_key_move();
            }
            // Ctrl+Shift+N shows or hides the neighbours, wherever the focus is.
            let primary_shift =
                gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK;
            if state.contains(primary_shift) && matches!(key, gtk::gdk::Key::N | gtk::gdk::Key::n) {
                let check = &for_keys.show_neighbours;
                check.set_active(!check.is_active());
                return gtk::glib::Propagation::Stop;
            }
            let focus_is_text = GtkWindowExt::focus(&for_keys.window)
                .is_some_and(|w: gtk::Widget| w.is::<gtk::Entry>() || w.is::<gtk::Text>());
            if focus_is_text {
                return gtk::glib::Propagation::Proceed;
            }
            if state.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                // Ctrl with =, - and 0 zooms in, out and to fit. Ctrl with
                // Page Up and Page Down opens the previous and the next glyph.
                let handled = match key {
                    gtk::gdk::Key::equal | gtk::gdk::Key::plus | gtk::gdk::Key::KP_Add => {
                        for_keys.zoom_by(ZOOM_STEP);
                        true
                    }
                    gtk::gdk::Key::minus | gtk::gdk::Key::KP_Subtract => {
                        for_keys.zoom_by(1.0 / ZOOM_STEP);
                        true
                    }
                    gtk::gdk::Key::_0 | gtk::gdk::Key::KP_0 => {
                        for_keys.zoom_to_fit();
                        true
                    }
                    // Ctrl+Shift with an arrow puts the selected end onto a
                    // plug: the high one, the low one, or the nearer one.
                    gtk::gdk::Key::Up
                    | gtk::gdk::Key::Down
                    | gtk::gdk::Key::Left
                    | gtk::gdk::Key::Right
                        if state.contains(gtk::gdk::ModifierType::SHIFT_MASK) =>
                    {
                        for_keys.jump_to_plug(match key {
                            gtk::gdk::Key::Up => Some(true),
                            gtk::gdk::Key::Down => Some(false),
                            _ => None,
                        });
                        true
                    }
                    gtk::gdk::Key::Page_Up | gtk::gdk::Key::Page_Down => {
                        if let Some(shell) = for_keys.shell.upgrade() {
                            shell.editor_step_glyph(if key == gtk::gdk::Key::Page_Up {
                                -1
                            } else {
                                1
                            });
                        }
                        true
                    }
                    _ => false,
                };
                if handled {
                    return gtk::glib::Propagation::Stop;
                }
            }
            let step = if state.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                100.0
            } else if state.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                10.0
            } else {
                1.0
            };
            // Alt: an on-curve point moves without its control points.
            let alone = state.contains(gtk::gdk::ModifierType::ALT_MASK);
            let (dx, dy) = match key {
                gtk::gdk::Key::Left => (-step, 0.0),
                gtk::gdk::Key::Right => (step, 0.0),
                gtk::gdk::Key::Down => (0.0, -step),
                gtk::gdk::Key::Up => (0.0, step),
                gtk::gdk::Key::Tab => {
                    let count = for_keys.handles.borrow().len();
                    if count > 0 {
                        let next = for_keys.selected.get().map_or(0, |i| (i + 1) % count);
                        for_keys.select(Some(next));
                    }
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::bracketleft
                | gtk::gdk::Key::braceleft
                | gtk::gdk::Key::bracketright
                | gtk::gdk::Key::braceright
                | gtk::gdk::Key::minus
                | gtk::gdk::Key::underscore
                | gtk::gdk::Key::equal
                | gtk::gdk::Key::plus
                    if for_keys.chosen_mark.get().is_some() =>
                {
                    // [ and ] turn the chosen mark, and - and = scale it.
                    // Shift takes fine steps (1 degree, 1 %) instead of 5.
                    let fine = state.contains(gtk::gdk::ModifierType::SHIFT_MASK);
                    let (degrees, factor) = if fine { (1.0, 1.01) } else { (5.0, 1.05) };
                    let (scale_by, rotate_by) = match key {
                        gtk::gdk::Key::bracketleft | gtk::gdk::Key::braceleft => (1.0, degrees),
                        gtk::gdk::Key::bracketright | gtk::gdk::Key::braceright => (1.0, -degrees),
                        gtk::gdk::Key::minus | gtk::gdk::Key::underscore => (1.0 / factor, 0.0),
                        _ => (factor, 0.0),
                    };
                    for_keys.turn_mark(scale_by, rotate_by);
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::c if for_keys.chosen_mark.get().is_none() => {
                    for_keys.curve_segment(true);
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::n => {
                    // N: the next open note pinned to this glyph.
                    for_keys.next_pin();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::m => {
                    // M: the next placed mark.
                    for_keys.next_mark();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter
                    if for_keys.pin_focus.get().is_some() =>
                {
                    // Return: open the note N reached.
                    let id = for_keys
                        .pin_focus
                        .get()
                        .and_then(|i| for_keys.pins.borrow().get(i).map(|p| p.id));
                    if let (Some(id), Some(shell)) = (id, for_keys.shell.upgrade()) {
                        shell.editor_open_note(id);
                    }
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::Escape
                    if for_keys.pin_focus.get().is_some()
                        || for_keys.chosen_mark.get().is_some() =>
                {
                    // Escape: let go of the chosen mark and the reached note.
                    for_keys.pin_focus.set(None);
                    for_keys.choose_mark(None);
                    return gtk::glib::Propagation::Stop;
                }
                gtk::gdk::Key::l => {
                    for_keys.curve_segment(false);
                    return gtk::glib::Propagation::Stop;
                }
                _ => return gtk::glib::Propagation::Proceed,
            };
            if for_keys.chosen_mark.get().is_some() {
                for_keys.key_nudge(KeyTarget::Mark, dx, dy);
            } else if let Some(index) = for_keys.selected.get() {
                for_keys.key_nudge(KeyTarget::Handle(index, alone), dx, dy);
            }
            gtk::glib::Propagation::Stop
        });
        // The release of an arrow stores the move that it made.
        let for_release = editor.clone();
        keys.connect_key_released(move |_, key, _, _| {
            if matches!(
                key,
                gtk::gdk::Key::Left
                    | gtk::gdk::Key::Right
                    | gtk::gdk::Key::Up
                    | gtk::gdk::Key::Down
            ) {
                for_release.store_key_move();
            }
        });
        editor.window.add_controller(keys);

        // Mouse: drag a handle.
        let drag = gtk::GestureDrag::new();
        let for_begin = editor.clone();
        drag.connect_drag_begin(move |gesture, x, y| {
            for_begin.store_key_move();
            let hit = for_begin.hit_test(x, y);
            let shift = gesture
                .current_event_state()
                .contains(gtk::gdk::ModifierType::SHIFT_MASK);
            // A handle of the frame of the chosen mark scales or turns the mark.
            if hit.is_none()
                && let Some(kind) = for_begin.turn_handle_at(x, y)
            {
                for_begin.mark_turn.set(Some(MarkTurn {
                    kind,
                    from: (x, y),
                    scale_by: 1.0,
                    rotate_by: 0.0,
                }));
                return;
            }
            // A placed mark under the pointer, away from any handle, is chosen
            // and dragged as a whole.
            if hit.is_none()
                && !shift
                && let Some(index) = for_begin.mark_at(x, y)
            {
                for_begin.choose_mark(Some(index));
                for_begin.mark_drag.set(true);
                for_begin.mark_offset.set((0.0, 0.0));
                return;
            }
            // Shift-drag on empty canvas marks a region for a note.
            if hit.is_none()
                && gesture
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::SHIFT_MASK)
            {
                for_begin.region_start.set(Some((x, y)));
                for_begin.marked_region.set(None);
                for_begin.area.queue_draw();
                return;
            }
            for_begin.select(hit);
        });
        let for_update = editor.clone();
        drag.connect_drag_update(move |gesture, dx, dy| {
            if let Some(turn) = for_update.mark_turn.get() {
                let at = (turn.from.0 + dx, turn.from.1 + dy);
                for_update.mark_turn.set(Some(for_update.turned(turn, at)));
                for_update.area.queue_draw();
                return;
            }
            if for_update.mark_drag.get() {
                for_update.mark_offset.set(for_update.font_delta(dx, dy));
                for_update.area.queue_draw();
                return;
            }
            if let Some((x, y)) = for_update.region_start.get() {
                let rect = for_update.font_rect((x, y), (x + dx, y + dy));
                for_update.marked_region.set(Some(rect));
                for_update.area.queue_draw();
                return;
            }
            if let Some(index) = for_update.selected.get() {
                let (fx, fy) = for_update.font_delta(dx, dy);
                for_update.preview_move(index, fx, fy, alone(gesture));
            }
        });
        let for_end = editor.clone();
        drag.connect_drag_end(move |gesture, dx, dy| {
            if let Some(turn) = for_end.mark_turn.take() {
                let turn = for_end.turned(turn, (turn.from.0 + dx, turn.from.1 + dy));
                if (turn.scale_by - 1.0).abs() >= 0.005 || turn.rotate_by.abs() >= 0.5 {
                    for_end.turn_mark(turn.scale_by, turn.rotate_by);
                } else {
                    for_end.area.queue_draw();
                }
                return;
            }
            if for_end.mark_drag.replace(false) {
                let (fx, fy) = for_end.font_delta(dx, dy);
                for_end.mark_offset.set((0.0, 0.0));
                if fx.abs() >= 0.5 || fy.abs() >= 0.5 {
                    for_end.nudge_mark(fx.round(), fy.round());
                } else {
                    for_end.area.queue_draw();
                }
                return;
            }
            if let Some((x, y)) = for_end.region_start.take() {
                let rect = for_end.font_rect((x, y), (x + dx, y + dy));
                for_end.mark_region(Some(rect));
                return;
            }
            *for_end.dragged.borrow_mut() = None;
            if let Some(index) = for_end.selected.get() {
                let (fx, fy) = for_end.font_delta(dx, dy);
                if fx.abs() >= 0.5 || fy.abs() >= 0.5 {
                    for_end.commit_move(index, fx, fy, alone(gesture), true);
                } else {
                    for_end.rebuild_context();
                    for_end.area.queue_draw();
                }
            }
        });
        area.add_controller(drag);

        // Wheel or trackpad: scrolling pans the drawing, and with Ctrl it zooms.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        let for_scroll = editor.clone();
        scroll.connect_scroll(move |controller, dx, dy| {
            if controller
                .current_event_state()
                .contains(gtk::gdk::ModifierType::CONTROL_MASK)
            {
                if dy < 0.0 {
                    for_scroll.zoom_by(ZOOM_STEP);
                } else if dy > 0.0 {
                    for_scroll.zoom_by(1.0 / ZOOM_STEP);
                }
            } else {
                let step = if controller.unit() == gtk::gdk::ScrollUnit::Wheel {
                    WHEEL_PAN
                } else {
                    1.0
                };
                for_scroll.pan_by(-dx * step, -dy * step);
            }
            gtk::glib::Propagation::Stop
        });
        area.add_controller(scroll);
        // A pinch magnifies about the centre of the canvas. The gesture reports
        // the scale since it began, so each report applies the change since the
        // last one.
        let pinch = gtk::GestureZoom::new();
        let last_scale = Rc::new(Cell::new(1.0));
        let last_for_begin = last_scale.clone();
        pinch.connect_begin(move |_, _| last_for_begin.set(1.0));
        let for_pinch = editor.clone();
        pinch.connect_scale_changed(move |_, scale| {
            let previous = last_scale.replace(scale);
            if previous > 0.0 {
                for_pinch.zoom_by(scale / previous);
            }
        });
        area.add_controller(pinch);

        // The canvas tools.
        let editor_for_add = editor.clone();
        add_point_button.connect_clicked(move |_| editor_for_add.add_point());
        let editor_for_delete = editor.clone();
        delete_point_button.connect_clicked(move |_| editor_for_delete.delete_point());
        let editor_for_fit = editor.clone();
        zoom_fit.connect_clicked(move |_| editor_for_fit.zoom_to_fit());
        let editor_for_neighbours = Rc::downgrade(&editor);
        show_neighbours.connect_toggled(move |check| {
            if let Some(editor) = editor_for_neighbours.upgrade()
                && !editor.context_filling.get()
            {
                editor.set_neighbours_shown(check.is_active());
            }
        });
        let editor_for_context = Rc::downgrade(&editor);
        context_field.connect_changed(move |_| {
            if let Some(editor) = editor_for_context.upgrade()
                && !editor.context_filling.get()
            {
                editor.context_typed();
            }
        });
        let shell_for_prev = shell.clone();
        prev_glyph.connect_clicked(move |_| shell_for_prev.editor_step_glyph(-1));
        let shell_for_next = shell.clone();
        next_glyph.connect_clicked(move |_| shell_for_next.editor_step_glyph(1));

        // The pen panel.
        let shell_for_apply = shell.clone();
        apply.connect_clicked(move |_| shell_for_apply.editor_apply_pen());
        let shell_for_follow = shell.clone();
        editor
            .follow
            .connect_toggled(move |_| shell_for_follow.editor_follow_style());
        let shell_for_share = shell.clone();
        editor
            .pen_share_set
            .connect_clicked(move |_| shell_for_share.editor_pen_share());
        let shell_for_share_enter = shell.clone();
        editor
            .pen_share
            .connect_activate(move |_| shell_for_share_enter.editor_pen_share());
        let shell_for_script = shell.clone();
        editor
            .script_style
            .connect_toggled(move |_| shell_for_script.editor_script_style());
        let shell_for_bake = shell.clone();
        editor
            .bake
            .connect_clicked(move |_| shell_for_bake.editor_bake());
        let shell_for_ligature = shell.clone();
        set_ligature.connect_clicked(move |_| shell_for_ligature.editor_set_ligature());
        let shell_for_only = shell.clone();
        style_only.connect_toggled(move |_| shell_for_only.editor_style_only());
        let shell_for_match = shell.clone();
        match_family.connect_clicked(move |_| shell_for_match.editor_match_family());
        let shell_for_add = shell.clone();
        add_stroke.connect_clicked(move |_| shell_for_add.editor_add_stroke());
        let shell_for_delete = shell.clone();
        delete_stroke.connect_clicked(move |_| shell_for_delete.editor_delete_stroke());
        let shell_for_role = shell.clone();
        let editor_for_role = Rc::downgrade(&editor);
        editor.role.connect_selected_notify(move |menu| {
            if let Some(editor) = editor_for_role.upgrade()
                && !editor.role_filling.get()
            {
                shell_for_role.editor_role_choice(menu.selected());
            }
        });
        let shell_for_end = shell.clone();
        let editor_for_end = Rc::downgrade(&editor);
        editor.end.connect_selected_notify(move |menu| {
            if let Some(editor) = editor_for_end.upgrade()
                && !editor.end_filling.get()
            {
                shell_for_end.editor_end_choice(menu.selected());
            }
        });
        let shell_for_join = shell.clone();
        let editor_for_join = Rc::downgrade(&editor);
        editor.join.connect_selected_notify(move |menu| {
            if let Some(editor) = editor_for_join.upgrade()
                && !editor.join_filling.get()
            {
                shell_for_join.editor_join_choice(menu.selected());
            }
        });
        let shell_for_apex = shell.clone();
        let editor_for_apex = Rc::downgrade(&editor);
        editor.apex.connect_selected_notify(move |menu| {
            if let Some(editor) = editor_for_apex.upgrade()
                && !editor.apex_filling.get()
            {
                shell_for_apex.editor_apex_choice(menu.selected());
            }
        });
        let shell_for_trace = shell.clone();
        let editor_for_trace = editor.clone();
        trace_picture.connect_clicked(move |_| {
            let name = editor_for_trace.glyph_name();
            crate::boxes::show_for_glyph(&shell_for_trace, name.as_deref());
        });
        editor
    }

    /// Show `glyph` and fill the pen panel from it (or from the font style).
    pub fn show_glyph(self: &Rc<Self>, font: &Font, glyph: &Glyph) {
        self.window.set_title(Some(&format!(
            "{} \u{2014} {} {}",
            glyph.name, font.info.family, font.info.style_name
        )));
        // The tracing image is loaded once per glyph; a missing file draws nothing.
        let image = glyph
            .background
            .as_deref()
            .and_then(|path| gtk::gdk_pixbuf::Pixbuf::from_file(path).ok());
        *self.background.borrow_mut() = image;
        let handles = handles_of(glyph).unwrap_or_default();
        if self.selected.get().is_some_and(|i| i >= handles.len()) {
            self.selected.set(None);
        }
        *self.handles.borrow_mut() = handles;
        *self.slant.borrow_mut() = font.metrics.slant_of(glyph);
        // A region marked on another glyph does not belong to this one.
        if self.glyph_name().as_deref() != Some(glyph.name.as_str()) {
            self.marked_region.set(None);
            // A different glyph is fitted again, to its own ink.
            self.framed.set(None);
        }
        let another = self.glyph_name().as_deref() != Some(glyph.name.as_str());
        *self.font.borrow_mut() = Some(font.clone());
        *self.glyph.borrow_mut() = Some(glyph.clone());
        *self.dragged.borrow_mut() = None;
        // Show the neighbours as the person left them for this font.
        self.neighbours_on.set(neighbours::shown_for(font));
        *self.context.borrow_mut() = neighbours::context_for(font, glyph);
        self.context_filling.set(true);
        self.show_neighbours.set_active(self.neighbours_on.get());
        if another {
            self.context_field
                .set_placeholder_text(Some(&neighbours::default_context(font, glyph)));
            self.context_field
                .set_text(&neighbours::remembered_context(font).unwrap_or_default());
        }
        self.context_filling.set(false);
        // A location that the sliders already hold is kept across glyphs.
        self.filling.set(true);
        self.axes.rebuild(&font.axes);
        self.filling.set(false);
        *self.location.borrow_mut() = self.axes.location();
        self.rebuild_scene();
        self.rebuild_labels();
        self.rebuild_handle_buttons();
        self.rebuild_items(font, glyph);
        let pen = font.pen_of(glyph);
        self.shape.set_selected(match pen.shape {
            PenShape::Round => 0,
            PenShape::Ellipse => 1,
            PenShape::Rect => 2,
            PenShape::Pointed => 3,
        });
        let (hairline, shade) = pen.pressure().unwrap_or((
            loveletter_font::DEFAULT_HAIRLINE,
            loveletter_font::DEFAULT_SHADE,
        ));
        self.hairline.set_value(hairline);
        self.shade.set_value(shade);
        self.width.set_text(&trim_number(pen.width));
        self.contrast.set_text(&trim_number(pen.contrast));
        self.angle.set_text(&trim_number(pen.angle_deg));
        self.speed.set_value(pen.speed);
        self.follow
            .set_label(Some(&ids::follow_style_caption(glyph)));
        self.pen_share.set_text(&ids::pen_share_text(glyph));
        // Setting the checkbox must not look like the user toggling it.
        self.follow
            .block_signal_toggled(|| self.follow.set_active(glyph.pen.is_none()));
        let script = font.script_of_glyph(glyph);
        self.script_style
            .set_label(Some(&ids::script_style_caption(script)));
        self.script_style.set_sensitive(script.is_some());
        let shared = script.is_some_and(|s| font.script_styles.contains_key(s));
        self.script_style
            .block_signal_toggled(|| self.script_style.set_active(shared));
        self.bake.set_label(if glyph.baked {
            tr!("Unbake Outline")
        } else {
            tr!("Bake Outline")
        });
        // There is nothing to extract strokes from until the outline is baked.
        self.extract_strokes.set_sensitive(glyph.baked);
        let ligature = ids::ligature_line(&glyph.ligature_of);
        self.ligature.set_label(&ligature);
        // A look-alike linked whole has no points of its own. Report what
        // draws it, and how to draw it its own way.
        if let Some(source) = loveletter_font::parts::linked_to(font, glyph) {
            self.set_status(&ids::linked_line(source));
        }
        self.ligature_field.set_text(&glyph.ligature_of.join(","));
        self.ligature_whole_word
            .set_active(glyph.ligature_kind == loveletter_font::LigatureKind::WholeWord);
        // What the review measures is shown at once. How the glyph reads is
        // worked out off the main thread, and it is added when the verdict
        // arrives.
        let measured = loveletter_font::review_glyph(font, glyph).unwrap_or_default();
        *self.shown_review.borrow_mut() = Some((glyph.name.clone(), measured));
        self.show_review(None);
        self.legibility.set_label(ids::legibility_reading());
        self.reading.borrow_mut().ask(font.clone(), &glyph.name);
        self.poll_legibility_soon();
        self.show_end();
        self.show_join();
        self.show_apex();
        self.area.queue_draw();
    }

    /// Select the first handle of the stroke called `id`, so that a stroke
    /// just added can be dragged at once.
    pub fn select_stroke(self: &Rc<Self>, id: &str) {
        let index = {
            let glyph = self.glyph.borrow();
            let Some(glyph) = glyph.as_ref() else {
                return;
            };
            let Some(path) = glyph.strokes.iter().position(|s| s.id == id) else {
                return;
            };
            let handles = self.handles.borrow();
            handles.iter().position(|h| h.path == path && h.on_curve)
        };
        if index.is_some() {
            self.select(index);
        }
    }

    /// The id of the stroke that the selected handle belongs to, if a skeleton
    /// handle is selected (an outline handle of a baked glyph names none).
    pub fn selected_stroke(&self) -> Option<String> {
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

    pub fn glyph_name(&self) -> Option<String> {
        self.glyph.borrow().as_ref().map(|g| g.name.clone())
    }

    /// The sliders moved: draw the glyph at `location` and report whether it
    /// can be edited there.
    fn set_location(&self, location: BTreeMap<String, f64>) {
        *self.location.borrow_mut() = location;
        *self.dragged.borrow_mut() = None;
        self.rebuild_scene();
        match self.read_only_line() {
            Some(line) => self.status.set_label(&line),
            None => self.select(self.selected.get()),
        }
    }

    /// Build the scene and the accessible value for the glyph as drawn at the
    /// current location. At the default location this is the glyph itself;
    /// elsewhere it is the same skeleton expanded with the interpolated style.
    fn rebuild_scene(&self) {
        let font = self.font.borrow();
        let glyph = self.glyph.borrow();
        let (Some(font), Some(glyph)) = (font.as_ref(), glyph.as_ref()) else {
            return;
        };
        let location = self.location.borrow();
        let shown = if is_default_location(font, &location) {
            glyph.clone()
        } else {
            interpolate_glyph(font, glyph, &location).unwrap_or_else(|_| glyph.clone())
        };
        let opts = SceneOptions {
            outline: true,
            skeleton: !glyph.baked,
            guides: true,
            handles: false,
        };
        let mut scene = glyph_scene(font, &shown, &opts).unwrap_or_default();
        // The reference outline from another font sits under the drawing.
        let reference = reference_scene(font, &shown);
        reference.commands.into_iter().rev().for_each(|c| {
            scene.commands.insert(0, c);
        });
        // Fit the frame to the band and all the ink, growing it only while the
        // glyph stays open, so that an accent above the ascender stays in view.
        self.framed
            .set(Some(canvas_frame(&scene, self.framed.get())));
        *self.scene.borrow_mut() = Some(scene);
        *self.value.borrow_mut() = ids::editor_value_with_refs(
            &glyph.name,
            &outline_sha(&shown),
            glyph.background.is_some(),
            glyph.foreground.is_some(),
        );
        drop((font, glyph, location));
        self.rebuild_context();
        self.area.queue_draw();
    }

    /// Draw the neighbours and plugs again from the glyph as it is.
    fn rebuild_context(&self) {
        self.rebuild_plugs(None);
        self.rebuild_neighbours(None);
        self.refresh_value();
    }

    /// Lay out the letters around the glyph as `glyph context` lays them out.
    /// The glyph is `shown` as a drag has it, or else the glyph as it is.
    fn rebuild_neighbours(&self, shown: Option<&Glyph>) {
        let (scene, value) = match self.neighbours_of(shown) {
            Some((scene, value)) => (Some(scene), value),
            None => (None, String::new()),
        };
        *self.neighbours.borrow_mut() = scene;
        *self.neighbours_value.borrow_mut() = value;
    }

    fn neighbours_of(&self, shown: Option<&Glyph>) -> Option<(Scene, String)> {
        if !self.neighbours_on.get() {
            return None;
        }
        let font = self.font.borrow();
        let font = font.as_ref()?;
        let stored = self.glyph.borrow();
        let glyph = shown.or(stored.as_ref())?;
        let context = self.context.borrow();
        let around = neighbours::neighbours(font, glyph, &context).ok()?;
        let scene = neighbours_scene(font, &around).ok()?;
        let value = ids::editor_neighbours_suffix(
            &around.context,
            around.before,
            around.after,
            around.joined,
        );
        Some((scene, value))
    }

    /// Where the glyph plugs into its neighbours, and which plugs its ends
    /// sit on (as `shown` has them).
    fn rebuild_plugs(&self, shown: Option<&Glyph>) {
        let (found, plugged) = {
            let font = self.font.borrow();
            let stored = self.glyph.borrow();
            match (font.as_ref(), shown.or(stored.as_ref())) {
                (Some(font), Some(glyph)) => {
                    let found = plugs::plugs(font, glyph);
                    let plugged: Vec<String> = plugs::plug_ends(font, glyph)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|e| e.plugged)
                        .collect();
                    (found, plugged)
                }
                _ => (Vec::new(), Vec::new()),
            }
        };
        *self.plugs_value.borrow_mut() = if found.is_empty() {
            String::new()
        } else {
            ids::editor_plugged_suffix(&plugged)
        };
        *self.plugs.borrow_mut() = found;
        *self.plugged.borrow_mut() = plugged;
    }

    /// Show Neighbours: show or hide the letters around the glyph, and
    /// remember the choice for the font.
    fn set_neighbours_shown(&self, on: bool) {
        self.neighbours_on.set(on);
        let remembered = self
            .font
            .borrow()
            .as_ref()
            .map(|font| neighbours::remember(font, None, Some(on)));
        if let Some(Err(e)) = remembered {
            self.status
                .set_label(&plain_error(tr!("Could not remember the neighbours"), &e));
        }
        self.rebuild_context();
        self.area.queue_draw();
    }

    /// The context field changed. A context with a `_` for the glyph is shown
    /// at once and remembered for the font. An empty context goes back to the
    /// default of the glyph. Anything else waits, and the status reports what
    /// is missing.
    fn context_typed(&self) {
        let typed = self.context_field.text().trim().to_owned();
        let (font, glyph) = (self.font.borrow().clone(), self.glyph.borrow().clone());
        let (Some(font), Some(glyph)) = (font, glyph) else {
            return;
        };
        if !typed.is_empty()
            && let Err(e) = neighbours::neighbours(&font, &glyph, &typed)
        {
            self.status.set_label(&plain_error(tr!("Neighbours"), &e));
            return;
        }
        if let Err(e) = neighbours::remember(&font, Some(&typed), None) {
            self.status
                .set_label(&plain_error(tr!("Could not remember the neighbours"), &e));
        }
        *self.context.borrow_mut() = if typed.is_empty() {
            neighbours::default_context(&font, &glyph)
        } else {
            typed
        };
        // A person who types a context wants to see it.
        if self.neighbours_on.get() {
            self.rebuild_context();
            self.area.queue_draw();
        } else {
            self.show_neighbours.set_active(true);
        }
    }

    /// Ctrl+Shift with an arrow: put the selected end on a plug, as
    /// `glyph plug` does. Up takes the high plug, down the low one, and left
    /// or right the nearer one.
    fn jump_to_plug(&self, high: Option<bool>) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some((glyph, id, shell)) = self.selected_target() else {
            return;
        };
        let plugged = {
            let font = self.font.borrow();
            let Some(font) = font.as_ref() else {
                return;
            };
            plugs::plug_in(font, &glyph, &id, high)
        };
        match plugged {
            Ok((plug, moved)) => {
                let index = self.selected.get();
                shell.editor_commit(&glyph.name, moved);
                self.select(index);
                self.status.set_label(&trf!("Plugged in: {}", plug.name()));
            }
            Err(e) => self
                .status
                .set_label(&plain_error(tr!("Could not plug in"), &e)),
        }
    }

    /// Put a move of an end near a plug on that plug. Within a few pixels on
    /// screen the end snaps to the plug, and its control turns to the angle of
    /// the plug. Any other move stays as it is.
    fn snapped(&self, original: &Glyph, id: &str, moved: Moved) -> Moved {
        let Moved::Strokes(strokes) = &moved else {
            return moved;
        };
        if self.plugs.borrow().is_empty() {
            return moved;
        }
        let mut shown = original.clone();
        shown.strokes = strokes.clone();
        let reach = SNAP_REACH / self.affine().as_coeffs()[0].max(1e-9);
        let font = self.font.borrow();
        match font
            .as_ref()
            .and_then(|font| plugs::snap(font, &shown, id, reach))
        {
            Some((_, snapped)) => snapped,
            None => moved,
        }
    }

    /// The join interface in a joined font. At each edge it draws a short
    /// guide at the low and the high height, and a ray along the angle at
    /// which the join crosses there. A plug that an end sits on ("plugged
    /// in") is ringed.
    fn draw_plugs(&self, cr: &gtk::cairo::Context, affine: Affine, palette: &Palette) {
        let plugs = self.plugs.borrow();
        if plugs.is_empty() {
            return;
        }
        let upm = self
            .font
            .borrow()
            .as_ref()
            .map_or(1000.0, |f| f64::from(f.metrics.upm));
        let slant = *self.slant.borrow();
        let at = |x: f64, y: f64| affine * (slant * Point::new(x, y));
        let plugged = self.plugged.borrow();
        let (guide, ray) = (upm * 0.06, upm * 0.09);
        cr.save().ok();
        for plug in plugs.iter() {
            let (r, g, b, _) = palette.outline;
            cr.set_source_rgba(r, g, b, 0.5);
            cr.set_line_width(1.0);
            let (a, z) = (at(plug.x - guide, plug.y), at(plug.x + guide, plug.y));
            cr.move_to(a.x, a.y);
            cr.line_to(z.x, z.y);
            cr.stroke().ok();
            let d = plug.direction() * ray;
            cr.set_source_rgba(0.2, 0.65, 0.7, 1.0);
            cr.set_line_width(1.5);
            let (a, z) = (
                at(plug.x - d.x, plug.y - d.y),
                at(plug.x + d.x, plug.y + d.y),
            );
            cr.move_to(a.x, a.y);
            cr.line_to(z.x, z.y);
            cr.stroke().ok();
            if plugged.iter().any(|p| p == plug.name()) {
                let c = at(plug.x, plug.y);
                cr.set_source_rgba(0.2, 0.7, 0.3, 1.0);
                cr.set_line_width(2.0);
                cr.new_sub_path();
                cr.arc(c.x, c.y, 9.0, 0.0, std::f64::consts::TAU);
                cr.stroke().ok();
            }
        }
        cr.restore().ok();
    }

    /// The accessible description of the canvas: what it draws, tagged with
    /// the zoom while the drawing is not fitted.
    fn refresh_value(&self) {
        let band = self.scene.borrow().as_ref().map(|s| s.frame);
        let frame = match (self.framed.get(), band) {
            (Some(shown), Some(band)) => ids::editor_frame_suffix(
                [shown.x0, shown.y0, shown.x1, shown.y1],
                [band.x0, band.y0, band.x1, band.y1],
            ),
            _ => String::new(),
        };
        let value = format!(
            "{}{}{}{frame}{}",
            self.value.borrow(),
            self.neighbours_value.borrow(),
            self.plugs_value.borrow(),
            ids::editor_zoom_suffix(self.zoom.get())
        );
        self.area.update_property(&[Property::Description(&value)]);
    }

    /// Magnify the drawing by `factor` about the canvas centre.
    fn zoom_by(&self, factor: f64) {
        let zoom = (self.zoom.get() * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.zoom.set(zoom);
        self.refresh_value();
        self.place_handles();
        self.area.queue_draw();
    }

    /// Scroll the drawing by `(dx, dy)` pixels.
    fn pan_by(&self, dx: f64, dy: f64) {
        let (x, y) = self.pan.get();
        self.pan.set((x + dx, y + dy));
        self.place_handles();
        self.area.queue_draw();
    }

    /// Fit the drawing to the canvas again, as it opened.
    pub fn zoom_to_fit(&self) {
        self.zoom.set(1.0);
        self.pan.set((0.0, 0.0));
        // Fit again to the ink as it is now, so that a view widened by an edit
        // that has since been undone closes in again.
        let fitted = self
            .scene
            .borrow()
            .as_ref()
            .map(|scene| canvas_frame(scene, None));
        self.framed.set(fitted);
        self.refresh_value();
        self.place_handles();
        self.area.queue_draw();
    }

    /// Why a handle cannot move right now: the drawing is an interpolation,
    /// not the master that a person edits. None at the default location.
    fn read_only_line(&self) -> Option<String> {
        let font = self.font.borrow();
        let font = font.as_ref()?;
        let location = self.location.borrow();
        if is_default_location(font, &location) {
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

    /// Report why nothing moves, when the drawing is interpolated.
    fn refuse_if_read_only(&self) -> bool {
        match self.read_only_line() {
            Some(line) => {
                self.status.set_label(&line);
                true
            }
            None => false,
        }
    }

    fn affine(&self) -> Affine {
        self.view_affine(
            f64::from(self.area.width().max(1)),
            f64::from(self.area.height().max(1)),
        )
    }

    /// Convert font units to canvas pixels: the drawing is fitted to `w` by
    /// `h`, then magnified about the centre of the canvas and scrolled.
    fn view_affine(&self, w: f64, h: f64) -> Affine {
        let frame = self
            .framed
            .get()
            .unwrap_or_else(|| kurbo::Rect::new(0.0, -250.0, 500.0, 750.0));
        let centre = kurbo::Vec2::new(w / 2.0, h / 2.0);
        let (dx, dy) = self.pan.get();
        Affine::translate(kurbo::Vec2::new(dx, dy))
            * Affine::translate(centre)
            * Affine::scale(self.zoom.get())
            * Affine::translate(-centre)
            * fit_affine(frame, w, h, PADDING)
    }

    /// One button per handle, laid over the canvas.
    fn rebuild_handle_buttons(self: &Rc<Self>) {
        for b in self.buttons.borrow().iter() {
            self.fixed.remove(b);
        }
        let mut buttons = Vec::new();
        for (i, h) in self.handles.borrow().iter().enumerate() {
            // A handle reads as its name: where the point is. Its tooltip,
            // and so its description, says which point it is.
            let hint = if h.on_curve {
                trf!("Point {} of path {}", h.index + 1, h.path + 1)
            } else {
                trf!("Control point {} of path {}", h.index + 1, h.path + 1)
            };
            let button = gtk::Button::builder()
                .width_request(HANDLE as i32)
                .height_request(HANDLE as i32)
                .has_frame(false)
                .opacity(0.0)
                .tooltip_text(&hint)
                .build();
            identify(&button, &h.id);
            button.update_property(&[Property::Label(&h.value())]);
            let this = self.clone();
            button.connect_clicked(move |_| this.select(Some(i)));
            self.fixed.put(&button, 0.0, 0.0);
            buttons.push(button);
        }
        *self.buttons.borrow_mut() = buttons;
        self.place_handles();
    }

    fn place_handles(&self) {
        let affine = self.affine();
        let handles = self.handles.borrow();
        for (b, h) in self.buttons.borrow().iter().zip(handles.iter()) {
            let p = self.shown(h.x, h.y);
            self.fixed.move_(b, p.x - HANDLE / 2.0, p.y - HANDLE / 2.0);
        }
        for (label, y) in self.labels.borrow().iter() {
            let p = affine * Point::new(0.0, *y);
            self.fixed.move_(label, 4.0, p.y - 16.0);
        }
        // A pin or mark button sits on the corner of its item, so that the
        // middle of the item stays free for dragging on the canvas.
        for (button, rect) in self.item_buttons.borrow().iter() {
            let r = affine.transform_rect_bbox(*rect);
            self.fixed
                .move_(button, r.x0 - HANDLE / 2.0, r.y0 - HANDLE / 2.0);
        }
    }

    /// Read the open notes pinned to this glyph and its placed marks again from
    /// the font, each with a button over the canvas. A chosen mark or a
    /// reached pin stays when it still exists.
    fn rebuild_items(self: &Rc<Self>, font: &Font, glyph: &Glyph) {
        let mut pins = Vec::new();
        {
            let handles = self.handles.borrow();
            let slant = *self.slant.borrow();
            for note in loveletter_font::notes::open(font) {
                let rect = match &note.target {
                    NoteTarget::Region {
                        glyph: g,
                        x,
                        y,
                        width,
                        height,
                    } if *g == glyph.name => kurbo::Rect::new(*x, *y, x + width, y + height),
                    NoteTarget::Handle { glyph: g, handle } if *g == glyph.name => {
                        let Some(h) = handles.iter().find(|h| &h.id == handle) else {
                            continue;
                        };
                        let p = slant * Point::new(h.x, h.y);
                        kurbo::Rect::new(p.x - 12.0, p.y - 12.0, p.x + 12.0, p.y + 12.0)
                    }
                    _ => continue,
                };
                pins.push(Pin {
                    id: note.id,
                    text: note.text.clone(),
                    rect,
                });
            }
        }
        let focus = self
            .pin_focus
            .get()
            .and_then(|i| self.pins.borrow().get(i).map(|p| p.id))
            .and_then(|id| pins.iter().position(|p| p.id == id));
        self.pin_focus.set(focus);
        let placed: Vec<Placed> = loveletter_font::shapes::placements(font, &glyph.name)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|placement| {
                let rect =
                    loveletter_font::shapes::placement_bounds(font, &glyph.name, placement.index)?;
                Some(Placed { placement, rect })
            })
            .collect();
        if self
            .chosen_mark
            .get()
            .is_some_and(|i| !placed.iter().any(|p| p.placement.index == i))
        {
            self.chosen_mark.set(None);
        }
        for (b, _) in self.item_buttons.borrow().iter() {
            self.fixed.remove(b);
        }
        let mut buttons = Vec::new();
        for pin in &pins {
            let label = ids::note_pin_label(pin.id, &pin.text);
            let button = gtk::Button::builder()
                .width_request(HANDLE as i32)
                .height_request(HANDLE as i32)
                .has_frame(false)
                .opacity(0.0)
                .tooltip_text(&label)
                .build();
            identify(&button, &ids::editor_note_pin(pin.id));
            button.update_property(&[Property::Label(&label)]);
            let shell = self.shell.clone();
            let id = pin.id;
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade() {
                    shell.editor_open_note(id);
                }
            });
            self.fixed.put(&button, 0.0, 0.0);
            buttons.push((button, pin.rect));
        }
        for (order, m) in placed.iter().enumerate() {
            let p = &m.placement;
            let item = ids::placement_item(&p.mark, p.x, p.y, p.scale, p.rotate_deg);
            let button = gtk::Button::builder()
                .width_request(HANDLE as i32)
                .height_request(HANDLE as i32)
                .has_frame(false)
                .opacity(0.0)
                .tooltip_text(&item)
                .build();
            identify(&button, &ids::editor_mark(order));
            button.update_property(&[Property::Label(&item)]);
            let this = Rc::downgrade(self);
            let index = p.index;
            button.connect_clicked(move |_| {
                if let Some(this) = this.upgrade() {
                    this.choose_mark(Some(index));
                }
            });
            self.fixed.put(&button, 0.0, 0.0);
            buttons.push((button, m.rect));
        }
        *self.pins.borrow_mut() = pins;
        *self.placed.borrow_mut() = placed;
        *self.item_buttons.borrow_mut() = buttons;
        self.place_handles();
        // A reload after a queued edit rebuilt the placements. Report again
        // where the chosen mark sits, so that its status line follows the font
        // instead of keeping the value from before the edit.
        let chosen = self.chosen_mark.get();
        if chosen.is_some() {
            self.choose_mark(chosen);
        }
    }

    /// The placed mark under canvas point `(x, y)`, or the smallest one when
    /// several overlap.
    fn mark_at(&self, x: f64, y: f64) -> Option<usize> {
        let p = self.affine().inverse() * Point::new(x, y);
        self.placed
            .borrow()
            .iter()
            .filter(|m| m.rect.inflate(4.0, 4.0).contains(p))
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .map(|m| m.placement.index)
    }

    /// Choose placed mark `index` (a component index), or none, and report it.
    /// Choosing a mark releases the selected handle.
    pub fn choose_mark(&self, index: Option<usize>) {
        self.chosen_mark.set(index);
        if index.is_some() {
            self.selected.set(None);
        }
        let line = index.and_then(|i| {
            self.placed
                .borrow()
                .iter()
                .find(|m| m.placement.index == i)
                .map(|m| {
                    let p = &m.placement;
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
            self.status.set_label(&line);
        }
        let placed = self.placed.borrow();
        let pins = self.pins.borrow().len();
        for (i, (button, _)) in self.item_buttons.borrow().iter().enumerate() {
            let chosen = i >= pins && placed.get(i - pins).map(|m| m.placement.index) == index;
            button.update_state(&[gtk::accessible::State::Selected(Some(chosen))]);
        }
        self.area.grab_focus();
        self.area.queue_draw();
    }

    /// Move the chosen mark by `(dx, dy)` font units. This is one recorded op,
    /// the same one that a move in Marks in Glyph makes.
    /// An arrow key: show the move at once and add it to the move that the
    /// key makes until it is let go. A held key repeats about thirty times
    /// a second, and each press was a change of its own (item 225).
    fn key_nudge(&self, target: KeyTarget, dx: f64, dy: f64) {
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
            KeyTarget::Mark => {
                self.mark_offset.set((dx, dy));
                self.area.queue_draw();
            }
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
            KeyTarget::Mark => {
                self.mark_offset.set((0.0, 0.0));
                self.nudge_mark(m.dx, m.dy);
            }
        }
    }

    fn nudge_mark(&self, dx: f64, dy: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(index), Some(name), Some(shell)) = (
            self.chosen_mark.get(),
            self.glyph_name(),
            self.shell.upgrade(),
        ) else {
            return;
        };
        // Update the copy in memory first, then hand the edit off. When the
        // edit runs in place, its refresh rebuilds this list to the same
        // value. When it is queued behind a held font, this value stays, so
        // that the status line shows the new state at once.
        if let Some(m) = self
            .placed
            .borrow_mut()
            .iter_mut()
            .find(|m| m.placement.index == index)
        {
            m.placement.x += dx;
            m.placement.y += dy;
        }
        shell.editor_nudge_mark(&name, index, (dx, dy));
        self.choose_mark(Some(index));
    }

    /// Scale the chosen mark by `scale_by` and turn it by `rotate_by` degrees
    /// about its own origin. This is one recorded op, the same one that a
    /// change of scale or turn in Marks in Glyph makes.
    fn turn_mark(&self, scale_by: f64, rotate_by: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(index), Some(name), Some(shell)) = (
            self.chosen_mark.get(),
            self.glyph_name(),
            self.shell.upgrade(),
        ) else {
            return;
        };
        // As for the nudge, update first and then hand off. A queued edit then
        // shows its new turn at once, and the refresh of an edit in place
        // rebuilds the same value.
        if let Some(m) = self
            .placed
            .borrow_mut()
            .iter_mut()
            .find(|m| m.placement.index == index)
        {
            let p = &mut m.placement;
            p.scale = (p.scale * scale_by * 1000.0).round() / 1000.0;
            let mut turn = ((p.rotate_deg + rotate_by) * 10.0).round() / 10.0;
            turn = turn.rem_euclid(360.0);
            if turn > 180.0 {
                turn -= 360.0;
            }
            p.rotate_deg = turn;
        }
        shell.editor_turn_mark(&name, index, scale_by, rotate_by);
        self.choose_mark(Some(index));
    }

    /// Where the two handles of the chosen mark sit, in font units. The scale
    /// handle is on the top right corner of its frame, and the turn handle is
    /// above the middle of its top edge.
    fn turn_handles(&self) -> Option<[(TurnKind, Point); 2]> {
        let index = self.chosen_mark.get()?;
        let rise = TURN_HANDLE_RISE / self.affine().as_coeffs()[0].abs().max(1e-9);
        self.placed
            .borrow()
            .iter()
            .find(|m| m.placement.index == index)
            .map(|m| {
                [
                    (TurnKind::Scale, Point::new(m.rect.x1, m.rect.y1)),
                    (
                        TurnKind::Rotate,
                        Point::new(m.rect.center().x, m.rect.y1 + rise),
                    ),
                ]
            })
    }

    /// The handle of the chosen mark under canvas point `(x, y)`, if any.
    fn turn_handle_at(&self, x: f64, y: f64) -> Option<TurnKind> {
        let affine = self.affine();
        self.turn_handles()?
            .into_iter()
            .find(|(_, p)| {
                let shown = affine * *p;
                (shown.x - x).hypot(shown.y - y) <= HANDLE / 2.0
            })
            .map(|(kind, _)| kind)
    }

    /// How a handle drag that has reached canvas point `at` changes the chosen
    /// mark. The corner handle scales it by how far the pointer has moved from
    /// the origin of the mark. The upper handle turns it by the angle swept.
    fn turned(&self, mut turn: MarkTurn, at: (f64, f64)) -> MarkTurn {
        let Some(index) = self.chosen_mark.get() else {
            return turn;
        };
        let origin = self
            .placed
            .borrow()
            .iter()
            .find(|m| m.placement.index == index)
            .map(|m| Point::new(m.placement.x, m.placement.y));
        let Some(origin) = origin else {
            return turn;
        };
        let inverse = self.affine().inverse();
        let from = inverse * Point::new(turn.from.0, turn.from.1) - origin;
        let to = inverse * Point::new(at.0, at.1) - origin;
        match turn.kind {
            TurnKind::Scale => {
                turn.scale_by = (to.hypot() / from.hypot().max(1e-6)).clamp(0.05, 20.0);
            }
            TurnKind::Rotate => {
                turn.rotate_by = (to.atan2() - from.atan2()).to_degrees();
            }
        }
        turn
    }

    /// N: reach the next open note pinned to this glyph and read out its text.
    /// Return then opens it in Notes.
    fn next_pin(&self) {
        let pins = self.pins.borrow();
        if pins.is_empty() {
            return;
        }
        let next = self.pin_focus.get().map_or(0, |i| (i + 1) % pins.len());
        self.pin_focus.set(Some(next));
        self.status
            .set_label(&ids::note_pin_label(pins[next].id, &pins[next].text));
        self.area.queue_draw();
    }

    /// M: choose the next placed mark.
    fn next_mark(&self) {
        let order: Vec<usize> = self
            .placed
            .borrow()
            .iter()
            .map(|m| m.placement.index)
            .collect();
        if order.is_empty() {
            return;
        }
        let at = self
            .chosen_mark
            .get()
            .and_then(|i| order.iter().position(|&o| o == i));
        let next = at.map_or(0, |a| (a + 1) % order.len());
        self.choose_mark(Some(order[next]));
    }

    /// Mark `region` (font units) for a note without a pointer: the region
    /// that was typed in the Notes dialog.
    pub fn set_marked_region(&self, region: kurbo::Rect) {
        self.mark_region(Some(region));
    }

    /// A caption on every guide line, with the metric named as the CLI names it.
    fn rebuild_labels(&self) {
        for (label, _) in self.labels.borrow().iter() {
            self.fixed.remove(label);
        }
        let guides = self
            .scene
            .borrow()
            .as_ref()
            .map(|s| s.labels.clone())
            .unwrap_or_default();
        let mut labels = Vec::new();
        for guide in guides {
            let text = ids::guide_value(guide.name, guide.y);
            let label = gtk::Label::builder()
                .label(&text)
                .css_classes(["caption", "dim-label"])
                .can_target(false)
                .build();
            identify(&label, &ids::editor_guide(guide.name));
            self.fixed.put(&label, 0.0, 0.0);
            labels.push((label, guide.y));
        }
        *self.labels.borrow_mut() = labels;
        self.place_handles();
    }

    /// The words that a person and a screen reader get for the handle `h`:
    /// the point of the stroke, the stroke by its role and its place among
    /// the strokes of that role. A point of a baked outline is named by its
    /// path.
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

    pub fn select(&self, index: Option<usize>) {
        self.selected.set(index);
        // A handle and a placed mark are never chosen at once.
        if index.is_some() {
            self.chosen_mark.set(None);
        }
        let text = match index.and_then(|i| self.handles.borrow().get(i).cloned()) {
            Some(h) => trf!("Selected {} at {}", self.name_of(&h), h.value()),
            None => tr!("Nothing selected. Press a point, then use the arrow keys.").into(),
        };
        self.status.set_label(&text);
        self.show_end();
        self.area.grab_focus();
        self.area.queue_draw();
    }

    /// Show the remarks of the review on the shown glyph, with the remarks of
    /// the reading once its verdict is in. These are the lines that
    /// `glyph review` gives, in its order: worst first, and the reading's
    /// remarks after the measured ones of the same weight.
    fn show_review(&self, legibility: Option<&loveletter_font::legibility::GlyphLegibility>) {
        let lines = {
            let shown = self.shown_review.borrow();
            let Some((_, measured)) = shown.as_ref() else {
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
        self.review.set_label(&ids::review_value(&lines));
    }

    /// While a reading is in progress, look for its verdict on a tick of its
    /// own. The verdict fills the legibility line and adds its remarks to the
    /// review of the glyph that it was read for.
    fn poll_legibility_soon(self: &Rc<Self>) {
        if self.reading_polled.replace(true) {
            return;
        }
        let editor = Rc::downgrade(self);
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let Some(editor) = editor.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let verdict = editor.reading.borrow_mut().poll();
            if let Some(l) = verdict {
                let current = editor
                    .shown_review
                    .borrow()
                    .as_ref()
                    .is_some_and(|(name, _)| *name == l.glyph);
                if current {
                    editor
                        .legibility
                        .set_label(&ids::legibility_line(&l.said, l.skipped.as_deref()));
                    editor.show_review(Some(&l));
                }
            }
            if editor.reading.borrow().busy() {
                gtk::glib::ControlFlow::Continue
            } else {
                editor.reading_polled.set(false);
                gtk::glib::ControlFlow::Break
            }
        });
    }

    /// Fill the Apex menu with how the glyph draws its apexes: the rule of its
    /// style, unless the glyph has its own way. Insensitive for a glyph that no
    /// strokes draw.
    fn show_apex(&self) {
        let glyph = self.glyph.borrow();
        let Some(glyph) = glyph.as_ref() else {
            return;
        };
        let index = ids::APEX_CHOICES
            .iter()
            .position(|c| *c == glyph.apex)
            .unwrap_or(0);
        self.apex_filling.set(true);
        self.apex.set_selected(index as u32);
        self.apex_filling.set(false);
        self.apex
            .set_sensitive(!glyph.strokes.is_empty() && !glyph.baked);
    }

    /// Fill the Joins menu with what the letter is set to, or with what the
    /// shape decides when nobody chose. Insensitive for a glyph that is not a
    /// letter.
    fn show_join(&self) {
        let glyph = self.glyph.borrow();
        let Some(glyph) = glyph.as_ref() else {
            return;
        };
        let index = ids::JOIN_CHOICES
            .iter()
            .position(|c| *c == glyph.joins)
            .unwrap_or(0);
        self.join_filling.set(true);
        self.join.set_selected(index as u32);
        self.join_filling.set(false);
        self.join
            .set_sensitive(loveletter_font::cursive::joinable(glyph));
    }

    /// Fill the Stroke row with what the stroke of the selected handle is.
    /// Insensitive unless the handle is a point of a stroke.
    fn show_role(&self) {
        let role = self.selected_stroke().and_then(|id| {
            self.glyph
                .borrow()
                .as_ref()
                .and_then(|g| g.strokes.iter().find(|s| s.id == id).map(|s| s.role))
        });
        let Some(role) = role else {
            self.role.set_sensitive(false);
            return;
        };
        let index = loveletter_font::StrokeRole::ALL
            .iter()
            .position(|r| *r == role)
            .unwrap_or(0);
        self.role_filling.set(true);
        self.role.set_selected(index as u32);
        self.role_filling.set(false);
        self.role.set_sensitive(true);
    }

    /// Fill the End row from the selected handle. The menu shows how that
    /// stroke end is set, and the line under it shows what the end is drawn as
    /// and who decided. Insensitive unless the handle is the first or last
    /// point of a stroke.
    fn show_end(&self) {
        use loveletter_font::stroke_end::{EndChoice, end_of_handle};
        self.show_role();
        let font = self.font.borrow();
        let glyph = self.glyph.borrow();
        let (Some(font), Some(glyph)) = (font.as_ref(), glyph.as_ref()) else {
            return;
        };
        let end = self
            .selected_handle()
            .and_then(|h| end_of_handle(glyph, &h).ok().flatten());
        let Some((i, at_start)) = end else {
            self.end.set_sensitive(false);
            self.end_source.set_label(&ids::end_source_line(None));
            return;
        };
        let stroke = &glyph.strokes[i];
        let own = if at_start { stroke.start } else { stroke.end };
        let report = loveletter_font::stroke_ends(glyph, font.style_of(glyph), &font.metrics)
            .ok()
            .and_then(|ends| ends.get(i).map(|e| if at_start { e.start } else { e.end }));
        // A plain end that the serif rule decides shows as Plain: the font draws it.
        let ruled = report.is_some_and(|r| r.from == loveletter_font::expand::EndSource::Rule);
        let choice = if ruled && loveletter_font::model::Terminal::is_plain(own) {
            EndChoice::Plain
        } else {
            EndChoice::of(own)
        };
        let index = EndChoice::ALL
            .iter()
            .position(|c| *c == choice)
            .unwrap_or(0);
        self.end_filling.set(true);
        self.end.set_selected(index as u32);
        self.end_filling.set(false);
        self.end.set_sensitive(true);

        let line = ids::end_source_line(report.as_ref().map(|r| {
            (
                EndChoice::of(Some(r.terminal)).word(),
                r.from.word(),
                r.kind.map(|k| k.word()),
            )
        }));
        self.end_source.set_label(&line);
    }

    fn hit_test(&self, x: f64, y: f64) -> Option<usize> {
        let handles = self.handles.borrow();
        let mut best: Option<(usize, f64)> = None;
        for (i, h) in handles.iter().enumerate() {
            let p = self.shown(h.x, h.y);
            let d = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
            if d <= HANDLE && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The rectangle between two canvas points, in font units.
    fn font_rect(&self, a: (f64, f64), b: (f64, f64)) -> kurbo::Rect {
        let back = self.affine().inverse();
        kurbo::Rect::from_points(back * Point::new(a.0, a.1), back * Point::new(b.0, b.1))
    }

    /// Keep `region` (font units) as the region that a new note may be about,
    /// and report it. A region too small to mean anything clears the mark.
    fn mark_region(&self, region: Option<kurbo::Rect>) {
        let region = region.filter(|r| r.width() >= 2.0 && r.height() >= 2.0);
        self.marked_region.set(region);
        self.area.queue_draw();
        if let (Some(r), Some(name)) = (region, self.glyph_name()) {
            self.set_status(&ids::region_marked_line(&ids::note_target_region(
                r.x0,
                r.y0,
                r.width(),
                r.height(),
                &name,
            )));
            if let Some(shell) = self.shell.upgrade() {
                shell.editor_region_marked();
            }
        }
    }

    /// The region last marked with a shift-drag, in font units.
    pub fn marked_region(&self) -> Option<kurbo::Rect> {
        self.marked_region.get()
    }

    /// The id of the selected handle, if one is selected.
    pub fn selected_handle(&self) -> Option<String> {
        let index = self.selected.get()?;
        self.handles.borrow().get(index).map(|h| h.id.clone())
    }

    fn font_delta(&self, dx: f64, dy: f64) -> (f64, f64) {
        let scale = self.affine().as_coeffs()[0].max(1e-9);
        (dx / scale, -dy / scale)
    }

    /// Where a skeleton point is shown: slanted by the slant of the font, then fitted.
    fn shown(&self, x: f64, y: f64) -> Point {
        self.affine() * (*self.slant.borrow() * Point::new(x, y))
    }

    /// A move seen on the slanted drawing, converted for the upright skeleton.
    fn unleaned(&self, dx: f64, dy: f64) -> (f64, f64) {
        let shear = self.slant.borrow().as_coeffs()[2];
        (dx - shear * dy, dy)
    }

    fn preview_move(&self, index: usize, dx: f64, dy: f64, alone: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let (dx, dy) = self.unleaned(dx, dy);
        let Some(original) = self.glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self.handles.borrow().get(index).map(|h| h.id.clone()) else {
            return;
        };
        let mut shown = original.clone();
        let moved = if alone {
            move_handle_alone(&original, &id, dx, dy)
        } else {
            move_handle(&original, &id, dx, dy)
        };
        match moved.map(|m| self.snapped(&original, &id, m)) {
            Ok(Moved::Strokes(strokes)) => shown.strokes = strokes,
            Ok(Moved::Outline(outline)) => shown.outline = outline,
            Err(_) => return,
        }
        // The neighbours and plugs follow the drag: the joins on either side
        // are drawn again from the glyph as it is dragged.
        self.rebuild_plugs(Some(&shown));
        self.rebuild_neighbours(Some(&shown));
        *self.dragged.borrow_mut() = Some(shown);
        self.refresh_value();
        self.area.queue_draw();
    }

    fn commit_move(&self, index: usize, dx: f64, dy: f64, alone: bool, snap: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let (dx, dy) = self.unleaned(dx, dy);
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some(glyph) = self.glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self.handles.borrow().get(index).map(|h| h.id.clone()) else {
            return;
        };
        let moved = if alone {
            move_handle_alone(&glyph, &id, dx, dy)
        } else {
            move_handle(&glyph, &id, dx, dy)
        };
        // A drag is released where it snapped; the arrow keys step freely.
        let moved = moved.map(|m| {
            if snap {
                self.snapped(&glyph, &id, m)
            } else {
                m
            }
        });
        match moved {
            Ok(moved) => {
                shell.editor_commit(&glyph.name, moved);
                self.select(Some(index));
            }
            Err(e) => self
                .status
                .set_label(&plain_error(tr!("Could not move"), &e)),
        }
    }

    /// Curve (or straighten) the segment ending at the selected handle.
    fn curve_segment(&self, curve: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some(glyph) = self.glyph.borrow().clone() else {
            return;
        };
        let Some(index) = self.selected.get() else {
            return;
        };
        let Some(id) = self.handles.borrow().get(index).map(|h| h.id.clone()) else {
            return;
        };
        match set_segment_curve(&glyph, &id, curve) {
            Ok(moved) => {
                shell.editor_commit(&glyph.name, moved);
                self.select(Some(index));
            }
            Err(e) => self
                .status
                .set_label(&plain_error(tr!("Could not curve"), &e)),
        }
    }

    /// The id of the selected handle, with the glyph and shell that an edit
    /// needs. When nothing is selected, the status reports what to do.
    fn selected_target(&self) -> Option<(Glyph, String, Rc<Shell>)> {
        let shell = self.shell.upgrade()?;
        let Some(index) = self.selected.get() else {
            self.status.set_label(tr!("Press a point first."));
            return None;
        };
        let glyph = self.glyph.borrow().clone()?;
        let id = self.handles.borrow().get(index)?.id.clone();
        Some((glyph, id, shell))
    }

    /// Add Point: split the segment that ends at the selected point at its
    /// middle and select the new point, as `glyph add-point` does in the CLI.
    pub fn add_point(&self) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some((glyph, id, shell)) = self.selected_target() else {
            return;
        };
        match add_point(&glyph, &id) {
            Ok((moved, new)) => {
                shell.editor_commit(&glyph.name, moved);
                let index = self.handles.borrow().iter().position(|h| h.id == new.id);
                self.select(index);
            }
            Err(e) => self
                .status
                .set_label(&plain_error(tr!("Could not add a point"), &e)),
        }
    }

    /// Delete Point: remove the selected point and join its neighbours by a
    /// line, as `glyph delete-point` does in the CLI.
    pub fn delete_point(&self) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some((glyph, id, shell)) = self.selected_target() else {
            return;
        };
        match delete_point(&glyph, &id) {
            Ok(moved) => {
                self.select(None);
                shell.editor_commit(&glyph.name, moved);
                self.status.set_label(&trf!("Deleted {}.", id));
            }
            Err(e) => self
                .status
                .set_label(&plain_error(tr!("Could not delete the point"), &e)),
        }
    }

    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, w: f64, h: f64) {
        let palette = Palette::from_widget(area);
        let affine = self.view_affine(w, h);
        // The tracing image is drawn behind everything, fitted to the frame of
        // the glyph (ascender to descender, left to advance).
        if let Some(pixbuf) = self.background.borrow().as_ref() {
            let frame = self
                .scene
                .borrow()
                .as_ref()
                .map(|s| s.frame)
                .unwrap_or_else(|| kurbo::Rect::new(0.0, -250.0, 500.0, 750.0));
            let r = affine.transform_rect_bbox(frame);
            let pw = f64::from(pixbuf.width());
            let ph = f64::from(pixbuf.height());
            if pw > 0.0 && ph > 0.0 && r.width() > 0.0 && r.height() > 0.0 {
                cr.save().ok();
                cr.translate(r.x0, r.y0);
                cr.scale(r.width() / pw, r.height() / ph);
                cr.set_source_pixbuf(pixbuf, 0.0, 0.0);
                cr.paint().ok();
                cr.restore().ok();
            }
        }
        // The letters around the glyph are drawn lighter, under it.
        if let Some(scene) = self.neighbours.borrow().as_ref() {
            draw_scene_with(cr, scene, affine, &palette);
        }
        if let Some(scene) = self.scene.borrow().as_ref() {
            draw_scene_with(cr, scene, affine, &palette);
        }
        self.draw_plugs(cr, affine, &palette);
        let handles = match self.dragged.borrow().as_ref() {
            Some(dragged) => handles_of(dragged).unwrap_or_default(),
            None => self.handles.borrow().clone(),
        };
        if let Some(dragged) = self.dragged.borrow().as_ref() {
            let (r, g, b, _) = palette.accent;
            cr.set_source_rgba(r, g, b, 0.8);
            cr.set_line_width(1.0);
            for s in &dragged.strokes {
                if let Ok(path) = s.skeleton.to_bezpath() {
                    let path = affine * path;
                    for el in path.elements() {
                        match *el {
                            kurbo::PathEl::MoveTo(p) => cr.move_to(p.x, p.y),
                            kurbo::PathEl::LineTo(p) => cr.line_to(p.x, p.y),
                            kurbo::PathEl::QuadTo(c, p) => {
                                cr.curve_to(c.x, c.y, c.x, c.y, p.x, p.y)
                            }
                            kurbo::PathEl::CurveTo(a, b, p) => {
                                cr.curve_to(a.x, a.y, b.x, b.y, p.x, p.y)
                            }
                            kurbo::PathEl::ClosePath => cr.close_path(),
                        }
                    }
                    cr.stroke().ok();
                }
            }
        }
        self.draw_notes(cr, affine, &handles, &palette);
        self.draw_marks(cr, affine, &palette);
        let selected = self.selected.get();
        for (i, handle) in handles.iter().enumerate() {
            let p = affine * Point::new(handle.x, handle.y);
            let r = if selected == Some(i) { 7.0 } else { 5.0 };
            let (cr_r, cr_g, cr_b, a) = if selected == Some(i) {
                (0.95, 0.55, 0.1, 1.0)
            } else if handle.on_curve {
                palette.accent
            } else {
                palette.placeholder
            };
            cr.set_source_rgba(cr_r, cr_g, cr_b, a);
            cr.arc(p.x, p.y, r, 0.0, std::f64::consts::TAU);
            cr.fill().ok();
        }
    }

    /// Frame every placed mark thinly, and the chosen one in orange. A mark
    /// that is being dragged is drawn where it would land. The note that N
    /// reached is ringed.
    fn draw_marks(&self, cr: &gtk::cairo::Context, affine: Affine, palette: &Palette) {
        const CHOSEN: (f64, f64, f64, f64) = (0.95, 0.55, 0.1, 1.0);
        let chosen = self.chosen_mark.get();
        let (dx, dy) = self.mark_offset.get();
        cr.save().ok();
        for m in self.placed.borrow().iter() {
            let is_chosen = chosen == Some(m.placement.index);
            // A handle drag shows the mark scaled and turned about its origin;
            // a drag of the mark itself shows it moved.
            let turn = self.mark_turn.get().filter(|_| is_chosen);
            let origin = (m.placement.x, m.placement.y);
            let shift = match turn {
                Some(t) => {
                    Affine::translate(origin)
                        * Affine::rotate(t.rotate_by.to_radians())
                        * Affine::scale(t.scale_by)
                        * Affine::translate((-origin.0, -origin.1))
                }
                None if is_chosen => Affine::translate((dx, dy)),
                None => Affine::IDENTITY,
            };
            let (r, g, b, a) = if is_chosen {
                CHOSEN
            } else {
                palette.placeholder
            };
            cr.set_source_rgba(r, g, b, a);
            cr.set_line_width(if is_chosen { 1.5 } else { 1.0 });
            let rect = affine.transform_rect_bbox(shift.transform_rect_bbox(m.rect));
            cr.rectangle(rect.x0, rect.y0, rect.width(), rect.height());
            cr.stroke().ok();
            if is_chosen
                && (dx != 0.0 || dy != 0.0 || turn.is_some())
                && let (Some(font), Some(glyph)) =
                    (self.font.borrow().as_ref(), self.glyph.borrow().as_ref())
                && let Some(component) = glyph.components.get(m.placement.index)
                && let Ok(mark) = font.glyph(&component.base)
            {
                for contour in &mark.outline {
                    if let Ok(path) = contour.path.to_bezpath() {
                        let path = affine * shift * component.affine() * path;
                        for el in path.elements() {
                            match *el {
                                kurbo::PathEl::MoveTo(p) => cr.move_to(p.x, p.y),
                                kurbo::PathEl::LineTo(p) => cr.line_to(p.x, p.y),
                                kurbo::PathEl::QuadTo(c, p) => {
                                    cr.curve_to(c.x, c.y, c.x, c.y, p.x, p.y)
                                }
                                kurbo::PathEl::CurveTo(a, b, p) => {
                                    cr.curve_to(a.x, a.y, b.x, b.y, p.x, p.y)
                                }
                                kurbo::PathEl::ClosePath => cr.close_path(),
                            }
                        }
                    }
                }
                cr.stroke().ok();
            }
        }
        // The handles of the chosen mark: a dot on the corner scales it, and a
        // ring above the frame turns it. They are hidden during a drag.
        if self.mark_turn.get().is_none()
            && !self.mark_drag.get()
            && let Some(handles) = self.turn_handles()
        {
            let (red, green, blue, alpha) = CHOSEN;
            cr.set_source_rgba(red, green, blue, alpha);
            cr.set_line_width(1.5);
            for (kind, at) in handles {
                let p = affine * at;
                cr.new_sub_path();
                cr.arc(p.x, p.y, 4.0, 0.0, std::f64::consts::TAU);
                match kind {
                    TurnKind::Scale => cr.fill().ok(),
                    TurnKind::Rotate => cr.stroke().ok(),
                };
            }
        }
        if let Some(pin) = self
            .pin_focus
            .get()
            .and_then(|i| self.pins.borrow().get(i).cloned())
        {
            let r = affine.transform_rect_bbox(pin.rect).inflate(4.0, 4.0);
            let (red, green, blue, alpha) = CHOSEN;
            cr.set_source_rgba(red, green, blue, alpha);
            cr.set_line_width(2.0);
            cr.rectangle(r.x0, r.y0, r.width(), r.height());
            cr.stroke().ok();
        }
        cr.restore().ok();
    }

    /// Draw the open notes pinned to this glyph: a region as a dashed frame,
    /// and a point as a ring around it. The region being marked for a new
    /// note is drawn in the accent colour.
    fn draw_notes(
        &self,
        cr: &gtk::cairo::Context,
        affine: Affine,
        handles: &[Handle],
        palette: &Palette,
    ) {
        const NOTE: (f64, f64, f64, f64) = (0.95, 0.75, 0.1, 1.0);
        let mut regions: Vec<(kurbo::Rect, (f64, f64, f64, f64))> = Vec::new();
        let mut rings: Vec<Point> = Vec::new();
        if let (Some(font), Some(name)) = (self.font.borrow().as_ref(), self.glyph_name()) {
            for note in loveletter_font::notes::open(font) {
                match &note.target {
                    NoteTarget::Region {
                        glyph,
                        x,
                        y,
                        width,
                        height,
                    } if *glyph == name => {
                        regions.push((kurbo::Rect::new(*x, *y, x + width, y + height), NOTE))
                    }
                    NoteTarget::Handle { glyph, handle } if *glyph == name => {
                        if let Some(h) = handles.iter().find(|h| &h.id == handle) {
                            rings.push(affine * Point::new(h.x, h.y));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(r) = self.marked_region.get() {
            regions.push((r, palette.accent));
        }
        cr.save().ok();
        for (r, (red, green, blue, alpha)) in regions {
            let r = affine.transform_rect_bbox(r);
            cr.set_source_rgba(red, green, blue, alpha);
            cr.set_line_width(1.5);
            cr.set_dash(&[5.0, 3.0], 0.0);
            cr.rectangle(r.x0, r.y0, r.width(), r.height());
            cr.stroke().ok();
        }
        cr.set_dash(&[], 0.0);
        let (red, green, blue, alpha) = NOTE;
        cr.set_source_rgba(red, green, blue, alpha);
        cr.set_line_width(2.0);
        for p in rings {
            cr.new_sub_path();
            cr.arc(p.x, p.y, 10.0, 0.0, std::f64::consts::TAU);
            cr.stroke().ok();
        }
        cr.restore().ok();
    }

    /// The pen the panel describes.
    pub fn pen(&self) -> loveletter_font::Result<Pen> {
        let number = |entry: &gtk::Entry, what: &str| {
            entry.text().trim().parse::<f64>().map_err(|_| {
                loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Validation,
                    trf!("{} must be a number", what),
                )
            })
        };
        // Round to a hundredth, as the slider shows it.
        let hundredth = |scale: &gtk::Scale| (scale.value() * 100.0).round() / 100.0;
        let pointed = self.shape.selected() == 3;
        let pen = Pen {
            shape: match self.shape.selected() {
                0 => PenShape::Round,
                2 => PenShape::Rect,
                3 => PenShape::Pointed,
                _ => PenShape::Ellipse,
            },
            width: number(&self.width, tr!("Width"))?,
            // A pointed tip is round, so the hidden rows of the broad pen do not apply.
            contrast: if pointed {
                0.0
            } else {
                number(&self.contrast, tr!("Contrast"))?
            },
            angle_deg: if pointed {
                0.0
            } else {
                number(&self.angle, tr!("Angle"))?
            },
            join: loveletter_font::Join::Round,
            speed: hundredth(&self.speed),
            hairline: pointed.then(|| hundredth(&self.hairline)),
            shade: pointed.then(|| hundredth(&self.shade)),
        };
        pen.validate()?;
        Ok(pen)
    }

    /// The family controls: off in a family of one. Match Family is enabled
    /// only when the open style draws this glyph its own way.
    pub fn show_family(&self, in_family: bool, own_drawing: bool, only: bool) {
        self.style_only.set_sensitive(in_family);
        self.style_only.set_active(only);
        self.match_family.set_sensitive(in_family && own_drawing);
    }

    pub fn style_only_on(&self) -> bool {
        self.style_only.is_active()
    }

    /// Whether the script-style checkbox is on, after a toggle.
    pub fn script_style_on(&self) -> bool {
        self.script_style.is_active()
    }

    /// Whether "Whole word only" is ticked. Set Ligature reads it.
    pub fn ligature_whole_word_on(&self) -> bool {
        self.ligature_whole_word.is_active()
    }

    pub fn follows_style(&self) -> bool {
        self.follow.is_active()
    }

    /// What the Pen share field holds.
    pub fn pen_share_text(&self) -> String {
        self.pen_share.text().to_string()
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_label(text);
    }

    /// Bring the editor forward with the keyboard on its canvas, as a click on
    /// the canvas does. The arrow keys then move what is selected, whatever
    /// field had the focus when the person last left the window.
    pub fn take_keyboard(&self) {
        self.window.present();
        self.area.grab_focus();
        crate::app::say_keyboard(|| {
            format!(
                "the editor window {:?} is presented ({}); the editor view {} the focus in it",
                self.window.title().unwrap_or_default(),
                if self.window.is_active() {
                    "active"
                } else {
                    "not active yet"
                },
                if self.area.is_focus() {
                    "has"
                } else {
                    "does not have"
                }
            )
        });
    }
}

/// Alt is held during the drag: an on-curve point moves without its controls.
fn alone(gesture: &gtk::GestureDrag) -> bool {
    gesture
        .current_event_state()
        .contains(gtk::gdk::ModifierType::ALT_MASK)
}

trait BlockToggled {
    fn block_signal_toggled(&self, f: impl FnOnce());
}

impl BlockToggled for gtk::CheckButton {
    /// Run `f` with the toggled handler silenced. The handler is connected to
    /// changes by the user, and a `set_active` by the program must not commit
    /// an op. The checkbox keeps the sensitivity that it had, so one that
    /// cannot apply (a glyph of no script) stays disabled.
    fn block_signal_toggled(&self, f: impl FnOnce()) {
        let sensitive = self.is_sensitive();
        self.set_sensitive(false);
        f();
        self.set_sensitive(sensitive);
    }
}

fn trim_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}
