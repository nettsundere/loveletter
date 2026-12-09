//! A glyph drawn as text: the outline rasterized to a coarse grid of `█`
//! cells, with the metric lines marked. This module also finds the glyph's
//! holes (counters) and reads its stem widths off horizontal slices. An
//! agent without eyes reads a shape from these numbers. `render glyph
//! --ascii` returns them.

use kurbo::{Affine, BezPath, Rect, Shape};

use crate::raster::area_coverage;

/// One enclosed white region (a bowl, a loop, an eye): its box and area.
#[derive(Debug, Clone)]
pub struct Counter {
    pub bbox: Rect,
    /// The hole's area in em².
    pub area: f64,
}

/// One horizontal ink run at a sampled height: a stroke's width there.
#[derive(Debug, Clone)]
pub struct InkRun {
    pub y: f64,
    pub from: f64,
    pub to: f64,
}

/// What [`glyph_ascii`] returns: the picture and the numbers.
#[derive(Debug, Clone)]
pub struct GlyphAscii {
    /// The glyph as rows of `█` (ink) and `·` (white), metric lines labelled.
    pub art: String,
    /// The ink's bounding box in em units.
    pub bbox: Rect,
    /// The fraction of the em box (0..upm wide, descender..ascender tall)
    /// that the ink covers, 0..1.
    pub ink_share: f64,
    /// The holes, biggest first.
    pub counters: Vec<Counter>,
    /// Ink runs at sampled heights (stem and bowl widths).
    pub runs: Vec<InkRun>,
}

/// Rasterize `path` (em units, y up) to a `cols`-wide grid and describe it
/// as text, so a shape can be read without eyes.
pub fn glyph_ascii(
    path: &BezPath,
    upm: f64,
    ascender: f64,
    descender: f64,
    x_height: f64,
    cap_height: f64,
    cols: usize,
) -> GlyphAscii {
    let cols = cols.max(16);
    let height = ascender - descender;
    let rows = ((cols as f64 * height / upm).round() as usize).max(8);
    // em (y up) -> pixel (y down): x -> x/upm*cols, y -> (ascender-y)/height*rows.
    let sx = cols as f64 / upm;
    let sy = rows as f64 / height;
    let mut px = path.clone();
    px.apply_affine(Affine::new([sx, 0.0, 0.0, -sy, 0.0, ascender * sy]));
    let cov = area_coverage(&px, cols, rows);

    let bbox = path.bounding_box();
    let ink: f64 = cov.iter().map(|&v| v as f64).sum();
    let ink_share = ink / (cols * rows) as f64;
    let ink_cell = |r: usize, c: usize| cov[r * cols + c] > 0.5;

    // Holes: flood-fill the white cells. A region that touches the border is
    // the outside; every other region is a counter.
    let mut seen = vec![false; cols * rows];
    let mut counters = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            if ink_cell(r, c) || seen[r * cols + c] {
                continue;
            }
            // Flood fill from (r, c).
            let mut stack = vec![(r, c)];
            seen[r * cols + c] = true;
            let (mut min_r, mut max_r, mut min_c, mut max_c) = (r, r, c, c);
            let mut area = 0usize;
            let mut touches_border = false;
            while let Some((rr, cc)) = stack.pop() {
                area += 1;
                min_r = min_r.min(rr);
                max_r = max_r.max(rr);
                min_c = min_c.min(cc);
                max_c = max_c.max(cc);
                if rr == 0 || rr + 1 == rows || cc == 0 || cc + 1 == cols {
                    touches_border = true;
                }
                for (dr, dc) in [(0isize, 1isize), (0, -1), (1, 0), (-1, 0)] {
                    let (nr, nc) = (rr as isize + dr, cc as isize + dc);
                    if nr < 0 || nc < 0 || nr >= rows as isize || nc >= cols as isize {
                        continue;
                    }
                    let (nr, nc) = (nr as usize, nc as usize);
                    if !ink_cell(nr, nc) && !seen[nr * cols + nc] {
                        seen[nr * cols + nc] = true;
                        stack.push((nr, nc));
                    }
                }
            }
            if touches_border {
                continue;
            }
            // Grid cell to em box.
            let x0 = min_c as f64 / sx;
            let x1 = (max_c + 1) as f64 / sx;
            let y1 = ascender - min_r as f64 / sy;
            let y0 = ascender - (max_r + 1) as f64 / sy;
            counters.push(Counter {
                bbox: Rect::new(x0, y0, x1, y1),
                area: area as f64 / (sx * sy),
            });
        }
    }
    counters.sort_by(|a, b| b.area.total_cmp(&a.area));

    // Stem widths at a few heights where strokes usually sit. Each width is
    // read in the row just above the height (the row that holds the pixel
    // half a row up). So a foot standing on the baseline is read in the row
    // that it fills, not in the row under the line, which it only touches.
    let mut runs = Vec::new();
    for y in [x_height * 0.5, x_height * 0.85, cap_height * 0.5, 0.0] {
        let r = ((ascender - y) * sy - 0.5).floor() as isize;
        if r < 0 || r >= rows as isize {
            continue;
        }
        let r = r as usize;
        let mut c = 0;
        while c < cols {
            if ink_cell(r, c) {
                let from = c;
                while c < cols && ink_cell(r, c) {
                    c += 1;
                }
                runs.push(InkRun {
                    y,
                    from: from as f64 / sx,
                    to: c as f64 / sx,
                });
            } else {
                c += 1;
            }
        }
    }

    // The row that a line is marked on. The descender, which is the grid's
    // bottom edge, is marked on the last row.
    let row_of =
        |y: f64| (((ascender - y) / height * rows as f64).round() as isize).min(rows as isize - 1);

    let mut art = String::new();
    // The cell is square in font units, but a terminal draws a character
    // about twice as tall as it is wide. So the picture looks stretched
    // upright, and a lean of 20° looks nearly vertical. The first line says
    // so, so that a reader who judges a shape knows what the grid does to it.
    art.push_str(&format!(
        "ink x[{:.0},{:.0}] y[{:.0},{:.0}]  fills {:.0}% of em  {} counter{}  cell {:.0} units \
         square (a terminal shows it about twice as tall as wide)\n",
        bbox.x0,
        bbox.x1,
        bbox.y0,
        bbox.y1,
        ink_share * 100.0,
        counters.len(),
        if counters.len() == 1 { "" } else { "s" },
        upm / cols as f64,
    ));
    let marks: &[(f64, &str, &str)] = &[
        (ascender, "asc", ""),
        (cap_height, "cap", ""),
        (x_height, "xh", ""),
        (0.0, "base", "  <- baseline"),
        (descender, "dsc", "  <- descender"),
    ];
    for r in 0..rows {
        let mut label = String::new();
        let mut tail = "";
        for &(y, name, note) in marks {
            if row_of(y) == r as isize {
                label = name.to_string();
                tail = note;
            }
        }
        art.push_str(&format!("{label:>5}│"));
        for c in 0..cols {
            art.push(if ink_cell(r, c) { '█' } else { '·' });
        }
        art.push_str(tail);
        art.push('\n');
    }
    art.push_str(&format!("     └{}\n", "─".repeat(cols)));
    // One x label every quarter of the em, centred under its column; the
    // rows start with a six-character label, and so does the ruler.
    const LABEL: usize = 6;
    let mut ticks = " ".repeat(LABEL);
    for f in 0..=4 {
        let x = upm * f as f64 / 4.0;
        let col = (x / upm * cols as f64).round() as usize;
        let lab = format!("{x:.0}");
        let at = LABEL + col.saturating_sub(lab.len() / 2);
        while ticks.len() < at {
            ticks.push(' ');
        }
        ticks.push_str(&lab);
    }
    art.push_str(&ticks);
    art.push('\n');

    for (i, k) in counters.iter().enumerate() {
        art.push_str(&format!(
            "counter {i}: x[{:.0},{:.0}] y[{:.0},{:.0}]  {:.0} x {:.0} em\n",
            k.bbox.x0,
            k.bbox.x1,
            k.bbox.y0,
            k.bbox.y1,
            k.bbox.width(),
            k.bbox.height(),
        ));
    }
    let mut last_y = f64::NAN;
    for run in &runs {
        if run.y != last_y {
            art.push_str(&format!("y={:.0}: ", run.y));
            last_y = run.y;
        }
        art.push_str(&format!(
            "{:.0}..{:.0} ({:.0})  ",
            run.from,
            run.to,
            run.to - run.from
        ));
    }
    if !runs.is_empty() {
        art.push('\n');
    }

    GlyphAscii {
        art,
        bbox,
        ink_share,
        counters,
        runs,
    }
}
