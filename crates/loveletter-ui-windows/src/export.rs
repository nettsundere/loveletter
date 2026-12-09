//! The Export sheet: where to write the font and as what (TrueType, or a
//! WOFF2 or WOFF web font made from it), then Export. It takes the inputs
//! that `loveletter font build --out --budget` takes, and reads the format
//! off the file's extension, as the command does. After the export, the
//! sheet says how big the file is; over the budget, it also names the
//! feature that made the file so big, as `font build` replies under `size`.

use std::path::{Path, PathBuf};

use loveletter_compile::export::{ExportFormat, FORMATS};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::panel::{Action, Open, Panel, Part, PathKind};
use crate::shell::{Shell, plain_error};

/// The rows of the sheet, in their order.
const PATH: usize = 0;
const FORMAT: usize = 1;
const VARIABLE: usize = 2;
const BUDGET: usize = 3;
const SIZE: usize = 4;

/// The format that the path's extension names.
fn format_of(path: &str) -> usize {
    let picked = ExportFormat::of_path(Path::new(path.trim()));
    FORMATS.iter().position(|f| *f == picked).unwrap_or(0)
}

/// What the export said, for the status line or the sheet.
struct Exported {
    line: String,
    said: String,
    /// Over the budget, or shadowed by an older installed copy: the sheet
    /// stays open with the warning.
    warn: bool,
}

fn export(
    font: &loveletter_font::Font,
    root: &Path,
    source: &Path,
    out: &Path,
    variable: bool,
    budget: u64,
) -> loveletter_font::Result<Exported> {
    let exported = loveletter_compile::export::export(font, root, source, out, variable, budget)?;
    let built = &exported.built;
    let name = built
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let line = if built.axes > 0 {
        ids::export_variable_line(built.glyph_count, built.axes, &name)
    } else {
        ids::export_line(built.glyph_count, &name)
    };
    let report = &exported.size;
    let cause = report.cause.as_deref().and_then(|cause| {
        let f = report.features.iter().find(|f| f.feature == cause)?;
        Some((f.feature.as_str(), f.bytes, f.glyphs, f.share))
    });
    let mut said = ids::export_said(
        &name,
        exported.web.map(|_| (built.bytes, exported.truetype_bytes)),
        report.bytes,
        report.budget,
        report.over_budget,
        cause,
    );
    if let Some(first) = exported.installed.first() {
        said = format!(
            "{said} {}",
            ids::export_installed_older_line(
                &first.family,
                &first.style,
                &first.path,
                &first.version,
                first.built.as_deref(),
                exported.installed.len() - 1,
            )
        );
    }
    Ok(Exported {
        line,
        said,
        warn: report.over_budget || !exported.installed.is_empty(),
    })
}

fn run(shell: &Shell, open: &std::rc::Rc<Open>) {
    let out = PathBuf::from(open.text(PATH).trim());
    if out.as_os_str().is_empty() {
        return open.say(tr!("Say where to write the font."));
    }
    let Ok(budget) = loveletter_compile::size_budget::parse_size(&open.text(BUDGET)) else {
        return open.say(tr!("The size budget must be a size, such as 500 KB."));
    };
    let Some((font, root, source)) = shell.build_source() else {
        return;
    };
    let variable = open.ticked(VARIABLE);
    // The build runs on its own thread, so the window keeps responding; the
    // sheet says that it builds.
    open.offer(0, false);
    open.say(tr!("Exporting\u{2026}"));
    let open = open.clone();
    crate::long_work::off_main(
        shell,
        move || export(&font, &root, &source, &out, variable, budget),
        move |shell, exported| {
            open.offer(0, true);
            match exported {
                Ok(exported) => {
                    shell.set_last_change(&exported.line);
                    // A warning stays where the person already looks.
                    if exported.warn {
                        open.say("");
                        open.set_text(SIZE, &exported.said);
                        open.caption_close(tr!("Close"));
                    } else {
                        open.close();
                        shell.set_status(&exported.said);
                    }
                }
                Err(e) => open.say(&plain_error(tr!("Could not export the font"), &e)),
            }
        },
    );
}

/// File › Export…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    // Where an exported font goes unless the person says otherwise:
    // TrueType, beside the font.
    let Some(proposed) = shell.of_font(|font| {
        (
            font.info.family.replace(' ', ""),
            font.info.style_name.replace(' ', ""),
        )
    }) else {
        shell.set_status(tr!("Open or create a font to export it."));
        return;
    };
    let Some(root) = shell.history_root() else {
        return;
    };
    let proposed = root.join(format!("{}-{}.ttf", proposed.0, proposed.1));
    let panel = Panel {
        sheet_id: ids::EXPORT_SHEET,
        title: tr!("Export Font").to_owned(),
        parts: vec![
            Part::Path {
                caption: tr!("Save as").to_owned(),
                id: ids::EXPORT_PATH,
                button_id: ids::EXPORT_CHOOSE,
                button_caption: tr!("Choose\u{2026}").to_owned(),
                kind: PathKind::Save,
            },
            Part::Choice {
                caption: tr!("Format:").to_owned(),
                id: ids::EXPORT_FORMAT,
            },
            Part::Check {
                caption: tr!("Variable font from every master").to_owned(),
                id: ids::EXPORT_VARIABLE,
            },
            Part::Field {
                caption: tr!("Size budget:").to_owned(),
                id: ids::EXPORT_BUDGET,
                start: ids::export_budget_default(),
                placeholder: String::new(),
                help: String::new(),
            },
            Part::Text {
                caption: String::new(),
                id: ids::EXPORT_SIZE,
            },
        ],
        error_id: ids::EXPORT_ERROR,
        actions: vec![Action {
            id: ids::EXPORT_RUN,
            caption: tr!("Export").to_owned(),
            help: String::new(),
        }],
        close_id: ids::EXPORT_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let made = crate::panel::show(
        &shell,
        panel,
        move |_, open| {
            let path = proposed.display().to_string();
            open.set_field(PATH, &path);
            let titles: Vec<String> = ids::export_format_titles()
                .iter()
                .map(|t| (*t).to_owned())
                .collect();
            open.set_items(FORMAT, &titles, format_of(&path), true);
        },
        // The list shows the path's format; a format chosen gives the path
        // its extension.
        |_, open, part| match part {
            PATH => open.choose(FORMAT, format_of(&open.text(PATH))),
            FORMAT => {
                let Some(picked) = FORMATS.get(open.chosen(FORMAT)) else {
                    return;
                };
                let now = PathBuf::from(open.text(PATH).trim());
                if now.as_os_str().is_empty() {
                    return;
                }
                let then = picked.applied_to(&now);
                if then != now {
                    open.set_field(PATH, &then.display().to_string());
                }
            }
            _ => {}
        },
        |shell, open, _| run(shell, open),
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Export sheet could not be shown: {e}"));
    }
}
