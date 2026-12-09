//! The New Font sheet: the person enters a family, a style and the folder
//! to write into, then presses Create. These are the three inputs that
//! `loveletter font new` takes, and nothing more. The new font opens in
//! the window in place of the open one.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use loveletter_font::Metrics;
use loveletter_format::UfoStore;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::panel::{Action, Panel, Part};
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The folder that the last new font went into, proposed next time.
    static LAST_FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// The template that `font new` starts from.
const DEFAULT_TEMPLATE: &str = "latin-basic";

/// Where a new font goes unless the person says otherwise: Documents, or
/// home.
fn default_folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let documents = home.join("Documents");
    if documents.is_dir() { documents } else { home }
}

/// What `loveletter font new` does: a font made from the default template.
fn new_font_store(folder: &Path, family: &str, style: &str) -> loveletter_font::Result<UfoStore> {
    let template = loveletter_font::template::builtin(DEFAULT_TEMPLATE)?;
    let font =
        loveletter_font::Font::from_template(family, style, Metrics::default(), Some(&template))?;
    UfoStore::create(folder, &font)
}

/// File › New Font…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let folder = LAST_FOLDER
        .with(|f| f.borrow().clone())
        .unwrap_or_else(default_folder);
    let field = |caption: &str, id: &'static str, start: &str| Part::Field {
        caption: caption.to_owned(),
        id,
        start: start.to_owned(),
        placeholder: String::new(),
        help: String::new(),
    };
    let panel = Panel {
        sheet_id: ids::NEW_FONT_SHEET,
        title: tr!("New Font").to_owned(),
        parts: vec![
            field(
                tr!("Family"),
                ids::NEW_FONT_FAMILY,
                ids::NEW_FONT_DEFAULT_FAMILY,
            ),
            field(
                tr!("Style"),
                ids::NEW_FONT_STYLE,
                ids::NEW_FONT_DEFAULT_STYLE,
            ),
            Part::Path {
                caption: tr!("Folder").to_owned(),
                id: ids::NEW_FONT_FOLDER,
                button_id: ids::NEW_FONT_CHOOSE_FOLDER,
                button_caption: tr!("Choose\u{2026}").to_owned(),
                kind: crate::panel::PathKind::Folder,
            },
        ],
        error_id: ids::NEW_FONT_ERROR,
        actions: vec![Action {
            id: ids::NEW_FONT_CREATE,
            caption: tr!("Create").to_owned(),
            help: String::new(),
        }],
        close_id: ids::NEW_FONT_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let made = crate::panel::show(
        &shell,
        panel,
        move |_, open| open.set_field(2, &folder.display().to_string()),
        |_, _, _| {},
        |shell, open, _| {
            let folder = PathBuf::from(open.text(2).trim());
            let created = new_font_store(&folder, open.text(0).trim(), open.text(1).trim());
            match created {
                Ok(store) => {
                    let path = store
                        .designspace_path()
                        .unwrap_or_else(|| store.ufo_path())
                        .to_path_buf();
                    LAST_FOLDER.with(|f| *f.borrow_mut() = Some(folder));
                    open.close();
                    shell.open_path(&path);
                }
                Err(e) => open.say(&plain_error(tr!("Could not create the font"), &e)),
            }
        },
    );
    if let Err(e) = made {
        crate::log::line(&format!("the New Font sheet could not be shown: {e}"));
    }
}
