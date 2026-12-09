//! A store of the side profiles that kerning uses to compare glyphs. A profile
//! records where the outermost ink lies on every row, from each edge of the advance.
//!
//! Measuring profiles on an outline is the slow part of kerning: hundreds of rows
//! cut through every contour. A profile depends only on the outline, the advance
//! and the band of rows. So loveletter measures it once per outline. The profile
//! stays in memory for the life of the process, and in the font's `.loveletter`
//! folder between processes. An edit in a fresh command line then kerns its glyph
//! again without first measuring every other glyph. A glyph whose outline changed
//! has another key and is measured again. The file holds only the profiles of
//! the font's glyphs as they are when the file is written.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use kurbo::Shape;

use crate::Result;
use crate::measure::MonotonePieces;
use crate::model::{Font, Glyph};

/// The measured sides of one glyph.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Profile {
    /// The outline's box: `[x0, y0, x1, y1]`.
    pub bbox: [f64; 4],
    /// `first` is the first row of the band that has ink. From that row on, `edges`
    /// holds, row by row, the distance from the right edge of the advance to the
    /// outermost ink, and from the left edge to it. A row without ink holds `NaN`.
    pub first: usize,
    pub edges: Vec<[f64; 2]>,
    /// `[right, left]`: the glyph's own counter on each side, in font units.
    /// This is the median width of the internal white just inside the
    /// side's ink (a bowl's loop, an o's eye). The depth limit for a side's
    /// white grows to this width, so kerning measures the open part of a bowl
    /// deeper than the fixed limit. It is 0 for a side with no internal white.
    pub counter: [f64; 2],
}

impl Profile {
    /// `[right, left]` over the whole band of `rows` rows.
    pub fn sides(&self, rows: usize) -> [Vec<Option<f64>>; 2] {
        let mut right = vec![None; rows];
        let mut left = vec![None; rows];
        for (i, [r, l]) in self.edges.iter().enumerate() {
            let row = self.first + i;
            if row < rows && !r.is_nan() {
                right[row] = Some(*r);
                left[row] = Some(*l);
            }
        }
        [right, left]
    }
}

/// The band of rows over which a font's glyphs are measured: where it starts, how
/// many rows it has, and how far apart they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Band {
    pub bottom: f64,
    pub rows: usize,
    pub step: f64,
}

impl Band {
    pub fn y(&self, row: usize) -> f64 {
        self.bottom + self.step * (row as f64 + crate::spacing::ROW_AT)
    }
}

/// The largest number of profiles kept in memory. Past it, the memory starts over
/// (for example, a session that opens many fonts, or a benchmark over a hundred of them).
const KEPT_MOST: usize = 8192;

fn memory() -> &'static Mutex<HashMap<u64, Option<Arc<Profile>>>> {
    static MEMORY: OnceLock<Mutex<HashMap<u64, Option<Arc<Profile>>>>> = OnceLock::new();
    MEMORY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// How many profiles were measured on outlines since the process began. A session
/// compares this count to learn that there is something new to write down.
static READ: AtomicU64 = AtomicU64::new(0);

pub(crate) fn read_count() -> u64 {
    READ.load(Ordering::Relaxed)
}

/// FNV-1a gives the same hash on every machine and every build, so the next process
/// finds the profiles that an earlier process wrote.
fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= u64::from(*b);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    }
}

/// What a profile depends on: the outline, the advance and the band.
fn key(glyph: &Glyph, band: &Band) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in &glyph.outline {
        fnv(&mut h, c.path.as_str().as_bytes());
        fnv(&mut h, &[0]);
    }
    fnv(&mut h, &glyph.advance.to_bits().to_le_bytes());
    fnv(&mut h, &band.bottom.to_bits().to_le_bytes());
    fnv(&mut h, &(band.rows as u64).to_le_bytes());
    fnv(&mut h, &band.step.to_bits().to_le_bytes());
    // The height within a row at which it is measured, so that profiles measured
    // at another height are not mistaken for these.
    fnv(&mut h, &crate::spacing::ROW_AT.to_bits().to_le_bytes());
    h
}

/// A glyph's profile over `band`. It comes from memory when its outline was
/// measured before; otherwise it is measured on the outline now. `None` without an outline.
pub(crate) fn profile_of(glyph: &Glyph, band: &Band) -> Result<Option<Arc<Profile>>> {
    let key = key(glyph, band);
    if let Ok(kept) = memory().lock()
        && let Some(found) = kept.get(&key)
    {
        return Ok(found.clone());
    }
    let read = read(glyph, band)?.map(Arc::new);
    READ.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut kept) = memory().lock() {
        if kept.len() >= KEPT_MOST {
            kept.clear();
        }
        kept.insert(key, read.clone());
    }
    Ok(read)
}

fn read(glyph: &Glyph, band: &Band) -> Result<Option<Profile>> {
    let path = crate::spacing::outline(glyph)?;
    if path.elements().is_empty() {
        return Ok(None);
    }
    let b = path.bounding_box();
    // Cut the outline once for all rows, since cutting the rows is the cost of a profile.
    let pieces = MonotonePieces::across_y(&path);
    let mut first = None;
    let mut edges: Vec<[f64; 2]> = Vec::new();
    let mut gaps: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for row in 0..band.rows {
        let y = band.y(row);
        if !(b.y0..=b.y1).contains(&y) {
            continue;
        }
        let runs = pieces.ink_runs_at_y(y);
        // The glyph's own counter on each side: the internal white just
        // inside the outermost run on that side, where there is any.
        if runs.len() >= 2 {
            gaps[0].push(runs[runs.len() - 1].0 - runs[runs.len() - 2].1);
            gaps[1].push(runs[1].0 - runs[0].1);
        }
        let edge = match (runs.first(), runs.last()) {
            (Some(a), Some(z)) => [glyph.advance - z.1, a.0],
            _ => [f64::NAN, f64::NAN],
        };
        let first = *first.get_or_insert(row);
        // Rows are visited in order. Fill any gap so that the index equals the row.
        while first + edges.len() < row {
            edges.push([f64::NAN, f64::NAN]);
        }
        edges.push(edge);
    }
    let counter = gaps.map(median);
    Ok(Some(Profile {
        bbox: [b.x0, b.y0, b.x1, b.y1],
        first: first.unwrap_or(0),
        edges,
        counter,
    }))
}

/// The median of `values`; 0 for none.
fn median(values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut values = values;
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

const MAGIC: &[u8; 8] = b"LLKERNP2";

/// The file in a family's `.loveletter` folder that holds one style's
/// profiles. The styles of a family share the folder, and each style has its
/// own file. So working on one style does not discard the other's profiles.
pub fn file_name(style: &str) -> String {
    let style: String = style
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    format!("kern-profiles.{style}")
}

/// Load the profiles written for `style` in `dir` into memory. A missing,
/// short or foreign file counts as no profiles, and they are measured on the outlines
/// again.
pub fn load(dir: &Path, style: &str) {
    let Ok(bytes) = std::fs::read(dir.join(file_name(style))) else {
        return;
    };
    let Some(mut rest) = bytes.strip_prefix(MAGIC) else {
        return;
    };
    let mut take = |n: usize| -> Option<&[u8]> {
        if rest.len() < n {
            return None;
        }
        let (head, tail) = rest.split_at(n);
        rest = tail;
        Some(head)
    };
    let u64_of = |b: &[u8]| b.try_into().ok().map(u64::from_le_bytes);
    let f64_of = |b: &[u8]| b.try_into().ok().map(f64::from_le_bytes);
    let mut read = Vec::new();
    while let Some(key) = take(8).and_then(u64_of) {
        let Some(count) = take(8).and_then(u64_of) else {
            return;
        };
        // A glyph without an outline is stored as such, so it too is not
        // measured again.
        if count == u64::MAX {
            read.push((key, None));
            continue;
        }
        let Some(first) = take(8).and_then(u64_of) else {
            return;
        };
        let mut bbox = [0.0; 4];
        for slot in &mut bbox {
            let Some(v) = take(8).and_then(f64_of) else {
                return;
            };
            *slot = v;
        }
        let Ok(count) = usize::try_from(count) else {
            return;
        };
        let Some(counter_left) = take(8).and_then(f64_of) else {
            return;
        };
        let Some(counter_right) = take(8).and_then(f64_of) else {
            return;
        };
        let counter = [counter_left, counter_right];
        let Some(body) = count.checked_mul(16).and_then(&mut take) else {
            return;
        };
        let edges = body
            .as_chunks::<16>()
            .0
            .iter()
            .filter_map(|c| Some([f64_of(&c[..8])?, f64_of(&c[8..])?]))
            .collect();
        read.push((
            key,
            Some(Arc::new(Profile {
                bbox,
                first: usize::try_from(first).unwrap_or(0),
                edges,
                counter,
            })),
        ));
    }
    if let Ok(mut kept) = memory().lock() {
        if kept.len() + read.len() > KEPT_MOST {
            kept.clear();
        }
        kept.extend(read);
    }
}

/// Write the profiles of `font`'s glyphs that are in memory. This replaces
/// the style's file in `dir` in one step, so a reader sees the old file or the
/// new one, never half of one. Call it while holding the font lock.
pub(crate) fn save(dir: &Path, font: &Font, band: &Band) -> std::io::Result<()> {
    let mut out = Vec::from(MAGIC.as_slice());
    {
        let Ok(kept) = memory().lock() else {
            return Ok(());
        };
        for glyph in font.glyphs.values() {
            let key = key(glyph, band);
            let Some(profile) = kept.get(&key) else {
                continue;
            };
            out.extend_from_slice(&key.to_le_bytes());
            match profile {
                None => out.extend_from_slice(&u64::MAX.to_le_bytes()),
                Some(p) => {
                    out.extend_from_slice(&(p.edges.len() as u64).to_le_bytes());
                    out.extend_from_slice(&(p.first as u64).to_le_bytes());
                    for v in p.bbox {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                    for v in p.counter {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                    for [r, l] in &p.edges {
                        out.extend_from_slice(&r.to_le_bytes());
                        out.extend_from_slice(&l.to_le_bytes());
                    }
                }
            }
        }
    }
    let file = file_name(&font.info.style_name);
    let temporary = dir.join(format!("{file}.{}", std::process::id()));
    std::fs::write(&temporary, out)?;
    std::fs::rename(temporary, dir.join(file))
}

// Why not the CLI or the UI: no reply shows which profiles are kept and which are measured
// again; the CLI shows only the kerns, which are the same either way.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::{Contour, SvgPath};

    fn stem(advance: f64, right: f64) -> Glyph {
        let mut g = Glyph::new("stem", vec!['l'], advance);
        g.baked = true;
        g.outline = vec![Contour {
            path: SvgPath::new(format!("M 40 0 L {right} 0 L {right} 500 L 40 500 Z")),
        }];
        g
    }

    const BAND: Band = Band {
        bottom: -100.0,
        rows: 400,
        step: 2.0,
    };

    #[test]
    fn a_profile_is_the_outermost_ink_from_each_edge_row_by_row() {
        let p = profile_of(&stem(200.0, 120.0), &BAND).unwrap().unwrap();
        let [right, left] = p.sides(BAND.rows);
        // Row 60 is y = 20.5: inside the stem.
        assert_eq!(left[60], Some(40.0));
        assert_eq!(right[60], Some(80.0));
        // Below the baseline and above the stem there is no ink.
        assert_eq!(left[10], None);
        assert_eq!(left[399], None);
        assert_eq!(p.bbox, [40.0, 0.0, 120.0, 500.0]);
    }

    #[test]
    fn an_outline_read_once_is_not_read_again_and_a_changed_one_is() {
        let g = stem(210.0, 121.0);
        profile_of(&g, &BAND).unwrap();
        let after_first = read_count();
        profile_of(&g, &BAND).unwrap();
        assert_eq!(read_count(), after_first);
        let wider = stem(210.0, 131.0);
        let p = profile_of(&wider, &BAND).unwrap().unwrap();
        assert!(read_count() > after_first);
        assert_eq!(p.sides(BAND.rows)[0][60], Some(79.0));
    }

    #[test]
    fn profiles_written_down_come_back_the_same_in_another_memory() {
        let dir = tempfile::tempdir().unwrap();
        let mut font = Font::new("Kept", "Regular", crate::model::Metrics::default());
        let g = stem(222.0, 133.0);
        font.insert_glyph(g.clone());
        let read = profile_of(&g, &BAND).unwrap().unwrap();
        save(dir.path(), &font, &BAND).unwrap();
        // Forget the profile, as a new process would, and load the file.
        memory().lock().unwrap().remove(&key(&g, &BAND));
        load(dir.path(), "Regular");
        let before = read_count();
        let back = profile_of(&g, &BAND).unwrap().unwrap();
        assert_eq!(read_count(), before, "the outline was read again");
        assert_eq!(*back, *read);
        // A truncated file counts as no profiles, not as an error.
        let path = dir.path().join(file_name("Regular"));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
        memory().lock().unwrap().remove(&key(&g, &BAND));
        load(dir.path(), "Regular");
        assert!(memory().lock().unwrap().get(&key(&g, &BAND)).is_none());
    }
}
