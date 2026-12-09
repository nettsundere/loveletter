//! The Windows App Runtime: the framework package that holds WinUI 3.
//!
//! The app has no package identity, so Windows does not add the runtime to
//! it by itself. The app asks Windows to add the installed package to its
//! own package graph through the Dynamic Dependency API that Windows 11
//! has, as the Windows App SDK's own bootstrapper does on Windows 11. So the
//! app ships no DLL of Microsoft's beside itself: the runtime is Windows'
//! to install and to service. Without the runtime, a dialog in plain words
//! names the download.
//!
//! The runtime's folder is kept too: WinUI's own resources (the controls'
//! templates) are indexed in the `resources.pri` there, and an app without
//! package identity has to name that index to XAML itself (see `app.rs`),
//! where a packaged app would have it beside its own files.

use std::path::PathBuf;
use std::sync::OnceLock;

use windows_core::*;

use crate::bindings::*;

/// The family of the Windows App Runtime 2 framework package.
const FRAMEWORK_FAMILY: PCWSTR = w!("Microsoft.WindowsAppRuntime.2_8wekyb3d8bbwe");

/// The oldest runtime that the app runs with: the release that its bindings
/// come from. An older runtime of the same family loads and shows the
/// window, but it is not the runtime that the app was built and tested
/// against: on 2.2, the app built from 2.6.5 ended inside XAML when a menu
/// opened, with no error that the app could catch. So Windows is asked for
/// this release or a newer one, and a PC without it gets the dialog that
/// names the download.
const MIN_VERSION: u64 = {
    let (major, minor, patch) = crate::runtime_release::BINDINGS_RELEASE;
    ((major as u64) << 48) | ((minor as u64) << 32) | ((patch as u64) << 16)
};

/// The release that the app needs, in words for the dialog: `2.6.5`.
fn release_needed() -> String {
    let (major, minor, patch) = crate::runtime_release::BINDINGS_RELEASE;
    format!("{major}.{minor}.{patch}")
}

/// Where Microsoft offers the runtime's installer.
const DOWNLOAD: PCWSTR = w!("https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads");

/// The folder of the runtime's framework package, once it is in the process.
static FRAMEWORK: OnceLock<PathBuf> = OnceLock::new();

/// Where the runtime's framework package is installed: its DLLs and its
/// `resources.pri`. `None` before [`add_windows_app_runtime`] succeeded.
pub fn framework_folder() -> Option<&'static PathBuf> {
    FRAMEWORK.get()
}

/// Add the installed Windows App Runtime to this process, so that the
/// WinUI classes can be made. On a PC without the runtime, tell the person
/// what to install and return the error.
pub fn add_windows_app_runtime() -> Result<()> {
    match add() {
        Ok(folder) => {
            let _ = FRAMEWORK.set(folder);
            Ok(())
        }
        Err(e) if e.code() == STATEREPOSITORY_E_DEPENDENCY_NOT_RESOLVED => {
            offer_download();
            Err(e)
        }
        Err(e) => {
            crate::app::report(&format!(
                "{}\n{}",
                loveletter_ui_text::tr!("Loveletter could not start."),
                e.message()
            ));
            Err(e)
        }
    }
}

/// Add the framework package to the process and return its folder.
fn add() -> Result<PathBuf> {
    let architecture = if cfg!(target_arch = "aarch64") {
        PackageDependencyProcessorArchitectures_Arm64
    } else {
        PackageDependencyProcessorArchitectures_X64
    };
    let mut dependency_id = PWSTR::null();
    // SAFETY: plain calls into Windows with pointers that outlive them; the
    // strings that Windows hands back are freed below with the process heap
    // that Windows took them from.
    unsafe {
        TryCreatePackageDependency(
            core::ptr::null_mut(),
            FRAMEWORK_FAMILY,
            PACKAGE_VERSION {
                Anonymous: PACKAGE_VERSION_0 {
                    Version: MIN_VERSION,
                },
            },
            architecture | PackageDependencyProcessorArchitectures_Neutral,
            PackageDependencyLifetimeKind_Process,
            PCWSTR::null(),
            0,
            &mut dependency_id,
        )
        .ok()?;
        let mut context: PACKAGEDEPENDENCY_CONTEXT = core::ptr::null_mut();
        let mut full_name = PWSTR::null();
        let added =
            AddPackageDependency(PCWSTR(dependency_id.0), 0, 0, &mut context, &mut full_name);
        // The log names the package that Windows chose, version included, so
        // that a run on an unexpected runtime shows at once.
        if added.is_ok() && !full_name.is_null() {
            crate::log::line(&format!(
                "the runtime is {}",
                full_name.to_string().unwrap_or_default()
            ));
        }
        let folder = added
            .ok()
            .and_then(|()| package_folder(PCWSTR(full_name.0)));
        let heap = GetProcessHeap();
        let _ = HeapFree(heap, 0, dependency_id.0.cast());
        let _ = HeapFree(heap, 0, full_name.0.cast());
        folder
    }
}

/// A Win32 error code as an error.
fn win32_error(code: i32) -> Error {
    Error::from_hresult(HRESULT(((code as u32 & 0xffff) | 0x8007_0000) as i32))
}

/// The folder of the installed package `full_name`.
///
/// # Safety
///
/// `full_name` points at a package full name that Windows wrote.
unsafe fn package_folder(full_name: PCWSTR) -> Result<PathBuf> {
    let mut length: u32 = 0;
    // SAFETY: a plain call that asks for the length; the pointer is valid.
    let asked = unsafe { GetPackagePathByFullName(full_name, &mut length, PWSTR::null()) };
    // ERROR_INSUFFICIENT_BUFFER: the length is set.
    if asked != 122 && asked != 0 {
        return Err(win32_error(asked));
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: the buffer holds `length` units, as asked.
    let got =
        unsafe { GetPackagePathByFullName(full_name, &mut length, PWSTR(buffer.as_mut_ptr())) };
    if got != 0 {
        return Err(win32_error(got));
    }
    let end = buffer.iter().position(|&u| u == 0).unwrap_or(buffer.len());
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
}

/// The dialog for a PC without the runtime: what is missing, and whether
/// to open the download page.
fn offer_download() {
    let text = HSTRING::from(format!(
        "{}\n\n{}",
        loveletter_ui_text::trf!(
            "Loveletter needs the Windows App Runtime {} or newer, which this PC does not have.",
            release_needed()
        ),
        loveletter_ui_text::tr!("Open the download page now?")
    ));
    let caption = HSTRING::from(loveletter_ui_ids::APP_NAME);
    // SAFETY: plain calls with strings that outlive them.
    unsafe {
        let answer = MessageBoxW(
            core::ptr::null_mut(),
            PCWSTR::from_raw(text.as_ptr()),
            PCWSTR::from_raw(caption.as_ptr()),
            (MB_YESNO | MB_ICONERROR) as u32,
        );
        if answer == IDYES {
            ShellExecuteW(
                core::ptr::null_mut(),
                w!("open"),
                DOWNLOAD,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}
