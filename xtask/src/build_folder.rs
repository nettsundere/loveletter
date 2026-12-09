//! The build folder of a checkout, kept out of Spotlight.
//!
//! Each change gets a worktree whose build folder starts as an APFS copy of
//! the main checkout's: no build, and no room taken until a file changes.
//! Spotlight read every file of every such copy, and held more than a core
//! (11,078 `.rmeta` files under ~/Projects on 2026-11-16). It leaves out a
//! folder whose name ends in `.noindex` and nothing else: a
//! `.metadata_never_index` file inside a folder did not keep it out
//! (measured 2026-11-17). So the real folder is `target.noindex`, and
//! `target` is a link to it: cargo, the prune and every path that names
//! `target/` go on as before, while Spotlight sees a folder that it skips.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// The real build folder of a checkout; `target` links to it.
pub const REAL: &str = "target.noindex";

/// The folder that `checkout`'s `target` stands for: itself, or what it
/// links to.
fn real_folder(checkout: &Path) -> Result<PathBuf> {
    let target = checkout.join("target");
    std::fs::canonicalize(&target).with_context(|| format!("{} is not there", target.display()))
}

/// The folder that `checkout` builds in when its `target` is a link that
/// leaves the checkout; `None` when it builds in a folder of its own, or has
/// none yet. Cargo gives a workspace crate the same name in every checkout
/// and judges by file times whether it is up to date, so a checkout that
/// builds in another's folder can run the other's build of a crate.
pub fn borrowed_from(checkout: &Path) -> Option<PathBuf> {
    let target = checkout.join("target");
    let is_link = std::fs::symlink_metadata(&target)
        .ok()?
        .file_type()
        .is_symlink();
    if !is_link {
        return None;
    }
    let real = std::fs::canonicalize(&target).ok()?;
    let own = std::fs::canonicalize(checkout).ok()?;
    (!real.starts_with(&own)).then_some(real)
}

/// Turn a checkout's `target` folder into `target.noindex` behind a
/// `target` link, once. `Ok(false)` when it already is a link, or when the
/// checkout has no build folder yet; then it gets an empty one.
pub fn keep_out_of_spotlight(checkout: &Path) -> Result<bool> {
    let target = checkout.join("target");
    let real = checkout.join(REAL);
    match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() => Ok(false),
        Ok(meta) if meta.is_dir() => {
            if real.exists() {
                bail!(
                    "{} and {} are both folders; keep one, and run this again",
                    target.display(),
                    real.display()
                );
            }
            std::fs::rename(&target, &real)
                .with_context(|| format!("rename {} to {}", target.display(), real.display()))?;
            link(checkout)?;
            Ok(true)
        }
        Ok(_) => bail!("{} is neither a folder nor a link", target.display()),
        Err(_) => {
            std::fs::create_dir_all(&real)?;
            link(checkout)?;
            Ok(false)
        }
    }
}

fn link(checkout: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(REAL, checkout.join("target"))
        .with_context(|| format!("link {}/target to {REAL}", checkout.display()))?;
    #[cfg(not(unix))]
    std::fs::create_dir_all(checkout.join("target"))?;
    Ok(())
}

/// Give `checkout` a build folder that is an APFS copy of `from`'s real
/// one, as `target.noindex` behind a `target` link. Elsewhere than on a Mac
/// the checkout gets an empty folder: only APFS copies for free.
pub fn copy_into(from: &Path, checkout: &Path) -> Result<()> {
    let real = checkout.join(REAL);
    if cfg!(target_os = "macos") {
        let source = real_folder(from)?;
        let copied = Command::new("cp")
            .args(["-c", "-R"])
            .arg(&source)
            .arg(&real)
            .status()
            .context("cp did not start")?;
        if !copied.success() {
            bail!("cp -c -R {} {} failed", source.display(), real.display());
        }
    } else {
        std::fs::create_dir_all(&real)?;
    }
    link(checkout)
}

// Why not the CLI or the UI: no command or window runs xtask, and these
// cases need folders in a given state on the file system.
#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_plain_build_folder_moves_behind_a_link_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("target/debug")).unwrap();
        std::fs::write(dir.path().join("target/debug/a"), "x").unwrap();
        assert!(keep_out_of_spotlight(dir.path()).unwrap());
        let meta = std::fs::symlink_metadata(dir.path().join("target")).unwrap();
        assert!(meta.file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("target/debug/a")).unwrap(),
            "x"
        );
        assert!(dir.path().join(REAL).join("debug/a").exists());
        // A second time changes nothing.
        assert!(!keep_out_of_spotlight(dir.path()).unwrap());
    }

    #[test]
    fn a_copy_lands_in_the_real_folder_behind_its_own_link() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main");
        std::fs::create_dir_all(main.join("target/debug")).unwrap();
        std::fs::write(main.join("target/debug/a"), "x").unwrap();
        keep_out_of_spotlight(&main).unwrap();
        let worktree = dir.path().join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        copy_into(&main, &worktree).unwrap();
        let meta = std::fs::symlink_metadata(worktree.join("target")).unwrap();
        assert!(meta.file_type().is_symlink());
        if cfg!(target_os = "macos") {
            assert_eq!(
                std::fs::read_to_string(worktree.join("target/debug/a")).unwrap(),
                "x"
            );
        }
    }

    #[test]
    fn a_link_into_another_checkout_is_a_borrowed_build_folder() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let main = dir.path().join("main");
        let own = dir.path().join("own");
        let borrower = dir.path().join("borrower");
        let bare = dir.path().join("bare");
        for checkout in [&main, &own, &borrower, &bare] {
            std::fs::create_dir_all(checkout).unwrap_or_else(|e| panic!("{e}"));
        }
        // The main checkout and a worktree of the tool's own making: a real
        // folder behind a link inside the checkout.
        for checkout in [&main, &own] {
            assert!(!keep_out_of_spotlight(checkout).unwrap_or_else(|e| panic!("{e}")));
            assert_eq!(borrowed_from(checkout), None);
        }
        // A worktree made by hand, linked to the main checkout's folder.
        std::os::unix::fs::symlink(main.join(REAL), borrower.join("target"))
            .unwrap_or_else(|e| panic!("{e}"));
        let real = std::fs::canonicalize(main.join(REAL)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(borrowed_from(&borrower), Some(real));
        // No build folder yet, or a plain one: nothing is borrowed.
        assert_eq!(borrowed_from(&bare), None);
        std::fs::create_dir_all(bare.join("target")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(borrowed_from(&bare), None);
    }
}
