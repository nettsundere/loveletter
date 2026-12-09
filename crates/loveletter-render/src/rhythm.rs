//! Rhythm: what a reader sees in a rendered word, as numbers. A typographer
//! looks at three things in a word. Its *colour* is even when every letter
//! carries the same weight of ink. Its *spacing* is even when the white
//! between neighbours is the same all along. Its *counters* are even when
//! the white inside the letters is of one kind. Nothing here reads an
//! outline. The measure works on the rasterised line and the layout's
//! advances, which are both in memory when the PNG is written. So it
//! measures the picture that the eye gets, with hinting, overshoot and
//! anti-aliasing included. An agent gets these numbers back from
//! `render text --measure` or `font rhythm`, and can steer without a screenshot.
//!
//! How `font score` should use this: call [`rhythm_of`] on the same raster
//! that the specimen is drawn from. Take [`Rhythm::rhythm`] as the word-level
//! term of the score. When the score has to say *what* is off, take the three
//! parts instead: `colour`, `spacing` and `counters` are each in `[0, 1]`,
//! and `1` means perfectly even. The glyph rows in [`Rhythm::glyphs`] name
//! the outliers, so a remark can point at a letter. Every number is divided
//! by the x-height in pixels. So the same word gets the same score at any
//! `--height`, and the score can compare texts rendered at different sizes.

use loveletter_font::measure::ink_runs_at_y;
use loveletter_font::{Font, Layout, Metrics};
use serde::Serialize;
use tiny_skia::Pixmap;

use crate::RasterOptions;

/// The evenness of one quantity: a set of samples, their mean, their spread
/// relative to the mean, and that spread turned into a score.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evenness {
    /// `1 / (1 + variation)`: `1` when every sample is the same, falling
    /// towards `0` as the spread grows.
    pub evenness: f64,
    /// Coefficient of variation: population standard deviation over the
    /// mean. `0` when there are fewer than two samples or no ink.
    pub variation: f64,
    /// Mean of the samples, in the unit the field is measured in.
    pub mean: f64,
    /// How many glyphs (or gaps) went into it.
    pub samples: usize,
}

impl Evenness {
    fn of(samples: &[f64]) -> Evenness {
        let n = samples.len();
        if n == 0 {
            return Evenness {
                evenness: 1.0,
                variation: 0.0,
                mean: 0.0,
                samples: 0,
            };
        }
        let mean = samples.iter().sum::<f64>() / n as f64;
        let variance = samples.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / n as f64;
        let variation = if mean > 0.0 && n > 1 {
            variance.sqrt() / mean
        } else {
            0.0
        };
        Evenness {
            evenness: 1.0 / (1.0 + variation),
            variation: tidy(variation),
            mean: tidy(mean),
            samples: n,
        }
    }
}

/// One glyph's part of the word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GlyphRhythm {
    #[serde(rename = "char")]
    pub ch: char,
    pub glyph: Option<String>,
    /// Ink density of the advance box: mean coverage over the cell, `0`
    /// for a space or a missing glyph, `1` for solid black.
    pub ink: f64,
    /// Enclosed white inside the glyph, in x-heights squared. `0` for a
    /// letter with no counter, such as `l` or `v`.
    pub counter: f64,
    /// White between this glyph and the next, measured across the x-height
    /// band and given in x-heights. `None` after the last letter of a word,
    /// because a space is not a gap that has to stay even.
    pub gap_after: Option<f64>,
}

/// The rendered word as numbers. See the module doc for what each means.
///
/// `rhythm` is the arithmetic mean of `colour.evenness`, `spacing.evenness`
/// and `counters.evenness`, each `1 / (1 + coefficient of variation)`. So it
/// lies in `[0, 1]`, and each part has the same weight in it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rhythm {
    /// Composite in `[0, 1]`: `(colour + spacing + counters) / 3`.
    pub rhythm: f64,
    /// The ink density of each glyph cell along the line. It measures even
    /// colour.
    pub colour: Evenness,
    /// White between neighbouring letters at the x-height band, in
    /// x-heights. It measures even spacing.
    pub spacing: Evenness,
    /// Enclosed white for each glyph that has any, in x-heights squared. It
    /// measures balanced counters.
    pub counters: Evenness,
    /// Every position on the line that has an advance, in visual order. A
    /// mark shares the row of its base.
    pub glyphs: Vec<GlyphRhythm>,
}

/// One advance box on the raster, in pixel columns.
struct Cell {
    ch: char,
    glyph: Option<String>,
    /// Where the glyph's origin sits on the line, in font units.
    origin: f64,
    /// Left and right edges, exact.
    x0: f32,
    x1: f32,
    /// Columns covered, clamped to the image.
    c0: usize,
    c1: usize,
}

/// Coverage of one pixel, `0` for the page and `1` for solid black,
/// whether the background is white or transparent. The colour is
/// premultiplied, so the alpha is an upper bound on the colour, and
/// `alpha - mean colour` is how dark the ink is.
fn ink_of(p: tiny_skia::PremultipliedColorU8) -> f32 {
    let mean = (f32::from(p.red()) + f32::from(p.green()) + f32::from(p.blue())) / 3.0;
    ((f32::from(p.alpha()) - mean) / 255.0).clamp(0.0, 1.0)
}

/// Where the rasterizer put the frame. This uses the same arithmetic as
/// `rasterize`, so that a font unit lands on the pixel that it was drawn at. Returns
/// (scale in px per unit, margin in px). The frame of a text scene is
/// `0..width` by `descender..ascender`.
fn pixel_scale(metrics: &Metrics, opts: &RasterOptions) -> (f32, f32) {
    let fh = (metrics.ascender - metrics.descender).max(1.0) as f32;
    let margin = (opts.height as f32 * opts.margin).round();
    let scale = (opts.height as f32 - 2.0 * margin) / fh;
    (scale, margin)
}

/// A glyph's outline in its own units, to find where its ink is on a row.
fn outline_of(font: &Font, cell: &Cell) -> Option<kurbo::BezPath> {
    let glyph = font.glyphs.get(cell.glyph.as_deref()?)?;
    let mut path = kurbo::BezPath::new();
    for c in &glyph.outline {
        path.extend(c.path.to_bezpath().ok()?);
    }
    (!path.elements().is_empty()).then_some(path)
}

/// Whether a pixel counts as ink when the measure looks for edges and holes.
const INK: f32 = 0.5;

/// Measure a rasterised line. `layout` is the line that the raster was drawn
/// from, and `opts` holds the options that it was drawn with. With them, the
/// advances can be mapped onto the pixels. `font` supplies the metrics that
/// place the x-height band.
pub fn rhythm_of(font: &Font, layout: &Layout, pixmap: &Pixmap, opts: &RasterOptions) -> Rhythm {
    let m = &font.metrics;
    let (scale, margin) = pixel_scale(m, opts);
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    let ink: Vec<f32> = pixmap.pixels().iter().map(|p| ink_of(*p)).collect();
    let at = |x: usize, y: usize| ink[y * width + x];

    let px_x = |fx: f64| margin + fx as f32 * scale;
    let px_y = |fy: f64| margin + (m.ascender - fy) as f32 * scale;
    let x_height_px = (m.x_height as f32 * scale).max(1.0);
    let row = |fy: f64| (px_y(fy).round().max(0.0) as usize).min(height);
    let band_top = row(m.x_height);
    let band_bottom = row(0.0);
    // The frame's rows. The margin above and below counts as page, not as
    // cell, so that the density does not thin as the margin grows.
    let (top, bottom) = (row(m.ascender), row(m.descender));
    let rows = bottom.saturating_sub(top);

    // A mark has no advance of its own. Its ink falls in its base's cell and
    // counts toward that letter's colour, so here it is not a position on the
    // line.
    let mut cells: Vec<Cell> = layout
        .glyphs
        .iter()
        .filter(|p| p.advance > 0.0)
        .map(|p| {
            let x0 = px_x(p.x);
            let x1 = px_x(p.x + p.advance);
            let c0 = (x0.round().max(0.0) as usize).min(width);
            let c1 = (x1.round().max(0.0) as usize).clamp(c0, width);
            Cell {
                ch: p.ch,
                glyph: p.glyph.clone(),
                origin: p.x,
                x0,
                x1,
                c0,
                c1,
            }
        })
        .collect();
    cells.sort_by(|a, b| a.x0.total_cmp(&b.x0));

    // Colour: mean coverage over each cell, descender to ascender.
    let density = |c: &Cell| -> f64 {
        let cols = c.c1.saturating_sub(c.c0);
        if cols == 0 || rows == 0 {
            return 0.0;
        }
        let sum: f32 = (c.c0..c.c1)
            .flat_map(|x| (top..bottom).map(move |y| (x, y)))
            .map(|(x, y)| at(x, y))
            .sum();
        f64::from(sum) / (cols * rows) as f64
    };
    let densities: Vec<f64> = cells.iter().map(density).collect();
    let inked: Vec<bool> = densities.iter().map(|d| *d > 0.0).collect();

    // Spacing: the white across each boundary between two inked neighbours,
    // row by row across the x-height band. The two cells bound it, so that a
    // third letter never joins in.
    let mut gaps: Vec<Option<f64>> = vec![None; cells.len()];
    for i in 0..cells.len().saturating_sub(1) {
        if !(inked[i] && inked[i + 1]) {
            continue;
        }
        let (left, right) = (&cells[i], &cells[i + 1]);
        let between = ((left.x1 + right.x0) / 2.0).round().max(0.0) as usize;
        if between >= width || band_top >= band_bottom {
            continue;
        }
        let (left_ink, right_ink) = (outline_of(font, left), outline_of(font, right));
        let lo = left.c0;
        let hi = right.c1.min(width);
        let mut total = 0.0;
        for y in band_top..band_bottom {
            // Measure midway between the two letters' own ink on this row, so
            // that a kerned pair whose boxes overlap is still measured between
            // its letters. Where either letter has no ink on this row, use the
            // midpoint of the boxes.
            let fy = m.ascender - f64::from((y as f32 + 0.5 - margin) / scale);
            let edges = left_ink
                .as_ref()
                .zip(right_ink.as_ref())
                .and_then(|(l, r)| {
                    let l = ink_runs_at_y(l, fy).last()?.1 + left.origin;
                    let r = ink_runs_at_y(r, fy).first()?.0 + right.origin;
                    Some((l + r) / 2.0)
                });
            let boundary = edges.map_or(between, |mid| {
                (px_x(mid).round().max(0.0) as usize).min(width.saturating_sub(1))
            });
            if at(boundary, y) >= INK {
                continue;
            }
            let mut l = boundary;
            while l > lo && at(l - 1, y) < INK {
                l -= 1;
            }
            let mut r = boundary + 1;
            while r < hi && at(r, y) < INK {
                r += 1;
            }
            total += (r - l) as f64;
        }
        let rows = (band_bottom - band_top) as f64;
        gaps[i] = Some(total / rows / f64::from(x_height_px));
    }

    // Counters: white inside a cell that no path of white connects to the
    // cell's own border.
    let counters: Vec<f64> = cells
        .iter()
        .zip(&inked)
        .map(|(c, has_ink)| {
            if !has_ink {
                return 0.0;
            }
            enclosed_white(&ink, width, c.c0..c.c1, top..bottom) / f64::from(x_height_px).powi(2)
        })
        .collect();

    let glyphs: Vec<GlyphRhythm> = cells
        .iter()
        .enumerate()
        .map(|(i, c)| GlyphRhythm {
            ch: c.ch,
            glyph: c.glyph.clone(),
            ink: tidy(densities[i]),
            counter: tidy(counters[i]),
            gap_after: gaps[i].map(tidy),
        })
        .collect();

    let colour = Evenness::of(
        &densities
            .iter()
            .zip(&inked)
            .filter(|(_, ink)| **ink)
            .map(|(d, _)| *d)
            .collect::<Vec<_>>(),
    );
    let spacing = Evenness::of(&gaps.iter().flatten().copied().collect::<Vec<_>>());
    let counters = Evenness::of(
        &counters
            .iter()
            .copied()
            .filter(|c| *c > 0.0)
            .collect::<Vec<_>>(),
    );
    let rhythm = tidy((colour.evenness + spacing.evenness + counters.evenness) / 3.0);
    Rhythm {
        rhythm,
        colour: Evenness {
            evenness: tidy(colour.evenness),
            ..colour
        },
        spacing: Evenness {
            evenness: tidy(spacing.evenness),
            ..spacing
        },
        counters: Evenness {
            evenness: tidy(counters.evenness),
            ..counters
        },
        glyphs,
    }
}

/// White pixels in the cell (`columns` by `rows` of the image) that a flood
/// fill from the cell's border, through white, never reaches. These are the
/// counters, counted in pixels.
fn enclosed_white(
    ink: &[f32],
    width: usize,
    columns: std::ops::Range<usize>,
    rows: std::ops::Range<usize>,
) -> f64 {
    let (cols, height) = (columns.len(), rows.len());
    if cols == 0 || height == 0 {
        return 0.0;
    }
    let white = |x: usize, y: usize| ink[(rows.start + y) * width + columns.start + x] < INK;
    let mut seen = vec![false; cols * height];
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let push = |x: usize, y: usize, seen: &mut Vec<bool>, stack: &mut Vec<(usize, usize)>| {
        if !seen[y * cols + x] && white(x, y) {
            seen[y * cols + x] = true;
            stack.push((x, y));
        }
    };
    for x in 0..cols {
        push(x, 0, &mut seen, &mut stack);
        push(x, height - 1, &mut seen, &mut stack);
    }
    for y in 0..height {
        push(0, y, &mut seen, &mut stack);
        push(cols - 1, y, &mut seen, &mut stack);
    }
    let mut reached = 0usize;
    while let Some((x, y)) = stack.pop() {
        reached += 1;
        if x > 0 {
            push(x - 1, y, &mut seen, &mut stack);
        }
        if x + 1 < cols {
            push(x + 1, y, &mut seen, &mut stack);
        }
        if y > 0 {
            push(x, y - 1, &mut seen, &mut stack);
        }
        if y + 1 < height {
            push(x, y + 1, &mut seen, &mut stack);
        }
    }
    let all_white = (0..cols)
        .flat_map(|x| (0..height).map(move |y| (x, y)))
        .filter(|(x, y)| white(*x, *y))
        .count();
    (all_white - reached) as f64
}

fn tidy(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

// Why not the CLI or the UI: these tests paint exact pixels by hand to know each answer. Through
// the CLI, a font and the rasteriser stand between the shape and the number.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use loveletter_font::{Font, LaidOutGlyph, Layout, Metrics};
    use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

    use super::*;

    /// Metrics 1000 upm, ascender 750, descender -250, x-height 500. With no
    /// margin at 100 px high, one font unit is a tenth of a pixel: the band
    /// is rows 25..75 and a 500-unit advance is 50 columns.
    fn font() -> Font {
        Font::new("Synthetic", "Regular", Metrics::default())
    }

    fn opts() -> RasterOptions {
        RasterOptions {
            height: 100,
            margin: 0.0,
            background: true,
        }
    }

    fn line(advances: &[f64]) -> Layout {
        let mut x = 0.0;
        let glyphs = advances
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let g = LaidOutGlyph {
                    ch: char::from(b'a' + i as u8),
                    glyph: Some(format!("g{i}")),
                    x,
                    y: 0.0,
                    advance: *a,
                    kern: 0.0,
                };
                x += a;
                g
            })
            .collect();
        Layout {
            text: String::new(),
            glyphs,
            width: x,
            missing: Vec::new(),
        }
    }

    fn page(width: u32) -> Pixmap {
        let mut p = Pixmap::new(width, 100).unwrap();
        p.fill(Color::WHITE);
        p
    }

    fn black(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32) {
        let mut paint = Paint::default();
        paint.set_color(Color::BLACK);
        paint.anti_alias = false;
        p.fill_rect(
            Rect::from_xywh(x, y, w, h).unwrap(),
            &paint,
            Transform::identity(),
            None,
        );
    }

    #[test]
    fn two_equal_squares_are_perfectly_even() {
        let layout = line(&[500.0, 500.0]);
        let mut p = page(100);
        // Each square is 20 px wide, centred in its 50 px cell, across the band.
        black(&mut p, 15.0, 25.0, 20.0, 50.0);
        black(&mut p, 65.0, 25.0, 20.0, 50.0);
        let r = rhythm_of(&font(), &layout, &p, &opts());
        assert_eq!(r.colour.evenness, 1.0);
        assert_eq!(r.colour.samples, 2);
        assert_eq!(r.glyphs[0].ink, r.glyphs[1].ink);
        assert!((r.glyphs[0].ink - 0.2).abs() < 0.01, "{}", r.glyphs[0].ink);
        // There is one gap of 30 px, which is 0.6 x-heights.
        assert_eq!(r.spacing.samples, 1);
        assert!((r.spacing.mean - 0.6).abs() < 0.02, "{}", r.spacing.mean);
        assert_eq!(r.glyphs[0].gap_after.map(|g| (g * 10.0).round()), Some(6.0));
        assert_eq!(r.glyphs[1].gap_after, None);
        assert_eq!(r.counters.samples, 0, "solid squares have no counter");
        assert_eq!(r.rhythm, 1.0);
    }

    #[test]
    fn one_wide_gap_lowers_spacing_evenness() {
        let layout = line(&[500.0, 500.0, 500.0]);
        let mut even = page(150);
        for x in [15.0, 65.0, 115.0] {
            black(&mut even, x, 25.0, 20.0, 50.0);
        }
        let mut uneven = page(150);
        // The second square sits close to the first, each inside its own
        // cell: a 3 px gap, then a 44 px gap. With two samples, the coefficient
        // of variation is at most 1, so the floor for a two-gap word is 0.5.
        for x in [28.0, 51.0, 115.0] {
            black(&mut uneven, x, 25.0, 20.0, 50.0);
        }
        let even = rhythm_of(&font(), &layout, &even, &opts());
        let uneven = rhythm_of(&font(), &layout, &uneven, &opts());
        assert_eq!(even.spacing.evenness, 1.0);
        assert!(
            uneven.spacing.evenness < 0.55,
            "{}",
            uneven.spacing.evenness
        );
        assert_eq!(uneven.glyphs[0].gap_after, Some(0.06));
        assert_eq!(uneven.glyphs[1].gap_after, Some(0.88));
        assert!(uneven.rhythm < even.rhythm);
        assert_eq!(uneven.spacing.samples, 2);
    }

    #[test]
    fn a_hole_is_a_counter_and_a_lighter_square_breaks_colour() {
        let layout = line(&[500.0, 500.0]);
        let mut p = page(100);
        black(&mut p, 15.0, 25.0, 20.0, 50.0);
        black(&mut p, 65.0, 25.0, 20.0, 50.0);
        // A 10 x 10 hole in the second square: 100 px of enclosed white,
        // 0.04 x-heights squared at 50 px an x-height.
        let mut paint = Paint::default();
        paint.set_color(Color::WHITE);
        paint.anti_alias = false;
        p.fill_rect(
            Rect::from_xywh(70.0, 40.0, 10.0, 10.0).unwrap(),
            &paint,
            Transform::identity(),
            None,
        );
        let r = rhythm_of(&font(), &layout, &p, &opts());
        assert_eq!(r.glyphs[0].counter, 0.0);
        assert!(
            (r.glyphs[1].counter - 0.04).abs() < 0.001,
            "{}",
            r.glyphs[1].counter
        );
        assert_eq!(r.counters.samples, 1);
        assert!(r.glyphs[1].ink < r.glyphs[0].ink);
        assert!(r.colour.evenness < 1.0);
        assert!(r.colour.variation > 0.0);
    }

    #[test]
    fn a_space_ends_the_word_and_counts_for_nothing() {
        let layout = line(&[500.0, 500.0, 500.0]);
        let mut p = page(150);
        black(&mut p, 15.0, 25.0, 20.0, 50.0);
        black(&mut p, 115.0, 25.0, 20.0, 50.0);
        let r = rhythm_of(&font(), &layout, &p, &opts());
        assert_eq!(r.colour.samples, 2, "the empty cell is not a colour sample");
        assert_eq!(r.spacing.samples, 0, "no gap crosses a space");
        assert_eq!(r.glyphs[1].ink, 0.0);
        assert_eq!(r.glyphs[0].gap_after, None);
    }

    #[test]
    fn transparent_and_white_backgrounds_measure_alike() {
        let layout = line(&[500.0, 500.0]);
        let mut white = page(100);
        let mut clear = Pixmap::new(100, 100).unwrap();
        for p in [&mut white, &mut clear] {
            black(p, 15.0, 25.0, 20.0, 50.0);
            black(p, 65.0, 25.0, 20.0, 50.0);
        }
        let a = rhythm_of(&font(), &layout, &white, &opts());
        let b = rhythm_of(&font(), &layout, &clear, &opts());
        assert_eq!(a, b);
    }

    #[test]
    fn pixel_scale_matches_the_rasterizer() {
        // Draw a known rectangle through the real rasterizer, and check that
        // the mapping places the cell on it. This shows that the measure and
        // the picture agree.
        use crate::{DrawCmd, Role, Scene, rasterize};
        let f = font();
        let m = &f.metrics;
        let opts = RasterOptions {
            height: 256,
            margin: 0.05,
            background: true,
        };
        let layout = line(&[600.0, 600.0]);
        let mut path = kurbo::BezPath::new();
        // A stem filling the first cell's middle third, baseline to x-height.
        path.move_to((200.0, 0.0));
        path.line_to((400.0, 0.0));
        path.line_to((400.0, m.x_height));
        path.line_to((200.0, m.x_height));
        path.close_path();
        let scene = Scene {
            commands: vec![DrawCmd::Fill {
                path,
                role: Role::Outline,
            }],
            frame: kurbo::Rect::new(0.0, m.descender, layout.width, m.ascender),
            labels: Vec::new(),
            em: 0.0,
        };
        let pixmap = rasterize(&scene, &opts).unwrap();
        let r = rhythm_of(&f, &layout, &pixmap, &opts);
        // The stem is a third of the cell's width and half its height, in
        // ink of 235/255: density 1/6 * 0.92.
        assert!(
            (r.glyphs[0].ink - 0.1536).abs() < 0.01,
            "{}",
            r.glyphs[0].ink
        );
        assert_eq!(r.glyphs[1].ink, 0.0);
        assert_eq!(r.glyphs[0].counter, 0.0);
    }
}
