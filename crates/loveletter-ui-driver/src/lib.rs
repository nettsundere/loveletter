//! Blackbox driver for the loveletter native UIs.
//!
//! A `Driver` launches the real app binary and reaches it only through the
//! platform accessibility API, exactly as a screen reader would. Nothing here
//! links against the app or its crates; identifiers come from
//! `loveletter-ui-ids`, which is the only shared contract.

use std::path::Path;
use std::process::ExitStatus;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::LinuxDriver as PlatformDriver;
#[cfg(target_os = "macos")]
pub use macos::MacDriver as PlatformDriver;
// `self::`, because the `windows` crate has the same name as this module.
#[cfg(windows)]
pub use self::windows::WindowsDriver as PlatformDriver;

/// How long `find` polls before giving up. UI trees appear asynchronously.
pub const FIND_TIMEOUT: Duration = Duration::from_secs(10);
/// How long to wait for an element or a value: `FIND_TIMEOUT`, unless
/// `LOVELETTER_UI_TIMEOUT_SECS` sets another value. Coverage runs drive an
/// instrumented app, which is slower at everything.
pub fn find_timeout() -> Duration {
    std::env::var("LOVELETTER_UI_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(FIND_TIMEOUT)
}
/// How long `quit` waits for a graceful exit (coverage profiles are written on exit).
pub const QUIT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum DriveError {
    #[error("accessibility access is not granted to this process: {0}")]
    NotTrusted(String),
    #[error("could not launch {0}: {1}")]
    Launch(String, std::io::Error),
    #[error("app did not expose an accessibility tree within {0:?}")]
    NoTree(Duration),
    #[error("element `{0}` not found within {1:?}")]
    NotFound(String, Duration),
    #[error("element `{id}` has no `{what}`")]
    NoAttribute { id: String, what: String },
    #[error("action failed on `{0}`: {1}")]
    Action(String, String),
    #[error("app did not exit within {0:?} after Quit")]
    NoExit(Duration),
    #[error("screenshot failed: {0}")]
    Screenshot(String),
    #[error("unsupported key chord `{0}`")]
    Key(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, DriveError>;

/// The answer of a single presence probe: one check of whether `id` is in the
/// tree of the app right now, without waiting or walking the tree more than
/// once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// The element is there now.
    Found,
    /// The app answered and the element is not in its tree.
    Absent,
    /// The probe got no answer at all (a frozen or busy app).
    Unanswered,
}

/// A handle to one accessible element, resolved by its shared identifier.
#[derive(Debug, Clone)]
pub struct Element {
    pub id: String,
    #[cfg(target_os = "macos")]
    pub(crate) raw: macos::RawElement,
    #[cfg(target_os = "linux")]
    pub(crate) raw: linux::RawElement,
    #[cfg(windows)]
    pub(crate) raw: self::windows::RawElement,
}

/// Where an element sits on screen and how big it is, as the accessibility API
/// of the platform reports it: in points on macOS, in pixels from the origin
/// of the window on Linux, and in the screen's own pixels on Windows. `y`
/// grows downwards on all three.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// The part of `self` inside `other`, if any.
    pub fn within(&self, other: &Frame) -> Option<Frame> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        (right > x && bottom > y).then_some(Frame {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    /// Whether the two frames overlap by more than half a point in either
    /// direction. Controls that only touch do not overlap.
    pub fn overlaps(&self, other: &Frame) -> bool {
        self.within(other)
            .is_some_and(|both| both.width > 0.5 && both.height > 0.5)
    }

    /// Whether `other` lies wholly inside `self`, give or take half a point.
    pub fn holds(&self, other: &Frame) -> bool {
        other.x >= self.x - 0.5
            && other.y >= self.y - 0.5
            && other.x + other.width <= self.x + self.width + 0.5
            && other.y + other.height <= self.y + self.height + 0.5
    }
}

impl std::fmt::Display for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "x {:.0}..{:.0}, y {:.0}..{:.0}",
            self.x,
            self.x + self.width,
            self.y,
            self.y + self.height
        )
    }
}

/// One node of the accessibility tree, as [`Driver::tree`] lists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TreeNode {
    /// The role, in the platform's own word.
    pub role: String,
    /// The identifier that tests find the element by; empty when it has none.
    pub id: String,
    /// What a screen reader reads for the element besides its value, as
    /// [`Driver::heard`] gives it, on one line.
    pub name: String,
    /// The value that the element shows. Linux gives the attributes of the
    /// node here, since a value there costs a question to each node.
    pub value: String,
}

/// One element on the way from the keyboard focus up to its window, as a
/// screen reader meets it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FocusNode {
    /// The identifier that tests find the element by; empty when it has none.
    pub id: String,
    /// The role, in the platform's own word (`AXButton`, `Button`, `button`).
    pub role: String,
    /// What a screen reader reads for the element besides its value, as
    /// [`Driver::heard`] gives it, on one line; empty when it reads nothing.
    pub name: String,
}

/// Where the keyboard focus is: the focused element and every element above
/// it, the nearest first, and the frame of the focused element.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FocusPath {
    /// Empty when nothing in the app has the focus.
    pub nodes: Vec<FocusNode>,
    pub frame: Option<Frame>,
}

/// The driver contract, independent of the platform. One scenario runs on every implementation.
pub trait Driver: Sized {
    /// Start the app binary with `font` as its argument. The child inherits the
    /// environment of the driver, so coverage profiles land in the same place.
    fn launch(bin: &Path, font: Option<&Path>, env: &[(&str, &str)]) -> Result<Self>;
    /// Find an element by its shared identifier, polling up to `find_timeout()`.
    fn find(&self, id: &str) -> Result<Element>;
    /// One probe, without blocking, of whether `id` is in the tree right now.
    /// Returns [`Presence::Found`] when it is, [`Presence::Absent`] when the
    /// app answers and it is not, and [`Presence::Unanswered`] when the app
    /// cannot be reached. It never waits for the find timeout. It walks the
    /// whole tree at most once, and only when an earlier find did not memoize
    /// the element. So a poll can call it every round without the walk.
    fn present(&self, id: &str) -> Presence;
    /// Find a cell of the grid with identifier `grid` by the cell's own
    /// identifier, wherever the grid is scrolled to. On a platform whose grid
    /// gives accessibility only the cells on screen, the driver scrolls
    /// through it until the cell shows or the end is reached, as a person
    /// would.
    fn find_in_grid(&self, grid: &str, id: &str) -> Result<Element>;
    /// Perform the primary action of the element (press a button, choose a menu item).
    fn press(&self, e: &Element) -> Result<()>;
    /// Press the element at its middle with the mouse, drag it `dx` points
    /// to the right and `dy` points down (as frames count), and let go, as a
    /// person drags a point on a canvas. The window under the pointer takes
    /// the drag; the app is not brought to the front.
    fn drag(&self, e: &Element, dx: f64, dy: f64) -> Result<()>;
    /// Open the context menu of the element, as a right-click does. On macOS
    /// this is `AXShowMenu` (walking up to the ancestor that has the menu); on
    /// Linux it is a right-click at the centre of the element. On Windows it
    /// is UI Automation's `ShowContextMenu`, walking up as on macOS.
    fn right_click(&self, e: &Element) -> Result<()>;
    /// Read the platform clipboard as text: what a copy just put there.
    fn clipboard(&self) -> Result<String>;
    /// Set the value of an editable element.
    fn set_value(&self, e: &Element, value: &str) -> Result<()>;
    /// Read the value of an element (label text, field contents).
    fn value(&self, e: &Element) -> Result<String>;
    /// What a screen reader reads for the element besides its value: its
    /// name, its description and its help, one to a line. VoiceOver reads
    /// `AXTitle`, `AXDescription`, `AXHelp` and the text of the label that
    /// the element names as its title (`AXTitleUIElement`), Orca reads the
    /// AT-SPI name and description, and Narrator reads the UI Automation
    /// `Name`, `FullDescription` and `HelpText`. The identifier that a test
    /// finds the element by is never among them. Each driver reads these in
    /// one function, which the tree and the focus path use as well.
    fn heard(&self, e: &Element) -> Result<String>;
    /// Whether the element accepts input. A disabled button is how error
    /// prevention looks from outside, so scenarios assert it.
    fn enabled(&self, e: &Element) -> Result<bool>;
    /// Where the element sits and how big it is.
    fn frame(&self, e: &Element) -> Result<Frame>;
    /// Where each of the `ids` that a person can see in `window` sits, in the
    /// same coordinates as the window's own [`Driver::frame`]. Hidden elements
    /// are left out, and an element in a scroll view counts only as far as
    /// the scroll view shows it. This takes one walk of the tree of the window.
    fn frames(&self, window: &Element, ids: &[&str]) -> Result<Vec<(String, Frame)>>;
    /// Ask the window for this size, as a person who drags its corner does.
    /// The window keeps to the smallest size that its controls allow.
    fn resize(&self, window: &Element, width: f64, height: f64) -> Result<()>;
    /// Give the element the keyboard, as a click into a text field does. The
    /// keys sent next are typed into it.
    fn focus(&self, e: &Element) -> Result<()>;
    /// Where the keyboard focus is, as a screen reader follows it: the
    /// identifiers of the focused element and of every element above it
    /// that carries one, the nearest first. The focus is on a control when
    /// the control is among them, since the part that holds the focus (the
    /// editor inside a text field) may carry an identifier of the toolkit's
    /// own. Empty when nothing in the app has the focus. macOS reports the
    /// application's `AXFocusedUIElement`, Linux the node whose AT-SPI
    /// state holds FOCUSED, and Windows the focused element of UI Automation.
    fn focused(&self) -> Result<Vec<String>>;
    /// Where the keyboard focus is, with what a walk with Tab needs of each
    /// element on the way up: its identifier, its role and what a screen
    /// reader reads for it. [`Driver::focused`] gives the identifiers alone.
    fn focus_path(&self) -> Result<FocusPath>;
    /// Set the text of the field that has the keyboard, for a field that
    /// carries no identifier (the path field of a system file dialog). The
    /// driver waits until a field that takes text has the keyboard, up to
    /// `find_timeout()`, because a dialog moves the focus after the key that
    /// asked for the field.
    fn set_focused(&self, value: &str) -> Result<()>;
    /// Select the item of a list or a table that a person reads as `name`,
    /// inside the container `within`: a file in the list of a system file
    /// dialog, whose rows carry no identifier. The item is selected as one
    /// click selects it, and it is not opened. The driver waits until the
    /// item shows, up to `find_timeout()`, because a dialog fills its list
    /// after it appears. macOS sets the row's `AXSelected`, Linux uses the
    /// AT-SPI Selection of the list or clicks the item, and Windows uses UI
    /// Automation's SelectionItem pattern. The Open panel of macOS takes a
    /// selection only while it shows its files as a list: the items of its
    /// column view answer the set and stay as they were.
    fn select_named(&self, within: &Element, name: &str) -> Result<()>;
    /// Send a key chord such as `cmd+q` or `ctrl+z` to the app.
    fn key(&self, chord: &str) -> Result<()>;
    /// Hold a key chord down for `presses` presses (the first, then the
    /// repeats that a held key sends), and let it go once: what a person's
    /// held arrow key sends.
    fn hold_key(&self, chord: &str, presses: u32) -> Result<()>;
    /// Capture the main window as an RGBA image.
    fn screenshot(&self) -> Result<image::RgbaImage>;
    /// Quit through the app's own Quit action and wait for a graceful exit.
    fn quit(self) -> Result<ExitStatus>;
    /// The process id of the app under test.
    fn pid(&self) -> u32;
    /// Every node of the accessibility tree of the app, breadth first. This
    /// is what a driver can see, for debugging a scenario that cannot find
    /// its element. A node's name is read as [`Driver::heard`] reads it, so
    /// a control that a screen reader names never prints as one without a
    /// name.
    fn tree(&self) -> Result<Vec<TreeNode>>;
}

/// Parse `cmd+shift+z` into modifiers and a key name. All drivers use this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl Chord {
    pub fn parse(chord: &str) -> Result<Self> {
        let mut c = Chord {
            cmd: false,
            ctrl: false,
            alt: false,
            shift: false,
            key: String::new(),
        };
        let parts: Vec<&str> = chord.split('+').map(str::trim).collect();
        let (last, mods) = parts
            .split_last()
            .ok_or_else(|| DriveError::Key(chord.to_owned()))?;
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "cmd" | "command" | "meta" | "super" => c.cmd = true,
                "ctrl" | "control" => c.ctrl = true,
                "alt" | "option" => c.alt = true,
                "shift" => c.shift = true,
                _ => return Err(DriveError::Key(chord.to_owned())),
            }
        }
        if last.is_empty() {
            return Err(DriveError::Key(chord.to_owned()));
        }
        c.key = last.to_ascii_lowercase();
        Ok(c)
    }
}

/// Rewrite `primary+<key>` to the convention of the platform before parsing.
pub fn normalize_chord(chord: &str) -> String {
    let primary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    chord.replace("primary", primary)
}

/// The part of `frame` that `clip` lets show (all of it with no clip), or
/// `None` when no part of it shows. All drivers use this.
pub(crate) fn clipped(frame: Frame, clip: Option<Frame>) -> Option<Frame> {
    match clip {
        Some(clip) => frame.within(&clip),
        None => (frame.width > 0.0 && frame.height > 0.0).then_some(frame),
    }
}

/// What an error calls the field that `set_focused` writes to, which has no
/// identifier of its own.
pub(crate) const FOCUSED_FIELD: &str = "the field that has the keyboard";

/// How long the field of `set_focused` must keep its text.
const TEXT_STAYS: Duration = Duration::from_secs(1);

/// Set the text of the field that `field` finds, and see that the text
/// stays. A dialog that is still loading a folder empties its path field
/// when the folder arrives. A person who sees the field empty types the
/// path again, and so does the driver, until the find timeout runs out. All
/// drivers use this for `Driver::set_focused`.
pub(crate) fn set_until_it_stays<D: Driver>(
    driver: &D,
    field: impl Fn() -> Option<Element>,
    value: &str,
) -> Result<()> {
    let start = std::time::Instant::now();
    loop {
        let e = poll(find_timeout(), &field)
            .ok_or_else(|| DriveError::NotFound(FOCUSED_FIELD.into(), find_timeout()))?;
        driver.set_value(&e, value)?;
        let set = std::time::Instant::now();
        let mut stays = true;
        while stays && set.elapsed() < TEXT_STAYS {
            std::thread::sleep(Duration::from_millis(100));
            stays = driver.value(&e).is_ok_and(|shown| shown == value);
        }
        if stays {
            return Ok(());
        }
        if start.elapsed() > find_timeout() {
            return Err(DriveError::Action(
                FOCUSED_FIELD.into(),
                format!("the field does not keep the text {value:?}"),
            ));
        }
    }
}

/// Poll `f` until it returns `Some` or `timeout` elapses.
pub(crate) fn poll<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let start = std::time::Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Wait for a child to exit without killing it, so that coverage profiles are written.
pub(crate) fn wait_graceful(
    child: &mut std::process::Child,
    timeout: Duration,
) -> Result<ExitStatus> {
    poll(timeout, || child.try_wait().ok().flatten()).ok_or_else(|| {
        // Only after the deadline does the driver kill the child, and it still reports the failure.
        let _ = child.kill();
        let _ = child.wait();
        DriveError::NoExit(timeout)
    })
}
