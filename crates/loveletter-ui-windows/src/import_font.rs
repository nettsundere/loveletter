//! The Import Font sheet: a shipping font file (typed, or chosen with the
//! file picker), the folder that the new font goes in, and the font's
//! names in loveletter. These are the inputs that `loveletter font
//! import-ttf <path> --out <dir> --family --style` takes. The import runs
//! off the main thread; Cancel calls it off. The app opens the new font
//! once it is written.

use std::path::PathBuf;
use std::rc::Rc;

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::panel::{Action, Open, Panel, Part, PathKind, field};
use crate::shell::{Shell, plain_error};

/// The rows of the sheet, in their order.
const PATH: usize = 0;
const OUT: usize = 1;
const FAMILY: usize = 2;
const STYLE: usize = 3;

type Importing = BackgroundTask<loveletter_font::Result<Option<loveletter_compile::ImportedTo>>>;

/// The import, followed by the window's tick.
struct Import {
    task: Rc<Importing>,
    open: Rc<Open>,
}

impl crate::long_work::Job for Import {
    fn poll(&mut self, shell: &Shell) -> bool {
        let outcome = match self.task.poll() {
            Polled::Running => return false,
            Polled::Done(outcome) => outcome,
            Polled::Stopped => Ok(None),
        };
        self.open.set_working(None);
        self.open.offer(0, true);
        match outcome {
            Ok(Some(imported)) => {
                self.open.close();
                shell.imported_font(&imported);
            }
            Ok(None) => self.open.say(tr!("Import cancelled")),
            Err(e) => self
                .open
                .say(&plain_error(tr!("Could not import the font"), &e)),
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        self.task.cancel();
        true
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

fn import(shell: &Shell, open: &Rc<Open>) {
    let source = PathBuf::from(open.text(PATH).trim());
    if source.as_os_str().is_empty() {
        return open.say(tr!("Choose the font file to import."));
    }
    let folder = PathBuf::from(open.text(OUT).trim());
    if folder.as_os_str().is_empty() {
        return open.say(tr!("Choose where the new font goes."));
    }
    let family = open.text(FAMILY).trim().to_owned();
    let style = open.text(STYLE).trim().to_owned();
    let task = Rc::new(BackgroundTask::start(move |cancelled| {
        loveletter_compile::import_ttf_to(
            &source,
            &folder,
            (!family.is_empty()).then_some(family.as_str()),
            (!style.is_empty()).then_some(style.as_str()),
            0,
            cancelled,
        )
    }));
    open.say(tr!("Importing\u{2026}"));
    open.offer(0, false);
    let (stopping, told) = (task.clone(), open.clone());
    open.set_working(Some(Box::new(move || {
        stopping.cancel();
        told.say(tr!("Import cancelled"));
        told.offer(0, true);
    })));
    shell.follow_job(Box::new(Import {
        task,
        open: open.clone(),
    }));
}

/// File › Import Font…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let path_part =
        |caption: &str, id: &'static str, button_id: &'static str, kind: PathKind| Part::Path {
            caption: caption.to_owned(),
            id,
            button_id,
            button_caption: tr!("Choose\u{2026}").to_owned(),
            kind,
        };
    let panel = Panel {
        sheet_id: ids::IMPORT_SHEET,
        title: tr!("Import Font").to_owned(),
        parts: vec![
            path_part(
                tr!("Font"),
                ids::IMPORT_PATH,
                ids::IMPORT_CHOOSE,
                PathKind::Open,
            ),
            path_part(
                tr!("Folder"),
                ids::IMPORT_OUT,
                ids::IMPORT_CHOOSE_OUT,
                PathKind::Folder,
            ),
            field(tr!("Family"), ids::IMPORT_FAMILY, ""),
            field(tr!("Style"), ids::IMPORT_STYLE, ""),
        ],
        error_id: ids::IMPORT_ERROR,
        actions: vec![Action {
            id: ids::IMPORT_APPLY,
            caption: tr!("Import").to_owned(),
            help: String::new(),
        }],
        close_id: ids::IMPORT_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let made = crate::panel::show(
        &shell,
        panel,
        |_, _| {},
        |_, _, _| {},
        |shell, open, _| import(shell, open),
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Import Font sheet could not be shown: {e}"));
    }
}
