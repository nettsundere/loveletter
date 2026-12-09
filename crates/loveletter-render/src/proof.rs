//! A proof: the same text set in several fonts, one line under another at
//! the same size, each with a small caption that names its font. A designer
//! uses a proof to check a font against the one that it should look like.
//! Every surface draws this picture for `render text --against`, and `render
//! rows` stacks a row of one or more lines for each font that it names.

use kurbo::{Affine, Rect};
use loveletter_font::{AlternateFeature, Font, Layout, Result, layout_text, layout_text_in};

use crate::scene::{DrawCmd, Role, Scene, SceneOptions, text_scene};

/// One line of a proof: the font that it is set in and the caption above it.
#[derive(Debug)]
pub struct ProofLine<'a> {
    pub font: &'a Font,
    pub label: String,
    /// The line as a text engine already set it in `font` (a built reference
    /// font, shaped by its own tables), drawn as given. `None` lays the text
    /// out in `font`.
    pub layout: Option<Layout>,
}

/// The stacked picture and each line's layout, in line order, in the font's
/// own units (before scaling to the first font's em).
#[derive(Debug)]
pub struct Proof {
    pub scene: Scene,
    pub layouts: Vec<Layout>,
}

/// The caption size and the space around it, as fractions of the em.
const CAPTION_EM: f64 = 0.2;
const CAPTION_ROOM: f64 = 0.35;
const LINE_GAP: f64 = 0.15;

/// Set `text` in the font of every line and stack the lines top to bottom.
/// Each line is scaled to the em of the first font, so that the lines compare
/// at the same size. Captions are set in grey in `caption_font`, because a
/// shipping font is legible everywhere. A character that the caption font
/// lacks is left out of the caption.
pub fn proof_scene(
    lines: &[ProofLine<'_>],
    text: &str,
    caption_font: &Font,
    opts: &SceneOptions,
    features: &[AlternateFeature],
    language: Option<&str>,
) -> Result<Proof> {
    let rows: Vec<ProofRow<'_>> = lines
        .iter()
        .map(|line| ProofRow {
            font: line.font,
            label: line.label.clone(),
            lines: vec![match &line.layout {
                Some(set) => set.clone(),
                None => layout_text_in(line.font, text, features, language),
            }],
            line_height: 0.0,
        })
        .collect();
    let stacked = rows_scene(&rows, caption_font, opts)?;
    Ok(Proof {
        scene: stacked.scene,
        layouts: rows
            .into_iter()
            .filter_map(|row| row.lines.into_iter().next())
            .collect(),
    })
}

/// One row of a stack: a caption over one or more lines, each laid out in
/// the row's font.
#[derive(Debug)]
pub struct ProofRow<'a> {
    pub font: &'a Font,
    pub label: String,
    /// The lines of the row, top to bottom, in `font`'s units.
    pub lines: Vec<Layout>,
    /// Baseline to baseline within the row, in `font`'s units.
    pub line_height: f64,
}

/// The stacked rows, and where each line of each row stands, in the units of
/// the first row's em with the top of the stack at 0.
#[derive(Debug)]
pub struct StackedRows {
    pub scene: Scene,
    /// For each row, the baseline of each of its lines.
    pub baselines: Vec<Vec<f64>>,
    /// For each row, the factor that scales its font's units to the first
    /// row's em.
    pub scales: Vec<f64>,
}

/// Stack `rows` top to bottom, each under a small grey caption set in
/// `caption_font`. Every row is scaled to the em of the first row's font, so
/// that the rows compare at the same size. `proof_scene` is this stack with
/// one line per row. A character that the caption font lacks is left out of
/// the caption.
pub fn rows_scene(
    rows: &[ProofRow<'_>],
    caption_font: &Font,
    opts: &SceneOptions,
) -> Result<StackedRows> {
    let em = rows
        .first()
        .map_or(1000.0, |r| f64::from(r.font.metrics.upm.max(1)));
    let caption_opts = SceneOptions {
        outline: true,
        skeleton: false,
        guides: false,
        handles: false,
    };
    let mut commands = Vec::new();
    let mut baselines = Vec::new();
    let mut scales = Vec::new();
    let mut top = 0.0_f64;
    let mut right = 1.0_f64;
    for row in rows {
        // The caption, small and grey, sitting on its own baseline.
        let label: String = row
            .label
            .chars()
            .filter(|c| *c == ' ' || caption_font.glyphs.values().any(|g| g.unicodes.contains(c)))
            .collect();
        let caption_scale = CAPTION_EM * em / f64::from(caption_font.metrics.upm.max(1));
        let caption_baseline = top - CAPTION_ROOM * em + 0.1 * em;
        if !label.trim().is_empty() {
            let caption_layout = layout_text(caption_font, &label);
            let caption = text_scene(caption_font, &caption_layout, &caption_opts)?;
            let place = Affine::translate((0.0, caption_baseline)) * Affine::scale(caption_scale);
            commands.extend(caption.commands.iter().filter_map(|c| match c {
                DrawCmd::Fill { path, .. } => Some(DrawCmd::Fill {
                    path: place * path.clone(),
                    role: Role::Placeholder,
                }),
                _ => None,
            }));
            right = right.max(caption_layout.width * caption_scale);
        }
        // The lines themselves, scaled to the first font's em.
        let m = &row.font.metrics;
        let scale = em / f64::from(m.upm.max(1));
        let first = top - CAPTION_ROOM * em - m.ascender * scale;
        let mut placed = Vec::with_capacity(row.lines.len());
        for (i, layout) in row.lines.iter().enumerate() {
            let baseline = first - i as f64 * row.line_height * scale;
            let scene = text_scene(row.font, layout, opts)?;
            let place = Affine::translate((0.0, baseline)) * Affine::scale(scale);
            commands.extend(scene.commands.iter().map(|c| c.transformed(place)));
            right = right.max(layout.width * scale);
            placed.push(baseline);
        }
        let last = placed.last().copied().unwrap_or(first);
        top = last + m.descender * scale - LINE_GAP * em;
        baselines.push(placed);
        scales.push(scale);
    }
    Ok(StackedRows {
        scene: Scene {
            commands,
            frame: Rect::new(0.0, top + LINE_GAP * em, right, 0.0),
            labels: Vec::new(),
            em,
        },
        baselines,
        scales,
    })
}

// Why not the CLI or the UI: moves up to the CLI: `render rows` already checks that each row's
// baseline sits below the last one's and inside the picture (render_rows.rs). So this copy of that
// check can go.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_line_sits_below_the_first() {
        let font = Font::new("Proof", "Regular", loveletter_font::Metrics::default());
        let lines = [
            ProofLine {
                font: &font,
                label: "one".into(),
                layout: None,
            },
            ProofLine {
                font: &font,
                label: "two".into(),
                layout: None,
            },
        ];
        let one = proof_scene(&lines[..1], "", &font, &SceneOptions::default(), &[], None);
        let two = proof_scene(&lines, "", &font, &SceneOptions::default(), &[], None);
        let (Ok(one), Ok(two)) = (one, two) else {
            panic!("a proof of an empty line builds");
        };
        assert_eq!(two.layouts.len(), 2);
        assert!(two.scene.frame.height() > 1.9 * one.scene.frame.height());
        assert_eq!(two.scene.frame.y1, 0.0);
    }
}
