//! macOS driver over the Accessibility API (`AXUIElement`).
//!
//! The test process must be trusted under System Settings > Privacy &
//! Security > Accessibility. Locally that means the terminal app; on hosted
//! CI runners the runner user is pre-trusted.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::ptr::NonNull;
use std::time::Duration;

use objc2_application_services::{
    AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
    kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDate, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint,
    CGSize,
};
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGEventType, CGMouseButton};

use crate::{
    Chord, DriveError, Driver, Element, FOCUSED_FIELD, FocusNode, FocusPath, Frame, Presence,
    QUIT_TIMEOUT, Result, TreeNode, find_timeout, poll,
};

/// An owned reference to an AX element. It is safe to hold an `AXUIElement`
/// on any thread.
#[derive(Debug, Clone)]
pub struct RawElement(CFRetained<AXUIElement>);

// SAFETY: AXUIElementRef is a CoreFoundation object usable from any thread.
unsafe impl Send for RawElement {}
unsafe impl Sync for RawElement {}

#[derive(Debug)]
pub struct MacDriver {
    child: Child,
    app: CFRetained<AXUIElement>,
    /// Every identifier that the tree held at the last walk, reused until an
    /// action changes the tree. The next find then drops and rebuilds it.
    cache: std::cell::RefCell<Option<HashMap<String, CFRetained<AXUIElement>>>>,
    /// Whether `LOVELETTER_UI_TIMES` asks for the walk totals at quit.
    times: bool,
    walk_ns: std::cell::Cell<u128>,
    walk_runs: std::cell::Cell<u64>,
}

unsafe extern "C" {
    /// The window server's number of the window that an AX element is.
    /// Apple does not publish this function, but it is the only way from an
    /// accessibility element to the number that `screencapture -l` takes,
    /// and it has kept this form since Mac OS X 10.5.
    fn _AXUIElementGetWindow(element: &AXUIElement, number: *mut u32) -> AXError;
}

/// The window server's number of a window element, if the system gives one.
fn window_number(window: &AXUIElement) -> Option<u32> {
    let mut number = 0u32;
    // SAFETY: `window` is a live AX element and `number` is a valid place
    // for one u32 for the duration of the call.
    let err = unsafe { _AXUIElementGetWindow(window, &raw mut number) };
    (err == AXError::Success && number != 0).then_some(number)
}

fn cf(s: &str) -> CFRetained<CFString> {
    CFString::from_str(s)
}

fn attribute(el: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut out: *const CFType = std::ptr::null();
    // SAFETY: `out` is a valid pointer for the duration of the call.
    let err = unsafe { el.copy_attribute_value(&cf(name), NonNull::from(&mut out)) };
    if err != AXError::Success || out.is_null() {
        return None;
    }
    // SAFETY: the Copy rule hands us a +1 reference that we now own.
    Some(unsafe { CFRetained::from_raw(NonNull::new(out.cast_mut())?) })
}

fn string_attribute(el: &AXUIElement, name: &str) -> Option<String> {
    attribute(el, name)?
        .downcast::<CFString>()
        .ok()
        .map(|s| s.to_string())
}

fn children(el: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    elements_of(el, "AXChildren")
}

fn elements_of(el: &AXUIElement, attribute_name: &str) -> Vec<CFRetained<AXUIElement>> {
    let Some(arr) = attribute(el, attribute_name).and_then(|v| v.downcast::<CFArray>().ok()) else {
        return Vec::new();
    };
    // SAFETY: these attributes always hold AXUIElement values; each is still downcast.
    let typed: &CFArray<CFType> = unsafe { arr.cast_unchecked::<CFType>() };
    typed
        .iter()
        .filter_map(|item| item.downcast::<AXUIElement>().ok())
        .collect()
}

/// A breadth-first search of the whole tree, menus included. The windows
/// come from the application's `AXWindows`, because they are not always among
/// its children. Each window's sheets are queued before its content, so the
/// search finds a dialog over a full grid without walking every cell first.
fn find_by_identifier(root: &AXUIElement, id: &str) -> Option<CFRetained<AXUIElement>> {
    let mut queue: Vec<CFRetained<AXUIElement>> = Vec::new();
    for window in elements_of(root, "AXWindows") {
        queue.extend(elements_of(&window, "AXSheets"));
        queue.push(window);
    }
    queue.extend(children(root));
    let mut seen = 0usize;
    while seen < queue.len() {
        let el = queue[seen].clone();
        seen += 1;
        if string_attribute(&el, "AXIdentifier").as_deref() == Some(id) {
            return Some(el);
        }
        queue.extend(children(&el));
        if queue.len() > 20_000 {
            break;
        }
    }
    None
}

/// The first descendant of `root` that carries `id`, breadth first (the
/// search skips `root` itself).
fn find_by_identifier_under(root: &AXUIElement, id: &str) -> Option<CFRetained<AXUIElement>> {
    let mut queue: Vec<CFRetained<AXUIElement>> = children(root);
    let mut seen = 0usize;
    while seen < queue.len() {
        let el = queue[seen].clone();
        seen += 1;
        if string_attribute(&el, "AXIdentifier").as_deref() == Some(id) {
            return Some(el);
        }
        queue.extend(children(&el));
        if queue.len() > 20_000 {
            break;
        }
    }
    None
}

/// What a screen reader reads for the element besides its value: its title,
/// its description (where AppKit keeps an accessibility label), its help,
/// and the text of the label that the element names as its title. Empty
/// texts are left out.
fn said(el: &AXUIElement) -> Vec<String> {
    let label = element_attribute(el, "AXTitleUIElement").and_then(|label| {
        string_attribute(&label, "AXValue").or_else(|| string_attribute(&label, "AXTitle"))
    });
    let mut texts: Vec<String> = Vec::new();
    for text in ["AXTitle", "AXDescription", "AXHelp"]
        .into_iter()
        .filter_map(|name| string_attribute(el, name))
        .chain(label)
    {
        // A window gives its title a second time through its title element.
        if !text.trim().is_empty() && !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts
}

/// The first descendant of `window` whose `AXFocused` is true, breadth
/// first: the control that holds the window's focus.
fn focused_under(window: &AXUIElement) -> Option<CFRetained<AXUIElement>> {
    let mut queue: Vec<CFRetained<AXUIElement>> = children(window);
    let mut seen = 0usize;
    while seen < queue.len() {
        let el = queue[seen].clone();
        seen += 1;
        let focused = attribute(&el, "AXFocused")
            .and_then(|v| v.downcast::<CFBoolean>().ok())
            .is_some_and(|b| b.as_bool());
        if focused {
            return Some(el);
        }
        queue.extend(children(&el));
        if queue.len() > 20_000 {
            break;
        }
    }
    None
}

/// The attributes that hold what a person reads for an item of a list: its
/// text, its title, its description, and the name of the file that a row of
/// a file list stands for.
const READ_AS: [&str; 4] = ["AXValue", "AXTitle", "AXDescription", "AXFilename"];

/// The first descendant of `root` that a person reads as `name`, breadth
/// first.
fn find_by_name_under(root: &AXUIElement, name: &str) -> Option<CFRetained<AXUIElement>> {
    let mut queue: Vec<CFRetained<AXUIElement>> = children(root);
    let mut seen = 0usize;
    while seen < queue.len() {
        let el = queue[seen].clone();
        seen += 1;
        if READ_AS
            .iter()
            .any(|attr| string_attribute(&el, attr).as_deref() == Some(name))
        {
            return Some(el);
        }
        queue.extend(children(&el));
        if queue.len() > 20_000 {
            break;
        }
    }
    None
}

/// How long an element may take to say that it holds the selection.
const SELECTION_SHOWS: Duration = Duration::from_secs(1);

/// Whether `el`'s parent still lists it among its children. An element
/// whose parent is the application (a window) counts as listed: the
/// application does not always list its windows among its children.
fn listed_by_parent(el: &AXUIElement) -> bool {
    let Some(parent) = element_attribute(el, "AXParent") else {
        return true;
    };
    if string_attribute(&parent, "AXRole").as_deref() == Some("AXApplication") {
        return true;
    }
    children(&parent).iter().any(|child| **child == *el)
}

fn bool_attribute(el: &AXUIElement, name: &str) -> Option<bool> {
    attribute(el, name)?
        .downcast::<CFBoolean>()
        .ok()
        .map(|b| b.as_bool())
}

fn element_attribute(el: &AXUIElement, name: &str) -> Option<CFRetained<AXUIElement>> {
    attribute(el, name)?.downcast::<AXUIElement>().ok()
}

fn number_attribute(el: &AXUIElement, name: &str) -> Option<f64> {
    attribute(el, name)?.downcast::<CFNumber>().ok()?.as_f64()
}

/// Set a number attribute (a scroll bar's value: 0 at the top, 1 at the
/// bottom), and return whether the app accepted it.
fn set_number(el: &AXUIElement, name: &str, value: f64) -> bool {
    let v = CFNumber::new_f64(value);
    // SAFETY: attribute and value are valid CF objects for the call.
    unsafe { el.set_attribute_value(&cf(name), &v) == AXError::Success }
}

/// The scroll area that `el` sits in, if one is within a few levels above it.
fn scroll_area_of(el: &AXUIElement) -> Option<CFRetained<AXUIElement>> {
    let mut current = element_attribute(el, "AXParent")?;
    for _ in 0..4 {
        if string_attribute(&current, "AXRole").as_deref() == Some("AXScrollArea") {
            return Some(current);
        }
        current = element_attribute(&current, "AXParent")?;
    }
    None
}

/// Page through the grid's scroll area from its top, and look for a
/// descendant of `grid` that carries `id` after each page. A collection view
/// gives accessibility only the cells on screen, so the driver finds a cell
/// below the fold by scrolling to it, as a person would. The driver sets the
/// scroll bar to each position, or steps it where it cannot be set.
fn page_through(grid: &AXUIElement, id: &str) -> Option<CFRetained<AXUIElement>> {
    let area = scroll_area_of(grid)?;
    let bar = element_attribute(&area, "AXVerticalScrollBar")?;
    // Scroll less than a page at a time, so that no row slips between two
    // looks. The grid's own frame covers all of it; the frame of the area
    // covers what shows. Where the frames give no size (a grid that fits, or
    // one not laid out yet), the pages are small and the driver looks a few
    // more times.
    let page = match (ax_frame(&area), ax_frame(grid)) {
        (Some(shown), Some(whole)) if whole.height > shown.height => {
            (shown.height / whole.height * 0.9).clamp(0.02, 0.5)
        }
        _ => 0.1,
    };
    let settable = set_number(&bar, "AXValue", 0.0);
    let mut at = 0.0;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        if let Some(cell) = find_by_identifier_under(grid, id) {
            return Some(cell);
        }
        if at >= 1.0 {
            return None;
        }
        if settable {
            at = (at + page).min(1.0);
            if !set_number(&bar, "AXValue", at) {
                return None;
            }
        } else {
            let before = number_attribute(&bar, "AXValue")?;
            // SAFETY: AXIncrement is a standard action on a scroll bar;
            // failure is reported, not UB.
            if unsafe { bar.perform_action(&cf("AXIncrement")) } != AXError::Success {
                return None;
            }
            at = number_attribute(&bar, "AXValue")?;
            if at <= before {
                return None;
            }
        }
    }
}

/// The first descendant with the given role and title: a menu item under
/// an open popup, for instance.
/// Whether an item whose accessible title is `shown` carries the title
/// `title` on its first line. A menu item with a subtitle (the CLI's name
/// under a command in More Commands…) may report both lines as its title;
/// a person chooses it by the first.
fn titled_first(shown: &str, title: &str) -> bool {
    shown
        .strip_prefix(title)
        .is_some_and(|rest| rest.starts_with('\n') || rest.starts_with(", "))
}

/// The item of `role` under `root` titled `title`: one titled exactly, else
/// one whose first line is the title.
fn find_by_title(root: &AXUIElement, title: &str, role: &str) -> Option<CFRetained<AXUIElement>> {
    let mut queue: Vec<CFRetained<AXUIElement>> = children(root);
    let mut seen = 0usize;
    let mut first_line = None;
    while seen < queue.len() {
        let el = queue[seen].clone();
        seen += 1;
        if string_attribute(&el, "AXRole").as_deref() == Some(role)
            && let Some(shown) = string_attribute(&el, "AXTitle")
        {
            if shown == title {
                return Some(el);
            }
            if first_line.is_none() && titled_first(&shown, title) {
                first_line = Some(el.clone());
            }
        }
        queue.extend(children(&el));
        if queue.len() > 2_000 {
            break;
        }
    }
    first_line
}

fn ax_point_size(el: &AXUIElement) -> Option<(CGPoint, CGSize)> {
    let pos = attribute(el, "AXPosition")?.downcast::<AXValue>().ok()?;
    let size = attribute(el, "AXSize")?.downcast::<AXValue>().ok()?;
    let mut p = CGPoint { x: 0.0, y: 0.0 };
    let mut s = CGSize {
        width: 0.0,
        height: 0.0,
    };
    // SAFETY: the pointers match the requested value types.
    let ok = unsafe {
        pos.value(AXValueType::CGPoint, NonNull::from(&mut p).cast())
            && size.value(AXValueType::CGSize, NonNull::from(&mut s).cast())
    };
    ok.then_some((p, s))
}

fn ax_frame(el: &AXUIElement) -> Option<Frame> {
    let (p, s) = ax_point_size(el)?;
    Some(Frame {
        x: p.x,
        y: p.y,
        width: s.width,
        height: s.height,
    })
}

fn key_code(key: &str) -> Option<u16> {
    // Virtual key codes for a US layout (Carbon kVK_* values).
    Some(match key {
        "a" => 0,
        "s" => 1,
        "d" => 2,
        "f" => 3,
        "h" => 4,
        "g" => 5,
        "z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        "b" => 11,
        "q" => 12,
        "w" => 13,
        "e" => 14,
        "r" => 15,
        "y" => 16,
        "t" => 17,
        "1" => 18,
        "2" => 19,
        "3" => 20,
        "4" => 21,
        "6" => 22,
        "5" => 23,
        "=" => 24,
        "9" => 25,
        "7" => 26,
        "-" => 27,
        "8" => 28,
        "0" => 29,
        "o" => 31,
        "u" => 32,
        "i" => 34,
        "p" => 35,
        "return" | "enter" => 36,
        "l" => 37,
        "j" => 38,
        "k" => 40,
        "n" => 45,
        "m" => 46,
        "tab" => 48,
        "space" => 49,
        "delete" | "backspace" => 51,
        "escape" | "esc" => 53,
        "[" => 33,
        "]" => 30,
        "page_up" | "pageup" => 116,
        "page_down" | "pagedown" => 121,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        _ => return None,
    })
}

impl MacDriver {
    /// The element that has the keyboard focus, if the app names one.
    fn focused_element(&self) -> Option<CFRetained<AXUIElement>> {
        // An app that is not in front, as the app under test never is, may
        // name no focused element of its own. Each control still says
        // whether it holds its window's focus, and a sheet holds the
        // keyboard of the window that it covers, so the sheets come first.
        element_attribute(&self.app, "AXFocusedUIElement").or_else(|| {
            let mut windows = Vec::new();
            for window in elements_of(&self.app, "AXWindows") {
                windows.extend(elements_of(&window, "AXSheets"));
                windows.push(window);
            }
            windows.iter().find_map(|w| focused_under(w))
        })
    }

    fn app_is_ready(app: &AXUIElement) -> bool {
        attribute(app, "AXWindows")
            .and_then(|v| v.downcast::<CFArray>().ok())
            .is_some_and(|w| !w.is_empty())
    }

    /// Drop the identifier snapshot: the next `find` walks the tree again.
    fn invalidate(&self) {
        *self.cache.borrow_mut() = None;
    }

    /// Count one tree walk for the totals printed at quit.
    fn note_walk(&self, started: std::time::Instant) {
        if self.times {
            self.walk_ns
                .set(self.walk_ns.get() + started.elapsed().as_nanos());
            self.walk_runs.set(self.walk_runs.get() + 1);
        }
    }
}

impl Driver for MacDriver {
    fn launch(bin: &Path, font: Option<&Path>, env: &[(&str, &str)]) -> Result<Self> {
        // SAFETY: plain query with no arguments.
        if !unsafe { AXIsProcessTrusted() } {
            // Ask macOS to show the grant dialog once, so that the host app
            // appears in the Accessibility list and the user only has to switch
            // it on.
            // SAFETY: the static key is provided by HIServices; the dictionary
            // outlives the call.
            unsafe {
                let key: &CFString = kAXTrustedCheckOptionPrompt;
                let options = CFDictionary::from_slices(&[key], &[CFBoolean::new(true)]);
                AXIsProcessTrustedWithOptions(Some(options.as_opaque()));
            }
            return Err(DriveError::NotTrusted(
                "switch on the app that runs these tests (your terminal or editor) under \
                 System Settings > Privacy & Security > Accessibility, then rerun"
                    .into(),
            ));
        }
        let mut cmd = Command::new(bin);
        if let Some(f) = font {
            cmd.arg(f);
        }
        cmd.env("LOVELETTER_UI_TEST", "1");
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null());
        let child = cmd
            .spawn()
            .map_err(|e| DriveError::Launch(bin.display().to_string(), e))?;
        let pid = child.id() as i32;
        // SAFETY: pid refers to the process we just spawned.
        let app = unsafe { AXUIElement::new_application(pid) };
        let mut driver = MacDriver {
            child,
            app,
            cache: std::cell::RefCell::new(None),
            times: std::env::var_os("LOVELETTER_UI_TIMES").is_some(),
            walk_ns: std::cell::Cell::new(0),
            walk_runs: std::cell::Cell::new(0),
        };
        if poll(find_timeout(), || {
            Self::app_is_ready(&driver.app).then_some(())
        })
        .is_none()
        {
            // The app showed no accessibility tree. End it here: a launch
            // that gives up must not leave the app running, or it holds the
            // run's output open and the run never ends.
            let _ = driver.child.kill();
            let _ = driver.child.wait();
            return Err(DriveError::NoTree(find_timeout()));
        }
        Ok(driver)
    }

    fn find(&self, id: &str) -> Result<Element> {
        let raw = poll(find_timeout(), || {
            let mut cache = self.cache.borrow_mut();
            let map = cache.get_or_insert_with(HashMap::new);
            if let Some(el) = map.get(id).cloned() {
                // A cached element that no longer responds was closed or
                // rebuilt: drop it and walk the tree again.
                if string_attribute(&el, "AXRole").is_some() {
                    return Some(el);
                }
                map.remove(id);
            }
            let started = std::time::Instant::now();
            let found = find_by_identifier(&self.app, id);
            self.note_walk(started);
            if let Some(el) = &found {
                map.insert(id.to_owned(), el.clone());
            }
            found
        })
        .ok_or_else(|| DriveError::NotFound(id.to_owned(), find_timeout()))?;
        Ok(Element {
            id: id.to_owned(),
            raw: RawElement(raw),
        })
    }

    fn present(&self, id: &str) -> Presence {
        let mut cache = self.cache.borrow_mut();
        let map = cache.get_or_insert_with(HashMap::new);
        if let Some(el) = map.get(id).cloned() {
            // One read on the memoized node shows that it is still there,
            // and its parent still lists it: a hidden view keeps answering
            // its own attributes, but leaves its parent's children, as it
            // leaves what a person sees (item 189).
            if string_attribute(&el, "AXRole").is_some() && listed_by_parent(&el) {
                return Presence::Found;
            }
            // The node no longer responds: it was closed, or the app has gone.
            // One read on the app tells which. If the element was closed, the
            // app may have made it again under the same identifier (a sheet
            // presented afresh). So one walk looks for it before the driver
            // reports it absent.
            map.remove(id);
            if attribute(&self.app, "AXRole").is_none() {
                return Presence::Unanswered;
            }
        }
        // Uncached: one walk to learn whether the element is in the tree.
        let started = std::time::Instant::now();
        let found = find_by_identifier(&self.app, id);
        self.note_walk(started);
        if let Some(el) = found {
            map.insert(id.to_owned(), el);
            return Presence::Found;
        }
        if attribute(&self.app, "AXRole").is_some() {
            Presence::Absent
        } else {
            Presence::Unanswered
        }
    }

    fn find_in_grid(&self, grid: &str, id: &str) -> Result<Element> {
        // The grid gives AX only the cells on screen, and scrolling pages
        // through it. The snapshot would then return cells that are gone and
        // miss cells not yet scrolled to, so find_in_grid walks the tree fresh.
        self.invalidate();
        let raw = poll(find_timeout(), || {
            let grid = find_by_identifier(&self.app, grid)?;
            find_by_identifier_under(&grid, id).or_else(|| page_through(&grid, id))
        })
        .ok_or_else(|| DriveError::NotFound(id.to_owned(), find_timeout()))?;
        Ok(Element {
            id: id.to_owned(),
            raw: RawElement(raw),
        })
    }

    fn tree(&self) -> Result<Vec<TreeNode>> {
        let mut out = Vec::new();
        let mut queue: Vec<CFRetained<AXUIElement>> = Vec::new();
        for window in elements_of(&self.app, "AXWindows") {
            queue.extend(elements_of(&window, "AXSheets"));
            queue.push(window);
        }
        // The windows and their sheets are walked from the list above. The
        // application names its windows among its children as well, and a
        // window names its sheets, so each is taken once: a failure's tree
        // used to print every window twice.
        let first = queue.clone();
        let new_here = |el: &CFRetained<AXUIElement>| !first.iter().any(|f| **f == **el);
        queue.extend(children(&self.app).into_iter().filter(new_here));
        let mut seen = 0usize;
        while seen < queue.len() {
            let el = queue[seen].clone();
            seen += 1;
            out.push(TreeNode {
                role: string_attribute(&el, "AXRole").unwrap_or_default(),
                id: string_attribute(&el, "AXIdentifier").unwrap_or_default(),
                name: said(&el).join("; "),
                value: string_attribute(&el, "AXValue").unwrap_or_default(),
            });
            queue.extend(children(&el).into_iter().filter(new_here));
            if queue.len() > 20_000 {
                break;
            }
        }
        Ok(out)
    }

    fn press(&self, e: &Element) -> Result<()> {
        // SAFETY: AXPress is a standard action; failure is reported, not UB.
        let err = unsafe { e.raw.0.perform_action(&cf("AXPress")) };
        // AX returns "Cannot complete" when the app took the press but did not
        // respond in time. This happens with a button whose action works for
        // a second or two and closes its own sheet. The press was made; the
        // steps after it check whether it did what it should.
        let pressed = if err == AXError::Success || err == AXError::CannotComplete {
            Ok(())
        } else {
            Err(DriveError::Action(
                e.id.clone(),
                format!("AXPress returned {}", err.0),
            ))
        };
        self.invalidate();
        pressed
    }

    fn right_click(&self, e: &Element) -> Result<()> {
        // The menu belongs to the cell as a whole, an ancestor of the label
        // that the scenario found. Walk up until an element opens its menu,
        // the way a right-click on the label reaches the cell's menu through
        // the responder chain.
        let mut current = e.raw.0.clone();
        for _ in 0..6 {
            // SAFETY: AXShowMenu is a standard action; an element with no
            // menu refuses it, which is the signal to climb further.
            let err = unsafe { current.perform_action(&cf("AXShowMenu")) };
            if err == AXError::Success || err == AXError::CannotComplete {
                self.invalidate();
                return Ok(());
            }
            let Some(parent) = element_attribute(&current, "AXParent") else {
                break;
            };
            current = parent;
        }
        self.invalidate();
        Err(DriveError::Action(
            e.id.clone(),
            "no ancestor of the cell opens a menu".into(),
        ))
    }

    fn clipboard(&self) -> Result<String> {
        let out = Command::new("pbpaste")
            .output()
            .map_err(|e| DriveError::Other(format!("pbpaste: {e}")))?;
        if !out.status.success() {
            return Err(DriveError::Other(format!("pbpaste exited {}", out.status)));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        // pbpaste ends the text with a newline; the clipboard has none.
        Ok(text.strip_suffix('\n').unwrap_or(&text).to_owned())
    }

    fn set_value(&self, e: &Element, value: &str) -> Result<()> {
        // A popup button does not accept a value: open it and press the item
        // that carries the wanted title, the way a person chooses from it.
        if string_attribute(&e.raw.0, "AXRole").as_deref() == Some("AXPopUpButton") {
            self.press(e)?;
            let item = poll(find_timeout(), || {
                find_by_title(&e.raw.0, value, "AXMenuItem")
            })
            .ok_or_else(|| DriveError::Action(e.id.clone(), format!("no item titled {value:?}")))?;
            // SAFETY: AXPress is a standard action on a menu item.
            let err = unsafe { item.perform_action(&cf("AXPress")) };
            // The popup shows the new title at once, but AppKit sends its
            // action only after the menu has blinked and closed. A person
            // waits for that, and so does the driver; otherwise the next step
            // would run before the app has received the choice.
            let _ = poll(find_timeout(), || {
                children(&e.raw.0)
                    .iter()
                    .all(|c| string_attribute(c, "AXRole").as_deref() != Some("AXMenu"))
                    .then_some(())
            });
            return if err == AXError::Success {
                Ok(())
            } else {
                Err(DriveError::Action(
                    e.id.clone(),
                    format!("AXPress on item returned {}", err.0),
                ))
            };
        }
        // A slider's value is a number, not a string.
        let slider = string_attribute(&e.raw.0, "AXRole").as_deref() == Some("AXSlider");
        let number = if slider {
            Some(value.trim().parse::<f64>().map_err(|_| {
                DriveError::Action(e.id.clone(), format!("{value:?} is not a number"))
            })?)
        } else {
            None
        };
        // A date field takes a date, not a text. The value names a day as
        // `2026-11-14`, and the field gets the noon of that day on this
        // machine's clock.
        let date = if string_attribute(&e.raw.0, "AXRole").as_deref() == Some("AXDateTimeArea") {
            Some(noon_of(value).ok_or_else(|| {
                DriveError::Action(
                    e.id.clone(),
                    format!("{value:?} is not a day such as 2026-11-14"),
                )
            })?)
        } else {
            None
        };
        let set_once = || {
            if let Some(date) = &date {
                // SAFETY: attribute and value are valid CF objects for the call.
                unsafe { e.raw.0.set_attribute_value(&cf("AXValue"), date) }
            } else if let Some(n) = number {
                let v = CFNumber::new_f64(n);
                // SAFETY: attribute and value are valid CF objects for the call.
                unsafe { e.raw.0.set_attribute_value(&cf("AXValue"), &v) }
            } else {
                let v = cf(value);
                // SAFETY: attribute and value are valid CF objects for the call.
                unsafe { e.raw.0.set_attribute_value(&cf("AXValue"), &v) }
            }
        };
        // A set right after the app starts can come back "Cannot complete"
        // (-25204): the app has not begun to answer accessibility yet. That
        // is a wait, not a failure, so the set is tried again until the app
        // answers or the find timeout runs out.
        let mut err = set_once();
        poll(find_timeout(), || {
            if err == AXError::CannotComplete {
                err = set_once();
            }
            (err != AXError::CannotComplete).then_some(())
        });
        let set = if err == AXError::Success {
            Ok(())
        } else {
            Err(DriveError::Action(
                e.id.clone(),
                format!("set AXValue returned {}", err.0),
            ))
        };
        self.invalidate();
        set
    }

    fn value(&self, e: &Element) -> Result<String> {
        string_attribute(&e.raw.0, "AXValue")
            .or_else(|| string_attribute(&e.raw.0, "AXTitle"))
            .ok_or_else(|| DriveError::NoAttribute {
                id: e.id.clone(),
                what: "AXValue".into(),
            })
    }

    fn heard(&self, e: &Element) -> Result<String> {
        Ok(said(&e.raw.0).join("\n"))
    }

    fn enabled(&self, e: &Element) -> Result<bool> {
        attribute(&e.raw.0, "AXEnabled")
            .and_then(|v| v.downcast::<CFBoolean>().ok())
            .map(|b| b.as_bool())
            .ok_or_else(|| DriveError::NoAttribute {
                id: e.id.clone(),
                what: "AXEnabled".into(),
            })
    }

    fn select_named(&self, within: &Element, name: &str) -> Result<()> {
        self.invalidate();
        // The name is on a text inside the row, and the row is what a table
        // selects. So the driver climbs from the text until an element takes
        // the selection and then says that it holds it. A list that is being
        // filled, or changed for another view, may give an item that goes
        // the next moment. So the driver looks for the item again until the
        // selection holds or the find timeout runs out.
        let mut refusals = Vec::new();
        let mut found = false;
        let selected = poll(find_timeout(), || {
            let mut current = find_by_name_under(&within.raw.0, name)?;
            found = true;
            refusals.clear();
            for _ in 0..6 {
                if *current == *within.raw.0 {
                    break;
                }
                // SAFETY: attribute and value are valid CF objects for the call.
                let err =
                    unsafe { current.set_attribute_value(&cf("AXSelected"), CFBoolean::new(true)) };
                if err == AXError::Success
                    && poll(SELECTION_SHOWS, || {
                        bool_attribute(&current, "AXSelected")
                            .unwrap_or(false)
                            .then_some(())
                    })
                    .is_some()
                {
                    return Some(());
                }
                refusals.push(format!(
                    "{} {}",
                    string_attribute(&current, "AXRole").unwrap_or_default(),
                    err.0
                ));
                current = element_attribute(&current, "AXParent")?;
            }
            None
        });
        self.invalidate();
        match selected {
            Some(()) => Ok(()),
            None if !found => Err(DriveError::NotFound(
                format!("the item {name:?}"),
                find_timeout(),
            )),
            // The Open panel takes a selection only in its list view: the
            // items of its column view answer the set and stay as they were.
            None => Err(DriveError::Action(
                name.to_owned(),
                format!(
                    "neither the item nor a row around it holds the selection after AXSelected was set ({})",
                    refusals.join(", ")
                ),
            )),
        }
    }

    fn focus(&self, e: &Element) -> Result<()> {
        // SAFETY: attribute and value are valid CF objects for the call.
        let err = unsafe {
            e.raw
                .0
                .set_attribute_value(&cf("AXFocused"), CFBoolean::new(true))
        };
        let focused = if err == AXError::Success {
            Ok(())
        } else {
            Err(DriveError::Action(
                e.id.clone(),
                format!("set AXFocused returned {}", err.0),
            ))
        };
        self.invalidate();
        focused
    }

    fn focused(&self) -> Result<Vec<String>> {
        let focused = self.focused_element();
        let mut ids = Vec::new();
        let mut current = focused;
        for _ in 0..40 {
            let Some(el) = current else {
                break;
            };
            if let Some(id) = string_attribute(&el, "AXIdentifier")
                && !id.is_empty()
            {
                ids.push(id);
            }
            current = element_attribute(&el, "AXParent");
        }
        Ok(ids)
    }

    fn focus_path(&self) -> Result<FocusPath> {
        let focused = self.focused_element();
        // Say when the application named no focused element and the answer
        // is the first element that says it holds its window's focus: a
        // reader of a walk can then tell the two roads apart.
        if focused.is_some() && element_attribute(&self.app, "AXFocusedUIElement").is_none() {
            eprintln!(
                "focus: the application names no focused element; the element read is the first whose AXFocused is true"
            );
        }
        let frame = focused.as_deref().and_then(ax_frame);
        let mut nodes = Vec::new();
        let mut current = focused;
        for _ in 0..40 {
            let Some(el) = current else {
                break;
            };
            // The application is above every window, and is no element of
            // any of them.
            let role = string_attribute(&el, "AXRole").unwrap_or_default();
            if role == "AXApplication" {
                break;
            }
            nodes.push(FocusNode {
                id: string_attribute(&el, "AXIdentifier").unwrap_or_default(),
                role,
                name: said(&el).join("; "),
            });
            current = element_attribute(&el, "AXParent");
        }
        Ok(FocusPath { nodes, frame })
    }

    fn set_focused(&self, value: &str) -> Result<()> {
        let field = || {
            let el = self.focused_element()?;
            matches!(
                string_attribute(&el, "AXRole").as_deref(),
                Some("AXTextField" | "AXTextArea" | "AXComboBox")
            )
            .then(|| Element {
                id: FOCUSED_FIELD.into(),
                raw: RawElement(el),
            })
        };
        crate::set_until_it_stays(self, field, value)
    }

    fn frame(&self, e: &Element) -> Result<Frame> {
        ax_frame(&e.raw.0).ok_or_else(|| DriveError::NoAttribute {
            id: e.id.clone(),
            what: "AXPosition/AXSize".into(),
        })
    }

    fn frames(&self, window: &Element, ids: &[&str]) -> Result<Vec<(String, Frame)>> {
        // AppKit leaves a hidden view out of the tree. Each node carries the
        // part of it that its scroll views show. A grid scrolled past the
        // status line is therefore measured only where it can be seen.
        // Nothing else clips, so the driver reports a control past the
        // window's edge where it is.
        let mut out = Vec::new();
        let mut queue: Vec<(CFRetained<AXUIElement>, Option<Frame>)> = children(&window.raw.0)
            .into_iter()
            .map(|c| (c, None))
            .collect();
        let mut seen = 0usize;
        while seen < queue.len() {
            let (el, clip) = queue[seen].clone();
            seen += 1;
            let frame = ax_frame(&el);
            if let Some(id) = string_attribute(&el, "AXIdentifier")
                && ids.contains(&id.as_str())
            {
                if let Some(visible) = frame.and_then(|f| crate::clipped(f, clip)) {
                    out.push((id, visible));
                }
                continue;
            }
            let clip = match (string_attribute(&el, "AXRole").as_deref(), frame) {
                (Some("AXScrollArea"), Some(f)) => match crate::clipped(f, clip) {
                    Some(c) => Some(c),
                    None => continue,
                },
                _ => clip,
            };
            queue.extend(children(&el).into_iter().map(|c| (c, clip)));
            if queue.len() > 20_000 {
                break;
            }
        }
        Ok(out)
    }

    fn resize(&self, window: &Element, width: f64, height: f64) -> Result<()> {
        let mut size = CGSize { width, height };
        // SAFETY: the pointer is to a CGSize, the type named, and outlives the call.
        let value = unsafe { AXValue::new(AXValueType::CGSize, NonNull::from(&mut size).cast()) }
            .ok_or_else(|| {
            DriveError::Action(window.id.clone(), "no AXValue for the size".into())
        })?;
        // SAFETY: attribute and value are valid CF objects for the call.
        let err = unsafe { window.raw.0.set_attribute_value(&cf("AXSize"), &value) };
        let resized = if err == AXError::Success {
            Ok(())
        } else {
            Err(DriveError::Action(
                window.id.clone(),
                format!("set AXSize returned {}", err.0),
            ))
        };
        self.invalidate();
        resized
    }

    fn drag(&self, e: &Element, dx: f64, dy: f64) -> Result<()> {
        let frame = self.frame(e)?;
        let from = CGPoint {
            x: frame.x + frame.width / 2.0,
            y: frame.y + frame.height / 2.0,
        };
        let pid = self.child.id() as i32;
        // The driver posts the mouse to the process, as it posts keys, so
        // the app is never brought to the front. The app accepts the stamped
        // events and hands them to the view under the pointer.
        let post = |kind: CGEventType, at: CGPoint| -> Result<()> {
            let ev = CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left)
                .ok_or_else(|| DriveError::Action(e.id.clone(), "no mouse event".into()))?;
            CGEvent::set_integer_value_field(
                Some(&ev),
                CGEventField::EventSourceUserData,
                loveletter_ui_ids::DRIVER_KEY_STAMP,
            );
            CGEvent::post_to_pid(pid, Some(&ev));
            std::thread::sleep(std::time::Duration::from_millis(30));
            Ok(())
        };
        post(CGEventType::LeftMouseDown, from)?;
        // A few steps on the way, as a hand moves, so that the app draws
        // the drag before the release.
        const STEPS: u32 = 8;
        for i in 1..=STEPS {
            let t = f64::from(i) / f64::from(STEPS);
            post(
                CGEventType::LeftMouseDragged,
                CGPoint {
                    x: from.x + dx * t,
                    y: from.y + dy * t,
                },
            )?;
        }
        post(
            CGEventType::LeftMouseUp,
            CGPoint {
                x: from.x + dx,
                y: from.y + dy,
            },
        )?;
        self.invalidate();
        Ok(())
    }

    fn key(&self, chord: &str) -> Result<()> {
        let sent = post_chord(self.child.id() as i32, chord, 1);
        self.invalidate();
        sent
    }

    fn hold_key(&self, chord: &str, presses: u32) -> Result<()> {
        let sent = post_chord(self.child.id() as i32, chord, presses.max(1));
        self.invalidate();
        sent
    }

    fn screenshot(&self) -> Result<image::RgbaImage> {
        let window = self.find(loveletter_ui_ids::WINDOW_MAIN)?;
        let (p, s) = ax_point_size(&window.raw.0)
            .ok_or_else(|| DriveError::Screenshot("window has no AXPosition/AXSize".into()))?;
        let dir = std::env::temp_dir().join(format!("loveletter-shot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| DriveError::Screenshot(e.to_string()))?;
        let file = dir.join(format!("{}.png", self.child.id()));
        // The window is asked for by its number, so the picture shows the
        // window itself with its title bar, even when another window covers
        // it. Without a number, the picture is of the window's place on the
        // screen, with whatever lies there.
        let mut capture = Command::new("screencapture");
        match window_number(&window.raw.0) {
            Some(number) => capture.args(["-x", "-o", "-l", &number.to_string()]),
            None => capture.args([
                "-x",
                "-R",
                &format!("{},{},{},{}", p.x, p.y, s.width, s.height),
            ]),
        };
        let status = capture
            .arg(&file)
            .status()
            .map_err(|e| DriveError::Screenshot(e.to_string()))?;
        if !status.success() {
            return Err(DriveError::Screenshot(format!(
                "screencapture exited {status}"
            )));
        }
        let img = image::open(&file)
            .map_err(|e| DriveError::Screenshot(e.to_string()))?
            .to_rgba8();
        Ok(img)
    }

    fn quit(mut self) -> Result<ExitStatus> {
        if self.times {
            eprintln!(
                "time: [driver] tree walks {:.2}s over {} walks",
                self.walk_ns.get() as f64 / 1e9,
                self.walk_runs.get()
            );
        }
        let quit = self.find(loveletter_ui_ids::MENU_QUIT)?;
        self.press(&quit)?;
        let quit = crate::wait_graceful(&mut self.child, QUIT_TIMEOUT);
        if quit.is_err() {
            // Record what the app was doing instead of quitting: the stack of
            // its main thread, so that the log shows why a quit was slow.
            // `sample` prints only where it wrote its report, so the driver
            // tells it where to write.
            let pid = self.child.id().to_string();
            let report = std::env::temp_dir().join(format!("loveletter-quit-{pid}.sample"));
            let written = Command::new("sample")
                .args([pid.as_str(), "1", "-file"])
                .arg(&report)
                .output()
                .is_ok_and(|out| out.status.success());
            let text = if written {
                std::fs::read_to_string(&report).unwrap_or_default()
            } else {
                String::new()
            };
            let _ = std::fs::remove_file(&report);
            for line in text
                .lines()
                .skip_while(|l| !l.contains("Call graph:"))
                .take(80)
            {
                eprintln!("sample: {line}");
            }
        }
        quit
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

/// Post `chord` to the process `pid`: the key down `presses` times, as a
/// held key sends it, and up once. The repeats go unmarked: key events
/// marked as autorepeat and posted to a process do not reach it (measured
/// 2026-11-22), and the app treats a repeat as any other press. The driver sends the key to the process, never through the
/// frontmost app. The app under test is never in front, so a person keeps
/// the keyboard for the whole run. The app accepts the driver's stamped keys
/// and passes them to the window that a person would be typing in.
fn post_chord(pid: i32, chord: &str, presses: u32) -> Result<()> {
    let c = Chord::parse(&crate::normalize_chord(chord))?;
    let code = key_code(&c.key).ok_or_else(|| DriveError::Key(chord.to_owned()))?;
    let mut flags = CGEventFlags::empty();
    if c.cmd {
        flags |= CGEventFlags::MaskCommand;
    }
    if c.ctrl {
        flags |= CGEventFlags::MaskControl;
    }
    if c.alt {
        flags |= CGEventFlags::MaskAlternate;
    }
    if c.shift {
        flags |= CGEventFlags::MaskShift;
    }
    let events = (0..presses).map(|_| true).chain([false]);
    for down in events {
        let Some(ev) = CGEvent::new_keyboard_event(None, code, down) else {
            return Err(DriveError::Key(chord.to_owned()));
        };
        CGEvent::set_flags(Some(&ev), flags);
        // The app under test accepts only keys that carry this stamp.
        CGEvent::set_integer_value_field(
            Some(&ev),
            CGEventField::EventSourceUserData,
            loveletter_ui_ids::DRIVER_KEY_STAMP,
        );
        CGEvent::post_to_pid(pid, Some(&ev));
    }
    Ok(())
}

/// The noon of the day that `day` names (`2026-11-14`) on this machine's
/// clock, as Core Foundation counts time: in seconds since the start of
/// 2001.
fn noon_of(day: &str) -> Option<CFRetained<CFDate>> {
    use chrono::TimeZone;
    /// The seconds from the start of 1970 to the start of 2001.
    const SECONDS_BEFORE_2001: i64 = 978_307_200;
    let noon = chrono::NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d")
        .ok()?
        .and_hms_opt(12, 0, 0)?;
    let seconds = chrono::Local
        .from_local_datetime(&noon)
        .single()?
        .timestamp();
    CFDate::new(None, (seconds - SECONDS_BEFORE_2001) as f64)
}
