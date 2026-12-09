//! Platform-neutral blackbox scenarios. A scenario is data, and the runner
//! passes it to the current platform's driver. So one file tests the same
//! behaviour on macOS and Linux.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use loveletter_ui_driver::{Driver, FocusPath, Frame, PlatformDriver, Presence, find_timeout};

pub mod tab_walk;
pub use tab_walk::{TabFault, TabFaultKind};
mod test_fonts;
pub use test_fonts::made_font;

/// One step of a scenario, in the user's vocabulary.
#[derive(Debug, Clone)]
pub enum Step {
    /// Press a control by identifier.
    Press(&'static str),
    /// Open a control's context menu, as a right-click does.
    RightClick(&'static str),
    /// Press a control at its middle with the mouse, drag it this many
    /// points to the right and down (negative: left and up), and let go, as
    /// a person drags a point on a canvas.
    Drag(&'static str, f64, f64),
    /// The platform clipboard must equal this, as if a Copy had just put it
    /// there.
    ExpectClipboard(String),
    /// Set a control's value.
    Set(&'static str, String),
    /// The control's value must equal this.
    ExpectValue(&'static str, String),
    /// The control's value must contain this.
    ExpectValueContains(&'static str, String),
    /// The control's value must equal one of these. A value can depend on
    /// what the system settles for the app, such as the paper that a print
    /// dialog starts with (A4 or US Letter, by the country of the system).
    ExpectValueOneOf(&'static str, Vec<String>),
    /// The control's value passes this check. The words say what the check
    /// expects, for the failure's line. Use it for a text that the system
    /// writes in the person's own format (a time of day, a date), which a
    /// scenario cannot know in advance.
    ExpectValueThat(&'static str, fn(&str) -> bool, &'static str),
    /// A screen reader reads, for the first control, the text that the
    /// second control shows, and that text is not empty. Use it for a row
    /// whose name must hold what one of its cells shows.
    ExpectHeardValueOf(&'static str, &'static str),
    /// The element must exist.
    ExpectPresent(&'static str),
    /// A cell of the glyph grid with this identifier must exist, wherever
    /// the grid is scrolled to. On macOS the grid holds only the cells on
    /// screen, so the driver pages through it until the cell shows or the
    /// grid ends. Use this step for a cell that is expected after a change,
    /// and `ExpectPresent` for everything else.
    ExpectInGrid(&'static str),
    /// The element must be gone (a dismissed alert, a closed sheet). The
    /// driver checks again until it is gone or the time runs out.
    ExpectGone(&'static str),
    /// The control must be enabled (`true`) or disabled (`false`).
    ExpectEnabled(&'static str, bool),
    /// The app does long work off its main thread and shows this element
    /// (a progress line) while the work runs; wait until the element is
    /// gone. The work may take as long as it needs, but the app must keep
    /// responding the whole time. If the window stops responding for the
    /// usual find timeout, the step fails at once.
    AwaitWork(&'static str),
    /// The control shows this once the app's background work finishes. The
    /// app computes the score row off the main thread after every change,
    /// and the row keeps its old line until then. Wait for the value as long
    /// as such work takes, while the app keeps responding, as `AwaitWork`
    /// does. Use `ExpectValue` for a value that the step before set at once.
    AwaitValue(&'static str, String),
    /// Send a key chord; `primary` resolves to Cmd or Ctrl per platform.
    Key(&'static str),
    /// Hold a key chord down for this many presses (the first, then the
    /// repeats that a held key sends), then let it go once.
    HoldKey(&'static str, u32),
    /// Run only on the named platform.
    OnlyOn(Platform, Box<Step>),
    /// Take the driver's picture of the main window. The picture must show
    /// more than one colour. When `LOVELETTER_PICTURE_DIR` names a folder,
    /// the picture is also kept there as `macos.png`, `linux.png` or
    /// `windows.png` (`cargo xtask picture` collects them).
    Picture,
    /// Run the CLI on the scenario's font while the app is running, the way
    /// an agent edits a font that a person is watching. The reply must be ok.
    Cli(&'static [&'static str]),
    /// The app's last-change line names the newest change of the history, as
    /// `loveletter history` reports it: `Changed by <actor>: <summary>`, and
    /// `undo <summary>` for a change that was taken back. The app may add to
    /// the line after a semicolon (the pairs kerned again, the styles
    /// reached). The step reads both again until they agree or the time
    /// runs out.
    ExpectLastChangeFromHistory,
    /// An agent undoes the latest change the way agents must: it reads
    /// `history` and names that change by id (`loveletter undo --id`).
    CliUndoLatest,
    /// Run the CLI until the reply's value at a JSON pointer equals the
    /// expected one. The app writes asynchronously, so the step runs the CLI
    /// again until the values agree or the time runs out.
    ExpectCli(&'static [&'static str], &'static str, serde_json::Value),
    /// The control's value must equal the CLI's reply at a JSON pointer,
    /// read while the app is running. A string compares as it is, a number
    /// the way the sheets write one (`-85`, `12.5`), a list of numbers as
    /// those numbers between commas (a point `[140, 0]` as `140,0`), and a
    /// missing value as the empty string. The step reads both again until they agree or the
    /// time runs out.
    ExpectValueFromCli(&'static str, &'static [&'static str], &'static str),
    /// A screen reader reads the control by words for people: neither its
    /// name, nor its description, nor its help holds the identifier that the
    /// test finds it by.
    ExpectNotHeard(&'static str),
    /// A screen reader reads these words for the control: its name, its
    /// description or its help holds them. The driver checks again until it
    /// does or the time runs out, because the app updates the control after
    /// the change that the step before made.
    ExpectHeard(&'static str, String),
    /// Give a control the keyboard, as a click into a text field does.
    Focus(&'static str),
    /// The keyboard focus is on this control: a screen reader follows the
    /// focus to it, and the keys typed next go to it. The focus may be on a
    /// part inside the control (the editor inside a text field). The driver
    /// checks again until the focus is there or the time runs out, because
    /// the app moves the focus after the key that asked for it.
    ExpectFocused(&'static str),
    /// Walk the window or the sheet with this identifier with the Tab key,
    /// from the control that has the focus: press Tab until the focus is
    /// back on that control, and then Shift+Tab until it is back again. The
    /// step fails when a press leaves the focus on no control, puts it on a
    /// control with neither a name nor an identifier, takes it out of the
    /// surface, or does not move it; when the focus does not come back in
    /// [`tab_walk::PRESSES_AT_MOST`] presses; and when Shift+Tab does not
    /// visit the stops of Tab in reverse. It asserts no order of the stops,
    /// and prints them (`tab walk: …`) for a reader to judge the order.
    /// Whether the app draws the focus cannot be read from the tree, so the
    /// step does not check it.
    ///
    /// The list names the faults that the scenario knows of. The step
    /// passes when the walk finds exactly those, so the list only shrinks.
    /// An empty list is the rule.
    ///
    /// On macOS Tab stops at every control only with Keyboard navigation
    /// turned on in the system's settings; the step fails with those words
    /// when it is off, instead of naming faults that are not the app's.
    ExpectTabWalk(&'static str, Vec<TabFault>),
    /// A file that a program started by the app writes (a reader command
    /// that the scenario gives the app) exists and holds something. The step
    /// waits for it as long as `AwaitValue` waits.
    AwaitFile(PathBuf),
    /// Every process whose number this file holds has ended. The numbers
    /// stand apart by spaces or lines, and the file holds at least one. A
    /// process that ended but that its parent has not reaped yet counts as
    /// ended. The driver checks again until they have ended or the time
    /// runs out.
    ExpectProcessesGone(PathBuf),
    /// Ask the window (by identifier) for a size, as a person does by
    /// dragging its corner. The window keeps to the smallest size that its
    /// controls allow.
    Resize(&'static str, f64, f64),
    /// Of these controls, every one that a person can see in the window lies
    /// inside it, and none covers another. The driver reads the places
    /// again until this holds in two readings in a row or the time runs out,
    /// because a window lays itself out after a resize.
    ExpectLaidOut(&'static str, &'static [&'static str]),
    /// The control is in view: it has a place that a person can see inside
    /// the window's frame (not scrolled out of view, not hidden). The driver
    /// reads its place again until it is in view in two readings in a row or
    /// the time runs out, because a grid scrolls to show what changed.
    ExpectInView(&'static str, &'static str),
    /// The control is at least this wide (points on macOS, pixels on Linux).
    /// The driver reads the width again until it is so in two readings in a
    /// row or the time runs out, because a window lays itself out after a
    /// resize. A failure says whether the width had come to rest.
    ExpectWidthAtLeast(&'static str, f64),
    /// The control is at most this wide, read as `ExpectWidthAtLeast` reads
    /// it.
    ExpectWidthAtMost(&'static str, f64),
    /// The control is as wide after these steps as it was before them. The
    /// driver reads its width for half a second after the steps, because an
    /// app that widens a window does it a moment after the change that
    /// asked for it.
    ExpectWidthKept(&'static str, Vec<Step>),
    /// The control (the second identifier) stands in this place in the
    /// window (the first), as its frame in the accessibility tree shows it.
    /// The driver reads the place again until it stands there in two
    /// readings in a row or the time runs out, because a window lays itself
    /// out after a change.
    ExpectPlace(&'static str, &'static str, Place),
    /// The control shows this within the time given, counted from this
    /// step. This is the delay that a person watching the window still sees
    /// as live. `ExpectValue` allows the usual find timeout.
    ExpectValueWithin(&'static str, String, Duration),
    /// Another process holds the font for this long from now (an agent in
    /// the middle of a save) while the next steps go on. The app's own
    /// change must wait for it rather than fail.
    HoldFontFor(Duration),
    /// Set the text of the field that has the keyboard, for a field that
    /// carries no identifier: the path field of a system file dialog. The
    /// driver waits until a field that takes text has the keyboard.
    SetFocused(String),
    /// Select the item that a person reads as this name, in a list inside
    /// the container with this identifier: a file in the list of a system
    /// file dialog, whose rows carry no identifier. The driver waits until
    /// the item shows. The item is selected and not opened.
    Select(&'static str, String),
    /// Print the accessibility tree where the scenario stands, and where the
    /// keyboard focus is, and pass. A person who writes a scenario uses it
    /// to see what a dialog offers. A finished scenario does not keep it.
    Tree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

/// Where a control stands in its window, as a person sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In a pane along the window's right edge: the control's right side is
    /// near the window's, it lies in the window's right half, it is taller
    /// than it is wide, and it is at least half as tall as the window.
    RightPane,
    /// In a strip above the control named: wider than it is tall, and with
    /// its bottom above that control's top.
    StripAbove(&'static str),
}

/// How far a control in [`Place::RightPane`] may stand from the window's
/// right edge: the pane's margin, with room to spare.
const RIGHT_EDGE_ROOM: f64 = 32.0;

impl Place {
    /// What keeps `frame`, the frame of `id`, from standing in this place in
    /// a window whose frame is `window`. `shown` holds the frames of the
    /// controls that the place names. `None` when it stands there.
    fn fault(
        self,
        id: &str,
        frame: &Frame,
        window: &Frame,
        shown: &[(String, Frame)],
    ) -> Option<String> {
        match self {
            Place::RightPane => {
                let right = window.x + window.width;
                if right - (frame.x + frame.width) > RIGHT_EDGE_ROOM {
                    Some(format!(
                        "`{id}` ({frame}) does not reach the window's right edge"
                    ))
                } else if frame.x < window.x + window.width / 2.0 {
                    Some(format!("`{id}` ({frame}) starts in the window's left half"))
                } else if frame.height <= frame.width {
                    Some(format!("`{id}` ({frame}) is not taller than it is wide"))
                } else if frame.height < window.height / 2.0 {
                    Some(format!(
                        "`{id}` ({frame}) is not half as tall as the window"
                    ))
                } else {
                    None
                }
            }
            Place::StripAbove(below) => match shown.iter().find(|(shown, _)| shown == below) {
                _ if frame.width <= frame.height => {
                    Some(format!("`{id}` ({frame}) is not wider than it is tall"))
                }
                None => Some(format!("`{below}` has no place that a person can see")),
                Some((_, under)) if frame.y + frame.height > under.y + 0.5 => Some(format!(
                    "`{id}` ({frame}) does not stand above `{below}` ({under})"
                )),
                Some(_) => None,
            },
        }
    }
}

/// The least that a scenario waits for the app to show a change that a
/// CLI step made, before the step fails. The app reads a change within a
/// tick or two of half a second on a free machine. The wait is the find
/// timeout when that is longer: it is the time that a run allows the app
/// for anything, set by the runner for its machine.
const CLI_CHANGE_WAIT: Duration = Duration::from_secs(10);

/// The actor name that the app under test records with its changes, and so
/// the name that its marks carry: `gui-macos`, `gui-gtk` or `gui-windows`.
/// Whether the scenarios run in the macOS VM, whose session the app can
/// own. On a Mac in use, the app runs as an accessory and hands the keyboard
/// back, so the menu commands of the Edit menu act on no key window.
pub fn in_vm() -> bool {
    std::env::var_os("LOVELETTER_UI_VM").is_some()
}

/// Whether Tab stops at every control on this machine, as a full walk of a
/// sheet needs. Linux and Windows always do. macOS does only with keyboard
/// navigation turned on (`AppleKeyboardUIMode` 2, which the VM's setup
/// sets); a Mac without it stops only at text fields and lists.
pub fn full_keyboard_access() -> bool {
    if Platform::current() != Platform::MacOs {
        return true;
    }
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleKeyboardUIMode"])
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| text.trim().parse::<u32>().ok())
        .is_some_and(|mode| mode & 2 != 0)
}

pub fn gui_actor() -> &'static str {
    match Platform::current() {
        Platform::MacOs => "gui-macos",
        Platform::Linux => "gui-gtk",
        Platform::Windows => "gui-windows",
    }
}

#[derive(Debug, Clone, Default)]
pub struct Scenario {
    pub name: &'static str,
    pub font: Option<PathBuf>,
    pub steps: Vec<Step>,
    /// Extra environment for the app under test, for example a config dir.
    pub env: Vec<(&'static str, String)>,
}

/// Where the app binary under test lives. Cargo builds it next to the test
/// binary; `LOVELETTER_UI_BIN` overrides the path for bundles or unusual
/// layouts.
pub fn app_binary() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("LOVELETTER_UI_BIN") {
        return Ok(PathBuf::from(p));
    }
    let (name, package) = match Platform::current() {
        Platform::MacOs => ("loveletter-macos", "loveletter-ui-macos"),
        Platform::Linux => ("loveletter-gtk", "loveletter-ui-gtk"),
        Platform::Windows => ("loveletter-windows", "loveletter-ui-windows"),
    };
    let candidate = beside_the_tests(name)?;
    if candidate.exists() {
        return Ok(candidate);
    }
    bail!(
        "app binary not found at {}; build it first (cargo build -p {package}) or set LOVELETTER_UI_BIN",
        candidate.display(),
    )
}

/// Where cargo puts the program `name` of this build. The programs are in
/// <target>/<profile>/. The test executable is some folders below it: in
/// `deps/` up to cargo 1.99, in `build/<package>/<hash>/out/` since cargo
/// 1.100. So the search goes up from the test executable to the first
/// folder that holds the program. When no folder holds it, the answer is
/// the place of the older layout, for the message that names it.
fn beside_the_tests(name: &str) -> Result<PathBuf> {
    let exe = std::env::current_exe().context("current test executable")?;
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(found) = exe
        .ancestors()
        .skip(1)
        .map(|folder| folder.join(&file))
        .find(|candidate| candidate.is_file())
    {
        return Ok(found);
    }
    let profile_dir = exe
        .parent()
        .and_then(Path::parent)
        .context("test executable has no profile directory")?;
    Ok(profile_dir.join(file))
}

/// The small window of Windows' own controls that the Windows driver's own
/// scenarios drive, apart from the app.
pub fn test_window_binary() -> Result<PathBuf> {
    let candidate = beside_the_tests("loveletter-test-window")?;
    if candidate.exists() {
        return Ok(candidate);
    }
    bail!(
        "the test window is not built at {}; build it first: cargo build -p loveletter-ui-driver --bin loveletter-test-window",
        candidate.display()
    )
}

/// One throwaway config dir per test process. The app under test and every
/// CLI call use it, so that the recent list never touches the user's own.
/// It starts with the language set to English, because scenarios compare
/// captions and status lines as written, whatever language the machine
/// prefers.
pub fn config_dir() -> &'static Path {
    started();
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("cannot create a config dir: {e}"));
        std::fs::write(dir.path().join("settings.json"), r#"{"language":"en"}"#)
            .unwrap_or_else(|e| panic!("cannot pin the language: {e}"));
        dir
    })
    .path()
}

/// When the test process first asked for anything. The step times
/// (`LOVELETTER_UI_TIMES`) count from this moment, so that the time a
/// scenario spends making its fonts before launch shows as well.
fn started() -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// `LOVELETTER_UI_TIMES=1`: print how long each part of a scenario took, so
/// that a person can find the cause of a slow scenario in the log instead of
/// guessing. Cargo shows the output only with `--nocapture` (the VM run
/// passes that flag when the variable is set).
fn say_time(scenario: &str, what: &str, since: Instant) {
    if std::env::var_os("LOVELETTER_UI_TIMES").is_some() {
        eprintln!(
            "time: [{scenario}] {:7.2}s at {:7.2}s  {what}",
            since.elapsed().as_secs_f64(),
            started().elapsed().as_secs_f64()
        );
    }
}

/// The helper program `name` of this package (`never-answers`, a stand-in
/// for the CLI): beside the running scenario program when it is there, or
/// else `built`, the path that cargo gave the scenario when it compiled it
/// (`env!("CARGO_BIN_EXE_…")`). That path names a folder of the machine
/// that built the scenario, so a run in a VM of programs built on this Mac
/// puts each helper beside the scenario programs.
pub fn helper_program(name: &str, built: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|folder| folder.join(&file)))
        .filter(|beside| beside.is_file())
        .unwrap_or_else(|| PathBuf::from(built))
}

/// The CLI binary, built next to the app binary. Every UI scenario checks
/// the GUI against it: what the GUI shows must equal what the CLI reports.
pub fn cli_binary() -> Result<PathBuf> {
    Ok(app_binary()?.with_file_name(format!("loveletter{}", std::env::consts::EXE_SUFFIX)))
}

/// Run one CLI command and return its `result`, failing on a non-ok reply.
pub fn cli_ok(font: Option<&Path>, args: &[&str]) -> Result<serde_json::Value> {
    cli_ok_with_config(config_dir(), font, args)
}

/// Where the points of one stroke of a glyph stand, as `glyph show` reports
/// them: the places that the editor's handles show. A scenario reads a
/// template's places here instead of holding them as literals. Then a
/// template that moves a stroke moves what the scenario expects with it.
pub fn stroke_handles(
    font: &Path,
    glyph: &str,
    stroke: &str,
) -> Result<Vec<loveletter_font::Handle>> {
    let mut shown = cli_ok(Some(font), &["glyph", "show", glyph])?["glyph"].take();
    // The reply adds the pen that the glyph is drawn with, which the stored
    // glyph does not hold.
    if let Some(fields) = shown.as_object_mut() {
        fields.remove("effective_pen");
    }
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown)?;
    let prefix = format!("handle-{stroke}-");
    Ok(loveletter_font::handles_of(&glyph)?
        .into_iter()
        .filter(|h| h.id.starts_with(&prefix))
        .collect())
}

/// A place as the editor's handles name it in their value: `x,y`, to a tenth
/// of a unit.
pub fn place(x: f64, y: f64) -> String {
    loveletter_font::Handle {
        id: String::new(),
        x,
        y,
        on_curve: true,
        path: 0,
        index: 0,
    }
    .value()
}

/// How many glyphs the CLI counts in a font, by status. A scenario states
/// its counts relative to the template that the font was made from, so a
/// template that grows does not break the scenario.
pub fn glyph_counts(font: &Path) -> Result<GlyphCounts> {
    let counts = cli_ok(Some(font), &["font", "info"])?["counts"].clone();
    let n = |key: &str| -> Result<usize> {
        counts[key]
            .as_u64()
            .map(|v| v as usize)
            .with_context(|| format!("font info counts no {key}: {counts}"))
    };
    Ok(GlyphCounts {
        total: n("total")?,
        placeholder: n("placeholder")?,
        derived: n("derived")?,
        designed: n("designed")?,
    })
}

/// A font's glyphs by status, as `font info` counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphCounts {
    pub total: usize,
    pub placeholder: usize,
    pub derived: usize,
    pub designed: usize,
}

/// Undo the latest change as an agent must: read `history`, then name the
/// change on top by id. Returns the CLI's reply.
pub fn cli_undo_latest(font: &Path) -> Result<serde_json::Value> {
    let history = cli_ok(Some(font), &["history"])?;
    let Some(top) = history["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|e| e["applied"] == true))
    else {
        bail!("nothing to undo: {history}");
    };
    let id = top["id"].to_string();
    cli_ok(Some(font), &["undo", "--id", &id])
}

/// `cli_ok` with a config dir of the scenario's own, for scenarios that read
/// the recent list and must not see other scenarios' fonts.
pub fn cli_ok_with_config(
    config: &Path,
    font: Option<&Path>,
    args: &[&str],
) -> Result<serde_json::Value> {
    let mut cmd = std::process::Command::new(cli_binary()?);
    cmd.env(loveletter_font::recent::CONFIG_DIR_ENV, config);
    if let Some(f) = font {
        cmd.arg("--font").arg(f);
    }
    let out = cmd.args(args).output().context("run the CLI")?;
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).context("the CLI prints JSON")?;
    if v["ok"] != true {
        bail!("{args:?}: {v}");
    }
    Ok(v["result"].clone())
}

/// How long a step waits for the app to finish writing the font.
const LOCK_PATIENCE_SECS: u64 = 60;

/// [`cli_ok`] while the app is running. The app holds the font while it
/// writes a change. A hand pair that kerns the whole font again takes
/// seconds in a debug build, and the CLI gives up on a held font after two
/// seconds. An agent tries again, and so does a step. A held font means
/// that the app is working, not that something failed. So the wait for it
/// is longer than the wait for a value to show. A change that draws every
/// join again holds the font for well over ten seconds in a debug build on
/// a slow machine.
fn cli_ok_beside_the_app(font: Option<&Path>, args: &[&str]) -> Result<serde_json::Value> {
    let start = Instant::now();
    let patience = find_timeout().max(Duration::from_secs(LOCK_PATIENCE_SECS));
    loop {
        match cli_ok(font, args) {
            Err(e)
                if e.to_string().contains(r#""code":"locked""#) && start.elapsed() <= patience =>
            {
                std::thread::sleep(Duration::from_millis(200));
            }
            reply => return reply,
        }
    }
}

/// Run a scenario end to end: launch, steps, graceful quit, exit status 0.
pub fn run(scenario: &Scenario) -> Result<()> {
    run_program(&app_binary()?, scenario)
}

/// Run a scenario on the program `bin` instead of the app: the Windows
/// driver's own scenarios drive a test window this way.
pub fn run_program(bin: &Path, scenario: &Scenario) -> Result<()> {
    let bin = bin.to_path_buf();
    let config = config_dir().to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = vec![(loveletter_font::recent::CONFIG_DIR_ENV, &config)];
    env.extend(scenario.env.iter().map(|(k, v)| (*k, v.as_str())));
    say_time(scenario.name, "setup before launch", started());
    let launched = Instant::now();
    let driver = PlatformDriver::launch(&bin, scenario.font.as_deref(), &env)
        .with_context(|| format!("[{}] launch {}", scenario.name, bin.display()))?;
    say_time(scenario.name, "launch", launched);
    let outcome = run_steps(&driver, scenario);
    // `LOVELETTER_UI_TREE=1`: on a failure, print what the driver could see,
    // so that a person can find a missing element in the tree instead of
    // guessing.
    if outcome.is_err() && std::env::var("LOVELETTER_UI_TREE").is_ok() {
        print_tree(&driver, false);
    }
    // Always try to quit through the app's own path so the coverage profile flushes.
    let quitting = Instant::now();
    let status = driver
        .quit()
        .with_context(|| format!("[{}] quit", scenario.name));
    say_time(scenario.name, "quit", quitting);
    outcome?;
    let status = status?;
    if !status.success() {
        bail!("[{}] app exited with {status}", scenario.name);
    }
    Ok(())
}

/// One part of a run that shares its app with other parts: its own steps,
/// and the steps that leave the app as the next part expects it.
#[derive(Debug, Clone)]
pub struct Part {
    pub name: &'static str,
    pub steps: Vec<Step>,
    /// Run after the steps whether they passed or failed: close what the
    /// steps opened.
    pub leave: Vec<Step>,
}

/// Run every part in turn in one app on `font`, and give each part's
/// outcome in the order of the parts. A scenario that looks at many sheets
/// one after another uses this: starting the app once for each sheet costs
/// most of the time of such a run, above all in a measured build.
///
/// A part that fails does not end the run: its failure is its outcome, and
/// the parts after it still run. When a part's leaving steps fail, or the
/// app has ended, the app is quit and a new one is started for the parts
/// that are left, so that no part meets what another left open.
///
/// `env` is set for the app besides the scenarios' own settings folder.
pub fn run_parts(
    font: Option<&Path>,
    env: &[(&str, &str)],
    parts: &[Part],
) -> Result<Vec<Result<()>>> {
    let bin = app_binary()?;
    let config = config_dir().to_string_lossy().into_owned();
    let mut env_of_app: Vec<(&str, &str)> =
        vec![(loveletter_font::recent::CONFIG_DIR_ENV, &config)];
    env_of_app.extend_from_slice(env);
    let env = env_of_app;
    let mut outcomes: Vec<Result<()>> = Vec::new();
    while outcomes.len() < parts.len() {
        let first = parts[outcomes.len()].name;
        let launched = Instant::now();
        let driver = PlatformDriver::launch(&bin, font, &env)
            .with_context(|| format!("[{first}] launch {}", bin.display()))?;
        say_time(first, "launch", launched);
        let mut fit_for_more = true;
        while fit_for_more && outcomes.len() < parts.len() {
            let part = &parts[outcomes.len()];
            let of = |steps: &[Step]| Scenario {
                name: part.name,
                font: font.map(Path::to_path_buf),
                steps: steps.to_vec(),
                env: Vec::new(),
            };
            let mut outcome = run_steps(&driver, &of(&part.steps));
            if outcome.is_err() && std::env::var("LOVELETTER_UI_TREE").is_ok() {
                print_tree(&driver, false);
            }
            if let Err(left) = run_steps(&driver, &of(&part.leave)) {
                fit_for_more = false;
                if outcome.is_ok() {
                    outcome = Err(left.context(format!(
                        "[{}] the steps that leave the app for the next part",
                        part.name
                    )));
                }
            }
            if process_runs(driver.pid()) == Some(false) {
                fit_for_more = false;
            }
            outcomes.push(outcome);
        }
        // Quit through the app's own path, so that a measured run keeps what
        // it measured. A quit that fails is the last part's failure, unless
        // that part failed already.
        let quitting = Instant::now();
        let quit = driver.quit();
        say_time(first, "quit", quitting);
        let ended = match quit {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err(anyhow::anyhow!("the app exited with {status}")),
            Err(e) => Err(anyhow::Error::new(e).context("quit")),
        };
        if let (Err(e), Some(last)) = (ended, outcomes.last_mut())
            && last.is_ok()
        {
            *last = Err(e);
        }
    }
    Ok(outcomes)
}

/// Whether a node of this role takes text from the keyboard: a text field,
/// a search field, a combo box. A failure's tree prints such a node even
/// when it has no name and no value, because that is what a step most often
/// fails to find: the path field of a system file dialog has neither. Any
/// other node without name or value stays out. With them all, the tree of
/// the macOS Open panel grew from 382 lines to 593, most of them rows,
/// cells and pictures.
fn takes_text(role: &str) -> bool {
    const FIELDS: [&str; 11] = [
        // AT-SPI, as the Linux driver names the roles.
        "Text",
        "Entry",
        "PasswordText",
        "ComboBox",
        // macOS.
        "AXTextField",
        "AXTextArea",
        "AXSearchField",
        "AXComboBox",
        // UI Automation, as Windows words the control types in English.
        "edit",
        "document",
        "combo box",
    ];
    FIELDS.contains(&role)
}

/// Print what the driver can see of the app, one node to a line that starts
/// with `tree: ` and gives the role, the identifier, the name as a screen
/// reader reads it, and the value. Then print the identifiers that lead to
/// the keyboard focus.
/// A node that carries neither a name nor a value prints when it takes
/// text, and with `all` whatever it is.
fn print_tree(driver: &PlatformDriver, all: bool) {
    if let Ok(tree) = driver.tree() {
        for node in tree {
            let says_something = !(node.id.is_empty() && node.name.is_empty())
                || !node.value.trim_matches(['[', ']']).is_empty();
            if all || says_something || takes_text(&node.role) {
                eprintln!(
                    "tree: {} | {} | {} | {}",
                    node.role, node.id, node.name, node.value
                );
            }
        }
    }
    if let Ok(focused) = driver.focused() {
        eprintln!("tree: the focus is in [{}]", focused.join(" in "));
    }
}

fn run_steps(driver: &PlatformDriver, scenario: &Scenario) -> Result<()> {
    // An app that ended by itself (a crash) answers no step. Without this
    // look, every later step waits out its whole timeout for a control, and
    // the failure reads as a missing control.
    let gone = || process_runs(driver.pid()) == Some(false);
    for (i, step) in scenario.steps.iter().enumerate() {
        if gone() {
            bail!(
                "[{}] the app is no longer running before step {i}: {step:?}. Nothing in the scenario quit it, so it ended by itself during the step before",
                scenario.name
            );
        }
        let start = Instant::now();
        if let Err(error) = run_step(driver, scenario, step) {
            let ended = if gone() {
                " (the app is no longer running: it ended by itself during this step)"
            } else {
                ""
            };
            // Read the load before the error is wrapped: the note depends
            // on what kind of failure this is.
            let note = if came_to_rest(&error) {
                String::new()
            } else {
                busy_machine()
            };
            return Err(error.context(format!(
                "[{}] step {i}: {step:?}{ended}{note}",
                scenario.name
            )));
        }
        say_time(scenario.name, &format!("step {i}: {step:?}"), start);
    }
    Ok(())
}

/// A note for a failed step when the machine had more work than cores: a
/// wait that holds on an idle machine fails then, and the failure is not
/// the app's. Empty when the machine was not busy, or gives no load.
fn busy_machine() -> String {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    busy_note(load_average(), cores)
}

/// The note of [`busy_machine`] for this load on this many cores.
fn busy_note(load: Option<f64>, cores: usize) -> String {
    match load {
        Some(load) if load > cores as f64 => format!(
            " (the machine was busy: its load average is {load:.0} on {cores} cores, so a wait may have failed for lack of a core; run the scenario again alone)"
        ),
        _ => String::new(),
    }
}

/// How long a step that reads a place or a size waits between two readings.
const READING_INTERVAL: Duration = Duration::from_millis(40);

/// The readings that a step took of a place or a size, as far as the step
/// needs them: the newest reading, how many readings in a row gave it, and
/// when the first of those was taken. Times count from the start of the
/// step.
#[derive(Debug)]
struct Readings<T> {
    newest: Option<T>,
    same: usize,
    since: Duration,
}

/// What a step that reads a place or a size does after a reading.
#[derive(Debug, PartialEq)]
enum Verdict {
    /// The reading is right, and the reading before it was the same: the
    /// layout has come to rest at a right value.
    Pass,
    /// Read again after [`READING_INTERVAL`].
    Again,
    /// The time ran out. The message says why the step fails.
    Fail(Failure),
}

/// Why a step that reads a place or a size failed.
#[derive(Debug, PartialEq)]
enum Failure {
    /// The app gave the same wrong reading for the second half of the wait
    /// or longer. The app answered every one of those readings, so it had
    /// its turns on a core, and more time would not move the value. A busy
    /// machine did not make the wait too short.
    AtRest(String),
    /// The reading changed in the second half of the wait: the layout was
    /// still on its way when the time ran out.
    Moving(String),
}

/// The error of a step whose wrong reading had come to rest
/// ([`Failure::AtRest`]). `run_steps` adds no note about a busy machine to
/// it.
#[derive(Debug)]
struct CameToRest(String);

impl std::fmt::Display for CameToRest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CameToRest {}

/// Whether a step failed on a wrong reading that had come to rest.
fn came_to_rest(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<CameToRest>())
}

impl<T: PartialEq> Readings<T> {
    fn new() -> Self {
        Self {
            newest: None,
            same: 0,
            since: Duration::ZERO,
        }
    }

    /// Take in a reading made at `at`, and say what the step does next.
    /// `fault` is what is wrong with the reading (`None`: it is right), and
    /// `limit` is how long the step may wait.
    fn take(
        &mut self,
        reading: T,
        fault: Option<String>,
        at: Duration,
        limit: Duration,
    ) -> Verdict {
        if self.newest.as_ref() == Some(&reading) {
            self.same += 1;
        } else {
            self.newest = Some(reading);
            self.same = 1;
            self.since = at;
        }
        let at_rest = self.same >= 2;
        if fault.is_none() && at_rest {
            return Verdict::Pass;
        }
        if at <= limit {
            return Verdict::Again;
        }
        let held = at.saturating_sub(self.since).as_secs_f64();
        let waited = at.as_secs_f64();
        let readings = self.same;
        Verdict::Fail(match fault {
            Some(fault) if at_rest && self.since * 2 <= limit => Failure::AtRest(format!(
                "{fault}; the app gave this same reading {readings} times over the last {held:.1} s of a wait of {waited:.1} s, so the layout had come to rest there, and a longer wait would not change it"
            )),
            Some(fault) => Failure::Moving(format!(
                "{fault}; the reading last changed {held:.1} s before the wait of {waited:.1} s ran out, so the layout may still have been on its way"
            )),
            None => Failure::Moving(format!(
                "the reading was right, but no two readings in a row were the same in {waited:.1} s, so the layout never came to rest"
            )),
        })
    }
}

/// Read a place or a size until the layout has come to rest at a right
/// value: `fault` finds nothing wrong with the reading, and the reading
/// before it was the same. A window lays itself out a moment after the
/// change that asked for it, so one right reading can be of a layout that
/// is still on its way. A wrong reading is read again until the find
/// timeout runs out, because the app may act on a change only at its next
/// tick. `what` names the reading in the step times.
fn read_at_rest<T: PartialEq + Clone>(
    what: &str,
    mut read: impl FnMut() -> Result<T>,
    fault: impl Fn(&T) -> Option<String>,
) -> Result<T> {
    let start = Instant::now();
    let limit = find_timeout();
    let mut readings = Readings::new();
    let mut taken = 0usize;
    loop {
        let reading = read()?;
        taken += 1;
        let verdict = readings.take(reading.clone(), fault(&reading), start.elapsed(), limit);
        match verdict {
            Verdict::Pass => {
                if std::env::var_os("LOVELETTER_UI_TIMES").is_some() {
                    eprintln!(
                        "at rest: {what} after {taken} readings in {} ms",
                        start.elapsed().as_millis()
                    );
                }
                return Ok(reading);
            }
            Verdict::Again => std::thread::sleep(READING_INTERVAL),
            Verdict::Fail(Failure::AtRest(message)) => {
                return Err(anyhow::Error::new(CameToRest(message)));
            }
            Verdict::Fail(Failure::Moving(message)) => bail!("{message}"),
        }
    }
}

/// The load average of the last minute: how many programs wanted a core.
fn load_average() -> Option<f64> {
    let text = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/proc/loadavg").ok()?
    } else if cfg!(target_os = "macos") {
        let out = std::process::Command::new("sysctl")
            .args(["-n", "vm.loadavg"])
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        return None;
    };
    first_load(&text)
}

/// The first number of a load line: `0.52 0.61 …` on Linux, `{ 1.93 3.09
/// 12.27 }` on macOS.
fn first_load(text: &str) -> Option<f64> {
    text.split_whitespace().find_map(|word| word.parse().ok())
}

fn run_step(driver: &PlatformDriver, scenario: &Scenario, step: &Step) -> Result<()> {
    match step {
        Step::Press(id) => driver.press(&driver.find(id)?)?,
        Step::RightClick(id) => driver.right_click(&driver.find(id)?)?,
        Step::Drag(id, dx, dy) => driver.drag(&driver.find(id)?, *dx, *dy)?,
        Step::ExpectClipboard(want) => {
            let start = Instant::now();
            loop {
                match driver.clipboard() {
                    Ok(got) if got.as_str() == want.as_str() => break,
                    Ok(got) if start.elapsed() > find_timeout() => {
                        bail!("the clipboard is {got:?}, expected {want:?}")
                    }
                    Ok(_) => {}
                    Err(e) if start.elapsed() > find_timeout() => return Err(e.into()),
                    Err(_) => {}
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::Set(id, v) => driver.set_value(&driver.find(id)?, v)?,
        Step::ExpectValue(id, want) => {
            expect_value(
                driver,
                id,
                |got| got == want,
                || format!("expected {want:?}"),
            )?;
        }
        Step::ExpectValueOneOf(id, wants) => expect_value(
            driver,
            id,
            |got| wants.iter().any(|w| w == got),
            || format!("expected one of {wants:?}"),
        )?,
        Step::ExpectValueContains(id, want) => expect_value(
            driver,
            id,
            |got| got.contains(want.as_str()),
            || format!("expected it to contain {want:?}"),
        )?,
        Step::ExpectValueThat(id, ok, expected) => {
            expect_value(driver, id, ok, || format!("expected {expected}"))?;
        }
        Step::ExpectHeardValueOf(id, shown_by) => {
            let start = Instant::now();
            loop {
                let heard = driver.heard(&driver.find(id)?)?;
                let shown = driver.value(&driver.find(shown_by)?)?;
                if !shown.trim().is_empty() && heard.contains(shown.trim()) {
                    break;
                }
                if start.elapsed() > find_timeout() {
                    bail!(
                        "a screen reader should hear for `{id}` what `{shown_by}` shows ({shown:?}), and hears {heard:?}"
                    );
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::ExpectPresent(id) => {
            driver.find(id)?;
        }
        Step::ExpectInGrid(id) => {
            driver.find_in_grid(loveletter_ui_ids::GLYPH_LIST, id)?;
        }
        Step::ExpectGone(id) => {
            let start = Instant::now();
            while driver.present(id) != Presence::Absent {
                if start.elapsed() > find_timeout() {
                    bail!("`{id}` should be gone, but it is still there");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::ExpectEnabled(id, want) => {
            let start = Instant::now();
            while driver.enabled(&driver.find(id)?)? != *want {
                if start.elapsed() > find_timeout() {
                    let state = if *want { "enabled" } else { "disabled" };
                    bail!("`{id}` should be {state}");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::AwaitWork(id) => await_work(driver, id)?,
        Step::AwaitValue(id, want) => await_value(driver, id, want)?,
        Step::Key(chord) => driver.key(chord)?,
        Step::HoldKey(chord, presses) => driver.hold_key(chord, *presses)?,
        Step::OnlyOn(platform, inner) => {
            if *platform == Platform::current() {
                run_step(driver, scenario, inner)?;
            }
        }
        Step::Picture => {
            let picture = driver.screenshot()?;
            let first = *picture.get_pixel(picture.width() / 2, picture.height() / 2);
            if !picture.pixels().any(|pixel| *pixel != first) {
                bail!(
                    "the picture of the window is one colour ({}x{}): the window was not drawn, or the screen may not be read",
                    picture.width(),
                    picture.height()
                );
            }
            if let Some(dir) = std::env::var_os("LOVELETTER_PICTURE_DIR") {
                let dir = PathBuf::from(dir);
                std::fs::create_dir_all(&dir)
                    .with_context(|| format!("create {}", dir.display()))?;
                let file = dir.join(match Platform::current() {
                    Platform::MacOs => "macos.png",
                    Platform::Linux => "linux.png",
                    Platform::Windows => "windows.png",
                });
                picture
                    .save(&file)
                    .with_context(|| format!("write {}", file.display()))?;
                eprintln!("picture: {}", file.display());
            }
        }
        Step::Cli(args) => {
            let font = scenario
                .font
                .as_deref()
                .context("Step::Cli needs a scenario font")?;
            let before = newest_change(font);
            // What the app's last-change line reads before the command.
            let read_before = driver
                .find(loveletter_ui_ids::LAST_CHANGE_LABEL)
                .and_then(|e| driver.value(&e))
                .unwrap_or_default();
            cli_ok_beside_the_app(Some(font), args)?;
            // The app follows the font from its own watch tick, so it may
            // not have read the change yet. A step that presses a menu item
            // acts on the font as the app holds it, so wait until the app
            // shows the change that the CLI just made. A step that changed
            // nothing has no such change to wait for. Nor has a change of
            // the app's own, which a sheet wrote while the command ran: the
            // app holds it already. A read-only `font info` after Apply
            // failed `monospace` and `metrics` that way, on a quiet machine
            // too, whenever the app's write fell between the two looks at
            // the history.
            let after = newest_change(font);
            if after != before
                && let Some((_, summary, actor)) = after
                && actor != gui_actor()
            {
                let summary = summary.to_owned();
                let start = Instant::now();
                // The app shows a change of its own font in a tick or two.
                // A change that never shows fails the step: an app that
                // stopped following the font must not pass in silence.
                let own_change = loveletter_ui_ids::last_change_line(gui_actor(), "");
                let mut shown = String::new();
                let mut seen = false;
                while start.elapsed() < CLI_CHANGE_WAIT.max(find_timeout()) {
                    shown = driver
                        .find(loveletter_ui_ids::LAST_CHANGE_LABEL)
                        .and_then(|e| driver.value(&e))
                        .unwrap_or_default();
                    // The line names the change in the history's words, or
                    // in the app's own (`remove style Mono` reads "Removed
                    // the style Mono" there). Either way it moved from what
                    // it read before the command, and it is not empty. The
                    // app names its own changes on the line too, and such a
                    // line does not show that the app read the command's.
                    let own = shown.starts_with(&own_change);
                    if shown.contains(&summary)
                        || (!shown.is_empty() && shown != read_before && !own)
                    {
                        seen = true;
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                if !seen {
                    bail!(
                        "after `{}` the app did not show the change «{summary}» within {:.0} s; its last-change line reads «{shown}»",
                        args.join(" "),
                        start.elapsed().as_secs_f64()
                    );
                }
            }
        }
        Step::ExpectLastChangeFromHistory => {
            let font = scenario
                .font
                .as_deref()
                .context("Step::ExpectLastChangeFromHistory needs a scenario font")?;
            let start = Instant::now();
            loop {
                let history = cli_ok_beside_the_app(Some(font), &["history", "--limit", "1"])?;
                let newest = &history["entries"][0];
                let summary = newest["summary"].as_str().unwrap_or_default();
                let want = loveletter_ui_ids::last_change_line(
                    newest["actor"].as_str().unwrap_or_default(),
                    &if newest["applied"] == true {
                        summary.to_owned()
                    } else {
                        format!("undo {summary}")
                    },
                );
                let shown = driver
                    .find(loveletter_ui_ids::LAST_CHANGE_LABEL)
                    .and_then(|e| driver.value(&e))
                    .unwrap_or_default();
                if !summary.is_empty() && (shown == want || shown.starts_with(&format!("{want}; ")))
                {
                    break;
                }
                if start.elapsed() > find_timeout() {
                    bail!(
                        "the last-change line reads «{shown}», but the history's newest change reads «{want}»"
                    );
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::CliUndoLatest => {
            let font = scenario
                .font
                .as_deref()
                .context("Step::CliUndoLatest needs a scenario font")?;
            cli_undo_latest(font)?;
        }
        Step::ExpectValueFromCli(id, args, pointer) => {
            let font = scenario.font.as_deref();
            let start = Instant::now();
            loop {
                let reply = cli_ok_beside_the_app(font, args)?;
                let want = shown(reply.pointer(pointer));
                let got = driver.find(id).and_then(|e| driver.value(&e));
                if got.as_ref().is_ok_and(|got| *got == want) {
                    break;
                }
                if start.elapsed() > find_timeout() {
                    match got {
                        Ok(got) => {
                            bail!("`{id}` shows {got:?}, but {args:?} says {want:?} at {pointer}")
                        }
                        Err(e) => bail!(
                            "`{id}` could not be read ({e}); {args:?} says {want:?} at {pointer}"
                        ),
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::ExpectNotHeard(id) => {
            let heard = driver.heard(&driver.find(id)?)?;
            if heard.contains(id) {
                bail!("a screen reader hears the identifier `{id}`: {heard:?}");
            }
        }
        Step::ExpectHeard(id, words) => {
            let start = Instant::now();
            loop {
                let heard = driver.heard(&driver.find(id)?)?;
                if heard.contains(words.as_str()) {
                    break;
                }
                if start.elapsed() > find_timeout() {
                    bail!("a screen reader should hear {words:?} for `{id}`, and hears {heard:?}");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::Focus(id) => driver.focus(&driver.find(id)?)?,
        Step::SetFocused(value) => driver.set_focused(value)?,
        Step::Tree => print_tree(driver, true),
        Step::Select(within, name) => driver.select_named(&driver.find(within)?, name)?,
        Step::ExpectFocused(id) => {
            let start = Instant::now();
            loop {
                let focused = driver.focused()?;
                if focused.iter().any(|f| f == id) {
                    break;
                }
                if start.elapsed() > find_timeout() {
                    if focused.is_empty() {
                        bail!("no control has the focus, expected `{id}`");
                    }
                    bail!(
                        "the focus is in {}, expected `{id}`",
                        focused
                            .iter()
                            .map(|f| format!("`{f}`"))
                            .collect::<Vec<_>>()
                            .join(" in ")
                    );
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::ExpectTabWalk(surface, known) => expect_tab_walk(driver, surface, known)?,
        Step::AwaitFile(path) => {
            let start = Instant::now();
            while !std::fs::metadata(path).is_ok_and(|m| m.len() > 0) {
                if start.elapsed() > LANDING_CEILING {
                    bail!(
                        "{} was not written within {LANDING_CEILING:?}",
                        path.display()
                    );
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::ExpectProcessesGone(path) => expect_processes_gone(path)?,
        Step::Resize(window, width, height) => {
            driver.resize(&driver.find(window)?, *width, *height)?;
        }
        Step::ExpectLaidOut(window, ids) => expect_laid_out(driver, window, ids)?,
        Step::ExpectInView(window, id) => {
            read_at_rest(
                &format!("`{id}` in view"),
                || {
                    let window_element = driver.find(window)?;
                    let bounds = driver.frame(&window_element)?;
                    let shown = driver.frames(&window_element, &[id])?;
                    Ok((bounds, shown.first().map(|(_, frame)| *frame)))
                },
                |(bounds, shown)| match shown {
                    Some(frame) if bounds.holds(frame) => None,
                    Some(frame) => Some(format!(
                        "`{id}` ({frame}) is not inside the window ({bounds})"
                    )),
                    None => Some(format!(
                        "`{id}` has no place a person can see in `{window}`: hidden, or scrolled past the fold"
                    )),
                },
            )?;
        }
        Step::ExpectValueWithin(id, want, within) => {
            let start = Instant::now();
            loop {
                let got = driver.find(id).and_then(|e| driver.value(&e));
                if got.as_ref().is_ok_and(|got| got == want) {
                    break;
                }
                if start.elapsed() > *within {
                    bail!("`{id}` shows {got:?} after {within:?}, expected {want:?}");
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        Step::HoldFontFor(held) => {
            let root = scenario
                .font
                .as_deref()
                .and_then(Path::parent)
                .context("Step::HoldFontFor needs a scenario font")?
                .to_path_buf();
            let hold =
                loveletter_font::hold_against_edits(&root).context("the font is free to hold")?;
            let held = *held;
            std::thread::spawn(move || {
                std::thread::sleep(held);
                drop(hold);
            });
        }
        Step::ExpectWidthAtLeast(id, least) => {
            read_at_rest(
                &format!("the width of `{id}`"),
                || Ok(driver.frame(&driver.find(id)?)?.width),
                |width| {
                    (width < least)
                        .then(|| format!("`{id}` is {width:.0} wide, expected at least {least:.0}"))
                },
            )?;
        }
        Step::ExpectWidthAtMost(id, most) => {
            read_at_rest(
                &format!("the width of `{id}`"),
                || Ok(driver.frame(&driver.find(id)?)?.width),
                |width| {
                    (width > most)
                        .then(|| format!("`{id}` is {width:.0} wide, expected at most {most:.0}"))
                },
            )?;
        }
        Step::ExpectWidthKept(id, steps) => {
            let before = driver.frame(&driver.find(id)?)?.width;
            for (i, inner) in steps.iter().enumerate() {
                run_step(driver, scenario, inner).with_context(|| {
                    format!("step {} of those that keep the width: {inner:?}", i + 1)
                })?;
            }
            let start = Instant::now();
            loop {
                let width = driver.frame(&driver.find(id)?)?.width;
                if (width - before).abs() > 1.0 {
                    bail!(
                        "`{id}` is {width:.0} wide after the steps, and was {before:.0} before them"
                    );
                }
                if start.elapsed() > Duration::from_millis(500) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Step::ExpectPlace(window, id, place) => expect_place(driver, window, id, *place)?,
        Step::ExpectCli(args, pointer, want) => {
            let font = scenario.font.as_deref();
            let start = Instant::now();
            loop {
                let reply = cli_ok_beside_the_app(font, args)?;
                let got = reply.pointer(pointer).cloned().unwrap_or_default();
                if got == *want {
                    break;
                }
                if start.elapsed() > find_timeout() {
                    bail!("{args:?} says {got} at {pointer}, expected {want}");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Ok(())
}

/// Press `chord` and read where the focus comes to rest. `before` is where
/// it was. A focus moves a moment after its key, so the reading is taken
/// again until it differs from `before` and two readings in a row agree. A
/// reading that stays as it was for the whole wait is the answer too: the
/// press did not move the focus.
fn focus_after(driver: &PlatformDriver, chord: &str, before: &FocusPath) -> Result<FocusPath> {
    driver.key(chord)?;
    let start = Instant::now();
    // A run on a slow build sets a long find timeout, and a focus that has
    // not moved in three seconds will not move.
    let wait = (find_timeout() / 5).min(Duration::from_secs(3));
    let mut last: Option<FocusPath> = None;
    loop {
        let now = driver.focus_path()?;
        let moved = now != *before && !now.nodes.is_empty();
        if (moved && last.as_ref() == Some(&now)) || start.elapsed() > wait {
            return Ok(now);
        }
        last = Some(now);
        std::thread::sleep(READING_INTERVAL);
    }
}

/// The longest that a walk of one surface may take. A walk of eighty
/// presses each way takes under a minute; one that takes longer waits on
/// an app that reads its tree too slowly, and says so instead of holding a
/// run for an hour.
const WALK_AT_MOST: Duration = Duration::from_secs(180);

/// How often a walk forward is made again because the one before it met
/// other stops.
const RING_AT_REST_TRIES: usize = 3;

/// Walk `surface` with Tab until two walks in a row meet the same stops,
/// and then once with Shift+Tab, and print the stops of each walk that is
/// judged. Gives the two rings (one, when the focus did not come back), and
/// how often the ring changed between two walks forward.
///
/// A sheet that still fills when it opens (a list that work off the main
/// thread brings, a button that it enables) has other stops a moment
/// later, and a way back through them is not the way forward in reverse
/// though nothing is wrong with their order. So the surface is at rest
/// before it is judged, by the same rule as a place or a size: two readings
/// in a row are the same. The reading here is a walk forward.
fn walk_both_ways(
    driver: &PlatformDriver,
    surface: &str,
    rows_prove_it: bool,
    started: Instant,
) -> Result<(Vec<tab_walk::Ring>, usize, Option<tab_walk::Found>)> {
    let one_way = |backward: bool| -> Result<tab_walk::Ring> {
        let chord = if backward { "shift+tab" } else { "tab" };
        let first = driver.focus_path()?;
        let mut before = first.clone();
        tab_walk::walk_ring(surface, backward, rows_prove_it, first, || {
            if started.elapsed() > WALK_AT_MOST {
                bail!(
                    "the walk of `{surface}` took more than {} s: the app answers each reading of the focus too slowly for a walk",
                    WALK_AT_MOST.as_secs()
                );
            }
            let now = focus_after(driver, chord, &before)?;
            before.clone_from(&now);
            anyhow::Ok(now)
        })
    };
    let mut forward = one_way(false)?;
    let mut changes = 0;
    // The fault of a ring that still changed at the last try.
    let mut restless = None;
    // A ring that did not come back is judged as it is: it has no place to
    // begin a second walk from.
    while forward.closed && changes < RING_AT_REST_TRIES {
        let again = one_way(false)?;
        let same = tab_walk::same_stops(&again, &forward);
        let before = std::mem::replace(&mut forward, again);
        if same {
            restless = None;
            break;
        }
        changes += 1;
        restless = Some(tab_walk::not_at_rest(&before, &forward));
    }
    for line in tab_walk::lines(surface, false, &forward) {
        eprintln!("{line}");
    }
    let mut rings = vec![forward];
    // The walk back begins where the walk forward ended: on its first stop.
    if rings[0].closed {
        let back = one_way(true)?;
        for line in tab_walk::lines(surface, true, &back) {
            eprintln!("{line}");
        }
        rings.push(back);
    }
    Ok((rings, changes, restless))
}

fn expect_tab_walk(driver: &PlatformDriver, surface: &str, known: &[TabFault]) -> Result<()> {
    if !full_keyboard_access() {
        bail!(
            "Keyboard navigation is off on this Mac, so Tab stops only at text fields and lists, and a walk would name controls that the app does offer. Turn it on in System Settings, under Keyboard (`defaults write -g AppleKeyboardUIMode -int 2`), or run the scenario in the VM (`cargo xtask ui-macos`), where it is on"
        );
    }
    driver.find(surface)?;
    let started = Instant::now();
    // A surface that the scenario knows not to bring the focus back is
    // walked only as far as its rows prove that.
    let rows_prove_it = known
        .iter()
        .any(|fault| fault.kind == TabFaultKind::NoReturn);
    let (rings, changes, restless) = walk_both_ways(driver, surface, rows_prove_it, started)?;
    if changes > 0 {
        eprintln!(
            "tab walk: `{surface}`: the ring changed while it was walked, {changes} time{}; {}",
            if changes == 1 { "" } else { "s" },
            if restless.is_some() {
                "it never came to rest"
            } else {
                "the walk that is judged began once two walks in a row met the same stops"
            }
        );
    }
    let mut found: Vec<tab_walk::Found> = rings
        .iter()
        .flat_map(|ring| ring.faults.iter().cloned())
        .collect();
    if let Some(fault) = restless {
        eprintln!("tab walk:   fault: {} ({})", fault.fault, fault.seen);
        found.push(fault);
    }
    if let [forward, back] = rings.as_slice()
        && let Some(fault) = tab_walk::reverse_fault(forward, back)
    {
        eprintln!("tab walk:   fault: {} ({})", fault.fault, fault.seen);
        found.push(fault);
    }
    eprintln!(
        "tab walk: `{surface}` took {:.1} s",
        started.elapsed().as_secs_f64()
    );
    // A surface that closed by itself meanwhile (the progress of work that
    // ended) left the focus to the window behind it. That is no fault of
    // its controls, and the walk says nothing of them.
    if driver.present(surface) == Presence::Absent {
        bail!(
            "`{surface}` closed while the walk went through it, so the walk says nothing of it; keep it open for the walk"
        );
    }
    // Each fault as a row of a scenario's list of known faults, for the
    // person who must put one there.
    for fault in &found {
        eprintln!(
            "tab walk:   as a known fault: ({:?}, {surface:?}, TabFaultKind::{:?}, {}, {:?}),",
            Platform::current(),
            fault.fault.kind,
            fault.fault.backward,
            fault.fault.at
        );
    }
    match tab_walk::verdict(surface, &found, known) {
        None => Ok(()),
        Some(said) => bail!("{said}"),
    }
}

/// Wait until every process whose number `path` holds has ended.
fn expect_processes_gone(path: &Path) -> Result<()> {
    let start = Instant::now();
    loop {
        // Read the file each time: a process may add its number late. On
        // Windows another process may hold the file for a moment (a reader
        // that writes its number, a virus scanner that reads the new file),
        // and the read is tried again until the time runs out.
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(_) if start.elapsed() <= find_timeout() => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        let pids = text
            .split_whitespace()
            .map(|n| n.parse::<u32>())
            .collect::<std::result::Result<Vec<_>, _>>()
            .with_context(|| format!("{} holds {text:?}, not process numbers", path.display()))?;
        if pids.is_empty() {
            bail!("{} holds no process number", path.display());
        }
        // A process counts as gone only when the kernel says so. When it
        // gives no clear answer, the step asks again.
        let mut left = Vec::new();
        for &pid in &pids {
            match process_runs(pid) {
                Some(false) => {}
                Some(true) => left.push(pid.to_string()),
                None => left.push(format!("{pid} (the system did not say whether it runs)")),
            }
        }
        if left.is_empty() {
            return Ok(());
        }
        if start.elapsed() > find_timeout() {
            bail!(
                "{} of the processes in {} still run: {}",
                left.len(),
                path.display(),
                left.join(", ")
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether the process runs, as the kernel reports it, or `None` when the
/// kernel gave no clear answer. A signal 0 (`kill(pid, 0)`) says whether a
/// process has the number. It starts no program, so it answers under any
/// load, where `ps` could fail to start and look like an empty list. A
/// process that ended and waits for its parent to reap it (a zombie) keeps
/// its number but runs no more. So a second question tells a zombie apart.
#[cfg(unix)]
fn process_runs(pid: u32) -> Option<bool> {
    use rustix::io::Errno;
    let pid = rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)?;
    match rustix::process::test_kill_process(pid) {
        Err(Errno::SRCH) => Some(false),
        // A process of another user refuses the signal, but it exists.
        Ok(()) | Err(Errno::PERM) => not_a_zombie(pid),
        Err(_) => None,
    }
}

/// Whether the process that has this number is not a zombie. Linux shows a
/// zombie's state as `Z` in `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn not_a_zombie(pid: rustix::process::Pid) -> Option<bool> {
    let stat = match std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero())) {
        Ok(stat) => stat,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    // The state follows the program's name, which is in brackets and may
    // hold spaces and brackets of its own.
    let state = stat.rsplit_once(')')?.1.split_whitespace().next()?;
    Some(!matches!(state, "Z" | "X"))
}

/// Whether the process that has this number is not a zombie. macOS answers
/// `getpgid` for a running process only.
#[cfg(all(unix, not(target_os = "linux")))]
fn not_a_zombie(pid: rustix::process::Pid) -> Option<bool> {
    match rustix::process::getpgid(Some(pid)) {
        Ok(_) => Some(true),
        Err(rustix::io::Errno::SRCH) => Some(false),
        Err(_) => None,
    }
}

/// Whether the process runs, as `tasklist` reports it, or `None` when
/// `tasklist` gave no answer. Windows has no zombies: a process that ended
/// leaves the list.
#[cfg(windows)]
fn process_runs(pid: u32) -> Option<bool> {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\"")))
}

/// What is wrong with the placement of the controls whose frames are
/// `frames` in a window whose frame is `bounds`: a control past the window's
/// edge, or two controls over each other. `None` when nothing is wrong.
fn layout_faults(bounds: &Frame, frames: &[(String, Frame)]) -> Option<String> {
    let mut faults = Vec::new();
    for (i, (id, frame)) in frames.iter().enumerate() {
        if !bounds.holds(frame) {
            faults.push(format!("`{id}` ({frame}) runs past the window ({bounds})"));
        }
        for (other, other_frame) in &frames[i + 1..] {
            if frame.overlaps(other_frame) {
                faults.push(format!(
                    "`{id}` ({frame}) overlaps `{other}` ({other_frame})"
                ));
            }
        }
    }
    if faults.is_empty() {
        return None;
    }
    let shown: Vec<String> = frames.iter().map(|(id, f)| format!("{id}: {f}")).collect();
    Some(format!(
        "{}; the window is {bounds} and holds {}",
        faults.join("; "),
        shown.join(", ")
    ))
}

fn expect_laid_out(driver: &PlatformDriver, window: &str, ids: &[&str]) -> Result<()> {
    let (bounds, frames) = read_at_rest(
        &format!("the layout of `{window}`"),
        || {
            let window = driver.find(window)?;
            Ok((driver.frame(&window)?, driver.frames(&window, ids)?))
        },
        |(bounds, frames)| layout_faults(bounds, frames),
    )?;
    // When step times are requested, also print where every control was
    // placed.
    if std::env::var_os("LOVELETTER_UI_TIMES").is_some() {
        eprintln!("layout: window {bounds}");
        for (id, frame) in frames {
            eprintln!("layout: {id} {frame}");
        }
    }
    Ok(())
}

fn expect_place(driver: &PlatformDriver, window: &str, id: &str, place: Place) -> Result<()> {
    read_at_rest(
        &format!("the place of `{id}`"),
        || {
            let window_element = driver.find(window)?;
            let bounds = driver.frame(&window_element)?;
            let mut wanted = vec![id];
            if let Place::StripAbove(below) = place {
                wanted.push(below);
            }
            Ok((bounds, driver.frames(&window_element, &wanted)?))
        },
        |(bounds, shown)| {
            let fault = match shown.iter().find(|(shown, _)| shown == id) {
                None => Some(format!(
                    "`{id}` has no place that a person can see in `{window}`"
                )),
                Some((_, frame)) => place.fault(id, frame, bounds, shown),
            };
            fault.map(|fault| format!("{fault}; the window is {bounds}"))
        },
    )?;
    Ok(())
}

/// The longest time that any long work may take, as a backstop. The step
/// waits for the work to end, not for this time.
const WORK_CEILING: Duration = Duration::from_secs(600);

/// How long a step gives long work to show its progress before it counts
/// the work as one that ended at once. The Windows app queues a write behind
/// the writes that wait, so its progress can show a moment after the press;
/// a step that looked once found nothing, and the check after it waited for
/// a result that was still coming (auto_kern, 2026-11-17, measured run).
const WORK_SHOWS: Duration = Duration::from_secs(3);

fn await_work(driver: &PlatformDriver, id: &str) -> Result<()> {
    let start = Instant::now();
    let mut answered = Instant::now();
    let mut seen = false;
    // What the last probe saw. A wait that never ends is then read from the
    // log: the last line says what the probe went on seeing.
    let mut last: Option<Presence> = None;
    loop {
        let now = driver.present(id);
        if last != Some(now) {
            eprintln!(
                "await work {id}: {now:?} after {} ms",
                start.elapsed().as_millis()
            );
            last = Some(now);
        }
        // Check for the element one probe at a time. The work is over when
        // its progress line is gone from an app that still responds. A probe
        // that gets no answer for the find timeout means that the app froze
        // while the work was showing.
        match now {
            Presence::Found => {
                answered = Instant::now();
                seen = true;
            }
            Presence::Absent if seen || start.elapsed() > WORK_SHOWS => return Ok(()),
            Presence::Absent => answered = Instant::now(),
            Presence::Unanswered => {}
        }
        if answered.elapsed() > find_timeout() {
            bail!("the app stopped answering while `{id}` showed its work");
        }
        if start.elapsed() > WORK_CEILING {
            bail!("`{id}` still showed work after {WORK_CEILING:?}");
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// How long the app's background work may take to set a value: the score
/// of a large font, in an instrumented build.
const LANDING_CEILING: Duration = Duration::from_secs(180);

fn await_value(driver: &PlatformDriver, id: &str, want: &str) -> Result<()> {
    let start = Instant::now();
    let mut answered = Instant::now();
    let mut shown = None;
    loop {
        if let Ok(got) = driver.find(id).and_then(|e| driver.value(&e)) {
            answered = Instant::now();
            if got == want {
                return Ok(());
            }
            shown = Some(got);
        }
        if answered.elapsed() > find_timeout() {
            bail!("the app stopped answering while `{id}` was awaited");
        }
        if start.elapsed() > LANDING_CEILING {
            bail!("`{id}` is {shown:?} after {LANDING_CEILING:?}, expected {want:?}");
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A CLI reply's value the way a sheet shows it: a string as it is, a whole
/// number without a fraction, nothing as the empty string.
/// The newest change in the font's history: its id and its summary, `None`
/// when the font has no history yet.
fn newest_change(font: &Path) -> Option<(u64, String, String)> {
    let history = cli_ok_beside_the_app(Some(font), &["history", "--limit", "1"]).ok()?;
    let entry = history["entries"].as_array()?.last()?;
    Some((
        entry["id"].as_u64().unwrap_or(0),
        entry["summary"].as_str().unwrap_or_default().to_owned(),
        entry["actor"].as_str().unwrap_or_default().to_owned(),
    ))
}

fn shown(value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => match n.as_f64() {
            Some(v) if v.fract() == 0.0 => format!("{}", v as i64),
            Some(v) => format!("{v}"),
            None => n.to_string(),
        },
        // A point `[x, y]` reads as the canvas writes one: `x,y`.
        Some(serde_json::Value::Array(items)) if items.iter().all(|i| i.is_number()) => items
            .iter()
            .map(|i| shown(Some(i)))
            .collect::<Vec<_>>()
            .join(","),
        Some(other) => other.to_string(),
    }
}

/// The UI updates asynchronously, so an expectation waits for the value to
/// become right, up to the same timeout used to find elements.
fn expect_value(
    driver: &PlatformDriver,
    id: &str,
    ok: impl Fn(&str) -> bool,
    describe: impl Fn() -> String,
) -> Result<()> {
    // The element may be rebuilt while the driver reads it (a refreshed
    // dialog, a redrawn list). So the driver retries a failed read, as it
    // retries a wrong value.
    let start = Instant::now();
    loop {
        let got = driver.find(id).and_then(|e| driver.value(&e));
        match &got {
            Ok(value) if ok(value) => return Ok(()),
            _ if start.elapsed() > find_timeout() => {
                return match got {
                    Ok(value) => bail!("`{id}` is {value:?}, {}", describe()),
                    Err(e) => Err(e.into()),
                };
            }
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

// Why not the CLI or the UI: the rule decides when a scenario's own step
// passes or fails, so a scenario cannot check it. A failure of each kind
// needs an app whose layout is wrong, or never comes to rest, and the real
// apps have neither. The rule takes the time of a reading as a value, so
// these tests wait for nothing.
#[cfg(test)]
mod reading_tests {
    use std::time::Duration;

    use super::{CameToRest, Failure, Readings, Verdict, busy_note, came_to_rest};

    const LIMIT: Duration = Duration::from_secs(10);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// The fault of a width that should be at least 160.
    fn narrow(width: f64) -> Option<String> {
        (width < 160.0).then(|| format!("`pane` is {width:.0} wide, expected at least 160"))
    }

    /// Feed the widths, each with the time it was read at, and return the
    /// verdicts.
    fn verdicts(read: &[(f64, u64)]) -> Vec<Verdict> {
        let mut readings = Readings::new();
        read.iter()
            .map(|&(width, at)| readings.take(width, narrow(width), ms(at), LIMIT))
            .collect()
    }

    #[test]
    fn a_right_value_passes_at_the_second_equal_reading() {
        assert_eq!(
            verdicts(&[(160.0, 0), (160.0, 40)]),
            [Verdict::Again, Verdict::Pass]
        );
    }

    #[test]
    fn a_right_value_that_still_moves_is_read_until_it_rests() {
        // The pane is wide enough from the second reading on, and grows
        // until the fourth.
        assert_eq!(
            verdicts(&[(120.0, 0), (170.0, 40), (200.0, 80), (200.0, 120)]),
            [
                Verdict::Again,
                Verdict::Again,
                Verdict::Again,
                Verdict::Pass
            ]
        );
    }

    #[test]
    fn a_wrong_value_is_read_again_until_the_layout_moves_it() {
        // The app acts at its next tick: the width is wrong and the same
        // for half a second, and the step goes on reading.
        let mut read: Vec<(f64, u64)> = (0..13).map(|i| (120.0, i * 40)).collect();
        read.extend([(160.0, 520), (160.0, 560)]);
        let all = verdicts(&read);
        assert!(all[..14].iter().all(|v| *v == Verdict::Again));
        assert_eq!(all[14], Verdict::Pass);
    }

    #[test]
    fn a_wrong_value_at_rest_fails_at_the_limit_and_says_that_it_rested() {
        let all = verdicts(&[(120.0, 0), (120.0, 5_000), (120.0, 10_040)]);
        assert_eq!(all[..2], [Verdict::Again, Verdict::Again]);
        assert_eq!(
            all[2],
            Verdict::Fail(Failure::AtRest(
                "`pane` is 120 wide, expected at least 160; the app gave this same reading 3 times over the last 10.0 s of a wait of 10.0 s, so the layout had come to rest there, and a longer wait would not change it".into()
            ))
        );
    }

    #[test]
    fn a_wrong_value_that_moved_late_fails_as_one_still_on_its_way() {
        // The width changed 2 s before the limit: more time might help.
        let all = verdicts(&[(100.0, 0), (120.0, 8_000), (120.0, 10_040)]);
        assert_eq!(
            all[2],
            Verdict::Fail(Failure::Moving(
                "`pane` is 120 wide, expected at least 160; the reading last changed 2.0 s before the wait of 10.0 s ran out, so the layout may still have been on its way".into()
            ))
        );
        // A value that changes at every reading is on its way too.
        let all = verdicts(&[(100.0, 0), (110.0, 5_000), (120.0, 10_040)]);
        assert!(matches!(all[2], Verdict::Fail(Failure::Moving(_))));
    }

    #[test]
    fn a_right_value_that_never_rests_fails_at_the_limit() {
        let all = verdicts(&[(160.0, 0), (170.0, 5_000), (180.0, 10_040)]);
        assert_eq!(
            all[2],
            Verdict::Fail(Failure::Moving(
                "the reading was right, but no two readings in a row were the same in 10.0 s, so the layout never came to rest".into()
            ))
        );
    }

    #[test]
    fn the_busy_note_is_for_a_wait_and_not_for_a_value_at_rest() {
        let note = busy_note(Some(14.2), 5);
        assert_eq!(
            note,
            " (the machine was busy: its load average is 14 on 5 cores, so a wait may have failed for lack of a core; run the scenario again alone)"
        );
        assert_eq!(busy_note(Some(3.0), 5), "");
        assert_eq!(busy_note(None, 5), "");
        // `run_steps` asks this of the failure before it adds the note.
        let rested = anyhow::Error::new(CameToRest("`pane` is 120 wide".into()))
            .context("the step's own words");
        assert!(came_to_rest(&rested));
        let ran_out = anyhow::anyhow!("`pane` should be gone, but it is still there");
        assert!(!came_to_rest(&ran_out));
    }
}

// Why not the CLI or the UI: the note is for a scenario that failed on a
// busy machine, which no scenario can make happen, and the two systems
// write their load in two forms that one machine never shows together.
#[cfg(test)]
mod load_tests {
    use super::first_load;

    #[test]
    fn the_load_is_read_from_the_line_of_either_system() {
        assert_eq!(first_load("0.52 0.61 0.70 2/1234 5678\n"), Some(0.52));
        assert_eq!(first_load("{ 138.91 133.24 107.99 }\n"), Some(138.91));
        assert_eq!(first_load(""), None);
    }
}
