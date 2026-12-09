//! A full proof as pages, and what moved since the last one.
//!
//! Loveletter sets every style of a family in the text that `proof_sheet`
//! chooses: every lowercase pair, every capital before every lowercase
//! letter, and punctuation between words, for each script that the font
//! covers. Each item goes into a cell of a grid. The proof is drawn at a
//! reading size and at a large size, into one PNG per style, section and size.
//!
//! The proof is kept in the font's `.loveletter/proof/` folder, never in the
//! UFO. For each cell it keeps a hash of everything that the cell depends on:
//! the text, each glyph's outline and advance, where the layout put the glyph,
//! the font's lines and the size. The next proof draws only the cells whose
//! hash moved. It copies unchanged cells from the last page, or keeps the page
//! whole. It then reports which items and glyphs changed, with a picture of
//! each changed page. In that picture, unchanged cells are faded and changed
//! ones are framed. Ink that went is drawn red, and ink that came is blue.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

use kurbo::{Affine, Rect};
use loveletter_font::proof_sheet::{ProofSection, proof_sections};
use loveletter_font::{Error, ErrorCode, Font, Layout, Result};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tiny_skia::{IntRect, Pixmap, PixmapPaint, Transform};

use crate::raster::rasterize_at;
use crate::scene::{Scene, SceneOptions, glyph_scene, outline_sha, scene_bounds};

/// The size a person reads text at, and the size they inspect a join at,
/// in pixels per em.
pub const READING_SIZE: u32 = 16;
pub const LARGE_SIZE: u32 = 48;
pub const PROOF_SIZES: [u32; 2] = [READING_SIZE, LARGE_SIZE];

/// Raised whenever loveletter draws a page differently, so that an older
/// proof is drawn again rather than reused.
const VERSION: u32 = 1;

pub(crate) const MANIFEST: &str = "manifest.json";
pub(crate) const LAST: &str = "last.json";
pub(crate) const PAGES: &str = "pages";
pub(crate) const DIFF: &str = "diff";

/// Where a font's proof is kept: `.loveletter/proof/` in the folder that
/// holds the font's history.
pub fn proof_folder(font_root: &Path) -> PathBuf {
    font_root
        .join(loveletter_font::session::HISTORY_DIR)
        .join("proof")
}

/// One style of the family to proof.
#[derive(Debug, Clone, Copy)]
pub struct ProofStyle<'a> {
    pub name: &'a str,
    pub font: &'a Font,
}

/// What a proof made: its pages, what changed since the last one, and
/// how long it took.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProofReport {
    /// The folder that the proof is kept in.
    pub folder: String,
    /// Set when there is no earlier proof to compare with. Then nothing is
    /// reported as changed.
    pub first: bool,
    pub pages: Vec<ProofPage>,
    /// The items (pairs, words, characters) that are drawn differently since
    /// the last proof, or that are new in it. Each one carries its place on
    /// every page.
    pub changed: Vec<ChangedItem>,
    /// Items that the last proof had and this one does not (a letter was
    /// removed).
    pub removed: Vec<ProofItem>,
    /// For each style, the glyphs whose outline or advance changed, or that
    /// came or went.
    pub glyphs_changed: Vec<ChangedGlyph>,
    /// One picture for each page with a change. Unchanged cells are faded and
    /// changed ones are framed. Ink that went is red, and ink that came is blue.
    pub diffs: Vec<String>,
    /// Cells drawn afresh, and cells (or whole pages) kept from the last
    /// proof because nothing that they depend on moved.
    pub cells_drawn: usize,
    pub cells_reused: usize,
    pub pages_reused: usize,
    /// How long the proof took, in milliseconds.
    pub millis: u64,
    /// Set when the proof was drawn against a built font (`font proof
    /// --against`). It names that font and what could not be compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<crate::proof_against::Against>,
}

impl ProofReport {
    /// Whether anything moved since the last proof.
    pub fn has_changes(&self) -> bool {
        !(self.changed.is_empty() && self.removed.is_empty() && self.glyphs_changed.is_empty())
    }
}

/// One page: a section of one style at one size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProofPage {
    pub path: String,
    pub style: String,
    /// `latin-pairs`, `latin-capitals`, `han-frequent`…
    pub section: String,
    pub size: u32,
    pub items: usize,
    pub width: u32,
    pub height: u32,
}

/// An item of a section, as the proof sets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProofItem {
    pub style: String,
    pub section: String,
    pub text: String,
}

/// An item that changed, the glyphs in it that changed, and its cell on
/// each page that shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangedItem {
    pub style: String,
    pub section: String,
    pub text: String,
    /// The glyphs of the item that changed. The list is empty when only
    /// their places changed, as after a kerning or spacing change.
    pub glyphs: Vec<String>,
    /// When the proof is against a built font: the fraction of the item's
    /// ink that differs at the large size. The items are ranked by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    /// The picture to open: the page at the large size, with what moved
    /// marked and this item framed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    pub cells: Vec<Cell>,
}

/// Where an item sits on a page, in pixels from its top left corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Cell {
    pub page: String,
    pub size: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangedGlyph {
    pub style: String,
    pub glyph: String,
    /// `changed`, `added` or `removed`.
    pub how: String,
}

/// What the proof keeps so that it can tell what moved: for each style, each
/// glyph's hash, and for each page, the layout of its grid and the hash of
/// every cell.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Manifest {
    version: u32,
    styles: BTreeMap<String, StyleManifest>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StyleManifest {
    glyphs: BTreeMap<String, String>,
    /// Page file name to page.
    pages: BTreeMap<String, PageManifest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PageManifest {
    pub(crate) section: String,
    pub(crate) size: u32,
    pub(crate) grid: Grid,
    pub(crate) texts: Vec<String>,
    pub(crate) hashes: Vec<String>,
    /// Each item's row and column.
    pub(crate) places: Vec<(u32, u32)>,
}

/// A page's grid: every cell the same size, every baseline at the same
/// height in its cell.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Grid {
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) cell_width: u32,
    pub(crate) cell_height: u32,
    pub(crate) margin: u32,
    /// The item's origin (its start on the baseline) in its cell, in pixels.
    pub(crate) origin_x: f32,
    pub(crate) baseline: f32,
}

impl Grid {
    pub(crate) fn width(&self) -> u32 {
        2 * self.margin + self.columns * self.cell_width
    }
    pub(crate) fn height(&self) -> u32 {
        2 * self.margin + self.rows * self.cell_height
    }
    pub(crate) fn cell_at(&self, row: u32, column: u32) -> (u32, u32) {
        (
            self.margin + column * self.cell_width,
            self.margin + row * self.cell_height,
        )
    }
}

/// An item laid out, its hash, and its place in the section's grid.
pub(crate) struct Item {
    pub(crate) text: String,
    pub(crate) layout: Layout,
    pub(crate) hash: String,
    pub(crate) row: u32,
    pub(crate) column: u32,
}

/// The last proof's report, when there is one. `font proof --last` prints
/// it, and the apps' Proof window shows it when the window opens.
pub fn last_proof(folder: &Path) -> Result<Option<ProofReport>> {
    let path = folder.join(LAST);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| {
            Error::new(
                ErrorCode::Format,
                format!("cannot read the last proof {}: {e}", path.display()),
            )
            .with_hint("Run `font proof` again: it draws a new proof.")
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(&path, &e)),
    }
}

/// Proof every style into `folder`, against the proof kept there.
pub fn run_proof(styles: &[ProofStyle<'_>], folder: &Path) -> Result<ProofReport> {
    let started = Instant::now();
    let old: Manifest = std::fs::read(folder.join(MANIFEST))
        .ok()
        .and_then(|b| serde_json::from_slice::<Manifest>(&b).ok())
        .filter(|m| m.version == VERSION)
        .unwrap_or_default();
    let first = old.styles.is_empty();
    let pages_dir = folder.join(PAGES);
    let diff_dir = folder.join(DIFF);
    std::fs::create_dir_all(&pages_dir).map_err(|e| io_error(&pages_dir, &e))?;

    let mut manifest = Manifest {
        version: VERSION,
        styles: BTreeMap::new(),
    };
    let mut report = ProofReport {
        folder: folder.display().to_string(),
        first,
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
    // Pictures of what moved, made after every page is drawn.
    let mut diff_pages: Vec<(String, Pixmap)> = Vec::new();
    for style in styles {
        let empty = StyleManifest::default();
        let old_style = old.styles.get(style.name).unwrap_or(&empty);
        let (style_manifest, drawn) =
            proof_style(style, old_style, &pages_dir, &diff_dir, first, &mut report)?;
        diff_pages.extend(drawn);
        manifest
            .styles
            .insert(style.name.to_owned(), style_manifest);
    }
    // Pages of the last proof that are no longer made (a style or script is
    // gone).
    let kept: BTreeSet<&String> = manifest
        .styles
        .values()
        .flat_map(|s| s.pages.keys())
        .collect();
    for page in old.styles.values().flat_map(|s| s.pages.keys()) {
        if !kept.contains(page) {
            let _ = std::fs::remove_file(pages_dir.join(page));
        }
    }
    for (name, style) in &old.styles {
        if !manifest.styles.contains_key(name) && !first {
            report
                .glyphs_changed
                .extend(style.glyphs.keys().map(|g| ChangedGlyph {
                    style: name.clone(),
                    glyph: g.clone(),
                    how: "removed".into(),
                }));
        }
    }
    let changed = first || report.has_changes();
    if changed {
        // The pictures of what moved replace the last ones. An unchanged
        // proof leaves them in place, so that a person can still look at the
        // last change.
        let _ = std::fs::remove_dir_all(&diff_dir);
        if !diff_pages.is_empty() {
            std::fs::create_dir_all(&diff_dir).map_err(|e| io_error(&diff_dir, &e))?;
        }
        let written: Vec<Result<String>> = diff_pages
            .par_iter()
            .map(|(name, pixmap)| {
                let path = diff_dir.join(name);
                write_png(pixmap, &path)?;
                Ok(path.display().to_string())
            })
            .collect();
        report.diffs = written.into_iter().collect::<Result<_>>()?;
        // The large pages come first, because a person looks at a change at
        // that size.
        let large = format!("-{LARGE_SIZE}.png");
        report
            .diffs
            .sort_by_key(|d| (!d.ends_with(&large), d.clone()));
    }
    write_json(&folder.join(MANIFEST), &manifest)?;
    report.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if changed {
        write_json(&folder.join(LAST), &report)?;
    }
    Ok(report)
}

/// Proof one style. This draws or keeps its pages, adds what changed in it
/// to the report, and makes the pictures of its changed pages.
fn proof_style(
    style: &ProofStyle<'_>,
    old: &StyleManifest,
    pages_dir: &Path,
    diff_dir: &Path,
    first: bool,
    report: &mut ProofReport,
) -> Result<(StyleManifest, Vec<(String, Pixmap)>)> {
    let font = style.font;
    // Hash each glyph once, over its outline and advance.
    let glyphs: BTreeMap<String, String> = font
        .glyphs
        .par_iter()
        .map(|(name, g)| (name.clone(), format!("{}:{:.3}", outline_sha(g), g.advance)))
        .collect();
    if !first {
        for (name, sha) in &glyphs {
            let how = match old.glyphs.get(name) {
                None => "added",
                Some(was) if was != sha => "changed",
                Some(_) => continue,
            };
            report.glyphs_changed.push(ChangedGlyph {
                style: style.name.to_owned(),
                glyph: name.clone(),
                how: how.into(),
            });
        }
        for name in old.glyphs.keys().filter(|n| !glyphs.contains_key(*n)) {
            report.glyphs_changed.push(ChangedGlyph {
                style: style.name.to_owned(),
                glyph: name.clone(),
                how: "removed".into(),
            });
        }
    }
    let moved: BTreeSet<&str> = report
        .glyphs_changed
        .iter()
        .filter(|g| g.style == style.name)
        .map(|g| g.glyph.as_str())
        .collect();
    let lines = {
        let m = &font.metrics;
        format!("{VERSION} {} {:.3} {:.3}", m.upm, m.ascender, m.descender)
    };
    let mut manifest = StyleManifest {
        glyphs: glyphs.clone(),
        pages: BTreeMap::new(),
    };
    let mut diffs = Vec::new();
    let mut scenes: HashMap<String, Scene> = HashMap::new();
    for section in proof_sections(font) {
        let name = section.name();
        let items = lay_out(font, &section, &glyphs, &lines);
        // Find what changed, item by item, by comparing against the section's
        // first page.
        let old_items: HashMap<&str, &str> = old
            .pages
            .values()
            .find(|p| p.section == name)
            .map(|p| {
                p.texts
                    .iter()
                    .map(String::as_str)
                    .zip(p.hashes.iter().map(String::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let changed: Vec<usize> = if first {
            Vec::new()
        } else {
            items
                .iter()
                .enumerate()
                .filter(|(_, item)| old_items.get(item.text.as_str()) != Some(&item.hash.as_str()))
                .map(|(i, _)| i)
                .collect()
        };
        if !first {
            let now: BTreeSet<&str> = items.iter().map(|i| i.text.as_str()).collect();
            let mut gone: Vec<&str> = old_items
                .keys()
                .copied()
                .filter(|t| !now.contains(t))
                .collect();
            gone.sort_unstable();
            report.removed.extend(gone.into_iter().map(|t| ProofItem {
                style: style.name.to_owned(),
                section: name.clone(),
                text: t.to_owned(),
            }));
        }
        let mut changed_items: Vec<ChangedItem> = changed
            .iter()
            .map(|&i| ChangedItem {
                style: style.name.to_owned(),
                section: name.clone(),
                text: items[i].text.clone(),
                glyphs: items[i]
                    .layout
                    .glyphs
                    .iter()
                    .filter_map(|g| g.glyph.clone())
                    .filter(|g| moved.contains(g.as_str()))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                share: None,
                page: None,
                cells: Vec::new(),
            })
            .collect();
        for size in PROOF_SIZES {
            let file = format!("{}-{name}-{size}.png", file_part(style.name));
            let path = pages_dir.join(&file);
            let hashes: Vec<String> = items.iter().map(|i| i.hash.clone()).collect();
            let texts: Vec<String> = items.iter().map(|i| i.text.clone()).collect();
            let old_page = old.pages.get(&file).filter(|p| p.size == size);
            let places: Vec<(u32, u32)> = items.iter().map(|i| (i.row, i.column)).collect();
            let whole = old_page
                .is_some_and(|p| p.hashes == hashes && p.texts == texts && p.places == places)
                && path.exists();
            let (grid, pixmap) = if let (true, Some(p)) = (whole, old_page) {
                report.pages_reused += 1;
                report.cells_reused += items.len();
                (p.grid, None)
            } else {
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
                let item_scenes: Vec<Scene> = items
                    .iter()
                    .map(|i| item_scene(&scenes, &i.layout))
                    .collect();
                let grid = grid_of(font, &items, &item_scenes, size);
                let (pixmap, drawn, diff) = draw_page(
                    &items,
                    &item_scenes,
                    grid,
                    size,
                    font,
                    old_page,
                    &path,
                    &changed,
                )?;
                report.cells_drawn += drawn;
                report.cells_reused += items.len() - drawn;
                if let Some(diff) = diff {
                    diffs.push((file.clone(), diff));
                }
                (grid, Some(pixmap))
            };
            if let Some(pixmap) = &pixmap {
                write_png(pixmap, &path)?;
            }
            for (ci, &i) in changed.iter().enumerate() {
                let (x, y) = grid.cell_at(items[i].row, items[i].column);
                if size == LARGE_SIZE {
                    changed_items[ci].page = Some(diff_dir.join(&file).display().to_string());
                }
                changed_items[ci].cells.push(Cell {
                    page: path.display().to_string(),
                    size,
                    x,
                    y,
                    width: grid.cell_width,
                    height: grid.cell_height,
                });
            }
            report.pages.push(ProofPage {
                path: path.display().to_string(),
                style: style.name.to_owned(),
                section: name.clone(),
                size,
                items: items.len(),
                width: grid.width(),
                height: grid.height(),
            });
            manifest.pages.insert(
                file,
                PageManifest {
                    section: name.clone(),
                    size,
                    grid,
                    texts,
                    hashes,
                    places: items.iter().map(|i| (i.row, i.column)).collect(),
                },
            );
        }
        report.changed.extend(changed_items);
    }
    Ok((manifest, diffs))
}

/// Lay out every item of a section and hash what its picture depends on.
pub(crate) fn lay_out(
    font: &Font,
    section: &ProofSection,
    glyphs: &BTreeMap<String, String>,
    lines: &str,
) -> Vec<Item> {
    let placed: Vec<(u32, u32, &String)> = section
        .rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.iter()
                .enumerate()
                .map(move |(c, t)| (r as u32, c as u32, t))
        })
        .collect();
    let texts: Vec<&String> = placed.iter().map(|(_, _, t)| *t).collect();
    let layouts = loveletter_font::layout::layout_texts(font, &texts);
    placed
        .into_par_iter()
        .zip(layouts)
        .map(|((row, column, text), layout)| {
            let hash = item_hash(&layout, glyphs, lines);
            Item {
                text: text.clone(),
                layout,
                hash,
                row,
                column,
            }
        })
        .collect()
}

pub(crate) fn item_hash(layout: &Layout, glyphs: &BTreeMap<String, String>, lines: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(lines.as_bytes());
    h.update(b"\n");
    h.update(layout.text.as_bytes());
    for g in &layout.glyphs {
        let name = g.glyph.as_deref().unwrap_or("-");
        let sha = glyphs.get(name).map_or("-", String::as_str);
        h.update(format!("\n{name}\t{:.3}\t{:.3}\t{sha}", g.x, g.y).as_bytes());
    }
    hex::encode(&h.finalize()[..8])
}

/// An item's picture, built from the glyph pictures that are made once per
/// style.
pub(crate) fn item_scene(scenes: &HashMap<String, Scene>, layout: &Layout) -> Scene {
    let mut commands = Vec::new();
    for placed in &layout.glyphs {
        if let Some(scene) = placed.glyph.as_deref().and_then(|n| scenes.get(n)) {
            let shift = Affine::translate((placed.x, placed.y));
            commands.extend(scene.commands.iter().map(|c| c.transformed(shift)));
        }
    }
    Scene {
        commands,
        frame: Rect::new(0.0, 0.0, layout.width.max(1.0), 1.0),
        labels: Vec::new(),
        // One style's glyphs: one em.
        em: scenes.values().next().map_or(0.0, |s| s.em),
    }
}

/// The grid a section's items share at `size`: wide enough for the widest
/// item, tall enough for the tallest ink, every baseline on a pixel row.
fn grid_of(font: &Font, items: &[Item], scenes: &[Scene], size: u32) -> Grid {
    grid_for(ink_px(font, items, scenes, size), items, size)
}

/// The area that a section's items cover at `size`, in pixels around the
/// origin (y up). It holds at least the font's lines, and every item's
/// advance and ink.
pub(crate) fn ink_px(font: &Font, items: &[Item], scenes: &[Scene], size: u32) -> Rect {
    let m = &font.metrics;
    let scale = f64::from(size) / f64::from(m.upm.max(1));
    let mut ink = Rect::new(0.0, m.descender, 1.0, m.ascender);
    for (item, scene) in items.iter().zip(scenes) {
        ink = ink.union(Rect::new(0.0, 0.0, item.layout.width, 0.0));
        if let Some(b) = scene_bounds(scene) {
            ink = ink.union(b);
        }
    }
    Rect::new(
        ink.x0 * scale,
        ink.y0 * scale,
        ink.x1 * scale,
        ink.y1 * scale,
    )
}

/// The grid that holds `ink` (pixels, y up) in every cell, with the items
/// placed at their rows and columns.
pub(crate) fn grid_for(ink: Rect, items: &[Item], size: u32) -> Grid {
    let pad = (f64::from(size) / 4.0).round().max(2.0);
    let columns = items.iter().map(|i| i.column + 1).max().unwrap_or(1);
    let rows = items.iter().map(|i| i.row + 1).max().unwrap_or(1);
    Grid {
        columns,
        rows,
        cell_width: (ink.width() + 2.0 * pad).ceil() as u32,
        cell_height: (ink.height() + pad).ceil() as u32,
        margin: pad as u32,
        origin_x: (pad - ink.x0).round() as f32,
        baseline: (pad / 2.0 + ink.y1).ceil() as f32,
    }
}

/// Draw a page. When the grid is the same, each cell whose hash is unchanged
/// is copied from the last page. The rest are rasterized in parallel. Returns
/// the page, how many cells were drawn, and, when items changed, the
/// picture of what moved.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_page(
    items: &[Item],
    scenes: &[Scene],
    grid: Grid,
    size: u32,
    font: &Font,
    old: Option<&PageManifest>,
    path: &Path,
    changed: &[usize],
) -> Result<(Pixmap, usize, Option<Pixmap>)> {
    let scale = size as f32 / f32::from(font.metrics.upm.max(1));
    let old_pixmap = old
        .filter(|p| p.grid == grid)
        .and_then(|_| std::fs::read(path).ok())
        .and_then(|bytes| Pixmap::decode_png(&bytes).ok());
    // A cell can be copied when it has the same text with the same hash, at
    // the same place in the same grid.
    let reusable: Vec<bool> = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            old_pixmap.is_some()
                && old.is_some_and(|p| {
                    p.hashes.get(i) == Some(&it.hash)
                        && p.texts.get(i) == Some(&it.text)
                        && p.places.get(i) == Some(&(it.row, it.column))
                })
        })
        .collect();
    let cells: Vec<Option<Pixmap>> = items
        .par_iter()
        .zip(scenes.par_iter())
        .zip(reusable.par_iter())
        .map(|((_, scene), reuse)| {
            if *reuse {
                return Ok(None);
            }
            rasterize_at(
                scene,
                grid.cell_width,
                grid.cell_height,
                scale,
                (grid.origin_x, grid.baseline),
            )
            .map(Some)
        })
        .collect::<Result<_>>()?;
    let mut page = Pixmap::new(grid.width(), grid.height())
        .ok_or_else(|| Error::new(ErrorCode::Internal, "cannot allocate the proof page"))?;
    page.fill(tiny_skia::Color::WHITE);
    let mut drawn = 0;
    for (item, cell) in items.iter().zip(&cells) {
        let (x, y) = grid.cell_at(item.row, item.column);
        let source = match cell {
            Some(c) => {
                drawn += 1;
                Some(c.clone())
            }
            None => old_pixmap.as_ref().and_then(|old| {
                old.clone_rect(IntRect::from_xywh(
                    x as i32,
                    y as i32,
                    grid.cell_width,
                    grid.cell_height,
                )?)
            }),
        };
        if let Some(source) = source {
            page.draw_pixmap(
                x as i32,
                y as i32,
                source.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
    }
    let diff = (!changed.is_empty()).then(|| {
        let old_page = old.zip(old_pixmap.as_ref());
        diff_picture(&page, old_page.map(|(_, p)| p), items, changed, grid)
    });
    Ok((page, drawn, diff))
}

/// The page with what moved marked. Unchanged cells are faded, and each
/// changed cell is framed in red. Where the last page had the same grid, ink
/// that went is drawn red and ink that came is drawn blue.
pub(crate) fn diff_picture(
    page: &Pixmap,
    old: Option<&Pixmap>,
    items: &[Item],
    changed: &[usize],
    grid: Grid,
) -> Pixmap {
    let mut out = page.clone();
    // Fade every cell to a quarter of its ink, in one pass over the page.
    for px in out.data_mut().as_chunks_mut::<4>().0 {
        for c in &mut px[..3] {
            *c = 255 - (255 - *c) / 4;
        }
    }
    let width = page.width() as usize;
    let darkness =
        |px: &[u8; 4]| 255 - (u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])) / 3;
    let (new, data) = (page.data(), out.data_mut());
    for &i in changed {
        let Some(item) = items.get(i) else {
            continue;
        };
        let (x0, y0) = grid.cell_at(item.row, item.column);
        for y in y0..y0 + grid.cell_height {
            let row = y as usize * width;
            let from = (row + x0 as usize) * 4;
            let to = (row + (x0 + grid.cell_width) as usize) * 4;
            let (Some(now), Some(shown)) = (new.get(from..to), data.get_mut(from..to)) else {
                continue;
            };
            // Draw the changed cell at full ink, with what moved coloured.
            shown.copy_from_slice(now);
            let Some(was) = old.and_then(|o| o.data().get(from..to)) else {
                continue;
            };
            for ((px, n), w) in shown
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(now.as_chunks::<4>().0)
                .zip(was.as_chunks::<4>().0)
            {
                let (now, then) = (darkness(n), darkness(w));
                let tint = |a: u32, to: [u32; 3]| to.map(|t| (255 - (255 - t) * a / 255) as u8);
                if then > now + 60 {
                    // Ink that went: red.
                    px[..3].copy_from_slice(&tint(then, [220, 40, 40]));
                } else if now > then + 60 {
                    // Ink that came: blue.
                    px[..3].copy_from_slice(&tint(now, [30, 90, 220]));
                }
            }
        }
    }
    for &i in changed {
        if let Some(item) = items.get(i) {
            let (x0, y0) = grid.cell_at(item.row, item.column);
            frame_cell(&mut out, x0, y0, grid.cell_width, grid.cell_height);
        }
    }
    out
}

/// A two-pixel red frame just inside a cell.
fn frame_cell(pixmap: &mut Pixmap, x0: u32, y0: u32, w: u32, h: u32) {
    let width = pixmap.width();
    let data = pixmap.data_mut();
    let mut set = |x: u32, y: u32| {
        let at = ((y * width + x) * 4) as usize;
        if let Some(px) = data.get_mut(at..at + 4) {
            px.copy_from_slice(&[220, 40, 40, 255]);
        }
    };
    for t in 0..2 {
        for x in x0..x0 + w {
            set(x, y0 + t);
            set(x, y0 + h - 1 - t);
        }
        for y in y0..y0 + h {
            set(x0 + t, y);
            set(x0 + w - 1 - t, y);
        }
    }
}

/// A style name as it goes into a file name: letters and digits kept.
pub(crate) fn file_part(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    if kept.is_empty() {
        "Style".into()
    } else {
        kept
    }
}

pub(crate) fn write_png(pixmap: &Pixmap, path: &Path) -> Result<()> {
    let png = pixmap
        .encode_png()
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot encode PNG: {e}")))?;
    write_replacing(path, &png)
}

pub(crate) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot write JSON: {e}")))?;
    write_replacing(path, &bytes)
}

/// Write a file whole or not at all, so that a reader (the app's Proof
/// window) never sees half a page.
fn write_replacing(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!(
        "{}.part{}",
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        std::process::id()
    ));
    std::fs::write(&tmp, bytes).map_err(|e| io_error(&tmp, &e))?;
    std::fs::rename(&tmp, path).map_err(|e| io_error(path, &e))
}

pub(crate) fn io_error(path: &Path, e: &std::io::Error) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("cannot write the proof at {}: {e}", path.display()),
    )
    .with_hint("Check that the font's folder is writable, then run `font proof` again.")
}

/// What a window proofs: where the proof is kept, and every style. When a
/// built font is named, the proof is drawn against it.
#[derive(Debug, Clone)]
pub struct ProofRequest {
    pub root: PathBuf,
    pub styles: Vec<(String, Font)>,
    pub against: Option<AgainstRequest>,
}

/// A built font to proof against, as `font proof --against` does. The proof
/// sets it beside the style of the family that it names, or else beside the
/// first style.
#[derive(Debug, Clone)]
pub struct AgainstRequest {
    pub path: PathBuf,
    /// The style that the built font's name table gives it. The caller reads
    /// it.
    pub style: Option<String>,
    pub set: crate::proof_against::SetReference,
}

/// What a window shows of a proof: this run's report. When this run found
/// nothing new (`nothing_new`), the window shows the last report that did, so
/// that what the last change moved stays in view.
#[derive(Debug, Clone)]
pub struct ProofShown {
    pub report: ProofReport,
    pub nothing_new: bool,
}

/// [`run_proof`] on a thread of its own, so that a window that shows proofs
/// keeps answering while pages are drawn. When a proof is asked for while a
/// run is in flight, only the newest font waits. A burst of edits costs one
/// more proof, not one proof for each edit.
#[derive(Debug, Default)]
pub struct ProofJob {
    running: Option<std::sync::mpsc::Receiver<Result<ProofShown>>>,
    waiting: Option<ProofRequest>,
}

impl ProofJob {
    /// Start the proof at once when nothing runs, else after the run in
    /// flight.
    pub fn request(&mut self, request: ProofRequest) {
        if self.running.is_some() {
            self.waiting = Some(request);
        } else {
            self.start(request);
        }
    }

    /// The newest proof, once it has finished. When a run finished while a
    /// newer font waited, this starts the next run and returns nothing.
    pub fn poll(&mut self) -> Option<Result<ProofShown>> {
        let shown = match self.running.as_ref()?.try_recv() {
            Ok(shown) => shown,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(Error::new(
                ErrorCode::Internal,
                "the proof stopped before it finished",
            )),
        };
        self.running = None;
        match self.waiting.take() {
            Some(request) => {
                self.start(request);
                None
            }
            None => Some(shown),
        }
    }

    /// Whether a proof is running or waiting to run.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.waiting.is_some()
    }

    fn start(&mut self, request: ProofRequest) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let folder = proof_folder(&request.root);
            let styles: Vec<ProofStyle<'_>> = request
                .styles
                .iter()
                .map(|(name, font)| ProofStyle { name, font })
                .collect();
            if let Some(against) = &request.against {
                let shown =
                    match crate::proof_against::style_named(&styles, against.style.as_deref()) {
                        Some(style) => crate::proof_against::run_proof_against(
                            style,
                            &against.path,
                            against.set,
                            &folder,
                            None,
                        )
                        .map(|report| ProofShown {
                            report,
                            nothing_new: false,
                        }),
                        None => Err(Error::new(
                            ErrorCode::Validation,
                            "the family has no style to proof",
                        )),
                    };
                let _ = tx.send(shown);
                return;
            }
            let shown = run_proof(&styles, &folder).and_then(|report| {
                if report.first || report.has_changes() {
                    return Ok(ProofShown {
                        report,
                        nothing_new: false,
                    });
                }
                Ok(ProofShown {
                    report: last_proof(&folder)?.unwrap_or(report),
                    nothing_new: true,
                })
            });
            let _ = tx.send(shown);
        });
        self.running = Some(rx);
    }
}
