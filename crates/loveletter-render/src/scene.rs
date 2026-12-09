//! What to draw for a glyph, in font units, y up. Native canvases map `Role`
//! to system colours; the rasterizer maps it to fixed colours. Both consume
//! the same commands, so the CLI PNG and the on-screen picture agree.

use kurbo::{Affine, BezPath, Rect, Shape};
use loveletter_font::neighbours::Neighbours;
use loveletter_font::{Color, ColorLayer, Font, Glyph, GlyphStatus, Layout, Metrics, Result};

/// How a colour layer is painted: one flat colour, or a straight run from
/// one colour to another. Both native canvases and the rasterizer draw
/// either in one call, so a gradient does not need a special surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// `from` at `(x0, y0)` becomes `to` at `(x1, y1)`, in the same units as
    /// the path it fills; beyond the points, each end keeps its colour.
    Linear {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        from: Color,
        to: Color,
    },
}

impl Paint {
    /// The paint that a layer requests, with its alpha folded into both colours.
    pub fn of_layer(layer: &ColorLayer) -> Paint {
        match layer.gradient {
            Some(g) => Paint::Linear {
                x0: g.x0,
                y0: g.y0,
                x1: g.x1,
                y1: g.y1,
                from: layer.start_color(),
                to: layer.end_color(),
            },
            None => Paint::Solid(layer.start_color()),
        }
    }

    /// The colour shown by a surface that paints only flat colour: the start.
    pub fn flat(&self) -> Color {
        match self {
            Paint::Solid(c) => *c,
            Paint::Linear { from, .. } => *from,
        }
    }

    /// The same paint with its points moved by `a`, so a gradient stays on
    /// the shape it fills when the shape moves.
    pub fn transformed(&self, a: Affine) -> Paint {
        match *self {
            Paint::Solid(c) => Paint::Solid(c),
            Paint::Linear {
                x0,
                y0,
                x1,
                y1,
                from,
                to,
            } => {
                let p0 = a * kurbo::Point::new(x0, y0);
                let p1 = a * kurbo::Point::new(x1, y1);
                Paint::Linear {
                    x0: p0.x,
                    y0: p0.y,
                    x1: p1.x,
                    y1: p1.y,
                    from,
                    to,
                }
            }
        }
    }
}

/// What a command represents. The consumer picks the colour and weight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// Filled glyph shape.
    Outline,
    /// Filled glyph shape of a placeholder glyph: greyed out.
    Placeholder,
    /// Skeleton path (stroke centre line).
    Skeleton,
    /// A draggable point on the skeleton.
    Handle,
    /// Baseline, x-height, cap height, ascender, descender, advance.
    Guide,
    /// The selected stroke or point.
    Selection,
    /// A reference outline (another font's letter) drawn faintly underneath,
    /// for tracing.
    Foreground,
    /// A letter of the context around the edited glyph, drawn lighter than
    /// the glyph so that a person sees the glyph first.
    Neighbour,
    /// One layer of a colour glyph, painted in the layer's own colour rather
    /// than in a colour the surface chooses. The colour is the font's, so
    /// every surface paints the same one; a surface without colour support
    /// still paints the shape.
    Layer(Paint),
}

impl Role {
    /// The role after its command moves by `a`: only a gradient has
    /// positions.
    fn transformed(&self, a: Affine) -> Role {
        match self {
            Role::Layer(paint) => Role::Layer(paint.transformed(a)),
            other => *other,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCmd {
    Fill {
        path: BezPath,
        role: Role,
    },
    Stroke {
        path: BezPath,
        role: Role,
        width: f64,
    },
    /// A small marker at a point; `width` is its diameter in font units.
    Handle {
        x: f64,
        y: f64,
        role: Role,
        width: f64,
    },
}

impl DrawCmd {
    /// The same command moved by `a`. Widths stay in font units.
    pub fn transformed(&self, a: Affine) -> DrawCmd {
        match self {
            DrawCmd::Fill { path, role } => DrawCmd::Fill {
                path: a * path.clone(),
                role: role.transformed(a),
            },
            DrawCmd::Stroke { path, role, width } => DrawCmd::Stroke {
                path: a * path.clone(),
                role: role.transformed(a),
                width: *width,
            },
            DrawCmd::Handle { x, y, role, width } => {
                let p = a * kurbo::Point::new(*x, *y);
                DrawCmd::Handle {
                    x: p.x,
                    y: p.y,
                    role: *role,
                    width: *width,
                }
            }
        }
    }
}

/// A draw list plus the box it should be framed in (font units).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub commands: Vec<DrawCmd>,
    /// Bounds to frame: usually 0..advance by descender..ascender.
    pub frame: Rect,
    /// The guide lines by name, so a person reads "x-height" next to the
    /// line instead of guessing which line it is. Empty without guides.
    pub labels: Vec<GuideLabel>,
    /// The units per em of the text drawn. From it the rasterizer knows the
    /// size in pixels per em at which it draws the text. That size sets how
    /// much a platform's text engine would darken the text. 0 for a scene
    /// that is not text, which is filled with its plain coverage.
    pub em: f64,
}

/// A named horizontal guide: the region boundary a type designer talks about.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideLabel {
    /// The designer's word for it: `baseline`, `x-height`, `cap height`,
    /// `ascender`, `descender`.
    pub name: &'static str,
    /// Its height in font units.
    pub y: f64,
}

/// The five guides that every glyph is drawn against, named as the CLI's
/// `font info` reports them.
pub fn guide_labels(metrics: &Metrics) -> Vec<GuideLabel> {
    vec![
        GuideLabel {
            name: "ascender",
            y: metrics.ascender,
        },
        GuideLabel {
            name: "cap height",
            y: metrics.cap_height,
        },
        GuideLabel {
            name: "x-height",
            y: metrics.x_height,
        },
        GuideLabel {
            name: "baseline",
            y: 0.0,
        },
        GuideLabel {
            name: "descender",
            y: metrics.descender,
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneOptions {
    pub outline: bool,
    pub skeleton: bool,
    pub guides: bool,
    pub handles: bool,
}

impl Default for SceneOptions {
    fn default() -> Self {
        SceneOptions {
            outline: true,
            skeleton: false,
            guides: false,
            handles: false,
        }
    }
}

impl SceneOptions {
    /// Just the shape, as an overview cell or a specimen shows it.
    pub const SHAPE: SceneOptions = SceneOptions {
        outline: true,
        skeleton: false,
        guides: false,
        handles: false,
    };
    /// Everything the editor shows.
    pub const EDITOR: SceneOptions = SceneOptions {
        outline: true,
        skeleton: true,
        guides: true,
        handles: true,
    };
}

/// Build the scene for one glyph from its stored outline and strokes.
pub fn glyph_scene(font: &Font, glyph: &Glyph, opts: &SceneOptions) -> Result<Scene> {
    let m = &font.metrics;
    let mut commands = Vec::new();
    let labels = if opts.guides {
        guide_labels(m)
    } else {
        Vec::new()
    };
    if opts.guides {
        for y in [0.0, m.x_height, m.cap_height, m.ascender, m.descender] {
            let mut p = BezPath::new();
            p.move_to((0.0, y));
            p.line_to((glyph.advance, y));
            commands.push(DrawCmd::Stroke {
                path: p,
                role: Role::Guide,
                width: 2.0,
            });
        }
        for x in [0.0, glyph.advance] {
            let mut p = BezPath::new();
            p.move_to((x, m.descender));
            p.line_to((x, m.ascender));
            commands.push(DrawCmd::Stroke {
                path: p,
                role: Role::Guide,
                width: 2.0,
            });
        }
    }
    if opts.outline {
        // A colour glyph is painted by its layers, in the order that they are
        // stored, which is the order in which a COLR reader paints them. Its
        // own outline is the monochrome fallback that a reader without COLR
        // shows. So it is not drawn under the layers: ink that shows from
        // under a coloured letter is not part of the letter.
        if glyph.layers.is_empty() {
            let role = if glyph.status == GlyphStatus::Placeholder {
                Role::Placeholder
            } else {
                Role::Outline
            };
            let mut all = BezPath::new();
            for c in &glyph.outline {
                all.extend(c.path.to_bezpath()?);
            }
            if !all.elements().is_empty() {
                commands.push(DrawCmd::Fill { path: all, role });
            }
        } else {
            for layer in &glyph.layers {
                let mut all = BezPath::new();
                for c in &layer.outline {
                    all.extend(c.path.to_bezpath()?);
                }
                if !all.elements().is_empty() {
                    commands.push(DrawCmd::Fill {
                        path: all,
                        role: Role::Layer(Paint::of_layer(layer)),
                    });
                }
            }
        }
    }
    if opts.skeleton {
        let slant = m.slant_of(glyph);
        for s in &glyph.strokes {
            let path = slant * s.skeleton.to_bezpath()?;
            if opts.handles {
                for el in path.elements() {
                    if let Some(p) = el.end_point() {
                        commands.push(DrawCmd::Handle {
                            x: p.x,
                            y: p.y,
                            role: Role::Handle,
                            width: 14.0,
                        });
                    }
                }
            }
            commands.push(DrawCmd::Stroke {
                path,
                role: Role::Skeleton,
                width: 3.0,
            });
        }
    }
    let frame = Rect::new(0.0, m.descender, glyph.advance.max(1.0), m.ascender);
    Ok(Scene {
        commands,
        frame,
        labels,
        em: f64::from(m.upm.max(1)),
    })
}

/// Build the scene for a laid-out line: every glyph's scene shifted to its
/// position, guides spanning the whole line, and an empty box where the font
/// has no glyph for a character.
pub fn text_scene(font: &Font, layout: &Layout, opts: &SceneOptions) -> Result<Scene> {
    let m = &font.metrics;
    let width = layout.width.max(1.0);
    let mut commands = Vec::new();
    if opts.guides {
        for y in [0.0, m.x_height, m.cap_height, m.ascender, m.descender] {
            let mut p = BezPath::new();
            p.move_to((0.0, y));
            p.line_to((width, y));
            commands.push(DrawCmd::Stroke {
                path: p,
                role: Role::Guide,
                width: 2.0,
            });
        }
    }
    let per_glyph = SceneOptions {
        guides: false,
        ..*opts
    };
    for placed in &layout.glyphs {
        let shift = Affine::translate((placed.x, placed.y));
        match placed.glyph.as_deref().and_then(|n| font.glyphs.get(n)) {
            Some(glyph) => {
                let scene = glyph_scene(font, glyph, &per_glyph)?;
                commands.extend(scene.commands.iter().map(|c| c.transformed(shift)));
            }
            None if opts.outline => {
                // No glyph for this character: an empty box fills its place.
                let inset = placed.advance * 0.1;
                let r = Rect::new(inset, 0.0, placed.advance - inset, m.cap_height);
                commands.push(DrawCmd::Stroke {
                    path: shift * r.to_path(0.1),
                    role: Role::Placeholder,
                    width: 20.0,
                });
            }
            None => {}
        }
    }
    let frame = Rect::new(0.0, m.descender, width, m.ascender);
    Ok(Scene {
        commands,
        frame,
        labels: Vec::new(),
        em: f64::from(m.upm.max(1)),
    })
}

/// SHA-256 of a laid-out line as drawn: the text, then each glyph's name,
/// position and outline hash. With it a canvas can prove that it shows the
/// line that the CLI laid out, without either side comparing pixels.
pub fn layout_sha(font: &Font, layout: &Layout) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(layout.text.as_bytes());
    h.update(
        b"
",
    );
    for placed in &layout.glyphs {
        match placed.glyph.as_deref().and_then(|n| font.glyphs.get(n)) {
            Some(glyph) => {
                h.update(glyph.name.as_bytes());
                h.update(b"	");
                h.update(format!("{:.3}	{:.3}", placed.x, placed.y).as_bytes());
                h.update(b"	");
                h.update(outline_sha(glyph).as_bytes());
            }
            None => h.update(format!("-	{:.3}	{:.3}	-", placed.x, placed.y).as_bytes()),
        }
        h.update(
            b"
",
        );
    }
    hex::encode(&h.finalize()[..8])
}

/// SHA-256 of the glyph as drawn, so a canvas can prove that it shows the
/// same picture that the CLI rendered. Stable across platforms: it hashes the SVG
/// text of the outline, then each colour layer in painting order with its
/// paint, so a change of colour alone changes the value. A glyph without
/// layers hashes exactly as it did before layers existed.
pub fn outline_sha(glyph: &Glyph) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for c in &glyph.outline {
        h.update(c.path.as_str().as_bytes());
        h.update(b"\n");
    }
    for layer in &glyph.layers {
        h.update(b"layer\t");
        h.update(layer.color.to_hex().as_bytes());
        if let Some(g) = &layer.gradient {
            h.update(
                format!(
                    "\tgradient {:.3} {:.3} {:.3} {:.3} {}",
                    g.x0,
                    g.y0,
                    g.x1,
                    g.y1,
                    g.color.to_hex()
                )
                .as_bytes(),
            );
        }
        if layer.alpha != 1.0 {
            h.update(format!("\talpha {:.4}", layer.alpha).as_bytes());
        }
        h.update(b"\n");
        for c in &layer.outline {
            h.update(c.path.as_str().as_bytes());
            h.update(b"\n");
        }
    }
    hex::encode(&h.finalize()[..8])
}

/// The reference outline stored on the glyph, as faint foreground strokes
/// under the glyph's own drawing. The SVG is what `font foreground` writes:
/// `<path>` elements in y-down font units, with the source `upm` in the
/// root's `data-upm`. Flips y and rescales to this font's upm so the
/// baseline and left sidebearing line up with the glyph's. Best-effort: a
/// missing or unreadable file draws nothing rather than failing the editor.
pub fn reference_scene(font: &Font, glyph: &Glyph) -> Scene {
    let m = &font.metrics;
    let frame = Rect::new(0.0, m.descender, glyph.advance.max(1.0), m.ascender);
    let Some(file) = glyph.foreground.as_deref() else {
        return Scene {
            commands: Vec::new(),
            frame,
            labels: Vec::new(),
            em: f64::from(m.upm.max(1)),
        };
    };
    let Ok(svg) = std::fs::read_to_string(file) else {
        return Scene {
            commands: Vec::new(),
            frame,
            labels: Vec::new(),
            em: f64::from(m.upm.max(1)),
        };
    };
    let source_upm = svg_upm(&svg).unwrap_or(f64::from(m.upm));
    let flip = Affine::scale(f64::from(m.upm) / source_upm) * Affine::FLIP_Y;
    let mut commands = Vec::new();
    for d in svg_path_data(&svg) {
        if let Ok(path) = BezPath::from_svg(&d) {
            commands.push(DrawCmd::Stroke {
                path: flip * path,
                role: Role::Foreground,
                width: 3.0,
            });
        }
    }
    Scene {
        commands,
        frame,
        labels: Vec::new(),
        em: f64::from(m.upm.max(1)),
    }
}

/// The `data-upm` attribute of an SVG root, if present.
fn svg_upm(svg: &str) -> Option<f64> {
    let open = svg.find("<svg")?;
    let close = svg[open..].find('>')? + open;
    let attrs = &svg[open..close];
    let key = "data-upm=\"";
    let start = attrs.find(key)? + key.len();
    attrs[start..]
        .find('"')
        .and_then(|q| attrs[start..start + q].parse::<f64>().ok())
}

/// Every `<path d="...">` in an SVG, in document order.
fn svg_path_data(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in svg.match_indices("<path").collect::<Vec<_>>() {
        let end = svg[i..].find('>').map(|j| i + j + 1).unwrap_or(svg.len());
        let attrs = &svg[i..end];
        let key = "d=\"";
        if let Some(start) = attrs.find(key) {
            let rest = &attrs[start + key.len()..];
            if let Some(q) = rest.find('"') {
                out.push(rest[..q].to_owned());
            }
        }
    }
    out
}

/// The box to show `scene` in: its frame (the line band, descender to
/// ascender) grown to hold every command. Accents above capitals, marks over
/// tall letters and ink past the descender sit outside the band, and a
/// picture cut at the band would hide them. Measuring keeps the band itself
/// (see `rhythm_of`): only what is shown is framed to its ink.
pub fn ink_frame(scene: &Scene) -> Rect {
    match scene_bounds(scene) {
        Some(ink) => scene.frame.union(ink),
        None => scene.frame,
    }
}

/// The box in which an editing canvas frames a glyph: the line band grown to
/// hold all the ink (`ink_frame`), so an accent over a capital or a mark
/// placed above the ascender stays in view. `kept` is the box in which the
/// canvas has shown the same glyph so far. The box only grows while the
/// glyph stays open. So an edit that keeps its ink inside never moves the
/// drawing under the pointer, and an edit that takes ink outside widens the
/// view to hold it. Opening a glyph (or Zoom to Fit) passes `None` and fits
/// it afresh.
pub fn canvas_frame(scene: &Scene, kept: Option<Rect>) -> Rect {
    let fitted = ink_frame(scene);
    kept.map_or(fitted, |kept| kept.union(fitted))
}

/// Bounding box of every filled or stroked command, if any.
pub fn scene_bounds(scene: &Scene) -> Option<Rect> {
    let mut acc: Option<Rect> = None;
    for c in &scene.commands {
        let r = match c {
            DrawCmd::Fill { path, .. } | DrawCmd::Stroke { path, .. } => path.bounding_box(),
            DrawCmd::Handle { x, y, width, .. } => Rect::new(
                x - width / 2.0,
                y - width / 2.0,
                x + width / 2.0,
                y + width / 2.0,
            ),
        };
        acc = Some(acc.map_or(r, |a| a.union(r)));
    }
    acc
}

/// The context letters around an edited glyph, drawn lighter (`Role::Neighbour`),
/// each shifted to its place on the line with the edited glyph's origin at
/// zero. Where the glyph itself takes a joined form, that form is drawn
/// lighter too, under where the editor draws the glyph, so the joins on both
/// of its sides show. Only shapes: no skeleton, handles or guides.
pub fn neighbours_scene(font: &Font, neighbours: &Neighbours) -> Result<Scene> {
    let mut commands = Vec::new();
    for (placed, drawn) in neighbours.placed.iter().zip(&neighbours.drawn) {
        if placed.edited && !neighbours.joined {
            continue;
        }
        let Some(glyph) = drawn else {
            continue;
        };
        let shift = Affine::translate((placed.x, placed.y));
        let scene = glyph_scene(font, glyph, &SceneOptions::SHAPE)?;
        commands.extend(scene.commands.iter().map(|c| match c.transformed(shift) {
            DrawCmd::Fill { path, .. } => DrawCmd::Fill {
                path,
                role: Role::Neighbour,
            },
            other => other,
        }));
    }
    let m = &font.metrics;
    let advance = neighbours
        .placed
        .iter()
        .find(|p| p.edited)
        .map_or(0.0, |p| p.advance);
    let frame = Rect::new(
        -neighbours.before,
        m.descender,
        (advance + neighbours.after).max(1.0),
        m.ascender,
    );
    Ok(Scene {
        commands,
        frame,
        labels: Vec::new(),
        em: f64::from(m.upm.max(1)),
    })
}

/// The edited glyph in its context as one picture, what `glyph context
/// --out` writes: the neighbours lighter, the glyph drawn as `opts` asks on
/// top, framed from the start of the line to its end.
pub fn context_scene(
    font: &Font,
    glyph: &Glyph,
    neighbours: &Neighbours,
    opts: &SceneOptions,
) -> Result<Scene> {
    let around = neighbours_scene(font, neighbours)?;
    let own = glyph_scene(font, glyph, opts)?;
    let mut commands = around.commands;
    commands.extend(own.commands);
    let m = &font.metrics;
    let frame = Rect::new(
        -neighbours.before,
        m.descender,
        glyph.advance + neighbours.after,
        m.ascender,
    );
    Ok(Scene {
        commands,
        frame,
        labels: own.labels,
        em: f64::from(m.upm.max(1)),
    })
}
