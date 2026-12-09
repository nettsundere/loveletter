//! Downloads that are checked before they are used.
//!
//! A setup step fetches programs that it then runs or installs: a compiler,
//! an installer, drivers. Each such file has its SHA-256 written beside its
//! address in the code. A file that does not have that SHA-256 is deleted
//! and the step stops, so a file that was changed on its server, or on the
//! way from it, is never run.
//!
//! The pins live in one place each:
//! - llvm-mingw, in `windows_toolchain.rs`;
//! - the Windows App SDK's packages, in `winappsdk.rs`;
//! - UTM's guest tools and OpenSSH for the Windows VM, in `windows_vm.rs`;
//! - rustup's installer, in each of the three setup scripts that fetch it
//!   (`tools/linux/Dockerfile`, `tools/macos-vm/setup-guest.sh`,
//!   `tools/windows-vm/setup-guest.ps1`). A test here holds the same release
//!   and values, and fails when one of the scripts names another.
//!
//! What is not pinned, and why:
//! - the Rust toolchain: rustup checks each part against the checksum in
//!   the release's manifest;
//! - crates: cargo checks each against the checksum in `Cargo.lock` or in
//!   the registry's index;
//! - Ubuntu's packages: apt checks their signatures;
//! - the macOS restore image: the setup takes the newest that Apple's own
//!   catalog offers, so its checksum cannot be written in advance.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use xshell::{Shell, cmd};

/// The SHA-256 of a file, as lowercase hex digits.
pub fn sha256_of(file: &Path) -> Result<String> {
    let mut input =
        std::fs::File::open(file).with_context(|| format!("open {}", file.display()))?;
    let mut hasher = Sha256::new();
    let mut block = vec![0_u8; 1 << 20];
    loop {
        let read = input
            .read(&mut block)
            .with_context(|| format!("read {}", file.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&block[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Stop unless `file` has the SHA-256 `expected`. A file that fails the
/// check is deleted, so that the next run downloads it again.
pub fn check(file: &Path, expected: &str, from: &str) -> Result<()> {
    let found = sha256_of(file)?;
    if found == expected {
        return Ok(());
    }
    let _ = std::fs::remove_file(file);
    bail!(
        "the file from {from} is not the one that this build expects: its SHA-256 is {found}, and the code names {expected}. The file is deleted. Run the command again; if the same happens, the release was changed on its server, so do not use it, and compare the address and the SHA-256 in the code with the project's release page"
    );
}

/// Download `url` to `file` and check it, unless a checked `file` is there
/// already. curl resumes a download that the network dropped. `who` names
/// the command in the progress line.
pub fn fetch(sh: &Shell, who: &str, url: &str, file: &Path, sha256: &str) -> Result<()> {
    if file.exists() && sha256_of(file)? == sha256 {
        return Ok(());
    }
    let partial = file.with_extension("part");
    eprintln!("{who}: downloading {url}");
    cmd!(
        sh,
        "curl -fL -C - --retry 10 --retry-all-errors --progress-bar -o {partial} {url}"
    )
    .run()
    .with_context(|| {
        format!("could not download {url}; is this machine online? Run the command again to resume")
    })?;
    check(&partial, sha256, url)?;
    std::fs::rename(&partial, file)
        .with_context(|| format!("move the download to {}", file.display()))?;
    Ok(())
}

// Why not the CLI or the UI: no command or window runs xtask, and the checks
// here read the setup scripts and a file's bytes, which only xtask does.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The release of rustup that the setup scripts install.
    const RUSTUP: &str = "1.29.3";

    /// The SHA-256 of `rustup-init` in that release, for each host that a setup
    /// script installs it on, as `https://static.rust-lang.org/rustup/archive/
    /// <release>/<host>/rustup-init[.exe].sha256` gives it.
    const RUSTUP_SHA256: &[(&str, &str)] = &[
        (
            "x86_64-unknown-linux-gnu",
            "b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55",
        ),
        (
            "aarch64-unknown-linux-gnu",
            "9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282",
        ),
        (
            "aarch64-apple-darwin",
            "63752a1919a3a4793173ec70f8f212621a7ce38ba6a246095984482f4de20f9f",
        ),
        (
            "aarch64-pc-windows-gnullvm",
            "6055a192e5e47e50d354f41d236163e463b1cd858e55dc86380c5090a47e4d19",
        ),
    ];

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits in the workspace")
            .to_path_buf()
    }

    #[test]
    fn a_file_with_another_sha256_is_refused_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tool.zip");
        std::fs::write(&file, b"abc").unwrap();
        // The SHA-256 of "abc", from FIPS 180-2.
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_of(&file).unwrap(), abc);
        check(&file, abc, "a test").unwrap();
        assert!(file.exists());

        let wrong = "0".repeat(64);
        let error = check(&file, &wrong, "https://example.org/tool.zip").unwrap_err();
        let text = error.to_string();
        assert!(text.contains(abc) && text.contains(&wrong), "{text}");
        assert!(text.contains("https://example.org/tool.zip"), "{text}");
        assert!(!file.exists(), "the refused file stays on the disk");
    }

    // Three setup scripts install rustup, each in its own language. Each
    // names the release and the SHA-256 of its host's installer, and all
    // three must name what this file pins.
    #[test]
    fn every_setup_script_installs_the_pinned_rustup() {
        let pin = |host: &str| {
            RUSTUP_SHA256
                .iter()
                .find(|(h, _)| *h == host)
                .map(|(_, sha)| *sha)
                .unwrap()
        };
        let scripts: &[(&str, &[&str])] = &[
            (
                "tools/linux/Dockerfile",
                &["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"],
            ),
            ("tools/macos-vm/setup-guest.sh", &["aarch64-apple-darwin"]),
            (
                "tools/windows-vm/setup-guest.ps1",
                &["aarch64-pc-windows-gnullvm"],
            ),
        ];
        for (script, hosts) in scripts {
            let text = std::fs::read_to_string(root().join(script)).unwrap();
            // Each language writes the release in its own way.
            let named = [
                format!("RUSTUP_RELEASE={RUSTUP}\n"),
                format!("rustup_release=\"{RUSTUP}\"\n"),
                format!("$rustup_release = '{RUSTUP}'\n"),
            ];
            assert!(
                named.iter().any(|line| text.contains(line)),
                "{script} does not name rustup {RUSTUP}"
            );
            for host in *hosts {
                assert!(
                    text.contains(pin(host)),
                    "{script} does not name the SHA-256 of rustup {RUSTUP} for {host}"
                );
            }
            assert!(
                !text.contains("sh.rustup.rs") && !text.contains("rustup/dist/"),
                "{script} fetches a rustup installer that is not pinned"
            );
        }
    }
}
