//! Draw a shared `Scene` with cairo. The macOS views and the CLI raster draw
//! the same scene, so this module paints what every other surface paints.

use gtk::cairo;
use gtk4 as gtk;
use kurbo::{Affine, PathEl, Rect};
use loveletter_render::{DrawCmd, Paint, Role, Scene};

pub const PADDING: f64 = 8.0;

/// Colours for each role. The caller resolves them from the widget's theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub outline: (f64, f64, f64, f64),
    pub placeholder: (f64, f64, f64, f64),
    pub guide: (f64, f64, f64, f64),
    pub accent: (f64, f64, f64, f64),
}

impl Palette {
    /// Derive the palette from the widget's foreground colour so it follows
    /// light and dark themes.
    pub fn from_widget(widget: &impl gtk::prelude::WidgetExt) -> Self {
        let fg = widget.color();
        let (r, g, b) = (
            f64::from(fg.red()),
            f64::from(fg.green()),
            f64::from(fg.blue()),
        );
        Palette {
            outline: (r, g, b, 1.0),
            placeholder: (r, g, b, 0.35),
            guide: (r, g, b, 0.18),
            accent: (0.21, 0.52, 0.89, 1.0),
        }
    }

    fn for_role(&self, role: Role) -> (f64, f64, f64, f64) {
        match role {
            Role::Outline => self.outline,
            Role::Placeholder => self.placeholder,
            Role::Guide => self.guide,
            Role::Foreground => self.guide,
            Role::Neighbour => self.placeholder,
            Role::Skeleton | Role::Handle | Role::Selection => self.accent,
            // A layer is painted in the font's own colour, not the theme's:
            // the colour is content, the same on every surface.
            Role::Layer(paint) => rgba(paint.flat()),
        }
    }
}

fn rgba(color: loveletter_font::Color) -> (f64, f64, f64, f64) {
    (
        f64::from(color.r) / 255.0,
        f64::from(color.g) / 255.0,
        f64::from(color.b) / 255.0,
        f64::from(color.a) / 255.0,
    )
}

/// Set the source for a filled command: a layer's gradient as cairo's own
/// linear pattern through `affine`, anything else as its flat colour.
fn set_fill_source(cr: &cairo::Context, role: Role, affine: Affine, palette: &Palette) {
    if let Role::Layer(Paint::Linear {
        x0,
        y0,
        x1,
        y1,
        from,
        to,
    }) = role
    {
        let p0 = affine * kurbo::Point::new(x0, y0);
        let p1 = affine * kurbo::Point::new(x1, y1);
        let gradient = cairo::LinearGradient::new(p0.x, p0.y, p1.x, p1.y);
        let (r, g, b, a) = rgba(from);
        gradient.add_color_stop_rgba(0.0, r, g, b, a);
        let (r, g, b, a) = rgba(to);
        gradient.add_color_stop_rgba(1.0, r, g, b, a);
        // cairo's default extend is Pad: the end colours hold past the points.
        if cr.set_source(&gradient).is_ok() {
            return;
        }
    }
    let (r, g, b, a) = palette.for_role(role);
    cr.set_source_rgba(r, g, b, a);
}

/// The map from font units (y up) to cairo points (y down) that fits
/// `frame` into `width` x `height` with `padding`, preserving aspect, centred.
pub fn fit_affine(frame: Rect, width: f64, height: f64, padding: f64) -> Affine {
    let inner = Rect::new(padding, padding, width - padding, height - padding);
    let scale =
        (inner.width() / frame.width().max(1.0)).min(inner.height() / frame.height().max(1.0));
    let dx = inner.x0 + (inner.width() - frame.width() * scale) / 2.0 - frame.x0 * scale;
    let dy = inner.y0 + (inner.height() - frame.height() * scale) / 2.0 + frame.y1 * scale;
    // Put the origin of the scene (the start of a line, on its baseline) on a
    // whole logical pixel, which is a whole device pixel at every scale
    // factor. A stroke that lies on the baseline is then one crisp row, as
    // `render text` and a text engine draw it, not two grey ones.
    Affine::new([scale, 0.0, 0.0, -scale, dx.round(), dy.round()])
}

/// Fit the scene into `width` x `height` (cairo, y down), preserving aspect,
/// and paint every command.
pub fn draw_scene(cr: &cairo::Context, scene: &Scene, width: f64, height: f64, palette: &Palette) {
    // Fit the scene to all its ink: an accent over a capital rises above the
    // line band, and a cell cut off at the band would hide it.
    draw_scene_with(
        cr,
        scene,
        fit_affine(loveletter_render::ink_frame(scene), width, height, PADDING),
        palette,
    );
}

/// Paint every command of `scene` through `affine`.
pub fn draw_scene_with(cr: &cairo::Context, scene: &Scene, affine: Affine, palette: &Palette) {
    let frame = scene.frame;
    let scale = affine.as_coeffs()[0];

    let has_shape = scene
        .commands
        .iter()
        .any(|c| matches!(c, DrawCmd::Fill { .. }));
    if !has_shape {
        // Nothing designed yet: a dashed frame keeps the alphabet slot visible.
        let r = affine.transform_rect_bbox(frame);
        let (cr_r, cr_g, cr_b, _) = palette.guide;
        cr.save().ok();
        cr.set_source_rgba(cr_r, cr_g, cr_b, 0.5);
        cr.set_line_width(1.0);
        cr.set_dash(&[4.0, 4.0], 0.0);
        cr.rectangle(r.x0, r.y0, r.width(), r.height());
        cr.stroke().ok();
        cr.restore().ok();
    }

    for cmd in &scene.commands {
        match cmd {
            DrawCmd::Fill { path, role } => {
                cr.save().ok();
                set_fill_source(cr, *role, affine, palette);
                add_path(cr, &(affine * path.clone()));
                cr.fill().ok();
                cr.restore().ok();
            }
            DrawCmd::Stroke { path, role, width } => {
                let (r, g, b, a) = palette.for_role(*role);
                cr.save().ok();
                cr.set_source_rgba(r, g, b, a);
                cr.set_line_width((width * scale).max(1.0));
                add_path(cr, &(affine * path.clone()));
                cr.stroke().ok();
                cr.restore().ok();
            }
            DrawCmd::Handle { x, y, role, width } => {
                let p = affine * kurbo::Point::new(*x, *y);
                let d = (width * scale).max(4.0);
                let (r, g, b, a) = palette.for_role(*role);
                cr.save().ok();
                cr.set_source_rgba(r, g, b, a);
                cr.arc(p.x, p.y, d / 2.0, 0.0, std::f64::consts::TAU);
                cr.fill().ok();
                cr.restore().ok();
            }
        }
    }
}

fn add_path(cr: &cairo::Context, path: &kurbo::BezPath) {
    let mut current = kurbo::Point::ZERO;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                cr.move_to(p.x, p.y);
                current = p;
            }
            PathEl::LineTo(p) => {
                cr.line_to(p.x, p.y);
                current = p;
            }
            PathEl::QuadTo(c, p) => {
                // cairo has no quadratic segment: elevate to the equivalent cubic.
                let c1 = current + (c - current) * (2.0 / 3.0);
                let c2 = p + (c - p) * (2.0 / 3.0);
                cr.curve_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y);
                current = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                cr.curve_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y);
                current = p;
            }
            PathEl::ClosePath => cr.close_path(),
        }
    }
}

// Why not the CLI or the UI: the accessibility tree that the blackbox scenarios read does not
// show where a drawing lands on the widget's pixels. The preview scenario checks the layout.
// This test checks the placement that keeps a stroke on the baseline one row high.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_affine_puts_the_origin_on_a_whole_pixel_and_keeps_the_fit() {
        let frame = Rect::new(-40.0, -120.0, 1990.0, 880.0);
        let affine = fit_affine(frame, 301.0, 47.0, 6.0);
        let c = affine.as_coeffs();
        assert_eq!(c[4].fract(), 0.0, "{c:?}");
        assert_eq!(c[5].fract(), 0.0, "{c:?}");
        // The fit is kept: the frame stays inside the padded area, y down.
        let fitted = affine.transform_rect_bbox(frame);
        assert!(fitted.x0 >= 5.0 && fitted.x1 <= 296.0, "{fitted:?}");
        assert!(fitted.y0 >= 5.0 && fitted.y1 <= 42.0, "{fitted:?}");
        assert_eq!(c[0], -c[3], "{c:?}");
        // The origin itself (a line's start on its baseline) is on a pixel.
        let origin = affine * kurbo::Point::ZERO;
        assert_eq!((origin.x.fract(), origin.y.fract()), (0.0, 0.0));
    }
}
