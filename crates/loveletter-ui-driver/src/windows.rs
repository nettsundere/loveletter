//! Windows driver over UI Automation (`IUIAutomation`), the accessibility
//! API that Narrator reads.
//!
//! UI Automation needs no permission, but it sees only the windows of the
//! desktop session that the test runs in. A program that SSH starts has no
//! desktop, so `cargo xtask ui-windows` runs the scenarios in the session
//! that is logged on.
//!
//! An element is found by its `AutomationId`, which Windows keeps apart from
//! the `Name` that Narrator reads. The driver acts through the control
//! patterns that a screen reader uses: Invoke, Toggle, SelectionItem and
//! ExpandCollapse to press, Value and RangeValue to set and read. Keys go
//! through `SendInput` to the app's window, which the driver brings to the
//! front first, because Windows sends typed keys only to the front window.
//!
//! Every UI Automation call crosses into the app's process and may fail when
//! the element has gone; the small helpers below turn each failure into
//! `None`, so the polling above them asks again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use ::windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, RECT, WPARAM};
use ::windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use ::windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SelectObject,
};
use ::windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use ::windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use ::windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use ::windows::Win32::System::Ole::CF_UNICODETEXT;
use ::windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use ::windows::Win32::System::Variant::VARIANT;
use ::windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded,
    IUIAutomation, IUIAutomation2, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationElement3, IUIAutomationElement6, IUIAutomationElementArray,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    IUIAutomationItemContainerPattern, IUIAutomationLegacyIAccessiblePattern,
    IUIAutomationRangeValuePattern, IUIAutomationScrollItemPattern, IUIAutomationScrollPattern,
    IUIAutomationSelectionItemPattern, IUIAutomationSelectionPattern, IUIAutomationTogglePattern,
    IUIAutomationTransformPattern, IUIAutomationTreeWalker, IUIAutomationValuePattern,
    IUIAutomationVirtualizedItemPattern, TreeScope, TreeScope_Children, TreeScope_Descendants,
    TreeScope_Subtree, UIA_AutomationIdPropertyId, UIA_CONTROLTYPE_ID, UIA_ClassNamePropertyId,
    UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_EditControlTypeId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_ExpandCollapsePatternId,
    UIA_InvokePatternId, UIA_IsDialogPropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_ItemContainerPatternId, UIA_LegacyIAccessiblePatternId, UIA_ListItemControlTypeId,
    UIA_MenuBarControlTypeId, UIA_MenuItemControlTypeId, UIA_NamePropertyId, UIA_PATTERN_ID,
    UIA_PROPERTY_ID, UIA_ProcessIdPropertyId, UIA_RangeValuePatternId, UIA_ScrollItemPatternId,
    UIA_ScrollPatternId, UIA_SelectionItemPatternId, UIA_SelectionPatternId,
    UIA_SliderControlTypeId, UIA_SpinnerControlTypeId, UIA_TogglePatternId, UIA_TransformPatternId,
    UIA_ValuePatternId, UIA_VirtualizedItemPatternId,
};
use ::windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_LEFT, VK_LWIN,
    VK_MENU, VK_NEXT, VK_OEM_2, VK_OEM_4, VK_OEM_6, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GUI_INMENUMODE, GUI_SYSTEMMENUMODE, GUITHREADINFO,
    GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, PW_RENDERFULLCONTENT, PostMessageW, SWP_NOACTIVATE, SWP_NOZORDER,
    SetCursorPos, SetForegroundWindow, SetWindowPos, WM_CANCELMODE, WM_CONTEXTMENU,
};
use ::windows::core::{BSTR, Interface};

use crate::{
    Chord, DriveError, Driver, Element, FOCUSED_FIELD, FocusNode, FocusPath, Frame, Presence,
    QUIT_TIMEOUT, Result, TreeNode, find_timeout, poll,
};

/// How long after an action the driver finds every element afresh instead
/// of keeping it: a dialog that the action opens shows within this time.
const SETTLE: Duration = Duration::from_secs(2);

/// An owned reference to a UI Automation element of the app.
#[derive(Debug, Clone)]
pub struct RawElement(IUIAutomationElement);

#[derive(Debug)]
pub struct WindowsDriver {
    child: RefCell<Child>,
    uia: IUIAutomation,
    pid: i32,
    /// Every element found since the last action, by identifier. An action
    /// can rebuild the tree under the same identifiers (a dialog shown
    /// afresh), so each action empties it.
    cache: RefCell<HashMap<String, IUIAutomationElement>>,
    /// When the last action cleared the cache. What a lookup finds while the
    /// window settles after an action is not kept (see [`SETTLE`]).
    acted_at: std::cell::Cell<std::time::Instant>,
    /// The menu bars of the app's windows, once found. The driver closes
    /// the menus before every key, and a search of the whole tree for the
    /// bars cost each key 5.4 s and then failed with UI Automation's
    /// timeout while Hinting Check listed its 737 rows (2026-11-30). A bar
    /// lives as long as its window, so it is found once and asked again.
    menu_bars: RefCell<Vec<IUIAutomationElement>>,
    /// How much time the driver spent in each kind of look, for the line
    /// of each find and the account at quit.
    spent: RefCell<Spent>,
    /// The app's windows as UI Automation last listed them (see `windows`).
    windows_kept: RefCell<Option<KeptWindows>>,
}

/// The app's windows as UI Automation listed them, with Windows' own list
/// of them at the time.
#[derive(Debug, Default)]
struct KeptWindows {
    /// The shown top-level windows of the app as Windows lists them, front
    /// first, without those that UI Automation does not list.
    marks: Vec<isize>,
    /// Shown top-level windows of the app that UI Automation did not list
    /// as windows of their own: the popup of an open menu is one, and UI
    /// Automation shows its items inside the app's window. Such a window
    /// coming or going leaves the list as it was.
    unlisted: Vec<isize>,
    windows: Vec<IUIAutomationElement>,
}

/// The app's shown top-level windows as Windows lists them, front first.
/// Windows answers from its own list of windows, without a call into the
/// app.
fn shown_windows(pid: i32) -> Vec<isize> {
    struct Gather {
        pid: u32,
        shown: Vec<isize>,
    }
    extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> ::windows::core::BOOL {
        // SAFETY: `lparam` is the address of the `Gather` that
        // `shown_windows` lends to EnumWindows for the length of the call,
        // and nothing else holds it meanwhile.
        let gather = unsafe { &mut *(lparam.0 as *mut Gather) };
        let mut pid = 0u32;
        // SAFETY: plain queries on a window that Windows hands over; `pid`
        // outlives the call.
        let shows = unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            IsWindowVisible(hwnd)
        };
        if pid == gather.pid && shows.as_bool() {
            gather.shown.push(hwnd.0 as isize);
        }
        true.into()
    }
    let mut gather = Gather {
        pid: u32::try_from(pid).unwrap_or(0),
        shown: Vec::new(),
    };
    // SAFETY: the callback reads `gather` only during this call, through
    // the address passed with it.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut gather as isize)) };
    gather.shown
}

/// How many looks of one kind the driver made, and how long they took.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Tally {
    looks: u32,
    took: Duration,
}

impl Tally {
    fn add(&mut self, took: Duration) {
        self.looks += 1;
        self.took += took;
    }

    fn since(self, before: Tally) -> Tally {
        Tally {
            looks: self.looks - before.looks,
            took: self.took.saturating_sub(before.took),
        }
    }
}

impl std::fmt::Display for Tally {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} in {} ms", self.looks, self.took.as_millis())
    }
}

/// The driver's time in its looks into the app's tree, by kind. UI
/// Automation answers each look on the app's own thread, so this is time
/// that the scenario waits on the driver and not on the app's work.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Spent {
    /// Looks for an identifier among the windows that are shown.
    shown: Tally,
    /// Looks for a menu item through the menus of the bar, which opens them.
    menus: Tally,
    /// Menus and submenus that those looks opened.
    opened: u32,
    /// Checks that an element found before is still in the tree.
    kept: Tally,
    /// Closing the menus before a key, a focus, a value or a drag.
    closing: Tally,
    /// Looks for an open dialog before a key.
    dialog: Tally,
    /// Lists of the app's windows, which most of the looks above begin with.
    listing: Tally,
}

impl Spent {
    fn since(self, before: Spent) -> Spent {
        Spent {
            shown: self.shown.since(before.shown),
            menus: self.menus.since(before.menus),
            opened: self.opened - before.opened,
            kept: self.kept.since(before.kept),
            closing: self.closing.since(before.closing),
            dialog: self.dialog.since(before.dialog),
            listing: self.listing.since(before.listing),
        }
    }

    /// The looks of a find, as its line says them.
    fn of_a_find(&self) -> String {
        let mut parts = Vec::new();
        if self.kept.looks > 0 {
            parts.push(format!("kept {}", self.kept));
        }
        if self.shown.looks > 0 {
            parts.push(format!("shown {}", self.shown));
        }
        if self.menus.looks > 0 {
            parts.push(format!("menus {}, {} opened", self.menus, self.opened));
        }
        parts.join("; ")
    }
}

/// A probe of `present` that took this long or longer prints its line.
const SLOW_PROBE: Duration = Duration::from_millis(100);

/// The value that UI Automation's scroll calls take for "leave this
/// direction where it is" (`UIA_ScrollPatternNoScroll`).
const NO_SCROLL: f64 = -1.0;

/// How long the driver waits for a menu that it opened to show its items:
/// the menu's popup appears a moment after the menu says that it is open.
/// The wait ends as soon as the items are there.
const MENU_ITEM_WAIT: Duration = Duration::from_secs(2);

/// How often the driver reads an opening menu's items.
const MENU_READ_INTERVAL: Duration = Duration::from_millis(30);

/// The class of the window that the Windows App SDK makes inside an app's
/// window for a popup of its own: an open menu, a submenu, a context menu.
/// A dialog is not one: it stands in the window's content.
const POPUP_CLASS: &str = "Microsoft.UI.Content.PopupWindowSiteBridge";

/// A menu of the menu bar.
#[derive(Debug, Clone)]
struct BarMenu {
    id: String,
    element: IUIAutomationElement,
    /// Whether the menu is open.
    open: bool,
}

/// A menu item that an open popup shows.
#[derive(Debug, Clone)]
struct MenuEntry {
    id: String,
    element: IUIAutomationElement,
    /// Whether the item opens a submenu.
    opens: bool,
}

/// Where the driver has seen each menu item: the identifiers of the menus
/// that open on the way to it, from the bar down (`menu-file`, then
/// `menu-recent` for `menu-recent-0`). The driver learns them as it opens
/// menus, and keeps them for the whole test process, because every app
/// that the process starts builds the same menus. A press of a menu item
/// then opens its own menu and no other.
static MENU_PLACES: LazyLock<Mutex<HashMap<String, Vec<String>>>> = LazyLock::new(Mutex::default);

/// The menus on the way to the menu item `id`, if the driver has seen it.
fn menu_place(id: &str) -> Option<Vec<String>> {
    MENU_PLACES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(id)
        .filter(|path| !path.is_empty())
        .cloned()
}

/// Note that `items` stand in the menu that `path` leads to.
fn learn_places(items: &[MenuEntry], path: &[String]) {
    let mut places = MENU_PLACES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for item in items {
        places.insert(item.id.clone(), path.to_vec());
    }
}

/// Forget where the driver saw the menu item `id`.
fn forget_place(id: &str) {
    MENU_PLACES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(id);
}

/// Close a submenu that a look opened.
fn close_submenu(sub: &IUIAutomationElement) {
    if let Some(expand) =
        pattern::<IUIAutomationExpandCollapsePattern>(sub, UIA_ExpandCollapsePatternId)
    {
        // SAFETY: a COM call on a pattern of the submenu.
        let _ = unsafe { expand.Collapse() };
    }
}

/// Every identifier of a menu item starts with this (`menu-undo`,
/// `menu-recent-0`), so the driver knows which elements to look for in the
/// menus of the menu bar.
const MENU_ID_PREFIX: &str = "menu-";

/// The result of a UI Automation call that hands back an element: the
/// element, `None` when there is none (the call succeeds with a null
/// pointer, which `windows` reports as an error with no code), or the error.
fn element_or_none(
    result: ::windows::core::Result<IUIAutomationElement>,
) -> ::windows::core::Result<Option<IUIAutomationElement>> {
    match result {
        Ok(el) => Ok(Some(el)),
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => Err(e),
    }
}

fn automation_id(el: &IUIAutomationElement) -> Option<String> {
    // SAFETY: a COM call on an element that this process holds a reference
    // to; an element that has gone answers with an error.
    unsafe { el.CurrentAutomationId() }
        .ok()
        .map(|s| s.to_string())
}

fn name(el: &IUIAutomationElement) -> Option<String> {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentName() }.ok().map(|s| s.to_string())
}

fn help_text(el: &IUIAutomationElement) -> Option<String> {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentHelpText() }.ok().map(|s| s.to_string())
}

fn full_description(el: &IUIAutomationElement) -> Option<String> {
    let el6 = el.cast::<IUIAutomationElement6>().ok()?;
    // SAFETY: as in `automation_id`.
    unsafe { el6.CurrentFullDescription() }
        .ok()
        .map(|s| s.to_string())
}

/// The identifier of the menu bar that Windows gives every window of its
/// own accord, apart from any menu bar that an app draws.
const WINDOW_MENU: &str = "MenuBar";

/// What the driver says of the window's own menu bar where it names one, so
/// that nobody reads it as the app's menu bar. The keyboard is there after
/// a press of Alt alone or of F10.
const WINDOW_MENU_SAID: &str = "the window's own menu (Win32 menu mode), not the app's menu bar";

/// Whether the element is the window's own menu bar.
fn is_window_menu(el: &IUIAutomationElement) -> bool {
    automation_id(el).as_deref() == Some(WINDOW_MENU)
        && control_type(el) == Some(UIA_MenuBarControlTypeId)
}

/// The name of the element on one line, as [`said`] reads it, for the tree
/// and the focus path. The window's own menu bar says what it is.
fn named(el: &IUIAutomationElement) -> String {
    let mut texts = said(el);
    if is_window_menu(el) {
        texts.push(WINDOW_MENU_SAID.to_owned());
    }
    texts.join("; ")
}

/// What a screen reader reads for the element besides its value: its name,
/// its full description and its help. Empty texts are left out.
fn said(el: &IUIAutomationElement) -> Vec<String> {
    [name(el), full_description(el), help_text(el)]
        .into_iter()
        .flatten()
        .filter(|said| !said.trim().is_empty())
        .collect()
}

fn control_type(el: &IUIAutomationElement) -> Option<UIA_CONTROLTYPE_ID> {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentControlType() }.ok()
}

fn role(el: &IUIAutomationElement) -> String {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentLocalizedControlType() }
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn process_id(el: &IUIAutomationElement) -> Option<i32> {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentProcessId() }.ok()
}

fn is_enabled(el: &IUIAutomationElement) -> Option<bool> {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentIsEnabled() }.ok().map(|b| b.as_bool())
}

fn is_offscreen(el: &IUIAutomationElement) -> bool {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentIsOffscreen() }.is_ok_and(|b| b.as_bool())
}

fn window_handle(el: &IUIAutomationElement) -> Option<HWND> {
    // SAFETY: as in `automation_id`.
    unsafe { el.CurrentNativeWindowHandle() }
        .ok()
        .filter(|h| !h.is_invalid())
}

fn bounds(el: &IUIAutomationElement) -> Option<Frame> {
    // SAFETY: as in `automation_id`.
    let r = unsafe { el.CurrentBoundingRectangle() }.ok()?;
    Some(frame_of(r))
}

/// The frame of a top-level window as it shows on the screen. The window's
/// own rectangle is wider: it also holds the borders that take the pointer
/// for resizing, which Windows does not draw.
fn visible_frame(hwnd: HWND) -> Option<Frame> {
    let mut r = RECT::default();
    // SAFETY: `r` outlives the call and has the size that is passed; a
    // stale handle answers with an error.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    Some(frame_of(r))
}

fn frame_of(r: RECT) -> Frame {
    Frame {
        x: f64::from(r.left),
        y: f64::from(r.top),
        width: f64::from(r.right - r.left),
        height: f64::from(r.bottom - r.top),
    }
}

/// The control pattern `T` of the element, which `id` names, when the
/// element offers it.
fn pattern<T: Interface>(el: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: as in `automation_id`; the call asks for the interface of `T`
    // by its own IID, so what comes back is a `T`. An element without the
    // pattern answers with a null pointer, which becomes `None`.
    unsafe { el.GetCurrentPatternAs::<T>(id) }.ok()
}

fn elements(array: &IUIAutomationElementArray) -> Vec<IUIAutomationElement> {
    // SAFETY: COM calls on an array that this process holds; an index past
    // its end answers with an error.
    let length = unsafe { array.Length() }.unwrap_or(0);
    (0..length)
        // SAFETY: as above.
        .filter_map(|i| unsafe { array.GetElement(i) }.ok())
        .collect()
}

fn find_first(
    under: &IUIAutomationElement,
    scope: TreeScope,
    condition: &IUIAutomationCondition,
) -> ::windows::core::Result<Option<IUIAutomationElement>> {
    // SAFETY: as in `automation_id`.
    element_or_none(unsafe { under.FindFirst(scope, condition) })
}

fn find_all(
    under: &IUIAutomationElement,
    scope: TreeScope,
    condition: &IUIAutomationCondition,
) -> ::windows::core::Result<Vec<IUIAutomationElement>> {
    // SAFETY: as in `automation_id`.
    let found = unsafe { under.FindAll(scope, condition) }?;
    Ok(elements(&found))
}

fn parent(
    walker: &IUIAutomationTreeWalker,
    el: &IUIAutomationElement,
) -> Option<IUIAutomationElement> {
    // SAFETY: as in `automation_id`.
    element_or_none(unsafe { walker.GetParentElement(el) })
        .ok()
        .flatten()
}

/// A number as the sheets write one: `12`, `12.5`, `-85`.
fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// The virtual key for a key name of a chord, and whether Windows counts it
/// as an extended key (the arrows and the keys above them).
fn virtual_key(key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let plain = |vk: VIRTUAL_KEY| Some((vk, false));
    let extended = |vk: VIRTUAL_KEY| Some((vk, true));
    if let [c] = key.as_bytes()
        && (c.is_ascii_lowercase() || c.is_ascii_digit())
    {
        return plain(VIRTUAL_KEY(u16::from(c.to_ascii_uppercase())));
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
        && (1..=12).contains(&n)
    {
        return plain(VIRTUAL_KEY(VK_F1.0 + n - 1));
    }
    match key {
        "return" | "enter" => plain(VK_RETURN),
        "tab" => plain(VK_TAB),
        "space" => plain(VK_SPACE),
        // The scenarios' "delete" is the key left of the Return key, as on a
        // Mac keyboard: Backspace on a PC.
        "delete" | "backspace" => plain(VK_BACK),
        "forward_delete" => extended(VK_DELETE),
        "escape" | "esc" => plain(VK_ESCAPE),
        "=" => plain(VK_OEM_PLUS),
        "-" => plain(VK_OEM_MINUS),
        "[" => plain(VK_OEM_4),
        "]" => plain(VK_OEM_6),
        "," => plain(VK_OEM_COMMA),
        "." => plain(VK_OEM_PERIOD),
        "/" => plain(VK_OEM_2),
        "page_up" | "pageup" => extended(VK_PRIOR),
        "page_down" | "pagedown" => extended(VK_NEXT),
        "home" => extended(VK_HOME),
        "end" => extended(VK_END),
        "left" => extended(VK_LEFT),
        "right" => extended(VK_RIGHT),
        "up" => extended(VK_UP),
        "down" => extended(VK_DOWN),
        _ => None,
    }
}

fn key_input(vk: VIRTUAL_KEY, extended: bool, up: bool) -> INPUT {
    // SAFETY: a plain lookup in the keyboard layout.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) };
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: u16::try_from(scan).unwrap_or(0),
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// The window in front of every other, as a person would name it: its
/// title and the number of its process. For an error that says where the
/// keys would have gone.
fn front_window() -> String {
    // SAFETY: plain queries; a null window means that none is in front.
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return "no window is in front".into();
    }
    let mut title = [0u16; 256];
    // SAFETY: the buffer outlives the call, which writes at most its length.
    let n = unsafe { GetWindowTextW(front, &mut title) };
    let mut pid = 0u32;
    // SAFETY: `pid` outlives the call.
    unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
    format!(
        "{:?} of process {pid} is in front",
        String::from_utf16_lossy(&title[..usize::try_from(n).unwrap_or(0)])
    )
}

/// What the clipboard holds as text, with Windows' line ends made `\n`.
/// The clipboard must be open.
fn clipboard_text() -> Result<String> {
    // SAFETY: the caller opened the clipboard; the handle stays valid until
    // it closes it.
    let handle = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }
        .map_err(|_| DriveError::Other("the clipboard holds no text".into()))?;
    let global = HGLOBAL(handle.0);
    // SAFETY: the handle is the clipboard's text, a global memory block.
    let start = unsafe { GlobalLock(global) }.cast::<u16>();
    if start.is_null() {
        return Err(DriveError::Other(
            "the clipboard's text cannot be read".into(),
        ));
    }
    // SAFETY: as above; the block's size is what GlobalSize reports.
    let size = unsafe { GlobalSize(global) };
    // SAFETY: the block is locked, holds `size` bytes, and UTF-16 text is
    // aligned to two bytes.
    let units = unsafe { std::slice::from_raw_parts(start, size / 2) };
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    let text = String::from_utf16_lossy(&units[..end]);
    // SAFETY: unlock the block that was locked above; the slice is not
    // used after this.
    let _ = unsafe { GlobalUnlock(global) };
    Ok(text.replace("\r\n", "\n"))
}

/// The window's picture, as the window draws itself into a bitmap of its
/// size (`PrintWindow`), so a window behind another still shows whole. The
/// picture is cut to `frame`, the window's place as UI Automation reports
/// it: on Windows 11 the window's own rectangle also holds the invisible
/// borders that a person drags to resize it.
fn capture(hwnd: HWND, frame: Option<Frame>) -> std::result::Result<image::RgbaImage, String> {
    let mut r = RECT::default();
    // SAFETY: `r` outlives the call; a stale handle answers with an error.
    unsafe { GetWindowRect(hwnd, &mut r) }.map_err(|e| e.to_string())?;
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    if width <= 0 || height <= 0 {
        return Err("the window has no size".into());
    }
    // SAFETY: the screen's device context, released below.
    let screen: HDC = unsafe { GetDC(None) };
    // SAFETY: a memory context and a bitmap that match the screen, deleted below.
    let dc = unsafe { CreateCompatibleDC(Some(screen)) };
    // SAFETY: as above.
    let bitmap: HBITMAP = unsafe { CreateCompatibleBitmap(screen, width, height) };
    // SAFETY: select the bitmap into the memory context for the drawing.
    let old: HGDIOBJ = unsafe { SelectObject(dc, bitmap.into()) };
    // SAFETY: the window draws into the context that holds the bitmap.
    let printed = unsafe { PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)) };
    // SAFETY: put the old object back before the bitmap is read.
    unsafe { SelectObject(dc, old) };
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the rows come top first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let (w, h) = (width as u32, height as u32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    // SAFETY: `pixels` holds `height` rows of `width` 32-bit pixels, the
    // format that `info` asks for.
    let rows = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            h,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    // SAFETY: free what was made above, once.
    unsafe {
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
    if !printed.as_bool() || rows != height {
        return Err("the window did not draw into the picture".into());
    }
    // Windows keeps blue, green, red; the alpha of a window is unused.
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
    let whole = image::RgbaImage::from_raw(w, h, pixels).ok_or("the picture has no pixels")?;
    let Some(frame) = frame else {
        return Ok(whole);
    };
    let left = (frame.x - f64::from(r.left))
        .round()
        .clamp(0.0, f64::from(w)) as u32;
    let top = (frame.y - f64::from(r.top))
        .round()
        .clamp(0.0, f64::from(h)) as u32;
    let cut_w = (frame.width.round() as u32).min(w - left);
    let cut_h = (frame.height.round() as u32).min(h - top);
    if cut_w == 0 || cut_h == 0 {
        return Ok(whole);
    }
    Ok(image::imageops::crop_imm(&whole, left, top, cut_w, cut_h).to_image())
}

/// UIA_E_TIMEOUT: the app took the call and did not answer in time.
const ANSWERED_TOO_LATE: i32 = 0x8013_1505_u32 as i32;

impl WindowsDriver {
    /// A condition that holds for the element whose `property` is `value`.
    fn condition(
        &self,
        property: UIA_PROPERTY_ID,
        value: VARIANT,
    ) -> ::windows::core::Result<IUIAutomationCondition> {
        // SAFETY: a COM call on the automation object that this driver owns.
        unsafe { self.uia.CreatePropertyCondition(property, &value) }
    }

    fn walker(&self) -> Option<IUIAutomationTreeWalker> {
        // SAFETY: as in `condition`.
        unsafe { self.uia.ControlViewWalker() }.ok()
    }

    /// The dialog that is up in the app, if any: a ContentDialog says to
    /// UI Automation that it is a dialog.
    fn open_dialog(&self) -> Option<IUIAutomationElement> {
        let dialog = self
            .condition(UIA_IsDialogPropertyId, VARIANT::from(true))
            .ok()?;
        self.windows().ok()?.iter().find_map(|window| {
            find_first(window, TreeScope_Subtree, &dialog)
                .ok()
                .flatten()
        })
    }

    /// Whether `el` is `within`, or lies inside it.
    fn lies_in(&self, el: &IUIAutomationElement, within: &IUIAutomationElement) -> bool {
        let Some(walker) = self.walker() else {
            return false;
        };
        let mut at = Some(el.clone());
        for _ in 0..64 {
            let Some(here) = at else {
                return false;
            };
            // SAFETY: a COM call on the automation object with two elements.
            if unsafe { self.uia.CompareElements(&here, within) }.is_ok_and(|same| same.as_bool()) {
                return true;
            }
            at = parent(&walker, &here);
        }
        false
    }

    /// The app's top-level windows: the main window, its menus and pop-ups.
    /// UI Automation puts a dialog that a window owns under that window.
    ///
    /// UI Automation lists them from the desktop's windows of every program,
    /// which took 25 to 50 ms a list in the test VM, and nearly every look
    /// begins with this list. So the driver keeps the list while Windows'
    /// own list of the app's shown windows stays as it was, and asks UI
    /// Automation again once that moves.
    fn windows(&self) -> ::windows::core::Result<Vec<IUIAutomationElement>> {
        let shown = shown_windows(self.pid);
        if let Some(kept) = self.windows_kept.borrow().as_ref() {
            let marks: Vec<isize> = shown
                .iter()
                .copied()
                .filter(|hwnd| !kept.unlisted.contains(hwnd))
                .collect();
            if !kept.windows.is_empty() && marks == kept.marks {
                return Ok(kept.windows.clone());
            }
        }
        self.list_windows(shown)
    }

    /// Ask UI Automation for the app's windows, and keep the list with
    /// `shown`, Windows' own list of them.
    fn list_windows(
        &self,
        shown: Vec<isize>,
    ) -> ::windows::core::Result<Vec<IUIAutomationElement>> {
        let listed = self.timed(
            |s| &mut s.listing,
            || {
                // SAFETY: as in `condition`.
                let root = unsafe { self.uia.GetRootElement() }?;
                let ours = self.condition(UIA_ProcessIdPropertyId, VARIANT::from(self.pid))?;
                find_all(&root, TreeScope_Children, &ours)
            },
        )?;
        let handles: Vec<isize> = listed
            .iter()
            .filter_map(window_handle)
            .map(|hwnd| hwnd.0 as isize)
            .collect();
        let mut kept = self.windows_kept.borrow_mut();
        let kept = kept.get_or_insert_with(KeptWindows::default);
        for hwnd in &shown {
            if !handles.contains(hwnd) && !kept.unlisted.contains(hwnd) {
                kept.unlisted.push(*hwnd);
            }
        }
        kept.marks = shown
            .into_iter()
            .filter(|hwnd| !kept.unlisted.contains(hwnd))
            .collect();
        kept.windows = listed.clone();
        Ok(listed)
    }

    /// The app's windows asked of UI Automation afresh, when they differ
    /// from `looked_in`: a look that missed asks once more, in case a
    /// window came that Windows' list did not show.
    fn windows_again(
        &self,
        looked_in: &[IUIAutomationElement],
    ) -> ::windows::core::Result<Option<Vec<IUIAutomationElement>>> {
        let fresh = self.list_windows(shown_windows(self.pid))?;
        let same = fresh.len() == looked_in.len()
            && fresh.iter().zip(looked_in).all(|(a, b)| {
                // SAFETY: a COM call on the automation object with two
                // elements.
                unsafe { self.uia.CompareElements(a, b) }.is_ok_and(|same| same.as_bool())
            });
        Ok((!same).then_some(fresh))
    }

    /// One look for the element that carries `id`: `Ok(None)` when the app
    /// answered and has none, an error when it did not answer. A menu item
    /// is looked for where menu items stand: in the menu bar, in a menu
    /// that is open, and then in the menus that are closed (see
    /// `search_in_menus`). The menu that holds the item stays open, so that
    /// the next step can press it.
    fn search(&self, id: &str) -> ::windows::core::Result<Option<IUIAutomationElement>> {
        if !id.starts_with(MENU_ID_PREFIX) {
            return self.timed(|s| &mut s.shown, || self.search_shown(id));
        }
        // A menu of the bar is a child of the bar, and an item of an open
        // menu is in a popup: both are found without a look at the window.
        let shown = self.timed(
            |s| &mut s.shown,
            || {
                self.bar_menus()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|menu| menu.id == id)
                    .map(|menu| menu.element)
                    .or_else(|| {
                        self.shown_menu_items()
                            .into_iter()
                            .find(|item| item.id == id)
                            .map(|item| item.element)
                    })
            },
        );
        if shown.is_some() {
            return Ok(shown);
        }
        if let Some(found) = self.timed(|s| &mut s.menus, || self.search_in_menus(id))? {
            return Ok(Some(found));
        }
        // An identifier of a menu item outside the menus, or a window
        // without a menu bar of the app's.
        self.timed(|s| &mut s.shown, || self.search_shown(id))
    }

    /// Run `look` and add its time to the tally that `which` picks.
    fn timed<T>(&self, which: fn(&mut Spent) -> &mut Tally, look: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let out = look();
        which(&mut self.spent.borrow_mut()).add(started.elapsed());
        out
    }

    /// One look for the element that carries `id` among what is shown.
    fn search_shown(&self, id: &str) -> ::windows::core::Result<Option<IUIAutomationElement>> {
        let wanted = self.condition(UIA_AutomationIdPropertyId, VARIANT::from(id))?;
        let windows = self.windows()?;
        if windows.is_empty() {
            return Err(::windows::core::Error::from_hresult(
                ::windows::Win32::Foundation::E_FAIL,
            ));
        }
        if let Some(el) = self.search_windows(&windows, id, &wanted)? {
            return Ok(Some(el));
        }
        match self.windows_again(&windows)? {
            Some(fresh) => self.search_windows(&fresh, id, &wanted),
            None => Ok(None),
        }
    }

    /// One look for the element that carries `id` in `windows`.
    fn search_windows(
        &self,
        windows: &[IUIAutomationElement],
        id: &str,
        wanted: &IUIAutomationCondition,
    ) -> ::windows::core::Result<Option<IUIAutomationElement>> {
        for window in windows {
            if automation_id(window).as_deref() == Some(id) {
                return Ok(Some(window.clone()));
            }
            if let Some(el) = find_first(window, TreeScope_Descendants, wanted)? {
                return Ok(Some(el));
            }
        }
        Ok(None)
    }

    /// The menus that a person opens: the menu items of the app that carry
    /// an identifier of the app's own (`menu-file`) and open a list. The
    /// title bar's own menu has no such identifier.
    fn menu_bar_items(&self) -> ::windows::core::Result<Vec<IUIAutomationElement>> {
        Ok(self
            .bar_menus()?
            .into_iter()
            .map(|menu| menu.element)
            .collect())
    }

    /// The menus of the bar, each with its identifier and whether it is
    /// open, read in one round trip a bar: UI Automation sends both with
    /// each menu.
    fn bar_menus(&self) -> ::windows::core::Result<Vec<BarMenu>> {
        let items = self.condition(
            UIA_ControlTypePropertyId,
            VARIANT::from(UIA_MenuItemControlTypeId.0),
        )?;
        // SAFETY: COM calls on the automation object and on the request
        // that it makes here.
        let request = unsafe {
            let request = self.uia.CreateCacheRequest()?;
            request.AddProperty(UIA_AutomationIdPropertyId)?;
            request.AddProperty(UIA_ExpandCollapseExpandCollapseStatePropertyId)?;
            request
        };
        let mut out = Vec::new();
        for bar in self.menu_bars()? {
            // Only the bar's own children: the items of an open menu are
            // menu items with identifiers too, and they run commands.
            // SAFETY: a COM call on a menu bar of the app with a condition
            // and a request made above.
            let found = unsafe { bar.FindAllBuildCache(TreeScope_Children, &items, &request) }?;
            for element in elements(&found) {
                // SAFETY: reads of what the request fetched; no call
                // crosses into the app.
                let id = unsafe { element.CachedAutomationId() }
                    .map(|id| id.to_string())
                    .unwrap_or_default();
                if !id.starts_with(MENU_ID_PREFIX) {
                    continue;
                }
                // SAFETY: as above.
                let open = unsafe {
                    element.GetCachedPropertyValue(UIA_ExpandCollapseExpandCollapseStatePropertyId)
                }
                .ok()
                .and_then(|state| i32::try_from(&state).ok())
                .is_some_and(|state| state == ExpandCollapseState_Expanded.0);
                out.push(BarMenu { id, element, open });
            }
        }
        Ok(out)
    }

    /// The menu bars of the app's windows: those found before while each
    /// still answers as a menu bar, else a search of the windows' trees.
    fn menu_bars(&self) -> ::windows::core::Result<Vec<IUIAutomationElement>> {
        let kept = self.menu_bars.borrow().clone();
        if !kept.is_empty()
            && kept
                .iter()
                .all(|bar| control_type(bar) == Some(UIA_MenuBarControlTypeId))
        {
            return Ok(kept);
        }
        let condition = self.condition(
            UIA_ControlTypePropertyId,
            VARIANT::from(UIA_MenuBarControlTypeId.0),
        )?;
        let mut found = Vec::new();
        for window in self.windows()? {
            found.extend(find_all(&window, TreeScope_Descendants, &condition)?);
        }
        *self.menu_bars.borrow_mut() = found.clone();
        Ok(found)
    }

    /// The top-level window that holds `el`: the element itself when it is
    /// one, else its highest ancestor in the app. An app whose window takes
    /// no identifier of its own carries `WINDOW_MAIN` on the root of its
    /// content, and the window itself is what is resized and pictured.
    fn window_of(&self, el: &IUIAutomationElement) -> IUIAutomationElement {
        let Some(walker) = self.walker() else {
            return el.clone();
        };
        let mut top = el.clone();
        let mut current = parent(&walker, el);
        for _ in 0..40 {
            let Some(above) = current.filter(|a| process_id(a) == Some(self.pid)) else {
                break;
            };
            top = above.clone();
            current = parent(&walker, &above);
        }
        top
    }

    /// Look for the menu item `id` in the menus, which a search of the
    /// window cannot see while they are closed. A menu item whose place the
    /// driver knows is looked for in its own menu first. Then, or for any
    /// other, the menus are opened one after another, two levels deep (a
    /// menu and its submenus), as a person who looks for a command opens
    /// them; the driver learns the place of every item that it sees on the
    /// way. A menu without the item is closed again.
    fn search_in_menus(&self, id: &str) -> ::windows::core::Result<Option<IUIAutomationElement>> {
        // A menu that is still open would show its items among those of the
        // menu that opens next.
        self.close_open_menus();
        let (bar, bar_ids): (Vec<IUIAutomationElement>, Vec<String>) = self
            .bar_menus()?
            .into_iter()
            .map(|menu| (menu.element, menu.id))
            .unzip();
        if let Some(path) = menu_place(id) {
            if let Some(found) = self.open_place(&bar, &bar_ids, &path, id) {
                return Ok(Some(found));
            }
            // The item is not where the driver saw it: it may be hidden now
            // (an item that the app offers only at times), or the place was
            // learned wrong. The look through every menu learns it again.
            forget_place(id);
        }
        for (menu, menu_id) in bar.iter().zip(&bar_ids) {
            if !self.open_menu(menu) {
                continue;
            }
            let items = self.items_that_came(&[]);
            learn_places(&items, std::slice::from_ref(menu_id));
            if let Some(found) = items.iter().find(|item| item.id == id) {
                return Ok(Some(found.element.clone()));
            }
            // The submenus of this menu: open each and look again.
            let shown: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
            for sub in items.iter().filter(|item| item.opens) {
                if !self.open_submenu(&sub.element) {
                    continue;
                }
                let sub_items = self.items_that_came(&shown);
                learn_places(&sub_items, &[menu_id.clone(), sub.id.clone()]);
                if let Some(found) = sub_items.iter().find(|item| item.id == id) {
                    return Ok(Some(found.element.clone()));
                }
                close_submenu(&sub.element);
            }
            self.close_menu(menu);
        }
        Ok(None)
    }

    /// Open the menus on `path` (a menu of the bar, and a submenu of it)
    /// and take the item `id` from the last of them. The menus stay open
    /// when the item is there, so that the next step can press it, and are
    /// closed when it is not.
    fn open_place(
        &self,
        bar: &[IUIAutomationElement],
        bar_ids: &[String],
        path: &[String],
        id: &str,
    ) -> Option<IUIAutomationElement> {
        let at = bar_ids.iter().position(|menu| *menu == path[0])?;
        let menu = &bar[at];
        if !self.open_menu(menu) {
            return None;
        }
        let mut items = self.items_that_came(&[]);
        learn_places(&items, &path[..1]);
        for sub_id in &path[1..] {
            let shown: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
            let Some(sub) = items.iter().find(|item| item.id == *sub_id) else {
                self.close_menu(menu);
                return None;
            };
            if !self.open_submenu(&sub.element) {
                self.close_menu(menu);
                return None;
            }
            items = self.items_that_came(&shown);
        }
        let found = items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.element.clone());
        if found.is_none() {
            self.close_menu(menu);
        }
        found
    }

    /// Open a menu of the bar and wait until it says that it is open.
    fn open_menu(&self, menu: &IUIAutomationElement) -> bool {
        let expand =
            pattern::<IUIAutomationExpandCollapsePattern>(menu, UIA_ExpandCollapsePatternId);
        // A WinUI menu of the bar opens when it is pressed, as a click
        // presses it. Asked to expand before any press, it answers that the
        // element is not available (seen in the test VM), so the press comes
        // first and expanding is for a menu that takes no press.
        // SAFETY: COM calls on patterns of the menu.
        let asked = pattern::<IUIAutomationInvokePattern>(menu, UIA_InvokePatternId)
            .is_some_and(|invoke| unsafe { invoke.Invoke() }.is_ok())
            || expand
                .as_ref()
                .is_some_and(|expand| unsafe { expand.Expand() }.is_ok());
        if !asked {
            return false;
        }
        self.spent.borrow_mut().opened += 1;
        if let Some(expand) = &expand {
            poll(Duration::from_secs(2), || {
                // SAFETY: as above.
                unsafe { expand.CurrentExpandCollapseState() }
                    .is_ok_and(|s| s == ExpandCollapseState_Expanded)
                    .then_some(())
            });
        }
        true
    }

    /// Open a submenu of an open menu.
    fn open_submenu(&self, sub: &IUIAutomationElement) -> bool {
        let Some(expand) =
            pattern::<IUIAutomationExpandCollapsePattern>(sub, UIA_ExpandCollapsePatternId)
        else {
            return false;
        };
        // SAFETY: a COM call on a pattern of the submenu.
        if unsafe { expand.Expand() }.is_err() {
            return false;
        }
        self.spent.borrow_mut().opened += 1;
        true
    }

    /// The windows that WinUI makes for its popups inside the app's
    /// windows: an open menu and each of its submenus is one. A menu's
    /// items are there and nowhere else, so a look for a menu item needs
    /// only these few elements and not the whole window.
    fn popups(&self) -> Vec<IUIAutomationElement> {
        let Ok(popup) = self.condition(UIA_ClassNamePropertyId, VARIANT::from(POPUP_CLASS)) else {
            return Vec::new();
        };
        self.windows()
            .unwrap_or_default()
            .iter()
            .flat_map(|window| find_all(window, TreeScope_Children, &popup).unwrap_or_default())
            .collect()
    }

    /// The menu items with an identifier that the open popups show.
    fn shown_menu_items(&self) -> Vec<MenuEntry> {
        self.menu_items_in(&self.popups())
    }

    /// The menu items with an identifier that an opening menu shows: in
    /// the popups, or in the whole window when the driver finds no popup
    /// (a later Windows App SDK may name the popup's window otherwise).
    /// The menus of the bar are menu items too, and are left out.
    fn opening_menu_items(&self) -> Vec<MenuEntry> {
        let popups = self.popups();
        if !popups.is_empty() {
            return self.menu_items_in(&popups);
        }
        let bar: Vec<String> = self
            .bar_menus()
            .unwrap_or_default()
            .into_iter()
            .map(|menu| menu.id)
            .collect();
        self.menu_items_in(&self.windows().unwrap_or_default())
            .into_iter()
            .filter(|item| !bar.contains(&item.id))
            .collect()
    }

    /// The menu items with an identifier under `places`, each place read in
    /// one round trip: UI Automation sends each item's identifier, and
    /// whether it opens a submenu, with the item.
    fn menu_items_in(&self, places: &[IUIAutomationElement]) -> Vec<MenuEntry> {
        let (Ok(items), Ok(request)) = (
            self.condition(
                UIA_ControlTypePropertyId,
                VARIANT::from(UIA_MenuItemControlTypeId.0),
            ),
            // SAFETY: a COM call on the automation object.
            unsafe { self.uia.CreateCacheRequest() },
        ) else {
            return Vec::new();
        };
        // SAFETY: COM calls on the cache request that this function made.
        let asked = unsafe {
            request
                .AddProperty(UIA_AutomationIdPropertyId)
                .and_then(|()| request.AddProperty(UIA_IsExpandCollapsePatternAvailablePropertyId))
        };
        if asked.is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for place in places {
            // SAFETY: a COM call on an element of the app with a condition
            // and a request that this function made.
            let Ok(found) =
                (unsafe { place.FindAllBuildCache(TreeScope_Descendants, &items, &request) })
            else {
                continue;
            };
            for element in elements(&found) {
                // SAFETY: reads of what the cache request fetched; no call
                // crosses into the app.
                let id = unsafe { element.CachedAutomationId() }
                    .map(|id| id.to_string())
                    .unwrap_or_default();
                if !id.starts_with(MENU_ID_PREFIX) {
                    continue;
                }
                // SAFETY: as above.
                let opens = unsafe {
                    element.GetCachedPropertyValue(UIA_IsExpandCollapsePatternAvailablePropertyId)
                }
                .ok()
                .and_then(|value| bool::try_from(&value).ok())
                .unwrap_or(false);
                out.push(MenuEntry { id, element, opens });
            }
        }
        out
    }

    /// The items of a menu that has just been asked to open: the menu items
    /// that the popups show and that are not among `before`, once two reads
    /// in a row agree. A menu shows its items a moment after it says that
    /// it is open. Empty when no item came within [`MENU_ITEM_WAIT`].
    fn items_that_came(&self, before: &[String]) -> Vec<MenuEntry> {
        let started = Instant::now();
        let mut last: Option<Vec<String>> = None;
        loop {
            let came: Vec<MenuEntry> = self
                .opening_menu_items()
                .into_iter()
                .filter(|item| !before.contains(&item.id))
                .collect();
            let ids: Vec<String> = came.iter().map(|item| item.id.clone()).collect();
            if !ids.is_empty() && last.as_ref() == Some(&ids) {
                return came;
            }
            if started.elapsed() > MENU_ITEM_WAIT {
                return came;
            }
            last = Some(ids);
            std::thread::sleep(MENU_READ_INTERVAL);
        }
    }

    /// Close every menu that a search left open, before keys or the mouse
    /// go to the window: an open menu would take them.
    fn close_menus(&self) {
        self.timed(|s| &mut s.closing, || self.close_open_menus());
    }

    /// Close every menu of the bar that is open.
    fn close_open_menus(&self) {
        for menu in self.bar_menus().unwrap_or_default() {
            if menu.open {
                self.close_menu(&menu.element);
            }
        }
    }

    /// Close one menu of the bar if it is open: by collapsing it, or else
    /// by the press that closes an open menu.
    fn close_menu(&self, menu: &IUIAutomationElement) {
        let Some(expand) =
            pattern::<IUIAutomationExpandCollapsePattern>(menu, UIA_ExpandCollapsePatternId)
        else {
            return;
        };
        // SAFETY: COM calls on patterns of the menu.
        let open = unsafe { expand.CurrentExpandCollapseState() }
            .is_ok_and(|s| s == ExpandCollapseState_Expanded);
        if !open {
            return;
        }
        // SAFETY: as above.
        if unsafe { expand.Collapse() }.is_err()
            && let Some(invoke) = pattern::<IUIAutomationInvokePattern>(menu, UIA_InvokePatternId)
        {
            // SAFETY: as above.
            let _ = unsafe { invoke.Invoke() };
        }
        self.leave_the_windows_own_menu();
    }

    /// The element for `id` from the cache while it still answers to `id`
    /// and is still in the tree, or else from one look at the tree. An
    /// element that the app took out (a cell drawn again after a change)
    /// still answers for itself, with the values that it had, but has no
    /// parent any more.
    fn lookup(&self, id: &str) -> Option<IUIAutomationElement> {
        let cached = self.cache.borrow().get(id).cloned();
        if let Some(el) = cached {
            let alive = self.timed(
                |s| &mut s.kept,
                || {
                    automation_id(&el).as_deref() == Some(id)
                        && self.walker().is_some_and(|w| parent(&w, &el).is_some())
                },
            );
            if alive {
                return Some(el);
            }
            self.cache.borrow_mut().remove(id);
        }
        let found = self.search(id).ok().flatten()?;
        self.keep(id, &found);
        Some(found)
    }

    fn invalidate(&self) {
        self.cache.borrow_mut().clear();
        self.acted_at.set(std::time::Instant::now());
    }

    /// Keep `el` for `id`, unless the window may still be settling after an
    /// action: a dialog that an action opens can show a moment after it, and
    /// a control found before then still answered while the dialog kept it
    /// out of a person's reach (item 362).
    fn keep(&self, id: &str, el: &IUIAutomationElement) {
        if self.acted_at.get().elapsed() >= SETTLE {
            self.cache.borrow_mut().insert(id.to_owned(), el.clone());
        }
    }

    /// The first descendant of `under` that carries `id`.
    fn find_under(&self, under: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
        let wanted = self
            .condition(UIA_AutomationIdPropertyId, VARIANT::from(id))
            .ok()?;
        find_first(under, TreeScope_Descendants, &wanted)
            .ok()
            .flatten()
    }

    /// Ask a grid that makes its items only while they show (a virtualised
    /// list) for the item that carries `id`, and bring it into view.
    fn realize_in(&self, grid: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
        let container: IUIAutomationItemContainerPattern =
            pattern(grid, UIA_ItemContainerPatternId)?;
        // SAFETY: a COM call on a pattern of the grid; no item is a null
        // pointer, which becomes `None`.
        let item = element_or_none(unsafe {
            container.FindItemByProperty(None, UIA_AutomationIdPropertyId, &VARIANT::from(id))
        })
        .ok()
        .flatten()?;
        if let Some(virtual_item) =
            pattern::<IUIAutomationVirtualizedItemPattern>(&item, UIA_VirtualizedItemPatternId)
        {
            // SAFETY: as above.
            let _ = unsafe { virtual_item.Realize() };
        }
        if let Some(scroll) =
            pattern::<IUIAutomationScrollItemPattern>(&item, UIA_ScrollItemPatternId)
        {
            // SAFETY: as above.
            let _ = unsafe { scroll.ScrollIntoView() };
        }
        self.find_under(grid, id).or(Some(item))
    }

    /// Scroll through the grid from its top, a little less than a page at a
    /// time, and look for `id` after each step, as a person would.
    fn page_through(&self, grid: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
        let walker = self.walker()?;
        let mut holder = grid.clone();
        let mut scroll = None;
        for _ in 0..4 {
            if let Some(p) = pattern::<IUIAutomationScrollPattern>(&holder, UIA_ScrollPatternId) {
                scroll = Some(p);
                break;
            }
            holder = parent(&walker, &holder)?;
        }
        let scroll = scroll?;
        // SAFETY: COM calls on the scroll pattern of the grid's view.
        if !unsafe { scroll.CurrentVerticallyScrollable() }.is_ok_and(|b| b.as_bool()) {
            return None;
        }
        // SAFETY: as above.
        let page = unsafe { scroll.CurrentVerticalViewSize() }
            .map(|shown| (shown * 0.9).clamp(2.0, 50.0))
            .unwrap_or(10.0);
        // SAFETY: as above.
        unsafe { scroll.SetScrollPercent(NO_SCROLL, 0.0) }.ok()?;
        let mut at = 0.0;
        loop {
            // The grid fills the cells of a page some time after it
            // scrolls there, so each page is given a moment to fill. A look
            // of 50 ms found the cells at the end of a grid of a thousand
            // glyphs (the last page stays up) and missed one in the middle.
            if let Some(cell) = poll(Duration::from_millis(400), || self.find_under(grid, id)) {
                return Some(cell);
            }
            if at >= 100.0 {
                return None;
            }
            at = f64::min(at + page, 100.0);
            // SAFETY: as above.
            unsafe { scroll.SetScrollPercent(NO_SCROLL, at) }.ok()?;
        }
    }

    /// Open a choice list and choose the item that reads `value`, as a
    /// person does. `Ok(false)` when the list has no such item, or when the
    /// item did not become selected. `Select` can fail in the event that it raises after
    /// the choice (0x80040201, an event that no subscriber took) while the
    /// item is selected all the same (2026-11-17, rebuild and locale_forms
    /// in a measured run), so the item's own state decides. An item that
    /// is not selected leaves the choice to the keys.
    fn choose(&self, list: &IUIAutomationElement, value: &str) -> Result<bool> {
        let Some(expand) =
            pattern::<IUIAutomationExpandCollapsePattern>(list, UIA_ExpandCollapsePatternId)
        else {
            return Ok(false);
        };
        // SAFETY: a COM call on a pattern of the list.
        let _ = unsafe { expand.Expand() };
        // A WinUI list draws only the items in view, so an item far down
        // is not in the tree. The list finds it by name, and realizes it.
        if let Some(container) =
            pattern::<IUIAutomationItemContainerPattern>(list, UIA_ItemContainerPatternId)
            // SAFETY: a COM call on a pattern of the list; no item is a null
            // pointer, which becomes `None`.
            && let Ok(Some(item)) = element_or_none(unsafe {
                container.FindItemByProperty(None, UIA_NamePropertyId, &VARIANT::from(value))
            })
        {
            if let Some(virtual_item) =
                pattern::<IUIAutomationVirtualizedItemPattern>(&item, UIA_VirtualizedItemPatternId)
            {
                // SAFETY: as above.
                let _ = unsafe { virtual_item.Realize() };
            }
            if let Some(chosen) =
                pattern::<IUIAutomationSelectionItemPattern>(&item, UIA_SelectionItemPatternId)
            {
                // SAFETY: COM calls on patterns of the item and the list.
                let selected = unsafe { chosen.Select() };
                let taken = selected.is_ok() || settles_selected(&chosen);
                // SAFETY: as above.
                let _ = unsafe { expand.Collapse() };
                return Ok(taken);
            }
        }
        let named = self
            .condition(UIA_NamePropertyId, VARIANT::from(value))
            .map_err(|e| DriveError::Other(e.to_string()))?;
        // The items may sit under the list, or in a pop-up window of their own.
        let item = poll(find_timeout(), || {
            let mut places = vec![list.clone()];
            places.extend(self.windows().unwrap_or_default());
            places.iter().find_map(|place| {
                find_all(place, TreeScope_Descendants, &named)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|el| control_type(el) == Some(UIA_ListItemControlTypeId))
            })
        });
        let chosen = item.and_then(|item| {
            pattern::<IUIAutomationSelectionItemPattern>(&item, UIA_SelectionItemPatternId)
        });
        let Some(chosen) = chosen else {
            // SAFETY: as above.
            let _ = unsafe { expand.Collapse() };
            return Ok(false);
        };
        // SAFETY: a COM call on a pattern of the item.
        let selected = unsafe { chosen.Select() };
        let taken = selected.is_ok() || settles_selected(&chosen);
        // SAFETY: as above.
        let _ = unsafe { expand.Collapse() };
        Ok(taken)
    }

    /// Choose `value` in a list with the keys, as a keyboard user does: the
    /// first item with Home, then the next with Down until the list shows
    /// `value` or stops moving. A Win32 drop-down list takes a choice only
    /// this way: the item that UI Automation selects in its open list falls
    /// back when the list closes.
    fn choose_by_keys(&self, list: &Element, value: &str) -> Result<bool> {
        self.focus(list)?;
        self.key("home")?;
        let mut shown = self.value(list)?;
        for _ in 0..500 {
            if shown == value {
                return Ok(true);
            }
            self.key("down")?;
            let next = poll(Duration::from_secs(2), || {
                self.value(list).ok().filter(|v| *v != shown)
            });
            match next {
                Some(next) => shown = next,
                None => return Ok(false),
            }
        }
        Ok(false)
    }

    /// Set a combo box to `value`: type it into one that takes text, or
    /// else choose the item that reads `value`. The value that the box shows
    /// afterwards is the proof, so each way is checked before the next.
    fn set_choice(&self, e: &Element, value: &str) -> Result<()> {
        let el = &e.raw.0;
        let shows = |want: &str| self.value(e).is_ok_and(|v| v == want);
        if let Some(p) = pattern::<IUIAutomationValuePattern>(el, UIA_ValuePatternId)
            // SAFETY: a COM call on a pattern of the element.
            && unsafe { p.CurrentIsReadOnly() }.is_ok_and(|b| !b.as_bool())
            // SAFETY: as above.
            && unsafe { p.SetValue(&BSTR::from(value)) }.is_ok()
            && shows(value)
        {
            return Ok(());
        }
        // A box that a person types into holds a text field of its own, as
        // the File name box of a file picker does: the text goes there.
        if let Ok(fields) = self.condition(
            UIA_ControlTypePropertyId,
            VARIANT::from(UIA_EditControlTypeId.0),
        ) && let Ok(Some(field)) = find_first(el, TreeScope_Descendants, &fields)
            && let Some(p) = pattern::<IUIAutomationValuePattern>(&field, UIA_ValuePatternId)
            // SAFETY: a COM call on a pattern of the field.
            && unsafe { p.SetValue(&BSTR::from(value)) }.is_ok()
            // SAFETY: as above.
            && unsafe { p.CurrentValue() }.is_ok_and(|v| v == value)
        {
            return Ok(());
        }
        // An item that UI Automation selected is chosen, even when the list
        // does not show its name a moment later: choosing the language
        // "跟随系统" (System) turns the app to the system's language, and the
        // list then names that item "System" (settings, 2026-11-16). Typing
        // the name instead would fail on any script but Latin. The step
        // after this one checks what the choice did.
        if self.choose(el, value)? {
            let _ = poll(Duration::from_secs(1), || shows(value).then_some(()));
            return Ok(());
        }
        if self.choose_by_keys(e, value)? {
            return Ok(());
        }
        Err(DriveError::Action(
            e.id.clone(),
            format!("the list has no item {value:?}"),
        ))
    }

    /// Whether the window in front of every other belongs to the app.
    fn owns_the_front(&self) -> bool {
        // SAFETY: plain queries; a null window means that none is in front.
        let front = unsafe { GetForegroundWindow() };
        if front.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        // SAFETY: `pid` outlives the call.
        unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        i64::from(pid) == i64::from(self.pid)
    }

    /// Bring the app's front window before every other, because Windows
    /// sends typed keys only to the front window. Windows lets a program put
    /// another program's window in front only in some cases; a thread that
    /// shares the input of the front window's thread may, and so may UI
    /// Automation's own focus call.
    fn bring_to_front(&self) {
        if self.owns_the_front() {
            return;
        }
        let Some((window, hwnd)) = self
            .windows()
            .unwrap_or_default()
            .into_iter()
            .find_map(|w| window_handle(&w).map(|h| (w, h)))
        else {
            return;
        };
        // SAFETY: plain calls with a window handle; a stale one is refused.
        let _ = unsafe { SetForegroundWindow(hwnd) };
        if self.owns_the_front() {
            return;
        }
        // Windows lets the program that made the last input bring a window
        // to the front. A pointer move of no distance is such an input, and
        // a person sees nothing of it.
        let still = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: MOUSEEVENTF_MOVE,
                    ..Default::default()
                },
            },
        };
        eprintln!(
            "driver's own input: a pointer move of no distance, to bring the app's window to the front"
        );
        // SAFETY: one mouse input of the size given; then a plain call.
        unsafe {
            SendInput(&[still], std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
        }
        if self.owns_the_front() {
            return;
        }
        // A press and release of Alt lifts the lock that Windows keeps on
        // the front window, as it does for a person who switches windows.
        let alt = [
            key_input(VK_MENU, false, false),
            key_input(VK_MENU, false, true),
        ];
        eprintln!("driver's own key: Alt, to bring the app's window to the front");
        // SAFETY: two keyboard inputs of the size given; then a plain call.
        unsafe {
            SendInput(&alt, std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
        }
        if self.owns_the_front() {
            return;
        }
        // SAFETY: plain queries and calls; the input is detached again below.
        unsafe {
            let front = GetForegroundWindow();
            let theirs = GetWindowThreadProcessId(front, None);
            let ours = GetCurrentThreadId();
            let attached = theirs != 0 && AttachThreadInput(ours, theirs, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(ours, theirs, false);
            }
        }
        if !self.owns_the_front() {
            // SAFETY: a COM call on the app's window.
            let _ = unsafe { window.SetFocus() };
        }
    }

    /// The window of the app whose thread is in a menu of the window's own
    /// (Win32 menu mode), if it is: the window that owns that menu.
    fn window_in_its_own_menu(&self) -> Option<HWND> {
        let hwnd = self
            .windows()
            .ok()?
            .into_iter()
            .find_map(|w| window_handle(&w))?;
        // SAFETY: a plain query; a stale window gives thread 0.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, None) };
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` outlives the call and carries its own size.
        unsafe { GetGUIThreadInfo(thread, &mut info) }.ok()?;
        let in_a_menu =
            info.flags.contains(GUI_INMENUMODE) || info.flags.contains(GUI_SYSTEMMENUMODE);
        in_a_menu.then_some(if info.hwndMenuOwner.is_invalid() {
            hwnd
        } else {
            info.hwndMenuOwner
        })
    }

    /// End the menu of the app's own window when the driver's look through
    /// the app's menus has put the keyboard there.
    ///
    /// The driver opens the menus of the app's menu bar one after another
    /// through UI Automation, and closes each again. Now and then (about
    /// once in thirty looks, and every third time when a field of the
    /// window holds the keyboard) the window then goes into the menu that
    /// Windows gives every window (Win32 menu mode, the state after a press
    /// of Alt alone), though no key was sent. The keyboard stays there: a
    /// sheet that the item then opens stands without it, and Tab moves
    /// nothing (2026-11-28; the thread's state read `GUI_INMENUMODE |
    /// GUI_SYSTEMMENUMODE` right after the Edit menu was opened, with the
    /// focus on the window's `MenuBar`). A person does not open the menus
    /// so, and the state is the driver's to end: it asks the window to
    /// cancel its menu, as Windows itself does when a window loses the
    /// keyboard, and says so.
    fn leave_the_windows_own_menu(&self) {
        let Some(owner) = self.window_in_its_own_menu() else {
            return;
        };
        // SAFETY: a plain call with a window handle; a stale one is refused.
        let asked = unsafe { PostMessageW(Some(owner), WM_CANCELMODE, WPARAM(0), LPARAM(0)) };
        let left = poll(Duration::from_secs(2), || {
            self.window_in_its_own_menu().is_none().then_some(())
        })
        .is_some();
        eprintln!(
            "driver's own message: WM_CANCELMODE to the app's window, which was in its own menu (Win32 menu mode) after the driver's look through the menus{}; {}",
            if asked.is_ok() {
                ""
            } else {
                " (the message was refused)"
            },
            if left {
                "the window left the menu"
            } else {
                "the window is still in the menu"
            }
        );
    }

    /// The control that the app's thread gives the keys to, found through
    /// the window that holds it, while the app is not in front.
    fn thread_focus(&self) -> Option<IUIAutomationElement> {
        let hwnd = self
            .windows()
            .ok()?
            .into_iter()
            .find_map(|w| window_handle(&w))?;
        // SAFETY: a plain query; a stale window gives thread 0.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, None) };
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` outlives the call and carries its own size.
        unsafe { GetGUIThreadInfo(thread, &mut info) }.ok()?;
        if info.hwndFocus.is_invalid() {
            return None;
        }
        // SAFETY: a COM call on the automation object with a window handle.
        element_or_none(unsafe { self.uia.ElementFromHandle(info.hwndFocus) })
            .ok()
            .flatten()
    }

    /// The element of the app that has the keyboard focus, if any.
    fn focused_element(&self) -> Option<IUIAutomationElement> {
        // UI Automation names the control that holds the keyboard of the
        // whole desktop. When the app is not in front, its own focus is the
        // control that its thread gives the keys to, which Windows keeps per
        // thread.
        // SAFETY: a COM call on the automation object.
        element_or_none(unsafe { self.uia.GetFocusedElement() })
            .ok()
            .flatten()
            .filter(|el| process_id(el) == Some(self.pid))
            .or_else(|| self.thread_focus())
    }

    /// When a find begins, and what the driver had spent in its looks then.
    fn begin(&self) -> (Instant, Spent) {
        (Instant::now(), *self.spent.borrow())
    }

    /// Print what the driver spent in its looks since it started the app.
    fn say_spent(&self) {
        let spent = *self.spent.borrow();
        eprintln!(
            "driver's looks in this app: shown {}; menus {}, {} opened; kept {}; closing the menus {}; an open dialog {}; of these, listing the windows {}",
            spent.shown,
            spent.menus,
            spent.opened,
            spent.kept,
            spent.closing,
            spent.dialog,
            spent.listing
        );
    }

    /// Print one line for a look for `id` that began at `started`, as the
    /// other two drivers do. The line says how many looks of each kind the
    /// find made and how long they took. The test harness shows the lines of a test only
    /// when the test fails. For an element that was not found, more lines
    /// say what stands on the screen instead (`say_what_stands`).
    fn say_found(
        &self,
        step: &str,
        id: &str,
        raw: Option<IUIAutomationElement>,
        started: (Instant, Spent),
    ) -> Option<IUIAutomationElement> {
        let looks = self.spent.borrow().since(started.1).of_a_find();
        eprintln!(
            "{step} {id}: {} in {} ms{}",
            if raw.is_some() { "found" } else { "not found" },
            started.0.elapsed().as_millis(),
            if looks.is_empty() {
                String::new()
            } else {
                format!(" ({looks})")
            }
        );
        if raw.is_none() {
            self.say_what_stands();
        }
        raw
    }

    /// Print what a person would see where an element was not found: the
    /// app's top-level windows with their titles, an open dialog, the menus
    /// of the bar that are open, and where the keyboard focus is.
    fn say_what_stands(&self) {
        match self.windows() {
            Ok(windows) if windows.is_empty() => {
                eprintln!("  the app has no window");
            }
            Ok(windows) => {
                for window in &windows {
                    eprintln!(
                        "  window: {} | {:?} | {}",
                        role(window),
                        name(window).unwrap_or_default(),
                        bounds(window).map_or_else(|| "no frame".to_owned(), |f| f.to_string())
                    );
                }
            }
            Err(err) => eprintln!("  the app did not answer for its windows: {err}"),
        }
        match self.open_dialog() {
            Some(dialog) => eprintln!(
                "  a dialog is open: {:?}",
                name(&dialog).unwrap_or_default()
            ),
            None => eprintln!("  no dialog is open"),
        }
        let open: Vec<String> = self
            .menu_bar_items()
            .unwrap_or_default()
            .iter()
            .filter(|menu| {
                pattern::<IUIAutomationExpandCollapsePattern>(menu, UIA_ExpandCollapsePatternId)
                    // SAFETY: a COM call on a pattern of the menu; a failure
                    // comes back as an error.
                    .and_then(|expand| unsafe { expand.CurrentExpandCollapseState() }.ok())
                    .is_some_and(|state| state == ExpandCollapseState_Expanded)
            })
            .filter_map(automation_id)
            .collect();
        if open.is_empty() {
            eprintln!("  no menu of the bar is open");
        } else {
            eprintln!("  open menus: {}", open.join(", "));
        }
        match self.focused() {
            Ok(ids) if !ids.is_empty() => eprintln!("  the focus is in [{}]", ids.join(" in ")),
            _ => eprintln!("  the focus is in no element of the app"),
        }
    }

    /// Press `MENU_QUIT`, opening `MENU_FILE` first when the Quit item shows
    /// only in the open menu.
    fn press_quit(&self) -> Result<()> {
        if self.present(loveletter_ui_ids::MENU_QUIT) != Presence::Found
            && self.present(loveletter_ui_ids::MENU_FILE) == Presence::Found
        {
            let file = self.find(loveletter_ui_ids::MENU_FILE)?;
            self.press(&file)?;
        }
        let quit = self.find(loveletter_ui_ids::MENU_QUIT)?;
        self.press(&quit)
    }
}

impl Driver for WindowsDriver {
    fn launch(bin: &Path, font: Option<&Path>, env: &[(&str, &str)]) -> Result<Self> {
        // The frames come in the screen's own pixels, whatever the scale.
        // SAFETY: a plain call; it fails only when the awareness was set
        // before, which serves as well.
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        // SAFETY: a plain call. When COM was already set up on this thread,
        // the call says so, and that set-up serves as well.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // SAFETY: COM is set up above; the class ids name UI Automation.
        let uia: IUIAutomation = unsafe {
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
        }
        .map_err(|e| DriveError::Other(format!("UI Automation is not available: {e}")))?;
        // A frozen app answers no call. UI Automation gives up on a call
        // after this long, so a probe reports it as unanswered and the
        // scenario's own wait decides.
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            // SAFETY: COM calls on the automation object.
            unsafe {
                let _ = uia2.SetConnectionTimeout(5_000);
                let _ = uia2.SetTransactionTimeout(5_000);
            }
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
        let driver = WindowsDriver {
            pid: i32::try_from(child.id()).unwrap_or(i32::MAX),
            child: RefCell::new(child),
            uia,
            cache: RefCell::new(HashMap::new()),
            acted_at: std::cell::Cell::new(std::time::Instant::now()),
            menu_bars: RefCell::new(Vec::new()),
            spent: RefCell::new(Spent::default()),
            windows_kept: RefCell::new(None),
        };
        let shown = poll(find_timeout(), || {
            driver.windows().ok().filter(|w| !w.is_empty()).map(|_| ())
        });
        if shown.is_none() {
            // An app that never showed a window cannot be quit through its
            // own Quit, and it must not outlive the test.
            let mut child = driver.child.into_inner();
            let _ = child.kill();
            let _ = child.wait();
            return Err(DriveError::NoTree(find_timeout()));
        }
        Ok(driver)
    }

    fn find(&self, id: &str) -> Result<Element> {
        let started = self.begin();
        let raw = poll(find_timeout(), || self.lookup(id));
        let raw = self
            .say_found("find", id, raw, started)
            .ok_or_else(|| DriveError::NotFound(id.to_owned(), find_timeout()))?;
        Ok(Element {
            id: id.to_owned(),
            raw: RawElement(raw),
        })
    }

    fn present(&self, id: &str) -> Presence {
        let cached = self.cache.borrow().get(id).cloned();
        if let Some(el) = cached {
            // An element that XAML collapsed keeps its identifier and its
            // parent in the element that was found earlier, though it has
            // left the tree. It has no size then. So an element without a
            // size is looked for again: one that is still there (a line of
            // text that is empty) is found, and a collapsed one is not.
            let alive = self.timed(
                |s| &mut s.kept,
                || {
                    automation_id(&el).as_deref() == Some(id)
                        && self.walker().is_some_and(|w| parent(&w, &el).is_some())
                        && bounds(&el).is_some_and(|frame| frame.width > 0.0 || frame.height > 0.0)
                },
            );
            if alive {
                return Presence::Found;
            }
            self.cache.borrow_mut().remove(id);
        }
        let started = self.begin();
        let presence = match self.search(id) {
            Ok(Some(el)) => {
                self.keep(id, &el);
                Presence::Found
            }
            Ok(None) => Presence::Absent,
            Err(_) => Presence::Unanswered,
        };
        // A probe that a wait repeats says nothing unless it was slow.
        if started.0.elapsed() >= SLOW_PROBE {
            eprintln!(
                "present {id}: {presence:?} in {} ms ({})",
                started.0.elapsed().as_millis(),
                self.spent.borrow().since(started.1).of_a_find()
            );
        }
        presence
    }

    fn find_in_grid(&self, grid: &str, id: &str) -> Result<Element> {
        // A grid that makes only the items on screen changes its tree as it
        // scrolls, so the cache would hand back items that are gone.
        self.invalidate();
        let started = self.begin();
        let raw = poll(find_timeout(), || {
            let grid = self.search(grid).ok().flatten()?;
            self.find_under(&grid, id)
                .or_else(|| self.realize_in(&grid, id))
                .or_else(|| self.page_through(&grid, id))
        });
        let raw = self
            .say_found("find in the grid", id, raw, started)
            .ok_or_else(|| DriveError::NotFound(id.to_owned(), find_timeout()))?;
        Ok(Element {
            id: id.to_owned(),
            raw: RawElement(raw),
        })
    }

    fn press(&self, e: &Element) -> Result<()> {
        let el = &e.raw.0;
        eprintln!("press {}", e.id);

        // The patterns that a screen reader offers as the control's own
        // action, in the order that it offers them: invoke a button, toggle
        // a check box, select an item, open a menu or a list.
        let pressed =
            if let Some(p) = pattern::<IUIAutomationInvokePattern>(el, UIA_InvokePatternId) {
                // SAFETY: a COM call on a pattern of the element; a failure
                // comes back as an error.
                unsafe { p.Invoke() }
            } else if let Some(p) = pattern::<IUIAutomationTogglePattern>(el, UIA_TogglePatternId) {
                // SAFETY: as above.
                unsafe { p.Toggle() }
            } else if let Some(p) =
                pattern::<IUIAutomationSelectionItemPattern>(el, UIA_SelectionItemPatternId)
            {
                // SAFETY: as above.
                unsafe { p.Select() }
            } else if let Some(p) =
                pattern::<IUIAutomationExpandCollapsePattern>(el, UIA_ExpandCollapsePatternId)
            {
                // SAFETY: as above.
                let state = unsafe { p.CurrentExpandCollapseState() };
                if state.is_ok_and(|s| s == ExpandCollapseState_Collapsed) {
                    // SAFETY: as above.
                    unsafe { p.Expand() }
                } else {
                    // SAFETY: as above.
                    unsafe { p.Collapse() }
                }
            } else if let Some(p) =
                pattern::<IUIAutomationLegacyIAccessiblePattern>(el, UIA_LegacyIAccessiblePatternId)
            {
                // SAFETY: as above.
                unsafe { p.DoDefaultAction() }
            } else {
                self.invalidate();
                return Err(DriveError::Action(
                    e.id.clone(),
                    "the element offers no action to press".into(),
                ));
            };
        self.invalidate();
        // The look for a menu item may have left the window in its own
        // menu. The press has closed the app's menu, and what it opened
        // must get the keyboard as it does after a person's press.
        self.leave_the_windows_own_menu();
        match pressed {
            Ok(()) => Ok(()),
            // UI Automation waits for the app to answer the press, and gives
            // up after a while with this code. The press itself has arrived:
            // the app is busy with what the press started. On 2026-11-24 a
            // press of Open Glyph ended so after 17 s, and the tree printed
            // with the failure already held the glyph's editor. So a late
            // answer counts as a press, and the next step of the scenario
            // says whether the press did what it should.
            Err(err) if err.code().0 == ANSWERED_TOO_LATE => Ok(()),
            Err(err) => Err(DriveError::Action(
                e.id.clone(),
                format!("press failed: {err}"),
            )),
        }
    }

    fn drag(&self, e: &Element, dx: f64, dy: f64) -> Result<()> {
        self.close_menus();
        // The window under the pointer takes the drag, so the app's window
        // comes to the front first. The frames are in the screen's own
        // pixels, as the pointer is.
        let frame = bounds(&e.raw.0).ok_or_else(|| {
            DriveError::Action(e.id.clone(), "it has no place on screen to drag".into())
        })?;
        self.bring_to_front();
        let (x, y) = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
        let at = |t: f64| ((x + dx * t).round() as i32, (y + dy * t).round() as i32);
        let button = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let (x0, y0) = at(0.0);
        // SAFETY: plain calls: the pointer moves, and one mouse input of the
        // size given presses the left button.
        unsafe {
            SetCursorPos(x0, y0)
                .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
            SendInput(
                &[button(MOUSEEVENTF_LEFTDOWN)],
                std::mem::size_of::<INPUT>() as i32,
            );
        }
        // A person's drag passes through the points between, and so does
        // this one, so the app sees the move as it happens.
        for step in 1..=10 {
            std::thread::sleep(Duration::from_millis(15));
            let (x, y) = at(f64::from(step) / 10.0);
            // SAFETY: a plain call that moves the pointer.
            let _ = unsafe { SetCursorPos(x, y) };
        }
        std::thread::sleep(Duration::from_millis(15));
        // SAFETY: one mouse input of the size given lets the button go.
        unsafe {
            SendInput(
                &[button(MOUSEEVENTF_LEFTUP)],
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        self.invalidate();
        Ok(())
    }

    fn right_click(&self, e: &Element) -> Result<()> {
        self.close_menus();
        // A Win32 control asks for its menu with WM_CONTEXTMENU at no place
        // (-1, -1), the message that Shift+F10 sends it; UI Automation's own
        // call answers yes for such a control and sends nothing.
        if let Some(hwnd) = window_handle(&e.raw.0) {
            // SAFETY: a message posted to a window, which a stale handle
            // refuses.
            let posted = unsafe {
                PostMessageW(
                    Some(hwnd),
                    WM_CONTEXTMENU,
                    WPARAM(hwnd.0 as usize),
                    LPARAM(-1),
                )
            };
            self.invalidate();
            return posted
                .map_err(|err| DriveError::Action(e.id.clone(), format!("WM_CONTEXTMENU: {err}")));
        }
        // The menu may belong to an element above the one that the scenario
        // found, as the menu of a cell belongs to the cell and not to its
        // label. Walk up until an element opens its menu.
        let walker = self.walker();
        let mut current = Some(e.raw.0.clone());
        for _ in 0..6 {
            let Some(el) = current else {
                break;
            };
            if let Ok(el3) = el.cast::<IUIAutomationElement3>()
                // SAFETY: a COM call on the element; one without a menu
                // answers with an error, the sign to climb further.
                && unsafe { el3.ShowContextMenu() }.is_ok()
            {
                self.invalidate();
                return Ok(());
            }
            current = walker.as_ref().and_then(|w| parent(w, &el));
        }
        // Shift+F10 opens the context menu of the focused control on every
        // Windows control, as the Menu key does.
        self.focus(e)?;
        self.key("shift+f10")
    }

    fn clipboard(&self) -> Result<String> {
        // Another program may hold the clipboard for a moment.
        // SAFETY: a plain call; the clipboard is closed below.
        poll(Duration::from_secs(2), || {
            unsafe { OpenClipboard(None) }.ok()
        })
        .ok_or_else(|| DriveError::Other("another program holds the clipboard".into()))?;
        let text = clipboard_text();
        // SAFETY: close the clipboard that was opened above.
        let _ = unsafe { CloseClipboard() };
        text
    }

    fn set_value(&self, e: &Element, value: &str) -> Result<()> {
        eprintln!("set {} to {value:?}", e.id);
        self.close_menus();
        let el = &e.raw.0;
        let kind = control_type(el);
        let range = || pattern::<IUIAutomationRangeValuePattern>(el, UIA_RangeValuePatternId);
        let set_number = |p: IUIAutomationRangeValuePattern| {
            let n = value.trim().parse::<f64>().map_err(|_| {
                DriveError::Action(e.id.clone(), format!("{value:?} is not a number"))
            })?;
            // SAFETY: a COM call on a pattern of the element.
            unsafe { p.SetValue(n) }
                .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))
        };
        let set = if kind == Some(UIA_ComboBoxControlTypeId) {
            self.set_choice(e, value)
        } else if matches!(kind, Some(k) if k == UIA_SliderControlTypeId || k == UIA_SpinnerControlTypeId)
            && let Some(p) = range()
        {
            set_number(p)
        } else if let Some(p) = pattern::<IUIAutomationValuePattern>(el, UIA_ValuePatternId) {
            // SAFETY: a COM call on a pattern of the element.
            unsafe { p.SetValue(&BSTR::from(value)) }
                .map_err(|err| DriveError::Action(e.id.clone(), format!("SetValue failed: {err}")))
        } else if let Some(p) = range() {
            set_number(p)
        } else {
            Err(DriveError::Action(
                e.id.clone(),
                format!("the element takes no value, and has no item {value:?}"),
            ))
        };
        self.invalidate();
        set
    }

    fn value(&self, e: &Element) -> Result<String> {
        let el = &e.raw.0;
        if let Some(p) = pattern::<IUIAutomationValuePattern>(el, UIA_ValuePatternId)
            // SAFETY: a COM call on a pattern of the element.
            && let Ok(v) = unsafe { p.CurrentValue() }
        {
            return Ok(v.to_string());
        }
        // A list to choose from that has no value of its own reads as the
        // item chosen in it.
        if let Some(p) = pattern::<IUIAutomationSelectionPattern>(el, UIA_SelectionPatternId)
            // SAFETY: as above.
            && let Ok(chosen) = unsafe { p.GetCurrentSelection() }
            && let Some(first) = elements(&chosen).first()
        {
            return Ok(name(first).unwrap_or_default());
        }
        if let Some(p) = pattern::<IUIAutomationRangeValuePattern>(el, UIA_RangeValuePatternId)
            // SAFETY: as above.
            && let Ok(v) = unsafe { p.CurrentValue() }
        {
            return Ok(number(v));
        }
        // A label's text, and a button's caption, are its name.
        name(el).ok_or_else(|| DriveError::NoAttribute {
            id: e.id.clone(),
            what: "Value or Name".into(),
        })
    }

    fn heard(&self, e: &Element) -> Result<String> {
        Ok(said(&e.raw.0).join("\n"))
    }

    fn enabled(&self, e: &Element) -> Result<bool> {
        is_enabled(&e.raw.0).ok_or_else(|| DriveError::NoAttribute {
            id: e.id.clone(),
            what: "IsEnabled".into(),
        })
    }

    fn frame(&self, e: &Element) -> Result<Frame> {
        bounds(&e.raw.0).ok_or_else(|| DriveError::NoAttribute {
            id: e.id.clone(),
            what: "BoundingRectangle".into(),
        })
    }

    fn frames(&self, window: &Element, ids: &[&str]) -> Result<Vec<(String, Frame)>> {
        // One query for every element that carries one of the ids. An
        // element that cannot be seen (hidden, or scrolled out of view) is
        // left out, and one in a scrolled view counts only as far as each
        // view above it shows it.
        let Some((first, rest)) = ids.split_first() else {
            return Ok(Vec::new());
        };
        let fail = |e: ::windows::core::Error| DriveError::Other(e.to_string());
        let mut any = self
            .condition(UIA_AutomationIdPropertyId, VARIANT::from(*first))
            .map_err(fail)?;
        for id in rest {
            let one = self
                .condition(UIA_AutomationIdPropertyId, VARIANT::from(*id))
                .map_err(fail)?;
            // SAFETY: a COM call on the automation object.
            any = unsafe { self.uia.CreateOrCondition(&any, &one) }.map_err(fail)?;
        }
        let found = find_all(&window.raw.0, TreeScope_Descendants, &any).map_err(fail)?;
        let walker = self.walker();
        let window_frame = bounds(&window.raw.0);
        let mut out = Vec::new();
        for el in found {
            let (Some(id), Some(frame)) = (automation_id(&el), bounds(&el)) else {
                continue;
            };
            if is_offscreen(&el) {
                continue;
            }
            let mut clip: Option<Frame> = None;
            let mut above = walker.as_ref().and_then(|w| parent(w, &el));
            for _ in 0..40 {
                let Some(holder) = above else {
                    break;
                };
                if bounds(&holder) == window_frame {
                    break;
                }
                if pattern::<IUIAutomationScrollPattern>(&holder, UIA_ScrollPatternId).is_some()
                    && let Some(view) = bounds(&holder)
                {
                    clip = Some(match clip {
                        Some(c) => c.within(&view).unwrap_or(Frame {
                            width: 0.0,
                            height: 0.0,
                            ..c
                        }),
                        None => view,
                    });
                }
                above = walker.as_ref().and_then(|w| parent(w, &holder));
            }
            if let Some(shown) = crate::clipped(frame, clip) {
                out.push((id, shown));
            }
        }
        Ok(out)
    }

    fn resize(&self, window: &Element, width: f64, height: f64) -> Result<()> {
        let transform =
            pattern::<IUIAutomationTransformPattern>(&window.raw.0, UIA_TransformPatternId)
                .or_else(|| {
                    pattern::<IUIAutomationTransformPattern>(
                        &self.window_of(&window.raw.0),
                        UIA_TransformPatternId,
                    )
                })
                .ok_or_else(|| {
                    DriveError::Action(window.id.clone(), "the window cannot be resized".into())
                })?;
        // UI Automation refuses a size that would take the window past the
        // screen's edge from where it stands (980 px from 48 px in, on the
        // VM's screen of 1024): a person moves such a window first, and so
        // does the driver.
        // SAFETY: a COM call on a pattern of the window.
        let movable = unsafe { transform.CurrentCanMove() }.is_ok_and(|b| b.as_bool());
        if movable {
            // SAFETY: as above.
            let _ = unsafe { transform.Move(0.0, 0.0) };
        }
        // SAFETY: a COM call on a pattern of the window.
        let resized = unsafe { transform.Resize(width, height) };
        self.invalidate();
        resized
            .map_err(|e| DriveError::Action(window.id.clone(), format!("Resize failed: {e}")))?;
        // UI Automation keeps a window within the screen, and on the VM's
        // screen of 1024 a window asked to be 980 wide stayed at 804
        // (window_frame, 2026-11-16). Windows itself sizes it as asked, as a
        // person who drags its corner and its title gets it.
        let top = self.window_of(&window.raw.0);
        let short = bounds(&top).is_some_and(|f| f.width + 2.0 < width || f.height + 2.0 < height);
        if short && let Some(hwnd) = window_handle(&top) {
            // SAFETY: a plain call on a window handle; a stale one is refused.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    width.round() as i32,
                    height.round() as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            self.invalidate();
        }
        Ok(())
    }

    fn select_named(&self, within: &Element, name: &str) -> Result<()> {
        self.invalidate();
        let named = self
            .condition(UIA_NamePropertyId, VARIANT::from(name))
            .map_err(|e| DriveError::Other(e.to_string()))?;
        // The name may be on the item or on a text inside it, and the item
        // is what a list selects. So the driver takes the first element of
        // that name that offers the selection, or whose parent offers it.
        let walker = self.walker();
        let item = poll(find_timeout(), || {
            find_all(&within.raw.0, TreeScope_Descendants, &named)
                .unwrap_or_default()
                .into_iter()
                .find_map(|el| {
                    let above = walker.as_ref().and_then(|w| parent(w, &el));
                    [Some(el), above].into_iter().flatten().find_map(|el| {
                        pattern::<IUIAutomationSelectionItemPattern>(
                            &el,
                            UIA_SelectionItemPatternId,
                        )
                    })
                })
        })
        .ok_or_else(|| DriveError::NotFound(format!("the item {name:?}"), find_timeout()))?;
        // SAFETY: a COM call on a pattern of the item; a failure comes back
        // as an error.
        let selected = unsafe { item.Select() };
        self.invalidate();
        selected.map_err(|e| DriveError::Action(name.to_owned(), format!("Select failed: {e}")))
    }

    fn focus(&self, e: &Element) -> Result<()> {
        self.close_menus();
        // The keyboard focus is in the window in front, so a control of a
        // window behind it cannot take it.
        self.bring_to_front();
        // A window that has just come to the front gives the keys to itself
        // as it takes them, which can undo a focus set a moment before. So
        // the driver sets the focus again until it holds, for two seconds at
        // most, and leaves the verdict to the step that checks it.
        let started = std::time::Instant::now();
        let focused = loop {
            // SAFETY: a COM call on the element.
            let set = unsafe { e.raw.0.SetFocus() };
            if set.is_err() || started.elapsed() > Duration::from_secs(2) {
                break set;
            }
            std::thread::sleep(Duration::from_millis(100));
            if self.focused().is_ok_and(|ids| ids.contains(&e.id)) {
                break set;
            }
        };
        self.invalidate();
        focused.map_err(|err| DriveError::Action(e.id.clone(), format!("SetFocus failed: {err}")))
    }

    fn focused(&self) -> Result<Vec<String>> {
        let Some(focused) = self.focused_element() else {
            return Ok(Vec::new());
        };
        let walker = self.walker();
        let mut ids = Vec::new();
        let mut current = Some(focused);
        for _ in 0..40 {
            // The walk stops at the desktop, which another process owns.
            let Some(el) = current.filter(|el| process_id(el) == Some(self.pid)) else {
                break;
            };
            if let Some(id) = automation_id(&el).filter(|id| !id.is_empty()) {
                ids.push(id);
            }
            current = walker.as_ref().and_then(|w| parent(w, &el));
        }
        Ok(ids)
    }

    fn focus_path(&self) -> Result<FocusPath> {
        let Some(focused) = self.focused_element() else {
            return Ok(FocusPath::default());
        };
        let frame = bounds(&focused);
        let walker = self.walker();
        let mut nodes = Vec::new();
        let mut current = Some(focused);
        for _ in 0..40 {
            // The walk stops at the desktop, which another process owns.
            let Some(el) = current.filter(|el| process_id(el) == Some(self.pid)) else {
                break;
            };
            nodes.push(FocusNode {
                id: automation_id(&el).unwrap_or_default(),
                role: role(&el),
                name: named(&el),
            });
            current = walker.as_ref().and_then(|w| parent(w, &el));
        }
        Ok(FocusPath { nodes, frame })
    }

    fn set_focused(&self, value: &str) -> Result<()> {
        let field = || {
            let el = self.focused_element()?;
            pattern::<IUIAutomationValuePattern>(&el, UIA_ValuePatternId)
                // SAFETY: a COM call on a pattern of the element.
                .and_then(|p| unsafe { p.CurrentIsReadOnly() }.ok())
                .is_some_and(|read_only| !read_only.as_bool())
                .then(|| Element {
                    id: FOCUSED_FIELD.into(),
                    raw: RawElement(el),
                })
        };
        crate::set_until_it_stays(self, field, value)
    }

    fn key(&self, chord: &str) -> Result<()> {
        self.send_chord(chord, 1)
    }

    fn hold_key(&self, chord: &str, presses: u32) -> Result<()> {
        self.send_chord(chord, presses.max(1))
    }

    fn screenshot(&self) -> Result<image::RgbaImage> {
        let window = self.find(loveletter_ui_ids::WINDOW_MAIN)?;
        let own = window_handle(&window.raw.0);
        let outer = window_handle(&self.window_of(&window.raw.0));
        let hwnd = outer
            .or(own)
            .ok_or_else(|| DriveError::Screenshot("the main window has no window handle".into()))?;
        // The picture shows the window as a person sees it, with its title
        // bar. A WinUI app puts the identifier on the content inside the
        // window, so the picture is then cut to the frame that the window
        // shows, not to the content.
        let frame = if own == Some(hwnd) {
            bounds(&window.raw.0)
        } else {
            visible_frame(hwnd).or_else(|| bounds(&window.raw.0))
        };
        capture(hwnd, frame).map_err(DriveError::Screenshot)
    }

    fn quit(self) -> Result<ExitStatus> {
        let pressed = self.press_quit();
        self.say_spent();
        let mut child = self.child.into_inner();
        if let Err(e) = pressed {
            // Quitting through the app is the rule, because that writes the
            // coverage profile. A Quit that cannot be reached is the one case
            // where the app must not outlive the test.
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        crate::wait_graceful(&mut child, QUIT_TIMEOUT)
    }

    fn pid(&self) -> u32 {
        self.child.borrow().id()
    }

    fn tree(&self) -> Result<Vec<TreeNode>> {
        let fail = |e: ::windows::core::Error| DriveError::Other(e.to_string());
        // SAFETY: a COM call on the automation object.
        let every = unsafe { self.uia.CreateTrueCondition() }.map_err(fail)?;
        let mut out = Vec::new();
        for window in self.windows().map_err(fail)? {
            let mut nodes = vec![window.clone()];
            nodes.extend(find_all(&window, TreeScope_Descendants, &every).unwrap_or_default());
            for el in nodes.into_iter().take(20_000) {
                let value = pattern::<IUIAutomationValuePattern>(&el, UIA_ValuePatternId)
                    // SAFETY: a COM call on a pattern of the element.
                    .and_then(|p| unsafe { p.CurrentValue() }.ok())
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                out.push(TreeNode {
                    role: role(&el),
                    id: automation_id(&el).unwrap_or_default(),
                    name: named(&el),
                    value,
                });
            }
        }
        Ok(out)
    }
}

/// Whether an item of a list becomes selected within a second. After a
/// `Select` that reported an error, the selection can land a moment later
/// in a slow build (rebuild, 2026-11-17, measured run).
fn settles_selected(item: &IUIAutomationSelectionItemPattern) -> bool {
    poll(Duration::from_secs(1), || is_selected(item).then_some(())).is_some()
}

/// Whether an item of a list is selected now.
fn is_selected(item: &IUIAutomationSelectionItemPattern) -> bool {
    // SAFETY: a COM call on a pattern of the item.
    unsafe { item.CurrentIsSelected() }.is_ok_and(|b| b.as_bool())
}

impl WindowsDriver {
    /// Send `chord`: its key down `presses` times and up once, with its
    /// modifiers held around it.
    fn send_chord(&self, chord: &str, presses: u32) -> Result<()> {
        self.close_menus();

        let c = Chord::parse(&crate::normalize_chord(chord))?;
        let (vk, extended) =
            virtual_key(&c.key).ok_or_else(|| DriveError::Key(chord.to_owned()))?;
        self.bring_to_front();
        // A dialog takes its keys once the focus is inside it, and the app
        // puts the focus there a moment after the dialog shows; a menu that
        // opened the dialog may take it back first. A person sees the focus
        // arrive before pressing a key, so the driver waits for it too, and
        // sends the key all the same after a while (2026-11-17: Escape went
        // to the window behind delete-glyph-alert and remove-style-alert).
        if let Some(dialog) = self.timed(|s| &mut s.dialog, || self.open_dialog()) {
            let started = std::time::Instant::now();
            let inside = poll(Duration::from_secs(3), || {
                self.focused_element()
                    .filter(|focused| self.lies_in(focused, &dialog))
                    .map(|_| ())
            });
            // Say what the key met, so that a failure after it can be read.
            let name = |el: Option<IUIAutomationElement>| {
                el.and_then(|el| automation_id(&el))
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| "an element without an identifier".to_owned())
            };
            eprintln!(
                "key {chord}: the dialog `{}` is up; the focus {} after {} ms",
                name(Some(dialog.clone())),
                if inside.is_some() {
                    "is inside it".to_owned()
                } else {
                    format!("is still in `{}`", name(self.focused_element()))
                },
                started.elapsed().as_millis()
            );
        }
        // Windows sends typed keys to the window in front: keys sent while
        // another program is there would type into it.
        if !self.owns_the_front() {
            return Err(DriveError::Key(format!(
                "{chord}: the app's window could not come to the front ({})",
                front_window()
            )));
        }
        let modifiers: Vec<(VIRTUAL_KEY, bool)> = [
            (c.ctrl, VK_CONTROL, false),
            (c.alt, VK_MENU, false),
            (c.shift, VK_SHIFT, false),
            (c.cmd, VK_LWIN, true),
        ]
        .into_iter()
        .filter(|(on, _, _)| *on)
        .map(|(_, vk, extended)| (vk, extended))
        .collect();
        let mut first: Vec<INPUT> = modifiers
            .iter()
            .map(|&(vk, ext)| key_input(vk, ext, false))
            .collect();
        first.push(key_input(vk, extended, false));
        let mut last = vec![key_input(vk, extended, true)];
        last.extend(
            modifiers
                .iter()
                .rev()
                .map(|&(vk, ext)| key_input(vk, ext, true)),
        );
        // A held key: down once for each press, and up once. Each repeat
        // goes in a call of its own, about as far apart as a keyboard's
        // repeats: ten downs sent in one call reached the WinUI editor as
        // one press (2026-11-23, `held_arrow`).
        let mut batches = vec![first];
        batches.extend((1..presses).map(|_| vec![key_input(vk, extended, false)]));
        if presses <= 1 {
            // A tap goes as one call, as it always did.
            batches[0].extend(last);
        } else {
            batches.push(last);
        }
        let mut result = Ok(());
        for (at, inputs) in batches.iter().enumerate() {
            if at > 0 && presses > 1 {
                std::thread::sleep(Duration::from_millis(33));
            }
            // SAFETY: `inputs` is a slice of keyboard inputs of the size given.
            let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
            if sent as usize != inputs.len() {
                result = Err(DriveError::Key(format!(
                    "{chord}: Windows took {sent} of {} key events; is the desktop locked?",
                    inputs.len()
                )));
                break;
            }
        }
        self.invalidate();
        result
    }
}
