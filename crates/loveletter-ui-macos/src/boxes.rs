//! The "Import Letters from a Picture" window: a picture with boxes drawn
//! over it, where each box names the letter that it holds.
//!
//! The window has no font logic of its own. Every command that it offers is
//! a command of the command line: propose boxes, import them, or take one box
//! as the tracing background of a glyph. The window runs it against the font
//! that this app has open, and shows the reply as it arrives. So a person and
//! an agent drive the same code, and nothing here can do what `loveletter`
//! cannot do on its own.
//!
//! What the window adds is the manual work between two commands. A person can
//! name a box (press it, type a letter), join two boxes that are one letter (a
//! detached stem), and remove a box that is a speck. All of it edits the boxes
//! file that `font import-glyphs --annotations` reads.

use loveletter_ui_text::{tr, trf};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use loveletter_ui_ids::boxes::{LetterBox, box_at, corner_at, read_boxes_file};
use objc2::rc::{Retained, Weak as ObjcWeak};
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityElement, NSAccessibilityImageRole,
    NSBackingStoreType, NSBezierPath, NSButton, NSColor, NSControlSize, NSEvent,
    NSEventModifierFlags, NSFont, NSGraphicsContext, NSProgressIndicator, NSProgressIndicatorStyle,
    NSStringDrawing, NSTextAlignment, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_core_foundation::CGRect;
use objc2_core_graphics::{CGContext, CGImage};
use objc2_foundation::{
    MainThreadMarker, NSData, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    ns_string,
};

use crate::app::Delegate;

const WIDTH: f64 = 1000.0;
const HEIGHT: f64 = 700.0;
const MARGIN: f64 = 16.0;
const ROW: f64 = 24.0;
const BUTTON: f64 = 110.0;
const STATUS: f64 = 22.0;
const PADDING: f64 = 12.0;
/// The side of the spinner shown beside the status line while a command runs.
const SPINNER: f64 = 16.0;
/// A press that moves less than this is a press, not a drag.
const DRAG_THRESHOLD: f64 = 3.0;
/// How near the bottom right corner of a box, in points on screen, a press must
/// be to take hold of the corner and reshape the box, instead of moving it.
const CORNER: f64 = 6.0;

/// How the picture is drawn into the canvas: a scale and the position of its
/// top left corner, so that a point can be converted both ways.
#[derive(Debug, Clone, Copy, Default)]
struct Fit {
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Fit {
    /// Fit `image` inside `canvas`, keeping its proportions, with a margin.
    fn of(image: (usize, usize), canvas: NSSize) -> Self {
        let (iw, ih) = (image.0.max(1) as f64, image.1.max(1) as f64);
        let (cw, ch) = (
            (canvas.width - 2.0 * PADDING).max(1.0),
            (canvas.height - 2.0 * PADDING).max(1.0),
        );
        let scale = (cw / iw).min(ch / ih);
        Self {
            scale,
            dx: PADDING + (cw - iw * scale) / 2.0,
            dy: PADDING + (ch - ih * scale) / 2.0,
        }
    }

    /// A point in the canvas, converted to the picture's own pixels.
    fn to_picture(self, point: NSPoint, canvas_height: f64) -> (f64, f64) {
        let x = (point.x - self.dx) / self.scale;
        // AppKit counts up from the bottom, and a picture counts down from the top.
        let y = (canvas_height - point.y - self.dy) / self.scale;
        (x, y)
    }

    /// A box in picture pixels, as the rectangle that the canvas draws. The y
    /// axis of AppKit runs the other way.
    fn to_canvas(self, boxed: &LetterBox, canvas_height: f64) -> NSRect {
        let y = canvas_height - self.dy - (boxed.y + boxed.h) * self.scale;
        NSRect::new(
            NSPoint::new(self.dx + boxed.x * self.scale, y),
            NSSize::new(boxed.w * self.scale, boxed.h * self.scale),
        )
    }
}

#[derive(Debug, Default)]
pub struct BoxElementIvars {
    index: Cell<usize>,
    canvas: RefCell<Option<ObjcWeak<BoxCanvas>>>,
}

define_class!(
    // SAFETY: NSAccessibilityElement is a plain NSObject subclass; `new` uses
    // `init`; no Drop impl.
    #[unsafe(super = NSAccessibilityElement)]
    #[ivars = BoxElementIvars]
    #[derive(Debug)]
    pub struct BoxElement;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for BoxElement {}

    impl BoxElement {
        /// Pressing a box selects it, so that a screen reader and a test can
        /// point at one without a mouse. When another box is pressed after it,
        /// the first is remembered, and Merge joins the two.
        #[unsafe(method(accessibilityPerformPress))]
        fn perform_press(&self) -> bool {
            let canvas = self
                .ivars()
                .canvas
                .borrow()
                .as_ref()
                .and_then(ObjcWeak::load);
            match canvas {
                Some(canvas) => {
                    canvas.select(Some(self.ivars().index.get()));
                    true
                }
                None => false,
            }
        }
    }
);

impl BoxElement {
    fn new(canvas: &BoxCanvas, index: usize) -> Retained<Self> {
        let this = Self::alloc().set_ivars(BoxElementIvars {
            index: Cell::new(index),
            canvas: RefCell::new(Some(ObjcWeak::from_retained(&canvas.retain()))),
        });
        // SAFETY: NSObject's `init` takes no arguments and hands back an
        // initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

/// A mouse press on the canvas: where it began, on which box (if any), and
/// whether it took that box by its corner to reshape it.
#[derive(Debug, Clone, Copy)]
struct Press {
    from: (f64, f64),
    on: Option<usize>,
    corner: bool,
}

/// What a drag from `press` to `to` does to the box that it took: the box is
/// moved by the drag, or reshaped to the point when it was taken by its corner.
fn dragged(boxed: &LetterBox, press: Press, to: (f64, f64)) -> LetterBox {
    if press.corner {
        boxed.reshaped(to)
    } else {
        boxed.moved(to.0 - press.from.0, to.1 - press.from.1)
    }
}

#[derive(Debug, Default)]
pub struct CanvasIvars {
    /// The picture, as pixels, and its size.
    image: RefCell<Option<Retained<CGImage>>>,
    size: Cell<(usize, usize)>,
    boxes: RefCell<Vec<LetterBox>>,
    /// The path of the picture, as the boxes file names it.
    picture: RefCell<Option<String>>,
    /// Whether the canvas shows the picture's ink (Show Ink) rather than the
    /// picture itself. The boxes and the path stay the picture's.
    ink: Cell<bool>,
    /// The selected boxes, in the order that they were pressed. Merge keeps
    /// the letter of the first one. The letter field and a typed key name the
    /// last one.
    selected: RefCell<Vec<usize>>,
    /// The box pressed before the current one, so that Merge can join the two
    /// without a modifier key: press one, press the other, Merge.
    previous: Cell<Option<usize>>,
    /// Where a press started, in picture pixels, and on which box.
    press: Cell<Option<Press>>,
    /// Where the pointer is while a box is dragged, so that the box follows it.
    drag_to: Cell<Option<(f64, f64)>>,
    /// What the canvas last did on its own (a key, a drop), for the status line.
    note: RefCell<Option<String>>,
    target: RefCell<Option<ObjcWeak<Delegate>>>,
}

define_class!(
    // SAFETY: NSView is a plain NSObject subclass; `initWithFrame:` is used; no Drop.
    #[unsafe(super = NSView)]
    #[ivars = CanvasIvars]
    #[derive(Debug)]
    pub struct BoxCanvas;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for BoxCanvas {}

    impl BoxCanvas {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            // Boxes are measured from the top of the picture, as every other
            // tool here measures them. The drawing converts them on the way out.
            false
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            // A key typed on the canvas names the selected box.
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, rect: NSRect) {
            let Some(ctx) = NSGraphicsContext::currentContext().map(|c| c.CGContext()) else {
                return;
            };
            let _ = rect;
            self.draw(&ctx);
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.handle_key(event) {
                // SAFETY: forwarding an unhandled key to the superclass is the
                // documented contract.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let bounds = self.bounds();
            let fit = Fit::of(self.ivars().size.get(), bounds.size);
            let from = fit.to_picture(point, bounds.size.height);
            let boxes = self.ivars().boxes.borrow();
            let corner = corner_at(&boxes, from, CORNER / fit.scale.max(f64::EPSILON));
            let on = corner.or_else(|| box_at(&boxes, from));
            drop(boxes);
            self.ivars().press.set(Some(Press {
                from,
                on,
                corner: corner.is_some(),
            }));
            self.ivars().drag_to.set(None);
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            // A box that is being moved or reshaped follows the pointer, so that
            // the person sees where it will land before releasing it.
            let Some(press) = self.ivars().press.get() else {
                return;
            };
            if press.on.is_none() {
                return;
            }
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let bounds = self.bounds();
            let fit = Fit::of(self.ivars().size.get(), bounds.size);
            self.ivars()
                .drag_to
                .set(Some(fit.to_picture(point, bounds.size.height)));
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let Some(press) = self.ivars().press.take() else {
                return;
            };
            self.ivars().drag_to.set(None);
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let bounds = self.bounds();
            let fit = Fit::of(self.ivars().size.get(), bounds.size);
            let to = fit.to_picture(point, bounds.size.height);
            let (from, on) = (press.from, press.on);
            let moved = (from.0 - to.0).abs() >= DRAG_THRESHOLD
                || (from.1 - to.1).abs() >= DRAG_THRESHOLD;
            match on {
                // A press on a box selects it. A drag from one box onto another
                // joins them, and the box dropped on keeps its letter. A drag
                // anywhere else moves the box there, and a drag of its corner
                // reshapes it.
                Some(index) => {
                    let dropped_on = box_at(&self.ivars().boxes.borrow(), to);
                    match dropped_on {
                        Some(target) if moved && !press.corner && target != index => {
                            let message = self.merge(target, index);
                            *self.ivars().note.borrow_mut() = Some(message);
                            self.changed();
                        }
                        _ if moved => {
                            let placed = self
                                .ivars()
                                .boxes
                                .borrow()
                                .get(index)
                                .map(|b| dragged(b, press, to));
                            if let Some(placed) = placed {
                                self.place_box(index, placed);
                            }
                        }
                        _ if event.modifierFlags().contains(NSEventModifierFlags::Shift) => {
                            self.extend_selection(index);
                        }
                        _ => self.select(Some(index)),
                    }
                }
                // A drag on the page draws a new box.
                None if moved => {
                    let (x, y) = (from.0.min(to.0), from.1.min(to.1));
                    let (w, h) = ((from.0 - to.0).abs(), (from.1 - to.1).abs());
                    let mut boxes = self.ivars().boxes.borrow_mut();
                    boxes.push(LetterBox {
                        letter: String::new(),
                        x,
                        y,
                        w,
                        h,
                        baseline: None,
                    });
                    let index = boxes.len() - 1;
                    drop(boxes);
                    self.select(Some(index));
                }
                None => self.select(None),
            }
        }
    }
);

impl BoxCanvas {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(CanvasIvars::default());
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        // A plain view is not in the accessibility tree at all. Set its role
        // and say that it is an element, as the editor and the preview do, so
        // that a screen reader and a test can find the picture and its boxes.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        view.setAccessibilityElement(true);
        view
    }

    /// Set the picture and its size, or nothing when no picture is open.
    pub fn set_picture(&self, path: Option<&Path>, image: Option<Retained<CGImage>>) {
        *self.ivars().picture.borrow_mut() = path.map(|p| p.display().to_string());
        self.ivars().ink.set(false);
        let size = image
            .as_ref()
            .map(|i| (CGImage::width(Some(i)), CGImage::height(Some(i))))
            .unwrap_or((0, 0));
        self.ivars().size.set(size);
        *self.ivars().image.borrow_mut() = image;
        self.setNeedsDisplay(true);
        self.rebuild_elements();
    }

    /// Show another image of the same picture in its place (its ink, or the
    /// picture again), keeping its path and its boxes. The ink has the
    /// picture's size, so the boxes stay where they are.
    pub fn show_image(&self, image: Retained<CGImage>, ink: bool) {
        self.ivars().ink.set(ink);
        *self.ivars().image.borrow_mut() = Some(image);
        self.setNeedsDisplay(true);
        self.rebuild_elements();
    }

    pub fn set_boxes(&self, boxes: Vec<LetterBox>) {
        self.ivars().selected.borrow_mut().clear();
        self.ivars().previous.set(None);
        *self.ivars().boxes.borrow_mut() = boxes;
        self.setNeedsDisplay(true);
        self.rebuild_elements();
    }

    pub fn boxes(&self) -> Vec<LetterBox> {
        self.ivars().boxes.borrow().clone()
    }

    /// Select one box (or none), and remember the box pressed before it.
    pub fn select(&self, index: Option<usize>) {
        let last = self.selected();
        match index {
            Some(index) => {
                if last != Some(index) {
                    self.ivars().previous.set(last);
                }
                *self.ivars().selected.borrow_mut() = vec![index];
            }
            None => {
                self.ivars().previous.set(None);
                self.ivars().selected.borrow_mut().clear();
            }
        }
        self.changed();
    }

    /// Shift-press: add a box to the selection, or take it out again.
    fn extend_selection(&self, index: usize) {
        {
            let mut selected = self.ivars().selected.borrow_mut();
            if let Some(at) = selected.iter().position(|&i| i == index) {
                selected.remove(at);
            } else {
                selected.push(index);
            }
        }
        self.changed();
    }

    /// The boxes or the selection changed: redraw, list again, and notify the app.
    fn changed(&self) {
        self.setNeedsDisplay(true);
        self.rebuild_elements();
        self.tell_app();
    }

    /// What the canvas holds, for the accessibility tree and for a test: which
    /// picture, and how many boxes.
    pub fn describe(&self) -> String {
        let picture = self
            .ivars()
            .picture
            .borrow()
            .clone()
            .unwrap_or_else(|| "-".to_owned());
        ids::canvas_value_with_ink(
            &picture,
            self.ivars().boxes.borrow().len(),
            self.ivars().ink.get(),
        )
    }

    /// The boxes are elements in their own right, so that a screen reader reads
    /// them and a test can see which letters the picture holds without pixels.
    fn rebuild_elements(&self) {
        let boxes = self.ivars().boxes.borrow();
        let selected = self.ivars().selected.borrow();
        let mut children: Vec<Retained<AnyObject>> = Vec::with_capacity(boxes.len());
        for (index, boxed) in boxes.iter().enumerate() {
            let value = NSString::from_str(&ids::box_value(
                &boxed.letter,
                boxed.x,
                boxed.y,
                boxed.w,
                boxed.h,
            ));
            let element = BoxElement::new(self, index);
            // SAFETY: the role is a constant that AppKit exports, and the frame is
            // in this view's own space, which is what the setter expects.
            element.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
            element.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::box_id(index))));
            element.setAccessibilityLabel(Some(&value));
            // SAFETY: an NSString is a valid accessibility value.
            unsafe { element.setAccessibilityValue(Some(&value)) };
            let fit = Fit::of(self.ivars().size.get(), self.bounds().size);
            element.setAccessibilityFrameInParentSpace(
                fit.to_canvas(boxed, self.bounds().size.height),
            );
            element.setAccessibilitySelected(selected.contains(&index));
            children.push(Retained::<AnyObject>::from(element));
        }
        drop(selected);
        drop(boxes);
        let array: Retained<objc2_foundation::NSArray<AnyObject>> =
            objc2_foundation::NSArray::from_retained_slice(&children);
        // SAFETY: an array of accessibility elements is what the setter expects.
        unsafe { self.setAccessibilityChildren(Some(&array)) };
        let described = NSString::from_str(&self.describe());
        // SAFETY: as above, an NSString is a valid accessibility value.
        unsafe { self.setAccessibilityValue(Some(&described)) };
    }

    fn draw(&self, ctx: &CGContext) {
        NSColor::whiteColor().set();
        let ground = NSBezierPath::bezierPathWithRect(NSRect::new(
            NSPoint::new(0.0, 0.0),
            self.bounds().size,
        ));
        ground.fill();
        let bounds = self.bounds();
        let fit = Fit::of(self.ivars().size.get(), bounds.size);
        if let Some(image) = self.ivars().image.borrow().as_ref() {
            let (w, h) = self.ivars().size.get();
            let rect = CGRect::new(
                NSPoint::new(fit.dx, fit.dy),
                NSSize::new(w as f64 * fit.scale, h as f64 * fit.scale),
            );
            CGContext::draw_image(Some(ctx), rect, Some(image));
        }
        let selected = self.ivars().selected.borrow();
        for (index, boxed) in self.ivars().boxes.borrow().iter().enumerate() {
            let rect = fit.to_canvas(boxed, bounds.size.height);
            let is_selected = selected.contains(&index);
            let colour = if is_selected {
                NSColor::controlAccentColor()
            } else {
                NSColor::systemRedColor()
            };
            colour.set();
            let path = NSBezierPath::bezierPathWithRect(rect);
            path.setLineWidth(if is_selected { 2.0 } else { 1.0 });
            path.stroke();
            if !boxed.letter.is_empty() {
                draw_letter(&boxed.letter, rect, &colour);
            }
        }
        drop(selected);
        // Draw the box being dragged where it will land if the person releases it now.
        if let (Some(press), Some(to)) = (self.ivars().press.get(), self.ivars().drag_to.get())
            && let Some(index) = press.on
            && let Some(boxed) = self.ivars().boxes.borrow().get(index)
        {
            let ghost = dragged(boxed, press, to);
            NSColor::controlAccentColor().set();
            let path = NSBezierPath::bezierPathWithRect(fit.to_canvas(&ghost, bounds.size.height));
            path.setLineWidth(2.0);
            let dashes = [4.0, 3.0];
            // SAFETY: the pattern is two lengths, read for the call only.
            unsafe { path.setLineDash_count_phase(dashes.as_ptr(), 2, 0.0) };
            path.stroke();
        }
    }

    /// Notify the app that the boxes changed, so that its letter field and
    /// status line can follow the picture.
    fn tell_app(&self) {
        let Some(app) = self
            .ivars()
            .target
            .borrow()
            .as_ref()
            .and_then(ObjcWeak::load)
        else {
            return;
        };
        app.boxes_changed();
    }

    /// The path of the picture, as the boxes file names it.
    pub fn picture_path(&self) -> Option<String> {
        self.ivars().picture.borrow().clone()
    }

    /// The box pressed last, if any: the box that a letter goes to.
    pub fn selected(&self) -> Option<usize> {
        self.ivars().selected.borrow().last().copied()
    }

    /// Every selected box, in the order that they were pressed.
    pub fn selection(&self) -> Vec<usize> {
        self.ivars().selected.borrow().clone()
    }

    /// The box pressed before the current one, when one box is selected.
    pub fn previous(&self) -> Option<usize> {
        let selected = self.ivars().selected.borrow();
        (selected.len() == 1)
            .then(|| self.ivars().previous.get())
            .flatten()
            .filter(|p| !selected.contains(p))
    }

    /// The letter of one box.
    pub fn letter(&self, index: usize) -> Option<String> {
        self.ivars()
            .boxes
            .borrow()
            .get(index)
            .map(|b| b.letter.clone())
    }

    /// Set the letter of one box.
    pub fn set_letter(&self, index: usize, letter: &str) {
        if let Some(boxed) = self.ivars().boxes.borrow_mut().get_mut(index) {
            boxed.letter = letter.to_owned();
        }
        self.setNeedsDisplay(true);
        self.rebuild_elements();
    }

    /// The position of one box, as the place field shows it.
    pub fn place(&self, index: usize) -> Option<String> {
        self.ivars().boxes.borrow().get(index).map(LetterBox::place)
    }

    /// Put one box where `placed` puts it, select it, and report where it went.
    fn place_box(&self, index: usize, placed: LetterBox) {
        let line = ids::placed_line(index + 1, placed.x, placed.y, placed.w, placed.h);
        if let Some(boxed) = self.ivars().boxes.borrow_mut().get_mut(index) {
            *boxed = placed;
        } else {
            return;
        }
        *self.ivars().selected.borrow_mut() = vec![index];
        *self.ivars().note.borrow_mut() = Some(line);
        self.changed();
    }

    /// Move or reshape one box to a place typed as x,y,w,h. A place that is
    /// only half typed does nothing.
    pub fn set_place(&self, index: usize, typed: &str) {
        let Some((x, y, w, h)) = ids::parse_box_place(typed) else {
            return;
        };
        if let Some(boxed) = self.ivars().boxes.borrow_mut().get_mut(index) {
            if (boxed.x, boxed.y, boxed.w, boxed.h) == (x, y, w, h) {
                return;
            }
            let dy = y - boxed.y;
            *boxed = LetterBox {
                x,
                y,
                w,
                h,
                baseline: boxed.baseline.map(|b| b + dy),
                ..boxed.clone()
            };
        }
        self.setNeedsDisplay(true);
        self.rebuild_elements();
    }

    /// Move the selected box by one keyboard nudge.
    fn nudge(&self, dx: f64, dy: f64) -> bool {
        let Some(index) = self.selected() else {
            *self.ivars().note.borrow_mut() = Some(tr!("Press a box first, then move it.").into());
            self.tell_app();
            return true;
        };
        let placed = self
            .ivars()
            .boxes
            .borrow()
            .get(index)
            .map(|b| b.moved(dx, dy));
        if let Some(placed) = placed {
            self.place_box(index, placed);
        }
        true
    }

    /// What the canvas last did on its own, returned only once.
    pub fn take_note(&self) -> Option<String> {
        self.ivars().note.borrow_mut().take()
    }

    /// Join `first` and `second` into one box at the position of `first` in the
    /// reading order, and keep the letter of `first`. The returned text is for
    /// the status line.
    fn merge(&self, first: usize, second: usize) -> String {
        let (kept, letter, count) = {
            let mut boxes = self.ivars().boxes.borrow_mut();
            let (Some(a), Some(b)) = (boxes.get(first), boxes.get(second)) else {
                return tr!("That box is gone.").to_string();
            };
            let union = a.union(b);
            let letter = union.letter.clone();
            let kept = first.min(second);
            boxes[kept] = union;
            boxes.remove(first.max(second));
            (kept, letter, boxes.len())
        };
        *self.ivars().selected.borrow_mut() = vec![kept];
        self.ivars().previous.set(None);
        ids::merged_line(&letter, count)
    }

    /// Merge the selected boxes: the two or more boxes pressed with Shift held,
    /// or the selected box and the box pressed before it.
    pub fn merge_selected(&self) -> Result<String, String> {
        let selected = self.selection();
        let pair = match selected.as_slice() {
            [first, second, ..] => (*first, *second),
            [only] => match self.previous() {
                Some(previous) => (previous, *only),
                None => {
                    return Err(tr!(
                        "Press the other box too, then Merge: the first pressed keeps its letter."
                    )
                    .to_string());
                }
            },
            [] => return Err(tr!("Press two boxes first, then Merge.").to_string()),
        };
        let mut message = self.merge(pair.0, pair.1);
        // More than two are selected: fold the rest in one at a time, and note
        // that every removal shifts the indices above it.
        let mut rest: Vec<usize> = selected.iter().skip(2).copied().collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        for index in rest {
            let kept = self.selected().unwrap_or(0);
            if index != kept {
                message = self.merge(kept, index);
            }
        }
        self.changed();
        Ok(message)
    }

    /// Remove the selected boxes.
    pub fn delete_selected(&self) -> Result<String, String> {
        let mut selected = self.selection();
        if selected.is_empty() {
            return Err(tr!("Press the box to remove first.").to_string());
        }
        selected.sort_unstable_by(|a, b| b.cmp(a));
        selected.dedup();
        let removed = selected.len();
        let count = {
            let mut boxes = self.ivars().boxes.borrow_mut();
            for index in selected {
                if index < boxes.len() {
                    boxes.remove(index);
                }
            }
            boxes.len()
        };
        self.ivars().selected.borrow_mut().clear();
        self.ivars().previous.set(None);
        self.changed();
        Ok(ids::deleted_line(removed, count))
    }

    /// A key on the canvas: one character names the selected box, and Delete
    /// removes it. The canvas does not handle any other key.
    fn handle_key(&self, event: &NSEvent) -> bool {
        let flags = event.modifierFlags();
        if flags.contains(NSEventModifierFlags::Command)
            || flags.contains(NSEventModifierFlags::Control)
        {
            return false;
        }
        // The arrows move the selected box by a pixel, or by ten with Shift
        // held, as they nudge a selection in any drawing app. They do the same
        // with Option, so that the key combination is the same in both apps.
        let step = if flags.contains(NSEventModifierFlags::Shift) {
            10.0
        } else {
            1.0
        };
        match event.keyCode() {
            123 => return self.nudge(-step, 0.0),
            124 => return self.nudge(step, 0.0),
            125 => return self.nudge(0.0, step),
            126 => return self.nudge(0.0, -step),
            _ => {}
        }
        // Backspace and forward delete.
        if matches!(event.keyCode(), 51 | 117) {
            let message = match self.delete_selected() {
                Ok(message) | Err(message) => message,
            };
            *self.ivars().note.borrow_mut() = Some(message);
            self.tell_app();
            return true;
        }
        let typed = event
            .characters()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let mut chars = typed.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return false;
        };
        if ch.is_control() || ch.is_whitespace() {
            return false;
        }
        let Some(index) = self.selected() else {
            *self.ivars().note.borrow_mut() =
                Some(tr!("Press a box first, then type its letter.").into());
            self.tell_app();
            return true;
        };
        self.set_letter(index, &ch.to_string());
        *self.ivars().note.borrow_mut() = Some(trf!("Box {} is `{}`.", index + 1, ch));
        self.tell_app();
        true
    }

    pub fn set_target(&self, target: &Retained<Delegate>) {
        *self.ivars().target.borrow_mut() = Some(ObjcWeak::from(target));
    }
}

/// Draw the letter of the box in its top left corner, on a pad of the colour of
/// the box, so that it stays readable over ink.
fn draw_letter(letter: &str, rect: NSRect, colour: &NSColor) {
    let text = NSString::from_str(letter);
    let font = NSFont::boldSystemFontOfSize(12.0);
    let white = NSColor::whiteColor();
    // The attribute names are the AppKit names NSFontAttributeName and
    // NSForegroundColorAttributeName, whose values are these strings.
    let attributes: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
        &[ns_string!("NSFont"), ns_string!("NSColor")],
        &[&*font, &*white],
    );
    // SAFETY: the attributes are a font and a colour under their own keys,
    // which is what string drawing reads.
    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
    let pad = NSRect::new(
        NSPoint::new(
            rect.origin.x,
            rect.origin.y + rect.size.height - size.height,
        ),
        NSSize::new(size.width + 6.0, size.height),
    );
    colour.set();
    NSBezierPath::bezierPathWithRect(pad).fill();
    // SAFETY: as above.
    unsafe {
        text.drawAtPoint_withAttributes(
            NSPoint::new(pad.origin.x + 3.0, pad.origin.y),
            Some(&attributes),
        );
    }
}

/// The picture at `path`, as pixels that the canvas can draw.
fn load_picture(path: &Path) -> Result<Retained<CGImage>, String> {
    let file = NSString::from_str(&path.display().to_string());
    let data = NSData::dataWithContentsOfFile(&file)
        .ok_or_else(|| tr!("the file could not be read").to_string())?;
    let rep = objc2_app_kit::NSBitmapImageRep::imageRepWithData(&data)
        .ok_or_else(|| tr!("this is not a picture the system can read").to_string())?;
    rep.CGImage()
        .ok_or_else(|| tr!("the picture carries no bitmap").to_string())
}

/// The window: a picture with boxes over it, the letter of the selected box,
/// and the commands that propose and import boxes.
#[derive(Debug)]
pub struct BoxesWindow {
    pub window: Retained<NSWindow>,
    pub canvas: Retained<BoxCanvas>,
    pub picture_field: Retained<NSTextField>,
    /// The letters of the sheet in reading order, which Propose uses to name
    /// the shapes of the ink.
    pub letters: Retained<NSTextField>,
    pub letter: Retained<NSTextField>,
    /// The place of the selected box, x,y,w,h. It is shown, and typing moves the box.
    pub place: Retained<NSTextField>,
    pub status: Retained<NSTextField>,
    /// The buttons that start a command, grey while one runs.
    propose: Retained<NSButton>,
    import: Retained<NSButton>,
    use_box: Retained<NSButton>,
    /// Show Ink: the canvas shows the picture's ink as the tracer reads it.
    show_ink: Retained<NSButton>,
    /// Beside the status line only while a command runs: a sign that it is
    /// working (and that the app has not hung), and Cancel, which asks it to
    /// stop.
    progress: Retained<NSProgressIndicator>,
    cancel: Retained<NSButton>,
    /// Whether the progress and Cancel are in the window now.
    working: Cell<bool>,
    /// The glyph that this window looks for a box for, when the editor opened
    /// it. The button that takes a box then gives it to that glyph as a
    /// tracing background, instead of importing a page.
    for_glyph: RefCell<Option<String>>,
}

impl BoxesWindow {
    /// Build the window. Its controls send their actions to `target`, which
    /// must respond to `chooseBoxesPicture:`, `proposeBoxes:`, `importBoxes:`,
    /// `saveBoxes:`, `mergeBoxes:`, `deleteBoxes:`, `takeBoxLetter:`,
    /// `cancelBoxesJob:` and `closeBoxes:`. Its canvas reports to the
    /// delegate.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, delegate: &Retained<Delegate>) -> Self {
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Import Letters from a Picture")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_WINDOW)));
        // A blackbox test drives this window through the accessibility tree,
        // which does not need the window to be visible (the app gives the front
        // back itself).
        if std::env::var("LOVELETTER_UI_TEST").is_ok() {
            window.setAlphaValue(0.0);
        }
        // This window has a content view of its own, so that nothing is
        // unwrapped and no panic needs to be ruled out.
        let content = NSView::new(mtm);
        window.setContentView(Some(&content));

        // Two rows sit under the picture: what is open (the picture and its
        // letters), and what to do with the boxes. The status line sits under
        // both.
        let y_commands = MARGIN + STATUS + 6.0;
        let y_picture = y_commands + ROW + 20.0;
        let canvas_bottom = y_picture + ROW + 12.0;

        let canvas = BoxCanvas::new(
            mtm,
            NSRect::new(
                NSPoint::new(MARGIN, canvas_bottom),
                NSSize::new(WIDTH - 2.0 * MARGIN, HEIGHT - canvas_bottom - MARGIN),
            ),
        );
        canvas.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_CANVAS)));
        canvas.set_target(delegate);
        content.addSubview(&canvas);

        let button = |title: &str, action: objc2::runtime::Sel, x: f64, y: f64| {
            // SAFETY: each selector is implemented by the application delegate,
            // which the target points at.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            button.setFrame(NSRect::new(
                NSPoint::new(x, y - 4.0),
                NSSize::new(BUTTON, ROW + 8.0),
            ));
            content.addSubview(&button);
            button
        };

        // The picture can be typed as well as chosen. A test cannot drive a
        // file dialog, and a path is easier to paste anyway.
        let picture_caption = crate::form::caption(
            mtm,
            tr!("Picture"),
            MARGIN,
            y_picture,
            60.0,
            NSTextAlignment::Left,
        );
        content.addSubview(&picture_caption);
        let picture_field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        picture_field.setFrame(NSRect::new(
            NSPoint::new(78.0, y_picture - 3.0),
            NSSize::new(190.0, ROW),
        ));
        picture_field
            .setPlaceholderString(Some(&NSString::from_str(tr!("a picture, or choose one"))));
        picture_field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_PICTURE)));
        content.addSubview(&picture_field);
        let open = button(
            tr!("Open Picture…"),
            sel!(chooseBoxesPicture:),
            276.0,
            y_picture,
        );
        open.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_OPEN)));
        // SAFETY: the selector is implemented by the application delegate.
        let show_ink = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Show Ink")),
                Some(target),
                Some(sel!(showBoxesInk:)),
                mtm,
            )
        };
        show_ink.setFrame(NSRect::new(
            NSPoint::new(394.0, y_picture - 2.0),
            NSSize::new(BUTTON, ROW),
        ));
        show_ink.setToolTip(Some(&NSString::from_str(tr!(
            "Show the picture's ink as the tracer reads it, without paper, stains or uneven light"
        ))));
        show_ink.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_SHOW_INK)));
        content.addSubview(&show_ink);

        // The letters of the sheet, in reading order. With them, Propose names
        // the shapes of the ink; without them, it leaves the names to the
        // person.
        let letters_caption = crate::form::caption(
            mtm,
            tr!("Letters"),
            386.0 + BUTTON + 16.0,
            y_picture,
            56.0,
            NSTextAlignment::Left,
        );
        content.addSubview(&letters_caption);
        let letters = NSTextField::textFieldWithString(ns_string!(""), mtm);
        letters.setFrame(NSRect::new(
            NSPoint::new(386.0 + BUTTON + 76.0, y_picture - 3.0),
            NSSize::new(190.0, ROW),
        ));
        letters.setPlaceholderString(Some(&NSString::from_str(tr!(
            "the letters, in reading order"
        ))));
        letters.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_LETTERS)));
        content.addSubview(&letters);

        // Where the selected box is, as x,y,w,h in the pixels of the picture.
        // It is filled in when a box is pressed, and typing moves or reshapes
        // the box exactly, as `boxes set --box` does.
        let place_x = 386.0 + BUTTON + 76.0 + 198.0;
        let place_caption = crate::form::caption(
            mtm,
            tr!("Box at"),
            place_x,
            y_picture,
            54.0,
            NSTextAlignment::Left,
        );
        content.addSubview(&place_caption);
        let place = NSTextField::textFieldWithString(ns_string!(""), mtm);
        place.setFrame(NSRect::new(
            NSPoint::new(place_x + 58.0, y_picture - 3.0),
            NSSize::new(WIDTH - MARGIN - place_x - 58.0, ROW),
        ));
        place.setPlaceholderString(Some(&NSString::from_str(tr!(
            "x,y,w,h of the selected box"
        ))));
        place.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_PLACE)));
        // Leaving the field moves the box, as leaving the letter field names
        // it. The same action handles both.
        // SAFETY: the selector is implemented by the application delegate.
        unsafe {
            place.setTarget(Some(target));
            place.setAction(Some(sel!(takeBoxLetter:)));
        }
        content.addSubview(&place);

        let letter_caption = crate::form::caption(
            mtm,
            tr!("Letter"),
            MARGIN,
            y_commands,
            50.0,
            NSTextAlignment::Left,
        );
        content.addSubview(&letter_caption);
        let letter = NSTextField::textFieldWithString(ns_string!(""), mtm);
        letter.setFrame(NSRect::new(
            NSPoint::new(70.0, y_commands - 3.0),
            NSSize::new(50.0, ROW),
        ));
        letter.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_LETTER)));
        // Leaving the field (Return, or a press on the picture) names the box
        // at once, so that pressing another box cannot lose what was typed.
        // SAFETY: the selector is implemented by the application delegate.
        unsafe {
            letter.setTarget(Some(target));
            letter.setAction(Some(sel!(takeBoxLetter:)));
        }
        content.addSubview(&letter);

        let mut x = 134.0;
        let mut next = |title: &str, action: objc2::runtime::Sel, id: &str| {
            let b = button(title, action, x, y_commands);
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            x += BUTTON + 8.0;
            b
        };
        let propose = next(
            tr!("Propose Boxes"),
            sel!(proposeBoxes:),
            ids::BOXES_ANNOTATE,
        );
        let _merge = next(tr!("Merge"), sel!(mergeBoxes:), ids::BOXES_MERGE);
        let _delete = next(tr!("Delete Box"), sel!(deleteBoxes:), ids::BOXES_DELETE);
        let import = next(tr!("Import"), sel!(importBoxes:), ids::BOXES_IMPORT);
        let _save = next(tr!("Save Boxes"), sel!(saveBoxes:), ids::BOXES_SAVE);
        let use_box = next(
            tr!("Use Box for Glyph"),
            sel!(useBoxesForTracing:),
            ids::BOXES_USE,
        );
        let _close = next(tr!("Close"), sel!(closeBoxes:), ids::BOXES_CLOSE);

        // The status line, with room at its right for the spinner and Cancel
        // that a running command puts there.
        let status = NSTextField::labelWithString(
            &NSString::from_str(tr!(
                "Open a picture, drag a box round a letter, and say what it is."
            )),
            mtm,
        );
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN - 2.0),
            NSSize::new(WIDTH - 2.0 * MARGIN - BUTTON - SPINNER - 24.0, STATUS),
        ));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_STATUS)));
        content.addSubview(&status);

        // How far a command got is not known while it runs, so the spinner
        // shows only that it is working. The spinner and Cancel join the window
        // when a command starts and leave when it answers (`show_working`,
        // `show_done`), so their presence alone carries the information.
        let progress = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(WIDTH - MARGIN - BUTTON - SPINNER - 12.0, MARGIN + 1.0),
                NSSize::new(SPINNER, SPINNER),
            ),
        );
        progress.setStyle(NSProgressIndicatorStyle::Spinning);
        progress.setIndeterminate(true);
        progress.setControlSize(NSControlSize::Small);
        progress.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_PROGRESS)));
        // SAFETY: the selector is implemented by the application delegate.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelBoxesJob:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON, MARGIN - 8.0),
            NSSize::new(BUTTON, ROW + 8.0),
        ));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::BOXES_CANCEL)));

        Self {
            window,
            canvas,
            picture_field,
            letters,
            letter,
            place,
            status,
            propose,
            import,
            use_box,
            show_ink,
            progress,
            cancel,
            working: Cell::new(false),
            for_glyph: RefCell::new(None),
        }
    }

    /// A command started. The status line shows what it is doing, the spinner
    /// and Cancel appear beside it, and the buttons that start a command turn
    /// grey until it answers.
    pub fn show_working(&self, line: &str) {
        self.say(line);
        self.progress
            .setAccessibilityLabel(Some(&NSString::from_str(line)));
        for button in [&self.propose, &self.import, &self.use_box, &self.show_ink] {
            button.setEnabled(false);
        }
        self.cancel.setEnabled(true);
        if !self.working.replace(true)
            && let Some(content) = self.window.contentView()
        {
            content.addSubview(&self.progress);
            content.addSubview(&self.cancel);
            // SAFETY: plain message to a progress indicator we own.
            unsafe { self.progress.startAnimation(None) };
        }
    }

    /// Cancel was pressed. The command is asked to stop, and Cancel turns grey
    /// until the command answers, which tells whether it could stop.
    pub fn show_stopping(&self) {
        self.say(tr!("Stopping\u{2026}"));
        self.cancel.setEnabled(false);
    }

    /// The command answered. The spinner and Cancel go away, the buttons come
    /// back, and the status line reports what became of the command.
    pub fn show_done(&self, message: &str) {
        if self.working.replace(false) {
            // SAFETY: plain message to a progress indicator we own.
            unsafe { self.progress.stopAnimation(None) };
            self.progress.removeFromSuperview();
            self.cancel.removeFromSuperview();
        }
        for button in [&self.propose, &self.import, &self.use_box, &self.show_ink] {
            button.setEnabled(true);
        }
        self.say(message);
    }

    /// Whether Show Ink is ticked.
    pub fn wants_ink(&self) -> bool {
        self.show_ink.state() == objc2_app_kit::NSControlStateValueOn
    }

    /// Show what Show Ink asks for: the ink that `boxes ink` wrote for the
    /// open picture, or the picture itself. With no ink written for this
    /// picture yet, the switch goes off and the picture stays.
    pub fn follow_ink(&self) {
        let Some(picture) = self.canvas.picture_path().map(std::path::PathBuf::from) else {
            self.show_ink
                .setState(objc2_app_kit::NSControlStateValueOff);
            return;
        };
        let ink = loveletter_ui_ids::boxes::ink_file(&picture);
        let wanted = self.wants_ink() && ink.is_file();
        if !wanted {
            self.show_ink
                .setState(objc2_app_kit::NSControlStateValueOff);
        }
        let shown = if wanted { &ink } else { &picture };
        if let Ok(image) = load_picture(shown) {
            self.canvas.show_image(image, wanted);
        }
    }

    /// Open a picture in the window, and the boxes file beside it when it has
    /// one, so that a correction can be continued later.
    pub fn open_picture(&self, path: &Path) -> Result<(), String> {
        let image = load_picture(path)?;
        self.canvas.set_picture(Some(path), Some(image));
        let beside = path.with_extension("boxes.json");
        if beside.is_file() {
            let (picture, boxes) = read_boxes_file(&beside)?;
            self.canvas
                .set_picture(Some(&picture), Some(load_picture(&picture)?));
            self.canvas.set_boxes(boxes);
            self.say(&trf!(
                "{} boxes loaded from {}",
                self.canvas.boxes().len(),
                beside.display()
            ));
        } else {
            self.canvas.set_boxes(Vec::new());
            self.say(tr!(
                "No boxes yet: drag round a letter, or press Propose Boxes."
            ));
        }
        // Show Ink stays on for a picture whose ink was written already.
        self.follow_ink();
        Ok(())
    }

    /// Point this window at one glyph. The selected box then becomes the
    /// tracing background of that glyph instead of a page import.
    pub fn set_for_glyph(&self, name: Option<&str>) {
        *self.for_glyph.borrow_mut() = name.map(|n| n.to_owned());
        let message = match name {
            Some(name) => {
                trf!(
                    "Box the letter for `{}` on the picture, then Use Box for Glyph.",
                    name
                )
            }
            None => {
                tr!("Open a picture, drag a box round a letter, and say what it is.").to_string()
            }
        };
        self.say(&message);
    }

    /// The glyph that this window looks for a box for, if any.
    pub fn target_glyph(&self) -> Option<String> {
        self.for_glyph.borrow().clone()
    }

    /// The picture typed into the field, if any: what Open should take.
    pub fn typed_picture(&self) -> Option<PathBuf> {
        let typed = self.picture_field.stringValue().to_string();
        let typed = typed.trim();
        (!typed.is_empty()).then(|| PathBuf::from(typed))
    }

    /// The letters of the sheet as typed, without the spaces that a person
    /// puts between them.
    pub fn typed_letters(&self) -> String {
        self.letters
            .stringValue()
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    /// Put the chosen picture in the field, so that what is open is visible.
    pub fn show_picture_path(&self, path: &Path) {
        self.picture_field
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    pub fn say(&self, text: &str) {
        self.status.setStringValue(&NSString::from_str(text));
    }

    /// The boxes file that the work on this picture belongs in.
    pub fn boxes_file(&self) -> Option<PathBuf> {
        let picture = self.canvas.picture_path()?;
        Some(Path::new(&picture).with_extension("boxes.json"))
    }

    /// Put the letter typed for the selected box into it. The field is what a
    /// person or a test types into. The place typed for the box goes with it,
    /// so that Import finds a box that was moved by typing at its new place.
    pub fn take_letter(&self) {
        let typed = self.letter.stringValue().to_string();
        let Some(index) = self.canvas.selected() else {
            return;
        };
        if self.canvas.letter(index).as_deref() != Some(typed.as_str()) {
            self.canvas.set_letter(index, &typed);
        }
        let place = self.place.stringValue().to_string();
        if self.canvas.place(index).as_deref() != Some(place.as_str()) {
            self.canvas.set_place(index, &place);
        }
    }

    /// Show the letter of the selected box in the field.
    pub fn show_letter(&self) {
        let text = self
            .canvas
            .selected()
            .and_then(|i| self.canvas.letter(i))
            .unwrap_or_default();
        if self.letter.stringValue().to_string() != text {
            self.letter.setStringValue(&NSString::from_str(&text));
        }
        let place = self
            .canvas
            .selected()
            .and_then(|i| self.canvas.place(i))
            .unwrap_or_default();
        if self.place.stringValue().to_string() != place {
            self.place.setStringValue(&NSString::from_str(&place));
        }
    }

    /// The canvas changed on its own (a press, a key, a drop). Follow it in the
    /// letter field, and report what happened or what is selected.
    pub fn boxes_changed(&self) {
        self.show_letter();
        if let Some(note) = self.canvas.take_note() {
            self.say(&note);
            return;
        }
        let count = self.canvas.boxes().len();
        let selection = self.canvas.selection();
        match (selection.as_slice(), self.canvas.previous()) {
            ([], _) => {}
            ([only], Some(previous)) => self.say(&trf!(
                "Box {} of {} selected: type its letter. Merge joins it with box {}.",
                only + 1,
                count,
                previous + 1
            )),
            ([only], None) => self.say(&trf!(
                "Box {} of {} selected: type its letter.",
                only + 1,
                count
            )),
            (many, _) => self.say(&trf!(
                "{} boxes selected. Merge joins them; box {} keeps its letter.",
                many.len(),
                many[0] + 1
            )),
        }
    }
}
