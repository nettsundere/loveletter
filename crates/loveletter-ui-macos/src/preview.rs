//! The preview strip's canvas: one line of text drawn with the font, from
//! the same `Scene` the CLI's `render text` rasterizes. Its accessibility
//! value names the layout it shows, so a test can match it against the CLI.

use loveletter_ui_text::tr;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use loveletter_font::Axis;
use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSAccessibilityImageRole, NSGraphicsContext,
    NSSlider, NSTextField, NSView,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};

use crate::cell::draw_scene;

#[derive(Debug, Default)]
pub struct PreviewIvars {
    scene: RefCell<Option<Scene>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling the
    // designated initialiser, which `new` does; no Drop impl.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = PreviewIvars]
    #[derive(Debug)]
    pub struct PreviewView;

    impl PreviewView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(gc) = NSGraphicsContext::currentContext() else {
                return;
            };
            let ctx = gc.CGContext();
            let scene = self.ivars().scene.borrow();
            if let Some(scene) = scene.as_ref() {
                draw_scene(&ctx, scene, self.bounds());
            }
        }
    }
);

impl PreviewView {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::named(mtm, frame, ids::PREVIEW_VIEW, tr!("Preview"));
        this.set_scene(None, "-");
        this
    }

    /// The same canvas under another name. A sheet that draws text in the
    /// font (the Kerning Check's pair and words) gives the canvas its own
    /// name, and describes what it draws through [`PreviewView::show`].
    pub fn named(mtm: MainThreadMarker, frame: NSRect, id: &str, label: &str) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PreviewIvars::default());
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        this.setAccessibilityLabel(Some(&NSString::from_str(label)));
        this.setAccessibilityRole(Some(image_role()));
        this.setAccessibilityElement(true);
        this
    }

    /// Show `scene`, which draws the layout that `layout_sha` names.
    pub fn set_scene(&self, scene: Option<Scene>, layout_sha: &str) {
        self.show(scene, &ids::preview_value(layout_sha));
    }

    /// How wide and how tall the ink of the scene shown is, in font units.
    /// `None` while the canvas shows nothing.
    pub fn ink_size(&self) -> Option<(f64, f64)> {
        self.ivars().scene.borrow().as_ref().map(|scene| {
            let ink = loveletter_render::ink_frame(scene);
            (ink.width(), ink.height())
        })
    }

    /// Show `scene`, with `value` as the accessible value that describes
    /// what it draws.
    pub fn show(&self, scene: Option<Scene>, value: &str) {
        *self.ivars().scene.borrow_mut() = scene;
        let value = NSString::from_str(value);
        // SAFETY: an NSString is a valid accessibility value; the view owns a copy.
        unsafe { self.setAccessibilityValue(Some(&value)) };
        self.setNeedsDisplay(true);
    }
}

/// The accessibility role of a drawn glyph or line: an image.
fn image_role() -> &'static objc2_app_kit::NSAccessibilityRole {
    // SAFETY: a constant string exported by AppKit, valid for the process lifetime.
    unsafe { NSAccessibilityImageRole }
}

/// Height of one axis row, and how wide its name label is.
const AXIS_ROW_HEIGHT: f64 = 24.0;
const AXIS_LABEL_WIDTH: f64 = 72.0;

/// One axis's slider and its name label, stacked as a row.
#[derive(Debug)]
struct AxisRow {
    name: String,
    label: Retained<NSTextField>,
    slider: Retained<NSSlider>,
}

/// What runs when a slider moves: the strip itself is handed over so the
/// caller can read the new location.
type OnChange = Box<dyn Fn(&AxisSliders)>;

/// One slider per axis, stacked inside this view. Dragging a slider calls the
/// callback handed to `new`, so the shell can re-layout the preview at the
/// new location; `location` reads the sliders back.
pub struct AxisSlidersIvars {
    /// One row per axis, in the font's order.
    rows: RefCell<Vec<AxisRow>>,
    /// The accessibility identifier of one axis's slider, from its name: the
    /// preview strip and the editor each name theirs.
    axis_id: fn(&str) -> String,
    /// Called with the strip when any slider moves.
    on_change: RefCell<Option<OnChange>>,
    /// True once the person has dragged a slider; until then the sliders
    /// only mirror the axes and must not override the master picker.
    touched: Cell<bool>,
}

// The callback is a closure, which is not `Debug`, so the derive would fail.
impl std::fmt::Debug for AxisSlidersIvars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AxisSlidersIvars")
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling the
    // designated initialiser, which `new` does; no Drop impl.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = AxisSlidersIvars]
    #[derive(Debug)]
    pub struct AxisSliders;

    impl AxisSliders {
        /// A slider moved: tell the shell to re-layout the preview.
        #[unsafe(method(axisChanged:))]
        fn axis_changed(&self, _sender: Option<&AnyObject>) {
            self.ivars().touched.set(true);
            if let Some(on_change) = self.ivars().on_change.borrow().as_ref() {
                on_change(self);
            }
        }
    }
);

// Wired into the preview strip by `app::build_main_window`, which owns the
// window layout; until then the compiler sees the shell-side entry points
// as unused.
#[allow(dead_code)]
impl AxisSliders {
    /// The preview strip's sliders: an empty strip, ready for `rebuild`.
    /// `on_change` runs on the main thread whenever a slider moves.
    pub fn new(mtm: MainThreadMarker, frame: NSRect, on_change: Box<dyn Fn()>) -> Retained<Self> {
        Self::new_named(
            mtm,
            frame,
            ids::PREVIEW_AXES,
            ids::preview_axis,
            Box::new(move |_| on_change()),
        )
    }

    /// How tall a strip of `axes` rows is.
    pub fn height_for(axes: usize) -> f64 {
        f64::from(u32::try_from(axes).unwrap_or(0)) * AXIS_ROW_HEIGHT
    }

    /// How many axes the strip has a slider for.
    pub fn rows(&self) -> usize {
        self.ivars().rows.borrow().len()
    }

    /// The same strip under another name: `container_id` for the strip and
    /// `axis_id` for each slider, so the editor's sliders are told apart
    /// from the preview's.
    pub fn new_named(
        mtm: MainThreadMarker,
        frame: NSRect,
        container_id: &str,
        axis_id: fn(&str) -> String,
        on_change: OnChange,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AxisSlidersIvars {
            rows: RefCell::new(Vec::new()),
            axis_id,
            on_change: RefCell::new(Some(on_change)),
            touched: Cell::new(false),
        });
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        // A group in the accessibility tree, so that VoiceOver names the
        // sliders' strip and a test finds it; a plain view is left out of
        // the tree, label and identifier with it (item 409).
        this.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        this.setAccessibilityIdentifier(Some(&NSString::from_str(container_id)));
        this.setAccessibilityLabel(Some(&NSString::from_str(tr!("Interpolation"))));
        this
    }

    /// One slider per axis, replacing whatever is there. A value an axis
    /// still has is kept; a new axis starts at its default.
    pub fn rebuild(&self, axes: &[Axis]) {
        let mut rows = self.ivars().rows.borrow_mut();
        let kept: BTreeMap<String, f64> = rows
            .iter()
            .map(|row| (row.name.clone(), row.slider.doubleValue()))
            .collect();
        for row in rows.iter() {
            row.label.removeFromSuperview();
            row.slider.removeFromSuperview();
        }
        rows.clear();
        let width = self.frame().size.width;
        for (index, axis) in axes.iter().enumerate() {
            let y = f64::from(u32::try_from(index).unwrap_or(0)) * AXIS_ROW_HEIGHT;
            let label = NSTextField::labelWithString(&NSString::from_str(&axis.name), self.mtm());
            label.setFrame(NSRect::new(
                NSPoint::new(0.0, y + 3.0),
                NSSize::new(AXIS_LABEL_WIDTH, 17.0),
            ));
            let slider = NSSlider::initWithFrame(
                NSSlider::alloc(self.mtm()),
                NSRect::new(
                    NSPoint::new(AXIS_LABEL_WIDTH + 6.0, y),
                    NSSize::new((width - AXIS_LABEL_WIDTH - 6.0).max(40.0), 24.0),
                ),
            );
            slider.setMinValue(axis.minimum);
            slider.setMaxValue(axis.maximum);
            slider.setContinuous(true);
            slider.setDoubleValue(kept.get(&axis.name).copied().unwrap_or(axis.default));
            slider.setAccessibilityIdentifier(Some(&NSString::from_str(&(self.ivars().axis_id)(
                &axis.name,
            ))));
            slider.setAccessibilityLabel(Some(&NSString::from_str(&axis.name)));
            // SAFETY: `axisChanged:` is implemented above; the slider's target
            // (self) outlives it because the shell holds both.
            unsafe {
                slider.setTarget(Some(self));
                slider.setAction(Some(sel!(axisChanged:)));
            }
            self.addSubview(&label);
            self.addSubview(&slider);
            rows.push(AxisRow {
                name: axis.name.clone(),
                label,
                slider,
            });
        }
    }

    /// The location that the sliders show, axis by axis.
    pub fn location(&self) -> BTreeMap<String, f64> {
        self.ivars()
            .rows
            .borrow()
            .iter()
            .map(|row| (row.name.clone(), row.slider.doubleValue()))
            .collect()
    }

    /// Whether the person has dragged a slider; until then the sliders just
    /// mirror the axes and must not override the master picker.
    pub fn touched(&self) -> bool {
        self.ivars().touched.get()
    }
}
