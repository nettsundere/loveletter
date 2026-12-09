//! A column: text set top to bottom, with the next column to the left, as
//! Japanese and Chinese set vertical text. Each glyph advances one em down
//! the column from the top of the em box
//! ([`loveletter_font::vertical_metrics`]). It is centred on the column's
//! axis by its horizontal advance, as a text engine places it from `vmtx`.
//! A mark sits on its base as it does on a line. The font's vertical forms
//! (`vert`) replace the brackets and punctuation. The font's vertical
//! kerning (`vkrn`) moves each kerned glyph up or down toward the one above,
//! as a text engine with kerning on sets it
//! ([`loveletter_font::vertical_kerning::column_cells`]).
//! Columns end where the text has a newline. Given a length, they also end
//! wherever the next piece would run past it, by the same rules that break
//! a paragraph into lines.

use kurbo::{Affine, BezPath, Rect, Shape};
use loveletter_font::{AlternateFeature, Font, LaidOutGlyph, Layout, Result, vertical_metrics};

use crate::paragraph::break_lines_by;
use crate::scene::{DrawCmd, Role, Scene, SceneOptions, glyph_scene, layout_sha};

/// One laid-out column and where its axis is, in font units from the
/// picture's left edge. Columns run right to left, so the first column is
/// the rightmost.
#[derive(Debug, Clone)]
pub struct Column {
    pub layout: Layout,
    pub axis: f64,
}

/// The text broken into columns, with its vertical forms on. Every newline
/// ends a column, and with a length (font units) the columns wrap to it.
pub fn break_columns(
    font: &Font,
    text: &str,
    length: Option<f64>,
    features: &[AlternateFeature],
    language: Option<&str>,
) -> Vec<Layout> {
    let on: Vec<AlternateFeature> = loveletter_font::vertical_kerning::with_vert(features);
    break_lines_by(font, text, length, &on, language, &|l| {
        column_length(font, l)
    })
}

/// How far a column runs: an em for every glyph that takes room on it (a
/// mark takes none), minus the vertical kerning between them.
pub fn column_length(font: &Font, layout: &Layout) -> f64 {
    loveletter_font::vertical_kerning::column_cells(font, layout).1
}

/// Place `columns` `pitch` font units apart, with the first column's axis at
/// the right. Draw them as one scene, framed from the first glyph's top (at
/// 0) down to the end of the longest column, or `length`, and as wide as the
/// columns.
pub fn column_scene(
    font: &Font,
    columns: &[Layout],
    pitch: f64,
    length: Option<f64>,
    opts: &SceneOptions,
) -> Result<(Scene, Vec<Column>)> {
    let v = vertical_metrics(font);
    let em = v.advance;
    let n = columns.len().max(1) as f64;
    let per_glyph = SceneOptions {
        guides: false,
        ..*opts
    };
    let mut commands = Vec::new();
    let mut placed = Vec::new();
    let mut longest = length.unwrap_or(0.0);
    for (i, layout) in columns.iter().enumerate() {
        let axis = (n - 1.0 - i as f64) * pitch + pitch / 2.0;
        // Where each glyph's cell is down the column, with the kerning
        // between them included. Also the last base's cell: its top, its
        // origin on the line and its advance, which together place a mark.
        let (tops, length) = loveletter_font::vertical_kerning::column_cells(font, layout);
        let top = -length;
        let mut cell = (0.0, 0.0, 0.0);
        for (glyph, (here, _)) in layout.glyphs.iter().zip(tops) {
            let shift = if glyph.advance > 0.0 {
                cell = (here, glyph.x, glyph.advance);
                Affine::translate((axis - glyph.advance / 2.0, here - v.origin + glyph.y))
            } else {
                let (here, x, advance) = cell;
                Affine::translate((
                    axis - advance / 2.0 + (glyph.x - x),
                    here - v.origin + glyph.y,
                ))
            };
            match glyph.glyph.as_deref().and_then(|n| font.glyphs.get(n)) {
                Some(g) => {
                    let scene = glyph_scene(font, g, &per_glyph)?;
                    commands.extend(scene.commands.iter().map(|c| c.transformed(shift)));
                }
                None if opts.outline => {
                    // No glyph for this character: an empty box fills its
                    // cell.
                    let inset = glyph.advance * 0.1;
                    let r = Rect::new(
                        inset,
                        v.origin - em + inset,
                        glyph.advance - inset,
                        v.origin - inset,
                    );
                    commands.push(DrawCmd::Stroke {
                        path: shift * r.to_path(0.1),
                        role: Role::Placeholder,
                        width: 20.0,
                    });
                }
                None => {}
            }
        }
        if opts.guides {
            let mut p = BezPath::new();
            p.move_to((axis, 0.0));
            p.line_to((axis, top.min(-em)));
            commands.push(DrawCmd::Stroke {
                path: p,
                role: Role::Guide,
                width: 2.0,
            });
        }
        longest = longest.max(-top);
        placed.push(Column {
            layout: layout.clone(),
            axis,
        });
    }
    Ok((
        Scene {
            commands,
            frame: Rect::new(0.0, -longest.max(em), n * pitch, 0.0),
            labels: Vec::new(),
            em: f64::from(font.metrics.upm.max(1)),
        },
        placed,
    ))
}

/// The name of a column as drawn: its layout's [`layout_sha`], with the
/// vertical kerns between its glyphs included where it has any. So a column
/// that the font's vertical kerning moves gets a different name from the
/// same glyphs set on the em, and a changed kern changes the name. A column
/// without a kern has the same name as its layout.
pub fn column_sha(font: &Font, layout: &Layout) -> String {
    use sha2::Digest;
    let sha = layout_sha(font, layout);
    let (cells, _) = loveletter_font::vertical_kerning::column_cells(font, layout);
    if cells.iter().all(|(_, kern)| *kern == 0.0) {
        return sha;
    }
    let kerns: Vec<String> = cells.iter().map(|(_, k)| format!("{k:.3}")).collect();
    let named = format!("{sha}\nvkrn\t{}", kerns.join("\t"));
    hex::encode(&sha2::Sha256::digest(named.as_bytes())[..8])
}

/// [`layouts_sha`] for columns: one column's own [`column_sha`], or else the
/// hash of all their names in order. `render text --vertical` names a page
/// of columns this way, and so does the apps' preview for what it shows.
pub fn columns_sha(font: &Font, columns: &[Layout]) -> String {
    use sha2::Digest;
    match columns {
        [one] => column_sha(font, one),
        _ => {
            let joined: Vec<String> = columns.iter().map(|l| column_sha(font, l)).collect();
            hex::encode(&sha2::Sha256::digest(joined.join("\n").as_bytes())[..8])
        }
    }
}

/// The name of several laid-out lines or columns as drawn: one line's own
/// [`layout_sha`], or else the hash of all their names in order. `render
/// text` names a paragraph this way, and the apps' preview names a column.
pub fn layouts_sha(font: &Font, layouts: &[Layout]) -> String {
    use sha2::Digest;
    match layouts {
        [one] => layout_sha(font, one),
        _ => {
            let joined: Vec<String> = layouts.iter().map(|l| layout_sha(font, l)).collect();
            hex::encode(&sha2::Sha256::digest(joined.join("\n").as_bytes())[..8])
        }
    }
}

/// The pair `upper` over `lower` drawn as a column at `kern`, before
/// anything is written. This is the Set Kern Pair sheet's Vertical mode: the
/// two glyphs with that kern between them, top to bottom, as `kern set
/// --vertical` would write it. Returns the scene and the sha that names it.
/// The sha is [`columns_sha`] on a font tried with the kern, so the kern
/// shows in the name as it shows in the drawing. `None` when a side names no
/// glyph that a column can hold.
pub fn column_pair_scene(
    font: &Font,
    upper: &str,
    lower: &str,
    kern: f64,
) -> Option<(Scene, String)> {
    let kern = if kern.is_finite() { kern } else { 0.0 };
    let upper = loveletter_font::vertical_kerning::column_side(font, upper).ok()?;
    let lower = loveletter_font::vertical_kerning::column_side(font, lower).ok()?;
    let mut tried = font.clone();
    tried
        .vertical_kerning
        .entry(upper.clone())
        .or_default()
        .insert(lower.clone(), kern);
    let em = vertical_metrics(&tried).advance;
    let layout = column_pair_layout(&tried, &upper, &lower, em);
    let columns = std::slice::from_ref(&layout);
    let scene = column_scene(&tried, columns, em, None, &SceneOptions::SHAPE)
        .ok()?
        .0;
    Some((scene, columns_sha(&tried, columns)))
}

/// Two glyphs, by name, one over the other as one column. This is what the
/// vertical pair preview lays out, with each glyph centred on the column's
/// axis by its own advance.
fn column_pair_layout(font: &Font, upper: &str, lower: &str, em: f64) -> Layout {
    let mut glyphs = Vec::with_capacity(2);
    let mut text = String::new();
    for name in [upper, lower] {
        let ch = font
            .glyphs
            .get(name)
            .and_then(|g| g.unicodes.first().copied())
            .unwrap_or('\u{fffd}');
        let advance = font.glyphs.get(name).map_or(em, |g| g.advance);
        text.push(ch);
        glyphs.push(LaidOutGlyph {
            ch,
            glyph: Some(name.to_owned()),
            x: 0.0,
            y: 0.0,
            advance,
            kern: 0.0,
        });
    }
    Layout {
        text,
        glyphs,
        width: em,
        missing: Vec::new(),
    }
}
