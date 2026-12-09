//! The glyph editor window. It shows the skeleton with a handle on every
//! point, the outline that the skeleton produces, guides, and the glyph's pen.
//! A handle is an accessibility element of its own, so a screen reader or a
//! test can press (select) it, and the arrow keys move the selection; the
//! mouse drags it. Both paths end in the same op as `glyph set-skeleton`.
//! Under the canvas, one slider per axis draws the glyph interpolated between
//! the masters. Away from the default location the drawing is read-only.
//!
//! The canvas also shows the points of the drawn outline, smaller than the
//! skeleton's handles and drawn as squares, with the handles of their curves.
//! A drag or an arrow key moves one of them, and the move is stored as an
//! outline correction (`glyph override add`), which keeps the glyph drawn
//! from its skeleton. Tab goes through the skeleton's handles, then through
//! the outline's points.

use loveletter_ui_text::{tr, trf};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use kurbo::{Affine, Point, Rect};
use loveletter_font::model::NoteTarget;
use loveletter_font::neighbours;
use loveletter_font::outline_overrides::{self, At, Drag, OutlinePoints};
use loveletter_font::plugs::{self, Plug};
use loveletter_font::{
    Contour, Font, Glyph, Handle, Moved, add_point, delete_point, handles_of, interpolate_glyph,
    is_default_location, move_handle, move_handle_alone, set_segment_curve,
};
use loveletter_render::{
    Scene, SceneOptions, canvas_frame, glyph_scene, neighbours_scene, outline_sha, reference_scene,
};
use loveletter_ui_ids as ids;
use loveletter_ui_ids::OutlineControlKind;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityElement,
    NSAccessibilityFocusedUIElementChangedNotification, NSAccessibilityGroupRole,
    NSAccessibilityImageRole, NSAccessibilityPostNotification, NSAutoresizingMaskOptions,
    NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSControlTextEditingDelegate, NSEvent, NSEventModifierFlags, NSFont, NSGraphicsContext,
    NSImage, NSMenuItem, NSMenuItemValidation, NSPopUpButton, NSScrollView, NSSlider,
    NSTextAlignment, NSTextField, NSTextFieldDelegate, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_core_graphics::CGContext;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    ns_string,
};

use crate::app::Delegate;
use crate::cell::{draw_scene_with, fit_affine};
use crate::preview::AxisSliders;

/// The glyph that the editor shows and the remarks that the review measured on it.
type ShownReview = Option<(String, Vec<loveletter_font::review::Finding>)>;

const PADDING: f64 = 32.0;
const HANDLE_RADIUS: f64 = 5.0;
const HIT_RADIUS: f64 = 9.0;
/// How near an end that is dragged to a plug must come to snap onto it, in points.
const SNAP_REACH: f64 = 8.0;
/// One zoom step, in or out: the primary modifier with = or -.
const ZOOM_STEP: f64 = 1.25;
const ZOOM_MIN: f64 = 0.25;
const ZOOM_MAX: f64 = 16.0;
/// Half the side of the square of an outline point, in points. It is smaller
/// than a skeleton handle, so that the two read apart.
const OUTLINE_POINT: f64 = 3.0;
/// The radius of the ring of an outline handle, in points.
const OUTLINE_HANDLE: f64 = 2.5;
/// How near the pointer must come to an outline point to take it, in points.
const OUTLINE_HIT: f64 = 6.0;

#[derive(Debug, Default)]
pub struct HandleElementIvars {
    index: Cell<usize>,
    view: RefCell<Option<Weak<EditorView>>>,
}

define_class!(
    // SAFETY: NSAccessibilityElement is a plain NSObject subclass; `new` uses
    // `init`; no Drop.
    #[unsafe(super = NSAccessibilityElement)]
    #[ivars = HandleElementIvars]
    #[derive(Debug)]
    pub struct HandleElement;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for HandleElement {}

    impl HandleElement {
        /// Pressing a handle selects it and, as a click does, gives the
        /// canvas the keyboard, so that the arrow keys then move the handle.
        #[unsafe(method(accessibilityPerformPress))]
        fn perform_press(&self) -> bool {
            let view = self.ivars().view.borrow().as_ref().and_then(Weak::load);
            match view {
                Some(view) => {
                    view.take_keyboard();
                    view.select(Some(self.ivars().index.get()));
                    true
                }
                None => false,
            }
        }
    }
);

impl HandleElement {
    fn new(view: &EditorView, index: usize) -> Retained<Self> {
        let this = Self::alloc().set_ivars(HandleElementIvars {
            index: Cell::new(index),
            view: RefCell::new(Some(Weak::from_retained(&view.retain()))),
        });
        // SAFETY: NSObject's `init` takes no arguments and returns an initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Debug, Default)]
pub struct OutlineElementIvars {
    index: Cell<usize>,
    view: RefCell<Option<Weak<EditorView>>>,
}

define_class!(
    // SAFETY: NSAccessibilityElement is a plain NSObject subclass; `new` uses
    // `init`; no Drop.
    #[unsafe(super = NSAccessibilityElement)]
    #[ivars = OutlineElementIvars]
    #[derive(Debug)]
    pub struct OutlineElement;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for OutlineElement {}

    impl OutlineElement {
        /// Pressing an outline point selects it, as a click does, and gives
        /// the canvas the keyboard, so that the arrow keys then move it.
        #[unsafe(method(accessibilityPerformPress))]
        fn perform_press(&self) -> bool {
            let view = self.ivars().view.borrow().as_ref().and_then(Weak::load);
            match view {
                Some(view) => {
                    view.take_keyboard();
                    view.pick(Some(self.ivars().index.get()));
                    true
                }
                None => false,
            }
        }
    }
);

impl OutlineElement {
    fn new(view: &EditorView, index: usize) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutlineElementIvars {
            index: Cell::new(index),
            view: RefCell::new(Some(Weak::from_retained(&view.retain()))),
        });
        // SAFETY: NSObject's `init` takes no arguments and returns an initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

/// A point in font units, as the font crate gives one.
fn pt(at: [f64; 2]) -> Point {
    Point::new(at[0], at[1])
}

/// What a canvas item stands for, apart from the handles: an open note pinned
/// to a point or region, or a placed mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    /// The note with this id.
    Note(u64),
    /// The placed mark at this component index.
    Mark(usize),
}

#[derive(Debug, Default)]
pub struct ItemElementIvars {
    item: Cell<Option<Item>>,
    view: RefCell<Option<Weak<EditorView>>>,
}

define_class!(
    // SAFETY: NSAccessibilityElement is a plain NSObject subclass; `new` uses
    // `init`; no Drop.
    #[unsafe(super = NSAccessibilityElement)]
    #[ivars = ItemElementIvars]
    #[derive(Debug)]
    pub struct ItemElement;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for ItemElement {}

    impl ItemElement {
        /// Pressing a note pin opens the note; pressing a mark chooses it.
        /// Either way the canvas takes the keyboard, as a click gives it.
        #[unsafe(method(accessibilityPerformPress))]
        fn perform_press(&self) -> bool {
            let view = self.ivars().view.borrow().as_ref().and_then(Weak::load);
            match (view, self.ivars().item.get()) {
                (Some(view), Some(item)) => {
                    view.take_keyboard();
                    view.press_item(item);
                    true
                }
                _ => false,
            }
        }
    }
);

impl ItemElement {
    fn new(view: &EditorView, item: Item) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ItemElementIvars {
            item: Cell::new(Some(item)),
            view: RefCell::new(Some(Weak::from_retained(&view.retain()))),
        });
        // SAFETY: NSObject's `init` takes no arguments and returns an initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

/// An open note pinned on the canvas: its id, its text, and its position in
/// font units (a region, or a small square around a point).
#[derive(Debug, Clone)]
struct Pin {
    id: u64,
    text: String,
    rect: Rect,
}

/// A placed mark on the canvas: which mark it is, and its position in font units.
#[derive(Debug, Clone)]
struct Placed {
    placement: loveletter_font::shapes::Placement,
    rect: Rect,
}

/// Which handle of the frame of a chosen mark a drag holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum TurnKind {
    /// The corner handle: the mark grows or shrinks about its origin.
    Scale,
    /// The handle above the frame: the mark turns about its origin.
    Rotate,
}

/// A drag of one of the handles of the chosen mark: where it started, in
/// points, and how it has changed the mark so far.
#[derive(Debug, Clone, Copy)]
struct MarkTurn {
    kind: TurnKind,
    from: NSPoint,
    scale_by: f64,
    rotate_by: f64,
}

/// How far above its frame the turn handle of a chosen mark sits, in points.
const TURN_HANDLE_RISE: f64 = 16.0;

/// What an arrow key moves: a skeleton handle (alone, or with the end it
/// drags along), an outline control, or the chosen mark.
#[derive(Debug, Clone, Copy, PartialEq)]
enum KeyTarget {
    Handle(usize, bool),
    Outline(usize),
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

#[derive(Debug, Default)]
pub struct EditorIvars {
    /// The font that the glyph belongs to. Its axes and masters are used to
    /// draw the interpolation, and its metrics to draw the guides.
    font: RefCell<Option<Font>>,
    glyph: RefCell<Option<Glyph>>,
    /// Where on the axes the canvas draws. The default location shows the
    /// glyph as it is, and it is the only place where a handle moves.
    location: RefCell<BTreeMap<String, f64>>,
    /// The glyph as the drag currently shows it, before the release commits it.
    dragged: RefCell<Option<Glyph>>,
    scene: RefCell<Option<Scene>>,
    /// The box that the drawing is fitted in, in font units: the line band,
    /// grown to hold the ink of the glyph. It only grows while the same glyph
    /// stays open, and a drag never changes it, so the drawing does not jump
    /// under the pointer. Opening a glyph or Zoom to Fit fits it again.
    framed: Cell<Option<Rect>>,
    handles: RefCell<Vec<Handle>>,
    /// The reference image behind the glyph, when one is set for tracing.
    background_image: RefCell<Option<Retained<NSImage>>>,
    /// The slant of the font as a shear, so that handles sit on the slanted drawing.
    slant: RefCell<Affine>,
    elements: RefCell<Vec<Retained<HandleElement>>>,
    /// One text label per guide line. Each is a real subview, so that it reads natively.
    labels: RefCell<Vec<(Retained<NSTextField>, f64)>>,
    selected: Cell<Option<usize>>,
    drag_start: Cell<Option<(usize, NSPoint)>>,
    delegate: RefCell<Option<Weak<Delegate>>>,
    /// How far the drawing is magnified beyond fitting the canvas (1 when
    /// fitted), and how far it is scrolled from the centre, in points.
    zoom: Cell<f64>,
    pan: Cell<(f64, f64)>,
    /// The accessibility value of the canvas before the zoom tag.
    value: RefCell<String>,
    /// Where a shift-drag marking a region for a note started, in points.
    region_start: Cell<Option<NSPoint>>,
    /// The region being marked or last marked for a note, in font units.
    marked_region: Cell<Option<Rect>>,
    /// The open notes pinned to this glyph, and the one that N reached last.
    pins: RefCell<Vec<Pin>>,
    pin_focus: Cell<Option<usize>>,
    /// The placed marks of the glyph, the chosen one (a component index), and
    /// a drag of it in progress (where it started, and how far it has gone).
    placed: RefCell<Vec<Placed>>,
    chosen_mark: Cell<Option<usize>>,
    mark_drag: Cell<Option<NSPoint>>,
    mark_offset: Cell<(f64, f64)>,
    /// The move that the arrow keys make while one is down (item 225). A
    /// press shows the move at once, a held key adds to it, and the release
    /// stores it as one change, the change that the CLI makes with the
    /// whole distance.
    key_move: Cell<Option<KeyMove>>,
    /// A drag of the scale or turn handle of the chosen mark, in progress.
    mark_turn: Cell<Option<MarkTurn>>,
    /// Accessibility elements for the pins and placed marks.
    items: RefCell<Vec<Retained<ItemElement>>>,
    /// Whether the glyph is set between context letters, the context that it
    /// is set in, and the letters drawn lighter around it (`glyph context`).
    neighbours_on: Cell<bool>,
    context: RefCell<String>,
    neighbours: RefCell<Option<Scene>>,
    /// The field over the canvas that the context is typed in, and the text in
    /// it that the editor last followed.
    context_field: RefCell<Option<Retained<NSTextField>>>,
    context_followed: RefCell<String>,
    /// The end of the canvas value that describes the neighbours and the plugs.
    neighbours_value: RefCell<String>,
    plugs_value: RefCell<String>,
    /// Where the glyph plugs into its neighbours in a joined font, and the
    /// plugs that its ends sit on (as dragged, while a drag is in progress).
    plugs: RefCell<Vec<Plug>>,
    plugged: RefCell<Vec<String>>,
    /// The points of the drawn outline that the canvas shows beside the
    /// skeleton's handles, the group of their accessibility elements and
    /// the group's value. View > Show Outline Points hides them.
    outline: RefCell<Vec<ids::OutlineControl>>,
    outline_hidden: Cell<bool>,
    outline_value: RefCell<String>,
    outline_group: RefCell<Option<Retained<NSAccessibilityElement>>>,
    outline_elements: RefCell<Vec<Retained<OutlineElement>>>,
    /// The selected control of the outline. An outline control and a skeleton
    /// handle are never selected at once.
    picked: Cell<Option<usize>>,
    /// A drag of an outline control in progress: which control, where the drag
    /// started in points, and the drag as the font crate reads it.
    outline_drag: RefCell<Option<(usize, NSPoint, Drag)>>,
    /// The outline as the drag shows it, and where the dragged control stands,
    /// before the release stores the move.
    dragged_outline: RefCell<Option<(Vec<Contour>, Point)>>,
    /// What the last change did besides itself (the corrections that it
    /// dropped), said after the selection in the status line until the
    /// next change.
    notice: RefCell<String>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling the
    // designated initialiser, which `new` does; no Drop impl.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = EditorIvars]
    #[derive(Debug)]
    pub struct EditorView;

    impl EditorView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            false
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: forwarding the designated setter to NSView.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.relayout();
        }

        /// The trackpad's pinch magnifies the drawing about the canvas centre.
        #[unsafe(method(magnifyWithEvent:))]
        fn magnify_with_event(&self, event: &NSEvent) {
            self.zoom_by(1.0 + event.magnification());
        }

        /// Scrolling pans the drawing.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            self.pan_by(event.scrollingDeltaX(), -event.scrollingDeltaY());
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.handle_key(event) {
                // SAFETY: forwarding an unhandled key to the superclass is the documented contract.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(keyUp:))]
        fn key_up(&self, event: &NSEvent) {
            // The release of an arrow stores the move that it made.
            if (123..=126).contains(&event.keyCode()) {
                self.store_key_move();
            }
            // SAFETY: forwarding the key to the superclass is the documented contract.
            let _: () = unsafe { msg_send![super(self), keyUp: event] };
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // A move in progress is stored before the canvas lets the keys go.
            self.store_key_move();
            // SAFETY: forwarding to NSView, which returns whether it resigned.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.store_key_move();
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = self.hit_test(at);
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            // A handle of the frame of the chosen mark scales or turns the mark.
            if hit.is_none()
                && let Some(kind) = self.turn_handle_at(at)
            {
                self.ivars().mark_turn.set(Some(MarkTurn {
                    kind,
                    from: at,
                    scale_by: 1.0,
                    rotate_by: 0.0,
                }));
                return;
            }
            // An outline point or handle under the pointer, away from the
            // skeleton's handles, is selected and dragged.
            if hit.is_none()
                && let Some(index) = self.outline_hit(at)
            {
                self.pick(Some(index));
                self.start_outline_drag(index, at);
                return;
            }
            // A placed mark under the pointer, away from any handle, is chosen
            // and dragged as a whole.
            if hit.is_none()
                && !event.modifierFlags().contains(NSEventModifierFlags::Shift)
                && let Some(index) = self.mark_at(at)
            {
                self.choose_mark(Some(index));
                self.ivars().mark_drag.set(Some(at));
                self.ivars().mark_offset.set((0.0, 0.0));
                return;
            }
            // Shift-drag on empty canvas marks a region for a note.
            if hit.is_none() && event.modifierFlags().contains(NSEventModifierFlags::Shift) {
                self.ivars().region_start.set(Some(at));
                self.ivars().marked_region.set(None);
                self.setNeedsDisplay(true);
                return;
            }
            self.select(hit);
            self.ivars().drag_start.set(hit.map(|i| (i, at)));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if self.ivars().outline_drag.borrow().is_some() {
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                self.drag_outline(at);
                return;
            }
            if let Some(turn) = self.ivars().mark_turn.get() {
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                self.ivars().mark_turn.set(Some(self.turned(turn, at)));
                self.setNeedsDisplay(true);
                return;
            }
            if let Some(from) = self.ivars().mark_drag.get() {
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                self.ivars().mark_offset.set(self.font_delta(from, at));
                self.setNeedsDisplay(true);
                return;
            }
            if let Some(start) = self.ivars().region_start.get() {
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                self.ivars().marked_region.set(Some(self.font_rect(start, at)));
                self.setNeedsDisplay(true);
                return;
            }
            let Some((index, from)) = self.ivars().drag_start.get() else {
                return;
            };
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let (dx, dy) = self.font_delta(from, at);
            self.preview_move(index, dx, dy, alone(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if let Some((index, from, _)) = self.ivars().outline_drag.take() {
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                let (dx, dy) = self.font_delta(from, at);
                *self.ivars().dragged_outline.borrow_mut() = None;
                if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
                    self.commit_outline_move(index, dx.round(), dy.round());
                } else {
                    self.setNeedsDisplay(true);
                }
                return;
            }
            if let Some(turn) = self.ivars().mark_turn.take() {
                if (turn.scale_by - 1.0).abs() >= 0.005 || turn.rotate_by.abs() >= 0.5 {
                    self.turn_mark(turn.scale_by, turn.rotate_by);
                } else {
                    self.setNeedsDisplay(true);
                }
                return;
            }
            if self.ivars().mark_drag.take().is_some() {
                let (dx, dy) = self.ivars().mark_offset.replace((0.0, 0.0));
                if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
                    self.nudge_mark(dx.round(), dy.round());
                } else {
                    self.setNeedsDisplay(true);
                }
                return;
            }
            if let Some(start) = self.ivars().region_start.take() {
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                self.mark_region(Some(self.font_rect(start, at)));
                return;
            }
            let Some((index, from)) = self.ivars().drag_start.take() else {
                return;
            };
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let (dx, dy) = self.font_delta(from, at);
            *self.ivars().dragged.borrow_mut() = None;
            if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
                self.commit_move(index, dx, dy, alone(event), true);
            } else {
                self.rebuild_context();
                self.setNeedsDisplay(true);
            }
        }

        /// The element that a screen reader follows: the selected handle or
        /// outline point, or the canvas itself when nothing is selected.
        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn accessibility_focused_ui_element(&self) -> Option<Retained<AnyObject>> {
            self.focused_element().or_else(|| {
                // SAFETY: forwarding the getter to NSView, which returns an
                // accessibility element (or nil).
                unsafe { msg_send![super(self), accessibilityFocusedUIElement] }
            })
        }

        /// The canvas holds the focus itself only while nothing on it is
        /// selected; otherwise the selected point holds it.
        #[unsafe(method(isAccessibilityFocused))]
        fn is_accessibility_focused(&self) -> bool {
            // SAFETY: forwarding the getter to NSView.
            self.focused_element().is_none()
                && unsafe { msg_send![super(self), isAccessibilityFocused] }
        }

        /// Edit > Delete, and the Delete key: clear the corrections at the
        /// selected outline point.
        #[unsafe(method(delete:))]
        fn delete_action(&self, _sender: Option<&AnyObject>) {
            self.clear_picked();
        }
    }

    // SAFETY: NSMenuItemValidation has no safety requirements.
    unsafe impl NSMenuItemValidation for EditorView {
        /// Edit > Delete is offered while the selected outline point carries
        /// a correction to clear.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            item.action() != Some(sel!(delete:))
                || self.picked_corrections().is_some_and(|c| !c.is_empty())
        }
    }

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for EditorView {}

    // SAFETY: NSControlTextEditingDelegate has no safety requirements.
    unsafe impl NSControlTextEditingDelegate for EditorView {
        /// The context field reports every keystroke. The neighbours follow
        /// what is typed as soon as it has a `_` for the glyph.
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            self.context_typed();
        }
    }

    // SAFETY: NSTextFieldDelegate has no safety requirements.
    unsafe impl NSTextFieldDelegate for EditorView {}
);

/// Option held: an on-curve point moves without its control points.
fn alone(event: &NSEvent) -> bool {
    event.modifierFlags().contains(NSEventModifierFlags::Option)
}

impl EditorView {
    pub fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        delegate: &Retained<Delegate>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(EditorIvars {
            delegate: RefCell::new(Some(Weak::from_retained(delegate))),
            zoom: Cell::new(1.0),
            ..EditorIvars::default()
        });
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_VIEW)));
        this.setAccessibilityLabel(Some(&NSString::from_str(tr!("Glyph editor"))));
        this.setToolTip(Some(&NSString::from_str(tr!(
            "N reaches the next note, Return opens it; M chooses the next placed mark: the arrow keys move it, [ and ] turn it, - and = scale it (Shift for fine steps); Shift-Command with an arrow puts a stroke's end on a plug; Tab goes through the skeleton's points, then the outline's points (Shift-Tab back, Control-Tab leaves the drawing); Delete clears the selected outline point's correction"
        ))));
        // SAFETY: a constant string exported by AppKit, valid for the process lifetime.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        this.setAccessibilityElement(true);
        this
    }

    /// Show `glyph` of `font`, drawn at `location` on the axes of the font.
    /// Keep the selection when the handle still exists.
    pub fn set_glyph(&self, font: &Font, glyph: &Glyph, location: BTreeMap<String, f64>) {
        let handles = handles_of(glyph).unwrap_or_default();
        // A region marked on another glyph does not belong to this one.
        if self.glyph_name().as_deref() != Some(glyph.name.as_str()) {
            self.ivars().marked_region.set(None);
            // A different glyph is fitted again, to its own ink.
            self.ivars().framed.set(None);
        }
        let another = self.glyph_name().as_deref() != Some(glyph.name.as_str());
        if another {
            self.ivars().picked.set(None);
            self.ivars().notice.borrow_mut().clear();
        }
        *self.ivars().font.borrow_mut() = Some(font.clone());
        *self.ivars().glyph.borrow_mut() = Some(glyph.clone());
        *self.ivars().location.borrow_mut() = location;
        *self.ivars().dragged.borrow_mut() = None;
        // Show the neighbours as the person left them for this font.
        self.ivars().neighbours_on.set(neighbours::shown_for(font));
        *self.ivars().context.borrow_mut() = neighbours::context_for(font, glyph);
        if another && let Some(field) = self.ivars().context_field.borrow().as_ref() {
            field.setPlaceholderString(Some(&NSString::from_str(&neighbours::default_context(
                font, glyph,
            ))));
            let remembered = neighbours::remembered_context(font).unwrap_or_default();
            field.setStringValue(&NSString::from_str(&remembered));
            *self.ivars().context_followed.borrow_mut() = remembered;
        }
        *self.ivars().slant.borrow_mut() = font.metrics.slant_of(glyph);
        // The tracing image is loaded once per glyph; a missing file draws nothing.
        let image = glyph.background.as_deref().and_then(|path| {
            // SAFETY: NSImage's designated initialiser; the path string outlives the call.
            NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path))
        });
        *self.ivars().background_image.borrow_mut() = image;
        if self
            .ivars()
            .selected
            .get()
            .is_some_and(|i| i >= handles.len())
        {
            self.ivars().selected.set(None);
        }
        *self.ivars().handles.borrow_mut() = handles;
        self.rebuild_outline();
        self.rebuild_items(font, glyph);
        self.rebuild_scene();
        self.rebuild_labels();
        self.rebuild_elements();
        self.setNeedsDisplay(true);
    }

    /// Read the points of the drawn outline again, and the corrections that
    /// move them. The selected one stays selected while it exists. There
    /// are none for a baked glyph, whose handles are its outline's points,
    /// and none away from the default location, where the drawing is an
    /// interpolation that no correction is stored for.
    fn rebuild_outline(&self) {
        let read = {
            let font = self.ivars().font.borrow();
            let glyph = self.ivars().glyph.borrow();
            match (font.as_ref(), glyph.as_ref()) {
                (Some(font), Some(glyph))
                    if is_default_location(font, &self.ivars().location.borrow()) =>
                {
                    outline_overrides::outline_points(font, glyph).unwrap_or_default()
                }
                _ => OutlinePoints::default(),
            }
        };
        let stale = read.overrides.iter().filter(|s| s.stale.is_some()).count();
        *self.ivars().outline_value.borrow_mut() =
            ids::outline_points_value(read.points.len(), read.overrides.len(), stale);
        let items = ids::outline_controls(&read);
        let picked = self
            .ivars()
            .picked
            .get()
            .and_then(|i| self.ivars().outline.borrow().get(i).map(|o| o.id.clone()))
            .and_then(|id| items.iter().position(|o| o.id == id));
        self.ivars().picked.set(picked);
        *self.ivars().outline.borrow_mut() = items;
    }

    /// Whether the canvas shows the outline's points (View > Show Outline
    /// Points).
    pub fn outline_points_shown(&self) -> bool {
        !self.ivars().outline_hidden.get()
    }

    /// Whether the glyph has outline points to show: it is drawn from
    /// strokes or parts, and not baked.
    pub fn outline_points_offered(&self) -> bool {
        self.ivars()
            .glyph
            .borrow()
            .as_ref()
            .is_some_and(|g| !g.baked && !(g.strokes.is_empty() && g.components.is_empty()))
    }

    /// View > Show Outline Points: show or hide the outline's points. A
    /// selected outline point is let go when they hide.
    pub fn toggle_outline_points(&self) {
        let hidden = !self.ivars().outline_hidden.get();
        self.ivars().outline_hidden.set(hidden);
        if hidden && self.ivars().picked.get().is_some() {
            self.pick(None);
        }
        self.rebuild_elements();
        self.setNeedsDisplay(true);
    }

    /// Say `text` after the selection in the status line until the next
    /// change: what the last change did besides itself.
    pub fn set_notice(&self, text: &str) {
        *self.ivars().notice.borrow_mut() = text.to_owned();
        if let Some(delegate) = self.delegate() {
            delegate.editor_status(&self.selection_line());
        }
    }

    /// Forget the notice of the last change, as the next change starts.
    pub fn clear_notice(&self) {
        self.ivars().notice.borrow_mut().clear();
    }

    /// The status line for what is selected now, with the notice of the
    /// last change after it.
    fn selection_line(&self) -> String {
        let picked = self
            .ivars()
            .picked
            .get()
            .and_then(|i| self.ivars().outline.borrow().get(i).cloned());
        let text = match (
            picked,
            self.ivars()
                .selected
                .get()
                .and_then(|i| self.ivars().handles.borrow().get(i).cloned()),
        ) {
            (Some(item), _) => trf!("Selected {} at {}", item.name, item.value()),
            (None, Some(h)) => trf!("Selected {} at {}", self.name_of(&h), h.value()),
            (None, None) => tr!("Nothing selected. Press a point, then use the arrow keys.").into(),
        };
        let notice = self.ivars().notice.borrow();
        if notice.is_empty() {
            text
        } else {
            format!("{text} {notice}")
        }
    }

    /// Read the open notes pinned to this glyph and its placed marks again from
    /// the font. A chosen mark or a reached pin stays when it still exists.
    fn rebuild_items(&self, font: &Font, glyph: &Glyph) {
        let handles = self.ivars().handles.borrow();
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
                    let p = *self.ivars().slant.borrow() * Point::new(h.x, h.y);
                    Rect::new(p.x - 12.0, p.y - 12.0, p.x + 12.0, p.y + 12.0)
                }
                _ => continue,
            };
            pins.push(Pin {
                id: note.id,
                text: note.text.clone(),
                rect,
            });
        }
        drop(handles);
        let focus = self
            .ivars()
            .pin_focus
            .get()
            .and_then(|i| self.ivars().pins.borrow().get(i).map(|p| p.id))
            .and_then(|id| pins.iter().position(|p| p.id == id));
        self.ivars().pin_focus.set(focus);
        *self.ivars().pins.borrow_mut() = pins;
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
            .ivars()
            .chosen_mark
            .get()
            .is_some_and(|i| !placed.iter().any(|p| p.placement.index == i))
        {
            self.ivars().chosen_mark.set(None);
        }
        *self.ivars().placed.borrow_mut() = placed;
        // A reload after a queued edit rebuilt the placements. Report again
        // where the chosen mark sits, so that its status line follows the font
        // instead of keeping the value from before the edit.
        let chosen = self.ivars().chosen_mark.get();
        if chosen.is_some() {
            self.choose_mark(chosen);
        }
    }

    /// The sliders moved: draw the glyph at `location` and report whether it
    /// can be edited there.
    pub fn set_location(&self, location: BTreeMap<String, f64>) {
        *self.ivars().location.borrow_mut() = location;
        *self.ivars().dragged.borrow_mut() = None;
        self.rebuild_outline();
        self.rebuild_scene();
        self.rebuild_elements();
        self.setNeedsDisplay(true);
        match self.read_only_line() {
            Some(line) => {
                if let Some(delegate) = self.delegate() {
                    delegate.editor_status(&line);
                }
            }
            None => self.select(self.ivars().selected.get()),
        }
    }

    /// Build the scene and the accessibility value for the glyph as drawn at
    /// the current location. At the default location this is the glyph
    /// itself; elsewhere it is the same skeleton expanded with the
    /// interpolated style.
    fn rebuild_scene(&self) {
        let font = self.ivars().font.borrow();
        let glyph = self.ivars().glyph.borrow();
        let (Some(font), Some(glyph)) = (font.as_ref(), glyph.as_ref()) else {
            return;
        };
        let location = self.ivars().location.borrow();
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
        *self.ivars().value.borrow_mut() = ids::editor_value_with_refs(
            &glyph.name,
            &outline_sha(&shown),
            glyph.background.is_some(),
            glyph.foreground.is_some(),
        );
        // Fit the frame to the band and all the ink, growing it only while the
        // glyph stays open, so that an accent above the ascender stays in view.
        let framed = canvas_frame(&scene, self.ivars().framed.get());
        self.ivars().framed.set(Some(framed));
        *self.ivars().scene.borrow_mut() = Some(scene);
        drop((font, glyph, location));
        self.rebuild_plugs(None);
        self.rebuild_neighbours(None);
        self.refresh_value();
    }

    /// Draw the neighbours and plugs again from the glyph as it is, after a
    /// drag was released without a change.
    fn rebuild_context(&self) {
        self.rebuild_plugs(None);
        self.rebuild_neighbours(None);
        self.refresh_value();
    }

    /// Lay out the letters around the glyph as `glyph context` lays them out.
    /// The glyph is `shown` as a drag has it, or else the glyph as it is.
    fn rebuild_neighbours(&self, shown: Option<&Glyph>) {
        let built = self.neighbours_of(shown);
        let (scene, value) = match built {
            Some((scene, value)) => (Some(scene), value),
            None => (None, String::new()),
        };
        *self.ivars().neighbours.borrow_mut() = scene;
        *self.ivars().neighbours_value.borrow_mut() = value;
    }

    fn neighbours_of(&self, shown: Option<&Glyph>) -> Option<(Scene, String)> {
        if !self.ivars().neighbours_on.get() {
            return None;
        }
        let font = self.ivars().font.borrow();
        let font = font.as_ref()?;
        let stored = self.ivars().glyph.borrow();
        let glyph = shown.or(stored.as_ref())?;
        let context = self.ivars().context.borrow();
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
            let font = self.ivars().font.borrow();
            let stored = self.ivars().glyph.borrow();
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
        *self.ivars().plugs_value.borrow_mut() = if found.is_empty() {
            String::new()
        } else {
            ids::editor_plugged_suffix(&plugged)
        };
        *self.ivars().plugs.borrow_mut() = found;
        *self.ivars().plugged.borrow_mut() = plugged;
    }

    /// Whether the neighbours are shown now.
    pub fn neighbours_shown(&self) -> bool {
        self.ivars().neighbours_on.get()
    }

    /// Show Neighbours: show or hide the letters around the glyph, and
    /// remember the choice for the font.
    pub fn toggle_neighbours(&self) {
        let on = !self.ivars().neighbours_on.get();
        self.ivars().neighbours_on.set(on);
        let remembered = self
            .ivars()
            .font
            .borrow()
            .as_ref()
            .map(|font| neighbours::remember(font, None, Some(on)));
        if let (Some(Err(e)), Some(delegate)) = (remembered, self.delegate()) {
            delegate.editor_status(&crate::app::plain_error(
                tr!("Could not remember the neighbours"),
                &e,
            ));
        }
        self.rebuild_context();
        self.setNeedsDisplay(true);
    }

    /// The context field changed. A context with a `_` for the glyph is shown
    /// at once and remembered for the font. An empty context goes back to the
    /// default of the glyph. Anything else waits, and the status reports what
    /// is missing. This also follows a context that was set without typing:
    /// VoiceOver and other assistive tools set the value of the field through
    /// accessibility, and AppKit notifies the field's delegate only about
    /// keystrokes. Called on every tick.
    pub fn follow_context_field(&self) {
        let now = self
            .ivars()
            .context_field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string());
        if now.is_some_and(|now| now != *self.ivars().context_followed.borrow()) {
            self.context_typed();
        }
    }

    fn context_typed(&self) {
        let Some(typed) = self
            .ivars()
            .context_field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string())
        else {
            return;
        };
        *self.ivars().context_followed.borrow_mut() = typed.clone();
        let typed = typed.trim().to_owned();
        let (font, glyph) = (
            self.ivars().font.borrow().clone(),
            self.ivars().glyph.borrow().clone(),
        );
        let (Some(font), Some(glyph)) = (font, glyph) else {
            return;
        };
        if !typed.is_empty()
            && let Err(e) = neighbours::neighbours(&font, &glyph, &typed)
        {
            if let Some(delegate) = self.delegate() {
                delegate.editor_status(&crate::app::plain_error(tr!("Neighbours"), &e));
            }
            return;
        }
        if let Err(e) = neighbours::remember(&font, Some(&typed), None)
            && let Some(delegate) = self.delegate()
        {
            delegate.editor_status(&crate::app::plain_error(
                tr!("Could not remember the neighbours"),
                &e,
            ));
        }
        *self.ivars().context.borrow_mut() = if typed.is_empty() {
            neighbours::default_context(&font, &glyph)
        } else {
            typed
        };
        // A person who types a context wants to see it.
        if !self.ivars().neighbours_on.get() {
            self.toggle_neighbours();
        } else {
            self.rebuild_context();
            self.setNeedsDisplay(true);
        }
    }

    /// Shift-Command with an arrow: put the selected end on a plug, as
    /// `glyph plug` does. Up takes the high plug, down the low one, and left
    /// or right the nearer one.
    fn jump_to_plug(&self, high: Option<bool>) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some((glyph, id, delegate)) = self.selected_target() else {
            return;
        };
        let plugged = {
            let font = self.ivars().font.borrow();
            let Some(font) = font.as_ref() else {
                return;
            };
            plugs::plug_in(font, &glyph, &id, high)
        };
        match plugged {
            Ok((plug, moved)) => {
                let index = self.ivars().selected.get();
                delegate.editor_commit(&glyph.name, moved);
                self.keep_selected(index);
                delegate.editor_status(&trf!("Plugged in: {}", plug.name()));
            }
            Err(e) => {
                delegate.editor_status(&crate::app::plain_error(tr!("Could not plug in"), &e))
            }
        }
    }

    /// The accessibility value of the canvas: what it draws, tagged with the
    /// zoom while the drawing is not fitted.
    fn refresh_value(&self) {
        let band = self.ivars().scene.borrow().as_ref().map(|s| s.frame);
        let frame = match (self.ivars().framed.get(), band) {
            (Some(shown), Some(band)) => ids::editor_frame_suffix(
                [shown.x0, shown.y0, shown.x1, shown.y1],
                [band.x0, band.y0, band.x1, band.y1],
            ),
            _ => String::new(),
        };
        let value = format!(
            "{}{}{}{frame}{}",
            self.ivars().value.borrow(),
            self.ivars().neighbours_value.borrow(),
            self.ivars().plugs_value.borrow(),
            ids::editor_zoom_suffix(self.ivars().zoom.get())
        );
        let value = NSString::from_str(&value);
        // SAFETY: an NSString is a valid accessibility value; the view owns a copy.
        unsafe { self.setAccessibilityValue(Some(&value)) };
    }

    /// Magnify the drawing by `factor` about the canvas centre.
    fn zoom_by(&self, factor: f64) {
        let zoom = (self.ivars().zoom.get() * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.ivars().zoom.set(zoom);
        self.refresh_value();
        self.relayout();
    }

    /// Scroll the drawing by `(dx, dy)` points.
    fn pan_by(&self, dx: f64, dy: f64) {
        let (x, y) = self.ivars().pan.get();
        self.ivars().pan.set((x + dx, y + dy));
        self.relayout();
    }

    /// Fit the drawing to the canvas again, as it opened.
    pub fn zoom_to_fit(&self) {
        self.ivars().zoom.set(1.0);
        self.ivars().pan.set((0.0, 0.0));
        // Fit again to the ink as it is now, so that a view widened by an edit
        // that has since been undone closes in again.
        let fitted = self
            .ivars()
            .scene
            .borrow()
            .as_ref()
            .map(|scene| canvas_frame(scene, None));
        self.ivars().framed.set(fitted);
        self.refresh_value();
        self.relayout();
    }

    /// The drawing moved under the handles and labels: put them back on it.
    fn relayout(&self) {
        self.place_labels();
        self.place_elements();
        self.setNeedsDisplay(true);
    }

    /// Why a handle cannot move right now: the drawing is an interpolation,
    /// not the master that a person edits. None at the default location.
    fn read_only_line(&self) -> Option<String> {
        let font = self.ivars().font.borrow();
        let font = font.as_ref()?;
        let location = self.ivars().location.borrow();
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
                if let Some(delegate) = self.delegate() {
                    delegate.editor_status(&line);
                }
                true
            }
            None => false,
        }
    }

    /// A caption on every guide line, with the metric named as the CLI names it.
    fn rebuild_labels(&self) {
        for (label, _) in self.ivars().labels.borrow().iter() {
            label.removeFromSuperview();
        }
        let mtm = self.mtm();
        let mut labels = Vec::new();
        let guides = self
            .ivars()
            .scene
            .borrow()
            .as_ref()
            .map(|s| s.labels.clone())
            .unwrap_or_default();
        for guide in guides {
            let text = ids::guide_value(guide.name, guide.y);
            let label = NSTextField::labelWithString(&NSString::from_str(&text), mtm);
            label.setFont(Some(&NSFont::systemFontOfSize(10.0)));
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            label.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::editor_guide(
                guide.name,
            ))));
            label.setAccessibilityLabel(Some(&NSString::from_str(guide.name)));
            label.setFrame(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(140.0, 14.0),
            ));
            self.addSubview(&label);
            labels.push((label, guide.y));
        }
        *self.ivars().labels.borrow_mut() = labels;
        self.place_labels();
    }

    /// Place each label just above its line, at the left edge of the canvas.
    fn place_labels(&self) {
        let affine = self.affine();
        for (label, y) in self.ivars().labels.borrow().iter() {
            let p = affine * Point::new(0.0, *y);
            label.setFrameOrigin(NSPoint::new(4.0, p.y + 2.0));
        }
    }

    pub fn glyph_name(&self) -> Option<String> {
        self.ivars().glyph.borrow().as_ref().map(|g| g.name.clone())
    }

    /// Convert font units to canvas points: the drawing is fitted to the
    /// canvas, then magnified about the centre of the canvas and scrolled.
    fn affine(&self) -> Affine {
        let frame = self
            .ivars()
            .framed
            .get()
            .unwrap_or_else(|| Rect::new(0.0, -250.0, 500.0, 750.0));
        let bounds = self.bounds();
        let centre = kurbo::Vec2::new(bounds.size.width / 2.0, bounds.size.height / 2.0);
        let (dx, dy) = self.ivars().pan.get();
        Affine::translate(kurbo::Vec2::new(dx, dy))
            * Affine::translate(centre)
            * Affine::scale(self.ivars().zoom.get())
            * Affine::translate(-centre)
            * fit_affine(frame, bounds, PADDING)
    }

    /// The words that a person and a screen reader get for the handle `h`:
    /// the point of the stroke, the stroke by its role and its place among
    /// the strokes of that role. A point of a baked outline is named by its
    /// path.
    fn name_of(&self, h: &Handle) -> String {
        let glyph = self.ivars().glyph.borrow();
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

    /// Accessibility elements for the handles: one per point, pressable.
    fn rebuild_elements(&self) {
        let handles = self.ivars().handles.borrow();
        let mut elements = Vec::with_capacity(handles.len());
        for (i, h) in handles.iter().enumerate() {
            let element = HandleElement::new(self, i);
            // SAFETY: constant role string exported by AppKit.
            element.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
            element.setAccessibilityIdentifier(Some(&NSString::from_str(&h.id)));
            // A screen reader names the point in words; the identifier is for tests.
            element.setAccessibilityLabel(Some(&NSString::from_str(&self.name_of(h))));
            let value = NSString::from_str(&h.value());
            // SAFETY: an NSString is a valid accessibility value.
            unsafe { element.setAccessibilityValue(Some(&value)) };
            // SAFETY: the view is the element's parent for the element's lifetime.
            unsafe { element.setAccessibilityParent(Some(self)) };
            let selected = self.ivars().selected.get() == Some(i);
            element.setAccessibilitySelected(selected);
            element.setAccessibilityFocused(selected);
            elements.push(element);
        }
        drop(handles);
        let mut children: Vec<Retained<AnyObject>> = self
            .ivars()
            .labels
            .borrow()
            .iter()
            .map(|(label, _)| Retained::<AnyObject>::from(label.clone()))
            .collect();
        children.extend(
            elements
                .iter()
                .map(|e| Retained::<AnyObject>::from(e.clone())),
        );
        // The outline's points come after the skeleton's handles, in one
        // group, as Tab reaches them.
        let (group, outline_elements) = self.outline_group();
        children.extend(group.iter().map(|g| Retained::<AnyObject>::from(g.clone())));
        *self.ivars().outline_group.borrow_mut() = group;
        *self.ivars().outline_elements.borrow_mut() = outline_elements;
        let items = self.item_elements();
        children.extend(items.iter().map(|e| Retained::<AnyObject>::from(e.clone())));
        let array: Retained<NSArray<AnyObject>> = NSArray::from_retained_slice(&children);
        // SAFETY: an array of accessibility elements is what the setter expects.
        unsafe { self.setAccessibilityChildren(Some(&array)) };
        *self.ivars().elements.borrow_mut() = elements;
        *self.ivars().items.borrow_mut() = items;
        self.place_elements();
    }

    /// The group of the outline's points and its elements, one pressable
    /// element per point, handle and stale correction, in the order that
    /// Tab follows. None while the points are hidden or there are none.
    fn outline_group(
        &self,
    ) -> (
        Option<Retained<NSAccessibilityElement>>,
        Vec<Retained<OutlineElement>>,
    ) {
        let outline = self.ivars().outline.borrow();
        if self.ivars().outline_hidden.get() || outline.is_empty() {
            return (None, Vec::new());
        }
        // SAFETY: NSObject's `init` takes no arguments and returns an
        // initialised object.
        let group: Retained<NSAccessibilityElement> =
            unsafe { msg_send![NSAccessibilityElement::alloc(), init] };
        // SAFETY: constant role string exported by AppKit.
        group.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        group.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_OUTLINE_POINTS)));
        group.setAccessibilityLabel(Some(&NSString::from_str(tr!("Outline points"))));
        let value = NSString::from_str(&self.ivars().outline_value.borrow());
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { group.setAccessibilityValue(Some(&value)) };
        // SAFETY: the view is the group's parent for the group's lifetime.
        unsafe { group.setAccessibilityParent(Some(self)) };
        let picked = self.ivars().picked.get();
        let mut elements = Vec::with_capacity(outline.len());
        for (i, item) in outline.iter().enumerate() {
            let e = OutlineElement::new(self, i);
            // SAFETY: constant role string exported by AppKit.
            e.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
            e.setAccessibilityIdentifier(Some(&NSString::from_str(&item.id)));
            e.setAccessibilityLabel(Some(&NSString::from_str(&item.name)));
            let value = NSString::from_str(&item.value());
            // SAFETY: an NSString is a valid accessibility value.
            unsafe { e.setAccessibilityValue(Some(&value)) };
            // SAFETY: the group is the element's parent for the element's
            // lifetime: the view keeps both and replaces them together.
            unsafe { e.setAccessibilityParent(Some(&group)) };
            e.setAccessibilitySelected(picked == Some(i));
            e.setAccessibilityFocused(picked == Some(i));
            elements.push(e);
        }
        let children: Vec<Retained<AnyObject>> = elements
            .iter()
            .map(|e| Retained::<AnyObject>::from(e.clone()))
            .collect();
        let array: Retained<NSArray<AnyObject>> = NSArray::from_retained_slice(&children);
        // SAFETY: an array of accessibility elements is what the setter expects.
        unsafe { group.setAccessibilityChildren(Some(&array)) };
        (Some(group), elements)
    }

    /// One pressable element per note pin (named by the note) and per placed
    /// mark (named by its order), so that a screen reader reaches them all.
    fn item_elements(&self) -> Vec<Retained<ItemElement>> {
        let mut out = Vec::new();
        for pin in self.ivars().pins.borrow().iter() {
            let e = ItemElement::new(self, Item::Note(pin.id));
            // SAFETY: constant role string exported by AppKit.
            e.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
            e.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::editor_note_pin(pin.id))));
            e.setAccessibilityLabel(Some(&NSString::from_str(&ids::note_pin_label(
                pin.id, &pin.text,
            ))));
            // SAFETY: the view is the element's parent for the element's lifetime.
            unsafe { e.setAccessibilityParent(Some(self)) };
            out.push(e);
        }
        let chosen = self.ivars().chosen_mark.get();
        for (order, placed) in self.ivars().placed.borrow().iter().enumerate() {
            let p = &placed.placement;
            let e = ItemElement::new(self, Item::Mark(p.index));
            // SAFETY: constant role string exported by AppKit.
            e.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
            e.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::editor_mark(order))));
            e.setAccessibilityLabel(Some(&NSString::from_str(&p.mark)));
            let value = NSString::from_str(&ids::placement_item(
                &p.mark,
                p.x,
                p.y,
                p.scale,
                p.rotate_deg,
            ));
            // SAFETY: an NSString is a valid accessibility value.
            unsafe { e.setAccessibilityValue(Some(&value)) };
            e.setAccessibilitySelected(chosen == Some(p.index));
            // SAFETY: the view is the element's parent for the element's lifetime.
            unsafe { e.setAccessibilityParent(Some(self)) };
            out.push(e);
        }
        out
    }

    /// Place the accessibility frame of each handle on the point that it stands for.
    fn place_elements(&self) {
        let handles = self.ivars().handles.borrow();
        for (element, h) in self.ivars().elements.borrow().iter().zip(handles.iter()) {
            let p = self.shown(h.x, h.y);
            element.setAccessibilityFrameInParentSpace(NSRect::new(
                NSPoint::new(p.x - HIT_RADIUS, p.y - HIT_RADIUS),
                NSSize::new(2.0 * HIT_RADIUS, 2.0 * HIT_RADIUS),
            ));
        }
        drop(handles);
        let affine = self.affine();
        // The group covers the canvas, so its space is the canvas's own.
        if let Some(group) = self.ivars().outline_group.borrow().as_ref() {
            group.setAccessibilityFrameInParentSpace(self.bounds());
        }
        let outline = self.ivars().outline.borrow();
        for (element, item) in self
            .ivars()
            .outline_elements
            .borrow()
            .iter()
            .zip(outline.iter())
        {
            let p = affine * pt(item.at);
            element.setAccessibilityFrameInParentSpace(NSRect::new(
                NSPoint::new(p.x - OUTLINE_HIT, p.y - OUTLINE_HIT),
                NSSize::new(2.0 * OUTLINE_HIT, 2.0 * OUTLINE_HIT),
            ));
        }
        drop(outline);
        let rects: Vec<Rect> = self
            .ivars()
            .pins
            .borrow()
            .iter()
            .map(|p| p.rect)
            .chain(self.ivars().placed.borrow().iter().map(|p| p.rect))
            .collect();
        for (element, rect) in self.ivars().items.borrow().iter().zip(rects) {
            let r = affine.transform_rect_bbox(rect);
            element.setAccessibilityFrameInParentSpace(NSRect::new(
                NSPoint::new(r.x0, r.y0),
                NSSize::new(
                    r.width().max(2.0 * HIT_RADIUS),
                    r.height().max(2.0 * HIT_RADIUS),
                ),
            ));
        }
    }

    /// A screen reader or a test pressed a pin or a placed mark. A pin opens
    /// its note in Notes, and a mark is chosen.
    fn press_item(&self, item: Item) {
        match item {
            Item::Note(id) => {
                if let Some(delegate) = self.delegate() {
                    delegate.editor_open_note(id);
                }
            }
            Item::Mark(index) => self.choose_mark(Some(index)),
        }
    }

    /// The placed mark under canvas point `at`, or the smallest one when
    /// several overlap.
    fn mark_at(&self, at: NSPoint) -> Option<usize> {
        let p = self.affine().inverse() * Point::new(at.x, at.y);
        self.ivars()
            .placed
            .borrow()
            .iter()
            .filter(|m| m.rect.inflate(4.0, 4.0).contains(p))
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .map(|m| m.placement.index)
    }

    /// Choose placed mark `index` (a component index), or none, and report it.
    /// Choosing a mark releases the selected handle.
    pub fn choose_mark(&self, index: Option<usize>) {
        self.ivars().chosen_mark.set(index);
        if index.is_some() {
            self.ivars().selected.set(None);
            self.ivars().picked.set(None);
            for e in self.ivars().elements.borrow().iter() {
                e.setAccessibilitySelected(false);
                e.setAccessibilityFocused(false);
            }
            for e in self.ivars().outline_elements.borrow().iter() {
                e.setAccessibilitySelected(false);
                e.setAccessibilityFocused(false);
            }
        }
        for e in self.ivars().items.borrow().iter() {
            if let Some(Item::Mark(i)) = e.ivars().item.get() {
                e.setAccessibilitySelected(index == Some(i));
            }
        }
        let line = index.and_then(|i| {
            self.ivars()
                .placed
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
        if let (Some(line), Some(delegate)) = (line, self.delegate()) {
            delegate.editor_status(&line);
        }
        self.setNeedsDisplay(true);
    }

    /// Move the chosen mark by `(dx, dy)` font units. This is one recorded op,
    /// the same one that a move in Marks in Glyph makes.
    fn nudge_mark(&self, dx: f64, dy: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(index), Some(name), Some(delegate)) = (
            self.ivars().chosen_mark.get(),
            self.glyph_name(),
            self.delegate(),
        ) else {
            return;
        };
        // Update the copy in memory first, then hand the edit off. When the
        // edit runs in place, its refresh rebuilds this list to the same
        // value. When it is queued behind a held font, this value stays, so
        // that the status line shows the new state at once.
        if let Some(m) = self
            .ivars()
            .placed
            .borrow_mut()
            .iter_mut()
            .find(|m| m.placement.index == index)
        {
            m.placement.x += dx;
            m.placement.y += dy;
        }
        delegate.editor_nudge_mark(&name, index, (dx, dy));
        self.choose_mark(Some(index));
    }

    /// Scale the chosen mark by `scale_by` and turn it by `rotate_by` degrees
    /// about its own origin. This is one recorded op, the same one that a
    /// change of scale or turn in Marks in Glyph makes.
    fn turn_mark(&self, scale_by: f64, rotate_by: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (Some(index), Some(name), Some(delegate)) = (
            self.ivars().chosen_mark.get(),
            self.glyph_name(),
            self.delegate(),
        ) else {
            return;
        };
        // As for the nudge, update first and then hand off. A queued edit then
        // shows its new turn at once, and the refresh of an edit in place
        // rebuilds the same value.
        if let Some(m) = self
            .ivars()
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
        delegate.editor_turn_mark(&name, index, scale_by, rotate_by);
        self.choose_mark(Some(index));
    }

    /// Where the two handles of the chosen mark sit, in font units. The scale
    /// handle is on the top right corner of its frame, and the turn handle is
    /// above the middle of its top edge.
    fn turn_handles(&self) -> Option<[(TurnKind, Point); 2]> {
        let index = self.ivars().chosen_mark.get()?;
        let rise = TURN_HANDLE_RISE / self.affine().as_coeffs()[0].abs().max(1e-9);
        self.ivars()
            .placed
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

    /// The handle of the chosen mark under canvas point `at`, if any.
    fn turn_handle_at(&self, at: NSPoint) -> Option<TurnKind> {
        let affine = self.affine();
        self.turn_handles()?
            .into_iter()
            .find(|(_, p)| {
                let shown = affine * *p;
                (shown.x - at.x).hypot(shown.y - at.y) <= HIT_RADIUS
            })
            .map(|(kind, _)| kind)
    }

    /// How a handle drag that has reached `at` changes the chosen mark. The
    /// corner handle scales it by how far the pointer has moved from the
    /// origin of the mark. The upper handle turns it by the angle swept.
    fn turned(&self, mut turn: MarkTurn, at: NSPoint) -> MarkTurn {
        let Some(index) = self.ivars().chosen_mark.get() else {
            return turn;
        };
        let origin = self
            .ivars()
            .placed
            .borrow()
            .iter()
            .find(|m| m.placement.index == index)
            .map(|m| Point::new(m.placement.x, m.placement.y));
        let Some(origin) = origin else {
            return turn;
        };
        let inverse = self.affine().inverse();
        let from = inverse * Point::new(turn.from.x, turn.from.y) - origin;
        let to = inverse * Point::new(at.x, at.y) - origin;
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
        let pins = self.ivars().pins.borrow();
        if pins.is_empty() {
            return;
        }
        let next = self
            .ivars()
            .pin_focus
            .get()
            .map_or(0, |i| (i + 1) % pins.len());
        self.ivars().pin_focus.set(Some(next));
        let line = ids::note_pin_label(pins[next].id, &pins[next].text);
        drop(pins);
        if let Some(delegate) = self.delegate() {
            delegate.editor_status(&line);
        }
        self.setNeedsDisplay(true);
    }

    /// M: choose the next placed mark.
    fn next_mark(&self) {
        let order: Vec<usize> = self
            .ivars()
            .placed
            .borrow()
            .iter()
            .map(|m| m.placement.index)
            .collect();
        if order.is_empty() {
            return;
        }
        let at = self
            .ivars()
            .chosen_mark
            .get()
            .and_then(|i| order.iter().position(|&o| o == i));
        let next = at.map_or(0, |a| (a + 1) % order.len());
        self.choose_mark(Some(order[next]));
    }

    /// The id of the stroke that the selected handle belongs to, if a skeleton
    /// handle is selected (an outline handle of a baked glyph names none).
    pub fn selected_stroke(&self) -> Option<String> {
        let index = self.ivars().selected.get()?;
        let handles = self.ivars().handles.borrow();
        let handle = handles.get(index)?;
        let glyph = self.ivars().glyph.borrow();
        let glyph = glyph.as_ref()?;
        if glyph.baked {
            return None;
        }
        glyph.strokes.get(handle.path).map(|s| s.id.clone())
    }

    /// Select the first handle of the stroke called `id`, if the glyph has
    /// it, so that a stroke just added can be dragged at once.
    pub fn select_stroke(&self, id: &str) {
        let index = {
            let glyph = self.ivars().glyph.borrow();
            let Some(glyph) = glyph.as_ref() else {
                return;
            };
            let Some(path) = glyph.strokes.iter().position(|s| s.id == id) else {
                return;
            };
            let handles = self.ivars().handles.borrow();
            handles.iter().position(|h| h.path == path && h.on_curve)
        };
        if index.is_some() {
            self.select(index);
        }
    }

    /// Make the window of the canvas key and the canvas its first responder,
    /// as a click on it does. The window does not take the front from another
    /// app: it is the window that gets the keyboard once this app is in front.
    fn take_keyboard(&self) {
        if let Some(window) = self.window() {
            crate::app::give_keyboard(&window);
            window.makeFirstResponder(Some(self));
        }
    }

    /// Select handle `index` (or nothing) and report it. The notice of the
    /// last change goes, because the person has moved on.
    pub fn select(&self, index: Option<usize>) {
        self.clear_notice();
        self.keep_selected(index);
    }

    /// Select handle `index` again after a change that it made, and keep
    /// what the change said in the status line.
    fn keep_selected(&self, index: Option<usize>) {
        self.ivars().selected.set(index);
        if index.is_some() {
            self.ivars().picked.set(None);
            self.let_go_of_mark();
        }
        self.show_selection();
    }

    /// Select control `index` of the outline (or nothing) and report it.
    pub fn pick(&self, index: Option<usize>) {
        self.clear_notice();
        self.ivars().picked.set(index);
        if index.is_some() {
            self.ivars().selected.set(None);
            self.let_go_of_mark();
        }
        self.show_selection();
    }

    /// A handle, an outline point and a placed mark are never chosen at once.
    fn let_go_of_mark(&self) {
        if self.ivars().chosen_mark.take().is_some() {
            for e in self.ivars().items.borrow().iter() {
                e.setAccessibilitySelected(false);
            }
        }
    }

    /// Mark the selected handle or outline point as selected and focused for
    /// a screen reader, which then reads it, and report it in the status line.
    fn show_selection(&self) {
        let (selected, picked) = (self.ivars().selected.get(), self.ivars().picked.get());
        for (i, e) in self.ivars().elements.borrow().iter().enumerate() {
            e.setAccessibilitySelected(selected == Some(i));
            e.setAccessibilityFocused(selected == Some(i));
        }
        for (i, e) in self.ivars().outline_elements.borrow().iter().enumerate() {
            e.setAccessibilitySelected(picked == Some(i));
            e.setAccessibilityFocused(picked == Some(i));
        }
        if let Some(focused) = self.focused_element() {
            // SAFETY: the element is a live accessibility element, and the
            // notification is a constant string exported by AppKit.
            unsafe {
                NSAccessibilityPostNotification(
                    &focused,
                    NSAccessibilityFocusedUIElementChangedNotification,
                )
            };
        }
        if let Some(delegate) = self.delegate() {
            delegate.editor_status(&self.selection_line());
        }
        self.setNeedsDisplay(true);
    }

    /// The element of the selected handle or outline point, if one is selected.
    fn focused_element(&self) -> Option<Retained<AnyObject>> {
        if let Some(i) = self.ivars().picked.get() {
            return self
                .ivars()
                .outline_elements
                .borrow()
                .get(i)
                .map(|e| Retained::<AnyObject>::from(e.clone()));
        }
        let i = self.ivars().selected.get()?;
        self.ivars()
            .elements
            .borrow()
            .get(i)
            .map(|e| Retained::<AnyObject>::from(e.clone()))
    }

    /// Tab and Shift-Tab: the next or the previous point on the canvas. The
    /// skeleton's handles come first, stroke by stroke, then the outline's
    /// points while they show, in the order of [`ids::outline_controls`]. The order
    /// wraps around.
    fn step_focus(&self, forward: bool) {
        let handles = self.ivars().handles.borrow().len();
        let outline = if self.ivars().outline_hidden.get() {
            0
        } else {
            self.ivars().outline.borrow().len()
        };
        let total = handles + outline;
        if total == 0 {
            return;
        }
        let at = match (self.ivars().picked.get(), self.ivars().selected.get()) {
            (Some(i), _) => Some(handles + i),
            (None, Some(i)) => Some(i),
            (None, None) => None,
        };
        let next = match (at, forward) {
            (Some(at), true) => (at + 1) % total,
            (Some(at), false) => (at + total - 1) % total,
            (None, true) => 0,
            (None, false) => total - 1,
        };
        if next < handles {
            self.select(Some(next));
        } else {
            self.pick(Some(next - handles));
        }
    }

    /// The outline control under canvas point `at`, the nearest when several
    /// lie there, and a point before a handle that lies on it.
    fn outline_hit(&self, at: NSPoint) -> Option<usize> {
        if self.ivars().outline_hidden.get() {
            return None;
        }
        let affine = self.affine();
        let mut best: Option<(usize, f64, bool)> = None;
        for (i, item) in self.ivars().outline.borrow().iter().enumerate() {
            let p = affine * pt(item.at);
            let d = (p.x - at.x).hypot(p.y - at.y);
            let handle = matches!(item.kind, OutlineControlKind::Handle(_));
            let nearer = best.is_none_or(|(_, b, b_handle)| {
                d + 0.5 < b || ((d - b).abs() <= 0.5 && b_handle && !handle)
            });
            if d <= OUTLINE_HIT && nearer {
                best = Some((i, d, handle));
            }
        }
        best.map(|(i, _, _)| i)
    }

    /// The corrections at the selected outline control, if one is selected.
    fn picked_corrections(&self) -> Option<Vec<u32>> {
        let i = self.ivars().picked.get()?;
        self.ivars()
            .outline
            .borrow()
            .get(i)
            .map(|o| o.corrections.clone())
    }

    /// A press on an outline control starts a drag of it. The font crate reads
    /// the drawing once, here; each move of the pointer then draws the glyph
    /// with the move in place.
    fn start_outline_drag(&self, index: usize, at: NSPoint) {
        if self.read_only_line().is_some() {
            return;
        }
        let Some(item) = self.ivars().outline.borrow().get(index).cloned() else {
            return;
        };
        if item.kind == OutlineControlKind::Stale {
            return;
        }
        let drag = {
            let font = self.ivars().font.borrow();
            let glyph = self.ivars().glyph.borrow();
            let (Some(font), Some(glyph)) = (font.as_ref(), glyph.as_ref()) else {
                return;
            };
            Drag::start(
                font,
                glyph,
                &At::Point(item.point[0], item.point[1]),
                item.handle(),
            )
        };
        match drag {
            Ok(drag) => *self.ivars().outline_drag.borrow_mut() = Some((index, at, drag)),
            Err(e) => {
                if let Some(delegate) = self.delegate() {
                    delegate.editor_status(&crate::app::plain_error(
                        tr!("Could not move the point"),
                        &e,
                    ));
                }
            }
        }
    }

    /// The pointer moved during a drag of an outline control: draw the glyph
    /// with the move in place, without storing it.
    fn drag_outline(&self, at: NSPoint) {
        let drawn = {
            let held = self.ivars().outline_drag.borrow();
            let Some((index, from, drag)) = held.as_ref() else {
                return;
            };
            let (dx, dy) = self.font_delta(*from, at);
            let (dx, dy) = (dx.round(), dy.round());
            let font = self.ivars().font.borrow();
            let glyph = self.ivars().glyph.borrow();
            let (Some(font), Some(glyph)) = (font.as_ref(), glyph.as_ref()) else {
                return;
            };
            let item_at = self
                .ivars()
                .outline
                .borrow()
                .get(*index)
                .map(|o| pt(o.at) + kurbo::Vec2::new(dx, dy));
            drag.drawn(font, glyph, [dx, dy]).ok().zip(item_at)
        };
        *self.ivars().dragged_outline.borrow_mut() = drawn;
        self.setNeedsDisplay(true);
    }

    /// Store a move of outline control `index` by `(dx, dy)` font units, as one
    /// change that `glyph override add` would make. The release of a drag
    /// and each arrow key make one.
    fn commit_outline_move(&self, index: usize, dx: f64, dy: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some(item) = self.ivars().outline.borrow().get(index).cloned() else {
            return;
        };
        let (Some(name), Some(delegate)) = (self.glyph_name(), self.delegate()) else {
            return;
        };
        if item.kind == OutlineControlKind::Stale {
            delegate.editor_status(&item.name);
            return;
        }
        delegate.editor_move_outline_point(
            &name,
            At::Point(item.point[0], item.point[1]),
            item.handle(),
            [dx, dy],
        );
        // The change has redrawn the canvas, and the control keeps its place in
        // the selection, so the status line reads where it stands now.
        self.show_selection();
    }

    /// Delete: clear the corrections at the selected outline control, as
    /// `glyph override clear --id` does, in one change.
    fn clear_picked(&self) {
        let (Some(corrections), Some(name), Some(delegate)) = (
            self.picked_corrections(),
            self.glyph_name(),
            self.delegate(),
        ) else {
            return;
        };
        if self.refuse_if_read_only() {
            return;
        }
        if corrections.is_empty() {
            delegate.editor_status(tr!("This point has no correction to clear."));
            return;
        }
        delegate.editor_clear_corrections(&name, Some(corrections.clone()));
        self.show_selection();
        if self.ivars().notice.borrow().is_empty()
            && let Some(delegate) = self.delegate()
        {
            delegate.editor_status(&ids::corrections_cleared_line(&corrections));
        }
    }

    fn delegate(&self) -> Option<Retained<Delegate>> {
        self.ivars().delegate.borrow().as_ref().and_then(Weak::load)
    }

    fn hit_test(&self, at: NSPoint) -> Option<usize> {
        let handles = self.ivars().handles.borrow();
        let mut best: Option<(usize, f64)> = None;
        for (i, h) in handles.iter().enumerate() {
            let p = self.shown(h.x, h.y);
            let d = ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt();
            if d <= HIT_RADIUS && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The rectangle between two canvas points, in font units.
    fn font_rect(&self, a: NSPoint, b: NSPoint) -> Rect {
        let back = self.affine().inverse();
        let p = back * Point::new(a.x, a.y);
        let q = back * Point::new(b.x, b.y);
        Rect::from_points(p, q)
    }

    /// Keep `region` (font units) as the region that a new note may be about,
    /// and report it. A region too small to mean anything clears the mark.
    fn mark_region(&self, region: Option<Rect>) {
        let region = region.filter(|r| r.width() >= 2.0 && r.height() >= 2.0);
        self.ivars().marked_region.set(region);
        self.setNeedsDisplay(true);
        if let (Some(r), Some(name), Some(delegate)) = (region, self.glyph_name(), self.delegate())
        {
            delegate.editor_status(&ids::region_marked_line(&ids::note_target_region(
                r.x0,
                r.y0,
                r.width(),
                r.height(),
                &name,
            )));
            delegate.editor_region_marked();
        }
    }

    /// Mark `region` (font units) for a note without a pointer: the region
    /// that was typed in the Notes sheet.
    pub fn set_marked_region(&self, region: Rect) {
        self.mark_region(Some(region));
    }

    /// The region last marked with a shift-drag, in font units.
    pub fn marked_region(&self) -> Option<Rect> {
        self.ivars().marked_region.get()
    }

    /// The id of the selected handle, if one is selected.
    pub fn selected_handle(&self) -> Option<String> {
        let index = self.ivars().selected.get()?;
        self.ivars()
            .handles
            .borrow()
            .get(index)
            .map(|h| h.id.clone())
    }

    fn font_delta(&self, from: NSPoint, to: NSPoint) -> (f64, f64) {
        let scale = self.affine().as_coeffs()[0].max(1e-9);
        ((to.x - from.x) / scale, (to.y - from.y) / scale)
    }

    /// Where a skeleton point is shown: slanted by the slant of the font, then fitted.
    fn shown(&self, x: f64, y: f64) -> Point {
        self.affine() * (*self.ivars().slant.borrow() * Point::new(x, y))
    }

    /// A move seen on the slanted drawing, converted for the upright skeleton.
    fn unleaned(&self, dx: f64, dy: f64) -> (f64, f64) {
        let shear = self.ivars().slant.borrow().as_coeffs()[2];
        (dx - shear * dy, dy)
    }

    /// The arrow keys move the selection: 1 unit, 10 with Shift, 100 with
    /// Command. With Option, an on-curve point leaves its controls behind.
    /// Command with =, - and 0 zooms in, out and to fit. Command with [ and ]
    /// opens the previous and the next glyph.
    fn handle_key(&self, event: &NSEvent) -> bool {
        // Any other key stores the arrows' move first, so the changes keep
        // the order in which the person made them.
        if !(123..=126).contains(&event.keyCode()) {
            self.store_key_move();
        }
        let flags = event.modifierFlags();
        // Shift-Command with an arrow puts the selected end onto a plug.
        if flags.contains(NSEventModifierFlags::Command)
            && flags.contains(NSEventModifierFlags::Shift)
        {
            let high = match event.keyCode() {
                126 => Some(Some(true)),
                125 => Some(Some(false)),
                123 | 124 => Some(None),
                _ => None,
            };
            if let Some(high) = high {
                self.jump_to_plug(high);
                return true;
            }
        }
        if flags.contains(NSEventModifierFlags::Command) {
            match event.keyCode() {
                24 => {
                    self.zoom_by(ZOOM_STEP);
                    return true;
                }
                27 => {
                    self.zoom_by(1.0 / ZOOM_STEP);
                    return true;
                }
                29 => {
                    self.zoom_to_fit();
                    return true;
                }
                33 | 30 => {
                    if let Some(delegate) = self.delegate() {
                        delegate.editor_step_glyph(if event.keyCode() == 33 { -1 } else { 1 });
                    }
                    return true;
                }
                _ => {}
            }
        }
        let step = if flags.contains(NSEventModifierFlags::Command) {
            100.0
        } else if flags.contains(NSEventModifierFlags::Shift) {
            10.0
        } else {
            1.0
        };
        let (dx, dy) = match event.keyCode() {
            123 => (-step, 0.0),
            124 => (step, 0.0),
            125 => (0.0, -step),
            126 => (0.0, step),
            48 if flags.contains(NSEventModifierFlags::Control) => {
                // Control-Tab leaves the canvas for the next control, as on
                // every Mac view that takes Tab for itself.
                if let Some(window) = self.window() {
                    if flags.contains(NSEventModifierFlags::Shift) {
                        window.selectPreviousKeyView(Some(self));
                    } else {
                        window.selectNextKeyView(Some(self));
                    }
                }
                return true;
            }
            48 => {
                // Tab: the next point, Shift-Tab the previous one.
                self.step_focus(!flags.contains(NSEventModifierFlags::Shift));
                return true;
            }
            51 | 117 if self.ivars().picked.get().is_some() => {
                // Delete: clear the corrections at the selected outline point.
                self.clear_picked();
                return true;
            }
            53 if self.ivars().picked.get().is_some() => {
                // Escape: let go of the selected outline point.
                self.pick(None);
                return true;
            }
            33 | 30 | 27 | 24
                if self.ivars().chosen_mark.get().is_some()
                    && !flags.contains(NSEventModifierFlags::Command) =>
            {
                // [ and ] turn the chosen mark, and - and = scale it. Shift
                // takes fine steps (1 degree, 1 %) instead of 5.
                let fine = flags.contains(NSEventModifierFlags::Shift);
                let (degrees, factor) = if fine { (1.0, 1.01) } else { (5.0, 1.05) };
                let (scale_by, rotate_by) = match event.keyCode() {
                    33 => (1.0, degrees),
                    30 => (1.0, -degrees),
                    27 => (1.0 / factor, 0.0),
                    _ => (factor, 0.0),
                };
                self.turn_mark(scale_by, rotate_by);
                return true;
            }
            8 if self.ivars().chosen_mark.get().is_none() => {
                // C: curve the segment ending at the selected handle.
                self.curve_segment(true);
                return true;
            }
            45 => {
                // N: the next open note pinned to this glyph.
                self.next_pin();
                return true;
            }
            46 => {
                // M: the next placed mark.
                self.next_mark();
                return true;
            }
            36 | 76 if self.ivars().pin_focus.get().is_some() => {
                // Return: open the note N reached.
                let id = self
                    .ivars()
                    .pin_focus
                    .get()
                    .and_then(|i| self.ivars().pins.borrow().get(i).map(|p| p.id));
                if let (Some(id), Some(delegate)) = (id, self.delegate()) {
                    delegate.editor_open_note(id);
                }
                return true;
            }
            53 if self.ivars().pin_focus.get().is_some()
                || self.ivars().chosen_mark.get().is_some() =>
            {
                // Escape: let go of the chosen mark and the reached note.
                self.ivars().pin_focus.set(None);
                self.choose_mark(None);
                return true;
            }
            37 => {
                // L: straighten that segment back into a line.
                self.curve_segment(false);
                return true;
            }
            _ => return false,
        };
        let target = if self.ivars().chosen_mark.get().is_some() {
            KeyTarget::Mark
        } else if let Some(index) = self.ivars().picked.get() {
            KeyTarget::Outline(index)
        } else if let Some(index) = self.ivars().selected.get() {
            KeyTarget::Handle(index, alone(event))
        } else {
            return true;
        };
        self.key_nudge(target, dx, dy);
        true
    }

    /// An arrow key: show the move at once and add it to the move that the
    /// key makes until it is let go. A held key repeats about thirty times
    /// a second, and each press was a change of its own, so Undo took them
    /// back one by one (item 225).
    fn key_nudge(&self, target: KeyTarget, dx: f64, dy: f64) {
        if self.refuse_if_read_only() {
            return;
        }
        let (dx, dy) = match self.ivars().key_move.get() {
            Some(m) if m.target == target => (m.dx + dx, m.dy + dy),
            Some(_) => {
                self.store_key_move();
                (dx, dy)
            }
            None => (dx, dy),
        };
        self.ivars().key_move.set(Some(KeyMove { target, dx, dy }));
        match target {
            KeyTarget::Handle(index, alone) => self.preview_move(index, dx, dy, alone),
            KeyTarget::Mark => {
                self.ivars().mark_offset.set((dx, dy));
                self.setNeedsDisplay(true);
            }
            KeyTarget::Outline(index) => {
                // The outline's drag measures from where it started: here
                // the origin, and the move in the view's points.
                let origin = NSPoint::new(0.0, 0.0);
                let started = self
                    .ivars()
                    .outline_drag
                    .borrow()
                    .as_ref()
                    .is_some_and(|(i, _, _)| *i == index);
                if !started {
                    self.start_outline_drag(index, origin);
                }
                let scale = self.affine().as_coeffs()[0].max(1e-9);
                self.drag_outline(NSPoint::new(dx * scale, dy * scale));
            }
        }
    }

    /// Store the arrow keys' move as one change: the change that a drag of
    /// the same distance, or the CLI given the whole distance, makes.
    fn store_key_move(&self) {
        let Some(m) = self.ivars().key_move.take() else {
            return;
        };
        match m.target {
            KeyTarget::Handle(index, alone) => {
                *self.ivars().dragged.borrow_mut() = None;
                self.commit_move(index, m.dx, m.dy, alone, false);
            }
            KeyTarget::Mark => {
                self.ivars().mark_offset.set((0.0, 0.0));
                self.nudge_mark(m.dx, m.dy);
            }
            KeyTarget::Outline(index) => {
                self.ivars().outline_drag.borrow_mut().take();
                *self.ivars().dragged_outline.borrow_mut() = None;
                self.commit_outline_move(index, m.dx, m.dy);
            }
        }
    }

    /// Show the moved handle without committing it (a drag in progress).
    fn preview_move(&self, index: usize, dx: f64, dy: f64, alone: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let (dx, dy) = self.unleaned(dx, dy);
        let Some(original) = self.ivars().glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self
            .ivars()
            .handles
            .borrow()
            .get(index)
            .map(|h| h.id.clone())
        else {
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
        *self.ivars().dragged.borrow_mut() = Some(shown);
        self.refresh_value();
        self.setNeedsDisplay(true);
    }

    /// Put a move of an end near a plug on that plug. Within a few points on
    /// screen the end snaps to the plug, and its control turns to the angle of
    /// the plug. Any other move stays as it is.
    fn snapped(&self, original: &Glyph, id: &str, moved: Moved) -> Moved {
        let Moved::Strokes(strokes) = &moved else {
            return moved;
        };
        if self.ivars().plugs.borrow().is_empty() {
            return moved;
        }
        let mut shown = original.clone();
        shown.strokes = strokes.clone();
        let reach = SNAP_REACH / self.affine().as_coeffs()[0].max(1e-9);
        let font = self.ivars().font.borrow();
        match font
            .as_ref()
            .and_then(|font| plugs::snap(font, &shown, id, reach))
        {
            Some((_, snapped)) => snapped,
            None => moved,
        }
    }

    /// Move a handle for good, with the same op that `glyph set-skeleton` makes.
    fn commit_move(&self, index: usize, dx: f64, dy: f64, alone: bool, snap: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let (dx, dy) = self.unleaned(dx, dy);
        let Some(glyph) = self.ivars().glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self
            .ivars()
            .handles
            .borrow()
            .get(index)
            .map(|h| h.id.clone())
        else {
            return;
        };
        let Some(delegate) = self.delegate() else {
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
                delegate.editor_commit(&glyph.name, moved);
                self.keep_selected(Some(index));
            }
            Err(e) => delegate.editor_status(&crate::app::plain_error(tr!("Could not move"), &e)),
        }
    }

    /// Curve (or straighten) the segment ending at the selected handle.
    fn curve_segment(&self, curve: bool) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some(index) = self.ivars().selected.get() else {
            return;
        };
        let Some(glyph) = self.ivars().glyph.borrow().clone() else {
            return;
        };
        let Some(id) = self
            .ivars()
            .handles
            .borrow()
            .get(index)
            .map(|h| h.id.clone())
        else {
            return;
        };
        let Some(delegate) = self.delegate() else {
            return;
        };
        match set_segment_curve(&glyph, &id, curve) {
            Ok(moved) => {
                delegate.editor_commit(&glyph.name, moved);
                self.keep_selected(Some(index));
            }
            Err(e) => delegate.editor_status(&crate::app::plain_error(tr!("Could not curve"), &e)),
        }
    }

    /// The id of the selected handle, with the glyph and delegate that an edit
    /// needs. When nothing is selected, the status reports what to do.
    fn selected_target(&self) -> Option<(Glyph, String, Retained<Delegate>)> {
        let delegate = self.delegate()?;
        let Some(index) = self.ivars().selected.get() else {
            delegate.editor_status(tr!("Press a point first."));
            return None;
        };
        let glyph = self.ivars().glyph.borrow().clone()?;
        let id = self.ivars().handles.borrow().get(index)?.id.clone();
        Some((glyph, id, delegate))
    }

    /// Add Point: split the segment that ends at the selected point at its
    /// middle and select the new point, as `glyph add-point` does in the CLI.
    pub fn add_point(&self) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some((glyph, id, delegate)) = self.selected_target() else {
            return;
        };
        match add_point(&glyph, &id) {
            Ok((moved, new)) => {
                delegate.editor_commit(&glyph.name, moved);
                let index = self
                    .ivars()
                    .handles
                    .borrow()
                    .iter()
                    .position(|h| h.id == new.id);
                self.keep_selected(index);
            }
            Err(e) => {
                delegate.editor_status(&crate::app::plain_error(tr!("Could not add a point"), &e));
            }
        }
    }

    /// Delete Point: remove the selected point and join its neighbours by a
    /// line, as `glyph delete-point` does in the CLI.
    pub fn delete_point(&self) {
        if self.refuse_if_read_only() {
            return;
        }
        let Some((glyph, id, delegate)) = self.selected_target() else {
            return;
        };
        match delete_point(&glyph, &id) {
            Ok(moved) => {
                self.select(None);
                delegate.editor_commit(&glyph.name, moved);
                delegate.editor_status(&trf!("Deleted {}.", id));
            }
            Err(e) => {
                delegate.editor_status(&crate::app::plain_error(
                    tr!("Could not delete the point"),
                    &e,
                ));
            }
        }
    }

    fn draw(&self) {
        let Some(gc) = NSGraphicsContext::currentContext() else {
            return;
        };
        let ctx = gc.CGContext();
        let affine = self.affine();
        // The tracing image is drawn behind everything, fitted to the frame of
        // the glyph (ascender to descender, left to advance).
        if let Some(image) = self.ivars().background_image.borrow().as_ref() {
            let frame = self
                .ivars()
                .scene
                .borrow()
                .as_ref()
                .map(|s| s.frame)
                .unwrap_or_else(|| Rect::new(0.0, -250.0, 500.0, 750.0));
            let scale = affine.as_coeffs()[0];
            let p = affine * Point::new(frame.x0, frame.y0);
            image.drawInRect(NSRect::new(
                NSPoint::new(p.x, p.y),
                NSSize::new(frame.width() * scale, frame.height() * scale),
            ));
        }
        // The letters around the glyph are drawn lighter, under it.
        if let Some(scene) = self.ivars().neighbours.borrow().as_ref() {
            draw_scene_with(&ctx, scene, affine);
        }
        if let Some(scene) = self.ivars().scene.borrow().as_ref() {
            draw_scene_with(&ctx, scene, affine);
        }
        self.draw_plugs(&ctx);
        // Handles come from the dragged glyph if a drag is in progress.
        let handles = match self.ivars().dragged.borrow().as_ref() {
            Some(dragged) => handles_of(dragged).unwrap_or_default(),
            None => self.ivars().handles.borrow().clone(),
        };
        if let Some(dragged) = self.ivars().dragged.borrow().as_ref() {
            for s in &dragged.strokes {
                if let Ok(path) = s.skeleton.to_bezpath() {
                    let cg = crate::cell::to_cgpath(&(affine * path));
                    let color = NSColor::controlAccentColor().CGColor();
                    CGContext::save_g_state(Some(&ctx));
                    CGContext::set_stroke_color_with_color(Some(&ctx), Some(&color));
                    CGContext::set_line_width(Some(&ctx), 1.0);
                    CGContext::add_path(Some(&ctx), Some(&cg));
                    CGContext::stroke_path(Some(&ctx));
                    CGContext::restore_g_state(Some(&ctx));
                }
            }
        }
        self.draw_notes(&ctx, affine, &handles);
        self.draw_marks(&ctx, affine);
        self.draw_outline_points(&ctx, affine);
        let selected = self.ivars().selected.get();
        for (i, h) in handles.iter().enumerate() {
            let p = self.shown(h.x, h.y);
            let r = if selected == Some(i) {
                HANDLE_RADIUS + 2.0
            } else {
                HANDLE_RADIUS
            };
            let color = if selected == Some(i) {
                NSColor::systemOrangeColor()
            } else if h.on_curve {
                NSColor::controlAccentColor()
            } else {
                NSColor::secondaryLabelColor()
            };
            CGContext::save_g_state(Some(&ctx));
            CGContext::set_fill_color_with_color(Some(&ctx), Some(&color.CGColor()));
            CGContext::fill_ellipse_in_rect(
                Some(&ctx),
                objc2_core_foundation::CGRect {
                    origin: objc2_core_foundation::CGPoint {
                        x: p.x - r,
                        y: p.y - r,
                    },
                    size: objc2_core_foundation::CGSize {
                        width: 2.0 * r,
                        height: 2.0 * r,
                    },
                },
            );
            CGContext::restore_g_state(Some(&ctx));
        }
    }
}

impl EditorView {
    /// The points of the drawn outline, under the skeleton's handles: a
    /// small square for each on-curve point, a small ring for each handle on
    /// a line to its point, and a triangle for each stale correction. A
    /// point or handle that a correction moves is filled; the selected one
    /// is larger and orange. During a drag the outline as dragged is drawn
    /// in the accent colour, and the dragged control where it would land.
    fn draw_outline_points(&self, ctx: &CGContext, affine: Affine) {
        if self.ivars().outline_hidden.get() {
            return;
        }
        let outline = self.ivars().outline.borrow();
        if outline.is_empty() {
            return;
        }
        let dragged = self.ivars().dragged_outline.borrow();
        let dragging = self
            .ivars()
            .outline_drag
            .borrow()
            .as_ref()
            .map(|(i, _, _)| *i);
        if let Some((contours, _)) = dragged.as_ref() {
            CGContext::save_g_state(Some(ctx));
            let accent = NSColor::controlAccentColor().CGColor();
            CGContext::set_stroke_color_with_color(Some(ctx), Some(&accent));
            CGContext::set_line_width(Some(ctx), 1.0);
            for c in contours {
                if let Ok(path) = c.path.to_bezpath() {
                    CGContext::add_path(Some(ctx), Some(&crate::cell::to_cgpath(&(affine * path))));
                }
            }
            CGContext::stroke_path(Some(ctx));
            CGContext::restore_g_state(Some(ctx));
        }
        let rect = |p: Point, r: f64| objc2_core_foundation::CGRect {
            origin: objc2_core_foundation::CGPoint {
                x: p.x - r,
                y: p.y - r,
            },
            size: objc2_core_foundation::CGSize {
                width: 2.0 * r,
                height: 2.0 * r,
            },
        };
        let picked = self.ivars().picked.get();
        let ink = NSColor::labelColor().CGColor();
        let paper = NSColor::textBackgroundColor().CGColor();
        let moved = NSColor::systemPurpleColor().CGColor();
        let chosen = NSColor::systemOrangeColor().CGColor();
        let quiet = NSColor::secondaryLabelColor().CGColor();
        // The lines from each handle to its point come first, under the points.
        CGContext::save_g_state(Some(ctx));
        CGContext::set_stroke_color_with_color(Some(ctx), Some(&quiet));
        CGContext::set_line_width(Some(ctx), 0.75);
        for item in outline.iter() {
            if let OutlineControlKind::Handle(_) = item.kind {
                let (a, b) = (affine * pt(item.at), affine * pt(item.point));
                let mut line = kurbo::BezPath::new();
                line.move_to(a);
                line.line_to(b);
                CGContext::add_path(Some(ctx), Some(&crate::cell::to_cgpath(&line)));
            }
        }
        CGContext::stroke_path(Some(ctx));
        CGContext::restore_g_state(Some(ctx));
        for (i, item) in outline.iter().enumerate() {
            let at = match dragged.as_ref() {
                Some((_, to)) if dragging == Some(i) => affine * *to,
                _ => affine * pt(item.at),
            };
            let selected = picked == Some(i);
            let grow = if selected { 1.5 } else { 0.0 };
            let fill = if selected {
                &chosen
            } else if item.corrections.is_empty() {
                &paper
            } else {
                &moved
            };
            CGContext::save_g_state(Some(ctx));
            CGContext::set_fill_color_with_color(Some(ctx), Some(fill));
            CGContext::set_stroke_color_with_color(Some(ctx), Some(&ink));
            CGContext::set_line_width(Some(ctx), 1.0);
            match item.kind {
                OutlineControlKind::Point => {
                    let r = rect(at, OUTLINE_POINT + grow);
                    CGContext::fill_rect(Some(ctx), r);
                    CGContext::stroke_rect(Some(ctx), r);
                }
                OutlineControlKind::Handle(_) => {
                    let r = rect(at, OUTLINE_HANDLE + grow);
                    CGContext::fill_ellipse_in_rect(Some(ctx), r);
                    CGContext::stroke_ellipse_in_rect(Some(ctx), r);
                }
                OutlineControlKind::Stale => {
                    // A warning triangle, point up.
                    let r = 6.0 + grow;
                    let mut tri = kurbo::BezPath::new();
                    tri.move_to((at.x, at.y + r));
                    tri.line_to((at.x - r, at.y - r * 0.8));
                    tri.line_to((at.x + r, at.y - r * 0.8));
                    tri.close_path();
                    let warning = NSColor::systemYellowColor().CGColor();
                    let cg = crate::cell::to_cgpath(&tri);
                    CGContext::set_fill_color_with_color(
                        Some(ctx),
                        Some(if selected { &chosen } else { &warning }),
                    );
                    CGContext::add_path(Some(ctx), Some(&cg));
                    CGContext::fill_path(Some(ctx));
                    CGContext::add_path(Some(ctx), Some(&cg));
                    CGContext::stroke_path(Some(ctx));
                }
            }
            CGContext::restore_g_state(Some(ctx));
        }
    }

    /// The join interface in a joined font. At each edge it draws a short
    /// guide at the low and the high height, and a ray along the angle at
    /// which the join crosses there. A plug that an end sits on ("plugged
    /// in") is ringed.
    fn draw_plugs(&self, ctx: &CGContext) {
        let plugs = self.ivars().plugs.borrow();
        if plugs.is_empty() {
            return;
        }
        let upm = self
            .ivars()
            .font
            .borrow()
            .as_ref()
            .map_or(1000.0, |f| f64::from(f.metrics.upm));
        let plugged = self.ivars().plugged.borrow();
        let line = |from: Point, to: Point, color: &NSColor, width: f64| {
            let mut path = kurbo::BezPath::new();
            path.move_to(from);
            path.line_to(to);
            let cg = crate::cell::to_cgpath(&path);
            CGContext::save_g_state(Some(ctx));
            CGContext::set_stroke_color_with_color(Some(ctx), Some(&color.CGColor()));
            CGContext::set_line_width(Some(ctx), width);
            CGContext::add_path(Some(ctx), Some(&cg));
            CGContext::stroke_path(Some(ctx));
            CGContext::restore_g_state(Some(ctx));
        };
        let (guide, ray) = (upm * 0.06, upm * 0.09);
        for plug in plugs.iter() {
            line(
                self.shown(plug.x - guide, plug.y),
                self.shown(plug.x + guide, plug.y),
                &NSColor::secondaryLabelColor(),
                1.0,
            );
            let d = plug.direction() * ray;
            line(
                self.shown(plug.x - d.x, plug.y - d.y),
                self.shown(plug.x + d.x, plug.y + d.y),
                &NSColor::systemTealColor(),
                1.5,
            );
            if plugged.iter().any(|p| p == plug.name()) {
                let at = self.shown(plug.x, plug.y);
                let r = HANDLE_RADIUS + 4.0;
                CGContext::save_g_state(Some(ctx));
                CGContext::set_stroke_color_with_color(
                    Some(ctx),
                    Some(&NSColor::systemGreenColor().CGColor()),
                );
                CGContext::set_line_width(Some(ctx), 2.0);
                CGContext::stroke_ellipse_in_rect(
                    Some(ctx),
                    objc2_core_foundation::CGRect {
                        origin: objc2_core_foundation::CGPoint {
                            x: at.x - r,
                            y: at.y - r,
                        },
                        size: objc2_core_foundation::CGSize {
                            width: 2.0 * r,
                            height: 2.0 * r,
                        },
                    },
                );
                CGContext::restore_g_state(Some(ctx));
            }
        }
    }

    /// Frame every placed mark thinly, and the chosen one in orange. A mark
    /// that is being dragged is drawn where it would land.
    fn draw_marks(&self, ctx: &CGContext, affine: Affine) {
        let chosen = self.ivars().chosen_mark.get();
        let (dx, dy) = self.ivars().mark_offset.get();
        let font = self.ivars().font.borrow();
        for m in self.ivars().placed.borrow().iter() {
            let is_chosen = chosen == Some(m.placement.index);
            let color = if is_chosen {
                NSColor::systemOrangeColor()
            } else {
                NSColor::tertiaryLabelColor()
            };
            let moved = if is_chosen { (dx, dy) } else { (0.0, 0.0) };
            // A handle drag shows the mark scaled and turned about its origin;
            // a drag of the mark itself shows it moved.
            let turn = self.ivars().mark_turn.get().filter(|_| is_chosen);
            let origin = (m.placement.x, m.placement.y);
            let shift = match turn {
                Some(t) => {
                    Affine::translate(origin)
                        * Affine::rotate(t.rotate_by.to_radians())
                        * Affine::scale(t.scale_by)
                        * Affine::translate((-origin.0, -origin.1))
                }
                None => Affine::translate((moved.0, moved.1)),
            };
            CGContext::save_g_state(Some(ctx));
            CGContext::set_stroke_color_with_color(Some(ctx), Some(&color.CGColor()));
            CGContext::set_line_width(Some(ctx), if is_chosen { 1.5 } else { 1.0 });
            let r = affine.transform_rect_bbox(shift.transform_rect_bbox(m.rect));
            CGContext::stroke_rect(
                Some(ctx),
                objc2_core_foundation::CGRect {
                    origin: objc2_core_foundation::CGPoint { x: r.x0, y: r.y0 },
                    size: objc2_core_foundation::CGSize {
                        width: r.width(),
                        height: r.height(),
                    },
                },
            );
            // Draw the dragged mark's own outline, moved to where it would land.
            if is_chosen
                && (dx != 0.0 || dy != 0.0 || turn.is_some())
                && let (Some(font), Some(glyph)) =
                    (font.as_ref(), self.ivars().glyph.borrow().as_ref())
                && let Some(component) = glyph.components.get(m.placement.index)
                && let Ok(mark) = font.glyph(&component.base)
            {
                for contour in &mark.outline {
                    if let Ok(path) = contour.path.to_bezpath() {
                        let path = affine * shift * component.affine() * path;
                        CGContext::add_path(Some(ctx), Some(&crate::cell::to_cgpath(&path)));
                    }
                }
                CGContext::stroke_path(Some(ctx));
            }
            CGContext::restore_g_state(Some(ctx));
        }
        // The handles of the chosen mark: a square on the corner scales it,
        // and a ring above the frame turns it. They are hidden during a drag.
        if self.ivars().mark_turn.get().is_none()
            && self.ivars().mark_drag.get().is_none()
            && let Some(handles) = self.turn_handles()
        {
            CGContext::save_g_state(Some(ctx));
            let orange = NSColor::systemOrangeColor().CGColor();
            CGContext::set_stroke_color_with_color(Some(ctx), Some(&orange));
            CGContext::set_fill_color_with_color(Some(ctx), Some(&orange));
            CGContext::set_line_width(Some(ctx), 1.5);
            for (kind, at) in handles {
                let p = affine * at;
                let r = objc2_core_foundation::CGRect {
                    origin: objc2_core_foundation::CGPoint {
                        x: p.x - 4.0,
                        y: p.y - 4.0,
                    },
                    size: objc2_core_foundation::CGSize {
                        width: 8.0,
                        height: 8.0,
                    },
                };
                match kind {
                    TurnKind::Scale => CGContext::fill_ellipse_in_rect(Some(ctx), r),
                    TurnKind::Rotate => CGContext::stroke_ellipse_in_rect(Some(ctx), r),
                }
            }
            CGContext::restore_g_state(Some(ctx));
        }
        // The note that N reached is ringed, so that the eye finds it too.
        if let Some(pin) = self
            .ivars()
            .pin_focus
            .get()
            .and_then(|i| self.ivars().pins.borrow().get(i).cloned())
        {
            let r = affine.transform_rect_bbox(pin.rect).inflate(4.0, 4.0);
            CGContext::save_g_state(Some(ctx));
            CGContext::set_stroke_color_with_color(
                Some(ctx),
                Some(&NSColor::systemOrangeColor().CGColor()),
            );
            CGContext::set_line_width(Some(ctx), 2.0);
            CGContext::stroke_rect(
                Some(ctx),
                objc2_core_foundation::CGRect {
                    origin: objc2_core_foundation::CGPoint { x: r.x0, y: r.y0 },
                    size: objc2_core_foundation::CGSize {
                        width: r.width(),
                        height: r.height(),
                    },
                },
            );
            CGContext::restore_g_state(Some(ctx));
        }
    }

    /// Draw the open notes pinned to this glyph: a region as a dashed frame,
    /// and a point as a ring around it. The region being marked for a new
    /// note is drawn in the accent colour.
    fn draw_notes(&self, ctx: &CGContext, affine: Affine, handles: &[Handle]) {
        let mut regions: Vec<(Rect, Retained<NSColor>)> = Vec::new();
        let mut rings: Vec<Point> = Vec::new();
        if let (Some(font), Some(name)) = (self.ivars().font.borrow().as_ref(), self.glyph_name()) {
            for note in loveletter_font::notes::open(font) {
                match &note.target {
                    NoteTarget::Region {
                        glyph,
                        x,
                        y,
                        width,
                        height,
                    } if *glyph == name => regions.push((
                        Rect::new(*x, *y, x + width, y + height),
                        NSColor::systemYellowColor(),
                    )),
                    NoteTarget::Handle { glyph, handle } if *glyph == name => {
                        if let Some(h) = handles.iter().find(|h| &h.id == handle) {
                            rings.push(self.shown(h.x, h.y));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(r) = self.ivars().marked_region.get() {
            regions.push((r, NSColor::controlAccentColor()));
        }
        for (r, color) in regions {
            let p = affine * Point::new(r.x0, r.y0);
            let q = affine * Point::new(r.x1, r.y1);
            CGContext::save_g_state(Some(ctx));
            CGContext::set_stroke_color_with_color(Some(ctx), Some(&color.CGColor()));
            CGContext::set_line_width(Some(ctx), 1.5);
            let dash = [5.0, 3.0];
            // SAFETY: `dash` outlives the call and holds the 2 lengths named.
            unsafe { CGContext::set_line_dash(Some(ctx), 0.0, dash.as_ptr(), 2) };
            CGContext::stroke_rect(
                Some(ctx),
                objc2_core_foundation::CGRect {
                    origin: objc2_core_foundation::CGPoint {
                        x: p.x.min(q.x),
                        y: p.y.min(q.y),
                    },
                    size: objc2_core_foundation::CGSize {
                        width: (q.x - p.x).abs(),
                        height: (q.y - p.y).abs(),
                    },
                },
            );
            CGContext::restore_g_state(Some(ctx));
        }
        for p in rings {
            let r = HANDLE_RADIUS + 5.0;
            CGContext::save_g_state(Some(ctx));
            CGContext::set_stroke_color_with_color(
                Some(ctx),
                Some(&NSColor::systemYellowColor().CGColor()),
            );
            CGContext::set_line_width(Some(ctx), 2.0);
            CGContext::stroke_ellipse_in_rect(
                Some(ctx),
                objc2_core_foundation::CGRect {
                    origin: objc2_core_foundation::CGPoint {
                        x: p.x - r,
                        y: p.y - r,
                    },
                    size: objc2_core_foundation::CGSize {
                        width: 2.0 * r,
                        height: 2.0 * r,
                    },
                },
            );
            CGContext::restore_g_state(Some(ctx));
        }
    }
}

/// The editor window and the controls that the delegate reads and writes.
#[derive(Debug, Clone)]
pub struct EditorWindow {
    pub window: Retained<NSWindow>,
    pub view: Retained<EditorView>,
    /// One slider per axis, under the canvas.
    pub axes: Retained<AxisSliders>,
    pub shape: Retained<NSPopUpButton>,
    pub width: Retained<NSTextField>,
    pub contrast: Retained<NSTextField>,
    pub angle: Retained<NSTextField>,
    /// How much the speed of the hand shows in the width, from 0 to 1.
    pub speed: Retained<NSSlider>,
    /// The hairline and shade of a pointed pen, placed in the rows that
    /// contrast and angle use for a broad pen. One pair is shown at a time:
    /// the pair that the chosen shape uses.
    pub hairline: Retained<NSSlider>,
    pub shade: Retained<NSSlider>,
    broad_rows: [Retained<NSView>; 4],
    pointed_rows: [Retained<NSView>; 4],
    pub follow: Retained<NSButton>,
    /// The glyph's share of its style's pen, in percent.
    pub pen_share: Retained<NSTextField>,
    /// On while the script of the glyph has a style of its own. Disabled for
    /// a glyph that belongs to no script.
    pub script_style: Retained<NSButton>,
    /// Keep edits in the open style of the family (`--only`).
    pub style_only: Retained<NSButton>,
    /// Draw the glyph the family's way again in the open style.
    pub match_family: Retained<NSButton>,
    pub bake: Retained<NSButton>,
    /// Enabled only while the glyph is baked. Otherwise there is no outline to
    /// extract strokes from, so the button shows that instead of an error.
    pub extract_strokes: Retained<NSButton>,
    pub ligature: Retained<NSTextField>,
    pub ligature_field: Retained<NSTextField>,
    /// "Whole word only", shown as the glyph has it. Set Ligature reads it.
    pub ligature_whole_word: Retained<NSButton>,
    /// What the selected stroke is (`glyph set-role`): a Latin role or a Han
    /// kind, which also gives the stroke its shape.
    pub role: Retained<NSPopUpButton>,
    /// How the selected stroke end is drawn (`glyph set-end`).
    pub end: Retained<NSPopUpButton>,
    /// Whether the letter joins the next one: `glyph join` from the CLI.
    pub join: Retained<NSPopUpButton>,
    /// What the selected end is drawn as, and who decided it.
    pub end_source: Retained<NSTextField>,
    /// How the apexes of the glyph are drawn: `glyph set-apex` from the CLI.
    pub apex: Retained<NSPopUpButton>,
    pub review: Retained<NSTextField>,
    /// How the glyph reads, as the `legibility` field of `glyph review` reports it.
    pub legibility: Retained<NSTextField>,
    /// The glyph shown and what the review measured on it, so that a verdict
    /// that arrives later adds its remarks to the remarks of the same glyph.
    shown_review: std::rc::Rc<RefCell<ShownReview>>,
    /// The reading of the shown glyph, made off the main thread.
    reading: std::rc::Rc<RefCell<loveletter_compile::legibility::GlyphReading>>,
    /// The review of the shown glyph, made off the main thread. It measures
    /// the Han set for its medians. On the main thread, that froze the window
    /// on every selection of a character in a font of 21k glyphs.
    reviewing: std::rc::Rc<RefCell<loveletter_compile::review_reading::GlyphReviewReading>>,
    /// The reading that arrived for the shown glyph, so that a review that
    /// arrives after it does not drop its lines from the panel.
    landed_reading: std::rc::Rc<RefCell<Option<loveletter_font::legibility::GlyphLegibility>>>,
    pub status: Retained<NSTextField>,
}

/// The width of the pen panel. At 232, its field (200) is wide enough for the
/// two controls of the family row, This style only and Match Family, to sit
/// side by side with a gap. The bezel of each button reports 2 points more
/// than its frame, so the two take about 196, which is more than the 188 that
/// the old width of 220 allowed.
const PANEL: f64 = 232.0;
const MARGIN: f64 = 16.0;
/// The row of canvas tools above the drawing: previous and next glyph, add
/// and delete point, zoom to fit.
const TOOLS: f64 = 40.0;
/// The box of the review under the canvas: a few lines of remarks, which
/// scroll when there are more. It sits under the canvas and not in the pen
/// panel, because the rows of that panel grow with every tool, and once they
/// squeezed the review to nothing.
const REVIEW_HEIGHT: f64 = 70.0;
/// The legibility line over the box of the review: one line.
const LEGIBILITY_HEIGHT: f64 = 18.0;
/// The canvas starts at this height: above the review, the legibility line
/// and a margin.
const UNDER_CANVAS: f64 = MARGIN + REVIEW_HEIGHT + LEGIBILITY_HEIGHT + 8.0;

impl EditorWindow {
    /// Build the window. Buttons send their actions to `delegate`.
    pub fn new(mtm: MainThreadMarker, delegate: &Retained<Delegate>) -> Self {
        // The window is tall enough that the controls of the pen panel leave
        // the status line its own strip under them. The rows of the panel now
        // take 774 points from the top (Pen share is the latest; the stacked
        // buttons step 36 points to make room for it), and the status line
        // takes 76 from the bottom. So 900 leaves the last row (This style
        // only / Match Family) 6 points clear of the status. A taller window
        // would not fit a 13-inch MacBook Air under its menu bar. The
        // review sits beside the status, under the canvas, however much the
        // panel grows. The window is also wide enough for the canvas tools and
        // the context field of the neighbours to share one row over the drawing.
        let (width, height) = (840.0, 900.0);
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        // The panel is laid out in fixed frames. The window may never be
        // dragged smaller than this, or the bottom rows of the panel cover the
        // status line and its top rows run off the top.
        window.setContentMinSize(NSSize::new(width, height));
        if std::env::var("LOVELETTER_UI_TEST").is_ok() {
            window.setAlphaValue(0.0);
        }
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_WINDOW)));

        let view = EditorView::new(
            mtm,
            NSRect::new(
                NSPoint::new(0.0, UNDER_CANVAS),
                NSSize::new(width - PANEL, height - TOOLS - UNDER_CANVAS),
            ),
            delegate,
        );
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // The canvas tools form a row along the top of the drawing. They act
        // on the drawing and its selection, so they sit with it and not in the
        // pen panel. Every tool also has a key, and its tooltip names the key.
        let mut tool_x = MARGIN;
        let mut tool = |title: &str, tip: &str, action: objc2::runtime::Sel, id: &str, w: f64| {
            // SAFETY: the selector is implemented by the delegate, which
            // outlives the button.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(delegate),
                    Some(action),
                    mtm,
                )
            };
            button.setFrame(NSRect::new(
                NSPoint::new(tool_x, height - TOOLS + 6.0),
                NSSize::new(w, 28.0),
            ));
            button.setToolTip(Some(&NSString::from_str(tip)));
            button.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            button.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
            tool_x += w + 6.0;
            button
        };
        let prev_glyph = tool(
            tr!("\u{25C0} Previous"),
            tr!("Previous glyph (\u{2318}[)"),
            sel!(editorPrevGlyph:),
            ids::EDITOR_PREV_GLYPH,
            96.0,
        );
        let next_glyph = tool(
            tr!("Next \u{25B6}"),
            tr!("Next glyph (\u{2318}])"),
            sel!(editorNextGlyph:),
            ids::EDITOR_NEXT_GLYPH,
            76.0,
        );
        let add_point = tool(
            tr!("Add Point"),
            tr!("Split the segment ending at the selected point"),
            sel!(editorAddPoint:),
            ids::EDITOR_ADD_POINT,
            88.0,
        );
        let delete_point = tool(
            tr!("Delete Point"),
            tr!("Remove the selected point; its neighbours join with a line"),
            sel!(editorDeletePoint:),
            ids::EDITOR_DELETE_POINT,
            100.0,
        );
        let zoom_fit = tool(
            tr!("Zoom to Fit"),
            tr!(
                "Fit the drawing to the canvas (\u{2318}0); \u{2318}= and \u{2318}- zoom, pinch zooms, scrolling pans"
            ),
            sel!(editorZoomFit:),
            ids::EDITOR_ZOOM_FIT,
            96.0,
        );
        // The letters that the glyph is set between, typed with `_` for the
        // glyph. An empty field shows the default of the glyph, as the
        // placeholder. Each keystroke reaches the view, which shows the
        // neighbours and remembers them.
        let context = NSTextField::textFieldWithString(ns_string!(""), mtm);
        context.setFrame(NSRect::new(
            NSPoint::new(tool_x, height - TOOLS + 9.0),
            NSSize::new(110.0, 22.0),
        ));
        context.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_NEIGHBOURS)));
        context.setAccessibilityLabel(Some(&NSString::from_str(tr!("Neighbours"))));
        context.setToolTip(Some(&NSString::from_str(tr!(
            "Letters set around the glyph, _ standing for it (o_e); empty for the default"
        ))));
        context.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        // SAFETY: the field does not retain its delegate; the view is held
        // by the editor window for as long as the field lives in it.
        unsafe { context.setDelegate(Some(ProtocolObject::from_ref(&*view))) };
        *view.ivars().context_field.borrow_mut() = Some(context.clone());
        // The interpolation sliders sit under the canvas, with one row for each
        // axis of the font (`show_glyph` sizes them). Moving a slider redraws
        // the glyph at that location.
        let view_for_axes = view.clone();
        let axes = AxisSliders::new_named(
            mtm,
            NSRect::new(
                NSPoint::new(MARGIN, UNDER_CANVAS),
                NSSize::new(width - PANEL - 2.0 * MARGIN, 0.0),
            ),
            ids::EDITOR_AXES,
            ids::editor_axis,
            Box::new(move |sliders| view_for_axes.set_location(sliders.location())),
        );
        axes.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );

        // The pen panel runs down the right side.
        let x = width - PANEL + MARGIN;
        let field_width = PANEL - 2.0 * MARGIN;
        let mut y = height - MARGIN - 22.0;
        // Every row has a right-aligned caption, then its control, on one
        // line. The caption column is as wide as the captions in the current
        // language (the Russian captions are the widest), so that none is cut.
        // The controls take the rest of the panel.
        let caption_width = crate::form::caption_column(
            mtm,
            &[
                tr!("Shape:"),
                tr!("Pen share:"),
                tr!("Width:"),
                tr!("Contrast:"),
                tr!("Angle:"),
                tr!("Speed:"),
                tr!("Hairline:"),
                tr!("Shade:"),
                tr!("Stroke:"),
                tr!("End:"),
                tr!("Joins:"),
                tr!("Apex:"),
            ],
            66.0,
        );
        let control_x = x + caption_width + 8.0;
        let control_width = field_width - caption_width - 8.0;
        let caption = |title: &str, y: f64| {
            let label =
                crate::form::caption(mtm, title, x, y, caption_width, NSTextAlignment::Right);
            label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            label
        };
        let pen_caption = NSTextField::labelWithString(&NSString::from_str(tr!("Pen")), mtm);
        // Pen Advice… sits on the line of the heading. It shows the pen read
        // off the loops and joins of the font, as `font pen advice` reads it.
        let advice_width = 120.0;
        pen_caption.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width - advice_width, 18.0),
        ));
        pen_caption.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        // SAFETY: the selector is implemented by the delegate, which outlives
        // the button.
        let advice = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Pen Advice\u{2026}")),
                Some(delegate),
                Some(sel!(editorPenAdvice:)),
                mtm,
            )
        };
        advice.setControlSize(objc2_app_kit::NSControlSize::Small);
        advice.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        advice.setFrame(NSRect::new(
            NSPoint::new(x + field_width - advice_width, y - 3.0),
            NSSize::new(advice_width, 24.0),
        ));
        advice.setToolTip(Some(&NSString::from_str(tr!(
            "Read the pen off the font's loops and joins, and try better ones"
        ))));
        advice.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_PEN_ADVICE)));
        advice.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        if let Some(content) = window.contentView() {
            content.addSubview(&advice);
        }
        y -= 30.0;
        let shape_caption = caption(tr!("Shape:"), y);
        let shape = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x, y - 1.0),
                NSSize::new(control_width, 24.0),
            ),
            false,
        );
        shape.addItemsWithTitles(&NSArray::from_retained_slice(&[
            NSString::from_str(tr!("Round")),
            NSString::from_str(tr!("Ellipse")),
            NSString::from_str(tr!("Rect")),
            NSString::from_str(tr!("Pointed (pressure)")),
        ]));
        // SAFETY: the delegate implements the selector and outlives the window.
        unsafe {
            shape.setTarget(Some(delegate));
            shape.setAction(Some(sel!(editorPenShape:)));
        }
        shape.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_PEN_SHAPE)));
        shape.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 30.0;
        let number_field = |title: &str, label_text: &str, id: &str, y: &mut f64| {
            let label = caption(title, *y);
            let field = NSTextField::textFieldWithString(ns_string!("0"), mtm);
            field.setFrame(NSRect::new(
                NSPoint::new(control_x, *y),
                NSSize::new(control_width, 22.0),
            ));
            field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            field.setAccessibilityLabel(Some(&NSString::from_str(label_text)));
            field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            *y -= 32.0;
            (label, field)
        };
        let (width_label, width_field) =
            number_field(tr!("Width:"), tr!("Width"), ids::EDITOR_PEN_WIDTH, &mut y);
        let pressure_y = y;
        let (contrast_label, contrast_field) = number_field(
            tr!("Contrast:"),
            tr!("Contrast (0 to 1)"),
            ids::EDITOR_PEN_CONTRAST,
            &mut y,
        );
        contrast_field.setPlaceholderString(Some(ns_string!("0 to 1")));
        let (angle_label, angle_field) = number_field(
            tr!("Angle:"),
            tr!("Angle (degrees)"),
            ids::EDITOR_PEN_ANGLE,
            &mut y,
        );
        angle_field.setPlaceholderString(Some(ns_string!("degrees")));
        // Speed is a fraction from 0 to 1, so a slider shows its range. Tick
        // marks at the quarters give the eye somewhere to land.
        let speed_label = caption(tr!("Speed:"), y);
        let speed_slider = NSSlider::initWithFrame(
            NSSlider::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x, y - 4.0),
                NSSize::new(control_width, 26.0),
            ),
        );
        speed_slider.setMinValue(0.0);
        speed_slider.setMaxValue(1.0);
        speed_slider.setNumberOfTickMarks(5);
        speed_slider.setDoubleValue(0.0);
        speed_slider.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_PEN_SPEED)));
        speed_slider.setAccessibilityLabel(Some(&NSString::from_str(tr!("Speed (0 to 1)"))));
        speed_slider.setToolTip(Some(&NSString::from_str(tr!(
            "How fast the hand moves: at 0 the pen draws as it is; more thins upstrokes and long straight runs and leaves more ink in tight turns and at stroke ends"
        ))));
        speed_slider.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 32.0;
        // A pointed pen has no angle or contrast. Its hairline and shade take
        // their rows, so the panel keeps its height either way.
        let share_slider =
            |title: &str, label_text: &str, tip: &str, id: &str, at: f64, min: f64| {
                let label = caption(title, at);
                let slider = NSSlider::initWithFrame(
                    NSSlider::alloc(mtm),
                    NSRect::new(
                        NSPoint::new(control_x, at - 4.0),
                        NSSize::new(control_width, 26.0),
                    ),
                );
                slider.setMinValue(min);
                slider.setMaxValue(1.0);
                slider.setNumberOfTickMarks(5);
                slider.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
                slider.setAccessibilityLabel(Some(&NSString::from_str(label_text)));
                slider.setToolTip(Some(&NSString::from_str(tip)));
                slider.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                (label, slider)
            };
        let (hairline_label, hairline_slider) = share_slider(
            tr!("Hairline:"),
            tr!("Hairline (share of the pen)"),
            tr!(
                "How thin upstrokes and joins run, as a share of the pen: the nib with no pressure on it"
            ),
            ids::EDITOR_PEN_HAIRLINE,
            pressure_y,
            0.05,
        );
        let (shade_label, shade_slider) = share_slider(
            tr!("Shade:"),
            tr!("Shade (0 to 1)"),
            tr!(
                "How quickly the width follows the stroke's direction: low swells and fades slowly along a curve, high answers each turn at once"
            ),
            ids::EDITOR_PEN_SHADE,
            pressure_y - 32.0,
            0.0,
        );
        hairline_slider.setDoubleValue(loveletter_font::DEFAULT_HAIRLINE);
        shade_slider.setDoubleValue(loveletter_font::DEFAULT_SHADE);
        let broad_rows: [Retained<NSView>; 4] = [
            Retained::into_super(Retained::into_super(contrast_label.clone())),
            Retained::into_super(Retained::into_super(contrast_field.clone())),
            Retained::into_super(Retained::into_super(angle_label.clone())),
            Retained::into_super(Retained::into_super(angle_field.clone())),
        ];
        let pointed_rows: [Retained<NSView>; 4] = [
            Retained::into_super(Retained::into_super(hairline_label.clone())),
            Retained::into_super(Retained::into_super(hairline_slider.clone())),
            Retained::into_super(Retained::into_super(shade_label.clone())),
            Retained::into_super(Retained::into_super(shade_slider.clone())),
        ];
        for row in &pointed_rows {
            row.setHidden(true);
        }
        // SAFETY: the selectors are implemented by the delegate, which outlives the window.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply Pen")),
                Some(delegate),
                Some(sel!(editorPenApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_PEN_APPLY)));
        apply.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 36.0;
        // SAFETY: as above.
        let follow = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Follow font style")),
                Some(delegate),
                Some(sel!(editorFollowStyle:)),
                mtm,
            )
        };
        follow.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width, 22.0),
        ));
        follow.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_FOLLOW_STYLE)));
        follow.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 26.0;
        // The share of the style's pen that the glyph is drawn with, as
        // `glyph set-pen-scale` sets it, in percent; Set applies it.
        let share_caption = caption(tr!("Pen share:"), y);
        let share_set_width = 56.0;
        let pen_share = NSTextField::textFieldWithString(ns_string!(""), mtm);
        pen_share.setFrame(NSRect::new(
            NSPoint::new(control_x, y),
            NSSize::new(control_width - share_set_width - 6.0, 22.0),
        ));
        pen_share.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_PEN_SHARE)));
        pen_share.setAccessibilityLabel(Some(&NSString::from_str(tr!("Pen share (percent)"))));
        pen_share.setToolTip(Some(&NSString::from_str(tr!(
            "The share of the style's pen that this glyph is drawn with, in percent: 90 lighter, 110 heavier; empty for the whole pen"
        ))));
        pen_share.setPlaceholderString(Some(ns_string!("100")));
        pen_share.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        // SAFETY: as above.
        let pen_share_set = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Set")),
                Some(delegate),
                Some(sel!(editorPenShare:)),
                mtm,
            )
        };
        // A small button, as Pen Advice beside the heading: the row is as
        // tall as its field.
        pen_share_set.setControlSize(objc2_app_kit::NSControlSize::Small);
        pen_share_set.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        pen_share_set.setFrame(NSRect::new(
            NSPoint::new(control_x + control_width - share_set_width, y - 1.0),
            NSSize::new(share_set_width, 24.0),
        ));
        pen_share_set
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_PEN_SHARE_SET)));
        pen_share_set.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 28.0;
        // The whole script of the glyph takes the pen of the panel, or goes
        // back to the font style: `font set-script-style` and
        // `font clear-script-style`. The caption names the script.
        // SAFETY: as above.
        let script_style = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(&ids::script_style_caption(None)),
                Some(delegate),
                Some(sel!(editorScriptStyle:)),
                mtm,
            )
        };
        script_style.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width, 22.0),
        ));
        script_style
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_SCRIPT_STYLE)));
        script_style.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 36.0;
        // SAFETY: as above.
        let bake = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Bake Outline")),
                Some(delegate),
                Some(sel!(editorBake:)),
                mtm,
            )
        };
        bake.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        bake.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_BAKE)));
        bake.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 36.0;
        // Extract strokes from the baked outline and keep the outline
        // underneath as the reference, as `glyph extract-strokes
        // --keep-reference` does in the CLI. It is added to the window here,
        // beside Bake, so that the row is one block.
        // SAFETY: the selector is implemented by the delegate, which outlives
        // the button.
        let extract_strokes = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Extract Strokes")),
                Some(delegate),
                Some(sel!(editorExtractStrokes:)),
                mtm,
            )
        };
        extract_strokes.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        extract_strokes
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_EXTRACT_STROKES)));
        extract_strokes.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        if let Some(content) = window.contentView() {
            content.addSubview(&extract_strokes);
        }
        y -= 36.0;
        // Add a stroke: a stem at the centre, selected so that the arrows move
        // it at once, as `glyph add-stroke` does in the CLI.
        // SAFETY: the selector is implemented by the delegate, which outlives
        // the button.
        let add_stroke = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Add Stroke")),
                Some(delegate),
                Some(sel!(editorAddStroke:)),
                mtm,
            )
        };
        add_stroke.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        add_stroke.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_ADD_STROKE)));
        add_stroke.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 36.0;
        // Delete the stroke of the selected handle with the same `SetStrokes`
        // op that the CLI runs. It is one undo step, and the outline is
        // derived again without the stroke.
        // SAFETY: the selector is implemented by the delegate, which outlives
        // the button.
        let delete_stroke = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Delete Stroke")),
                Some(delegate),
                Some(sel!(editorDeleteStroke:)),
                mtm,
            )
        };
        delete_stroke.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        delete_stroke
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_DELETE_STROKE)));
        delete_stroke.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 36.0;
        // What the selected stroke is: `glyph set-role` from the CLI. A Han
        // kind (撇 捺 点 钩 …) also gives the stroke its shape, which the pen draws.
        let role_caption = caption(tr!("Stroke:"), y);
        let role = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x, y - 1.0),
                NSSize::new(control_width, 24.0),
            ),
            false,
        );
        let titles: Vec<Retained<NSString>> = loveletter_font::StrokeRole::ALL
            .iter()
            .map(|r| NSString::from_str(&ids::stroke_role_caption(r.word())))
            .collect();
        role.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        role.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_STROKE_ROLE)));
        role.setAccessibilityLabel(Some(&NSString::from_str(tr!("Stroke kind"))));
        role.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        role.setEnabled(false);
        // SAFETY: the delegate implements the selector and outlives the menu.
        unsafe {
            role.setTarget(Some(delegate));
            role.setAction(Some(sel!(editorRoleChoice:)));
        }
        y -= 30.0;
        // How the selected stroke end is drawn: `glyph set-end` from the CLI.
        // Plain leaves it to the serif rule or the default of the font. The
        // line under the menu shows what the end is drawn as and who decided.
        let end_caption = caption(tr!("End:"), y);
        let end = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x, y - 1.0),
                NSSize::new(control_width, 24.0),
            ),
            false,
        );
        let titles: Vec<Retained<NSString>> = loveletter_font::stroke_end::EndChoice::ALL
            .iter()
            .map(|c| NSString::from_str(&ids::end_choice_caption(c.word())))
            .collect();
        end.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        end.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_END)));
        end.setAccessibilityLabel(Some(&NSString::from_str(tr!("End:"))));
        end.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        end.setEnabled(false);
        // SAFETY: the delegate implements the selector and outlives the menu.
        unsafe {
            end.setTarget(Some(delegate));
            end.setAction(Some(sel!(editorEndChoice:)));
        }
        y -= 26.0;
        let end_source =
            NSTextField::labelWithString(&NSString::from_str(&ids::end_source_line(None)), mtm);
        end_source.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width, 18.0),
        ));
        end_source.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_END_SOURCE)));
        end_source.setTextColor(Some(&NSColor::secondaryLabelColor()));
        end_source.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 30.0;
        // Whether the letter joins the next one in a joined font: `glyph join`
        // from the CLI. The shape decides unless the person chooses.
        let join_caption = caption(tr!("Joins:"), y);
        let join = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x, y - 1.0),
                NSSize::new(control_width, 24.0),
            ),
            false,
        );
        let titles: Vec<Retained<NSString>> = ids::JOIN_CHOICES
            .iter()
            .map(|c| NSString::from_str(&ids::join_choice_caption(*c)))
            .collect();
        join.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        join.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_JOIN)));
        join.setAccessibilityLabel(Some(&NSString::from_str(tr!("Joins the next:"))));
        join.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        join.setEnabled(false);
        // SAFETY: the delegate implements the selector and outlives the menu.
        unsafe {
            join.setTarget(Some(delegate));
            join.setAction(Some(sel!(editorJoinChoice:)));
        }
        y -= 30.0;
        // How the apexes of the glyph are drawn: `glyph set-apex` from the CLI.
        // As the style says follows the `apex` rule of the style.
        let apex_caption = caption(tr!("Apex:"), y);
        let apex = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x, y - 1.0),
                NSSize::new(control_width, 24.0),
            ),
            false,
        );
        let titles: Vec<Retained<NSString>> = ids::APEX_CHOICES
            .iter()
            .map(|c| NSString::from_str(&ids::apex_choice_caption(*c)))
            .collect();
        apex.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        apex.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_APEX)));
        apex.setAccessibilityLabel(Some(&NSString::from_str(tr!("Apex:"))));
        apex.setToolTip(Some(&NSString::from_str(tr!(
            "How the glyph's apexes are drawn, whatever its style's rule says"
        ))));
        apex.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        apex.setEnabled(false);
        // SAFETY: the delegate implements the selector and outlives the menu.
        unsafe {
            apex.setTarget(Some(delegate));
            apex.setAction(Some(sel!(editorApexChoice:)));
        }
        y -= 30.0;
        // Trace a picture of this letter: draw a box on it, and the box becomes
        // the tracing background of the glyph. This is the same window that the
        // page import uses, pointed at one glyph instead of a sheet.
        // SAFETY: the selector is implemented by the delegate, which outlives
        // the button.
        let trace_picture = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("From a Picture\u{2026}")),
                Some(delegate),
                Some(sel!(editorTracePicture:)),
                mtm,
            )
        };
        trace_picture.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        trace_picture
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_TRACE_PICTURE)));
        trace_picture.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 40.0;
        let ligature = NSTextField::labelWithString(ns_string!(""), mtm);
        ligature.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width, 22.0),
        ));
        ligature.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_LIGATURE)));
        ligature.setTextColor(Some(&NSColor::secondaryLabelColor()));
        ligature.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 30.0;
        // Type what the glyph stands for (for example "f,i") and press Set. An
        // empty field makes it an ordinary glyph again.
        let ligature_field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        ligature_field
            .setPlaceholderString(Some(&NSString::from_str(tr!("Ligature of, e.g. f,i"))));
        ligature_field.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width, 22.0),
        ));
        ligature_field
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_LIGATURE_FIELD)));
        ligature_field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 26.0;
        // Whole word only: Set Ligature reads it, so that the flag and the
        // letters go in as one change (`glyph set-ligature --whole-word`).
        // SAFETY: a checkbox with no target or action keeps only its state.
        let ligature_whole_word = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Whole word only")),
                None,
                None,
                mtm,
            )
        };
        ligature_whole_word.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width, 22.0),
        ));
        ligature_whole_word
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_LIGATURE_WHOLE_WORD)));
        ligature_whole_word.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 34.0;
        // SAFETY: the selector is implemented by the delegate, which outlives the button.
        let set_ligature = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Set Ligature")),
                Some(delegate),
                Some(sel!(editorSetLigature:)),
                mtm,
            )
        };
        set_ligature.setFrame(NSRect::new(
            NSPoint::new(x, y - 6.0),
            NSSize::new(field_width, 32.0),
        ));
        set_ligature
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_LIGATURE_APPLY)));
        set_ligature.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        y -= 40.0;
        // How far an edit reaches in a family: this style only (`--only`), and
        // a way to bring a glyph that this style draws its own way back to the
        // family.
        // SAFETY: the selectors are implemented by the delegate, which outlives the buttons.
        let style_only = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("This style only")),
                Some(delegate),
                Some(sel!(editorStyleOnly:)),
                mtm,
            )
        };
        // The two controls share one row. The bezel of a button reports 2
        // points more than its frame, so without a gap the checkbox and the
        // button cover each other.
        let family_gap = 6.0;
        style_only.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(field_width * 0.55, 22.0),
        ));
        style_only.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_STYLE_ONLY)));
        style_only.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        // SAFETY: as above.
        let match_family = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Match Family")),
                Some(delegate),
                Some(sel!(editorMatchFamily:)),
                mtm,
            )
        };
        match_family.setFrame(NSRect::new(
            NSPoint::new(x + field_width * 0.55 + family_gap, y - 6.0),
            NSSize::new(field_width * 0.45 - family_gap, 32.0),
        ));
        match_family
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_MATCH_FAMILY)));
        match_family.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        // The remarks that a designer would make, as `glyph review` reports
        // them, under the canvas. The remarks scroll inside their own box
        // there, however much the pen panel grows.
        let status_height = 60.0;
        let review_width = width - PANEL - 2.0 * MARGIN;
        let review = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        review.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(review_width - 20.0, REVIEW_HEIGHT),
        ));
        review.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        review.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_REVIEW)));
        review.setAccessibilityLabel(Some(&NSString::from_str(tr!("Review"))));
        review.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        let review_scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, MARGIN),
                NSSize::new(review_width, REVIEW_HEIGHT),
            ),
        );
        review_scroll.setHasVerticalScroller(true);
        review_scroll.setDrawsBackground(false);
        review_scroll.setDocumentView(Some(&review));
        review_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        // How the glyph reads, over the box of the review. The reading runs off
        // the main thread, so the line shows that it is reading until the
        // verdict arrives.
        let legibility =
            NSTextField::labelWithString(&NSString::from_str(ids::legibility_reading()), mtm);
        legibility.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN + REVIEW_HEIGHT + 2.0),
            NSSize::new(review_width, LEGIBILITY_HEIGHT),
        ));
        legibility.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        legibility.setTextColor(Some(&NSColor::secondaryLabelColor()));
        legibility.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_LEGIBILITY)));
        legibility.setAccessibilityLabel(Some(&NSString::from_str(tr!("Legibility"))));
        legibility.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );

        let status = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(x, MARGIN),
            NSSize::new(field_width, status_height),
        ));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EDITOR_STATUS)));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        let _ = NSTextAlignment::Left;

        if let Some(content) = window.contentView() {
            content.addSubview(&view);
            for tool in [
                &prev_glyph,
                &next_glyph,
                &add_point,
                &delete_point,
                &zoom_fit,
            ] {
                content.addSubview(tool);
            }
            content.addSubview(&context);
            content.addSubview(&axes);
            for label in [
                pen_caption,
                shape_caption,
                width_label,
                contrast_label,
                angle_label,
                speed_label,
                hairline_label,
                shade_label,
            ] {
                content.addSubview(&label);
            }
            content.addSubview(&hairline_slider);
            content.addSubview(&shade_slider);
            content.addSubview(&shape);
            content.addSubview(&width_field);
            content.addSubview(&contrast_field);
            content.addSubview(&angle_field);
            content.addSubview(&speed_slider);
            content.addSubview(&apply);
            content.addSubview(&follow);
            content.addSubview(&share_caption);
            content.addSubview(&pen_share);
            content.addSubview(&pen_share_set);
            content.addSubview(&script_style);
            content.addSubview(&style_only);
            content.addSubview(&match_family);
            content.addSubview(&bake);
            content.addSubview(&ligature);
            content.addSubview(&ligature_field);
            content.addSubview(&ligature_whole_word);
            content.addSubview(&set_ligature);
            content.addSubview(&trace_picture);
            content.addSubview(&add_stroke);
            content.addSubview(&delete_stroke);
            content.addSubview(&role_caption);
            content.addSubview(&role);
            content.addSubview(&end_caption);
            content.addSubview(&end);
            content.addSubview(&end_source);
            content.addSubview(&join_caption);
            content.addSubview(&join);
            content.addSubview(&apex_caption);
            content.addSubview(&apex);
            content.addSubview(&review_scroll);
            content.addSubview(&legibility);
            content.addSubview(&status);
        }
        window.setInitialFirstResponder(Some(&view));
        EditorWindow {
            window,
            view,
            axes,
            shape,
            width: width_field,
            contrast: contrast_field,
            angle: angle_field,
            speed: speed_slider,
            hairline: hairline_slider,
            shade: shade_slider,
            broad_rows,
            pointed_rows,
            follow,
            pen_share,
            script_style,
            style_only,
            match_family,
            bake,
            extract_strokes,
            ligature,
            ligature_field,
            ligature_whole_word,
            role,
            end,
            end_source,
            join,
            apex,
            review,
            legibility,
            shown_review: Default::default(),
            reading: Default::default(),
            reviewing: Default::default(),
            landed_reading: Default::default(),
            status,
        }
    }

    /// Fill the Apex menu with how the glyph draws its apexes: the rule of its
    /// style, unless the glyph has its own way. Disabled for a glyph that no
    /// strokes draw.
    pub fn show_apex(&self, glyph: &Glyph) {
        let index = ids::APEX_CHOICES
            .iter()
            .position(|c| *c == glyph.apex)
            .unwrap_or(0);
        self.apex.selectItemAtIndex(index as isize);
        self.apex
            .setEnabled(!glyph.strokes.is_empty() && !glyph.baked);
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
        self.review
            .setStringValue(&NSString::from_str(&ids::review_value(&lines)));
        // Size the label to its text, so that the scroll view around it knows
        // how far it can scroll. A wrapping label does not grow on its own.
        let width = self.review.frame().size.width;
        self.review.setPreferredMaxLayoutWidth(width);
        let wanted = self.review.intrinsicContentSize();
        self.review
            .setFrameSize(NSSize::new(width, wanted.height.max(1.0)));
    }

    /// On each tick, a review of the shown glyph that has arrived fills the panel.
    pub fn poll_review(&self) {
        let Some(review) = self.reviewing.borrow_mut().poll() else {
            return;
        };
        let current = self
            .shown_review
            .borrow()
            .as_ref()
            .is_some_and(|(name, _)| *name == review.glyph);
        if !current {
            return;
        }
        *self.shown_review.borrow_mut() = Some((review.glyph.clone(), review.findings));
        let landed = self.landed_reading.borrow();
        self.show_review(landed.as_ref());
    }

    /// On each tick, a verdict on the shown glyph fills the legibility line and
    /// adds its remarks to the review.
    pub fn poll_legibility(&self) {
        let Some(l) = self.reading.borrow_mut().poll() else {
            return;
        };
        let current = self
            .shown_review
            .borrow()
            .as_ref()
            .is_some_and(|(name, _)| *name == l.glyph);
        if !current {
            return;
        }
        self.legibility
            .setStringValue(&NSString::from_str(&ids::legibility_line(
                &l.said,
                l.skipped.as_deref(),
            )));
        *self.landed_reading.borrow_mut() = Some(l.clone());
        self.show_review(Some(&l));
    }

    /// Cancel the reading, because the editor closes.
    pub fn cancel_legibility(&self) {
        self.reading.borrow_mut().cancel();
    }

    /// Fill the Joins row with what the letter is set to, or with what the
    /// shape decides when nobody chose. Disabled for a glyph that is not a
    /// letter.
    pub fn show_join(&self, glyph: &Glyph) {
        let index = ids::JOIN_CHOICES
            .iter()
            .position(|c| *c == glyph.joins)
            .unwrap_or(0);
        self.join.selectItemAtIndex(index as isize);
        self.join
            .setEnabled(loveletter_font::cursive::joinable(glyph));
    }

    /// Fill the Stroke row with what the stroke of the selected handle is.
    /// Disabled unless the handle is a point of a stroke.
    pub fn show_role(&self, glyph: &Glyph) {
        let role = self
            .view
            .selected_stroke()
            .and_then(|id| glyph.strokes.iter().find(|s| s.id == id))
            .map(|s| s.role);
        let Some(role) = role else {
            self.role.setEnabled(false);
            return;
        };
        let index = loveletter_font::StrokeRole::ALL
            .iter()
            .position(|r| *r == role)
            .unwrap_or(0);
        self.role.setEnabled(true);
        self.role.selectItemAtIndex(index as isize);
    }

    /// Fill the End row from the selected handle. The menu shows how that
    /// stroke end is set, and the line under it shows what the end is drawn as
    /// and who decided. Disabled unless the handle is the first or last point
    /// of a stroke.
    pub fn show_end(&self, font: &Font, glyph: &Glyph) {
        use loveletter_font::stroke_end::{EndChoice, end_of_handle};
        self.show_role(glyph);
        let end = self
            .view
            .selected_handle()
            .and_then(|h| end_of_handle(glyph, &h).ok().flatten());
        let Some((i, at_start)) = end else {
            self.end.setEnabled(false);
            self.end_source
                .setStringValue(&NSString::from_str(&ids::end_source_line(None)));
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
        self.end.setEnabled(true);
        self.end.selectItemAtIndex(index as isize);

        let line = ids::end_source_line(report.as_ref().map(|r| {
            (
                EndChoice::of(Some(r.terminal)).word(),
                r.from.word(),
                r.kind.map(|k| k.word()),
            )
        }));
        self.end_source.setStringValue(&NSString::from_str(&line));
    }

    /// Show `glyph` and fill the pen panel from it (or from the font style).
    pub fn show_glyph(&self, font: &Font, glyph: &Glyph) {
        self.window.setTitle(&NSString::from_str(&format!(
            "{} \u{2014} {} {}",
            glyph.name, font.info.family, font.info.style_name
        )));
        // The slider strip takes the bottom of the canvas column, with one row
        // per axis and none when the font has no axes. The canvas gets the
        // rest. A location that the sliders already hold is kept across glyphs.
        let content = self
            .window
            .contentView()
            .map(|c| c.bounds().size)
            .unwrap_or_else(|| NSSize::new(720.0, 640.0));
        let canvas_width = content.width - PANEL;
        let rows = AxisSliders::height_for(font.axes.len());
        let strip = UNDER_CANVAS
            + if font.axes.is_empty() {
                0.0
            } else {
                rows + MARGIN
            };
        self.axes.setFrame(NSRect::new(
            NSPoint::new(MARGIN, UNDER_CANVAS),
            NSSize::new(canvas_width - 2.0 * MARGIN, rows),
        ));
        self.view.setFrame(NSRect::new(
            NSPoint::new(0.0, strip),
            NSSize::new(canvas_width, content.height - strip - TOOLS),
        ));
        self.axes.rebuild(&font.axes);
        self.view.set_glyph(font, glyph, self.axes.location());
        self.show_end(font, glyph);
        self.show_join(glyph);
        self.ligature
            .setStringValue(&NSString::from_str(&ids::ligature_line(&glyph.ligature_of)));
        // A look-alike linked whole has no points of its own. Report what
        // draws it, and how to draw it its own way.
        if let Some(source) = loveletter_font::parts::linked_to(font, glyph) {
            self.set_status(&ids::linked_line(source));
        }
        self.ligature_field
            .setStringValue(&NSString::from_str(&glyph.ligature_of.join(",")));
        self.ligature_whole_word.setState(
            if glyph.ligature_kind == loveletter_font::LigatureKind::WholeWord {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            },
        );
        self.show_apex(glyph);
        // The review measures the whole Han set for its medians, so it runs
        // off the main thread like the reading beside it. The panel fills with
        // its remarks when they arrive.
        *self.shown_review.borrow_mut() = Some((glyph.name.clone(), Vec::new()));
        *self.landed_reading.borrow_mut() = None;
        self.show_review(None);
        self.reviewing.borrow_mut().ask(font.clone(), &glyph.name);
        self.legibility
            .setStringValue(&NSString::from_str(ids::legibility_reading()));
        self.reading.borrow_mut().ask(font.clone(), &glyph.name);
        let pen = font.pen_of(glyph);
        self.shape.selectItemAtIndex(match pen.shape {
            loveletter_font::PenShape::Round => 0,
            loveletter_font::PenShape::Ellipse => 1,
            loveletter_font::PenShape::Rect => 2,
            loveletter_font::PenShape::Pointed => 3,
        });
        let (hairline, shade) = pen.pressure().unwrap_or((
            loveletter_font::DEFAULT_HAIRLINE,
            loveletter_font::DEFAULT_SHADE,
        ));
        self.hairline.setDoubleValue(hairline);
        self.shade.setDoubleValue(shade);
        self.show_pen_rows();
        self.width
            .setStringValue(&NSString::from_str(&trim_number(pen.width)));
        self.contrast
            .setStringValue(&NSString::from_str(&trim_number(pen.contrast)));
        self.angle
            .setStringValue(&NSString::from_str(&trim_number(pen.angle_deg)));
        self.speed.setDoubleValue(pen.speed);
        self.follow
            .setTitle(&NSString::from_str(&ids::follow_style_caption(glyph)));
        self.pen_share
            .setStringValue(&NSString::from_str(&ids::pen_share_text(glyph)));
        self.follow.setState(if glyph.pen.is_none() {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        let script = font.script_of_glyph(glyph);
        self.script_style
            .setTitle(&NSString::from_str(&ids::script_style_caption(script)));
        self.script_style.setEnabled(script.is_some());
        self.script_style.setState(
            if script.is_some_and(|s| font.script_styles.contains_key(s)) {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            },
        );
        self.bake.setTitle(&NSString::from_str(if glyph.baked {
            tr!("Unbake Outline")
        } else {
            tr!("Bake Outline")
        }));
        // There is nothing to extract strokes from until the outline is baked.
        self.extract_strokes.setEnabled(glyph.baked);
    }

    fn pointed_chosen(&self) -> bool {
        self.shape.indexOfSelectedItem() == 3
    }

    /// Show the rows the chosen shape uses: contrast and angle for a broad
    /// pen, hairline and shade for a pointed one.
    pub fn show_pen_rows(&self) {
        let pointed = self.pointed_chosen();
        for row in &self.broad_rows {
            row.setHidden(pointed);
        }
        for row in &self.pointed_rows {
            row.setHidden(!pointed);
        }
    }

    /// The pen the panel describes.
    pub fn pen(&self) -> loveletter_font::Result<loveletter_font::Pen> {
        let number = |field: &NSTextField, what: &str| {
            field
                .stringValue()
                .to_string()
                .trim()
                .parse::<f64>()
                .map_err(|_| {
                    loveletter_font::Error::new(
                        loveletter_font::ErrorCode::Validation,
                        trf!("{} must be a number", what),
                    )
                })
        };
        // Round to a hundredth, so that a dragged slider gives the number that
        // a person would type.
        let hundredth = |slider: &NSSlider| (slider.doubleValue() * 100.0).round() / 100.0;
        let pointed = self.pointed_chosen();
        let pen = loveletter_font::Pen {
            shape: match self.shape.indexOfSelectedItem() {
                0 => loveletter_font::PenShape::Round,
                2 => loveletter_font::PenShape::Rect,
                3 => loveletter_font::PenShape::Pointed,
                _ => loveletter_font::PenShape::Ellipse,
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
        self.style_only.setEnabled(in_family);
        self.style_only.setState(if only {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        self.match_family.setEnabled(in_family && own_drawing);
    }

    pub fn style_only_on(&self) -> bool {
        self.style_only.state() == NSControlStateValueOn
    }

    /// Whether the script-style checkbox is on, after a press.
    pub fn script_style_on(&self) -> bool {
        self.script_style.state() == NSControlStateValueOn
    }

    /// Whether "Whole word only" is ticked. Set Ligature reads it.
    pub fn ligature_whole_word_on(&self) -> bool {
        self.ligature_whole_word.state() == NSControlStateValueOn
    }

    pub fn follows_style(&self) -> bool {
        self.follow.state() == NSControlStateValueOn
    }

    pub fn set_status(&self, text: &str) {
        self.status.setStringValue(&NSString::from_str(text));
    }
}

fn trim_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Lets the compiler see the type of the protocol object used above.
#[allow(dead_code)]
fn _protocol_marker(_: &ProtocolObject<dyn NSObjectProtocol>) {}
