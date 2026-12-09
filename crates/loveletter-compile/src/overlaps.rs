//! A variable build keeps every stroke as its own contour, so contours overlap
//! where strokes cross. TrueType has a flag for that (`OVERLAP_SIMPLE`, on the
//! first point of a glyph). A rasteriser that sees it fills the overlap as one
//! shape, instead of anti-aliasing each contour on its own, which would leave
//! a faint seam where they cross. Every glyph of more than one contour gets
//! the flag, in the same way that variable fonts that keep their overlaps
//! ship.

use std::path::Path;

use loveletter_font::{Error, ErrorCode, Result};
use read_fonts::types::Tag;
use read_fonts::{FontRef, TableProvider};

const OVERLAP_SIMPLE: u8 = 0x40;

/// Set the overlap flag on every simple glyph of more than one contour in
/// the font at `path`, in place.
pub(crate) fn flag_overlaps(path: &Path) -> Result<()> {
    let io = |e: std::io::Error| {
        Error::new(
            ErrorCode::Io,
            format!("cannot rewrite {}: {e}", path.display()),
        )
    };
    let bytes = std::fs::read(path).map_err(io)?;
    let read = |e: read_fonts::ReadError| {
        Error::new(
            ErrorCode::Internal,
            format!("the built font does not read back: {e}"),
        )
    };
    let font = FontRef::new(&bytes).map_err(read)?;
    let glyf_tag = Tag::new(b"glyf");
    let Some(glyf) = font.table_data(glyf_tag) else {
        return Ok(());
    };
    let loca = font.loca(None).map_err(read)?;
    let mut data = glyf.as_bytes().to_vec();
    let at = |data: &[u8], i: usize| -> Option<u16> {
        Some(u16::from_be_bytes([*data.get(i)?, *data.get(i + 1)?]))
    };
    for gid in 0..loca.len() {
        let (Some(start), Some(end)) = (loca.get_raw(gid), loca.get_raw(gid + 1)) else {
            continue;
        };
        let (start, end) = (start as usize, end as usize);
        if end <= start + 10 {
            continue;
        }
        // A simple glyph: its contour count, its box, the last point of each
        // contour, its instructions, then one flag byte per point (or run).
        let Some(contours) = at(&data, start).map(|n| n as i16) else {
            continue;
        };
        if contours < 2 {
            continue;
        }
        let lengths = start + 10 + 2 * contours as usize;
        let Some(instructions) = at(&data, lengths) else {
            continue;
        };
        let first_flag = lengths + 2 + instructions as usize;
        if first_flag < end
            && let Some(flag) = data.get_mut(first_flag)
        {
            *flag |= OVERLAP_SIMPLE;
        }
    }
    let rebuilt = write_fonts::FontBuilder::new()
        .add_raw(glyf_tag, data)
        .copy_missing_tables(font)
        .build();
    std::fs::write(path, rebuilt).map_err(io)
}
