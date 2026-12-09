//! The programs of a plain scenario run in the Windows VM, built on this Mac.
//!
//! The VM's six cores took a quarter of an hour to build the app and the
//! scenario programs after a change to a shared crate (2026-11-16), and
//! every run of one scenario waited for it. This Mac cross-builds the same
//! programs with llvm-mingw in about four minutes from nothing, and less
//! after a small change. The programs run in the VM as they are: the C
//! runtime is linked into each one (`.cargo/config.toml`). So a plain run
//! builds here, copies the programs into the tree that goes to the VM, and
//! the VM only runs them (item 370).
//!
//! The programs are built without debug information. With it, one scenario
//! program took 124 MB and the 160 of them 19 GB; without it, 4 MB each. A
//! failed scenario says where it stopped in its own words, so nothing reads
//! the line tables.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// The folder in the copy of the tree that holds the programs. The VM's
/// run-ui.ps1 runs them from there when it finds the folder.
pub const FOLDER: &str = "windows-programs";

/// [`FOLDER`] as `tar` names it in the copy of the tree.
pub const IN_THE_TREE: &str = "./windows-programs";

/// The folder in [`FOLDER`] that holds the x86_64 app, the CLI and the
/// reader, for `--x64`.
const X64: &str = "x64";

const ARM64_TARGET: &str = "aarch64-pc-windows-gnullvm";
const X64_TARGET: &str = "x86_64-pc-windows-gnullvm";

/// The programs that the scenarios start, besides themselves: the app, the
/// CLI that the scenarios compare it with, the text reader that the CLI
/// starts, and the window of Windows' own controls that the driver's own
/// scenarios drive.
const BESIDE: [&str; 4] = [
    "loveletter-windows",
    "loveletter",
    "loveletter-ocr",
    "loveletter-test-window",
];

/// Programs to copy into the tree: each file's place in [`FOLDER`] and the
/// file that this Mac built.
pub type Programs = Vec<(PathBuf, PathBuf)>;

/// Build the app and the scenario programs named for Windows on this Mac.
/// None when llvm-mingw is not found: the VM then builds them, as before.
pub fn build(root: &Path, scenarios: &[String], x64: bool) -> Result<Option<Programs>> {
    let Some(path) = crate::windows_toolchain::path_with_toolchain()
        .filter(|_| crate::windows_toolchain::found().is_some())
    else {
        eprintln!(
            "ui-windows: llvm-mingw is not found, so the VM builds the programs itself, which can take a quarter of an hour. `cargo xtask windows-toolchain` fetches it once, and the runs then build here"
        );
        return Ok(None);
    };
    let started = std::time::Instant::now();
    let cargo = |args: &[&str]| {
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .env("PATH", &path)
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .args(args);
        command
    };
    let mut programs = Programs::new();
    let mut packages = vec![
        "-p",
        "loveletter-ui-windows",
        "-p",
        "loveletter-cli",
        "-p",
        "loveletter-ocr",
        "-p",
        "loveletter-ui-driver",
    ];
    let mut targets = vec![(ARM64_TARGET, None)];
    if x64 {
        targets.push((X64_TARGET, Some(X64)));
    }
    for (target, folder) in &targets {
        let mut args = vec!["build", "-q", "--target", target, "--bins"];
        args.append(&mut packages.clone());
        let status = cargo(&args).status().context("run cargo build")?;
        if !status.success() {
            bail!(
                "the Windows programs did not build on this Mac for {target} (the errors are above). Fix them, or check with `cargo clippy --target {target}`"
            );
        }
        let built = root.join("target").join(target).join("debug");
        for name in BESIDE {
            // The x86_64 run drives the x86_64 app; the driver's test
            // window stays ARM64, beside the scenarios.
            if folder.is_some() && name == "loveletter-test-window" {
                continue;
            }
            let file = format!("{name}.exe");
            let mut to = PathBuf::new();
            if let Some(folder) = folder {
                to.push(folder);
            }
            to.push(&file);
            programs.push((to, built.join(&file)));
        }
    }
    packages.clear();
    let mut args = vec![
        "test",
        "--no-run",
        "--message-format=json-render-diagnostics",
        "--target",
        ARM64_TARGET,
        "-p",
        "loveletter-ui-blackbox",
        "--features",
        "ui",
    ];
    for scenario in scenarios {
        args.push("--test");
        args.push(scenario);
    }
    let out = cargo(&args)
        .stderr(Stdio::inherit())
        .output()
        .context("run cargo test --no-run")?;
    if !out.status.success() {
        bail!(
            "the scenario programs did not build on this Mac for {ARM64_TARGET} (the errors are above)"
        );
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some((name, exe)) = test_program(line) {
            programs.push((PathBuf::from(format!("{name}.exe")), exe));
        }
        if let Some((file, exe)) = helper_program(line) {
            programs.push((PathBuf::from(file), exe));
        }
    }
    let size: u64 = programs
        .iter()
        .filter_map(|(_, from)| std::fs::metadata(from).ok())
        .map(|m| m.len())
        .sum();
    eprintln!(
        "ui-windows: built {} Windows programs on this Mac in {:.1} min ({} MB); the VM runs them as they are",
        programs.len(),
        started.elapsed().as_secs_f64() / 60.0,
        size / 1_000_000
    );
    Ok(Some(programs))
}

/// The name and the program of one scenario file, from a line of cargo's
/// JSON messages; None for any other line.
pub fn test_program(line: &str) -> Option<(String, PathBuf)> {
    let message: serde_json::Value = serde_json::from_str(line).ok()?;
    if message["reason"] != "compiler-artifact" {
        return None;
    }
    let target = &message["target"];
    let is_test = target["kind"]
        .as_array()
        .is_some_and(|kinds| kinds.iter().any(|k| k == "test"));
    let exe = message["executable"].as_str()?;
    is_test
        .then(|| {
            (
                target["name"].as_str().unwrap_or_default().to_owned(),
                PathBuf::from(exe),
            )
        })
        .filter(|(name, _)| !name.is_empty())
}

/// The file name and the program of one helper that the scenarios start
/// (a stand-in for the CLI or for the text reader, from
/// `tests/ui-blackbox/src/bin`), from a line of cargo's JSON messages; None
/// for any other line. A scenario names a helper by the path that cargo
/// fixed when it compiled the scenario, which is a folder of the machine
/// that built it, so a run in a VM puts the helper beside the scenario
/// programs, where the scenario looks first (`helper_program` of the
/// scenarios' library).
pub fn helper_program(line: &str) -> Option<(String, PathBuf)> {
    let message: serde_json::Value = serde_json::from_str(line).ok()?;
    if message["reason"] != "compiler-artifact"
        || !message["package_id"]
            .as_str()
            .is_some_and(|id| id.contains("loveletter-ui-blackbox"))
    {
        return None;
    }
    let is_bin = message["target"]["kind"]
        .as_array()
        .is_some_and(|kinds| kinds.iter().any(|k| k == "bin"));
    let exe = PathBuf::from(message["executable"].as_str()?);
    let file = exe.file_name()?.to_str()?.to_owned();
    is_bin.then_some((file, exe))
}

/// Put `programs` into the copy of the tree at `tree`, in [`FOLDER`], and
/// take away the programs that an earlier run left there. Without
/// programs the folder is left empty of them, and the VM builds its own.
pub fn place(tree: &Path, programs: Option<&Programs>) -> Result<()> {
    place_in(tree, FOLDER, programs)
}

/// [`place`] for the folder `folder` of the tree: a run of single tests in
/// the macOS VM keeps the programs that this Mac built in a folder of its
/// own.
pub fn place_in(tree: &Path, folder: &str, programs: Option<&Programs>) -> Result<()> {
    let folder = tree.join(folder);
    if folder.exists() {
        std::fs::remove_dir_all(&folder).with_context(|| format!("remove {}", folder.display()))?;
    }
    let Some(programs) = programs else {
        return Ok(());
    };
    for (to, from) in programs {
        let to = folder.join(to);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // On APFS the copy is a clone: instant, and it takes no room.
        std::fs::copy(from, &to)
            .with_context(|| format!("copy {} into the tree for the VM", from.display()))?;
    }
    Ok(())
}

// Why not the CLI or the UI: these read cargo's messages, which only a
// cross build on a Mac with llvm-mingw writes; the run itself needs the VM.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_program_is_read_from_cargos_message() {
        let line = r#"{"reason":"compiler-artifact","target":{"kind":["test"],"name":"launch_and_quit"},"executable":"/t/out/launch_and_quit-1.exe"}"#;
        assert_eq!(
            test_program(line),
            Some((
                "launch_and_quit".to_owned(),
                PathBuf::from("/t/out/launch_and_quit-1.exe")
            ))
        );
        let library = r#"{"reason":"compiler-artifact","target":{"kind":["lib"],"name":"loveletter_ui_blackbox"},"executable":null}"#;
        assert_eq!(test_program(library), None);
        assert_eq!(
            test_program(r#"{"reason":"build-finished","success":true}"#),
            None
        );
    }

    #[test]
    fn a_helper_program_is_read_from_cargos_message() {
        let line = r#"{"reason":"compiler-artifact","package_id":"path+file:///t/tests/ui-blackbox#loveletter-ui-blackbox@0.1.0","target":{"kind":["bin"],"name":"never-answers"},"executable":"/t/out/never-answers.exe"}"#;
        assert_eq!(
            helper_program(line),
            Some((
                "never-answers.exe".to_owned(),
                PathBuf::from("/t/out/never-answers.exe")
            ))
        );
        let scenario = r#"{"reason":"compiler-artifact","package_id":"path+file:///t/tests/ui-blackbox#loveletter-ui-blackbox@0.1.0","target":{"kind":["test"],"name":"boxes_cancel"},"executable":"/t/out/boxes_cancel-1.exe"}"#;
        assert_eq!(helper_program(scenario), None);
        let other = r#"{"reason":"compiler-artifact","package_id":"path+file:///t/crates/cli#loveletter-cli@0.1.0","target":{"kind":["bin"],"name":"loveletter"},"executable":"/t/out/loveletter.exe"}"#;
        assert_eq!(helper_program(other), None);
    }

    #[test]
    fn a_run_without_programs_takes_away_an_earlier_runs() {
        let tree = tempfile::tempdir().unwrap();
        let built = tree.path().join("built.exe");
        std::fs::write(&built, b"MZ").unwrap();
        let programs = vec![(PathBuf::from("x64/loveletter.exe"), built)];
        place(tree.path(), Some(&programs)).unwrap();
        assert!(
            tree.path()
                .join(FOLDER)
                .join("x64/loveletter.exe")
                .is_file()
        );
        place(tree.path(), None).unwrap();
        assert!(!tree.path().join(FOLDER).exists());
    }
}
