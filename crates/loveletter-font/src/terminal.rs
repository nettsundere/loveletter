//! Terminal symbols, generated from a description rather than drawn. The
//! set covers:
//! - box drawing (U+2500–257F), built from four arms that are each none,
//!   light, heavy or double, plus arcs, diagonals and dashes;
//! - block elements (U+2580–259F), as eighths, quadrants and shades of the
//!   cell;
//! - braille (U+2800–28FF), as dots on a 2×4 grid;
//! - the Powerline symbols (U+E0A0–E0A3, U+E0B0–E0B3).
//!
//! A terminal sets these in a grid with no gap between lines. So the
//! symbols are sized to the cell, not to the letters. The cell is as wide
//! as the font's monospace advance. It is as tall as the full line: from
//! the descender to the ascender plus the line gap that the build gives the
//! font. Every line that meets a cell edge runs a little past it. So
//! neighbouring cells overlap and no seam shows.
//!
//! The lines are as thick as the font's pen width, so the symbols match the
//! letters. A weight axis draws them again at each master's pen width.
//!
//! Every glyph is made of exact shapes (rectangles, polygons, circles and
//! arcs), so the edges land on whole font units.

use crate::model::{Contour, Font, Glyph, GlyphStatus, Shape, Style};
use crate::ops::{Op, Reply};
use crate::template::TemplateAddition;
use crate::{Error, ErrorCode, Result};

/// The name that `font add-template` uses for the generated set.
pub const TEMPLATE: &str = "terminal";

/// The name of the set's script in the template listing.
pub const SCRIPT: &str = "terminal";

/// The cell that every symbol is drawn in, in font units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// The advance: the font's monospace width, else 0.6 em.
    pub width: f64,
    /// The bottom of the line: the descender.
    pub bottom: f64,
    /// The top of the line: the ascender plus the line gap.
    pub top: f64,
    /// How far a line runs past the cell edge that it meets: 0.05 em, which
    /// is half a pixel at 10 pixels per em. Text engines fill glyph by
    /// glyph. When two edges share a pixel, each covers part of it, and the
    /// pixel looks paler. When each line reaches half a pixel past the
    /// edge, one of the two covers the shared pixel fully, wherever the
    /// edge falls.
    pub overlap: f64,
    /// The light line's thickness.
    pub light: f64,
    /// The heavy line's thickness.
    pub heavy: f64,
    /// The distance from the centre line to each line of a double line.
    pub double_offset: f64,
}

impl Cell {
    /// The cell of `font`, with lines drawn at the font's pen width.
    pub fn of(font: &Font) -> Cell {
        Cell::with_pen(font, font.style.pen.width)
    }

    /// The cell of `font`, with lines `pen` thick. A master draws its
    /// symbols at its own pen width.
    pub fn with_pen(font: &Font, pen: f64) -> Cell {
        let m = &font.metrics;
        let upm = f64::from(m.upm);
        let width = font.monospace.unwrap_or((0.6 * upm).round());
        let (bottom, top) = line_box(m);
        let light = pen.clamp(0.02 * upm, 0.2 * width).round().max(1.0);
        let heavy = (2.0 * light).min(0.4 * width).round().max(light);
        // The two lines of a double line are one line's width apart, and
        // both fit well inside the cell.
        let double_offset = light
            .min(((0.6 * width - light) / 2.0).max(light / 2.0))
            .round();
        Cell {
            width,
            bottom,
            top,
            overlap: (0.05 * upm).round().max(1.0),
            light,
            heavy,
            double_offset,
        }
    }

    fn cx(&self) -> f64 {
        (self.width / 2.0).round()
    }

    fn cy(&self) -> f64 {
        ((self.top + self.bottom) / 2.0).round()
    }

    fn height(&self) -> f64 {
        self.top - self.bottom
    }
}

/// The line height that a terminal uses to stack rows. It runs from the
/// descender to the ascender, plus the gap that makes the line 1.2 em. The
/// build writes the font's line metrics in the same way.
pub fn line_box(m: &crate::model::Metrics) -> (f64, f64) {
    let line_gap = (1.2 * f64::from(m.upm) - (m.ascender - m.descender)).max(0.0);
    (m.descender, m.ascender + line_gap)
}

/// Every character that the set covers, in code point order.
pub fn chars() -> impl Iterator<Item = char> {
    (0x2500..=0x259F_u32)
        .chain(0x2800..=0x28FF)
        .chain(0xE0A0..=0xE0A3)
        .chain(0xE0B0..=0xE0B3)
        .filter_map(char::from_u32)
}

/// Whether `c` is one of the generated terminal symbols.
pub fn covers(c: char) -> bool {
    matches!(u32::from(c), 0x2500..=0x259F | 0x2800..=0x28FF | 0xE0A0..=0xE0A3 | 0xE0B0..=0xE0B3)
}

/// The glyph name of a symbol: `uni2500`.
pub fn glyph_name(c: char) -> String {
    format!("uni{:04X}", u32::from(c))
}

/// One arm of a box-drawing character, as the model describes it.
use crate::model::BoxLine as Arm;
use crate::model::BoxLine::{Double as D, Heavy as H, Light as L, None as N};
use crate::model::{PowerlineSymbol, TerminalSymbol};

/// The arms of U+250C…U+254B and U+2550…U+256C and U+2574…U+257F, as
/// (up, right, down, left).
fn arms(c: u32) -> Option<[Arm; 4]> {
    Some(match c {
        0x2500 => [N, L, N, L],
        0x2501 => [N, H, N, H],
        0x2502 => [L, N, L, N],
        0x2503 => [H, N, H, N],
        0x250C => [N, L, L, N],
        0x250D => [N, H, L, N],
        0x250E => [N, L, H, N],
        0x250F => [N, H, H, N],
        0x2510 => [N, N, L, L],
        0x2511 => [N, N, L, H],
        0x2512 => [N, N, H, L],
        0x2513 => [N, N, H, H],
        0x2514 => [L, L, N, N],
        0x2515 => [L, H, N, N],
        0x2516 => [H, L, N, N],
        0x2517 => [H, H, N, N],
        0x2518 => [L, N, N, L],
        0x2519 => [L, N, N, H],
        0x251A => [H, N, N, L],
        0x251B => [H, N, N, H],
        0x251C => [L, L, L, N],
        0x251D => [L, H, L, N],
        0x251E => [H, L, L, N],
        0x251F => [L, L, H, N],
        0x2520 => [H, L, H, N],
        0x2521 => [H, H, L, N],
        0x2522 => [L, H, H, N],
        0x2523 => [H, H, H, N],
        0x2524 => [L, N, L, L],
        0x2525 => [L, N, L, H],
        0x2526 => [H, N, L, L],
        0x2527 => [L, N, H, L],
        0x2528 => [H, N, H, L],
        0x2529 => [H, N, L, H],
        0x252A => [L, N, H, H],
        0x252B => [H, N, H, H],
        0x252C => [N, L, L, L],
        0x252D => [N, L, L, H],
        0x252E => [N, H, L, L],
        0x252F => [N, H, L, H],
        0x2530 => [N, L, H, L],
        0x2531 => [N, L, H, H],
        0x2532 => [N, H, H, L],
        0x2533 => [N, H, H, H],
        0x2534 => [L, L, N, L],
        0x2535 => [L, L, N, H],
        0x2536 => [L, H, N, L],
        0x2537 => [L, H, N, H],
        0x2538 => [H, L, N, L],
        0x2539 => [H, L, N, H],
        0x253A => [H, H, N, L],
        0x253B => [H, H, N, H],
        0x253C => [L, L, L, L],
        0x253D => [L, L, L, H],
        0x253E => [L, H, L, L],
        0x253F => [L, H, L, H],
        0x2540 => [H, L, L, L],
        0x2541 => [L, L, H, L],
        0x2542 => [H, L, H, L],
        0x2543 => [H, L, L, H],
        0x2544 => [H, H, L, L],
        0x2545 => [L, L, H, H],
        0x2546 => [L, H, H, L],
        0x2547 => [H, H, L, H],
        0x2548 => [L, H, H, H],
        0x2549 => [H, L, H, H],
        0x254A => [H, H, H, L],
        0x254B => [H, H, H, H],
        0x2550 => [N, D, N, D],
        0x2551 => [D, N, D, N],
        0x2552 => [N, D, L, N],
        0x2553 => [N, L, D, N],
        0x2554 => [N, D, D, N],
        0x2555 => [N, N, L, D],
        0x2556 => [N, N, D, L],
        0x2557 => [N, N, D, D],
        0x2558 => [L, D, N, N],
        0x2559 => [D, L, N, N],
        0x255A => [D, D, N, N],
        0x255B => [L, N, N, D],
        0x255C => [D, N, N, L],
        0x255D => [D, N, N, D],
        0x255E => [L, D, L, N],
        0x255F => [D, L, D, N],
        0x2560 => [D, D, D, N],
        0x2561 => [L, N, L, D],
        0x2562 => [D, N, D, L],
        0x2563 => [D, N, D, D],
        0x2564 => [N, D, L, D],
        0x2565 => [N, L, D, L],
        0x2566 => [N, D, D, D],
        0x2567 => [L, D, N, D],
        0x2568 => [D, L, N, L],
        0x2569 => [D, D, N, D],
        0x256A => [L, D, L, D],
        0x256B => [D, L, D, L],
        0x256C => [D, D, D, D],
        0x2574 => [N, N, N, L],
        0x2575 => [L, N, N, N],
        0x2576 => [N, L, N, N],
        0x2577 => [N, N, L, N],
        0x2578 => [N, N, N, H],
        0x2579 => [H, N, N, N],
        0x257A => [N, H, N, N],
        0x257B => [N, N, H, N],
        0x257C => [N, H, N, L],
        0x257D => [L, N, H, N],
        0x257E => [N, L, N, H],
        0x257F => [H, N, L, N],
        _ => return None,
    })
}

/// A rectangle given by its edges. Each edge is rounded to a whole unit, so
/// it lands on the grid that the outline is stored on.
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Shape {
    let (x0, x1) = (x0.min(x1).round(), x0.max(x1).round());
    let (y0, y1) = (y0.min(y1).round(), y0.max(y1).round());
    Shape::Rectangle {
        cx: (x0 + x1) / 2.0,
        cy: (y0 + y1) / 2.0,
        width: (x1 - x0).max(1.0),
        height: (y1 - y0).max(1.0),
    }
}

fn polygon(points: &[(f64, f64)]) -> Shape {
    Shape::Polygon {
        points: points
            .iter()
            .map(|&(x, y)| [x.round(), y.round()])
            .collect(),
    }
}

impl Arm {
    fn thickness(self, cell: &Cell) -> f64 {
        match self {
            Arm::None => 0.0,
            Arm::Light | Arm::Double => cell.light,
            Arm::Heavy => cell.heavy,
        }
    }
}

/// The shapes of a box-drawing character, built from its four arms. Each
/// arm is one line (two for a double). It runs from where it meets the
/// other arms to past the cell edge. The neighbouring arms decide where an
/// arm starts. As a result:
/// - corners close;
/// - a single line that runs into a double line meets its near line;
/// - a double line turns its corner with the outer line outside the inner
///   one.
fn box_shapes(arms: [Arm; 4], cell: &Cell) -> Vec<Shape> {
    let (cx, cy) = (cell.cx(), cell.cy());
    let (lw, g) = (cell.light, cell.double_offset);
    // How far each arm reaches from the centre: to past the cell edge.
    let reach = [
        cell.top + cell.overlap - cy,
        cell.width + cell.overlap - cx,
        cy - cell.bottom + cell.overlap,
        cx + cell.overlap,
    ];
    let mut out = Vec::new();
    for dir in 0..4 {
        let arm = arms[dir];
        if arm == Arm::None {
            continue;
        }
        let opposite = arms[(dir + 2) % 4];
        // The arm on the `+` side of this one (to the right of a vertical
        // arm, above a horizontal one), and the arm on the `-` side.
        let (plus, minus) = if dir % 2 == 0 {
            (arms[1], arms[3])
        } else {
            (arms[0], arms[2])
        };
        // Each line of the arm: its offset across the arm, and where it
        // starts along the arm (a negative start runs past the centre).
        let lines: Vec<(f64, f64, f64)> = if arm == Arm::Double {
            [(1.0, plus, minus), (-1.0, minus, plus)]
                .into_iter()
                .map(|(side, near, far)| {
                    let start = match (near, opposite, far) {
                        // It meets a double line: stop at that line.
                        (Arm::Double, _, _) => g - lw / 2.0,
                        // A single line crosses it: run into that line.
                        (Arm::Light | Arm::Heavy, _, _) => -near.thickness(cell) / 2.0,
                        // It goes straight on: meet the opposite arm's line.
                        (Arm::None, o, _) if o != Arm::None => -lw / 2.0,
                        // It is the outside of a corner: go around the
                        // other line.
                        (Arm::None, _, Arm::Double) => -(g + lw / 2.0),
                        (Arm::None, _, f) if f != Arm::None => -f.thickness(cell) / 2.0,
                        _ => -lw / 2.0,
                    };
                    (side * g, start, lw)
                })
                .collect()
        } else {
            let t = arm.thickness(cell);
            let across_double = plus == Arm::Double || minus == Arm::Double;
            let start = if plus == Arm::None && minus == Arm::None {
                -t / 2.0
            } else if !across_double {
                -plus.thickness(cell).max(minus.thickness(cell)) / 2.0
            } else if opposite != Arm::None {
                -t / 2.0
            } else if plus != Arm::None && minus != Arm::None {
                // A double line runs straight across: stop at its near
                // line.
                g - lw / 2.0
            } else {
                // The double line turns here: reach to its far line.
                -(g + lw / 2.0)
            };
            vec![(0.0, start, t)]
        };
        for (offset, start, t) in lines {
            let (a, b) = (start, reach[dir]);
            out.push(match dir {
                0 => rect(cx + offset - t / 2.0, cy + a, cx + offset + t / 2.0, cy + b),
                1 => rect(cx + a, cy + offset - t / 2.0, cx + b, cy + offset + t / 2.0),
                2 => rect(cx + offset - t / 2.0, cy - b, cx + offset + t / 2.0, cy - a),
                _ => rect(cx - b, cy + offset - t / 2.0, cx - a, cy + offset + t / 2.0),
            });
        }
    }
    out
}

/// A dashed line of `n` dashes across the cell, horizontal or vertical.
/// The gaps are split evenly at the cell's edges, so the dashes keep their
/// rhythm from cell to cell.
fn dashes(n: usize, heavy: bool, horizontal: bool, cell: &Cell) -> Vec<Shape> {
    let t = if heavy { cell.heavy } else { cell.light };
    let (cx, cy) = (cell.cx(), cell.cy());
    let span = if horizontal {
        cell.width
    } else {
        cell.height()
    };
    let period = span / n as f64;
    let gap = period * 0.4;
    (0..n)
        .map(|i| {
            let a = i as f64 * period + gap / 2.0;
            let b = (i + 1) as f64 * period - gap / 2.0;
            if horizontal {
                rect(a, cy - t / 2.0, b, cy + t / 2.0)
            } else {
                rect(cx - t / 2.0, cell.bottom + a, cx + t / 2.0, cell.bottom + b)
            }
        })
        .collect()
}

/// A rounded corner (╭╮╯╰): a quarter circle as wide as half the cell. It
/// joins the two arms that the corner names, and each arm runs on past its
/// cell edge.
fn arc_corner(up: bool, right: bool, cell: &Cell) -> Vec<Shape> {
    let (cx, cy) = (cell.cx(), cell.cy());
    let r = cx;
    let t = cell.light;
    let sx = if right { 1.0 } else { -1.0 };
    let sy = if up { 1.0 } else { -1.0 };
    let (ox, oy) = (cx + sx * r, cy + sy * r);
    // The angle from the circle's centre to the point where the arc meets
    // each arm.
    let to_vertical: f64 = if right { 180.0 } else { 0.0 };
    let to_horizontal = if up { 270.0 } else { 90.0 };
    let (mut a0, mut a1) = (
        to_vertical.min(to_horizontal),
        to_vertical.max(to_horizontal),
    );
    if a1 - a0 > 180.0 {
        (a0, a1) = (a1, a0 + 360.0);
    }
    let horizontal_end = if right {
        cell.width + cell.overlap
    } else {
        -cell.overlap
    };
    let vertical_end = if up {
        cell.top + cell.overlap
    } else {
        cell.bottom - cell.overlap
    };
    let mut out = vec![Shape::Arc {
        cx: ox,
        cy: oy,
        r,
        width: t,
        start_deg: a0,
        end_deg: a1,
    }];
    if (horizontal_end - ox).abs() >= 1.0 {
        out.push(rect(ox, cy - t / 2.0, horizontal_end, cy + t / 2.0));
    }
    if (vertical_end - oy).abs() >= 1.0 {
        out.push(rect(cx - t / 2.0, oy, cx + t / 2.0, vertical_end));
    }
    out
}

/// A diagonal across the whole cell, from corner to corner. It is a band
/// along the diagonal, cut to the cell and its overlap. So diagonals in
/// neighbouring cells meet, and none of them leaves its cell.
fn diagonal(rising: bool, cell: &Cell) -> Shape {
    let (x0, x1) = (0.0, cell.width);
    let (y0, y1) = if rising {
        (cell.bottom, cell.top)
    } else {
        (cell.top, cell.bottom)
    };
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = dx.hypot(dy);
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy * cell.light / 2.0, ux * cell.light / 2.0);
    // Long enough to cross the whole cell, whatever its shape.
    let e = len;
    let (ax, ay) = (x0 - ux * e, y0 - uy * e);
    let (bx, by) = (x1 + ux * e, y1 + uy * e);
    let band = vec![
        (ax + nx, ay + ny),
        (ax - nx, ay - ny),
        (bx - nx, by - ny),
        (bx + nx, by + ny),
    ];
    let o = cell.overlap;
    polygon(&clip(
        band,
        (-o, cell.bottom - o),
        (cell.width + o, cell.top + o),
    ))
}

/// A convex polygon cut to the box from `low` to `high`, one side of the
/// box at a time.
fn clip(mut points: Vec<(f64, f64)>, low: (f64, f64), high: (f64, f64)) -> Vec<(f64, f64)> {
    // Each side: the coordinate, the limit, and whether the inside is above
    // the limit.
    let sides = [
        (0, low.0, true),
        (0, high.0, false),
        (1, low.1, true),
        (1, high.1, false),
    ];
    for (axis, limit, above) in sides {
        let at = |p: (f64, f64)| if axis == 0 { p.0 } else { p.1 };
        let inside = |p: (f64, f64)| {
            if above {
                at(p) >= limit
            } else {
                at(p) <= limit
            }
        };
        let n = points.len();
        let mut out = Vec::with_capacity(n + 2);
        for i in 0..n {
            let (a, b) = (points[i], points[(i + 1) % n]);
            if inside(a) {
                out.push(a);
            }
            if inside(a) != inside(b) {
                let t = (limit - at(a)) / (at(b) - at(a));
                out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
        }
        points = out;
    }
    points
}

/// A block that covers the fractions `x0..x1`, `y0..y1` of the cell (0 to
/// 1 in each direction, from the bottom left). A side that lies on the
/// cell's edge runs past the edge.
fn block(x0: f64, y0: f64, x1: f64, y1: f64, cell: &Cell) -> Shape {
    let o = cell.overlap;
    let at_x = |s: f64| match s {
        s if s <= 0.0 => -o,
        s if s >= 1.0 => cell.width + o,
        s => cell.width * s,
    };
    let at_y = |s: f64| match s {
        s if s <= 0.0 => cell.bottom - o,
        s if s >= 1.0 => cell.top + o,
        s => cell.bottom + cell.height() * s,
    };
    rect(at_x(x0), at_y(y0), at_x(x1), at_y(y1))
}

/// A shade: diagonal hatching, cut to the cell and its overlap. The lines
/// rise at about 45° and cover `density` quarters of the cell. Their
/// spacing lets them continue into the cells beside, above and below
/// without a break. So a whole number of spacings fits up the cell, and the
/// slope climbs a whole number of spacings across it.
fn shade(density: u8, cell: &Cell) -> Vec<Shape> {
    let h = cell.height();
    // The spacing: about a quarter of the cell's width, with a whole number
    // of spacings up the cell.
    let rows = (h / (cell.width / 4.0)).round().max(2.0);
    let p = h / rows;
    // The slope: a whole number of spacings across the cell, near 45°.
    let steps = (cell.width / p).round().max(1.0);
    let k = steps * p / cell.width;
    // The band's height along a vertical, for the requested fraction of
    // ink.
    let t = p * f64::from(density.clamp(1, 3)) / 4.0;
    let o = cell.overlap;
    let (x0, x1) = (-o, cell.width + o);
    let (low, high) = ((x0, cell.bottom - o), (x1, cell.top + o));
    let first = -((k * x1 + t + o) / p).ceil() as i64 - 1;
    let last = ((h + o + t + k * o) / p).ceil() as i64 + 1;
    (first..=last)
        .filter_map(|n| {
            let b = cell.bottom + n as f64 * p;
            let band = vec![
                (x0, b + k * x0 - t / 2.0),
                (x1, b + k * x1 - t / 2.0),
                (x1, b + k * x1 + t / 2.0),
                (x0, b + k * x0 + t / 2.0),
            ];
            let cut = clip(band, low, high);
            (cut.len() >= 3).then(|| polygon(&cut))
        })
        .collect()
}

/// The blocks of U+2580…U+259F as eighths of the cell, `[x0, y0, x1, y1]`
/// from the bottom left. The shades have their own description.
fn block_eighths(c: u32) -> Option<Vec<[u8; 4]>> {
    let k = |v: u32| u8::try_from(v).unwrap_or(8);
    Some(match c {
        0x2580 => vec![[0, 4, 8, 8]],
        0x2581..=0x2588 => vec![[0, 0, 8, k(c - 0x2580)]],
        0x2589..=0x258F => vec![[0, 0, k(0x2590 - c), 8]],
        0x2590 => vec![[4, 0, 8, 8]],
        0x2594 => vec![[0, 7, 8, 8]],
        0x2595 => vec![[7, 0, 8, 8]],
        0x2596..=0x259F => {
            // Quadrants, as upper left, upper right, lower left, lower right.
            let q: [bool; 4] = match c {
                0x2596 => [false, false, true, false],
                0x2597 => [false, false, false, true],
                0x2598 => [true, false, false, false],
                0x2599 => [true, false, true, true],
                0x259A => [true, false, false, true],
                0x259B => [true, true, true, false],
                0x259C => [true, true, false, true],
                0x259D => [false, true, false, false],
                0x259E => [false, true, true, false],
                _ => [false, true, true, true],
            };
            let boxes = [[0, 4, 4, 8], [4, 4, 8, 8], [0, 0, 4, 4], [4, 0, 8, 4]];
            q.iter()
                .zip(boxes)
                .filter(|(on, _)| **on)
                .map(|(_, b)| b)
                .collect()
        }
        _ => return None,
    })
}

/// The position of braille dot `index` (0 to 7, for dots 1 to 8): the
/// centre of its square in a 2×4 grid over the cell.
pub fn braille_dot_centre(index: u32, cell: &Cell) -> (f64, f64) {
    let (col, row) = match index {
        0 => (0, 0),
        1 => (0, 1),
        2 => (0, 2),
        3 => (1, 0),
        4 => (1, 1),
        5 => (1, 2),
        6 => (0, 3),
        _ => (1, 3),
    };
    let x = cell.width * (2 * col + 1) as f64 / 4.0;
    let y = cell.top - cell.height() * (2 * row + 1) as f64 / 8.0;
    (x.round(), y.round())
}

fn braille_shapes(dots: u8, cell: &Cell) -> Vec<Shape> {
    let bits = u32::from(dots);
    let r = ((cell.width / 4.0).min(cell.height() / 8.0) * 0.5)
        .round()
        .max(1.0);
    (0..8)
        .filter(|i| bits & (1 << i) != 0)
        .map(|i| {
            let (cx, cy) = braille_dot_centre(i, cell);
            Shape::Circle { cx, cy, r }
        })
        .collect()
}

/// An outline arrowhead that points right (or left): two strokes from the
/// line's top and bottom corners to the tip at mid-height.
fn chevron(right: bool, cell: &Cell) -> Shape {
    let w = cell.width;
    let (b, t, cy) = (cell.bottom, cell.top, cell.cy());
    // The inner edge sits a stroke's thickness inside the outer one.
    let len = w.hypot(t - cy);
    let d = (cell.light * len / (t - cy)).min(w * 0.5);
    let k = (t - cy) * d / w;
    let pts = [
        (0.0, b),
        (w, cy),
        (0.0, t),
        (0.0, t - k),
        (w - d, cy),
        (0.0, b + k),
    ];
    let pts: Vec<(f64, f64)> = pts
        .iter()
        .map(|&(x, y)| if right { (x, y) } else { (w - x, y) })
        .collect();
    polygon(&pts)
}

/// The four Powerline icons, drawn small on the line of the letters,
/// between the baseline and the cap height.
fn powerline_icon(c: u32, cell: &Cell, cap: f64) -> Vec<Shape> {
    let w = cell.width;
    let s = (cell.light * 0.8).round().max(1.0);
    let (y0, y1) = (0.0, cap);
    let h = y1 - y0;
    match c {
        // Branch: a stem with a ring at each end, and a third ring to the
        // right whose branch runs back into the stem.
        0xE0A0 => {
            let rr = (w * 0.11).max(s);
            let xa = w * 0.32;
            let xb = w * 0.7;
            let ring = |x: f64, y: f64| Shape::Arc {
                cx: x.round(),
                cy: y.round(),
                r: rr,
                width: s,
                start_deg: 0.0,
                end_deg: 360.0,
            };
            let low = y0 + rr + s / 2.0;
            let high = y1 - rr - s / 2.0;
            let joint = y0 + h * 0.4;
            let (ux, uy) = (xa - xb, joint - (high - rr));
            let n = ux.hypot(uy);
            let (nx, ny) = (-uy / n * s / 2.0, ux / n * s / 2.0);
            vec![
                ring(xa, low),
                ring(xa, high),
                ring(xb, high),
                rect(xa - s / 2.0, low + rr, xa + s / 2.0, high - rr),
                polygon(&[
                    (xb + nx, high - rr + ny),
                    (xb - nx, high - rr - ny),
                    (xa - nx, joint - ny),
                    (xa + nx, joint + ny),
                ]),
            ]
        }
        // Line number and column number: two small capitals, `LN` or `CN`.
        0xE0A1 | 0xE0A3 => {
            let (ly0, ly1) = (y0 + h * 0.45, y1);
            let letter_w = w * 0.34;
            let (ax, bx) = (w * 0.1, w * 0.56);
            let mut out = Vec::new();
            if c == 0xE0A1 {
                // L
                out.push(rect(ax, ly0, ax + s, ly1));
                out.push(rect(ax, ly0, ax + letter_w, ly0 + s));
            } else {
                // C: a band of a circle open to the right.
                let r = ((ly1 - ly0) / 2.0 - s / 2.0).min(letter_w);
                out.push(Shape::Arc {
                    cx: (ax + r + s / 2.0).round(),
                    cy: ((ly0 + ly1) / 2.0).round(),
                    r: r.round(),
                    width: s,
                    start_deg: 50.0,
                    end_deg: 310.0,
                });
            }
            // N
            out.push(rect(bx, ly0, bx + s, ly1));
            out.push(rect(bx + letter_w - s, ly0, bx + letter_w, ly1));
            out.push(polygon(&[
                (bx, ly1),
                (bx + s * 1.2, ly1),
                (bx + letter_w, ly0),
                (bx + letter_w - s * 1.2, ly0),
            ]));
            out
        }
        // Padlock: a body and a shackle.
        _ => {
            let (bx0, bx1) = (w * 0.18, w * 0.82);
            let body_top = y0 + h * 0.55;
            let r = (bx1 - bx0) / 2.0 - s * 1.2;
            let mid = (w / 2.0).round();
            let shackle_y = (y1 - r - s / 2.0).round();
            vec![
                rect(bx0, y0, bx1, body_top),
                Shape::Arc {
                    cx: mid,
                    cy: shackle_y,
                    r: r.round(),
                    width: s,
                    start_deg: 0.0,
                    end_deg: 180.0,
                },
                rect(
                    mid - r - s / 2.0,
                    body_top - 1.0,
                    mid - r + s / 2.0,
                    shackle_y,
                ),
                rect(
                    mid + r - s / 2.0,
                    body_top - 1.0,
                    mid + r + s / 2.0,
                    shackle_y,
                ),
            ]
        }
    }
}

/// The description of symbol `c`, as the glyph stores it, or `None` when
/// `c` is not in the generated set.
pub fn description_of(c: char) -> Option<TerminalSymbol> {
    let u = u32::from(c);
    if !covers(c) {
        return None;
    }
    if let Some([up, right, down, left]) = arms(u) {
        return Some(TerminalSymbol::Box {
            up,
            right,
            down,
            left,
        });
    }
    let dashes = |count: u8, heavy: bool, vertical: bool| TerminalSymbol::Dashes {
        count,
        heavy,
        vertical,
    };
    let power = |symbol| TerminalSymbol::Powerline { symbol };
    Some(match u {
        0x2504 => dashes(3, false, false),
        0x2505 => dashes(3, true, false),
        0x2506 => dashes(3, false, true),
        0x2507 => dashes(3, true, true),
        0x2508 => dashes(4, false, false),
        0x2509 => dashes(4, true, false),
        0x250A => dashes(4, false, true),
        0x250B => dashes(4, true, true),
        0x254C => dashes(2, false, false),
        0x254D => dashes(2, true, false),
        0x254E => dashes(2, false, true),
        0x254F => dashes(2, true, true),
        0x256D => TerminalSymbol::Arc {
            up: false,
            right: true,
        },
        0x256E => TerminalSymbol::Arc {
            up: false,
            right: false,
        },
        0x256F => TerminalSymbol::Arc {
            up: true,
            right: false,
        },
        0x2570 => TerminalSymbol::Arc {
            up: true,
            right: true,
        },
        0x2571 => TerminalSymbol::Diagonal {
            rising: true,
            falling: false,
        },
        0x2572 => TerminalSymbol::Diagonal {
            rising: false,
            falling: true,
        },
        0x2573 => TerminalSymbol::Diagonal {
            rising: true,
            falling: true,
        },
        0x2591..=0x2593 => TerminalSymbol::Shade {
            density: u8::try_from(u - 0x2590).unwrap_or(2),
        },
        0x2580..=0x259F => TerminalSymbol::Blocks {
            eighths: block_eighths(u)?,
        },
        0x2800..=0x28FF => TerminalSymbol::Braille {
            dots: u8::try_from(u - 0x2800).unwrap_or(0),
        },
        0xE0A0 => power(PowerlineSymbol::Branch),
        0xE0A1 => power(PowerlineSymbol::LineNumber),
        0xE0A2 => power(PowerlineSymbol::Lock),
        0xE0A3 => power(PowerlineSymbol::ColumnNumber),
        0xE0B0 => power(PowerlineSymbol::RightTriangle),
        0xE0B1 => power(PowerlineSymbol::RightChevron),
        0xE0B2 => power(PowerlineSymbol::LeftTriangle),
        0xE0B3 => power(PowerlineSymbol::LeftChevron),
        _ => return None,
    })
}

/// The shapes of symbol `c` in `cell`, or `None` when `c` is not in the
/// generated set. `cap` is the font's cap height, which the Powerline icons
/// need because they sit on the line of the letters. A blank (U+2800) has
/// no shapes.
pub fn shapes_for(c: char, cell: &Cell, cap: f64) -> Option<Vec<Shape>> {
    description_of(c).map(|d| shapes_of(&d, cell, cap))
}

/// The shapes that a description draws in `cell`.
pub fn shapes_of(symbol: &TerminalSymbol, cell: &Cell, cap: f64) -> Vec<Shape> {
    match symbol {
        TerminalSymbol::Box {
            up,
            right,
            down,
            left,
        } => box_shapes([*up, *right, *down, *left], cell),
        TerminalSymbol::Dashes {
            count,
            heavy,
            vertical,
        } => dashes(usize::from(*count).max(1), *heavy, !*vertical, cell),
        TerminalSymbol::Arc { up, right } => arc_corner(*up, *right, cell),
        TerminalSymbol::Diagonal { rising, falling } => {
            let mut out = Vec::new();
            if *rising {
                out.push(diagonal(true, cell));
            }
            if *falling {
                out.push(diagonal(false, cell));
            }
            out
        }
        TerminalSymbol::Blocks { eighths } => eighths
            .iter()
            .map(|[x0, y0, x1, y1]| {
                let e = |v: &u8| f64::from(*v) / 8.0;
                block(e(x0), e(y0), e(x1), e(y1), cell)
            })
            .collect(),
        TerminalSymbol::Shade { density } => shade(*density, cell),
        TerminalSymbol::Braille { dots } => braille_shapes(*dots, cell),
        TerminalSymbol::Powerline { symbol } => match symbol {
            PowerlineSymbol::RightTriangle => vec![polygon(&[
                (-cell.overlap, cell.bottom - cell.overlap),
                (cell.width, cell.cy()),
                (-cell.overlap, cell.top + cell.overlap),
            ])],
            PowerlineSymbol::LeftTriangle => vec![polygon(&[
                (cell.width + cell.overlap, cell.bottom - cell.overlap),
                (0.0, cell.cy()),
                (cell.width + cell.overlap, cell.top + cell.overlap),
            ])],
            PowerlineSymbol::RightChevron => vec![chevron(true, cell)],
            PowerlineSymbol::LeftChevron => vec![chevron(false, cell)],
            PowerlineSymbol::Branch => powerline_icon(0xE0A0, cell, cap),
            PowerlineSymbol::LineNumber => powerline_icon(0xE0A1, cell, cap),
            PowerlineSymbol::Lock => powerline_icon(0xE0A2, cell, cap),
            PowerlineSymbol::ColumnNumber => powerline_icon(0xE0A3, cell, cap),
        },
    }
}

/// The glyph of symbol `c` as `font` generates it, with its outline drawn.
/// The glyph keeps its description, so it can be drawn again.
fn generated(font: &Font, c: char, cell: &Cell) -> Result<Option<Glyph>> {
    let Some(symbol) = description_of(c) else {
        return Ok(None);
    };
    let mut glyph = Glyph::new(glyph_name(c), vec![c], cell.width);
    glyph.status = GlyphStatus::Derived;
    draw(&mut glyph, &symbol, cell, font.metrics.cap_height)?;
    glyph.terminal_symbol = Some(symbol);
    Ok(Some(glyph))
}

/// Draw `glyph` as `symbol` in `cell`: set its shapes, outline and
/// advance.
fn draw(glyph: &mut Glyph, symbol: &TerminalSymbol, cell: &Cell, cap: f64) -> Result<()> {
    let shapes = shapes_of(symbol, cell, cap);
    glyph.outline = crate::shapes::contours_of(&shapes)?
        .iter()
        .map(|p| Contour {
            path: crate::model::SvgPath::from_bezpath(p),
        })
        .collect();
    glyph.shapes = shapes;
    glyph.advance = cell.width;
    Ok(())
}

/// The symbols that `font` lacks: those with neither a glyph of that name
/// nor a glyph that already carries the character.
fn missing(font: &Font) -> Vec<char> {
    chars()
        .filter(|c| {
            !font.glyphs.contains_key(&glyph_name(*c))
                && !font.glyphs.values().any(|g| g.unicodes.contains(c))
        })
        .collect()
}

/// How many glyphs `font add-template terminal` would add to `font`.
pub fn missing_count(font: &Font) -> usize {
    missing(font).len()
}

/// How many glyphs the set holds.
pub fn count() -> usize {
    chars().count()
}

/// The step that adds every terminal symbol that `font` lacks, generated
/// for its cell and pen. It is one undo step, labelled `add template
/// terminal`. It is refused when the font already has all the symbols.
pub fn addition(font: &Font) -> Result<TemplateAddition> {
    let cell = Cell::of(font);
    let mut added = Vec::new();
    let mut ops = Vec::new();
    for c in missing(font) {
        if let Some(glyph) = generated(font, c, &cell)? {
            added.push(glyph.name.clone());
            ops.push(crate::ops::Op::RestoreGlyph { glyph });
        }
    }
    if added.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "every terminal symbol is already in the font",
        )
        .with_detail("template", TEMPLATE)
        .with_hint(
            "Delete the ones to draw again with `glyph delete`, then add the template again.",
        ));
    }
    Ok(TemplateAddition {
        template: TEMPLATE.to_owned(),
        script: SCRIPT.to_owned(),
        added,
        skipped: Vec::new(),
        fitted: Vec::new(),
        op: crate::ops::Op::Batch {
            label: Some(format!("add template {TEMPLATE}")),
            ops,
        },
    })
}

/// The outline of a generated terminal symbol drawn with `style` (a
/// master's style), so box lines follow the weight axis. `None` for any
/// glyph that is not a generated symbol (a symbol edited by hand keeps its
/// drawing).
pub fn redrawn(font: &Font, glyph: &Glyph, style: &Style) -> Result<Option<Vec<Contour>>> {
    let Some(symbol) = &glyph.terminal_symbol else {
        return Ok(None);
    };
    let cell = Cell::with_pen(font, style.pen.width);
    let mut drawn = glyph.clone();
    draw(&mut drawn, symbol, &cell, font.metrics.cap_height)?;
    Ok(Some(drawn.outline))
}

/// The state of the font before an op, for [`follow_font`]: the cell and
/// cap height that the symbols were drawn to, and a symbol that the op
/// edits by hand.
pub(crate) struct Before {
    cell: Cell,
    cap: f64,
    hand: Option<Glyph>,
}

/// Read what [`follow_font`] needs, before `op` applies.
pub(crate) fn before(font: &Font, op: &Op) -> Before {
    Before {
        cell: Cell::of(font),
        cap: font.metrics.cap_height,
        hand: crate::compose::edited_by_hand(op)
            .and_then(|n| font.glyphs.get(n))
            .filter(|g| g.terminal_symbol.is_some())
            .cloned(),
    }
}

/// Keep the terminal symbols in step with the font, in the same change. A
/// symbol edited by hand stops being generated (undo brings it back). When
/// the cell width, the line or the pen changed, every generated symbol is
/// drawn again from its description. The inverse needs nothing more:
/// undoing the change moves the values back, and the symbols are drawn
/// again in the same way.
pub(crate) fn follow_font(
    font: &mut Font,
    op: &Op,
    before: Before,
    reply: Reply,
    inverse: Op,
) -> Result<(Reply, Op)> {
    if matches!(op, Op::Batch { .. }) {
        return Ok((reply, inverse));
    }
    let mut inverse = inverse;
    if let Some(prev) = before.hand
        && let Some(g) = font.glyphs.get_mut(&prev.name)
    {
        g.terminal_symbol = None;
        inverse = Op::RestoreGlyph { glyph: prev };
    }
    let cell = Cell::of(font);
    let cap = font.metrics.cap_height;
    if cell == before.cell && cap == before.cap {
        return Ok((reply, inverse));
    }
    let mut redrawn = Vec::new();
    for g in font.glyphs.values_mut() {
        let Some(symbol) = g.terminal_symbol.clone() else {
            continue;
        };
        draw(g, &symbol, &cell, cap)?;
        redrawn.push(g.name.clone());
    }
    let reply = match reply {
        Reply::Changed { mut glyphs } => {
            for n in redrawn {
                if !glyphs.contains(&n) {
                    glyphs.push(n);
                }
            }
            Reply::Changed { glyphs }
        }
        glyph => glyph,
    };
    Ok((reply, inverse))
}

// Why not the CLI or the UI: the built font shows which arm meets which only as pixels, and the
// CLI cannot pick one glyph out of the instances of a variable build.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::Metrics;

    fn mono() -> Font {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        font.monospace = Some(600.0);
        font
    }

    // Kept here: which arm meets which is internal geometry, and the built
    // font shows it only as pixels. The CLI e2e test rasterises the result.
    #[test]
    fn every_symbol_validates() {
        let font = mono();
        let cell = Cell::of(&font);
        for c in chars() {
            let shapes = shapes_for(c, &cell, 700.0).expect("covered");
            for s in &shapes {
                s.validate().unwrap_or_else(|e| panic!("{c:?}: {e}"));
            }
            if c != '\u{2800}' {
                assert!(!shapes.is_empty(), "{c:?} has no shapes");
            }
        }
    }

    // Kept here: the variable build reads a master's drawing of one glyph.
    // The CLI cannot pick a single glyph out of that build's instances.
    #[test]
    fn a_heavier_master_draws_heavier_lines_and_a_hand_edit_stays() {
        let font = mono();
        let addition = addition(&font).expect("adds");
        let mut font = font;
        crate::ops::apply(&mut font, &addition.op).expect("applies");
        let bar = font.glyphs.get("uni2502").expect("│").clone();
        let width = |outline: &[Contour]| {
            let b = crate::lint::outline_bounds(outline).expect("ink");
            b.x1 - b.x0
        };
        let mut bold = font.style.clone();
        bold.pen.width *= 1.4;
        let heavier = redrawn(&font, &bar, &bold)
            .expect("draws")
            .expect("generated");
        assert!(width(&heavier) > width(&bar.outline) * 1.3);
        // A hand edit through an op hands the symbol to the designer. It is
        // no longer generated, so a master keeps its drawing.
        let mut shapes = bar.shapes.clone();
        shapes.pop();
        crate::ops::apply(
            &mut font,
            &crate::ops::Op::SetShapes {
                glyph: "uni2502".into(),
                shapes,
            },
        )
        .expect("edits");
        let edited = font.glyphs.get("uni2502").expect("│").clone();
        assert!(edited.terminal_symbol.is_none());
        assert!(redrawn(&font, &edited, &bold).expect("draws").is_none());
    }
}
