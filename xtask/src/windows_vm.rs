//! The Windows test machine: a Windows 11 ARM64 virtual machine in UTM
//! that the gates drive over SSH, as `macos_vm` drives the macOS one.
//! Docker cannot run Windows at full speed on a Mac, which has no
//! `/dev/kvm`; UTM runs it with Apple's hypervisor.
//!
//! `--setup` makes the VM from the Windows 11 ARM64 ISO, without a person:
//! - The VM is a UTM bundle that this module writes itself: config.plist,
//!   an empty 80 GB qcow2 disk that grows as Windows fills it, and UEFI
//!   variables that hold Microsoft's Secure Boot keys. Opening the bundle
//!   registers it with UTM, and UTM gives it a TPM 2.0 and the Secure Boot
//!   firmware.
//! - The VM has no window: UTM runs it headless, so it never takes the
//!   keyboard of the person at this Mac. Its screen is a QEMU device
//!   (`virtio-ramfb`). This module reads the screen and presses keys through
//!   QEMU's monitor (QMP) on this Mac's loopback.
//! - The VM gets two CDs: a clone of the Windows ISO (which takes no room
//!   on APFS), and a small CD made here with `hdiutil`. The small CD holds
//!   the answers for Windows Setup (tools/windows-vm) and the driver for the
//!   virtio network card, taken from UTM's guest tools.
//! - Windows' CD boot loader waits for a key, so this module presses Enter
//!   until the loader has read Setup from the CD.
//! - The firmware can hang when Windows restarts the VM: on 2026-11-08 it
//!   waited for a timer that never fired, and only a power cycle helped. So
//!   a VM that writes nothing to its disk for ten minutes is power-cycled.
//! - Once the account logs on and SSH answers, the CDs go. UTM keeps the
//!   configuration that it loaded, so the change goes through UTM's
//!   AppleScript. Then setup-guest.ps1 installs rustup and llvm-mingw over
//!   SSH.
//!
//! `--run "<command>"` takes a copy of the tree (see `snapshot`), starts the
//! VM, copies the tree in over SSH, runs the PowerShell command in it, and
//! stops the VM. With `--desktop`, the command runs in the desktop session
//! that is logged on, where UI Automation sees the windows.
//!
//! Without either, the run does the same with the blackbox UI scenarios
//! (tools/windows-vm/run-ui.ps1). A plain run builds them on this Mac and
//! copies them in (`windows_programs`); a measured one builds them in the
//! VM. The VM runs them one scenario at a time in the desktop session,
//! since the app and the driver must share a desktop. The run is plain, not instrumented, so it leaves
//! no coverage slice.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use xshell::{Shell, cmd};

use crate::windows_toolchain::LLVM_MINGW;

/// The VM's name in UTM.
const VM: &str = "loveletter-windows";
/// The local administrator that autounattend.xml creates and logs on.
const USER: &str = "loveletter";
/// The ports on this Mac's loopback for SSH into the VM and for QEMU's monitor.
const SSH_PORT: u16 = 52722;
const MONITOR_PORT: u16 = 52723;
const DISK_GB: u64 = 80;
const CPUS: u32 = 6;
const MEMORY_MIB: u32 = 8192;
/// What a new VM needs on this Mac: the disk grows to about 30 GB while
/// Windows installs and the toolchain comes, and the gates keep their floor.
const FREE_GB_FOR_SETUP: u64 = 40;
/// The VM's folder for the tree, the build, the logs and the marks.
const GUEST_DIR: &str = r"C:\loveletter-vm";
/// Written in the VM when setup has finished every step.
const READY_MARK: &str = "ready";
/// Written in the VM by first-logon.ps1, once SSH is on.
const LOGGED_ON_MARK: &str = "first-logon.done";
/// UTM's guest tools, with the virtio drivers for Windows on ARM. Only the
/// network driver is taken from them (see tools/windows-vm/specialize.ps1).
const GUEST_TOOLS_URL: &str =
    "https://github.com/utmapp/qemu/releases/download/v10.0.2-utm/utm-guest-tools-0.1.271.iso";
const GUEST_TOOLS_SHA256: &str = "65b6a69b392ee01dd314c10f3dad9ebbf9c4160be43f5f0dd6bb715944d9095b";
/// Microsoft's OpenSSH for Windows on ARM, installed from the answers CD so
/// that SSH needs neither the network nor Windows Update.
const OPENSSH_URL: &str = "https://github.com/PowerShell/Win32-OpenSSH/releases/download/10.4.0.0p1-Preview/OpenSSH-ARM64-v10.4.0.0.msi";
const OPENSSH_SHA256: &str = "75fa139d8975eedb706d9180f454e2148af09d417692825f383fe00610b00e21";
/// UTM's UEFI variables with Microsoft's Secure Boot keys enrolled.
const SECURE_VARS: &str = "/Applications/UTM.app/Contents/Resources/qemu/edk2-arm-secure-vars.fd";
/// Where Microsoft offers the ISO.
const ISO_PAGE: &str = "https://www.microsoft.com/software-download/windows11arm64";

/// What the run does: make the VM, or run one command in it.
pub enum Task<'a> {
    /// `--setup`, with the ISO that `--iso` named.
    Setup { iso: Option<&'a Path> },
    /// `--run`, in the SSH session or (`desktop`) in the desktop session.
    Run { command: &'a str, desktop: bool },
    /// Neither: the blackbox UI scenarios named (every one when none is),
    /// or with `from`, every one from that name on, in order: the rest of a
    /// run that stopped.
    Scenarios {
        tests: &'a [String],
        from: Option<&'a str>,
        /// Run with the instrumented build in a worktree too.
        measured: bool,
        /// `--screens <folder>`: save the VM's screen there while the run
        /// goes.
        screens: Option<&'a Path>,
        /// Run with the x86_64 app, plainly, under Windows' emulation.
        x64: bool,
    },
    /// Single tests of scenarios, each alone and plainly, `times` times in
    /// a row (see `one_test`): nothing is measured, whatever the checkout.
    OneTest {
        tests: &'a [crate::one_test::OneTest],
        times: u32,
        /// Run with the x86_64 app, under Windows' emulation.
        x64: bool,
        /// `--screens <folder>`, as for whole scenarios.
        screens: Option<&'a Path>,
    },
    /// `cargo xtask windows`: the test layers named (`cli`, `crate`,
    /// `ui`), measured; every one when none is named.
    Gate { layers: &'a [String] },
    /// `--screen` and `--keys`: save the screen, press keys, nothing else.
    Look {
        screen: Option<&'a Path>,
        keys: &'a [String],
    },
}

/// `--stop-when-idle`: the watcher that a run starts when it leaves the VM
/// up (see [`stop_when_idle`]). It belongs to no checkout, so it asks for
/// none: it reads only the VM's own folder and the folder of its copies.
pub fn watch_until_idle(sh: &Shell) -> Result<()> {
    stop_when_idle(sh, &home()?, &crate::vm_watcher::place()?)
}

pub fn ui_windows(sh: &Shell, root: &Path, task: Task<'_>, files: &[PathBuf]) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!(
            "ui-windows runs the Windows VM in UTM, so it needs a Mac; on Linux run `cargo xtask linux`"
        );
    }
    if let Task::Scenarios { tests, from, .. } = task {
        crate::scenario_names::check(root, "cargo xtask ui-windows", "windows_driver", tests)?;
        // A name that is not a scenario is said at once, not after a wait
        // for another run to let go of the VM.
        if let Some(from) = from {
            scenarios_from(root, from)?;
        }
    }
    crate::snapshot::check_files(root, files)?;
    if cmd!(sh, "utmctl version")
        .quiet()
        .ignore_stderr()
        .read()
        .is_err()
    {
        bail!(
            "UTM, the virtual machine app that runs the Windows VM, is not installed. Install it with `brew install --cask utm` (it brings `utmctl`), then run `cargo xtask ui-windows --setup`"
        );
    }
    let home = home()?;
    // A look at the screen, or keys for a screen that a boot stopped at,
    // goes through QEMU's monitor at once: it must work while a run holds
    // the VM, and while the VM answers nothing else.
    if let Task::Look { screen, keys } = task {
        return look(&home, screen, keys);
    }
    // Two runs must never drive the VM at once.
    let lock_path = home.join("run.lock");
    let _lock = crate::run_lock::take(
        &lock_path,
        "ui-windows: another run is using the VM; waiting for it to finish",
    )?;
    ensure_utm_runs(sh)?;
    match task {
        Task::Look { screen, keys } => look(&home, screen, keys),
        Task::Setup { iso } => set_up(sh, root, &home, iso),
        // The CLI and crate tests need no desktop, but the scenarios do,
        // and one session runs the three layers one after another.
        Task::Gate { layers } => {
            let every = ["cli", "crate", "ui"].map(str::to_owned);
            let layers = if layers.is_empty() {
                &every[..]
            } else {
                layers
            };
            run(
                sh,
                root,
                &home,
                InVm {
                    command: &scenarios_command(&[], layers),
                    desktop: true,
                    files,
                    kind: Kind::Measured,
                    screens: None,
                    programs_only: false,
                },
            )
            .context("the Windows gate failed inside the VM; the failing tests are listed above")
        }
        Task::OneTest {
            tests,
            times,
            x64,
            screens,
        } => {
            let scenarios = crate::one_test::files(tests);
            let mut command = scenarios_command(&[], &["ui".to_owned()]);
            command.push_str(&format!(" -Plain -Times {times}"));
            if x64 {
                command.push_str(" -X64");
            }
            // The names are letters, digits, underscores and `::`.
            for test in tests {
                command.push_str(&format!(" '{}'", test.name()));
            }
            // This Mac builds the programs, and the VM only runs them, as
            // in a plain run of whole files.
            let programs = crate::windows_programs::build(root, &scenarios, x64)?;
            let kind = match &programs {
                Some(programs) => Kind::Prebuilt(programs),
                None => Kind::Plain,
            };
            let asked = InVm {
                command: &command,
                desktop: true,
                files,
                kind,
                screens,
                programs_only: programs.is_some(),
            };
            run(sh, root, &home, asked).map_err(|e| {
                unless_lost(
                    e,
                    "the run of single tests failed inside the Windows VM; the test's output is above"
                        .to_owned(),
                )
            })
        }
        Task::Run { command, desktop } => {
            let asked = InVm {
                command,
                desktop,
                files,
                kind: Kind::Command,
                screens: None,
                programs_only: false,
            };
            run(sh, root, &home, asked)
        }
        Task::Scenarios {
            tests,
            from,
            measured,
            x64,
            screens,
        } => {
            // With no name given, the run takes every file that compiles
            // for Windows; with `--from`, those from that name on.
            let for_windows;
            let tests = if let Some(from) = from {
                for_windows = scenarios_from(root, from)?;
                eprintln!(
                    "ui-windows: the run goes on from `{from}`: {} scenarios",
                    for_windows.len()
                );
                &for_windows
            } else if tests.is_empty() {
                for_windows = scenarios_for_windows(root);
                eprintln!(
                    "ui-windows: no scenario was named, so the run takes those that are for Windows: {}",
                    for_windows.join(" ")
                );
                &for_windows
            } else {
                tests
            };
            // A change in its worktree runs its scenarios plainly: the
            // measured build is a second build of everything, and it took
            // 35 minutes before a first scenario ran (2026-11-15). Coverage
            // is measured on `main` (AGENTS.md, section 5).
            // The x86_64 app runs plainly: a measured run would need an
            // instrumented x86_64 build beside the ARM64 one.
            // A branch that changes the Windows app runs measured all the
            // same: a race between the app's own events showed only in the
            // slower measured build, after two plain runs had passed it
            // (2026-11-23, `blind_reading`).
            let app_changed = !measured && !x64 && branch_changes_windows_app(root);
            if app_changed && crate::coverage::is_worktree(root) {
                eprintln!(
                    "ui-windows: this branch changes the Windows app, so its scenarios run measured, as `main`'s coverage run will: a race can show only in that slower build"
                );
            }
            let plain = (crate::coverage::is_worktree(root) && !measured && !app_changed) || x64;
            if x64 {
                eprintln!(
                    "ui-windows: the scenarios drive the x86_64 app under Windows' emulation, plainly, and leave no coverage slice"
                );
            } else if plain {
                eprintln!(
                    "ui-windows: this is a worktree, so the scenarios run plainly and leave no coverage slice; `main` measures them"
                );
            }
            let mut command = scenarios_command(tests, &["ui".to_owned()]);
            if plain {
                command.push_str(" -Plain");
            }
            if x64 {
                command.push_str(" -X64");
            }
            // A plain run's programs are built on this Mac, and the VM only
            // runs them. A measured run builds in the VM, where its
            // coverage is counted.
            let programs = if plain {
                crate::windows_programs::build(root, tests, x64)?
            } else {
                None
            };
            let kind = match (&programs, plain) {
                (Some(programs), _) => Kind::Prebuilt(programs),
                (None, true) => Kind::Plain,
                (None, false) => Kind::Measured,
            };
            let asked = InVm {
                command: &command,
                desktop: true,
                files,
                kind,
                screens,
                programs_only: false,
            };
            run(sh, root, &home, asked)
            .map_err(|e| {
                unless_lost(
                    e,
                    "the blackbox UI scenarios failed inside the Windows VM; the failing ones are listed above"
                        .to_owned(),
                )
            })
        }
    }
}

/// Whether the checked-out branch changes the Windows app since it left
/// `main`, in its commits or in files not committed yet (the run copies
/// those too), by git's own reckoning. Unknown counts as no.
fn branch_changes_windows_app(root: &Path) -> bool {
    let changes = |since: &str| {
        Command::new("git")
            .current_dir(root)
            .args([
                "diff",
                "--name-only",
                since,
                "--",
                "crates/loveletter-ui-windows",
            ])
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|out| out.status.success() && !out.stdout.is_empty())
    };
    changes("main...HEAD") || changes("HEAD")
}

/// The scenario files that are for Windows, by name: those that are
/// compiled for Windows only, and those for every system that name
/// Windows in their steps (`Platform::Windows`), which says that they were
/// written with the Windows app in mind. A file joins the list by saying
/// so itself, as the Windows app learns what the scenario asks.
fn scenarios_for_windows(root: &Path) -> Vec<String> {
    let folder = root.join("tests/ui-blackbox/tests");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).ok()?;
            (path.extension().is_some_and(|e| e == "rs") && is_for_windows(&text)).then_some(name)
        })
        .collect();
    names.sort();
    names
}

/// Whether a scenario file runs on Windows: every file whose own `cfg`
/// does not leave Windows out. Since 2026-11-16 the Windows app runs every
/// command (item 359), so a scenario that compiles for Windows is one that
/// the Windows app must pass.
pub fn is_for_windows(text: &str) -> bool {
    let gate = text
        .lines()
        .find(|line| line.trim_start().starts_with("#![cfg("))
        .unwrap_or("");
    // A file for every system but Windows. `open_font` says
    // `not(target_os = "windows")`: no test of it exists there, so a run
    // would pass and measure nothing.
    if gate.contains("not(target_os = \"windows\")") || gate.contains("not(windows)") {
        return false;
    }
    if gate.contains("windows") {
        return true;
    }
    // A file for macOS, for Linux, or for the systems that have `sh`.
    !(gate.contains("target_os = \"macos\"")
        || gate.contains("target_os = \"linux\"")
        || gate.contains("unix"))
}

/// The PowerShell command that runs the test layers named in the VM, and
/// of the UI layer the scenarios named. The suite's own switches reach it
/// from this Mac: a longer wait, the accessibility tree printed on a
/// failure, how long each step took, how long one scenario may run.
fn scenarios_command(tests: &[String], layers: &[String]) -> String {
    let mut command = String::new();
    for name in [
        "LOVELETTER_UI_TIMEOUT_SECS",
        "LOVELETTER_UI_TREE",
        "LOVELETTER_UI_TIMES",
        crate::running_scenarios::LIMIT_SWITCH,
    ] {
        if let Ok(value) = std::env::var(name)
            && !value.is_empty()
            && value.chars().all(|c| c.is_ascii_alphanumeric())
        {
            command.push_str(&format!("$env:{name} = '{value}'; "));
        }
    }
    if crate::picture::wanted().is_some() {
        // An older picture in the VM must not pass for this run's.
        command.push_str(&format!(
            r"Remove-Item -Recurse -Force {GUEST_DIR}\pictures -ErrorAction SilentlyContinue; $env:{} = '{GUEST_DIR}\pictures'; ",
            crate::picture::DIR_SWITCH
        ));
    }
    command.push_str(r"& .\tools\windows-vm\run-ui.ps1");
    command.push_str(&format!(" -Layers {}", layers.join(",")));
    for t in tests {
        command.push(' ');
        command.push_str(t);
    }
    command
}

/// The file in the VM that holds the coverage slices of a run of the
/// scenarios, packed, for the Mac to fetch.
const GUEST_SLICES: &str = "C:/loveletter-vm/coverage-slices.tar";

/// Copy the slices that the run left in the VM into `into`
/// (`windows/ui/<scenario>.json`), replacing the ones of the same
/// scenarios. Returns how many came.
fn fetch_slices(ssh: &Ssh, into: &Path) -> Result<usize> {
    // Unpacked beside the slices first, then moved in one by one, so the
    // report never reads a half-unpacked slice.
    let parent = into.parent().unwrap_or(into);
    std::fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let packed = staging.path().join("slices.tar");
    if ssh.copy_from_if_there(GUEST_SLICES, &packed).is_err() {
        return Ok(0);
    }
    let unpacked = staging.path().join("slices");
    std::fs::create_dir_all(&unpacked)?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(&packed)
        .arg("-C")
        .arg(&unpacked)
        .status()
        .context("run tar")?;
    if !status.success() {
        bail!("tar could not unpack the slices ({status})");
    }
    let mut count = 0;
    for slice in crate::coverage_slices::read_all(&unpacked)? {
        // A slice that this Mac already holds from a later run stays: the
        // VM can hand back an older run's slices (see `fetch_leftover_slices`).
        let held = std::fs::read_to_string(slice.path(into))
            .ok()
            .and_then(|text| serde_json::from_str::<crate::coverage_slices::Slice>(&text).ok());
        if held.is_some_and(|held| held.stamp.taken_at >= slice.stamp.taken_at) {
            continue;
        }
        slice.write(into)?;
        count += 1;
    }
    Ok(count)
}

/// The folder in the VM where a measured run writes a slice as each
/// scenario or layer ends. It is packed into [`GUEST_SLICES`] only at the
/// end of the run.
const GUEST_SLICE_DIR: &str = "C:/loveletter-vm/coverage-slices";

/// Fetch the slices that an earlier run left in the VM's folder without
/// packing them, because the run was cut short. On 2026-11-22 the Mac ended
/// QEMU in the CLI layer, and the next run would have deleted the slices of
/// the 149-minute UI layer that had finished. Returns how many came.
fn fetch_leftover_slices(ssh: &Ssh, into: &Path) -> Result<usize> {
    let pack = ps(&format!(
        "if (Test-Path '{GUEST_SLICE_DIR}') {{ tar -cf '{GUEST_SLICES}' -C '{GUEST_SLICE_DIR}' . }}"
    ));
    ssh.read_within(&pack, Duration::from_secs(300))?;
    fetch_slices(ssh, into)
}

/// Where the guest's tree keeps the Windows scenarios' times, as
/// `timings::scenario_times` reads them there.
const GUEST_SCENARIO_TIMES: &str =
    "C:/loveletter-vm/tree/target/coverage/timings/windows/ui-scenarios.json";

/// Copy the Windows scenarios' last times into the guest's fresh tree, so
/// that the run's time left adds them up as on the Mac and Linux. Without
/// them it averaged the first scenarios and said 87, 134, then 180 minutes
/// within a quarter of an hour (2026-11-23).
fn send_scenario_times(ssh: &Ssh, root: &Path) {
    let local = crate::timings::scenario_times_path(root, "windows");
    if !local.is_file() {
        return;
    }
    let folder = GUEST_SCENARIO_TIMES
        .rsplit_once('/')
        .map_or(GUEST_SCENARIO_TIMES, |(dir, _)| dir);
    let made = ssh.read_within(
        &ps(&format!(
            "New-Item -ItemType Directory -Force '{folder}' | Out-Null"
        )),
        Duration::from_secs(60),
    );
    if let Err(e) = made.and_then(|_| ssh.copy_to(&local, GUEST_SCENARIO_TIMES)) {
        eprintln!(
            "ui-windows: the scenarios' last times did not reach the VM ({e:#}); the time left is judged from this run"
        );
    }
}

/// Bring the times that this run kept back to the Mac, for the next run.
fn fetch_scenario_times(ssh: &Ssh, root: &Path) {
    let local = crate::timings::scenario_times_path(root, "windows");
    if let Some(dir) = local.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // A run that ran no scenario kept no times; the Mac's stay as they are.
    let _ = ssh.copy_from_if_there(GUEST_SCENARIO_TIMES, &local);
}

/// Delete the slices in the VM once this Mac holds them, so that the next
/// run fetches only what a cut-short run leaves.
fn clear_guest_slices(ssh: &Ssh) {
    let clear = ps(&format!(
        "Remove-Item -Recurse -Force '{GUEST_SLICE_DIR}', '{GUEST_SLICES}' -ErrorAction SilentlyContinue"
    ));
    if let Err(e) = ssh.read_within(&clear, Duration::from_secs(120)) {
        eprintln!(
            "ui-windows: the VM's copy of the slices could not be cleared ({e:#}); the next run fetches them again and keeps the newer ones"
        );
    }
}

/// The file in the VM into which the records of the failed scenarios are
/// packed for the Mac to fetch (see `scenario_records`).
const GUEST_RECORDS: &str = "C:/loveletter-vm/ui-records.tar";

/// The report's folder in the VM's copy of the tree, where a run there
/// keeps the records.
const GUEST_REPORT: &str = "C:/loveletter-vm/tree/target/coverage";

/// Where this Mac keeps the last pictures of each scenario's screen while
/// a run goes, one folder a scenario.
fn last_screens(root: &Path) -> PathBuf {
    crate::coverage::report_dir(root)
        .join("ui-stage")
        .join("windows-screens")
}

/// Bring the records of the scenarios that failed out of the VM, into this
/// tree's `target/coverage/`, each with the last pictures of its screen.
/// Say where each one is.
fn fetch_records(ssh: &Ssh, root: &Path) -> Result<()> {
    use crate::scenario_records::{PLACES, add_pictures, arrived_line, take_in_packed};
    let places: Vec<String> = PLACES
        .iter()
        .map(|place| format!("'{}'", place.folder()))
        .collect();
    // Only the places that exist are packed; no record leaves no file.
    let pack = ps(&format!(
        "Remove-Item -Force '{GUEST_RECORDS}' -ErrorAction SilentlyContinue; if (Test-Path '{GUEST_REPORT}') {{ Set-Location '{GUEST_REPORT}'; $there = @(@({}) | Where-Object {{ Test-Path $_ }}); if ($there.Count) {{ tar -cf '{GUEST_RECORDS}' $there }} }}",
        places.join(", ")
    ));
    ssh.read_within(&pack, Duration::from_secs(300))?;
    let staging = tempfile::tempdir()?;
    let packed = staging.path().join("records.tar");
    if ssh.copy_from_if_there(GUEST_RECORDS, &packed).is_err() {
        return Ok(());
    }
    let report = crate::coverage::report_dir(root);
    for record in take_in_packed(&packed, &report)? {
        let pictures = add_pictures(&last_screens(root), &report, &record);
        eprintln!("{}", arrived_line(&record, pictures));
    }
    Ok(())
}

/// How much of the end of a command's output is kept on this Mac.
const HEARD_BYTES: usize = 64 * 1024;

/// The file in the VM that holds the closing lines of a plain run of the
/// scenarios, as run-ui.ps1 writes them: which scenarios failed, and the
/// step at which each one stopped.
const GUEST_RESULT: &str = "C:/loveletter-vm/ui-result.txt";

/// What the run says before the closing lines that only the file held.
const BROKE_OFF: &str = "ui-windows: the output of the scenarios broke off before its end, so what stands above is not all of it. The VM kept the result of the run:";

/// The closing lines that the VM kept, copied out on a connection of their
/// own. None when the run did not reach its end in the VM.
fn kept_result(ssh: &Ssh) -> Option<String> {
    let dir = tempfile::tempdir().ok()?;
    let local = dir.path().join("ui-result.txt");
    ssh.copy_from_if_there(GUEST_RESULT, &local).ok()?;
    let bytes = std::fs::read(&local).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The lines of `result` to print on this Mac: all of them when the output
/// that came (`heard`) does not hold the first one, and none when it does.
/// On 2026-11-26 the output of a failed run stopped in the middle of the
/// accessibility tree, and no line named the scenario or its step
/// (item 514).
fn left_out_of(heard: &str, result: &str) -> Vec<String> {
    // PowerShell starts a UTF-8 file with a byte order mark.
    let lines: Vec<&str> = result
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    let Some(first) = lines.first() else {
        return Vec::new();
    };
    if heard.lines().any(|line| line.trim_end() == *first) {
        return Vec::new();
    }
    lines.into_iter().map(str::to_owned).collect()
}

/// What a run in the VM brings in and takes back besides its command.
enum Kind<'a> {
    /// The command of `--run` alone.
    Command,
    /// The scenarios, plainly, built in the VM.
    Plain,
    /// The scenarios, plainly, with the programs that this Mac built.
    Prebuilt(&'a crate::windows_programs::Programs),
    /// A measured suite: its coverage slices come back to this Mac.
    Measured,
}

/// What [`run`] is asked to run in the VM.
struct InVm<'a> {
    command: &'a str,
    /// In the desktop session, where UI Automation sees windows.
    desktop: bool,
    /// The files that the copy of the tree takes besides git's.
    files: &'a [PathBuf],
    kind: Kind<'a>,
    /// The folder of `--screens`, which takes every picture of the screen.
    screens: Option<&'a Path>,
    /// The VM only runs programs that this Mac built, and nothing in it
    /// reads the sources: a run of single tests. The VM then gets the
    /// scripts and the programs alone, not the whole tree, and the run asks
    /// for no free room on its disk, since it builds nothing there.
    programs_only: bool,
}

/// Run one command in the VM's copy of the tree. A measured run of the
/// scenarios brings its slices back to this Mac, and the report is
/// assembled again. Every run of scenarios brings back the records of the
/// ones that failed, with pictures of the screen; `screens` is the folder
/// of `--screens`, which takes every picture.
fn run(sh: &Shell, root: &Path, home: &Path, asked: InVm<'_>) -> Result<()> {
    let InVm {
        command,
        desktop,
        files,
        kind,
        screens,
        programs_only,
    } = asked;
    let suite = matches!(kind, Kind::Measured);
    let scenarios = !matches!(kind, Kind::Command);
    let plain_scenarios = matches!(kind, Kind::Plain | Kind::Prebuilt(_));
    let programs = match kind {
        Kind::Prebuilt(programs) => Some(programs),
        _ => None,
    };
    if !is_registered(sh) || !bundle(home).join("config.plist").exists() {
        bail!(
            "the Windows VM `{VM}` is not set up. Download the Windows 11 ARM64 ISO from {ISO_PAGE} into ~/Downloads, then run `cargo xtask ui-windows --setup` (about an hour; nobody needs to watch it)"
        );
    }
    let started = Instant::now();
    let copy = crate::snapshot::take(root, &crate::snapshot::place()?, "windows-vm", files)?;
    eprintln!("ui-windows: {}", copy.summary());
    crate::windows_programs::place(&copy.dir, programs)?;
    let copied = started.elapsed();
    let vm = start(sh, root, home, Duration::from_secs(15 * 60))?;
    let vm_started = started.elapsed();
    let ready = setup_finished(&vm.ssh);
    if !matches!(ready, Ok(true)) {
        vm.stop(sh);
        ready?;
        bail!(
            "the Windows VM `{VM}` exists but its setup did not finish. Run `cargo xtask ui-windows --setup` again; it picks up where it stopped"
        );
    }
    if suite {
        match fetch_leftover_slices(&vm.ssh, &crate::coverage::slices_dir(root)) {
            Ok(0) => {}
            Ok(n) => eprintln!(
                "ui-windows: fetched {n} coverage slices that an earlier run, cut short, left in the VM"
            ),
            Err(e) => eprintln!(
                "ui-windows: the slices that an earlier run left in the VM could not be fetched ({e:#}); this run replaces them"
            ),
        }
    }
    // The VM's copy of the tree has no git; its slices name the copy.
    let mut stamped = String::new();
    if suite {
        // An earlier run's packed slices must not pass for this run's: a
        // run that failed before its first test left them there, and the
        // Mac fetched them again.
        stamped.push_str(&format!(
            "Remove-Item -Force '{GUEST_SLICES}' -ErrorAction SilentlyContinue; "
        ));
        for (name, value) in crate::coverage_slices::Stamp::env_for_copy(&copy.commit, copy.dirty())
        {
            stamped.push_str(&format!("$env:{name} = '{value}'; "));
        }
    }
    stamped.push_str(command);
    let command = stamped.as_str();
    // The pictures start with the command; a VM that never started is not
    // pictured.
    let mut watching = if scenarios {
        match Screens::start(home, screens, &last_screens(root)) {
            Ok(watching) => Some(watching),
            Err(e) => {
                vm.stop(sh);
                return Err(e);
            }
        }
    } else {
        None
    };
    let mut tree_sent = None;
    let sent: &[&str] = if programs_only {
        &["./tools/windows-vm", crate::windows_programs::IN_THE_TREE]
    } else {
        &[]
    };
    let ran = copy_tree(&vm.ssh, &copy.dir, home, sent).and_then(|()| {
        tree_sent = Some(started.elapsed());
        if suite {
            send_scenario_times(&vm.ssh, root);
        }
        let floor = std::env::var("LOVELETTER_DISK_FLOOR_GB")
            .ok()
            .filter(|v| v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty())
            .unwrap_or_else(|| "10".to_owned());
        // A run that builds nothing in the VM needs no room there. Short
        // of room, the script would prune with the xtask of the tree, which
        // this run did not send, and then delete a build folder.
        let floor = if programs_only { "0".to_owned() } else { floor };
        let mut remote = format!(
            r"powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File {GUEST_DIR}\tree\tools\windows-vm\run-command.ps1 -Base64 {} -FloorGb {floor}",
            base64(command.as_bytes())
        );
        if desktop {
            remote.push_str(" -Desktop");
        }
        if !plain_scenarios {
            return vm.ssh.run(&remote);
        }
        // The result of an earlier run must not pass for this one's, so the
        // file goes before the command starts (SSH runs the line in cmd.exe).
        let remote = format!(
            r"del /q {} 2>nul & {remote}",
            GUEST_RESULT.replace('/', r"\")
        );
        let (ran, heard) = vm.ssh.run_and_hear(&remote);
        // The closing lines come once more from the file that the VM keeps,
        // when the output did not carry them.
        if let Some(result) = kept_result(&vm.ssh) {
            let left_out = left_out_of(&heard, &result);
            if !left_out.is_empty() {
                println!("{BROKE_OFF}");
                for line in left_out {
                    println!("{line}");
                }
            }
        }
        ran
    });
    let command_ended = started.elapsed();
    // The picture comes back only from a run that passed. A run that never
    // started its scenario leaves the VM's picture of an earlier day where
    // it was: on 2026-11-14 that one was copied out, and `cargo xtask
    // picture` reported it as taken and ended with 0.
    if ran.is_ok()
        && let Some(out) = crate::picture::wanted()
    {
        let from = format!("{}/pictures/windows.png", GUEST_DIR.replace('\\', "/"));
        crate::picture::fetched("Windows", vm.ssh.copy_from(&from, &out.join("windows.png")));
    }
    // The scenarios that failed left their records, and the pictures of
    // their screens wait on this Mac.
    if let Some(watching) = watching.as_mut() {
        watching.end();
        if let Err(e) = fetch_records(&vm.ssh, root) {
            eprintln!(
                "ui-windows: the records of the failed scenarios could not be fetched from the VM: {e:#}"
            );
        }
        let _ = std::fs::remove_dir_all(last_screens(root));
    }
    // The scenarios that ran left slices, passed or failed.
    let fetched = suite.then(|| fetch_slices(&vm.ssh, &crate::coverage::slices_dir(root)));
    if suite {
        fetch_scenario_times(&vm.ssh, root);
    }
    if matches!(fetched, Some(Ok(_))) {
        clear_guest_slices(&vm.ssh);
    }
    vm.stop(sh);
    match fetched {
        None => {}
        Some(Ok(0)) => eprintln!("ui-windows: the run in the VM left no coverage slices"),
        Some(Ok(n)) => eprintln!("ui-windows: fetched {n} coverage slices from the VM"),
        Some(Err(e)) => {
            eprintln!("ui-windows: the coverage slices could not be fetched from the VM: {e:#}")
        }
    }
    if suite {
        crate::coverage::refresh_report(root);
    }
    let end = if kept_up_path(home).exists() {
        "left it up for the next run"
    } else {
        "stopped"
    };
    println!(
        "ui-windows: {:.1} min, VM started, copied the tree in, ran the command and {end}",
        started.elapsed().as_secs_f64() / 60.0
    );
    // The parts of the run, so that a person who waits on it sees which
    // part to shorten.
    let tree_sent = tree_sent.unwrap_or(command_ended);
    println!(
        "{}",
        crate::one_test::parts_line(
            "ui-windows",
            &[
                ("for the copy of the tree on this Mac", copied),
                ("for the VM to answer", vm_started.saturating_sub(copied)),
                (
                    "for the tree to reach the VM",
                    tree_sent.saturating_sub(vm_started)
                ),
                (
                    "for the command in the VM",
                    command_ended.saturating_sub(tree_sent)
                ),
                (
                    "for what the run left to come back and the VM to be let go",
                    started.elapsed().saturating_sub(command_ended)
                ),
            ]
        )
    );
    ran.map_err(|e| {
        unless_lost(
            e,
            format!(
                "the command failed inside the Windows VM; its output is above.{}",
                copy.failure_hint(root)
            ),
        )
    })
}

/// How long a command in the VM may print nothing before the VM is asked
/// on a second connection whether it still answers. A guest that stopped
/// answering while its session stayed open left a run waiting for nine
/// minutes in silence (2026-11-16, item 365).
const STALL: Duration = Duration::from_secs(10 * 60);

/// How many new connections in a row the VM must refuse, and how far apart
/// they are asked for, before a silent run counts the VM as lost.
const PROBES: u32 = 3;
const PROBE_GAP: Duration = Duration::from_secs(2 * 60);

/// The scenario that a line of the run says starts now: a plain run starts
/// it after `--- scenario 3 of 51: shaping, 2 min so far` (run-ui.ps1), and
/// a measured one after `coverage: scenario 3 of 51: shaping, 2 min so far`
/// or, for its second run, `coverage: scenario shaping runs again alone`.
fn scenario_starting(line: &str) -> Option<String> {
    let line = line.trim();
    let rest = line
        .strip_prefix("--- scenario ")
        .or_else(|| line.strip_prefix("coverage: scenario "))?;
    let after = match rest.split_once(": ") {
        Some((_, after)) => after,
        None => rest.strip_suffix(" runs again alone")?,
    };
    let name: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Whether a line of the run says that no scenario runs any more: the
/// closing lines of a plain run, or the end of a measured UI layer.
fn scenarios_ended(line: &str) -> bool {
    let line = line.trim();
    (line.starts_with("--- ") && line.contains(" scenarios "))
        || line.starts_with("coverage: the ui layer on windows took ")
}

/// What the lines of `text` say of the scenario that runs: the newest line
/// that names a start or the end decides. None when no line says either.
fn running_after(text: &str) -> Option<Option<String>> {
    text.lines().rev().find_map(|line| {
        if scenarios_ended(line) {
            Some(None)
        } else {
            scenario_starting(line).map(Some)
        }
    })
}

/// Every scenario for Windows from `from` on, in the order of a run: the
/// rest of a run that stopped. `from` must name one of them.
fn scenarios_from(root: &Path, from: &str) -> Result<Vec<String>> {
    let every = scenarios_for_windows(root);
    let Some(at) = every.iter().position(|name| name == from) else {
        bail!(
            "`{from}` is not a scenario that runs on Windows. The scenarios are: {}",
            every.join(" ")
        );
    };
    Ok(every[at..].to_vec())
}

/// The SSH connection to the VM broke off in the middle of a command. The
/// output above it is what ran before; the rest did not run.
#[derive(Debug)]
pub struct VmLost {
    /// Whether the VM answered a new connection afterwards.
    answers: bool,
    /// The scenario that was running, as the run's own lines named it.
    running: Option<String>,
    /// UTM said that the VM stopped: QEMU ended on this Mac, and with it
    /// the guest. Then the memory of this Mac at that moment, which a Mac
    /// short of it ends programs for (2026-11-22: twice, with 18.5 of 19.5 GB
    /// of swap used, and the run said that the guest froze).
    stopped: Option<String>,
}

impl std::fmt::Display for VmLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(memory) = &self.stopped {
            write!(
                f,
                "the VM stopped in the middle of the command: QEMU ended on this Mac, not inside Windows. \
                 This Mac had {memory}; a Mac that runs short of memory ends programs. What ran is above. \
                 Free memory (another VM, Docker's VM, a large test run), then run the command again, which starts it"
            )?;
        } else if self.answers {
            write!(
                f,
                "the connection to the VM broke off in the middle of the command, and the VM answers again. \
                 What ran is above; run the command again for the rest"
            )?;
        } else {
            write!(
                f,
                "the VM stopped answering in the middle of the command: its guest froze (item 365). \
                 What ran is above. Stop it with `utmctl stop {VM} --kill`, then run the command again, \
                 which starts it"
            )?;
        }
        if let Some(name) = &self.running {
            write!(
                f,
                ". The scenario `{name}` was running: `cargo xtask ui-windows --from {name}` goes on from it"
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for VmLost {}

/// Add `context` to an error of a command in the VM, unless the VM was lost:
/// then nothing failed in the VM, and the error says what happened instead.
fn unless_lost(error: anyhow::Error, context: String) -> anyhow::Error {
    if error.is::<VmLost>() {
        error
    } else {
        error.context(context)
    }
}

/// Whether the VM's setup finished: its ready mark is there. Only `False`
/// from `Test-Path` means that it did not. A failed SSH session (ssh ends
/// with 255 when the banner exchange times out on a busy Mac) is no answer,
/// so the question is asked again for about a minute.
fn setup_finished(ssh: &Ssh) -> Result<bool> {
    let ask = ps(&format!(r"Test-Path {GUEST_DIR}\{READY_MARK}"));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        // The first PowerShell after a boot can take minutes to answer.
        match ssh.read_within(&ask, Duration::from_secs(300)) {
            Ok(answer) => match answer.trim() {
                "True" => return Ok(true),
                "False" => return Ok(false),
                _ if Instant::now() < deadline => {}
                other => bail!("the VM answered {other:?} when asked whether its setup finished"),
            },
            Err(e) if Instant::now() >= deadline => {
                return Err(e.context(
                    "SSH into the VM failed for a minute, so the run cannot tell whether its setup finished. The Mac may be too busy; run again when the load is lower",
                ));
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Make the VM, or finish an earlier setup that stopped. Each step is
/// skipped when it is already done.
fn set_up(sh: &Shell, root: &Path, home: &Path, iso: Option<&Path>) -> Result<()> {
    let bundle = bundle(home);
    if is_registered(sh) && has_install_cds(&bundle) {
        // Windows Setup cannot go on after it stopped halfway ("Windows
        // installation cannot proceed"), so an install that did not finish
        // starts over from the ISO.
        eprintln!(
            "ui-windows: the VM `{VM}` holds an install that did not finish; deleting it and installing again"
        );
        stop_utm(sh);
        cmd!(sh, "utmctl delete {VM}").quiet().run()?;
    }
    if !is_registered(sh) {
        if bundle.exists() {
            // A bundle that UTM does not list is what an earlier setup left
            // before it could register it: start again from the ISO.
            std::fs::remove_dir_all(&bundle)
                .with_context(|| format!("delete {}", bundle.display()))?;
        }
        let iso = match iso {
            Some(iso) => iso.to_path_buf(),
            None => newest_iso()?,
        };
        create(sh, root, home, &iso)?;
        install(sh, home)?;
    } else {
        eprintln!("ui-windows: the VM `{VM}` exists; finishing its setup");
    }
    let copy = crate::snapshot::take(root, &crate::snapshot::place()?, "windows-vm", &[])?;
    let toolchain = pinned_toolchain(&copy.dir)?;
    // The Windows App Runtime that the Windows app runs on, for both
    // machines: the ARM64 one of the VM, and the x64 one that the VM runs
    // through its emulation.
    let runtime = crate::winappsdk::runtime_packages(sh)?;
    let vm = start(sh, root, home, Duration::from_secs(15 * 60))?;
    let setup = copy_tree(&vm.ssh, &copy.dir, home, &[])
        .and_then(|()| copy_runtime(&vm.ssh, &runtime))
        .and_then(|()| {
            vm.ssh.run(&format!(
                r"powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File {GUEST_DIR}\tree\tools\windows-vm\setup-guest.ps1 -Toolchain {toolchain} -LlvmMingw {LLVM_MINGW} -LlvmMingwSha256Arm64 {} -LlvmMingwSha256X64 {} -ReadyMark {READY_MARK} -WindowsAppSdk {}",
                crate::windows_toolchain::WINDOWS_ARM64_ARCHIVE_SHA256,
                crate::windows_toolchain::WINDOWS_X64_ARCHIVE_SHA256,
                crate::winappsdk::WINDOWS_APP_SDK
            ))
        });
    vm.stop(sh);
    setup.context("the VM's setup stopped; the step that failed is printed above. Run `cargo xtask ui-windows --setup` again to retry")?;
    eprintln!(
        "ui-windows: `{VM}` is ready ({} on this Mac's disk); run a command in it with `cargo xtask ui-windows --run \"cargo test -p loveletter-format\"`",
        human(allocated(&bundle))
    );
    Ok(())
}

/// Write the VM's bundle and register it with UTM.
fn create(sh: &Shell, root: &Path, home: &Path, iso: &Path) -> Result<()> {
    if !iso.is_file() {
        bail!(
            "{} is not a file. Download the Windows 11 ARM64 ISO from {ISO_PAGE}, then name it with --iso",
            iso.display()
        );
    }
    let free = crate::prune::free_bytes(home).unwrap_or(u64::MAX) / GB;
    if free < FREE_GB_FOR_SETUP {
        bail!(
            "a new Windows VM needs about {FREE_GB_FOR_SETUP} GB free and this Mac has {free} GB: its disk grows to about 30 GB while Windows installs. Free space first: `cargo xtask prune` shrinks target/, and `cargo clean` empties it"
        );
    }
    if !Path::new(SECURE_VARS).is_file() {
        bail!(
            "UTM has no UEFI variables with Microsoft's Secure Boot keys at {SECURE_VARS}; update UTM (`brew upgrade --cask utm`) and run `cargo xtask ui-windows --setup` again"
        );
    }
    let cache = home.join("cache");
    std::fs::create_dir_all(&cache)?;
    let guest_tools = cache.join("utm-guest-tools.iso");
    crate::checked_download::fetch(
        sh,
        "ui-windows",
        GUEST_TOOLS_URL,
        &guest_tools,
        GUEST_TOOLS_SHA256,
    )?;
    let openssh = cache.join("OpenSSH.msi");
    crate::checked_download::fetch(sh, "ui-windows", OPENSSH_URL, &openssh, OPENSSH_SHA256)?;
    let key = key_path(home);
    if !key.exists() {
        let status = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", VM, "-f"])
            .arg(&key)
            .status()
            .context("run ssh-keygen")?;
        if !status.success() {
            bail!("ssh-keygen could not make a key at {}", key.display());
        }
    }

    // Built beside the bundle and moved in whole, so that a setup that stops
    // halfway leaves no bundle that looks finished.
    let bundle = bundle(home);
    let building = home.join(format!("{VM}.building.utm"));
    if building.exists() {
        std::fs::remove_dir_all(&building)?;
    }
    let data = building.join("Data");
    std::fs::create_dir_all(&data)?;
    eprintln!(
        "ui-windows: making the VM from {} (the copy in the VM's bundle is a clone, which takes no room)",
        iso.display()
    );
    // On APFS, std::fs::copy clones the file.
    std::fs::copy(iso, data.join("windows.iso"))
        .with_context(|| format!("copy {} into the VM", iso.display()))?;
    answers_cd(
        sh,
        root,
        home,
        &guest_tools,
        &openssh,
        &key,
        &data.join("answers.iso"),
    )?;
    write_empty_qcow2(&data.join("disk.qcow2"), DISK_GB * GB)?;
    std::fs::copy(SECURE_VARS, data.join("efi_vars.fd"))?;
    std::fs::write(building.join("config.plist"), config_plist())?;
    std::fs::rename(&building, &bundle)?;

    // Opening the bundle registers it with UTM where it is.
    cmd!(sh, "open -g -a UTM {bundle}").quiet().run()?;
    let deadline = Instant::now() + Duration::from_secs(120);
    while !is_registered(sh) {
        if Instant::now() > deadline {
            bail!(
                "UTM did not take the VM {}. Open it in UTM by hand (File > Open), then run `cargo xtask ui-windows --setup` again",
                bundle.display()
            );
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}

/// Install Windows from the CDs: boot Setup, wait until the account logs on
/// and SSH answers, then take the CDs out.
fn install(sh: &Shell, home: &Path) -> Result<()> {
    let bundle = bundle(home);
    let disk = bundle.join("Data/disk.qcow2");
    eprintln!(
        "ui-windows: installing Windows 11 into `{VM}`. It takes about an hour, more on a busy Mac; nobody needs to watch it. The VM has no window: {} shows its screen, taken every five minutes",
        screen_path(home).display()
    );
    stop_utm(sh);
    check_ports()?;
    cmd!(sh, "utmctl start {VM}")
        .quiet()
        .ignore_stderr()
        .run()?;
    let mut monitor = Monitor::connect(Duration::from_secs(120))?;
    boot_from_cd(sh, &mut monitor)?;
    let ssh = Ssh::new(home);
    let started = Instant::now();
    let limit = Duration::from_secs(4 * 60 * 60);
    let floor = crate::prune::floor_gb();
    let mut last_report = Instant::now() - Duration::from_secs(600);
    // Done when first-logon.ps1 has turned SSH on.
    let done = ps(&format!(r"Test-Path {GUEST_DIR}\{LOGGED_ON_MARK}"));
    let mut written = (monitor.bytes_written("drivedisk")?, Instant::now());
    let mut power_cycles = 0;
    loop {
        std::thread::sleep(Duration::from_secs(30));
        if ssh
            .read_within(&done, Duration::from_secs(60))
            .is_ok_and(|out| out.trim() == "True")
        {
            break;
        }
        let free = crate::prune::free_bytes(home).unwrap_or(u64::MAX);
        if free < floor * GB {
            let _ = monitor.screen(&bundle, &screen_path(home));
            stop_utm(sh);
            bail!(
                "this Mac's disk fell to {} free, under the floor of {floor} GB, so the install stopped. The VM's disk holds {} so far. Free space (`cargo xtask prune` shrinks target/, `cargo clean` empties it), then run `cargo xtask ui-windows --setup` again to install it again",
                human(free),
                human(allocated(&disk))
            );
        }
        if utm_status(sh).as_deref() != Some("started") {
            bail!(
                "the VM stopped during the install. Its last screen is in {}; run `cargo xtask ui-windows --setup` again to install it again",
                screen_path(home).display()
            );
        }
        // A VM that writes nothing for ten minutes hangs (see the top of
        // this file): power-cycle it, three times at most.
        let now = monitor.bytes_written("drivedisk").unwrap_or(written.0);
        if now != written.0 {
            written = (now, Instant::now());
        } else if written.1.elapsed() >= Duration::from_secs(600) {
            let _ = monitor.screen(&bundle, &screen_path(home));
            if power_cycles == 3 {
                stop_utm(sh);
                bail!(
                    "the VM wrote nothing to its disk for ten minutes, three times over. Its last screen is in {}; look at it, then run `cargo xtask ui-windows --setup` again to install it again",
                    screen_path(home).display()
                );
            }
            power_cycles += 1;
            eprintln!(
                "ui-windows: the VM wrote nothing to its disk for ten minutes; turning it off and on (its screen was saved in {})",
                screen_path(home).display()
            );
            stop_utm(sh);
            cmd!(sh, "utmctl start {VM}")
                .quiet()
                .ignore_stderr()
                .run()?;
            monitor = Monitor::connect(Duration::from_secs(120))?;
            written = (monitor.bytes_written("drivedisk")?, Instant::now());
        }
        if last_report.elapsed() >= Duration::from_secs(300) {
            last_report = Instant::now();
            let _ = monitor.screen(&bundle, &screen_path(home));
            eprintln!(
                "ui-windows: {:.0} min into the install; the VM's disk holds {}, this Mac has {} free",
                started.elapsed().as_secs_f64() / 60.0,
                human(allocated(&disk)),
                human(free)
            );
        }
        if started.elapsed() > limit {
            let _ = monitor.screen(&bundle, &screen_path(home));
            stop_utm(sh);
            bail!(
                "Windows did not log on and answer over SSH within four hours. Its last screen is in {}; look at it, then run `cargo xtask ui-windows --setup` again to install it again",
                screen_path(home).display()
            );
        }
    }
    drop(monitor);
    eprintln!(
        "ui-windows: Windows is installed and answers over SSH ({:.0} min); taking the CDs out",
        started.elapsed().as_secs_f64() / 60.0
    );
    let vm = RunningVm {
        ssh,
        home: home.to_owned(),
        found_running: false,
    };
    vm.shut_down(sh);
    let drop_cds = r#"on run argv
  tell application "UTM"
    set vm to virtual machine named (item 1 of argv)
    set config to configuration of vm
    set kept to {}
    repeat with d in (drives of config)
      if (id of d) is "disk" then set end of kept to (contents of d)
    end repeat
    set drives of config to kept
    update configuration of vm with config
  end tell
end run"#;
    let out = Command::new("osascript")
        .arg("-e")
        .arg(drop_cds)
        .arg(VM)
        .output()
        .context("run osascript")?;
    if !out.status.success() {
        bail!(
            "UTM did not take the CDs out of the VM: {}. Remove the two CD drives in UTM's settings for `{VM}`, then run `cargo xtask ui-windows --setup` again",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    // UTM deletes the images of the drives that it removed; these are
    // leftovers of a setup that stopped in between.
    for cd in ["windows.iso", "answers.iso"] {
        let _ = std::fs::remove_file(bundle.join("Data").join(cd));
    }
    Ok(())
}

/// Press Enter until Windows' CD boot loader has read Setup from the CD.
/// The loader asks for a key before it boots from a CD, and boots the next
/// device when none comes within a few seconds. A key pressed before the
/// question is lost, so Enter goes every two seconds. Setup's first image
/// is about 500 MB, so 64 MB read from the CD means that the loader took
/// the key. A firmware that gave up on the CD is turned off and on for a
/// new try (a reset from inside can hang it, see the top of this file).
fn boot_from_cd(sh: &Shell, monitor: &mut Monitor) -> Result<()> {
    const READ: u64 = 64 * 1024 * 1024;
    for _attempt in 0..3 {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(8 * 60) {
            if monitor.bytes_read("drivewindows")? > READ {
                return Ok(());
            }
            monitor.execute(
                "send-key",
                serde_json::json!({"keys": [{"type": "qcode", "data": "ret"}]}),
            )?;
            std::thread::sleep(Duration::from_secs(2));
        }
        eprintln!(
            "ui-windows: the VM did not boot from the Windows CD within eight minutes; turning it off and on"
        );
        stop_utm(sh);
        cmd!(sh, "utmctl start {VM}")
            .quiet()
            .ignore_stderr()
            .run()?;
        *monitor = Monitor::connect(Duration::from_secs(120))?;
    }
    bail!(
        "the VM did not boot from the Windows CD in three tries. Is the ISO a Windows 11 ARM64 ISO? Delete the VM with `utmctl delete {VM}` and run `cargo xtask ui-windows --setup --iso <path>`"
    )
}

/// The second CD: autounattend.xml at its root, and in `loveletter/` the
/// scripts that it runs, Microsoft's OpenSSH, this Mac's public key and the
/// network driver for Windows 11 on ARM from UTM's guest tools. The guest
/// tools CD itself stays out of the VM: it carries an answer file of its
/// own, and Setup takes the first answer file that it finds.
fn answers_cd(
    sh: &Shell,
    root: &Path,
    home: &Path,
    guest_tools: &Path,
    openssh: &Path,
    key: &Path,
    out: &Path,
) -> Result<()> {
    let tools = root.join("tools/windows-vm");
    let staging = home.join("answers");
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    let scripts = staging.join("loveletter");
    std::fs::create_dir_all(&scripts)?;
    std::fs::copy(
        tools.join("autounattend.xml"),
        staging.join("autounattend.xml"),
    )?;
    for script in ["specialize.ps1", "first-logon.ps1"] {
        std::fs::copy(tools.join(script), scripts.join(script))?;
    }
    std::fs::copy(openssh, scripts.join("OpenSSH.msi"))?;
    std::fs::copy(key.with_extension("pub"), scripts.join("authorized_keys"))?;
    copy_network_driver(sh, guest_tools, &scripts.join("drivers/NetKVM"))?;
    let _ = std::fs::remove_file(out);
    cmd!(
        sh,
        "hdiutil makehybrid -quiet -iso -joliet -default-volume-name LOVELETTER -o {out} {staging}"
    )
    .run()
    .context("hdiutil could not make the CD with the answers for Windows Setup")?;
    std::fs::remove_dir_all(&staging)?;
    Ok(())
}

/// Copy the virtio network driver for Windows 11 on ARM out of UTM's guest
/// tools ISO, which `hdiutil` mounts read-only for the copy.
fn copy_network_driver(sh: &Shell, guest_tools: &Path, into: &Path) -> Result<()> {
    let plist = cmd!(
        sh,
        "hdiutil attach -nobrowse -readonly -noverify -plist {guest_tools}"
    )
    .quiet()
    .read()
    .context("hdiutil could not open UTM's guest tools")?;
    let mount = plist
        .split("<key>mount-point</key>")
        .nth(1)
        .and_then(|rest| rest.split("<string>").nth(1))
        .and_then(|rest| rest.split("</string>").next())
        .map(PathBuf::from)
        .context("hdiutil named no folder for UTM's guest tools")?;
    let copied = (|| -> Result<usize> {
        let from = mount.join("Drivers/NetKVM/w11/ARM64");
        std::fs::create_dir_all(into)?;
        let mut count = 0;
        for entry in std::fs::read_dir(&from)
            .with_context(|| format!("UTM's guest tools hold no {}", from.display()))?
        {
            let entry = entry?;
            std::fs::copy(entry.path(), into.join(entry.file_name()))?;
            count += 1;
        }
        Ok(count)
    })();
    let _ = cmd!(sh, "hdiutil detach -quiet {mount}").quiet().run();
    if copied? == 0 {
        bail!("UTM's guest tools hold no network driver for Windows 11 on ARM");
    }
    Ok(())
}

/// The newest Windows 11 ARM64 ISO in ~/Downloads.
fn newest_iso() -> Result<PathBuf> {
    let downloads =
        PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join("Downloads");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&downloads)
        .map(|dir| {
            dir.filter_map(|entry| entry.ok())
                .filter(|entry| {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    name.ends_with(".iso")
                        && name.contains("win")
                        && name.contains("11")
                        && (name.contains("arm64") || name.contains("aarch64"))
                })
                .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    match found.pop() {
        Some((_, iso)) => Ok(iso),
        None => bail!(
            "there is no Windows 11 ARM64 ISO in {}. Download it from {ISO_PAGE} (choose Windows 11 for Arm64, English), or name one with `cargo xtask ui-windows --setup --iso <path>`",
            downloads.display()
        ),
    }
}

/// The Rust toolchain that rust-toolchain.toml names.
fn pinned_toolchain(tree: &Path) -> Result<String> {
    let toml = std::fs::read_to_string(tree.join("rust-toolchain.toml"))
        .context("read rust-toolchain.toml")?;
    toml.lines()
        .find_map(|line| {
            let value = line
                .trim()
                .strip_prefix("channel")?
                .trim()
                .strip_prefix('=')?;
            Some(value.trim().trim_matches('"').to_owned())
        })
        .filter(|channel| {
            channel
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
        .context("rust-toolchain.toml names no channel")
}

/// Copy the tree into the VM: a tar of the copy, sent with scp and
/// unpacked into a fresh folder. The files keep their times, so cargo in
/// the VM builds again only what changed. `only` names the folders to send
/// (`./tools/windows-vm`) when the VM needs no more; empty sends the tree.
fn copy_tree(ssh: &Ssh, tree: &Path, home: &Path, only: &[&str]) -> Result<()> {
    let tar = home.join("tree.tar.gz");
    let mut pack = Command::new("tar");
    // Programs do not shrink much, and packing them small took 3.8 s of a
    // run of one test (173 MB, 2026-11-28); the sources shrink well. So
    // the folders named go as they are, and the whole tree goes packed
    // small. `tar` in the VM reads both kinds.
    pack.env("COPYFILE_DISABLE", "1")
        .arg(if only.is_empty() { "-czf" } else { "-cf" })
        .arg(&tar)
        .args(["--exclude", "./target", "--exclude", "./target-linux"])
        .args(["--exclude", "./.git", "--exclude", "*.profraw"])
        .arg("-C")
        .arg(tree);
    if only.is_empty() {
        pack.arg(".");
    } else {
        pack.args(only);
    }
    let status = pack.status().context("run tar")?;
    if !status.success() {
        bail!("tar could not pack the copy of the tree ({status})");
    }
    ssh.copy_to(
        &tar,
        &format!("{}/tree.tar.gz", GUEST_DIR.replace('\\', "/")),
    )?;
    let _ = std::fs::remove_file(&tar);
    // A run that was lost leaves its programs running in the VM (the app,
    // a scenario, cargo), and their open files keep the old tree from being
    // removed (2026-11-16). They end first; only these runs use the folder
    // and the toolchain in the VM.
    ssh.run(&ps(&format!(
        r"Get-Process | Where-Object {{ $_.Path -like '{GUEST_DIR}\*' -or $_.Name -in 'cargo','rustc','ld.lld','clang' }} | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep -Seconds 1; $t = '{GUEST_DIR}\tree'; if (Test-Path $t) {{ Remove-Item -Recurse -Force $t }}; New-Item -ItemType Directory -Path $t | Out-Null; tar.exe -xf {GUEST_DIR}\tree.tar.gz -C $t; $code = $LASTEXITCODE; Remove-Item {GUEST_DIR}\tree.tar.gz; exit $code"
    )))
    .context("unpack the tree in the VM")
}

/// Copy the runtime's framework packages into the VM, where setup-guest.ps1
/// installs them: `C:\loveletter-vm\winappsdk\<name>-<arch>.msix`, named by
/// the folder that they came from.
fn copy_runtime(ssh: &Ssh, packages: &[PathBuf]) -> Result<()> {
    let dir = format!("{}/winappsdk", GUEST_DIR.replace('\\', "/"));
    ssh.run(&ps(&format!(
        r"New-Item -ItemType Directory -Force -Path '{GUEST_DIR}\winappsdk' | Out-Null"
    )))
    .context("make the runtime's folder in the VM")?;
    for msix in packages {
        let arch = msix
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("win10-"))
            .context("a framework package sits in a win10-<arch> folder")?;
        ssh.copy_to(
            msix,
            &format!("{dir}/Microsoft.WindowsAppRuntime.2-{arch}.msix"),
        )?;
    }
    Ok(())
}

/// A VM that UTM runs, reachable over SSH.
struct RunningVm {
    ssh: Ssh,
    /// The VM's folder, which holds the stamp of a VM left up.
    home: PathBuf,
    /// The VM ran and answered before this run, so the run leaves it
    /// running, as it found it.
    found_running: bool,
}

/// How long a VM that a run left up waits for the next run.
const IDLE: Duration = Duration::from_secs(10 * 60);

/// Below this share of free memory on the Mac, a VM that a run left up is
/// shut down at once: its 8 GB are what a build beside it runs short of
/// (the Mac ended the VM three times on 2026-11-22).
const FREE_MEMORY_FLOOR: u32 = 25;

/// The stamp of a VM that a run left up for the next one. Its time is the
/// end of the last run.
fn kept_up_path(home: &Path) -> PathBuf {
    home.join("kept-up")
}

impl RunningVm {
    /// Leave the VM up for the next run, and start a watcher that shuts it
    /// down once no run has come for [`IDLE`], or at once when the Mac runs
    /// short of memory. A boot and a shutdown cost 2 to 4 minutes, and
    /// five branches checked one after another paid them five times
    /// (2026-11-23). A VM that a person started, not a run, stays as it is.
    fn stop(self, sh: &Shell) {
        let kept = kept_up_path(&self.home);
        if self.found_running && !kept.exists() {
            eprintln!("ui-windows: the VM ran before this run, so it stays running");
            return;
        }
        if let Err(e) = std::fs::write(&kept, "") {
            eprintln!("ui-windows: the VM could not be left up ({e:#}), so it shuts down");
            self.shut_down(sh);
            return;
        }
        // The watcher runs from a copy of this xtask in the cache, in that
        // folder, so that it does not hang on this checkout (item 515: one
        // ran for nine hours after its worktree was removed). A newer build
        // than the last run's takes the place of the copy, and the watcher
        // of the older build then leaves the VM to the new one.
        let watcher = std::env::current_exe()
            .map_err(anyhow::Error::from)
            .and_then(|exe| {
                let place = crate::vm_watcher::place()?;
                let copy = crate::vm_watcher::put(&exe, &place)?;
                let mut command = Command::new(copy);
                command
                    .args(["ui-windows", "--stop-when-idle"])
                    .current_dir(&place)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                // A group of its own, so that the end of this run's terminal or
                // its caller does not end the watcher. (The VM runs only from a
                // Mac; the xtask is built on Windows too, to prune there.)
                #[cfg(unix)]
                std::os::unix::process::CommandExt::process_group(&mut command, 0);
                Ok(command.spawn()?)
            });
        match watcher {
            Ok(_) => eprintln!(
                "ui-windows: the VM stays up for the next run; it shuts down after {} idle minutes, or at once when this Mac runs short of memory",
                IDLE.as_secs() / 60
            ),
            _ => {
                let _ = std::fs::remove_file(&kept);
                eprintln!("ui-windows: no watcher could start, so the VM shuts down");
                self.shut_down(sh);
            }
        }
    }

    /// Shut Windows down from inside, so what it wrote reaches its disk, and
    /// stop the VM in UTM only if it has not stopped within three minutes.
    fn shut_down(self, sh: &Shell) {
        let _ = self
            .ssh
            .read_within("shutdown /s /t 0 /f", Duration::from_secs(60));
        let deadline = Instant::now() + Duration::from_secs(180);
        while Instant::now() < deadline {
            if utm_status(sh).as_deref() == Some("stopped") {
                return;
            }
            std::thread::sleep(Duration::from_secs(3));
        }
        stop_utm(sh);
    }
}

/// Start the VM and wait until it answers over SSH. A VM that already runs
/// and answers is used as it is: a start is the step that can fail
/// (2026-11-16: boots hung at the Windows spinner, item 365), so a run
/// boots Windows only when it must.
fn start(sh: &Shell, root: &Path, home: &Path, limit: Duration) -> Result<RunningVm> {
    if utm_status(sh).as_deref() == Some("started") {
        let ssh = Ssh::new(home);
        if ssh
            .read_within("echo ready", Duration::from_secs(20))
            .is_ok_and(|out| out.trim() == "ready")
        {
            eprintln!("ui-windows: the VM already runs and answers, so this run uses it");
            return Ok(RunningVm {
                ssh,
                home: home.to_owned(),
                found_running: true,
            });
        }
    }
    stop_utm(sh);
    check_ports()?;
    cmd!(sh, "utmctl start {VM}")
        .quiet()
        .ignore_stderr()
        .run()
        .with_context(|| format!("UTM could not start the VM `{VM}`"))?;
    let ssh = Ssh::new(home);
    let started = Instant::now();
    let deadline = started + limit;
    let mut boot = BootWatch::new(root, home);
    loop {
        if ssh
            .read_within("echo ready", Duration::from_secs(60))
            .is_ok_and(|out| out.trim() == "ready")
        {
            return Ok(RunningVm {
                ssh,
                home: home.to_owned(),
                found_running: false,
            });
        }
        // A Mac that holds QEMU down while it favours another program
        // gives the VM too little of a core to answer, and the start then
        // waited out its whole limit, twice (2026-11-25, item 506). Two
        // looks five seconds apart must agree, so that one odd reading
        // stops nothing.
        if started.elapsed() >= crate::held_down::READ_AFTER
            && crate::held_down::held_down_now(&UTM_HOSTS).is_some()
        {
            std::thread::sleep(Duration::from_secs(5));
            if let Some(held) = crate::held_down::held_down_now(&UTM_HOSTS) {
                stop_utm(sh);
                bail!(
                    "{}",
                    held.stops(
                        "UTM's QEMU",
                        &format!(
                            "the Windows VM `{VM}` would not answer, and nothing would run in it"
                        ),
                        &crate::docker_engine::run_this_again("windows"),
                    )
                );
            }
        }
        if started.elapsed() > BOOT_LOOK {
            boot.look();
        }
        if utm_status(sh).as_deref() != Some("started") {
            bail!(
                "the Windows VM `{VM}` stopped while it started. Open UTM to see why, or run `cargo xtask ui-windows --setup` again"
            );
        }
        if Instant::now() > deadline {
            let _ = Monitor::connect(Duration::from_secs(10))
                .and_then(|mut m| m.screen(&bundle(home), &screen_path(home)));
            stop_utm(sh);
            bail!(
                "the Windows VM `{VM}` started but did not answer over SSH within {} minutes. Its screen is in {}; run `cargo xtask ui-windows --setup` again to repair it",
                limit.as_secs() / 60,
                screen_path(home).display()
            );
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// The programs that run the Windows VM on this Mac: QEMU, which does the
/// work, and UTM, which starts it.
const UTM_HOSTS: [&str; 2] = ["QEMULauncher", "UTM"];

/// How long a boot may keep SSH silent before the start reads the VM's
/// screen. A healthy cold boot answered within two minutes.
const BOOT_LOOK: Duration = Duration::from_secs(3 * 60);

/// The start's look at the VM's screen while a boot keeps SSH silent. A boot
/// that stalled was seen only when the start gave up after fifteen minutes,
/// and the boots that came through Windows' recovery menu by its Continue
/// worked (2026-11-16, item 365). So once a minute the start reads the
/// screen with this Mac's text recogniser. At the recovery menu it presses
/// Return, which takes Continue, once; at Automatic Repair or a stop screen
/// it says what the screen shows. Without a reader built, it only waits.
struct BootWatch {
    reader: Option<PathBuf>,
    bundle: PathBuf,
    picture: PathBuf,
    last: Option<Instant>,
    pressed: bool,
    said: bool,
}

impl BootWatch {
    fn new(root: &Path, home: &Path) -> Self {
        let reader = [
            crate::gate_folder(root).join("debug/loveletter-ocr"),
            root.join("target/release/loveletter-ocr"),
            root.join("target/debug/loveletter-ocr"),
        ]
        .into_iter()
        .find(|p| p.is_file());
        BootWatch {
            reader,
            bundle: bundle(home),
            picture: screen_path(home),
            last: None,
            pressed: false,
            said: false,
        }
    }

    fn look(&mut self) {
        if self
            .last
            .is_some_and(|at| at.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        self.last = Some(Instant::now());
        let Some(reader) = &self.reader else {
            return;
        };
        let Ok(mut monitor) = Monitor::connect(Duration::from_secs(10)) else {
            return;
        };
        if monitor.screen(&self.bundle, &self.picture).is_err() {
            return;
        }
        let Ok(out) = Command::new(reader).arg(&self.picture).output() else {
            return;
        };
        let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
        match boot_screen(&text) {
            BootScreen::RecoveryMenu if !self.pressed => {
                eprintln!(
                    "ui-windows: the VM's screen shows Windows' recovery menu; pressing Return for Continue, which starts Windows"
                );
                let keys = serde_json::json!({"keys": [{"type": "qcode", "data": "ret"}]});
                self.pressed = monitor.execute("send-key", keys).is_ok();
            }
            BootScreen::Stopped(what) if !self.said => {
                eprintln!(
                    "ui-windows: the VM's screen shows {what} ({}); the start waits for the recovery menu to choose Continue",
                    self.picture.display()
                );
                self.said = true;
            }
            _ => {}
        }
    }
}

/// What a boot that keeps SSH silent shows, from the words on the screen.
#[derive(Debug, PartialEq)]
enum BootScreen {
    /// "Choose an option", whose first choice, Continue, starts Windows.
    RecoveryMenu,
    /// A screen on the way there, in words for the log.
    Stopped(&'static str),
    Other,
}

fn boot_screen(text: &str) -> BootScreen {
    if text.contains("choose an option") && text.contains("continue") {
        BootScreen::RecoveryMenu
    } else if text.contains("automatic repair") {
        BootScreen::Stopped("Automatic Repair")
    } else if text.contains("ran into a problem") {
        BootScreen::Stopped("a stop error")
    } else {
        BootScreen::Other
    }
}

/// The VM's ports must be free on this Mac's loopback, or QEMU cannot
/// listen on them and the VM does not start.
fn check_ports() -> Result<()> {
    for port in [SSH_PORT, MONITOR_PORT] {
        if TcpListener::bind(("127.0.0.1", port)).is_err() {
            bail!(
                "port {port} on this Mac is taken, and the Windows VM needs it (SSH on {SSH_PORT}, QEMU's monitor on {MONITOR_PORT}). `lsof -nP -iTCP:{port}` names the program that holds it"
            );
        }
    }
    Ok(())
}

/// Start UTM if it does not run. UTM without a window is napped by macOS,
/// and on a busy Mac a napped UTM answered no command for minutes
/// (2026-11-08, load 250). So it starts with App Nap off, for this run of
/// UTM only, and in the background, so that it takes no focus.
fn ensure_utm_runs(sh: &Shell) -> Result<()> {
    if let Ok(pid) = cmd!(sh, "pgrep -x UTM").quiet().ignore_stderr().read() {
        // A UTM that something else started (`utmctl` by hand, a login item)
        // runs under App Nap once hidden: priority 4, and its VM's processors
        // at a seventh of their speed, so boots took 20 minutes and builds
        // half an hour (2026-11-16). This module starts UTM with App Nap off.
        let pid = pid.lines().next().unwrap_or_default().trim().to_owned();
        let args = cmd!(sh, "ps -o args= -p {pid}")
            .quiet()
            .ignore_stderr()
            .read()
            .unwrap_or_default();
        if args.contains("NSAppSleepDisabled") {
            return Ok(());
        }
        let any_vm_runs = cmd!(sh, "utmctl list")
            .quiet()
            .ignore_stderr()
            .read()
            .is_ok_and(|list| list.lines().any(|line| line.contains(" started ")));
        if any_vm_runs {
            eprintln!(
                "ui-windows: UTM was started without App Nap turned off, and a VM runs in it, so it may run slowly; stop the VMs and quit UTM, and the next run starts it as it should"
            );
            return Ok(());
        }
        eprintln!("ui-windows: UTM was started without App Nap turned off; starting it again");
        let _ = cmd!(sh, "osascript -e 'quit app \"UTM\"'")
            .quiet()
            .ignore_stderr()
            .run();
        let deadline = Instant::now() + Duration::from_secs(30);
        while cmd!(sh, "pgrep -x UTM")
            .quiet()
            .ignore_stdout()
            .run()
            .is_ok()
        {
            if Instant::now() > deadline {
                bail!("UTM did not quit within half a minute; quit it by hand and try again");
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    // Right after UTM quits, Launch Services can still refuse to open it
    // (error -600, 2026-11-17 06:06), so the open is tried again for a
    // while.
    let mut tries = 0;
    while let Err(e) = cmd!(sh, "open -g -a UTM --args -NSAppSleepDisabled YES")
        .quiet()
        .ignore_stderr()
        .run()
    {
        tries += 1;
        if tries == 10 {
            bail!("UTM did not open after {tries} tries ({e}); open it once by hand and try again");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while cmd!(sh, "utmctl list")
        .quiet()
        .ignore_stderr()
        .read()
        .is_err()
    {
        if Instant::now() > deadline {
            bail!("UTM did not start within a minute; open it once by hand and try again");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}

/// The VM's status in UTM (`stopped`, `started`, ...), or `None` when UTM
/// does not list it.
fn utm_status(sh: &Shell) -> Option<String> {
    cmd!(sh, "utmctl status {VM}")
        .quiet()
        .ignore_stderr()
        .read()
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// The share of this Mac's memory that is free, in percent, as
/// `memory_pressure` reports it on its last line.
fn free_memory_percent() -> Option<u32> {
    let out = Command::new("memory_pressure")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text.lines().last()?;
    last.rsplit(' ').next()?.trim_end_matches('%').parse().ok()
}

/// How often the watcher looks at the VM.
const WATCH_GAP: Duration = Duration::from_secs(20);

/// How long a watcher that starts waits for an older one to leave. The
/// older one looks every [`WATCH_GAP`] whether a newer build has come. A
/// watcher of a build before item 515 never looks, so the new one gives up
/// and that one goes on, as it did before.
const OLDER_LEAVES_WITHIN: Duration = Duration::from_secs(3 * 20);

/// The watcher of a VM that a run left up: every 20 seconds, while no run
/// holds the VM, it shuts the VM down once the last run ended [`IDLE`] ago
/// or the Mac's free memory falls below [`FREE_MEMORY_FLOOR`]. One watcher
/// runs at a time, the one of the newest build (see `vm_watcher`); it ends
/// when the stamp of the VM left up is gone, or when a newer build's copy
/// has come into `copies`.
fn stop_when_idle(sh: &Shell, home: &Path, copies: &Path) -> Result<()> {
    let open = |name: &str| {
        std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(home.join(name))
            .with_context(|| format!("open {}", home.join(name).display()))
    };
    let own = std::env::current_exe()
        .ok()
        .and_then(|program| crate::vm_watcher::stamp_of(&program))
        .unwrap_or(0);
    let lock = home.join("idle-watch.lock");
    let watcher = open("idle-watch.lock")?;
    let started = Instant::now();
    while watcher.try_lock().is_err() {
        if crate::vm_watcher::leaves_it_to(crate::vm_watcher::holder(&lock), own)
            || started.elapsed() > OLDER_LEAVES_WITHIN
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let runs = open("run.lock")?;
    crate::vm_watcher::sign(&lock, Some(own));
    let watched = watch(sh, home, copies, own, &runs);
    crate::vm_watcher::sign(&lock, None);
    watched
}

/// The looks of the watcher that holds the lock, until it leaves.
fn watch(sh: &Shell, home: &Path, copies: &Path, own: u128, runs: &std::fs::File) -> Result<()> {
    let kept = kept_up_path(home);
    loop {
        std::thread::sleep(WATCH_GAP);
        let Ok(last_run) = std::fs::metadata(&kept).and_then(|m| m.modified()) else {
            return Ok(());
        };
        // The run that brought a newer build has started its watcher, which
        // waits for this one to leave.
        if crate::vm_watcher::newer_came(copies, own) {
            return Ok(());
        }
        // A run holds the VM: it is not idle, and must not be cut.
        if runs.try_lock().is_err() {
            continue;
        }
        let idle = std::time::SystemTime::now()
            .duration_since(last_run)
            .unwrap_or_default();
        let short = free_memory_percent().is_some_and(|free| free < FREE_MEMORY_FLOOR);
        if idle >= IDLE || short || utm_status(sh).as_deref() == Some("stopped") {
            let _ = std::fs::remove_file(&kept);
            if utm_status(sh).as_deref() != Some("stopped") {
                RunningVm {
                    ssh: Ssh::new(home),
                    home: home.to_owned(),
                    found_running: false,
                }
                .shut_down(sh);
            }
            return Ok(());
        }
        let _ = runs.unlock();
    }
}

/// When UTM says that the VM stopped, this Mac's memory as words for the
/// error: how much is free, and how much swap is used. None while the VM
/// runs.
fn stopped_with_memory() -> Option<String> {
    let read = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .stderr(Stdio::null())
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let status = read("utmctl", &["status", VM])?;
    if status != "stopped" {
        return None;
    }
    let free = read("memory_pressure", &[])
        .and_then(|out| out.lines().last().map(str::to_owned))
        .and_then(|line| line.rsplit(' ').next().map(str::to_owned))
        .unwrap_or_else(|| "an unknown share".to_owned());
    let swap = read("sysctl", &["-n", "vm.swapusage"]).unwrap_or_default();
    Some(format!("{free} of its memory free and swap at `{swap}`"))
}

fn is_registered(sh: &Shell) -> bool {
    utm_status(sh).is_some()
}

/// Stop the VM at once if it runs: it is a power cut, so the callers shut
/// Windows down first wherever they can.
fn stop_utm(sh: &Shell) {
    if utm_status(sh).as_deref().is_some_and(|s| s != "stopped") {
        let _ = cmd!(sh, "utmctl stop {VM} --force")
            .quiet()
            .ignore_stderr()
            .run();
        let deadline = Instant::now() + Duration::from_secs(60);
        while utm_status(sh).as_deref().is_some_and(|s| s != "stopped") && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_secs(2));
        }
        // A frozen guest takes no power-off event, and UTM leaves the VM
        // "stopping" (2026-11-16): its process is ended.
        if utm_status(sh).as_deref().is_some_and(|s| s != "stopped") {
            let _ = cmd!(sh, "utmctl stop {VM} --kill")
                .quiet()
                .ignore_stderr()
                .run();
        }
    }
}

/// Whether the bundle still holds the install CDs.
fn has_install_cds(bundle: &Path) -> bool {
    std::fs::read_to_string(bundle.join("config.plist"))
        .is_ok_and(|config| config.contains("<string>windows.iso</string>"))
}

/// The VM's configuration for UTM 4.7 (configuration version 4), as UTM
/// itself writes it for a QEMU VM. `Display` is empty, so UTM runs the VM
/// without a window; the screen and QEMU's monitor come in the extra
/// arguments. The TPM makes UTM use its Secure Boot firmware. The network
/// is QEMU's own NAT (`Emulated`), the one mode in which UTM forwards a port:
/// SSH on this Mac's loopback.
fn config_plist() -> String {
    let random = random_bytes();
    let uuid = format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-4{:01X}{:02X}-{:01X}{:01X}{:02X}-{}",
        random[0],
        random[1],
        random[2],
        random[3],
        random[4],
        random[5],
        random[6] & 0x0f,
        random[7],
        8 | (random[8] & 0x3),
        random[9] & 0x0f,
        random[10],
        random[11..17]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>()
    );
    // A locally administered address, as UTM makes them.
    let mac = format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        (random[17] & 0xfc) | 0x02,
        random[18],
        random[19],
        random[20],
        random[21],
        random[22]
    );
    let drive = |id: &str, image: &str, kind: &str, interface: &str| {
        format!(
            "\t\t<dict>\n\t\t\t<key>Identifier</key>\n\t\t\t<string>{id}</string>\n\t\t\t<key>ImageName</key>\n\t\t\t<string>{image}</string>\n\t\t\t<key>ImageType</key>\n\t\t\t<string>{kind}</string>\n\t\t\t<key>Interface</key>\n\t\t\t<string>{interface}</string>\n\t\t\t<key>InterfaceVersion</key>\n\t\t\t<integer>1</integer>\n\t\t\t<key>ReadOnly</key>\n\t\t\t<{}/>\n\t\t</dict>\n",
            kind == "CD"
        )
    };
    // The firmware tries the drives in this order: the Windows CD first, so
    // that it boots Setup, then the disk that Setup installs to.
    let drives = [
        drive("windows", "windows.iso", "CD", "USB"),
        drive("disk", "disk.qcow2", "Disk", "NVMe"),
        drive("answers", "answers.iso", "CD", "USB"),
    ]
    .concat();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Backend</key>
	<string>QEMU</string>
	<key>ConfigurationVersion</key>
	<integer>4</integer>
	<key>Display</key>
	<array/>
	<key>Drive</key>
	<array>
{drives}	</array>
	<key>Information</key>
	<dict>
		<key>IconCustom</key>
		<false/>
		<key>Name</key>
		<string>{VM}</string>
		<key>Notes</key>
		<string>The Windows test machine of loveletter, made by `cargo xtask ui-windows --setup`. It runs without a window; `cargo xtask ui-windows --run` starts and stops it.</string>
		<key>UUID</key>
		<string>{uuid}</string>
	</dict>
	<key>Input</key>
	<dict>
		<key>MaximumUsbShare</key>
		<integer>3</integer>
		<key>UsbBusSupport</key>
		<string>3.0</string>
		<key>UsbSharing</key>
		<false/>
	</dict>
	<key>Network</key>
	<array>
		<dict>
			<key>Hardware</key>
			<string>virtio-net-pci</string>
			<key>IsolateFromHost</key>
			<false/>
			<key>MacAddress</key>
			<string>{mac}</string>
			<key>Mode</key>
			<string>Emulated</string>
			<key>PortForward</key>
			<array>
				<dict>
					<key>GuestPort</key>
					<integer>22</integer>
					<key>HostAddress</key>
					<string>127.0.0.1</string>
					<key>HostPort</key>
					<integer>{SSH_PORT}</integer>
					<key>Protocol</key>
					<string>TCP</string>
				</dict>
			</array>
		</dict>
	</array>
	<key>QEMU</key>
	<dict>
		<key>AdditionalArguments</key>
		<array>
			<string>-device virtio-ramfb</string>
			<string>-qmp tcp:127.0.0.1:{MONITOR_PORT},server=on,wait=off</string>
		</array>
		<key>BalloonDevice</key>
		<false/>
		<key>DebugLog</key>
		<true/>
		<key>Hypervisor</key>
		<true/>
		<key>PS2Controller</key>
		<false/>
		<key>RNGDevice</key>
		<false/>
		<key>RTCLocalTime</key>
		<false/>
		<key>TPMDevice</key>
		<true/>
		<key>TSO</key>
		<false/>
		<key>UEFIBoot</key>
		<true/>
	</dict>
	<key>Serial</key>
	<array>
		<dict>
			<key>Mode</key>
			<string>Ptty</string>
			<key>Target</key>
			<string>Auto</string>
		</dict>
	</array>
	<key>Sharing</key>
	<dict>
		<key>ClipboardSharing</key>
		<false/>
		<key>DirectoryShareMode</key>
		<string>None</string>
		<key>DirectoryShareReadOnly</key>
		<false/>
	</dict>
	<key>Sound</key>
	<array/>
	<key>System</key>
	<dict>
		<key>Architecture</key>
		<string>aarch64</string>
		<key>CPU</key>
		<string>default</string>
		<key>CPUCount</key>
		<integer>{CPUS}</integer>
		<key>CPUFlagsAdd</key>
		<array/>
		<key>CPUFlagsRemove</key>
		<array/>
		<key>ForceMulticore</key>
		<false/>
		<key>JITCacheSize</key>
		<integer>0</integer>
		<key>MemorySize</key>
		<integer>{MEMORY_MIB}</integer>
		<key>Target</key>
		<string>virt</string>
	</dict>
</dict>
</plist>
"#
    )
}

/// Bytes that differ from run to run, for the VM's UUID and network address.
fn random_bytes() -> [u8; 24] {
    use std::hash::{BuildHasher, Hasher};
    let mut out = [0u8; 24];
    for (i, chunk) in out.chunks_mut(8).enumerate() {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_usize(i);
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        chunk.copy_from_slice(&hasher.finish().to_be_bytes());
    }
    out
}

/// Write an empty qcow2 image (version 3, 64 KiB clusters) of `size`
/// bytes, as `qemu-img create -f qcow2` writes it, so that the setup needs
/// no qemu-img. The file holds only the header, the refcount table, one
/// refcount block and an empty L1 table, and grows as the guest writes. A
/// raw image would not do: UTM names no format for it, and QEMU then keeps
/// the guest from writing the first sector, where Setup puts the partition
/// table.
fn write_empty_qcow2(path: &Path, size: u64) -> Result<()> {
    const CLUSTER: u64 = 1 << 16;
    // Each L1 entry points at an L2 table of CLUSTER / 8 entries, each of
    // which maps one cluster.
    let l1_entries = size.div_ceil(CLUSTER * (CLUSTER / 8));
    let mut header = Vec::with_capacity(112);
    header.extend_from_slice(&0x5146_49fb_u32.to_be_bytes()); // "QFI\xfb"
    header.extend_from_slice(&3_u32.to_be_bytes()); // version
    header.extend_from_slice(&0_u64.to_be_bytes()); // backing file offset
    header.extend_from_slice(&0_u32.to_be_bytes()); // backing file size
    header.extend_from_slice(&16_u32.to_be_bytes()); // cluster bits
    header.extend_from_slice(&size.to_be_bytes());
    header.extend_from_slice(&0_u32.to_be_bytes()); // no encryption
    header.extend_from_slice(&u32::try_from(l1_entries)?.to_be_bytes());
    header.extend_from_slice(&(3 * CLUSTER).to_be_bytes()); // L1 table offset
    header.extend_from_slice(&CLUSTER.to_be_bytes()); // refcount table offset
    header.extend_from_slice(&1_u32.to_be_bytes()); // refcount table clusters
    header.extend_from_slice(&0_u32.to_be_bytes()); // snapshots
    header.extend_from_slice(&0_u64.to_be_bytes()); // snapshots offset
    header.extend_from_slice(&0_u64.to_be_bytes()); // incompatible features
    header.extend_from_slice(&0_u64.to_be_bytes()); // compatible features
    header.extend_from_slice(&0_u64.to_be_bytes()); // autoclear features
    header.extend_from_slice(&4_u32.to_be_bytes()); // 16-bit refcounts
    header.extend_from_slice(&112_u32.to_be_bytes()); // header length
    header.extend_from_slice(&[0; 8]); // zlib compression, padding
    let mut file = File::create(path).with_context(|| format!("create {}", path.display()))?;
    use std::io::{Seek, SeekFrom};
    file.write_all(&header)?;
    // The refcount table names the one refcount block, which counts the
    // four clusters of metadata.
    file.seek(SeekFrom::Start(CLUSTER))?;
    file.write_all(&(2 * CLUSTER).to_be_bytes())?;
    file.seek(SeekFrom::Start(2 * CLUSTER))?;
    file.write_all(&[0, 1, 0, 1, 0, 1, 0, 1])?;
    // The L1 table, all zeros: nothing is allocated yet.
    file.set_len(3 * CLUSTER + l1_entries * 8)?;
    file.sync_all()?;
    Ok(())
}

/// `--screen` and `--keys`: press the keys, one press a moment apart, then
/// save the screen.
fn look(home: &Path, screen: Option<&Path>, keys: &[String]) -> Result<()> {
    let mut monitor = Monitor::connect(Duration::from_secs(10)).context(
        "the VM is not running, or its QEMU does not answer; `utmctl status loveletter-windows` says which",
    )?;
    for press in keys {
        let held: Vec<serde_json::Value> = press
            .split('+')
            .map(|key| serde_json::json!({"type": "qcode", "data": key}))
            .collect();
        monitor
            .execute("send-key", serde_json::json!({ "keys": held }))
            .with_context(|| format!("press `{press}`"))?;
        std::thread::sleep(Duration::from_millis(600));
    }
    if let Some(png) = screen {
        let png = std::path::absolute(png)?;
        monitor.screen(&bundle(home), &png)?;
        println!("ui-windows: the VM's screen is in {}", png.display());
    }
    Ok(())
}

/// The scenario that the run in the VM says it runs now, for the names of
/// the pictures that [`Screens`] saves.
static NOW_RUNNING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// How often [`Screens`] saves the VM's screen. A sheet that a scenario
/// opens stays up for a few seconds at least.
const SCREEN_GAP: Duration = Duration::from_secs(5);

/// Pictures of the VM's screen, saved while the scenarios run.
///
/// With `--screens`, every picture that differs from the one before goes
/// into the folder named. A person who wants to see how a sheet looks in
/// the VM wrote this loop by hand twice (2026-11-21 and 22), and sorted the
/// pictures by size to find the ones that showed something.
///
/// Every run of scenarios also keeps the last pictures of the scenario that
/// runs (`scenario_records::PICTURES` of them, one folder a scenario under
/// `last`). A scenario that fails takes them into its record: the driver
/// waits a minute for a control before it gives up, so a picture taken
/// every five seconds shows the screen as the failure found it. Only the
/// first run of a scenario is pictured, since its record is of that run.
struct Screens {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<usize>>,
    folder: Option<PathBuf>,
}

impl Screens {
    fn start(home: &Path, folder: Option<&Path>, last: &Path) -> Result<Self> {
        let folder = match folder {
            Some(folder) => {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("make the folder {}", folder.display()))?;
                Some(std::path::absolute(folder)?)
            }
            None => None,
        };
        // The pictures of an earlier run must not pass for this one's.
        if last.exists() {
            std::fs::remove_dir_all(last).with_context(|| format!("remove {}", last.display()))?;
        }
        std::fs::create_dir_all(last).with_context(|| format!("create {}", last.display()))?;
        if let Ok(mut now) = NOW_RUNNING.lock() {
            *now = None;
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let bundle = bundle(home);
        let into = folder.clone();
        let last = last.to_path_buf();
        let worker = std::thread::spawn(move || {
            let mut kept = 0;
            let mut shown: Option<Vec<u8>> = None;
            let fresh = last.join(".screen.png");
            // The scenario that the last pictures are of, when it started,
            // and every scenario that has started in this run.
            let mut pictured: Option<(String, Instant)> = None;
            let mut started: std::collections::BTreeSet<String> = Default::default();
            while !stopped.load(std::sync::atomic::Ordering::Relaxed) {
                let scenario = NOW_RUNNING.lock().ok().and_then(|now| now.clone());
                if pictured.as_ref().map(|(name, _)| name) != scenario.as_ref() {
                    // A name that starts a second time is the scenario's
                    // second run, which is not pictured.
                    pictured = scenario
                        .clone()
                        .filter(|name| started.insert(name.clone()))
                        .map(|name| (name, Instant::now()));
                }
                // Between the scenarios nothing is pictured, unless a
                // person asked for every picture.
                if into.is_some() || pictured.is_some() {
                    // The VM may not be up yet, or busy; a picture missed
                    // is taken at the next turn.
                    let taken = Monitor::connect(Duration::from_secs(2))
                        .and_then(|mut monitor| monitor.screen(&bundle, &fresh))
                        .and_then(|()| Ok(std::fs::read(&fresh)?));
                    if let Ok(bytes) = taken
                        && shown.as_ref() != Some(&bytes)
                    {
                        if let Some(into) = &into {
                            kept += 1;
                            let name = scenario.as_deref().unwrap_or("start");
                            let _ =
                                std::fs::write(into.join(format!("{kept:03}-{name}.png")), &bytes);
                        }
                        if let Some((name, since)) = &pictured {
                            let of_scenario = last.join(name);
                            let _ = std::fs::create_dir_all(&of_scenario);
                            let picture =
                                crate::scenario_records::picture_name(since.elapsed().as_secs());
                            let _ = std::fs::write(of_scenario.join(picture), &bytes);
                            for old in crate::scenario_records::pictures_to_drop(&of_scenario) {
                                let _ = std::fs::remove_file(old);
                            }
                        }
                        shown = Some(bytes);
                    }
                    let _ = std::fs::remove_file(&fresh);
                }
                let turn = Instant::now();
                while turn.elapsed() < SCREEN_GAP
                    && !stopped.load(std::sync::atomic::Ordering::Relaxed)
                {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
            kept
        });
        Ok(Screens {
            stop,
            worker: Some(worker),
            folder,
        })
    }

    /// Stop taking pictures, and wait for the one that is being taken.
    fn end(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(kept) = self.worker.take().and_then(|w| w.join().ok())
            && let Some(folder) = &self.folder
        {
            eprintln!(
                "ui-windows: {kept} pictures of the VM's screen, each one different from the one before, in {}",
                folder.display()
            );
        }
    }
}

impl Drop for Screens {
    fn drop(&mut self) {
        self.end();
    }
}

/// QEMU's monitor (QMP), on this Mac's loopback.
struct Monitor {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Monitor {
    /// Connect once QEMU listens, within `limit`.
    fn connect(limit: Duration) -> Result<Self> {
        let deadline = Instant::now() + limit;
        let stream = loop {
            match TcpStream::connect(("127.0.0.1", MONITOR_PORT)) {
                Ok(stream) => break stream,
                Err(e) if Instant::now() > deadline => {
                    return Err(e).context("QEMU's monitor of the Windows VM did not answer");
                }
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(60)))?;
        let mut monitor = Monitor {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        };
        // The greeting, then the handshake that enables the commands.
        let mut greeting = String::new();
        monitor.reader.read_line(&mut greeting)?;
        monitor.execute("qmp_capabilities", serde_json::json!({}))?;
        Ok(monitor)
    }

    /// Run a command and return its result; events in between are skipped.
    fn execute(
        &mut self,
        command: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let request = serde_json::json!({"execute": command, "arguments": arguments});
        writeln!(self.writer, "{request}")?;
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                bail!("QEMU's monitor closed the connection");
            }
            let reply: serde_json::Value = serde_json::from_str(&line)
                .with_context(|| format!("QEMU's monitor sent `{}`", line.trim()))?;
            if let Some(result) = reply.get("return") {
                return Ok(result.clone());
            }
            if let Some(error) = reply.get("error") {
                bail!("QEMU's monitor refused `{command}`: {error}");
            }
        }
    }

    /// How many bytes the guest has read from a drive (`drive<Identifier>`).
    fn bytes_read(&mut self, drive: &str) -> Result<u64> {
        self.drive_stat(drive, "rd_bytes")
    }

    /// How many bytes the guest has written to a drive.
    fn bytes_written(&mut self, drive: &str) -> Result<u64> {
        self.drive_stat(drive, "wr_bytes")
    }

    fn drive_stat(&mut self, drive: &str, stat: &str) -> Result<u64> {
        let stats = self.execute("query-blockstats", serde_json::json!({}))?;
        Ok(stats
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry["device"] == drive)
            .and_then(|entry| entry["stats"][stat].as_u64())
            .unwrap_or(0))
    }

    /// Save the VM's screen as a PNG. QEMU may write only inside the
    /// bundle, so the picture goes there first.
    fn screen(&mut self, bundle: &Path, png: &Path) -> Result<()> {
        let ppm = bundle.join("Data/screen.ppm");
        self.execute(
            "screendump",
            serde_json::json!({"filename": ppm.to_string_lossy()}),
        )?;
        let status = Command::new("sips")
            .args(["-s", "format", "png"])
            .arg(&ppm)
            .arg("--out")
            .arg(png)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        let _ = std::fs::remove_file(&ppm);
        if !status.success() {
            bail!("sips could not turn the VM's screen into a PNG");
        }
        Ok(())
    }
}

/// SSH into the VM on this Mac's loopback, with the key that setup made.
struct Ssh {
    key: PathBuf,
}

impl Ssh {
    fn new(home: &Path) -> Self {
        Ssh {
            key: key_path(home),
        }
    }

    fn options(&self, command: &mut Command) {
        command.arg("-i").arg(&self.key).args([
            "-o",
            "BatchMode=yes",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "UserKnownHostsFile=/dev/null",
            "-o",
            "LogLevel=ERROR",
            "-o",
            "ConnectTimeout=20",
            "-o",
            "ServerAliveInterval=30",
        ]);
    }

    /// `ssh` with a command for cmd.exe in the VM.
    fn command(&self, remote: &str) -> Command {
        let mut c = Command::new("ssh");
        self.options(&mut c);
        c.args(["-p", &SSH_PORT.to_string()])
            .arg(format!("{USER}@127.0.0.1"))
            .arg(remote);
        c
    }

    /// Run a command in the VM with its output streamed here. When ssh
    /// itself fails (it ends with 255, as when the VM stops answering in the
    /// middle of a command), the VM is asked once more, and the error says
    /// whether it froze.
    fn run(&self, remote: &str) -> Result<()> {
        self.run_and_hear(remote).0
    }

    /// [`Self::run`], and the end of what the command printed (the last
    /// [`HEARD_BYTES`] of it at least).
    fn run_and_hear(&self, remote: &str) -> (Result<()>, String) {
        let mut heard = String::new();
        let ran = self.run_into(remote, &mut heard);
        (ran, heard)
    }

    fn run_into(&self, remote: &str, heard: &mut String) -> Result<()> {
        let mut child = self
            .command(remote)
            .stdout(Stdio::piped())
            .spawn()
            .context("run ssh")?;
        // The output goes on to this terminal as it comes, and the time of
        // the last of it is kept: a long silence is the sign to look at the
        // VM (see [`STALL`]).
        let last_output = std::sync::Arc::new(std::sync::Mutex::new(Instant::now()));
        let heard_at = last_output.clone();
        // The scenario that runs now, from the run's own line before each
        // (`--- scenario 3 of 51: shaping, …`), for a run that is lost.
        let running: std::sync::Arc<std::sync::Mutex<Option<String>>> = std::sync::Arc::default();
        let seen = running.clone();
        let mut from_vm = child.stdout.take().context("ssh's output")?;
        let forward = std::thread::spawn(move || {
            let mut chunk = [0u8; 8192];
            let mut out = std::io::stdout();
            let mut heard: Vec<u8> = Vec::new();
            loop {
                let n = match std::io::Read::read(&mut from_vm, &mut chunk) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    // An error here ended the loop without a word, and the
                    // rest of the output with it.
                    Err(e) => {
                        eprintln!(
                            "ui-windows: the output of the command in the VM could not be read to its end ({e}); what it printed after this is lost"
                        );
                        break;
                    }
                };
                if n == 0 {
                    break;
                }
                let _ = std::io::Write::write_all(&mut out, &chunk[..n]);
                let _ = std::io::Write::flush(&mut out);
                // The end of the output is kept, for the check that it
                // came whole (see [`left_out_of`]).
                heard.extend_from_slice(&chunk[..n]);
                if heard.len() > 2 * HEARD_BYTES {
                    heard.drain(..heard.len() - HEARD_BYTES);
                }
                let text = String::from_utf8_lossy(&chunk[..n]);
                if let Some(running) = running_after(&text) {
                    if let Ok(mut now) = NOW_RUNNING.lock() {
                        *now = running.clone();
                    }
                    // A run that is lost goes on from the last scenario
                    // that started.
                    if let Some(name) = running
                        && let Ok(mut now) = seen.lock()
                    {
                        *now = Some(name);
                    }
                }
                if let Ok(mut at) = heard_at.lock() {
                    *at = Instant::now();
                }
            }
            String::from_utf8_lossy(&heard).into_owned()
        });
        let mut last_probe: Option<Instant> = None;
        let mut refused = 0;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            let silent = last_output
                .lock()
                .map(|at| at.elapsed())
                .unwrap_or_default();
            if silent > STALL && last_probe.is_none_or(|at: Instant| at.elapsed() > PROBE_GAP) {
                // A command may be silent for long (the CLI layer is), so
                // the VM is asked on a second connection. A busy VM can
                // refuse one now and then (2026-11-16, during a scenario),
                // so only several refusals in a row mean that it stopped
                // answering.
                last_probe = Some(Instant::now());
                if self
                    .read_within("echo answered", Duration::from_secs(60))
                    .is_ok_and(|out| out.contains("answered"))
                {
                    refused = 0;
                    if let Ok(mut at) = last_output.lock() {
                        *at = Instant::now();
                    }
                } else {
                    refused += 1;
                    eprintln!(
                        "ui-windows: the VM has printed nothing for {} min and refused a new connection ({refused} of {PROBES})",
                        silent.as_secs() / 60
                    );
                }
                if refused >= PROBES {
                    let _ = child.kill();
                    let _ = child.wait();
                    *heard = forward.join().unwrap_or_default();
                    return Err(VmLost {
                        answers: false,
                        running: running.lock().ok().and_then(|r| r.clone()),
                        stopped: stopped_with_memory(),
                    }
                    .into());
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        };
        *heard = forward.join().unwrap_or_default();
        if status.code() == Some(255) {
            let mut lost = self.lost();
            lost.running = running.lock().ok().and_then(|r| r.clone());
            return Err(lost.into());
        }
        if !status.success() {
            bail!("the command in the VM ended with {status}");
        }
        Ok(())
    }

    /// What became of a VM whose SSH connection broke off.
    fn lost(&self) -> VmLost {
        let answers = self
            .read_within("echo answered", Duration::from_secs(60))
            .is_ok_and(|out| out.contains("answered"));
        VmLost {
            answers,
            running: None,
            stopped: (!answers).then(stopped_with_memory).flatten(),
        }
    }

    /// Run a command in the VM and return what it printed; give up after
    /// `limit`, since an SSH login that a booting guest never answers can
    /// hang.
    fn read_within(&self, remote: &str, limit: Duration) -> Result<String> {
        let mut child = self
            .command(remote)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("run ssh")?;
        let deadline = Instant::now() + limit;
        loop {
            if let Some(status) = child.try_wait()? {
                let mut out = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    std::io::Read::read_to_string(&mut stdout, &mut out)?;
                }
                if !status.success() {
                    bail!("the command in the VM ended with {status}");
                }
                return Ok(out);
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!("the VM did not answer within {} s", limit.as_secs());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Copy a file out of the VM (`remote` with forward slashes, `C:/...`).
    fn copy_from(&self, remote: &str, local: &Path) -> Result<()> {
        self.copy_out(remote, local, true)
    }

    /// [`Self::copy_from`] for a file that may rightly be missing (the
    /// slices of a run that left none, the times of a first run): scp's own
    /// "No such file or directory" is kept off the terminal, where it read
    /// as a fault, and the caller says in words what it found.
    fn copy_from_if_there(&self, remote: &str, local: &Path) -> Result<()> {
        self.copy_out(remote, local, false)
    }

    fn copy_out(&self, remote: &str, local: &Path, say: bool) -> Result<()> {
        let mut c = Command::new("scp");
        self.options(&mut c);
        if !say {
            c.stderr(Stdio::null());
        }
        let status = c
            .args(["-q", "-P", &SSH_PORT.to_string()])
            .arg(format!("{USER}@127.0.0.1:{remote}"))
            .arg(local)
            .status()
            .context("run scp")?;
        if !status.success() {
            bail!("scp could not copy {remote} out of the VM ({status})");
        }
        Ok(())
    }

    /// Copy a file into the VM (`remote` with forward slashes, `C:/...`).
    fn copy_to(&self, local: &Path, remote: &str) -> Result<()> {
        let mut c = Command::new("scp");
        self.options(&mut c);
        let status = c
            .args(["-q", "-P", &SSH_PORT.to_string()])
            .arg(local)
            .arg(format!("{USER}@127.0.0.1:{remote}"))
            .status()
            .context("run scp")?;
        if !status.success() {
            bail!(
                "scp could not copy {} into the VM ({status})",
                local.display()
            );
        }
        Ok(())
    }
}

/// A PowerShell command for SSH's cmd.exe, passed encoded, so that no
/// quote in it is lost on the way. Progress is off: PowerShell without a
/// console prints a progress bar as CLIXML on the error output.
fn ps(code: &str) -> String {
    let code = format!("$ProgressPreference = 'SilentlyContinue'; {code}");
    let utf16: Vec<u8> = code.encode_utf16().flat_map(u16::to_le_bytes).collect();
    format!(
        "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}",
        base64(&utf16)
    )
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

const GB: u64 = 1024 * 1024 * 1024;

/// Where the VM, its key and its downloads live:
/// `~/Library/Application Support/Loveletter/windows-vm`.
fn home() -> Result<PathBuf> {
    let home = home_path()?;
    std::fs::create_dir_all(&home).with_context(|| format!("create {}", home.display()))?;
    Ok(home)
}

/// Where the VM and its files live, without creating the folder.
fn home_path() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
            .join("Library/Application Support/Loveletter/windows-vm"),
    )
}

/// The lock that a run holds while it uses the VM. Asking for it creates
/// nothing.
pub fn run_lock_path() -> Result<PathBuf> {
    Ok(home_path()?.join("run.lock"))
}

fn bundle(home: &Path) -> PathBuf {
    home.join(format!("{VM}.utm"))
}

fn key_path(home: &Path) -> PathBuf {
    home.join(format!("{VM}_ed25519"))
}

/// The last picture of the VM's screen that a run took.
fn screen_path(home: &Path) -> PathBuf {
    home.join("screen.png")
}

/// The bytes that a file or folder takes on the disk (a sparse disk image
/// takes less than its length). Only Unix reports the blocks that a file
/// holds; a build for Windows, which never drives this VM, counts each
/// file's length, the most it could take.
fn allocated(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        std::fs::read_dir(path)
            .map(|dir| dir.flatten().map(|e| allocated(&e.path())).sum())
            .unwrap_or(0)
    } else {
        bytes_on_disk(&meta)
    }
}

#[cfg(unix)]
fn bytes_on_disk(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn bytes_on_disk(meta: &std::fs::Metadata) -> u64 {
    meta.len()
}

fn human(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / GB as f64)
}

// Why not the CLI or the UI: no command or window runs xtask. These two
// encoders decide what reaches the VM before anything in it can be seen.
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_vm_that_qemu_left_says_so_and_names_the_memory() {
        let lost = VmLost {
            answers: false,
            running: Some("add_template".to_owned()),
            stopped: Some("47% of its memory free".to_owned()),
        };
        let said = lost.to_string();
        assert!(said.contains("QEMU ended on this Mac"), "{said}");
        assert!(said.contains("47% of its memory free"), "{said}");
        assert!(said.contains("--from add_template"), "{said}");
        let froze = VmLost {
            answers: false,
            running: None,
            stopped: None,
        };
        assert!(froze.to_string().contains("its guest froze"));
    }

    #[test]
    fn a_boot_screen_is_told_by_its_words() {
        assert_eq!(
            boot_screen("choose an option continue exit and continue to windows 11 troubleshoot"),
            BootScreen::RecoveryMenu
        );
        assert_eq!(
            boot_screen("preparing automatic repair"),
            BootScreen::Stopped("Automatic Repair")
        );
        assert_eq!(
            boot_screen("your device ran into a problem and needs to restart"),
            BootScreen::Stopped("a stop error")
        );
        assert_eq!(boot_screen("recycle bin microsoft edge"), BootScreen::Other);
    }

    #[test]
    fn the_run_without_names_takes_the_files_that_are_for_windows() {
        assert!(is_for_windows("#![cfg(all(feature = \"ui\", windows))]"));
        assert!(is_for_windows(
            "#![cfg(all(feature = \"ui\", target_os = \"windows\"))]"
        ));
        // A file for every system, whether or not it names Windows.
        assert!(is_for_windows(
            "#![cfg(feature = \"ui\")]\n Platform::Windows => \"About\","
        ));
        assert!(is_for_windows("#![cfg(feature = \"ui\")]"));
        // A file for another system, or for the systems that have `sh`.
        assert!(!is_for_windows(
            "#![cfg(all(feature = \"ui\", target_os = \"macos\"))]"
        ));
        assert!(!is_for_windows("#![cfg(all(feature = \"ui\", unix))]"));
        // A file whose steps name macOS is still for every system.
        assert!(is_for_windows(
            "#![cfg(feature = \"ui\")]\n Step::OnlyOn(Platform::MacOs, x) target_os = \"macos\""
        ));
        // A file for every system but Windows, though it names Windows.
        assert!(!is_for_windows(
            "#![cfg(all(feature = \"ui\", not(target_os = \"windows\")))]\n Platform::Windows"
        ));
        assert!(!is_for_windows(
            "#![cfg(all(feature = \"ui\", not(windows)))]"
        ));
        // This checkout's own list: the Windows scenarios, and the scenarios
        // for every system; not a file for every system but Windows.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let names = scenarios_for_windows(&root);
        for name in [
            "window_picture",
            "windows_app",
            "windows_driver",
            "windows_open",
        ] {
            assert!(
                names.iter().any(|n| n == name),
                "{name} is missing from {names:?}"
            );
        }
        assert!(names.iter().any(|n| n == "about"), "{names:?}");
        assert!(!names.iter().any(|n| n == "open_font"), "{names:?}");
    }

    // Item 514: of two failed runs of one scenario, one log ended in the
    // middle of the tree, with no line that named the scenario or its step.
    #[test]
    fn the_closing_lines_come_from_the_vms_file_when_the_output_broke_off() {
        let result = "\u{feff}--- 1 of 1 scenarios failed: undo_reveals\r\n    [undo_reveals] step 16: ExpectPresent(\"glyph-cell-ytilde\"): element `glyph-cell-ytilde` not found within 60s\r\n";
        let cut = "--- scenario 1 of 1: undo_reveals, 0 min so far\r\n\r\nrunning 1 test\r\n\
                   tree: list item | glyph-cell-uni2256-menu | uni2256\r\n\
                   tree: image | glyph-cell-uni2256-view | outline:8ea4d25eeef3139d\r\n";
        assert_eq!(
            left_out_of(cut, result),
            [
                "--- 1 of 1 scenarios failed: undo_reveals",
                "    [undo_reveals] step 16: ExpectPresent(\"glyph-cell-ytilde\"): element `glyph-cell-ytilde` not found within 60s"
            ]
        );
        // An output that came whole says it itself, once.
        let whole = format!(
            "{cut}test result: FAILED. 0 passed; 1 failed\r\n--- 1 of 1 scenarios failed: undo_reveals\r\n    [undo_reveals] step 16: …\r\n"
        );
        assert!(left_out_of(&whole, result).is_empty());
        // A run that passed is said too when its last line was lost.
        assert_eq!(
            left_out_of(cut, "--- all 1 scenarios passed\r\n"),
            ["--- all 1 scenarios passed"]
        );
        assert!(left_out_of(cut, "").is_empty());
    }

    #[test]
    fn a_run_names_the_scenario_that_starts_and_goes_on_from_one() {
        assert_eq!(
            scenario_starting("--- scenario 3 of 51: shaping, 2 min so far, about 9 min left")
                .as_deref(),
            Some("shaping")
        );
        assert_eq!(
            scenario_starting("--- scenario 1 of 1: main_window_layout, 0 min so far").as_deref(),
            Some("main_window_layout")
        );
        assert_eq!(scenario_starting("--- 2 of 2 scenarios failed: a, b"), None);
        assert_eq!(scenario_starting("test x ... ok"), None);
        // A measured run names its scenarios in its own words, and says
        // when one runs for the second time.
        assert_eq!(
            scenario_starting("coverage: scenario 3 of 165: glyph_menus, 2 min so far").as_deref(),
            Some("glyph_menus")
        );
        assert_eq!(
            scenario_starting("coverage: scenario glyph_menus runs again alone").as_deref(),
            Some("glyph_menus")
        );
        assert_eq!(
            scenario_starting("coverage: the ui layer on windows begins"),
            None
        );
        // The pictures of a scenario's screen stop with the scenarios.
        assert_eq!(
            running_after(
                "test a ... ok\n--- scenario 2 of 2: kern, 1 min so far\ntest b ... ok\n"
            ),
            Some(Some("kern".to_owned()))
        );
        assert_eq!(running_after("--- all 2 scenarios passed\n"), Some(None));
        assert_eq!(
            running_after("--- 1 of 2 scenarios failed: kern\n"),
            Some(None)
        );
        assert_eq!(
            running_after("coverage: the ui layer on windows took 124 min and passed\n"),
            Some(None)
        );
        assert_eq!(running_after("test a ... ok\n"), None);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let every = scenarios_for_windows(&root);
        let rest = scenarios_from(&root, "parts").unwrap_or_default();
        assert_eq!(rest.first().map(String::as_str), Some("parts"));
        assert_eq!(rest.last(), every.last());
        assert!(rest.len() < every.len());
        assert!(scenarios_from(&root, "no_such_scenario").is_err());
    }

    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"cargo test"), "Y2FyZ28gdGVzdA==");
    }

    #[test]
    fn an_empty_qcow2_has_one_l1_entry_per_512_mib() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("disk.qcow2");
        write_empty_qcow2(&path, 80 * GB)?;
        let bytes = std::fs::read(&path)?;
        assert_eq!(&bytes[..4], b"QFI\xfb");
        assert_eq!(bytes.len(), 3 * 65536 + 160 * 8);
        assert_eq!(&bytes[36..40], &160_u32.to_be_bytes());
        // QEMU's own checker, where it is installed, reads the image as a
        // sound, empty disk of 80 GB.
        if let Ok(out) = Command::new("qemu-img")
            .args(["info", "--output=json"])
            .arg(&path)
            .output()
        {
            let info: serde_json::Value = serde_json::from_slice(&out.stdout)?;
            assert_eq!(info["format"], "qcow2");
            assert_eq!(info["virtual-size"], 80 * GB);
            let check = Command::new("qemu-img").arg("check").arg(&path).output()?;
            assert!(
                check.status.success(),
                "{}",
                String::from_utf8_lossy(&check.stdout)
            );
        }
        Ok(())
    }
}
