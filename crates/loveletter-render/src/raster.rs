//! CPU rasterizer for `Scene`. Shapes are filled with true area coverage:
//! every pixel holds the fraction of it that the shape covers, to a 256th,
//! as a platform text engine draws. (tiny-skia's own anti-aliasing samples a
//! pixel on four sub-scanlines. So a horizontal edge inside a pixel lands on
//! a quarter step of grey, and a Han horizontal of 0.86 px drew as 0.75, or
//! as 0.5 and 0.25, depending on where it fell.) Text drawn at a size is then
//! darkened as the platform's text engine darkens text at that size
//! ([`Smoothing`]). A picture fitted to a height (a glyph or a line shown
//! big, the rhythm measured off it) keeps the plain coverage. tiny-skia draws
//! the strokes, markers and gradients. Text drawn at a size in pixels has its
//! baseline on a pixel row and its start on a pixel column, as a text engine
//! places a line. So a horizontal stroke on the baseline is one dark row, not
//! two grey ones. Used by `render glyph`, `render text`, the legibility
//! measure and the blackbox tests' screenshot comparisons.

use kurbo::{Affine, BezPath, PathEl, Rect};
use loveletter_font::{Error, ErrorCode, Result};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::{DrawCmd, Paint as LayerPaint, Role, Scene};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterOptions {
    /// Height of the image in pixels; width follows the frame's aspect.
    pub height: u32,
    /// Margin around the frame, as a fraction of the height.
    pub margin: f32,
    /// Light background (true) or transparent (false).
    pub background: bool,
}

impl Default for RasterOptions {
    fn default() -> Self {
        RasterOptions {
            height: 512,
            margin: 0.05,
            background: true,
        }
    }
}

fn color(role: Role) -> tiny_skia::Color {
    match role {
        Role::Outline => tiny_skia::Color::from_rgba8(20, 20, 20, 255),
        Role::Placeholder => tiny_skia::Color::from_rgba8(170, 170, 170, 255),
        Role::Skeleton => tiny_skia::Color::from_rgba8(220, 60, 60, 255),
        Role::Handle => tiny_skia::Color::from_rgba8(220, 60, 60, 255),
        Role::Guide => tiny_skia::Color::from_rgba8(120, 160, 230, 255),
        Role::Selection => tiny_skia::Color::from_rgba8(40, 120, 255, 255),
        Role::Foreground => tiny_skia::Color::from_rgba8(150, 190, 235, 255),
        Role::Neighbour => tiny_skia::Color::from_rgba8(150, 150, 150, 255),
        // A layer keeps the colour that the font gives it. That colour is
        // part of the layer, and the surface does not choose it.
        Role::Layer(paint) => skia_color(paint.flat()),
    }
}

fn skia_color(color: loveletter_font::Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(color.r, color.g, color.b, color.a)
}

/// The paint for a gradient-filled command: a layer's gradient as a shader
/// in the path's own coordinates (the fill transform moves shader and path
/// together). A flat colour is filled with area coverage instead.
fn gradient_paint(role: Role) -> Option<Paint<'static>> {
    let Role::Layer(LayerPaint::Linear {
        x0,
        y0,
        x1,
        y1,
        from,
        to,
    }) = role
    else {
        return None;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    // A degenerate line (both ends on the same pixel) is not a gradient, so
    // the fill is flat.
    paint.shader = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(x0 as f32, y0 as f32),
        tiny_skia::Point::from_xy(x1 as f32, y1 as f32),
        vec![
            tiny_skia::GradientStop::new(0.0, skia_color(from)),
            tiny_skia::GradientStop::new(1.0, skia_color(to)),
        ],
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    )?;
    Some(paint)
}

fn to_skia(path: &BezPath) -> Option<tiny_skia::Path> {
    let mut b = PathBuilder::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => b.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => b.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(c, p) => b.quad_to(c.x as f32, c.y as f32, p.x as f32, p.y as f32),
            PathEl::CurveTo(c1, c2, p) => b.cubic_to(
                c1.x as f32,
                c1.y as f32,
                c2.x as f32,
                c2.y as f32,
                p.x as f32,
                p.y as f32,
            ),
            PathEl::ClosePath => b.close(),
        }
    }
    b.finish()
}

/// Rasterize a scene. The frame maps to the image with y flipped so font
/// units (y up) become pixels (y down).
pub fn rasterize(scene: &Scene, opts: &RasterOptions) -> Result<Pixmap> {
    let frame = scene.frame;
    let fh = frame.height().max(1.0);
    let fw = frame.width().max(1.0);
    let margin = (opts.height as f32 * opts.margin).round();
    let inner_h = opts.height as f32 - 2.0 * margin;
    let scale = inner_h / fh as f32;
    let inner_w = (fw as f32 * scale).ceil();
    let width = (inner_w + 2.0 * margin).ceil().max(1.0) as u32;
    let origin = (
        margin - frame.x0 as f32 * scale,
        margin + frame.y1 as f32 * scale,
    );
    // A picture fitted to a height shows the shape, not text at a size:
    // its plain coverage.
    draw(
        scene,
        width,
        opts.height.max(1),
        scale,
        origin,
        opts.background,
        1.0,
    )
}

/// Where text drawn at a size lands on the pixel grid: the picture's size,
/// and the pixel at which the scene's origin (the line's start on its
/// baseline) is. See [`placement`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub width: u32,
    pub height: u32,
    /// The scene's origin in pixels from the picture's top left corner:
    /// scene `(x, y)` in font units draws at `(origin.0 + x * scale,
    /// origin.1 - y * scale)`.
    pub origin: (f32, f32),
}

/// Where `frame` lands when drawn at `scale` pixels per font unit, with at
/// least `margin` pixels of paper on every side. The scene's origin is put
/// on a pixel column and row (a line's baseline on a row of pixels, its
/// start on a column, as a text engine sets a line). It is then moved
/// `offset` (x, y) pixels past them, each a fraction of a pixel from 0 up
/// to 1. To make this so, the paper above and to the left grows by less than
/// a pixel.
pub fn placement(frame: Rect, scale: f32, margin: u32, offset: (f32, f32)) -> Placement {
    let margin = margin as f32;
    let frame = Rect::new(
        frame.x0,
        frame.y0,
        frame.x1.max(frame.x0 + 1.0),
        frame.y1.max(frame.y0 + 1.0),
    );
    let snap = |at: f32, offset: f32| {
        let offset = offset.rem_euclid(1.0);
        let snapped = at.floor() + offset;
        if snapped < at { snapped + 1.0 } else { snapped }
    };
    let origin = (
        snap(margin - frame.x0 as f32 * scale, offset.0),
        snap(margin + frame.y1 as f32 * scale, offset.1),
    );
    Placement {
        width: (origin.0 + frame.x1 as f32 * scale + margin)
            .ceil()
            .max(1.0) as u32,
        height: (origin.1 - frame.y0 as f32 * scale + margin)
            .ceil()
            .max(1.0) as u32,
        origin,
    }
}

/// Rasterize a scene at a set scale, `scale` pixels per font unit, with
/// `margin` pixels of paper on every side: the picture is as big as the
/// frame at that scale, so text drawn this way is a set size in pixels
/// (`render text --size`), not fitted to a picture height. The scene's
/// origin lands on a pixel, `offset` pixels past it ([`placement`]).
pub fn rasterize_scaled(
    scene: &Scene,
    scale: f32,
    margin: u32,
    background: bool,
    offset: (f32, f32),
) -> Result<Pixmap> {
    let placed = placement(scene.frame, scale, margin, offset);
    draw(
        scene,
        placed.width,
        placed.height,
        scale,
        placed.origin,
        background,
        text_exponent(scene, scale),
    )
}

/// Rasterize a scene into a `width` by `height` picture at `scale` pixels
/// per font unit, the scene's origin at `origin` pixels from the top left
/// corner. This is for a cell of a grid whose cells share one baseline (a
/// proof page), where the frame does not set the placement.
pub fn rasterize_at(
    scene: &Scene,
    width: u32,
    height: u32,
    scale: f32,
    origin: (f32, f32),
) -> Result<Pixmap> {
    draw(
        scene,
        width,
        height,
        scale,
        origin,
        true,
        text_exponent(scene, scale),
    )
}

/// How much the platform darkens the scene's text drawn at `scale` pixels
/// per unit ([`Smoothing::PLATFORM`] at the size of its em in pixels); a
/// scene that is not text (`em` 0) keeps its plain coverage.
fn text_exponent(scene: &Scene, scale: f32) -> f32 {
    if scene.em > 0.0 {
        Smoothing::PLATFORM.exponent(scale * scene.em as f32)
    } else {
        1.0
    }
}

/// Draw the scene into a `width` by `height` picture at `scale` pixels per
/// unit, the scene's origin at `origin` pixels from the top left corner,
/// flat fills darkened by `exponent` ([`darken`]).
fn draw(
    scene: &Scene,
    width: u32,
    height: u32,
    scale: f32,
    origin: (f32, f32),
    background: bool,
    exponent: f32,
) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)
        .ok_or_else(|| Error::new(ErrorCode::Internal, "cannot allocate image"))?;
    if background {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    paint_scene(
        &mut pixmap,
        scene,
        scale,
        origin,
        exponent,
        Grid::WholePicture,
    );
    Ok(pixmap)
}

/// Draw the scene onto a picture that already holds other drawings, at
/// `scale` pixels per font unit, with the scene's origin at `origin` pixels
/// from the top left corner. Ink keeps its plain coverage, as on paper: a
/// printed sample page is drawn this way, one line or column at a time.
///
/// Each shape's coverage is measured only over the pixels around it, not
/// over the whole picture. A page at 300 dpi holds nine million pixels, and
/// measuring all of them for every glyph took minutes a page.
pub fn draw_onto(pixmap: &mut Pixmap, scene: &Scene, scale: f32, origin: (f32, f32)) {
    paint_scene(pixmap, scene, scale, origin, 1.0, Grid::AroundShape);
}

/// Over which pixels a shape's coverage is measured. Measured around the
/// shape, the coordinates are moved, which can round a coverage differently
/// in its last bit. So the pictures that tests and replies name by their
/// bytes keep measuring over the whole picture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grid {
    WholePicture,
    AroundShape,
}

/// The drawing part of [`draw`]: every command of the scene onto `pixmap`.
fn paint_scene(
    pixmap: &mut Pixmap,
    scene: &Scene,
    scale: f32,
    origin: (f32, f32),
    exponent: f32,
    grid: Grid,
) {
    // font units -> pixels: scale, flip y, move the origin.
    let affine = Affine::translate((f64::from(origin.0), f64::from(origin.1)))
        * Affine::scale_non_uniform(f64::from(scale), -f64::from(scale));
    let c = affine.as_coeffs();
    let transform = Transform::from_row(
        c[0] as f32,
        c[1] as f32,
        c[2] as f32,
        c[3] as f32,
        c[4] as f32,
        c[5] as f32,
    );

    for cmd in &scene.commands {
        match cmd {
            DrawCmd::Fill { path, role } => match gradient_paint(*role) {
                Some(paint) => {
                    let Some(p) = to_skia(path) else { continue };
                    pixmap.fill_path(&p, &paint, FillRule::Winding, transform, None);
                }
                None if grid == Grid::AroundShape => {
                    fill_covered_around(pixmap, &(affine * path.clone()), color(*role))
                }
                None => fill_covered(pixmap, &(affine * path.clone()), color(*role), exponent),
            },
            DrawCmd::Stroke { path, role, width } => {
                let Some(p) = to_skia(path) else { continue };
                let mut paint = Paint::default();
                paint.set_color(color(*role));
                paint.anti_alias = true;
                let stroke = Stroke {
                    width: (*width as f32 * scale).max(1.0) / scale,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&p, &paint, &stroke, transform, None);
            }
            DrawCmd::Handle { x, y, role, width } => {
                let r = width / 2.0;
                let Some(p) = PathBuilder::from_circle(*x as f32, *y as f32, r as f32) else {
                    continue;
                };
                let mut paint = Paint::default();
                paint.set_color(color(*role));
                paint.anti_alias = true;
                pixmap.fill_path(&p, &paint, FillRule::Winding, transform, None);
            }
        }
    }
}

/// How far a flattened curve may stray from the true one, in pixels: a
/// fortieth, well under what a 256th of coverage can show.
const FLATNESS: f64 = 0.025;

/// How a platform's text engine turns the fraction of a pixel that a glyph
/// covers into ink. With it, text drawn at a size is as dark as a reader sees
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Smoothing {
    /// Core Text's font smoothing, on by default on macOS: glyphs are
    /// emboldened by a fraction of a pixel that grows with the size. So a
    /// pixel that the glyph covers by `c` gets `1 - (1 - c)^g`, with `g`
    /// from [`CORE_TEXT_CURVE`] at the size. A pixel that the glyph does not
    /// touch stays paper.
    CoreText,
    /// The plain coverage, as FreeType draws a TrueType glyph and Cairo
    /// lays it on the page on Linux (no stem darkening, linear blending).
    Linear,
}

impl Smoothing {
    /// The smoothing of the platform this build runs on.
    pub const PLATFORM: Smoothing = if cfg!(target_os = "macos") {
        Smoothing::CoreText
    } else {
        Smoothing::Linear
    };

    /// Its name in replies: `core_text` or `linear`.
    pub fn name(self) -> &'static str {
        match self {
            Smoothing::CoreText => "core_text",
            Smoothing::Linear => "linear",
        }
    }

    /// The exponent by which a pixel's coverage is darkened at `ppem` pixels
    /// per em: 1 (none) for [`Smoothing::Linear`].
    pub fn exponent(self, ppem: f32) -> f32 {
        match self {
            Smoothing::Linear => 1.0,
            Smoothing::CoreText => {
                let curve = CORE_TEXT_CURVE;
                let (first, last) = (curve[0], curve[curve.len() - 1]);
                if ppem.is_nan() || ppem <= first.0 {
                    return first.1;
                }
                if ppem >= last.0 {
                    return last.1;
                }
                curve
                    .windows(2)
                    .find(|w| ppem <= w[1].0)
                    .map_or(last.1, |w| {
                        let t = (ppem - w[0].0) / (w[1].0 - w[0].0);
                        w[0].1 + t * (w[1].1 - w[0].1)
                    })
            }
        }
    }

    /// The ink of a pixel of which the glyph covers `coverage`, at `ppem`.
    pub fn ink(self, coverage: f32, ppem: f32) -> f32 {
        darken(coverage, self.exponent(ppem))
    }
}

/// `1 - (1 - coverage)^exponent`: paper stays paper, solid stays solid,
/// and the grey between darkens.
fn darken(coverage: f32, exponent: f32) -> f32 {
    let c = coverage.clamp(0.0, 1.0);
    if exponent == 1.0 {
        c
    } else {
        1.0 - (1.0 - c).powf(exponent)
    }
}

/// Core Text's font smoothing as a function of the size. At each size in
/// pixels per em, this is the exponent `g` for which `1 - (1 - c)^g` of the
/// plain coverage gives the same ink as Core Text.
///
/// The curve was measured on 2026-10-14 (macOS 27). The same lines were
/// drawn with Core Text's smoothing off (the plain coverage) and on, in a
/// grey bitmap context, at three pixel phases each. The fonts were Latin
/// (Helvetica, Times New Roman, a loveletter Latin font) and Han (Hiragino
/// Sans GB, a loveletter Han font). Every case is within 3 % of Core Text's
/// ink at the size. Between sizes the exponent is interpolated; below and
/// above the range it is held. The smoothing emboldens by more of a pixel as
/// the size grows, then stays level.
pub const CORE_TEXT_CURVE: [(f32, f32); 10] = [
    (9.0, 1.30),
    (12.0, 1.40),
    (14.0, 1.50),
    (16.0, 1.50),
    (20.0, 1.80),
    (24.0, 2.05),
    (32.0, 2.70),
    (48.0, 4.80),
    (64.0, 5.70),
    (96.0, 6.10),
];

/// Fill `path` (in pixels, y down) with `color` by area coverage: each
/// pixel takes the colour in proportion to how much the shape covers it,
/// darkened by `exponent` ([`darken`]; 1 keeps the plain coverage).
fn fill_covered(pixmap: &mut Pixmap, path: &BezPath, color: tiny_skia::Color, exponent: f32) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let coverage = area_coverage(path, width, height);
    let premultiplied = color.premultiply();
    let source = [
        premultiplied.red(),
        premultiplied.green(),
        premultiplied.blue(),
        premultiplied.alpha(),
    ];
    let alpha = color.alpha();
    for (pixel, &covered) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(&coverage)
    {
        if covered <= 0.0 {
            continue;
        }
        let covered = darken(covered, exponent);
        // Source over: the colour in proportion to the coverage, with the
        // pixel underneath keeping the rest.
        let keep = 1.0 - alpha * covered;
        for (channel, &s) in pixel.iter_mut().zip(&source) {
            let under = f32::from(*channel) / 255.0;
            *channel = ((s * covered + under * keep) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
}

/// [`fill_covered`] at plain coverage, measured only over the pixels that
/// the path's control box touches. Outside that box the path covers
/// nothing, so the picture is the same up to the last bit of a coverage.
fn fill_covered_around(pixmap: &mut Pixmap, path: &BezPath, color: tiny_skia::Color) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let bounds = path.control_box();
    let clamp = |v: f64, most: usize| (v.max(0.0) as usize).min(most);
    let (x0, x1) = (
        clamp(bounds.x0.floor(), width),
        clamp(bounds.x1.ceil() + 1.0, width),
    );
    let (y0, y1) = (
        clamp(bounds.y0.floor(), height),
        clamp(bounds.y1.ceil() + 1.0, height),
    );
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let shifted = Affine::translate((-(x0 as f64), -(y0 as f64))) * path.clone();
    let w = x1 - x0;
    let coverage = area_coverage(&shifted, w, y1 - y0);
    let premultiplied = color.premultiply();
    let source = [
        premultiplied.red(),
        premultiplied.green(),
        premultiplied.blue(),
        premultiplied.alpha(),
    ];
    let alpha = color.alpha();
    let data = pixmap.data_mut();
    for (row, covered_row) in coverage.chunks(w).enumerate() {
        let at = ((y0 + row) * width + x0) * 4;
        let Some(pixels) = data.get_mut(at..at + w * 4) else {
            continue;
        };
        for (pixel, &covered) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(covered_row) {
            if covered <= 0.0 {
                continue;
            }
            let keep = 1.0 - alpha * covered;
            for (channel, &s) in pixel.iter_mut().zip(&source) {
                let under = f32::from(*channel) / 255.0;
                *channel = ((s * covered + under * keep) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// The fraction of every pixel of a `width` by `height` grid that `path`
/// (pixels, y down) covers, row by row. The signed area that each edge
/// sweeps is accumulated into the cell that it crosses and carried along the
/// row. So a pixel inside the shape sums to one, and a pixel that an edge
/// crosses sums to the part of it on the inside, exactly, with no sampling.
/// Contours wound either way fill; a counter wound against its bowl empties.
/// The result is exact for contours that do not overlap. The font's outlines
/// (every stroke unioned into one) never overlap. If two contours did
/// overlap, a pixel that both their edges cross would count the overlapped
/// part for each.
pub(crate) fn area_coverage(path: &BezPath, width: usize, height: usize) -> Vec<f32> {
    let stride = width + 2;
    let mut cells = vec![0f32; stride * height + 2];
    let mut start = kurbo::Point::ZERO;
    let mut last = kurbo::Point::ZERO;
    let far = width as f32;
    kurbo::flatten(path.iter(), FLATNESS, |el| match el {
        PathEl::MoveTo(p) => {
            start = p;
            last = p;
        }
        PathEl::LineTo(p) => {
            sweep(&mut cells, stride, height, far, last, p);
            last = p;
        }
        PathEl::ClosePath => {
            sweep(&mut cells, stride, height, far, last, start);
            last = start;
        }
        // `flatten` yields only lines.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    if last != start {
        sweep(&mut cells, stride, height, far, last, start);
    }
    let mut out = Vec::with_capacity(width * height);
    for row in cells.chunks(stride).take(height) {
        let mut sum = 0.0f32;
        for &cell in &row[..width] {
            sum += cell;
            out.push(sum.abs().min(1.0));
        }
    }
    out
}

/// Accumulate the area that the edge from `a` to `b` sweeps, for each pixel
/// row that it crosses. The cell that the edge passes through gets the part
/// of the cell to the right of the edge. The next cell gets the rest, so that
/// summing along the row gives the coverage. The part of an edge outside the
/// grid, to the left or the right, is clamped to that side, which covers the
/// same pixels. The edge is cut where it crosses the side, so the part
/// inside keeps its own slope.
fn sweep(
    cells: &mut [f32],
    stride: usize,
    height: usize,
    far: f32,
    a: kurbo::Point,
    b: kurbo::Point,
) {
    let (ax, ay, bx, by) = (a.x as f32, a.y as f32, b.x as f32, b.y as f32);
    if (ay - by).abs() <= f32::EPSILON {
        return;
    }
    let (sign, x0, y0, x1, y1) = if ay < by {
        (1.0, ax, ay, bx, by)
    } else {
        (-1.0, bx, by, ax, ay)
    };
    // Cut the edge where it crosses x = 0 and x = far, top to bottom.
    let mut cuts = [(x0, y0), (x1, y1), (x1, y1), (x1, y1)];
    let mut n = 1;
    let mut crossings: Vec<f32> = [0.0, far]
        .into_iter()
        .filter(|side| (x0 < *side) != (x1 < *side))
        .map(|side| y0 + (side - x0) / (x1 - x0) * (y1 - y0))
        .collect();
    crossings.sort_by(f32::total_cmp);
    for y in crossings {
        if y > y0 && y < y1 {
            cuts[n] = (x0 + (y - y0) / (y1 - y0) * (x1 - x0), y);
            n += 1;
        }
    }
    cuts[n] = (x1, y1);
    for pair in cuts[..=n].windows(2) {
        let [(cx0, cy0), (cx1, cy1)] = [pair[0], pair[1]];
        // A part outside is clamped to the side that it is past.
        let hold = |x: f32| x.clamp(0.0, far);
        let (cx0, cx1) = if cx0 <= 0.0 && cx1 <= 0.0 || cx0 >= far && cx1 >= far {
            (hold(0.5 * (cx0 + cx1)), hold(0.5 * (cx0 + cx1)))
        } else {
            (hold(cx0), hold(cx1))
        };
        sweep_part(cells, stride, height, far, sign, (cx0, cy0), (cx1, cy1));
    }
}

/// [`sweep`] for an edge wholly inside the grid's columns (or clamped to one
/// side), from `(x0, y0)` down to `(x1, y1)`, with `sign` giving the
/// direction in which it was drawn.
fn sweep_part(
    cells: &mut [f32],
    stride: usize,
    height: usize,
    far: f32,
    sign: f32,
    (x0, y0): (f32, f32),
    (x1, y1): (f32, f32),
) {
    if y1 - y0 <= f32::EPSILON {
        return;
    }
    let dxdy = (x1 - x0) / (y1 - y0);
    let top = y0.max(0.0);
    let bottom = y1.min(height as f32);
    if top >= bottom {
        return;
    }
    let mut x = x0 + (top - y0) * dxdy;
    let mut y = top.floor() as usize;
    while (y as f32) < bottom {
        let row_top = (y as f32).max(top);
        let row_bottom = ((y + 1) as f32).min(bottom);
        let dy = row_bottom - row_top;
        let x_next = x + dxdy * dy;
        let d = dy * sign;
        let (left, right) = if x < x_next { (x, x_next) } else { (x_next, x) };
        let (left, right) = (left.clamp(0.0, far), right.clamp(0.0, far));
        let row = &mut cells[y * stride..(y + 1) * stride];
        let left_floor = left.floor();
        let first = left_floor as usize;
        let last = right.ceil() as usize;
        if last <= first + 1 {
            // Within one column: the edge's midpoint splits the cover.
            let mid = 0.5 * (left + right) - left_floor;
            row[first] += d * (1.0 - mid);
            row[first + 1] += d * mid;
        } else {
            // Across several columns: a triangle at each end, trapezoids
            // between.
            let slope = 1.0 / (right - left);
            let left_part = 1.0 - (left - left_floor);
            let first_area = 0.5 * slope * left_part * left_part;
            let right_part = right - (last as f32 - 1.0);
            let last_area = 0.5 * slope * right_part * right_part;
            row[first] += d * first_area;
            if last == first + 2 {
                row[first + 1] += d * (1.0 - first_area - last_area);
            } else {
                let second = slope * (left_part + 0.5);
                row[first + 1] += d * (second - first_area);
                for cell in &mut row[first + 2..last - 1] {
                    *cell += d * slope;
                }
                let before_last = second + (last - first - 3) as f32 * slope;
                row[last - 1] += d * (1.0 - before_last - last_area);
            }
            row[last] += d * last_area;
        }
        x = x_next;
        y += 1;
    }
}

/// Rasterize straight to PNG bytes.
pub fn rasterize_png(scene: &Scene, opts: &RasterOptions) -> Result<Vec<u8>> {
    rasterize(scene, opts)?
        .encode_png()
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot encode PNG: {e}")))
}

// Why not the CLI or the UI: one pixel's coverage by one edge, the darkening curve and the
// placement on whole pixels are numbers that no picture shows on its own. The CLI tests read
// the rows and columns of a rendered stroke.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_rectangle_covers_whole_pixels_fully_and_edge_pixels_by_their_part() {
        // x from 1.25 to 3.5, y from 1.0 to 2.5 on a 5 by 4 grid.
        let mut path = BezPath::new();
        path.move_to((1.25, 1.0));
        path.line_to((3.5, 1.0));
        path.line_to((3.5, 2.5));
        path.line_to((1.25, 2.5));
        path.close_path();
        let cover = area_coverage(&path, 5, 4);
        let at = |x: usize, y: usize| cover[y * 5 + x];
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(near(at(2, 1), 1.0), "{}", at(2, 1));
        assert!(near(at(1, 1), 0.75), "{}", at(1, 1));
        assert!(near(at(3, 1), 0.5), "{}", at(3, 1));
        assert!(near(at(2, 2), 0.5), "{}", at(2, 2));
        assert!(near(at(1, 2), 0.375), "{}", at(1, 2));
        assert!(near(at(0, 1), 0.0), "{}", at(0, 1));
        assert!(near(at(4, 1), 0.0), "{}", at(4, 1));
        assert!(near(at(2, 0), 0.0), "{}", at(2, 0));
        assert!(near(at(2, 3), 0.0), "{}", at(2, 3));
        // A counter wound the other way empties what it covers.
        path.move_to((2.0, 1.0));
        path.line_to((2.0, 2.0));
        path.line_to((3.0, 2.0));
        path.line_to((3.0, 1.0));
        path.close_path();
        let cover = area_coverage(&path, 5, 4);
        assert!(near(cover[5 + 2], 0.0), "{}", cover[5 + 2]);
        assert!(near(cover[5 + 1], 0.75), "{}", cover[5 + 1]);
    }

    /// The fraction of pixel `(x, y)` inside `path` by counting a dense grid
    /// of sample points, nonzero winding: the slow, obviously right answer
    /// that the accumulation must agree with.
    fn sampled_coverage(path: &BezPath, x: usize, y: usize) -> f32 {
        const N: usize = 64;
        let mut edges = Vec::new();
        let (mut start, mut last) = (kurbo::Point::ZERO, kurbo::Point::ZERO);
        kurbo::flatten(path.iter(), FLATNESS, |el| match el {
            PathEl::MoveTo(p) => {
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                edges.push((last, p));
                last = p;
            }
            PathEl::ClosePath => {
                edges.push((last, start));
                last = start;
            }
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        });
        if last != start {
            edges.push((last, start));
        }
        let mut inside = 0;
        for j in 0..N {
            for i in 0..N {
                let px = x as f64 + (i as f64 + 0.5) / N as f64;
                let py = y as f64 + (j as f64 + 0.5) / N as f64;
                let mut winding = 0i32;
                for &(a, b) in &edges {
                    if (a.y <= py) != (b.y <= py) {
                        let cross = a.x + (py - a.y) / (b.y - a.y) * (b.x - a.x);
                        if cross > px {
                            winding += if b.y > a.y { 1 } else { -1 };
                        }
                    }
                }
                if winding != 0 {
                    inside += 1;
                }
            }
        }
        inside as f32 / (N * N) as f32
    }

    // Unit layer: the accumulation is checked against counting sample
    // points, pixel by pixel, on shapes with curves, slanted edges that
    // cross several columns in one row, contours wound both ways and parts
    // past every edge of the picture; no rendered glyph isolates one of
    // those.
    #[test]
    fn area_coverage_agrees_with_dense_point_sampling() {
        let (width, height) = (14usize, 11usize);
        let mut shapes: Vec<BezPath> = Vec::new();
        // A circle-ish blob with an opposite-wound hole.
        let mut p = BezPath::new();
        p.move_to((7.3, 1.2));
        p.curve_to((11.9, 1.2), (11.9, 8.6), (7.3, 8.6));
        p.curve_to((2.7, 8.6), (2.7, 1.2), (7.3, 1.2));
        p.close_path();
        p.move_to((7.3, 3.1));
        p.curve_to((5.1, 3.1), (5.1, 6.7), (7.3, 6.7));
        p.curve_to((9.5, 6.7), (9.5, 3.1), (7.3, 3.1));
        p.close_path();
        shapes.push(p);
        // Long thin slanted strokes: each row crosses several columns.
        let mut p = BezPath::new();
        p.move_to((0.4, 0.3));
        p.line_to((13.6, 2.9));
        p.line_to((13.6, 3.55));
        p.line_to((0.4, 0.95));
        p.close_path();
        p.move_to((1.0, 10.7));
        p.line_to((12.5, 7.1));
        p.line_to((12.9, 7.4));
        p.line_to((1.4, 11.0));
        p.close_path();
        shapes.push(p);
        // Pseudo-random simple polygons (vertices in angle order round a
        // centre, so no edge crosses another, as the font's unioned
        // outlines never do), some vertices outside the picture, some
        // edges curved.
        let mut seed = 0x2545_F491u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 10_000) as f64 / 10_000.0
        };
        for _ in 0..6 {
            let centre = (next() * 14.0, next() * 11.0);
            let n = 3 + (next() * 6.0) as usize;
            let mut angles: Vec<f64> = (0..n).map(|_| next() * std::f64::consts::TAU).collect();
            angles.sort_by(f64::total_cmp);
            let points: Vec<(f64, f64)> = angles
                .iter()
                .map(|a| {
                    let r = 2.0 + next() * 9.0;
                    (centre.0 + r * a.cos(), centre.1 + r * a.sin())
                })
                .collect();
            let mut p = BezPath::new();
            p.move_to(points[0]);
            for (i, &pt) in points.iter().enumerate().skip(1) {
                if next() < 0.3 {
                    // A control point pulled towards the centre keeps the
                    // curve from crossing its neighbours.
                    let prev = points[i - 1];
                    let mid = ((prev.0 + pt.0) / 2.0, (prev.1 + pt.1) / 2.0);
                    let c = (
                        mid.0 + (centre.0 - mid.0) * 0.4,
                        mid.1 + (centre.1 - mid.1) * 0.4,
                    );
                    p.quad_to(c, pt);
                } else {
                    p.line_to(pt);
                }
            }
            p.close_path();
            shapes.push(p);
        }
        // Sampling a pixel on a 64 by 64 grid is within about 0.011 of the
        // area for each edge through it; two edges through one pixel can
        // disagree by 0.03 with no fault in the accumulation.
        let mut wrong = Vec::new();
        for (i, path) in shapes.iter().enumerate() {
            let fast = area_coverage(path, width, height);
            for y in 0..height {
                for x in 0..width {
                    let slow = sampled_coverage(path, x, y);
                    let got = fast[y * width + x];
                    if (slow - got).abs() > 0.03 {
                        wrong.push(format!(
                            "shape {i} pixel ({x}, {y}): accumulated {got}, sampled {slow}"
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_slanted_edge_sweeps_its_triangle_across_columns() {
        // A right triangle: (0,0) (4,0) (0,4) covers half the 4 by 4 grid.
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((4.0, 0.0));
        path.line_to((0.0, 4.0));
        path.close_path();
        let cover = area_coverage(&path, 4, 4);
        let total: f32 = cover.iter().sum();
        assert!((total - 8.0).abs() < 1e-3, "{total}");
        // The diagonal pixels are half covered, those inside full.
        assert!((cover[0] - 1.0).abs() < 1e-4);
        assert!((cover[3] - 0.5).abs() < 1e-4);
        assert!((cover[4 + 2] - 0.5).abs() < 1e-4);
        assert!(cover[4 + 3].abs() < 1e-4);
    }

    // Unit layer: one pixel's value from one bar, before any glyph, pen or
    // font gets between the raster and its measurement.
    #[test]
    fn a_bar_on_the_baseline_fills_its_row_by_its_coverage_darkened_for_the_size() {
        let mut bar = BezPath::new();
        bar.move_to((64.0, 0.0));
        bar.line_to((936.0, 0.0));
        bar.line_to((936.0, 72.0));
        bar.line_to((64.0, 72.0));
        bar.close_path();
        let scene = Scene {
            commands: vec![DrawCmd::Fill {
                path: bar,
                role: Role::Outline,
            }],
            frame: Rect::new(64.0, 0.0, 936.0, 72.0),
            labels: Vec::new(),
            em: 1000.0,
        };
        let pixmap = rasterize_scaled(&scene, 0.012, 3, true, (0.0, 0.0)).unwrap();
        let placed = placement(scene.frame, 0.012, 3, (0.0, 0.0));
        assert_eq!(placed.origin, (3.0, 4.0));
        let at = |x: u32, y: u32| 255 - pixmap.pixel(x, y).unwrap().red();
        // 0.864 of the row above the baseline, of ink 235: at 12 px Core
        // Text's smoothing makes it 1 - 0.136^1.4 = 0.939 of it, FreeType
        // keeps 0.864.
        let want = match Smoothing::PLATFORM {
            Smoothing::CoreText => 221,
            Smoothing::Linear => 203,
        };
        assert_eq!(
            at(8, 3),
            want,
            "{:?}",
            (0..6).map(|y| at(8, y)).collect::<Vec<_>>()
        );
        // Paper either side stays paper: the darkening never spreads ink.
        assert_eq!(at(8, 4), 0);
        assert_eq!(at(8, 2), 0);
        // Fitted to a height, the same bar is its plain coverage.
        let fitted = Scene { em: 0.0, ..scene };
        let pixmap = rasterize_scaled(&fitted, 0.012, 3, true, (0.0, 0.0)).unwrap();
        assert_eq!(255 - pixmap.pixel(8, 3).unwrap().red(), 203);
    }

    // Unit layer: the curve's ends and its interpolation are numbers that no
    // picture shows on their own.
    #[test]
    fn core_text_smoothing_darkens_more_as_the_size_grows_and_holds_past_the_curve() {
        let s = Smoothing::CoreText;
        assert_eq!(s.exponent(6.0), 1.30);
        assert_eq!(s.exponent(12.0), 1.40);
        assert!((s.exponent(13.0) - 1.45).abs() < 1e-6);
        assert_eq!(s.exponent(500.0), 6.10);
        assert_eq!(s.ink(0.0, 12.0), 0.0);
        assert_eq!(s.ink(1.0, 12.0), 1.0);
        assert!(s.ink(0.5, 12.0) > 0.6);
        assert_eq!(Smoothing::Linear.ink(0.5, 12.0), 0.5);
    }

    #[test]
    fn placement_puts_the_origin_on_a_pixel_and_keeps_the_margin() {
        let frame = Rect::new(-40.0, -120.0, 1990.0, 880.0);
        let p = placement(frame, 0.012, 3, (0.0, 0.0));
        assert_eq!(p.origin, (4.0, 14.0));
        assert_eq!((p.width, p.height), (31, 19));
        let p = placement(frame, 0.012, 3, (0.5, 0.25));
        assert_eq!(p.origin, (3.5, 14.25));
        let p = placement(frame, 0.012, 3, (1.0, 2.0));
        assert_eq!(p.origin, (4.0, 14.0));
    }
}
