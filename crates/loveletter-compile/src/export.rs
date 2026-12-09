//! What both apps' File › Export… runs: `font build --out <file>` for one
//! style. The file's format is read off its name (`.ttf`, `.woff2`, `.woff`).
//! The module also gives what the sheet reports afterwards: the size against
//! the budget, and an older copy installed on the system.

use std::path::{Path, PathBuf};

use loveletter_font::{Font, Result};

use crate::BuiltFont;
use crate::installed_copies::InstalledCopy;
use crate::size_budget::SizeReport;
use crate::web_font::WebFormat;

/// The formats that Export offers, in the order that its Format menu lists them.
pub const FORMATS: [ExportFormat; 3] = [
    ExportFormat::TrueType,
    ExportFormat::Web(WebFormat::Woff2),
    ExportFormat::Web(WebFormat::Woff),
];

/// A format that a font is exported as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    TrueType,
    Web(WebFormat),
}

impl ExportFormat {
    /// The format that a file name asks for: a web format by its extension,
    /// else TrueType.
    pub fn of_path(path: &Path) -> ExportFormat {
        WebFormat::of_path(path).map_or(ExportFormat::TrueType, ExportFormat::Web)
    }

    /// The file's extension.
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::TrueType => "ttf",
            ExportFormat::Web(web) => web.extension(),
        }
    }

    /// `path` with this format's extension in place of its font extension
    /// (or added, when it has none).
    pub fn applied_to(self, path: &Path) -> PathBuf {
        let known = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["ttf", "otf", "woff2", "woff"]
                .iter()
                .any(|f| e.eq_ignore_ascii_case(f))
        });
        if known || path.extension().is_none() {
            path.with_extension(self.extension())
        } else {
            let mut name = path.as_os_str().to_owned();
            name.push(".");
            name.push(self.extension());
            PathBuf::from(name)
        }
    }
}

/// An exported font: the file written, the TrueType that it was built as,
/// and what the sheet reports about it.
#[derive(Debug, Clone)]
pub struct Exported {
    /// The file written (`path` is `out`), its glyphs and axes.
    pub built: BuiltFont,
    /// The web format it was written as; `None` for TrueType.
    pub web: Option<WebFormat>,
    /// The TrueType's size, which the budget is for; the same file as
    /// `built` for a TrueType export.
    pub truetype_bytes: u64,
    /// The TrueType's size against the budget, as `font build` reports it.
    pub size: SizeReport,
    /// Older copies of it installed on the system, as `font build` names
    /// them under `installed_older`.
    pub installed: Vec<InstalledCopy>,
}

/// Build `font` (its source at `source`, its folder `root`) to `out`,
/// exactly as `font build --out <out> [--variable] --budget <budget>` does.
/// The result is a TrueType hinted from the skeleton. When `out` names a
/// WOFF2 or WOFF, the result is a web font made from it, and the TrueType is
/// built in the font's `.loveletter` folder.
pub fn export(
    font: &Font,
    root: &Path,
    source: &Path,
    out: &Path,
    variable: bool,
    budget: u64,
) -> Result<Exported> {
    let history = root.join(loveletter_font::session::HISTORY_DIR);
    let web = WebFormat::of_path(out);
    let ttf = match web {
        Some(_) => crate::web_font::truetype_for(&history, out),
        None => out.to_path_buf(),
    };
    let mut built = if variable {
        crate::compile_variable(font, &history.join("variable"), &ttf)?
    } else if font.glyphs.values().any(|g| !g.layers.is_empty()) {
        crate::compile_color(font, &ttf)?
    } else {
        crate::compile(source, &ttf)?
    };
    crate::hinting::hint_file(font, &built.path)?;
    let bytes = std::fs::read(&built.path)?;
    let name = built
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let size = crate::size_budget::size_report(font, &bytes, budget, &name)?;
    let installed = crate::installed_copies::older_installed_copies(&bytes, &built.path);
    if let Some(web) = web {
        built.bytes = crate::web_font::write_web_font(&built.path, out, web)?;
        built.path = out.to_path_buf();
    }
    Ok(Exported {
        built,
        web,
        truetype_bytes: bytes.len() as u64,
        size,
        installed,
    })
}

// Why not the CLI or the UI: only the apps' Format menu uses this rule, and the export
// scenario checks one name. Each other name (none, dotted, in capitals) would cost a UI run.
#[cfg(test)]
mod tests {
    use super::*;

    // The Format menu swaps a typed path's extension by a string rule. The
    // apps' scenario picks a format and reads the path.
    #[test]
    fn a_format_swaps_a_font_extension_and_adds_one_where_there_is_none() {
        let woff2 = ExportFormat::Web(WebFormat::Woff2);
        assert_eq!(
            woff2.applied_to(Path::new("/f/Demo-Regular.ttf")),
            PathBuf::from("/f/Demo-Regular.woff2")
        );
        assert_eq!(
            ExportFormat::TrueType.applied_to(Path::new("/f/Demo.WOFF")),
            PathBuf::from("/f/Demo.ttf")
        );
        assert_eq!(
            woff2.applied_to(Path::new("/f/Demo")),
            PathBuf::from("/f/Demo.woff2")
        );
        assert_eq!(
            woff2.applied_to(Path::new("/f/Demo.v2")),
            PathBuf::from("/f/Demo.v2.woff2")
        );
        assert_eq!(
            ExportFormat::of_path(Path::new("x.Woff2")),
            ExportFormat::Web(WebFormat::Woff2)
        );
        assert_eq!(
            ExportFormat::of_path(Path::new("x.ttf")),
            ExportFormat::TrueType
        );
    }
}
