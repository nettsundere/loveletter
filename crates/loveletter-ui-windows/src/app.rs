//! The WinUI application: it derives from XAML's `Application` to be told
//! when the app is launched, and answers XAML's questions about the WinUI
//! controls' types, so that their templates load. `run` starts it.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use windows_core::*;

use crate::bindings::*;

/// The app's own part of XAML's `Application`.
#[implement(IApplicationOverrides, IXamlMetadataProvider)]
struct App {
    /// The types of the WinUI controls, which XAML asks for by name.
    controls: RefCell<Option<XamlControlsXamlMetaDataProvider>>,
    /// The font named on the command line.
    font: Option<PathBuf>,
}

impl App_Impl {
    fn controls(&self) -> Result<XamlControlsXamlMetaDataProvider> {
        if let Some(provider) = self.controls.borrow().as_ref() {
            return Ok(provider.clone());
        }
        let provider = XamlControlsXamlMetaDataProvider::new()?;
        *self.controls.borrow_mut() = Some(provider.clone());
        Ok(provider)
    }
}

impl IApplicationOverrides_Impl for App_Impl {
    fn OnLaunched(&self, _args: Ref<LaunchActivatedEventArgs>) -> Result<()> {
        crate::log::line("launched");
        let opened = (|| {
            // The WinUI controls' styles, which an app made from XAML markup
            // merges in its App.xaml.
            let application = Application::Current()?;
            let controls: ResourceDictionary = XamlControlsResources::new()?.cast()?;
            application
                .Resources()?
                .MergedDictionaries()?
                .Append(&controls)?;
            crate::log::line("the controls' styles are in; opening the window");
            crate::shell::open(self.font.clone())
        })();
        match &opened {
            Ok(()) => crate::log::line("the window is open"),
            Err(e) => {
                crate::log::line(&format!("the window could not be opened: {e}"));
                report(&format!(
                    "{}\n{}",
                    loveletter_ui_text::tr!("Loveletter could not start."),
                    e.message()
                ));
                // No window was shown, so nothing would ever close and end
                // the app: it ends here, and `run` answers 2.
                LAUNCH_FAILED.with(|failed| failed.set(true));
                if let Ok(application) = Application::Current() {
                    let _ = application.Exit();
                }
            }
        }
        opened
    }
}

impl IXamlMetadataProvider_Impl for App_Impl {
    fn GetXamlType(&self, r#type: &TypeName) -> Result<IXamlType> {
        self.controls()?.GetXamlType(r#type)
    }

    fn GetXamlTypeByFullName(&self, full_name: &HSTRING) -> Result<IXamlType> {
        self.controls()?
            .GetXamlTypeByFullName(&full_name.to_string_lossy())
    }

    fn GetXmlnsDefinitions(&self) -> Result<Array<XmlnsDefinition>> {
        self.controls()?.GetXmlnsDefinitions()
    }
}

thread_local! {
    /// Whether the window could not be opened at launch.
    static LAUNCH_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The application, alive as long as it runs.
    static APPLICATION: RefCell<Option<Application>> = const { RefCell::new(None) };
}

/// An error that XAML could not handle would end the process without a
/// word. Write it to the log first, and let the app go on where it can.
fn log_what_xaml_cannot_handle(application: &Application) -> Result<()> {
    application
        .UnhandledException(|_, args| {
            if let Ok(args) = args.ok() {
                let message = args.Message().unwrap_or_default();
                let code = args.Exception().map(|e| e.0).unwrap_or(0);
                crate::log::line(&format!(
                    "XAML could not handle an error: {message} ({code:#010x})"
                ));
                let _ = args.SetHandled(true);
            }
        })?
        .forget();
    // A resource that a control's template names and XAML cannot find ends
    // the app from inside XAML, with no word of which resource it was. XAML
    // reports each one here first, and the log keeps it.
    if let Ok(debug) = application
        .DebugSettings()
        .and_then(|debug| debug.cast::<IDebugSettings2>())
    {
        let _ = debug.SetIsXamlResourceReferenceTracingEnabled(true);
        debug
            .XamlResourceReferenceFailed(|_, args| {
                if let Ok(args) = args.ok() {
                    crate::log::line(&format!(
                        "XAML found no resource: {}",
                        args.Message().unwrap_or_default()
                    ));
                }
            })?
            .forget();
    }
    Ok(())
}

/// Tell XAML where WinUI's own resources are indexed. An app with package
/// identity has the index, `resources.pri`, beside its own files; this app
/// has none, so when XAML asks for a resource manager it gets one that
/// reads the index of the runtime's framework package.
fn name_the_resources(application: &Application) -> Result<()> {
    let Some(folder) = crate::runtime::framework_folder() else {
        return Ok(());
    };
    let index = folder.join("resources.pri").to_string_lossy().into_owned();
    application
        .cast::<IApplication2>()?
        .ResourceManagerRequested(move |_, args| {
            if let (Ok(args), Ok(manager)) = (args.ok(), ResourceManager::CreateInstance(&index)) {
                let _ = args.SetCustomResourceManager(&manager);
            }
        })?
        .forget();
    Ok(())
}

/// Run the app: the main thread becomes the UI thread until the app exits.
/// The exit code is 0 when the app ran, 2 when it could not start.
pub fn run() -> i32 {
    crate::log::line("start");
    // SAFETY: plain calls at the start of the main thread, before any window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let com = CoInitializeEx(core::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        if com == RPC_E_CHANGED_MODE {
            report(&format!(
                "{}\nThe main thread is not a single-threaded apartment.",
                loveletter_ui_text::tr!("Loveletter could not start.")
            ));
            return 2;
        }
    }
    if crate::runtime::add_windows_app_runtime().is_err() {
        return 2;
    }
    crate::log::line("the Windows App Runtime is in the process");
    loveletter_ui_text::set_language(language_in_effect());
    // An edit waits a while for an agent's save, and the status line shows
    // the wait.
    loveletter_font::session::set_edit_wait(loveletter_font::session::APP_EDIT_WAIT);
    let font = std::env::args_os().nth(1).map(PathBuf::from);

    let failure: Rc<RefCell<Option<Error>>> = Rc::new(RefCell::new(None));
    let failed = failure.clone();
    let started = Application::Start(&ApplicationInitializationCallback::new(move |_| {
        crate::log::line("XAML started; making the application");
        let made = Application::compose(App {
            controls: RefCell::new(None),
            font: font.clone(),
        });
        let made = made.and_then(|application| {
            name_the_resources(&application)?;
            log_what_xaml_cannot_handle(&application)?;
            Ok(application)
        });
        match made {
            Ok(application) => APPLICATION.with(|a| *a.borrow_mut() = Some(application)),
            Err(e) => {
                crate::log::line(&format!("the application could not be made: {e}"));
                *failed.borrow_mut() = Some(e);
            }
        }
    }));
    crate::log::line(&format!("XAML ended: {started:?}"));
    let failure = failure.borrow_mut().take();
    match (started, failure) {
        (Ok(()), None) if LAUNCH_FAILED.with(std::cell::Cell::get) => 2,
        (Ok(()), None) => 0,
        (Err(e), _) | (_, Some(e)) => {
            report(&format!(
                "{}\n{}",
                loveletter_ui_text::tr!("Loveletter could not start."),
                e.message()
            ));
            2
        }
    }
}

/// Tell the person what went wrong, in a dialog, since a windowed program
/// has no console to write to.
pub fn report(text: &str) {
    crate::log::line(text);
    let text = HSTRING::from(text);
    let caption = HSTRING::from(loveletter_ui_ids::APP_NAME);
    // SAFETY: a plain call with strings that outlive it.
    unsafe {
        MessageBoxW(
            core::ptr::null_mut(),
            PCWSTR::from_raw(text.as_ptr()),
            PCWSTR::from_raw(caption.as_ptr()),
            (MB_OK | MB_ICONERROR) as u32,
        );
    }
}

/// The language the app speaks: the one in the settings, else the first
/// that this Windows is set to and the app has captions for.
pub fn language_in_effect() -> loveletter_font::Language {
    let mut buffer = [0u16; LOCALE_NAME_MAX_LENGTH as usize];
    // SAFETY: the buffer outlives the call, which writes at most its length.
    let written =
        unsafe { GetUserDefaultLocaleName(PWSTR(buffer.as_mut_ptr()), buffer.len() as i32) };
    let locale = String::from_utf16_lossy(&buffer[..written.max(1) as usize - 1]);
    loveletter_font::Settings::load()
        .language_in_effect(loveletter_font::Language::first_spoken(&[locale]))
        .0
}
