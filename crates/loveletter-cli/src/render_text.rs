//! `render text`: text set in the font to a PNG, one line or a paragraph,
//! or a column of vertical text (`--vertical`), fitted to a picture height
//! or drawn at a text size in pixels.

use std::path::{Path, PathBuf};

use loveletter_font::{AlternateFeature, Error, ErrorCode, Font, Result};
use loveletter_render::{
    Scene, SceneOptions, break_columns, break_lines, column_length, column_scene, ink_frame,
    layout_sha, layouts_sha, natural_line_height, paragraph_scene, pixel_line_height, placement,
    rasterize_scaled, text_scene,
};
use serde_json::{Value, json};

use crate::commands::{line_rhythm, png_size, proof_against, write_png};

/// What the caller asked `render text` for, with its arguments already parsed.
pub(crate) struct TextPicture<'a> {
    pub text: &'a str,
    pub out: &'a Path,
    pub height: Option<u32>,
    pub size: Option<f64>,
    pub width: Option<f64>,
    pub line_height: Option<f64>,
    pub opts: SceneOptions,
    pub transparent: bool,
    pub measure: bool,
    pub against: Option<&'a PathBuf>,
    /// The font as it stood some changes ago, and how many: the same text
    /// set in it on a second line under this font's, each captioned.
    pub before: Option<(&'a Font, usize)>,
    pub features: &'a [AlternateFeature],
    pub language: Option<&'a str>,
    /// Set the text as a column, top to bottom, with the vertical forms on.
    /// A newline starts the next column to the left.
    pub vertical: bool,
}

/// The picture height when neither a height nor a text size is given.
const DEFAULT_HEIGHT: u32 = 256;

pub(crate) fn render_text(font: &Font, ask: &TextPicture<'_>) -> Result<Value> {
    let positive = |flag: &str, value: Option<f64>, example: &str| match value {
        Some(v) if !(v.is_finite() && v > 0.0) => Err(Error::new(
            ErrorCode::Validation,
            format!("{flag} must be a number above 0"),
        )
        .with_detail("flag", flag)
        .with_hint(format!("Pass, for example, `{flag} {example}`."))),
        _ => Ok(()),
    };
    positive("--size", ask.size, "16")?;
    positive("--width", ask.width, "320")?;
    positive("--line-height", ask.line_height, "1.5")?;
    if ask.height == Some(0) {
        return Err(Error::new(
            ErrorCode::Validation,
            "height must be greater than 0",
        ));
    }
    if ask.vertical && (ask.against.is_some() || ask.measure) {
        return Err(Error::new(
            ErrorCode::Usage,
            "--vertical sets a column, and --against and --measure read a line",
        )
        .with_hint(
            "Leave --against and --measure out to render the column, or --vertical out to set the line.",
        ));
    }
    let upm = f64::from(font.metrics.upm.max(1));
    // Pixels per font unit, when the text is drawn at a size.
    let scale = ask.size.map(|px| px / upm);
    let wrap = ask.width.zip(scale).map(|(px, s)| px / s);
    let lines = if ask.vertical {
        break_columns(font, ask.text, wrap, ask.features, ask.language)
    } else {
        break_lines(font, ask.text, wrap, ask.features, ask.language)
    };
    if ask.before.is_some() && ask.against.is_some() {
        return Err(Error::new(
            ErrorCode::Validation,
            "--before and --against each set the second line, so only one can be given",
        )
        .with_hint(
            "Pass --before for the font as it stood, or --against for a built font, not both.",
        ));
    }
    if ask.before.is_some() && (lines.len() > 1 || ask.vertical) {
        return Err(Error::new(
            ErrorCode::Validation,
            "--before sets one line beside the font as it stood",
        )
        .with_hint("Render one line, not a paragraph or a column, with --before."));
    }
    if ask.against.is_some() && lines.len() > 1 {
        return Err(Error::new(
            ErrorCode::Usage,
            "--against sets one line beside the reference, and this text makes several",
        )
        .with_detail("lines", lines.len())
        .with_hint("Render each line on its own with --against, or leave --against out to set the paragraph."));
    }
    let line_height = ask
        .line_height
        .map_or_else(|| natural_line_height(font), |em| em * upm);
    // At a size, lines are a whole number of pixels apart, as a text engine
    // sets them, so every baseline lands on a pixel row.
    let line_height = scale.map_or(line_height, |s| pixel_line_height(line_height, s));
    // A single line keeps its own frame, so it renders as it always has.
    // Several lines (or a wrapped column) stack under each other. Vertical
    // text is set in columns `line_height` apart, the first at the right.
    let mut axes: Vec<Option<f64>> = vec![None; lines.len()];
    // The second line's report, under its own key: `against` for a built
    // font, `before` for the font as it stood.
    let (scene, baselines, second) = if ask.vertical {
        let (scene, columns) = column_scene(font, &lines, line_height, wrap, &ask.opts)?;
        axes = columns.iter().map(|c| Some(c.axis)).collect();
        (scene, vec![None; lines.len()], None)
    } else {
        match (lines.as_slice(), ask.against) {
            ([_], Some(path)) => {
                let (scene, against) =
                    proof_against(font, ask.text, path, &ask.opts, ask.features, ask.language)?;
                (scene, vec![None], Some(("against", against)))
            }
            // The same line as the font stood some changes ago, under this
            // one, each captioned, as `--against` sets a built font there.
            ([_], None) if ask.before.is_some() => {
                use loveletter_render::{ProofLine, proof_scene};
                let (before, steps) = ask.before.unwrap_or((font, 0));
                let labels = [
                    "now".to_owned(),
                    format!("{steps} change{} ago", if steps == 1 { "" } else { "s" }),
                ];
                let proof_lines = [
                    ProofLine {
                        font,
                        label: labels[0].clone(),
                        layout: None,
                    },
                    ProofLine {
                        font: before,
                        label: labels[1].clone(),
                        layout: None,
                    },
                ];
                let proof = proof_scene(
                    &proof_lines,
                    ask.text,
                    font,
                    &ask.opts,
                    ask.features,
                    ask.language,
                )?;
                let widths: Vec<f64> = proof.layouts.iter().map(|l| l.width).collect();
                let before = json!({
                    "steps": steps,
                    "labels": labels,
                    "line_width": widths.get(1),
                    "line_width_now": widths.first(),
                });
                (proof.scene, vec![None], Some(("before", before)))
            }
            // A wrapped column keeps its width even when the text fits one line.
            ([line], None) if wrap.is_none() => {
                (text_scene(font, line, &ask.opts)?, vec![Some(0.0)], None)
            }
            _ => {
                let (scene, placed) = paragraph_scene(font, &lines, line_height, wrap, &ask.opts)?;
                (
                    scene,
                    placed.iter().map(|l| Some(l.baseline)).collect(),
                    None,
                )
            }
        }
    };
    // The picture, the scale that it was drawn at, and where the origin of
    // the first line (its start, on its baseline) landed, in pixels from the
    // top left corner.
    let (mut v, px_per_unit, origin) = match scale {
        Some(scale) => {
            let margin = (ask.size.unwrap_or(0.0) / 4.0).round().max(1.0) as u32;
            let framed = Scene {
                frame: ink_frame(&scene),
                ..scene.clone()
            };
            let v = write_scaled_png(&framed, ask.out, scale, margin, ask.transparent)?;
            let placed = placement(framed.frame, scale as f32, margin, (0.0, 0.0));
            (
                v,
                scale,
                (f64::from(placed.origin.0), f64::from(placed.origin.1)),
            )
        }
        None => {
            let height = ask.height.unwrap_or(DEFAULT_HEIGHT);
            let v = write_png(&scene, ask.out, height, ask.transparent)?;
            // The scale that `write_png` drew at: the inked frame fitted between
            // margins of a twentieth of the height.
            let frame = ink_frame(&scene);
            let margin = (f64::from(height) * 0.05).round();
            let scale = (f64::from(height) - 2.0 * margin) / frame.height().max(1.0);
            (
                v,
                scale,
                (margin - frame.x0 * scale, margin + frame.y1 * scale),
            )
        }
    };
    let rows: Vec<Value> = lines
        .iter()
        .zip(&baselines)
        .zip(&axes)
        .map(|((layout, baseline), axis)| {
            let mut row = json!({
                "text": layout.text,
                "width": layout.width,
                "layout_sha": layout_sha(font, layout),
                // Where the baseline falls in the picture, in pixels from
                // the top: for crops and measurements at this size.
                "baseline_px": baseline.map(|b| round2(origin.1 - b * px_per_unit)),
            });
            // For a column: where its axis falls, in pixels from the left;
            // where the top of its first cell falls, in pixels from the top;
            // and how far it runs, in font units.
            // The name of a column includes the vertical kerns that it sets,
            // and the reply says how many kerned pairs it set.
            if let Some(axis) = axis {
                row["axis_px"] = json!(round2(origin.0 + axis * px_per_unit));
                row["top_px"] = json!(round2(origin.1));
                row["length"] = json!(column_length(font, layout));
                row["layout_sha"] = json!(loveletter_render::column_sha(font, layout));
                row["vertical_pairs"] = json!(loveletter_font::vertical_kerning::column_pairs(
                    font, layout
                ));
            }
            row
        })
        .collect();
    let missing: Vec<char> = lines.iter().fold(Vec::new(), |mut all, l| {
        all.extend(
            l.missing
                .iter()
                .filter(|c| !all.contains(c))
                .collect::<Vec<_>>(),
        );
        all
    });
    let sha = if ask.vertical {
        loveletter_render::columns_sha(font, &lines)
    } else {
        layouts_sha(font, &lines)
    };
    if let Value::Object(m) = &mut v {
        if let Some((key, second)) = second {
            m.insert(key.into(), second);
        }
        m.insert("layout_sha".into(), json!(sha));
        m.insert(
            "line_width".into(),
            json!(lines.iter().map(|l| l.width).fold(0.0, f64::max)),
        );
        m.insert("missing".into(), json!(missing));
        m.insert("px_per_em".into(), json!(round2(px_per_unit * upm)));
        // Text at a size is darkened the way this platform's text engine
        // darkens it (`core_text` on macOS, `linear` elsewhere). A picture
        // fitted to a height shows the plain coverage.
        m.insert(
            "smoothing".into(),
            json!(if ask.size.is_some() {
                loveletter_render::Smoothing::PLATFORM.name()
            } else {
                loveletter_render::Smoothing::Linear.name()
            }),
        );
        m.insert("lines".into(), json!(rows));
        if ask.vertical {
            m.insert("vertical".into(), json!(true));
            let pairs: usize = lines
                .iter()
                .map(|l| loveletter_font::vertical_kerning::column_pairs(font, l))
                .sum();
            m.insert("vertical_pairs".into(), json!(pairs));
        }
        if lines.len() > 1 {
            m.insert("line_height".into(), json!(line_height));
        }
        if ask.measure {
            // The rhythm of the text as one line, at the picture's height or
            // at the line band that the size gives.
            let one_line = ask.text.replace(['\r', '\n'], " ");
            let layout =
                loveletter_font::layout_text_in(font, &one_line, ask.features, ask.language);
            let height = match ask.size {
                Some(_) => {
                    let band = (font.metrics.ascender - font.metrics.descender) * px_per_unit;
                    (band / 0.9).round().max(1.0) as u32
                }
                None => ask.height.unwrap_or(DEFAULT_HEIGHT),
            };
            m.insert("rhythm".into(), line_rhythm(font, &layout, height)?);
        }
    }
    Ok(v)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Rasterize a scene at `scale` pixels per unit to `out` and describe the
/// file, as `write_png` does for a picture height.
pub(crate) fn write_scaled_png(
    scene: &Scene,
    out: &Path,
    scale: f64,
    margin: u32,
    transparent: bool,
) -> Result<Value> {
    let pixmap = rasterize_scaled(scene, scale as f32, margin, !transparent, (0.0, 0.0))?;
    let png = pixmap
        .encode_png()
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot encode PNG: {e}")))?;
    std::fs::write(out, &png).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })?;
    let (width, height) = png_size(&png)?;
    use sha2::Digest;
    Ok(json!({
        "path": out.display().to_string(),
        "width": width,
        "height": height,
        "sha256": hex::encode(sha2::Sha256::digest(&png)),
        "commands": scene.commands.len(),
    }))
}
