//! Saving and loading fonts as UFO 3 and designspace. Any UFO tool sees valid
//! outlines. loveletter's own data (strokes, pens, status, style, brief) is
//! stored under `com.loveletter.*` lib keys.

mod command_runs;
mod contours;
mod family;
mod glyph_pack;
mod package;
mod proof_family;
mod reading_runs;
mod staged_family;
mod store;
mod style_changes;
mod style_weight;

/// The newest change that the font at `store` has applied, in one line as
/// the web release's stylesheet names it: `#2098 «…» 2026-11-10 12:00`. A
/// change that was undone is not named, because the build does not hold it.
/// `None` when the font has no applied change or its history cannot be
/// read, since a build that cannot say what it came from is still a build.
/// This reads the history only, not the font.
pub fn newest_change_line(store: &store::UfoStore) -> Option<String> {
    let head = loveletter_font::session::Session::newest_applied(store).ok()??;
    let when = std::time::UNIX_EPOCH
        .checked_add(std::time::Duration::from_secs(head.at))
        .and_then(|t| {
            let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
            Some(format_unix_time(secs))
        })
        .unwrap_or_default();
    Some(format!("#{} «{}» {}", head.id, head.summary, when))
}

/// A Unix time as `YYYY-MM-DD HH:MM`, in UTC, without a dependency on a date
/// crate: days since the epoch counted by a cyclic table.
pub fn format_unix_time(secs: u64) -> String {
    let days = secs / 86_400;
    let rest = secs % 86_400;
    let (hour, minute) = (rest / 3_600, rest % 3_600 / 60);
    let (mut year, mut day) = (1970u64, days as i64);
    loop {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let length = if leap { 366 } else { 365 };
        if day < length {
            break;
        }
        day -= length;
        year += 1;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0;
    while day >= months[month] {
        day -= months[month];
        month += 1;
    }
    format!(
        "{year:04}-{:02}-{:02} {hour:02}:{minute:02}",
        month + 1,
        day + 1
    )
}

pub use command_runs::{CommandRun, command_schema};
pub use contours::{contour_to_svg, svg_to_contours};
pub use family::{
    CompareFont, CompareRow, CompareRun, CompareSheetFile, FamilySession, FixApplied, FixRun,
    FixSkipped, JoinedLetters, Kerned, RELEASE_ROW_KIND, ReadingBeforeAfter, ReadingComparison,
    ReadingMisread, ReadingScoreRun, ReadingSetRun, ReadingSetScore, ReadingSheetsAsk,
    ReadingSheetsRun, Rekerned, ReleaseFinding, ReleaseRun, SessionPlace, TextRowRun, TextRowsRun,
    Worked, WorkedOut, cli, step_in_family,
};
pub use proof_family::{ProofFamily, family_style_names, proof_family, proof_family_of};
pub use reading_runs::{
    ReadingAgreementRun, ReadingChangeRun, ReadingFaultRun, ReadingFlipRun, ReadingReadRun,
    ReadingReadsRun, ReadingSetReadRun, ReadingSheetFailedRun, ReadingSheetReadRun,
};
pub use staged_family::{StagedFamily, StyleSaved};
pub use store::{
    FamilyStyle, KerningOfStyle, StyleCarry, StyleKerning, UfoStore, carry_to_family,
    family_takes_policy, format_needed, parse_style_location, style_location_text,
    suggested_style_location,
};
pub use store::{features_from, write_variable_sources};
pub use style_changes::{REMOVED_STYLES, StyleAdded, StyleRemoved, removal};
pub use style_weight::{
    AddedStyle, StyleWeight, add_style_at_weight, weight_change_for, weight_of_style,
};

/// The reverse-domain prefix for every lib key that this crate writes.
pub const LIB_PREFIX: &str = "com.loveletter";
pub const FONT_LIB_KEY: &str = "com.loveletter.font";
pub const GLYPH_LIB_KEY: &str = "com.loveletter.glyph";
/// The key for the version of loveletter's own data that a build needs to
/// read a font. Raise [`FORMAT_VERSION`] whenever something new appears that
/// an older build cannot read or would lose (a new kind of ligature, terminal
/// or stroke, a new op in the history, a lib key that it would drop on save).
/// The older build can then say why it cannot open the font, instead of
/// failing on the value itself.
pub const FORMAT_KEY: &str = "com.loveletter.format";
/// The newest format that this build reads and writes. A font is saved with
/// the oldest format that reads it whole, and never with a format older than
/// the one it was saved with. So a font with nothing newer in it stays open
/// to older builds. Each format adds one thing:
///
/// - 2: kerning that follows the shapes (its state in the font's lib, and
///   `set_auto_kerning` in its history).
/// - 3: a glyph's fraction of its style's pen (`pen_scale` in the glyph's
///   lib, `set_pen_scale` in its history).
/// - 4: alternates (`alternate` in the glyph's lib, the names of stylistic
///   sets in the font's lib, `set_alternate` and `set_feature_name` in its
///   history).
/// - 5: coding ligatures and terminal symbols (the `code` ligature kind,
///   `run_piece` and `terminal_symbol` in the glyph's lib, and the
///   `rectangle` and `polygon` shapes that they are drawn with).
/// - 6: style rules with overshoot set zone by zone (`overshoot_zones`) or
///   with ink traps.
/// - 7: joined pairs marked by eye, and the join weights learned from them
///   (`join_marks` and `join_weights` in the font's lib, `set_join_mark` and
///   `set_join_weights` in its history).
/// - 8: a letter set by hand to join the next one or to stand apart (`joins`
///   in the glyph's lib).
/// - 9: a part drawn from its skeleton (`components` in the glyph's lib). The
///   `.glif` holds the drawing, not the reference, and an older build would
///   drop the reference.
/// - 10: a stroke of a Han kind (`role` heng, shu, pie, na, dian, ti, zhe or
///   gou in the glyph's lib), which an older build cannot read.
/// - 11: vertical setting (`vertical` in the font's lib, `set_vertical` in
///   its history, and the `vert` alternates), which an older build cannot
///   read.
/// - 12: a join mark that records who made it, the correction that implied
///   it and the features of the pair that it rated (`actor`, `implied_by`
///   and `features` in `join_marks`), which an older build would drop.
/// - 13: a frequency list saved with the font (`frequency_list` in the
///   font's lib, `set_frequency_list` in its history), which an older build
///   would drop.
/// - 14: a family change in the first style's history (`remove_style` and
///   `restore_style`: a style taken out of the family and put back), which
///   an older build cannot read.
/// - 15: a reference font marked good or bad for `kern reference`
///   (`reference_marks` in the font's lib, `set_reference_mark` in its
///   history), which an older build would drop.
/// - 16: a stroke that only joins (`role` join in the glyph's lib, which an
///   older build cannot read). Also the join engine that drew the joined
///   forms (`join_engine` in the font's lib, `set_join_engine` in its
///   history), and a joined form edited by hand (`join_form_by_hand` in the
///   glyph's lib); an older build would drop both.
/// - 17: a glyph whose apexes are drawn its own way (`apex` in the glyph's
///   lib, `set_glyph_apex` in its history). An older build cannot read the
///   op, and would drop the setting on save.
/// - 18: a pair kerned by hand that records who kerned it (`kern_marks` in
///   the font's lib, `set_kern_mark` in its history). An older build cannot
///   read the op, and would drop the record on save.
/// - 19: proportional advances and vertical kerning (`proportional` and
///   `vertical_kerning` in the font's lib, `set_proportional` and
///   `set_vertical_kern` in its history). An older build cannot read the
///   ops, and would drop the records on save.
/// - 20: a column pair kerned by hand (`vertical_hand_kerning` in the font's
///   lib, `by_hand` on `set_vertical_kern` in its history). An older build
///   would drop the record and the mark on save.
/// - 21: a style that narrows its strokes where they crowd
///   (`narrow_where_crowded` in its rules). An older build cannot read the
///   rules, and so cannot open the font.
/// - 22: the person's own phrases for the printed sample page
///   (`sample_phrases` in the font's lib, `set_sample_phrases` in its
///   history). An older build cannot read the op, and would drop the
///   phrases on save.
/// - 23: a pen scale that is the most a glyph may be drawn at
///   (`pen_scale_at_most` in the glyph's lib, `at_most` on `set_pen_scale`
///   in its history). An older build cannot read the op, and would drop the
///   mark on save.
/// - 24: outline overrides (`outline_overrides` in the glyph's lib,
///   `set_overrides` in its history). An older build cannot read the op,
///   and would drop the overrides on save.
/// - 25: one pen for the ideographs (`weight_policy` in the font's lib,
///   `set_weight_policy` in its history). An older build cannot read the
///   op, and would drop the choice on save.
/// - 26: the links of the font's makers (`designer_url`, `manufacturer` and
///   `manufacturer_url` on `set_info` in its history). An older build cannot
///   read the op.
/// - 27: a stroke whose width is a pipeline (`pipeline` as the kind of its
///   `width` in the glyph's lib: steps that follow the style's weight,
///   slant and contrast). An older build cannot read the glyph.
/// - 28: a width step for a stretch of the stroke (`within` among a
///   pipeline's steps). An older build cannot read the glyph.
/// - 29: a stroke end that stays without a serif (`bare` as the kind of a
///   `start` or an `end` in the glyph's lib). An older build cannot read
///   the glyph.
/// - 30: a stroke that only decorates (`flourish` as a stroke's role, and
///   the record of what a flourish added or reshaped, `flourish` on the
///   stroke, in the glyph's lib). An older build cannot read the glyph.
/// - 31: a ligature of a word on the grid of a monospace font: its advance
///   is the cell, its drawing spans the cells of its letters, and spacers
///   follow it in a line. Nothing new is stored, and an older build reads
///   every field. But it sets the word in one cell, so the text after a
///   keyword stands inside the keyword (`await d` in an app built before
///   the grid, 2026-11-25). The number tells that build to stop.
pub const FORMAT_VERSION: u32 = 31;

/// A stamp of this crate's sources and the locked dependencies (build.rs):
/// it moves with any change to the code that reads and writes a font's
/// files, with no number raised by hand. `version` reports it, so a result
/// kept between runs and written by this code can name the code that wrote
/// it.
pub const SOURCES: &str = env!("LOVELETTER_FORMAT_SOURCES");
pub const GLYPH_ORDER_KEY: &str = "public.glyphOrder";
/// UFO's own key for OpenType glyph classes (`base`, `mark`, `ligature`,
/// `component`). The compiler reads it to build GDEF and to learn which
/// glyphs its `mark` and `mkmk` lookups apply to.
pub const GLYPH_CATEGORIES_KEY: &str = "public.openTypeCategories";
/// UFO's map from a glyph's name to the name that the built font gives it.
pub const POSTSCRIPT_NAMES_KEY: &str = "public.postscriptNames";

/// Read another font to copy glyphs from (`glyph copy --from`). When the
/// path is not a font that loveletter can copy from, say so in plain words.
pub fn open_font_to_borrow_from(
    path: &std::path::Path,
) -> loveletter_font::Result<loveletter_font::Font> {
    use loveletter_font::FontStore;
    UfoStore::open(path)
        .and_then(|store| store.load())
        .map_err(|e| {
            loveletter_font::Error::new(
                loveletter_font::ErrorCode::NotFound,
                format!("could not open the font to copy from at {}", path.display()),
            )
            .with_detail("reason", e.message)
            .with_hint(
                "Give the path of a loveletter font (.designspace or .ufo); a compiled font has no skeletons to lend.",
            )
        })
}

/// The fonts that a run of many copies borrows from, each read once. A font
/// is kept by the package that it opens to, with the stamp of its files: the
/// times they were last written and their lengths. A copy whose source
/// still has that stamp borrows from the font already read. A source that
/// another process saved meanwhile is read again. Reading a 27,000-glyph
/// source takes about two seconds, so a batch of 258 copies that read it
/// for each copy took seven minutes.
#[derive(Debug, Default)]
pub struct FontsToBorrowFrom {
    read: Vec<BorrowedFont>,
}

#[derive(Debug)]
struct BorrowedFont {
    ufo: std::path::PathBuf,
    stamp: Vec<Option<(std::time::SystemTime, u64)>>,
    font: std::sync::Arc<loveletter_font::Font>,
}

impl FontsToBorrowFrom {
    /// The font at `path`, as [`open_font_to_borrow_from`] reads it: from
    /// memory when it was read before and its files have not moved since.
    pub fn open(
        &mut self,
        path: &std::path::Path,
    ) -> loveletter_font::Result<std::sync::Arc<loveletter_font::Font>> {
        use loveletter_font::FontStore;
        let Ok(store) = UfoStore::open(path) else {
            return open_font_to_borrow_from(path).map(std::sync::Arc::new);
        };
        let stamp: Vec<_> = store
            .stamp_paths()
            .iter()
            .map(|file| {
                let meta = std::fs::metadata(file).ok()?;
                Some((meta.modified().ok()?, meta.len()))
            })
            .collect();
        if let Some(kept) = self
            .read
            .iter()
            .find(|kept| kept.ufo == store.ufo_path() && kept.stamp == stamp)
        {
            return Ok(kept.font.clone());
        }
        let font = std::sync::Arc::new(loveletter_font::timing::timed(
            "copy: read the font to copy from",
            || open_font_to_borrow_from(path),
        )?);
        self.read.retain(|kept| kept.ufo != store.ufo_path());
        self.read.push(BorrowedFont {
            ufo: store.ufo_path().to_owned(),
            stamp,
            font: font.clone(),
        });
        Ok(font)
    }
}

// Why not the CLI or the UI: this reads a number and writes a date; the CLI's
// release test covers the sentence that the date goes into.
#[cfg(test)]
mod time_tests {
    use super::format_unix_time;

    #[test]
    fn a_unix_time_becomes_a_utc_date_and_time() {
        assert_eq!(format_unix_time(0), "1970-01-01 00:00");
        assert_eq!(format_unix_time(1_700_000_000), "2023-11-14 22:13");
        assert_eq!(format_unix_time(951_782_400), "2000-02-29 00:00");
        assert_eq!(format_unix_time(1_767_225_600), "2026-01-01 00:00");
    }
}
