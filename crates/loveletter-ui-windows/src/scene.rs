//! Draw a shared `Scene` with XAML shapes. The macOS and Linux views and the
//! CLI raster draw the same scene, so this module paints what every other
//! surface paints: each filled path becomes a `Path` with the glyph's
//! geometry, each stroke a `Path` with a pen, each handle an `Ellipse`.

use kurbo::{Affine, BezPath, Rect};
use loveletter_render::{DrawCmd, Role, Scene};
use windows_core::*;

use crate::bindings::*;

/// The room left between the scene and the edge of its canvas.
pub const PADDING: f64 = 8.0;

/// Colours for each role. The caller resolves them from the theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub ink: Color,
    pub placeholder: Color,
    pub guide: Color,
    pub accent: Color,
}

impl Palette {
    /// The palette for a light or dark theme, with the system's accent colour.
    pub fn for_theme(dark: bool, accent: Color) -> Self {
        let ink = if dark { 0xff } else { 0x00 };
        let shade = |a: u8| Color {
            a,
            r: ink,
            g: ink,
            b: ink,
        };
        Palette {
            ink: shade(0xff),
            placeholder: shade(0x59),
            guide: shade(0x2e),
            accent,
        }
    }

    fn for_role(&self, role: Role) -> Color {
        match role {
            Role::Outline => self.ink,
            Role::Placeholder | Role::Neighbour => self.placeholder,
            Role::Guide | Role::Foreground => self.guide,
            Role::Skeleton | Role::Handle | Role::Selection => self.accent,
            // A layer is painted in the font's own colour, not the theme's:
            // the colour is content, the same on every surface.
            Role::Layer(paint) => color_of(paint.flat()),
        }
    }
}

fn color_of(color: loveletter_font::Color) -> Color {
    Color {
        a: color.a,
        r: color.r,
        g: color.g,
        b: color.b,
    }
}

/// The transform that fits `frame` (font units, y up) into a canvas of
/// `width` by `height` (pixels, y down), keeping the aspect, with `padding`
/// all round. The origin of the scene lands on a whole pixel, so a stroke on
/// the baseline is one crisp row.
pub fn fit_affine(frame: Rect, width: f64, height: f64, padding: f64) -> Affine {
    let inner = Rect::new(padding, padding, width - padding, height - padding);
    let scale =
        (inner.width() / frame.width().max(1.0)).min(inner.height() / frame.height().max(1.0));
    let dx = inner.x0 + (inner.width() - frame.width() * scale) / 2.0 - frame.x0 * scale;
    let dy = inner.y0 + (inner.height() - frame.height() * scale) / 2.0 + frame.y1 * scale;
    Affine::new([scale, 0.0, 0.0, -scale, dx.round(), dy.round()])
}

fn brush(color: Color) -> Result<Brush> {
    SolidColorBrush::CreateInstanceWithColor(color)?.cast()
}

/// A XAML geometry from a path, through the geometry mini-language that
/// XAML shares with SVG. `F1` asks for the nonzero rule, which glyph
/// outlines are drawn with.
fn geometry(path: &BezPath, nonzero: bool) -> Result<Geometry> {
    let data = format!("{}{}", if nonzero { "F1 " } else { "" }, path.to_svg());
    let kind = TypeName {
        name: HSTRING::from("Microsoft.UI.Xaml.Media.Geometry"),
        kind: TypeKind::Metadata,
    };
    XamlBindingHelper::ConvertValue(&kind, &PropertyValue::CreateString(&data)?)?.cast()
}

/// The shapes that paint `scene` fitted into `width` by `height`, in
/// drawing order. The caller puts them into a `Canvas`.
pub fn shapes(scene: &Scene, width: f64, height: f64, palette: &Palette) -> Result<Vec<UIElement>> {
    // Fit the scene to all its ink: an accent over a capital rises above
    // the line band, and a cell cut off at the band would hide it.
    let affine = fit_affine(loveletter_render::ink_frame(scene), width, height, PADDING);
    shapes_with(scene, affine, palette)
}

/// The shapes that paint `scene` through `affine` (font units to pixels),
/// for a canvas that places other things with the same transform, as the
/// glyph editor places its points.
pub fn shapes_with(scene: &Scene, affine: Affine, palette: &Palette) -> Result<Vec<UIElement>> {
    let scale = affine.as_coeffs()[0];
    let mut out = Vec::with_capacity(scene.commands.len() + 1);

    let has_shape = scene
        .commands
        .iter()
        .any(|c| matches!(c, DrawCmd::Fill { .. }));
    if !has_shape {
        // Nothing designed yet: a faint frame keeps the alphabet slot visible.
        let r = affine.transform_rect_bbox(scene.frame);
        let frame = Rectangle::new()?;
        let shape: IShape = frame.cast()?;
        shape.SetStroke(&brush(palette.guide)?)?;
        shape.SetStrokeThickness(1.0)?;
        let element: IFrameworkElement = frame.cast()?;
        element.SetWidth(r.width().max(1.0))?;
        element.SetHeight(r.height().max(1.0))?;
        Canvas::SetLeft(&frame, r.x0)?;
        Canvas::SetTop(&frame, r.y0)?;
        out.push(frame.cast()?);
    }

    for cmd in &scene.commands {
        match cmd {
            DrawCmd::Fill { path, role } => {
                let shape = Path::new()?;
                shape.SetData(&geometry(&(affine * path.clone()), true)?)?;
                shape
                    .cast::<IShape>()?
                    .SetFill(&brush(palette.for_role(*role))?)?;
                out.push(shape.cast()?);
            }
            DrawCmd::Stroke { path, role, width } => {
                let shape = Path::new()?;
                shape.SetData(&geometry(&(affine * path.clone()), false)?)?;
                let pen: IShape = shape.cast()?;
                pen.SetStroke(&brush(palette.for_role(*role))?)?;
                pen.SetStrokeThickness((width * scale).max(1.0))?;
                out.push(shape.cast()?);
            }
            DrawCmd::Handle { x, y, role, width } => {
                let p = affine * kurbo::Point::new(*x, *y);
                let d = (width * scale).max(4.0);
                let dot = Ellipse::new()?;
                dot.cast::<IShape>()?
                    .SetFill(&brush(palette.for_role(*role))?)?;
                let element: IFrameworkElement = dot.cast()?;
                element.SetWidth(d)?;
                element.SetHeight(d)?;
                Canvas::SetLeft(&dot, p.x - d / 2.0)?;
                Canvas::SetTop(&dot, p.y - d / 2.0)?;
                out.push(dot.cast()?);
            }
        }
    }
    Ok(out)
}
