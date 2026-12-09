//! A glyph's edges as the eye sees them at text size. The eye does not
//! resolve an outline. At reading size, it sees ink through a blur about half
//! a stroke wide. So a notch narrower than a stroke fills to grey, a sharp
//! apex rounds off, and a wide opening stays white. Spacing and kerning read
//! the sides of a glyph off this picture, not off the outline. That resolves
//! a conflict: the white in a wedge must count, and it must not. A deep
//! narrow wedge blurs shut and counts little; a wide one stays open and
//! counts.
//!
//! This module draws the picture from the outline alone: coverage per cell
//! from the ink runs on each scanline, then a Gaussian blur. So the font
//! crate needs no rasteriser. The picture is read once per glyph and kept
//! with the other measurements.

use kurbo::{BezPath, Shape};

use crate::measure::ink_runs_at_y;

/// The blurred picture of one glyph and the edges read off it.
#[derive(Debug, Clone)]
pub struct BlurredEdges {
    /// For each requested row: how far the edge that the eye sees lies in
    /// from the advance's right end, and from its left end. `None` where the
    /// eye sees no ink on the row.
    pub right: Vec<Option<f64>>,
    pub left: Vec<Option<f64>>,
}

/// The coverage at and above which the blurred picture counts as ink. A
/// straight edge blurs to exactly one half at the edge, so a stem keeps its
/// width and only corners, notches and thin ends move.
pub const INK: f64 = 0.5;

/// A small grid of ink coverage over a glyph, `columns` wide, y up.
struct Grid {
    x0: f64,
    y0: f64,
    cell: f64,
    columns: usize,
    rows: usize,
    coverage: Vec<f64>,
}

impl Grid {
    /// Coverage of the outline per cell. On each grid row, the ink runs of a
    /// few sub-rows are overlapped with the cell and averaged. The result is
    /// exact across and sampled upward.
    fn of(path: &BezPath, cell: f64, pad: f64) -> Option<Grid> {
        let b = path.bounding_box();
        if b.is_zero_area() && b.width() == 0.0 {
            return None;
        }
        let x0 = b.x0 - pad;
        let y0 = b.y0 - pad;
        let columns = ((b.x1 + pad - x0) / cell).ceil().max(1.0) as usize;
        let rows = ((b.y1 + pad - y0) / cell).ceil().max(1.0) as usize;
        let sub = 3usize;
        let mut coverage = vec![0.0; columns * rows];
        for r in 0..rows {
            for s in 0..sub {
                let y = y0 + cell * (r as f64 + (s as f64 + 0.5) / sub as f64);
                if !(b.y0..=b.y1).contains(&y) {
                    continue;
                }
                for (a, z) in ink_runs_at_y(path, y) {
                    let first = ((a - x0) / cell).floor().max(0.0) as usize;
                    let last = (((z - x0) / cell).ceil() as usize).min(columns);
                    for c in first..last {
                        let cx0 = x0 + c as f64 * cell;
                        let overlap = (z.min(cx0 + cell) - a.max(cx0)).max(0.0);
                        coverage[r * columns + c] += overlap / cell / sub as f64;
                    }
                }
            }
        }
        Some(Grid {
            x0,
            y0,
            cell,
            columns,
            rows,
            coverage,
        })
    }

    /// Gaussian blur with `sigma` in font units, separable, in place.
    fn blur(&mut self, sigma: f64) {
        let s = sigma / self.cell;
        let radius = (3.0 * s).ceil().max(1.0) as usize;
        let kernel: Vec<f64> = (0..=2 * radius)
            .map(|i| {
                let d = i as f64 - radius as f64;
                (-(d * d) / (2.0 * s * s)).exp()
            })
            .collect();
        let sum: f64 = kernel.iter().sum();
        let kernel: Vec<f64> = kernel.iter().map(|k| k / sum).collect();
        let (w, h) = (self.columns, self.rows);
        let mut pass = vec![0.0; w * h];
        for r in 0..h {
            for c in 0..w {
                let mut v = 0.0;
                for (k, weight) in kernel.iter().enumerate() {
                    let cc = c as isize + k as isize - radius as isize;
                    if (0..w as isize).contains(&cc) {
                        v += weight * self.coverage[r * w + cc as usize];
                    }
                }
                pass[r * w + c] = v;
            }
        }
        for c in 0..w {
            for r in 0..h {
                let mut v = 0.0;
                for (k, weight) in kernel.iter().enumerate() {
                    let rr = r as isize + k as isize - radius as isize;
                    if (0..h as isize).contains(&rr) {
                        v += weight * pass[rr as usize * w + c];
                    }
                }
                self.coverage[r * w + c] = v;
            }
        }
    }

    /// The outermost x on the grid row holding `y` where coverage reaches
    /// [`INK`], from the right or from the left, found to a fraction of a
    /// cell by interpolating the crossing. `None` when no cell reaches it.
    fn edge(&self, y: f64, right: bool) -> Option<f64> {
        let r = ((y - self.y0) / self.cell).floor();
        if r < 0.0 || r >= self.rows as f64 {
            return None;
        }
        let row = &self.coverage[r as usize * self.columns..(r as usize + 1) * self.columns];
        let at = |c: usize| self.x0 + self.cell * (c as f64 + 0.5);
        let cross = |inside: usize, outside: usize| {
            let (a, b) = (row[inside], row[outside]);
            let t = if (a - b).abs() < 1e-12 {
                0.0
            } else {
                ((a - INK) / (a - b)).clamp(0.0, 1.0)
            };
            at(inside) + (at(outside) - at(inside)) * t
        };
        if right {
            let c = (0..self.columns).rev().find(|c| row[*c] >= INK)?;
            Some(if c + 1 < self.columns {
                cross(c, c + 1)
            } else {
                at(c) + self.cell / 2.0
            })
        } else {
            let c = (0..self.columns).find(|c| row[*c] >= INK)?;
            Some(if c > 0 {
                cross(c, c - 1)
            } else {
                at(c) - self.cell / 2.0
            })
        }
    }
}

/// Read a glyph's edges as the eye sees them. The arguments:
/// - `outline` in font units;
/// - `advance`, its advance;
/// - `ys`, the rows to read (font units);
/// - `sigma`, the blur in font units (about half a stroke: a full stroke's
///   blur would take a stem under the ink threshold).
///
/// The right edge is given as the distance in from the advance, and the
/// left as the distance in from zero, the way the kerning measure reads
/// outlines.
pub fn blurred_edges(
    outline: &BezPath,
    advance: f64,
    ys: &[f64],
    sigma: f64,
) -> Option<BlurredEdges> {
    if outline.elements().is_empty() {
        return None;
    }
    let sigma = sigma.max(1.0);
    let cell = (sigma / 4.0).max(2.0);
    let mut grid = Grid::of(outline, cell, 3.0 * sigma)?;
    grid.blur(sigma);
    Some(BlurredEdges {
        right: ys
            .iter()
            .map(|y| grid.edge(*y, true).map(|x| advance - x))
            .collect(),
        left: ys.iter().map(|y| grid.edge(*y, false)).collect(),
    })
}

/// Test aid: the blurred coverage along the grid row holding `y`, as
/// `(x, coverage)` per cell.
#[cfg(test)]
fn coverage_row(outline: &BezPath, sigma: f64, y: f64) -> Vec<(f64, f64)> {
    let cell = (sigma / 4.0).max(2.0);
    let mut grid = Grid::of(outline, cell, 3.0 * sigma).unwrap_or_else(|| unreachable!());
    grid.blur(sigma);
    let r = ((y - grid.y0) / grid.cell).floor() as usize;
    (0..grid.columns)
        .map(|c| {
            (
                grid.x0 + cell * (c as f64 + 0.5),
                grid.coverage[r * grid.columns + c],
            )
        })
        .collect()
}

// Why not the CLI or the UI: what the blur does to an edge is geometry that no reply shows.
// The kerning tests check the kerning that the blur feeds.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::SvgPath;

    fn path(d: &str) -> BezPath {
        SvgPath::new(d).to_bezpath().unwrap()
    }

    fn rows() -> Vec<f64> {
        (0..50).map(|i| i as f64 * 10.0 + 5.0).collect()
    }

    #[test]
    fn a_stem_keeps_its_edges_under_the_blur() {
        // A 80-wide stem from x 100 to 180 in a 280 advance: the edges that
        // the eye sees lie on the outline's, to within a cell.
        let stem = path("M 100 0 L 180 0 L 180 500 L 100 500 Z");
        let e = blurred_edges(&stem, 280.0, &rows(), 40.0).unwrap();
        // With a half-stroke blur, the half-coverage crossing lies slightly
        // inside the outline (a tenth of the stroke). It is the same on both
        // sides and on the stems that the pair is measured against, so
        // nothing shifts between them.
        for (r, l) in e.right.iter().zip(&e.left).skip(5).take(40) {
            assert!((r.unwrap() - 100.0).abs() < 12.0, "right {r:?}");
            assert!((l.unwrap() - 100.0).abs() < 12.0, "left {l:?}");
            assert!((r.unwrap() - l.unwrap()).abs() < 1.0, "{r:?} {l:?}");
        }
    }

    #[test]
    fn a_narrow_notch_fills_and_a_wide_one_stays_open() {
        // A bar with a notch cut into its right side, 60 deep. At 40 tall the
        // notch blurs shut (the eye sees a straight edge); at 300 tall it
        // stays open. The blur is half an 80 stroke.
        let narrow =
            path("M 0 0 L 300 0 L 300 230 L 240 230 L 240 270 L 300 270 L 300 500 L 0 500 Z");
        let wide =
            path("M 0 0 L 300 0 L 300 100 L 240 100 L 240 400 L 300 400 L 300 500 L 0 500 Z");
        let ys = [250.0];
        let n = blurred_edges(&narrow, 300.0, &ys, 40.0).unwrap().right[0].unwrap();
        let w = blurred_edges(&wide, 300.0, &ys, 40.0).unwrap().right[0].unwrap();
        assert!(n < 30.0, "the narrow notch reads shut: {n}");
        assert!(w > 45.0, "the wide notch reads open: {w}");
    }

    #[test]
    fn a_wedge_reads_greyer_than_a_bar() {
        // The eye sees the point of a wedge (an A's apex) inward of its
        // outline, and a bar's end where it is.
        let wedge = path("M 0 0 L 300 0 L 150 500 Z");
        let bar = path("M 0 0 L 300 0 L 300 500 L 0 500 Z");
        let ys = [250.0, 480.0];
        let w = blurred_edges(&wedge, 300.0, &ys, 40.0).unwrap();
        let b = blurred_edges(&bar, 300.0, &ys, 40.0).unwrap();
        // Mid-height: the wedge's edge is seen a little inward of the
        // outline (outline at 75 from the advance), the bar's where it is.
        assert!(w.right[0].unwrap() > 75.0, "{:?}", w.right);
        assert!(b.right[0].unwrap().abs() < 12.0, "{:?}", b.right);
        // Near the apex the wedge is 12 wide and blurs away; the bar's top
        // corner rounds in.
        assert!(w.right[1].is_none(), "{:?}", w.right);
        assert!(b.right[1].unwrap() > 12.0, "{:?}", b.right);
        // The row of coverage under the apex never reaches the ink level.
        let peak = coverage_row(&wedge, 40.0, 480.0)
            .iter()
            .map(|(_, c)| *c)
            .fold(0.0, f64::max);
        assert!(peak < INK, "{peak}");
    }
}
