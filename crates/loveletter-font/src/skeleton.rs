//! Skeleton extraction, the inverse of expansion. A baked outline is a fixed
//! outline that no pen stroke draws: one imported from another font, traced
//! off a picture, or frozen by hand. This module turns such an outline back
//! into strokes that the pen can draw again. Loveletter then learns the shapes
//! from the example instead of copying the example into the font.
//!
//! The medial axis is found on a raster, with tools that the tree already has.
//! The steps are:
//!
//! - fill the ink at a few units a cell;
//! - thin it to one cell wide (Zhang–Suen);
//! - walk the thinned cells into a graph of branches between endpoints and
//!   junctions;
//! - prune corner spurs and merge junctions that touch;
//! - join branches that run straight through a junction into one stroke (a
//!   crossbar splits the axis of a stem into halves, but the stem is still one
//!   stroke);
//! - centre each remaining branch and measure it with rays to the real outline;
//! - extend the ends of each branch to the edge of the ink;
//! - fit the polyline to cubics with kurbo's simplifier.
//!
//! The width measured along a branch becomes a width profile only where it
//! differs from what the pen would draw there.
//!
//! The ink is measured before it is pruned. A coarse first pass finds the
//! thinnest stroke in the glyph. That width, not the pen's, sets the size of
//! the raster's cell. Every later threshold is a multiple of the ink's own
//! width at that place: where a spur ends, when two junctions count as one,
//! and how far from a junction a width can be trusted. So a face whose
//! hairlines are a fraction of its pen width keeps its hairlines.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{Affine, Point, Vec2};

use crate::expand::boolean::{Polygon, flatten_rings};
use crate::model::{Contour, Pen, PenShape, Stroke, StrokeRole, SvgPath, WidthProfile};
use crate::{Error, ErrorCode, Result};

/// How finely the outline is flattened before it is filled and measured.
const FLATTEN_TOLERANCE: f64 = 0.1;
/// A width profile is kept only where the ink differs from the pen by more
/// than this fraction. Within that fraction, loveletter keeps the pen's own
/// width.
const PROFILE_TOLERANCE: f64 = 0.15;
/// A stroke thinner than this fraction of what the pen would draw is a
/// hairline.
const HAIRLINE_RATIO: f64 = 0.55;
/// A stroke whose measured width differs from what the pen draws by more
/// than this fraction is marked as off the pen. The one-pen model does not
/// describe such a stroke, so a person should be told where it is.
pub const OFF_PEN_TOLERANCE: f64 = 1.0 / 3.0;
/// The thinnest stroke in the ink spans this many raster cells, so that it
/// survives thinning whole. The coarse first pass that measures this stroke
/// sees the glyph at about `COARSE_CELLS_ACROSS` cells across its longer side.
const CELLS_ACROSS_THINNEST: f64 = 8.0;
const COARSE_CELLS_ACROSS: f64 = 200.0;
/// The finest raster cell, in font units. A finer cell costs more and shows
/// nothing new.
const FINEST_CELL: f64 = 0.5;
/// The narrowest width factor that a profile keeps. A hairline as thin as a
/// twentieth of the pen width is still drawn.
const PROFILE_FLOOR: f64 = 0.05;

/// One recovered stroke with what was measured along it.
#[derive(Debug, Clone, PartialEq)]
pub struct Extracted {
    pub stroke: Stroke,
    /// The ink's width across the middle of the stroke, in font units.
    pub width: f64,
    /// What the pen would draw across the same stroke, in font units.
    pub pen: f64,
}

impl Extracted {
    /// Whether the ink's width differs from the pen's by more than
    /// [`OFF_PEN_TOLERANCE`]: the pen alone would not draw this stroke.
    pub fn off_pen(&self) -> bool {
        (self.width - self.pen).abs() > OFF_PEN_TOLERANCE * self.pen
    }
}

/// Recover strokes from a baked outline, one per branch of the ink's medial
/// axis. Each stroke gets a role guessed from its shape, and a width profile
/// where the ink differs from the pen. Fails when the outline contains no ink.
pub fn extract_strokes(outline: &[Contour], pen: &Pen) -> Result<Vec<Extracted>> {
    let rings = rings_of(outline)?;
    let segments = segments_of(&rings);
    if segments.is_empty() {
        return Err(no_ink());
    }
    // Measure first: a coarse pass finds the thinnest stroke in the ink.
    let coarse = coarse_cell(&rings);
    let mut grid = rasterise(&rings, coarse);
    if !grid.on.iter().any(|&b| b) {
        return Err(no_ink());
    }
    thin(&mut grid);
    let mut graph = trace(&grid);
    let thinnest = graph
        .thinnest_width(&segments, coarse)
        .unwrap_or(coarse * CELLS_ACROSS_THINNEST);
    // Prune second, on a raster fine enough for that stroke.
    let cell = (thinnest / CELLS_ACROSS_THINNEST).clamp(FINEST_CELL, coarse);
    if cell < coarse * 0.95 {
        grid = rasterise(&rings, cell);
        thin(&mut grid);
        graph = trace(&grid);
    }
    graph.prune(&segments, cell);
    let (branches, junctions) = graph.branches();
    if branches.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "no stroke could be found in the outline",
        )
        .with_hint("The ink is thinner than a cell of the raster; check the outline's scale."));
    }
    // Where strokes meet, a width measured nearer to the junction than the
    // ink's own width belongs to the join, not to either stroke.
    let junctions: Vec<(Point, f64)> = junctions
        .into_iter()
        .map(|j| (j, (2.0 * distance_to_edge(&segments, j)).max(thinnest)))
        .collect();
    let mut found: Vec<(Point, Extracted)> = Vec::new();
    for branch in branches {
        if let Some(extracted) = stroke_of(branch, &segments, &junctions, pen, cell, thinnest) {
            found.push(extracted);
        }
    }
    if found.is_empty() {
        return Err(no_ink());
    }
    // Left to right, then top to bottom, so ids are stable across runs.
    found.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(b.y.total_cmp(&a.y)));
    let mut counts = std::collections::BTreeMap::<&'static str, usize>::new();
    Ok(found
        .into_iter()
        .map(|(_, mut e)| {
            let base = match e.stroke.role {
                StrokeRole::Stem => "stem",
                StrokeRole::Bowl => "bowl",
                StrokeRole::Arm => "arm",
                StrokeRole::Hairline => "hairline",
                StrokeRole::Crossbar => "bar",
                StrokeRole::Flourish => "flourish",
                StrokeRole::Join => "join",
                han => han.id(),
            };
            let n = counts.entry(base).or_insert(0);
            *n += 1;
            e.stroke.id = if *n == 1 {
                base.to_owned()
            } else {
                format!("{base}{n}")
            };
            e
        })
        .collect())
}

/// Read the ink's width across the middle of each stroke in `outline`, and
/// what the pen would draw there, so that a surface can show where the
/// one-pen model is wrong. Rays to the outline are cast from five points
/// along the stroke's middle. A stroke with none of these points in ink is
/// left out.
pub fn measure_strokes(
    outline: &[Contour],
    strokes: &[Stroke],
    pen: &Pen,
) -> Result<Vec<Extracted>> {
    let rings = rings_of(outline)?;
    let segments = segments_of(&rings);
    if segments.is_empty() {
        return Err(no_ink());
    }
    let mut out = Vec::with_capacity(strokes.len());
    for stroke in strokes {
        let mut pts: Vec<Point> = Vec::new();
        kurbo::flatten(
            stroke.skeleton.to_bezpath()?.elements().iter().copied(),
            FLATTEN_TOLERANCE,
            |el| match el {
                kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => pts.push(p),
                kurbo::PathEl::ClosePath => {
                    if let Some(first) = pts.first().copied() {
                        pts.push(first);
                    }
                }
                _ => {}
            },
        );
        let closed = stroke.skeleton.as_str().trim_end().ends_with(['Z', 'z']);
        if closed && pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        if pts.len() < 2 {
            continue;
        }
        let mut along = Vec::with_capacity(pts.len());
        let mut run = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                run += (*p - pts[i - 1]).length();
            }
            along.push(run);
        }
        let mut widths: Vec<(f64, f64)> = Vec::new();
        for at in [0.15, 0.3, 0.5, 0.7, 0.85] {
            let target = run * at;
            // The point that far along, on the piece of the polyline it
            // falls in, with that piece's direction as the tangent.
            let k = along
                .iter()
                .position(|a| *a >= target)
                .unwrap_or(pts.len() - 1)
                .clamp(1, pts.len() - 1);
            let piece = pts[k] - pts[k - 1];
            let span = (along[k] - along[k - 1]).max(1e-9);
            let p = pts[k - 1] + piece * ((target - along[k - 1]) / span).clamp(0.0, 1.0);
            let t = if piece.length() > 1e-9 {
                piece.normalize()
            } else {
                tangent_at(&pts, k, closed)
            };
            let n = Vec2::new(-t.y, t.x);
            let cap = 3.0 * 2.0 * distance_to_edge(&segments, p) + 1.0;
            if let (Some(l), Some(r)) = (ray_hit(&segments, p, n), ray_hit(&segments, p, -n))
                && l + r <= cap
            {
                widths.push((l + r, pen_width_across(pen, t)));
            }
        }
        if widths.is_empty() {
            continue;
        }
        widths.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (width, pen_width) = widths[widths.len() / 2];
        out.push(Extracted {
            stroke: stroke.clone(),
            width,
            pen: pen_width,
        });
    }
    Ok(out)
}

/// How much of `original` the `derived` outline fails to reproduce: the area
/// of their symmetric difference as a fraction of the original's area. Zero
/// means the example was learned exactly; one means nothing of it survived.
pub fn mismatch(original: &[Contour], derived: &[Contour]) -> Result<f64> {
    let a = shapes_of(original)?;
    let area_a = area_of(&a);
    if area_a <= 0.0 {
        return Err(no_ink());
    }
    let b = shapes_of(derived)?;
    if b.is_empty() {
        return Ok(1.0);
    }
    let xor = a.overlay(&b, OverlayRule::Xor, FillRule::NonZero);
    Ok(area_of(&xor) / area_a)
}

/// The cell of the coarse first pass: the glyph at about
/// `COARSE_CELLS_ACROSS` cells across its longer side, never finer than a
/// unit nor coarser than four.
fn coarse_cell(rings: &[Vec<[f64; 2]>]) -> f64 {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in rings.iter().flatten() {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let span = (x1 - x0).max(y1 - y0).max(0.0);
    (span / COARSE_CELLS_ACROSS).clamp(1.0, 4.0)
}

fn no_ink() -> Error {
    Error::new(
        ErrorCode::Validation,
        "the outline has no ink to find strokes in",
    )
    .with_hint(
        "Give the glyph an outline first: `font import --against`, `glyph autotrace`, or `glyph set-outline`.",
    )
}

fn rings_of(outline: &[Contour]) -> Result<Vec<Vec<[f64; 2]>>> {
    let mut rings = Vec::new();
    for contour in outline {
        rings.extend(flatten_rings(
            &contour.path.to_bezpath()?,
            FLATTEN_TOLERANCE,
        ));
    }
    Ok(rings)
}

fn shapes_of(outline: &[Contour]) -> Result<Vec<Polygon>> {
    let rings = rings_of(outline)?;
    if rings.is_empty() {
        return Ok(Vec::new());
    }
    Ok(rings.simplify_shape(FillRule::NonZero))
}

/// Ink area of resolved shapes: each polygon's outer ring less its holes.
fn area_of(shapes: &[Polygon]) -> f64 {
    shapes
        .iter()
        .map(|poly| poly.iter().map(|ring| signed_area(ring)).sum::<f64>().abs())
        .sum()
}

fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let mut area = 0.0;
    for i in 0..ring.len() {
        let p = ring[i];
        let q = ring[(i + 1) % ring.len()];
        area += p[0] * q[1] - q[0] * p[1];
    }
    area / 2.0
}

/// One edge of the flattened outline.
#[derive(Debug, Clone, Copy)]
struct Segment {
    a: Point,
    b: Point,
}

fn segments_of(rings: &[Vec<[f64; 2]>]) -> Vec<Segment> {
    let mut out = Vec::new();
    for ring in rings {
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            if (a[0] - b[0]).abs() > 1e-9 || (a[1] - b[1]).abs() > 1e-9 {
                out.push(Segment {
                    a: Point::new(a[0], a[1]),
                    b: Point::new(b[0], b[1]),
                });
            }
        }
    }
    out
}

/// Distance from `p` to the nearest edge of the outline.
fn distance_to_edge(segments: &[Segment], p: Point) -> f64 {
    segments
        .iter()
        .map(|s| {
            let e = s.b - s.a;
            let t = ((p - s.a).dot(e) / e.length_squared()).clamp(0.0, 1.0);
            (p - (s.a + e * t)).length()
        })
        .fold(f64::INFINITY, f64::min)
}

/// How far a ray from `p` along `dir` travels before it meets the outline.
fn ray_hit(segments: &[Segment], p: Point, dir: Vec2) -> Option<f64> {
    let mut best: Option<f64> = None;
    for s in segments {
        let e = s.b - s.a;
        let denom = dir.x * e.y - dir.y * e.x;
        if denom.abs() < 1e-12 {
            continue;
        }
        let ap = s.a - p;
        let t = (ap.x * e.y - ap.y * e.x) / denom;
        let u = (ap.x * dir.y - ap.y * dir.x) / denom;
        if t > 1e-9 && (0.0..=1.0).contains(&u) && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best
}

// ---------------------------------------------------------------------------
// Raster: fill, thin, walk.

struct Grid {
    x0: f64,
    y0: f64,
    cell: f64,
    w: usize,
    h: usize,
    on: Vec<bool>,
}

/// Eight neighbours in a ring, so that a run of set bits counts as one
/// transition.
const RING: [(isize, isize); 8] = [
    (0, 1),
    (1, 1),
    (1, 0),
    (1, -1),
    (0, -1),
    (-1, -1),
    (-1, 0),
    (-1, 1),
];
/// The same neighbours, edge-sharing ones first, for walking a branch.
const WALK: [(isize, isize); 8] = [
    (0, 1),
    (1, 0),
    (0, -1),
    (-1, 0),
    (1, 1),
    (1, -1),
    (-1, -1),
    (-1, 1),
];

impl Grid {
    fn at(&self, i: isize, j: isize) -> bool {
        i >= 0
            && j >= 0
            && (i as usize) < self.w
            && (j as usize) < self.h
            && self.on[self.index(i, j)]
    }

    fn index(&self, i: isize, j: isize) -> usize {
        j as usize * self.w + i as usize
    }

    fn centre(&self, i: isize, j: isize) -> Point {
        Point::new(
            self.x0 + (i as f64 + 0.5) * self.cell,
            self.y0 + (j as f64 + 0.5) * self.cell,
        )
    }

    fn ring(&self, i: isize, j: isize) -> [bool; 8] {
        let mut out = [false; 8];
        for (k, (di, dj)) in RING.iter().enumerate() {
            out[k] = self.at(i + di, j + dj);
        }
        out
    }

    /// The number of separate runs of ink around a cell: one at an end of a
    /// branch, two along it, three or more at a junction.
    fn crossings(&self, i: isize, j: isize) -> usize {
        let r = self.ring(i, j);
        (0..8).filter(|&k| !r[k] && r[(k + 1) % 8]).count()
    }
}

/// Fill the outline's ink at `cell` units a cell, non-zero winding, sampling
/// each cell at its centre.
fn rasterise(rings: &[Vec<[f64; 2]>], cell: f64) -> Grid {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in rings.iter().flatten() {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let pad = 2.0 * cell;
    let (x0, y0) = (x0 - pad, y0 - pad);
    let w = (((x1 + pad) - x0) / cell).ceil().max(1.0) as usize;
    let h = (((y1 + pad) - y0) / cell).ceil().max(1.0) as usize;
    let mut grid = Grid {
        x0,
        y0,
        cell,
        w,
        h,
        on: vec![false; w * h],
    };
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for j in 0..h {
        let yc = y0 + (j as f64 + 0.5) * cell;
        crossings.clear();
        for ring in rings {
            for k in 0..ring.len() {
                let a = ring[k];
                let b = ring[(k + 1) % ring.len()];
                if (a[1] > yc) != (b[1] > yc) {
                    let x = a[0] + (yc - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                    crossings.push((x, if b[1] > a[1] { 1 } else { -1 }));
                }
            }
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in crossings.windows(2) {
            winding += pair[0].1;
            if winding != 0 {
                let from = ((pair[0].0 - x0) / cell - 0.5).ceil().max(0.0) as usize;
                let to = ((pair[1].0 - x0) / cell - 0.5).floor();
                if to < 0.0 {
                    continue;
                }
                let to = (to as usize).min(w - 1);
                for i in from..=to {
                    grid.on[j * w + i] = true;
                }
            }
        }
    }
    grid
}

/// Zhang–Suen thinning: peel boundary cells in two alternating passes until
/// only a one-cell-wide, connected skeleton is left.
fn thin(grid: &mut Grid) {
    let mut clear: Vec<usize> = Vec::new();
    loop {
        let mut changed = false;
        for step in 0..2 {
            clear.clear();
            for j in 1..grid.h as isize - 1 {
                for i in 1..grid.w as isize - 1 {
                    if !grid.at(i, j) {
                        continue;
                    }
                    let r = grid.ring(i, j);
                    let b = r.iter().filter(|&&x| x).count();
                    if !(2..=6).contains(&b) || grid.crossings(i, j) != 1 {
                        continue;
                    }
                    // p2 north, p4 east, p6 south, p8 west.
                    let (p2, p4, p6, p8) = (r[0], r[2], r[4], r[6]);
                    let ok = if step == 0 {
                        !(p2 && p4 && p6) && !(p4 && p6 && p8)
                    } else {
                        !(p2 && p4 && p8) && !(p2 && p6 && p8)
                    };
                    if ok {
                        clear.push(grid.index(i, j));
                    }
                }
            }
            for &k in &clear {
                grid.on[k] = false;
            }
            changed |= !clear.is_empty();
        }
        if !changed {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Graph of branches between nodes (endpoints and junctions).

#[derive(Debug, Clone)]
struct Node {
    pos: Point,
}

#[derive(Debug, Clone)]
struct Edge {
    a: usize,
    b: usize,
    pts: Vec<Point>,
}

struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Option<Edge>>,
    /// Which nodes were junctions before branches were joined through them.
    junction_at: Vec<bool>,
}

/// A branch ready to be measured: its centreline and whether each end is a
/// free end (`true`) or a junction with other strokes.
struct Branch {
    pts: Vec<Point>,
    closed: bool,
    free_start: bool,
    free_end: bool,
}

/// Walk the thinned cells into nodes and the branches between them.
fn trace(grid: &Grid) -> Graph {
    let (w, h) = (grid.w as isize, grid.h as isize);
    let mut node_of: Vec<Option<usize>> = vec![None; grid.on.len()];
    let mut nodes: Vec<Node> = Vec::new();
    let mut node_cells: Vec<Vec<(isize, isize)>> = Vec::new();
    // Cells that are not simply "along a branch" are node cells; touching
    // node cells form one node.
    let is_node = |i: isize, j: isize| grid.at(i, j) && grid.crossings(i, j) != 2;
    for j in 0..h {
        for i in 0..w {
            if !is_node(i, j) || node_of[grid.index(i, j)].is_some() {
                continue;
            }
            let id = nodes.len();
            let mut cells = vec![(i, j)];
            node_of[grid.index(i, j)] = Some(id);
            let mut stack = vec![(i, j)];
            while let Some((ci, cj)) = stack.pop() {
                for (di, dj) in RING {
                    let (ni, nj) = (ci + di, cj + dj);
                    if is_node(ni, nj) && node_of[grid.index(ni, nj)].is_none() {
                        node_of[grid.index(ni, nj)] = Some(id);
                        cells.push((ni, nj));
                        stack.push((ni, nj));
                    }
                }
            }
            let sum = cells.iter().fold(Vec2::ZERO, |acc, &(ci, cj)| {
                acc + grid.centre(ci, cj).to_vec2()
            });
            nodes.push(Node {
                pos: (sum / cells.len() as f64).to_point(),
            });
            node_cells.push(cells);
        }
    }

    let mut visited = vec![false; grid.on.len()];
    let mut edges: Vec<Option<Edge>> = Vec::new();
    for (id, cells) in node_cells.iter().enumerate() {
        for &(ci, cj) in cells {
            for (di, dj) in RING {
                let n = (ci + di, cj + dj);
                if !grid.at(n.0, n.1) {
                    continue;
                }
                match node_of[grid.index(n.0, n.1)] {
                    Some(m) if m != id && id < m => edges.push(Some(Edge {
                        a: id,
                        b: m,
                        pts: vec![grid.centre(ci, cj), grid.centre(n.0, n.1)],
                    })),
                    Some(_) => {}
                    None => {
                        if !visited[grid.index(n.0, n.1)] {
                            edges.push(Some(walk(
                                grid,
                                &mut node_of,
                                &mut nodes,
                                &mut visited,
                                id,
                                (ci, cj),
                                n,
                            )));
                        }
                    }
                }
            }
        }
    }
    // Rings with no node at all: a bowl. Seed a node and walk round.
    for j in 0..h {
        for i in 0..w {
            let k = grid.index(i, j);
            if !grid.at(i, j) || visited[k] || node_of[k].is_some() {
                continue;
            }
            let id = nodes.len();
            nodes.push(Node {
                pos: grid.centre(i, j),
            });
            node_of[k] = Some(id);
            for (di, dj) in WALK {
                let n = (i + di, j + dj);
                if grid.at(n.0, n.1)
                    && !visited[grid.index(n.0, n.1)]
                    && node_of[grid.index(n.0, n.1)].is_none()
                {
                    edges.push(Some(walk(
                        grid,
                        &mut node_of,
                        &mut nodes,
                        &mut visited,
                        id,
                        (i, j),
                        n,
                    )));
                    break;
                }
            }
        }
    }
    Graph {
        junction_at: vec![false; nodes.len()],
        nodes,
        edges,
    }
}

/// Walk from a node cell along branch cells until another node is met,
/// marking the cells passed so that no branch is walked twice.
fn walk(
    grid: &Grid,
    node_of: &mut [Option<usize>],
    nodes: &mut Vec<Node>,
    visited: &mut [bool],
    start: usize,
    from: (isize, isize),
    first: (isize, isize),
) -> Edge {
    let mut pts = vec![grid.centre(from.0, from.1), grid.centre(first.0, first.1)];
    visited[grid.index(first.0, first.1)] = true;
    let (mut prev, mut cur) = (from, first);
    loop {
        let mut next: Option<(isize, isize)> = None;
        let mut end: Option<(usize, (isize, isize))> = None;
        for (di, dj) in WALK {
            let n = (cur.0 + di, cur.1 + dj);
            if n == prev || !grid.at(n.0, n.1) {
                continue;
            }
            if let Some(m) = node_of[grid.index(n.0, n.1)] {
                if m == start && pts.len() <= 2 {
                    continue;
                }
                end = Some((m, n));
                break;
            }
            if !visited[grid.index(n.0, n.1)] && next.is_none() {
                next = Some(n);
            }
        }
        if let Some((m, n)) = end {
            pts.push(grid.centre(n.0, n.1));
            return Edge {
                a: start,
                b: m,
                pts,
            };
        }
        match next {
            Some(n) => {
                visited[grid.index(n.0, n.1)] = true;
                pts.push(grid.centre(n.0, n.1));
                prev = cur;
                cur = n;
            }
            None => {
                // A branch that fades out: end it where it stops.
                let m = nodes.len();
                nodes.push(Node {
                    pos: grid.centre(cur.0, cur.1),
                });
                node_of[grid.index(cur.0, cur.1)] = Some(m);
                return Edge {
                    a: start,
                    b: m,
                    pts,
                };
            }
        }
    }
}

fn polyline_length(pts: &[Point]) -> f64 {
    pts.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

impl Graph {
    fn degree(&self, n: usize) -> usize {
        self.edges
            .iter()
            .flatten()
            .map(|e| usize::from(e.a == n) + usize::from(e.b == n))
            .sum()
    }

    /// The narrowest stroke among the branches. Only branches longer than
    /// the ink is wide at their ends count, which leaves out corner spurs.
    /// Along each such branch, the inscribed width of the ink is measured at
    /// every cell, and the lower quartile is taken. So a stroke that thickens
    /// into its joins still counts as thin.
    fn thinnest_width(&self, segments: &[Segment], cell: f64) -> Option<f64> {
        let width_at = |p: Point| 2.0 * distance_to_edge(segments, p);
        let mut thinnest: Option<f64> = None;
        for e in self.edges.iter().flatten() {
            let at_ends = width_at(self.nodes[e.a].pos).max(width_at(self.nodes[e.b].pos));
            if e.a != e.b && polyline_length(&e.pts) < at_ends {
                continue;
            }
            let mut widths: Vec<f64> = e
                .pts
                .iter()
                .map(|p| width_at(*p))
                .filter(|w| *w >= cell)
                .collect();
            if widths.is_empty() {
                continue;
            }
            widths.sort_by(f64::total_cmp);
            let w = widths[widths.len() / 4];
            thinnest = Some(thinnest.map_or(w, |t: f64| t.min(w)));
        }
        thinnest
    }

    /// Cut corner spurs, merge junctions that touch, and join branches that
    /// meet nowhere else, until the graph stops changing. Every limit is a
    /// multiple of the ink's width at the place where it applies, with a floor
    /// of two cells. The cell itself is a fraction of the glyph's thinnest
    /// stroke.
    fn prune(&mut self, segments: &[Segment], cell: f64) {
        let width_at = |p: Point| 2.0 * distance_to_edge(segments, p);
        loop {
            let mut changed = false;
            // Spurs: a short branch from a junction to a free end. The medial
            // axis of a square-ended stroke has one to each corner.
            for k in 0..self.edges.len() {
                let Some(e) = self.edges[k].clone() else {
                    continue;
                };
                if e.a == e.b {
                    continue;
                }
                let (da, db) = (self.degree(e.a), self.degree(e.b));
                let junction = if da == 1 && db >= 3 {
                    Some(e.b)
                } else if db == 1 && da >= 3 {
                    Some(e.a)
                } else {
                    None
                };
                if let Some(j) = junction {
                    let limit = (0.75 * width_at(self.nodes[j].pos)).max(2.0 * cell);
                    if polyline_length(&e.pts) < limit {
                        self.edges[k] = None;
                        changed = true;
                    }
                }
            }
            // Junctions that nearly touch are one junction.
            for k in 0..self.edges.len() {
                let Some(e) = self.edges[k].clone() else {
                    continue;
                };
                if e.a == e.b || self.degree(e.a) < 3 || self.degree(e.b) < 3 {
                    continue;
                }
                let limit = 0.6 * width_at(self.nodes[e.a].pos).min(width_at(self.nodes[e.b].pos));
                if polyline_length(&e.pts) < limit {
                    let (keep, drop) = (e.a, e.b);
                    let mid = self.nodes[keep].pos.midpoint(self.nodes[drop].pos);
                    self.nodes[keep].pos = mid;
                    self.edges[k] = None;
                    for other in self.edges.iter_mut().flatten() {
                        if other.a == drop {
                            other.a = keep;
                        }
                        if other.b == drop {
                            other.b = keep;
                        }
                    }
                    changed = true;
                }
            }
            // A loop back into its own junction shorter than a pen width is
            // thinning noise, not a counter.
            for k in 0..self.edges.len() {
                let Some(e) = self.edges[k].clone() else {
                    continue;
                };
                if e.a == e.b && polyline_length(&e.pts) < 2.0 * width_at(self.nodes[e.a].pos) {
                    self.edges[k] = None;
                    changed = true;
                }
            }
            // A node with exactly two branches is a point along one stroke.
            for n in 0..self.nodes.len() {
                if self.degree(n) != 2 {
                    continue;
                }
                let incident = self.incident(n);
                if incident.len() == 2 {
                    self.join(incident[0], incident[1], n);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Branches that run straight through a junction are one stroke: a
        // crossbar cuts a stem's axis in two, but the stem is still a stem.
        // Junctions are recorded first, so that a stroke that ends on another
        // stroke keeps that fact after the join.
        self.junction_at = (0..self.nodes.len()).map(|n| self.degree(n) >= 3).collect();
        loop {
            let mut changed = false;
            for n in 0..self.nodes.len() {
                while let Some((i, j)) = self.straight_through(n) {
                    self.join(i, j, n);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// The edges that end at `n`, with a loop listed once.
    fn incident(&self, n: usize) -> Vec<usize> {
        self.edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.as_ref().is_some_and(|e| e.a == n || e.b == n))
            .map(|(k, _)| k)
            .collect()
    }

    /// Join edges `i` and `j` through node `n` into one edge.
    fn join(&mut self, i: usize, j: usize, n: usize) {
        let (Some(mut first), Some(mut second)) = (self.edges[i].take(), self.edges[j].take())
        else {
            return;
        };
        if first.a == n {
            first.pts.reverse();
            std::mem::swap(&mut first.a, &mut first.b);
        }
        if second.b == n {
            second.pts.reverse();
            std::mem::swap(&mut second.a, &mut second.b);
        }
        let mut pts = first.pts;
        pts.extend(second.pts.into_iter().skip(1));
        self.edges.push(Some(Edge {
            a: first.a,
            b: second.b,
            pts,
        }));
    }

    /// The two branches at `n` that most nearly continue each other, when
    /// they are within thirty degrees of a straight line.
    fn straight_through(&self, n: usize) -> Option<(usize, usize)> {
        let incident = self.incident(n);
        if incident.len() < 2 {
            return None;
        }
        let leaving: Vec<(usize, Vec2)> = incident
            .iter()
            .filter_map(|&k| {
                let e = self.edges[k].as_ref()?;
                if e.a == e.b {
                    return None;
                }
                let m = e.pts.len();
                let reach = 3.min(m - 1);
                let dir = if e.a == n {
                    e.pts[reach] - e.pts[0]
                } else {
                    e.pts[m - 1 - reach] - e.pts[m - 1]
                };
                (dir.length() > 1e-9).then(|| (k, dir.normalize()))
            })
            .collect();
        let mut best: Option<(f64, usize, usize)> = None;
        for (x, (i, di)) in leaving.iter().enumerate() {
            for (j, dj) in leaving.iter().skip(x + 1) {
                let dot = di.dot(*dj);
                if dot < -0.866 && best.is_none_or(|(b, _, _)| dot < b) {
                    best = Some((dot, *i, *j));
                }
            }
        }
        best.map(|(_, i, j)| (i, j))
    }

    /// The surviving branches, junction ends snapped to their junction, and
    /// where the junctions are.
    fn branches(&self) -> (Vec<Branch>, Vec<Point>) {
        let mut out = Vec::new();
        for e in self.edges.iter().flatten() {
            let mut pts = e.pts.clone();
            if e.a == e.b && self.degree(e.a) == 2 {
                if pts.len() > 1 && pts.first() == pts.last() {
                    pts.pop();
                }
                if pts.len() >= 3 {
                    out.push(Branch {
                        pts,
                        closed: true,
                        free_start: false,
                        free_end: false,
                    });
                }
                continue;
            }
            let (ja, jb) = (self.junction_at[e.a], self.junction_at[e.b]);
            if ja && let Some(p) = pts.first_mut() {
                *p = self.nodes[e.a].pos;
            }
            if jb && let Some(p) = pts.last_mut() {
                *p = self.nodes[e.b].pos;
            }
            if pts.len() >= 2 {
                out.push(Branch {
                    pts,
                    closed: false,
                    free_start: !ja && self.degree(e.a) == 1,
                    free_end: !jb && self.degree(e.b) == 1,
                });
            }
        }
        let junctions = self
            .nodes
            .iter()
            .zip(&self.junction_at)
            .filter(|(_, j)| **j)
            .map(|(n, _)| n.pos)
            .collect();
        (out, junctions)
    }
}

// ---------------------------------------------------------------------------
// From a branch to a stroke: centre, measure, extend, fit, name the role.

/// Tangent at point `k` of a polyline, from its neighbours two steps away.
fn tangent_at(pts: &[Point], k: usize, closed: bool) -> Vec2 {
    let n = pts.len();
    let (lo, hi) = if closed {
        ((k + n - 2) % n, (k + 2) % n)
    } else {
        (k.saturating_sub(2), (k + 2).min(n - 1))
    };
    let t = pts[hi] - pts[lo];
    if t.length() < 1e-9 {
        Vec2::new(0.0, 1.0)
    } else {
        t.normalize()
    }
}

/// The width the pen draws across a stroke running along `tangent`: the
/// pen's extent along the stroke's normal.
fn pen_width_across(pen: &Pen, tangent: Vec2) -> f64 {
    let squash = match pen.shape {
        PenShape::Round | PenShape::Pointed => 1.0,
        PenShape::Ellipse | PenShape::Rect => (1.0 - pen.contrast).max(0.02),
    };
    let normal = Vec2::new(-tangent.y, tangent.x);
    let n = Affine::rotate(-pen.angle_deg.to_radians()) * normal.to_point();
    let (a, b) = (pen.width / 2.0, pen.width * squash / 2.0);
    2.0 * match pen.shape {
        PenShape::Rect => n.x.abs() * a + n.y.abs() * b,
        PenShape::Round | PenShape::Ellipse | PenShape::Pointed => {
            ((n.x * a).powi(2) + (n.y * b).powi(2)).sqrt()
        }
    }
}

/// Measure and fit one branch. `junctions` holds the ink's width at each
/// junction: within that radius, a measured width belongs to the join.
/// `thinnest` is the glyph's narrowest stroke, which is the floor under every
/// local limit.
fn stroke_of(
    branch: Branch,
    segments: &[Segment],
    junctions: &[(Point, f64)],
    pen: &Pen,
    cell: f64,
    thinnest: f64,
) -> Option<(Point, Extracted)> {
    let Branch {
        mut pts,
        closed,
        free_start,
        free_end,
    } = branch;
    let width_at = |p: Point| 2.0 * distance_to_edge(segments, p);
    // Centre each point between the two edges across the stroke and read
    // the ink's width there; the raster put it within a cell of the middle.
    let mut widths: Vec<Option<f64>> = Vec::with_capacity(pts.len());
    let mut tangents: Vec<Vec2> = Vec::with_capacity(pts.len());
    for k in 0..pts.len() {
        let t = tangent_at(&pts, k, closed);
        let n = Vec2::new(-t.y, t.x);
        let (left, right) = (ray_hit(segments, pts[k], n), ray_hit(segments, pts[k], -n));
        tangents.push(t);
        // Where strokes meet, a ray runs off along the other stroke: the
        // width there is not this stroke's, so it is left unmeasured. A ray
        // that measures far more than the circle inscribed at the point has
        // escaped the same way.
        let at_junction = junctions
            .iter()
            .any(|(j, radius)| (*j - pts[k]).length() < *radius);
        let cap = (3.0 * width_at(pts[k])).max(thinnest) + 2.0 * cell;
        match (left, right) {
            (Some(l), Some(r)) if l + r <= cap && !at_junction => {
                let shift = ((l - r) / 2.0).clamp(-2.0 * cell, 2.0 * cell);
                pts[k] += n * shift;
                widths.push(Some(l + r));
            }
            _ => widths.push(None),
        }
    }
    // A branch that lies wholly within its junctions (a short bar between
    // two stems) is still a stroke: its width is the inscribed circle's.
    if widths.iter().all(Option::is_none) {
        widths = pts.iter().map(|p| Some(width_at(*p))).collect();
    }
    let measured = pts.clone();
    // The axis moves in steps from cell to cell, but the ink is smooth.
    // Averaging over a fraction of the stroke's own width removes the steps
    // and keeps the bends.
    let own_width = {
        let mut w: Vec<f64> = widths.iter().flatten().copied().collect();
        w.sort_by(f64::total_cmp);
        w.get(w.len() / 2)
            .copied()
            .unwrap_or(thinnest)
            .max(thinnest)
    };
    let mut terminals = [None, None];
    // Free ends reach the ink's edge, so a butt cap lands where the ink stops.
    if !closed {
        // Near a cut end, the axis forks toward the corners of the cut and
        // follows one of them. The inscribed circle around the axis then
        // shrinks into that corner. Where that circle is clearly narrower than
        // the stroke one width back, the axis belongs to the corner, not to
        // the stroke. That part is dropped, and the stroke continues along its
        // own direction to the edge of the ink.
        let cuts = straight_runs(segments, 0.6 * own_width);
        let trim_end = |pts: &mut Vec<Point>, at_end: bool| {
            if polyline_length(pts) < 4.0 * own_width {
                return;
            }
            let at = |pts: &Vec<Point>, k: usize| {
                if at_end {
                    pts[pts.len() - 1 - k]
                } else {
                    pts[k]
                }
            };
            // The widest point of the stroke within two widths of the end:
            // past any fork, and past the taper of a terminal.
            let mut run = 0.0;
            let mut k = 0;
            let mut reference: f64 = 0.0;
            while k + 1 < pts.len() && run < 2.0 * own_width {
                run += (at(pts, k + 1) - at(pts, k)).length();
                k += 1;
                reference = reference.max(width_at(at(pts, k)));
            }
            let reference = reference.min(own_width);
            let mut run = 0.0;
            while pts.len() > 3 && run < 1.2 * own_width {
                let (a, b) = (at(pts, 0), at(pts, 1));
                if run >= 0.3 * own_width && width_at(a) >= 0.85 * reference {
                    break;
                }
                run += (a - b).length();
                if at_end {
                    pts.pop();
                } else {
                    pts.remove(0);
                }
            }
        };
        if free_end {
            trim_end(&mut pts, true);
        }
        if free_start {
            trim_end(&mut pts, false);
        }
        pts = crate::skeleton_smoothing::smooth(&pts, closed, own_width);
        let extend = |pts: &mut Vec<Point>, at_end: bool| -> Option<crate::model::Terminal> {
            let n = pts.len();
            let tip = if at_end { pts[n - 1] } else { pts[0] };
            // The direction over half the width back from the tip.
            let mut back = tip;
            let mut run = 0.0;
            for k in 1..n {
                let p = if at_end { pts[n - 1 - k] } else { pts[k] };
                run += (p - back).length();
                back = p;
                if run >= 0.5 * own_width {
                    break;
                }
            }
            let dir = tip - back;
            if dir.length() < 1e-9 {
                return None;
            }
            let dir = dir.normalize();
            // A cut ahead: the stroke's axis ends in its middle.
            if let Some((middle, terminal)) = cut_ahead(&cuts, tip, dir, own_width) {
                if at_end {
                    pts.push(middle);
                } else {
                    pts.insert(0, middle);
                }
                return Some(terminal);
            }
            let h = ray_hit(segments, tip, dir)?;
            if h > 1.5 * width_at(tip).max(thinnest) + 0.6 * own_width {
                return None;
            }
            let p = tip + dir * h;
            if at_end {
                pts.push(p);
            } else {
                pts.insert(0, p);
            }
            None
        };
        if free_end {
            terminals[1] = extend(&mut pts, true);
        }
        if free_start {
            terminals[0] = extend(&mut pts, false);
        }
        // Once more over the whole, so the run on to the edge bends into
        // the stroke instead of meeting it at an elbow; the ends stay put.
        pts = crate::skeleton_smoothing::smooth(&pts, false, own_width);
    } else {
        pts = crate::skeleton_smoothing::smooth(&pts, true, own_width);
    }
    // Width samples along the branch, as a factor of what the pen draws.
    let known: Vec<(f64, f64)> = widths
        .iter()
        .zip(&tangents)
        .filter_map(|(w, t)| w.map(|w| (w, pen_width_across(pen, *t))))
        .collect();
    if known.is_empty() {
        return None;
    }
    let mut sorted: Vec<f64> = known.iter().map(|(w, _)| *w).collect();
    sorted.sort_by(f64::total_cmp);
    let median_width = sorted[sorted.len() / 2];
    let mut pen_widths: Vec<f64> = known.iter().map(|(_, e)| *e).collect();
    pen_widths.sort_by(f64::total_cmp);
    let median_pen = pen_widths[pen_widths.len() / 2];
    let mut factors: Vec<f64> = known.iter().map(|(w, e)| w / e).collect();
    factors.sort_by(f64::total_cmp);
    let median_factor = factors[factors.len() / 2];

    let length = polyline_length(&pts)
        + if closed {
            (pts[pts.len() - 1] - pts[0]).length()
        } else {
            0.0
        };
    let chord = if closed {
        0.0
    } else {
        (pts[pts.len() - 1] - pts[0]).length()
    };
    let mut role = if closed || (chord > 1e-9 && length / chord > 1.25) {
        StrokeRole::Bowl
    } else {
        let d = pts[pts.len() - 1] - pts[0];
        let from_vertical = d.x.abs().atan2(d.y.abs()).to_degrees();
        if from_vertical <= 45.0 {
            StrokeRole::Stem
        } else if !free_start && !free_end {
            StrokeRole::Crossbar
        } else {
            StrokeRole::Arm
        }
    };
    if median_factor < HAIRLINE_RATIO {
        role = StrokeRole::Hairline;
    }

    // Keep a profile only where the ink is not what the pen would draw.
    let profile = {
        let samples: Vec<(f64, f64)> = [0.15, 0.3, 0.5, 0.7, 0.85]
            .iter()
            .zip([0.0, 0.25, 0.5, 0.75, 1.0])
            .map(|(&at, t)| {
                (
                    t,
                    factor_near(&measured, &widths, &tangents, pen, at, median_width / 2.0),
                )
            })
            .collect();
        if samples
            .iter()
            .any(|(_, f)| (f - 1.0).abs() > PROFILE_TOLERANCE)
        {
            WidthProfile::Keyframes {
                keys: samples
                    .into_iter()
                    .map(|(t, f)| (t, f.clamp(PROFILE_FLOOR, 3.0)))
                    .collect(),
            }
        } else {
            WidthProfile::Uniform
        }
    };

    let path = crate::skeleton_smoothing::fit_smooth(&pts, closed, own_width);
    let anchor = pts
        .iter()
        .fold(None::<Point>, |acc, p| match acc {
            None => Some(*p),
            Some(a) => Some(Point::new(a.x.min(p.x), a.y.max(p.y))),
        })
        .unwrap_or(pts[0]);
    Some((
        anchor,
        Extracted {
            stroke: Stroke {
                flourish: None,
                id: String::new(),
                role,
                skeleton: SvgPath::from_bezpath(&path),
                start: terminals[0],
                end: terminals[1],
                width: profile,
            },
            width: median_width,
            pen: median_pen,
        },
    ))
}

/// The outline's straight runs at least `least` long: chains of edges in
/// one direction (a flattened curve turns away within a few units; a cut
/// or a flat side does not).
fn straight_runs(segments: &[Segment], least: f64) -> Vec<(Point, Point)> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < segments.len() {
        let start = segments[i].a;
        let line = (segments[i].b - segments[i].a).normalize();
        let mut end = segments[i].b;
        let mut j = i + 1;
        while j < segments.len()
            && (segments[j].a - end).length() < 1e-6
            && (segments[j].b - segments[j].a)
                .normalize()
                .cross(line)
                .abs()
                < 0.03
            && (segments[j].b - segments[j].a).dot(line) > 0.0
        {
            end = segments[j].b;
            j += 1;
        }
        if (end - start).length() >= least {
            runs.push((start, end));
        }
        i = j;
    }
    runs
}

/// The cut that a stroke ending at `tip`, heading `dir`, runs into. A cut is
/// a straight run of the outline across the stroke. It lies ahead of the tip,
/// within one and a half widths of it. It spans about the stroke's width
/// (more when it crosses at a slant). The stroke's axis ends in the middle of
/// the cut. The terminal is a flat cut at the run's angle from level:
/// Helvetica's c and s end level, and so do the feet of its stems. `None` for
/// a round end.
fn cut_ahead(
    cuts: &[(Point, Point)],
    tip: Point,
    dir: Vec2,
    width: f64,
) -> Option<(Point, crate::model::Terminal)> {
    let (a, b) = cuts
        .iter()
        .copied()
        .filter(|(a, b)| {
            let line = (*b - *a).normalize();
            let middle = a.midpoint(*b);
            let to = middle - tip;
            let span = (*b - *a).length();
            line.dot(dir).abs() < 0.8
                && to.length() <= 1.5 * width
                && to.dot(dir) > 0.0
                // Across the stroke: the middle lies near the axis's line.
                && to.cross(dir).abs() < 0.5 * width
                && span <= 2.5 * width
                // Terminals often thin toward the cut: half the width across.
                && span * line.cross(dir).abs() >= 0.5 * width
        })
        .min_by(|x, y| {
            (x.0.midpoint(x.1) - tip)
                .length()
                .total_cmp(&(y.0.midpoint(y.1) - tip).length())
        })?;
    let line = b - a;
    let mut angle = line.y.atan2(line.x).to_degrees().rem_euclid(180.0);
    if angle > 90.0 {
        angle -= 180.0;
    }
    // Within a couple of degrees, level or upright is what was meant.
    for meant in [-90.0, 0.0, 90.0] {
        if (angle - meant).abs() < 2.0 {
            angle = meant;
        }
    }
    if angle == -90.0 {
        angle = 90.0;
    }
    Some((
        a.midpoint(b),
        crate::model::Terminal::Flat {
            angle_deg: (angle * 10.0).round() / 10.0,
        },
    ))
}

/// The width factor at a fraction of the branch's length: the median over
/// the measured points within `window` of it (half the stroke's own width),
/// so that one ray that escaped along a joining stroke does not set the
/// profile.
fn factor_near(
    measured: &[Point],
    widths: &[Option<f64>],
    tangents: &[Vec2],
    pen: &Pen,
    at: f64,
    window: f64,
) -> f64 {
    let mut along = Vec::with_capacity(measured.len());
    let mut run = 0.0;
    for (i, p) in measured.iter().enumerate() {
        if i > 0 {
            run += (*p - measured[i - 1]).length();
        }
        along.push(run);
    }
    let target = run * at;
    let factor = |k: usize| widths[k].map(|w| w / pen_width_across(pen, tangents[k]));
    let mut near: Vec<f64> = (0..widths.len())
        .filter(|&k| (along[k] - target).abs() <= window)
        .filter_map(factor)
        .collect();
    if near.is_empty() {
        // Nothing measured in the window: the nearest measured point.
        let nearest = (0..widths.len())
            .filter(|&k| widths[k].is_some())
            .min_by(|&a, &b| {
                (along[a] - target)
                    .abs()
                    .total_cmp(&(along[b] - target).abs())
            });
        return nearest.and_then(factor).unwrap_or(1.0);
    }
    near.sort_by(f64::total_cmp);
    near[near.len() / 2]
}

// Why not the CLI or the UI: the CLI shows the strokes and a fidelity number that extraction
// finds, not where the medial axis ran or what width it measured.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn contour(d: &str) -> Contour {
        Contour {
            path: SvgPath::new(d),
        }
    }

    fn pen() -> Pen {
        Pen {
            shape: PenShape::Round,
            width: 80.0,
            ..Pen::default()
        }
    }

    #[test]
    fn a_rectangle_is_one_stem_as_wide_as_the_rectangle() {
        let outline = [contour("M 60 0 L 140 0 L 140 500 L 60 500 Z")];
        let found = extract_strokes(&outline, &pen()).expect("a stem");
        assert_eq!(found.len(), 1, "{found:?}");
        let stem = &found[0];
        assert_eq!(stem.stroke.role, StrokeRole::Stem);
        assert_eq!(stem.stroke.id, "stem");
        assert!((stem.width - 80.0).abs() < 3.0, "width {}", stem.width);
        assert_eq!(stem.stroke.width, WidthProfile::Uniform);
        let bbox = stem.stroke.skeleton.to_bezpath().unwrap().bounding_box();
        assert!(
            (bbox.x0 - 100.0).abs() < 3.0 && (bbox.x1 - 100.0).abs() < 3.0,
            "{bbox:?}"
        );
        assert!(
            bbox.y0 < 3.0 && bbox.y1 > 497.0,
            "reaches both ends: {bbox:?}"
        );
    }

    #[test]
    fn a_ring_is_one_closed_bowl() {
        let outer = kurbo::Circle::new((300.0, 300.0), 200.0).to_path(0.01);
        let inner = kurbo::Circle::new((300.0, 300.0), 120.0)
            .to_path(0.01)
            .reverse_subpaths();
        let outline = [
            Contour {
                path: SvgPath::from_bezpath(&outer),
            },
            Contour {
                path: SvgPath::from_bezpath(&inner),
            },
        ];
        let found = extract_strokes(&outline, &pen()).expect("a bowl");
        assert_eq!(found.len(), 1, "{found:?}");
        let bowl = &found[0];
        assert_eq!(bowl.stroke.role, StrokeRole::Bowl);
        assert!(
            bowl.stroke.skeleton.as_str().ends_with('Z'),
            "closed: {}",
            bowl.stroke.skeleton.as_str()
        );
        assert!((bowl.width - 80.0).abs() < 4.0, "width {}", bowl.width);
        let path = bowl.stroke.skeleton.to_bezpath().unwrap();
        let bbox = path.bounding_box();
        assert!(
            (bbox.width() - 320.0).abs() < 8.0 && (bbox.height() - 320.0).abs() < 8.0,
            "{bbox:?}"
        );
        let area = path.area().abs();
        let expected = std::f64::consts::PI * 160.0_f64.powi(2);
        assert!(
            (area - expected).abs() / expected < 0.05,
            "area {area} vs {expected}"
        );
    }

    #[test]
    fn a_stroke_thinner_than_the_pen_keeps_its_width_and_is_a_hairline() {
        let outline = [contour("M 0 240 L 400 240 L 400 260 L 0 260 Z")];
        let found = extract_strokes(&outline, &pen()).expect("a hairline");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].stroke.role, StrokeRole::Hairline);
        assert!(matches!(
            found[0].stroke.width,
            WidthProfile::Keyframes { .. }
        ));
        assert!(
            (found[0].width - 20.0).abs() < 2.0,
            "width {}",
            found[0].width
        );
    }

    /// A bar joins the stem. The bar is an eighth of the stem's width and
    /// shorter than the pen is wide. Both survive, and only the bar is marked
    /// as off the pen.
    #[test]
    fn a_thin_bar_beside_a_thick_stem_keeps_both() {
        let outline = [
            contour("M 0 0 L 80 0 L 80 500 L 0 500 Z"),
            contour("M 80 245 L 140 245 L 140 255 L 80 255 Z"),
        ];
        let found = extract_strokes(&outline, &pen()).expect("a stem and a bar");
        assert_eq!(found.len(), 2, "{found:?}");
        let stem = found
            .iter()
            .find(|e| e.stroke.role == StrokeRole::Stem)
            .expect("the stem");
        let bar = found
            .iter()
            .find(|e| e.stroke.role == StrokeRole::Hairline)
            .expect("the bar");
        assert!((stem.width - 80.0).abs() < 3.0, "stem width {}", stem.width);
        assert!((bar.width - 10.0).abs() < 2.0, "bar width {}", bar.width);
        assert!(bar.off_pen() && !stem.off_pen(), "{found:?}");
        let bbox = bar.stroke.skeleton.to_bezpath().unwrap().bounding_box();
        assert!(bbox.x1 > 135.0, "the bar reaches its free end: {bbox:?}");
    }

    /// Three stems a twentieth of the pen's width, on a raster the pen would
    /// have made too coarse for them, are three stems.
    #[test]
    fn a_glyph_of_three_thin_stems_keeps_three() {
        let outline = [
            contour("M 100 0 L 104 0 L 104 500 L 100 500 Z"),
            contour("M 200 0 L 204 0 L 204 500 L 200 500 Z"),
            contour("M 300 0 L 304 0 L 304 500 L 300 500 Z"),
        ];
        let found = extract_strokes(&outline, &pen()).expect("three stems");
        assert_eq!(found.len(), 3, "{found:?}");
        for e in &found {
            assert_eq!(e.stroke.role, StrokeRole::Hairline, "{e:?}");
            assert!((e.width - 4.0).abs() < 1.5, "width {}", e.width);
            assert!(e.off_pen());
            let bbox = e.stroke.skeleton.to_bezpath().unwrap().bounding_box();
            assert!(
                bbox.height() > 480.0 && bbox.width() < 4.0,
                "a whole stem: {bbox:?}"
            );
        }
    }

    /// Measuring the strokes just extracted against the ink that they came
    /// from gives the same widths that extraction measured.
    #[test]
    fn measuring_extracted_strokes_reads_the_widths_extraction_found() {
        let outline = [
            contour("M 0 0 L 80 0 L 80 500 L 0 500 Z"),
            contour("M 80 245 L 140 245 L 140 255 L 80 255 Z"),
        ];
        let found = extract_strokes(&outline, &pen()).unwrap();
        let strokes: Vec<Stroke> = found.iter().map(|e| e.stroke.clone()).collect();
        let measured = measure_strokes(&outline, &strokes, &pen()).unwrap();
        assert_eq!(measured.len(), found.len());
        for (m, e) in measured.iter().zip(&found) {
            assert_eq!(m.stroke.id, e.stroke.id);
            assert!(
                (m.width - e.width).abs() < 3.0,
                "{} vs {}",
                m.width,
                e.width
            );
            assert_eq!(m.off_pen(), e.off_pen(), "{}", m.stroke.id);
        }
        assert!(measure_strokes(&[], &strokes, &pen()).is_err());
    }

    #[test]
    fn mismatch_is_zero_for_the_same_outline_and_grows_with_the_difference() {
        let square = [contour("M 0 0 L 100 0 L 100 100 L 0 100 Z")];
        assert!(mismatch(&square, &square).unwrap().abs() < 1e-6);
        let shifted = [contour("M 50 0 L 150 0 L 150 100 L 50 100 Z")];
        let m = mismatch(&square, &shifted).unwrap();
        assert!((m - 1.0).abs() < 1e-6, "half in, half out: {m}");
        assert!((mismatch(&square, &[]).unwrap() - 1.0).abs() < 1e-6);
        assert!(mismatch(&[], &square).is_err(), "no ink to compare against");
    }
}
