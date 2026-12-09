//! A photographed sheet of writing: its paper lifted off the ink, and the
//! writing line its letters stand on.
//!
//! A photo of an old letter is not ink on white. The paper yellows unevenly,
//! a fold casts a shadow, a stain spreads, and the lamp lights one corner more
//! than the other. A single threshold over such a page either loses the ink
//! where the paper is dark or keeps the stains where it is light. Instead, the
//! paper is read off the page itself, as the lightest grey in every patch of
//! it. The page is then divided by the paper, so the ink lies on an even white
//! whatever was under it.
//!
//! A letter traced from a sheet also keeps the size at which it was written,
//! relative to its neighbours. The sheet's own x-height (the height of its
//! `a`, `o`, `н`) is read from every letter on it. So one `a` traced on its own
//! comes out at the font's x-height. A `b` beside it reaches as far above that
//! as it did on the paper, instead of every letter being stretched to the
//! same height.
//!
//! Everything here is pixels and characters: no picture format, no platform.

use crate::model::Metrics;

/// The number of patches along the longer side of a sheet. A patch must be
/// wider than a stroke, so that some paper shows in it. It must be narrower
/// than the slope of the light across the page, so that it follows that slope.
const PATCHES_ALONG: usize = 24;

/// The smallest patch, in pixels: below this a patch is all stroke on a small
/// picture.
const SMALLEST_PATCH: usize = 8;

/// A patch whose paper is darker than this fraction of the page's own paper
/// is covered by ink (a blot, a thick heading, a stroke of pale ink), not lit
/// differently. Such a patch takes its paper value from its neighbours instead.
const COVERED: f64 = 0.8;

/// Lift the ink off its paper, in place: `grey` is a sheet's luminance, one
/// byte a pixel, row by row, dark ink on light paper.
///
/// The paper under every pixel is estimated from the lightest grey of the
/// patch around it. The page is divided by that, and what is clearly paper
/// after the division is set to white. Ink keeps its own grey, so a stroke's
/// soft edge still traces smoothly. A clean black-and-white picture comes out
/// as it went in. Returns how uneven the paper was: its darkest and lightest
/// value, 0 to 255.
pub fn lift_ink(grey: &mut [u8], width: usize, height: usize) -> PaperReading {
    let plain = PaperReading {
        darkest: 255,
        lightest: 255,
    };
    if width == 0 || height == 0 || grey.len() != width * height {
        return plain;
    }
    let patch = (width.max(height) / PATCHES_ALONG).max(SMALLEST_PATCH);
    let cols = width.div_ceil(patch);
    let rows = height.div_ceil(patch);

    // The paper of each patch: the lightest of its greys, ignoring a speck of
    // noise. So one pixel of paper beside a stroke is enough to read the paper.
    let mut paper = vec![0f64; cols * rows];
    for row in 0..rows {
        for col in 0..cols {
            let mut hist = [0u32; 256];
            let mut count = 0u32;
            for y in row * patch..((row + 1) * patch).min(height) {
                for x in col * patch..((col + 1) * patch).min(width) {
                    hist[usize::from(grey[y * width + x])] += 1;
                    count += 1;
                }
            }
            paper[row * cols + col] = f64::from(percentile(&hist, count, 0.99));
        }
    }

    // A patch covered by ink is not paper: take its value from the patches
    // around it, filling in from the paper that was seen.
    let mut sorted = paper.clone();
    sorted.sort_by(f64::total_cmp);
    let page = sorted[sorted.len() / 2];
    if page <= 0.0 {
        return plain;
    }
    let mut known: Vec<bool> = paper.iter().map(|p| *p >= page * COVERED).collect();
    if !known.iter().any(|k| *k) {
        return plain;
    }
    while known.iter().any(|k| !*k) {
        let mut next = paper.clone();
        let mut next_known = known.clone();
        for row in 0..rows {
            for col in 0..cols {
                let i = row * cols + col;
                if known[i] {
                    continue;
                }
                let (sum, n) = neighbours(cols, rows, row, col)
                    .filter(|j| known[*j])
                    .fold((0.0, 0u32), |(s, n), j| (s + paper[j], n + 1));
                if n > 0 {
                    next[i] = sum / f64::from(n);
                    next_known[i] = true;
                }
            }
        }
        paper = next;
        known = next_known;
    }
    // Smooth the patches into each other, so their edges never show.
    let smooth: Vec<f64> = (0..rows * cols)
        .map(|i| {
            let (row, col) = (i / cols, i % cols);
            let (sum, n) = neighbours(cols, rows, row, col)
                .chain(std::iter::once(i))
                .fold((0.0, 0u32), |(s, n), j| (s + paper[j], n + 1));
            sum / f64::from(n)
        })
        .collect();
    let darkest = smooth.iter().copied().fold(255.0, f64::min);
    let lightest = smooth.iter().copied().fold(0.0, f64::max);

    // Divide every pixel by the paper under it, read between patch centres.
    let centre = |i: usize| (i as f64 + 0.5) * patch as f64;
    let span = |at: f64, n: usize| -> (usize, usize, f64) {
        let t = (at / patch as f64 - 0.5).max(0.0);
        let lo = (t.floor() as usize).min(n - 1);
        let hi = (lo + 1).min(n - 1);
        let f = if hi == lo {
            0.0
        } else {
            ((at - centre(lo)) / patch as f64).clamp(0.0, 1.0)
        };
        (lo, hi, f)
    };
    let mut flat = vec![0u8; grey.len()];
    for y in 0..height {
        let (r0, r1, fy) = span(y as f64 + 0.5, rows);
        for x in 0..width {
            let (c0, c1, fx) = span(x as f64 + 0.5, cols);
            let top = smooth[r0 * cols + c0] * (1.0 - fx) + smooth[r0 * cols + c1] * fx;
            let bottom = smooth[r1 * cols + c0] * (1.0 - fx) + smooth[r1 * cols + c1] * fx;
            let under = (top * (1.0 - fy) + bottom * fy).max(1.0);
            let value = f64::from(grey[y * width + x]) * 255.0 / under;
            flat[y * width + x] = value.round().clamp(0.0, 255.0) as u8;
        }
    }

    // What is clearly paper is now made white: anything above halfway from
    // the split between ink and paper to white. A stain lighter than that
    // disappears; a stroke's soft edge darker than that stays.
    let mut hist = [0u32; 256];
    for v in &flat {
        hist[usize::from(*v)] += 1;
    }
    let split = f64::from(otsu(&hist));
    let paper_from = ((split + 255.0) / 2.0).round() as u8;
    for (out, v) in grey.iter_mut().zip(flat) {
        *out = if v >= paper_from { 255 } else { v };
    }
    PaperReading {
        darkest: darkest.round().clamp(0.0, 255.0) as u8,
        lightest: lightest.round().clamp(0.0, 255.0) as u8,
    }
}

/// Lift the ink off a colour sheet: `rgb` is three bytes a pixel, row by
/// row. What comes back is the ink as grey, one byte a pixel, on white.
///
/// A stain on old paper is yellow or brown and the ink on it is not. So the
/// sheet is read by its brightest channel. There a stain is as light as the
/// paper, and black, grey, brown-black or blue-black ink stays dark. A sheet
/// written in a bright ink (red) would vanish that way, so it is read by its
/// luminance instead. The sheet itself settles the choice: the function uses
/// whichever reading keeps the ink.
pub fn lift_ink_rgb(rgb: &[u8], width: usize, height: usize) -> (Vec<u8>, PaperReading) {
    let pixels = rgb.as_chunks::<3>().0.iter();
    let mut luma: Vec<u8> = pixels
        .clone()
        .map(|p| {
            (0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]))
                .round()
                .clamp(0.0, 255.0) as u8
        })
        .collect();
    let mut brightest: Vec<u8> = pixels.map(|p| p[0].max(p[1]).max(p[2])).collect();
    let by_luma = lift_ink(&mut luma, width, height);
    let by_brightest = lift_ink(&mut brightest, width, height);
    let ink = |grey: &[u8]| grey.iter().filter(|v| **v < 160).count();
    if ink(&brightest) * 2 >= ink(&luma) {
        (brightest, by_brightest)
    } else {
        (luma, by_luma)
    }
}

/// How the paper of a sheet measured before the ink was lifted: its darkest
/// and lightest patch, 0 to 255. Values far apart mean a stained or unevenly
/// lit page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PaperReading {
    pub darkest: u8,
    pub lightest: u8,
}

/// The patches touching one, in all eight directions.
fn neighbours(cols: usize, rows: usize, row: usize, col: usize) -> impl Iterator<Item = usize> {
    (-1isize..=1)
        .flat_map(|dy| (-1isize..=1).map(move |dx| (dy, dx)))
        .filter(|(dy, dx)| *dy != 0 || *dx != 0)
        .filter_map(move |(dy, dx)| {
            let r = row as isize + dy;
            let c = col as isize + dx;
            (r >= 0 && c >= 0 && (r as usize) < rows && (c as usize) < cols)
                .then(|| r as usize * cols + c as usize)
        })
}

/// The grey below which `share` of a histogram's pixels lie.
fn percentile(hist: &[u32; 256], count: u32, share: f64) -> u8 {
    let wanted = (f64::from(count) * share).ceil() as u32;
    let mut seen = 0;
    for (grey, n) in hist.iter().enumerate() {
        seen += n;
        if seen >= wanted.max(1) {
            return grey as u8;
        }
    }
    255
}

/// Otsu's split of a histogram: the last grey of the dark class.
fn otsu(hist: &[u32; 256]) -> u8 {
    let total: f64 = hist.iter().map(|n| f64::from(*n)).sum();
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, n)| i as f64 * f64::from(*n))
        .sum();
    let (mut sum_b, mut w_b) = (0.0, 0.0);
    let (mut best, mut best_var) = (128u8, -1.0);
    for (t, n) in hist.iter().enumerate() {
        w_b += f64::from(*n);
        if w_b == 0.0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0.0 {
            break;
        }
        sum_b += t as f64 * f64::from(*n);
        let m_b = sum_b / w_b;
        let m_f = (sum - sum_b) / w_f;
        let var = w_b * w_f * (m_b - m_f) * (m_b - m_f);
        if var > best_var {
            best_var = var;
            best = t as u8;
        }
    }
    best
}

/// How far a letter's ink reaches, measured against the lines of a hand.
/// This decides which of its edges give information about the writing line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// From the baseline to the x-height and no further: `a`, `o`, `н`.
    XHeight,
    /// From the baseline to the cap height: a capital without a tail.
    Cap,
    /// Below the baseline: `p`, `g`, `у`, `д`, `Щ`.
    Descends,
    /// Anything else: an ascender, a figure, a mark, a letter with a dot.
    Other,
}

impl Reach {
    /// How far `ch` reaches in most hands, Latin and Cyrillic.
    pub fn of(ch: char) -> Reach {
        if "gjpqyçşţęąğрудфцщҙҫ".contains(ch) || "QДЦЩ".contains(ch) {
            Reach::Descends
        } else if "acemnorsuvwxzавгежзиклмнопстхчшъыьэюяѵ".contains(ch) {
            Reach::XHeight
        } else if ch.is_uppercase() && ch.is_alphabetic() {
            Reach::Cap
        } else {
            Reach::Other
        }
    }
}

/// One letter as it lies on a sheet: what it is, if known, and where its ink
/// begins and ends, in pixels, y down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WrittenLetter {
    pub ch: Option<char>,
    pub top: f64,
    pub bottom: f64,
}

impl WrittenLetter {
    fn height(&self) -> f64 {
        self.bottom - self.top + 1.0
    }

    fn reach(&self) -> Reach {
        self.ch.map_or(Reach::Other, Reach::of)
    }
}

/// The writing line of a whole sheet, in its own pixels: how tall its small
/// letters and its capitals were written. Each is the median height of the
/// letters of that kind on the sheet, so one letter written large does not
/// decide it.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct WritingLine {
    /// The height of the sheet's x-height letters, if it has any.
    pub x_height: Option<f64>,
    /// The height of its capitals, if it has any.
    pub cap_height: Option<f64>,
}

impl WritingLine {
    /// Read the writing line from every letter on a sheet whose character
    /// is known.
    pub fn read(letters: &[WrittenLetter]) -> WritingLine {
        let middle = |reach: Reach| {
            let mut heights: Vec<f64> = letters
                .iter()
                .filter(|l| l.reach() == reach && l.height() > 0.0)
                .map(WrittenLetter::height)
                .collect();
            heights.sort_by(f64::total_cmp);
            heights.get(heights.len() / 2).copied()
        };
        WritingLine {
            x_height: middle(Reach::XHeight),
            cap_height: middle(Reach::Cap),
        }
    }

    /// Font units per pixel, so that the sheet's x-height matches the font's
    /// (or, on a sheet of capitals, its cap height matches the font's). `None`
    /// when the sheet has no named letter of either kind.
    pub fn units_per_pixel(&self, metrics: &Metrics) -> Option<f64> {
        let x = self
            .x_height
            .filter(|_| metrics.x_height > 0.0)
            .map(|px| metrics.x_height / px);
        let cap = self
            .cap_height
            .filter(|_| metrics.cap_height > 0.0)
            .map(|px| metrics.cap_height / px);
        x.or(cap).filter(|s| s.is_finite() && *s > 0.0)
    }
}

/// The baseline of each letter of a sheet, in pixels, y down. The letters
/// are grouped into the rows on which they were written. A row's baseline is
/// where its letters that do not descend end. A `p` on its own stands on the
/// line of its bowl, an x-height below its top.
pub fn baselines(letters: &[WrittenLetter], line: &WritingLine) -> Vec<f64> {
    let mut order: Vec<usize> = (0..letters.len()).collect();
    order.sort_by(|a, b| {
        let mid = |l: &WrittenLetter| (l.top + l.bottom) / 2.0;
        mid(&letters[*a]).total_cmp(&mid(&letters[*b]))
    });
    // Rows: each holds its letters and the band that their bodies share.
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in order {
        let letter = letters[i];
        let joins = rows.iter_mut().find(|row| {
            let (top, bottom) = band(letters, row);
            let overlap = letter.bottom.min(bottom) - letter.top.max(top);
            overlap >= 0.5 * letter.height().min(bottom - top + 1.0)
        });
        match joins {
            Some(row) => row.push(i),
            None => rows.push(vec![i]),
        }
    }
    let mut out = vec![0.0; letters.len()];
    for row in &rows {
        let standing: Vec<f64> = row
            .iter()
            .filter(|i| letters[**i].reach() != Reach::Descends)
            .map(|i| letters[*i].bottom)
            .collect();
        let baseline = if standing.is_empty() {
            None
        } else {
            Some(middle_of(standing))
        };
        for i in row {
            let letter = letters[*i];
            out[*i] = match (baseline, letter.reach(), line.x_height) {
                (Some(b), _, _) => b,
                // Only descenders on the row: their baseline is an x-height
                // below their tops, when the sheet gives that height.
                (None, Reach::Descends, Some(x)) if letter.ch.is_some_and(char::is_lowercase) => {
                    (letter.top + x - 1.0).min(letter.bottom)
                }
                _ => letter.bottom,
            };
        }
    }
    out
}

/// The band a row's letters share: the middle of their tops and bottoms.
fn band(letters: &[WrittenLetter], row: &[usize]) -> (f64, f64) {
    let tops = row.iter().map(|i| letters[*i].top).collect();
    let bottoms = row.iter().map(|i| letters[*i].bottom).collect();
    (middle_of(tops), middle_of(bottoms))
}

fn middle_of(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

// Why not the CLI or the UI: the CLI and the apps show only the traced glyph. The pixels of
// the flattened page, and the writing line read from the letter boxes, show on no surface.
#[cfg(test)]
mod tests {
    use super::*;

    // How evenly the paper lifts shows only in the flattened page.
    #[test]
    fn a_page_lit_from_one_side_lifts_to_even_white_and_keeps_its_ink() {
        let (w, h) = (240usize, 240usize);
        let mut grey: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                // The paper darkens from 240 to 150 across the page; a stain
                // sits in the middle; a stroke runs down the dark side.
                let paper = 240.0 - 90.0 * x as f64 / w as f64;
                let stain = if (x as f64 - 120.0).hypot(y as f64 - 60.0) < 15.0 {
                    0.8
                } else {
                    1.0
                };
                let ink = (200..206).contains(&x) && (40..200).contains(&y);
                if ink { 30 } else { (paper * stain) as u8 }
            })
            .collect();
        let read = lift_ink(&mut grey, w, h);
        assert!(read.lightest - read.darkest > 40, "{read:?}");
        // Paper on both sides and the stain are white now.
        assert_eq!(grey[100 * w + 10], 255);
        assert_eq!(grey[100 * w + 230], 255);
        assert_eq!(grey[60 * w + 120], 255);
        // The stroke stays dark.
        assert!(grey[100 * w + 202] < 100, "{}", grey[100 * w + 202]);
    }

    // Only the pixels show whether a stain goes and the ink stays; a traced
    // glyph cannot show which channel was read.
    #[test]
    fn a_yellow_stain_goes_and_dark_ink_stays() {
        let (w, h) = (200usize, 200usize);
        let mut rgb = Vec::with_capacity(w * h * 3);
        for i in 0..w * h {
            let (x, y) = ((i % w) as f64, (i / w) as f64);
            let pixel = if (60.0..66.0).contains(&x) && (40.0..160.0).contains(&y) {
                [40, 40, 45]
            } else if (x - 140.0).hypot(y - 100.0) < 40.0 {
                [200, 170, 90]
            } else {
                [235, 232, 225]
            };
            rgb.extend_from_slice(&pixel);
        }
        let (grey, _) = lift_ink_rgb(&rgb, w, h);
        assert_eq!(grey[100 * w + 140], 255, "the stain is paper");
        assert!(
            grey[100 * w + 62] < 80,
            "the ink stays: {}",
            grey[100 * w + 62]
        );
        // A sheet in red ink is read by its luminance and keeps its ink.
        let red: Vec<u8> = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| {
                if p[0] == 40 {
                    [200, 20, 20]
                } else {
                    [235, 232, 225]
                }
            })
            .collect();
        let (grey, _) = lift_ink_rgb(&red, w, h);
        assert!(
            grey[100 * w + 62] < 160,
            "red ink stays: {}",
            grey[100 * w + 62]
        );
    }

    // A solid blot bigger than a patch must not wash out, and only its pixels
    // can show that.
    #[test]
    fn a_blot_bigger_than_a_patch_stays_ink() {
        let (w, h) = (200usize, 200usize);
        let mut grey: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f64 - 100.0, (i / w) as f64 - 100.0);
                if x * x + y * y < 60.0 * 60.0 { 0 } else { 255 }
            })
            .collect();
        let before = grey.clone();
        lift_ink(&mut grey, w, h);
        assert_eq!(grey, before);
    }

    // The writing line is arithmetic over boxes that no command reports on its
    // own.
    #[test]
    fn the_writing_line_is_read_from_the_small_letters() {
        let letter = |ch: char, top: f64, bottom: f64| WrittenLetter {
            ch: Some(ch),
            top,
            bottom,
        };
        let sheet = [
            letter('a', 60.0, 99.0),
            letter('b', 20.0, 99.0),
            letter('p', 60.0, 139.0),
            letter('o', 61.0, 100.0),
            letter('T', 30.0, 99.0),
        ];
        let line = WritingLine::read(&sheet);
        assert_eq!(line.x_height, Some(40.0));
        assert_eq!(line.cap_height, Some(70.0));
        let metrics = Metrics {
            x_height: 500.0,
            cap_height: 700.0,
            ..Metrics::default()
        };
        assert_eq!(line.units_per_pixel(&metrics), Some(12.5));
        let lines = baselines(&sheet, &line);
        // Every letter stands on the row's baseline, the `p` included.
        assert!(
            lines.iter().all(|b| (99.0..=100.0).contains(b)),
            "{lines:?}"
        );
        // A `p` alone stands an x-height below its top.
        let alone = baselines(&[letter('p', 60.0, 139.0)], &line);
        assert_eq!(alone, vec![99.0]);
    }
}
