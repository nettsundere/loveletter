//! One cell of the specimen grid: the shape of the glyph, drawn from the
//! shared `Scene`, with its name and status underneath.
//!
//! The name label has `glyph-cell-<name>` as its accessibility identifier and
//! `<name> <status>` as its value. The shape view has `glyph-cell-<name>-view`
//! and `outline:<sha>`, so that a blackbox test can prove which outline was
//! drawn without looking at pixels.

use std::cell::RefCell;

use kurbo::{Affine, PathEl, Rect};
use loveletter_render::{DrawCmd, Paint, Role, Scene};
use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSAccessibilityImageRole, NSAutoresizingMaskOptions,
    NSCollectionViewItem, NSColor, NSFont, NSGraphicsContext, NSMenu, NSMenuItem,
    NSMenuItemValidation, NSPasteboard, NSPasteboardTypeString, NSTextAlignment, NSTextField,
    NSView,
};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions, CGMutablePath, kCGColorSpaceSRGB,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, ns_string,
};

pub const CELL_WIDTH: f64 = 124.0;
pub const CELL_HEIGHT: f64 = 120.0;
const LABEL_HEIGHT: f64 = 18.0;
pub const PADDING: f64 = 8.0;
const BADGE_WIDTH: f64 = 48.0;

/// What a cell shows, apart from its drawing. The scene is built only when
/// the cell is made (the grid asks for the cells on screen, not for every
/// cell), from the font that the overview keeps beside these.
#[derive(Debug, Clone)]
pub struct CellContent {
    pub name: String,
    /// The first code point of the glyph, as a character (empty for a glyph
    /// with none), so that a right-click can copy the character itself.
    pub character: String,
    pub identifier: String,
    pub text: String,
    pub placeholder: bool,
    pub outline_sha: String,
    /// The badge on the cell, when it has one: its identifier, its text (the
    /// feature tag of an alternate, the locale of a regional form, or the
    /// locales that a base has forms for), and what a screen reader announces
    /// for it, as `loveletter_ui_ids::glyph_cell_badge` gives them.
    pub badge: Option<(String, String, String)>,
}

#[derive(Debug, Default)]
pub struct CellViewIvars {
    scene: RefCell<Option<Scene>>,
    placeholder: RefCell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling the
    // designated initialiser, which `new` does; no Drop impl.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = CellViewIvars]
    #[derive(Debug)]
    pub struct GlyphCellView;

    impl GlyphCellView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }
    }
);

impl GlyphCellView {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CellViewIvars::default());
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_content(&self, content: &CellContent, scene: &Scene) {
        *self.ivars().scene.borrow_mut() = Some(scene.clone());
        *self.ivars().placeholder.borrow_mut() = content.placeholder;
        self.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::glyph_cell_view(
            &content.name,
        ))));
        let value = NSString::from_str(&ids::outline_value(&content.outline_sha));
        // SAFETY: an NSString is a valid accessibility value; the view owns a copy.
        unsafe { self.setAccessibilityValue(Some(&value)) };
        self.setAccessibilityRole(Some(image_role()));
        self.setAccessibilityElement(true);
        self.setNeedsDisplay(true);
    }

    fn draw(&self) {
        let Some(gc) = NSGraphicsContext::currentContext() else {
            return;
        };
        let ctx = gc.CGContext();
        let scene = self.ivars().scene.borrow();
        let Some(scene) = scene.as_ref() else {
            return;
        };
        draw_scene(&ctx, scene, self.bounds());
    }
}

/// The map from font units to view points that fits `frame` into `bounds`
/// (AppKit, y up) with a margin, centred and with its aspect kept.
pub fn fit_affine(frame: Rect, bounds: NSRect, padding: f64) -> Affine {
    let inner = Rect::new(
        padding,
        padding,
        bounds.size.width - padding,
        bounds.size.height - padding,
    );
    let scale =
        (inner.width() / frame.width().max(1.0)).min(inner.height() / frame.height().max(1.0));
    let dx = inner.x0 + (inner.width() - frame.width() * scale) / 2.0 - frame.x0 * scale;
    let dy = inner.y0 + (inner.height() - frame.height() * scale) / 2.0 - frame.y0 * scale;
    // Put the origin of the scene (the start of a line, on its baseline) on a
    // whole point, which is a whole pixel at every backing scale. A stroke
    // that lies on the baseline is then one crisp row, as `render text` and a
    // text engine draw it, and not two grey rows.
    Affine::new([scale, 0.0, 0.0, scale, dx.round(), dy.round()])
}

/// Fit `scene` into `bounds` (AppKit, y up), keeping its aspect, and paint
/// every command. The grid cells, the text preview and the editor all use this.
pub fn draw_scene(ctx: &CGContext, scene: &Scene, bounds: NSRect) {
    // Fit the scene to all its ink. An accent over a capital stands above the
    // line band, and a cell cut at the band would hide it.
    let frame = loveletter_render::ink_frame(scene);
    draw_scene_with(ctx, scene, fit_affine(frame, bounds, PADDING));
}

/// Paint every command of `scene` through `affine`.
pub fn draw_scene_with(ctx: &CGContext, scene: &Scene, affine: Affine) {
    let frame = scene.frame;
    let scale = affine.as_coeffs()[0];

    let has_shape = scene
        .commands
        .iter()
        .any(|c| matches!(c, DrawCmd::Fill { .. }));
    if !has_shape {
        // Nothing is designed yet: a dashed frame keeps the slot of the letter visible.
        CGContext::save_g_state(Some(ctx));
        let grey = NSColor::quaternaryLabelColor().CGColor();
        CGContext::set_stroke_color_with_color(Some(ctx), Some(&grey));
        CGContext::set_line_width(Some(ctx), 1.0);
        let dash = [4.0, 4.0];
        // SAFETY: `dash` outlives the call and `count` matches its length.
        unsafe { CGContext::set_line_dash(Some(ctx), 0.0, dash.as_ptr(), dash.len()) };
        let r = affine.transform_rect_bbox(frame);
        CGContext::stroke_rect(
            Some(ctx),
            CGRect {
                origin: CGPoint { x: r.x0, y: r.y0 },
                size: CGSize {
                    width: r.width(),
                    height: r.height(),
                },
            },
        );
        CGContext::restore_g_state(Some(ctx));
    }

    for cmd in &scene.commands {
        match cmd {
            DrawCmd::Fill { path, role } => {
                let cg = to_cgpath(&(affine * path.clone()));
                CGContext::save_g_state(Some(ctx));
                CGContext::add_path(Some(ctx), Some(&cg));
                match role {
                    Role::Layer(Paint::Linear {
                        x0,
                        y0,
                        x1,
                        y1,
                        from,
                        to,
                    }) => {
                        // The shape clips. The gradient runs between its two
                        // points and keeps its end colours past them, so the
                        // whole shape is painted, whatever the points span.
                        CGContext::clip(Some(ctx));
                        if let Some(gradient) = linear_gradient(*from, *to) {
                            let p0 = affine * kurbo::Point::new(*x0, *y0);
                            let p1 = affine * kurbo::Point::new(*x1, *y1);
                            CGContext::draw_linear_gradient(
                                Some(ctx),
                                Some(&gradient),
                                CGPoint { x: p0.x, y: p0.y },
                                CGPoint { x: p1.x, y: p1.y },
                                CGGradientDrawingOptions::DrawsBeforeStartLocation
                                    | CGGradientDrawingOptions::DrawsAfterEndLocation,
                            );
                        }
                    }
                    flat => {
                        let color = color_for(*flat).CGColor();
                        CGContext::set_fill_color_with_color(Some(ctx), Some(&color));
                        CGContext::fill_path(Some(ctx));
                    }
                }
                CGContext::restore_g_state(Some(ctx));
            }
            DrawCmd::Stroke { path, role, width } => {
                let cg = to_cgpath(&(affine * path.clone()));
                let color = color_for(*role).CGColor();
                CGContext::save_g_state(Some(ctx));
                CGContext::set_stroke_color_with_color(Some(ctx), Some(&color));
                CGContext::set_line_width(Some(ctx), (width * scale).max(1.0));
                CGContext::add_path(Some(ctx), Some(&cg));
                CGContext::stroke_path(Some(ctx));
                CGContext::restore_g_state(Some(ctx));
            }
            DrawCmd::Handle { x, y, role, width } => {
                let p = affine * kurbo::Point::new(*x, *y);
                let d = (width * scale).max(4.0);
                let color = color_for(*role).CGColor();
                CGContext::save_g_state(Some(ctx));
                CGContext::set_fill_color_with_color(Some(ctx), Some(&color));
                CGContext::fill_ellipse_in_rect(
                    Some(ctx),
                    CGRect {
                        origin: CGPoint {
                            x: p.x - d / 2.0,
                            y: p.y - d / 2.0,
                        },
                        size: CGSize {
                            width: d,
                            height: d,
                        },
                    },
                );
                CGContext::restore_g_state(Some(ctx));
            }
        }
    }
}

/// A two-stop sRGB gradient, `from` at 0 to `to` at 1. It uses the same colour
/// space as the flat layers, so the ends of a gradient match the solid colours
/// next to them.
fn linear_gradient(
    from: loveletter_font::Color,
    to: loveletter_font::Color,
) -> Option<CFRetained<CGGradient>> {
    let channel = |v: u8| CGFloat::from(v) / 255.0;
    let components: [CGFloat; 8] = [
        channel(from.r),
        channel(from.g),
        channel(from.b),
        channel(from.a),
        channel(to.r),
        channel(to.g),
        channel(to.b),
        channel(to.a),
    ];
    let locations: [CGFloat; 2] = [0.0, 1.0];
    // SAFETY: `kCGColorSpaceSRGB` is a constant CoreGraphics exports for the
    // life of the process.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: both arrays outlive the call; `count` is 2, the number of
    // locations, and `components` holds 2 colours of 4 channels each, which
    // is what an sRGB space with alpha expects.
    unsafe {
        CGGradient::with_color_components(
            Some(&space),
            components.as_ptr(),
            locations.as_ptr(),
            locations.len(),
        )
    }
}

fn color_for(role: Role) -> Retained<NSColor> {
    match role {
        Role::Outline => NSColor::labelColor(),
        Role::Placeholder => NSColor::tertiaryLabelColor(),
        Role::Guide => NSColor::separatorColor(),
        Role::Foreground => NSColor::secondaryLabelColor(),
        Role::Neighbour => NSColor::tertiaryLabelColor(),
        Role::Skeleton | Role::Handle | Role::Selection => NSColor::controlAccentColor(),
        // A layer is painted in the font's own colour, not the colour of the
        // theme: the colour is content, and it is the same on every surface.
        // sRGB keeps it the same colour that the CLI raster and the GTK shell
        // paint.
        Role::Layer(paint) => {
            let color = paint.flat();
            NSColor::colorWithSRGBRed_green_blue_alpha(
                f64::from(color.r) / 255.0,
                f64::from(color.g) / 255.0,
                f64::from(color.b) / 255.0,
                f64::from(color.a) / 255.0,
            )
        }
    }
}

pub fn to_cgpath(path: &kurbo::BezPath) -> CFRetained<CGMutablePath> {
    let cg = CGMutablePath::new();
    let none = std::ptr::null();
    for el in path.elements() {
        // SAFETY: a null transform pointer means "no transform"; the path is live.
        unsafe {
            match *el {
                PathEl::MoveTo(p) => CGMutablePath::move_to_point(Some(&cg), none, p.x, p.y),
                PathEl::LineTo(p) => CGMutablePath::add_line_to_point(Some(&cg), none, p.x, p.y),
                PathEl::QuadTo(c, p) => {
                    CGMutablePath::add_quad_curve_to_point(Some(&cg), none, c.x, c.y, p.x, p.y)
                }
                PathEl::CurveTo(c1, c2, p) => CGMutablePath::add_curve_to_point(
                    Some(&cg),
                    none,
                    c1.x,
                    c1.y,
                    c2.x,
                    c2.y,
                    p.x,
                    p.y,
                ),
                PathEl::ClosePath => CGMutablePath::close_subpath(Some(&cg)),
            }
        }
    }
    cg
}

define_class!(
    // SAFETY: NSCollectionViewItem is instantiated by AppKit through its own
    // initialisers; we keep no ivars, so no custom init is required (what the
    // right-click copies is kept in the item's `representedObject`, the slot
    // that AppKit gives a view controller for exactly that purpose). No Drop.
    #[unsafe(super = NSCollectionViewItem)]
    #[thread_kind = MainThreadOnly]
    #[derive(Debug)]
    pub struct GlyphItem;

    impl GlyphItem {
        /// Build the view tree of the item: the shape on top, the name label below.
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            let mtm = self.mtm();
            let container = NSView::initWithFrame(
                NSView::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(CELL_WIDTH, CELL_HEIGHT)),
            );
            // The cell itself is an accessibility element, so that the driver
            // can open its right-click menu through `AXShowMenu`. The label and
            // the shape stay its children, each with its own identifier.
            container.setAccessibilityElement(true);
            container.setAccessibilityRole(Some(group_role()));
            let shape = GlyphCellView::new(
                mtm,
                NSRect::new(
                    NSPoint::new(0.0, LABEL_HEIGHT),
                    NSSize::new(CELL_WIDTH, CELL_HEIGHT - LABEL_HEIGHT),
                ),
            );
            shape.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            label.setFrame(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(CELL_WIDTH, LABEL_HEIGHT),
            ));
            label.setAlignment(NSTextAlignment::Center);
            label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            // The feature tag of an alternate, small, in the top corner.
            let badge = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            badge.setFrame(NSRect::new(
                NSPoint::new(CELL_WIDTH - BADGE_WIDTH - 4.0, CELL_HEIGHT - LABEL_HEIGHT),
                NSSize::new(BADGE_WIDTH, LABEL_HEIGHT - 2.0),
            ));
            badge.setAlignment(NSTextAlignment::Right);
            badge.setFont(Some(&NSFont::systemFontOfSize(10.0)));
            badge.setTextColor(Some(&NSColor::secondaryLabelColor()));
            badge.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            badge.setHidden(true);
            container.addSubview(&shape);
            container.addSubview(&label);
            container.addSubview(&badge);
            // The right-click menu: copy the character or the glyph name.
            let menu = NSMenu::new(mtm);
            for (title, action, id) in [
                ("Copy Character", sel!(copyCharacter:), ids::COPY_CHARACTER),
                ("Copy Glyph Name", sel!(copyName:), ids::COPY_GLYPH_NAME),
            ] {
                let item = unsafe {
                    let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        Some(action),
                        ns_string!(""),
                    );
                    item.setTarget(Some(self));
                    item
                };
                item.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
                menu.addItem(&item);
            }
            // SAFETY: the menu outlives the view; it is the view's own.
            unsafe { container.setMenu(Some(&menu)) };
            self.setView(&container);
        }

        /// Copy the character that the cell shows to the general pasteboard.
        #[unsafe(method(copyCharacter:))]
        fn copy_character(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            if let Some((character, _)) = self.represented() {
                copy_to_pasteboard(&character);
            }
        }

        /// Copy the glyph name (e.g. `uni7325`) to the general pasteboard.
        #[unsafe(method(copyName:))]
        fn copy_name(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            if let Some((_, name)) = self.represented() {
                copy_to_pasteboard(&name);
            }
        }
    }

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for GlyphItem {}

    // SAFETY: NSMenuItemValidation has no safety requirements.
    unsafe impl NSMenuItemValidation for GlyphItem {
        /// Copy Character is offered only for a glyph with a code point. A
        /// ligature, an alternate or a part has no character to copy.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> Bool {
            let action = item.action();
            if action == Some(sel!(copyCharacter:)) {
                return Bool::new(
                    self.represented()
                        .is_some_and(|(character, _)| !character.is_empty()),
                );
            }
            Bool::YES
        }
    }
);

/// Put `text` on the general pasteboard as plain text.
fn copy_to_pasteboard(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    // SAFETY: `NSPasteboardTypeString` is a constant string for the process
    // lifetime, and the pasteboard copies the string it is given.
    let _ =
        unsafe { pasteboard.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) };
}

impl GlyphItem {
    /// The reuse identifier registered with the collection view.
    pub const REUSE_ID: &'static str = "glyph-item";

    /// The character and the glyph name that the item shows, as `configure`
    /// left them in its represented object: two strings in an array.
    fn represented(&self) -> Option<(String, String)> {
        let object = self.representedObject()?;
        let pair = object.downcast::<NSArray>().ok()?;
        if pair.len() != 2 {
            return None;
        }
        let text = |i: usize| {
            pair.objectAtIndex(i)
                .downcast::<NSString>()
                .ok()
                .map(|s| s.to_string())
        };
        Some((text(0)?, text(1)?))
    }

    /// Fill the item with the content and the drawing of one glyph.
    pub fn configure(&self, content: &CellContent, scene: &Scene) {
        let pair = NSArray::from_retained_slice(&[
            NSString::from_str(&content.character),
            NSString::from_str(&content.name),
        ]);
        // SAFETY: the represented object is the controller's own slot for
        // the model it shows; an NSArray of NSStrings is a plain object.
        unsafe { self.setRepresentedObject(Some(&pair)) };
        let view = self.view();
        view.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::glyph_cell_menu(
            &content.name,
        ))));
        let subviews = view.subviews();
        if subviews.count() < 2 {
            return;
        }
        let Ok(shape) = subviews.objectAtIndex(0).downcast::<GlyphCellView>() else {
            return;
        };
        let Ok(label) = subviews.objectAtIndex(1).downcast::<NSTextField>() else {
            return;
        };
        shape.set_content(content, scene);
        label.setStringValue(&NSString::from_str(&content.text));
        label.setAccessibilityIdentifier(Some(&NSString::from_str(&content.identifier)));
        let color = if content.placeholder {
            NSColor::secondaryLabelColor()
        } else {
            NSColor::labelColor()
        };
        label.setTextColor(Some(&color));
        if let Some(badge) = subviews
            .iter()
            .nth(2)
            .and_then(|v| v.downcast::<NSTextField>().ok())
        {
            match &content.badge {
                Some((id, text, description)) => {
                    badge.setStringValue(&NSString::from_str(text));
                    badge.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
                    badge.setAccessibilityLabel(Some(&NSString::from_str(description)));
                    badge.setHidden(false);
                }
                None => {
                    badge.setStringValue(&NSString::from_str(""));
                    badge.setAccessibilityIdentifier(None);
                    badge.setAccessibilityLabel(None);
                    badge.setHidden(true);
                }
            }
        }
    }
}

/// The accessibility role of a drawn glyph or line: an image.
fn image_role() -> &'static objc2_app_kit::NSAccessibilityRole {
    // SAFETY: a constant string exported by AppKit, valid for the process lifetime.
    unsafe { NSAccessibilityImageRole }
}

/// The accessibility role of the cell as a whole: a group of the shape and the
/// name label, which is the element that has the right-click menu.
fn group_role() -> &'static objc2_app_kit::NSAccessibilityRole {
    // SAFETY: a constant string exported by AppKit, valid for the process lifetime.
    unsafe { NSAccessibilityGroupRole }
}

// Why not the CLI or the UI: the accessibility tree that the blackbox scenarios read does not
// show where a view's drawing lands on its pixels, and the scenarios cannot capture the screen.
// This test checks the placement that keeps a stroke on the baseline one row high.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_affine_puts_the_origin_on_a_whole_point_and_keeps_the_fit() {
        let frame = Rect::new(-40.0, -120.0, 1990.0, 880.0);
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(301.0, 47.0));
        let affine = fit_affine(frame, bounds, 6.0);
        let c = affine.as_coeffs();
        assert_eq!(c[4].fract(), 0.0, "{c:?}");
        assert_eq!(c[5].fract(), 0.0, "{c:?}");
        // The fit is kept: the frame stays inside the padded bounds.
        let fitted = affine.transform_rect_bbox(frame);
        assert!(fitted.x0 >= 5.0 && fitted.x1 <= 296.0, "{fitted:?}");
        assert!(fitted.y0 >= 5.0 && fitted.y1 <= 42.0, "{fitted:?}");
        assert_eq!(c[0], c[3], "{c:?}");
        // The origin itself (the start of a line on its baseline) is on a whole point.
        let origin = affine * kurbo::Point::ZERO;
        assert_eq!((origin.x.fract(), origin.y.fract()), (0.0, 0.0));
    }
}
