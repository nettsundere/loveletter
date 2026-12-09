//! A small window of Windows' own controls, each with an identifier, for
//! the Windows driver's own scenarios (tests/ui-blackbox/tests/windows_driver.rs).
//! The scenarios prove the driver against this window, apart from the app:
//! finding by identifier, pressing, setting and reading values, the focus
//! and the keys, a drag, the frames, the clipboard, a context menu, a
//! picture, and Quit.
//!
//! UI Automation reads plain Win32 controls through its own proxies, which
//! name a control by its number. So the window gives each control a word
//! identifier through Dynamic Annotation (`IAccPropServices`), as any app of
//! plain Win32 controls can.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "loveletter-test-window is a Windows program: the Windows driver's scenarios drive it"
    );
    std::process::exit(2);
}

/// The window ends by returning from `main`, so that what the program
/// registered to run at its end does run: on Windows `std::process::exit`
/// skips it, and the coverage profile is written there.
#[cfg(windows)]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(u8::try_from(window::run()).unwrap_or(1))
}

#[cfg(windows)]
mod window {
    use std::cell::RefCell;

    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, DEFAULT_GUI_FONT, GetStockObject, HBRUSH};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::Win32::UI::Accessibility::{
        AutomationId_Property_GUID, CAccPropServices, IAccPropServices,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, ReleaseCapture, SetCapture};
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CB_ADDSTRING, CB_SETCURSEL,
        CBN_SELCHANGE, CBS_DROPDOWNLIST, CHILDID_SELF, CW_USEDEFAULT, CreateWindowExW,
        DefWindowProcW, DestroyWindow, DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL, GetClientRect,
        GetMessageW, GetWindowTextW, HMENU, IDC_ARROW, IsDialogMessageW, KillTimer, LB_ADDSTRING,
        LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LoadCursorW, MSG, MoveWindow, OBJID_CLIENT, OBJID_WINDOW,
        PostQuitMessage, RegisterClassW, SW_SHOW, SendMessageW, SetTimer, SetWindowTextW,
        ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_CONTEXTMENU,
        WM_CREATE, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_SETFONT, WM_SIZE, WM_TIMER,
        WNDCLASSW, WS_BORDER, WS_CHILD, WS_EX_CONTROLPARENT, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
        WS_VISIBLE, WS_VSCROLL,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    /// The window's identifier, which the driver looks for as the main window.
    const WINDOW_ID: &str = loveletter_ui_ids::WINDOW_MAIN;
    pub const TITLE: &str = "Loveletter test window";

    /// The controls: identifier, Win32 class, caption, style, number.
    struct Control {
        id: &'static str,
        class: PCWSTR,
        caption: &'static str,
        style: i32,
        number: i32,
    }

    const PRESS: i32 = 101;
    const STATUS: i32 = 102;
    const NAME: i32 = 103;
    const ECHO: i32 = 104;
    const BOLD: i32 = 105;
    const STYLE: i32 = 106;
    const NOT_NOW: i32 = 107;
    const COPY: i32 = 108;
    const WORK: i32 = 109;
    const QUIT: i32 = 110;
    const PANE: i32 = 111;
    const BUSY: i32 = 112;
    const DRAG: i32 = 113;
    const WORK_TIMER: usize = 1;
    pub const COPIED: &str = "copied from the test window";
    const PANE_ITEMS: usize = 60;

    fn controls() -> Vec<Control> {
        let tab = WS_TABSTOP.0 as i32;
        vec![
            Control {
                id: "test-press",
                class: w!("BUTTON"),
                caption: "Press me",
                style: BS_PUSHBUTTON | tab,
                number: PRESS,
            },
            Control {
                id: "test-status",
                class: w!("STATIC"),
                caption: "Not pressed yet",
                style: 0,
                number: STATUS,
            },
            Control {
                id: "test-name",
                class: w!("EDIT"),
                caption: "",
                style: ES_AUTOHSCROLL | WS_BORDER.0 as i32 | tab,
                number: NAME,
            },
            Control {
                id: "test-echo",
                class: w!("STATIC"),
                caption: "Typed: ",
                style: 0,
                number: ECHO,
            },
            Control {
                id: "test-bold",
                class: w!("BUTTON"),
                caption: "Bold",
                style: BS_AUTOCHECKBOX | tab,
                number: BOLD,
            },
            Control {
                id: "test-style",
                class: w!("COMBOBOX"),
                caption: "",
                style: CBS_DROPDOWNLIST | tab,
                number: STYLE,
            },
            Control {
                id: "test-not-now",
                class: w!("BUTTON"),
                caption: "Not now",
                style: BS_PUSHBUTTON | tab,
                number: NOT_NOW,
            },
            Control {
                id: "test-copy",
                class: w!("BUTTON"),
                caption: "Copy",
                style: BS_PUSHBUTTON | tab,
                number: COPY,
            },
            Control {
                id: "test-work",
                class: w!("BUTTON"),
                caption: "Work",
                style: BS_PUSHBUTTON | tab,
                number: WORK,
            },
            Control {
                id: loveletter_ui_ids::MENU_QUIT,
                class: w!("BUTTON"),
                caption: "Quit",
                style: BS_PUSHBUTTON | tab,
                number: QUIT,
            },
            // A label lets the mouse through to the window, which reports
            // how far a press moved before its release.
            Control {
                id: "test-drag",
                class: w!("STATIC"),
                caption: "Drag here",
                style: 0,
                number: DRAG,
            },
            Control {
                id: loveletter_ui_ids::GLYPH_LIST,
                class: w!("LISTBOX"),
                caption: "",
                style: LBS_NOTIFY
                    | LBS_NOINTEGRALHEIGHT
                    | WS_VSCROLL.0 as i32
                    | WS_BORDER.0 as i32
                    | tab,
                number: PANE,
            },
        ]
    }

    #[derive(Default)]
    struct State {
        main: HWND,
        made: Vec<(i32, HWND)>,
        presses: u32,
        /// Where the left button went down, in the window's own pixels.
        drag_from: Option<(i32, i32)>,
        props: Option<IAccPropServices>,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    fn control(number: i32) -> Option<HWND> {
        STATE.with(|s| {
            s.borrow()
                .made
                .iter()
                .find(|(n, _)| *n == number)
                .map(|(_, h)| *h)
        })
    }

    fn set_text(number: i32, text: &str) {
        if let Some(hwnd) = control(number) {
            // SAFETY: a window of this thread; a stale one is refused.
            let _ = unsafe { SetWindowTextW(hwnd, &HSTRING::from(text)) };
        }
    }

    fn text_of(hwnd: HWND) -> String {
        let mut buffer = [0u16; 512];
        // SAFETY: the buffer outlives the call, which writes at most its length.
        let n = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        String::from_utf16_lossy(&buffer[..usize::try_from(n).unwrap_or(0)])
    }

    /// Give `hwnd` (or, with `child`, one of its items) the identifier `id`
    /// that UI Automation reports as its AutomationId.
    fn name_for_tests(hwnd: HWND, object: i32, child: u32, id: &str) {
        STATE.with(|s| {
            if let Some(props) = &s.borrow().props {
                // SAFETY: a COM call on the annotation service, with a window
                // of this thread.
                let _ = unsafe {
                    props.SetHwndPropStr(
                        hwnd,
                        object as u32,
                        child,
                        AutomationId_Property_GUID,
                        &HSTRING::from(id),
                    )
                };
            }
        });
    }

    fn make(parent: HWND, c: &Control) -> Option<HWND> {
        let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | c.style as u32);
        // SAFETY: a child window of `parent` with a class that Windows provides.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                c.class,
                &HSTRING::from(c.caption),
                style,
                0,
                0,
                10,
                10,
                Some(parent),
                Some(HMENU(c.number as isize as *mut _)),
                None,
                None,
            )
        }
        .ok()?;
        // SAFETY: the system's font for dialogs, on a window of this thread.
        unsafe {
            let font = GetStockObject(DEFAULT_GUI_FONT);
            SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
        name_for_tests(hwnd, OBJID_CLIENT.0, CHILDID_SELF, c.id);
        Some(hwnd)
    }

    fn create_controls(main: HWND) {
        for c in controls() {
            if let Some(hwnd) = make(main, &c) {
                STATE.with(|s| s.borrow_mut().made.push((c.number, hwnd)));
            }
        }
        if let Some(style) = control(STYLE) {
            for item in ["Regular", "Bold", "Italic"] {
                // SAFETY: a message to a window of this thread, with a string that outlives it.
                unsafe {
                    SendMessageW(
                        style,
                        CB_ADDSTRING,
                        None,
                        Some(LPARAM(HSTRING::from(item).as_ptr() as isize)),
                    )
                };
            }
            // SAFETY: as above.
            unsafe { SendMessageW(style, CB_SETCURSEL, Some(WPARAM(0)), None) };
        }
        if let Some(pane) = control(PANE) {
            for i in 0..PANE_ITEMS {
                let item = HSTRING::from(format!("Item {i}"));
                // SAFETY: as above.
                unsafe {
                    SendMessageW(
                        pane,
                        LB_ADDSTRING,
                        None,
                        Some(LPARAM(item.as_ptr() as isize)),
                    )
                };
                name_for_tests(
                    pane,
                    OBJID_CLIENT.0,
                    i as u32 + 1,
                    &format!("pane-item-{i}"),
                );
            }
        }
        if let Some(not_now) = control(NOT_NOW) {
            // SAFETY: a window of this thread.
            let _ = unsafe { EnableWindow(not_now, false) };
        }
    }

    /// Lay the controls out in the client area: a column of rows on the
    /// left, and the list as a pane along the right edge.
    fn lay_out(main: HWND) {
        let mut r = RECT::default();
        // SAFETY: `r` outlives the call.
        if unsafe { GetClientRect(main, &mut r) }.is_err() {
            return;
        }
        let (width, height) = (r.right, r.bottom);
        let margin = 12;
        let column = (width * 55 / 100 - margin).max(120);
        let row = 28;
        let gap = 8;
        let place = |number: i32, x: i32, y: i32, w: i32, h: i32| {
            if let Some(hwnd) = control(number) {
                // SAFETY: a window of this thread.
                let _ = unsafe { MoveWindow(hwnd, x, y, w.max(1), h.max(1), true) };
            }
        };
        let y = |i: i32| margin + i * (row + gap);
        place(PRESS, margin, y(0), 110, row);
        place(STATUS, margin + 120, y(0) + 6, column - 120, row - 6);
        place(NAME, margin, y(1), column, row);
        place(ECHO, margin, y(2) + 6, column, row - 6);
        place(BOLD, margin, y(3), column, row);
        place(STYLE, margin, y(4), column, row * 5);
        place(NOT_NOW, margin, y(5), 110, row);
        place(COPY, margin + 120, y(5), 110, row);
        place(WORK, margin, y(6), 110, row);
        place(BUSY, margin + 120, y(6) + 6, column - 120, row - 6);
        place(QUIT, margin, y(7), 110, row);
        place(DRAG, margin, y(8), 110, row);
        let pane_x = width * 60 / 100;
        place(
            PANE,
            pane_x,
            margin,
            width - pane_x - margin,
            height - 2 * margin,
        );
    }

    /// Put `text` on the clipboard, as Copy does.
    fn copy(owner: HWND, text: &str) -> bool {
        let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: the clipboard is opened for this window and closed below;
        // the memory block holds the text with its end mark, and after
        // SetClipboardData the clipboard owns it.
        unsafe {
            if OpenClipboard(Some(owner)).is_err() {
                return false;
            }
            let _ = EmptyClipboard();
            let mut done = false;
            if let Ok(block) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
                let at = GlobalLock(block).cast::<u16>();
                if !at.is_null() {
                    std::ptr::copy_nonoverlapping(units.as_ptr(), at, units.len());
                    let _ = GlobalUnlock(block);
                    done = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(block.0)))
                        .is_ok();
                }
            }
            let _ = CloseClipboard();
            done
        }
    }

    fn command(main: HWND, number: i32, notice: u32, from: HWND) {
        match (number, notice) {
            (PRESS, BN_CLICKED) => {
                let n = STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.presses += 1;
                    s.presses
                });
                set_text(
                    STATUS,
                    &if n == 1 {
                        "Pressed once".to_owned()
                    } else {
                        format!("Pressed {n} times")
                    },
                );
            }
            (NAME, EN_CHANGE) => set_text(ECHO, &format!("Typed: {}", text_of(from))),
            (BOLD, BN_CLICKED) => {
                // SAFETY: a message to a window of this thread.
                let on = unsafe { SendMessageW(from, BM_GETCHECK, None, None) }.0 == 1;
                set_text(STATUS, if on { "Bold on" } else { "Bold off" });
            }
            (STYLE, CBN_SELCHANGE) => set_text(STATUS, &format!("Style: {}", text_of(from))),
            (COPY, BN_CLICKED) => set_text(
                STATUS,
                if copy(main, COPIED) {
                    "Copied"
                } else {
                    "Copy failed"
                },
            ),
            (WORK, BN_CLICKED) => {
                // A line that shows while the work runs, as the app's progress line does.
                if control(BUSY).is_none() {
                    let busy = Control {
                        id: "test-busy",
                        class: w!("STATIC"),
                        caption: "Working…",
                        style: 0,
                        number: BUSY,
                    };
                    if let Some(hwnd) = make(main, &busy) {
                        STATE.with(|s| s.borrow_mut().made.push((BUSY, hwnd)));
                    }
                    lay_out(main);
                }
                // SAFETY: a timer of this window.
                unsafe { SetTimer(Some(main), WORK_TIMER, 1500, None) };
            }
            (QUIT, BN_CLICKED) => {
                // SAFETY: the main window of this thread.
                let _ = unsafe { DestroyWindow(main) };
            }
            _ => {}
        }
    }

    /// The point that a mouse message carries, in the window's own pixels.
    fn point_of(lparam: LPARAM) -> (i32, i32) {
        let x = i32::from((lparam.0 & 0xffff) as u16 as i16);
        let y = i32::from(((lparam.0 >> 16) & 0xffff) as u16 as i16);
        (x, y)
    }

    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_CREATE => {
                STATE.with(|s| s.borrow_mut().main = hwnd);
                name_for_tests(hwnd, OBJID_WINDOW.0, CHILDID_SELF, WINDOW_ID);
                name_for_tests(hwnd, OBJID_CLIENT.0, CHILDID_SELF, WINDOW_ID);
                create_controls(hwnd);
                lay_out(hwnd);
                LRESULT(0)
            }
            WM_SIZE => {
                lay_out(hwnd);
                LRESULT(0)
            }
            WM_COMMAND => {
                let number = (wparam.0 & 0xffff) as i32;
                let notice = ((wparam.0 >> 16) & 0xffff) as u32;
                command(hwnd, number, notice, HWND(lparam.0 as *mut _));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                STATE.with(|s| s.borrow_mut().drag_from = Some(point_of(lparam)));
                // SAFETY: the window of this thread takes the mouse until the
                // button goes up.
                unsafe { SetCapture(hwnd) };
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let from = STATE.with(|s| s.borrow_mut().drag_from.take());
                // SAFETY: a plain call.
                let _ = unsafe { ReleaseCapture() };
                if let Some((x, y)) = from {
                    let (to_x, to_y) = point_of(lparam);
                    set_text(STATUS, &format!("Dragged {}, {}", to_x - x, to_y - y));
                }
                LRESULT(0)
            }
            WM_CONTEXTMENU => {
                // The control that the menu was asked for, as a right-click
                // or Shift+F10 on it asks.
                let on = HWND(wparam.0 as *mut _);
                set_text(STATUS, &format!("Menu for {}", text_of(on)));
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == WORK_TIMER => {
                // SAFETY: the timer and the line of this window.
                unsafe {
                    let _ = KillTimer(Some(hwnd), WORK_TIMER);
                    if let Some(busy) = control(BUSY) {
                        let _ = DestroyWindow(busy);
                    }
                }
                STATE.with(|s| s.borrow_mut().made.retain(|(n, _)| *n != BUSY));
                set_text(STATUS, "Work done");
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: a plain call.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            // SAFETY: the default handling of every other message.
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }

    pub fn run() -> i32 {
        // SAFETY: a plain call on this thread, which runs the window.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // SAFETY: COM is set up above; the class id names the annotation service.
        let props: Option<IAccPropServices> =
            unsafe { CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER) }.ok();
        STATE.with(|s| s.borrow_mut().props = props);
        // SAFETY: the module of this program.
        let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
            return 1;
        };
        let class = w!("LoveletterTestWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: class,
            // SAFETY: the system's arrow.
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as isize as *mut _),
            ..Default::default()
        };
        // SAFETY: the class lives as long as the program.
        if unsafe { RegisterClassW(&wc) } == 0 {
            return 1;
        }
        // SAFETY: the window of this program's class.
        let Ok(main) = (unsafe {
            CreateWindowExW(
                WS_EX_CONTROLPARENT,
                class,
                &HSTRING::from(TITLE),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                640,
                480,
                None,
                None,
                Some(module.into()),
                None,
            )
        }) else {
            return 1;
        };
        // SAFETY: the window made above.
        let _ = unsafe { ShowWindow(main, SW_SHOW) };
        let mut msg = MSG::default();
        // SAFETY: the message loop of this thread; Tab moves between the
        // controls as in a dialog.
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if !IsDialogMessageW(main, &msg).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        0
    }
}
