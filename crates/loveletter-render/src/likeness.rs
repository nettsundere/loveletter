//! How alike two drawings of one character are, as a reader perceives their
//! shape.
//!
//! Each glyph is drawn small, cropped to its ink and set in a square. So its
//! position and its size do not count, but its width against its height
//! does. The square is blurred until the weight of the strokes no longer
//! counts. Then the two squares are compared by their correlation.
//!
//! A character built from the wrong parts, or with a part squeezed to a
//! speck, looks unlike the same character in a published typeface. Two
//! published typefaces of different weight and design score well above
//! [`LIKENESS_FLOOR`] for all but one character in a thousand. A text
//! recogniser cannot check a rare ideograph that it does not know; this
//! comparison still can.

use loveletter_font::{Font, Glyph};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::raster::rasterize_at;
use crate::scene::{Scene, SceneOptions, glyph_scene};

/// A likeness below this means that the character is drawn unlike the
/// reference. When Heiti and Hiragino Sans GB are compared over 27,000
/// ideographs, one character in a thousand falls below it.
pub const LIKENESS_FLOOR: f64 = 0.45;

/// The size, in pixels per em, at which each glyph is drawn.
const PX: f32 = 64.0;
/// The number of cells across the square in which a glyph is compared.
const CELLS: usize = 24;
/// The number of blur passes. There are enough that a stroke's weight no
/// longer counts, and few enough that the paths of the strokes still count.
const BLUR: usize = 6;

/// The comparison of one character.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Likeness {
    #[serde(rename = "char")]
    pub ch: char,
    pub glyph: String,
    /// The correlation of the two shapes, 1 for the same drawing.
    pub likeness: f64,
}

/// Compares every character of `chars` that both fonts draw, in the given
/// order. A character that either font lacks is left out.
pub fn likeness_of(ours: &Font, theirs: &Font, chars: &[char]) -> Vec<Likeness> {
    let glyph_of = |font: &Font| -> std::collections::HashMap<char, String> {
        font.glyphs
            .values()
            .flat_map(|g| g.unicodes.iter().map(move |c| (*c, g.name.clone())))
            .collect()
    };
    let (mine, reference) = (glyph_of(ours), glyph_of(theirs));
    chars
        .par_iter()
        .filter_map(|c| {
            let name = mine.get(c)?;
            let a = shape(ours, ours.glyphs.get(name)?)?;
            let b = shape(theirs, theirs.glyphs.get(reference.get(c)?)?)?;
            Some(Likeness {
                ch: *c,
                glyph: name.clone(),
                likeness: (correlation(&a, &b) * 1000.0).round() / 1000.0,
            })
        })
        .collect()
}

/// How much each measure counts towards [`Difference::difference`]: the
/// shape most, and the weight, the proportion and the size alike.
const SHAPE_SHARE: f64 = 0.55;
const OTHER_SHARE: f64 = 0.15;

/// How different two drawings of one character are, by four measures, each
/// from 0 (the same) to 1 (as different as the measure tells).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Difference {
    #[serde(rename = "char")]
    pub ch: char,
    pub glyph: String,
    /// The four measures together, the shape counting most: the order in
    /// which a person looks at the characters, most different first.
    pub difference: f64,
    /// One less the likeness of the two shapes (see [`likeness_of`]).
    pub shape: f64,
    /// How much darker or lighter one is than the other.
    pub weight: f64,
    /// How much wider against its height one is than the other.
    pub proportion: f64,
    /// How much taller or shorter on the em one is than the other.
    pub size: f64,
}

/// Measures every character of `chars` that both fonts draw against the
/// other font's drawing, in the given order. A character that either font
/// lacks is left out.
pub fn differences(ours: &Font, theirs: &Font, chars: &[char]) -> Vec<Difference> {
    let glyph_of = |font: &Font| -> std::collections::HashMap<char, String> {
        font.glyphs
            .values()
            .flat_map(|g| g.unicodes.iter().map(move |c| (*c, g.name.clone())))
            .collect()
    };
    let (mine, reference) = (glyph_of(ours), glyph_of(theirs));
    let round = |v: f64| (v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
    let ratio = |a: f64, b: f64| (a.max(1e-6) / b.max(1e-6)).ln().abs();
    chars
        .par_iter()
        .filter_map(|c| {
            let name = mine.get(c)?;
            let a = measured(ours, ours.glyphs.get(name)?)?;
            let b = measured(theirs, theirs.glyphs.get(reference.get(c)?)?)?;
            let shape = round(1.0 - correlation(&a.cells, &b.cells));
            let weight = round(ratio(a.ink, b.ink));
            let proportion = round(ratio(a.aspect, b.aspect));
            let size = round((a.height - b.height).abs() / b.height.max(1e-6));
            Some(Difference {
                ch: *c,
                glyph: name.clone(),
                difference: round(SHAPE_SHARE * shape + OTHER_SHARE * (weight + proportion + size)),
                shape,
                weight,
                proportion,
                size,
            })
        })
        .collect()
}

/// One pair on a comparison sheet: our glyph, the other font's glyph of the
/// same character, and how different they are.
#[derive(Debug, Clone, Copy)]
pub struct SheetPair<'a> {
    pub ours: (&'a Font, &'a Glyph),
    pub theirs: (&'a Font, &'a Glyph),
    pub difference: f64,
}

/// The pairs side by side, `per_row` to a row, in the given order: our glyph
/// on the left, the other font's on its right, both at our em, and under
/// each pair a bar as long as their difference. The bar needs no words, so
/// a sheet reads the same in any language.
pub fn comparison_scene(pairs: &[SheetPair<'_>], per_row: usize) -> Scene {
    use kurbo::{Affine, Rect, Shape};
    let per_row = per_row.max(1);
    let em = pairs
        .first()
        .map_or(1000.0, |p| f64::from(p.ours.0.metrics.upm.max(1)));
    let (cell_w, cell_h) = (2.4 * em, 1.6 * em);
    let mut commands = Vec::new();
    for (i, pair) in pairs.iter().enumerate() {
        let (col, row) = ((i % per_row) as f64, (i / per_row) as f64);
        let (x, top) = (col * cell_w, -row * cell_h);
        let baseline = top - 0.9 * em;
        for (k, (font, glyph)) in [pair.ours, pair.theirs].into_iter().enumerate() {
            let Ok(scene) = glyph_scene(font, glyph, &SceneOptions::SHAPE) else {
                continue;
            };
            let scale = em / f64::from(font.metrics.upm.max(1));
            let place =
                Affine::translate((x + k as f64 * 1.1 * em, baseline)) * Affine::scale(scale);
            commands.extend(scene.commands.iter().map(|c| c.transformed(place)));
        }
        let bar = Rect::new(
            x,
            baseline - 0.3 * em,
            x + 2.1 * em * pair.difference.clamp(0.02, 1.0),
            baseline - 0.22 * em,
        );
        commands.push(crate::scene::DrawCmd::Fill {
            path: bar.to_path(0.1),
            role: crate::scene::Role::Neighbour,
        });
    }
    let rows = pairs.len().div_ceil(per_row).max(1) as f64;
    Scene {
        commands,
        frame: kurbo::Rect::new(0.0, -rows * cell_h, per_row as f64 * cell_w, 0.0),
        labels: Vec::new(),
        em,
    }
}

/// The glyph's ink in a square of [`CELLS`] across, blurred.
fn shape(font: &Font, glyph: &Glyph) -> Option<Vec<f64>> {
    measured(font, glyph).map(|m| m.cells)
}

/// A glyph as the comparison sees it: its blurred square, and what the crop
/// to its ink takes away (how dark it is, how wide against how tall, how
/// tall against the em).
struct Measured {
    cells: Vec<f64>,
    /// The ink of the whole picture, as a fraction of a square em.
    ink: f64,
    /// The width of the ink against its height.
    aspect: f64,
    /// The height of the ink, as a fraction of the em.
    height: f64,
}

fn measured(font: &Font, glyph: &Glyph) -> Option<Measured> {
    let scene = glyph_scene(font, glyph, &SceneOptions::SHAPE).ok()?;
    let scale = PX / f32::from(font.metrics.upm.max(1));
    let size = (PX * 1.6) as u32;
    let origin = (PX * 0.3, PX * 0.3 + font.metrics.ascender as f32 * scale);
    let picture = rasterize_at(&scene, size, size, scale, origin).ok()?;
    let w = size as usize;
    let ink: Vec<f64> = picture
        .pixels()
        .iter()
        .map(|p| {
            let v = 1.0 - f64::from(p.red()) / 255.0;
            if v < 0.02 { 0.0 } else { v }
        })
        .collect();
    let (mut x0, mut y0, mut x1, mut y1) = (w, w, 0, 0);
    for y in 0..w {
        for x in 0..w {
            if ink[y * w + x] > 0.1 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    if x1 < x0 {
        return None;
    }
    let ink_total: f64 = ink.iter().sum::<f64>() / f64::from(PX * PX);
    let aspect = (x1 - x0 + 1) as f64 / (y1 - y0 + 1) as f64;
    let height = (y1 - y0 + 1) as f64 / f64::from(PX);
    let side = (x1 - x0 + 1).max(y1 - y0 + 1) as f64;
    let (cx, cy) = ((x0 + x1 + 1) as f64 / 2.0, (y0 + y1 + 1) as f64 / 2.0);
    let mut sum = vec![0.0; CELLS * CELLS];
    let mut count = vec![0.0; CELLS * CELLS];
    for y in 0..w {
        for x in 0..w {
            let u = ((x as f64 + 0.5 - cx) / side + 0.5) * CELLS as f64;
            let v = ((y as f64 + 0.5 - cy) / side + 0.5) * CELLS as f64;
            if u < 0.0 || v < 0.0 || u >= CELLS as f64 || v >= CELLS as f64 {
                continue;
            }
            let i = v as usize * CELLS + u as usize;
            sum[i] += ink[y * w + x];
            count[i] += 1.0;
        }
    }
    let mut cells: Vec<f64> = sum
        .iter()
        .zip(&count)
        .map(|(s, n)| if *n > 0.0 { s / n } else { 0.0 })
        .collect();
    for _ in 0..BLUR {
        cells = blurred(&cells);
    }
    Some(Measured {
        cells,
        ink: ink_total,
        aspect,
        height,
    })
}

/// Averages each cell with its eight neighbours, counting the cell itself
/// twice.
fn blurred(cells: &[f64]) -> Vec<f64> {
    let at = |x: i64, y: i64| -> Option<f64> {
        (x >= 0 && y >= 0 && (x as usize) < CELLS && (y as usize) < CELLS)
            .then(|| cells[y as usize * CELLS + x as usize])
    };
    (0..CELLS * CELLS)
        .map(|i| {
            let (x, y) = ((i % CELLS) as i64, (i / CELLS) as i64);
            let (mut sum, mut weight) = (0.0, 0.0);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(v) = at(x + dx, y + dy) {
                        let w = if dx == 0 && dy == 0 { 2.0 } else { 1.0 };
                        sum += v * w;
                        weight += w;
                    }
                }
            }
            sum / weight
        })
        .collect()
}

/// The correlation of two equally long lists of numbers.
fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma).powi(2);
        bb += (y - mb).powi(2);
    }
    ab / (aa.sqrt() * bb.sqrt()).max(1e-9)
}
