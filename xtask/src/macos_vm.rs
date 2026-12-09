//! The macOS blackbox UI suite inside a macOS virtual machine, so it runs
//! while this Mac is locked or busy: a locked Mac shows no window to
//! accessibility, but the VM has its own logged-in session that never locks.
//!
//! The VM is made with lume (MIT; `brew install lume`) from Apple's own
//! restore image, with a fixed 60 GB disk. A small runner of our own
//! (tools/macos-vm/run-vm.swift) runs it and leaves out the sound device
//! that lume always adds. lume hands the VM the host's microphone, and
//! macOS then asks the person at the Mac whether the terminal may use it.
//! The run first takes a copy of the tree (HEAD and the files that differ
//! from it, see `snapshot`), so that edits made during the run cannot reach
//! it. The copy is shared into the VM read-only. The VM copies it onto its
//! own disk and builds there into its own target directory (no incremental
//! cache, line tables only, pruned before and after every run).
//! Before it builds, the run in the VM checks its own floor of free space,
//! sized for the VM's disk (tools/macos-vm/run-ui.sh). It runs
//! the suite one scenario at a time and streams the output back here. The
//! suite always runs instrumented (`cargo xtask test --layer ui` inside).
//! The coverage slices of the scenarios that it ran come back to
//! target/coverage/slices/macos/ui/, and replace only those scenarios'
//! slices. The report is then assembled here.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use xshell::{Shell, cmd};

/// The VM's name in lume.
const VM: &str = "loveletter-ui";
/// The account lume's unattended setup creates.
const USER: &str = "lume";
const PASSWORD: &str = "lume";
const DISK_GB: &str = "60";
const CPUS: &str = "6";
const MEMORY_GB: &str = "8";
/// What a new VM needs on this Mac: the restore image (about 18 GB, deleted
/// after the install) and the VM's disk as it fills (up to 60 GB, about 25 at
/// first).
const FREE_GB_FOR_SETUP: u64 = 40;
/// Where macOS mounts a directory shared into it.
const SHARE: &str = "/Volumes/My Shared Files/loveletter";
/// Written in the VM when setup has finished every step.
const READY_MARK: &str = ".loveletter-vm-ready";

/// Where the VM's run leaves its coverage slices for this Mac to fetch.
const GUEST_SLICES: &str = "coverage-slices";

/// `setup` is the macOS major version for a new VM when `--setup` was given.
/// `report` assembles the coverage report once the slices are back. `files`
/// limits what the run takes from the working tree (see `snapshot::take`).
/// `cargo xtask ui-macos --run "<command>"`: start the VM, run one shell
/// command in it with its output shown here, and stop the VM. The run
/// takes the VM's lock, so it waits for a test run and a test run waits
/// for it. The working tree is shared read-only, as in a test run, at
/// `/Volumes/My Shared Files/loveletter`.
pub fn run_in_vm(sh: &Shell, root: &Path, command: &str) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("the macOS VM runs on a Mac only");
    }
    let lock_path = lume_home()?.join(format!("{VM}.run-lock"));
    let _lock = crate::run_lock::take(
        &lock_path,
        "ui-macos: another run is using the VM; waiting for it to finish",
    )?;
    if !vm_exists() {
        bail!(
            "the macOS VM `{VM}` is not set up. Set it up once with `cargo xtask ui-macos --setup`"
        );
    }
    let vm = start(sh, root)?;
    let ran = vm.ssh.run(command);
    vm.stop();
    ran
}

pub fn ui_macos_vm(
    sh: &Shell,
    root: &Path,
    tests: &[String],
    setup: Option<&str>,
    report: bool,
    files: &[PathBuf],
) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!(
            "ui-macos runs the AppKit suite, so it needs a Mac; on Linux run `cargo xtask linux`"
        );
    }
    crate::snapshot::check_files(root, files)?;
    // A name that is not a scenario is refused here, before the run waits
    // for the VM.
    crate::scenario_names::check(root, "cargo xtask ui-macos", "launch_and_quit", tests)?;
    if cmd!(sh, "lume --version").quiet().read().is_err() {
        bail!(
            "lume, the macOS virtual machine tool, is not installed. Install it with `brew install lume`, then run `cargo xtask ui-macos --setup`"
        );
    }
    // Two runs must never drive the VM at once.
    let lock_path = lume_home()?.join(format!("{VM}.run-lock"));
    let _lock = crate::run_lock::take(
        &lock_path,
        "ui-macos: another run is using the VM; waiting for it to finish",
    )?;
    if let Some(macos) = setup {
        return set_up(sh, root, macos);
    }
    if !vm_exists() {
        bail!(
            "the macOS VM `{VM}` that runs the UI suite is not set up. Set it up once with `cargo xtask ui-macos --setup` (about an hour; it downloads Apple's 20 GB restore image), or run the suite on this Mac with `cargo xtask ui-macos --host`"
        );
    }
    let started = Instant::now();
    let copy = crate::snapshot::take(root, &crate::snapshot::place()?, "macos-vm", files)?;
    eprintln!("ui-macos: {}", copy.summary());
    // This Mac reads the suite's pictures (see host_reader). Its reader is
    // built first, because the reader that the VM's build makes cannot run
    // its accurate recogniser. It is built from the copy, in this checkout's
    // own folder, so it waits for no other build.
    let gates = crate::gate_folder(root);
    {
        let _in_copy = sh.push_dir(&copy.dir);
        cmd!(sh, "cargo build -q -p loveletter-ocr --target-dir {gates}").run()?;
    }
    let reader = gates.join("debug/loveletter-ocr");
    let reader_port = crate::host_reader::lend(reader)?;
    let prepared = started.elapsed();
    let vm = start(sh, &copy.dir)?;
    let vm_started = started.elapsed();
    let ready = vm.ssh.holds_file(&format!("~/{READY_MARK}"));
    if !matches!(ready, Ok(true)) {
        vm.stop();
        ready?;
        bail!(
            "the macOS VM `{VM}` exists but its setup did not finish. Run `cargo xtask ui-macos --setup` again; it picks up where it stopped"
        );
    }
    // The suite's own switches reach it inside the VM: a longer wait, the
    // accessibility tree printed on a failure, how long each step took, the
    // timing lines of the app's own blocks, the floor of free space that a
    // gate needs to start, or how long one scenario may run.
    let guest_port = crate::host_reader::GUEST_PORT;
    let mut args = format!("LOVELETTER_READER_PORT={guest_port} ");
    // The VM's copy of the tree has no git; its slices name the copy.
    for (name, value) in crate::coverage_slices::Stamp::env_for_copy(&copy.commit, copy.dirty()) {
        args.push_str(&format!("{name}={value} "));
    }
    for name in [
        "LOVELETTER_UI_TIMEOUT_SECS",
        "LOVELETTER_UI_TREE",
        "LOVELETTER_UI_TIMES",
        "LOVELETTER_TIMING",
        "LOVELETTER_DISK_FLOOR_GB",
        crate::running_scenarios::LIMIT_SWITCH,
    ] {
        if let Ok(value) = std::env::var(name)
            && value.chars().all(|c| c.is_ascii_alphanumeric())
        {
            args.push_str(&format!("{name}={value} "));
        }
    }
    if crate::picture::wanted().is_some() {
        // An older picture in the VM must not pass for this run's.
        let _ = vm.ssh.read(&format!("rm -rf ~/{GUEST_PICTURES}"));
        args.push_str(&format!(
            "{}=$HOME/{GUEST_PICTURES} ",
            crate::picture::DIR_SWITCH
        ));
    }
    args.push_str(&format!(
        "bash '{SHARE}/tools/macos-vm/run-ui.sh' '{SHARE}'"
    ));
    for t in tests {
        args.push(' ');
        args.push_str(t);
    }
    let suite = vm.ssh.run_forwarding(&args, guest_port, reader_port);
    let suite_ended = started.elapsed();
    if let Some(out) = crate::picture::wanted() {
        let brought = vm
            .ssh
            .read_bytes(&format!("cat ~/{GUEST_PICTURES}/macos.png"))
            .and_then(|png| {
                let file = out.join("macos.png");
                std::fs::write(&file, png).with_context(|| format!("write {}", file.display()))
            });
        crate::picture::fetched("macOS", brought);
    }
    // The scenarios that failed left their records.
    if let Err(e) = fetch_records(&vm.ssh, root) {
        eprintln!(
            "ui-macos: the records of the failed scenarios could not be fetched from the VM: {e:#}"
        );
    }
    // The scenarios that ran left slices, passed or failed.
    let fetched = fetch_slices(&vm.ssh, &crate::coverage::slices_dir(root));
    let slices_fetched = started.elapsed();
    vm.stop();
    let vm_stopped = started.elapsed();
    match fetched {
        Ok(0) => eprintln!("ui-macos: the run in the VM left no coverage slices"),
        Ok(n) => eprintln!("ui-macos: fetched {n} coverage slices from the VM"),
        Err(e) => {
            eprintln!("ui-macos: the coverage slices could not be fetched from the VM: {e:#}")
        }
    }
    if report {
        crate::coverage::refresh_report(root);
    }
    // The parts of the run, so that a person who waits on it sees which
    // part to shorten: a look at one dialog took five runs of this, and
    // the one total could not say whether the VM or the build cost them.
    let minutes = |d: std::time::Duration| d.as_secs_f64() / 60.0;
    let ended = started.elapsed();
    println!(
        "ui-macos: {:.1} min: {:.1} for the copy of the tree and the reader, {:.1} for the VM to start, {:.1} for the build and the scenarios in the VM, {:.1} for the coverage slices to come, {:.1} for the VM to stop, {:.1} for the report",
        minutes(ended),
        minutes(prepared),
        minutes(vm_started.saturating_sub(prepared)),
        minutes(suite_ended.saturating_sub(vm_started)),
        minutes(slices_fetched.saturating_sub(suite_ended)),
        minutes(vm_stopped.saturating_sub(slices_fetched)),
        minutes(ended.saturating_sub(vm_stopped)),
    );
    suite.with_context(|| {
        format!(
            "the blackbox UI suite failed inside the VM; the failing scenarios are listed above.{}",
            copy.failure_hint(root)
        )
    })
}

/// `cargo xtask ui-macos <file>::<test>`: single tests of UI scenarios in
/// the VM, alone (see `one_test`). This Mac builds the programs plainly in
/// the checkout's own build folder, where a second try compiles only what
/// changed, and puts them into the copy of the tree that the VM shares. The
/// VM builds nothing and measures nothing: `tools/macos-vm/run-one-test.sh`
/// runs the tests with their output as it comes. Left out is what a gate
/// adds: the instrumented build in the VM, the coverage and its slices, the
/// second run, the prune and the report. A run that fails leaves its record
/// in the VM, and it comes back as a whole run's does.
pub fn one_test(
    sh: &Shell,
    root: &Path,
    tests: &[crate::one_test::OneTest],
    times: u32,
    files: &[PathBuf],
) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!(
            "ui-macos runs the AppKit suite, so it needs a Mac; on Linux run `cargo xtask linux`"
        );
    }
    crate::snapshot::check_files(root, files)?;
    if cmd!(sh, "lume --version").quiet().read().is_err() {
        bail!(
            "lume, the macOS virtual machine tool, is not installed. Install it with `brew install lume`, then run `cargo xtask ui-macos --setup`"
        );
    }
    // Two runs must never drive the VM at once.
    let lock_path = lume_home()?.join(format!("{VM}.run-lock"));
    let _lock = crate::run_lock::take(
        &lock_path,
        "ui-macos: another run is using the VM; waiting for it to finish",
    )?;
    if !vm_exists() {
        bail!(
            "the macOS VM `{VM}` that runs the UI suite is not set up. Set it up once with `cargo xtask ui-macos --setup` (about an hour; it downloads Apple's 20 GB restore image)"
        );
    }
    let started = Instant::now();
    let programs = programs_built_here(root, &crate::one_test::files(tests))?;
    let built = started.elapsed();
    let copy = crate::snapshot::take(root, &crate::snapshot::place()?, "macos-vm", files)?;
    eprintln!("ui-macos: {}", copy.summary());
    crate::windows_programs::place_in(&copy.dir, PROGRAMS, Some(&programs))?;
    // This Mac reads the pictures of a test that reads text, as in a whole
    // run (see host_reader).
    let gates = crate::gate_folder(root);
    {
        let _in_copy = sh.push_dir(&copy.dir);
        cmd!(sh, "cargo build -q -p loveletter-ocr --target-dir {gates}").run()?;
    }
    let reader_port = crate::host_reader::lend(gates.join("debug/loveletter-ocr"))?;
    let prepared = started.elapsed();
    let vm = start(sh, &copy.dir)?;
    let vm_started = started.elapsed();
    let guest_port = crate::host_reader::GUEST_PORT;
    let mut args = format!("LOVELETTER_READER_PORT={guest_port} ");
    for name in [
        "LOVELETTER_UI_TIMEOUT_SECS",
        "LOVELETTER_UI_TREE",
        "LOVELETTER_UI_TIMES",
        "LOVELETTER_TIMING",
        crate::running_scenarios::LIMIT_SWITCH,
    ] {
        if let Ok(value) = std::env::var(name)
            && value.chars().all(|c| c.is_ascii_alphanumeric())
        {
            args.push_str(&format!("{name}={value} "));
        }
    }
    args.push_str(&format!(
        "bash '{SHARE}/tools/macos-vm/run-one-test.sh' '{SHARE}' {}",
        crate::one_test::script_arguments(tests, times).join(" ")
    ));
    let ran = vm.ssh.run_forwarding(&args, guest_port, reader_port);
    let tests_ended = started.elapsed();
    // Only a run that failed left a record.
    if ran.is_err()
        && let Err(e) = fetch_records(&vm.ssh, root)
    {
        eprintln!(
            "ui-macos: the record of the failed test could not be fetched from the VM: {e:#}"
        );
    }
    vm.stop();
    println!(
        "{}",
        crate::one_test::parts_line(
            "ui-macos",
            &[
                ("for this Mac to build the programs", built),
                (
                    "for the copy of the tree and the reader",
                    prepared.saturating_sub(built)
                ),
                ("for the VM to start", vm_started.saturating_sub(prepared)),
                (
                    "for the tests in the VM",
                    tests_ended.saturating_sub(vm_started)
                ),
                (
                    "for the VM to stop",
                    started.elapsed().saturating_sub(tests_ended)
                ),
            ]
        )
    );
    ran.with_context(|| {
        format!(
            "the run of single tests failed inside the VM; the test's output is above.{}",
            copy.failure_hint(root)
        )
    })
}

/// The folder in the copy of the tree that holds the programs of a run of
/// single tests. `tools/macos-vm/run-one-test.sh` runs them from there.
const PROGRAMS: &str = "macos-programs";

/// Build on this Mac, plainly, what a run of single tests runs in the VM:
/// the app, the CLI that every scenario checks it against, the reader, and
/// the programs of the scenario files named. They are built in the
/// checkout's own build folder, as `cargo test` builds them, so a second
/// try compiles only what changed. The VM's six cores and its instrumented
/// build took minutes for the same change.
fn programs_built_here(
    root: &Path,
    scenarios: &[String],
) -> Result<crate::windows_programs::Programs> {
    let started = Instant::now();
    let status = Command::new("cargo")
        .current_dir(root)
        .args(["build", "--bins"])
        .args(["-p", "loveletter-ui-macos", "-p", "loveletter-cli"])
        .args(["-p", "loveletter-ocr"])
        .status()
        .context("run cargo build")?;
    if !status.success() {
        bail!("the app did not build on this Mac (the errors are above), so no test ran in the VM");
    }
    let mut test = Command::new("cargo");
    test.current_dir(root).args([
        "test",
        "--no-run",
        "--message-format=json-render-diagnostics",
        "-p",
        "loveletter-ui-blackbox",
        "--features",
        "ui",
    ]);
    for scenario in scenarios {
        test.args(["--test", scenario]);
    }
    let out = test
        .stderr(Stdio::inherit())
        .output()
        .context("run cargo test --no-run")?;
    if !out.status.success() {
        bail!(
            "the scenario programs did not build on this Mac (the errors are above), so no test ran in the VM"
        );
    }
    let folder = crate::target_dir_in_use()?.join("debug");
    let mut programs: crate::windows_programs::Programs =
        ["loveletter-macos", "loveletter", "loveletter-ocr"]
            .iter()
            .map(|name| (PathBuf::from(name), folder.join(name)))
            .collect();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some((name, program)) = crate::windows_programs::test_program(line) {
            programs.push((PathBuf::from(name), program));
        }
        if let Some((file, program)) = crate::windows_programs::helper_program(line) {
            programs.push((PathBuf::from(file), program));
        }
    }
    eprintln!(
        "ui-macos: built {} programs on this Mac in {:.0} s; the VM runs them as they are",
        programs.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(programs)
}

/// The folder in the VM's home that a `cargo xtask picture` run keeps its
/// picture in.
const GUEST_PICTURES: &str = "loveletter-pictures";

/// The report's folder in the VM's copy of the tree, where a run there
/// keeps the records of the scenarios that failed.
const GUEST_REPORT: &str = "~/loveletter/target/coverage";

/// Bring the records of the scenarios that failed out of the VM, into this
/// tree's `target/coverage/` (see `scenario_records`), and say where each
/// one is.
fn fetch_records(ssh: &Ssh, root: &Path) -> Result<()> {
    use crate::scenario_records::{arrived_line, pack_command, take_in_packed};
    let tar = ssh.read_bytes(&pack_command(GUEST_REPORT))?;
    if tar.is_empty() {
        return Ok(());
    }
    let staging = tempfile::tempdir()?;
    let packed = staging.path().join("records.tar");
    std::fs::write(&packed, tar)?;
    for record in take_in_packed(&packed, &crate::coverage::report_dir(root))? {
        eprintln!("{}", arrived_line(&record, 0));
    }
    Ok(())
}

/// Copy the slices that the run left in the VM into `into` (`macos/ui/<scenario>.json`),
/// replacing the ones of the same scenarios. Returns how many came.
fn fetch_slices(ssh: &Ssh, into: &Path) -> Result<usize> {
    let tar = ssh.read_bytes(&format!(
        "cd ~/{GUEST_SLICES} 2>/dev/null && tar -cf - . || true"
    ))?;
    if tar.is_empty() {
        return Ok(0);
    }
    // Unpacked beside the slices first, then moved in one by one, so the
    // report never reads a half-unpacked slice.
    let parent = into.parent().unwrap_or(into);
    std::fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let mut unpack = Command::new("tar")
        .arg("-xf")
        .arg("-")
        .arg("-C")
        .arg(staging.path())
        .stdin(Stdio::piped())
        .spawn()
        .context("run tar")?;
    if let Some(mut stdin) = unpack.stdin.take() {
        std::io::Write::write_all(&mut stdin, &tar)?;
    }
    let status = unpack.wait()?;
    if !status.success() {
        bail!("tar could not unpack the slices ({status})");
    }
    let mut count = 0;
    for slice in crate::coverage_slices::read_all(staging.path())? {
        slice.write(into)?;
        count += 1;
    }
    Ok(count)
}

/// Create the VM and prepare it:
/// - an unattended install with automatic login and SSH;
/// - System Integrity Protection off (so the Accessibility grant can be written);
/// - no automatic software updates, and none of the downloaded ones kept;
/// - Command Line Tools;
/// - rustup with this repository's toolchain;
/// - the Accessibility grant for the test runner.
///
/// Each step is skipped when already done, so running setup again resumes
/// an interrupted setup.
fn set_up(sh: &Shell, root: &Path, macos: &str) -> Result<()> {
    match vm_info(sh)? {
        Some(vm) if vm.status == "provisioning" => bail!(
            "the macOS VM `{VM}` is half created (an earlier setup stopped during the install). Delete it with `lume delete {VM}` and run `cargo xtask ui-macos --setup` again"
        ),
        Some(_) => {
            // A VM on another major version is not replaced silently: the
            // owner deletes it, which frees its disk before the new download.
            let vm = start(sh, root)?;
            let version = vm.ssh.read("sw_vers -productVersion").unwrap_or_default();
            vm.stop();
            let version = version.trim();
            if version.split('.').next() != Some(macos) {
                bail!(
                    "the VM `{VM}` runs macOS {version}, not {macos}. To replace it, delete it with `lume delete {VM}` (frees its disk) and run `cargo xtask ui-macos --setup --macos {macos}`; to keep it, run `cargo xtask ui-macos --setup --macos {}`",
                    version.split('.').next().unwrap_or(version)
                );
            }
            eprintln!("ui-macos: the VM `{VM}` exists (macOS {version}); finishing its setup");
        }
        None => create(sh, root, macos)?,
    }
    stop_lume(sh);
    if !sip_is_off(sh, root)? {
        eprintln!(
            "ui-macos: turning System Integrity Protection off inside the VM, so the Accessibility grant can be written (about three minutes)"
        );
        sip_off_in_recovery(sh)?;
        if !sip_is_off(sh, root)? {
            bail!(
                "System Integrity Protection is still on in the VM. Turn it off by hand: `lume run {VM} --recovery-mode true` opens a window; choose Options, Continue, the language, then Utilities > Terminal, type `csrutil disable`, answer y and the password `{PASSWORD}`, and `shutdown -h now`. Then run `cargo xtask ui-macos --setup` again"
            );
        }
    }
    let vm = start(sh, root)?;
    let setup = vm.ssh.run(&format!(
        "bash '{SHARE}/tools/macos-vm/setup-guest.sh' '{SHARE}' '{PASSWORD}' '{READY_MARK}'"
    ));
    vm.stop();
    setup.context("the VM's setup stopped; the step that failed is printed above. Run `cargo xtask ui-macos --setup` again to retry")?;
    eprintln!(
        "ui-macos: `{VM}` is ready; run `cargo xtask ui-macos` for the whole suite, or name scenarios"
    );
    Ok(())
}

/// Download Apple's newest restore image of the given macOS major version
/// for virtual Macs and install it into a new VM with lume's unattended
/// setup (automatic login and SSH, account `lume`).
fn create(sh: &Shell, root: &Path, macos: &str) -> Result<()> {
    // A Mac installs a macOS guest only up to its own version: a newer one
    // fails mid-install with "Installation requires a software update"
    // (VZErrorDomain 10006). This is reported before anything is downloaded.
    let host = cmd!(sh, "sw_vers -productVersion").quiet().read()?;
    let host = host.trim();
    let host_major: u32 = host
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .context("sw_vers prints this Mac's macOS version")?;
    let wanted: u32 = macos
        .parse()
        .with_context(|| format!("`{macos}` is not a macOS major version such as 27"))?;
    if wanted > host_major {
        bail!(
            "a macOS {wanted} VM needs this Mac on macOS {wanted} or later, and it runs macOS {host}: the Virtualization framework installs a guest only up to the host's own version. Update this Mac (System Settings > General > Software Update), then run `cargo xtask ui-macos --setup --macos {wanted}`; or set up the version this Mac runs with `--macos {host_major}`"
        );
    }
    let free = free_gb(sh)?;
    if free < FREE_GB_FOR_SETUP {
        bail!(
            "a new macOS VM needs about {FREE_GB_FOR_SETUP} GB free and this Mac has {free} GB. Free space first: `cargo xtask prune` shrinks target/, and `cargo clean` empties it"
        );
    }
    let url = restore_image_url(sh, macos)?;
    let file = url.rsplit('/').next().unwrap_or("restore.ipsw");
    let cache = lume_home()?.join("cache");
    std::fs::create_dir_all(&cache)?;
    let ipsw = cache.join(file);
    // curl, not lume, fetches it: curl resumes a download the network
    // dropped, and lume starts over.
    eprintln!(
        "ui-macos: downloading {file} (about 20 GB; an interrupted download resumes) to {}",
        ipsw.display()
    );
    cmd!(
        sh,
        "curl -L -C - --retry 30 --retry-all-errors --progress-bar -o {ipsw} {url}"
    )
    .run()
    .context(
        "the restore image did not download; run `cargo xtask ui-macos --setup` again to resume",
    )?;
    // The Virtualization framework installs only what this Mac can run.
    let runner = runner(sh, root)?;
    let check = Command::new(&runner)
        .arg("--check")
        .arg(&ipsw)
        .output()
        .context("run the VM runner's check")?;
    if !check.status.success() {
        let host = cmd!(sh, "sw_vers -productVersion")
            .quiet()
            .read()
            .unwrap_or_default();
        bail!(
            "this Mac (macOS {}) cannot run {file} in a virtual machine: {}. Update this Mac first, or set up an older version with `--macos <major>`; the image stays in {} for the next try",
            host.trim(),
            String::from_utf8_lossy(&check.stderr).trim(),
            cache.display()
        );
    }
    eprintln!("ui-macos: installing macOS into `{VM}` (about half an hour)");
    // lume's log goes to the terminal and to a file, which is read back on
    // failure.
    let log = cache.join("lume-create.log");
    let created = Command::new("bash")
        .args([
            "-o",
            "pipefail",
            "-c",
            r#"lume create "$0" --ipsw "$1" --unattended tahoe --cpu "$2" --memory "$3" --disk-size "$4" 2>&1 | tee "$5""#,
            VM,
        ])
        .arg(&ipsw)
        .args([CPUS, MEMORY_GB, DISK_GB])
        .arg(&log)
        .status()
        .context("run lume create")?;
    if !created.success() {
        let said = std::fs::read_to_string(&log).unwrap_or_default();
        if said.contains("requires a software update") {
            bail!(
                "this Mac cannot install {file} in a virtual machine yet: the Virtualization framework says \"Installation requires a software update\" (VZErrorDomain 10006). Update this Mac to the newest macOS (System Settings > General > Software Update), then run `cargo xtask ui-macos --setup --macos {macos}` again. The image stays in {} so it is not downloaded again; delete it to free its space",
                cache.display()
            );
        }
        bail!(
            "lume could not create the VM; its log is above and in {}",
            log.display()
        );
    }
    let _ = std::fs::remove_file(&log);
    // The VM holds what it needs; the image only takes up space now.
    std::fs::remove_file(&ipsw)?;
    Ok(())
}

/// The newest restore image of a macOS major version that Apple publishes
/// for virtual Macs (VirtualMac2,1), from Apple's own catalog.
fn restore_image_url(sh: &Shell, macos: &str) -> Result<String> {
    let catalog = "https://mesu.apple.com/assets/macos/com_apple_macOSIPSW/com_apple_macOSIPSW.xml";
    let xml = cmd!(sh, "curl -fsSL {catalog}")
        .quiet()
        .read()
        .context("could not read Apple's list of restore images; is this Mac online?")?;
    let prefix = format!("UniversalMac_{macos}.");
    let mut found: Vec<(Vec<u32>, String)> = xml
        .split("<string>")
        .filter_map(|chunk| chunk.split("</string>").next())
        .filter(|url| url.starts_with("https://") && url.ends_with("_Restore.ipsw"))
        .filter_map(|url| {
            let name = url.rsplit('/').next()?;
            let version = name.strip_prefix("UniversalMac_")?.split('_').next()?;
            name.starts_with(&prefix).then(|| {
                let parts = version.split('.').filter_map(|n| n.parse().ok()).collect();
                (parts, url.to_owned())
            })
        })
        .collect();
    found.sort();
    // Apple's list keeps only the newest release; the newest image this
    // Mac supports comes from the Virtualization framework (`lume ipsw`).
    if found.is_empty()
        && let Ok(out) = cmd!(sh, "lume ipsw").quiet().ignore_stderr().read()
        && let Some(url) = out
            .lines()
            .rev()
            .find(|l| l.starts_with("https://") && l.contains(&format!("/{prefix}")))
    {
        return Ok(url.trim().to_owned());
    }
    match found.pop() {
        Some((_, url)) => Ok(url),
        None => bail!(
            "neither Apple's list nor this Mac offers a macOS {macos} restore image for virtual Macs; set up another major version with `--macos <major>`"
        ),
    }
}

/// Turn SIP off the way a person does it: boot Recovery, open Terminal,
/// run `csrutil disable`. Recovery has no SSH, so the clicks and keys go in
/// over the VM's VNC screen with vncdotool (MIT). vncdotool is kept in a
/// virtual environment of its own next to lume's VMs. (`lume sip off` does
/// the same but, on macOS 26.6, opens the Recovery menu instead of
/// Utilities.) The click positions are for lume's default 1024×768 display,
/// which VNC serves at 1920×1440. They are the same on macOS 26.6 and 27.
/// The caller checks the result with `csrutil status`.
fn sip_off_in_recovery(sh: &Shell) -> Result<()> {
    let tools = lume_home()?.join("tools");
    let vncdo = tools.join("bin/vncdo");
    if !vncdo.exists() {
        cmd!(sh, "python3 -m venv {tools}").run()?;
        let pip = tools.join("bin/pip");
        cmd!(sh, "{pip} install --quiet vncdotool").run()?;
    }
    stop_lume(sh);
    let port = "5999";
    let secret = "loveletter";
    cmd!(
        sh,
        "lume run {VM} --recovery-mode true --display none --detach --vnc-port {port} --vnc-password {secret}"
    )
    .quiet()
    .run()?;
    let server = format!("127.0.0.1::{port}");
    let vnc = |args: &[&str]| -> Result<()> {
        cmd!(sh, "{vncdo} -s {server} -p {secret} {args...}")
            .quiet()
            .ignore_stderr()
            .run()?;
        Ok(())
    };
    let pause = |secs: u64| std::thread::sleep(Duration::from_secs(secs));
    // Wait for a screen by watching it: a black screen captures to a small
    // PNG, a drawn one to a large one. Watching also keeps a VNC client
    // attached while Recovery loads. On macOS 27, the VM stopped twice during
    // that load when no client was watching, and never while a capture ran.
    let frame = lume_home()?.join("loveletter-ui-recovery.png");
    let wait_for_screen = |min_bytes: u64, limit: u64| -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(limit);
        loop {
            pause(4);
            let _ = std::fs::remove_file(&frame);
            vnc(&["capture", &frame.to_string_lossy()])?;
            let bytes = std::fs::metadata(&frame).map(|m| m.len()).unwrap_or(0);
            if bytes >= min_bytes {
                pause(3);
                return Ok(());
            }
            if Instant::now() > deadline {
                bail!(
                    "the VM's Recovery screen did not appear within {limit} s; look at {} for what it showed",
                    frame.display()
                );
            }
        }
    };
    // The startup picker: Options, then Continue under it.
    wait_for_screen(30_000, 120)?;
    vnc(&["move", "1183", "627", "click", "1"])?;
    pause(2);
    vnc(&["move", "1183", "883", "click", "1"])?;
    // Recovery loads, then asks for a language: the arrow keeps English.
    pause(10);
    wait_for_screen(100_000, 240)?;
    vnc(&["move", "1692", "1260", "click", "1"])?;
    pause(20);
    // Utilities > Terminal.
    vnc(&["move", "487", "28", "click", "1"])?;
    pause(2);
    vnc(&["move", "497", "192", "click", "1"])?;
    pause(6);
    vnc(&["type", "csrutil disable", "key", "enter"])?;
    pause(5);
    vnc(&["type", "y", "key", "enter"])?;
    pause(4);
    vnc(&["type", PASSWORD, "key", "enter"])?;
    pause(10);
    vnc(&["type", "shutdown -h now", "key", "enter"])?;
    let deadline = Instant::now() + Duration::from_secs(120);
    while vm_info(sh)?.is_some_and(|vm| vm.status == "running") && Instant::now() < deadline {
        pause(3);
    }
    stop_lume(sh);
    Ok(())
}

/// Whether SIP is off in the VM, read with `csrutil status`.
fn sip_is_off(sh: &Shell, root: &Path) -> Result<bool> {
    let vm = start(sh, root)?;
    let status = vm.ssh.read("csrutil status").unwrap_or_default();
    vm.stop();
    Ok(status.contains("disabled"))
}

#[derive(Debug)]
struct VmInfo {
    status: String,
}

/// The VM as lume reports it, or `None` when there is none.
fn vm_info(sh: &Shell) -> Result<Option<VmInfo>> {
    let Ok(out) = cmd!(sh, "lume get {VM} --format json")
        .quiet()
        .ignore_stderr()
        .read()
    else {
        return Ok(None);
    };
    let v: serde_json::Value =
        serde_json::from_str(&out).context("lume get prints the VM as JSON")?;
    let vm = v.get(0).unwrap_or(&v);
    Ok(Some(VmInfo {
        status: vm["status"].as_str().unwrap_or("unknown").to_owned(),
    }))
}

/// lume's folder for the VM: its configuration, disk and firmware.
fn vm_dir() -> Result<PathBuf> {
    Ok(lume_home()?.join(VM))
}

/// Whether lume has finished making the VM.
fn vm_exists() -> bool {
    vm_dir().is_ok_and(|dir| {
        dir.join("config.json").exists()
            && dir.join("disk.img").exists()
            && !dir.join(".provisioning").exists()
    })
}

/// A VM started by the runner, reachable over SSH.
#[derive(Debug)]
struct RunningVm {
    runner: Child,
    ssh: Ssh,
}

impl RunningVm {
    /// Shut the VM down from inside, so what it wrote reaches its disk, and
    /// stop the runner only if the guest has not gone within a minute.
    fn stop(mut self) {
        let _ = self.ssh.read(&format!(
            "sync; printf '%s\\n' '{PASSWORD}' | sudo -S -p '' shutdown -h now"
        ));
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if matches!(self.runner.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        // SIGTERM: the runner stops the VM at once.
        let _ = Command::new("kill")
            .arg(self.runner.id().to_string())
            .status();
        let _ = self.runner.wait();
    }
}

/// The programs that run the macOS VM on this Mac, the one that does the
/// work first: the system's own service that runs a VM, and the runner that
/// this module builds and that asks the service for one.
const RUNNER_HOSTS: [&str; 2] = [
    "com.apple.Virtualization.VirtualMachine",
    "loveletter-run-vm",
];

/// Start the VM with the runner and the working tree shared read-only, and
/// wait until it answers over SSH.
fn start(sh: &Shell, root: &Path) -> Result<RunningVm> {
    // lume and the runner must not both run the same disk.
    stop_lume(sh);
    let runner = runner(sh, root)?;
    let dir = vm_dir()?;
    let log = File::create(dir.join("run-vm.log"))?;
    let mut child = Command::new(&runner)
        .arg(&dir)
        .arg(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()
        .with_context(|| format!("start {}", runner.display()))?;
    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("config.json"))?)
            .context("lume's config.json for the VM is JSON")?;
    let mac = config["macAddress"]
        .as_str()
        .context("the VM's config.json names no network address")?
        .to_owned();
    let started = Instant::now();
    let deadline = started + Duration::from_secs(300);
    let mut said_held = false;
    loop {
        // The same look that stops a Windows start (see `held_down`). Here
        // it only says what it sees: nobody has measured this runner beside
        // a program that the system favours, and this start waits five
        // minutes at most.
        if !said_held
            && started.elapsed() >= crate::held_down::READ_AFTER
            && let Some(held) = crate::held_down::held_down_now(&RUNNER_HOSTS)
        {
            eprintln!(
                "ui-macos: {}, so the VM may answer slowly or not at all; the start waits for it as usual",
                held.facts("the VM's runner")
            );
            said_held = true;
        }
        if let Ok(Some(status)) = child.try_wait() {
            let log = std::fs::read_to_string(dir.join("run-vm.log")).unwrap_or_default();
            bail!(
                "the macOS VM `{VM}` did not start ({status}): {}",
                log.trim()
            );
        }
        // The address may be the last boot's lease while the guest is still
        // starting. A refused or timed-out login is waited out, like a
        // missing address.
        let mut last = String::new();
        if let Some(ip) = leased_ip(&mac) {
            match Ssh::new(ip) {
                Ok(ssh) if ssh.read("true").is_ok() => {
                    return Ok(RunningVm { runner: child, ssh });
                }
                Ok(_) => {}
                Err(e) => last = format!(" (last try: {e:#})"),
            }
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            bail!(
                "the macOS VM `{VM}` started but did not answer over SSH within five minutes{last}. Look at it with `lume run {VM}` (a window opens), or delete it with `lume delete {VM}` and run `cargo xtask ui-macos --setup`"
            );
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// The runner, built from tools/macos-vm/run-vm.swift with the Command Line
/// Tools' swiftc and signed with the virtualization entitlement. It is built
/// again whenever the source is newer than the build.
fn runner(sh: &Shell, root: &Path) -> Result<PathBuf> {
    let source = root.join("tools/macos-vm/run-vm.swift");
    let built = lume_home()?.join("loveletter-run-vm");
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if built.exists() && modified(&built) >= modified(&source) {
        return Ok(built);
    }
    cmd!(sh, "swiftc -O -o {built} {source}")
        .quiet()
        .run()
        .context("swiftc could not build the VM runner; are the Command Line Tools installed (`xcode-select --install`)?")?;
    let entitlements = lume_home()?.join("loveletter-run-vm.entitlements");
    std::fs::write(
        &entitlements,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.virtualization</key><true/></dict></plist>
"#,
    )?;
    cmd!(
        sh,
        "codesign --force --sign - --entitlements {entitlements} {built}"
    )
    .quiet()
    .run()?;
    Ok(built)
}

/// The address macOS's DHCP server leased to a network card, from
/// /var/db/dhcpd_leases (where each byte is written without its leading zero).
fn leased_ip(mac: &str) -> Option<String> {
    let short = |m: &str| {
        m.split(':')
            .map(|b| b.trim_start_matches('0'))
            .map(|b| if b.is_empty() { "0" } else { b })
            .collect::<Vec<_>>()
            .join(":")
            .to_ascii_lowercase()
    };
    let wanted = short(mac);
    let leases = std::fs::read_to_string("/var/db/dhcpd_leases").ok()?;
    leases.split('}').find_map(|entry| {
        let field = |key: &str| {
            entry
                .lines()
                .find_map(|l| l.trim().strip_prefix(key).map(str::to_owned))
        };
        let hw = field("hw_address=")?;
        let hw = hw.split_once(',').map_or(hw.as_str(), |(_, m)| m);
        (short(hw) == wanted).then(|| field("ip_address="))?
    })
}

/// Stop the VM if lume runs it (setup boots it with lume for Recovery).
fn stop_lume(sh: &Shell) {
    let running = vm_info(sh)
        .ok()
        .flatten()
        .is_some_and(|vm| vm.status == "running");
    if running {
        let _ = cmd!(sh, "lume stop {VM}").quiet().ignore_stderr().run();
    }
}

fn key_path() -> Result<PathBuf> {
    Ok(lume_home()?.join(format!("{VM}_ed25519")))
}

/// SSH into the VM with a key of this Mac's own, made and installed on first
/// use, so the suite's output streams back as it runs.
#[derive(Debug)]
struct Ssh {
    key: PathBuf,
    target: String,
}

impl Ssh {
    fn new(ip: String) -> Result<Self> {
        let key = key_path()?;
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
        let ssh = Ssh {
            key,
            target: format!("{USER}@{ip}"),
        };
        if ssh.read("true").is_err() {
            ssh.install_key()?;
        }
        Ok(ssh)
    }

    /// Put the public key into the VM, logging in once with the password
    /// that lume's unattended setup gives the account (handed to ssh through
    /// SSH_ASKPASS, as ssh takes no password on its command line).
    fn install_key(&self) -> Result<()> {
        let public = std::fs::read_to_string(self.key.with_extension("pub"))
            .context("read the VM's public key")?;
        let install = format!(
            "mkdir -p ~/.ssh && chmod 700 ~/.ssh && (grep -qxF '{k}' ~/.ssh/authorized_keys 2>/dev/null || echo '{k}' >> ~/.ssh/authorized_keys); chmod 600 ~/.ssh/authorized_keys",
            k = public.trim()
        );
        let askpass = lume_home()?.join("loveletter-askpass");
        std::fs::write(&askpass, format!("#!/bin/sh\necho '{PASSWORD}'\n"))?;
        #[cfg(unix)]
        {
            let mut perms = std::fs::metadata(&askpass)?.permissions();
            std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o700);
            std::fs::set_permissions(&askpass, perms)?;
        }
        let out = Command::new("ssh")
            .env("SSH_ASKPASS", &askpass)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("DISPLAY", ":0")
            .stdin(Stdio::null())
            .args([
                "-o",
                "PreferredAuthentications=password,keyboard-interactive",
                "-o",
                "PubkeyAuthentication=no",
                "-o",
                "StrictHostKeyChecking=no",
                "-o",
                "UserKnownHostsFile=/dev/null",
                "-o",
                "LogLevel=ERROR",
                "-o",
                "ConnectTimeout=5",
            ])
            .arg(&self.target)
            .arg(&install)
            .output()
            .context("run ssh")?;
        if !out.status.success() {
            bail!(
                "could not log in to the VM over SSH with the password `{PASSWORD}`: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(())
    }

    fn command(&self, remote: &str) -> Command {
        self.command_with(&[], remote)
    }

    /// `ssh` into the VM with `options` added to the usual ones.
    fn command_with(&self, options: &[&str], remote: &str) -> Command {
        let mut c = Command::new("ssh");
        c.arg("-i")
            .arg(&self.key)
            .args([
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
                "ConnectTimeout=5",
                "-o",
                "ServerAliveInterval=30",
            ])
            .args(options)
            .arg(&self.target)
            .arg(remote);
        c
    }

    /// Run a command in the VM with its output streamed here, while the
    /// VM's loopback `guest_port` reaches this Mac's loopback `host_port`.
    fn run_forwarding(&self, remote: &str, guest_port: u16, host_port: u16) -> Result<()> {
        let forward = format!("127.0.0.1:{guest_port}:127.0.0.1:{host_port}");
        let status = self
            .command_with(&["-o", "ExitOnForwardFailure=yes", "-R", &forward], remote)
            .status()
            .context("run ssh")?;
        if !status.success() {
            bail!("`{remote}` in the VM ended with {status}");
        }
        Ok(())
    }

    /// Run a command in the VM with its output streamed here.
    fn run(&self, remote: &str) -> Result<()> {
        let status = self.command(remote).status().context("run ssh")?;
        if !status.success() {
            bail!("`{remote}` in the VM ended with {status}");
        }
        Ok(())
    }

    /// Whether the VM holds the file at `path`. `test -f` answers 0 or 1;
    /// ssh itself ends with 255 when it cannot talk to the VM (under load the
    /// banner exchange timed out), which is no answer. So the question is
    /// asked again for about a minute before the run gives up.
    fn holds_file(&self, path: &str) -> Result<bool> {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            let status = self
                .command(&format!("test -f {path}"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status()
                .context("run ssh")?;
            match status.code() {
                Some(0) => return Ok(true),
                Some(1) => return Ok(false),
                _ if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_secs(5));
                }
                _ => bail!(
                    "SSH into the VM failed for a minute ({status}), so the run cannot tell whether the VM holds {path}. The Mac may be too busy; run again when the load is lower"
                ),
            }
        }
    }

    /// Run a command in the VM and return what it printed, as bytes.
    fn read_bytes(&self, remote: &str) -> Result<Vec<u8>> {
        let out = self.command(remote).output().context("run ssh")?;
        if !out.status.success() {
            bail!("`{remote}` in the VM ended with {}", out.status);
        }
        Ok(out.stdout)
    }

    /// Run a command in the VM and return what it printed.
    fn read(&self, remote: &str) -> Result<String> {
        let out = self.command(remote).output().context("run ssh")?;
        if !out.status.success() {
            bail!("`{remote}` in the VM ended with {}", out.status);
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// The lock that a run holds while it uses the VM.
/// Asking for it creates nothing.
pub fn run_lock_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home)
        .join(".lume")
        .join(format!("{VM}.run-lock")))
}

fn lume_home() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    let dir = PathBuf::from(home).join(".lume");
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    Ok(dir)
}

/// Free space on the disk that holds lume's VMs, in whole gigabytes.
fn free_gb(sh: &Shell) -> Result<u64> {
    let home = lume_home()?;
    let out = cmd!(sh, "df -k {home}").quiet().read()?;
    let kb: u64 = out
        .lines()
        .nth(1)
        .and_then(|l| l.split_whitespace().nth(3))
        .and_then(|n| n.parse().ok())
        .context("df prints the free space")?;
    Ok(kb / 1024 / 1024)
}
