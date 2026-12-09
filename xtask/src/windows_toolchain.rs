//! The linker and C compiler of llvm-mingw for Windows ARM64, on this
//! machine. The gates use them for `cargo clippy --target
//! aarch64-pc-windows-gnullvm` and `cargo test --no-run --target
//! x86_64-pc-windows-gnullvm` (README, Windows).
//!
//! The Windows test machine gets llvm-mingw from the setup script. On the
//! Mac it lived only in a session's scratchpad, so a worker's gate skipped
//! the cross-check. `cargo xtask windows-toolchain` fetches the same pinned
//! release into a fixed place, and the merge gate finds it there, so nobody
//! has to keep it on the PATH.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use xshell::{Shell, cmd};

/// The release of llvm-mingw that the test machine and this machine both
/// get. A new release changes it here alone.
pub const LLVM_MINGW: &str = "20261104";

/// The SHA-256 of that release's archive for a Mac
/// (`llvm-mingw-<release>-ucrt-macos-universal.tar.xz`), as its release page
/// gives it. A new release changes it with [`LLVM_MINGW`].
const MACOS_ARCHIVE_SHA256: &str =
    "66cbd5178c4a71b0d473e68ede172f8eb7d15d023e67f39201d0a69e21f6bf3c";

/// The SHA-256 of that release's archives for Windows on ARM64 and on x64
/// (`llvm-mingw-<release>-ucrt-aarch64.zip`, `…-ucrt-x86_64.zip`), which the
/// setup of the Windows VM downloads and checks.
pub const WINDOWS_ARM64_ARCHIVE_SHA256: &str =
    "7d7f8387a8706639b0b47a629d6e23f8b3ef9acce67e9832b8cd4c5bb2816eab";
pub const WINDOWS_X64_ARCHIVE_SHA256: &str =
    "552191b5754c49a5a20723276a6fc56541ea1922c4c50b7b669022333fc1b40f";

/// The linker and C compiler for Windows ARM64.
pub const LINKER: &str = "aarch64-w64-mingw32-clang";

/// Where the extracted release lives: a folder of the cache, named for the
/// release, so a new release is a new folder and the old one can go.
pub fn place() -> Result<PathBuf> {
    let cache = match std::env::var_os("XDG_CACHE_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let home = std::env::var_os("HOME").context("run `cargo xtask windows-toolchain` with HOME set, since the toolchain goes in the cache beside it")?;
            PathBuf::from(home).join(".cache")
        }
    };
    Ok(cache
        .join("loveletter")
        .join(format!("llvm-mingw-{LLVM_MINGW}")))
}

/// The linker in the fixed place, when it has been fetched.
pub fn fetched() -> Option<PathBuf> {
    let linker = place().ok()?.join("bin").join(LINKER);
    linker.is_file().then_some(linker)
}

/// The linker, wherever this machine keeps it: on the PATH, or in the fixed
/// place that `cargo xtask windows-toolchain` fills.
pub fn found() -> Option<PathBuf> {
    on_path(LINKER)
        .then(|| PathBuf::from(LINKER))
        .or_else(fetched)
}

/// Fetch the pinned release into the fixed place, unless it is there. The
/// command reports the place and the PATH line that puts the toolchain in
/// front of every gate.
pub fn install(sh: &Shell) -> Result<()> {
    let place = place()?;
    if fetched().is_some() {
        println!(
            "windows-toolchain: {} holds llvm-mingw {LLVM_MINGW} already, at {}",
            place.display(),
            place.join("bin").join(LINKER).display()
        );
        return Ok(());
    }
    let name = format!("llvm-mingw-{LLVM_MINGW}-ucrt-macos-universal");
    let url = format!(
        "https://github.com/mstorsjo/llvm-mingw/releases/download/{LLVM_MINGW}/{name}.tar.xz"
    );
    let cache = place
        .parent()
        .context("the fixed place has a parent folder")?;
    std::fs::create_dir_all(cache).with_context(|| format!("create {}", cache.display()))?;
    let archive = cache.join(format!("{name}.tar.xz"));
    download(sh, &archive, &format!("{name}.tar.xz"), &url)?;
    crate::checked_download::check(&archive, MACOS_ARCHIVE_SHA256, &url)?;
    // The release unpacks into a folder of its own; its contents go straight
    // into the fixed place, which is named for the release anyway.
    let staging = cache.join(format!("{name}.unpacking"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).with_context(|| format!("create {}", staging.display()))?;
    cmd!(sh, "tar -xJf {archive} -C {staging} --strip-components=1")
        .run()
        .context("unpack llvm-mingw")?;
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_dir_all(&place);
    std::fs::rename(&staging, &place)
        .with_context(|| format!("move the unpacked release to {}", place.display()))?;
    let linker = place.join("bin").join(LINKER);
    if !linker.is_file() {
        bail!(
            "the release unpacked into {}, but it holds no {}; a newer release may name its folder differently, so check the names at {url}",
            place.display(),
            linker.display()
        );
    }
    println!(
        "windows-toolchain: llvm-mingw {LLVM_MINGW} is at {}. `cargo xtask merge` finds it there; to run cargo's Windows commands by hand, put {} on the PATH",
        place.display(),
        place.join("bin").display()
    );
    Ok(())
}

/// Download one asset of the release. The browser's own address comes first.
/// When GitHub's CDN does not serve it (a 504 for one asset while its
/// neighbours answer, seen on 2026-11-09), the release's asset list gives
/// the same file another way.
fn download(sh: &Shell, archive: &Path, asset: &str, url: &str) -> Result<()> {
    eprintln!("windows-toolchain: downloading {url}");
    if cmd!(sh, "curl -fL --retry 3 --progress-bar -o {archive} {url}")
        .run()
        .is_ok()
    {
        return Ok(());
    }
    eprintln!(
        "windows-toolchain: GitHub did not serve that address; asking the release for its asset link"
    );
    let release = cmd!(
        sh,
        "curl -sfL https://api.github.com/repos/mstorsjo/llvm-mingw/releases/tags/{LLVM_MINGW}"
    )
    .read()
    .context("ask GitHub for the llvm-mingw release. Without a network, fetch the release on another machine and unpack it into the fixed place")?;
    let listing: serde_json::Value =
        serde_json::from_str(&release).context("read GitHub's answer about the release")?;
    let id = listing["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"].as_str() == Some(asset)))
        .and_then(|a| a["id"].as_u64())
        .with_context(|| {
            format!(
                "the release {LLVM_MINGW} lists no asset named {asset}; check the names at {url}"
            )
        })?;
    let asset_url =
        format!("https://api.github.com/repos/mstorsjo/llvm-mingw/releases/assets/{id}");
    cmd!(
        sh,
        "curl -fL --retry 3 --progress-bar -H 'Accept: application/octet-stream' -o {archive} {asset_url}"
    )
    .run()
    .context("download the release's asset from GitHub")?;
    Ok(())
}

/// Whether a program of this name is on the PATH.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The PATH that puts the fetched toolchain in front of what the PATH holds,
/// for a command that links for Windows. `None` when the toolchain is on the
/// PATH already, or nowhere.
pub fn path_with_toolchain() -> Option<std::ffi::OsString> {
    let fetched = fetched()?;
    let bin = fetched.parent()?.to_owned();
    let mut dirs = vec![bin];
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    std::env::join_paths(dirs).ok()
}

// Why not the CLI or the UI: no command or window runs xtask, and the fixed
// place is a folder name that only xtask reads.
#[cfg(test)]
mod tests {
    use super::*;

    // A new release names a new folder, so the fetched one is found without
    // reading the old one.
    #[test]
    fn the_fixed_place_is_named_for_the_release() {
        let Some(place) = place().ok() else {
            return;
        };
        assert_eq!(
            place.file_name(),
            Some(std::ffi::OsStr::new(&format!("llvm-mingw-{LLVM_MINGW}")))
        );
    }
}
