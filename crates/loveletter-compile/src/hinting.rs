//! TrueType hints written from the skeleton's plan, and the `gasp` table
//! that every built font ships with.
//!
//! The scheme is small on purpose. It is the classic one that a hand hinter
//! writes:
//!
//! - `cvt` holds each zone's line and overshoot, then the stem widths that
//!   the font's strokes share (horizontal, then vertical);
//! - `prep` rounds every stem width to whole pixels (one at least), but only
//!   where the rasteriser does not smooth up and down. Where it does, the stem
//!   keeps the width that was drawn: rounded bars would make an E lighter than
//!   an A, whose slanted strokes no hint rounds. `prep` also rounds every line,
//!   and lets an overshoot show only once it reaches half a pixel past its
//!   rounded line, so round and flat letters stand on one pixel row at text
//!   sizes;
//! - each glyph's program anchors its zone edges to their lines (`MIAP`),
//!   links the far edge of each stem at the shared width (`MIRP`), places a
//!   free stem (a crossbar) between the anchored edges and rounds it, unless
//!   it meets a slanted stroke, as the bar of an `A` does. It places the ends of each contour that no edge holds between the edges
//!   around them (`IP`), then smooths every other point in between (`IUP`).
//!   Upright stems are linked sideways the same way.
//!
//! `fpgm` holds the three routines that `prep` runs. Nothing is guessed from
//! the outline. The plan lists which edges exist and on which line. The
//! hinter looks up the outline's points only at those places, to name the
//! points to move.

use std::collections::{BTreeMap, BTreeSet};

use loveletter_font::hinting::{
    EdgeSide, GlyphHints, HintEdge, HintLine, HintPlan, HintZone, StemKind,
};
use loveletter_font::{Error, ErrorCode, Font, Result};
use read_fonts::tables::glyf::Glyph as ReadGlyph;
use read_fonts::types::{GlyphId, GlyphId16, Tag};
use read_fonts::{FontRef, TableProvider};
use write_fonts::from_obj::{FromTableRef, ToOwnedTable};
use write_fonts::tables::gasp::{Gasp, GaspRange, GaspRangeBehavior};
use write_fonts::tables::glyf::{GlyfLocaBuilder, Glyph as WriteGlyph};
use write_fonts::tables::head::{Flags as HeadFlags, Head};
use write_fonts::tables::loca::LocaFormat;
use write_fonts::tables::maxp::Maxp;

/// Up to this size (in pixels per em) a font is only smoothed: no grid
/// fitting, since below it no letter has room for a whole-pixel stem.
pub const GRIDFIT_FROM_PPEM: u16 = 9;

/// One step of the `gasp` ramp: up to which size, and how a rasteriser
/// should draw at those sizes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct GaspStep {
    /// The largest size (pixels per em) this step covers; 65535 is every size above.
    pub up_to_ppem: u16,
    /// Snap to the pixel grid (the hints run).
    pub grid_fit: bool,
    /// Smooth edges with grey.
    pub smooth: bool,
}

/// The `gasp` ramp for a font. A hinted font gets grid fitting from 9 px up
/// and smoothing everywhere. An unhinted font gets smoothing everywhere and
/// nothing else, because grid fitting without hints only distorts.
pub fn gasp_steps(hinted: bool) -> Vec<GaspStep> {
    if hinted {
        vec![
            GaspStep {
                up_to_ppem: GRIDFIT_FROM_PPEM - 1,
                grid_fit: false,
                smooth: true,
            },
            GaspStep {
                up_to_ppem: u16::MAX,
                grid_fit: true,
                smooth: true,
            },
        ]
    } else {
        vec![GaspStep {
            up_to_ppem: u16::MAX,
            grid_fit: false,
            smooth: true,
        }]
    }
}

fn gasp_table(hinted: bool) -> Gasp {
    let ranges: Vec<GaspRange> = gasp_steps(hinted)
        .iter()
        .map(|s| {
            let mut b = GaspRangeBehavior::empty();
            if s.grid_fit {
                b |= GaspRangeBehavior::GASP_GRIDFIT | GaspRangeBehavior::GASP_SYMMETRIC_GRIDFIT;
            }
            if s.smooth {
                b |= GaspRangeBehavior::GASP_DOGRAY | GaspRangeBehavior::GASP_SYMMETRIC_SMOOTHING;
            }
            GaspRange::new(s.up_to_ppem, b)
        })
        .collect();
    Gasp::new(1, ranges.len() as u16, ranges)
}

/// The font with its `gasp` table set for an unhinted font.
pub fn with_gasp(ttf: &[u8]) -> Result<Vec<u8>> {
    let font = FontRef::new(ttf).map_err(read_error)?;
    Ok(write_fonts::FontBuilder::new()
        .add_table(&gasp_table(false))
        .map_err(|e| write_error("gasp", e))?
        .copy_missing_tables(font)
        .build())
}

/// How one zone edge or stem of a glyph was hinted.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct ZoneHint {
    pub line: HintLine,
    pub side: EdgeSide,
    /// Where the edge lies, in font units.
    pub at: f64,
    pub overshoot: bool,
    /// Whether the edge's points were found in the built outline and aligned.
    pub hinted: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct StemHint {
    pub kind: StemKind,
    /// The width as drawn, in font units.
    pub width: f64,
    /// The shared width that the stem is linked at.
    pub linked_at: f64,
    /// Both edges sit on metric lines, so each is anchored to its line and
    /// the width follows from them.
    pub between_zones: bool,
    /// Whether both edges were found in the built outline and linked.
    pub hinted: bool,
}

/// One glyph's hints: what the skeleton found, and what made it into the font.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct GlyphHinting {
    pub glyph: String,
    /// Whether the glyph is drawn from a skeleton that its hints were read from.
    pub skeleton: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub zones: Vec<ZoneHint>,
    pub stems: Vec<StemHint>,
    /// Bytes of TrueType instructions that the glyph carries.
    pub instructions: usize,
    /// How far the glyph is hinted.
    pub state: GlyphHintState,
}

/// How far one glyph is hinted, in the order that a person reviews them:
/// what could not be hinted comes first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GlyphHintState {
    /// It draws something, but carries no hints: it has no skeleton, or none
    /// of what the skeleton gave was found in the outline.
    Unhinted,
    /// Hinted, but some zone edge or stem that the skeleton gave was not.
    Partly,
    /// Every zone edge and stem that the skeleton gave is hinted.
    Hinted,
    /// Built from parts in the font file; each part carries its own hints.
    Parts,
    /// Draws nothing.
    Empty,
}

/// The font's hinting: its zones, stem widths, `gasp` ramp, and per glyph
/// what was found and hinted.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct HintReport {
    pub hinted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub zones: Vec<HintZone>,
    pub horizontal_stems: Vec<f64>,
    pub vertical_stems: Vec<f64>,
    pub gasp: Vec<GaspStep>,
    /// Glyphs that carry instructions.
    pub glyphs_hinted: usize,
    /// Glyphs set full width (ideographs and the marks of Han text) whose
    /// skeleton gave hints. They are hinted by their stems alone, with no
    /// edge held to a zone, since no line of the alphabet runs through an
    /// ideograph. The zones belong to the alphabet, so a font of Han alone
    /// has none.
    pub stems_only: usize,
    /// Glyphs that draw something but have no skeleton to read hints from.
    pub glyphs_without_skeleton: Vec<String>,
    pub glyphs: Vec<GlyphHinting>,
}

impl HintReport {
    /// The report without its per-glyph rows: what a build includes in its reply.
    pub fn summary(&self) -> HintReport {
        HintReport {
            glyphs: Vec::new(),
            ..self.clone()
        }
    }
}

/// Hint the font at `path` in place from `font`'s skeletons.
pub fn hint_file(font: &Font, path: &std::path::Path) -> Result<HintReport> {
    let bytes = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", path.display()),
        )
    })?;
    let (hinted, report) = hint(font, &bytes)?;
    std::fs::write(path, hinted).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", path.display()),
        )
    })?;
    Ok(report)
}

/// Hint a built TrueType font from `font`'s skeletons: `cvt`, `fpgm`,
/// `prep`, `gasp` and a program in every glyph that the skeleton knows. A
/// variable font is left unhinted (its instructions would need a `cvar`
/// per master), and it gets the unhinted `gasp` ramp.
pub fn hint(font: &Font, ttf: &[u8]) -> Result<(Vec<u8>, HintReport)> {
    let never = std::sync::atomic::AtomicBool::new(false);
    hint_with(font, ttf, &never, &|_, _| {})?
        .ok_or_else(|| Error::new(ErrorCode::Internal, "the hinting stopped without a result"))
}

/// [`hint`], which tells `progress` how many glyphs of how many are done,
/// and stops (with `None`) once `cancelled` is set.
pub fn hint_with(
    font: &Font,
    ttf: &[u8],
    cancelled: &std::sync::atomic::AtomicBool,
    progress: &dyn Fn(usize, usize),
) -> Result<Option<(Vec<u8>, HintReport)>> {
    let built = FontRef::new(ttf).map_err(read_error)?;
    let plan = loveletter_font::timing::timed("hint: plan every glyph's stems and zones", || {
        loveletter_font::hinting::plan(font)
    })?;
    let unhinted = |note: &str, plan: &HintPlan| -> Result<Option<(Vec<u8>, HintReport)>> {
        Ok(Some((
            with_gasp(ttf)?,
            HintReport {
                hinted: false,
                note: Some(note.to_owned()),
                zones: plan.zones.clone(),
                horizontal_stems: plan.horizontal_stems.clone(),
                vertical_stems: plan.vertical_stems.clone(),
                gasp: gasp_steps(false),
                glyphs_hinted: 0,
                stems_only: stems_only(plan),
                glyphs_without_skeleton: without_skeleton(font, plan),
                glyphs: Vec::new(),
            },
        )))
    };
    if built.fvar().is_ok() {
        return unhinted(
            "a variable font is left unhinted: smoothing alone draws it at every size",
            &plan,
        );
    }
    let (Ok(glyf), Ok(loca)) = (built.glyf(), built.loca(None)) else {
        return unhinted("the font has no TrueType outlines to hint", &plan);
    };
    let post = built.post().map_err(read_error)?;
    let num_glyphs = built.maxp().map_err(read_error)?.num_glyphs();
    // The plan speaks of the source's names; the built font may name a
    // glyph by its code point instead.
    let built_names = crate::built_names::BuiltNames::of(font);
    let mut gid_of: BTreeMap<String, u16> = BTreeMap::new();
    for gid in 0..num_glyphs {
        if let Some(name) = post.glyph_name(GlyphId16::new(gid)) {
            gid_of.insert(built_names.source(name).to_owned(), gid);
        }
    }
    let cvt = Cvt::of(&plan);

    let mut programs: BTreeMap<u16, Vec<u8>> = BTreeMap::new();
    let mut rows = Vec::new();
    let mut max_stack = 16usize;
    let total = plan.glyphs.len();
    let programs_started = loveletter_font::timing::wanted().then(std::time::Instant::now);
    for (done, gh) in plan.glyphs.iter().enumerate() {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(None);
        }
        progress(done, total);
        let read = gid_of.get(&gh.glyph).and_then(|gid| {
            loca.get_glyf(GlyphId::new(u32::from(*gid)), &glyf)
                .ok()
                .flatten()
        });
        let (row, program) = match read {
            Some(ReadGlyph::Simple(simple)) => {
                let points: Vec<(f64, f64)> = simple
                    .points()
                    .map(|p| (f64::from(p.x), f64::from(p.y)))
                    .collect();
                let ends: Vec<usize> = simple
                    .end_pts_of_contours()
                    .iter()
                    .map(|e| usize::from(e.get()))
                    .collect();
                glyph_program(&plan, &cvt, gh, &Outline { points, ends })
            }
            Some(ReadGlyph::Composite(_)) => (
                GlyphHinting {
                    note: Some(
                        "built from parts in the font file; each part carries its own hints"
                            .to_owned(),
                    ),
                    state: GlyphHintState::Parts,
                    ..row_of(&plan, &cvt, gh)
                },
                None,
            ),
            None => (
                GlyphHinting {
                    state: GlyphHintState::Empty,
                    ..row_of(&plan, &cvt, gh)
                },
                None,
            ),
        };
        if let (Some(program), Some(gid)) = (program, gid_of.get(&gh.glyph)) {
            max_stack = max_stack.max(program.stack);
            programs.insert(*gid, program.code);
        }
        rows.push(row);
    }

    if let Some(started) = programs_started {
        eprintln!(
            "timing: hint: write each glyph's program {:.1} ms ({total} glyphs)",
            started.elapsed().as_secs_f64() * 1e3
        );
    }
    // Rebuild glyf and loca with the programs in place.
    let mut builder = GlyfLocaBuilder::new();
    let mut max_size = 0usize;
    for gid in 0..num_glyphs {
        let read = loca
            .get_glyf(GlyphId::new(u32::from(gid)), &glyf)
            .map_err(read_error)?;
        let glyph = match read {
            None => WriteGlyph::Empty,
            Some(ReadGlyph::Simple(s)) => {
                let mut simple = write_fonts::tables::glyf::SimpleGlyph::from_table_ref(&s);
                if let Some(code) = programs.get(&gid) {
                    max_size = max_size.max(code.len());
                    simple.instructions = code.clone();
                }
                WriteGlyph::Simple(simple)
            }
            Some(ReadGlyph::Composite(c)) => WriteGlyph::Composite(
                write_fonts::tables::glyf::CompositeGlyph::from_table_ref(&c),
            ),
        };
        builder.add_glyph(&glyph).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("could not rewrite glyph {gid}: {e}"),
            )
        })?;
    }
    let (glyf_out, loca_out, loca_format) = builder.build();

    let mut head: Head = built.head().map_err(read_error)?.to_owned_table();
    head.index_to_loc_format = match loca_format {
        LocaFormat::Short => 0,
        LocaFormat::Long => 1,
    };
    // The hints round at any size, so the font is drawn at the size that a
    // page asks for. Forced to a whole size, the letters of 17 px would stand
    // at the spacing of 17.4 px.
    head.flags &= !HeadFlags::FORCE_INTEGER_PPEM;
    let mut maxp: Maxp = built.maxp().map_err(read_error)?.to_owned_table();
    maxp.max_zones = Some(2);
    maxp.max_twilight_points = Some(0);
    maxp.max_storage = Some(0);
    maxp.max_function_defs = Some(FUNCTIONS);
    maxp.max_instruction_defs = Some(0);
    maxp.max_stack_elements = Some(u16::try_from(max_stack).unwrap_or(u16::MAX));
    maxp.max_size_of_instructions = Some(u16::try_from(max_size).unwrap_or(u16::MAX));

    let mut out = write_fonts::FontBuilder::new();
    out.add_table(&glyf_out)
        .map_err(|e| write_error("glyf", e))?
        .add_table(&loca_out)
        .map_err(|e| write_error("loca", e))?
        .add_table(&head)
        .map_err(|e| write_error("head", e))?
        .add_table(&maxp)
        .map_err(|e| write_error("maxp", e))?
        .add_table(&gasp_table(true))
        .map_err(|e| write_error("gasp", e))?
        .add_raw(Tag::new(b"cvt "), cvt.bytes())
        .add_raw(Tag::new(b"fpgm"), font_program())
        .add_raw(Tag::new(b"prep"), cvt.prep());
    let bytes = out.copy_missing_tables(built).build();

    let glyphs_hinted = programs.len();
    progress(total, total);
    Ok(Some((
        bytes,
        HintReport {
            hinted: true,
            note: None,
            zones: plan.zones.clone(),
            horizontal_stems: plan.horizontal_stems.clone(),
            vertical_stems: plan.vertical_stems.clone(),
            gasp: gasp_steps(true),
            glyphs_hinted,
            stems_only: stems_only(&plan),
            glyphs_without_skeleton: without_skeleton(font, &plan),
            glyphs: rows,
        },
    )))
}

/// How many glyphs the plan hints by their stems alone (see
/// [`HintReport::stems_only`]).
fn stems_only(plan: &HintPlan) -> usize {
    plan.glyphs
        .iter()
        .filter(|g| g.stems_only && g.skeleton)
        .count()
}

fn without_skeleton(font: &Font, plan: &HintPlan) -> Vec<String> {
    plan.glyphs
        .iter()
        .filter(|g| {
            !g.skeleton
                && font
                    .glyphs
                    .get(&g.glyph)
                    .is_some_and(|f| !f.outline.is_empty())
        })
        .map(|g| g.glyph.clone())
        .collect()
}

/// Where each value is stored in the control value table.
struct Cvt {
    /// Per zone: (flat index, overshoot index, zone).
    zones: Vec<(usize, usize, HintZone)>,
    horizontal: usize,
    vertical: usize,
    values: Vec<i16>,
}

impl Cvt {
    fn of(plan: &HintPlan) -> Cvt {
        let mut values: Vec<i16> = Vec::new();
        let mut zones = Vec::new();
        let unit = |v: f64| v.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        for z in &plan.zones {
            zones.push((values.len(), values.len() + 1, z.clone()));
            values.push(unit(z.flat));
            values.push(unit(z.overshoot));
        }
        let horizontal = values.len();
        values.extend(plan.horizontal_stems.iter().map(|w| unit(*w)));
        let vertical = values.len();
        values.extend(plan.vertical_stems.iter().map(|w| unit(*w)));
        Cvt {
            zones,
            horizontal,
            vertical,
            values,
        }
    }

    fn zone_index(&self, line: HintLine, overshoot: bool) -> Option<usize> {
        self.zones
            .iter()
            .find(|(_, _, z)| z.line == line)
            .map(|(f, o, _)| if overshoot { *o } else { *f })
    }

    fn stem_index(&self, plan: &HintPlan, kind: StemKind, width: f64) -> Option<(usize, f64)> {
        let i = plan.stem_width_index(kind, width)?;
        Some(match kind {
            StemKind::Horizontal => (self.horizontal + i, plan.horizontal_stems[i]),
            StemKind::Vertical => (self.vertical + i, plan.vertical_stems[i]),
        })
    }

    fn bytes(&self) -> Vec<u8> {
        self.values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// The control value program: dropout control on, then every overshoot,
    /// line and stem width rounded for the size at hand.
    fn prep(&self) -> Vec<u8> {
        let mut p = Program::default();
        // Dropout control at every size, with the smart rule, so a thin
        // stroke never vanishes.
        p.push(&[511]);
        p.code.push(op::SCANCTRL);
        p.push(&[4]);
        p.code.push(op::SCANTYPE);
        for (flat, over, _) in &self.zones {
            p.push(&[*over as i32, *flat as i32, F_OVERSHOOT]);
            p.code.push(op::CALL);
        }
        for (flat, _, _) in &self.zones {
            p.push(&[*flat as i32, F_ROUND]);
            p.code.push(op::CALL);
        }
        for i in self.horizontal..self.values.len() {
            p.push(&[i as i32, F_STEM]);
            p.code.push(op::CALL);
        }
        p.code
    }
}

/// TrueType opcodes that this hinter writes.
mod op {
    pub const SVTCA_Y: u8 = 0x00;
    pub const SVTCA_X: u8 = 0x01;
    pub const SRP0: u8 = 0x10;
    pub const SRP1: u8 = 0x11;
    pub const SRP2: u8 = 0x12;
    pub const SLOOP: u8 = 0x17;
    pub const DUP: u8 = 0x20;
    pub const POP: u8 = 0x21;
    pub const SWAP: u8 = 0x23;
    pub const ELSE: u8 = 0x1B;
    pub const CINDEX: u8 = 0x25;
    pub const CALL: u8 = 0x2B;
    pub const FDEF: u8 = 0x2C;
    pub const ENDF: u8 = 0x2D;
    /// Touch a point where it is.
    pub const MDAP: u8 = 0x2E;
    /// Touch a point, rounding it to the grid.
    pub const MDAP_ROUND: u8 = 0x2F;
    pub const IUP_Y: u8 = 0x30;
    pub const IUP_X: u8 = 0x31;
    /// Move a point to a control value, rounded.
    pub const MIAP_ROUND: u8 = 0x3F;
    pub const IP: u8 = 0x39;
    pub const ALIGNRP: u8 = 0x3C;
    pub const NPUSHB: u8 = 0x40;
    pub const NPUSHW: u8 = 0x41;
    pub const WCVTP: u8 = 0x44;
    pub const RCVT: u8 = 0x45;
    pub const LT: u8 = 0x50;
    pub const IF: u8 = 0x58;
    pub const EIF: u8 = 0x59;
    pub const ADD: u8 = 0x60;
    pub const SUB: u8 = 0x61;
    /// Round a distance (grey).
    pub const ROUND: u8 = 0x68;
    pub const SCANCTRL: u8 = 0x85;
    /// Ask the rasteriser how it draws.
    pub const GETINFO: u8 = 0x88;
    pub const SCANTYPE: u8 = 0x8D;
    pub const PUSHB_1: u8 = 0xB0;
    /// Link a point to rp0 at a control value: set rp0 to it, grey. It
    /// neither rounds nor keeps a minimum distance, because `prep` has already
    /// set the width that the stem takes.
    pub const MIRP_LINK: u8 = 0xF0;
}

const F_STEM: i32 = 0;
const F_OVERSHOOT: i32 = 1;
const F_ROUND: i32 = 2;
const FUNCTIONS: u16 = 3;

/// What `prep` asks `GETINFO`: does the rasteriser smooth with grey (bit 5),
/// or smooth up and down as well as sideways (bit 11)? It answers nought when
/// horizontal edges are drawn as whole pixels.
const SMOOTHED_UP_AND_DOWN: i32 = (1 << 5) | (1 << 11);

/// The font program: the three routines that `prep` calls.
fn font_program() -> Vec<u8> {
    let mut p = Program::default();
    // 0: a stem width in the cvt. Where the rasteriser smooths up and down,
    // the width stays as drawn. Elsewhere it becomes whole pixels, one at
    // least.
    p.push(&[F_STEM]);
    p.code.push(op::FDEF);
    p.push(&[SMOOTHED_UP_AND_DOWN]);
    p.code.extend([op::GETINFO, op::IF, op::POP, op::ELSE]);
    p.code.extend([op::DUP, op::RCVT, op::ROUND, op::DUP]);
    p.code.extend([
        op::PUSHB_1,
        64,
        op::LT,
        op::IF,
        op::POP,
        op::PUSHB_1,
        64,
        op::EIF,
    ]);
    p.code.extend([op::WCVTP, op::EIF, op::ENDF]);
    // 1: [overshoot, flat] → overshoot = round(flat) + round(overshoot - flat):
    // the overshoot shows once it reaches half a pixel past the rounded line.
    p.push(&[F_OVERSHOOT]);
    p.code.extend([op::FDEF, op::SWAP, op::DUP, op::RCVT]);
    p.code
        .extend([op::PUSHB_1, 3, op::CINDEX, op::RCVT, op::SUB, op::ROUND]);
    p.code
        .extend([op::PUSHB_1, 3, op::CINDEX, op::RCVT, op::ROUND, op::ADD]);
    p.code.extend([op::WCVTP, op::POP, op::ENDF]);
    // 2: a line in the cvt, rounded to the grid.
    p.push(&[F_ROUND]);
    p.code
        .extend([op::FDEF, op::DUP, op::RCVT, op::ROUND, op::WCVTP, op::ENDF]);
    p.code
}

#[derive(Default)]
struct Program {
    code: Vec<u8>,
}

impl Program {
    /// Push `values` (first pushed first), as bytes when they all fit.
    fn push(&mut self, values: &[i32]) {
        for chunk in values.chunks(255) {
            if chunk.iter().all(|v| (0..=255).contains(v)) {
                if chunk.len() <= 8 {
                    self.code.push(op::PUSHB_1 + (chunk.len() as u8 - 1));
                } else {
                    self.code.push(op::NPUSHB);
                    self.code.push(chunk.len() as u8);
                }
                self.code.extend(chunk.iter().map(|v| *v as u8));
            } else {
                self.code.push(op::NPUSHW);
                self.code.push(chunk.len() as u8);
                for v in chunk {
                    self.code.extend((*v as i16).to_be_bytes());
                }
            }
        }
    }
}

/// A glyph program built as a list of instructions with their arguments,
/// then written as one push of every argument followed by the instructions.
#[derive(Default)]
struct Steps {
    steps: Vec<(Vec<i32>, u8)>,
}

impl Steps {
    fn add(&mut self, args: &[i32], code: u8) {
        self.steps.push((args.to_vec(), code));
    }

    /// Align `rest` to rp0.
    fn align(&mut self, rest: &[usize]) {
        if rest.is_empty() {
            return;
        }
        self.add(&[rest.len() as i32], op::SLOOP);
        let pts: Vec<i32> = rest.iter().map(|p| *p as i32).collect();
        self.add(&pts, op::ALIGNRP);
    }

    /// The program, and the stack depth it needs.
    fn finish(self) -> (Vec<u8>, usize) {
        let mut args: Vec<i32> = Vec::new();
        for (a, _) in self.steps.iter().rev() {
            args.extend(a);
        }
        let mut p = Program::default();
        p.push(&args);
        p.code.extend(self.steps.iter().map(|(_, c)| *c));
        (p.code, args.len())
    }
}

struct Outline {
    points: Vec<(f64, f64)>,
    ends: Vec<usize>,
}

impl Outline {
    /// The contour that a point is on, as its first and last index.
    fn contour_of(&self, i: usize) -> (usize, usize) {
        let mut start = 0;
        for &end in &self.ends {
            if i <= end {
                return (start, end);
            }
            start = end + 1;
        }
        (start, start)
    }

    /// The points that make up `edge`: every point on the edge's line
    /// within its reach (a crossbar often cuts a stem's edge in two), and
    /// their neighbours along the contour that lie on the line too. The
    /// first is the one nearest to where the skeleton crosses the edge. A
    /// hint moves that point, and the rest follow it.
    fn edge_points(&self, edge: &HintEdge) -> Vec<usize> {
        const ON_EDGE: f64 = 1.0;
        let horizontal = edge.side.is_horizontal();
        let across = |i: usize| {
            let p = self.points[i];
            if horizontal { p.1 } else { p.0 }
        };
        let along = |i: usize| {
            let p = self.points[i];
            if horizontal { p.0 } else { p.1 }
        };
        let on = |i: usize| (across(i) - edge.at).abs() <= ON_EDGE;
        let mut near: Vec<usize> = (0..self.points.len())
            .filter(|&i| on(i) && (along(i) - edge.along).abs() <= edge.reach)
            .collect();
        near.sort_by(|a, b| {
            (along(*a) - edge.along)
                .abs()
                .total_cmp(&(along(*b) - edge.along).abs())
        });
        let mut out: Vec<usize> = Vec::new();
        for &start in &near {
            if out.contains(&start) {
                continue;
            }
            out.push(start);
            let (first, last) = self.contour_of(start);
            let n = last - first + 1;
            for forward in [true, false] {
                let mut i = start;
                for _ in 1..n {
                    let k = i - first;
                    i = first
                        + if forward {
                            (k + 1) % n
                        } else {
                            (k + n - 1) % n
                        };
                    if !on(i) || out.contains(&i) {
                        break;
                    }
                    out.push(i);
                }
            }
        }
        out
    }
}

impl Outline {
    /// Whether the outline leaves the points of a level edge along a slanted
    /// line that is longer than the edge's stem is `wide`. The bar of an `A`
    /// meets such lines; the bar of an `H` meets upright ones.
    fn meets_a_slant(&self, edge: &[usize], wide: f64) -> bool {
        /// Units across for each unit up: 0.15 leans by about 9 degrees.
        const SLANT: std::ops::RangeInclusive<f64> = 0.15..=4.0;
        edge.iter().any(|&i| {
            let (first, last) = self.contour_of(i);
            let before = if i == first { last } else { i - 1 };
            let after = if i == last { first } else { i + 1 };
            [before, after].iter().any(|n| {
                let (a, b) = (self.points[i], self.points[*n]);
                let (across, up) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
                up > wide && SLANT.contains(&(across / up))
            })
        })
    }
}

struct GlyphProgram {
    code: Vec<u8>,
    stack: usize,
}

/// The report row for a glyph whose outline was not instructed.
fn row_of(plan: &HintPlan, cvt: &Cvt, gh: &GlyphHints) -> GlyphHinting {
    GlyphHinting {
        glyph: gh.glyph.clone(),
        skeleton: gh.skeleton,
        note: gh.note.clone().or_else(|| {
            gh.stems_only.then(|| {
                "set full width, as Han text is: hinted by its stems alone, no zone of the alphabet"
                    .to_owned()
            })
        }),
        zones: gh
            .edges
            .iter()
            .filter_map(|e| {
                Some(ZoneHint {
                    line: e.zone?,
                    side: e.side,
                    at: e.at,
                    overshoot: e.overshoot,
                    hinted: false,
                })
            })
            .collect(),
        stems: gh
            .stems
            .iter()
            .map(|s| StemHint {
                kind: s.kind,
                width: s.width,
                linked_at: cvt
                    .stem_index(plan, s.kind, s.width)
                    .map_or(s.width, |(_, w)| w),
                between_zones: gh.edges[s.low].zone.is_some() && gh.edges[s.high].zone.is_some(),
                hinted: false,
            })
            .collect(),
        instructions: 0,
        state: GlyphHintState::Unhinted,
    }
}

/// One glyph's program and its report row.
fn glyph_program(
    plan: &HintPlan,
    cvt: &Cvt,
    gh: &GlyphHints,
    outline: &Outline,
) -> (GlyphHinting, Option<GlyphProgram>) {
    let mut row = row_of(plan, cvt, gh);
    if !gh.skeleton || (gh.edges.is_empty() && gh.stems.is_empty()) {
        return (row, None);
    }
    let points: Vec<Vec<usize>> = gh.edges.iter().map(|e| outline.edge_points(e)).collect();
    let mut steps = Steps::default();
    let mut hinted_edges: BTreeSet<usize> = BTreeSet::new();
    let mut linked_stems: BTreeSet<usize> = BTreeSet::new();

    // Up and down: zones, the stems standing on them, then free stems.
    let mut touched: BTreeSet<usize> = BTreeSet::new();
    let mut y_steps = Steps::default();
    // Anchored edges: (edge, point, original y).
    let mut anchors: Vec<(usize, usize, f64)> = Vec::new();
    for (i, edge) in gh.edges.iter().enumerate() {
        let Some(line) = edge.zone else { continue };
        let Some((&seed, rest)) = points[i].split_first() else {
            continue;
        };
        // Another stroke's edge on the same line already placed this point.
        if touched.contains(&seed) {
            hinted_edges.insert(i);
            continue;
        }
        let Some(index) = cvt.zone_index(line, edge.overshoot) else {
            continue;
        };
        y_steps.add(&[seed as i32, index as i32], op::MIAP_ROUND);
        let rest: Vec<usize> = rest
            .iter()
            .copied()
            .filter(|p| !touched.contains(p))
            .collect();
        y_steps.align(&rest);
        touched.insert(seed);
        touched.extend(rest);
        anchors.push((i, seed, outline.points[seed].1));
        hinted_edges.insert(i);
    }
    let lowest = anchors.iter().min_by(|a, b| a.2.total_cmp(&b.2)).copied();
    let highest = anchors.iter().max_by(|a, b| a.2.total_cmp(&b.2)).copied();
    // Each stem: link from an anchored edge, or place it free.
    let mut free: Vec<usize> = Vec::new();
    for (si, stem) in gh.stems.iter().enumerate() {
        if stem.kind != StemKind::Horizontal {
            continue;
        }
        let (lo, hi) = (stem.low, stem.high);
        let anchored = |e: usize| anchors.iter().find(|a| a.0 == e).map(|a| a.1);
        match (anchored(lo), anchored(hi)) {
            (Some(_), Some(_)) => {
                linked_stems.insert(si);
            }
            (Some(from), None) | (None, Some(from)) => {
                let to = if anchored(lo).is_some() { hi } else { lo };
                if link(
                    &mut y_steps,
                    &mut touched,
                    plan,
                    cvt,
                    stem.kind,
                    stem.width,
                    from,
                    &points[to],
                ) {
                    linked_stems.insert(si);
                    hinted_edges.insert(to);
                }
            }
            (None, None) => free.push(si),
        }
    }
    for si in free {
        let stem = &gh.stems[si];
        let Some((&seed, rest)) = points[stem.low].split_first() else {
            continue;
        };
        if touched.contains(&seed) || points[stem.high].is_empty() {
            continue;
        }
        // Keep the stem where it sits between the anchored edges, then round
        // it. A stem outside them is only rounded where it is. A stem that
        // meets a slanted stroke is not rounded: its ends are points of that
        // stroke's edge, and moving them alone would thicken the stroke.
        let slanted = [stem.low, stem.high]
            .iter()
            .any(|e| outline.meets_a_slant(&points[*e], stem.width));
        let y = outline.points[seed].1;
        if let (Some(lo), Some(hi)) = (lowest, highest)
            && lo.2 < y
            && y < hi.2
        {
            y_steps.add(&[lo.1 as i32], op::SRP1);
            y_steps.add(&[hi.1 as i32], op::SRP2);
            y_steps.add(&[seed as i32], op::IP);
        }
        let touch = if slanted { op::MDAP } else { op::MDAP_ROUND };
        y_steps.add(&[seed as i32], touch);
        let rest: Vec<usize> = rest
            .iter()
            .copied()
            .filter(|p| !touched.contains(p))
            .collect();
        y_steps.align(&rest);
        touched.insert(seed);
        touched.extend(rest);
        hinted_edges.insert(stem.low);
        if link(
            &mut y_steps,
            &mut touched,
            plan,
            cvt,
            stem.kind,
            stem.width,
            seed,
            &points[stem.high],
        ) {
            linked_stems.insert(si);
            hinted_edges.insert(stem.high);
        }
    }
    hold_contour_ends(&mut y_steps, &mut touched, outline, true);
    let any_y = !y_steps.steps.is_empty();

    // Sideways: each upright stem's left edge rounded, its right edge linked.
    let mut touched_x: BTreeSet<usize> = BTreeSet::new();
    let mut x_steps = Steps::default();
    for (si, stem) in gh.stems.iter().enumerate() {
        if stem.kind != StemKind::Vertical {
            continue;
        }
        let Some((&seed, rest)) = points[stem.low].split_first() else {
            continue;
        };
        if touched_x.contains(&seed) || points[stem.high].is_empty() {
            continue;
        }
        x_steps.add(&[seed as i32], op::MDAP_ROUND);
        let rest: Vec<usize> = rest
            .iter()
            .copied()
            .filter(|p| !touched_x.contains(p))
            .collect();
        x_steps.align(&rest);
        touched_x.insert(seed);
        touched_x.extend(rest);
        if link(
            &mut x_steps,
            &mut touched_x,
            plan,
            cvt,
            stem.kind,
            stem.width,
            seed,
            &points[stem.high],
        ) {
            linked_stems.insert(si);
        }
    }
    hold_contour_ends(&mut x_steps, &mut touched_x, outline, false);
    let any_x = !x_steps.steps.is_empty();
    if !any_y && !any_x {
        return (row, None);
    }
    if any_y {
        steps.add(&[], op::SVTCA_Y);
        steps.steps.extend(y_steps.steps);
        steps.add(&[], op::IUP_Y);
    }
    if any_x {
        steps.add(&[], op::SVTCA_X);
        steps.steps.extend(x_steps.steps);
        steps.add(&[], op::IUP_X);
    }
    let (code, stack) = steps.finish();

    let mut zone_rows = row.zones.iter_mut();
    for (i, edge) in gh.edges.iter().enumerate() {
        if edge.zone.is_some()
            && let Some(z) = zone_rows.next()
        {
            z.hinted = hinted_edges.contains(&i);
        }
    }
    for (si, s) in row.stems.iter_mut().enumerate() {
        s.hinted = linked_stems.contains(&si);
    }
    row.instructions = code.len();
    let whole = row.zones.iter().all(|z| z.hinted) && row.stems.iter().all(|s| s.hinted);
    row.state = if whole {
        GlyphHintState::Hinted
    } else {
        GlyphHintState::Partly
    };
    (row, Some(GlyphProgram { code, stack }))
}

/// Place the two ends of every contour (its highest and lowest points, or its
/// rightmost and leftmost) between the hinted edges around them, where no
/// hint has placed them yet.
///
/// `IUP` works on one contour at a time, and it moves a contour whole when
/// hints hold it at one edge alone. The bowl of an `a` is such a contour: its
/// lower edge is a stem's, its upper edge is not. The bowl then moved with
/// its lower edge while the outline around it did not, and the stroke between
/// them grew or shrank by up to a pixel. An end beyond the outermost hinted
/// edge has no edge on its far side, so `IUP` still moves it.
fn hold_contour_ends(
    steps: &mut Steps,
    touched: &mut BTreeSet<usize>,
    outline: &Outline,
    vertical: bool,
) {
    /// Closer than this to a hinted edge, an end is on that edge.
    const ON_EDGE: f64 = 1.0;
    let at = |i: usize| {
        let p = outline.points[i];
        if vertical { p.1 } else { p.0 }
    };
    let edges: Vec<usize> = touched.iter().copied().collect();
    let mut start = 0;
    for &last in &outline.ends {
        let contour = start..last + 1;
        start = last + 1;
        let ends = [
            contour.clone().min_by(|a, b| at(*a).total_cmp(&at(*b))),
            contour.max_by(|a, b| at(*a).total_cmp(&at(*b))),
        ];
        for end in ends.into_iter().flatten() {
            let below = edges
                .iter()
                .copied()
                .filter(|e| at(*e) <= at(end))
                .max_by(|a, b| at(*a).total_cmp(&at(*b)));
            let above = edges
                .iter()
                .copied()
                .filter(|e| at(*e) >= at(end))
                .min_by(|a, b| at(*a).total_cmp(&at(*b)));
            let (Some(below), Some(above)) = (below, above) else {
                continue;
            };
            if touched.contains(&end)
                || at(end) - at(below) <= ON_EDGE
                || at(above) - at(end) <= ON_EDGE
            {
                continue;
            }
            steps.add(&[below as i32], op::SRP1);
            steps.add(&[above as i32], op::SRP2);
            steps.add(&[end as i32], op::IP);
            touched.insert(end);
        }
    }
}

/// Link the far edge `to` of a stem to the point `from` at the stem's shared
/// width, and align the rest of the far edge with it. False when the far
/// edge was not found or is already placed.
#[allow(clippy::too_many_arguments)]
fn link(
    steps: &mut Steps,
    touched: &mut BTreeSet<usize>,
    plan: &HintPlan,
    cvt: &Cvt,
    kind: StemKind,
    width: f64,
    from: usize,
    to: &[usize],
) -> bool {
    let Some((&seed, rest)) = to.split_first() else {
        return false;
    };
    if touched.contains(&seed) {
        return false;
    }
    let Some((index, _)) = cvt.stem_index(plan, kind, width) else {
        return false;
    };
    steps.add(&[from as i32], op::SRP0);
    steps.add(&[seed as i32, index as i32], op::MIRP_LINK);
    let rest: Vec<usize> = rest
        .iter()
        .copied()
        .filter(|p| !touched.contains(p))
        .collect();
    steps.align(&rest);
    touched.insert(seed);
    touched.extend(rest);
    true
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Internal,
        format!("could not read the built font: {e}"),
    )
}

fn write_error(table: &str, e: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Internal, format!("could not write {table}: {e}"))
}

impl HintReport {
    /// The glyph rows in the order that a person reviews them: those that
    /// could not be hinted first, then those hinted in part, then the rest.
    /// Each group is in the font's order.
    pub fn for_review(&self) -> Vec<&GlyphHinting> {
        let mut rows: Vec<&GlyphHinting> = self.glyphs.iter().collect();
        rows.sort_by_key(|g| g.state);
        rows
    }
}

/// A font built and hinted for review: what `font hint check` reports, and
/// the hinted file itself, to draw previews from.
#[derive(Debug, Clone)]
pub struct HintCheck {
    pub report: HintReport,
    pub ttf: Vec<u8>,
}

/// Build the font from `source` into a temporary file, hint it from `font`'s
/// skeletons, and return the report and the hinted font. `progress` receives
/// how many glyphs of how many are hinted (none of none while the font is
/// built). Setting `cancelled` stops the work and gives `None`. The apps run
/// this on a background task.
pub fn check(
    font: &Font,
    source: &std::path::Path,
    cancelled: &std::sync::atomic::AtomicBool,
    progress: &dyn Fn(usize, usize),
) -> Result<Option<HintCheck>> {
    progress(0, 0);
    let dir = tempfile::Builder::new()
        .prefix("loveletter-hint")
        .tempdir()
        .map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot make a temporary folder: {e}"),
            )
        })?;
    let out = dir.path().join("hint.ttf");
    crate::compile(source, &out)?;
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(None);
    }
    let bytes = std::fs::read(&out)
        .map_err(|e| Error::new(ErrorCode::Io, format!("cannot read {}: {e}", out.display())))?;
    Ok(
        hint_with(font, &bytes, cancelled, progress)?
            .map(|(ttf, report)| HintCheck { report, ttf }),
    )
}

/// The sizes a preview draws a glyph at, in pixels per em.
pub const PREVIEW_SIZES: [u16; 4] = [11, 12, 13, 16];
/// How many screen pixels a preview uses for each pixel of the glyph.
pub const PREVIEW_ZOOM: u32 = 5;

/// A glyph of a hinted font drawn at each of [`PREVIEW_SIZES`], as a PNG.
/// The top row shows how the outline falls on the pixels without hints. The
/// bottom row shows where the font's hints place it (skrifa's interpreter
/// runs the TrueType hints in full, in both directions). Every pixel is
/// enlarged [`PREVIEW_ZOOM`] times so that it shows. Dark ink on white, as
/// on paper.
pub fn preview_png(ttf: &[u8], glyph: &str) -> Result<Vec<u8>> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::{DrawSettings, Engine, HintingInstance, HintingOptions, Target};

    let font = FontRef::new(ttf).map_err(read_error)?;
    let post = font.post().map_err(read_error)?;
    let count = font.maxp().map_err(read_error)?.num_glyphs();
    let gid = (0..count)
        .find(|g| {
            post.glyph_name(GlyphId16::new(*g))
                .is_some_and(|n| n == glyph)
        })
        .ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                format!("the built font has no glyph `{glyph}`"),
            )
        })?;
    let gid = GlyphId::new(u32::from(gid));
    let outlines = font.outline_glyphs();
    let outline = outlines.get(gid).ok_or_else(|| {
        Error::new(
            ErrorCode::NotFound,
            format!("the built font has no outline for `{glyph}`"),
        )
    })?;
    let upm = f32::from(font.head().map_err(read_error)?.units_per_em().max(1));
    let (ascent, descent) = {
        let hhea = font.hhea().map_err(read_error)?;
        (
            f32::from(hhea.ascender().to_i16()),
            f32::from(hhea.descender().to_i16()),
        )
    };
    let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let advance = metrics
        .advance_width(gid)
        .unwrap_or(upm / 2.0)
        .max(upm * 0.3);
    let gap = 3.0f32;
    let cell = |ppem: f32| {
        (
            (advance * ppem / upm).ceil() + 2.0 * gap,
            ((ascent - descent) * ppem / upm).ceil() + gap,
        )
    };
    let width: f32 = PREVIEW_SIZES.iter().map(|p| cell(f32::from(*p)).0).sum();
    let row: f32 = PREVIEW_SIZES
        .iter()
        .map(|p| cell(f32::from(*p)).1)
        .fold(0.0, f32::max);
    let (w, h) = ((width as u32).max(1), ((2.0 * row) as u32).max(1));
    // Every cell's outline, in pixels of the small picture (y up), as one
    // scene. The shared rasteriser fills it with true area coverage, and
    // darkens it as the platform's text engine darkens glyphs. These are the
    // pixels that a reader sees, the same that `render text` draws.
    let mut commands = Vec::new();
    let mut x = 0.0f32;
    for ppem in PREVIEW_SIZES {
        let size = f32::from(ppem);
        let (cw, _) = cell(size);
        let hinter = HintingInstance::new(
            &outlines,
            Size::new(size),
            LocationRef::default(),
            HintingOptions {
                engine: Engine::Interpreter,
                target: Target::Mono,
            },
        )
        .map_err(|e| Error::new(ErrorCode::Internal, format!("could not hint: {e}")))?;
        for (r, hinted) in [false, true].into_iter().enumerate() {
            let base = row * r as f32 + (ascent * size / upm).ceil() + gap / 2.0;
            let mut pen = PathPen {
                path: kurbo::BezPath::new(),
                dx: (x + gap).round(),
                base: base.round(),
            };
            let settings = if hinted {
                DrawSettings::hinted(&hinter, false)
            } else {
                DrawSettings::unhinted(Size::new(size), LocationRef::default())
            };
            outline.draw(settings, &mut pen).map_err(|e| {
                Error::new(
                    ErrorCode::Internal,
                    format!("could not draw `{glyph}`: {e}"),
                )
            })?;
            if !pen.path.is_empty() {
                commands.push(loveletter_render::DrawCmd::Fill {
                    path: pen.path,
                    role: loveletter_render::Role::Outline,
                });
            }
        }
        x += cw;
    }
    let scene = loveletter_render::Scene {
        commands,
        frame: kurbo::Rect::new(0.0, -f64::from(h), f64::from(w), 0.0),
        labels: Vec::new(),
        // The cells are drawn a pixel to the unit at 11 to 16 px per em,
        // and darkened as 12 px text is. The darkening curve changes by less
        // than a tenth across those sizes.
        em: 12.0,
    };
    // One pixel to the unit, no margin: the picture is exactly `w` by `h`.
    let small = loveletter_render::rasterize_scaled(&scene, 1.0, 0, true, (0.0, 0.0))?;
    // Enlarge the pixels, nearest neighbour, so each shows as a block.
    let k = PREVIEW_ZOOM;
    let mut big = tiny_skia::Pixmap::new(w * k, h * k)
        .ok_or_else(|| Error::new(ErrorCode::Internal, "could not make the preview"))?;
    let src = small.pixels();
    let dst = big.pixels_mut();
    for y in 0..h * k {
        for x in 0..w * k {
            dst[(y * w * k + x) as usize] = src[((y / k) * w + x / k) as usize];
        }
    }
    big.encode_png().map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("could not encode the preview: {e}"),
        )
    })
}

/// Draws a skrifa outline (pixels, y up) into a scene path at an offset:
/// `dx` pixels right, with its baseline `base` pixels down the picture. The
/// offset is in the scene's units: a pixel each, y up from the picture's top
/// edge, so a point `base` pixels down is at `-base`.
struct PathPen {
    path: kurbo::BezPath,
    dx: f32,
    base: f32,
}

impl PathPen {
    fn at(&self, x: f32, y: f32) -> kurbo::Point {
        kurbo::Point::new(f64::from(self.dx + x), f64::from(y - self.base))
    }
}

impl skrifa::outline::OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at(x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(self.at(cx, cy), self.at(x, y));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path
            .curve_to(self.at(ax, ay), self.at(bx, by), self.at(x, y));
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}
