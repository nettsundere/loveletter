//! The walk with Tab of every window and sheet: what the scenario files
//! `tab_walk*.rs` share. Each of those files walks one part of the surfaces,
//! so that each stays well inside the time that a run gives one scenario
//! file, on the slowest platform too.
//!
//! The walk (`Step::ExpectTabWalk`) presses Tab until the focus is back where
//! it began, and then Shift+Tab. It fails when a press leaves the focus on
//! no control, on a control with neither a name nor an identifier, or
//! outside the sheet; when a press moves nothing; when the focus never
//! comes back; and when Shift+Tab is not Tab in reverse. It asserts no order,
//! and prints the stops of each surface (`tab walk: …`), so that a reader
//! can judge whether their order follows the layout. Whether the app draws
//! the focus cannot be read from the accessibility tree; a person checks
//! that by eye.
//!
//! Nobody lists the sheets here by hand where the app's own data names
//! them. A sheet that a menu item opens by itself comes from the table of
//! commands (`COMMAND_CONTROLS`, through `surfaces::opened_by_a_menu`), so
//! the sheet of a new command is walked without a line in this file. The
//! other surfaces have a row in [`opened_otherwise`], which says how to
//! open each. A check beside the identifiers
//! (`every_surface_is_walked_with_tab`) fails when a surface has neither.
//!
//! The sheets that open on the same font are walked in one app, each
//! closed with Escape before the next opens: the start of an app costs more
//! than a walk, above all in a measured build. A window has an app of its
//! own. A fault in one sheet does not end the run, so one run names the
//! faults of every sheet.
//!
//! On macOS the walk needs Keyboard navigation turned on in the system's
//! settings, as it is in the VM of these runs: without it Tab stops only at
//! text fields and lists, and the step says so instead of walking.
// Each scenario file walks a part of the surfaces, and so uses a part of
// what stands here.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{
    Part, Platform, Step, TabFault, TabFaultKind, cli_ok, made_font, run_parts,
};
use loveletter_ui_ids as ids;
use loveletter_ui_ids::surfaces::{SURFACES_NOT_WALKED, opened_by_a_menu};

/// The font that a surface is opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Font {
    /// The Latin template as `font new` makes it.
    Latin,
    /// The drawn font with its letters joined, and one joined form changed
    /// by hand.
    JoinedWithAHandForm,
    /// That font, as an older Loveletter joined it.
    JoinedByAnOlderLoveletter,
    /// The Latin template with a second style, Bold.
    TwoStyles,
    /// The Latin template with an alternate of `U`, so the preview has a
    /// feature to offer.
    WithAnAlternate,
    /// The cursive Latin template, whose letters are joined: a small font,
    /// so that the check of its joins is soon made.
    Cursive,
    /// The kana template: its glyphs are built on each other.
    Kana,
    /// A font with a glyph that this Loveletter cannot read.
    Unreadable,
}

/// A joined form as a person draws one by hand.
const BY_HAND: &str = r#"[{"id":"tail","role":"stem","skeleton":"M 60 0 L 300 420"}]"#;

impl Font {
    /// Make the font in `dir`, and give its designspace.
    fn make(self, dir: &Path) -> PathBuf {
        let made = |template: &str, then: &[&[&str]]| {
            made_font(dir, "Demo", template, then).unwrap_or_else(|e| panic!("{e:#}"))
        };
        let derive: &[&str] = &["glyph", "derive", "--all"];
        let join: &[&str] = &["font", "join", "on", "--force"];
        let by_hand: &[&str] = &["glyph", "set-skeleton", "s.join_out", "--strokes", BY_HAND];
        match self {
            Font::Latin => made("latin-basic", &[]),
            Font::JoinedWithAHandForm => made("latin-basic", &[derive, join, by_hand]),
            Font::JoinedByAnOlderLoveletter => {
                let ds = made("latin-basic", &[derive, join, by_hand]);
                // An older Loveletter recorded no engine for its joins.
                let lib_path = dir.join("Demo-Regular.ufo").join("lib.plist");
                let mut lib = plist::Value::from_file(&lib_path).unwrap();
                lib.as_dictionary_mut()
                    .and_then(|lib| lib.get_mut("com.loveletter.font"))
                    .and_then(plist::Value::as_dictionary_mut)
                    .and_then(|font| font.remove("join_engine"))
                    .expect("a joined font records its engine");
                lib.to_file_xml(&lib_path).unwrap();
                ds
            }
            Font::TwoStyles => made("latin-basic", &[&["font", "add-style", "Bold"]]),
            Font::WithAnAlternate => made(
                "latin-basic",
                &[&["glyph", "new", "U.salt", "--advance", "640"]],
            ),
            Font::Cursive => made("latin-cursive", &[]),
            Font::Kana => made("kana-basic", &[]),
            Font::Unreadable => {
                let ds = made("latin-basic", &[]);
                let glif = dir.join("Demo-Regular.ufo/glyphs/a.glif");
                let text = std::fs::read_to_string(&glif).unwrap();
                let edited = text.replacen(
                    "<key>ligature_kind</key>\n\t\t\t\t<string>liga</string>",
                    "<key>ligature_kind</key>\n\t\t\t\t<string>from_the_future</string>",
                    1,
                );
                assert_ne!(edited, text, "the glyph lib changed its form");
                std::fs::write(&glif, edited).unwrap();
                ds
            }
        }
    }
}

/// One surface and how the scenario gets to it.
#[derive(Debug, Clone)]
pub struct Walk {
    /// The surface that the steps open.
    surface: &'static str,
    /// The surface that holds the focus while it is up: the surface itself,
    /// or the window that it is a page of.
    holds_focus: &'static str,
    font: Font,
    /// The steps from the app's start to the surface.
    open: Vec<Step>,
    /// The faults that the walk is known to find here, a list that only
    /// shrinks.
    known: Vec<TabFault>,
    /// The steps that close the surface after the walk, for a surface that
    /// keeps the app from quitting while it is up.
    close: Vec<Step>,
}

/// Choose a menu item: on Linux it sits in the primary menu's popover.
fn menu(item: &'static str) -> Vec<Step> {
    vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// A menu item of the Glyph menu, for the glyph `a`.
fn glyph_menu(item: &'static str) -> Vec<Step> {
    let mut steps = vec![Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into())];
    steps.extend(menu(item));
    steps
}

/// A step that only the Linux app takes.
fn linux(step: Step) -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(step))
}

impl Walk {
    /// A surface that only the Linux app has. The last of the steps expects
    /// the surface, and so names it. `None` on the other systems.
    fn on_linux(mut open: Vec<Step>) -> Option<Self> {
        let Some(Step::OnlyOn(Platform::Linux, last)) = open.pop() else {
            panic!("the steps end with the surface that they open, for Linux");
        };
        let Step::ExpectPresent(surface) = *last else {
            panic!("the last step expects the surface");
        };
        (Platform::current() == Platform::Linux).then(|| Self::new(surface, Font::Latin, open))
    }

    fn new(surface: &'static str, font: Font, open: Vec<Step>) -> Self {
        Self {
            surface,
            holds_focus: surface,
            font,
            open,
            known: known_faults(surface),
            close: Vec::new(),
        }
    }

    /// The same walk, with the surface closed by this button of its own.
    fn closed_by(mut self, button: &'static str) -> Self {
        self.close = vec![Step::Press(button), Step::ExpectGone(self.surface)];
        self
    }

    /// An alert asks before the app goes on, and the app does not quit
    /// under it. Escape answers it with Cancel.
    fn alert(surface: &'static str, font: Font, open: Vec<Step>) -> Self {
        let mut walk = Self::new(surface, font, open);
        walk.close = vec![Step::Key("escape"), Step::ExpectGone(surface)];
        walk
    }
}

/// The faults that the walk finds today and that this change does not fix:
/// the platform, the surface, what is wrong, whether the key was Shift+Tab,
/// and the stop. The walk of a surface passes when it finds exactly its
/// rows, so a fixed fault must leave the list, and a new one fails. The
/// list only shrinks. A failed walk prints each fault in this form.
const KNOWN_FAULTS: &[(Platform, &str, TabFaultKind, bool, &str)] = &[
    // Linux. A list box of GTK gives Tab a stop at every row that holds a
    // button, so a long list never lets Tab through to the next control.
    // The grid of glyphs had the same fault and has a setting for it; a
    // list box has none, and the lists wait to become list views.
    (
        Platform::Linux,
        "check-sheet",
        TabFaultKind::NoReturn,
        false,
        "",
    ),
    (
        Platform::Linux,
        "hint-check-sheet",
        TabFaultKind::NoReturn,
        false,
        "",
    ),
    (
        Platform::Linux,
        "join-check-sheet",
        TabFaultKind::NoReturn,
        false,
        "",
    ),
    // Linux. In the editor Tab on the canvas chooses the next point and
    // never leaves the canvas; Shift+Tab goes through the window.
    (
        Platform::Linux,
        "editor-window",
        TabFaultKind::NotTheReverse,
        true,
        "",
    ),
    // macOS. The scroll bar of a scroll area is a stop of the system's, and
    // what the area holds is no stop of the ring here (a table, a picture),
    // so nothing says what the bar scrolls.
    (
        Platform::MacOs,
        "proof-sheet",
        TabFaultKind::Nameless,
        false,
        "`proof-against-choose`",
    ),
    (
        Platform::MacOs,
        "proof-sheet",
        TabFaultKind::Nameless,
        true,
        "`proof-run`",
    ),
    (
        Platform::MacOs,
        "check-sheet",
        TabFaultKind::Nameless,
        false,
        "`check-close`",
    ),
    (
        Platform::MacOs,
        "check-sheet",
        TabFaultKind::Nameless,
        true,
        "`check-release`",
    ),
    (
        Platform::MacOs,
        "hint-check-sheet",
        TabFaultKind::Nameless,
        false,
        "`hint-check-close`",
    ),
    (
        Platform::MacOs,
        "hint-check-sheet",
        TabFaultKind::Nameless,
        true,
        "`hint-check-close`",
    ),
    (
        Platform::MacOs,
        "join-check-sheet",
        TabFaultKind::Nameless,
        false,
        "`join-check-close`",
    ),
    (
        Platform::MacOs,
        "join-check-sheet",
        TabFaultKind::Nameless,
        true,
        "`join-check-learn`",
    ),
    // macOS. In the editor Tab does not come back from the canvas and its
    // points in eighty presses.
    (
        Platform::MacOs,
        "editor-window",
        TabFaultKind::NoReturn,
        false,
        "",
    ),
    // Windows. Every row of the Check list is a stop of Tab.
    (
        Platform::Windows,
        "check-sheet",
        TabFaultKind::NoReturn,
        false,
        "",
    ),
    // Windows. The command sheet is a page of the main window; Tab goes
    // round its controls and never back to the menu bar, where the walk
    // began.
    (
        Platform::Windows,
        "command-sheet",
        TabFaultKind::NoReturn,
        false,
        "",
    ),
    // Windows. In the editor Tab on the canvas moves nothing.
    (
        Platform::Windows,
        "editor-window",
        TabFaultKind::DidNotMove,
        false,
        "`editor-view`",
    ),
];

/// The surfaces that the walk cannot go through on one platform, and why.
/// This list only shrinks, as the list of known faults does.
const NOT_WALKED_HERE: &[(Platform, &str, &str)] = &[(
    Platform::Linux,
    ids::PREVIEW_FEATURES_POPOVER,
    "the driver reads the focus of the window, which stays on the control under the popover, and not the focus inside the popover",
)];

fn known_faults(surface: &str) -> Vec<TabFault> {
    KNOWN_FAULTS
        .iter()
        .filter(|(platform, of, ..)| *platform == Platform::current() && *of == surface)
        .map(|(_, _, kind, backward, at)| TabFault::new(*kind, *backward, at))
        .collect()
}

/// The surfaces that no menu item opens by itself, or that need more than
/// the plain font: each with how to open it. `None` for a platform whose
/// app has no such surface.
fn opened_otherwise() -> Vec<Option<Walk>> {
    let by_menu = |surface, item| Some(Walk::new(surface, Font::Latin, menu(item)));
    vec![
        by_menu(ids::HISTORY_SHEET, ids::MENU_HISTORY),
        with_its_first_row(ids::CHECK_SHEET, ids::MENU_CHECK, ids::check_row(0)),
        by_menu(ids::NOTES_SHEET, ids::MENU_NOTES),
        // Escape does not close these three everywhere: the Masters and the
        // Spacing sheet on the Mac, and Kerning Pairs on Linux, where the
        // search field has the focus and neither a first nor a second
        // Escape closes the sheet. Each is a fault of the sheet, and its
        // own button closes it for the next walk.
        by_menu(ids::MASTERS_SHEET, ids::MENU_MASTERS)
            .map(|walk| walk.closed_by(ids::MASTERS_CLOSE)),
        by_menu(ids::SPACING_SHEET, ids::MENU_SPACING)
            .map(|walk| walk.closed_by(ids::SPACING_CLOSE)),
        by_menu(ids::PAIRS_SHEET, ids::MENU_KERNING_PAIRS)
            .map(|walk| walk.closed_by(ids::PAIRS_CLOSE)),
        by_menu(ids::GROUPS_SHEET, ids::MENU_KERNING_GROUPS),
        by_menu(ids::ADD_FEATURES_SHEET, ids::MENU_ADD_FEATURES),
        by_menu(ids::ADD_STYLE_SHEET, ids::MENU_ADD_STYLE),
        by_menu(ids::COMPARE_CHARS_SHEET, ids::MENU_COMPARE_CHARS),
        by_menu(ids::COMPARE_SHEET, ids::MENU_COMPARE),
        by_menu(ids::COMPARE_TEXT_WINDOW, ids::MENU_COMPARE_TEXT),
        by_menu(ids::COMMAND_SHEET, ids::MENU_MORE_COMMANDS).map(|mut walk| {
            // On Windows the command sheet is a page of the main window, as
            // the settings are.
            if Platform::current() == Platform::Windows {
                walk.holds_focus = ids::WINDOW_MAIN;
            }
            walk
        }),
        with_its_first_row(
            ids::HINT_CHECK_SHEET,
            ids::MENU_HINT_CHECK,
            ids::hint_check_row(0),
        ),
        Some(Walk::new(
            ids::JOIN_CHECK_SHEET,
            Font::Cursive,
            menu(ids::MENU_JOIN_CHECK),
        )),
        by_menu(ids::READING_SHEET, ids::MENU_BLIND_READING),
        // The sheet reads the font's history off the main thread, and its
        // list of changes waits for the reading.
        by_menu(ids::REBUILD_SHEET, ids::MENU_REBUILD).map(|mut walk| {
            walk.open.push(Step::ExpectPresent(walk.surface));
            walk.open.push(Step::ExpectEnabled(ids::REBUILD_FROM, true));
            walk
        }),
        // The sheet reads the installed fonts (one, here) after it opens,
        // and its buttons wait for the reading.
        by_menu(ids::REFERENCES_SHEET, ids::MENU_REFERENCE_FONTS).map(|mut walk| {
            walk.open.push(Step::ExpectPresent(walk.surface));
            walk.open.push(Step::AwaitWork(ids::REFERENCES_READING));
            walk
        }),
        by_menu(ids::RELEASE_WEB_SHEET, ids::MENU_RELEASE_WEB),
        by_menu(ids::WEB_SPECIMEN_SHEET, ids::MENU_WEB_SPECIMEN),
        by_menu(ids::BOXES_WINDOW, ids::MENU_IMPORT_LETTERS),
        Some(Walk::new(
            ids::PARTS_SHEET,
            Font::Latin,
            glyph_menu(ids::MENU_GLYPH_PARTS),
        )),
        Some(Walk::new(
            ids::PLACEMENTS_SHEET,
            Font::Latin,
            glyph_menu(ids::MENU_GLYPH_MARKS),
        )),
        Some(Walk::new(
            ids::EDITOR_WINDOW,
            Font::Latin,
            vec![
                Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()),
                Step::Press(ids::EDITOR_OPEN),
            ],
        )),
        Some(features_popover()),
        // GNOME shows its shortcuts in a window; the other two systems show
        // them beside the menu items.
        Walk::on_linux(vec![
            linux(Step::Press(ids::MENU_PRIMARY)),
            linux(Step::Press(ids::MENU_SHORTCUTS)),
            linux(Step::ExpectPresent(ids::SHORTCUTS_WINDOW)),
        ]),
        // The alerts.
        Some(Walk::alert(ids::DELETE_GLYPH_ALERT, Font::Kana, {
            let mut steps = vec![Step::Set(ids::EDITOR_GLYPH_FIELD, "uni3042".into())];
            steps.extend(menu(ids::MENU_GLYPH_DELETE));
            steps
        })),
        Some(Walk::alert(ids::REMOVE_STYLE_ALERT, Font::TwoStyles, {
            let mut steps = vec![Step::Set(ids::STYLE_POPUP, "Bold".into())];
            steps.extend(menu(ids::MENU_REMOVE_STYLE));
            steps
        })),
        Some(Walk::alert(
            ids::JOIN_HAND_ALERT,
            Font::JoinedWithAHandForm,
            menu(ids::MENU_JOIN_LETTERS),
        )),
        Some(Walk::alert(
            ids::JOIN_STALE_ALERT,
            Font::JoinedByAnOlderLoveletter,
            menu(ids::MENU_JOIN_LETTERS),
        )),
        Some(Walk::alert(
            ids::OPEN_FAILED_ALERT,
            Font::Unreadable,
            Vec::new(),
        )),
    ]
}

/// A sheet whose list fills a moment after it opens. The walk begins once
/// the first row is there, so that it begins at the same stop in every run.
fn with_its_first_row(surface: &'static str, item: &'static str, row: String) -> Option<Walk> {
    let mut walk = Walk::new(surface, Font::Latin, menu(item));
    walk.open.push(Step::ExpectPresent(walk.surface));
    walk.open
        .push(Step::ExpectPresent(Box::leak(row.into_boxed_str())));
    Some(walk)
}

/// The popover of the preview's Features button. The Mac hangs its
/// controls on the button itself, and gives the popover no element of its
/// own, so there the button holds the focus of the walk.
fn features_popover() -> Walk {
    let open = vec![Step::Press(ids::PREVIEW_FEATURES)];
    if Platform::current() == Platform::MacOs {
        let mut walk = Walk::new(ids::PREVIEW_ADD_FEATURES, Font::WithAnAlternate, open);
        walk.holds_focus = ids::PREVIEW_FEATURES;
        walk.known = known_faults(ids::PREVIEW_FEATURES_POPOVER);
        walk
    } else {
        Walk::new(ids::PREVIEW_FEATURES_POPOVER, Font::WithAnAlternate, open)
    }
}

/// The walk of a sheet that a menu item opens by itself, as the table of
/// commands names it. The Glyph menu acts on the glyph in the field, so the
/// field names one for every sheet.
fn opened_by_its_menu(surface: &'static str, item: &'static str) -> Walk {
    let mut walk = Walk::new(surface, Font::Latin, glyph_menu(item));
    // On Windows the settings are a page of the main window, as the design
    // guidance of Windows has them, so the window's menu bar is among its
    // stops.
    if surface == ids::SETTINGS_WINDOW && Platform::current() == Platform::Windows {
        walk.holds_focus = ids::WINDOW_MAIN;
        walk.known = known_faults(surface);
    }
    // The proof is made off the main thread, and its controls wait for it.
    if surface == ids::PROOF_SHEET {
        walk.open.push(Step::ExpectEnabled(ids::PROOF_RUN, true));
    }
    walk
}

impl Walk {
    /// Whether the surface gets an app of its own: a window, which Escape
    /// does not close on every system, and a page of the main window.
    /// Every other surface closes on Escape, and shares the app with the
    /// surfaces that open on the same font.
    fn has_its_own_app(&self) -> bool {
        self.surface == ids::WINDOW_MAIN
            || self.surface.ends_with("-window")
            || self.holds_focus != self.surface
            // The command sheet builds a form for each command, and is a
            // page of the main window on Windows.
            || self.surface == ids::COMMAND_SHEET
    }

    /// The walk as a part of a run: open the surface, walk it, and close
    /// it again for the surface that comes next.
    fn part(&self) -> Part {
        let mut steps = self.open.clone();
        steps.push(Step::ExpectPresent(self.surface));
        steps.push(Step::ExpectTabWalk(self.holds_focus, self.known.clone()));
        let leave = if !self.close.is_empty() {
            self.close.clone()
        } else if self.has_its_own_app() {
            Vec::new()
        } else {
            vec![Step::Key("escape"), Step::ExpectGone(self.surface)]
        };
        Part {
            name: self.surface,
            steps,
            leave,
        }
    }
}

/// Walk every surface of `walks`, and fail at the end with the faults of
/// them all. The surfaces that open on the same font share one app, each
/// closed before the next opens, because the start of an app costs more
/// than a walk; a window has an app of its own.
pub fn walk_all(walks: Vec<Walk>) {
    let (left_out, walks): (Vec<Walk>, Vec<Walk>) = walks.into_iter().partition(|walk| {
        NOT_WALKED_HERE.iter().any(|(platform, surface, _)| {
            *platform == Platform::current() && *surface == walk.surface
        })
    });
    for walk in &left_out {
        eprintln!("tab walk: `{}` is not walked on this system", walk.surface);
    }
    // The groups, in the order in which their first surface comes.
    let mut groups: Vec<Vec<&Walk>> = Vec::new();
    for walk in &walks {
        let shared = groups.iter_mut().find(|group| {
            !walk.has_its_own_app() && !group[0].has_its_own_app() && group[0].font == walk.font
        });
        match shared {
            Some(group) => group.push(walk),
            None => groups.push(vec![walk]),
        }
    }
    let installed = installed_fonts();
    let installed_path = installed.path().display().to_string();
    let env = [(INSTALLED_FONTS, installed_path.as_str())];
    let mut failures: Vec<String> = Vec::new();
    for group in groups {
        let dir = tempfile::tempdir().unwrap();
        let ds = group[0].font.make(dir.path());
        let parts: Vec<Part> = group.iter().map(|walk| walk.part()).collect();
        let outcomes = run_parts(Some(&ds), &env, &parts).unwrap_or_else(|e| panic!("{e:#}"));
        for failure in outcomes.into_iter().filter_map(Result::err) {
            let failure = format!("{failure:#}");
            eprintln!("tab walk: FAILED {failure}");
            failures.push(failure);
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} surfaces failed their walk with Tab:\n{}",
        failures.len(),
        walks.len(),
        failures.join("\n")
    );
    eprintln!("tab walk: walked {} surfaces", walks.len());
}

/// Where the apps read the installed fonts from (Reference Fonts, and the
/// older copies that an export looks for), in place of the machine's own.
const INSTALLED_FONTS: &str = "LOVELETTER_INSTALLED_FONTS";

/// A folder that holds one small font, for the apps to read as the
/// installed fonts. The walk is about the keyboard: with the machine's own
/// fonts, Reference Fonts read 143 fonts (346 MB) in the Windows VM, which
/// took more than eight minutes in the measured build (2026-11-30).
fn installed_fonts() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let ds = made_font(&dir.path().join("reference"), "RefDemo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"));
    let ttf = dir.path().join("RefDemo.ttf");
    cli_ok(
        Some(&ds),
        &["font", "build", "--out", ttf.to_str().unwrap()],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    std::fs::remove_dir_all(dir.path().join("reference")).unwrap();
    dir
}

/// The main window of the app, on the plain font.
pub fn main_window() -> Vec<Walk> {
    vec![Walk::new(ids::WINDOW_MAIN, Font::Latin, Vec::new())]
}

/// Every sheet that a menu item opens by itself, as the table of commands
/// names them.
pub fn menu_sheets() -> Vec<Walk> {
    let otherwise: Vec<&str> = opened_otherwise()
        .iter()
        .flatten()
        .map(|walk| walk.surface)
        .collect();
    let walks: Vec<Walk> = opened_by_a_menu()
        .iter()
        // A sheet with a row of its own is walked from that row.
        .filter(|surface| !otherwise.contains(&surface.surface))
        .filter(|surface| {
            !SURFACES_NOT_WALKED
                .iter()
                .any(|left| left.surface == surface.surface)
        })
        .map(|surface| opened_by_its_menu(surface.surface, surface.menu))
        .collect();
    assert!(walks.len() >= 30, "the table of commands names {walks:?}");
    walks
}

/// The surfaces that have a row of their own in [`opened_otherwise`], as
/// far as this system's app has them.
pub fn other_surfaces() -> Vec<Walk> {
    opened_otherwise().into_iter().flatten().collect()
}

/// Part `part` of `of` equal parts of the walks, counted from one. A new
/// surface joins a part by its place in the list, so no file names its
/// surfaces.
pub fn part(walks: Vec<Walk>, part: usize, of: usize) -> Vec<Walk> {
    let size = walks.len().div_ceil(of);
    walks
        .into_iter()
        .skip((part - 1) * size)
        .take(size)
        .collect()
}
