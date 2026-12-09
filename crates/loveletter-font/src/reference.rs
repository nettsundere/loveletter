//! The reference layers under a glyph's drawing, and where their files live.
//! A background is a picture to trace (`glyph hint` cuts one from a sheet). A
//! foreground is an outline to compare against. `font foreground` draws one
//! from another font, and `glyph extract-strokes --keep-reference` keeps the
//! glyph's own baked outline as one. Every surface writes and finds these files
//! in the font's own folder, so the editor draws the file that the CLI made.

use std::path::{Path, PathBuf};

use kurbo::{Affine, BezPath, Rect, Shape};

use crate::model::{Contour, Font, Glyph};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// Where a font's reference files are written, so that the editor finds them
/// later, whichever process made them. The place is `references` in the font's
/// own `.loveletter` folder, beside its history. Two fonts that both hint `a`
/// keep two pictures. A restart empties the temporary folder, but it removes
/// none of these files. `font_root` is the directory that holds the
/// `.loveletter` folder (`FontStore::root`).
pub fn reference_dir(font_root: &Path) -> PathBuf {
    let dir = font_root
        .join(crate::session::HISTORY_DIR)
        .join("references");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The reference file for a glyph, named so that two glyphs never share one.
/// `Te-cy` and `te-cy` are different glyphs. But on a case-insensitive disk
/// (macOS, Windows), `Te-cy.png` and `te-cy.png` are one file, and hinting
/// the second would silently paint over the first. This uses the answer from
/// the UFO spec: every capital is followed by `_` (`T_e-cy`), and characters
/// that no file system accepts become `_`.
pub fn reference_file(font_root: &Path, glyph: &str, extension: &str) -> PathBuf {
    reference_dir(font_root).join(format!("{}.{extension}", file_stem(glyph)))
}

fn file_stem(glyph: &str) -> String {
    let mut stem = String::with_capacity(glyph.len() + 4);
    for (i, c) in glyph.chars().enumerate() {
        match c {
            '.' if i == 0 => stem.push('_'),
            '"' | '*' | '+' | '/' | ':' | '<' | '>' | '?' | '[' | '\\' | ']' | '|' => {
                stem.push('_')
            }
            c if c.is_control() => stem.push('_'),
            c if c.is_uppercase() => {
                stem.push(c);
                stem.push('_');
            }
            c => stem.push(c),
        }
    }
    stem
}

/// An outline as the SVG that the foreground layer reads: one `<path>` per
/// contour in y-down font units, with the source `upm` in the root's
/// `data-upm`. `font foreground` writes the same file, so the editor draws it
/// the same way. The reference then lines up with the glyph's baseline and
/// sidebearing.
pub fn reference_svg(upm: u16, outline: &[Contour]) -> Result<String> {
    let mut paths = Vec::with_capacity(outline.len());
    let mut bounds: Option<Rect> = None;
    for contour in outline {
        let path = BezPath::from_svg(contour.path.as_str()).map_err(|e| {
            Error::new(
                ErrorCode::Validation,
                format!("a contour is not a readable path: {e}"),
            )
        })?;
        let path = Affine::FLIP_Y * path;
        let r = path.bounding_box();
        bounds = Some(bounds.map_or(r, |b| b.union(r)));
        paths.push(path.to_svg());
    }
    let Some(bounds) = bounds else {
        return Err(
            Error::new(ErrorCode::Validation, "the outline has no ink to keep")
                .with_hint("Bake or import an outline first."),
        );
    };
    let pad = f64::from(upm) * 0.04;
    let stroke = f64::from(upm) * 0.004;
    let (x0, y0) = (bounds.x0 - pad, bounds.y0 - pad);
    let (w, h) = (bounds.width() + 2.0 * pad, bounds.height() + 2.0 * pad);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x0} {y0} {w} {h}\" width=\"{w}\" height=\"{h}\" data-upm=\"{upm}\">\n"
    );
    for d in paths {
        svg.push_str(&format!(
            "  <path d=\"{d}\" fill=\"none\" stroke=\"#111\" stroke-width=\"{stroke}\"/>\n"
        ));
    }
    svg.push_str("</svg>\n");
    Ok(svg)
}

/// Keep a glyph's outline as its foreground reference. The SVG is written to
/// the reference folder (see [`reference_file`]), and its path is returned,
/// ready for `Op::SetForeground`.
pub fn keep_reference(font: &Font, font_root: &Path, glyph: &Glyph) -> Result<PathBuf> {
    let svg = reference_svg(font.metrics.upm, &glyph.outline)?;
    let path = reference_file(font_root, &glyph.name, "svg");
    std::fs::write(&path, svg).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", path.display()),
        )
    })?;
    Ok(path)
}

/// `extract-strokes --keep-reference` as one step. The baked outline becomes
/// the glyph's foreground reference, and then strokes are recovered from it.
/// A person can then compare the original with what the pen derives again.
/// The reference file is written here. The returned op still has to run, and
/// it makes one history entry. Returns the op and the reference's path.
pub fn extract_strokes_keeping_reference(
    font: &Font,
    font_root: &Path,
    glyph: &str,
) -> Result<(Op, PathBuf)> {
    let g = font.glyph(glyph)?;
    if !g.baked {
        // The same refusal that `Op::ExtractStrokes` gives, before any file is written.
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{glyph}` is not baked; its strokes already drive it"),
        )
        .with_hint("Run `glyph bake` first if the outline is what you mean to learn from."));
    }
    let reference = keep_reference(font, font_root, g)?;
    let op = Op::Batch {
        label: Some(format!("extract strokes {glyph}")),
        ops: vec![
            Op::SetForeground {
                glyph: glyph.to_owned(),
                foreground: Some(reference.display().to_string()),
            },
            Op::ExtractStrokes {
                glyph: glyph.to_owned(),
            },
        ],
    };
    Ok((op, reference))
}

// Why not the CLI or the UI: moves up to the CLI: the CLI test
// `extract_strokes_can_keep_the_original_as_the_reference` already reads the flipped path and
// the upm in the file; the refusal of an empty outline still needs a CLI case.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::SvgPath;

    #[test]
    fn the_reference_is_the_outline_flipped_into_y_down_with_the_upm() {
        let outline = vec![Contour {
            path: SvgPath::new("M 0 0 L 100 0 L 100 700 Z"),
        }];
        let svg = reference_svg(1000, &outline).unwrap();
        assert!(svg.contains("data-upm=\"1000\""), "{svg}");
        assert!(svg.contains("<path d=\"M0,0 L100,0 L100,-700 Z\""), "{svg}");
    }

    #[test]
    fn an_empty_outline_is_refused() {
        assert!(reference_svg(1000, &[]).is_err());
    }
}
