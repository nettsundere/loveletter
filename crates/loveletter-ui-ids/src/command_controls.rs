//! Which control in the apps runs each command of the CLI, and where the app
//! shows the command's reply. The apps set the same identifiers on their
//! controls, so one table serves macOS, Linux and Windows.
//!
//! The test `every_command_runs_from_both_apps` reads this table beside the
//! CLI's command table and the sources of both apps. It fails when a command
//! has no control, and when a row names an identifier that an app does not
//! set. The commands that still have no control are listed in
//! [`COMMANDS_WITHOUT_A_CONTROL`], which only shrinks. A command that the
//! macOS app runs while the Linux app waits for its control is listed in
//! [`COMMANDS_ON_MACOS_ONLY`], and one that both run while the Windows app
//! waits for its view in [`COMMANDS_ON_MACOS_AND_LINUX_ONLY`]. Both lists
//! only shrink.

/// A flag of a command that has a control of its own in every app, beside
/// the control that runs the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagControl {
    /// The command, named as in [`CommandControl::command`].
    pub command: &'static str,
    /// The flag as the CLI takes it, such as `--since`.
    pub flag: &'static str,
    /// The identifier of the control that gives the flag its value.
    pub control: &'static str,
    /// The name of the control's constant in this crate.
    pub control_constant: &'static str,
}

/// The flags that the three apps offer through a control of their own. The
/// test `every_flag_control_is_set_by_every_app` checks that each app sets
/// the control.
pub const FLAG_CONTROLS: &[FlagControl] = &[
    FlagControl {
        command: "history",
        flag: "--since",
        control: crate::HISTORY_SINCE,
        control_constant: "HISTORY_SINCE",
    },
    FlagControl {
        command: "history",
        flag: "--until",
        control: crate::HISTORY_UNTIL,
        control_constant: "HISTORY_UNTIL",
    },
];

/// One command of the CLI and the control that runs it in both apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandControl {
    /// The command as the CLI's table names it before its arguments, such as
    /// `glyph set-advance`. A command of choices counts by its first choice:
    /// `font join on` stands for `font join on|off`.
    pub command: &'static str,
    /// The identifier of the control that runs the command: a menu item, a
    /// button, a field or a canvas.
    pub control: &'static str,
    /// The name of the control's constant in this crate, such as
    /// `MENU_GLYPH_ADVANCE`, so that a check can find where each app uses it.
    pub control_constant: &'static str,
    /// The identifier of the place where the app shows the reply: a sheet, a
    /// list, a label or the status line.
    pub output: &'static str,
    /// The name of the output's constant in this crate.
    pub output_constant: &'static str,
}

/// What a command without a control waits for. The command sheet (Font ›
/// More Commands…) already serves the commands that a person runs rarely
/// and reads once; these wait for more than a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Planned {
    /// A control of its own, in the window that shows what the command acts
    /// on. It serves the commands that a person uses often, that act on a
    /// row or a selection, or whose reply is a list to work through.
    OwnControl,
}

/// A command of the CLI that neither app runs yet, and what it waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandWithoutAControl {
    /// The command, named as in [`CommandControl::command`].
    pub command: &'static str,
    /// The kind of control that the command waits for.
    pub planned: Planned,
}

macro_rules! commands_on_macos_only {
    ($($command:literal => $control:ident, $output:ident;)*) => {
        /// The commands that the macOS app runs and the Linux app does not run
        /// yet, in the order of the CLI's table, each with its control on
        /// macOS. The Linux app waits for a control of its own
        /// ([`Planned::OwnControl`]). Once the Linux app sets the control, the
        /// row moves to [`COMMAND_CONTROLS`]. A new command never goes here:
        /// it lands with its control in both apps.
        pub const COMMANDS_ON_MACOS_ONLY: &[CommandControl] = &[$(CommandControl {
            command: $command,
            control: crate::$control,
            control_constant: stringify!($control),
            output: crate::$output,
            output_constant: stringify!($output),
        },)*];
    };
}

macro_rules! command_controls {
    ($($command:literal => $control:ident, $output:ident;)*) => {
        /// Every command that the apps run, in the order of the CLI's table.
        pub const COMMAND_CONTROLS: &[CommandControl] = &[$(CommandControl {
            command: $command,
            control: crate::$control,
            control_constant: stringify!($control),
            output: crate::$output,
            output_constant: stringify!($output),
        },)*];
    };
}

macro_rules! commands_without_a_control {
    ($($command:literal => $planned:ident;)*) => {
        /// The commands that neither app runs yet, in the order of the CLI's
        /// table. This list only shrinks. A new command lands with its
        /// control in both apps and its row in [`COMMAND_CONTROLS`], never
        /// here.
        pub const COMMANDS_WITHOUT_A_CONTROL: &[CommandWithoutAControl] = &[$(
            CommandWithoutAControl { command: $command, planned: Planned::$planned },
        )*];
    };
}

command_controls! {
    "version" => MENU_ABOUT, ABOUT_WINDOW;
    "font new" => MENU_NEW_FONT, NEW_FONT_SHEET;
    // The Add Glyphs from Template sheet lists every built-in template.
    "template list" => MENU_ADD_TEMPLATE, ADD_TEMPLATE_SHEET;
    "recent list" => MENU_OPEN_RECENT, MENU_OPEN_RECENT;
    // Opening a font puts it at the top of Open Recent.
    "recent add" => MENU_OPEN, MENU_OPEN_RECENT;
    "recent clear" => MENU_CLEAR_RECENT, MENU_OPEN_RECENT;
    "settings show" => MENU_SETTINGS, SETTINGS_WINDOW;
    "settings set language" => SETTINGS_LANGUAGE, SETTINGS_WINDOW;
    // Blind Reading saves the reader that it reads with.
    "settings set reader" => READING_READER, READING_READER;
    "font features" => PREVIEW_FEATURES, PREVIEW_FEATURES_POPOVER;
    // The preview lists the languages that the font has forms for, without the counts.
    "font locales" => PREVIEW_LANGUAGE, PREVIEW_LANGUAGE;
    "font vertical on" => MENU_VERTICAL_TEXT, STATUS_LABEL;
    "font proportional on" => MENU_PROPORTIONAL, STATUS_LABEL;
    "font features add" => MENU_ADD_FEATURES, ADD_FEATURES_SUMMARY;
    "font add-style" => MENU_ADD_STYLE, STYLE_POPUP;
    "font remove-style" => MENU_REMOVE_STYLE, STYLE_POPUP;
    // Rename with "Rename the style's files too" renames the style.
    "font rename-style" => RENAME_FILES, STYLE_POPUP;
    "font styles" => STYLE_POPUP, STYLE_POPUP;
    "font set-info" => MENU_RENAME, RENAME_SHEET;
    "font set-metrics" => MENU_METRICS, METRICS_SHEET;
    // Overshoot and Ink Traps sets the rules; Pen Advice sets the pen.
    "font set-style" => MENU_OVERSHOOT, OVERSHOOT_SHEET;
    "font set-script-style" => EDITOR_SCRIPT_STYLE, EDITOR_VIEW;
    "font pen advice" => MENU_PEN_ADVICE, PEN_ADVICE_SHEET;
    "font rebuild" => MENU_REBUILD, REBUILD_SUMMARY;
    // The same box as `font set-script-style`, turned off.
    "font clear-script-style" => EDITOR_SCRIPT_STYLE, EDITOR_VIEW;
    "font join on" => MENU_JOIN_LETTERS, JOIN_LETTERS_SHEET;
    "font join check" => MENU_JOIN_CHECK, JOIN_CHECK_TABLE;
    // The thumbs on each row of Join Check.
    "font join mark" => JOIN_CHECK_TABLE, JOIN_CHECK_LEARNED;
    // Join Check lists the marks; its Clear Marks takes them away (--clear).
    "font join marks" => JOIN_CHECK_CLEAR_MARKS, JOIN_CHECK_LEARNED;
    // The link button on each row of Join Check.
    "font join connect" => JOIN_CHECK_TABLE, LAST_CHANGE_LABEL;
    "font join learn" => JOIN_CHECK_LEARN, JOIN_CHECK_LEARNED;
    // Join Letters opens with the readiness of the letters.
    "font join readiness" => MENU_JOIN_LETTERS, JOIN_READINESS_SHEET;
    "font join convert" => JOIN_READINESS_CONVERT, JOIN_READINESS_SHEET;
    "font variants on" => MENU_NATURAL_VARIATION, NATURAL_VARIATION_SHEET;
    "font set-monospace" => MENU_MONOSPACE, MONOSPACE_SHEET;
    "font build" => MENU_EXPORT, EXPORT_SHEET;
    // Release Check in the Check window lists each finding as a row.
    "font release-check" => CHECK_RELEASE, CHECK_TABLE;
    // Release for the Web shows a row for each style: its size before and
    // after the cut, its characters and what it does not draw.
    "font release-web" => MENU_RELEASE_WEB, RELEASE_WEB_TABLE;
    "font proof" => MENU_PROOF, PROOF_SHEET;
    "font specimen" => MENU_WEB_SPECIMEN, WEB_SPECIMEN_DONE;
    // Choosing a row of Hinting Check draws its pixels.
    "font hint preview" => HINT_CHECK_TABLE, HINT_CHECK_PREVIEW;
    "font hint check" => MENU_HINT_CHECK, HINT_CHECK_TABLE;
    "font set-axes" => MASTERS_SET_AXES, MASTERS_LIST;
    "font set-master" => MASTER_SET, MASTERS_LIST;
    "font remove-master" => MASTER_REMOVE, MASTERS_LIST;
    "font masters" => MENU_MASTERS, MASTERS_LIST;
    "font mark set" => MENU_FONT_MARKS, MARKS_SHEET;
    // Font > Kerning Groups…: choose a group, or start one, and Set writes
    // its members; no members deletes it.
    "group set" => GROUPS_SET, LAST_CHANGE_LABEL;
    // The same sheet lists the groups and shows the chosen one's members.
    "group list" => MENU_KERNING_GROUPS, GROUPS_GROUP;
    // The Marks sheet lists the marks and the glyphs that place each one.
    "font mark list" => MARKS_MARK, MARKS_USED;
    // Delete Mark in the Marks sheet, for a mark that no glyph places.
    "font mark delete" => MARKS_DELETE, STATUS_LABEL;
    "glyph list" => GLYPH_LIST, GLYPH_LIST;
    "glyph show" => EDITOR_OPEN, EDITOR_VIEW;
    "glyph match-family" => EDITOR_MATCH_FAMILY, EDITOR_VIEW;
    // The editor reviews the glyph that it opens.
    "glyph review" => EDITOR_OPEN, EDITOR_REVIEW;
    "font distance" => MENU_COMPARE, COMPARE_TABLE;
    // The status row shows the first line by itself.
    "font score" => SCORE_LABEL, SCORE_LABEL;
    // Only `--save-frequency` and `--clear-frequency`; the counts are not shown.
    "font coverage" => COMPOSE_HAN_FREQUENCY_SAVE, COMPOSE_HAN_SHEET;
    "font redraw" => MENU_REDRAW_FONT, STATUS_LABEL;
    "font compare" => MENU_COMPARE_CHARS, COMPARE_CHARS_TABLE;
    "font reading sheets" => READING_WRITE, READING_WRITTEN;
    "font reading score" => READING_SCORE, READING_SCORE_RESULT;
    "font reading read" => READING_READ, READING_SCORE_RESULT;
    "font review" => MENU_CHECK, CHECK_TABLE;
    "font even" => MENU_EVEN_COLOUR, STATUS_LABEL;
    "font weight-policy" => MENU_ONE_PEN, STATUS_LABEL;
    "font balance" => MENU_BALANCE, STATUS_LABEL;
    "font import-ttf" => MENU_IMPORT_FONT, IMPORT_SHEET;
    "font scan" => BOXES_ANNOTATE, BOXES_CANVAS;
    "font import-glyphs" => BOXES_IMPORT, BOXES_STATUS;
    "boxes list" => BOXES_OPEN, BOXES_CANVAS;
    "boxes set" => BOXES_PLACE, BOXES_CANVAS;
    // A drag on the picture draws a new box.
    "boxes add" => BOXES_CANVAS, BOXES_CANVAS;
    "boxes remove" => BOXES_DELETE, BOXES_CANVAS;
    // Show Ink in Import Letters: the canvas shows the picture's ink as the
    // tracer reads it, in place of the picture.
    "boxes ink" => BOXES_SHOW_INK, BOXES_CANVAS;
    "boxes merge" => BOXES_MERGE, BOXES_CANVAS;
    // Trace Picture boxes a letter and takes it as the background.
    "glyph hint" => EDITOR_TRACE_PICTURE, EDITOR_VIEW;
    "glyph new" => MENU_GLYPH_NEW, NEW_GLYPH_SHEET;
    "glyph delete" => MENU_GLYPH_DELETE, GLYPH_LIST;
    "glyph derive" => MENU_GLYPH_DERIVE, GLYPH_LIST;
    // A drag on the canvas moves the skeleton.
    "glyph set-skeleton" => EDITOR_VIEW, EDITOR_VIEW;
    "glyph set-apex" => EDITOR_APEX, EDITOR_VIEW;
    "glyph set-pen" => EDITOR_PEN_APPLY, EDITOR_VIEW;
    "glyph set-end" => EDITOR_END, EDITOR_END_SOURCE;
    "glyph set-role" => EDITOR_STROKE_ROLE, EDITOR_VIEW;
    "glyph clear-pen" => EDITOR_FOLLOW_STYLE, EDITOR_VIEW;
    // The share of the pen in the editor's pen panel, with its Set button.
    "glyph set-pen-scale" => EDITOR_PEN_SHARE_SET, EDITOR_PEN_SHARE;
    "glyph join" => EDITOR_JOIN, EDITOR_VIEW;
    "glyph set-advance" => MENU_GLYPH_ADVANCE, ADVANCE_SHEET;
    "glyph set-sidebearings" => MENU_GLYPH_SIDEBEARINGS, SIDEBEARINGS_SHEET;
    "glyph transform" => MENU_GLYPH_TRANSFORM, TRANSFORM_SHEET;
    // Add Flourish gives the glyph the kind that fits it; Remove Flourish
    // (`--remove`) is the item under it.
    "glyph flourish" => MENU_GLYPH_FLOURISH, STATUS_LABEL;
    "font add-template" => MENU_ADD_TEMPLATE, ADD_TEMPLATE_SHEET;
    "font link-lookalikes" => MENU_LINK_LOOKALIKES, STATUS_LABEL;
    "font add-ligatures" => MENU_COMPOSE_LIGATURES, COMPOSE_SHEET;
    "font add-code-ligatures" => MENU_ADD_CODE_LIGATURES, STATUS_LABEL;
    "font compose" => MENU_COMPOSE_HAN, COMPOSE_HAN_SHEET;
    "font suggest" => MENU_APPLY_SUGGESTION, STATUS_LABEL;
    "prompt" => MENU_COPY_BRIEFING, STATUS_LABEL;
    "font space" => MENU_SPACE_FONT, STATUS_LABEL;
    "kern auto" => MENU_AUTO_KERN, AUTO_KERN_SHEET;
    "kern voice show" => MENU_KERN_VOICE, VOICE_SHEET;
    "kern voice set" => VOICE_APPLY, VOICE_SHEET;
    "kern voice fit" => VOICE_FIT, VOICE_SHEET;
    "kern voice reset" => VOICE_RESET, VOICE_SHEET;
    // Font > Reference Fonts…: the installed references, which vote
    // and why the others do not, read off the window's thread.
    "kern reference" => MENU_REFERENCE_FONTS, REFERENCES_TABLE;
    "kern reference show" => MENU_REFERENCE_FONTS, REFERENCES_TABLE;
    // Mark Good, Mark Bad and Clear Mark under that list act on its chosen row.
    "kern reference mark" => REFERENCES_GOOD, REFERENCES_TABLE;
    // The line under the list counts the marks.
    "kern reference marks" => MENU_REFERENCE_FONTS, REFERENCES_MARKS;
    "glyph set-unicodes" => MENU_GLYPH_UNICODES, UNICODES_SHEET;
    "glyph set-anchors" => MENU_GLYPH_ANCHORS, ANCHORS_SHEET;
    "glyph alternate" => MENU_GLYPH_ALTERNATE, ALTERNATE_SHEET;
    // Make Alternate with the feature `locl` and a language.
    "glyph set-locale-form" => ALTERNATE_LANGUAGE, ALTERNATE_SHEET;
    "glyph set-ligature" => EDITOR_LIGATURE_APPLY, EDITOR_LIGATURE;
    "glyph compose" => MENU_GLYPH_STRUCTURE, STRUCTURE_SHEET;
    "glyph redraw-ligature" => MENU_GLYPH_REDRAW_LIGATURE, STATUS_LABEL;
    "glyph draw-left-form" => MENU_GLYPH_LEFT_FORM, STATUS_LABEL;
    "glyph draw-wide-form" => MENU_GLYPH_WIDE_FORM, STATUS_LABEL;
    "glyph place-mark" => PLACEMENTS_PLACE, PLACEMENTS_LIST;
    "glyph remove-mark" => PLACEMENTS_REMOVE, PLACEMENTS_LIST;
    "glyph link" => PARTS_LINK, PARTS_LIST;
    "glyph detach" => PARTS_DETACH, PARTS_LIST;
    "glyph add-part" => PARTS_ADD, PARTS_LIST;
    "glyph remove-part" => PARTS_REMOVE, PARTS_LIST;
    "glyph set-shaping" => MENU_GLYPH_SHAPING, SHAPING_SHEET;
    "glyph set-reordering" => MENU_GLYPH_REORDERING, REORDERING_SHEET;
    // A key on the canvas curves the selected segment.
    "glyph curve" => EDITOR_VIEW, EDITOR_VIEW;
    // A drag on the canvas, or an arrow key, moves the selected point.
    "glyph move-handle" => EDITOR_VIEW, EDITOR_VIEW;
    "glyph add-stroke" => EDITOR_ADD_STROKE, EDITOR_VIEW;
    "glyph delete-stroke" => EDITOR_DELETE_STROKE, EDITOR_VIEW;
    "glyph context" => EDITOR_SHOW_NEIGHBOURS, EDITOR_VIEW;
    // The canvas draws the plugs in a joined font.
    "glyph plugs" => EDITOR_VIEW, EDITOR_VIEW;
    // Shift-Command (Ctrl+Shift) with an arrow puts the selected end on a plug.
    "glyph plug" => EDITOR_VIEW, EDITOR_STATUS;
    "glyph add-point" => EDITOR_ADD_POINT, EDITOR_VIEW;
    "glyph aperture" => MENU_GLYPH_APERTURE, APERTURE_SHEET;
    "glyph delete-point" => EDITOR_DELETE_POINT, EDITOR_VIEW;
    "glyph copy" => MENU_GLYPH_COPY, COPY_SHEET;
    "glyph bake" => EDITOR_BAKE, EDITOR_VIEW;
    // The same button as `glyph bake`; its title says which.
    "glyph unbake" => EDITOR_BAKE, EDITOR_VIEW;
    "glyph extract-strokes" => EDITOR_EXTRACT_STROKES, EDITOR_STATUS;
    // A drag on the canvas moves a baked outline.
    "glyph set-outline" => EDITOR_VIEW, EDITOR_VIEW;
    // Font > Kerning Pairs…: every pair, which a search narrows.
    "kern list" => MENU_KERNING_PAIRS, PAIRS_TABLE;
    // Mark Good and Clear Mark under that list act on its chosen pair.
    "kern mark" => PAIRS_MARK_GOOD, PAIRS_TABLE;
    "kern set" => MENU_KERN_SET, KERN_SET_SHEET;
    "kern get" => SPACING_LOAD_KERN, SPACING_KERN;
    "kern delete" => SPACING_CLEAR_KERN, SPACING_KERN;
    // Spacing & Kerning says why the pair has its value.
    "kern explain" => SPACING_LOAD_KERN, SPACING_KERN_BECAUSE;
    // Set Pair draws the pair at the value being typed.
    "kern try" => KERN_SET_VALUE, KERN_SET_PREVIEW;
    "kern check" => MENU_KERNING_CHECK, KERNING_CHECK_SHEET;
    // The Kerning Voice sheet lists the marks; Teach the Voice is `--teach`.
    "kern marks" => VOICE_TEACH, VOICE_MARKS;
    "note add" => NOTES_ADD, NOTES_TABLE;
    "note list" => MENU_NOTES, NOTES_TABLE;
    // Resolve with Last Change answers the chosen note with the newest change
    // made since it was written.
    "note resolve" => NOTES_RESOLVE, NOTES_TABLE;
    // Choosing a row of Notes shows the note.
    "note show" => NOTES_TABLE, NOTES_TABLE;
    "note reopen" => NOTES_REOPEN, NOTES_TABLE;
    "note delete" => NOTES_DELETE, NOTES_TABLE;
    "print phrases" => MENU_SAMPLE_PHRASES, SAMPLE_PHRASES_SHEET;
    "print sample" => MENU_PRINT_SAMPLE, PRINT_SAMPLE_SUMMARY;
    // The editor draws the glyph; the app writes no picture file.
    "render glyph" => EDITOR_OPEN, EDITOR_VIEW;
    // The preview draws the line as it is typed.
    "render text" => PREVIEW_TEXT, PREVIEW_VIEW;
    "render rows" => MENU_COMPARE_TEXT, COMPARE_TEXT_PICTURE;
    // The preview lays out the line as it is typed.
    "layout" => PREVIEW_TEXT, PREVIEW_VIEW;
    "check" => MENU_CHECK, CHECK_TABLE;
    // The app follows the changes of other processes by itself.
    "watch" => LAST_CHANGE_LABEL, LAST_CHANGE_LABEL;
    "undo" => MENU_UNDO, STATUS_LABEL;
    "redo" => MENU_REDO, STATUS_LABEL;
    // Edit > History lists the changes, newest first, as `history` does.
    "history" => MENU_HISTORY, HISTORY_TABLE;
    // The command sheet (Font › More Commands…) runs these: its fields come
    // from the arguments that `schema` lists, and it shows the reply as rows,
    // tables and pictures.
    "schema" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "settings reset" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "template show" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font info" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font set-classification" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font set-brief" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font join style" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font release" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph measure" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph diff" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font measure" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font qualities" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font set-target" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font rhythm" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font likeness" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font legibility" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font foreground" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font import" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "font import-kerning" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "batch" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph set-components" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph compose-from-letter" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph set-width" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph position-form" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph add-shape" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph set-shapes" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph set-layers" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph import-svg" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph autotrace" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph set-background" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph set-foreground" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "shape" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph restore" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "kern compare" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "print printers" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    // Until the point editor shows the overrides that the skeleton takes in,
    // the sheet runs these, with the glyph and the tolerance as its fields.
    "glyph override absorb" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
    "glyph fit-skeleton" => MENU_MORE_COMMANDS, COMMAND_SHEET_REPLY;
}

commands_without_a_control! {
    // The comment above each row names the control that it waits for. Every
    // command has its control now; a new command lands with its own.
}

/// The commands that the macOS and Linux apps run and the Windows app does
/// not run yet, in the order of the CLI's table. Each has its row in
/// [`COMMAND_CONTROLS`], and the Windows app sets the control's identifier
/// once it gains the view that holds it; the command then leaves this list,
/// which only shrinks. A new command never goes here: it lands with its
/// control in every app.
pub const COMMANDS_ON_MACOS_AND_LINUX_ONLY: &[&str] = &[];

commands_on_macos_only! {
    // The outline points on the editor's canvas: a drag or an arrow key on
    // one moves it. The GTK editor gets them next.
    "glyph override add" => EDITOR_OUTLINE_POINTS, EDITOR_VIEW;
    // Each point that a correction moves is marked, and its name says how
    // far; a stale correction has a marker of its own.
    "glyph override list" => EDITOR_OUTLINE_POINTS, EDITOR_OUTLINE_POINTS;
    // Delete on a selected point clears its corrections; Glyph > Clear
    // Outline Corrections clears them all.
    "glyph override clear" => MENU_GLYPH_CLEAR_CORRECTIONS, EDITOR_STATUS;
}
