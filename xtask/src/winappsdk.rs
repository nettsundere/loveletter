//! The Windows App SDK, as the Windows app needs it: the metadata that the
//! app's WinUI bindings are written from, and the runtime's framework
//! package that the Windows VM installs so that the app starts there.
//!
//! Both come from the SDK's NuGet packages, which are zip files. They are
//! downloaded once into `~/Library/Caches/Loveletter/winappsdk/<version>`
//! (`~/.cache/loveletter/winappsdk/<version>` on Linux) and unpacked with
//! `unzip`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use xshell::{Shell, cmd};

/// The release of the Windows App SDK that the bindings are written from.
/// The app runs with any 2.x runtime (see `runtime.rs` in the app).
pub const WINDOWS_APP_SDK: &str = "2.6.5";
/// WebView2's metadata, which the WinUI metadata refers to. The app uses no
/// web view; the generator only needs the names to resolve.
const WEBVIEW2: &str = "1.0.4314.35";

/// The packages that hold the metadata, and the folder of `.winmd` files in
/// each. InteractiveExperiences ships one folder per Windows SDK version;
/// the newer one is taken.
const METADATA_PACKAGES: &[(&str, &str)] = &[
    ("Microsoft.WindowsAppSDK.WinUI", "metadata"),
    (
        "Microsoft.WindowsAppSDK.InteractiveExperiences",
        "metadata/10.0.18362.0",
    ),
    ("Microsoft.WindowsAppSDK.Foundation", "metadata"),
];

/// The SHA-256 of each NuGet package that is downloaded, by its name and
/// version. A new release of the SDK or of WebView2 changes its lines here:
/// `shasum -a 256` of the package from nuget.org gives the value.
const PACKAGE_SHA256: &[(&str, &str, &str)] = &[
    (
        "Microsoft.WindowsAppSDK.WinUI",
        WINDOWS_APP_SDK,
        "8cd902f8abaf4ac0f75bdd187fd420eb98419818f39ab5e853ed126bc26a6af9",
    ),
    (
        "Microsoft.WindowsAppSDK.InteractiveExperiences",
        WINDOWS_APP_SDK,
        "3782df5d796dfe872175da0db2b64b616611532fd14b06d9e2102895286df136",
    ),
    (
        "Microsoft.WindowsAppSDK.Foundation",
        WINDOWS_APP_SDK,
        "548033e51be965804f7119e1936fe7f78f324d668becb731fcacb101f3bb18e4",
    ),
    (
        "Microsoft.WindowsAppSDK.Runtime",
        WINDOWS_APP_SDK,
        "b18d0d0ecae0c62230dc70fcc30f843d3f3a49c806f861d2b1990b2f01ee6352",
    ),
    (
        "Microsoft.Web.WebView2",
        WEBVIEW2,
        "90778deb1b77e36292828b4b5833c9255c27533f40e0ddd55891ae718944edc4",
    ),
];

/// The package that holds the runtime's MSIX files.
const RUNTIME_PACKAGE: &str = "Microsoft.WindowsAppSDK.Runtime";

/// Where the downloads and the unpacked packages live.
fn cache() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let dir = if cfg!(target_os = "macos") {
        home.join("Library/Caches/Loveletter/winappsdk")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
            .join("loveletter/winappsdk")
    }
    .join(WINDOWS_APP_SDK);
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    Ok(dir)
}

/// Download the NuGet package `id` at `version` into the cache, unless it is
/// there, check it against its SHA-256, and unpack it (whole, or only the `parts`) into a folder of its
/// own there. Returns that folder.
fn package(sh: &Shell, id: &str, version: &str, parts: &[&str]) -> Result<PathBuf> {
    let cache = cache()?;
    let dir = cache.join(format!("{id}.{version}"));
    if dir.join(".unpacked").exists() {
        return Ok(dir);
    }
    let nupkg = cache.join(format!("{id}.{version}.nupkg"));
    let sha256 = PACKAGE_SHA256
        .iter()
        .find(|(name, release, _)| *name == id && *release == version)
        .map(|(_, _, sha256)| *sha256)
        .with_context(|| {
            format!(
                "winappsdk.rs names no SHA-256 for {id} {version}; add its line to PACKAGE_SHA256"
            )
        })?;
    let url = format!("https://www.nuget.org/api/v2/package/{id}/{version}");
    crate::checked_download::fetch(sh, "winappsdk", &url, &nupkg, sha256)?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    // A NuGet package is a zip. `unzip` is on a Mac and in the Linux
    // container; the patterns take only the folders that are needed.
    let patterns: Vec<String> = parts.iter().map(|p| format!("{p}/*")).collect();
    cmd!(sh, "unzip -o -q {nupkg} -d {dir} {patterns...}")
        .run()
        .with_context(|| format!("unzip could not unpack {}", nupkg.display()))?;
    std::fs::write(dir.join(".unpacked"), "")?;
    Ok(dir)
}

/// Write `crates/loveletter-ui-windows/src/bindings.rs` from the SDK's
/// metadata and the type list in `crates/loveletter-ui-windows/winappsdk-filter.txt`.
pub fn bindings(sh: &Shell, root: &Path) -> Result<()> {
    let crate_dir = root.join("crates/loveletter-ui-windows");
    let filter = crate_dir.join("winappsdk-filter.txt");
    let out = crate_dir.join("src/bindings.rs");
    if !filter.is_file() {
        bail!("{} is missing", filter.display());
    }
    let mut inputs = Vec::new();
    for (id, folder) in METADATA_PACKAGES {
        let dir = package(sh, id, WINDOWS_APP_SDK, &["metadata"])?.join(folder);
        if !dir.is_dir() {
            bail!("{id} {WINDOWS_APP_SDK} holds no {folder}");
        }
        inputs.push(dir);
    }
    inputs.push(package(sh, "Microsoft.Web.WebView2", WEBVIEW2, &["lib"])?.join("lib"));

    let mut generator = windows_bindgen::Bindgen::new();
    generator.input_default();
    generator.inputs(&inputs);
    generator.filter_file(&filter);
    generator.output(&out);
    // One flat module, in the minimal style: the only style in which a
    // Rust type can derive from a WinRT class, which the app's
    // `Application` and the canvases' automation peers do.
    generator.flat().minimal();
    for class in [
        "Microsoft.UI.Xaml.Application",
        "Microsoft.UI.Xaml.Controls.UserControl",
        "Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer",
    ] {
        generator.compose(class);
    }
    for interface in [
        "Microsoft.UI.Xaml.IApplicationOverrides",
        "Microsoft.UI.Xaml.Markup.IXamlMetadataProvider",
        "Microsoft.UI.Xaml.IUIElementOverrides",
        "Microsoft.UI.Xaml.Automation.Peers.IAutomationPeerOverrides",
        "Microsoft.UI.Xaml.Automation.Provider.IValueProvider",
        "Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider",
    ] {
        generator.implement(interface);
    }
    generator.write();
    // The app asks Windows for at least the runtime that these bindings come
    // from, so the release is written beside them, by the one step that
    // knows it. An older runtime answers some calls differently: on 2.2 the
    // app, built from 2.6.5, ended inside XAML when a menu opened.
    let numbers: Vec<&str> = WINDOWS_APP_SDK.split('.').collect();
    let [major, minor, patch] = numbers.as_slice() else {
        bail!("the Windows App SDK release `{WINDOWS_APP_SDK}` is not three numbers");
    };
    let release = root.join("crates/loveletter-ui-windows/src/runtime_release.rs");
    std::fs::write(
        &release,
        format!(
            "//! Written by `cargo xtask winappsdk-bindings` with bindings.rs: the release of the\n//! Windows App SDK that the bindings come from. Do not edit by hand.\n\n/// The release, as major, minor and patch.\npub const BINDINGS_RELEASE: (u16, u16, u16) = ({major}, {minor}, {patch});\n"
        ),
    )
    .with_context(|| format!("write {}", release.display()))?;
    let lines = std::fs::read_to_string(&out)?.lines().count();
    eprintln!(
        "winappsdk: wrote {} ({lines} lines) from the Windows App SDK {WINDOWS_APP_SDK}",
        out.display()
    );
    Ok(())
}

/// The runtime's framework package for each of the two Windows machines,
/// as MSIX files in the cache: what the Windows VM installs.
pub fn runtime_packages(sh: &Shell) -> Result<Vec<PathBuf>> {
    let dir = package(sh, RUNTIME_PACKAGE, WINDOWS_APP_SDK, &["tools/MSIX"])?;
    let mut out = Vec::new();
    for arch in ["arm64", "x64"] {
        let msix = dir.join(format!(
            "tools/MSIX/win10-{arch}/Microsoft.WindowsAppRuntime.2.msix"
        ));
        if !msix.is_file() {
            bail!(
                "{RUNTIME_PACKAGE} {WINDOWS_APP_SDK} holds no framework package for {arch} at {}",
                msix.display()
            );
        }
        out.push(msix);
    }
    Ok(out)
}
