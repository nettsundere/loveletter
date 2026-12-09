//! A proof against a built font. The proof's items are set in this font and
//! in a shipping one (the family's last release, say) at the same sizes. Each
//! item is ranked by how much of its ink differs, and each page that differs
//! gets a picture. This generalises the proof's "since the last proof" to
//! "against the given font". Both fonts are drawn into one grid and kept in
//! the proof folder's `against/`. Where nothing that a cell depends on has
//! changed, the cell is copied from the last comparison, as the proof copies
//! its own.
//!
//! A text engine sets the built font (`SetReference`, which
//! `loveletter-compile` provides) with its own kerning, ligatures and joins.
//! So the comparison is with what a reader of that font sees.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::time::Instant;

use loveletter_font::proof_sheet::{ProofSection, proof_sections};
use loveletter_font::{Error, ErrorCode, Font, Layout, Result, layout_text};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::proof_pages::{
    Cell, ChangedItem, DIFF, Grid, Item, LARGE_SIZE, LAST, MANIFEST, PAGES, PROOF_SIZES,
    PageManifest, ProofPage, ProofReport, ProofStyle, READING_SIZE, diff_picture, draw_page,
    file_part, grid_for, ink_px, io_error, item_hash, item_scene, lay_out, write_json, write_png,
};
use crate::raster::rasterize_at;
use crate::scene::{Scene, SceneOptions, glyph_scene, outline_sha, text_scene};

/// The share of an item's ink (the fraction of it) that may differ before
/// the item counts as changed. It is twice the change that comes from
/// converting outlines to the built font's integer, quadratic curves. That
/// change is about 1.5% on a cursive font at 48 px, measured over 3,900
/// items. The threshold is still well under a shift of a tenth of a pixel.
pub const CHANGED_SHARE: f64 = 0.03;

/// Raise this whenever a page is drawn differently, so that an older
/// comparison is drawn again rather than reused.
const VERSION: u32 = 2;
/// Where the comparison is kept, inside the proof's folder.
const AGAINST: &str = "against";
/// The suffix of the reference's page beside this font's:
/// `Regular-latin-pairs-48-against.png`.
const THEIRS: &str = "-against";
/// The caption over a picture of what differs, in pixels: two lines of
/// reading-size text.
const CAPTION_HEIGHT: u32 = 2 * READING_SIZE + 8;
const BLUE: [u32; 3] = [30, 90, 220];
const RED: [u32; 3] = [220, 40, 40];

/// The proof's items set in a built font, as a text engine sets them: the
/// font's glyphs by id with its own metrics, and each text laid out with its
/// own tables (kerning, ligatures, joins).
#[derive(Debug)]
pub struct ReferenceSetting {
    pub font: Font,
    /// One layout per requested text, in the order of the texts. For a text
    /// that the font cannot set whole, `missing` names what it lacks.
    pub layouts: Vec<Layout>,
    /// The style that the font's name table gives it (name ID 2).
    pub style_name: Option<String>,
    /// Every character that the font maps.
    pub characters: BTreeSet<char>,
}

/// Read a built font and set texts in it: `loveletter_compile::reference_setting`.
pub type SetReference = fn(&Path, &[String]) -> Result<ReferenceSetting>;

/// What a proof against a built font adds to its report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Against {
    /// The built font that this font is compared with.
    pub path: String,
    /// The style of the family set beside it.
    pub style: String,
    /// The captions: this font's family and style, the built font's file name.
    pub labels: [String; 2],
    /// Items set in both fonts and compared.
    pub items: usize,
    /// Items whose ink differs by more than `floor`, before `top` cut the
    /// list.
    pub changed_count: usize,
    pub unchanged: usize,
    /// The share of its ink by which an item must differ to count as changed
    /// ([`CHANGED_SHARE`]), and the largest share among the items that did
    /// not. That largest share shows the effect of rounding to the built
    /// font's units.
    pub floor: f64,
    pub largest_unchanged: f64,
    /// How many of the ranked items the report keeps, when it was asked to cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<usize>,
    /// Items that the built font cannot set, because it lacks a character.
    pub missing: Vec<MissingItem>,
    /// Characters that the built font maps and this font does not draw.
    pub reference_only: Vec<char>,
}

/// An item of the proof that the built font has no glyphs for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MissingItem {
    pub section: String,
    pub text: String,
    pub characters: Vec<char>,
}

/// What the comparison keeps so that it can copy unchanged cells next time:
/// for each page, this font's manifest and the built font's.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AgainstManifest {
    version: u32,
    pages: BTreeMap<String, AgainstPageManifest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AgainstPageManifest {
    ours: PageManifest,
    theirs: PageManifest,
    /// Each item's share, so that a page kept whole keeps its ranking too.
    shares: Vec<f64>,
}

/// One page at one size, drawn or kept: its pictures when drawn now, else
/// on disk at `paths`.
struct Drawn {
    size: u32,
    grid: Grid,
    pages: Option<(Pixmap, Pixmap)>,
    paths: (std::path::PathBuf, std::path::PathBuf),
    shares: Vec<f64>,
}

/// Whether a page's manifest shows that it was drawn from the same items at
/// the same places in the same grid.
fn same_page(old: &PageManifest, now: &PageManifest) -> bool {
    old.size == now.size
        && old.grid == now.grid
        && old.hashes == now.hashes
        && old.texts == now.texts
        && old.places == now.places
}

fn read_png(path: &Path) -> Result<Pixmap> {
    let bytes = std::fs::read(path).map_err(|e| io_error(path, &e))?;
    Pixmap::decode_png(&bytes).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("cannot read the proof page {}: {e}", path.display()),
        )
        .with_hint("Delete the font's .loveletter/proof/against folder and proof again.")
    })
}

/// The style of `styles` named `name` (any case), else the first. A built
/// font that names its style is compared with this style.
pub fn style_named<'a>(
    styles: &'a [ProofStyle<'a>],
    name: Option<&str>,
) -> Option<&'a ProofStyle<'a>> {
    name.and_then(|n| styles.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
        .or_else(|| styles.first())
}

/// The last comparison's report, when there is one.
pub fn last_proof_against(folder: &Path) -> Result<Option<ProofReport>> {
    crate::proof_pages::last_proof(&folder.join(AGAINST))
}

/// Proof `style` against the built font at `path`, set by `set`, into the
/// proof folder's `against/`. Every item of the proof is set in both fonts
/// at both sizes. The items are ranked by the share of their ink that
/// differs at the large size. Each page that differs gets a picture. `top`
/// keeps that many of the ranked items.
pub fn run_proof_against(
    style: &ProofStyle<'_>,
    path: &Path,
    set: SetReference,
    folder: &Path,
    top: Option<usize>,
) -> Result<ProofReport> {
    let started = Instant::now();
    let font = style.font;
    let sections = proof_sections(font);
    let texts: Vec<String> = sections.iter().flat_map(|s| s.items().cloned()).collect();
    if texts.is_empty() {
        return Err(Error::new(ErrorCode::Validation, "the font has no characters to proof")
            .with_hint("Add a script with `font add-template`, or glyphs with code points, then proof again."));
    }
    let reference = set(path, &texts)?;
    if reference.layouts.len() != texts.len() {
        return Err(Error::new(
            ErrorCode::Internal,
            "the built font set a different number of items than asked",
        ));
    }
    let theirs_by_text: HashMap<&str, &Layout> = texts
        .iter()
        .map(String::as_str)
        .zip(reference.layouts.iter())
        .collect();

    let folder = folder.join(AGAINST);
    let pages_dir = folder.join(PAGES);
    let diff_dir = folder.join(DIFF);
    std::fs::create_dir_all(&pages_dir).map_err(|e| io_error(&pages_dir, &e))?;
    let old: AgainstManifest = std::fs::read(folder.join(MANIFEST))
        .ok()
        .and_then(|b| serde_json::from_slice::<AgainstManifest>(&b).ok())
        .filter(|m| m.version == VERSION)
        .unwrap_or_default();
    let mut manifest = AgainstManifest {
        version: VERSION,
        pages: BTreeMap::new(),
    };

    let file_name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let labels = [
        format!("{} {}", font.info.family, font.info.style_name),
        file_name,
    ];
    let mut report = ProofReport {
        folder: folder.display().to_string(),
        first: false,
        pages: Vec::new(),
        changed: Vec::new(),
        removed: Vec::new(),
        glyphs_changed: Vec::new(),
        diffs: Vec::new(),
        cells_drawn: 0,
        cells_reused: 0,
        pages_reused: 0,
        millis: 0,
        against: None,
    };

    // Each glyph's hash once per font: its outline and advance.
    let hashes = |f: &Font| -> BTreeMap<String, String> {
        f.glyphs
            .par_iter()
            .map(|(name, g)| (name.clone(), format!("{}:{:.3}", outline_sha(g), g.advance)))
            .collect()
    };
    let lines = |f: &Font| {
        let m = &f.metrics;
        format!("{VERSION} {} {:.3} {:.3}", m.upm, m.ascender, m.descender)
    };
    let (ours_hashes, theirs_hashes) = (hashes(font), hashes(&reference.font));
    let (ours_lines, theirs_lines) = (lines(font), lines(&reference.font));
    let mut ours_scenes: HashMap<String, Scene> = HashMap::new();
    let mut theirs_scenes: HashMap<String, Scene> = HashMap::new();
    let mut missing: Vec<MissingItem> = Vec::new();
    let mut diffs: Vec<(String, Pixmap)> = Vec::new();
    let mut compared = 0usize;
    let mut largest_unchanged = 0.0_f64;

    for section in &sections {
        let name = section.name();
        let ours = lay_out(font, section, &ours_hashes, &ours_lines);
        let theirs = lay_out_from(section, &theirs_by_text, &theirs_hashes, &theirs_lines);
        // Items the built font cannot set are drawn in this font alone and
        // left out of the comparison.
        let unset: Vec<bool> = theirs
            .iter()
            .map(|i| {
                !i.layout.missing.is_empty() || i.layout.glyphs.iter().any(|g| g.glyph.is_none())
            })
            .collect();
        for (item, _) in theirs.iter().zip(&unset).filter(|(_, u)| **u) {
            missing.push(MissingItem {
                section: name.clone(),
                text: item.text.clone(),
                characters: item.layout.missing.clone(),
            });
        }
        compared += unset.iter().filter(|u| !**u).count();
        add_scenes(font, &ours, &mut ours_scenes);
        add_scenes(&reference.font, &theirs, &mut theirs_scenes);
        let ours_pictures: Vec<Scene> = ours
            .iter()
            .map(|i| item_scene(&ours_scenes, &i.layout))
            .collect();
        let theirs_pictures: Vec<Scene> = theirs
            .iter()
            .map(|i| item_scene(&theirs_scenes, &i.layout))
            .collect();

        // Both sizes come first: the ranking uses the large one, and the
        // pictures of both frame the same items. When both fonts set a page
        // as they did last time, the page is kept whole, with its shares.
        // Otherwise each side is drawn, and the cells in which nothing
        // changed are copied from the last page.
        let mut drawn: Vec<Drawn> = Vec::new();
        for size in PROOF_SIZES {
            let file = page_file(style.name, &name, size);
            let ours_path = pages_dir.join(&file);
            let theirs_path = pages_dir.join(theirs_file(&file));
            let old_page = old.pages.get(&file).filter(|p| p.ours.size == size);
            let ink = ink_px(font, &ours, &ours_pictures, size).union(ink_px(
                &reference.font,
                &theirs,
                &theirs_pictures,
                size,
            ));
            let grid = grid_for(ink, &ours, size);
            let ours_manifest = page_manifest(&name, size, grid, &ours);
            let theirs_manifest = page_manifest(&name, size, grid, &theirs);
            let whole = old_page.filter(|p| {
                same_page(&p.ours, &ours_manifest)
                    && same_page(&p.theirs, &theirs_manifest)
                    && p.shares.len() == ours.len()
                    && ours_path.exists()
                    && theirs_path.exists()
            });
            let (pages, shares) = match whole {
                Some(p) => {
                    report.pages_reused += 1;
                    report.cells_reused += 2 * ours.len();
                    (None, p.shares.clone())
                }
                None => {
                    let (ours_page, ours_drawn, _) = draw_page(
                        &ours,
                        &ours_pictures,
                        grid,
                        size,
                        font,
                        old_page.map(|p| &p.ours),
                        &ours_path,
                        &[],
                    )?;
                    let (theirs_page, theirs_drawn, _) = draw_page(
                        &theirs,
                        &theirs_pictures,
                        grid,
                        size,
                        &reference.font,
                        old_page.map(|p| &p.theirs),
                        &theirs_path,
                        &[],
                    )?;
                    write_png(&ours_page, &ours_path)?;
                    write_png(&theirs_page, &theirs_path)?;
                    report.cells_drawn += ours_drawn + theirs_drawn;
                    report.cells_reused += 2 * ours.len() - ours_drawn - theirs_drawn;
                    let shares: Vec<f64> = ours
                        .iter()
                        .zip(&unset)
                        .map(|(item, unset)| {
                            if *unset {
                                0.0
                            } else {
                                let (x, y) = grid.cell_at(item.row, item.column);
                                cell_share(
                                    &ours_page,
                                    &theirs_page,
                                    x,
                                    y,
                                    grid.cell_width,
                                    grid.cell_height,
                                )
                            }
                        })
                        .collect();
                    (Some((ours_page, theirs_page)), shares)
                }
            };
            manifest.pages.insert(
                file,
                AgainstPageManifest {
                    ours: ours_manifest,
                    theirs: theirs_manifest,
                    shares: shares.clone(),
                },
            );
            drawn.push(Drawn {
                size,
                grid,
                pages,
                paths: (ours_path, theirs_path),
                shares,
            });
        }
        let large: Vec<f64> = drawn
            .iter()
            .find(|d| d.size == LARGE_SIZE)
            .map(|d| d.shares.clone())
            .unwrap_or_default();
        for (share, unset) in large.iter().zip(&unset) {
            if !unset && *share <= CHANGED_SHARE {
                largest_unchanged = largest_unchanged.max(*share);
            }
        }
        let changed: Vec<usize> = large
            .iter()
            .enumerate()
            .filter(|(_, share)| **share > CHANGED_SHARE)
            .map(|(i, _)| i)
            .collect();
        let mut changed_items: Vec<ChangedItem> = changed
            .iter()
            .map(|&i| ChangedItem {
                style: style.name.to_owned(),
                section: name.clone(),
                text: ours[i].text.clone(),
                glyphs: ours[i]
                    .layout
                    .glyphs
                    .iter()
                    .filter_map(|g| g.glyph.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                share: Some(large[i]),
                page: None,
                cells: Vec::new(),
            })
            .collect();
        for Drawn {
            size,
            grid,
            pages,
            paths,
            ..
        } in drawn
        {
            let file = page_file(style.name, &name, size);
            let diff_path = diff_dir.join(&file);
            if !changed.is_empty() {
                // For a page kept whole, the picture is read back from disk.
                let (ours_page, theirs_page) = match pages {
                    Some(pages) => pages,
                    None => (read_png(&paths.0)?, read_png(&paths.1)?),
                };
                let picture = diff_picture(&ours_page, Some(&theirs_page), &ours, &changed, grid);
                let captioned = with_caption(font, &labels, &picture)?;
                diffs.push((file.clone(), captioned));
                for (ci, &i) in changed.iter().enumerate() {
                    let (x, y) = grid.cell_at(ours[i].row, ours[i].column);
                    if size == LARGE_SIZE {
                        changed_items[ci].page = Some(diff_path.display().to_string());
                    }
                    changed_items[ci].cells.push(Cell {
                        page: diff_path.display().to_string(),
                        size,
                        x,
                        y: y + CAPTION_HEIGHT,
                        width: grid.cell_width,
                        height: grid.cell_height,
                    });
                }
            }
            report.pages.push(ProofPage {
                path: paths.0.display().to_string(),
                style: style.name.to_owned(),
                section: name.clone(),
                size,
                items: ours.len(),
                width: grid.width(),
                height: grid.height(),
            });
        }
        report.changed.extend(changed_items);
    }

    // The ranking: the item that differs most first.
    report.changed.sort_by(|a, b| {
        b.share
            .partial_cmp(&a.share)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let changed_count = report.changed.len();
    if let Some(top) = top {
        report.changed.truncate(top);
    }

    // The pictures of what differs replace the last comparison's.
    let _ = std::fs::remove_dir_all(&diff_dir);
    if !diffs.is_empty() {
        std::fs::create_dir_all(&diff_dir).map_err(|e| io_error(&diff_dir, &e))?;
    }
    let written: Vec<Result<String>> = diffs
        .par_iter()
        .map(|(name, pixmap)| {
            let path = diff_dir.join(name);
            write_png(pixmap, &path)?;
            Ok(path.display().to_string())
        })
        .collect();
    report.diffs = written.into_iter().collect::<Result<_>>()?;
    let large = format!("-{LARGE_SIZE}.png");
    report
        .diffs
        .sort_by_key(|d| (!d.ends_with(&large), d.clone()));

    let ours_chars: BTreeSet<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    report.against = Some(Against {
        path: path.display().to_string(),
        style: style.name.to_owned(),
        labels,
        items: compared,
        changed_count,
        unchanged: compared.saturating_sub(changed_count),
        floor: CHANGED_SHARE,
        largest_unchanged,
        top,
        missing,
        reference_only: reference
            .characters
            .difference(&ours_chars)
            .copied()
            .collect(),
    });
    write_json(&folder.join(MANIFEST), &manifest)?;
    report.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    write_json(&folder.join(LAST), &report)?;
    Ok(report)
}

fn page_file(style: &str, section: &str, size: u32) -> String {
    format!("{}-{section}-{size}.png", file_part(style))
}

fn theirs_file(file: &str) -> String {
    match file.strip_suffix(".png") {
        Some(stem) => format!("{stem}{THEIRS}.png"),
        None => format!("{file}{THEIRS}"),
    }
}

fn page_manifest(section: &str, size: u32, grid: Grid, items: &[Item]) -> PageManifest {
    PageManifest {
        section: section.to_owned(),
        size,
        grid,
        texts: items.iter().map(|i| i.text.clone()).collect(),
        hashes: items.iter().map(|i| i.hash.clone()).collect(),
        places: items.iter().map(|i| (i.row, i.column)).collect(),
    }
}

/// A section's items as the built font set them, at the places that this
/// font's items have.
fn lay_out_from(
    section: &ProofSection,
    layouts: &HashMap<&str, &Layout>,
    glyphs: &BTreeMap<String, String>,
    lines: &str,
) -> Vec<Item> {
    section
        .rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.iter()
                .enumerate()
                .map(move |(c, text)| (r as u32, c as u32, text))
        })
        .map(|(row, column, text)| {
            let layout = layouts.get(text.as_str()).map_or_else(
                || Layout {
                    text: text.clone(),
                    glyphs: Vec::new(),
                    width: 0.0,
                    missing: text.chars().collect(),
                },
                |l| (*l).clone(),
            );
            Item {
                text: text.clone(),
                hash: item_hash(&layout, glyphs, lines),
                layout,
                row,
                column,
            }
        })
        .collect()
}

/// Make the pictures of the glyphs that `items` use and `scenes` lacks, once.
fn add_scenes(font: &Font, items: &[Item], scenes: &mut HashMap<String, Scene>) {
    let needed: BTreeSet<&str> = items
        .iter()
        .flat_map(|i| i.layout.glyphs.iter().filter_map(|g| g.glyph.as_deref()))
        .filter(|n| !scenes.contains_key(*n))
        .collect();
    let built: Vec<(String, Scene)> = needed
        .par_iter()
        .filter_map(|n| {
            let g = font.glyphs.get(*n)?;
            glyph_scene(font, g, &SceneOptions::SHAPE)
                .ok()
                .map(|s| ((*n).to_owned(), s))
        })
        .collect();
    scenes.extend(built);
}

/// The share of a cell's ink that differs between two pages drawn into the
/// same grid: the ink that one has where the other has less, divided by the
/// ink that either has. 0 for identical cells, 1 when no ink is shared.
fn cell_share(ours: &Pixmap, theirs: &Pixmap, x: u32, y: u32, width: u32, height: u32) -> f64 {
    let darkness = |px: &[u8]| 255 - (u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])) / 3;
    let stride = ours.width() as usize;
    let (mut differ, mut ink) = (0u64, 0u64);
    for row in y..y + height {
        let from = (row as usize * stride + x as usize) * 4;
        let to = from + width as usize * 4;
        let (Some(a), Some(b)) = (ours.data().get(from..to), theirs.data().get(from..to)) else {
            continue;
        };
        for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            let (da, db) = (darkness(pa), darkness(pb));
            differ += u64::from(da.abs_diff(db));
            ink += u64::from(da.max(db));
        }
    }
    if ink == 0 {
        0.0
    } else {
        differ as f64 / ink as f64
    }
}

/// The picture of what differs, under its caption. This font's name and the
/// ink that only it has are blue. The built font's file and the ink that only
/// it has are red. The captions are set in this font (a character that it
/// lacks is left out), beside a square of each colour.
fn with_caption(font: &Font, labels: &[String; 2], picture: &Pixmap) -> Result<Pixmap> {
    let width = picture.width();
    let mut out = Pixmap::new(width, picture.height() + CAPTION_HEIGHT)
        .ok_or_else(|| Error::new(ErrorCode::Internal, "cannot allocate the proof page"))?;
    out.fill(tiny_skia::Color::WHITE);
    let scale = READING_SIZE as f32 / f32::from(font.metrics.upm.max(1));
    let square = READING_SIZE / 2;
    let pad = 4u32;
    for (i, (label, colour)) in labels.iter().zip([BLUE, RED]).enumerate() {
        let top = pad + i as u32 * READING_SIZE;
        fill_square(
            &mut out,
            pad,
            top + (READING_SIZE - square) / 2,
            square,
            colour,
        );
        let text: String = label
            .chars()
            .filter(|c| *c == ' ' || font.glyphs.values().any(|g| g.unicodes.contains(c)))
            .collect();
        if text.trim().is_empty() {
            continue;
        }
        let layout = layout_text(font, &text);
        let scene = text_scene(font, &layout, &SceneOptions::SHAPE)?;
        let text_width = ((layout.width * f64::from(scale)).ceil() as u32).max(1);
        // Each label in a strip of its own line, so neither covers the other.
        let baseline = READING_SIZE as f32 * 0.85;
        let strip = rasterize_at(
            &scene,
            text_width.min(width),
            READING_SIZE + 2,
            scale,
            (0.0, baseline),
        )?;
        let tinted = tint(&strip, colour);
        out.draw_pixmap(
            (2 * pad + square) as i32,
            top as i32 - 1,
            tinted.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    out.draw_pixmap(
        0,
        CAPTION_HEIGHT as i32,
        picture.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Ok(out)
}

/// Black ink recoloured: each pixel's darkness becomes that much of `colour`.
fn tint(pixmap: &Pixmap, colour: [u32; 3]) -> Pixmap {
    let mut out = pixmap.clone();
    for px in out.data_mut().as_chunks_mut::<4>().0 {
        let dark = 255 - (u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])) / 3;
        let shade = colour.map(|c| (255 - (255 - c) * dark / 255) as u8);
        px[..3].copy_from_slice(&shade);
        px[3] = 255;
    }
    out
}

fn fill_square(pixmap: &mut Pixmap, x0: u32, y0: u32, side: u32, colour: [u32; 3]) {
    let width = pixmap.width();
    let data = pixmap.data_mut();
    for y in y0..y0 + side {
        for x in x0..x0 + side {
            let at = ((y * width + x) * 4) as usize;
            if let Some(px) = data.get_mut(at..at + 4) {
                px.copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, 255]);
            }
        }
    }
}
