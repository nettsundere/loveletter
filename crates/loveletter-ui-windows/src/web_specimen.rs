//! The Export Web Specimen sheet: which folder to write the specimen into
//! and which styles it holds (every style of the family at first, or one),
//! then Export. It takes the inputs that `loveletter font specimen --web
//! [--style]` takes, and writes the same folder as the CLI, file for file.
//! When the specimen is written, a dialog says where it went and offers to
//! show it in File Explorer.

use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::panel::{Action, Open, Panel, Part, PathKind};
use crate::shell::{Shell, plain_error};

/// The rows of the sheet, in their order.
const PATH: usize = 0;
const STYLE: usize = 1;

/// Say where the specimen went, and offer to show its page in File
/// Explorer.
fn offer_to_show(shell: &std::rc::Rc<Shell>, page: &Path) {
    let shown = page.to_path_buf();
    let asked = crate::ask::show(
        shell,
        ids::WEB_SPECIMEN_DONE,
        tr!("Web specimen written"),
        &trf!(
            "Open {} in a browser to see the font as readers will. The page warns when its CSS spaces joined letters apart.",
            page.display()
        ),
        vec![
            crate::ask::Answer {
                id: ids::WEB_SPECIMEN_REVEAL,
                caption: tr!("Show in File Explorer").to_owned(),
                act: Some(Box::new(move |_| {
                    // File Explorer opens the folder with the page chosen.
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{}", shown.display()))
                        .spawn();
                })),
            },
            crate::ask::Answer {
                id: ids::WEB_SPECIMEN_OK,
                caption: tr!("OK").to_owned(),
                act: None,
            },
        ],
    );
    if let Err(e) = asked {
        crate::log::line(&format!(
            "the web specimen's dialog could not be shown: {e}"
        ));
    }
}

fn run(shell: &Shell, open: &std::rc::Rc<Open>, styles: &[String]) {
    let out = PathBuf::from(open.text(PATH).trim());
    if out.as_os_str().is_empty() {
        return open.say(tr!("Say which folder to write the specimen into."));
    }
    // The first item is every style; the others are the styles by name.
    let picked = (styles.len() > 1)
        .then(|| open.chosen(STYLE).checked_sub(1))
        .flatten()
        .and_then(|i| styles.get(i).cloned());
    let Some((store, font)) = shell.store_and_font() else {
        return;
    };
    open.offer(0, false);
    open.say(tr!("Writing the specimen\u{2026}"));
    let open = open.clone();
    crate::long_work::off_main(
        shell,
        move || {
            loveletter_compile::web_specimen::write_specimen(&store, &font, picked.as_deref(), &out)
        },
        move |shell, written| {
            open.offer(0, true);
            match written {
                Ok(specimen) => {
                    open.close();
                    let name = specimen
                        .dir()
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    shell.set_last_change(&ids::web_specimen_line(&name));
                    if let Some(shell) = Shell::current() {
                        offer_to_show(&shell, specimen.page());
                    }
                }
                Err(e) => open.say(&plain_error(tr!("Could not export the web specimen"), &e)),
            }
        },
    );
}

/// File › Export Web Specimen…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some((family, style)) =
        shell.of_font(|font| (font.info.family.clone(), font.info.style_name.clone()))
    else {
        shell.set_status(tr!("Open or create a font to export it."));
        return;
    };
    let Some(root) = shell.history_root() else {
        return;
    };
    // Where a specimen goes unless the person says otherwise: beside the
    // font, named after it.
    let proposed = root.join(format!(
        "{}-{}-web",
        family.replace(' ', ""),
        style.replace(' ', "")
    ));
    let styles: Vec<String> = shell
        .family_now()
        .map(|(_, styles, _)| styles)
        .filter(|styles| !styles.is_empty())
        .unwrap_or_else(|| vec![style.clone()]);
    let panel = Panel {
        sheet_id: ids::WEB_SPECIMEN_SHEET,
        title: tr!("Export Web Specimen").to_owned(),
        parts: vec![
            Part::Path {
                caption: tr!("Folder").to_owned(),
                id: ids::WEB_SPECIMEN_PATH,
                button_id: ids::WEB_SPECIMEN_CHOOSE,
                button_caption: tr!("Choose\u{2026}").to_owned(),
                kind: PathKind::Folder,
            },
            Part::Choice {
                caption: tr!("Style").to_owned(),
                id: ids::WEB_SPECIMEN_STYLE,
            },
            Part::Text {
                caption: tr!(
                    "A folder with the font files, the CSS a browser needs and a page of samples: open it in a browser to see the font as readers will."
                )
                .to_owned(),
                id: "",
            },
        ],
        error_id: ids::WEB_SPECIMEN_ERROR,
        actions: vec![Action {
            id: ids::WEB_SPECIMEN_RUN,
            caption: tr!("Export").to_owned(),
            help: String::new(),
        }],
        close_id: ids::WEB_SPECIMEN_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let (listed, chosen) = (styles.clone(), styles);
    let made = crate::panel::show(
        &shell,
        panel,
        move |_, open| {
            open.set_field(PATH, &proposed.display().to_string());
            // A lone font has one style, which the sheet shows but does not
            // offer as a choice.
            let mut titles: Vec<String> = Vec::new();
            if listed.len() > 1 {
                titles.push(ids::web_specimen_every_style(listed.len()));
            }
            titles.extend(listed.iter().cloned());
            open.set_items(STYLE, &titles, 0, listed.len() > 1);
        },
        |_, _, _| {},
        move |shell, open, _| run(shell, open, &chosen),
    );
    if let Err(e) = made {
        crate::log::line(&format!(
            "the Export Web Specimen sheet could not be shown: {e}"
        ));
    }
}
