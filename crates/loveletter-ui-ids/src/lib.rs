//! Accessibility identifiers. Both native UIs set these on their controls and
//! the blackbox driver looks them up, so the contract is checked at compile time.

use loveletter_ui_text::{tr, trf};

pub mod boxes;
pub mod command_controls;
pub mod command_sheet;
pub mod kerning_pairs;
pub use kerning_pairs::{
    MENU_KERNING_PAIRS, PAIRS_BY_HAND, PAIRS_CLEAR_MARK, PAIRS_CLOSE, PAIRS_ERROR, PAIRS_MARK_GOOD,
    PAIRS_SEARCH, PAIRS_SHEET, PAIRS_SUMMARY, PAIRS_TABLE, PAIRS_VERTICAL, pair_row,
};
pub mod surfaces;
pub mod web_release;

// Sentences that a person reads (status lines, the review, the picture
// window's notes) come from the caption table in the app's language.
// Identifiers stay as they are, and so do the values that scenarios compare
// as data (canvas values, and the axis and master lines that the sheets parse
// back). Blackbox runs set the language to English, so scenarios compare
// these sentences as written here.
pub const WINDOW_MAIN: &str = "window-main";
pub const STATUS_LABEL: &str = "status-label";
pub const MENU_PRIMARY: &str = "menu-primary";
/// The primary menu's Keyboard Shortcuts item: the window that lists the
/// shortcuts, as the GNOME HIG asks every app to have one.
pub const MENU_SHORTCUTS: &str = "menu-shortcuts";
/// That window.
pub const SHORTCUTS_WINDOW: &str = "shortcuts-window";
pub const MENU_FILE: &str = "menu-file";
pub const MENU_NEW_FONT: &str = "menu-new-font";
pub const MENU_OPEN: &str = "menu-open";
pub const MENU_OPEN_RECENT: &str = "menu-open-recent";
pub const MENU_CLEAR_RECENT: &str = "menu-clear-recent";
/// The i-th entry of Open Recent, most recent first. Its value is the path.
pub fn recent_item(index: usize) -> String {
    format!("menu-recent-{index}")
}
pub const MENU_QUIT: &str = "menu-quit";
/// Font › More Commands…: the command sheet, a form for each command that
/// has no control of its own (see [`command_sheet`]).
pub const MENU_MORE_COMMANDS: &str = "menu-more-commands";
/// The command sheet itself.
pub const COMMAND_SHEET: &str = "command-sheet";
/// The menu of the commands that the sheet runs, each listed by the first
/// sentence of its description. Its value is the chosen command's title.
pub const COMMAND_SHEET_COMMAND: &str = "command-sheet-command";
/// Under the menu: the chosen command as the CLI names it
/// (`loveletter font info`).
pub const COMMAND_SHEET_NAME: &str = "command-sheet-name";
/// The chosen command's whole description.
pub const COMMAND_SHEET_ABOUT: &str = "command-sheet-about";
/// Run: runs the command with the fields as they are.
pub const COMMAND_SHEET_RUN: &str = "command-sheet-run";
/// Preview, for a command that changes the font: runs it with `--dry-run`,
/// so the reply shows what it would do and nothing is saved.
pub const COMMAND_SHEET_PREVIEW: &str = "command-sheet-preview";
/// Close, or Cancel while a command runs, which stops it.
pub const COMMAND_SHEET_CLOSE: &str = "command-sheet-close";
/// Back in the header of the sheet on Windows, where the sheet is a page of
/// the window: from a command to the list, and from the list to the window.
pub const COMMAND_SHEET_BACK: &str = "command-sheet-back";
/// The line that says what runs, while it runs.
pub const COMMAND_SHEET_PROGRESS: &str = "command-sheet-progress";
/// The reply: rows, tables and pictures, under the fields.
pub const COMMAND_SHEET_REPLY: &str = "command-sheet-reply";
/// The line under the reply: what ran, or what was previewed.
pub const COMMAND_SHEET_STATUS: &str = "command-sheet-status";
/// The next step that the command suggests, or that its error suggests.
pub const COMMAND_SHEET_NEXT_STEP: &str = "command-sheet-next-step";
/// Why the command could not run: a field to fix, or the command's error.
pub const COMMAND_SHEET_ERROR: &str = "command-sheet-error";
pub const MENU_EDIT: &str = "menu-edit";
pub const MENU_UNDO: &str = "menu-undo";
pub const MENU_REDO: &str = "menu-redo";
/// The standard text items of the Edit menu, for the text field being typed
/// in (the preview line, the glyph to edit, a sheet's fields). They never
/// change the font. The same items appear in each field's own context menu.
pub const MENU_CUT: &str = "menu-cut";
pub const MENU_COPY: &str = "menu-copy";
pub const MENU_PASTE: &str = "menu-paste";
pub const MENU_PASTE_MATCH_STYLE: &str = "menu-paste-match-style";
pub const MENU_DELETE: &str = "menu-delete";
pub const MENU_SELECT_ALL: &str = "menu-select-all";
/// The caption of Edit > Undo. It names the change that it takes back ("Undo
/// kern 3334 pairs"), so that nobody undoes more than they see. It is plain
/// "Undo" when there is nothing to undo.
pub fn undo_caption(summary: Option<&str>) -> String {
    match summary {
        Some(summary) => trf!("Undo {}", summary),
        None => tr!("Undo").into(),
    }
}
/// The caption of Edit > Undo in a family of several styles: the change, and
/// the style whose history holds it, since each style keeps its own history.
pub fn undo_caption_in(summary: Option<&str>, style: &str) -> String {
    match summary {
        Some(summary) => trf!("Undo {} in {}", summary, style),
        None => tr!("Undo").into(),
    }
}
/// The caption of Edit > Redo in a family of several styles.
pub fn redo_caption_in(summary: Option<&str>, style: &str) -> String {
    match summary {
        Some(summary) => trf!("Redo {} in {}", summary, style),
        None => tr!("Redo").into(),
    }
}

/// The style switcher in the main window: the family's styles (its
/// designspace sources), first style first, as `font styles` lists them.
/// Choosing one opens that style; the grid, preview and editor follow it.
pub const STYLE_POPUP: &str = "style-popup";
/// "This style only" beside the switcher: the edit scope, shared with the
/// editor's checkbox of the same name.
pub const STYLE_ONLY: &str = "style-only";
/// Shows "Edits stay in Bold" while the scope is this style only, and is
/// empty otherwise, so the main window always shows when edits stay in one
/// style.
pub const EDIT_SCOPE: &str = "edit-scope";
/// Editor: keep this glyph's edits in the open style only, as `--only` does.
/// Off (the default), a skeleton edit reaches every style that draws the
/// glyph the same way.
pub const EDITOR_STYLE_ONLY: &str = "editor-style-only";
/// Editor: draw the glyph the family's way again in the open style, as
/// `glyph match-family` does. Enabled only when the style draws it its own way.
pub const EDITOR_MATCH_FAMILY: &str = "editor-match-family";

/// A row of the glyph grid: name and status, and `own drawing` when the
/// open style draws the glyph its own way (`overridden` in `glyph show`).
pub fn glyph_cell_text(name: &str, status: &str, own_drawing: bool) -> String {
    if own_drawing {
        format!("{name} {status}, {}", tr!("own drawing"))
    } else {
        format!("{name} {status}")
    }
}

/// The last-change line after an edit that reached other styles: the styles
/// that it reached, then each style that kept its own drawing of a glyph.
pub fn carried_line(reached: &[String], kept: &[(String, String)]) -> String {
    let mut parts = Vec::new();
    if !reached.is_empty() {
        parts.push(trf!("Also in {}", reached.join(", ")));
    }
    for (style, glyph) in kept {
        parts.push(trf!("{} keeps its own drawing of {}", style, glyph));
    }
    parts.join("; ")
}

/// The last-change line for an edit that the family would have shared but
/// stayed in one style under "This style only".
pub fn only_line(style: &str) -> String {
    trf!("In {} only", style)
}

/// The main window's scope caption while edits stay in one style.
pub fn edit_scope_line(style: &str) -> String {
    trf!("Edits stay in {}", style)
}

/// The caption of Edit > Redo, naming the change that it puts back.
pub fn redo_caption(summary: Option<&str>) -> String {
    match summary {
        Some(summary) => trf!("Redo {}", summary),
        None => tr!("Redo").into(),
    }
}

/// The Glyph menu: the CLI's operations on whole glyphs, applied to the glyph
/// named in the main window's field. New opens a sheet; the
/// other items act on the field's glyph.
pub const MENU_GLYPH: &str = "menu-glyph";
pub const MENU_GLYPH_NEW: &str = "menu-glyph-new";
pub const MENU_GLYPH_DELETE: &str = "menu-glyph-delete";
/// The question that Delete Glyph asks when other glyphs are built on the
/// glyph, in the cases where `glyph delete` refuses. The person can keep them
/// drawn as they are (`--detach`), delete them too (`--with-dependents`), or
/// cancel.
pub const DELETE_GLYPH_ALERT: &str = "delete-glyph-alert";
pub const DELETE_GLYPH_DETACH: &str = "delete-glyph-detach";
pub const DELETE_GLYPH_WITH_DEPENDENTS: &str = "delete-glyph-with-dependents";
pub const DELETE_GLYPH_CANCEL: &str = "delete-glyph-cancel";
pub const MENU_GLYPH_DERIVE: &str = "menu-glyph-derive";
/// Glyph > Redraw Ligature: redraws the field's ligature from its letters as
/// they are now, as `glyph redraw-ligature` does, in one undo step. The
/// ligature then follows its letters. The menu offers it only for a ligature
/// of letters (not a coding ligature).
pub const MENU_GLYPH_REDRAW_LIGATURE: &str = "menu-glyph-redraw-ligature";
/// Glyph > Draw Left Form: `glyph draw-left-form` on the field's glyph,
/// offered for a Han part with no left form yet. One undo step.
pub const MENU_GLYPH_LEFT_FORM: &str = "menu-glyph-left-form";
/// The status row after Draw Left Form: the form drawn and its part.
pub fn left_form_line(drawn: &loveletter_font::reduced_forms::DrawnForms) -> String {
    match drawn.forms.first() {
        Some(f) => trf!(
            "Drew {}, the left form of {}; the characters with it on their left use it now",
            f.form,
            f.part.map_or_else(|| f.of.clone(), String::from)
        ),
        None => review_nothing().to_owned(),
    }
}
/// Glyph > Draw Wide Form: `glyph draw-wide-form` on the field's glyph,
/// offered for a Han part with no form for the top yet. One undo step.
pub const MENU_GLYPH_WIDE_FORM: &str = "menu-glyph-wide-form";
/// The status row after Draw Wide Form: the form drawn and its part.
pub fn wide_form_line(drawn: &loveletter_font::reduced_forms::DrawnForms) -> String {
    match drawn.forms.first() {
        Some(f) => trf!(
            "Drew {}, the wide form of {}; the characters with it in a stack use it now",
            f.form,
            f.part.map_or_else(|| f.of.clone(), String::from)
        ),
        None => review_nothing().to_owned(),
    }
}
/// Glyph > Add Flourish: `glyph flourish` on the field's glyph, with the
/// kind that fits it (a canopy for a capital, an under-sweep for a letter
/// with a turn under the baseline, a longer bar for a letter with a free
/// crossbar). It is offered while the glyph takes a flourish that it does
/// not have yet. One undo step.
pub const MENU_GLYPH_FLOURISH: &str = "menu-glyph-flourish";
/// Glyph > Remove Flourish: `glyph flourish --remove` on the field's glyph,
/// offered while one of its strokes carries a flourish. One undo step.
pub const MENU_GLYPH_REMOVE_FLOURISH: &str = "menu-glyph-remove-flourish";
/// The status row after Add Flourish or Remove Flourish: the flourish that
/// the glyph was given, the glyph that it was taken off, or why the glyph
/// was left as it is.
pub fn flourish_line(done: &loveletter_font::flourish::Flourished) -> String {
    use loveletter_font::FlourishKind;
    if let Some(f) = done.flourished.first() {
        match f.kind {
            FlourishKind::Canopy => trf!("Gave {} a canopy", f.glyph),
            FlourishKind::Undersweep => trf!("Gave {} an under-sweep", f.glyph),
            FlourishKind::Bar => trf!("Gave {} a longer bar", f.glyph),
        }
    } else if let Some(f) = done.removed.first() {
        trf!("Took the flourish off {}", f.glyph)
    } else if let Some(skipped) = done.skipped.first() {
        trf!(
            "{} was left as it is: {}",
            skipped.glyph,
            loveletter_ui_text::message(&skipped.reason)
        )
    } else if let Some(name) = done.unchanged.first() {
        trf!("{} is already drawn that way", name)
    } else {
        review_nothing().to_owned()
    }
}
/// The status row after Redraw Ligature: redrawn, already drawn that way, or
/// left as it is, with the reason.
pub fn redraw_ligature_line(redraw: &loveletter_font::compose::Redraw) -> String {
    if let Some(name) = redraw.redrawn.first() {
        trf!("Redrew {} from its letters; it follows them now", name)
    } else if let Some(name) = redraw.unchanged.first() {
        trf!("{} is already drawn from its letters", name)
    } else if let Some(kept) = redraw.kept.first() {
        trf!(
            "{} was left as it is: {}",
            kept.glyph,
            loveletter_ui_text::message(&kept.reason)
        )
    } else {
        review_nothing().to_owned()
    }
}
pub const MENU_GLYPH_DERIVE_ALL: &str = "menu-glyph-derive-all";
pub const MENU_GLYPH_ADVANCE: &str = "menu-glyph-advance";
pub const MENU_GLYPH_SIDEBEARINGS: &str = "menu-glyph-sidebearings";
pub const MENU_GLYPH_TRANSFORM: &str = "menu-glyph-transform";
pub const MENU_GLYPH_APERTURE: &str = "menu-glyph-aperture";
/// Font > Marks… and Glyph > Marks in Glyph…: shapes that the font owns and
/// places by reference, as `font mark` and `glyph place-mark` take them.
pub const MENU_FONT_MARKS: &str = "menu-font-marks";
/// Font > Kerning Groups…: the groups that `group list` lists, each one's
/// members, and Set, which writes a group as `group set` does.
pub const MENU_KERNING_GROUPS: &str = "menu-kerning-groups";
pub const GROUPS_SHEET: &str = "groups-sheet";
/// The groups, with "New group" first.
pub const GROUPS_GROUP: &str = "groups-group";
pub const GROUPS_NAME: &str = "groups-name";
/// The members, separated by spaces.
pub const GROUPS_MEMBERS: &str = "groups-members";
pub const GROUPS_SET: &str = "groups-set";
pub const GROUPS_CANCEL: &str = "groups-cancel";
pub const GROUPS_ERROR: &str = "groups-error";
/// The members as the Members field shows them: separated by spaces.
pub fn group_members_text(members: &[String]) -> String {
    members.join(" ")
}
/// The members that the Members field holds, in its order.
pub fn group_members_of(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}
/// The last-change line after Set: the group and its members, or that it
/// was deleted.
pub fn group_set_line(name: &str, members: &[String]) -> String {
    if members.is_empty() {
        trf!("Group {} deleted", name)
    } else {
        trf!("Group {} set: {}", name, members.join(" "))
    }
}
pub const MENU_GLYPH_MARKS: &str = "menu-glyph-marks";
/// The "New Glyph" sheet: a name, an optional code point, an advance.
pub const NEW_GLYPH_SHEET: &str = "new-glyph-sheet";
pub const NEW_GLYPH_NAME: &str = "new-glyph-name";
pub const NEW_GLYPH_UNICODE: &str = "new-glyph-unicode";
pub const NEW_GLYPH_ADVANCE: &str = "new-glyph-advance";
pub const NEW_GLYPH_LIGATURE_OF: &str = "new-glyph-ligature-of";
pub const NEW_GLYPH_CREATE: &str = "new-glyph-create";
pub const NEW_GLYPH_CANCEL: &str = "new-glyph-cancel";
pub const NEW_GLYPH_ERROR: &str = "new-glyph-error";

/// The "New Font" sheet and its controls. Family and style name the font;
/// the folder is where `<Family>.designspace` and the UFO are written, exactly
/// as `loveletter font new <folder>` does.
pub const NEW_FONT_SHEET: &str = "new-font-sheet";
pub const NEW_FONT_FAMILY: &str = "new-font-family";
pub const NEW_FONT_STYLE: &str = "new-font-style";
pub const NEW_FONT_FOLDER: &str = "new-font-folder";
pub const NEW_FONT_CHOOSE_FOLDER: &str = "new-font-choose-folder";
pub const NEW_FONT_CREATE: &str = "new-font-create";
pub const NEW_FONT_CANCEL: &str = "new-font-cancel";
/// Plain-language reason the last Create was refused; empty when there is none.
pub const NEW_FONT_ERROR: &str = "new-font-error";
/// What the sheet proposes before the user types anything.
pub const NEW_FONT_DEFAULT_FAMILY: &str = "Untitled";
pub const NEW_FONT_DEFAULT_STYLE: &str = "Regular";

/// Export: build a TrueType file from the font. One path, then Export.
pub const MENU_EXPORT: &str = "menu-export";
pub const EXPORT_SHEET: &str = "export-sheet";
pub const EXPORT_PATH: &str = "export-path";
pub const EXPORT_CHOOSE: &str = "export-choose";
pub const EXPORT_RUN: &str = "export-run";
pub const EXPORT_CANCEL: &str = "export-cancel";
pub const EXPORT_ERROR: &str = "export-error";
/// Build every master into one variable font.
pub const EXPORT_VARIABLE: &str = "export-variable";
/// The last-change line after an export, the same on every surface.
pub fn export_line(glyphs: u16, file_name: &str) -> String {
    trf!("Exported {} glyphs to {}", glyphs, file_name)
}
pub fn export_variable_line(glyphs: u16, axes: u16, file_name: &str) -> String {
    trf!(
        "Exported {} glyphs on {} axes to {}",
        glyphs,
        axes,
        file_name
    )
}
/// File > Export Web Specimen…: what `font specimen --web <folder>` writes.
pub const MENU_WEB_SPECIMEN: &str = "menu-web-specimen";
pub const WEB_SPECIMEN_SHEET: &str = "web-specimen-sheet";
pub const WEB_SPECIMEN_PATH: &str = "web-specimen-path";
pub const WEB_SPECIMEN_CHOOSE: &str = "web-specimen-choose";
pub const WEB_SPECIMEN_RUN: &str = "web-specimen-run";
pub const WEB_SPECIMEN_CANCEL: &str = "web-specimen-cancel";
pub const WEB_SPECIMEN_ERROR: &str = "web-specimen-error";
/// Which styles the specimen holds: every style of the family (the first
/// item, chosen by default), or one, as `font specimen --web --style` takes.
pub const WEB_SPECIMEN_STYLE: &str = "web-specimen-style";
/// The style picker's first item: every style of the family, `count` of them.
pub fn web_specimen_every_style(count: usize) -> String {
    trf!("Every style ({})", count)
}
/// The alert that tells where the specimen was written and offers to show it.
pub const WEB_SPECIMEN_DONE: &str = "web-specimen-done";
pub const WEB_SPECIMEN_REVEAL: &str = "web-specimen-reveal";
pub const WEB_SPECIMEN_OK: &str = "web-specimen-ok";
pub fn web_specimen_line(folder_name: &str) -> String {
    trf!("Wrote the web specimen to {}", folder_name)
}
/// File > Release for the Web…: every style cut down to the characters that
/// a site needs, written as WOFF2 with its stylesheet, as `font release-web`
/// writes it. [`web_release`] describes what the sheet shows.
pub const MENU_RELEASE_WEB: &str = "menu-release-web";
pub const RELEASE_WEB_SHEET: &str = "release-web-sheet";
/// A check box for each language that the release knows, as
/// `--languages` takes them.
pub const RELEASE_WEB_LANGUAGE_EN: &str = "release-web-language-en";
pub const RELEASE_WEB_LANGUAGE_RU: &str = "release-web-language-ru";
pub const RELEASE_WEB_LANGUAGE_ZH_HANS: &str = "release-web-language-zh-hans";
/// More characters to keep, typed (`--characters`).
pub const RELEASE_WEB_CHARACTERS: &str = "release-web-characters";
/// A site's folder or page whose text says which characters to keep
/// (`--characters-from`), with Choose….
pub const RELEASE_WEB_PAGES: &str = "release-web-pages";
pub const RELEASE_WEB_PAGES_CHOOSE: &str = "release-web-pages-choose";
/// The folder to write into (`--out`), with Choose….
pub const RELEASE_WEB_PATH: &str = "release-web-path";
pub const RELEASE_WEB_CHOOSE: &str = "release-web-choose";
/// Split the Han characters into slices (`--slices`).
pub const RELEASE_WEB_SLICES: &str = "release-web-slices";
/// The word for the face of the other characters, as `--the-rest` takes it:
/// with a word here, the release also writes the characters that the cut
/// leaves out, one more file per style, in a face named after the word.
pub const RELEASE_WEB_THE_REST: &str = "release-web-the-rest";
/// The bar that fills as the styles are built and cut; present only while
/// the release runs.
pub const RELEASE_WEB_PROGRESS: &str = "release-web-progress";
/// What the sheet is doing, what it wrote, or why it refused.
pub const RELEASE_WEB_STATUS: &str = "release-web-status";
/// The reply as a table: a row for each style.
pub const RELEASE_WEB_TABLE: &str = "release-web-table";
pub const RELEASE_WEB_RUN: &str = "release-web-run";
/// Cancel: stops a running release, else closes the sheet (Done once the
/// release is written).
pub const RELEASE_WEB_CANCEL: &str = "release-web-cancel";
/// File > Print Sample Page… (Cmd-P, Ctrl-P): the platform's print dialog
/// with the pages that `print sample` sets, so the person picks any printer
/// that the system knows.
pub const MENU_PRINT_SAMPLE: &str = "menu-print-sample";
/// In the print dialog, the Sample Page part: whether the phrases are set in
/// lines or in columns (`print sample --vertical`). On macOS it is a popup,
/// whose value is [`print_sample_setting`].
pub const PRINT_SAMPLE_SETTING: &str = "print-sample-setting";
pub fn print_sample_setting(vertical: bool) -> String {
    if vertical {
        tr!("Columns").into()
    } else {
        tr!("Lines").into()
    }
}
/// On Linux, the choice is two linked buttons, as GNOME offers a choice of
/// two: Lines and Columns, one of them pressed.
pub const PRINT_SAMPLE_LINES: &str = "print-sample-lines";
pub const PRINT_SAMPLE_COLUMNS: &str = "print-sample-columns";
/// Which styles the pages set: every style of the family (the first item,
/// chosen by default), or one, as `print sample --styles` takes. Its items
/// are [`print_sample_every_style`] and the style names. A lone font has one
/// style, which the choice shows but does not offer.
pub const PRINT_SAMPLE_STYLE: &str = "print-sample-style";
/// The style choice's first item: every style of the family, `count` of
/// them, in the same words as the web specimen's choice.
pub fn print_sample_every_style(count: usize) -> String {
    web_specimen_every_style(count)
}
/// How many pages the chosen setting and style print, as
/// [`print_sample_pages`] says it: the number of `pages` that `print sample`
/// replies.
pub const PRINT_SAMPLE_SUMMARY: &str = "print-sample-summary";
pub fn print_sample_pages(pages: usize) -> String {
    match pages {
        1 => tr!("1 page").into(),
        n => trf!("{} pages", n),
    }
}
/// The summary's value: how many pages, on which paper (`A4`, `US Letter`
/// or its size in millimetres).
pub fn print_sample_summary(pages: usize, paper: &str) -> String {
    trf!("{}, {}", print_sample_pages(pages), paper)
}
/// The summary's value while the pages are set again for another paper
/// that the person chose in the dialog, as `print sample --paper` sets them.
pub fn print_sample_preparing(paper: &str) -> String {
    trf!("Setting the pages for {}\u{2026}", paper)
}
/// What `print sample` replies as `note` for the chosen setting (a page in
/// columns for a font that draws nothing read in columns), or empty.
pub const PRINT_SAMPLE_NOTE: &str = "print-sample-note";
/// The last-change line after the pages went to the printer.
pub fn print_sample_line(pages: usize) -> String {
    trf!(
        "Sent the sample page to print: {}",
        print_sample_pages(pages)
    )
}
/// The status line after the pages went to a printer that reports
/// something that keeps the job from printing, as `print sample --printer`
/// says it: the printer's name and what it reports, each part already in
/// the apps' language.
pub fn print_sample_waits(printer: &str, troubles: &[String]) -> String {
    trf!(
        "The job waits, because {} reports: {}. It prints once that is fixed.",
        printer,
        troubles.join("; ")
    )
}
/// File > Sample Page Phrases…: the font's own phrases, one per line, as
/// `print phrases --set` keeps them. Empty returns the page to the built-in
/// phrases, as `print phrases --clear` does.
pub const MENU_SAMPLE_PHRASES: &str = "menu-sample-phrases";
pub const SAMPLE_PHRASES_SHEET: &str = "sample-phrases-sheet";
pub const SAMPLE_PHRASES_TEXT: &str = "sample-phrases-text";
/// The built-in phrases that the page sets while the list is empty.
pub const SAMPLE_PHRASES_BUILT_IN: &str = "sample-phrases-built-in";
pub const SAMPLE_PHRASES_SAVE: &str = "sample-phrases-save";
pub const SAMPLE_PHRASES_CANCEL: &str = "sample-phrases-cancel";
pub const SAMPLE_PHRASES_ERROR: &str = "sample-phrases-error";
/// The line under the phrases: the built-in phrases, which the page sets
/// while the list is empty.
pub fn sample_phrases_built_in(phrases: &[String]) -> String {
    trf!("Built-in: {}", phrases.join(" · "))
}
/// Apply the style `font suggest` proposes, in one undo step.
pub const MENU_APPLY_SUGGESTION: &str = "menu-apply-suggestion";
/// Kern every pair from the shapes, in one undo step.
pub const MENU_AUTO_KERN: &str = "menu-auto-kern";
/// The sheet that Auto Kern shows while it works out the pairs off the main
/// thread. It shows what the work is doing, a moving bar, and Cancel. Until
/// the font is being written, Cancel leaves the font as it was.
pub const AUTO_KERN_SHEET: &str = "auto-kern-sheet";
pub const AUTO_KERN_PROGRESS: &str = "auto-kern-progress";
pub const AUTO_KERN_CANCEL: &str = "auto-kern-cancel";
/// What the Auto Kern sheet shows that it is doing: working out the pairs,
/// then writing the font.
pub fn auto_kern_progress_line(writing: bool) -> String {
    if writing {
        writing_font_line()
    } else {
        tr!("Kerning the pairs\u{2026}").to_owned()
    }
}
/// The status line after Cancel in the Auto Kern sheet.
pub fn auto_kern_cancelled_line() -> String {
    tr!("Auto Kern was cancelled: the font is as it was").to_owned()
}
/// What a sheet for long work shows once the work is writing the font, when
/// Cancel no longer has an effect.
pub fn writing_font_line() -> String {
    tr!("Writing the font\u{2026}").to_owned()
}
/// The last-change line after an automatic kerning run. It reports the pairs
/// kerned, how many pairs set by hand the run left as they were (`kern auto`'s
/// `kept`), and how many ideographs and marks of Han text it left out,
/// because Han is set solid on the em (`kern auto`'s `left_out.glyphs`).
pub fn kern_line(pairs: usize, kept: usize, left_out: usize) -> String {
    let line = if kept == 0 {
        trf!("Kerned {} pairs", pairs)
    } else {
        trf!("Kerned {} pairs; kept {} set by hand", pairs, kept)
    };
    with_han_left_out(line, left_out)
}

/// The status line when a kerning run has nothing to kern, with the
/// ideographs and marks of Han text that it left out, if any.
pub fn nothing_to_kern_line(left_out: usize) -> String {
    if left_out == 0 {
        tr!("Nothing needs kerning.").to_owned()
    } else {
        trf!(
            "Nothing needs kerning; left out {} ideographs and marks of Han text: Han is set solid on the em",
            left_out
        )
    }
}

/// A kerning line, followed by the ideographs and marks of Han text that the
/// run left out, if any.
fn with_han_left_out(line: String, left_out: usize) -> String {
    if left_out == 0 {
        line
    } else {
        format!(
            "{line}; {}",
            trf!(
                "left out {} ideographs and marks of Han text: Han is set solid on the em",
                left_out
            )
        )
    }
}
/// Font > Auto Kern from Words: what `kern auto --words` does.
pub const MENU_AUTO_KERN_WORDS: &str = "menu-auto-kern-words";
/// The last-change line after Auto Kern from Words.
pub fn kern_words_line(pairs: usize, moved: usize, dropped: usize, left_out: usize) -> String {
    with_han_left_out(
        trf!(
            "Kerned {} pairs from words; moved {} sides; left out {} pairs no word shows",
            pairs,
            moved,
            dropped
        ),
        left_out,
    )
}
/// Put the agent briefing (`prompt`) on the clipboard.
pub const MENU_COPY_BRIEFING: &str = "menu-copy-briefing";
/// The last-change line after the briefing was copied.
pub fn briefing_copied() -> &'static str {
    tr!("Agent briefing copied")
}

/// The glyph editor. Opened for the glyph named in the main window's field.
pub const EDITOR_GLYPH_FIELD: &str = "editor-glyph-field";
pub const EDITOR_OPEN: &str = "editor-open";
pub const EDITOR_WINDOW: &str = "editor-window";
/// The canvas. Its accessible value is `editor:<glyph>:<outline sha>`.
pub const EDITOR_VIEW: &str = "editor-view";
pub fn editor_value(glyph: &str, outline_sha: &str) -> String {
    format!("editor:{glyph}:{outline_sha}")
}
/// The same value, tagged when a tracing image or reference outline is shown,
/// so that a test can see that the editor drew the background and foreground
/// that the CLI set.
pub fn editor_value_with_refs(
    glyph: &str,
    outline_sha: &str,
    background: bool,
    foreground: bool,
) -> String {
    let mut v = editor_value(glyph, outline_sha);
    if background {
        v.push_str(":bg");
    }
    if foreground {
        v.push_str(":fg");
    }
    v
}
/// A draggable point of the skeleton (or outline): `handle-<stroke>-<n>`,
/// value `x,y` in font units. On-curve points and Bézier control points are
/// handles alike, numbered in path order. Press one to select it. The arrow
/// keys move the selection by 1 unit, by 10 with Shift, and by 100 with the
/// primary modifier. An on-curve point carries the controls beside it; with
/// Alt held, it moves alone.
pub fn handle_id(stroke_or_contour: &str, index: usize) -> String {
    format!("handle-{stroke_or_contour}-{index}")
}
/// What a screen reader announces for a handle of the skeleton: which point
/// of which stroke it is. Its value is where it stands.
pub fn handle_name(on_curve: bool, stroke: usize, index: usize) -> String {
    if on_curve {
        trf!("Point {} of path {}", index + 1, stroke + 1)
    } else {
        trf!("Control point {} of path {}", index + 1, stroke + 1)
    }
}
/// What a screen reader announces for a handle of a skeleton stroke: the
/// point, and the stroke by its role and, when the glyph draws more than one
/// stroke with that role, its place among them. `role` is the role's English
/// word (the font crate's `StrokeRole::word`).
pub fn stroke_handle_name(
    role: &str,
    ordinal: usize,
    of_role: usize,
    on_curve: bool,
    index: usize,
) -> String {
    let point = if on_curve {
        trf!("Point {}", index + 1)
    } else {
        trf!("Control point {}", index + 1)
    };
    let role = stroke_role_caption(role);
    if of_role <= 1 {
        trf!("{} of the {} stroke", point, role)
    } else {
        trf!(
            "{} of stroke {} of {}, the {}",
            point,
            ordinal,
            of_role,
            role
        )
    }
}

/// The points of the drawn outline on the editor canvas, in one group under
/// the canvas. The group holds every on-curve point of the outline, contour
/// by contour in the order in which the outline runs, each point followed
/// by the handles of the curves at it, and then a marker for each stale
/// correction. The outline points are smaller than the skeleton's handles
/// and drawn as squares; a point that a correction moves is filled, and a
/// stale correction is a triangle. A correction is an outline override
/// (`glyph override`). The group's value counts them, as
/// [`outline_points_value`] words it. View > Show Outline Points shows or
/// hides the group.
pub const EDITOR_OUTLINE_POINTS: &str = "editor-outline-points";
/// View > Show Outline Points (Shift-Command-O): whether the canvas shows the
/// points of the drawn outline beside the skeleton's handles. It is ticked
/// while they show, and it is offered while the editor shows a glyph that
/// strokes draw. The points show whenever the app starts.
pub const EDITOR_SHOW_OUTLINE_POINTS: &str = "editor-show-outline-points";
/// Glyph > Clear Outline Corrections: take away every correction of the
/// glyph named in the main window's field, as `glyph override clear` does,
/// in one undo step. It is offered only while that glyph has corrections.
pub const MENU_GLYPH_CLEAR_CORRECTIONS: &str = "menu-glyph-clear-corrections";
/// Glyph > Absorb Outline Overrides: take the glyph's outline corrections
/// into its skeleton, as `glyph override absorb` does. It is offered only
/// while the glyph in the main window's field has corrections.
pub const MENU_GLYPH_ABSORB: &str = "menu-glyph-absorb";
/// Glyph > Fit Skeleton to Outline: find the skeleton that draws the glyph's
/// baked outline, as `glyph fit-skeleton` does. It is offered only while the
/// glyph is baked.
pub const MENU_GLYPH_FIT_SKELETON: &str = "menu-glyph-fit-skeleton";
/// An on-curve point of the drawn outline: the `point`th of contour
/// `contour`, both from 0, as `glyph override list --points` numbers them.
/// Its value is where it stands, `x,y`. Press it to select it. The arrow
/// keys then move it by 1 unit, by 10 with Shift and by 100 with the primary
/// modifier, each move one change that `glyph override add` would make.
/// Delete clears the corrections at the point.
pub fn outline_point_id(contour: usize, point: usize) -> String {
    format!("outline-point-{contour}-{point}")
}
/// A handle of an outline point: of the curve that arrives at the point
/// (`in`) or leaves it (`out`). Its value is where it stands, `x,y`, and it
/// moves as the point does.
pub fn outline_handle_id(
    contour: usize,
    point: usize,
    handle: loveletter_font::OverrideHandle,
) -> String {
    format!("outline-handle-{contour}-{point}-{}", handle.word())
}
/// The marker of a stale correction, by the correction's number: it moves no
/// point, so it stands where its anchor lies now. Delete clears it.
pub fn outline_correction_id(id: u32) -> String {
    format!("outline-correction-{id}")
}
/// The value of an outline point or handle: `x,y` in font units, to a
/// hundredth, as `glyph override list --points` gives `at`.
pub fn outline_point_value(at: [f64; 2]) -> String {
    format!("{},{}", at[0], at[1])
}
/// The value of the group of outline points: how many points it shows, how
/// many corrections the glyph has, and how many of them are stale.
pub fn outline_points_value(points: usize, corrections: usize, stale: usize) -> String {
    trf!(
        "points: {}, corrections: {}, stale: {}",
        points,
        corrections,
        stale
    )
}
/// Where on its stroke an outline point lies, in words: `on the left side of
/// stem, 25% along`, or `at the start of stem`.
fn outline_place(p: &loveletter_font::outline_overrides::OutlinePoint) -> Option<String> {
    use loveletter_font::OverrideSide;
    let (stroke, side) = (p.stroke.as_deref()?, p.side?);
    let along = (p.t.unwrap_or(0.0) * 100.0).round();
    Some(match side {
        OverrideSide::Left => trf!("on the left side of {}, {}% along", stroke, along),
        OverrideSide::Right => trf!("on the right side of {}, {}% along", stroke, along),
        OverrideSide::Start => trf!("at the start of {}", stroke),
        OverrideSide::End => trf!("at the end of {}", stroke),
    })
}
/// A move in units, in words: `moved 5 units right, 3 units up`. Nothing
/// for no move.
fn moved_words(by: [f64; 2]) -> Option<String> {
    let units = |v: f64| (v.abs() * 100.0).round() / 100.0;
    let mut parts = Vec::new();
    if by[0] >= 0.005 {
        parts.push(trf!("{} units right", units(by[0])));
    } else if by[0] <= -0.005 {
        parts.push(trf!("{} units left", units(by[0])));
    }
    if by[1] >= 0.005 {
        parts.push(trf!("{} units up", units(by[1])));
    } else if by[1] <= -0.005 {
        parts.push(trf!("{} units down", units(by[1])));
    }
    if parts.is_empty() {
        return None;
    }
    Some(trf!("moved {}", parts.join(", ")))
}
/// What a screen reader announces for an outline point: which point of which
/// contour it is, where on its stroke it lies, and how far a correction
/// moves it (`Outline point 4 of path 1, on the left side of stem, 25%
/// along, moved 5 units right`). Its value is where it stands.
pub fn outline_point_name(p: &loveletter_font::outline_overrides::OutlinePoint) -> String {
    let mut parts = vec![trf!(
        "Outline point {} of path {}",
        p.point + 1,
        p.contour + 1
    )];
    parts.extend(outline_place(p));
    if let Some(m) = p.moves.iter().find(|m| m.handle.is_none()) {
        parts.extend(moved_words(m.by));
    }
    parts.join(", ")
}
/// What a screen reader announces for a handle of an outline point: which
/// handle of which point it is, and how far a correction moves the handle.
pub fn outline_handle_name(
    p: &loveletter_font::outline_overrides::OutlinePoint,
    handle: loveletter_font::OverrideHandle,
) -> String {
    let (point, path) = (p.point + 1, p.contour + 1);
    let mut parts = vec![match handle {
        loveletter_font::OverrideHandle::In => {
            trf!(
                "Incoming handle of outline point {} of path {}",
                point,
                path
            )
        }
        loveletter_font::OverrideHandle::Out => {
            trf!(
                "Outgoing handle of outline point {} of path {}",
                point,
                path
            )
        }
    }];
    if let Some(m) = p.moves.iter().find(|m| m.handle == Some(handle)) {
        parts.extend(moved_words(m.by));
    }
    parts.join(", ")
}
/// What a screen reader announces for the marker of a stale correction: its
/// number, its anchor, and why it moves nothing, as `glyph override list`
/// says it.
pub fn stale_correction_name(s: &loveletter_font::outline_overrides::OverrideState) -> String {
    trf!(
        "Correction {} at {} moves nothing: {}",
        s.id,
        s.anchor,
        loveletter_ui_text::message(s.stale.map_or("", |r| r.as_str()))
    )
}
/// What a control of the outline on the editor canvas stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineControlKind {
    /// An on-curve point of the drawn outline.
    Point,
    /// A handle of an on-curve point.
    Handle(loveletter_font::OverrideHandle),
    /// The marker of a stale correction, which moves no point.
    Stale,
}

/// One control of the outline that the editor canvas shows beside the
/// skeleton's handles: an outline point, one of its handles, or the marker
/// of a stale correction. Both apps build their controls from these, in this
/// order. Positions are in font units, in the drawing's own space (an
/// italic's outline is slanted already).
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineControl {
    pub kind: OutlineControlKind,
    /// The accessibility identifier, which also keeps the selection across
    /// a redraw.
    pub id: String,
    /// What a screen reader announces.
    pub name: String,
    /// Where the control stands: `[x, y]`.
    pub at: [f64; 2],
    /// The on-curve point that the control belongs to, as `glyph override
    /// add --at` names it; a stale correction's anchor place.
    pub point: [f64; 2],
    /// The corrections at the control: of the point itself, or of this
    /// handle; the stale correction of a marker.
    pub corrections: Vec<u32>,
}

impl OutlineControl {
    /// The control's accessible value: where it stands.
    pub fn value(&self) -> String {
        outline_point_value(self.at)
    }

    /// Which handle a move of the control moves, if it is a handle.
    pub fn handle(&self) -> Option<loveletter_font::OverrideHandle> {
        match self.kind {
            OutlineControlKind::Handle(h) => Some(h),
            _ => None,
        }
    }
}

/// The controls of the outline in the order that Tab follows: contour by
/// contour, in the order in which the outline runs (each point, then the
/// handle of the curve that leaves it, then the handle of the curve that
/// arrives at the next point; the handle that arrives at the first point
/// closes the contour), then the markers of the stale corrections. A stale
/// correction whose stroke is gone has no place, and no marker.
pub fn outline_controls(
    read: &loveletter_font::outline_overrides::OutlinePoints,
) -> Vec<OutlineControl> {
    use loveletter_font::OverrideHandle;
    let mut out = Vec::new();
    let handle_control = |p: &loveletter_font::outline_overrides::OutlinePoint,
                          h: OverrideHandle,
                          at: [f64; 2]| OutlineControl {
        kind: OutlineControlKind::Handle(h),
        id: outline_handle_id(p.contour, p.point, h),
        name: outline_handle_name(p, h),
        at,
        point: p.at,
        corrections: p
            .moves
            .iter()
            .filter(|m| m.handle == Some(h))
            .map(|m| m.id)
            .collect(),
    };
    let mut closing: Option<OutlineControl> = None;
    for (i, p) in read.points.iter().enumerate() {
        if let (Some(at), true) = (p.handle_in, p.point > 0) {
            out.push(handle_control(p, OverrideHandle::In, at));
        }
        out.push(OutlineControl {
            kind: OutlineControlKind::Point,
            id: outline_point_id(p.contour, p.point),
            name: outline_point_name(p),
            at: p.at,
            point: p.at,
            corrections: p
                .moves
                .iter()
                .filter(|m| m.handle.is_none())
                .map(|m| m.id)
                .collect(),
        });
        if let Some(at) = p.handle_out {
            out.push(handle_control(p, OverrideHandle::Out, at));
        }
        if p.point == 0 {
            closing = p
                .handle_in
                .map(|at| handle_control(p, OverrideHandle::In, at));
        }
        let last_of_contour = read
            .points
            .get(i + 1)
            .is_none_or(|next| next.contour != p.contour);
        if last_of_contour {
            out.extend(closing.take());
        }
    }
    for s in read.overrides.iter().filter(|s| s.stale.is_some()) {
        let Some(place) = s.place.or(s.nearest) else {
            continue;
        };
        out.push(OutlineControl {
            kind: OutlineControlKind::Stale,
            id: outline_correction_id(s.id),
            name: stale_correction_name(s),
            at: place,
            point: place,
            corrections: vec![s.id],
        });
    }
    out
}
/// The status line after a change that dropped corrections, because it
/// reshaped or deleted the strokes that they were anchored to (the
/// `dropped_overrides` of the CLI's reply).
pub fn corrections_dropped_line(count: usize) -> String {
    if count == 1 {
        tr!(
            "Dropped an outline correction: the change reshaped the stroke that it was anchored to. Undo brings it back."
        )
        .to_owned()
    } else {
        trf!(
            "Dropped {} outline corrections: the change reshaped the strokes that they were anchored to. Undo brings them back.",
            count
        )
    }
}
/// The status line after Delete took away the corrections at a point.
pub fn corrections_cleared_line(ids: &[u32]) -> String {
    let named: Vec<String> = ids.iter().map(u32::to_string).collect();
    trf!("Cleared outline correction {}.", named.join(", "))
}
/// The interpolation sliders in the editor: one per axis, under the canvas.
/// Dragging one draws the glyph at that point between the masters; away
/// from the default location the drawing is read-only.
pub const EDITOR_AXES: &str = "editor-axes";
/// The editor's slider for one axis; its accessible value is the axis value.
pub fn editor_axis(name: &str) -> String {
    format!("editor-axis-{}", name.replace(' ', "-"))
}
/// The editor's status line while the sliders are away from the default:
/// the drawing is an interpolation, and where to go to edit it.
pub fn editor_read_only_line(shown: &[(String, f64)], default: &[(String, f64)]) -> String {
    trf!(
        "Read-only: the drawing is interpolated at {}. Set the sliders back to {} to edit the {} master.",
        location_line(shown),
        location_line(default),
        PREVIEW_DEFAULT_MASTER
    )
}
pub const EDITOR_PEN_SHAPE: &str = "editor-pen-shape";
pub const EDITOR_PEN_WIDTH: &str = "editor-pen-width";
pub const EDITOR_PEN_CONTRAST: &str = "editor-pen-contrast";
pub const EDITOR_PEN_ANGLE: &str = "editor-pen-angle";
/// How much the hand's speed shows in the pen's width, 0 to 1 (`speed`).
pub const EDITOR_PEN_SPEED: &str = "editor-pen-speed";
/// A pointed pen's thinnest line, as a fraction of its width (`hairline`);
/// shown only while the shape is Pointed.
pub const EDITOR_PEN_HAIRLINE: &str = "editor-pen-hairline";
/// How quickly a pointed pen's width follows direction (`shade`); shown
/// only while the shape is Pointed.
pub const EDITOR_PEN_SHADE: &str = "editor-pen-shade";
pub const EDITOR_LIGATURE_FIELD: &str = "editor-ligature-field";
pub const EDITOR_LIGATURE_APPLY: &str = "editor-ligature-apply";
/// "Whole word only": Set Ligature makes the ligature substitute only where
/// its glyphs stand as a word by themselves (`--whole-word`).
pub const EDITOR_LIGATURE_WHOLE_WORD: &str = "editor-ligature-whole-word";
/// Commit the pen fields to the glyph.
pub const EDITOR_PEN_APPLY: &str = "editor-pen-apply";
/// Drop the glyph's own pen and follow the font style again.
pub const EDITOR_FOLLOW_STYLE: &str = "editor-follow-style";
/// The share of its style's pen that the glyph is drawn with, in percent
/// (`pen_scale`): 90 draws it lighter, 110 heavier. Empty is the whole pen.
pub const EDITOR_PEN_SHARE: &str = "editor-pen-share";
/// Set the share that the field holds, as `glyph set-pen-scale` does.
pub const EDITOR_PEN_SHARE_SET: &str = "editor-pen-share-set";
/// The field's text for a glyph: its share of the pen in whole percent, or
/// empty for the whole pen.
pub fn pen_share_text(glyph: &loveletter_font::Glyph) -> String {
    glyph
        .pen_scale
        .map(|s| format!("{}", (s * 100.0).round()))
        .unwrap_or_default()
}
/// The caption of the follow checkbox: "Follow font style". For a glyph
/// drawn at a fraction of the style's pen (`pen_scale`, set where drawing a
/// heavier style held its stems back), it adds that fraction: "Follow font
/// style at 90%". The width shown beside it then always makes sense. When
/// the fraction is the most that the glyph may be drawn at (`glyph
/// set-pen-scale --at-most`), the caption says so: "Follow font style at
/// 72% at most".
pub fn follow_style_caption(glyph: &loveletter_font::Glyph) -> String {
    match (glyph.most_pen_scale(), glyph.pen_scale) {
        (Some(most), _) => trf!("Follow font style at {}% at most", (most * 100.0).round()),
        (None, Some(share)) => trf!("Follow font style at {}%", (share * 100.0).round()),
        (None, None) => tr!("Follow font style").into(),
    }
}
/// On: every glyph of the edited glyph's script without a pen of its own
/// is drawn with the panel's pen (`font set-script-style`); off: the script
/// follows the font style again (`font clear-script-style`). Disabled for a
/// glyph that belongs to no script.
pub const EDITOR_SCRIPT_STYLE: &str = "editor-script-style";
/// The caption of the script-style checkbox: "Cyrillic uses this pen", in
/// the app's language, or the reason why there is nothing to share.
pub fn script_style_caption(script: Option<&str>) -> String {
    match script {
        Some(script) => trf!("{} uses this pen", script_word(script)),
        None => tr!("Belongs to no script").into(),
    }
}
/// A script's name in the app's language, from the font crate's script id
/// (`cyrillic`); an id with no caption is shown as it is.
pub fn script_word(script: &str) -> &str {
    match script {
        "latin" => tr!("Latin"),
        "cyrillic" => tr!("Cyrillic"),
        "greek" => tr!("Greek"),
        "arabic" => tr!("Arabic"),
        "devanagari" => tr!("Devanagari"),
        "han" => tr!("Han"),
        "emoji" => tr!("Emoji"),
        "thai" => tr!("Thai"),
        "lao" => tr!("Lao"),
        "hangul" => tr!("Hangul"),
        "terminal" => tr!("Terminal symbols"),
        other => other,
    }
}
/// The editor's Joins menu: whether the letter joins the next one in a
/// joined font (`glyph join`). Disabled for a glyph that is not a letter.
pub const EDITOR_JOIN: &str = "editor-join";
/// The Joins menu's choices, in menu order: the shape decides, joins, stands
/// apart (`None`, `Some(true)`, `Some(false)` as `glyph join` sets them).
pub const JOIN_CHOICES: [Option<bool>; 3] = [None, Some(true), Some(false)];
/// A Joins menu caption.
pub fn join_choice_caption(choice: Option<bool>) -> String {
    match choice {
        None => tr!("The shape decides"),
        Some(true) => tr!("Joins the next letter"),
        Some(false) => tr!("Stands apart"),
    }
    .into()
}
/// The editor's Apex menu: how the glyph's apexes are drawn
/// (`glyph set-apex`), its own way or as its style's `apex` rule sets.
pub const EDITOR_APEX: &str = "editor-apex";
/// The Apex menu's choices, in menu order: as the style sets
/// (`--kind style`, `apex` null in `glyph show`), then the glyph's own kinds.
pub const APEX_CHOICES: [Option<loveletter_font::GlyphApex>; 5] = [
    None,
    Some(loveletter_font::GlyphApex::Round),
    Some(loveletter_font::GlyphApex::Flat),
    Some(loveletter_font::GlyphApex::Pointed),
    Some(loveletter_font::GlyphApex::Pen),
];
/// An Apex menu caption.
pub fn apex_choice_caption(choice: Option<loveletter_font::GlyphApex>) -> String {
    use loveletter_font::GlyphApex;
    match choice {
        None => tr!("As the style says"),
        Some(GlyphApex::Round) => tr!("Rounded over"),
        Some(GlyphApex::Flat) => tr!("Cut flat"),
        Some(GlyphApex::Pointed) => tr!("Drawn to a point"),
        Some(GlyphApex::Pen) => tr!("As the pen draws it"),
    }
    .into()
}
/// The editor's Stroke menu: what the selected stroke is
/// (`glyph set-role`), a Latin role or a Han kind, listed as the font
/// crate's `StrokeRole::ALL`. Disabled unless a point of a stroke is
/// selected.
pub const EDITOR_STROKE_ROLE: &str = "editor-stroke-role";
/// A Stroke menu caption, from the role's English name (the font crate's
/// `StrokeRole::word`).
pub fn stroke_role_caption(word: &str) -> String {
    match word {
        "Stem" => tr!("Stem"),
        "Bowl" => tr!("Bowl"),
        "Arm" => tr!("Arm"),
        "Hairline" => tr!("Hairline"),
        "Crossbar" => tr!("Crossbar"),
        "横 héng, horizontal" => tr!("横 héng, horizontal"),
        "竖 shù, vertical" => tr!("竖 shù, vertical"),
        "撇 piě, left-falling" => tr!("撇 piě, left-falling"),
        "捺 nà, right-falling" => tr!("捺 nà, right-falling"),
        "点 diǎn, dot" => tr!("点 diǎn, dot"),
        "提 tí, rising" => tr!("提 tí, rising"),
        "折 zhé, turn" => tr!("折 zhé, turn"),
        "钩 gōu, hook" => tr!("钩 gōu, hook"),
        other => return other.to_owned(),
    }
    .into()
}
/// The editor's End menu: how the selected stroke end is drawn. Disabled
/// unless the selected handle is the first or last point of a stroke.
pub const EDITOR_END: &str = "editor-end";
/// What the selected end is drawn as, and what decided it: the stroke, the
/// font's default, or its serif rule for that kind of end.
pub const EDITOR_END_SOURCE: &str = "editor-end-source";
/// A kind of end's menu caption, from its English name (the font crate's
/// `EndChoice::word`).
pub fn end_choice_caption(word: &str) -> String {
    match word {
        "Plain (the font decides)" => tr!("Plain (the font decides)"),
        "Bare (no serif)" => tr!("Bare (no serif)"),
        "Butt" => tr!("Butt"),
        "Round" => tr!("Round"),
        "Square" => tr!("Square"),
        "Flat cut" => tr!("Flat cut"),
        "Ball" => tr!("Ball"),
        "Slab serif" => tr!("Slab serif"),
        "Bracketed serif" => tr!("Bracketed serif"),
        "Wedge serif" => tr!("Wedge serif"),
        "Beak" => tr!("Beak"),
        "Flare" => tr!("Flare"),
        other => return other.to_owned(),
    }
    .into()
}
/// The line under the End menu: what the selected end is drawn as (`word`,
/// the kind's English name) and where that came from (`from`: `stroke`,
/// `default`, `kind` (the stroke's Han kind) or `rule`, with the rule's
/// `kind` of end), or what to select.
pub fn end_source_line(end: Option<(&str, &str, Option<&str>)>) -> String {
    let Some((word, from, kind)) = end else {
        return tr!("Select the first or last point of a stroke").into();
    };
    let what = end_choice_caption(word);
    match from {
        "rule" => {
            let kind = match kind {
                Some("foot") => tr!("foot"),
                Some("head") => tr!("head"),
                Some("arm") => tr!("arm end"),
                Some("curved") => tr!("curved end"),
                Some("joined") => tr!("join"),
                _ => tr!("free end"),
            };
            trf!("{}, the serif rule's for a {}", what, kind)
        }
        "default" => trf!("{}, the font's default", what),
        "kind" => trf!("{}, as the stroke's kind draws it", what),
        _ => trf!("{}, set on the stroke", what),
    }
}
/// Bake (freeze the outline) or unbake; its title shows which.
pub const EDITOR_BAKE: &str = "editor-bake";
/// The status line of the editor: what is selected, and refusals.
pub const EDITOR_STATUS: &str = "editor-status";
/// What the edited glyph replaces, as `ligature_line` writes it.
pub const EDITOR_LIGATURE: &str = "editor-ligature";
pub fn ligature_line(components: &[String]) -> String {
    if components.is_empty() {
        tr!("Not a ligature").into()
    } else {
        trf!("Ligature of {}", components.join(" "))
    }
}
/// What a designer would say about the edited glyph, as `glyph review`
/// reports it: one `review_line` per finding, or `review_nothing`.
pub const EDITOR_REVIEW: &str = "editor-review";
/// The status line after **Fix** in the Check window: how many fixes ran
/// and how many findings wait for the designer or for a whole-font command.
pub fn check_fixed_line(applied: usize, skipped: usize) -> String {
    trf!(
        "{} fixes applied; {} findings left to the designer or to a whole-font command",
        applied,
        skipped
    )
}

/// What the status line says once the release check ran: how many findings
/// in how many styles, or that every style passes.
pub fn release_check_line(findings: usize, styles: usize) -> String {
    if findings == 0 {
        trf!("Release check: {} styles pass", styles)
    } else {
        trf!("Release check: {} findings in {} styles", findings, styles)
    }
}

pub fn review_nothing() -> &'static str {
    tr!("Nothing to fix")
}
/// One finding: its severity (the word that `glyph review` uses) and its
/// message, both in the app's language.
pub fn review_line(severity: &str, message: &str) -> String {
    let severity = match severity {
        "high" => tr!("high"),
        "medium" => tr!("medium"),
        "low" => tr!("low"),
        other => other,
    };
    trf!("{}: {}", severity, loveletter_ui_text::message(message))
}
/// How legible the edited glyph is, as the `legibility` part of
/// `glyph review` reports it. The reading runs off the main thread, so the
/// line says that it is reading until the verdict arrives. When nothing could
/// be read, the line says why.
pub const EDITOR_LEGIBILITY: &str = "editor-legibility";
/// The legibility line while the glyph is being read.
pub fn legibility_reading() -> &'static str {
    tr!("Legibility: reading\u{2026}")
}
/// The legibility line for a verdict: `said` and `skipped` as the
/// `legibility` part of `glyph review` has them, in the app's language.
pub fn legibility_line(said: &str, skipped: Option<&str>) -> String {
    match skipped {
        Some(why) => trf!("Legibility: not read: {}", loveletter_ui_text::message(why)),
        None => trf!(
            "Legibility: {}",
            said.split("; ")
                .map(loveletter_ui_text::message)
                .collect::<Vec<_>>()
                .join("; ")
        ),
    }
}
pub fn review_value(lines: &[String]) -> String {
    if lines.is_empty() {
        review_nothing().into()
    } else {
        lines.join("\n")
    }
}
/// A guide label in the editor, one per metric line. Its value is
/// `<name> <height>`, as `guide_value` spells it.
pub fn editor_guide(name: &str) -> String {
    format!("editor-guide-{}", name.replace(' ', "-"))
}
pub fn guide_value(name: &str, y: f64) -> String {
    format!("{name} {y}")
}

/// The glyph overview list.
pub const GLYPH_LIST: &str = "glyph-list";
/// One row of the glyph overview. Its accessible value is `<name> <status>`.
pub fn glyph_cell(name: &str) -> String {
    format!("glyph-cell-{name}")
}
/// The drawn shape inside a row. Its accessible value is `outline:<sha>`.
pub fn glyph_cell_view(name: &str) -> String {
    format!("glyph-cell-{name}-view")
}
/// The whole cell (shape and name), which carries the right-click menu that
/// copies the character or the glyph name. On macOS the driver opens it
/// through `AXShowMenu`. On GTK the menu is attached to the cell, and a
/// right-click on the name label propagates to it.
pub fn glyph_cell_menu(name: &str) -> String {
    format!("glyph-cell-{name}-menu")
}
/// The accessible value of a drawn glyph: which outline it shows.
pub fn outline_value(sha: &str) -> String {
    format!("outline:{sha}")
}

/// The preview strip: a line of text typed by the user, drawn with the font.
pub const PREVIEW_TEXT: &str = "preview-text";
/// The smallest width of the preview's text field, in points (pixels on
/// Linux), at any window size. The field holds the person's sample text, the
/// widest thing on its row. The window is never made narrower than its rows
/// allow.
pub const PREVIEW_TEXT_MIN_WIDTH: f64 = 240.0;
/// The controls along the top of the main window and its status line, in
/// reading order, and the column's caption while the preview stands in its
/// pane: none of them may cover another, at any window size.
pub const MAIN_WINDOW_CONTROLS: &[&str] = &[
    STYLE_POPUP,
    STYLE_ONLY,
    EDIT_SCOPE,
    EDITOR_GLYPH_FIELD,
    EDITOR_OPEN,
    PREVIEW_TEXT,
    PREVIEW_FEATURES,
    PREVIEW_VERTICAL,
    PREVIEW_MASTER,
    PREVIEW_VIEW,
    PREVIEW_VERTICAL_PAIRS,
    PREVIEW_AXES,
    GLYPH_LIST,
    STATUS_LABEL,
    SCORE_LABEL,
    LAST_CHANGE_LABEL,
];
/// The glyph editor's controls that are always in the window, in reading
/// order: none may cover another, at any window size. Left out on purpose:
/// the axes strip (only while the font has axes), the pointed pen's
/// hairline and shade sliders (only while the shape is Pointed), and the
/// canvas's handles and pins, which come and go with the glyph. The Show
/// Neighbours toggle is a View menu item on macOS rather than a control in
/// the editor window, so it is left out too.
pub const EDITOR_CONTROLS: &[&str] = &[
    EDITOR_VIEW,
    EDITOR_PREV_GLYPH,
    EDITOR_NEXT_GLYPH,
    EDITOR_ADD_POINT,
    EDITOR_DELETE_POINT,
    EDITOR_ZOOM_FIT,
    EDITOR_NEIGHBOURS,
    EDITOR_PEN_ADVICE,
    EDITOR_PEN_SHAPE,
    EDITOR_PEN_WIDTH,
    EDITOR_PEN_CONTRAST,
    EDITOR_PEN_ANGLE,
    EDITOR_PEN_SPEED,
    EDITOR_PEN_APPLY,
    EDITOR_FOLLOW_STYLE,
    EDITOR_PEN_SHARE,
    EDITOR_PEN_SHARE_SET,
    EDITOR_SCRIPT_STYLE,
    EDITOR_BAKE,
    EDITOR_EXTRACT_STROKES,
    EDITOR_TRACE_PICTURE,
    EDITOR_ADD_STROKE,
    EDITOR_DELETE_STROKE,
    EDITOR_STROKE_ROLE,
    EDITOR_END,
    EDITOR_END_SOURCE,
    EDITOR_JOIN,
    EDITOR_APEX,
    EDITOR_LIGATURE,
    EDITOR_LIGATURE_FIELD,
    EDITOR_LIGATURE_WHOLE_WORD,
    EDITOR_LIGATURE_APPLY,
    EDITOR_STYLE_ONLY,
    EDITOR_MATCH_FAMILY,
    EDITOR_REVIEW,
    EDITOR_LEGIBILITY,
    EDITOR_STATUS,
];
pub const PREVIEW_VIEW: &str = "preview-view";
/// What the preview shows before the user types anything.
pub const PREVIEW_DEFAULT_TEXT: &str = "Hamburgefonstiv";
/// The accessible value of the drawn preview: which layout it shows, as
/// `layout <text>` reports it. `-` when no font is open.
pub fn preview_value(layout_sha: &str) -> String {
    format!("layout:{layout_sha}")
}

/// The preview draws with this master; `Default` is the font's own style.
pub const PREVIEW_MASTER: &str = "preview-master";
pub const PREVIEW_DEFAULT_MASTER: &str = "Default";

/// The interpolation sliders in the preview strip: one per axis. Dragging a
/// slider draws the preview at that point on the axis, between the masters.
pub const PREVIEW_AXES: &str = "preview-axes";
/// The slider for one axis; its accessible value is the axis value.
pub fn preview_axis(name: &str) -> String {
    format!("preview-axis-{}", name.replace(' ', "-"))
}

/// Font > Masters…: the axes and masters a variable font is built from,
/// as `font set-axes`, `font set-master` and `font remove-master` set them.
pub const MENU_MASTERS: &str = "menu-masters";
pub const MASTERS_SHEET: &str = "masters-sheet";
/// One axis per line, `Weight wght 400 400 700` (name tag min default max).
pub const MASTERS_AXES: &str = "masters-axes";
pub const MASTERS_SET_AXES: &str = "masters-set-axes";
/// Every axis and master, one per line, as `masters_value` spells them.
pub const MASTERS_LIST: &str = "masters-list";
pub const MASTER_NAME: &str = "master-name";
/// `Weight 700`, or `Weight 700, Width 80` for more axes.
pub const MASTER_LOCATION: &str = "master-location";
pub const MASTER_PEN_WIDTH: &str = "master-pen-width";
pub const MASTER_SET: &str = "master-set";
pub const MASTER_REMOVE: &str = "master-remove";
pub const MASTERS_CLOSE: &str = "masters-close";
pub const MASTERS_ERROR: &str = "masters-error";

/// Spacing & Kerning: a window for one glyph's sidebearings and one pair's
/// kern, as `glyph set-sidebearings`, `kern set` and `kern delete` set them.
pub const MENU_SPACING: &str = "menu-spacing";
pub const SPACING_SHEET: &str = "spacing-sheet";
pub const SPACING_GLYPH: &str = "spacing-glyph";
pub const SPACING_LEFT: &str = "spacing-left";
pub const SPACING_RIGHT: &str = "spacing-right";
pub const SPACING_SET_SIDEBEARINGS: &str = "spacing-set-sidebearings";
pub const SPACING_PAIR_LEFT: &str = "spacing-pair-left";
pub const SPACING_PAIR_RIGHT: &str = "spacing-pair-right";
pub const SPACING_KERN: &str = "spacing-kern";
pub const SPACING_LOAD_KERN: &str = "spacing-load-kern";
pub const SPACING_SET_KERN: &str = "spacing-set-kern";
pub const SPACING_CLEAR_KERN: &str = "spacing-clear-kern";
pub const SPACING_CLOSE: &str = "spacing-close";
pub const SPACING_ERROR: &str = "spacing-error";

pub fn trim_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// One axis as a line: `Weight wght 400 400 700`.
pub fn axis_line(name: &str, tag: &str, minimum: f64, default: f64, maximum: f64) -> String {
    format!(
        "{name} {tag} {} {} {}",
        trim_number(minimum),
        trim_number(default),
        trim_number(maximum)
    )
}

/// The inverse of `axis_line`: `(name, tag, minimum, default, maximum)`.
pub fn parse_axis_line(line: &str) -> Option<(String, String, f64, f64, f64)> {
    let mut words = line.split_whitespace();
    let name = words.next()?.to_owned();
    let tag = words.next()?.to_owned();
    let minimum = words.next()?.parse().ok()?;
    let default = words.next()?.parse().ok()?;
    let maximum = words.next()?.parse().ok()?;
    words
        .next()
        .is_none()
        .then_some((name, tag, minimum, default, maximum))
}

/// A location as a line: `Weight 700, Width 80`.
pub fn location_line(location: &[(String, f64)]) -> String {
    location
        .iter()
        .map(|(axis, value)| format!("{axis} {}", trim_number(*value)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The inverse of `location_line`.
pub fn parse_location_line(line: &str) -> Option<Vec<(String, f64)>> {
    line.split(',')
        .map(|part| {
            let mut words = part.split_whitespace();
            let axis = words.next()?.to_owned();
            let value = words.next()?.parse().ok()?;
            words.next().is_none().then_some((axis, value))
        })
        .collect()
}

/// One master as a line: `Bold: Weight 700, pen 130`.
pub fn master_line(name: &str, location: &[(String, f64)], pen_width: f64) -> String {
    format!(
        "{name}: {}, pen {}",
        location_line(location),
        trim_number(pen_width)
    )
}

/// What the masters sheet lists: axis lines, then master lines, one per
/// line; a sentence when there is nothing yet.
pub fn masters_value(axes: &[String], masters: &[String]) -> String {
    if axes.is_empty() && masters.is_empty() {
        return "No axes yet".into();
    }
    axes.iter()
        .chain(masters)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Application name as reported to the accessibility layer.
pub const APP_NAME: &str = "Loveletter";

/// The status line shown when a font is open, the same on every surface.
pub fn status_line(total: usize, placeholder: usize, derived: usize, designed: usize) -> String {
    trf!(
        "{} glyphs: {} placeholder, {} derived, {} designed",
        total,
        placeholder,
        derived,
        designed
    )
}
pub fn status_no_font() -> &'static str {
    tr!("No font open")
}

/// Whether the font is done, on the same status row: the first line of
/// `loveletter font score`, verbatim (`Done`, or `Not done: ... Next: ...`).
/// Empty until the first score arrives.
pub const SCORE_LABEL: &str = "score-label";
/// What the score label says while a score is being worked out.
pub fn score_pending() -> &'static str {
    tr!("Scoring\u{2026}")
}

/// Font > Check…: every problem that `loveletter check` reports, then every
/// finding that `loveletter font review` reports, worst first. Each row has
/// the command that fixes it, and opens its glyph in the editor.
pub const MENU_CHECK: &str = "menu-check";
pub const CHECK_SHEET: &str = "check-sheet";
/// Every row, one per line, as `check_value` joins them.
pub const CHECK_TABLE: &str = "check-table";
pub const CHECK_CLOSE: &str = "check-close";
/// Runs the fixes that are complete commands on one glyph, as `font review
/// --fix` does; the status line then says how many ran.
pub const CHECK_FIX: &str = "check-fix";
/// Reads the family as a foundry's gate reads it, as `font release-check`
/// does: every style is built, and each finding becomes a row of the list
/// (kind `release`, the style in the glyph's place) until the font changes.
/// The status line says how many findings in how many styles.
pub const CHECK_RELEASE: &str = "check-release";
/// The kind of a row that the release check added; it opens no glyph.
pub const CHECK_RELEASE_KIND: &str = "release";
/// "Checking…" while the Check window's list is being brought up to date.
pub const CHECK_STATUS: &str = "check-status";
/// One row. Pressing it opens its glyph in the editor.
pub fn check_row(index: usize) -> String {
    format!("check-row-{index}")
}
/// One row as the window shows it: `problem` for what `check` reports, or
/// the finding's severity; the glyph; what is wrong; and the command that
/// fixes it. A finding about the font as a whole, or about the style beside
/// the family's other styles, names no glyph.
pub fn check_line(kind: &str, glyph: &str, message: &str, fix: &str) -> String {
    let kind = match kind {
        "problem" => tr!("problem"),
        "high" => tr!("high"),
        "medium" => tr!("medium"),
        "low" => tr!("low"),
        "release" => tr!("release"),
        other => other,
    };
    if glyph.is_empty() {
        return trf!(
            "{} \u{b7} {} \u{2014} {}",
            kind,
            loveletter_ui_text::message(message),
            fix
        );
    }
    trf!(
        "{} \u{b7} {}: {} \u{2014} {}",
        kind,
        glyph,
        loveletter_ui_text::message(message),
        fix
    )
}
/// A row for a glyph with open notes lists them after the line, so that a
/// person sees their own remark beside the tool's finding: "… · note #1, #3".
pub fn check_line_noted(line: &str, notes: &[u64]) -> String {
    if notes.is_empty() {
        return line.to_owned();
    }
    let ids: Vec<String> = notes.iter().map(|n| format!("#{n}")).collect();
    trf!("{} \u{b7} note {}", line, ids.join(", "))
}
pub fn check_value(lines: &[String]) -> String {
    if lines.is_empty() {
        review_nothing().into()
    } else {
        lines.join("\n")
    }
}

/// Glyph > Notes…: write a note about a glyph, a point or region of it, or
/// the preview's text; see every note, open or resolved, and undo the change
/// that resolved one. The sheet shows the same notes that
/// `loveletter note list` shows.
pub const MENU_NOTES: &str = "menu-notes";
pub const NOTES_SHEET: &str = "notes-sheet";
/// What the new note is about: the choices that the open glyph and the
/// preview offer.
pub const NOTES_TARGET: &str = "notes-target";
pub const NOTES_TEXT: &str = "notes-text";
pub const NOTES_ADD: &str = "notes-add";
pub const NOTES_OPEN_ONLY: &str = "notes-open-only";
/// Every row, one per line, as `notes_value` joins them.
pub const NOTES_TABLE: &str = "notes-table";
pub const NOTES_UNDO_CHANGE: &str = "notes-undo-change";
pub const NOTES_REOPEN: &str = "notes-reopen";
/// Resolve with Last Change: `note resolve --by` the newest change in effect
/// that is not a note's own, made since the chosen note was written.
pub const NOTES_RESOLVE: &str = "notes-resolve";
pub const NOTES_DELETE: &str = "notes-delete";
pub const NOTES_CLOSE: &str = "notes-close";
pub const NOTES_ERROR: &str = "notes-error";
/// One row. Pressing it chooses the note and opens its glyph.
/// Edit > History: the font's changes, newest first, as `history` lists
/// them, each of which a person can undo by itself.
pub const MENU_HISTORY: &str = "menu-history";
pub const HISTORY_SHEET: &str = "history-sheet";
pub const HISTORY_TABLE: &str = "history-table";
pub const HISTORY_UNDO: &str = "history-undo";
pub const HISTORY_CLOSE: &str = "history-close";
pub const HISTORY_ERROR: &str = "history-error";
/// The dates that cut the History sheet's list to a stretch of days, as
/// `history --since` and `--until` do: each is the control that shows the
/// date and takes a new one. Both days are included.
pub const HISTORY_SINCE: &str = "history-since";
pub const HISTORY_UNTIL: &str = "history-until";
/// macOS: the check boxes that turn each date on. A date field of the Mac
/// always holds a date, so the check box says whether the date cuts the
/// list.
pub const HISTORY_SINCE_ON: &str = "history-since-on";
pub const HISTORY_UNTIL_ON: &str = "history-until-on";
/// Linux and Windows: the control beside each date's text field that opens
/// a calendar. The day chosen there is written into the text field.
pub const HISTORY_SINCE_CALENDAR: &str = "history-since-calendar";
pub const HISTORY_UNTIL_CALENDAR: &str = "history-until-calendar";
/// Linux and Windows: the calendar that the control beside a date opens.
pub const HISTORY_SINCE_DAYS: &str = "history-since-days";
pub const HISTORY_UNTIL_DAYS: &str = "history-until-days";
/// The line beside the History sheet's list (under it on the Mac and on
/// Linux, over it on Windows) that says how many changes the list leaves
/// out. It is empty while the list shows every change of the
/// stretch.
pub const HISTORY_COUNT: &str = "history-count";
/// Windows: one day of the calendar with the identifier `days`
/// ([`HISTORY_SINCE_DAYS`] or [`HISTORY_UNTIL_DAYS`]). `day` names the day
/// as the CLI writes it: `2026-11-14`.
pub fn history_day(days: &str, day: &str) -> String {
    format!("{days}-{day}")
}
/// What [`HISTORY_COUNT`] says: the list shows the newest `listed` changes
/// of the `in_range` that the stretch holds, as `history` says in
/// `in_range`. `number` writes a count as the person's system writes one
/// (`2,168`). The line is empty when the list shows them all.
pub fn history_count_line(
    listed: usize,
    in_range: usize,
    number: impl Fn(usize) -> String,
) -> String {
    if in_range <= listed {
        return String::new();
    }
    trf!(
        "The newest {} of {} changes are listed; set Since or Until to see others.",
        number(listed),
        number(in_range)
    )
}
/// What the History sheet adds to the reason that a text is no date:
/// `example` is a day as the person's system writes one, which the date's
/// field reads too.
pub fn history_date_example(example: &str) -> String {
    trf!("A day can also be written as {}.", example)
}
/// Whether `text` gives a day, a month and a year, so that a date's field
/// may take what the system's reader made of it. A system's reader fills in
/// what a text leaves out (`3/4` came back as March of 2004 from one and as
/// a day of this year from another), and the list would then be cut at a
/// day that the person never named. A text gives all three as three
/// numbers (`3/4/26`), as a word and two numbers (`14 Nov 2026`), or as
/// eight digits in a row (`20261114`).
pub fn history_text_names_a_whole_date(text: &str) -> bool {
    let mut numbers: Vec<usize> = Vec::new();
    let mut words = 0;
    let mut before: Option<char> = None;
    for c in text.chars() {
        let same_kind = before.is_some_and(|b| {
            (b.is_numeric() && c.is_numeric()) || (b.is_alphabetic() && c.is_alphabetic())
        });
        if c.is_numeric() {
            if same_kind && let Some(digits) = numbers.last_mut() {
                *digits += 1;
            } else {
                numbers.push(1);
            }
        } else if c.is_alphabetic() && !same_kind {
            words += 1;
        }
        before = Some(c);
    }
    match numbers.as_slice() {
        [digits] => *digits == 8,
        [_, _] => words >= 1,
        more => more.len() >= 3,
    }
}
/// The year that a date's field takes from `text`, after the system's
/// reader said which year it read (`read`). A year typed with one or two
/// digits means 2000 plus that number, whatever the system's reader made of
/// it: one reader takes `26` as the year 26, another as 2026 and a third
/// takes `50` as 1950, and a font's history holds no change from before
/// 2000. A year typed in full is kept. `None` for a year of three digits,
/// or one that is still before 1000: nobody means it, so the text is no
/// date.
pub fn history_year_as_typed(read: i32, text: &str) -> Option<i32> {
    let mut numbers: Vec<&str> = Vec::new();
    let mut open: Option<usize> = None;
    for (at, c) in text.char_indices() {
        match (c.is_ascii_digit(), open) {
            (true, None) => open = Some(at),
            (false, Some(start)) => {
                numbers.push(&text[start..at]);
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        numbers.push(&text[start..]);
    }
    let value = |number: &&str| number.parse::<i32>().ok();
    let in_full = numbers
        .iter()
        .any(|number| number.len() >= 3 && value(number) == Some(read));
    let short = numbers
        .iter()
        .any(|number| number.len() <= 2 && value(number) == Some(read.rem_euclid(100)));
    if in_full {
        (read >= 1000).then_some(read)
    } else if short {
        Some(2000 + read.rem_euclid(100))
    } else {
        (read >= 1000).then_some(read)
    }
}
/// A short date with its year in full. `short` is a day as the system
/// writes a short date, and some systems write the year with two digits
/// (`11/30/26`). `probe` is the day 22 November 2033 written the same way:
/// its three numbers differ, so it shows which number of a short date is
/// the year. That number of `short` is replaced by `year` in full. A
/// system that writes the year in full, or a date in words, gets `short`
/// back as it is.
pub fn history_date_with_full_year(short: &str, probe: &str, year: i32) -> String {
    fn numbers(text: &str) -> Vec<(usize, usize)> {
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut open: Option<usize> = None;
        for (at, c) in text.char_indices() {
            match (c.is_ascii_digit(), open) {
                (true, None) => open = Some(at),
                (false, Some(start)) => {
                    found.push((start, at));
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(start) = open {
            found.push((start, text.len()));
        }
        found
    }
    let in_probe = numbers(probe);
    let in_short = numbers(short);
    let year_at = in_probe.iter().position(|&(a, b)| &probe[a..b] == "33");
    match year_at.and_then(|i| in_short.get(i)) {
        Some(&(a, b)) if in_probe.len() == in_short.len() && b - a == 2 => {
            format!("{}{year:04}{}", &short[..a], &short[b..])
        }
        _ => short.to_owned(),
    }
}
/// The row of the History sheet at `index`, the newest change first.
pub fn history_row(index: usize) -> String {
    format!("history-row-{index}")
}
/// One change as the History sheet lists it: its id, what it did and who
/// made it, as `history` replies them (`id`, `summary`, `actor`), and
/// whether it was undone (`applied` false), which redo can bring back.
pub fn history_line(id: u64, summary: &str, actor: &str, applied: bool) -> String {
    if applied {
        format!("#{id} {summary} \u{2014} {actor}")
    } else {
        trf!("#{} {} \u{2014} {} (undone)", id, summary, actor)
    }
}
/// The cell of the History sheet that says when the change at `index` was
/// made. Each app writes the time with the formatter of its own system, so
/// the text follows the person's language, clock and calendar.
pub fn history_when(index: usize) -> String {
    format!("history-when-{index}")
}
/// What a screen reader reads for a row of the History sheet: the line of
/// the change, then when it was made, in the words that the system's
/// formatter gave. A change whose time no calendar holds reads as its line
/// alone.
pub fn history_row_heard(line: &str, when: &str) -> String {
    if when.is_empty() {
        line.to_string()
    } else {
        format!("{line}, {when}")
    }
}
/// The History sheet's list as its value: one line per change, newest first.
pub fn history_value(lines: &[String]) -> String {
    history_value_between(lines, false)
}
/// [`history_value`] for a list that the Since and Until dates may have
/// cut (`cut`): an empty list then says that the dates left nothing, and
/// what to do about it.
pub fn history_value_between(lines: &[String], cut: bool) -> String {
    if !lines.is_empty() {
        lines.join("\n")
    } else if cut {
        tr!("No changes were made in these days. Choose other dates, or clear them, to see more.")
            .into()
    } else {
        tr!("No changes yet. Each change that you or an agent make shows here, newest first.")
            .into()
    }
}

pub fn notes_row(index: usize) -> String {
    format!("notes-row-{index}")
}
pub fn note_target_glyph(glyph: &str) -> String {
    trf!("The whole glyph {}", glyph)
}
pub fn note_target_handle(handle: &str, glyph: &str) -> String {
    trf!("Point {} of {}", handle, glyph)
}
/// A region as `x,y w×h`, in whole font units.
pub fn note_target_region(x: f64, y: f64, width: f64, height: f64, glyph: &str) -> String {
    let region = format!(
        "{},{} {}\u{d7}{}",
        x.round(),
        y.round(),
        width.round(),
        height.round()
    );
    trf!("Region {} of {}", region, glyph)
}
pub fn note_target_text(text: &str) -> String {
    trf!("The text \u{201c}{}\u{201d}", text)
}
/// An open note as the list shows it.
pub fn note_open_line(id: u64, target: &str, text: &str, author: &str) -> String {
    trf!(
        "#{} open \u{b7} {}: {} \u{2014} {}",
        id,
        target,
        text,
        author
    )
}
/// A resolved note: the change that answered it, then what the person who
/// resolved it wrote.
pub fn note_resolved_line(
    id: u64,
    by: u64,
    summary: Option<&str>,
    target: &str,
    text: &str,
    author: &str,
    resolution: Option<&str>,
) -> String {
    let summary = summary.unwrap_or(tr!("a change no longer in the history"));
    let line = trf!(
        "#{} resolved by #{} \u{201c}{}\u{201d} \u{b7} {}: {} \u{2014} {}",
        id,
        by,
        summary,
        target,
        text,
        author
    );
    match resolution {
        Some(said) => format!("{line} \u{b7} {said}"),
        None => line,
    }
}
/// What a resolved note quotes for its change while the change's name is
/// still being read from the history, off the main thread.
pub fn note_change_reading() -> &'static str {
    tr!("reading its name from the history\u{2026}")
}
pub fn notes_value(lines: &[String]) -> String {
    if lines.is_empty() {
        tr!("No notes yet. Say what should change above, then Add Note.").into()
    } else {
        lines.join("\n")
    }
}
pub fn note_added_line(id: u64) -> String {
    trf!("Note {} added", id)
}
/// The status line after Resolve with Last Change.
pub fn note_resolved_by_line(note: u64, by: u64) -> String {
    trf!("Note {} resolved by #{}", note, by)
}
pub fn undid_line(id: u64, summary: &str) -> String {
    trf!("Undid #{} \u{201c}{}\u{201d}", id, summary)
}
pub fn region_marked_line(region: &str) -> String {
    trf!("Region marked for a note: {}", region)
}
/// A word of the preview's text, offered on its own as what a note is about.
pub fn note_target_word(word: &str) -> String {
    trf!("The word \u{201c}{}\u{201d}", word)
}
/// The part of the preview's text that was selected when Notes opened.
pub fn note_target_selection(text: &str) -> String {
    trf!("The selected text \u{201c}{}\u{201d}", text)
}
/// A region typed in font units, for a note, without a pointer.
pub const NOTES_REGION_X: &str = "notes-region-x";
pub const NOTES_REGION_Y: &str = "notes-region-y";
pub const NOTES_REGION_WIDTH: &str = "notes-region-width";
pub const NOTES_REGION_HEIGHT: &str = "notes-region-height";
pub const NOTES_MARK_REGION: &str = "notes-mark-region";
/// An open note shown as a pin on the editor canvas. Pressing it opens the
/// note in Notes.
pub fn editor_note_pin(id: u64) -> String {
    format!("editor-note-{id}")
}
/// What a screen reader announces for a pin, and the status line when N
/// reaches it.
pub fn note_pin_label(id: u64, text: &str) -> String {
    trf!("Note {}: {}", id, text)
}
/// A placed mark on the editor canvas, by its order among the glyph's marks:
/// pressing it chooses it, and the arrow keys then move it.
pub fn editor_mark(index: usize) -> String {
    format!("editor-mark-{index}")
}
/// The status when a placed mark is chosen on the canvas.
pub fn mark_selected_line(item: &str) -> String {
    trf!(
        "Selected mark {}. Arrow keys move it; drag it with the mouse.",
        item
    )
}

/// Font > Compare Characters…: every character beside the same character in
/// installed fonts, most different first, as `font compare` lists them.
pub const MENU_COMPARE_CHARS: &str = "menu-compare-chars";
pub const COMPARE_CHARS_SHEET: &str = "compare-chars-sheet";
/// The fonts to compare with, in the order to try them, separated by commas.
pub const COMPARE_CHARS_FONTS: &str = "compare-chars-fonts";
/// Which characters: all, a template's, or a script's.
pub const COMPARE_CHARS_SET: &str = "compare-chars-set";
pub const COMPARE_CHARS_RUN: &str = "compare-chars-run";
pub const COMPARE_CHARS_CLOSE: &str = "compare-chars-close";
/// "Comparing…" while the command runs, then what it compared.
pub const COMPARE_CHARS_STATUS: &str = "compare-chars-status";
/// The pairs side by side, as `font compare --sheet` draws them.
pub const COMPARE_CHARS_PICTURE: &str = "compare-chars-picture";
/// The rows; its value is every row's line, one to a line.
pub const COMPARE_CHARS_TABLE: &str = "compare-chars-table";
/// One row. Pressing it opens its glyph in the editor.
pub fn compare_chars_row(index: usize) -> String {
    format!("compare-chars-row-{index}")
}
/// One row as the window shows it: the character, its glyph, the font it is
/// compared with and how different the two are.
pub fn compare_chars_line(ch: &str, glyph: &str, reference: &str, difference: f64) -> String {
    format!("{ch}  {glyph}  {reference}  {difference:.3}")
}
/// What the window says once the command has run: how many characters it
/// compared, and with how many fonts.
pub fn compare_chars_status(compared: usize, fonts: usize) -> String {
    trf!(
        "Compared {} characters with {} fonts; the most different come first",
        compared,
        fonts
    )
}

/// Font > Compare Text…: the same text in labelled rows, one per source, as
/// `loveletter render rows` sets them. A person types the text, adds rows
/// (a style of the font, the font some changes ago, another font) and
/// removes them; the window runs the command again after every change to
/// the rows, the text or the size, and after every change to the font,
/// whoever made it.
pub const MENU_COMPARE_TEXT: &str = "menu-compare-text";
pub const COMPARE_TEXT_WINDOW: &str = "compare-text-window";
/// The text that every row sets.
pub const COMPARE_TEXT_TEXT: &str = "compare-text-text";
/// The em of every row, in pixels (`render rows --size`).
pub const COMPARE_TEXT_SIZE: &str = "compare-text-size";
/// What the next row is set in: each style of the family by name, then
/// "Changes ago" and "Another font", which take the value field.
pub const COMPARE_TEXT_SOURCE: &str = "compare-text-source";
/// How many changes ago, or another font's file or installed name.
pub const COMPARE_TEXT_VALUE: &str = "compare-text-value";
/// Fills the value field from the platform's file dialog.
pub const COMPARE_TEXT_CHOOSE: &str = "compare-text-choose";
/// The next row's own caption, as `render rows --row <source>=<caption>`
/// takes it; when it is empty, the command writes the caption.
pub const COMPARE_TEXT_CAPTION: &str = "compare-text-caption";
pub const COMPARE_TEXT_ADD: &str = "compare-text-add";
/// The rows, top to bottom. Its value is one line per row
/// (`compare_text_row_line`), and each row has a Remove button
/// (`compare_text_remove`).
pub const COMPARE_TEXT_ROWS: &str = "compare-text-rows";
pub fn compare_text_remove(index: usize) -> String {
    format!("compare-text-remove-{index}")
}
/// The picture that `render rows` wrote. Its value names each row's caption
/// and what it drew (`compare_text_picture_value`), "-" before the first
/// picture.
pub const COMPARE_TEXT_PICTURE: &str = "compare-text-picture";
/// What the last run set, or why it could not; "Setting the rows…" while it runs.
pub const COMPARE_TEXT_STATUS: &str = "compare-text-status";
pub const COMPARE_TEXT_CLOSE: &str = "compare-text-close";
/// The size that the window opens with, as `render rows` takes it.
pub const COMPARE_TEXT_DEFAULT_SIZE: u32 = 48;

/// The picture's value: one line per row, its caption over the picture
/// (`label`), its source as `render rows --row` names it and the
/// `layout_sha` of what it drew, as the command replies them. Each row is
/// `(source, label, layout_sha)`.
pub fn compare_text_picture_value(rows: &[(&str, &str, &str)]) -> String {
    rows.iter()
        .map(|(source, label, sha)| format!("{label}: {source} {sha}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The row's source as `render rows --row` names it with `caption`, when
/// the person gave one.
pub fn compare_text_row_source(source: &str, caption: &str) -> String {
    match caption.trim() {
        "" => source.to_owned(),
        caption => format!("{source}={caption}"),
    }
}

/// A row in the list, named by its source in the person's words: a style by
/// its name, `3 changes ago`, another font by its installed name or by its
/// file and the folder that holds it. A caption that the person gave comes
/// first, as in `before (wlay_before/Demo.designspace)`.
pub fn compare_text_row_line(source: &str) -> String {
    // `render rows` splits a caption off at the last `=`, unless the whole
    // source names a file.
    let on_disk = source
        .split_once(':')
        .is_some_and(|(_, value)| std::path::Path::new(value.trim()).exists());
    match source.rsplit_once('=') {
        Some((body, caption)) if !on_disk && !caption.trim().is_empty() => {
            format!("{} ({})", caption.trim(), compare_text_source_line(body))
        }
        _ => compare_text_source_line(source),
    }
}

/// A row's source without its caption, in the person's words.
fn compare_text_source_line(source: &str) -> String {
    match source.split_once(':') {
        Some(("style", name)) => name.to_owned(),
        Some(("before", n)) => match n.parse::<usize>() {
            Ok(1) => tr!("1 change ago").to_owned(),
            Ok(n) => trf!("{} changes ago", n),
            Err(_) => source.to_owned(),
        },
        // The file and the folder that holds it: copies of one font differ
        // by their folders.
        Some(("font", name)) if name.contains('/') => {
            let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
            parts[parts.len().saturating_sub(2)..].join("/")
        }
        Some(("font", name)) => name.to_owned(),
        _ => source.to_owned(),
    }
}

/// The source for each item of the source menu after the styles.
pub fn compare_text_changes_item() -> &'static str {
    tr!("Changes ago")
}
pub fn compare_text_font_item() -> &'static str {
    tr!("Another font")
}

/// The status line once the rows are set: how many, and the characters that
/// each row's source lacks. `lacking` pairs a row's source with them.
pub fn compare_text_status(rows: usize, lacking: &[(&str, &str)]) -> String {
    let mut line = if rows == 1 {
        tr!("1 row set.").to_owned()
    } else {
        trf!("{} rows set.", rows)
    };
    for (source, missing) in lacking {
        line.push(' ');
        line.push_str(&trf!(
            "{} lacks {}.",
            compare_text_row_line(source),
            missing
        ));
    }
    line
}
pub fn compare_text_busy() -> &'static str {
    tr!("Setting the rows\u{2026}")
}

/// Font > Blind Reading…: sheets of characters for a reader who reads by
/// eye, and the score of that reader's answers, as `font reading sheets`
/// and `font reading score` write and score them. The sheet runs the
/// command off the main thread; nothing in the font changes.
pub const MENU_BLIND_READING: &str = "menu-blind-reading";
pub const READING_SHEET: &str = "reading-sheet";
/// What to read: [`reading_what_characters`], [`reading_what_file`] or
/// [`reading_what_set`], with [`READING_WHAT_VALUE`] for the characters, the
/// file or the set's name.
pub const READING_WHAT: &str = "reading-what";
pub const READING_WHAT_VALUE: &str = "reading-what-value";
/// Fills the value with a file of characters from the platform's dialog.
pub const READING_WHAT_CHOOSE: &str = "reading-what-choose";
/// The reference: [`reading_beside_none`], [`reading_beside_font`]
/// (`--against`, fonts separated by commas) or [`reading_beside_before`]
/// (`--before`), with [`READING_BESIDE_VALUE`].
pub const READING_BESIDE: &str = "reading-beside";
pub const READING_BESIDE_VALUE: &str = "reading-beside-value";
pub const READING_BESIDE_CHOOSE: &str = "reading-beside-choose";
/// The style of a loveletter font named as the reference (`--against-style`).
pub const READING_BESIDE_STYLE: &str = "reading-beside-style";
/// Write only the reference's set (`--reference-only`).
pub const READING_REFERENCE_ONLY: &str = "reading-reference-only";
/// Pixels per em (`--size`) and the seed of the order (`--seed`).
pub const READING_SIZE: &str = "reading-size";
pub const READING_SEED: &str = "reading-seed";
/// The folder that the sheets and the key go into (`--out`).
pub const READING_FOLDER: &str = "reading-folder";
pub const READING_FOLDER_CHOOSE: &str = "reading-folder-choose";
pub const READING_WRITE: &str = "reading-write";
/// What the last Write Sheets wrote ([`reading_written_line`]).
pub const READING_WRITTEN: &str = "reading-written";
/// Shows the folder of the sheets in the platform's file manager.
pub const READING_SHOW_FOLDER: &str = "reading-show-folder";
/// The brief to pass on to the reader with the sheets (`reader_brief`).
pub const READING_BRIEF: &str = "reading-brief";
/// The folder to score, which Write Sheets fills in, and the folders of
/// other reads of the same characters, separated by semicolons (a control
/// read, a second read).
pub const READING_SCORE_FOLDER: &str = "reading-score-folder";
pub const READING_SCORE_FOLDER_CHOOSE: &str = "reading-score-folder-choose";
pub const READING_CONTROL_FOLDER: &str = "reading-control-folder";
pub const READING_CONTROL_FOLDER_CHOOSE: &str = "reading-control-folder-choose";
/// The answer files, separated by semicolons (`--font-answers`,
/// `--reference-answers`).
pub const READING_FONT_ANSWERS: &str = "reading-font-answers";
pub const READING_FONT_ANSWERS_CHOOSE: &str = "reading-font-answers-choose";
pub const READING_REFERENCE_ANSWERS: &str = "reading-reference-answers";
pub const READING_REFERENCE_ANSWERS_CHOOSE: &str = "reading-reference-answers-choose";
pub const READING_SCORE: &str = "reading-score";
/// What the last Score found ([`reading_score_lines`]), one line each.
pub const READING_SCORE_RESULT: &str = "reading-score-result";
/// What the sheet is doing, or why it cannot.
pub const READING_STATUS: &str = "reading-status";
pub const READING_CLOSE: &str = "reading-close";
/// With [`reading_what_change`] or [`reading_what_since`]: how many of the
/// characters built on what the change wrote to read (`--sample`).
pub const READING_SAMPLE: &str = "reading-sample";
/// The command that reads one sheet (`font reading read --reader`), which
/// the sheet fills with the reader saved in the settings and saves there
/// again when it reads.
pub const READING_READER: &str = "reading-reader";
/// Read Sheets: `font reading read` on the sheets folder, which reads the
/// sheets with the reader, saves the answers and scores them.
pub const READING_READ: &str = "reading-read";
/// The size, the seed and the sample that the sheet starts with, as the
/// command's defaults.
pub const READING_DEFAULT_SIZE: u32 = 64;
pub const READING_DEFAULT_SEED: u64 = 1;
pub const READING_DEFAULT_SAMPLE: usize = 60;
pub fn reading_what_characters() -> &'static str {
    tr!("These characters")
}
pub fn reading_what_file() -> &'static str {
    tr!("The characters in a file")
}
pub fn reading_what_set() -> &'static str {
    tr!("A set of characters")
}
/// Read: the characters of the glyphs that a change wrote, and those built
/// on them (`--change`), with the change's number in the history.
pub fn reading_what_change() -> &'static str {
    tr!("The characters of a change")
}
/// Read: the same for a change and every later one (`--since`).
pub fn reading_what_since() -> &'static str {
    tr!("The characters of changes since")
}
pub fn reading_beside_none() -> &'static str {
    tr!("No reference")
}
pub fn reading_beside_font() -> &'static str {
    tr!("Another font")
}
pub fn reading_beside_before() -> &'static str {
    tr!("Changes ago")
}
/// The items of the Read menu, in the order that both apps show them. A
/// [`ReadingFields::what`] is a place in this list.
pub fn reading_what_items() -> [&'static str; 5] {
    [
        reading_what_characters(),
        reading_what_file(),
        reading_what_set(),
        reading_what_change(),
        reading_what_since(),
    ]
}
/// The items of the Beside menu, in the order that both apps show them. A
/// [`ReadingFields::beside`] is a place in this list.
pub fn reading_beside_items() -> [&'static str; 3] {
    [
        reading_beside_none(),
        reading_beside_font(),
        reading_beside_before(),
    ]
}
/// The place of [`reading_what_file`] in the Read menu: the only item that
/// Choose… serves.
pub const READING_WHAT_FILE_ITEM: usize = 1;
/// The place of [`reading_beside_font`] in the Beside menu: the only item
/// that Choose… and the style serve.
pub const READING_BESIDE_FONT_ITEM: usize = 1;
/// The place of [`reading_beside_before`] in the Beside menu. A change sets
/// its own reference, the font before it, so this item is off while the Read
/// menu names a change.
pub const READING_BESIDE_BEFORE_ITEM: usize = 2;
/// Whether the item `what` of the Read menu reads a change (`--change` or
/// `--since`). Such a read takes a sample and no Changes ago.
pub fn reading_what_is_change(what: usize) -> bool {
    what >= 3
}
/// The hint for the field beside the Read menu, for the item `what`.
pub fn reading_what_tip(what: usize) -> &'static str {
    match what {
        1 => tr!("A text file that holds the characters"),
        2 => tr!("A template such as cjk-basic, or a script such as han"),
        3 | 4 => tr!("A change's number in the history, such as 12"),
        _ => tr!("The characters to read, such as 茶菜著薄"),
    }
}
/// The hint for the field beside the Beside menu, for the item `beside`
/// while the Read menu reads a change (`change`) or not. None when the field
/// takes nothing.
pub fn reading_beside_tip(beside: usize, change: bool) -> Option<&'static str> {
    match beside {
        1 => Some(tr!(
            "Fonts separated by commas: a font file, a loveletter font, or an installed font's name"
        )),
        2 => Some(tr!("How many changes ago, 1 or more")),
        _ if change => Some(tr!("The font before the change")),
        _ => None,
    }
}

/// What the fields of the Blind Reading sheet hold, as the person left
/// them. Each app reads its controls into this. The methods turn it into
/// what `font reading sheets`, `font reading score` and `font reading read`
/// take. So both apps refuse the same mistakes in the same words. `what` and
/// `beside` are places in [`reading_what_items`] and
/// [`reading_beside_items`].
#[derive(Debug, Clone, Default)]
pub struct ReadingFields {
    pub what: usize,
    pub what_value: String,
    pub sample: String,
    pub beside: usize,
    pub beside_value: String,
    pub style: String,
    pub reference_only: bool,
    pub size: String,
    pub seed: String,
    /// The folder of the sheets: where Write Sheets writes them, and the
    /// folder that Read Sheets reads.
    pub folder: String,
    pub reader: String,
    pub score_folder: String,
    /// The folders of other reads of the same characters, separated by
    /// semicolons.
    pub other_reads: String,
    pub font_answers: String,
    pub reference_answers: String,
}

impl ReadingFields {
    /// What Write Sheets asks `font reading sheets` for, or what to fix
    /// first.
    pub fn sheets_ask(&self) -> Result<loveletter_format::ReadingSheetsAsk, &'static str> {
        let value = self.what_value.trim().to_owned();
        let change = reading_what_is_change(self.what);
        if value.is_empty() && !change {
            return Err(tr!(
                "Type the characters to read, choose a file of them, or name a set."
            ));
        }
        let mut ask = loveletter_format::ReadingSheetsAsk::default();
        match self.what {
            1 => ask.characters_file = Some(std::path::PathBuf::from(&value)),
            2 => ask.set = Some(value),
            3 | 4 => {
                let id = value.trim_start_matches('#').parse::<u64>().map_err(|_| {
                    tr!("Type the change's number from the history, a whole number.")
                })?;
                if self.what == 3 {
                    ask.change = Some(id);
                } else {
                    ask.since = Some(id);
                }
                ask.sample = Some(
                    self.sample
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| tr!("Type the sample as a whole number."))?,
                );
            }
            _ => ask.characters = Some(value),
        }
        let reference = self.beside_value.trim();
        match self.beside {
            1 => {
                ask.against = reference
                    .split(',')
                    .map(str::trim)
                    .filter(|f| !f.is_empty())
                    .map(str::to_owned)
                    .collect();
                if ask.against.is_empty() {
                    return Err(tr!("Name the reference fonts, or choose No reference."));
                }
                let style = self.style.trim();
                ask.against_style = (!style.is_empty()).then(|| style.to_owned());
            }
            2 => match reference.parse::<usize>() {
                Ok(n) if n > 0 => ask.before = Some(n),
                _ => {
                    return Err(tr!(
                        "Type how many changes ago, a whole number of 1 or more."
                    ));
                }
            },
            _ => {}
        }
        ask.reference_only = self.beside != 0 && self.reference_only;
        ask.size = match self.size.trim().parse::<f64>() {
            Ok(size) if size.is_finite() && size > 0.0 => size,
            _ => return Err(tr!("Type the size in pixels per em, a number above 0.")),
        };
        ask.seed = self
            .seed
            .trim()
            .parse::<u64>()
            .map_err(|_| tr!("Type the seed as a whole number."))?;
        let folder = self.folder.trim();
        if folder.is_empty() {
            return Err(tr!("Choose a folder for the sheets."));
        }
        ask.out = std::path::PathBuf::from(folder);
        Ok(ask)
    }

    /// What Score asks `font reading score` for: the folders (the sheets
    /// folder, then the other reads), the font's answer files and the
    /// reference's, or what to fix first. With no answer file, Score scores
    /// the answers that a read saved in the folders.
    #[allow(clippy::type_complexity)]
    pub fn score_ask(
        &self,
    ) -> Result<
        (
            Vec<std::path::PathBuf>,
            Vec<std::path::PathBuf>,
            Vec<std::path::PathBuf>,
        ),
        &'static str,
    > {
        let folder = self.score_folder.trim();
        if folder.is_empty() {
            return Err(tr!("Choose the folder of the sheets to score."));
        }
        let mut dirs = vec![std::path::PathBuf::from(folder)];
        // The other reads' folders, separated by semicolons as the answer
        // files are.
        dirs.extend(reading_answer_files(&self.other_reads));
        let font = reading_answer_files(&self.font_answers);
        let reference = reading_answer_files(&self.reference_answers);
        if font.is_empty() && reference.is_empty() && !reading_has_saved_answers(&dirs) {
            return Err(tr!(
                "Read the sheets first, or give the answers to the font's sheets, the reference's, or both."
            ));
        }
        Ok((dirs, font, reference))
    }

    /// What Read Sheets asks `font reading read` for: the folder of the
    /// sheets and the reader command, or what to fix first.
    pub fn read_ask(&self) -> Result<(std::path::PathBuf, String), &'static str> {
        let folder = self.folder.trim();
        if folder.is_empty() {
            return Err(tr!("Choose the folder of the sheets to read."));
        }
        let reader = self.reader.trim();
        if reader.is_empty() {
            return Err(tr!("Name the command that reads a sheet."));
        }
        Ok((std::path::PathBuf::from(folder), reader.to_owned()))
    }
}
/// The answer files of one field, as the person typed them: separated by
/// semicolons, with the space around each path dropped.
pub fn reading_answer_files(text: &str) -> Vec<std::path::PathBuf> {
    text.split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .collect()
}
/// The line after Write Sheets: how many characters, into which folder,
/// in which of its folders, and what was left out. `sets` pairs each set's
/// folder (`a`, `b`) with its number of sheets.
pub fn reading_written_line(
    characters: usize,
    out: &str,
    sets: &[(&str, usize)],
    not_drawn: &str,
    no_reference: &str,
) -> String {
    let folders: Vec<String> = sets
        .iter()
        .map(|(folder, sheets)| {
            if *sheets == 1 {
                trf!("{} (1 sheet)", folder)
            } else {
                trf!("{} ({} sheets)", folder, sheets)
            }
        })
        .collect();
    let mut line = trf!(
        "Wrote {} characters into {}: {}; keep key.json from the reader",
        characters,
        out,
        folders.join(", ")
    );
    if !not_drawn.is_empty() {
        line.push_str(&trf!("; the font does not draw {}", not_drawn));
    }
    if !no_reference.is_empty() {
        line.push_str(&trf!("; no reference draws {}", no_reference));
    }
    line
}
/// The line after Write Sheets for a change: how many glyphs it wrote and
/// their characters, and how many characters are built on them, with
/// those set on the sheets.
pub fn reading_change_line(change: &loveletter_format::ReadingChangeRun) -> String {
    let mut line = trf!(
        "The change wrote {} glyphs: {}",
        change.glyphs_written,
        shortened(&change.characters_written)
    );
    if change.users > 0 {
        line.push_str(&trf!(
            "; of the {} characters built on them, the sheets hold {}: {}",
            change.users,
            change.users_read.chars().count(),
            shortened(&change.users_read)
        ));
    }
    line
}
/// At most 30 characters of `text`, with an ellipsis after a longer one.
fn shortened(text: &str) -> String {
    const SHOWN: usize = 30;
    match text.char_indices().nth(SHOWN) {
        Some((at, _)) => format!("{}\u{2026}", &text[..at]),
        None => text.to_owned(),
    }
}
/// Whether any of `folders` holds answers that a read saved
/// (`answers/<set>/*.txt`), which Score scores when no answer file is named.
pub fn reading_has_saved_answers(folders: &[std::path::PathBuf]) -> bool {
    folders.iter().any(|folder| {
        std::fs::read_dir(folder.join("answers"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|set| {
                std::fs::read_dir(set.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|f| f.path().extension().is_some_and(|x| x == "txt"))
            })
    })
}
/// What Read Sheets did, one line each: the sheets read and those that
/// failed, then what the score found ([`reading_score_lines`]).
pub fn reading_read_lines(run: &loveletter_format::ReadingReadRun) -> Vec<String> {
    let mut first = if run.read.is_empty() {
        trf!(
            "Every one of the {} sheets has answers from an earlier read",
            run.sheets
        )
    } else {
        trf!("Read {} of the {} sheets", run.read.len(), run.sheets)
    };
    if let Some(f) = run.failed.first() {
        first.push_str(&trf!(
            "; the reader could not read {}: {}: {}",
            run.failed.len(),
            f.sheet,
            loveletter_ui_text::message(&f.why)
        ));
    }
    let mut lines = vec![first];
    if let Some(score) = &run.score {
        lines.extend(reading_score_lines(score));
    }
    lines
}
/// How many sheets the folder's key holds, in every set; 0 without a key
/// that can be read.
pub fn reading_sheet_count(folder: &std::path::Path) -> usize {
    use loveletter_font::blind_reading::{KEY_FILE, ReadingKey};
    std::fs::read_to_string(folder.join(KEY_FILE))
        .ok()
        .and_then(|text| ReadingKey::from_json(&text).ok())
        .map_or(0, |key| {
            key.sets
                .iter()
                .map(|set| set.sheets(key.rows_per_sheet).len())
                .sum()
        })
}
/// How many sheets of the folder have answers saved, in every set.
pub fn reading_sheets_answered(folder: &std::path::Path) -> usize {
    std::fs::read_dir(folder.join(loveletter_font::blind_reading::ANSWERS_FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .map(|set| {
            std::fs::read_dir(set.path())
                .into_iter()
                .flatten()
                .flatten()
                .filter(|f| {
                    let name = f.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("sheet-") && name.ends_with(".txt")
                })
                .count()
        })
        .sum()
}
/// While Read Sheets runs: how many sheets have answers so far.
pub fn reading_read_progress(done: usize, of: usize) -> String {
    trf!(
        "Reading the sheets: {} of {} have answers\u{2026}",
        done,
        of
    )
}
pub fn reading_read_stopped() -> &'static str {
    tr!("Stopped: the answers read so far are saved")
}
/// How one set was read: right out of answered, and the share.
fn reading_set_line(caption: &str, right: usize, answered: usize) -> String {
    let share = if answered == 0 {
        0.0
    } else {
        right as f64 * 100.0 / answered as f64
    };
    trf!(
        "{}: {} of {} read right ({}%)",
        caption,
        right,
        answered,
        format!("{share:.0}")
    )
}
/// A few misread characters, each as it was read: `门→門`, `巳→?`.
fn reading_misread_list(misread: &[(&str, Option<&str>)]) -> String {
    const SHOWN: usize = 12;
    let mut items: Vec<String> = misread
        .iter()
        .take(SHOWN)
        .map(|(c, read)| format!("{c}\u{2192}{}", read.unwrap_or("?")))
        .collect();
    if misread.len() > SHOWN {
        items.push("\u{2026}".into());
    }
    items.join(" ")
}
/// What Score found, one line each: each set's share read right, the
/// misread characters of a set read alone, the faults of the font (read
/// right in the reference, wrong in the font), and for a read before and
/// after a change, how many it made harder and easier to read. The
/// `conditions` note of the command comes last.
pub fn reading_score_lines(run: &loveletter_format::ReadingScoreRun) -> Vec<String> {
    let misread = |m: &[loveletter_format::ReadingMisread]| -> Vec<(String, Option<String>)> {
        m.iter()
            .map(|m| (m.char.clone(), m.read_as.clone()))
            .collect()
    };
    let list = |m: &[(String, Option<String>)]| {
        let m: Vec<(&str, Option<&str>)> =
            m.iter().map(|(c, r)| (c.as_str(), r.as_deref())).collect();
        reading_misread_list(&m)
    };
    let mut lines = Vec::new();
    if let Some(reads) = &run.reads {
        for (i, read) in reads.font.iter().enumerate() {
            let caption = trf!("The font, read {}", i + 1);
            lines.push(reading_set_line(&caption, read.read_right, read.answered));
        }
        for (i, read) in reads.reference.iter().enumerate() {
            let caption = trf!("The reference, read {}", i + 1);
            lines.push(reading_set_line(&caption, read.read_right, read.answered));
        }
        let faults = |f: &[loveletter_format::ReadingFaultRun]| -> Vec<(String, Option<String>)> {
            f.iter()
                .map(|f| (f.char.clone(), f.read_as.first().cloned().flatten()))
                .collect()
        };
        let confirmed = faults(&reads.confirmed);
        if confirmed.is_empty() {
            lines.push(tr!("No fault is confirmed by every read").to_owned());
        } else {
            lines.push(trf!(
                "{} faults confirmed by every read: {}",
                confirmed.len(),
                list(&confirmed)
            ));
        }
        let once = faults(&reads.read_once);
        if !once.is_empty() {
            lines.push(trf!(
                "{} faults read only once, to read again: {}",
                once.len(),
                list(&once)
            ));
        }
        let agreement = &reads.font_agreement;
        if agreement.read_again > 0 {
            lines.push(trf!(
                "The reads disagree on {} of the {} characters read again: the reader's noise",
                agreement.flipped,
                agreement.read_again
            ));
        }
        return lines;
    }
    for (score, caption) in [
        (&run.font, tr!("The font")),
        (&run.reference, tr!("The reference")),
    ] {
        if let Some(score) = score {
            lines.push(reading_set_line(caption, score.read_right, score.answered));
        }
    }
    match &run.comparison {
        Some(comparison) => {
            let faults = misread(&comparison.faults);
            if faults.is_empty() {
                lines.push(tr!("No faults: the font reads as well as the reference").to_owned());
            } else {
                lines.push(trf!(
                    "{} faults, read right in the reference and wrong in the font: {}",
                    faults.len(),
                    list(&faults)
                ));
            }
            if let Some(change) = &comparison.before_after {
                lines.push(trf!(
                    "The change made {} characters harder to read and {} easier",
                    change.worse,
                    change.better
                ));
            }
        }
        None => {
            for score in [&run.font, &run.reference].into_iter().flatten() {
                let wrong = misread(&score.misread);
                if !wrong.is_empty() {
                    lines.push(trf!("Read wrong: {}", list(&wrong)));
                }
            }
        }
    }
    if let Some(note) = &run.conditions {
        lines.push(loveletter_ui_text::message(note));
    }
    lines
}
pub fn reading_busy() -> &'static str {
    tr!("Running the blind reading\u{2026}")
}

/// Font > Compare With…: the distance to a reference font, the same table
/// that `loveletter font distance --against <ttf>` prints.
pub const MENU_COMPARE: &str = "menu-compare";
pub const COMPARE_SHEET: &str = "compare-sheet";
/// The reference font file.
pub const COMPARE_PATH: &str = "compare-path";
pub const COMPARE_CHOOSE: &str = "compare-choose";
pub const COMPARE_RUN: &str = "compare-run";
pub const COMPARE_CLOSE: &str = "compare-close";
/// The distance table, one axis per line, then the total.
pub const COMPARE_TABLE: &str = "compare-table";
pub const COMPARE_ERROR: &str = "compare-error";
/// Under the table, the preview's text set in this font over the reference,
/// the picture that `loveletter render text <text> --against <ttf>` writes.
pub const COMPARE_PROOF: &str = "compare-proof";
/// The accessible value of the proof: which two lines it shows, by the
/// `layout_sha` and `against.layout_sha` that `render text --against` reports.
pub fn proof_value(ours: &str, theirs: &str) -> String {
    format!("layout:{ours} against:{theirs}")
}

/// One axis of the distance table: quality, normalised delta, its weighted
/// share, and the command that moves it.
pub fn distance_line(quality: &str, delta: f64, weighted: f64, lever: &str) -> String {
    trf!(
        "{}: {} (weighted {}) \u{2014} {}",
        quality,
        delta,
        weighted,
        lever
    )
}

/// The whole table: every axis in order, then the total over the shared
/// characters.
pub fn distance_value(lines: &[String], total: f64, characters: usize) -> String {
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&trf!("total: {} over {} characters", total, characters));
    out
}

/// The last change that was made to the open font, by the app or by another
/// process, as the history names it. A change that was taken back reads
/// `undo <summary>`, under the actor who made the change. The line is empty
/// until the first change after the font was opened.
pub const LAST_CHANGE_LABEL: &str = "last-change-label";
pub fn last_change_line(actor: &str, summary: &str) -> String {
    trf!("Changed by {}: {}", actor, summary)
}

/// The status line while the app's own change waits for another process
/// (an agent's command) to finish its save: the font is held, the app has
/// not hung.
pub fn waiting_for_another_process_line() -> String {
    tr!("Waiting for another process to finish changing the font\u{2026}").to_owned()
}

/// Font > Metrics…: vertical metrics and units per em, as `font set-metrics`
/// takes them. An empty field keeps its current value.
pub const MENU_METRICS: &str = "menu-metrics";
pub const METRICS_SHEET: &str = "metrics-sheet";
pub const METRICS_UPM: &str = "metrics-upm";
pub const METRICS_ASCENDER: &str = "metrics-ascender";
pub const METRICS_DESCENDER: &str = "metrics-descender";
pub const METRICS_X_HEIGHT: &str = "metrics-x-height";
pub const METRICS_CAP_HEIGHT: &str = "metrics-cap-height";
pub const METRICS_ITALIC_ANGLE: &str = "metrics-italic-angle";
pub const METRICS_REMAP: &str = "metrics-remap";
pub const METRICS_APPLY: &str = "metrics-apply";
pub const METRICS_CANCEL: &str = "metrics-cancel";
pub const METRICS_ERROR: &str = "metrics-error";

/// Font > Names and Licence…: the family and style names, the version and
/// what the font states about who made it and how it is shared, as `font
/// set-info` takes them.
pub const MENU_RENAME: &str = "menu-rename";
/// The alert shown when a font cannot be opened; the app stays open.
pub const OPEN_FAILED_ALERT: &str = "open-failed-alert";
pub const OPEN_FAILED_OK: &str = "open-failed-ok";
/// Font > Add Style…: adds a new style to the family, as `font add-style`
/// does.
pub const MENU_ADD_STYLE: &str = "menu-add-style";
/// Font > Remove Style…: removes the shown style from the family, as
/// `font remove-style` does.
pub const MENU_REMOVE_STYLE: &str = "menu-remove-style";
pub const ADD_STYLE_SHEET: &str = "add-style-sheet";
pub const ADD_STYLE_NAME: &str = "add-style-name";
pub const ADD_STYLE_LOCATION: &str = "add-style-location";
pub const ADD_STYLE_FROM: &str = "add-style-from";
pub const ADD_STYLE_APPLY: &str = "add-style-apply";
pub const ADD_STYLE_CANCEL: &str = "add-style-cancel";
pub const ADD_STYLE_ERROR: &str = "add-style-error";
/// The "Draw at its weight" check box in the Add Style sheet. When it is on,
/// the new style is drawn at the weight that its place in the family sets,
/// as `font add-style` does. When it is off, the drawing is copied as it is
/// (`--weight keep`).
pub const ADD_STYLE_AT_WEIGHT: &str = "add-style-at-weight";
/// The question asked before a style is removed from the family.
pub const REMOVE_STYLE_ALERT: &str = "remove-style-alert";
pub const REMOVE_STYLE_CONFIRM: &str = "remove-style-confirm";
pub const REMOVE_STYLE_CANCEL: &str = "remove-style-cancel";
pub const RENAME_SHEET: &str = "rename-sheet";
pub const RENAME_FAMILY: &str = "rename-family";
pub const RENAME_STYLE: &str = "rename-style";
pub const RENAME_FILES: &str = "rename-files";
/// The version, as `font set-info --version` takes it.
pub const RENAME_VERSION: &str = "rename-version";
pub const RENAME_COPYRIGHT: &str = "rename-copyright";
pub const RENAME_LICENSE: &str = "rename-license";
/// The address of the licence text (`--license-url`).
pub const RENAME_LICENSE_URL: &str = "rename-license-url";
pub const RENAME_DESIGNER: &str = "rename-designer";
/// The designer's page on the web (`--designer-url`).
pub const RENAME_DESIGNER_URL: &str = "rename-designer-url";
/// Who makes or publishes the font (`--manufacturer`).
pub const RENAME_MANUFACTURER: &str = "rename-manufacturer";
/// The manufacturer's page on the web (`--manufacturer-url`).
pub const RENAME_MANUFACTURER_URL: &str = "rename-manufacturer-url";
pub const RENAME_APPLY: &str = "rename-apply";
pub const RENAME_CANCEL: &str = "rename-cancel";
pub const RENAME_ERROR: &str = "rename-error";

/// Font > Monospace…: one shared advance, or proportional again, as
/// `font set-monospace` takes it.
pub const MENU_MONOSPACE: &str = "menu-monospace";
/// Font > Hinting Check…: builds the font and hints it from its skeleton on a
/// background task, as `font hint check` does. It then lists, per glyph, the
/// zone edges and stems that the skeleton gave and whether each was hinted,
/// with the glyphs that could not be hinted first. A row shows that glyph's
/// pixels at 11, 12, 13 and 16 px, unhinted and hinted, and opens it in the
/// editor.
pub const MENU_HINT_CHECK: &str = "menu-hint-check";
pub const HINT_CHECK_SHEET: &str = "hint-check-sheet";
/// Every row, one per line.
pub const HINT_CHECK_TABLE: &str = "hint-check-table";
pub const HINT_CHECK_CLOSE: &str = "hint-check-close";
/// While the check runs, how far it got; then how many glyphs were hinted.
pub const HINT_CHECK_SUMMARY: &str = "hint-check-summary";
/// The selected glyph's pixels. Its caption names the glyph and explains how
/// to read the picture.
pub const HINT_CHECK_PREVIEW: &str = "hint-check-preview";
pub const HINT_CHECK_PREVIEW_CAPTION: &str = "hint-check-preview-caption";
/// One row. Pressing it shows the glyph's pixels and opens it in the editor.
pub fn hint_check_row(index: usize) -> String {
    format!("hint-check-row-{index}")
}
/// The summary while the font is built.
pub fn hint_check_building() -> String {
    tr!("Building the font\u{2026}").to_owned()
}
/// The summary while the glyphs are being hinted.
pub fn hint_check_progress(done: usize, total: usize) -> String {
    trf!("Hinting {} of {} glyphs\u{2026}", done, total)
}
/// The summary once done.
pub fn hint_check_summary(hinted: usize, glyphs: usize, unhinted: usize, partly: usize) -> String {
    trf!(
        "{} of {} glyphs hinted \u{b7} {} not hinted \u{b7} {} in part",
        hinted,
        glyphs,
        unhinted,
        partly
    )
}
/// A glyph that carries no hints, and why (`None`: nothing the skeleton
/// gave was found in the outline).
pub fn hint_check_unhinted_line(glyph: &str, why: Option<&str>) -> String {
    let why = match why {
        Some(why) => loveletter_ui_text::message(why),
        None => tr!("nothing the skeleton gave was found in the outline").to_owned(),
    };
    trf!("{} \u{2014} not hinted: {}", glyph, why)
}
/// A glyph hinted in part: how many of its zone edges and stems were hinted.
pub fn hint_check_partly_line(
    glyph: &str,
    zones_hinted: usize,
    zones: usize,
    stems_hinted: usize,
    stems: usize,
) -> String {
    trf!(
        "{} \u{2014} {} of {} zone edges, {} of {} stems hinted",
        glyph,
        zones_hinted,
        zones,
        stems_hinted,
        stems
    )
}
/// A fully hinted glyph.
pub fn hint_check_hinted_line(glyph: &str, zones: usize, stems: usize) -> String {
    trf!(
        "{} \u{2014} hinted: {} zone edges, {} stems",
        glyph,
        zones,
        stems
    )
}
/// A glyph built from parts in the font file.
pub fn hint_check_parts_line(glyph: &str) -> String {
    trf!(
        "{} \u{2014} built from parts, each hinted on its own",
        glyph
    )
}
/// A glyph that draws nothing.
pub fn hint_check_empty_line(glyph: &str) -> String {
    trf!("{} \u{2014} draws nothing", glyph)
}
/// The caption under the preview.
pub fn hint_check_preview_caption(glyph: Option<&str>) -> String {
    match glyph {
        Some(glyph) => trf!(
            "{}: unhinted above, hinted below, at 11, 12, 13 and 16 px",
            glyph
        ),
        None => tr!("Select a glyph to see it at 11, 12, 13 and 16 px.").to_owned(),
    }
}

/// Font > Join Check…: every pair of joined letters, scored as
/// `font join check` scores it, worst first. Each row is coloured by its
/// score and opens the letter at fault in the editor.
pub const MENU_JOIN_CHECK: &str = "menu-join-check";
pub const JOIN_CHECK_SHEET: &str = "join-check-sheet";
/// Every row, one per line.
pub const JOIN_CHECK_TABLE: &str = "join-check-table";
pub const JOIN_CHECK_CLOSE: &str = "join-check-close";
/// The worst and median score and how many pairs, as `font join check`
/// reports them.
pub const JOIN_CHECK_SUMMARY: &str = "join-check-summary";
/// One row. Pressing it opens the letter at fault in the editor.
pub fn join_check_row(index: usize) -> String {
    format!("join-check-row-{index}")
}
/// One row for a fault in a letter's own drawing that the joins reveal
/// (`drawing_faults` in `font join check`), listed after the pairs. It shows
/// the letter, what is wrong, and the command that fixes it. Pressing the row
/// opens the letter.
pub fn join_check_fault_line(fault: &loveletter_font::cursive::DrawingFault) -> String {
    trf!(
        "{}: {} \u{2014} {}",
        fault.glyph,
        loveletter_ui_text::message(&fault.message),
        fault.fix
    )
}
/// One row as the window shows it: the pair, its score, the fix.
pub fn join_check_line(left: &str, right: &str, score: f64, fix: &str) -> String {
    trf!(
        "{} {} \u{b7} {} \u{2014} {}",
        left,
        right,
        format!("{score:.1}"),
        loveletter_ui_text::message(fix)
    )
}
/// The summary over the rows: how many pairs, the worst and the median.
pub fn join_check_summary(pairs: usize, worst: f64, median: f64) -> String {
    trf!(
        "{} pairs \u{b7} worst {} \u{b7} median {}",
        pairs,
        format!("{worst:.1}"),
        format!("{median:.1}")
    )
}
/// The legibility line under the scores. It shows the share of test words
/// that the platform's text recogniser reads as written, as `font join check`
/// reports it in `legibility`. While the recogniser reads, the line says so.
/// Where no recogniser runs, it says why.
pub const JOIN_CHECK_LEGIBILITY: &str = "join-check-legibility";
/// The test words that the recogniser misread, one per line: the word, what was
/// read, the glyphs to fix.
pub const JOIN_CHECK_MISREAD: &str = "join-check-misread";
/// The spinner beside the legibility line while the recogniser reads. It is
/// in the sheet only during the reading, so a driver waits on it as on any
/// work (`AwaitWork`), however long the reading takes on the machine.
pub const JOIN_CHECK_READING: &str = "join-check-reading";
/// The legibility line after the reading: the words read as written, then
/// the share of letters read correctly on their own, with no word to guess
/// them from.
pub fn join_check_legibility(legibility: &loveletter_font::legibility::Legibility) -> String {
    let mut words = trf!(
        "Legibility {}% \u{b7} {} of {} test words read as written",
        format!("{:.0}", legibility.score * 100.0),
        legibility.words_read,
        legibility.words_tested
    );
    // Words in which the reader found no text are not misreadings and do not
    // count in the score. They are reported separately, so the share covers
    // only what was read.
    if !legibility.unread.is_empty() {
        words = trf!(
            "{} \u{b7} {} not read",
            words,
            legibility.unread.len().to_string()
        );
    }
    if legibility.characters.readings == 0 {
        return words;
    }
    trf!(
        "{} \u{b7} {}% of letters read right alone",
        words,
        format!("{:.0}", legibility.characters.score * 100.0)
    )
}
/// The legibility line while the recogniser reads.
pub fn join_check_legibility_reading() -> String {
    tr!("Reading the test words\u{2026}").to_owned()
}
/// The legibility line while the recogniser reads, with the reader's latest
/// step: which of its states it is in, and how many pictures it has read.
pub fn join_check_legibility_step(progress: &loveletter_font::progress::Progress) -> String {
    let detail: String = match progress.detail.as_str() {
        "getting ready" => tr!("getting ready").into(),
        "reading" => tr!("reading").into(),
        "ready" => tr!("ready").into(),
        "waiting for another reading to finish" => {
            tr!("waiting for another reading to finish").into()
        }
        "done" => tr!("done").into(),
        other => loveletter_ui_text::message(other),
    };
    trf!(
        "Reading the test words\u{2026} {} of {}: {}",
        progress.done,
        progress.of,
        detail
    )
}
/// The legibility line where no recogniser could read: the reason, in the
/// app's language.
pub fn join_check_legibility_unavailable(message: &str) -> String {
    trf!(
        "Legibility not read: {}",
        loveletter_ui_text::message(message)
    )
}
/// The misread words, one per line, as the sheet lists them.
pub fn join_check_misread(legibility: &loveletter_font::legibility::Legibility) -> String {
    if legibility.misread.is_empty() && legibility.unread.is_empty() {
        return tr!("Every test word reads as written.").to_owned();
    }
    let unread = legibility
        .unread
        .iter()
        .map(|w| trf!("{}: nothing read", w));
    legibility
        .misread
        .iter()
        .map(|m| {
            let mut glyphs: Vec<&str> = Vec::new();
            for g in m.faults.iter().flat_map(|f| &f.glyphs) {
                if !glyphs.contains(&g.as_str()) {
                    glyphs.push(g);
                }
            }
            if m.read.is_empty() {
                trf!("{}: nothing read", m.word)
            } else if glyphs.is_empty() {
                trf!("{} read as {}", m.word, m.read)
            } else {
                trf!(
                    "{} read as {} \u{b7} fix {}",
                    m.word,
                    m.read,
                    glyphs.join(", ")
                )
            }
        })
        .chain(unread)
        .collect::<Vec<_>>()
        .join("\n")
}
/// Join Check: fit the join scores to the pairs marked by eye, as
/// `font join learn` does.
pub const JOIN_CHECK_LEARN: &str = "join-check-learn";
/// What learning found: agreement with the marks before and after, the
/// features that the eye weighs most, and other pairs that are probably bad
/// too. Before learning, it shows how many pairs are marked.
/// The part of the line after Auto Kern that names the family's other
/// styles whose kerning does not follow their shapes (`other_styles` in the
/// reply of `kern auto`): Auto Kern kerns the style in view. Empty when every
/// other style follows, or the font has one style.
pub fn other_styles_not_kerned_line(styles: &[loveletter_format::StyleKerning]) -> String {
    let waiting: Vec<&str> = styles
        .iter()
        .filter(|s| s.state != loveletter_format::KerningOfStyle::Follows)
        .map(|s| s.style.as_str())
        .collect();
    if waiting.is_empty() {
        return String::new();
    }
    trf!(
        "not kerned yet: {} (Auto Kern kerns the style in view)",
        waiting.join(", ")
    )
}

/// The part of the last-change line that names the relatives a change to a
/// letter's spacing left behind (`relatives_left_behind` in the reply of
/// `glyph set-sidebearings` and `glyph set-advance`): each relative, its
/// side and how far it has still to move. Empty when none was left behind.
pub fn relatives_left_behind_line(behind: &[loveletter_font::relatives::LeftBehind]) -> String {
    if behind.is_empty() {
        return String::new();
    }
    let each: Vec<String> = behind
        .iter()
        .map(|b| {
            let side = if b.side == "left" {
                tr!("left")
            } else {
                tr!("right")
            };
            trf!("{} on the {} by {}", b.glyph, side, b.rest())
        })
        .collect();
    trf!(
        "left behind: {} (Sidebearings… moves each)",
        each.join(", ")
    )
}

/// The status line while an arrow key moves a mark, before it is let go:
/// the distance so far, which the release stores as one change.
pub fn mark_key_move_line(dx: f64, dy: f64) -> String {
    trf!(
        "Moving the mark by {}, {}: let go of the key to keep it",
        dx,
        dy
    )
}
pub const JOIN_CHECK_LEARNED: &str = "join-check-learned";
/// Clear Marks: take every mark away, as `font join marks --clear` does,
/// in one undo step. Grey while no pair is marked.
pub const JOIN_CHECK_CLEAR_MARKS: &str = "join-check-clear-marks";
/// The context menu of a Join Check row on Windows, where the list is one
/// stop of Tab and a row's buttons are reached through it: Open, Connect,
/// Looks Good and Looks Bad, acting on the row that the menu opened on.
pub const JOIN_CHECK_MENU_OPEN: &str = "join-check-menu-open";
pub const JOIN_CHECK_MENU_CONNECT: &str = "join-check-menu-connect";
pub const JOIN_CHECK_MENU_GOOD: &str = "join-check-menu-good";
pub const JOIN_CHECK_MENU_BAD: &str = "join-check-menu-bad";
/// The status line after Clear Marks.
pub fn join_marks_cleared_line(count: usize) -> String {
    trf!("{} join marks cleared", count)
}
/// The thumbs of a row: mark the pair good or bad by eye (`font join mark`).
/// Pressing the same thumb again removes the mark.
pub fn join_check_good(index: usize) -> String {
    format!("join-check-good-{index}")
}
pub fn join_check_bad(index: usize) -> String {
    format!("join-check-bad-{index}")
}
/// The link button of a row: connect the pair as `font join connect` does,
/// lengthening the leaving letter's exit stroke until the ink meets.
pub fn join_check_connect(index: usize) -> String {
    format!("join-check-connect-{index}")
}
/// The status line after Connect: the pair and its score before and after,
/// as `font join connect` replies them (`before`, `after`).
pub fn join_connected_line(left: &str, right: &str, before: f64, after: f64) -> String {
    trf!(
        "Connected {} {}: score {} \u{2192} {}",
        left,
        right,
        format!("{before:.1}"),
        format!("{after:.1}")
    )
}
/// The status line when Connect finds the pair's ink already meeting.
pub fn join_already_connected_line(left: &str, right: &str) -> String {
    trf!("{} {} already overlaps: nothing to connect", left, right)
}
/// A row's line with the mark that its pair carries, if any: the verdict, who
/// made it (`by`), and the correction that it came from (`implied_by`) when
/// it was not made by hand. An agent's mark says that it is kept apart.
pub fn join_check_marked_line(
    line: &str,
    marked: Option<loveletter_font::join_marks::JoinVerdict>,
    stale: bool,
    by: &str,
    implied_by: &str,
) -> String {
    use loveletter_font::join_marks::{JoinVerdict, is_person};
    let Some(v) = marked else {
        return line.to_owned();
    };
    let verdict = match v {
        JoinVerdict::Good => tr!("good"),
        JoinVerdict::Bad => tr!("bad"),
    };
    let line = if !implied_by.is_empty() {
        trf!(
            "{} \u{b7} marked {} by {}: {}",
            line,
            verdict,
            by,
            loveletter_ui_text::message(implied_by)
        )
    } else if stale {
        trf!(
            "{} \u{b7} marked {} by {}, redrawn since: mark it again",
            line,
            verdict,
            by
        )
    } else {
        trf!("{} \u{b7} marked {} by {}", line, verdict, by)
    };
    if is_person(by) || by == "unknown" {
        line
    } else {
        trf!("{} \u{b7} an agent's mark, kept apart", line)
    }
}
/// The agents whose marks are kept apart, named: empty when none.
fn join_check_kept_apart(by_actor: &[loveletter_font::join_marks::ActorMarks]) -> String {
    let agents: Vec<&str> = by_actor
        .iter()
        .filter(|a| !a.teaches)
        .map(|a| a.actor.as_str())
        .collect();
    if agents.is_empty() {
        return String::new();
    }
    let marks: usize = by_actor
        .iter()
        .filter(|a| !a.teaches)
        .map(|a| a.good + a.bad)
        .sum();
    trf!(
        "{} marks by {} are kept apart: an agent's marks do not teach",
        marks,
        agents.join(", ")
    )
}
/// The learning line before Learn from My Marks is pressed: how many pairs
/// are marked, what was learned, and which marks have gone stale.
pub fn join_check_marks(marks: &loveletter_font::join_marks::JoinMarks) -> String {
    let mut line = if marks.learned {
        trf!(
            "Scores learned from your marks: {} good, {} bad",
            marks.good,
            marks.bad
        )
    } else {
        trf!(
            "Marked {} good and {} bad \u{b7} mark a few pairs by eye, then Learn from My Marks",
            marks.good,
            marks.bad
        )
    };
    if marks.implied > 0 {
        line.push('\n');
        line.push_str(&trf!(
            "{} marked by hand, {} from your corrections",
            marks.by_hand,
            marks.implied
        ));
    }
    let apart = join_check_kept_apart(&marks.by_actor);
    if !apart.is_empty() {
        line.push('\n');
        line.push_str(&apart);
    }
    if marks.stale > 0 {
        line.push('\n');
        line.push_str(&trf!(
            "{} marked pairs were redrawn since: look at them again and mark them",
            marks.stale
        ));
    }
    line
}
/// The learning line after learning: agreement before and after, the
/// features that the eye weighs most, and other pairs that are probably bad
/// too.
pub fn join_check_learned(learned: &loveletter_font::join_marks::Learned) -> String {
    let weighs: Vec<String> = learned
        .weighs_most
        .iter()
        .take(3)
        .map(|f| loveletter_ui_text::message(&f.name))
        .collect();
    let mut line = trf!(
        "Agrees with your marks: {}% before, {}% now \u{b7} your eye weighs most: {}",
        format!("{:.0}", learned.agreement_before * 100.0),
        format!("{:.0}", learned.agreement_after * 100.0),
        weighs.join(", ")
    );
    if !learned.probably_bad.is_empty() {
        let pairs: Vec<String> = learned
            .probably_bad
            .iter()
            .map(|p| format!("{} {}", p.left, p.right))
            .collect();
        line.push('\n');
        line.push_str(&trf!(
            "Probably bad too, please check: {}",
            pairs.join(", ")
        ));
    }
    if learned.implied > 0 {
        line.push('\n');
        line.push_str(&trf!(
            "Learned from {} marks by hand and {} from your corrections",
            learned.by_hand,
            learned.implied
        ));
    }
    let apart = join_check_kept_apart(&learned.by_actor);
    if !apart.is_empty() {
        line.push('\n');
        line.push_str(&apart);
    }
    if learned.marks_stale > 0 {
        line.push('\n');
        line.push_str(&trf!(
            "{} marked pairs were redrawn since: look at them again and mark them",
            learned.marks_stale
        ));
    }
    line
}
/// Font > Join Letters: joins the letters as handwriting does, or sets
/// them apart again, as `font join on|off` does. The item is checked while
/// the letters join (`joined` in `font info`).
pub const MENU_JOIN_LETTERS: &str = "menu-join-letters";
/// The last-change line after Join Letters: how many letters now join, or
/// that they no longer do.
pub fn joined_line(on: bool, letters: usize) -> String {
    if on {
        trf!("Joined {} letters", letters)
    } else {
        tr!("Letters no longer join").to_owned()
    }
}
/// The sheet that Join Letters shows while the letters join (or stop
/// joining) off the main thread. It shows what the work is doing, and
/// Cancel. Until the font is being written, Cancel leaves the font as it was.
pub const JOIN_LETTERS_SHEET: &str = "join-letters-sheet";
pub const JOIN_LETTERS_PROGRESS: &str = "join-letters-progress";
pub const JOIN_LETTERS_CANCEL: &str = "join-letters-cancel";
/// What the Join Letters sheet shows: working out the forms, then writing
/// this style, then the family's other styles (`others`) joining their own
/// letters.
pub fn joining_progress_line(on: bool, writing: bool, others: &[String]) -> String {
    match (writing, others.is_empty(), on) {
        (false, _, true) => tr!("Joining the letters\u{2026}").to_owned(),
        (false, _, false) => tr!("Setting the letters apart\u{2026}").to_owned(),
        (true, true, _) => tr!("Writing the font\u{2026}").to_owned(),
        (true, false, true) => trf!("Joining the letters in {} too\u{2026}", others.join(", ")),
        (true, false, false) => trf!(
            "Setting the letters apart in {} too\u{2026}",
            others.join(", ")
        ),
    }
}
/// The status line after Cancel in the Join Letters sheet.
pub fn joining_cancelled_line() -> String {
    tr!("Join Letters was cancelled: the font is as it was").to_owned()
}
/// The sheet that Join Letters shows before the letters join: how ready the
/// font is (`font join readiness`), the letters that do not plug in and
/// why, Convert (`font join convert`), Join and Cancel.
pub const JOIN_READINESS_SHEET: &str = "join-readiness-sheet";
pub const JOIN_READINESS_SCORE: &str = "join-readiness-score";
pub const JOIN_READINESS_PREDICTION: &str = "join-readiness-prediction";
pub const JOIN_READINESS_LETTERS: &str = "join-readiness-letters";
pub const JOIN_READINESS_CONVERT: &str = "join-readiness-convert";
pub const JOIN_READINESS_JOIN: &str = "join-readiness-join";
pub const JOIN_READINESS_CANCEL: &str = "join-readiness-cancel";
/// How many letter ends plug in, as `font join readiness` counts them.
pub fn readiness_line(ends_ready: usize, ends: usize, score: f64) -> String {
    trf!(
        "{} of {} letter ends plug in ({}%)",
        ends_ready,
        ends,
        (score * 100.0).round()
    )
}
/// The predicted result of joining, from `prediction.quality` in
/// `font join readiness` (`clean`, `tails`, `retrofit`).
pub fn readiness_prediction_line(quality: &str) -> String {
    match quality {
        "clean" => tr!("The letters are drawn to join: the joins only meet them."),
        "tails" => tr!("Some letters will grow tails to reach the joins."),
        _ => tr!("The joins would be added on, not written: convert the letters first."),
    }
    .to_owned()
}
/// The letter ends that do not plug in, one per line as `letter: reason`,
/// at most `most` of them and how many more.
pub fn not_ready_lines(ends: &[(String, String)], most: usize) -> String {
    let mut lines: Vec<String> = ends
        .iter()
        .take(most)
        .map(|(letter, reason)| format!("{letter}: {reason}"))
        .collect();
    if ends.len() > most {
        lines.push(trf!("and {} more", ends.len() - most));
    }
    lines.join("\n")
}
/// The last-change line after Convert: how many letters were redrawn and
/// how ready the font was before and is now.
pub fn converted_line(redrawn: usize, before: f64, after: f64) -> String {
    trf!(
        "Redrew {} letters from the cursive skeletons: {}% of the letter ends plug in, was {}%",
        redrawn,
        (after * 100.0).round(),
        (before * 100.0).round()
    )
}
/// The last-change line after Join Letters, with the letters left apart and
/// the reason (`skipped` of `font join on`). For example, it names a capital
/// whose join made a word misread. `kept_by_hand` lists the forms that a
/// person edited by hand and that stayed as they are (`kept_by_hand` of
/// `font join on`); the line mentions them when there are any.
pub fn joined_apart_line(
    on: bool,
    letters: usize,
    apart: &[(String, String)],
    kept_by_hand: usize,
) -> String {
    let mut line = joined_line(on, letters);
    for (glyph, reason) in apart {
        line.push_str("; ");
        line.push_str(&trf!("{} stands apart: {}", glyph, reason));
    }
    if on && kept_by_hand > 0 {
        line.push_str("; ");
        line.push_str(&trf!("{} forms kept as drawn by hand", kept_by_hand));
    }
    line
}
/// The status line beside the glyph counts while the font's joined forms
/// come from a different join engine than this app's (`joins.stale` in
/// `font info`). The next step is Join Letters, which asks whether to draw
/// them again.
pub fn joins_stale_line() -> String {
    tr!(
        "The joined forms were drawn by an older Loveletter: choose Join Letters to draw them again"
    )
    .to_owned()
}
/// The question that Font > Join Letters asks on a font whose joined forms
/// are stale (`joins.stale` in `font info`), where it would otherwise set the
/// letters apart. The answers are: draw the forms again (`font join on`), set
/// the letters apart (`font join off`), or leave the font as it is. Draw
/// Again keeps the forms that a person edited by hand (`kept_by_hand`), as
/// the CLI keeps them, and the detail text says so. The same question then
/// also offers Draw Yours Too (`font join on --redraw`), so the hand-edited
/// forms never need a second question.
pub const JOIN_STALE_ALERT: &str = "join-stale-alert";
pub const JOIN_STALE_DRAW_AGAIN: &str = "join-stale-draw-again";
pub const JOIN_STALE_DRAW_HAND_TOO: &str = "join-stale-draw-hand-too";
pub const JOIN_STALE_SET_APART: &str = "join-stale-set-apart";
pub const JOIN_STALE_CANCEL: &str = "join-stale-cancel";
pub fn joins_stale_alert_title() -> String {
    tr!("The joined forms were drawn by an older Loveletter").to_owned()
}
pub fn joins_stale_alert_detail(kept_by_hand: usize) -> String {
    let mut detail = tr!(
        "Draw Again draws every form again from the letters as they are; Set Apart takes the forms out."
    )
    .to_owned();
    if kept_by_hand > 0 {
        detail.push(' ');
        detail.push_str(&trf!(
            "{} forms you edited by hand are kept as they are; Draw Yours Too draws those again too.",
            kept_by_hand
        ));
    }
    detail
}
/// The question that Font > Join Letters asks on a joined font with forms
/// that a person edited by hand (`kept_by_hand` of `font join on`), where it
/// would otherwise set the letters apart. The answers are: draw every form
/// again, including the person's forms (`font join on --redraw`), set the
/// letters apart (`font join off`), or leave the font as it is. For a font
/// with no such form, the app asks nothing. For a font whose joins are also
/// stale, the app asks only the stale question, with Draw Yours Too among
/// its answers.
pub const JOIN_HAND_ALERT: &str = "join-hand-alert";
pub const JOIN_HAND_DRAW_AGAIN: &str = "join-hand-draw-again";
pub const JOIN_HAND_SET_APART: &str = "join-hand-set-apart";
pub const JOIN_HAND_CANCEL: &str = "join-hand-cancel";
pub fn join_hand_alert_title(kept_by_hand: usize) -> String {
    trf!(
        "Draw the {} forms you edited by hand again too?",
        kept_by_hand
    )
}
pub fn join_hand_alert_detail() -> String {
    tr!(
        "Draw Again draws every form again from the letters as they are, yours too; Set Apart takes every form out, yours too. Either is one change that Undo takes back."
    )
    .to_owned()
}
/// The Join Check summary's suffix while the joined forms are stale.
pub fn join_check_stale_line() -> String {
    tr!("joined forms drawn by an older Loveletter: Join Letters draws them again").to_owned()
}
/// Font > Natural Variation: gives every lowercase letter variants drawn
/// from its own skeleton, rotated by position, as `font variants on|off`
/// does. The item is checked while the letters vary (`natural_variation` in
/// `font info`).
pub const MENU_NATURAL_VARIATION: &str = "menu-natural-variation";
/// The sheet that Natural Variation shows while it draws the variants: what
/// the work is doing, how far it got, and Cancel, which leaves the font as it
/// was.
pub const NATURAL_VARIATION_SHEET: &str = "natural-variation-sheet";
pub const NATURAL_VARIATION_PROGRESS: &str = "natural-variation-progress";
pub const NATURAL_VARIATION_CANCEL: &str = "natural-variation-cancel";
/// What the sheet shows while the variants are drawn: how many are done out
/// of how many.
pub fn variation_progress_line(drawn: usize, total: usize) -> String {
    if total == 0 {
        tr!("Drawing the variants\u{2026}").to_owned()
    } else {
        trf!("Drawing the variants: {} of {}\u{2026}", drawn, total)
    }
}
/// The last-change line after Natural Variation: how many letters now vary,
/// or that every letter keeps one form again.
pub fn varied_line(on: bool, letters: usize) -> String {
    if on {
        trf!("{} letters vary naturally", letters)
    } else {
        tr!("Every letter keeps one form").to_owned()
    }
}
/// The status line after Cancel in the Natural Variation sheet.
pub fn variation_cancelled_line() -> String {
    tr!("Natural variation was cancelled: the font is as it was").to_owned()
}
pub const MONOSPACE_SHEET: &str = "monospace-sheet";
pub const MONOSPACE_WIDTH: &str = "monospace-width";
pub const MONOSPACE_APPLY: &str = "monospace-apply";
pub const MONOSPACE_PROPORTIONAL: &str = "monospace-proportional";
pub const MONOSPACE_CANCEL: &str = "monospace-cancel";
pub const MONOSPACE_ERROR: &str = "monospace-error";

/// Font > Overshoot and Ink Traps…: how far round letters overshoot each
/// line, whether crotches get ink traps, and whether strokes narrow where
/// they crowd. `font set-style --rules` sets the same rules: `overshoot`,
/// `overshoot_zones`, `ink_traps` and `narrow_where_crowded`.
pub const MENU_OVERSHOOT: &str = "menu-overshoot";
pub const OVERSHOOT_SHEET: &str = "overshoot-sheet";
/// The single overshoot number that every zone is derived from.
pub const OVERSHOOT_ALL: &str = "overshoot-all";
pub const OVERSHOOT_X_HEIGHT: &str = "overshoot-x-height";
pub const OVERSHOOT_BASELINE: &str = "overshoot-baseline";
pub const OVERSHOOT_CAP_HEIGHT: &str = "overshoot-cap-height";
pub const OVERSHOOT_ASCENDER: &str = "overshoot-ascender";
pub const OVERSHOOT_DESCENDER: &str = "overshoot-descender";
/// "Ink traps in crotches": notch the crotches, sized to the pen.
pub const INK_TRAPS: &str = "ink-traps";
/// "Narrow strokes where they crowd": draw a stroke thinner where it runs
/// close beside another, so that the white between them stays open.
pub const NARROW_WHERE_CROWDED: &str = "narrow-where-crowded";
pub const OVERSHOOT_APPLY: &str = "overshoot-apply";
pub const OVERSHOOT_CANCEL: &str = "overshoot-cancel";
pub const OVERSHOOT_ERROR: &str = "overshoot-error";

/// The sheet's zone fields, top to bottom: each zone, its field's id and
/// its caption.
pub fn overshoot_zone_fields() -> [(loveletter_font::Zone, &'static str, &'static str); 5] {
    use loveletter_font::Zone;
    [
        (Zone::Ascender, OVERSHOOT_ASCENDER, tr!("Ascender:")),
        (Zone::CapHeight, OVERSHOOT_CAP_HEIGHT, tr!("Cap height:")),
        (Zone::XHeight, OVERSHOOT_X_HEIGHT, "x-height:"),
        (Zone::Baseline, OVERSHOOT_BASELINE, tr!("Baseline:")),
        (Zone::Descender, OVERSHOOT_DESCENDER, tr!("Descender:")),
    ]
}

/// What a zone field shows when the sheet opens: the zone's own number,
/// or empty when it is derived from the single overshoot.
pub fn overshoot_zone_text(
    rules: &loveletter_font::StrokeRules,
    zone: loveletter_font::Zone,
) -> String {
    rules
        .overshoot_zones
        .and_then(|z| z.get(zone))
        .map(trim_number)
        .unwrap_or_default()
}

/// The placeholder of an empty zone field: the number that it is drawn with,
/// so that nobody has to work out the ratio.
pub fn overshoot_zone_placeholder(
    rules: &loveletter_font::StrokeRules,
    zone: loveletter_font::Zone,
) -> String {
    let derived = match rules.overshoot_zones {
        // A font made before zones overshoots every line by the single number.
        None => rules.overshoot,
        Some(_) => rules.overshoot * zone.ratio(),
    };
    trf!("Derived: {}", trim_number((derived * 10.0).round() / 10.0))
}

/// The style's rules with the sheet's fields applied: the single overshoot,
/// each zone (an empty field is derived), ink traps, and narrowing where
/// strokes crowd. Every other rule is
/// kept. A font made before zones stays without them while every zone field
/// is empty. The error names, in plain words, the field to fix.
pub fn overshoot_rules(
    current: &loveletter_font::StrokeRules,
    all: &str,
    zones: &[(loveletter_font::Zone, String)],
    ink_traps: bool,
    narrow_where_crowded: bool,
) -> Result<loveletter_font::StrokeRules, String> {
    let number = |text: &str| -> Option<Option<f64>> {
        let text = text.trim();
        if text.is_empty() {
            return Some(None);
        }
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(Some)
    };
    let mut rules = current.clone();
    match number(all) {
        Some(Some(v)) => rules.overshoot = v,
        Some(None) => {}
        None => {
            return Err(tr!("Write the overshoot as a number of 0 or more, like 12.").to_owned());
        }
    }
    let mut set = loveletter_font::OvershootZones::default();
    let mut any = false;
    for (zone, text) in zones {
        match number(text) {
            Some(v) => {
                any |= v.is_some();
                set.set(*zone, v);
            }
            None => {
                let caption = overshoot_zone_fields()
                    .iter()
                    .find(|(z, _, _)| z == zone)
                    .map_or("", |(_, _, c)| *c)
                    .trim_end_matches([':', '：'])
                    .to_owned();
                return Err(trf!(
                    "Write the {} overshoot as a number of 0 or more, or leave it empty.",
                    caption
                ));
            }
        }
    }
    rules.overshoot_zones = if current.overshoot_zones.is_none() && !any {
        None
    } else {
        Some(set)
    };
    rules.ink_traps = ink_traps;
    rules.narrow_where_crowded = narrow_where_crowded;
    Ok(rules)
}

/// Font > Add Glyphs from Template…: every built-in template, each with how
/// many glyphs it would add, as `font add-template <name>` takes it.
pub const MENU_ADD_TEMPLATE: &str = "menu-add-template";
pub const ADD_TEMPLATE_SHEET: &str = "add-template-sheet";
pub const ADD_TEMPLATE_ADD: &str = "add-template-add";
pub const ADD_TEMPLATE_CANCEL: &str = "add-template-cancel";
pub const ADD_TEMPLATE_ERROR: &str = "add-template-error";
/// The choice of one template in the sheet, by its name (`cyrillic-basic`).
pub fn add_template_choice(template: &str) -> String {
    format!("add-template-{template}")
}
/// A template's line in the sheet: its script and how many glyphs it would
/// add, or that the font has them all (that choice is disabled).
pub fn add_template_caption(script: &str, missing: usize) -> String {
    if missing == 0 {
        trf!(
            "{} \u{2014} every glyph is already in the font",
            script_word(script)
        )
    } else {
        trf!("{} \u{2014} adds {} glyphs", script_word(script), missing)
    }
}
/// The last-change line after a template's glyphs were added, and the
/// characters that it left out because the font already draws them
/// (`skipped` of `font add-template`).
pub fn add_template_line(added: usize, script: &str, skipped: &[char]) -> String {
    let line = trf!("Added {} glyphs from {}", added, script_word(script));
    if skipped.is_empty() {
        return line;
    }
    let chars: Vec<String> = skipped.iter().map(char::to_string).collect();
    format!(
        "{line}; {}",
        trf!(
            "left out {} the font already draws: {}",
            skipped.len(),
            chars.join(" ")
        )
    )
}

/// Glyph > Advance…: the current glyph's advance width, as `glyph set-advance`
/// takes it.
pub const ADVANCE_SHEET: &str = "advance-sheet";
pub const ADVANCE_WIDTH: &str = "advance-width";
pub const ADVANCE_APPLY: &str = "advance-apply";
pub const ADVANCE_CANCEL: &str = "advance-cancel";
pub const ADVANCE_ERROR: &str = "advance-error";

/// Font > Marks…: define a mark or change it everywhere it is placed, as
/// `font mark set` takes it. `MARKS_PARAMS` are the kind's numbers in the
/// order in which the sheet labels them; `MARKS_USED` lists the glyphs that
/// place it.
pub const MARKS_SHEET: &str = "marks-sheet";
pub const MARKS_MARK: &str = "marks-mark";
pub const MARKS_NAME: &str = "marks-name";
pub const MARKS_KIND: &str = "marks-kind";
pub const MARKS_PARAMS: [&str; 4] = [
    "marks-param-1",
    "marks-param-2",
    "marks-param-3",
    "marks-param-4",
];
pub const MARKS_USED: &str = "marks-used";
pub const MARKS_APPLY: &str = "marks-apply";
pub const MARKS_CANCEL: &str = "marks-cancel";
pub const MARKS_ERROR: &str = "marks-error";
/// Delete Mark: `font mark delete`, enabled while no glyph places the mark.
pub const MARKS_DELETE: &str = "marks-delete";
/// The kinds that the Marks sheet offers, in the order of its popup, as the
/// `kind` of `Shape` names them.
pub const MARK_KINDS: [&str; 5] = ["circle", "ellipse", "arc", "drop", "flame"];
/// A kind's name as the sheet shows it.
pub fn mark_kind_caption(kind: &str) -> &'static str {
    match kind {
        "circle" => tr!("Circle"),
        "ellipse" => tr!("Ellipse"),
        "arc" => tr!("Arc"),
        "drop" => tr!("Drop"),
        _ => tr!("Flame"),
    }
}
/// The captions of a kind's numbers, in `MARKS_PARAMS` order; `None` leaves
/// that field unused.
pub fn mark_param_captions(kind: &str) -> [Option<&'static str>; 4] {
    match kind {
        "circle" => [Some(tr!("Radius:")), None, None, None],
        "ellipse" => [
            Some(tr!("Radius X:")),
            Some(tr!("Radius Y:")),
            Some(tr!("Angle:")),
            None,
        ],
        "arc" => [
            Some(tr!("Radius:")),
            Some(tr!("Width:")),
            Some(tr!("Start:")),
            Some(tr!("End:")),
        ],
        "drop" => [
            Some(tr!("Radius:")),
            Some(tr!("Apex:")),
            Some(tr!("Angle:")),
            None,
        ],
        _ => [
            Some(tr!("Radius:")),
            Some(tr!("Height:")),
            Some(tr!("Lean:")),
            Some(tr!("Tongue:")),
        ],
    }
}
/// What the Marks sheet shows under the mark: the glyphs that place it.
pub fn mark_used_in(glyphs: &[String]) -> String {
    if glyphs.is_empty() {
        tr!("Nowhere yet").to_string()
    } else {
        glyphs.join(" ")
    }
}
/// The last-change line after Font > Marks… applies a change.
/// The status line after Delete Mark.
pub fn mark_deleted_line(mark: &str) -> String {
    trf!("Mark {} deleted", mark)
}

pub fn mark_set_line(mark: &str, placed_in: &[String]) -> String {
    if placed_in.is_empty() {
        trf!("Mark {} set; no glyph places it yet", mark)
    } else {
        trf!("Mark {} set; {} follow", mark, placed_in.join(" "))
    }
}

/// Glyph > Marks in Glyph…: the glyph's placed marks as items to choose,
/// where each one sits, and a new placement, as `glyph place-mark` takes it.
pub const PLACEMENTS_SHEET: &str = "placements-sheet";
pub const PLACEMENTS_LIST: &str = "placements-list";
pub const PLACEMENTS_MARK: &str = "placements-mark";
pub const PLACEMENTS_X: &str = "placements-x";
pub const PLACEMENTS_Y: &str = "placements-y";
pub const PLACEMENTS_SCALE: &str = "placements-scale";
pub const PLACEMENTS_ROTATE: &str = "placements-rotate";
pub const PLACEMENTS_PLACE: &str = "placements-place";
pub const PLACEMENTS_MOVE: &str = "placements-move";
pub const PLACEMENTS_REMOVE: &str = "placements-remove";
pub const PLACEMENTS_DONE: &str = "placements-done";
pub const PLACEMENTS_ERROR: &str = "placements-error";
/// One placed mark as the sheet's list shows it.
pub fn placement_item(mark: &str, x: f64, y: f64, scale: f64, rotate_deg: f64) -> String {
    trf!(
        "{} at {}, {} (\u{d7}{}, {}\u{b0})",
        mark,
        tidy_number(x),
        tidy_number(y),
        tidy_number(scale),
        tidy_number(rotate_deg)
    )
}
/// The last-change line after placing, moving or removing a mark.
pub fn placement_line(action: PlacementAction, mark: &str, glyph: &str) -> String {
    match action {
        PlacementAction::Placed => trf!("Placed {} in {}", mark, glyph),
        PlacementAction::Moved => trf!("Moved {} in {}", mark, glyph),
        PlacementAction::Removed => trf!("Removed {} from {}", mark, glyph),
    }
}
/// What the Marks in Glyph sheet just did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementAction {
    Placed,
    Moved,
    Removed,
}

/// Glyph > Parts in Glyph…: the glyph's parts (other glyphs that it is built
/// from, not counting marks) and how each is drawn. It also takes a glyph to
/// add as a part or to link to as a whole, and where a new part sits, at what
/// scale and turn. These map to `glyph add-part`, `glyph remove-part`,
/// `glyph detach --part` and `glyph link`, one undo step each.
pub const MENU_GLYPH_PARTS: &str = "menu-glyph-parts";
pub const PARTS_SHEET: &str = "parts-sheet";
pub const PARTS_LIST: &str = "parts-list";
pub const PARTS_GLYPH: &str = "parts-glyph";
pub const PARTS_X: &str = "parts-x";
pub const PARTS_Y: &str = "parts-y";
pub const PARTS_SCALE: &str = "parts-scale";
pub const PARTS_ROTATE: &str = "parts-rotate";
pub const PARTS_ADD: &str = "parts-add";
pub const PARTS_LINK: &str = "parts-link";
pub const PARTS_REMOVE: &str = "parts-remove";
pub const PARTS_DETACH: &str = "parts-detach";
pub const PARTS_DONE: &str = "parts-done";
pub const PARTS_ERROR: &str = "parts-error";
/// Glyph > Compose from Structure…: the structure (an ideographic
/// description sequence, ⿰氵每) that the glyph is composed from, as
/// `glyph compose --ids` takes it. The field proposes the structure that the
/// glyph has stored. One undo step.
pub const MENU_GLYPH_STRUCTURE: &str = "menu-glyph-structure";
pub const STRUCTURE_SHEET: &str = "structure-sheet";
pub const STRUCTURE_FIELD: &str = "structure-field";
pub const STRUCTURE_APPLY: &str = "structure-apply";
pub const STRUCTURE_CANCEL: &str = "structure-cancel";
pub const STRUCTURE_ERROR: &str = "structure-error";
/// What Compose from Structure did, on the status row: the glyph and its
/// structure, and the parts squeezed for lack of a form (`notes` of
/// `glyph compose`), if there were any.
pub fn composed_structure_line(glyph: &str, structure: &str, squeezed: &[String]) -> String {
    if squeezed.is_empty() {
        trf!("Composed {} from {}", glyph, structure)
    } else {
        trf!(
            "Composed {} from {}; squeezed {}",
            glyph,
            structure,
            squeezed.join(" ")
        )
    }
}
/// The status row when the glyph was already composed from that structure
/// and nothing moved (`glyph compose`'s `unchanged`).
pub fn unchanged_structure_line(glyph: &str, structure: &str) -> String {
    trf!("{} is already composed from {}", glyph, structure)
}
/// Font > Compose Han…: `font compose --han <n>` (the most frequent
/// ideographs that the font lacks, from the frequency list that loveletter
/// measures the font against), or
/// `font compose --han --missing [--block <range>] [--placeholders]` (every
/// character of a block that the font lacks). It also sets that frequency
/// list (`font coverage --save-frequency <file>` / `--clear-frequency`). The
/// work runs off the main thread under the sheet, with progress and Cancel,
/// and lands as one undo step.
pub const MENU_COMPOSE_HAN: &str = "menu-compose-han";
pub const COMPOSE_HAN_SHEET: &str = "compose-han-sheet";
/// What to compose: [`compose_han_what_frequent`] or
/// [`compose_han_what_missing`].
pub const COMPOSE_HAN_WHAT: &str = "compose-han-what";
/// How many of the most frequent (`--han <n>`).
pub const COMPOSE_HAN_COUNT: &str = "compose-han-count";
/// The block to fill (`--block`).
pub const COMPOSE_HAN_BLOCK: &str = "compose-han-block";
/// Add crosses for the parts that no drawn glyph resembles (`--placeholders`).
pub const COMPOSE_HAN_PLACEHOLDERS: &str = "compose-han-placeholders";
/// The frequency list that loveletter now measures the font against:
/// [`compose_han_frequency_line`].
pub const COMPOSE_HAN_FREQUENCY: &str = "compose-han-frequency";
/// A frequency file to save with the font, typed or chosen.
pub const COMPOSE_HAN_FREQUENCY_FILE: &str = "compose-han-frequency-file";
pub const COMPOSE_HAN_FREQUENCY_CHOOSE: &str = "compose-han-frequency-choose";
/// Save the typed list with the font (`font coverage --save-frequency`).
pub const COMPOSE_HAN_FREQUENCY_SAVE: &str = "compose-han-frequency-save";
/// Go back to the built-in lists (`font coverage --clear-frequency`).
pub const COMPOSE_HAN_FREQUENCY_CLEAR: &str = "compose-han-frequency-clear";
/// Why Compose is disabled, or what the work is doing.
pub const COMPOSE_HAN_PROGRESS: &str = "compose-han-progress";
pub const COMPOSE_HAN_APPLY: &str = "compose-han-apply";
pub const COMPOSE_HAN_CANCEL: &str = "compose-han-cancel";
/// The block the sheet proposes: the CJK Unified Ideographs.
pub const COMPOSE_HAN_DEFAULT_BLOCK: &str = "U+4E00..U+9FFF";
pub fn compose_han_title() -> String {
    tr!("Compose Han Characters").to_owned()
}
pub fn compose_han_what_frequent() -> String {
    tr!("The most frequent the font lacks").to_owned()
}
pub fn compose_han_what_missing() -> String {
    tr!("Every missing character of a block").to_owned()
}
/// What the sheet shows before Compose: why Compose is disabled, or nothing.
pub fn compose_han_invalid_count_line() -> String {
    tr!("Type how many characters to compose, a whole number above 0.").to_owned()
}
pub fn compose_han_invalid_block_line() -> String {
    tr!("Type the block as its first and last code point: U+4E00..U+9FFF.").to_owned()
}
/// What the sheet shows while it works: composing, then writing the font.
pub fn compose_han_progress_line(writing: bool) -> String {
    if writing {
        writing_font_line()
    } else {
        tr!("Composing the characters\u{2026}").to_owned()
    }
}
/// The status line after Cancel in the Compose Han sheet.
pub fn compose_han_cancelled_line() -> String {
    tr!("Composing was cancelled: the font is as it was").to_owned()
}
/// The status line when there was nothing to compose.
pub fn compose_han_nothing_line() -> String {
    tr!("Nothing to compose: the font lacks none of these characters, or none can be composed")
        .to_owned()
}
/// The frequency list that loveletter measures the font against: the font's
/// own list, saved with it, or the built-in lists for the scripts that it
/// writes.
pub fn compose_han_frequency_line(saved: Option<(&str, usize)>) -> String {
    match saved {
        Some((name, n)) => trf!("Judged on {} ({} characters), saved with the font", name, n),
        None => tr!("Judged on the built-in lists for what the font writes").to_owned(),
    }
}
/// The last-change line after Compose Han, as `font compose` counts it.
pub fn composed_han_line(told: &loveletter_font::han_missing::HanComposed) -> String {
    let mut line = trf!("Composed {} Han characters", told.composed);
    if told.stand_ins > 0 {
        line.push_str(&trf!("; {} parts drawn from look-alikes", told.stand_ins));
    }
    if told.to_draw > 0 {
        if told.placeholders {
            line.push_str(&trf!(
                "; {} parts added as placeholder crosses, to draw",
                told.to_draw
            ));
        } else {
            line.push_str(&trf!(
                "; {} wait on {} parts to draw",
                told.waiting,
                told.to_draw
            ));
        }
    }
    if told.whole > 0 {
        line.push_str(&trf!(
            "; {} are whole in the structures, to draw",
            told.whole
        ));
    }
    if told.no_structure > 0 {
        line.push_str(&trf!(
            "; {} have no built-in structure, to draw",
            told.no_structure
        ));
    }
    line
}
/// Font > Link Look-alikes: `font link-lookalikes`.
pub const MENU_LINK_LOOKALIKES: &str = "menu-link-lookalikes";
/// Font > Space All Glyphs: `font space` over the whole font, by the rule
/// that the font was last spaced with as a whole, as one undo step.
pub const MENU_SPACE_FONT: &str = "menu-space-font";
/// Font > Redraw All Glyphs: `font redraw`, off the main thread, as one
/// undo step.
pub const MENU_REDRAW_FONT: &str = "menu-redraw-font";
/// The status line while Redraw All Glyphs works, and after.
pub fn redraw_font_line(changed: Option<usize>) -> String {
    match changed {
        None => tr!("Drawing every glyph again\u{2026}").to_owned(),
        Some(0) => tr!("Every glyph is drawn by this version already").to_owned(),
        Some(n) => trf!("Drew {} glyphs again", n),
    }
}
/// The status line after Space All Glyphs.
pub fn space_font_line(spaced: usize, tightness: f64) -> String {
    trf!(
        "Spaced {} glyphs at tightness {}",
        spaced,
        tidy_number(tightness)
    )
}
/// Font > Even the Colour: `font even`, worked out off the main thread. A
/// sheet shows how far it got, with Cancel, which leaves the font as it was.
/// The result is applied as one undo step when the work is done.
pub const MENU_EVEN_COLOUR: &str = "menu-even-colour";
/// Font › Even the Letters: what `font even --letters` does. Each letter
/// takes the pen scale that brings its stroke weight to its set's median.
pub const MENU_EVEN_LETTERS: &str = "menu-even-letters";
pub const EVEN_COLOUR_SHEET: &str = "even-colour-sheet";
pub const EVEN_COLOUR_PROGRESS: &str = "even-colour-progress";
pub const EVEN_COLOUR_CANCEL: &str = "even-colour-cancel";
/// What the sheet shows while the pen shares are set: how many ideographs,
/// out of how many, have been redrawn in this round.
pub fn even_colour_progress_line(done: usize, total: usize) -> String {
    if total == 0 {
        tr!("Evening the colour\u{2026}").to_owned()
    } else {
        trf!("Evening the colour: {} of {}\u{2026}", done, total)
    }
}
/// The last-change line after Even the Colour. It reports how many pen
/// shares were set, and the spread of colour before and after
/// (`spread_before` and `spread_after` of `font even`). It also reports how
/// many ideographs were held at the edge of the band: they are still off the
/// colour of the set, and their drawing must change.
/// The status line when long work started on one font ends after the
/// window opened another: the first font took the write, and this window
/// shows nothing of it.
pub fn written_elsewhere_line(font: &str) -> String {
    trf!(
        "Written to {}, which this window no longer shows; open it to see the change",
        font
    )
}

pub fn evened_line(set: usize, held: usize, before: f64, after: f64) -> String {
    let (before, after) = (tidy_number(before), tidy_number(after));
    if held == 0 {
        trf!(
            "Evened the colour of {} ideographs: spread {} \u{2192} {}",
            set,
            before,
            after
        )
    } else {
        trf!(
            "Evened the colour of {} ideographs: spread {} \u{2192} {}; {} held at the pen's edge, their drawing must change",
            set,
            before,
            after,
            held
        )
    }
}
/// The status line after Cancel in the Even the Colour sheet.
pub fn even_colour_cancelled_line() -> String {
    tr!("Evening the colour was cancelled: the font is as it was").to_owned()
}
/// Why Even the Colour is grey: the font draws every ideograph with one pen
/// ([`MENU_ONE_PEN`]), and levelling the colour would undo that.
pub fn even_colour_reason() -> String {
    tr!("The font draws every ideograph with one pen (Font › One Pen for Ideographs)").to_owned()
}
/// Font > One Pen for Ideographs: what the font aims at in the weight of its
/// ideographs, as `font weight-policy one-pen|even-colour` does, in one undo
/// step. The item is checked while the font draws every ideograph with the
/// style's pen (`one_pen`): the review then reports no dark or light spot,
/// and Even the Colour is grey. Unchecked, the font aims at an even colour,
/// as a font that never chose does.
pub const MENU_ONE_PEN: &str = "menu-one-pen";
/// Why One Pen for Ideographs shows a mixed state: the font chose one pen,
/// and the style still keeps `left` pen scales from an earlier levelling.
/// Choosing the item removes them, as `font weight-policy one-pen` does.
pub fn one_pen_mixed_reason(left: usize) -> String {
    trf!(
        "This style still keeps {} pen scales from an earlier levelling of the colour: choose One Pen for Ideographs to remove them",
        left
    )
}
/// The status line while One Pen for Ideographs removes the pen scales that
/// a style stored, which takes seconds in a large font.
/// The status line while Even the Letters measures and draws the letters.
pub fn even_letters_working_line() -> String {
    tr!("Evening the weight of the letters\u{2026}").to_owned()
}
/// The last-change line after Even the Letters: how many letters took a new
/// pen scale, in how many sets, as `font even --letters` reports them in
/// `evened` and `sets`.
pub fn evened_letters_line(letters: usize, sets: usize) -> String {
    trf!("Evened the weight of {} letters in {} sets", letters, sets)
}
/// The status line when Even the Letters finds every letter at its set's
/// weight, where `font even --letters` replies `unchanged`.
pub fn letters_even_line() -> String {
    tr!("Nothing to even: every letter is at its set's weight").to_owned()
}
pub fn one_pen_working_line(cleared: usize) -> String {
    trf!(
        "Removing {} stored pen scales, so that every ideograph is drawn with one pen\u{2026}",
        cleared
    )
}
/// The last-change line after One Pen for Ideographs. Choosing one pen also
/// removes the pen scales that `font even` stored in this style
/// (`cleared`), and keeps the pens that a person set (`kept`: a most, or a
/// pen of a glyph's own), as `font weight-policy one-pen` replies them.
pub fn one_pen_line(one_pen: bool, cleared: usize, kept: usize) -> String {
    match (one_pen, cleared, kept) {
        (false, ..) => {
            tr!("The ideographs aim at an even colour again: Even the Colour levels it").to_owned()
        }
        (true, 0, 0) => tr!(
            "Every ideograph is drawn with one pen; the review no longer asks for an even colour"
        )
        .to_owned(),
        (true, cleared, 0) => trf!(
            "Every ideograph is drawn with one pen: the choice removed {} stored pen scales in this style",
            cleared
        ),
        (true, cleared, kept) => trf!(
            "Every ideograph is drawn with one pen: the choice removed {} stored pen scales in this style and kept {} pens that a person set",
            cleared,
            kept
        ),
    }
}
/// Font > Balance the Set: `font balance`, worked out off the main thread. A
/// sheet shows how far it got, with Cancel, which leaves the font as it was.
/// The result is applied as one undo step when the work is done.
pub const MENU_BALANCE: &str = "menu-balance";
pub const BALANCE_SHEET: &str = "balance-sheet";
pub const BALANCE_PROGRESS: &str = "balance-progress";
pub const BALANCE_CANCEL: &str = "balance-cancel";
/// What the sheet shows while the characters are placed in their cells: how
/// many are done, out of how many, in this round.
pub fn balance_progress_line(done: usize, total: usize) -> String {
    if total == 0 {
        tr!("Balancing the set\u{2026}").to_owned()
    } else {
        trf!("Balancing the set: {} of {}\u{2026}", done, total)
    }
}
/// The last-change line after Balance the Set. It reports how many
/// characters were moved or scaled, and how many were off their place before
/// and after (`off_centre_before` and `off_centre_after` of `font balance`).
/// It also reports how many faces were only moved because scaling would
/// crack them (`held`).
pub fn balanced_line(set: usize, before: usize, after: usize, held: usize) -> String {
    if held == 0 {
        trf!(
            "Balanced {} ideographs: off their place {} \u{2192} {}",
            set,
            before,
            after
        )
    } else {
        trf!(
            "Balanced {} ideographs: off their place {} \u{2192} {}; {} only moved, scaled they would crack, their drawing must change",
            set,
            before,
            after,
            held
        )
    }
}
/// The status line after Cancel in the Balance the Set sheet.
pub fn balance_cancelled_line() -> String {
    tr!("Balancing the set was cancelled: the font is as it was").to_owned()
}
/// Font > Lay Out Stale Han Characters: `glyph compose --stale`, off the
/// main thread, as one undo step. Every composed character that an older
/// layout rule laid out is laid out again from the structure that it keeps;
/// `font review` counts those as `layout_stale`. A sheet shows how many are
/// laid out, of how many, with Cancel, which leaves the font as it was until
/// the font is being written.
pub const MENU_COMPOSE_STALE: &str = "menu-compose-stale";
pub const COMPOSE_STALE_SHEET: &str = "compose-stale-sheet";
pub const COMPOSE_STALE_PROGRESS: &str = "compose-stale-progress";
pub const COMPOSE_STALE_CANCEL: &str = "compose-stale-cancel";
/// What the sheet shows while the characters are laid out: how many are
/// done, out of how many.
pub fn compose_stale_progress_line(done: usize, total: usize) -> String {
    if total == 0 {
        tr!("Laying out the stale Han characters\u{2026}").to_owned()
    } else {
        trf!(
            "Laying out the stale Han characters: {} of {}\u{2026}",
            done,
            total
        )
    }
}
/// The line after Lay Out Stale Han Characters, from the counts that `glyph
/// compose --stale` replies: how many it chose, how many it laid out with
/// parts that moved (`composed`), how many only took the rule's version
/// (`version_updated`), and the characters left as they were (`left`),
/// each as its character (or glyph name) and the reason.
pub fn composed_stale_line(
    chosen: usize,
    composed: usize,
    version_updated: usize,
    left: &[(&str, &str)],
) -> String {
    if chosen == 0 {
        return tr!("Nothing to lay out: no composed Han character was laid out by an older rule")
            .to_owned();
    }
    let mut line = trf!("Laid out {} stale Han characters again", composed);
    if version_updated > 0 {
        line.push_str(&trf!(
            "; {} kept their parts and took the new layout version",
            version_updated
        ));
    }
    if let Some((first, why)) = left.first() {
        line.push_str(&trf!(
            "; {} left as they were, {} because {}",
            left.len(),
            first,
            loveletter_ui_text::message(why)
        ));
    }
    line
}
pub fn compose_stale_cancelled_line() -> String {
    tr!("Laying out the stale Han characters was cancelled: the font is as it was").to_owned()
}
/// Font > Add Code Ligatures: `font add-code-ligatures`.
pub const MENU_ADD_CODE_LIGATURES: &str = "menu-add-code-ligatures";
/// The status line after Font > Add Code Ligatures: how many were added and
/// redrawn, and the ones that the font's letters could not draw.
pub fn code_ligatures_line(added: usize, replaced: usize, skipped: &[String]) -> String {
    let done = trf!("Added {} code ligatures, drew {} again", added, replaced);
    if skipped.is_empty() {
        done
    } else {
        trf!("{}; missing letters for: {}", done, skipped.join(" "))
    }
}
/// One part as the Parts in Glyph list shows it: the glyph, where its
/// origin sits, and how it is drawn (`parts` in `glyph show`).
pub fn part_item(part: &str, x: f64, y: f64, drawn: loveletter_font::parts::PartDrawn) -> String {
    let at = trf!("{} at {}, {}", part, tidy_number(x), tidy_number(y));
    match drawn {
        loveletter_font::parts::PartDrawn::Skeleton => {
            trf!("{}: its skeleton, drawn with this glyph's pen", at)
        }
        loveletter_font::parts::PartDrawn::Outline => trf!("{}: its outline, placed as it is", at),
    }
}

/// A part's scale and turn from the Parts in Glyph fields, as
/// `glyph add-part --scale --rotate` takes them: an empty field means 1 and
/// 0. `number` reads one field (None when it is empty), or returns what to
/// fix.
pub fn part_scale_and_turn(
    scale: Result<Option<f64>, String>,
    rotate: Result<Option<f64>, String>,
) -> Result<(f64, f64), String> {
    let scale = scale?.unwrap_or(1.0);
    if scale <= 0.0 {
        return Err(trf!(
            "Write {} as a number greater than 0.",
            tr!("Scale:").trim_end_matches([':', '\u{ff1a}'])
        ));
    }
    Ok((scale, rotate?.unwrap_or(0.0)))
}
/// What the Parts in Glyph sheet just did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartAction {
    Added,
    Removed,
    Detached,
    Linked,
}
/// The last-change line after the Parts in Glyph sheet changes a glyph.
/// `part` is the part added, removed or detached, or the glyph linked to.
pub fn part_line(action: PartAction, part: &str, glyph: &str) -> String {
    match action {
        PartAction::Added => trf!("Added {} to {}", part, glyph),
        PartAction::Removed => trf!("Took {} out of {}", part, glyph),
        PartAction::Detached => trf!("Detached {} in {}: its own strokes now", part, glyph),
        PartAction::Linked => trf!("{} is drawn as {}", glyph, part),
    }
}
/// What the editor shows over a look-alike linked as a whole to `source`. It
/// has no points of its own, so the line says what draws it and how to
/// change it.
pub fn linked_line(source: &str) -> String {
    trf!(
        "Drawn as {}: redraw {} to change both, or detach it in Glyph \u{203a} Parts in Glyph\u{2026}",
        source,
        source
    )
}
/// The status line after Font > Link Look-alikes: how many were linked, and
/// the look-alikes that stay drawn their own way.
pub fn look_alikes_line(linked: usize, different: &[String]) -> String {
    match (linked, different.is_empty()) {
        (0, true) => {
            tr!("Nothing to link: every look-alike is linked or has no letter to follow").to_owned()
        }
        (0, false) => trf!(
            "Nothing to link; drawn their own way: {}",
            different.join(" ")
        ),
        (n, true) => trf!("Linked {} look-alikes", n),
        (n, false) => trf!(
            "Linked {} look-alikes; drawn their own way: {}",
            n,
            different.join(" ")
        ),
    }
}
/// A number as the mark sheets show it: whole numbers without a point,
/// others to two places, trailing zeros dropped.
pub fn tidy_number(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// Glyph > Aperture…: open or close the mouth of open letters, as
/// `glyph aperture` takes it: the glyphs (the field's glyph first), and the
/// change in x-heights. `APERTURE_NOW` shows the first glyph's current
/// aperture.
pub const APERTURE_SHEET: &str = "aperture-sheet";
pub const APERTURE_GLYPHS: &str = "aperture-glyphs";
pub const APERTURE_NOW: &str = "aperture-now";
pub const APERTURE_BY: &str = "aperture-by";
pub const APERTURE_APPLY: &str = "aperture-apply";
pub const APERTURE_CANCEL: &str = "aperture-cancel";
pub const APERTURE_ERROR: &str = "aperture-error";
/// What the Aperture sheet shows for the glyph's mouth as it is.
pub fn aperture_now(aperture: Option<f64>) -> String {
    match aperture {
        Some(a) => trf!("{} x-heights", format!("{a:.2}")),
        None => tr!("No mouth to open or close").to_string(),
    }
}
/// The last-change line after Aperture: each glyph as `c 0.81 → 0.76`, with
/// the requested value when the drawing fell short, and the skipped glyphs.
pub fn aperture_line(changes: &[(&str, f64, f64, f64)], skipped: &[&str]) -> String {
    let mut parts: Vec<String> = changes
        .iter()
        .map(|&(glyph, before, after, asked)| {
            let reached = format!("{glyph} {before:.2} \u{2192} {after:.2}");
            if (after - before - asked).abs() > 0.01 {
                trf!("{} of {} asked", reached, format!("{asked:+}"))
            } else {
                reached
            }
        })
        .collect();
    if !skipped.is_empty() {
        parts.push(trf!("skipped {}", skipped.join(", ")));
    }
    trf!("Aperture: {}", parts.join("; "))
}

/// Glyph > Sidebearings…: the white beside the ink, as `glyph set-sidebearings`
/// takes it. An empty side keeps its current value.
pub const SIDEBEARINGS_SHEET: &str = "sidebearings-sheet";
pub const SIDEBEARINGS_LEFT: &str = "sidebearings-left";
pub const SIDEBEARINGS_RIGHT: &str = "sidebearings-right";
pub const SIDEBEARINGS_APPLY: &str = "sidebearings-apply";
pub const SIDEBEARINGS_CANCEL: &str = "sidebearings-cancel";
pub const SIDEBEARINGS_ERROR: &str = "sidebearings-error";

/// Glyph > Transform…: the glyph's drawing scaled across and up, about the
/// left edge of its ink or its middle, with both sidebearings kept, as
/// `glyph transform` does it. An empty scale keeps that direction as it is.
pub const TRANSFORM_SHEET: &str = "transform-sheet";
/// The factor across (`--scale-x`): 0.9 makes the glyph a tenth narrower.
pub const TRANSFORM_SCALE_X: &str = "transform-scale-x";
/// The factor up (`--scale-y`).
pub const TRANSFORM_SCALE_Y: &str = "transform-scale-y";
/// The point to scale about (`--about`): [`transform_about_left`] or
/// [`transform_about_centre`].
pub const TRANSFORM_ABOUT: &str = "transform-about";
pub const TRANSFORM_APPLY: &str = "transform-apply";
pub const TRANSFORM_CANCEL: &str = "transform-cancel";
pub const TRANSFORM_ERROR: &str = "transform-error";
pub fn transform_about_left() -> &'static str {
    tr!("The left edge of the ink")
}
pub fn transform_about_centre() -> &'static str {
    tr!("The middle of the ink")
}
/// The last-change line after Transform: how the advance and the width of
/// the ink moved, as `glyph transform` replies them under `transformed`.
pub fn transformed_line(
    glyph: &str,
    moved: &loveletter_font::glyph_transform::Transformed,
) -> String {
    trf!(
        "Scaled {}: advance {} \u{2192} {}, ink {} \u{2192} {} wide",
        glyph,
        tidy_number(moved.advance_before),
        tidy_number(moved.advance),
        tidy_number(moved.ink_width_before),
        tidy_number(moved.ink_width)
    )
}

/// Glyph > Unicode…: the code points, as `glyph set-unicodes` takes them,
/// comma separated (`U+0061, b`).
pub const MENU_GLYPH_UNICODES: &str = "menu-glyph-unicodes";
pub const UNICODES_SHEET: &str = "unicodes-sheet";
pub const UNICODES_FIELD: &str = "unicodes-field";
pub const UNICODES_APPLY: &str = "unicodes-apply";
pub const UNICODES_CANCEL: &str = "unicodes-cancel";
pub const UNICODES_ERROR: &str = "unicodes-error";

/// Glyph > Anchors…: the attachment points, as `glyph set-anchors` takes them
/// (a JSON array of {name, x, y}).
pub const MENU_GLYPH_ANCHORS: &str = "menu-glyph-anchors";
pub const ANCHORS_SHEET: &str = "anchors-sheet";
pub const ANCHORS_FIELD: &str = "anchors-field";
pub const ANCHORS_APPLY: &str = "anchors-apply";
pub const ANCHORS_CANCEL: &str = "anchors-cancel";
pub const ANCHORS_ERROR: &str = "anchors-error";

/// Kern > Set Pair…: one kerning pair, as `kern set` takes it.
pub const MENU_KERN: &str = "menu-kern";
pub const MENU_KERN_SET: &str = "menu-kern-set";
/// Window: the standard items of a Mac app, with the open windows that AppKit
/// lists under them.
pub const MENU_WINDOW: &str = "menu-window";
/// Window > Minimize (Command-M).
pub const MENU_WINDOW_MINIMIZE: &str = "menu-window-minimize";
/// Window > Zoom.
pub const MENU_WINDOW_ZOOM: &str = "menu-window-zoom";
/// Window > Bring All to Front.
pub const MENU_WINDOW_FRONT: &str = "menu-window-front";
pub const KERN_SET_SHEET: &str = "kern-set-sheet";
pub const KERN_SET_LEFT: &str = "kern-set-left";
pub const KERN_SET_RIGHT: &str = "kern-set-right";
pub const KERN_SET_VALUE: &str = "kern-set-value";
/// The Vertical box in the Set Kern Pair sheet. When it is ticked, the pair
/// kerns a column (upper over lower), as `kern set --vertical` does. The
/// fields' captions then read Upper and Lower, and the preview draws the
/// column.
pub const KERN_SET_VERTICAL: &str = "kern-set-vertical";
pub const KERN_SET_APPLY: &str = "kern-set-apply";
pub const KERN_SET_CANCEL: &str = "kern-set-cancel";
pub const KERN_SET_ERROR: &str = "kern-set-error";
/// The pair drawn at the value being typed, before Apply. Its accessible
/// value names the layout that it shows (`preview_value`, the `layout_sha` of
/// `kern try`'s candidate at that value), or `preview_value("-")` without a
/// pair.
pub const KERN_SET_PREVIEW: &str = "kern-set-preview";
/// After Apply: the pairs that the voice re-kerned along with the hand pair,
/// as `kern set` names them under `rekerned_pairs`
/// ([`kern_set_rekerned_line`]); empty when none moved. After Keep Only This
/// Pair, it says that only the pair was kept ([`kern_set_kept_only_line`]).
pub const KERN_SET_REKERNED: &str = "kern-set-rekerned";
/// Keep Only This Pair: undo the re-kern and keep the hand pair, as
/// `kern set --no-rekern` does. Shown only after an Apply that moved pairs.
pub const KERN_SET_KEEP_ONLY: &str = "kern-set-keep-only";
/// How many re-kerned pairs the line names before counting the rest.
pub const KERN_SET_REKERNED_NAMED: usize = 4;

/// The pairs that a hand pair re-kerned, as the Set Kern Pair sheet lists them:
/// `Also re-kerned 140 pairs: T·c -20 → -25, T·e -18 → -24, … and 136
/// more`. Empty when none moved.
pub fn kern_set_rekerned_line(moves: &[loveletter_font::session::KernMove]) -> String {
    if moves.is_empty() {
        return String::new();
    }
    let named: Vec<String> = moves
        .iter()
        .take(KERN_SET_REKERNED_NAMED)
        .map(|m| {
            format!(
                "{}·{} {} → {}",
                m.left,
                m.right,
                trim_number(m.before.unwrap_or(0.0)),
                trim_number(m.after.unwrap_or(0.0))
            )
        })
        .collect();
    let listed = if moves.len() > KERN_SET_REKERNED_NAMED {
        trf!(
            "{} and {} more",
            named.join(", "),
            moves.len() - KERN_SET_REKERNED_NAMED
        )
    } else {
        named.join(", ")
    };
    trf!("Also re-kerned {} pairs: {}", moves.len(), listed)
}

/// What the sheet shows after Keep Only This Pair: the hand pair stays, and
/// the re-kerned pairs are back as they were.
pub fn kern_set_kept_only_line(left: &str, right: &str, pairs: usize) -> String {
    trf!(
        "Kept only {}·{}; {} pairs are as they were.",
        left,
        right,
        pairs
    )
}

/// The "Import Letters from a Picture" window: a picture with boxes drawn
/// over it, and the commands that propose or import what they name.
pub const BOXES_WINDOW: &str = "boxes-window";
pub const BOXES_CANVAS: &str = "boxes-canvas";
/// The list of the boxes, one row each, beside the picture. Its value is
/// the rows' values, one a line.
pub const BOXES_ROWS: &str = "boxes-rows";
/// The i-th box drawn on the picture, in reading order. Its value is
/// `canvas_value` for the canvas and `box_value` for a box, so that a test can see
/// what the window holds without reading pixels.
pub fn box_id(index: usize) -> String {
    format!("boxes-box-{index}")
}
pub fn box_value(letter: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!("{letter}@{x:.0},{y:.0},{w:.0},{h:.0}")
}
/// The canvas reports `boxes:<picture>:<count>`: which picture is open, and
/// how many boxes are on it.
pub fn canvas_value(picture: &str, count: usize) -> String {
    format!("boxes:{picture}:{count}")
}
/// The same while Show Ink is on: the canvas shows the picture's ink, as
/// `boxes ink` writes it, in place of the picture.
pub fn canvas_value_with_ink(picture: &str, count: usize, ink: bool) -> String {
    if ink {
        format!("{}:ink", canvas_value(picture, count))
    } else {
        canvas_value(picture, count)
    }
}
/// Show Ink: the canvas shows the picture's ink as the tracer reads it,
/// with its paper, stains and uneven light removed (`boxes ink`).
pub const BOXES_SHOW_INK: &str = "boxes-show-ink";
/// The status once the ink is shown, from the size that `boxes ink`
/// replies.
pub fn ink_shown_line(width: u64, height: u64) -> String {
    trf!(
        "The ink as the tracer reads it, {} by {} pixels",
        width,
        height
    )
}
/// The picture to open, typed rather than chosen: a file dialog is not
/// something a test can drive.
pub const BOXES_PICTURE: &str = "boxes-picture";
pub const BOXES_LETTER: &str = "boxes-letter";
pub const BOXES_OPEN: &str = "boxes-open";
pub const BOXES_ANNOTATE: &str = "boxes-annotate";
pub const BOXES_IMPORT: &str = "boxes-import";
pub const BOXES_SAVE: &str = "boxes-save";
pub const BOXES_CLOSE: &str = "boxes-close";
pub const BOXES_STATUS: &str = "boxes-status";
/// Present in the window only while its command runs (a reading, an import),
/// with the status line saying which. A test waits on it rather than for a
/// fixed time. Cancel ends the work: a reading at once, and an import unless
/// the font is already being saved, in which case the save finishes.
pub const BOXES_PROGRESS: &str = "boxes-progress";
pub const BOXES_CANCEL: &str = "boxes-cancel";
/// File > Import Letters from a Picture…
pub const MENU_IMPORT_LETTERS: &str = "menu-import-letters";
/// The editor's own way in from a picture: choose one, box a letter, and take
/// that box as the tracing background for the glyph being edited.
pub const EDITOR_TRACE_PICTURE: &str = "editor-trace-picture";
pub const BOXES_USE: &str = "boxes-use";

/// About: the app's name, version, author and repository, as
/// `loveletter version` reports them, with the logo. Nothing a person can
/// change.
pub const MENU_ABOUT: &str = "menu-about";
pub const ABOUT_WINDOW: &str = "about-window";
pub const ABOUT_LOGO: &str = "about-logo";
pub const ABOUT_NAME: &str = "about-name";
pub const ABOUT_VERSION: &str = "about-version";
pub const ABOUT_AUTHOR: &str = "about-author";
/// The link to the repository. It shows the address, and it opens the address
/// in the person's web browser only when the person presses it.
pub const ABOUT_REPOSITORY: &str = "about-repository";
pub const ABOUT_CLOSE: &str = "about-close";
/// The Details row of the Linux About dialog. libadwaita keeps the Website
/// row on the page that this row opens.
pub const ABOUT_DETAILS: &str = "about-details";
/// The strings that About shows, shared with the CLI so that the two cannot
/// drift apart.
pub const APP_TITLE: &str = "Loveletter";
pub const APP_AUTHOR: &str = "Vladimir \"nettsundere\" Kiselev";
/// Where the project lives: `repository` in the workspace's `Cargo.toml`,
/// which the CLI's `version` reads too.
pub const APP_REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// The address where a person reports a problem.
pub fn about_issues_address() -> String {
    format!("{APP_REPOSITORY}/issues")
}
/// What a screen reader says the repository link does.
pub fn about_repository_help() -> &'static str {
    tr!("Opens the repository in the web browser")
}
pub fn about_version_line(version: &str) -> String {
    trf!("Version {}", version)
}
pub fn about_author_line(author: &str) -> String {
    trf!("by {}", author)
}

/// The editor's Delete Stroke: removes the stroke of the selected handle.
pub const EDITOR_DELETE_STROKE: &str = "editor-delete-stroke";
/// The editor's Add Stroke: a stem at the centre, selected, to drag into shape.
pub const EDITOR_ADD_STROKE: &str = "editor-add-stroke";

/// The letters field of the picture window: the letters that the sheet
/// holds, in reading order. When it is filled, Propose names the ink's shapes
/// with these letters where the counts agree, the way
/// `font scan --letters … --annotate` does.
pub const BOXES_LETTERS: &str = "boxes-letters";
/// Join the selected boxes into one (the selected box and the one pressed
/// before it, when only one is selected). The first keeps its letter.
pub const BOXES_MERGE: &str = "boxes-merge";
/// Remove the selected boxes: a speck is not a letter.
pub const BOXES_DELETE: &str = "boxes-delete";
/// The status after Cancel ended a reading: the boxes file is as it was.
pub fn reading_cancelled_line() -> String {
    tr!("Reading cancelled: the boxes are as they were").to_owned()
}
/// The status after Cancel ended an import, or a box taken for a glyph,
/// before the font was saved.
pub fn font_as_it_was_line() -> String {
    tr!("Cancelled: the font is as it was").to_owned()
}
/// The status line after Propose took the reader's boxes.
pub fn proposed_line(count: usize) -> String {
    trf!(
        "Proposed {} boxes. Correct the letters, then Import.",
        count
    )
}
/// The status line after Propose took the ink's own boxes instead of the
/// reader's: how many shapes, whether the letters field named them, and how
/// many the reader read. A person then knows why the names are or are not
/// there.
pub fn ink_boxes_line(shapes: usize, reader: usize, named: bool) -> String {
    let read = if reader == 0 {
        tr!("none").to_string()
    } else {
        reader.to_string()
    };
    if named {
        trf!(
            "{} shapes from the ink, named in reading order; the reader read {}. Check the letters, then Import.",
            shapes,
            read
        )
    } else {
        trf!(
            "{} shapes from the ink; the reader read {} \u{2014} name them, then Import.",
            shapes,
            read
        )
    }
}
/// The status line after two boxes were joined.
pub fn merged_line(letter: &str, count: usize) -> String {
    if letter.is_empty() {
        trf!(
            "Joined two boxes into one; {} boxes now. Type its letter.",
            count
        )
    } else {
        trf!("Joined two boxes into `{}`; {} boxes now.", letter, count)
    }
}
/// The status line after boxes were removed.
pub fn deleted_line(removed: usize, count: usize) -> String {
    trf!("Removed {}; {} boxes now.", removed, count)
}
/// The selected box's place, x,y,w,h in the picture's pixels: shown when a
/// box is pressed, and typed to move or reshape it, as `boxes set --box`
/// takes it.
pub const BOXES_PLACE: &str = "boxes-place";
/// A box's place as the place field shows it and `boxes set --box` takes it.
pub fn box_place(x: f64, y: f64, w: f64, h: f64) -> String {
    format!("{x:.0},{y:.0},{w:.0},{h:.0}")
}
/// The place typed into the field, when it parses as one: four numbers, with
/// a size above zero. Anything else is a place half typed, and is ignored
/// until it is complete.
pub fn parse_box_place(text: &str) -> Option<(f64, f64, f64, f64)> {
    let numbers: Vec<f64> = text
        .split(',')
        .map(|part| part.trim().parse::<f64>().ok())
        .collect::<Option<Vec<f64>>>()?;
    match numbers[..] {
        [x, y, w, h] if x >= 0.0 && y >= 0.0 && w >= 1.0 && h >= 1.0 => Some((x, y, w, h)),
        _ => None,
    }
}
/// The status line after a box was moved or reshaped.
pub fn placed_line(number: usize, x: f64, y: f64, w: f64, h: f64) -> String {
    trf!("Box {} is at {}.", number, box_place(x, y, w, h))
}

/// The editor's Add Point: splits the segment ending at the selected
/// on-curve handle at its middle, and selects the new point. This is
/// `glyph add-point` from the CLI.
pub const EDITOR_ADD_POINT: &str = "editor-add-point";
/// The editor's Delete Point: removes the selected on-curve point, joining
/// its neighbours with a line. This is `glyph delete-point` from the CLI.
pub const EDITOR_DELETE_POINT: &str = "editor-delete-point";
/// The editor's Zoom to Fit: fits the drawing to the canvas again, as when it
/// opens (the same as the primary modifier with 0). To zoom in and out, use
/// the primary modifier with = and -, a pinch on the trackpad, or Ctrl+scroll
/// on GNOME. Scrolling pans.
pub const EDITOR_ZOOM_FIT: &str = "editor-zoom-fit";
/// What is appended to the canvas value while the drawing is zoomed:
/// `:zoom:<factor>` to two decimals. Nothing is appended when the drawing is
/// fitted, so the value of a fitted canvas is exactly what `editor_value`
/// returns.
pub fn editor_zoom_suffix(zoom: f64) -> String {
    if (zoom - 1.0).abs() < 1e-9 {
        String::new()
    } else {
        let mut text = format!("{zoom:.2}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        format!(":zoom:{text}")
    }
}
/// What is appended to the canvas value while the drawing is framed wider
/// than the line band (left to advance, descender to ascender) to hold ink
/// outside it, such as an accent or a mark above the ascender:
/// `:frame:<x0>,<y0>,<x1>,<y1>` in whole font units. Nothing is appended when
/// the band holds everything, so the value of such a canvas is exactly what
/// `editor_value` returns. It comes before the zoom suffix.
pub fn editor_frame_suffix(shown: [f64; 4], band: [f64; 4]) -> String {
    let whole = |r: [f64; 4]| r.map(|v| v.round() as i64);
    let shown = whole(shown);
    if shown == whole(band) {
        String::new()
    } else {
        let [x0, y0, x1, y1] = shown;
        format!(":frame:{x0},{y0},{x1},{y1}")
    }
}
/// The View menu (macOS): how the editor shows the glyph.
pub const MENU_VIEW: &str = "menu-view";
/// The Font menu of the menu bar, where the Windows app has one. On macOS
/// the item carries no identifier.
pub const MENU_FONT: &str = "menu-font";
/// The Help menu of the menu bar, on Windows.
pub const MENU_HELP: &str = "menu-help";
/// Show Neighbours: the edited glyph set between context letters, drawn
/// lighter, with the font's own layout (joined forms in a joined font).
/// It is a View menu item on macOS (Shift-Command-N) and a check button over
/// the canvas on GNOME (Ctrl+Shift+N). It is on by default in a joined font.
/// The choice is stored per font, as `glyph context` reads it.
pub const EDITOR_SHOW_NEIGHBOURS: &str = "editor-show-neighbours";
/// The context field over the canvas: the letters around the glyph, `_`
/// standing for it (`o_e`); empty for the glyph's default (`n_n`, `о_о`,
/// `H_H`, `О_О`). Stored per font.
pub const EDITOR_NEIGHBOURS: &str = "editor-neighbours";
/// What is appended to the canvas value while neighbours are shown:
/// `:context:<context>:before:<units>:after:<units>`. The units say how far
/// the letters reach on either side, in whole font units, as `before` and
/// `after` in the reply of `glyph context`. `:joined` follows when the glyph
/// takes a joined form there. Nothing is appended while the neighbours are
/// hidden.
pub fn editor_neighbours_suffix(context: &str, before: f64, after: f64, joined: bool) -> String {
    let mut v = format!(
        ":context:{context}:before:{}:after:{}",
        before.round() as i64,
        after.round() as i64
    );
    if joined {
        v.push_str(":joined");
    }
    v
}
/// What is appended to the canvas value for a letter of a joined font, which
/// has plugs: `:plugged:` and the plugs that its ends sit on
/// (`entry-low,exit-low`, as `glyph plugs` names them), or `none`. Nothing is
/// appended for a glyph with no plugs. It comes after the neighbours.
pub fn editor_plugged_suffix(plugged: &[String]) -> String {
    if plugged.is_empty() {
        ":plugged:none".to_owned()
    } else {
        format!(":plugged:{}", plugged.join(","))
    }
}
/// The editor's Previous and Next: the glyph before or after the edited
/// one in the font's glyph order (wrapping at the ends), as `glyph list`
/// orders them. The main window's glyph field follows, so the two never
/// disagree. Keyboard: the primary modifier with [ and ] on macOS, with
/// Page Up and Page Down on GNOME.
pub const EDITOR_PREV_GLYPH: &str = "editor-prev-glyph";
pub const EDITOR_NEXT_GLYPH: &str = "editor-next-glyph";

/// The editor's Extract Strokes: recovers strokes from the baked outline and
/// lets them drive it again. It keeps the outline as the foreground
/// reference, so that a person can compare the original with the re-derived
/// drawing. This is `glyph extract-strokes --keep-reference` from the CLI.
/// The status line then reports how faithful the result is, as
/// `fidelity_line` writes it.
pub const EDITOR_EXTRACT_STROKES: &str = "editor-extract-strokes";
pub fn fidelity_line(found: usize, fidelity: f64) -> String {
    let fidelity = format!("{fidelity:.2}");
    if found == 1 {
        trf!(
            "Extracted {} stroke, fidelity {}. The original outline stays underneath as the reference.",
            found,
            fidelity
        )
    } else {
        trf!(
            "Extracted {} strokes, fidelity {}. The original outline stays underneath as the reference.",
            found,
            fidelity
        )
    }
}

/// Glyph > Shaping…: which contextual form of a joining letter the glyph
/// is, as `glyph set-shaping` takes it: two checkboxes for `join_left` and
/// `join_right`. Clear works as `--none`.
pub const MENU_GLYPH_SHAPING: &str = "menu-glyph-shaping";
pub const SHAPING_SHEET: &str = "shaping-sheet";
pub const SHAPING_JOIN_LEFT: &str = "shaping-join-left";
pub const SHAPING_JOIN_RIGHT: &str = "shaping-join-right";
pub const SHAPING_APPLY: &str = "shaping-apply";
pub const SHAPING_CLEAR: &str = "shaping-clear";
pub const SHAPING_CANCEL: &str = "shaping-cancel";
pub const SHAPING_ERROR: &str = "shaping-error";

/// Glyph > Reordering…: which form of a reordered cluster the glyph is, as
/// `glyph set-reordering` takes it: the consonants of a conjunct (comma
/// separated), the position of a reduced form, or the reph. Clear works as
/// `--none`.
pub const MENU_GLYPH_REORDERING: &str = "menu-glyph-reordering";
pub const REORDERING_SHEET: &str = "reordering-sheet";
pub const REORDERING_CONJUNCT_OF: &str = "reordering-conjunct-of";
/// A popup of `HALF_FORMS`; its value is the chosen word.
pub const REORDERING_HALF_FORM: &str = "reordering-half-form";
pub const REORDERING_REPH: &str = "reordering-reph";
pub const REORDERING_APPLY: &str = "reordering-apply";
pub const REORDERING_CLEAR: &str = "reordering-clear";
pub const REORDERING_CANCEL: &str = "reordering-cancel";
pub const REORDERING_ERROR: &str = "reordering-error";
/// The positions the half-form popup offers, in order; the first means the
/// glyph is not a reduced form. The words are the descriptor's own.
pub const HALF_FORM_NONE: &str = "none";
pub const HALF_FORMS: [&str; 6] = [HALF_FORM_NONE, "half", "below", "above", "post", "pre"];

/// Settings (Preferences on Linux): the language the app speaks, as
/// `loveletter settings set language` sets it. The popup lists System first,
/// then each language by its own name.
pub const MENU_SETTINGS: &str = "menu-settings";
pub const SETTINGS_WINDOW: &str = "settings-window";
pub const SETTINGS_LANGUAGE: &str = "settings-language";
/// The Back button of the Settings page, where Settings is a page of the
/// window (Windows).
pub const SETTINGS_BACK: &str = "settings-back";

/// Stamped on every key event the blackbox driver posts, in the event's
/// source user-data field. Under test the app accepts only stamped keys, so
/// a person who types while a run uses the front window cannot type into the
/// test.
pub const DRIVER_KEY_STAMP: i64 = 0x4c6f_7665;

/// Font > Compose Ligatures…: the letter whose ligatures to compose from the
/// font's own letters, as `font add-ligatures --compose` takes it.
pub const MENU_COMPOSE_LIGATURES: &str = "menu-compose-ligatures";
pub const COMPOSE_SHEET: &str = "compose-sheet";
pub const COMPOSE_LETTER: &str = "compose-letter";
pub const COMPOSE_APPLY: &str = "compose-apply";
pub const COMPOSE_CANCEL: &str = "compose-cancel";
pub const COMPOSE_ERROR: &str = "compose-error";
/// What Compose did, on the status row: how many, and what it skipped.
pub fn composed_line(count: usize, lead: &str, skipped: &[String]) -> String {
    if skipped.is_empty() {
        trf!("Composed {} ligatures of {}", count, lead)
    } else {
        trf!(
            "Composed {} ligatures of {}; skipped {}",
            count,
            lead,
            skipped.join(" ")
        )
    }
}

/// Glyph > Copy From Font…: a glyph copied from another font, as
/// `glyph copy --from` takes it.
pub const MENU_GLYPH_COPY: &str = "menu-glyph-copy";

// The right-click menu on a glyph cell: copy the character, or its name.
pub const COPY_CHARACTER: &str = "copy-character";
pub const COPY_GLYPH_NAME: &str = "copy-glyph-name";

// File > Import Font…: a shipping font read in as a font of its own.
pub const MENU_IMPORT_FONT: &str = "menu-import-font";
pub const IMPORT_SHEET: &str = "import-sheet";
pub const IMPORT_PATH: &str = "import-path";
pub const IMPORT_CHOOSE: &str = "import-choose";
pub const IMPORT_OUT: &str = "import-out";
pub const IMPORT_CHOOSE_OUT: &str = "import-choose-out";
pub const IMPORT_FAMILY: &str = "import-family";
pub const IMPORT_STYLE: &str = "import-style";
pub const IMPORT_ERROR: &str = "import-error";
pub const IMPORT_APPLY: &str = "import-apply";
pub const IMPORT_CANCEL: &str = "import-cancel";

// Font > Kerning Voice…: the numbers that scale the measure to this font.
pub const MENU_KERN_VOICE: &str = "menu-kern-voice";
pub const VOICE_SHEET: &str = "voice-sheet";
pub const VOICE_CAPITALS: &str = "voice-capitals";
pub const VOICE_CAPITAL_LOWER: &str = "voice-capital-lower";
pub const VOICE_LOWERCASE: &str = "voice-lowercase";
pub const VOICE_LOWER_CAPITAL: &str = "voice-lower-capital";
pub const VOICE_PUNCTUATION: &str = "voice-punctuation";
pub const VOICE_SOURCE: &str = "voice-source";
pub const VOICE_FIT: &str = "voice-fit";
pub const VOICE_RESET: &str = "voice-reset";
pub const VOICE_APPLY: &str = "voice-apply";
pub const VOICE_CANCEL: &str = "voice-cancel";
pub const VOICE_ERROR: &str = "voice-error";
/// Font › Reference Fonts…: the sheet of the installed reference
/// fonts, as `kern reference show` reads them.
pub const MENU_REFERENCE_FONTS: &str = "menu-reference-fonts";
pub const REFERENCES_SHEET: &str = "references-sheet";
/// How many of the references vote, or that they are being read.
pub const REFERENCES_SUMMARY: &str = "references-summary";
/// The spinner while the references are read: work that a driver waits on.
pub const REFERENCES_READING: &str = "references-reading";
/// Every reference, one per line ([`reference_line`]).
pub const REFERENCES_TABLE: &str = "references-table";
/// How many references are marked good and bad (`kern reference marks`).
pub const REFERENCES_MARKS: &str = "references-marks";
/// Use Their Voice: `kern reference show --set`.
pub const REFERENCES_SET: &str = "references-set";
pub const REFERENCES_CLOSE: &str = "references-close";
pub const REFERENCES_ERROR: &str = "references-error";
/// One row of the list: pressing it chooses that reference.
pub fn reference_row(index: usize) -> String {
    format!("reference-row-{index}")
}
/// Mark the chosen reference good or bad by eye, or take its mark away, as
/// `kern reference mark <font> good|bad|clear` does.
pub const REFERENCES_GOOD: &str = "references-good";
pub const REFERENCES_BAD: &str = "references-bad";
pub const REFERENCES_CLEAR: &str = "references-clear";

/// One reference as the sheet keeps it: the file that a mark names, the
/// line that the list shows, and its mark.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceRow {
    pub file: String,
    pub line: String,
    pub mark: Option<loveletter_font::kern_reference::ReferenceVerdict>,
}

impl ReferenceRow {
    /// The row of one reference that `kern reference show` replied, with its
    /// mark on `font`.
    pub fn new(
        font: &loveletter_font::Font,
        file: &str,
        family: &str,
        style: &str,
        votes: bool,
        excluded: Option<&str>,
    ) -> Self {
        let mark = loveletter_font::kern_reference::mark_of(font, file).map(|m| m.verdict);
        ReferenceRow {
            file: file.to_owned(),
            line: reference_line(family, style, votes, excluded, mark),
            mark,
        }
    }

    /// Whether pressing Mark Good (`Some(Good)`), Mark Bad (`Some(Bad)`) or
    /// Clear Mark (`None`) would change this reference's mark.
    pub fn would_change(
        &self,
        verdict: Option<loveletter_font::kern_reference::ReferenceVerdict>,
    ) -> bool {
        self.mark != verdict
    }
}
/// One reference as the list shows it: its name, whether it votes or why it
/// is left out, and its mark, as `kern reference show` replies them
/// (`family`, `style`, `votes`, `excluded`, and `marks`).
pub fn reference_line(
    family: &str,
    style: &str,
    votes: bool,
    excluded: Option<&str>,
    mark: Option<loveletter_font::kern_reference::ReferenceVerdict>,
) -> String {
    use loveletter_font::kern_reference::ReferenceVerdict;
    let state = if votes {
        tr!("votes").to_owned()
    } else {
        trf!(
            "left out: {}",
            loveletter_ui_text::message(excluded.unwrap_or_default())
        )
    };
    let mark = match mark {
        Some(ReferenceVerdict::Good) => format!(" \u{b7} {}", tr!("marked good")),
        Some(ReferenceVerdict::Bad) => format!(" \u{b7} {}", tr!("marked bad")),
        None => String::new(),
    };
    format!("{family} {style} \u{2014} {state}{mark}")
}
/// The list as its value: one reference per line.
pub fn references_value(lines: &[String]) -> String {
    if lines.is_empty() {
        tr!("No reference fonts are installed.").into()
    } else {
        lines.join("\n")
    }
}
/// The line over the list once the references are read.
pub fn references_summary(voting: usize, total: usize) -> String {
    trf!("{} of {} references vote", voting, total)
}
/// The status line after Use Their Voice.
pub fn references_voice_line(voting: usize) -> String {
    trf!("Voice taken from {} references", voting)
}
/// The line under the list: how many references the font marks good and
/// bad, as `kern reference marks` lists them.
pub fn reference_marks_line(font: &loveletter_font::Font) -> String {
    use loveletter_font::kern_reference::ReferenceVerdict;
    let count = |verdict| {
        font.reference_marks
            .iter()
            .filter(|m| m.verdict == verdict)
            .count()
    };
    reference_marks_counted(count(ReferenceVerdict::Good), count(ReferenceVerdict::Bad))
}
/// The same line from the two counts.
pub fn reference_marks_counted(good: usize, bad: usize) -> String {
    trf!("Marked {} good and {} bad", good, bad)
}
/// Who kerned the hand pairs that the voice learns from (`kern marks`).
pub const VOICE_MARKS: &str = "voice-marks";
/// Teach the Voice: `kern marks --teach`.
pub const VOICE_TEACH: &str = "voice-teach";

/// After an edit: the pairs that it kerned again, on the last-change line.
pub fn rekerned_line(pairs: usize) -> String {
    trf!("Re-kerned {} pairs", pairs)
}

/// After an import: what came in.
pub fn imported_line(glyphs: usize, pairs: usize) -> String {
    trf!("Imported {} glyphs and {} kerning pairs", glyphs, pairs)
}

/// Where the kerning voice comes from, as the Voice sheet and the Kerning
/// Check show it: what `kern voice show` reports as `source`. One hand pair
/// is enough to fit a voice, so the count is the number of pairs that the
/// fit read.
pub fn voice_line(source: loveletter_font::VoiceSource) -> String {
    match source {
        loveletter_font::VoiceSource::Set => tr!("Voice set on the font").to_owned(),
        loveletter_font::VoiceSource::Fitted {
            pairs,
            text: Some(text),
        } => trf!(
            "Voice learned from hand pairs on {} pairs of letters, {}% of the gaps in text",
            pairs,
            format!("{:.1}", text * 100.0)
        ),
        loveletter_font::VoiceSource::Fitted { pairs, text: None } => {
            trf!(
                "Voice learned from hand pairs on {} pairs of letters",
                pairs
            )
        }
        loveletter_font::VoiceSource::Plain => tr!("The measure's own voice").to_owned(),
    }
}

/// A kerning side in the user's words: a glyph's name, or a class by the
/// name that it got from its first member (`public.kern1.T` is `T`).
fn side_word(side: &str) -> &str {
    side.strip_prefix(loveletter_font::layout::KERN_GROUP_LEFT)
        .or_else(|| side.strip_prefix(loveletter_font::layout::KERN_GROUP_RIGHT))
        .unwrap_or(side)
}

/// Who kerned the pairs that the voice learns from, as the Voice sheet shows
/// it: what `kern marks` reports. The pairs that an agent kerned wait for the
/// person, and the first few are named.
pub fn voice_marks_line(marks: &loveletter_font::kern_marks::KernMarks) -> String {
    const NAMED: usize = 4;
    if marks.marks.is_empty() {
        return tr!("No pair is kerned by hand yet: each one you set teaches the voice").to_owned();
    }
    if marks.kept_apart == 0 {
        return trf!(
            "Learns from the {} pairs kerned by hand, every one yours",
            marks.teaching
        );
    }
    let agents: Vec<&str> = marks
        .by_actor
        .iter()
        .filter(|a| a.pairs > a.teaching)
        .map(|a| a.actor.as_str())
        .collect();
    let mut pairs: Vec<String> = marks
        .marks
        .iter()
        .filter(|m| !m.teaches)
        .take(NAMED)
        .map(|m| format!("{}\u{b7}{}", side_word(&m.left), side_word(&m.right)))
        .collect();
    if marks.kept_apart > NAMED {
        pairs.push("\u{2026}".into());
    }
    trf!(
        "Learns from {} of your pairs; {} an agent kerned wait for you ({}: {}): Teach the Voice makes them yours",
        marks.teaching,
        marks.kept_apart,
        agents.join(", "),
        pairs.join(" ")
    )
}

pub const COPY_SHEET: &str = "copy-sheet";
pub const COPY_FROM: &str = "copy-from";
pub const COPY_CHOOSE: &str = "copy-choose";
pub const COPY_GLYPH: &str = "copy-glyph";
pub const COPY_AS: &str = "copy-as";
pub const COPY_APPLY: &str = "copy-apply";
pub const COPY_CANCEL: &str = "copy-cancel";
pub const COPY_ERROR: &str = "copy-error";
/// What Copy did, on the status row.
pub fn copied_line(glyph: &str, from: &str) -> String {
    trf!("Copied {} from {}", glyph, from)
}
/// What Copy did, on the status row, naming the parts and marks that this
/// font lacked and that came along with the glyph (`brought_along` in the
/// CLI's reply), so that a new glyph never appears unannounced.
pub fn copied_with_parts_line(glyph: &str, from: &str, brought_along: &[String]) -> String {
    if brought_along.is_empty() {
        return copied_line(glyph, from);
    }
    trf!(
        "Copied {} from {}, with {}",
        glyph,
        from,
        brought_along.join(", ")
    )
}

// Kerning that follows the shapes (`kern auto`, `kern auto --off`).

/// Font > Stop Auto Kern: the kerning stops following the shapes, and the
/// table stays as it is. This is what `kern auto --off` does, in one undo
/// step. The menu offers it whenever the font has an automatic kerning run to
/// stop: while its kerning follows the shapes and while it waits, as the CLI
/// accepts `--off` in both states. It is disabled where there is no automatic
/// kerning, or where the kerning already stays as it is.
pub const MENU_STOP_AUTO_KERN: &str = "menu-stop-auto-kern";
/// The last-change line after Stop Auto Kern.
pub fn auto_kern_stopped_line() -> String {
    tr!("Kerning no longer follows the shapes").to_owned()
}
/// The last-change line after an edit that would have kerned its glyphs
/// again, in a font whose table waits for Auto Kern (`kerning_waits` in the
/// CLI's reply). It appears beside whatever else the line says, as
/// "Re-kerned N pairs" does.
pub fn kerning_waited_line() -> String {
    tr!("Kerning waits for Auto Kern: the table stayed as it is").to_owned()
}
/// Spacing & Kerning: one line on whether the font's kerning follows its
/// shapes — `state` in `kern list`.
pub const SPACING_KERNING_STATE: &str = "spacing-kerning-state";
/// That line, in both the Spacing sheet and the Kerning Check: no automatic
/// kerning yet (no pair in the table that a person did not set), following,
/// staying as it is, or waiting, with the reason and the way out.
pub fn kerning_state_line(font: &loveletter_font::Font) -> String {
    let state = loveletter_font::KerningState::of(font);
    if let Some(reason) = state.waits_because() {
        let reason = loveletter_ui_text::message(&reason);
        let mut letters = reason.chars();
        let sentence: String = match letters.next() {
            Some(first) => first.to_uppercase().chain(letters).collect(),
            None => reason,
        };
        return trf!("{}. Auto Kern takes the current measure.", sentence);
    }
    if state.follows() {
        return tr!("Kerning follows the shapes").to_owned();
    }
    let automatic = font
        .kerning
        .iter()
        .any(|(left, row)| row.keys().any(|right| !font.kerned_by_hand(left, right)));
    if automatic {
        tr!("Kerning stays as it is").to_owned()
    } else {
        tr!("No automatic kerning yet").to_owned()
    }
}

// Spacing & Kerning: why the loaded pair is kerned as it is. These are the
// three sentences of `kern explain`, each hidden while it is empty (and all
// three until a pair is loaded). They are read on Load. Set Kern and Clear
// Kern close the sheet, so the next Load shows what they did.
pub const SPACING_KERN_BECAUSE: &str = "spacing-kern-because";
pub const SPACING_KERN_IN_FONT: &str = "spacing-kern-in-font";
pub const SPACING_KERN_NEXT: &str = "spacing-kern-next";

// Font > Kerning Check…: the pairs most worth a look, one at a time, the
// most telling first (`kern check`). An answer is a kern set by hand on the
// sides that the look names (`kern set <left side> <right side> <value>`),
// in one undo step. The voice learns from it. Where kerning follows the
// shapes, the same undo step also kerns the rest of the font again.
pub const MENU_KERNING_CHECK: &str = "menu-kerning-check";
pub const KERNING_CHECK_SHEET: &str = "kerning-check-sheet";
/// How many pairs are answered and what share of the gaps in text they
/// decide: [`kerning_check_progress_line`].
pub const KERNING_CHECK_PROGRESS: &str = "kerning-check-progress";
/// The pair, drawn in the font with the kern being tried. Its accessible
/// value is the pair as text (`text` of the look: `To`).
pub const KERNING_CHECK_PAIR: &str = "kerning-check-pair";
/// Up to three words that hold the pair, drawn the same way. Its
/// accessible value is the words with a space between them.
pub const KERNING_CHECK_WORDS: &str = "kerning-check-words";
/// The kern being tried, a number field. It starts at the kern that text
/// currently shows for the pair.
pub const KERNING_CHECK_VALUE: &str = "kerning-check-value";
/// What the measure gives the pair: [`kerning_check_measured_line`].
pub const KERNING_CHECK_MEASURED: &str = "kerning-check-measured";
/// What else the answer sets: [`kerning_check_alike_line`].
pub const KERNING_CHECK_ALIKE: &str = "kerning-check-alike";
/// A check box: the answer is set on the two glyphs, not on their sides.
pub const KERNING_CHECK_THIS_PAIR_ONLY: &str = "kerning-check-this-pair-only";
/// Move the kern being tried by [`KERNING_CHECK_STEP`]; the Left and Right
/// arrow keys do the same while the number field is not being typed in.
pub const KERNING_CHECK_TIGHTER: &str = "kerning-check-tighter";
pub const KERNING_CHECK_LOOSER: &str = "kerning-check-looser";
/// Record the answer and show the next look. The default button (Return).
pub const KERNING_CHECK_ACCEPT: &str = "kerning-check-accept";
/// Show the next look and record nothing; a skipped look does not come back
/// until the sheet is closed.
pub const KERNING_CHECK_SKIP: &str = "kerning-check-skip";
/// Close the sheet (Escape).
pub const KERNING_CHECK_DONE: &str = "kerning-check-done";
/// The voice that the answers have taught so far: [`voice_line`].
pub const KERNING_CHECK_VOICE: &str = "kerning-check-voice";
/// Whether the rest of the font moves with an answer:
/// [`kerning_state_line`].
pub const KERNING_CHECK_STATE: &str = "kerning-check-state";
/// Shown in place of the look when there is none:
/// [`kerning_check_empty_line`].
pub const KERNING_CHECK_EMPTY: &str = "kerning-check-empty";
pub const KERNING_CHECK_ERROR: &str = "kerning-check-error";
/// The pairs set by hand whose ink runs together in this style (`collisions`
/// of `kern check`; a style copied from another keeps its hand pairs):
/// [`kerning_check_collisions_line`], empty while there are none.
pub const KERNING_CHECK_COLLISIONS: &str = "kerning-check-collisions";
/// Hand Back Colliding Pairs: returns every one of them to the measure in
/// one undo step, as `kern delete --colliding` does. Shown only while there
/// are some.
pub const KERNING_CHECK_HAND_BACK: &str = "kerning-check-hand-back";
/// The colliding hand pairs, each with its kern and the tightest kern that
/// its ink allows: `T·o -160 (allows -95)`. Empty when there are none.
pub fn kerning_check_collisions_line(collisions: &[loveletter_font::HandCollision]) -> String {
    if collisions.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = collisions
        .iter()
        .map(|c| {
            trf!(
                "{}·{} {} (allows {})",
                c.left,
                c.right,
                trim_number(c.value),
                trim_number(c.allows)
            )
        })
        .collect();
    trf!(
        "Set by hand tighter than this style's ink allows: {}",
        pairs.join(", ")
    )
}
/// How far Tighter, Looser and the arrow keys move the kern, in font units.
pub const KERNING_CHECK_STEP: f64 = 5.0;

/// The hint under the look.
pub fn kerning_check_hint() -> &'static str {
    tr!("Look at the pair in the words. Move it until it reads even; Return keeps it.")
}

/// `checked` and `covered` of `kern check`, as the sheet shows them.
pub fn kerning_check_progress_line(check: &loveletter_font::KernCheck) -> String {
    trf!(
        "Answered: {}. They decide {}% of the gaps in text.",
        check.checked,
        format!("{:.1}", check.covered * 100.0)
    )
}

/// The words of a look as the sheet's accessible value.
pub fn kerning_check_words_value(look: &loveletter_font::CheckPair) -> String {
    look.words.join(" ")
}

/// `measured` of a look.
pub fn kerning_check_measured_line(look: &loveletter_font::CheckPair) -> String {
    if look.measured == 0.0 {
        tr!("The measure leaves this pair alone").to_owned()
    } else {
        trf!("The measure gives {}", trim_number(look.measured))
    }
}

/// What else an answer on the look's sides sets: the pairs that it reaches
/// beside its own, and how many of them occur in words. In a font with no
/// automatic kerning yet (`kerned` of `kern check` is false), the sides have
/// no classes, so the line says what to do first.
pub fn kerning_check_alike_line(look: &loveletter_font::CheckPair, kerned: bool) -> String {
    if !kerned {
        return tr!(
            "Sets this pair only. Auto Kern first, and an answer reaches every pair that reads alike."
        )
        .to_owned();
    }
    let others = look.answer.pairs.saturating_sub(1);
    if others == 0 {
        return tr!("Sets this pair only").to_owned();
    }
    let named: Vec<&str> = look.answer.alike.iter().map(|a| a.text.as_str()).collect();
    if named.is_empty() {
        trf!("Also sets {} pairs that read alike", others)
    } else {
        trf!(
            "Also sets {} pairs that read alike: {}",
            others,
            named.join(" ")
        )
    }
}

/// What the alike line shows while "This pair only" is ticked: the answer
/// goes on the two glyphs and reaches nothing else.
pub fn kerning_check_this_pair_line() -> String {
    tr!("Sets this pair only").to_owned()
}

/// What the sheet shows when there is no look to show: every pair that the
/// measure kerns is answered, or the font draws no pair that the measure
/// kerns.
pub fn kerning_check_empty_line(check: &loveletter_font::KernCheck) -> String {
    if check.checked > 0 {
        tr!("Nothing left to look at: every pair the measure kerns has an answer.").to_owned()
    } else {
        tr!("Nothing to look at: no two of this font's drawn glyphs make a pair the measure kerns.")
            .to_owned()
    }
}

// Alternates: a glyph that replaces another under a feature, as
// `glyph alternate` makes it and `font features` lists it.

/// The order in which the glyph grid shows the font's glyphs. It is the
/// font's glyph order, except that an alternate sits right after the glyph
/// that it replaces, after that glyph's other alternates in the order in
/// which their features apply. So `U`, `U.ss01` and `U.salt` appear
/// together. An alternate whose glyph is missing keeps its own place. Both
/// apps lay out the grid in this order, and Previous and Next in the editor
/// follow it.
pub fn grid_glyphs(font: &loveletter_font::Font) -> Vec<&loveletter_font::Glyph> {
    // A glyph that is placed beside another rather than where the order
    // puts it: its base is in the font and is not an alternate itself.
    let beside_base = |g: &loveletter_font::Glyph| {
        g.alternate.as_ref().is_some_and(|a| {
            a.of != g.name
                && font
                    .glyphs
                    .get(&a.of)
                    .is_some_and(|base| base.alternate.is_none())
        })
    };
    // Group the alternates by their base once. `alternates_of` would scan
    // every glyph again for each base, which makes the grid quadratic in a
    // font of thousands of glyphs.
    let alternates = loveletter_font::alternates::alternates_by_base(font);
    let mut out = Vec::with_capacity(font.glyphs.len());
    for g in font.ordered_glyphs() {
        // Coding ligatures are shown together after everything else.
        if beside_base(g) || loveletter_font::code_ligatures::is_code_glyph(g) {
            continue;
        }
        out.push(g);
        if g.alternate.is_none() {
            out.extend(
                alternates
                    .get(g.name.as_str())
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|a| a.name != g.name),
            );
        }
    }
    out.extend(loveletter_font::code_ligatures::grouped(font));
    out
}

/// The badge on an alternate's grid cell: its feature tag (`salt`). Its
/// accessible description says what it is, [`alternate_cell_description`].
pub fn glyph_cell_alternate(name: &str) -> String {
    format!("glyph-cell-{name}-alternate")
}

/// What a screen reader announces for an alternate's badge:
/// `Alternate of U, salt`.
pub fn alternate_cell_description(of: &str, tag: &str) -> String {
    trf!("Alternate of {}, {}", of, tag)
}

/// An alternate's badge and what a screen reader announces for it: the
/// feature tag and [`alternate_cell_description`]. For a regional form
/// (`locl` with a language), it is the locale that the form is for and
/// `Japanese form of uni76F4`.
pub fn alternate_cell_badge(alternate: &loveletter_font::Alternate) -> (String, String) {
    let tag = alternate.feature.tag();
    if alternate.feature == loveletter_font::AlternateFeature::Locl
        && let Some(language) = alternate.language.as_deref()
        && let Some(locale) = loveletter_font::language_bcp47(language)
    {
        return (
            locale.to_owned(),
            trf!("{} form of {}", locale_name(language), alternate.of),
        );
    }
    let description = alternate_cell_description(&alternate.of, &tag);
    (tag, description)
}

/// The badge on a base's grid cell while it has regional forms; its
/// accessible description says which, [`forms_cell_badge`].
pub fn glyph_cell_forms(name: &str) -> String {
    format!("glyph-cell-{name}-forms")
}

/// A base's badge and what a screen reader announces for it, from the
/// OpenType languages that its forms are for: the locales (`ja, zh-Hant`) and
/// `Has forms: Japanese, Traditional Chinese`.
pub fn forms_cell_badge(languages: &[&str]) -> (String, String) {
    let locales: Vec<&str> = languages
        .iter()
        .map(|l| loveletter_font::language_bcp47(l).unwrap_or(l))
        .collect();
    let names: Vec<String> = languages.iter().map(|l| locale_name(l)).collect();
    (locales.join(", "), trf!("Has forms: {}", names.join(", ")))
}

/// The badge that a grid cell carries, when it has one: its identifier, its
/// text and what a screen reader announces for it. An alternate's badge comes first
/// ([`glyph_cell_alternate`], [`alternate_cell_badge`]); a base with
/// regional forms gets [`glyph_cell_forms`] and [`forms_cell_badge`], from
/// `forms` (`loveletter_font::locale_forms::bases_with_forms`).
pub fn glyph_cell_badge(
    glyph: &loveletter_font::Glyph,
    forms: &std::collections::BTreeMap<&str, Vec<&'static str>>,
) -> Option<(String, String, String)> {
    if let Some(alternate) = &glyph.alternate {
        let (text, description) = alternate_cell_badge(alternate);
        return Some((glyph_cell_alternate(&glyph.name), text, description));
    }
    let languages = forms.get(glyph.name.as_str())?;
    let (text, description) = forms_cell_badge(languages);
    Some((glyph_cell_forms(&glyph.name), text, description))
}

/// A locale's name in the app's language, from the OpenType language tag
/// that its forms are stored under (`JAN` is `Japanese`). For a locale that
/// the app has no name for, it is the tag itself.
pub fn locale_name(language: &str) -> String {
    match language {
        "JAN" => tr!("Japanese"),
        "ZHS" => tr!("Simplified Chinese"),
        "ZHT" => tr!("Traditional Chinese"),
        "ZHH" => tr!("Hong Kong Chinese"),
        "KOR" => tr!("Korean"),
        "BGR" => tr!("Bulgarian"),
        "SRB" => tr!("Serbian"),
        "MKD" => tr!("Macedonian"),
        "RUS" => tr!("Russian"),
        "UKR" => tr!("Ukrainian"),
        "BEL" => tr!("Belarusian"),
        "TRK" => tr!("Turkish"),
        "AZE" => tr!("Azerbaijani"),
        "CRT" => tr!("Crimean Tatar"),
        "KAZ" => tr!("Kazakh"),
        "TAT" => tr!("Tatar"),
        "ROM" => tr!("Romanian"),
        "MOL" => tr!("Moldavian"),
        "CAT" => tr!("Catalan"),
        "NLD" => tr!("Dutch"),
        "PLK" => tr!("Polish"),
        "FAR" => tr!("Persian"),
        "URD" => tr!("Urdu"),
        "MAR" => tr!("Marathi"),
        other => other,
    }
    .to_owned()
}

/// A locale as the popups title it: its name and the tag that text is
/// tagged with, `Japanese (ja)`.
pub fn locale_title(language: &str) -> String {
    let tag = loveletter_font::language_bcp47(language).unwrap_or(language);
    format!("{} ({tag})", locale_name(language))
}

/// The OpenType language whose [`locale_title`] a popup shows.
pub fn language_of_title(title: &str) -> Option<&'static str> {
    loveletter_font::locales()
        .iter()
        .map(|l| l.tag)
        .find(|tag| locale_title(tag) == title)
}

/// The locales that the Make Alternate sheet's Language popup offers for a
/// language's own form (`locl`), as OpenType language tags in the font
/// crate's order (the Han languages first); each is titled by
/// [`locale_title`].
pub fn alternate_language_choices() -> Vec<&'static str> {
    loveletter_font::locales().iter().map(|l| l.tag).collect()
}

/// Glyph › Make Alternate…: make the selected glyph replace another glyph
/// under a feature, as
/// `glyph alternate <glyph> --of <base> --feature <tag> [--name <text>]`
/// does. Remove Alternate works as `--remove`.
pub const MENU_GLYPH_ALTERNATE: &str = "menu-glyph-alternate";
pub const ALTERNATE_SHEET: &str = "alternate-sheet";
/// The glyph that it replaces.
pub const ALTERNATE_OF: &str = "alternate-of";
/// A popup of [`alternate_feature_choices`], titled by
/// [`alternate_feature_title`].
pub const ALTERNATE_FEATURE: &str = "alternate-feature";
/// The stylistic set's own name; enabled only for ss01 to ss20.
pub const ALTERNATE_SET_NAME: &str = "alternate-set-name";
/// A popup of the locales that a `locl` form can be for
/// ([`alternate_language_choices`], each titled by [`locale_title`]);
/// enabled only for `locl`.
pub const ALTERNATE_LANGUAGE: &str = "alternate-language";
pub const ALTERNATE_APPLY: &str = "alternate-apply";
/// Offered only while the glyph is an alternate.
pub const ALTERNATE_REMOVE: &str = "alternate-remove";
pub const ALTERNATE_CANCEL: &str = "alternate-cancel";
pub const ALTERNATE_ERROR: &str = "alternate-error";

/// The features that the Make Alternate sheet offers, in the order in which
/// a person looks for them: stylistic alternates first, then the twenty sets,
/// swashes, the word-end forms, the case forms, small capitals, the
/// figure forms and a language's own forms. The rules over other
/// alternates (`frac`, `ordn`) carry no glyph, so they are not offered.
pub fn alternate_feature_choices() -> Vec<loveletter_font::AlternateFeature> {
    use loveletter_font::AlternateFeature as F;
    let mut all = vec![F::Salt];
    all.extend((1..=20).map(F::Set));
    all.extend([
        F::Swsh,
        F::Init,
        F::Fina,
        F::Case,
        F::Smcp,
        F::C2sc,
        F::Zero,
        F::Tnum,
        F::Pnum,
        F::Numr,
        F::Dnom,
        F::Sups,
        F::Subs,
        F::Locl,
    ]);
    all.retain(|f| !f.is_rule());
    all
}

/// A feature's plain name in the app's language: `Stylistic alternates`,
/// `Stylistic set 3`.
pub fn feature_plain_name(feature: loveletter_font::AlternateFeature) -> String {
    use loveletter_font::AlternateFeature as F;
    match feature {
        F::Set(n) => trf!("Stylistic set {}", n),
        F::Salt => tr!("Stylistic alternates").to_owned(),
        F::Swsh => tr!("Swashes").to_owned(),
        F::Case => tr!("Case-sensitive forms").to_owned(),
        F::Init => tr!("Word-initial forms").to_owned(),
        F::Fina => tr!("Word-final forms").to_owned(),
        F::Locl => tr!("Language forms").to_owned(),
        F::Numr => tr!("Numerators").to_owned(),
        F::Dnom => tr!("Denominators").to_owned(),
        F::Frac => tr!("Fractions").to_owned(),
        F::Sups => tr!("Superscript").to_owned(),
        F::Subs => tr!("Subscript").to_owned(),
        F::Ordn => tr!("Ordinals").to_owned(),
        F::Smcp => tr!("Small capitals").to_owned(),
        F::C2sc => tr!("Capitals to small capitals").to_owned(),
        F::Zero => tr!("Slashed zero").to_owned(),
        F::Tnum => tr!("Tabular figures").to_owned(),
        F::Pnum => tr!("Proportional figures").to_owned(),
        F::Vert => tr!("Vertical forms").to_owned(),
    }
}

/// A feature as the sheet's popup titles it: `Stylistic alternates (salt)`.
pub fn alternate_feature_title(feature: loveletter_font::AlternateFeature) -> String {
    format!("{} ({})", feature_plain_name(feature), feature.tag())
}

/// A feature as the preview's popover names it: a stylistic set's own name
/// where the font gives one, else its plain name in the app's language.
pub fn feature_display_name(summary: &loveletter_font::alternates::FeatureSummary) -> String {
    if summary.named {
        return summary.name.clone();
    }
    loveletter_font::AlternateFeature::parse(&summary.tag)
        .map(feature_plain_name)
        .unwrap_or_else(|_| summary.name.clone())
}

/// What Make Alternate (or Remove Alternate) did, on the status row.
pub fn alternate_line(change: &loveletter_font::alternates::AlternateChange) -> String {
    let Some(alternate) = &change.alternate else {
        return trf!("{} is an ordinary glyph again", change.glyph);
    };
    let made = trf!(
        "{} stands in for {} under {}",
        change.glyph,
        alternate.of,
        alternate_feature_title(alternate.feature)
    );
    if change.accented.is_empty() {
        made
    } else {
        format!(
            "{made}; {}",
            trf!("Also made {}", change.accented.join(" "))
        )
    }
}

/// The preview's Features button: it opens a popover with one checkbox for
/// each feature that the font has alternates under (`font features`). The
/// preview lays out the text with the ticked features on, as
/// `layout --features` does.
pub const PREVIEW_FEATURES: &str = "preview-features";
pub const PREVIEW_FEATURES_POPOVER: &str = "preview-features-popover";
/// The hint the popover shows while the font has no alternates.
pub const PREVIEW_FEATURES_EMPTY: &str = "preview-features-empty";
/// The checkbox for one feature, by tag: `preview-feature-salt`.
pub fn preview_feature(tag: &str) -> String {
    format!("preview-feature-{tag}")
}
/// The Features button's caption: `Features`, or the tags that are on and
/// the language that the text is in (`Features: salt, ss01, BGR`), so that
/// the preview's state shows without opening the popover.
pub fn preview_features_title(
    on: &[loveletter_font::AlternateFeature],
    language: Option<&str>,
) -> String {
    let mut tags: Vec<String> = on.iter().map(|f| f.tag()).collect();
    tags.extend(language.map(|l| loveletter_font::language_bcp47(l).unwrap_or(l).to_owned()));
    if tags.is_empty() {
        tr!("Features").to_owned()
    } else {
        trf!("Features: {}", tags.join(", "))
    }
}

/// The popover's language popup, shown while the font has `locl` forms:
/// [`preview_language_none`] first, then each language the forms are for,
/// titled by [`locale_title`] (`Japanese (ja)`). The preview lays the
/// text out in that language, as `layout --language` does.
pub const PREVIEW_LANGUAGE: &str = "preview-language";
/// The language popup's first item: text in no particular language.
pub fn preview_language_none() -> &'static str {
    tr!("No language")
}

/// The Vertical box beside the Features button. When it is ticked, the
/// preview sets the text as a column, top to bottom, with the font's
/// vertical forms (`vert`) on, exactly as `render text --vertical` lays it
/// out. The preview's value then names the column ([`preview_column_value`]).
/// The column stands in [`PREVIEW_PANE`] at the window's right edge.
pub const PREVIEW_VERTICAL: &str = "preview-vertical";
/// The pane at the main window's right edge that holds the preview while
/// it sets a column. The pane is as tall as the window, and the glyphs keep
/// the room on its left. A screen reader reads it as a group named
/// "Vertical preview". While the preview sets a line, the pane is gone, and
/// the preview is the strip under the preview's row, above the glyphs.
pub const PREVIEW_PANE: &str = "preview-pane";
/// The narrowest that the column pane can be, in points (pixels on Linux).
pub const PREVIEW_PANE_MIN_WIDTH: f64 = 120.0;
/// The widest that the column pane is made to fit its column.
pub const PREVIEW_PANE_MAX_WIDTH: f64 = 480.0;
/// How wide the column pane is made when a person has not dragged it yet:
/// wide enough to draw the column as tall as the pane. The column's ink is
/// `ink_width` by `ink_height` in any unit, the room for it is `height`
/// tall, and the drawing keeps `padding` free on each side. The width
/// stays between [`PREVIEW_PANE_MIN_WIDTH`] and [`PREVIEW_PANE_MAX_WIDTH`].
pub fn column_pane_width(ink_width: f64, ink_height: f64, height: f64, padding: f64) -> f64 {
    let drawn = if ink_width > 0.0 && ink_height > 0.0 {
        (height - 2.0 * padding).max(0.0) * ink_width / ink_height
    } else {
        0.0
    };
    (drawn + 2.0 * padding).clamp(PREVIEW_PANE_MIN_WIDTH, PREVIEW_PANE_MAX_WIDTH)
}
/// The accessible value of the preview while it shows a column: which
/// column it shows, as `render text --vertical` reports its `layout_sha`.
/// A column gets a name distinct from a line's, because until the font has
/// vertical forms, the column's layout is the line's layout (the same glyphs
/// at the same places, drawn down instead of across) and would have the same
/// hash.
pub fn preview_column_value(layout_sha: &str) -> String {
    format!("column:{layout_sha}")
}
/// The caption under the preview while it shows a column: how many pairs
/// of the column its vertical kerning (`vkrn`) moved, as
/// `render text --vertical` reports `vertical_pairs`. Empty while the
/// preview sets a line.
pub const PREVIEW_VERTICAL_PAIRS: &str = "preview-vertical-pairs";
/// What [`PREVIEW_VERTICAL_PAIRS`] shows for a column that set `pairs`
/// kerned pairs.
pub fn column_pairs_caption(pairs: usize) -> String {
    match pairs {
        0 => tr!("No vertical kerns in this column").to_owned(),
        1 => tr!("1 vertical pair kerned in this column").to_owned(),
        n => trf!("{} vertical pairs kerned in this column", n),
    }
}

/// Font > Vertical Text: sets the font vertically too, as
/// `font vertical on|off` does, in one undo step. The item is checked while
/// the font is set vertically (`vertical` in `font info`).
pub const MENU_VERTICAL_TEXT: &str = "menu-vertical-text";
/// The last-change line after Vertical Text: how many vertical forms the
/// font holds now, or that it is no longer set vertically.
pub fn vertical_text_line(on: bool, forms: usize) -> String {
    if on {
        trf!("Set vertically; {} vertical forms", forms)
    } else {
        tr!("No longer set vertically").to_owned()
    }
}
/// Font > Proportional Advances: gives every kana and punctuation mark on the
/// em the space that its ink needs, for `palt` and `vpal`, as
/// `font proportional on|off` does, in one undo step. The item is checked
/// while the font carries these advances.
pub const MENU_PROPORTIONAL: &str = "menu-proportional";
/// The last-change line after Proportional Advances: how many glyphs carry
/// one now, or that every glyph stands on the em only again.
pub fn proportional_line(on: bool, glyphs: usize) -> String {
    if on {
        trf!("{} glyphs carry proportional advances", glyphs)
    } else {
        tr!("Every glyph stands on the em only").to_owned()
    }
}
/// The status line when Proportional Advances finds no glyph that takes
/// one: only kana and the marks of Han and Japanese text on the em do.
pub fn no_proportional_line() -> String {
    tr!("No glyph here takes a proportional advance: only kana and the marks of Han and Japanese text on the em do")
        .to_owned()
}
/// Font > Auto Kern Vertical: kern every pair that a column sets, top to
/// bottom, as `kern auto --vertical` does. The work runs off the main thread
/// in the Auto Kern sheet ([`AUTO_KERN_SHEET`]) with its Cancel. The menu
/// offers it only while the font is set vertically; otherwise its tooltip
/// says why ([`auto_kern_vertical_reason`]).
pub const MENU_AUTO_KERN_VERTICAL: &str = "menu-auto-kern-vertical";
/// Why Auto Kern Vertical is not offered: the font is not set vertically.
pub fn auto_kern_vertical_reason() -> String {
    tr!("Set the font vertically first (Font › Vertical Text): only a column kerns these pairs")
        .to_owned()
}
/// What the Auto Kern Vertical menu item shows while it is offered.
pub fn auto_kern_vertical_help() -> String {
    tr!("Kern every pair a column of kana sets, top to bottom, by the same measure as a line")
        .to_owned()
}
/// The last-change line after Auto Kern Vertical: how many column pairs
/// it kerned, and how many pairs set by hand it kept (`kerned` and `kept` of
/// `kern auto --vertical`).
pub fn vertical_kern_line(pairs: usize, kept: usize) -> String {
    if kept == 0 {
        trf!("Kerned {} column pairs", pairs)
    } else {
        trf!("Kerned {} column pairs; kept {} set by hand", pairs, kept)
    }
}
/// The status line when Auto Kern Vertical finds that every column pair
/// already has the kern that the measure gives it.
pub fn nothing_to_kern_vertically_line() -> String {
    tr!("The column pairs already stand as the measure gives them.").to_owned()
}

/// The last-change line after Undo or Redo stepped through a family-wide
/// change. It lists the other styles that it stepped (`styles` with
/// `carried` in the reply of `undo`), and each style left as it is: one that
/// changed since, or one that could not be reached (`undo` gives the reason
/// in its `error`).
pub fn stepped_in_styles_line(undo: bool, stepped: &[String], kept: &[String]) -> String {
    let mut parts = Vec::new();
    if !stepped.is_empty() {
        let styles = stepped.join(", ");
        parts.push(if undo {
            trf!("Undone in {} too", styles)
        } else {
            trf!("Redone in {} too", styles)
        });
    }
    for style in kept {
        parts.push(trf!("{} was left as it is", style));
    }
    parts.join("; ")
}

/// Font › Add Standard Features… (and the button in the preview's
/// popover): make standard features from the font's own glyphs, as
/// `font features add smcp,frac,…` does. One checkbox for each feature that
/// it can make.
pub const MENU_ADD_FEATURES: &str = "menu-add-features";
pub const PREVIEW_ADD_FEATURES: &str = "preview-add-features";
pub const ADD_FEATURES_SHEET: &str = "add-features-sheet";
/// The checkbox for one feature that the sheet can make: `add-feature-smcp`.
pub fn add_feature_check(tag: &str) -> String {
    format!("add-feature-{tag}")
}
pub const ADD_FEATURES_APPLY: &str = "add-features-apply";
/// Cancel, which shows Done once something was made.
pub const ADD_FEATURES_CANCEL: &str = "add-features-cancel";
/// What the last Add made, or why it was refused.
pub const ADD_FEATURES_SUMMARY: &str = "add-features-summary";

/// What Add Standard Features made, in a few plain sentences: the glyphs
/// made for each feature, how many were redrawn or left alone, and what the
/// font's own glyphs cannot provide and must be drawn by hand.
pub fn features_added_line(added: &[loveletter_font::feature_forms::FeatureAdded]) -> String {
    let tags: Vec<&str> = added.iter().map(|a| a.feature.as_str()).collect();
    let tags = tags.join(", ");
    let made: usize = added.iter().map(|a| a.made.len()).sum();
    let redrawn: usize = added.iter().map(|a| a.redrawn.len()).sum();
    let skipped: usize = added.iter().map(|a| a.skipped.len()).sum();
    let mut parts = vec![if made > 0 {
        trf!("Made {} glyphs for {}", made, tags)
    } else {
        trf!("Nothing new to make for {}", tags)
    }];
    if redrawn > 0 {
        parts.push(trf!("drew {} again", redrawn));
    }
    if skipped > 0 {
        parts.push(trf!("left {} alone", skipped));
    }
    let mut line = parts.join(", ");
    let to_draw: Vec<String> = added
        .iter()
        .flat_map(|a| a.to_draw.iter())
        .map(|t| loveletter_ui_text::message(t))
        .collect();
    if !to_draw.is_empty() {
        line.push_str(". ");
        line.push_str(&trf!("To draw by hand: {}", to_draw.join("; ")));
    }
    line
}

/// Font > Proof…: the latest proof's pages and what moved since the previous
/// proof, as `loveletter font proof` and `font proof --last` reply. While the
/// sheet is open, it proofs again by itself after every change, whoever made
/// it.
pub const MENU_PROOF: &str = "menu-proof";
pub const PROOF_SHEET: &str = "proof-sheet";
/// What the proof found, in a line; "Proofing…" while it runs.
pub const PROOF_STATUS: &str = "proof-status";
/// The changed items, one pressable row each (`proof_row`).
pub const PROOF_LIST: &str = "proof-list";
pub fn proof_row(index: usize) -> String {
    format!("proof-row-{index}")
}
/// Which page is shown: style, section and size.
pub const PROOF_PAGE: &str = "proof-page";
/// The picture shown; its value is the file's path: the page's picture of
/// what moved when it has one, else the page.
pub const PROOF_PICTURE: &str = "proof-picture";
pub const PROOF_RUN: &str = "proof-run";
pub const PROOF_CLOSE: &str = "proof-close";
/// A built font to proof against (`font proof --against <ttf>`). While the
/// field names one, every proof (after a change, or Proof Again) sets the
/// same items in it and ranks them by how much they differ. When the field
/// is emptied, the proof compares against the last proof again. Choose…
/// fills the field from the platform's file dialog.
pub const PROOF_AGAINST_PATH: &str = "proof-against-path";
pub const PROOF_AGAINST_CHOOSE: &str = "proof-against-choose";
/// How many rows the list shows at most; the status line counts them all.
pub const PROOF_ROWS: usize = 300;

/// A row of the comparison with a built font: the text, its section and
/// the share of its ink that differs, as a percentage.
pub fn proof_against_row_line(text: &str, section: &str, share: f64) -> String {
    trf!(
        "{} — {}, {}% differs",
        text,
        proof_section_words(section),
        format!("{:.0}", share * 100.0)
    )
}
/// The status line once a comparison with a built font is ready: how many
/// items differ, of how many set in both, and what could not be set.
pub fn proof_against_status_line(
    changed: usize,
    items: usize,
    missing: usize,
    file: &str,
) -> String {
    let line = if changed == 0 {
        trf!(
            "Nothing differs from {}: it sets all {} items as this font does.",
            file,
            items
        )
    } else {
        trf!(
            "{} of {} items differ from {}, the most first.",
            changed,
            items,
            file
        )
    };
    if missing == 0 {
        line
    } else {
        trf!("{} {} items cannot be set in it.", line, missing)
    }
}

/// A section of the proof in words: `Latin pairs`, `Han most frequent`.
pub fn proof_section_words(section: &str) -> String {
    let (script, kind) = section.split_once('-').unwrap_or((section, ""));
    let kind = match kind {
        "pairs" => tr!("pairs"),
        "capitals" => tr!("capitals before lowercase"),
        "letters" => tr!("letters"),
        "punctuation" => tr!("punctuation"),
        "frequent" => tr!("most frequent"),
        other => other,
    };
    trf!("{} {}", script_word(script), kind)
}
/// A changed item's row: the text, its section and its style.
pub fn proof_row_line(text: &str, section: &str, style: &str) -> String {
    trf!("{} — {}, {}", text, proof_section_words(section), style)
}
/// A page in the page menu.
pub fn proof_page_line(style: &str, section: &str, size: u32) -> String {
    trf!("{} — {}, {} px", style, proof_section_words(section), size)
}
/// The status line once a proof is ready: that it is the first one, what
/// moved, or that nothing moved since. In the last case the list still shows
/// what the previous change moved, if it moved anything.
pub fn proof_status_line(first: bool, changed: usize, pages: usize, nothing_new: bool) -> String {
    if nothing_new && changed > 0 {
        tr!("Nothing moved since the last proof; shown is what the change before it moved.").into()
    } else if nothing_new || (!first && changed == 0) {
        tr!("Nothing moved since the last proof.").into()
    } else if first {
        trf!(
            "First proof: {} pages. The next one shows what moved.",
            pages
        )
    } else {
        trf!("{} items moved since the last proof.", changed)
    }
}
pub fn proof_busy() -> &'static str {
    tr!("Proofing\u{2026}")
}

/// The size budget in File > Export…: how large the file may be before the
/// sheet warns, as `font build --budget` takes it.
pub const EXPORT_BUDGET: &str = "export-budget";
/// The built file's size and, over the budget, the warning and what to do.
pub const EXPORT_SIZE: &str = "export-size";
/// The Format menu in File > Export…: the font's TrueType file, or a web font
/// made from it. Picking one gives the path its extension, and the path's
/// extension decides what is written, as `font build --out` reads it.
pub const EXPORT_FORMAT: &str = "export-format";
/// The Format menu's items, in the order in which
/// `loveletter_compile::export::FORMATS` lists the formats.
pub fn export_format_titles() -> [&'static str; 3] {
    [
        tr!("TrueType (.ttf)"),
        tr!("WOFF2 for the web (.woff2)"),
        tr!("WOFF for older browsers (.woff)"),
    ]
}
/// A web font's size after Export, beside the size of the TrueType file that
/// it was made from.
pub fn export_web_size_line(file_name: &str, bytes: u64, truetype_bytes: u64) -> String {
    trf!(
        "{} is {}, compressed from {} of TrueType.",
        file_name,
        size_words(bytes),
        size_words(truetype_bytes)
    )
}
/// What Export reports about the file that it wrote: its size against the
/// budget ([`export_size_line`]). For a web font (`web`: its bytes and the
/// TrueType file's bytes), it reports its size beside the TrueType file's
/// size. It adds the TrueType file's line only when that file is over the
/// budget, because the budget applies to the TrueType file.
pub fn export_said(
    file_name: &str,
    web: Option<(u64, u64)>,
    truetype_bytes: u64,
    budget: u64,
    over_budget: bool,
    cause: Option<(&str, u64, usize, f64)>,
) -> String {
    match web {
        None => export_size_line(file_name, truetype_bytes, budget, cause),
        Some((bytes, truetype)) => {
            let web = export_web_size_line(file_name, bytes, truetype);
            if over_budget {
                let ttf = std::path::Path::new(file_name).with_extension("ttf");
                let ttf = ttf.to_string_lossy();
                format!(
                    "{web} {}",
                    export_size_line(&ttf, truetype_bytes, budget, cause)
                )
            } else {
                web
            }
        }
    }
}
/// The initial value of the budget field: the default of `font build`.
pub fn export_budget_default() -> String {
    "500 KB".into()
}
/// A feature of a built font in words, from `font build`'s `size.features`.
pub fn size_feature_words(feature: &str) -> &str {
    match feature {
        "letters" => tr!("letters"),
        "join forms" => tr!("join forms"),
        "variants" => tr!("variants"),
        "alternates" => tr!("alternates"),
        "Han characters" => tr!("Han characters"),
        "hinting" => tr!("hinting"),
        "layout rules" => tr!("layout rules"),
        "other tables" => tr!("other tables"),
        other => other,
    }
}
/// What to do when `feature` takes the largest share of a font that is over
/// its budget.
pub fn size_hint_words(feature: &str) -> &'static str {
    match feature {
        "join forms" => tr!(
            "Draw the letters to join so fewer forms are generated (Join Check names the pairs), or serve a subset."
        ),
        "variants" => tr!("Cycle fewer variants, or none, for the web."),
        "alternates" => tr!("Leave out the alternates the page does not use, or serve a subset."),
        "Han characters" => {
            tr!("Serve the Han characters in subsets the page loads as it needs them.")
        }
        "hinting" => tr!("Export unhinted for the web: high-density screens draw without hints."),
        _ => tr!("Serve a subset with only the characters the page uses, or raise the budget."),
    }
}
/// A size in the words a person reads: `385 KB`, `2.7 MB`.
pub fn size_words(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000 => trf!("{} MB", format!("{:.1}", b as f64 / 1e6)),
        b if b >= 1_000 => trf!("{} KB", (b as f64 / 1e3).round()),
        b => trf!("{} bytes", b),
    }
}
/// What Export reports about the file's size: within the budget, or over it.
/// When it is over, the line names the feature that takes the most, its
/// bytes and glyphs, and what to do.
/// `cause` is (feature, bytes, glyphs, share 0..1).
pub fn export_size_line(
    file_name: &str,
    bytes: u64,
    budget: u64,
    cause: Option<(&str, u64, usize, f64)>,
) -> String {
    match cause {
        None => trf!(
            "{} is {}, within the {} budget.",
            file_name,
            size_words(bytes),
            size_words(budget)
        ),
        Some((feature, feature_bytes, glyphs, share)) => {
            let percent = (share * 100.0).round();
            let said = if glyphs > 0 {
                trf!(
                    "{} is {}, over the {} budget for a web font: {} take {} in {} glyphs ({}%).",
                    file_name,
                    size_words(bytes),
                    size_words(budget),
                    size_feature_words(feature),
                    size_words(feature_bytes),
                    glyphs,
                    percent
                )
            } else {
                trf!(
                    "{} is {}, over the {} budget for a web font: {} take {} ({}%).",
                    file_name,
                    size_words(bytes),
                    size_words(budget),
                    size_feature_words(feature),
                    size_words(feature_bytes),
                    percent
                )
            };
            format!("{said} {}", size_hint_words(feature))
        }
    }
}

/// What Export adds to its result line when an older copy of the same family
/// and style is installed on the system (`installed_older` of `font build`):
/// which file, and what to do, because apps and browsers show that copy
/// instead of this one. `built` is the day on which the installed copy was
/// built, and `more` is how many other older copies there are.
pub fn export_installed_older_line(
    family: &str,
    style: &str,
    path: &str,
    version: &str,
    built: Option<&str>,
    more: usize,
) -> String {
    let found = match built {
        Some(day) => trf!(
            "An older {} {} is installed at {} (version {}, built {}).",
            family,
            style,
            path,
            version,
            day
        ),
        None => trf!(
            "An older {} {} is installed at {} (version {}).",
            family,
            style,
            path,
            version
        ),
    };
    let others = if more > 0 {
        format!(" {}", trf!("{} more older copies are installed too.", more))
    } else {
        String::new()
    };
    let remove = if cfg!(target_os = "macos") {
        tr!(
            "Apps and browsers show that copy instead of this one: remove it in Font Book, or install this font in its place."
        )
    } else {
        tr!(
            "Apps and browsers show that copy instead of this one: delete it and run fc-cache -f, or install this font in its place."
        )
    };
    format!("{found}{others} {remove}")
}

/// Font > Pen Advice…, and the button beside the editor's pen settings:
/// the sheet that reads the font's own loops and joins to give advice on
/// the pen, and ranks better pens, as `font pen advice` does.
pub const MENU_PEN_ADVICE: &str = "menu-pen-advice";
pub const EDITOR_PEN_ADVICE: &str = "editor-pen-advice";
pub const PEN_ADVICE_SHEET: &str = "pen-advice-sheet";
/// What the sheet is doing or found: the progress line while it reads,
/// then `pen_advice_problems_line`, then each problem's message on a line
/// of its own (`found[].message`).
pub const PEN_ADVICE_PROBLEMS: &str = "pen-advice-problems";
/// The ranked candidates, best first; row `i` is `pen-advice-candidate-i`
/// with `pen_candidate_line` as its value.
pub const PEN_ADVICE_CANDIDATES: &str = "pen-advice-candidates";
/// The command that sets the chosen candidate (`candidates[].command`).
pub const PEN_ADVICE_COMMAND: &str = "pen-advice-command";
/// Apply the chosen candidate: one undo step.
pub const PEN_ADVICE_APPLY: &str = "pen-advice-apply";
pub const PEN_ADVICE_CLOSE: &str = "pen-advice-close";

/// The `i`th candidate row of the Pen Advice sheet.
pub fn pen_advice_candidate(i: usize) -> String {
    format!("pen-advice-candidate-{i}")
}

pub fn pen_advice_reading_line() -> &'static str {
    tr!("Reading the loops and joins\u{2026}")
}

/// The first line of the sheet's findings: how many problems the pen has
/// now (`problems`), or that it has none.
pub fn pen_advice_problems_line(problems: usize) -> String {
    if problems == 0 {
        tr!("The pen draws the loops open and the joins full: nothing to change.").to_owned()
    } else {
        trf!("{} problems with this pen", problems)
    }
}

/// One candidate as the sheet lists it: what changes, then what it reads.
pub fn pen_candidate_line(
    change: &str,
    problems: usize,
    loops: usize,
    joins: usize,
    faint: usize,
) -> String {
    trf!(
        "{}: {} problems ({} closed loops, {} hairline joins, {} faint hairlines)",
        change,
        problems,
        loops,
        joins,
        faint
    )
}

pub fn pen_advice_none_better_line() -> &'static str {
    tr!("No pen tried reads better.")
}

/// The status line after a pen was set that differs from the one that the
/// font's template drew its skeletons for (its frame's `pen_width`). It
/// repeats the `next_step` of `font set-style`: a junction may look like a
/// crack at the new weight, and the review names what no longer holds. `None`
/// while the pen is the template's own, or when the font has no built-in
/// template.
pub fn pen_off_template_line(font: &loveletter_font::Font) -> Option<String> {
    let drawn_for = loveletter_font::template::builtin(&font.template)
        .ok()?
        .frame
        .pen_width;
    let now = font.style.pen.width;
    if (now - drawn_for).abs() <= 1e-9 {
        return None;
    }
    Some(pen_off_template_line_for(&font.template, drawn_for, now))
}

/// [`pen_off_template_line`] from its numbers: the template, the pen that
/// its skeletons were drawn for, and the pen now set.
pub fn pen_off_template_line_for(template: &str, drawn_for: f64, now: f64) -> String {
    trf!(
        "The {} skeletons were drawn for a pen of {}; at {} a junction may read as a crack. Review what no longer holds.",
        template.to_owned(),
        format!("{drawn_for}"),
        format!("{now}")
    )
}

/// File > Rebuild…: replays the font's recorded changes onto a new base, as
/// `font rebuild` does. The dry run is listed before anything is applied.
pub const MENU_REBUILD: &str = "menu-rebuild";
pub const REBUILD_SHEET: &str = "rebuild-sheet";
/// What to rebuild onto: a template (by name, as `template list` gives
/// them; the font's own first) or, last, Another font (`rebuild_onto_font`).
pub const REBUILD_ONTO: &str = "rebuild-onto";
/// The path of the other font, when Onto is Another font.
pub const REBUILD_ONTO_FONT: &str = "rebuild-onto-font";
/// From which change: From the first change, then each applied change
/// as `#id summary`, oldest first.
pub const REBUILD_FROM: &str = "rebuild-from";
/// The dry run's counts, `rebuild_counts_line`.
pub const REBUILD_SUMMARY: &str = "rebuild-summary";
/// The dry run's rows, in history order; row `i` is `rebuild-row-i` with
/// `rebuild_row_line` as its value.
pub const REBUILD_ROWS: &str = "rebuild-rows";
pub const REBUILD_APPLY: &str = "rebuild-apply";
pub const REBUILD_CANCEL: &str = "rebuild-cancel";
/// Choose… beside the other font's path: the platform's open panel fills it.
pub const REBUILD_CHOOSE_FONT: &str = "rebuild-choose-font";

pub fn rebuild_row(i: usize) -> String {
    format!("rebuild-row-{i}")
}

pub fn rebuild_working_line() -> &'static str {
    tr!("Working out the rebuild\u{2026}")
}

/// The progress line once the replay is under way: which change it is on,
/// out of how many, as `loveletter_font::progress` reports it.
pub fn rebuild_progress_line(done: usize, of: usize) -> String {
    trf!(
        "Working out the rebuild\u{2026} {} of {} changes replayed",
        done.to_string(),
        of.to_string()
    )
}

pub fn rebuild_from_first() -> &'static str {
    tr!("From the first change")
}

pub fn rebuild_onto_font() -> &'static str {
    tr!("Another font")
}

pub fn rebuild_counts_line(applied: usize, changed: usize, skipped: usize) -> String {
    trf!(
        "{} applied, {} changed, {} skipped",
        applied,
        changed,
        skipped
    )
}

/// One entry of the dry run: `#3 edit strokes of a: applied`, or with how
/// it changed or why it was skipped after a comma. `outcome` is `applied`,
/// `changed` or `skipped`, as the reply's lists are named.
pub fn rebuild_row_line(id: u64, summary: &str, outcome: &str, how: Option<&str>) -> String {
    let outcome = match outcome {
        "applied" => tr!("applied"),
        "changed" => tr!("changed"),
        _ => tr!("skipped"),
    };
    match how {
        Some(how) => trf!("#{} {}: {}, {}", id, summary, outcome, how),
        None => trf!("#{} {}: {}", id, summary, outcome),
    }
}

/// The last-change line after a rebuild: onto what, and how many glyphs
/// it drew anew (`glyphs` in the reply).
pub fn rebuilt_line(onto: &str, glyphs: usize) -> String {
    trf!("Rebuilt onto {}: {} glyphs drawn anew", onto, glyphs)
}

#[cfg(test)]
mod tests {
    // Why not the CLI or the UI: the scenarios open one window with one text,
    // so they never reach the pane's narrowest and widest widths.
    use super::*;

    #[test]
    fn the_column_pane_fits_its_column_between_its_bounds() {
        // Two ems down a column, one across, in a pane 416 tall: the column
        // is drawn 200 wide, with 8 free on each side.
        assert_eq!(column_pane_width(1000.0, 2000.0, 416.0, 8.0), 216.0);
        // A long text gives a thin column, and the pane stays wide enough to read.
        assert_eq!(
            column_pane_width(1000.0, 15_000.0, 416.0, 8.0),
            PREVIEW_PANE_MIN_WIDTH
        );
        // Many columns side by side, and nothing drawn yet.
        assert_eq!(
            column_pane_width(8000.0, 1000.0, 416.0, 8.0),
            PREVIEW_PANE_MAX_WIDTH
        );
        assert_eq!(
            column_pane_width(0.0, 0.0, 416.0, 8.0),
            PREVIEW_PANE_MIN_WIDTH
        );
    }
}
