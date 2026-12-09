//! A sheet of glyphs before and after a change, cut into pages. `font
//! redraw --sheet` writes it, so that a person sees what a redraw does to
//! each glyph without drawing pictures of their own.
//!
//! A changed glyph is drawn three times in a row: as it stood, as the change
//! leaves it, and both in one place. In the third picture the old outline is
//! filled grey and the new outline is a black line, so the two differ in
//! shape as well as in tone, and a person who does not see colour tells
//! them apart. Two changed glyphs stand side by side. After them comes a row
//! for each changed glyph that others are built on, with some of those
//! others drawn the third way. Every row has a caption above it, written
//! with the caption skeletons, so that it reads the same in every font.

use kurbo::{Affine, BezPath, Rect, Shape};
use loveletter_font::{Contour, Error, ErrorCode, Result};
use tiny_skia::Pixmap;

use crate::raster::draw_onto;
use crate::sample_page::label_lines;
use crate::scene::{DrawCmd, Role, Scene};

/// The least move, in font units, that gets a picture. A page draws 120
/// pixels to an em of 1000 units, so a smaller move is under an eighth of a
/// pixel, and a picture of it would show two outlines that look the same.
pub const SHOWN_FROM: f64 = 1.0;

/// One changed glyph: its two outlines, and the caption above them.
#[derive(Debug, Clone)]
pub struct ChangedPicture<'a> {
    pub caption: String,
    pub before: &'a [Contour],
    pub after: &'a [Contour],
}

/// One changed glyph that others are built on: some of those others, each
/// with its two outlines, and the caption above them.
#[derive(Debug, Clone)]
pub struct ReachedPictures<'a> {
    pub caption: String,
    pub glyphs: Vec<(&'a [Contour], &'a [Contour])>,
}

/// What a sheet shows.
#[derive(Debug, Clone)]
pub struct ChangeSheet<'a> {
    /// The first line of every page: the font and the change.
    pub title: String,
    /// The font's units per em.
    pub em: f64,
    pub changed: Vec<ChangedPicture<'a>>,
    pub reached: Vec<ReachedPictures<'a>>,
}

/// One page of a sheet as a PNG, and which rows of the sheet it holds.
#[derive(Debug, Clone)]
pub struct SheetPage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The changed glyphs on the page, as a range of [`ChangeSheet::changed`].
    pub changed: std::ops::Range<usize>,
    /// The rows of glyphs built on a changed one, as a range of
    /// [`ChangeSheet::reached`].
    pub reached: std::ops::Range<usize>,
}

/// Pixels to the em on a page.
const PX_PER_EM: f64 = 120.0;
/// The rows of a page. Eight rows make a page of about 1,700 pixels, which a
/// screen and a reader of pictures both show whole.
const ROWS: usize = 8;
/// The pictures across a page.
const ACROSS: usize = 6;
/// The pictures of one changed glyph: before, after, and both.
const PER_GLYPH: usize = 3;
// Sizes as fractions of the em.
const SLOT: f64 = 1.3;
const PICTURES: f64 = 1.4;
const CAPTION_ROOM: f64 = 0.32;
const CAPTION: f64 = 0.15;
const HEAD: f64 = 0.62;
const MARGIN: f64 = 0.15;

/// The pages of `sheet`, in order. A sheet with nothing to show is one page
/// that holds its title.
pub fn change_sheet_pages(sheet: &ChangeSheet<'_>) -> Result<Vec<SheetPage>> {
    let per_row = ACROSS / PER_GLYPH;
    let rows_of_changed = sheet.changed.len().div_ceil(per_row);
    let rows = rows_of_changed + sheet.reached.len();
    let pages = rows.div_ceil(ROWS).max(1);
    (0..pages)
        .map(|page| {
            let rows_here = (page * ROWS)..((page + 1) * ROWS).min(rows);
            // The last row of changed glyphs may hold fewer than a row takes.
            let glyphs =
                |rows: usize| (rows.min(rows_of_changed) * per_row).min(sheet.changed.len());
            let changed = glyphs(rows_here.start)..glyphs(rows_here.end);
            let reached = rows_here.start.saturating_sub(rows_of_changed)
                ..rows_here.end.saturating_sub(rows_of_changed);
            draw_page(sheet, page, pages, changed, reached)
        })
        .collect()
}

fn draw_page(
    sheet: &ChangeSheet<'_>,
    page: usize,
    pages: usize,
    changed: std::ops::Range<usize>,
    reached: std::ops::Range<usize>,
) -> Result<SheetPage> {
    let em = sheet.em.max(1.0);
    let per_row = ACROSS / PER_GLYPH;
    let rows = changed.len().div_ceil(per_row) + reached.len();
    let width = ACROSS as f64 * SLOT * em;
    let height = (HEAD + rows as f64 * (CAPTION_ROOM + PICTURES)) * em;
    let mut commands = Vec::new();
    // The head: what the page is, and how to read a row.
    words(
        &mut commands,
        &format!("{}. Page {} of {pages}.", sheet.title, page + 1),
        em,
        (0.0, -0.2 * em),
        width,
    );
    words(
        &mut commands,
        "Each glyph: before, after, and both (before filled grey, after as a black line).",
        em,
        (0.0, -0.45 * em),
        width,
    );
    let top_of = |row: usize| -(HEAD + row as f64 * (CAPTION_ROOM + PICTURES)) * em;
    for (i, picture) in sheet.changed[changed.clone()].iter().enumerate() {
        let (row, column) = (i / per_row, i % per_row);
        let left = (column * PER_GLYPH) as f64 * SLOT * em;
        let top = top_of(row);
        words(
            &mut commands,
            &picture.caption,
            em,
            (left, top - 0.22 * em),
            PER_GLYPH as f64 * SLOT * em - 0.1 * em,
        );
        let place = placed(picture.before, picture.after, em)?;
        let middle = |slot: usize| {
            Affine::translate((
                left + (slot as f64 + 0.5) * SLOT * em,
                top - (CAPTION_ROOM + PICTURES / 2.0) * em,
            )) * place
        };
        filled(&mut commands, picture.before, middle(0), Role::Outline)?;
        filled(&mut commands, picture.after, middle(1), Role::Outline)?;
        filled(&mut commands, picture.before, middle(2), Role::Placeholder)?;
        lined(&mut commands, picture.after, middle(2), em)?;
    }
    let first = changed.len().div_ceil(per_row);
    for (i, row) in sheet.reached[reached.clone()].iter().enumerate() {
        let top = top_of(first + i);
        words(
            &mut commands,
            &row.caption,
            em,
            (0.0, top - 0.22 * em),
            width,
        );
        for (slot, (before, after)) in row.glyphs.iter().take(ACROSS).enumerate() {
            let middle = Affine::translate((
                (slot as f64 + 0.5) * SLOT * em,
                top - (CAPTION_ROOM + PICTURES / 2.0) * em,
            )) * placed(before, after, em)?;
            filled(&mut commands, before, middle, Role::Placeholder)?;
            lined(&mut commands, after, middle, em)?;
        }
    }
    let scene = Scene {
        commands,
        frame: Rect::new(0.0, -height, width, 0.0),
        labels: Vec::new(),
        em: 0.0,
    };
    let scale = PX_PER_EM / em;
    let margin = MARGIN * PX_PER_EM;
    let (px_wide, px_high) = (
        (width * scale + 2.0 * margin).ceil() as u32,
        (height * scale + 2.0 * margin).ceil() as u32,
    );
    let mut pixmap = Pixmap::new(px_wide, px_high)
        .ok_or_else(|| Error::new(ErrorCode::Internal, "cannot allocate the page of the sheet"))?;
    pixmap.fill(tiny_skia::Color::WHITE);
    draw_onto(
        &mut pixmap,
        &scene,
        scale as f32,
        (margin as f32, margin as f32),
    );
    let png = pixmap
        .encode_png()
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot encode PNG: {e}")))?;
    Ok(SheetPage {
        png,
        width: px_wide,
        height: px_high,
        changed,
        reached,
    })
}

/// The move that puts two outlines of one glyph into a slot around the
/// origin: the middle of the box of both at the origin, at the glyph's own
/// size, or smaller when the two do not fit the slot. Both outlines take the
/// same move, so the pictures of a row compare.
fn placed(before: &[Contour], after: &[Contour], em: f64) -> Result<Affine> {
    let Some(ink) = bounds(before)?
        .into_iter()
        .chain(bounds(after)?)
        .reduce(|a, b| a.union(b))
    else {
        return Ok(Affine::IDENTITY);
    };
    let room = ((SLOT - 0.15) * em, (PICTURES - 0.15) * em);
    let scale = (room.0 / ink.width().max(1.0))
        .min(room.1 / ink.height().max(1.0))
        .min(1.0);
    Ok(Affine::scale(scale) * Affine::translate((-ink.center().x, -ink.center().y)))
}

fn bounds(outline: &[Contour]) -> Result<Option<Rect>> {
    let path = whole(outline)?;
    Ok((!path.elements().is_empty()).then(|| path.bounding_box()))
}

/// Every contour of an outline as one path, as a glyph is filled.
fn whole(outline: &[Contour]) -> Result<BezPath> {
    let mut all = BezPath::new();
    for contour in outline {
        all.extend(contour.path.to_bezpath()?);
    }
    Ok(all)
}

fn filled(
    commands: &mut Vec<DrawCmd>,
    outline: &[Contour],
    place: Affine,
    role: Role,
) -> Result<()> {
    let path = whole(outline)?;
    if !path.elements().is_empty() {
        commands.push(DrawCmd::Fill {
            path: place * path,
            role,
        });
    }
    Ok(())
}

/// An outline as a black line, a pixel and a half wide.
fn lined(commands: &mut Vec<DrawCmd>, outline: &[Contour], place: Affine, em: f64) -> Result<()> {
    let path = whole(outline)?;
    if !path.elements().is_empty() {
        commands.push(DrawCmd::Stroke {
            path: place * path,
            role: Role::Outline,
            width: 1.5 * em / PX_PER_EM,
        });
    }
    Ok(())
}

/// Write `text` with the caption skeletons, its baseline starting at `at`.
/// A text wider than `room` loses its end, and three dots say so.
fn words(commands: &mut Vec<DrawCmd>, text: &str, em: f64, at: (f64, f64), room: f64) {
    let size = CAPTION * em;
    let mut shown = text.to_owned();
    let (mut lines, mut wide, pen) = label_lines(&shown, size);
    while wide > room && shown.chars().count() > 4 {
        let kept = shown.chars().count() - 4;
        shown = shown.chars().take(kept).chain("...".chars()).collect();
        (lines, wide, _) = label_lines(&shown, size);
    }
    if lines.elements().is_empty() {
        return;
    }
    // A round pen, as the sample page writes its captions: the dot of an i
    // and a full stop are strokes one unit long, which only a round end shows.
    let pen = kurbo::Stroke::new(pen)
        .with_caps(kurbo::Cap::Round)
        .with_join(kurbo::Join::Round);
    let inked = kurbo::stroke(lines, &pen, &kurbo::StrokeOpts::default(), 0.1);
    commands.push(DrawCmd::Fill {
        path: Affine::translate(at) * inked,
        role: Role::Outline,
    });
}
