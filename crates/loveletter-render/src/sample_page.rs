//! The printed sample page: each style of a family set on paper, so that a
//! person sees the font at the sizes that a reader meets it.
//!
//! Each page of a style starts with the font's name as a heading. Then every
//! phrase follows at each size of a ladder, largest first. Each size is
//! captioned with its size in points. In lines, the phrases wrap to the
//! width of the paper, and the caption stands in the margin beside the first
//! line of each size. In columns (`vertical`), each size is a group of
//! columns, set top to bottom and right to left across the page, with the
//! caption above the group. What does not fit goes on to the next page.
//!
//! The pages are drawn at 300 dots per inch, exactly the size of the paper,
//! so that a printer prints them at their true size. The CLI writes them as
//! PNG files (`print sample`). Both apps hand the same pages to the
//! platform's print dialog.
//!
//! The phrases come from [`loveletter_font::sample_page`]. The captions are
//! drawn with the skeletons of the `latin-basic` template, stroked with a
//! round pen, so that they read the same in every font. The heading is set
//! in the font itself when the font draws every letter of its name.

use std::collections::HashMap;
use std::sync::OnceLock;

use kurbo::{Affine, BezPath, PathEl};
use loveletter_font::sample_page::{SamplePhrases, sample_phrases};
use loveletter_font::{Direction, Error, ErrorCode, Font, Result, layout_text, line_direction};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::paragraph::{break_lines_with, natural_line_height};
use crate::raster::draw_onto;
use crate::scene::{Scene, SceneOptions, text_scene};
use crate::vertical::{break_columns, column_scene};

/// The resolution that the pages are drawn at, in dots per inch.
pub const PRINT_DPI: u32 = 300;

/// The paper's margin on every side, in millimetres.
const MARGIN_MM: f64 = 15.0;
/// The room for the size captions to the left of the lines, in millimetres.
const GUTTER_MM: f64 = 16.0;
/// The space under the heading, in millimetres.
const UNDER_HEADING_MM: f64 = 8.0;
/// The size of the heading when the font sets it, and when the caption
/// skeletons draw it, in points.
const HEADING_PT: f64 = 20.0;
const HEADING_LABEL_PT: f64 = 14.0;
/// The size of the captions and the page numbers, in points.
const CAPTION_PT: f64 = 7.0;
/// The least space between two sizes, in millimetres.
const SIZE_GAP_MM: f64 = 4.0;

/// A sheet of paper: its name and its size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Paper {
    /// `a4`, `letter`, or `custom` for a size that a print dialog chose.
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Paper {
    pub fn a4() -> Self {
        Paper {
            name: "a4".into(),
            width_mm: 210.0,
            height_mm: 297.0,
        }
    }

    pub fn letter() -> Self {
        Paper {
            name: "letter".into(),
            width_mm: 215.9,
            height_mm: 279.4,
        }
    }

    /// The paper that `--paper` names: `a4` or `letter`.
    pub fn named(name: &str) -> Result<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "a4" => Ok(Paper::a4()),
            "letter" | "us-letter" => Ok(Paper::letter()),
            _ => Err(Error::new(
                ErrorCode::Usage,
                format!("`{name}` is not a paper that the sample page knows"),
            )
            .with_detail("paper", name)
            .with_hint("Pass `--paper a4` or `--paper letter`.")),
        }
    }

    /// The paper of a print dialog, `width` by `height` points: A4 or
    /// Letter when it is one of them, else a paper of that size.
    pub fn of_points(width: f64, height: f64) -> Self {
        let mm = |pt: f64| pt * 25.4 / 72.0;
        for paper in [Paper::a4(), Paper::letter()] {
            let (w, h) = paper.points();
            if (w - width).abs() < 2.0 && (h - height).abs() < 2.0 {
                return paper;
            }
        }
        Paper {
            name: "custom".into(),
            width_mm: mm(width),
            height_mm: mm(height),
        }
    }

    /// The size in points, 72 to the inch.
    pub fn points(&self) -> (f64, f64) {
        let pt = |mm: f64| mm * 72.0 / 25.4;
        (pt(self.width_mm), pt(self.height_mm))
    }

    /// The size in pixels at [`PRINT_DPI`].
    pub fn pixels(&self) -> (u32, u32) {
        let px = |mm: f64| (mm / 25.4 * f64::from(PRINT_DPI)).round().max(1.0) as u32;
        (px(self.width_mm), px(self.height_mm))
    }
}

/// One style to set: its name and its font.
#[derive(Debug, Clone, Copy)]
pub struct SampleStyle<'a> {
    pub name: &'a str,
    pub font: &'a Font,
}

/// What to set: the family's name, its styles, the sizes in points, the
/// paper, and whether the phrases are set in columns.
#[derive(Debug, Clone, Copy)]
pub struct SampleRequest<'a> {
    pub family: &'a str,
    pub styles: &'a [SampleStyle<'a>],
    pub sizes: &'a [f64],
    pub paper: &'a Paper,
    pub vertical: bool,
}

/// One page, ready to be drawn.
#[derive(Debug, Clone)]
pub struct SamplePage {
    pub style: String,
    /// The page's number among the style's pages, from 1.
    pub number: usize,
    /// How many pages the style takes.
    pub of: usize,
    pub paper: Paper,
    items: Vec<Item>,
}

/// What a style's pages set: the phrases, and how many pages they took.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct StyleSample {
    pub style: String,
    pub pages: usize,
    #[serde(flatten)]
    pub phrases: SamplePhrases,
}

/// Every page of the request, style after style, and what each style set.
#[derive(Debug, Clone)]
pub struct SampleSet {
    pub pages: Vec<SamplePage>,
    pub styles: Vec<StyleSample>,
}

/// Something placed on a page.
#[derive(Debug, Clone)]
enum Item {
    /// Text in the font: a scene drawn at `scale` pixels per font unit, its
    /// origin at `origin` pixels from the top left corner.
    Ink {
        scene: Scene,
        scale: f32,
        origin: (f32, f32),
    },
    /// A caption, drawn with the caption skeletons at `pt` points, its
    /// baseline at `baseline` pixels from the top. It starts at `x`, or
    /// ends there when `to_left`.
    Label {
        text: String,
        pt: f64,
        x: f64,
        baseline: f64,
        to_left: bool,
    },
}

/// Lay out the pages of every style of the request. Refuses when the
/// font draws none of the sample phrases, or when a size cannot print.
pub fn sample_pages(request: &SampleRequest<'_>) -> Result<SampleSet> {
    loveletter_font::sample_page::validate_sizes(request.sizes)?;
    let mut pages = Vec::new();
    let mut styles = Vec::new();
    for style in request.styles {
        let phrases = sample_phrases(style.font, request.vertical);
        let heading = format!("{} {}", request.family, style.name);
        let mut layout = PageLayout::new(style.font, &heading, request.paper);
        let texts: Vec<&str> = phrases.phrases.iter().map(|p| p.text.as_str()).collect();
        if request.vertical {
            layout.set_columns(&texts, request.sizes)?;
        } else {
            layout.set_lines(&texts, request.sizes)?;
        }
        let made = layout.finish(style.name);
        styles.push(StyleSample {
            style: style.name.to_owned(),
            pages: made.len(),
            phrases,
        });
        pages.extend(made);
    }
    if styles.iter().all(|s| s.phrases.phrases.is_empty()) {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font draws none of the sample phrases",
        )
        .with_hint(
            "Give it phrases of its own with `print phrases --set <phrase>`, or add a script with `font add-template <name>`.",
        ));
    }
    Ok(SampleSet { pages, styles })
}

impl SamplePage {
    /// Draw the page: white paper, black ink, at [`PRINT_DPI`].
    pub fn draw(&self) -> Result<Pixmap> {
        let (width, height) = self.paper.pixels();
        let mut pixmap = Pixmap::new(width, height)
            .ok_or_else(|| Error::new(ErrorCode::Internal, "cannot allocate the page"))?;
        pixmap.fill(tiny_skia::Color::WHITE);
        for item in &self.items {
            match item {
                Item::Ink {
                    scene,
                    scale,
                    origin,
                } => draw_onto(&mut pixmap, scene, *scale, *origin),
                Item::Label {
                    text,
                    pt,
                    x,
                    baseline,
                    to_left,
                } => draw_label(&mut pixmap, text, *pt, *x, *baseline, *to_left),
            }
        }
        Ok(pixmap)
    }

    /// The page as a PNG file in shades of grey, which says that it is
    /// drawn at [`PRINT_DPI`].
    pub fn png(&self) -> Result<Vec<u8>> {
        print_png(&self.draw()?)
    }
}

impl SampleSet {
    /// Every page as a PNG file ([`SamplePage::png`]), in order. The pages
    /// are drawn side by side, one per core.
    pub fn pngs(&self) -> Result<Vec<Vec<u8>>> {
        use rayon::prelude::*;
        self.pages.par_iter().map(SamplePage::png).collect()
    }
}

/// A drawn page as a greyscale PNG that records its resolution, so that a
/// program that opens it knows the size of the paper.
pub fn print_png(pixmap: &Pixmap) -> Result<Vec<u8>> {
    let grey: Vec<u8> = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[r, g, b, _]| {
            ((u32::from(*r) * 299 + u32::from(*g) * 587 + u32::from(*b) * 114 + 500) / 1000) as u8
        })
        .collect();
    let mut out = Vec::new();
    let failed = |e: png::EncodingError| {
        Error::new(
            ErrorCode::Internal,
            format!("cannot encode the page as PNG: {e}"),
        )
    };
    {
        let mut encoder = png::Encoder::new(&mut out, pixmap.width(), pixmap.height());
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        // Pixels per metre: 300 dpi is 11,811 to the metre.
        let per_metre = (f64::from(PRINT_DPI) / 0.0254).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: per_metre,
            yppu: per_metre,
            unit: png::Unit::Meter,
        }));
        let mut writer = encoder.write_header().map_err(failed)?;
        writer.write_image_data(&grey).map_err(failed)?;
        writer.finish().map_err(failed)?;
    }
    Ok(out)
}

/// Pixels in a length of paper.
fn mm(mm: f64) -> f64 {
    mm / 25.4 * f64::from(PRINT_DPI)
}

/// Pixels in a size in points.
fn pt(pt: f64) -> f64 {
    pt / 72.0 * f64::from(PRINT_DPI)
}

/// A size as its caption writes it: `72 pt`, `10.5 pt`.
fn size_caption(size: f64) -> String {
    let rounded = (size * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        format!("{} pt", rounded as i64)
    } else {
        format!("{rounded} pt")
    }
}

/// The pages of one style as they fill: a list of items per page, and
/// where the content starts and ends on each page.
struct PageLayout<'a> {
    font: &'a Font,
    heading: Vec<Item>,
    pages: Vec<Vec<Item>>,
    width: f64,
    height: f64,
    /// Where the content starts under the heading, in pixels from the top.
    top: f64,
    /// Where the content must end, in pixels from the top.
    bottom: f64,
    paper: Paper,
}

impl<'a> PageLayout<'a> {
    fn new(font: &'a Font, heading: &str, paper: &Paper) -> Self {
        let (width, height) = paper.pixels();
        let (width, height) = (f64::from(width), f64::from(height));
        let margin = mm(MARGIN_MM);
        let upm = f64::from(font.metrics.upm.max(1));
        // The heading in the font itself when the font draws every letter of
        // it, else drawn with the caption skeletons.
        let layout = layout_text(font, heading);
        let (heading, below) = if layout.missing.is_empty() && layout.width > 0.0 {
            let scale = pt(HEADING_PT) / upm;
            let baseline = margin + font.metrics.ascender.max(0.0) * scale;
            let item = text_scene(font, &layout, &SceneOptions::SHAPE).map(|scene| Item::Ink {
                scene,
                scale: scale as f32,
                origin: (margin as f32, baseline as f32),
            });
            (
                item.ok(),
                baseline - font.metrics.descender.min(0.0) * scale,
            )
        } else {
            let baseline = margin + pt(HEADING_LABEL_PT) * 0.75;
            (
                Some(Item::Label {
                    text: heading.to_owned(),
                    pt: HEADING_LABEL_PT,
                    x: margin,
                    baseline,
                    to_left: false,
                }),
                baseline + pt(HEADING_LABEL_PT) * 0.25,
            )
        };
        PageLayout {
            font,
            heading: heading.into_iter().collect(),
            pages: Vec::new(),
            width,
            height,
            top: below + mm(UNDER_HEADING_MM),
            // Room at the foot of the page for its number.
            bottom: height - margin,
            paper: paper.clone(),
        }
    }

    /// Start a page, and return its index.
    fn new_page(&mut self) -> usize {
        self.pages.push(self.heading.clone());
        self.pages.len() - 1
    }

    fn push(&mut self, page: usize, item: Item) {
        if let Some(items) = self.pages.get_mut(page) {
            items.push(item);
        }
    }

    /// Every phrase at every size, in lines that wrap to the paper.
    fn set_lines(&mut self, phrases: &[&str], sizes: &[f64]) -> Result<()> {
        let font = self.font;
        let margin = mm(MARGIN_MM);
        let x = margin + mm(GUTTER_MM);
        let text_width = self.width - x - margin;
        let upm = f64::from(font.metrics.upm.max(1));
        let mut page = self.new_page();
        let mut y = self.top;
        // Every phrase at every size is set by the same typesetter: building
        // it reads the whole font, and a family of many scripts paid that
        // once for every paragraph.
        let setter = loveletter_font::Typesetter::with_features(font, &[], None);
        for &size in sizes {
            let scale = pt(size) / upm;
            let line_height = natural_line_height(font) * scale;
            let ascent = font.metrics.ascender.max(0.0) * scale;
            let descent = -font.metrics.descender.min(0.0) * scale;
            let pad = ((line_height - ascent - descent) / 2.0).max(0.0);
            let mut captioned = None;
            for (i, phrase) in phrases.iter().enumerate() {
                if i > 0 {
                    y += line_height * 0.15;
                }
                let lines =
                    break_lines_with(&setter, phrase, Some(text_width / scale), &|l| l.width);
                for line in lines {
                    if y + line_height > self.bottom && y > self.top {
                        page = self.new_page();
                        y = self.top;
                    }
                    let baseline = y + pad + ascent;
                    // A line that reads right to left starts at the right.
                    let start = match line_direction(&line.text) {
                        Direction::RightToLeft => x + text_width - line.width * scale,
                        Direction::LeftToRight => x,
                    };
                    let scene = text_scene(font, &line, &SceneOptions::SHAPE)?;
                    self.push(
                        page,
                        Item::Ink {
                            scene,
                            scale: scale as f32,
                            origin: (start as f32, baseline as f32),
                        },
                    );
                    if captioned != Some(page) {
                        self.push(
                            page,
                            Item::Label {
                                text: size_caption(size),
                                pt: CAPTION_PT,
                                x: margin,
                                baseline,
                                to_left: false,
                            },
                        );
                        captioned = Some(page);
                    }
                    y += line_height;
                }
            }
            y += (line_height * 0.5).max(mm(SIZE_GAP_MM));
        }
        Ok(())
    }

    /// Every phrase at every size, in columns that run top to bottom, each
    /// size a group of columns, the groups right to left across the page.
    fn set_columns(&mut self, phrases: &[&str], sizes: &[f64]) -> Result<()> {
        let font = self.font;
        let margin = mm(MARGIN_MM);
        let (left, right) = (margin, self.width - margin);
        // The captions stand above the columns.
        let caption_band = pt(CAPTION_PT) * 2.0;
        let top = self.top + caption_band;
        let length = self.bottom - top;
        let upm = f64::from(font.metrics.upm.max(1));
        let mut page = self.new_page();
        let mut edge = right;
        for &size in sizes {
            let scale = pt(size) / upm;
            let pitch_units = natural_line_height(font);
            let pitch = pitch_units * scale;
            let caption = size_caption(size);
            let caption_width = label_width(&caption, CAPTION_PT);
            // The right edge of this size's columns on the page that it
            // was last captioned on.
            let mut captioned: Option<(usize, f64)> = None;
            for (i, phrase) in phrases.iter().enumerate() {
                if i > 0 {
                    edge -= pitch * 0.5;
                }
                let columns = break_columns(font, phrase, Some(length / scale), &[], None);
                let mut at = 0;
                while at < columns.len() {
                    let mut fit = ((edge - left) / pitch).floor().max(0.0) as usize;
                    if fit == 0 && edge < right {
                        page = self.new_page();
                        edge = right;
                        continue;
                    }
                    // A column wider than the whole page still takes one.
                    fit = fit.max(1);
                    let n = fit.min(columns.len() - at);
                    let chunk = &columns[at..at + n];
                    let (scene, _) =
                        column_scene(font, chunk, pitch_units, None, &SceneOptions::SHAPE)?;
                    let start = edge - n as f64 * pitch;
                    self.push(
                        page,
                        Item::Ink {
                            scene,
                            scale: scale as f32,
                            origin: (start as f32, top as f32),
                        },
                    );
                    if captioned.is_none_or(|(p, _)| p != page) {
                        self.push(
                            page,
                            Item::Label {
                                text: caption.clone(),
                                pt: CAPTION_PT,
                                x: edge,
                                baseline: top - pt(CAPTION_PT) * 0.6,
                                to_left: true,
                            },
                        );
                        captioned = Some((page, edge));
                    }
                    edge = start;
                    at += n;
                }
            }
            // The group is at least as wide as its caption.
            if let Some((p, group_right)) = captioned
                && p == page
            {
                edge = edge.min(group_right - caption_width);
            }
            edge -= (pitch * 0.6).max(mm(SIZE_GAP_MM));
        }
        Ok(())
    }

    /// The pages, each numbered at its foot.
    fn finish(self, style: &str) -> Vec<SamplePage> {
        let of = self.pages.len();
        let margin = mm(MARGIN_MM);
        let (right, foot) = (self.width - margin, self.height - margin / 2.0);
        self.pages
            .into_iter()
            .enumerate()
            .map(|(i, mut items)| {
                items.push(Item::Label {
                    text: format!("{}/{of}", i + 1),
                    pt: CAPTION_PT,
                    x: right,
                    baseline: foot,
                    to_left: true,
                });
                SamplePage {
                    style: style.to_owned(),
                    number: i + 1,
                    of,
                    paper: self.paper.clone(),
                    items,
                }
            })
            .collect()
    }
}

/// The caption skeletons: each character of the `latin-basic` template as
/// its centre lines, with its advance, and the template's pen width.
struct LabelFace {
    upm: f64,
    pen: f64,
    glyphs: HashMap<char, (f64, BezPath)>,
}

fn label_face() -> &'static LabelFace {
    static FACE: OnceLock<LabelFace> = OnceLock::new();
    FACE.get_or_init(|| {
        let mut glyphs = HashMap::new();
        let (mut upm, mut pen) = (1000.0, 78.0);
        if let Ok(template) = loveletter_font::template::builtin("latin-basic") {
            upm = f64::from(template.frame.upm.max(1));
            pen = template.frame.pen_width;
            for glyph in &template.glyphs {
                let mut path = BezPath::new();
                for stroke in &glyph.strokes {
                    if let Ok(p) = stroke.skeleton.to_bezpath() {
                        path.extend(p);
                    }
                }
                for &c in &glyph.unicodes {
                    glyphs.entry(c).or_insert((glyph.advance, path.clone()));
                }
            }
        }
        LabelFace { upm, pen, glyphs }
    })
}

/// A caption as the centre lines of its characters, `size` units tall to
/// the em and starting at the origin, with its width and the width of the
/// pen that strokes it. A character that the caption skeletons lack is left
/// out. A sheet that is drawn as a scene writes its words with this.
pub(crate) fn label_lines(text: &str, size: f64) -> (BezPath, f64, f64) {
    let face = label_face();
    let scale = size / face.upm;
    let mut lines = BezPath::new();
    let mut x = 0.0;
    for c in text.chars() {
        let Some((advance, path)) = face.glyphs.get(&c) else {
            continue;
        };
        lines.extend(Affine::translate((x, 0.0)) * Affine::scale(scale) * path.clone());
        x += advance * scale;
    }
    (lines, x, face.pen * scale)
}

/// How wide a caption is at `size` points, in pixels.
fn label_width(text: &str, size: f64) -> f64 {
    let face = label_face();
    let scale = pt(size) / face.upm;
    text.chars()
        .filter_map(|c| face.glyphs.get(&c))
        .map(|(advance, _)| advance * scale)
        .sum()
}

/// Draw a caption with the caption skeletons, stroked by a round pen.
fn draw_label(pixmap: &mut Pixmap, text: &str, size: f64, x: f64, baseline: f64, to_left: bool) {
    let face = label_face();
    let scale = pt(size) / face.upm;
    let mut pen_x = if to_left {
        x - label_width(text, size)
    } else {
        x
    };
    let mut builder = PathBuilder::new();
    for c in text.chars() {
        let Some((advance, path)) = face.glyphs.get(&c) else {
            continue;
        };
        // Font units, y up, to pixels, y down.
        let place = Affine::new([scale, 0.0, 0.0, -scale, pen_x, baseline]);
        for el in (place * path.clone()).elements() {
            match *el {
                PathEl::MoveTo(p) => builder.move_to(p.x as f32, p.y as f32),
                PathEl::LineTo(p) => builder.line_to(p.x as f32, p.y as f32),
                PathEl::QuadTo(c, p) => {
                    builder.quad_to(c.x as f32, c.y as f32, p.x as f32, p.y as f32);
                }
                PathEl::CurveTo(a, b, p) => builder.cubic_to(
                    a.x as f32, a.y as f32, b.x as f32, b.y as f32, p.x as f32, p.y as f32,
                ),
                PathEl::ClosePath => builder.close(),
            }
        }
        pen_x += advance * scale;
    }
    let Some(path) = builder.finish() else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(20, 20, 20, 255);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: (face.pen * scale) as f32,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

// Why not the CLI or the UI: the apps' print dialog hands over a paper size in points, which no
// CLI flag takes, and the caption of a size is drawn only into the picture.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn papers_are_drawn_at_their_true_size_and_sizes_are_captioned_in_points() {
        assert_eq!(Paper::a4().pixels(), (2480, 3508));
        assert_eq!(Paper::letter().pixels(), (2550, 3300));
        assert_eq!(Paper::of_points(595.0, 842.0).name, "a4");
        assert_eq!(Paper::of_points(612.0, 792.0).name, "letter");
        assert_eq!(Paper::of_points(500.0, 700.0).name, "custom");
        assert_eq!(size_caption(72.0), "72 pt");
        assert_eq!(size_caption(10.5), "10.5 pt");
    }
}
