//! `font release-check`: what a font foundry's gate checks before a family
//! ships, read off the built files. Each finding names its style, a stable
//! code for agents, what is wrong in plain words, and the command that
//! answers it. The checks are the classes that fontbakery and the font
//! stores ask for: the names and the version agree across the styles, the
//! style bits say what the style name says, the weight class matches the
//! style's place on the Weight axis, the line heights agree between the
//! tables and across the styles, `.notdef` comes first, glyph names are
//! names, marks are marks in `GDEF`, no kern is wild, the licence is stated,
//! and a variable font names its axes in `STAT`.

use std::collections::BTreeMap;

use loveletter_font::{Error, ErrorCode, Result};
use read_fonts::types::{GlyphId16, NameId};
use read_fonts::{FontRef, TableProvider};
use serde::Serialize;

/// One style of the family as built: its name, its TrueType bytes, where
/// it stands on the family's axes, and the glyphs that are marks in its
/// source (a mark attaches to a base by an anchor).
#[derive(Debug, Clone)]
pub struct BuiltStyle {
    pub name: String,
    pub ttf: Vec<u8>,
    pub location: BTreeMap<String, f64>,
    pub marks: Vec<String>,
}

/// One thing that would stop the family at a foundry's gate.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ReleaseFinding {
    pub style: String,
    /// A stable name for the kind of finding, for agents.
    pub code: String,
    pub message: String,
    /// The `loveletter` command that answers it.
    pub fix: String,
}

/// A kern wider than this fraction of the em is a mistake, not a kern.
const WILD_KERN: f64 = 0.25;

/// What was read off one built style, for the checks that compare styles.
struct Read {
    family: Option<String>,
    revision: f64,
    line_height_typo: i32,
}

/// Check every built style of a family. Findings come in the order of the
/// styles, the family-wide ones under the style that differs from the
/// first.
pub fn release_check(styles: &[BuiltStyle]) -> Result<Vec<ReleaseFinding>> {
    let mut findings = Vec::new();
    let mut reads: Vec<(String, Read)> = Vec::new();
    for style in styles {
        let read = check_style(style, &mut findings)?;
        reads.push((style.name.clone(), read));
    }
    if let Some((first_name, first)) = reads.first() {
        for (name, read) in reads.iter().skip(1) {
            if read.family != first.family {
                findings.push(ReleaseFinding {
                    style: name.clone(),
                    code: "family_name_differs".into(),
                    message: format!(
                        "the family is named `{}` here and `{}` in {first_name}",
                        read.family.as_deref().unwrap_or(""),
                        first.family.as_deref().unwrap_or("")
                    ),
                    fix: format!(
                        "font set-info --family \"{}\" --in-style \"{name}\"",
                        first.family.as_deref().unwrap_or("")
                    ),
                });
            }
            if (read.revision - first.revision).abs() > 0.0005 {
                findings.push(ReleaseFinding {
                    style: name.clone(),
                    code: "version_differs".into(),
                    message: format!(
                        "the version is {:.3} here and {:.3} in {first_name}",
                        read.revision, first.revision
                    ),
                    fix: format!("font set-info --version {:.3}", first.revision),
                });
            }
            if read.line_height_typo != first.line_height_typo {
                findings.push(ReleaseFinding {
                    style: name.clone(),
                    code: "line_height_differs".into(),
                    message: format!(
                        "the line height is {} here and {} in {first_name}: text set in one style jumps when it changes to the other",
                        read.line_height_typo, first.line_height_typo
                    ),
                    fix: format!(
                        "font set-metrics --in-style \"{name}\" with the ascender and descender of {first_name}"
                    ),
                });
            }
        }
    }
    Ok(findings)
}

fn check_style(style: &BuiltStyle, findings: &mut Vec<ReleaseFinding>) -> Result<Read> {
    let font = FontRef::new(&style.ttf).map_err(read_error)?;
    let mut finding = |code: &str, message: String, fix: String| {
        findings.push(ReleaseFinding {
            style: style.name.clone(),
            code: code.into(),
            message,
            fix,
        });
    };
    // Names and the licence.
    let name = font.name().map_err(read_error)?;
    let named = |id: NameId| -> Option<String> {
        name.name_record()
            .iter()
            .filter(|r| r.name_id() == id)
            .filter_map(|r| r.string(name.string_data()).ok())
            .map(|s| s.to_string())
            .find(|s| !s.trim().is_empty())
    };
    let family = named(NameId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| named(NameId::FAMILY_NAME));
    for (id, code, what, flag) in [
        (
            NameId::COPYRIGHT_NOTICE,
            "no_copyright",
            "a copyright line",
            "--copyright",
        ),
        (
            NameId::LICENSE_DESCRIPTION,
            "no_license",
            "a licence",
            "--license",
        ),
        (
            NameId::LICENSE_URL,
            "no_license_url",
            "the address of its licence",
            "--license-url",
        ),
    ] {
        if named(id).is_none() {
            finding(
                code,
                format!("the font states {what} nowhere; a font that is shared should"),
                format!(
                    "font release --license ofl (sets all three), or font set-info {flag} \"…\""
                ),
            );
        }
    }
    // The version.
    let head = font.head().map_err(read_error)?;
    let revision = head.font_revision().to_f64();
    if revision < 1.0 {
        finding(
            "version_unset",
            format!("the version is {revision:.3}; a released font starts at 1.000"),
            "font set-info --version 1.0".into(),
        );
    }
    // The style bits, from the style name as the name table states it.
    let os2 = font.os2().map_err(read_error)?;
    let selection = os2.fs_selection();
    let mac = head.mac_style();
    let subfamily = named(NameId::TYPOGRAPHIC_SUBFAMILY_NAME)
        .or_else(|| named(NameId::SUBFAMILY_NAME))
        .unwrap_or_default();
    let says_bold = subfamily.to_lowercase().contains("bold");
    let says_italic =
        subfamily.to_lowercase().contains("italic") || subfamily.to_lowercase().contains("oblique");
    use read_fonts::tables::head::MacStyle;
    use read_fonts::tables::os2::SelectionFlags;
    let bits_bold = selection.contains(SelectionFlags::BOLD) && mac.contains(MacStyle::BOLD);
    let bits_italic = selection.contains(SelectionFlags::ITALIC) && mac.contains(MacStyle::ITALIC);
    let bits_regular = selection.contains(SelectionFlags::REGULAR);
    if bits_bold != says_bold
        || bits_italic != says_italic
        || (bits_regular && (says_bold || says_italic))
        || (!bits_regular && !says_bold && !says_italic)
    {
        finding(
            "style_bits_off",
            format!(
                "the style is named `{subfamily}` but its bits say bold {bits_bold}, italic {bits_italic}, regular {bits_regular}"
            ),
            "font set-info --style with a name that says Bold, Italic or neither; the build sets the bits from it".into(),
        );
    }
    // The weight class against the family's Weight axis.
    if let Some(weight) = style.location.get("Weight") {
        let class = i32::from(os2.us_weight_class());
        if (f64::from(class) - weight).abs() > 0.5 {
            finding(
                "weight_class_off",
                format!(
                    "the weight class is {class} where the style stands at {weight} on the Weight axis"
                ),
                format!(
                    "font set-master --name \"{}\" --location '{{\"Weight\":{class}}}'",
                    style.name
                ),
            );
        }
    }
    // The line heights: the typographic and the hhea metrics must give one
    // line height, or the text's leading depends on the program.
    let hhea = font.hhea().map_err(read_error)?;
    let line_height_typo = i32::from(os2.s_typo_ascender()) - i32::from(os2.s_typo_descender())
        + i32::from(os2.s_typo_line_gap());
    let line_height_hhea = i32::from(hhea.ascender().to_i16())
        - i32::from(hhea.descender().to_i16())
        + i32::from(hhea.line_gap().to_i16());
    if line_height_typo != line_height_hhea {
        finding(
            "line_heights_disagree",
            format!(
                "the typographic metrics give a line height of {line_height_typo} and the hhea metrics {line_height_hhea}"
            ),
            "font set-metrics --ascender … --descender …: the build writes both tables from the lines".into(),
        );
    }
    // Windows takes the line from the clip box unless the font tells it to
    // use the typographic values. The clip box follows the tallest glyph, so
    // without the flag a line is taller on Windows than on the Mac.
    let line_height_win = i32::from(os2.us_win_ascent()) + i32::from(os2.us_win_descent());
    if line_height_win != line_height_typo && !selection.contains(SelectionFlags::USE_TYPO_METRICS)
    {
        finding(
            "windows_line_height_differs",
            format!(
                "Windows sets a line of {line_height_win} where the typographic metrics give {line_height_typo}: the font does not tell Windows to use the typographic metrics"
            ),
            "font build again: the build sets that flag (USE_TYPO_METRICS); report this build if it is still off".into(),
        );
    }
    // Glyph names: `.notdef` first, and every name a name.
    let count = font.maxp().map_err(read_error)?.num_glyphs();
    if let Ok(post) = font.post() {
        match post.glyph_name(GlyphId16::new(0)) {
            Some(".notdef") => {}
            other => finding(
                "notdef_not_first",
                format!("glyph 0 is `{}`, not `.notdef`", other.unwrap_or("unnamed")),
                "font build writes .notdef first; report this build".into(),
            ),
        }
        for id in 0..count {
            if let Some(glyph_name) = post.glyph_name(GlyphId16::new(id))
                && !loveletter_font::is_postscript_name(glyph_name)
            {
                finding(
                    "glyph_name_bad",
                    format!(
                        "`{glyph_name}` is not a glyph name (ASCII, up to 63 characters, starting with a letter, an underscore or a period)"
                    ),
                    format!(
                        "glyph rename {glyph_name} --to <a name of letters, digits, periods and underscores>"
                    ),
                );
            }
        }
    }
    // Marks are marks in GDEF, so the shaper attaches them.
    if !style.marks.is_empty()
        && let Ok(post) = font.post()
    {
        let classes = font
            .gdef()
            .ok()
            .and_then(|gdef| gdef.glyph_class_def().transpose().ok().flatten());
        let mut names: BTreeMap<&str, u16> = BTreeMap::new();
        for id in 0..count {
            if let Some(glyph_name) = post.glyph_name(GlyphId16::new(id)) {
                names.insert(glyph_name, id);
            }
        }
        for mark in &style.marks {
            let Some(&id) = names.get(mark.as_str()) else {
                continue;
            };
            let class = classes.as_ref().map_or(0, |c| c.get(GlyphId16::new(id)));
            if class != 3 {
                finding(
                    "mark_class_missing",
                    format!("`{mark}` is a mark in the source but not in the built font's GDEF"),
                    format!(
                        "glyph set-anchors {mark} with an anchor named for its seat (`_top`); the build classes it from that"
                    ),
                );
            }
        }
    }
    // Kerning: a pair wider than a quarter of the em is a mistake.
    let upm = f64::from(head.units_per_em());
    if let Ok(pairs) = crate::kern_pairs(&style.ttf) {
        for (left, right, value) in pairs {
            if value.abs() > upm * WILD_KERN {
                finding(
                    "kern_pair_wild",
                    format!(
                        "the pair {left}{right} is kerned by {value:.0}, more than a quarter of the em"
                    ),
                    format!("kern delete {left} {right}"),
                );
            }
        }
    }
    // A variable font names its axes for the menus.
    if font.fvar().is_ok() && font.stat().is_err() {
        finding(
            "stat_missing",
            "the font varies along axes that no STAT table names".into(),
            "font build --variable writes STAT; report this build".into(),
        );
    }
    Ok(Read {
        family,
        revision,
        line_height_typo,
    })
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Internal,
        format!("could not read the built font: {e}"),
    )
}
