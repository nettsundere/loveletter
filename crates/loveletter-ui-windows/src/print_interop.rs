//! Windows' print dialog for a desktop window. A desktop app reaches the
//! print manager through `IPrintManagerInterop`, a COM interface that the
//! WinRT metadata does not describe (it lives in `printmanagerinterop.h`),
//! so this module declares it as the header does.

use std::ffi::c_void;

use windows_core::{GUID, HRESULT, IInspectable, Interface, Result};

use crate::bindings::PrintManager;

windows_core::imp::define_interface!(
    IPrintManagerInterop,
    IPrintManagerInterop_Vtbl,
    0xc5435a42_8d43_4e7b_a68a_ef311e392087
);
windows_core::imp::interface_hierarchy!(IPrintManagerInterop, windows_core::IUnknown, IInspectable);

/// The interface's methods, in the header's order, after IInspectable's.
#[repr(C)]
#[allow(non_snake_case, missing_debug_implementations)]
pub struct IPrintManagerInterop_Vtbl {
    base__: windows_core::IInspectable_Vtbl,
    GetForWindow: unsafe extern "system" fn(
        this: *mut c_void,
        window: *mut c_void,
        riid: *const GUID,
        result: *mut *mut c_void,
    ) -> HRESULT,
    ShowPrintUIForWindowAsync: unsafe extern "system" fn(
        this: *mut c_void,
        window: *mut c_void,
        riid: *const GUID,
        result: *mut *mut c_void,
    ) -> HRESULT,
}

/// The interop interface, from the print manager's activation factory.
fn interop() -> Result<IPrintManagerInterop> {
    windows_core::factory::<PrintManager, IPrintManagerInterop>()
}

/// The print manager of the window whose handle is `window`.
pub fn manager_for(window: isize) -> Result<PrintManager> {
    let interop = interop()?;
    let mut result = std::ptr::null_mut();
    // SAFETY: `interop` is a live interface whose vtable has the layout
    // above; the handle is the app's own top-level window; the IID is the
    // print manager's, so the out pointer receives a PrintManager with one
    // reference, which `from_raw` takes over.
    unsafe {
        (Interface::vtable(&interop).GetForWindow)(
            Interface::as_raw(&interop),
            window as *mut c_void,
            &PrintManager::IID,
            &mut result,
        )
        .ok()?;
        Ok(PrintManager::from_raw(result))
    }
}

/// Show Windows' print dialog for the window whose handle is `window`. The
/// manager's PrintTaskRequested handler supplies what to print. The dialog
/// answers through the print task's Completed event, so the operation that
/// this call starts is let go.
pub fn show_dialog(window: isize) -> Result<()> {
    let interop = interop()?;
    let mut operation = std::ptr::null_mut();
    // The operation's interface: IAsyncOperation<bool>.
    let iid = GUID::from_u128(0xcdb5efb3_5788_509d_9be1_71ccb8a3362a);
    // SAFETY: as in `manager_for`; the out pointer receives the async
    // operation with one reference, which `from_raw` takes over and drops.
    unsafe {
        (Interface::vtable(&interop).ShowPrintUIForWindowAsync)(
            Interface::as_raw(&interop),
            window as *mut c_void,
            &iid,
            &mut operation,
        )
        .ok()?;
        drop(IInspectable::from_raw(operation));
    }
    Ok(())
}
