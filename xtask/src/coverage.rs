//! Coverage across every test layer and every platform, as one report that
//! is committed with the code. The test commands themselves keep it current.
//!
//! Every test command (`cargo xtask test`, `cargo xtask ui-macos`,
//! `cargo xtask linux`) makes an instrumented build in a target directory of
//! its own (`<target>/instrumented`, so that a plain `cargo test` never
//! rebuilds because of it). It keeps what each layer measured as slices (see
//! coverage_slices): one per layer and platform, and one per scenario file
//! for the UI layer. A command replaces only its own slices. It then
//! assembles the report from all the slices that exist:
//! `tests/coverage/index.html` (committed), one page with every source file
//! across every platform and every layer (see coverage_pages), and
//! `merged/totals.json` for the check. A slice taken before the code that it
//! covers changed is marked stale, so a partial refresh never counts as a
//! full one. `check` compares the total with main's total, which CI keeps as
//! the `coverage-baseline` artifact of main's latest run.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use xshell::{Shell, cmd};

use crate::coverage_pages::{self, Group, Pages, escape, layer_name, platform_name};
use crate::coverage_slices::{self, Slice, Stamp};
use crate::lcov::{Counts, Tracefile};
use crate::scenario_records::{self, Place};

#[derive(Debug, Clone, Copy)]
pub struct Layer {
    pub tag: &'static str,
    pub title: &'static str,
}

/// The layers in pyramid order, widest first.
pub const LAYERS: [Layer; 3] = [
    Layer {
        tag: "ui",
        title: "Blackbox UI tests",
    },
    Layer {
        tag: "cli",
        title: "CLI blackbox tests",
    },
    Layer {
        tag: "crate",
        title: "Crate integration and unit tests",
    },
];

/// The name that CI keeps main's totals under, and the artifact that `check`
/// fetches.
const BASELINE_ARTIFACT: &str = "coverage-baseline";

/// What one layer covered on one platform.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerTotals {
    pub tag: String,
    pub title: String,
    /// False when no slice of it exists.
    pub ran: bool,
    /// What this layer covers on its own.
    pub alone: Counts,
    /// Lines this layer covers that no layer above it does.
    pub added_lines: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlatformTotals {
    pub platform: String,
    pub total: Counts,
    pub layers: Vec<LayerTotals>,
}

/// Parts of a layer on a platform that are incomplete in the report: stale
/// (taken before the code that they cover changed) or missing (never run).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceGap {
    pub platform: String,
    pub layer: String,
    pub parts: Vec<String>,
}

/// A UI scenario that failed, and passed when it ran a second time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedAgain {
    pub platform: String,
    pub scenario: String,
    /// The step that failed in the first run, in the run's own words.
    pub step: String,
}

/// `totals.json`: the report's numbers (`scope` is `merged`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    pub scope: String,
    pub total: Counts,
    pub platforms: Vec<PlatformTotals>,
    /// Slices older than the code they cover.
    #[serde(default)]
    pub stale: Vec<SliceGap>,
    /// UI scenarios that a platform has not run, although it ran others.
    #[serde(default)]
    pub missing: Vec<SliceGap>,
    /// UI scenarios that passed but counted no line of the app that they
    /// drove. Their profiles were read against a program other than the one
    /// that wrote them (a later build replaced it), so they measure nothing.
    #[serde(default)]
    pub blind: Vec<SliceGap>,
    /// UI scenarios that failed and then passed when they ran a second
    /// time. The report counts their second run. Each is a fault that comes
    /// and goes, for a person to look at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed_again: Vec<PassedAgain>,
    /// The compiler that counted the lines: the channel that
    /// `rust-toolchain.toml` pinned when the report was assembled. Two
    /// compilers count the lines of one file differently, so totals are
    /// compared only between reports of one compiler. A report from before
    /// this field names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compiler: Option<String>,
}

/// The crate that a platform's UI scenarios drive. A passed scenario must
/// have counted some of its lines.
pub fn app_crate(platform: &str) -> &'static str {
    match platform {
        "macos" => "crates/loveletter-ui-macos/",
        "windows" => "crates/loveletter-ui-windows/",
        _ => "crates/loveletter-ui-gtk/",
    }
}

/// Where every report goes: a folder that git ignores, out of the way of any
/// build.
pub fn report_dir(root: &Path) -> PathBuf {
    root.join("target").join("coverage")
}

/// Where the slices are kept, `<platform>/<layer>/<part>.json`.
pub fn slices_dir(root: &Path) -> PathBuf {
    report_dir(root).join("slices")
}

/// The platforms that the report covers.
pub const PLATFORMS: [&str; 3] = ["macos", "linux", "windows"];

pub fn os_tag() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "other"
    }
}

/// What `run_tests` runs.
#[derive(Debug, Clone, Default)]
pub struct TestRun {
    /// `ui`, `cli`, `crate`.
    pub layers: Vec<String>,
    /// UI scenario files; every one when empty.
    pub scenarios: Vec<String>,
    /// Where the slices go instead of target/coverage/slices (the macOS VM
    /// keeps them separate for the Mac to fetch).
    pub slices_into: Option<PathBuf>,
}

/// `cargo xtask coverage`: run every layer that this machine can run, the
/// macOS UI layer in the VM, and with `all` the Linux container too. Then
/// assemble the report.
/// The platform that this machine measures itself: its own layers, and on a
/// Mac the UI layer in the macOS VM.
fn host_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The platforms that a coverage run measures: those named with
/// `--platform`, only this machine's with `--this-platform`, or all three. A
/// run on a Mac reaches the Linux container and the Windows VM; a run on
/// another machine measures that machine alone.
pub fn platforms_to_measure(
    this_platform: bool,
    named: &[String],
    on_a_mac: bool,
) -> Result<Vec<String>> {
    let host = if on_a_mac { "macos" } else { "linux" };
    let platforms: Vec<String> = if this_platform {
        vec![host.to_owned()]
    } else if named.is_empty() {
        PLATFORMS.iter().map(|p| (*p).to_owned()).collect()
    } else {
        let mut named = named.to_vec();
        named.sort_by_key(|p| PLATFORMS.iter().position(|q| q == p));
        named.dedup();
        named
    };
    if !on_a_mac && platforms.iter().any(|p| p != host) {
        bail!(
            "a Mac runs the other platforms' layers, the Linux ones in its container and the Windows ones in its VM; here, run `cargo xtask coverage --this-platform` for this machine's layers"
        );
    }
    Ok(platforms)
}

pub fn coverage(
    sh: &Shell,
    root: &Path,
    layers: &[String],
    platforms: &[String],
    force: bool,
) -> Result<()> {
    let host = host_platform();
    let measured = |platform: &str| platforms.iter().any(|p| p == platform);
    let chosen = |tag: &str| layers.is_empty() || layers.iter().any(|l| l == tag);
    // A layer whose slices still describe this tree has nothing to measure:
    // its tests ran on this code already. That is what keeps a report
    // refresh to the layers a change touched (item 239). `--force` runs
    // everything.
    let current = |platform: &str, layer: &str| !force && layer_is_current(root, platform, layer);
    let mut said = BTreeSet::new();
    let mut keep = |platform: &str, layer: &str| -> bool {
        if current(platform, layer) {
            if said.insert((platform.to_owned(), layer.to_owned())) {
                eprintln!(
                    "coverage: the {layer} layer on {platform} is current in {}; it is skipped, and --force runs it again",
                    slices_dir(root).display()
                );
            }
            return false;
        }
        true
    };
    let ui_in_vm =
        cfg!(target_os = "macos") && measured("macos") && chosen("ui") && keep("macos", "ui");
    let here: Vec<String> = if measured(host) {
        LAYERS
            .iter()
            .filter(|l| chosen(l.tag) && !(ui_in_vm && l.tag == "ui"))
            .filter(|l| keep(host, l.tag))
            .map(|l| l.tag.to_owned())
            .collect()
    } else {
        Vec::new()
    };
    for platform in PLATFORMS.iter().filter(|p| !measured(p)) {
        eprintln!(
            "coverage: {platform} is left out; its slices stay as they are, and the report marks the stale ones"
        );
    }
    let mut failures = Vec::new();
    // The Linux container has nothing to do with this Mac's build folders, so
    // it runs beside them: a full report used to run both platforms one after
    // the other, and each takes about half the run.
    let linux_layers: Vec<String> = if cfg!(target_os = "macos") && measured("linux") {
        LAYERS
            .iter()
            .filter(|l| chosen(l.tag))
            .filter(|l| keep("linux", l.tag))
            .map(|l| l.tag.to_owned())
            .collect()
    } else {
        Vec::new()
    };
    if !here.is_empty() || ui_in_vm {
        crate::BESIDE_THIS_MACS_LAYERS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if !linux_layers.is_empty() {
        watch_the_load(&report_dir(root).join(LOAD_LOG));
    }
    let linux = (!linux_layers.is_empty()).then(|| {
        std::thread::spawn(move || {
            let sh = Shell::new().map_err(|e| format!("the Linux container: {e}"))?;
            crate::linux_tests(&sh, false, false, &[], &linux_layers, &[], None)
                .map_err(|e| format!("the Linux container: {e:#}"))
        })
    });
    if !here.is_empty() {
        // An error here is kept with the failures and the run goes on: the
        // Linux container is running beside it, and leaving now would leave
        // that container behind with the build volume.
        match run_tests(
            sh,
            root,
            &TestRun {
                layers: here,
                ..TestRun::default()
            },
        ) {
            Ok(failed) => failures.extend(failed),
            Err(e) => failures.push(format!("{e:#}")),
        }
    }
    if ui_in_vm && let Err(e) = crate::macos_vm::ui_macos_vm(sh, root, &[], None, false, &[]) {
        let why = format!("{e:#}");
        say_the_run_goes_on("the macOS VM", &why);
        failures.push(why);
    }
    if let Some(linux) = linux {
        // This Mac's own layers and the VM are done, and the container
        // goes on alone: it may now have the cores that it left to them.
        if !linux.is_finished() {
            crate::give_the_container_the_idle_cores();
        }
        match linux.join() {
            Ok(Ok(())) => {}
            Ok(Err(why)) => {
                say_the_run_goes_on("the Linux container", &why);
                failures.push(why);
            }
            Err(_) => failures.push("the Linux container's run ended in a panic".to_owned()),
        }
    }
    // Windows runs last, in its VM. Beside the container and the macOS VM
    // it would ask for more cores than the Mac has.
    let windows_layers: Vec<String> = if cfg!(target_os = "macos") && measured("windows") {
        LAYERS
            .iter()
            .filter(|l| chosen(l.tag))
            .filter(|l| keep("windows", l.tag))
            .map(|l| l.tag.to_owned())
            .collect()
    } else {
        Vec::new()
    };
    if !windows_layers.is_empty()
        && let Err(e) = crate::windows_vm::ui_windows(
            sh,
            root,
            crate::windows_vm::Task::Gate {
                layers: &windows_layers,
            },
            &[],
        )
    {
        failures.push(format!("the Windows VM: {e:#}"));
    }
    let totals = assemble(root)?;
    println!("{}", summary_markdown(&totals));
    println!("coverage: {}", where_the_report_is(root));
    if !failures.is_empty() {
        bail!(
            "the report is written, but some tests failed: {}",
            failures.join("; ")
        );
    }
    Ok(())
}

/// Say that the run inside a container or a VM has ended badly and that
/// this run goes on. Such a run often closes with a line of its own that
/// starts with `Error:`, in the middle of this run's log, and the same words
/// close a run that has stopped: on 2026-11-23 only a look at the processes
/// told the two apart. The line gives the reason in the run's own words,
/// because there is not always such a line above it: on 2026-11-24 Docker
/// was restarted under the container, and nothing had been printed.
fn say_the_run_goes_on(place: &str, why: &str) {
    eprintln!("{}", the_run_goes_on(place, why));
}

fn the_run_goes_on(place: &str, why: &str) -> String {
    let first = why.lines().next().unwrap_or(why).trim();
    format!(
        "coverage: the run inside {place} ended with: {first}. This run goes on, and its last line lists every failure"
    )
}

/// Run the chosen layers on this machine, instrumented, and keep a slice
/// for each (each UI scenario gets its own), whether its tests passed or not.
/// Returns what failed, in words.
pub fn run_tests(sh: &Shell, root: &Path, run: &TestRun) -> Result<Vec<String>> {
    // Take the stamp before anything is built. A file saved during the build
    // then counts as changed since the stamp, never as covered when it was not.
    let stamp = Stamp::now(root);
    let sources = coverage_slices::snapshot_sources(root)?;
    let tools = LlvmTools::find(sh)?;
    let target = crate::target_dir_in_use()?.join("instrumented");
    let env = instrumented_env(sh, &target)?;
    let profiles = target.join("profiles");
    // Every test binary reports each test's time (see `timings`). The harness
    // allows this on stable when this variable is set. It is set for the
    // whole instrumented build, which only the test commands make, so cargo
    // (which fingerprints the variable) builds it once. A runner that set it
    // for the harness alone would also wrap the CLI, because assert_cmd
    // starts the CLI through the same runner.
    let mut env = env;
    env.insert("RUSTC_BOOTSTRAP".to_owned(), "1".to_owned());
    let into = run.slices_into.clone().unwrap_or_else(|| slices_dir(root));
    let mut failures = Vec::new();
    let mut written = 0;
    let mut reading = 0.0;
    {
        let _env: Vec<_> = env.iter().map(|(k, v)| sh.push_env(k, v)).collect();
        let chosen = |tag: &str| run.layers.iter().any(|l| l == tag);
        for layer in LAYERS.iter().filter(|l| chosen(l.tag)) {
            // A run of every layer takes hours, so each layer says when it
            // begins and how long its last run took, and when it ends.
            let platform = os_tag();
            // The macOS scenarios run one after another, so their own last
            // times add up to the layer's. A run of a few scenarios then
            // does not stand for the whole layer.
            let scenarios = crate::timings::scenario_times(root, platform);
            let last = if layer.tag == "ui" && platform == "macos" && !scenarios.is_empty() {
                Some(scenarios.values().sum::<f64>())
            } else {
                crate::timings::last_wall_seconds(root, platform, layer.tag)
            }
            .map(|s| format!("; its last run took {:.0} min", s / 60.0))
            .unwrap_or_default();
            eprintln!(
                "coverage: the {} layer on {platform} begins{last}",
                layer.tag
            );
            let began = std::time::Instant::now();
            let outcome = run_layer(sh, layer, run, &profiles, &env, &stamp);
            // The line says how the layer came out, so that nobody reads the
            // log's thousands of lines to learn whether a FAILED in it was
            // a scenario that then passed alone (2026-11-22).
            let came_out = match &outcome {
                Ok((_, failed, _)) if failed.is_empty() => "and passed".to_owned(),
                Ok((_, failed, _)) => format!("and {} failed: {}", failed.len(), failed.join("; ")),
                Err(e) => format!("and could not run: {e:#}"),
            };
            eprintln!(
                "coverage: the {} layer on {platform} took {:.0} min {came_out}",
                layer.tag,
                began.elapsed().as_secs_f64() / 60.0
            );
            match outcome {
                Ok((layer_jobs, layer_failures, layer_times)) => {
                    failures.extend(layer_failures);
                    // The layer's time is kept as soon as the layer ends. Kept
                    // after the last layer, it was lost with a run that ended
                    // before that: on 2026-11-25 the container died in the
                    // crate layer, and the next run said "its last run took
                    // 1 min" of a UI layer that had just taken 42.
                    //
                    // A run of a few named scenarios is not the layer: kept as
                    // the layer's time, 32 s of one scenario made the next
                    // whole run say "its last run took 0 min" of a layer of
                    // 42 minutes (2026-11-23). Each scenario's own time is
                    // kept either way.
                    let named_scenarios = layer_times.layer == "ui" && !run.scenarios.is_empty();
                    if let Err(e) =
                        crate::timings::keep_and_report(root, layer_times, !named_scenarios)
                    {
                        eprintln!("timings: not kept: {e:#}");
                    }
                    // Read each layer's profiles before the next layer builds.
                    // The next layer's `cargo test` builds the app and the CLI
                    // again with the workspace's features. A profile read
                    // against a program other than the one that wrote it
                    // counts nothing.
                    let started = std::time::Instant::now();
                    written += export_all(&tools, root, layer_jobs, &stamp, &sources, &into)?;
                    reading += started.elapsed().as_secs_f64();
                }
                Err(e) => failures.push(format!("{}: {e:#}", layer.title)),
            }
        }
    }
    eprintln!(
        "coverage: kept {written} slice{} in {} ({reading:.1} s to read the profiles)",
        if written == 1 { "" } else { "s" },
        into.display(),
    );
    Ok(failures)
}

/// One slice's run, waiting to become a slice.
#[derive(Debug)]
struct Job {
    layer: &'static str,
    part: String,
    profiles: PathBuf,
    objects: Vec<PathBuf>,
    passed: bool,
    /// The step that failed in the first run of a scenario that passed in
    /// its second run.
    failed_first: Option<String>,
}

/// One UI scenario's run: whether it passed, its test times, and the
/// processor and wall time its command took.
#[derive(Debug)]
struct ScenarioRun {
    passed: bool,
    /// Why it failed, when a step said so.
    failed_step: Option<String>,
    /// For the second run of a scenario, when that run passed: the step
    /// that failed in the first run.
    failed_first: Option<String>,
    tests: Vec<crate::timings::TestTime>,
    cpu: Option<f64>,
    wall_seconds: f64,
}

/// The runs of the Linux UI scenarios, in the order in which the scenarios
/// were named, and the time from the first start to the last end.
#[derive(Debug)]
struct LinuxUiRun {
    runs: Vec<(String, PathBuf, ScenarioRun)>,
    wall_seconds: f64,
}

/// How long the UI layer took end to end. Where the scenarios run one after
/// another, their times add up to it. The Linux runner runs six at a time
/// and measures the stage itself (`stage`): the sum of its scenarios was 101
/// minutes for a layer that took 19, and the next run began with "its last
/// run took 101 min" (2026-11-27).
fn ui_layer_wall(stage: Option<f64>, runs: &[(String, PathBuf, ScenarioRun)]) -> f64 {
    stage.unwrap_or_else(|| runs.iter().map(|(_, _, r)| r.wall_seconds).sum())
}

/// What every Linux UI scenario needs and shares with the others: where the
/// workspace sits, the window manager's configuration, the instrumented
/// environment the test binary and its app inherit, where its profiles go,
/// the harness flags and whether the timeout default applies.
struct LinuxUiContext<'a> {
    work_dir: PathBuf,
    openbox_config: PathBuf,
    env: &'a BTreeMap<String, String>,
    profiles: &'a Path,
    harness: &'a [&'a str],
    timeout: bool,
    /// Where each scenario's output goes as it comes, and each result.
    stage: &'a crate::running_scenarios::Stage,
    /// The longest that one scenario may run, in seconds.
    limit: u32,
}

/// Where the first runs of the failed scenarios are kept, and the tree
/// that their records name.
struct Records<'a> {
    report_dir: PathBuf,
    tree: &'a Stamp,
}

/// The variable that sizes the thread pool of every program that a test
/// starts (rayon reads it).
const POOL_SIZE: &str = "RAYON_NUM_THREADS";

/// The pool size that a layer's tests get while a container or a VM runs
/// beside them, or None to leave the pool at one thread per core. The test
/// harness already runs one test per core, and each test starts programs
/// with a pool of their own, so the layer asks for about a hundred threads
/// on ten cores. Measured on 2026-11-12 over the whole CLI suite (849
/// tests, ten cores): a pool of ten took 900 s and held the load average at
/// 76; a pool of two took 935 s at a load of about 35; a pool of one took
/// 983 s. Two threads cost 4% of the time and halve what waits for a core,
/// which is what the container and the VM beside the layer wait behind. A
/// size that the person set stays.
fn pool_beside_other_runs(beside: bool, set_by_the_person: bool) -> Option<&'static str> {
    (beside && !set_by_the_person).then_some("2")
}

/// The file, in the report's folder, that says what kept this Mac busy during
/// a whole coverage run.
const LOAD_LOG: &str = "load.log";

/// How often a whole coverage run writes a line to `LOAD_LOG`.
const LOAD_EVERY: std::time::Duration = std::time::Duration::from_secs(120);

/// How many programs a line of `LOAD_LOG` names.
const BUSIEST: usize = 5;

/// Write the load average and the busiest programs to `log` every two
/// minutes until this run ends. The load average alone names no program: the
/// run of 2026-11-12 held it between 120 and 180 for forty minutes, with the
/// pool of every test program already at two threads, and nothing recorded
/// which programs were waiting for a core. A line that cannot be written is
/// left out; the tests do not wait for this file.
fn watch_the_load(log: &Path) {
    use std::io::Write;
    let said = |program: &str, args: &[&str]| -> Option<String> {
        let output = Command::new(program).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    if let Some(folder) = log.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let Ok(mut file) = std::fs::File::create(log) else {
        return;
    };
    eprintln!(
        "coverage: the load average and the busiest programs go to {} every {} s",
        log.display(),
        LOAD_EVERY.as_secs()
    );
    std::thread::spawn(move || {
        loop {
            let time = said("date", &["+%H:%M"]).unwrap_or_default();
            let load = said("sysctl", &["-n", "vm.loadavg"]).unwrap_or_default();
            let programs = said("ps", &["-Ao", "pcpu=,comm="]).unwrap_or_default();
            let line = format!(
                "{} load {} | {}",
                time.trim(),
                load.trim(),
                busiest_programs(&programs, BUSIEST)
            );
            if writeln!(file, "{line}").is_err() {
                return;
            }
            std::thread::sleep(LOAD_EVERY);
        }
    });
}

/// The `count` programs that use the most processor time, from the lines
/// that `ps -Ao pcpu=,comm=` prints: each with the number of its processes
/// and the sum of their processor share, as `cargo ×3 212%`. Processes of
/// one program are counted together, because the tests start the CLI
/// thousands of times.
fn busiest_programs(ps: &str, count: usize) -> String {
    let mut programs: BTreeMap<&str, (usize, f64)> = BTreeMap::new();
    for line in ps.lines() {
        let Some((share, path)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(share) = share.parse::<f64>() else {
            continue;
        };
        let path = path.trim();
        let name = path.rsplit('/').next().unwrap_or(path);
        let entry = programs.entry(name).or_insert((0, 0.0));
        entry.0 += 1;
        entry.1 += share;
    }
    let mut ranked: Vec<_> = programs.into_iter().collect();
    ranked.sort_by(|a, b| b.1.1.total_cmp(&a.1.1).then(a.0.cmp(b.0)));
    ranked
        .iter()
        .take(count)
        .map(|(name, (processes, share))| format!("{name} ×{processes} {share:.0}%"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// How many scenarios in a row may pass no test before the run stops.
const DEAD_IN_A_ROW: usize = 3;

/// Whether a scenario failed without one passing test. A fault of the app
/// fails some tests of some scenarios; a fault of the machine (no desktop
/// session, no permission to reach the app) fails every test of every one.
fn passed_no_test(passed: bool, tests: &[crate::timings::TestTime]) -> bool {
    !passed && tests.iter().all(|t| t.outcome != "ok")
}

/// What the run says when it stops after `dead`, with `left` scenarios not
/// run: each of them would wait out its timeout to say the same thing.
fn the_machine_is_at_fault(dead: &[&str], left: usize) -> String {
    format!(
        "{} scenarios in a row passed no test ({}), so the run stopped and {left} did not run. \
         When every scenario fails, the fault is usually in the machine and not in a scenario: \
         read the first failure above",
        dead.len(),
        dead.join(", ")
    )
}

/// Build and run one layer. A UI scenario runs on its own, so each writes
/// profiles of its own and refreshes only its own slice later.
fn run_layer(
    sh: &Shell,
    layer: &Layer,
    run: &TestRun,
    profiles: &Path,
    env: &BTreeMap<String, String>,
    stamp: &Stamp,
) -> Result<(Vec<Job>, Vec<String>, crate::timings::LayerTimes)> {
    let mut jobs = Vec::new();
    let mut failures = Vec::new();
    let mut test_times = Vec::new();
    // Set by whichever branch runs. It is summed over the commands, and it is
    // unknown once the wall time of any command is unknown.
    let wall: f64;
    let mut cpu = Some(0.0);
    let fresh = |part: &str| fresh_profiles_dir(profiles, layer.tag, part);
    // One file per binary, merged as processes end (`%8m`): the CLI tests
    // start the CLI thousands of times.
    let profile_file = |dir: &Path| dir.join("%8m.profraw").display().to_string();
    // `cargo test` as the shell would run it (the instrumented build, with
    // profiles going to `dir`). Its output is read line by line for each
    // test's time (see `timings`), which xshell's run cannot do.
    let test_command = |dir: &Path| -> Command {
        let mut command = Command::new("cargo");
        command
            .current_dir(sh.current_dir())
            .envs(env)
            .env("LLVM_PROFILE_FILE", profile_file(dir));
        let beside = crate::BESIDE_THIS_MACS_LAYERS.load(std::sync::atomic::Ordering::Relaxed);
        if let Some(threads) = pool_beside_other_runs(beside, std::env::var_os(POOL_SIZE).is_some())
        {
            command.env(POOL_SIZE, threads);
        }
        command
    };
    match layer.tag {
        "ui" => {
            let app = if cfg!(target_os = "macos") {
                "loveletter-ui-macos"
            } else if cfg!(target_os = "windows") {
                "loveletter-ui-windows"
            } else {
                "loveletter-ui-gtk"
            };
            // The app, the CLI that every scenario checks against, and the
            // reader that the app finds next to itself. On Windows also the
            // test window that the driver's own scenarios drive.
            let mut packages = vec!["build", "-p", app, "-p", "loveletter-cli"];
            packages.extend(["-p", "loveletter-ocr"]);
            if cfg!(target_os = "windows") {
                packages.extend(["-p", "loveletter-ui-driver"]);
            }
            packages.push("--bins");
            // The two builds say how long they took, also when nothing had
            // to be built: they are the part of a run of one scenario that
            // no scenario's time shows (item 538).
            let build_began = std::time::Instant::now();
            let bins = built(sh, &packages)?;
            let bins_took = build_began.elapsed().as_secs_f64();
            let tests = built(
                sh,
                &[
                    "test",
                    "-p",
                    "loveletter-ui-blackbox",
                    "--features",
                    "ui",
                    "--no-run",
                ],
            )?;
            eprintln!(
                "coverage: the build of the app, the CLI and the reader took {bins_took:.0} s, and the build of the scenario programs {:.0} s",
                build_began.elapsed().as_secs_f64() - bins_took
            );
            let scenarios: BTreeMap<String, PathBuf> = tests
                .into_iter()
                .filter(|b| b.kind == "test")
                .map(|b| (b.name, b.executable))
                .collect();
            let names: Vec<String> = if run.scenarios.is_empty() {
                let root = sh.current_dir();
                scenarios
                    .keys()
                    .filter(|name| runs_here(&root, name))
                    .cloned()
                    .collect()
            } else {
                for s in &run.scenarios {
                    if !scenarios.contains_key(s) {
                        bail!(
                            "{}",
                            crate::scenario_names::refusal(
                                &sh.current_dir(),
                                "cargo xtask ui-macos",
                                "launch_and_quit",
                                s
                            )
                        );
                    }
                }
                run.scenarios.clone()
            };
            // The instrumented app is slower: every expectation gets a longer
            // timeout.
            let timeout = std::env::var_os("LOVELETTER_UI_TIMEOUT_SECS").is_none();
            let mut harness = vec!["--test-threads=1"];
            harness.extend(crate::timings::HARNESS_FLAGS);
            if std::env::var_os("LOVELETTER_UI_TIMES").is_some() {
                harness.push("--nocapture");
            }
            // One scenario on its own display, or one after another. Linux
            // runs the scenario binaries in parallel, each on a display of its
            // own inside the shared dbus session. macOS runs them one after
            // another, as it always has.
            let mut stage_wall = None;
            // The scenarios that a run one after another did not reach.
            let mut not_reached: Vec<String> = Vec::new();
            let runs: Vec<(String, PathBuf, ScenarioRun)> = if cfg!(target_os = "linux") {
                let stage = linux_ui_scenarios(
                    sh,
                    env,
                    profiles,
                    &names,
                    &scenarios,
                    (&harness, timeout),
                    stamp,
                )?;
                stage_wall = Some(stage.wall_seconds);
                stage.runs
            } else {
                let scenario_command = |dir: &Path, name: &str| {
                    let mut command = test_command(dir);
                    if timeout {
                        command.env("LOVELETTER_UI_TIMEOUT_SECS", "180");
                    }
                    command
                        .args(["test", "-p", "loveletter-ui-blackbox", "--features", "ui"])
                        .args(["--test", name, "--"])
                        .args(&harness);
                    command
                };
                // Each scenario's output goes to a file as it comes, and the
                // Windows app writes its own log to a file a scenario. A
                // scenario that fails keeps both as its record, and its
                // failure's block ends with what the app itself said.
                let root = sh.current_dir();
                let report = report_dir(&root);
                let stage = crate::running_scenarios::Stage::begin(
                    &crate::running_scenarios::stage_dir(&report, os_tag()),
                    &names,
                )?;
                let read = |path: &Path| {
                    std::fs::read(path)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .unwrap_or_default()
                };
                // A scenario that hangs would hold the VM, and the Mac with
                // it, until someone ended the run by hand: three times in
                // the week to 2026-11-28 a Windows scenario stood still for
                // 9 to 17 minutes (item 550). So each one says once a
                // minute that it still runs, and the limit ends it with
                // what it started, the app among them.
                let limit = crate::running_scenarios::limit_of_this_run();
                if let Some(line) = crate::running_scenarios::other_limit_line(limit) {
                    eprintln!("{line}");
                }
                // One run of one scenario: what the layer keeps of it, what
                // it printed and what its app logged.
                let run_scenario = |dir: &Path,
                                    name: &str,
                                    label: &str|
                 -> Result<(ScenarioRun, String, String)> {
                    let app_log = stage.app_log_path(name);
                    let _ = std::fs::remove_file(&app_log);
                    let mut command = scenario_command(dir, name);
                    if cfg!(windows) {
                        command.env(crate::running_scenarios::APP_LOG_SWITCH, &app_log);
                    }
                    let kept = crate::timings::Kept {
                        output: &stage.output_path(name),
                        errors: &stage.errors_path(name),
                    };
                    let still_running = |elapsed: std::time::Duration, test: Option<&str>| {
                        println!(
                            "{}",
                            crate::running_scenarios::still_running_line(name, elapsed, test)
                        );
                    };
                    let clock = crate::timings::Clock {
                        limit: std::time::Duration::from_secs(u64::from(limit)),
                        every: crate::running_scenarios::STILL_RUNNING_EVERY,
                        still_running: &still_running,
                    };
                    let started = std::time::Instant::now();
                    let ((passed, tests, cpu, failed_step), at_the_limit) =
                        crate::timings::run_cargo_test_into(
                            command,
                            label,
                            Some(&kept),
                            Some(&clock),
                        )?;
                    let wall_seconds = started.elapsed().as_secs_f64();
                    let mut output = format!("{}{}", read(kept.output), read(kept.errors));
                    // The note names the test that hung, and the record and
                    // the account at the end name it as the step.
                    let failed_step = match &at_the_limit {
                        Some(ended) => {
                            let running = ended.running.as_deref();
                            let note = format!(
                                "{}{}",
                                crate::running_scenarios::limit_note(
                                    name,
                                    ended.ran.as_secs(),
                                    limit,
                                    running
                                ),
                                crate::running_scenarios::in_a_vm_advice(
                                    scenarios_command(),
                                    name,
                                    running
                                )
                            );
                            println!("{note}");
                            output.push_str(&format!("{note}\n"));
                            Some(crate::running_scenarios::limit_step(limit, running))
                        }
                        None => failed_step,
                    };
                    let log = read(&app_log);
                    if passed {
                        // A layout that gave up and happened not to
                        // break the test.
                        if let Some(line) = scenario_records::passed_with_xaml_errors(name, &log) {
                            eprintln!("{line}");
                        }
                    } else if let Some(block) = scenario_records::app_log_block(name, &log) {
                        println!("{block}");
                    }
                    let run = ScenarioRun {
                        passed,
                        failed_step,
                        failed_first: None,
                        tests,
                        cpu,
                        wall_seconds,
                    };
                    Ok((run, output, log))
                };
                let mut out = Vec::with_capacity(names.len());
                let mut dead: Vec<&str> = Vec::new();
                let layer_began = std::time::Instant::now();
                let mut first_took: Option<f64> = None;
                let last_times = crate::timings::scenario_times(&sh.current_dir(), os_tag());
                for (at, name) in names.iter().enumerate() {
                    // How far the run is, before each scenario. The first one
                    // also builds the tests, so the time left is judged from
                    // the ones after it.
                    let so_far = layer_began.elapsed().as_secs_f64() / 60.0;
                    if at == 1 {
                        first_took = Some(so_far);
                    }
                    // The time left adds up the last times of the scenarios
                    // still to run. Before any scenario has a time, it is
                    // judged from the ones that ran so far.
                    // Until every scenario has a time, the line says how many
                    // the estimate rests on: three known times out of 150
                    // read as a whole layer of 18 minutes (2026-11-17).
                    let known = names[at..]
                        .iter()
                        .filter(|name| last_times.contains_key(*name))
                        .count();
                    let left = crate::timings::minutes_left(&last_times, &names[at..])
                        .map(|minutes| {
                            let basis = if known < names.len() - at {
                                format!(
                                    " (by the last times of {known} of these {})",
                                    names.len() - at
                                )
                            } else {
                                String::new()
                            };
                            format!(", about {minutes:.0} min left{basis}")
                        })
                        .or_else(|| {
                            first_took.filter(|_| at > 1).map(|first| {
                                let each = (so_far - first) / (at - 1) as f64;
                                format!(", about {:.0} min left", each * (names.len() - at) as f64)
                            })
                        })
                        .unwrap_or_default();
                    eprintln!(
                        "coverage: scenario {} of {}: {name}, {so_far:.0} min so far{left}",
                        at + 1,
                        names.len()
                    );
                    if dead.len() == DEAD_IN_A_ROW {
                        failures.push(the_machine_is_at_fault(&dead, names.len() - out.len()));
                        not_reached.extend(names[at..].iter().cloned());
                        break;
                    }
                    let dir = fresh(name)?;
                    let (scenario, output, log) =
                        run_scenario(&dir, name, &format!("scenario {name}"))?;
                    if passed_no_test(scenario.passed, &scenario.tests) {
                        dead.push(name);
                    } else {
                        dead.clear();
                    }
                    if !scenario.passed {
                        keep_first_run(
                            &report,
                            name,
                            &output,
                            Some(&log),
                            scenario.failed_step.as_deref(),
                            stamp,
                        );
                    }
                    out.push((name.clone(), dir, scenario));
                }
                // A scenario that failed runs once more, as the Linux runner
                // does: one timeout of UI Automation (`script_style`,
                // 0x80131505, 2026-11-23) could not be told from a fault
                // without a run of its own. One that passes the second time
                // is named, so a fault that comes and goes is not hidden.
                if dead.len() < DEAD_IN_A_ROW {
                    for (name, dir, run) in out
                        .iter_mut()
                        .filter(|(_, _, run)| !run.passed && !run.tests.is_empty())
                    {
                        let again = fresh(name)?;
                        // The run on the Mac pictures a scenario's first
                        // run only, and learns from this line that the
                        // second one starts.
                        eprintln!("coverage: scenario {name} runs again alone");
                        let (second, _, _) =
                            run_scenario(&again, name, &format!("scenario {name}, run again"))?;
                        let record = record_after_the_second_run(&report, name, second.passed);
                        eprintln!("{}", run_again_line(name, second.passed, record));
                        *dir = again;
                        *run = second_run(run, second);
                    }
                }
                out
            };
            // The same words on the three platforms, and the same record:
            // each such scenario's slice keeps the step that failed first.
            if let Some(line) = passed_only_when_run_again(
                os_tag(),
                runs.iter()
                    .filter(|(_, _, run)| run.passed && run.failed_first.is_some())
                    .map(|(name, _, _)| name.as_str()),
            ) {
                eprintln!("{line}");
            }
            // Every name that was asked for has its result line, and a
            // name without a result fails the layer by that name.
            let account = crate::running_scenarios::account(
                &names,
                &scenario_results(&runs, &not_reached),
                !run.scenarios.is_empty(),
            );
            for line in &account.lines {
                eprintln!("{line}");
            }
            failures.extend(account.without_a_result.iter().map(|name| {
                format!("UI scenario {name} (no result: the stage ended before the scenario did)")
            }));
            wall = ui_layer_wall(stage_wall, &runs);
            if let Err(e) = crate::timings::keep_scenario_times(
                &sh.current_dir(),
                os_tag(),
                runs.iter()
                    .map(|(name, _, r)| (name.clone(), r.wall_seconds)),
            ) {
                eprintln!("coverage: the scenarios' times were not kept: {e:#}");
            }
            for (name, dir, scenario) in runs {
                cpu = cpu.zip(scenario.cpu).map(|(a, b)| a + b);
                test_times.extend(scenario.tests);
                if !scenario.passed {
                    failures.push(match &scenario.failed_step {
                        Some(step) => format!("UI scenario {name} ({step})"),
                        None => format!("UI scenario {name}"),
                    });
                }
                let mut objects: Vec<PathBuf> = bins.iter().map(|b| b.executable.clone()).collect();
                objects.extend(scenarios.get(&name).cloned());
                jobs.push(Job {
                    layer: layer.tag,
                    part: name,
                    profiles: dir,
                    objects,
                    passed: scenario.passed,
                    failed_first: scenario.failed_first,
                });
            }
        }
        tag => {
            let packages: &[&str] = if tag == "cli" {
                &["-p", "loveletter-cli"]
            } else if cfg!(windows) {
                // The xtask is a tool for the Mac and Linux: on Windows it
                // runs only to prune the VM's build folder. Its tests drive
                // git, sh and kill, which Windows lacks, and failed there by
                // the dozen (2026-11-17), so they run where the xtask runs.
                &[
                    "--workspace",
                    "--exclude",
                    "loveletter-cli",
                    "--exclude",
                    "loveletter-ui-blackbox",
                    "--exclude",
                    "xtask",
                ]
            } else {
                &[
                    "--workspace",
                    "--exclude",
                    "loveletter-cli",
                    "--exclude",
                    "loveletter-ui-blackbox",
                ]
            };
            // Every program a test may start, built where the tests look.
            let bins = built(sh, &["build", "--workspace", "--bins"])?;
            let mut args = vec!["test"];
            args.extend(packages);
            args.push("--no-run");
            let tests = built(sh, &args)?;
            let dir = fresh("all")?;
            let mut command = test_command(&dir);
            command
                .arg("test")
                .args(packages)
                .args(["--no-fail-fast", "--"])
                .args(crate::timings::HARNESS_FLAGS);
            // The CLI layer is a run of the whole CLI suite, so it takes its
            // turn among them, after the build: two such runs at once ask
            // for twice the machine's cores (see `suite`).
            let turn = if tag == "cli" {
                Some(crate::suite::take_turn("coverage")?)
            } else {
                None
            };
            let started = std::time::Instant::now();
            let label = format!("the {} layer on {}", layer.tag, os_tag());
            let (passed, layer_tests, layer_cpu, _) =
                crate::timings::run_cargo_test(command, &label)?;
            wall = started.elapsed().as_secs_f64();
            drop(turn);
            cpu = layer_cpu;
            test_times = layer_tests;
            if !passed {
                failures.push(failed_layer(layer.title, &test_times));
            }
            let mut objects: Vec<PathBuf> = bins.into_iter().map(|b| b.executable).collect();
            objects.extend(tests.into_iter().filter(|t| t.test).map(|t| t.executable));
            jobs.push(Job {
                layer: layer.tag,
                part: "all".to_owned(),
                profiles: dir,
                objects,
                passed,
                failed_first: None,
            });
        }
    }
    let times = crate::timings::LayerTimes {
        layer: layer.tag.to_owned(),
        platform: os_tag().to_owned(),
        wall_seconds: wall,
        cpu_seconds: cpu,
        stamp: stamp.clone(),
        tests: test_times,
    };
    Ok((jobs, failures, times))
}

/// How each scenario of a UI layer ended, for the account at the layer's
/// end. A scenario that `not_reached` names was not run. One that neither
/// ran nor is named there has no result.
fn scenario_results(
    runs: &[(String, PathBuf, ScenarioRun)],
    not_reached: &[String],
) -> BTreeMap<String, crate::running_scenarios::Outcome> {
    use crate::running_scenarios::Outcome;
    let ran = runs.iter().map(|(name, _, run)| {
        let outcome = if run.passed {
            Outcome::Passed
        } else {
            Outcome::Failed(run.failed_step.clone())
        };
        (name.clone(), outcome)
    });
    let not_run = not_reached.iter().map(|name| {
        let why = "the run stopped before its turn, for the fault that it names".to_owned();
        (name.clone(), Outcome::NotRun(why))
    });
    not_run.chain(ran).collect()
}

/// A fresh profile directory for one scenario. Files from an earlier run are
/// removed first, so a scenario's slice comes from its last run alone.
fn fresh_profiles_dir(profiles: &Path, layer: &str, part: &str) -> Result<PathBuf> {
    let dir = profiles.join(format!("{layer}-{part}"));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// When the disk that the profiles are written to has less free space than
/// this, the parallel UI run stops starting new scenarios and fails the rest
/// fast. A run that would fill the disk and die in the middle of a scenario
/// with I/O errors then stops cleanly instead.
const UI_PARALLEL_DISK_TIGHT_BYTES: u64 = 8_000_000_000;

/// The largest number of scenario binaries that run at once. The number of
/// cores is the upper limit. In practice fewer run, because the instrumented
/// app is slow and every app joins the one shared AT-SPI registry. Running
/// one per core would starve each app and race the registry's first
/// activation.
const UI_PARALLEL_MAX: usize = 6;

/// Free bytes on the filesystem `path` sits on, as `df -Pk` reports it.
fn free_bytes_on(path: &Path) -> Option<u64> {
    let out = Command::new("df").arg("-Pk").arg(path).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let header = lines.next()?;
    let available = header
        .split_whitespace()
        .position(|w| w.eq_ignore_ascii_case("available"))?;
    let free_kib: u64 = lines
        .next()?
        .split_whitespace()
        .nth(available)?
        .parse()
        .ok()?;
    Some(free_kib * 1024)
}

/// How long `timeout` waits after it asked a scenario to end before it ends
/// the scenario by force, in seconds.
const KILL_AFTER_SECS: u32 = 30;

/// How long after that this run waits before it ends the scenario's whole
/// process group itself, in seconds. It is the last resort: a wrapper that
/// never returned would otherwise say "still running" for good.
const LAST_RESORT_SECS: u32 = 60;

/// The command that runs this platform's UI scenarios, for the note of a
/// scenario that the limit ended.
fn scenarios_command() -> &'static str {
    if cfg!(windows) {
        "cargo xtask ui-windows"
    } else if cfg!(target_os = "macos") {
        "cargo xtask ui-macos"
    } else {
        "cargo xtask linux"
    }
}

/// One scenario's result slot, in the order in which the scenarios were named.
/// What stands for the step of a first run that failed without naming one.
const NO_STEP_NAMED: &str = "the run named no step";

/// The second run of a scenario whose first run failed, as the layer keeps
/// it. When the second run passed, it carries the step that failed first:
/// the scenario counts as passed, and the fault that came and went is not
/// lost with the first run's output.
fn second_run(first: &ScenarioRun, again: ScenarioRun) -> ScenarioRun {
    let failed_first = again.passed.then(|| {
        first
            .failed_step
            .clone()
            .unwrap_or_else(|| NO_STEP_NAMED.to_owned())
    });
    ScenarioRun {
        failed_first,
        ..again
    }
}

/// What the run says after the second run of a scenario, in the same words
/// on every platform.
fn run_again_line(name: &str, passed: bool, record: Option<Place>) -> String {
    let kept = record
        .map(|place| {
            format!(
                "; its first run is kept in {}",
                scenario_records::named(place, os_tag(), name)
            )
        })
        .unwrap_or_default();
    format!(
        "coverage: {name} failed, and run again it {}{kept}",
        if passed {
            "passed: a fault that comes and goes, to look at"
        } else {
            "failed again"
        }
    )
}

/// When a first run that failed was taken, and from which tree: now, and
/// the tree of the run's own stamp.
fn taken_now(tree: &Stamp) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(tree.taken_at, |since| since.as_secs());
    crate::timings::describe(&Stamp {
        taken_at: now,
        commit: tree.commit.clone(),
        dirty: tree.dirty,
    })
}

/// Keep the first run of a scenario that failed (see `scenario_records`),
/// and say where it is kept. A record that cannot be written is said too:
/// the run goes on, since the scenario's result does not depend on it.
fn keep_first_run(
    report_dir: &Path,
    scenario: &str,
    output: &str,
    app_log: Option<&str>,
    step: Option<&str>,
    tree: &Stamp,
) {
    let kept = scenario_records::keep(
        report_dir,
        &scenario_records::FirstRun {
            platform: os_tag(),
            scenario,
            output,
            app_log,
            step,
            taken: &taken_now(tree),
        },
    );
    match kept {
        Ok(_) => eprintln!("{}", scenario_records::kept_line(os_tag(), scenario)),
        Err(e) => eprintln!(
            "{}",
            scenario_records::not_kept_line(scenario, &format!("{e:#}"))
        ),
    }
}

/// Write into the record of `scenario` how its second run ended, and move
/// the record of one that passed to the faults that came and went. Returns
/// where the record stands, or None when there is none.
fn record_after_the_second_run(report_dir: &Path, scenario: &str, passed: bool) -> Option<Place> {
    match scenario_records::after_the_second_run(report_dir, os_tag(), scenario, passed) {
        Ok(place) => place,
        Err(e) => {
            eprintln!(
                "{}",
                scenario_records::not_kept_line(scenario, &format!("{e:#}"))
            );
            None
        }
    }
}

/// The line that names every scenario that needed its second run, each with
/// the folder that keeps its first run, or none when every scenario passed
/// or failed at once.
fn passed_only_when_run_again<'a>(
    platform: &str,
    names: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let names: Vec<String> = names
        .map(|name| scenario_records::with_its_record(Place::CameAndWent, platform, name))
        .collect();
    (!names.is_empty())
        .then(|| format!("coverage: passed only when run again: {}", names.join(", ")))
}

/// The scenarios of the report that needed a second run, in words: for the
/// terminal at the end of a run, and for `report.md`.
fn passed_again_in_words(again: &[PassedAgain]) -> String {
    let each: Vec<String> = again
        .iter()
        .map(|a| {
            format!(
                "{} `{}` ({}; where the run was made, its first run is kept in `{}`)",
                platform_name(&a.platform),
                a.scenario,
                a.step,
                scenario_records::named(Place::CameAndWent, &a.platform, &a.scenario)
            )
        })
        .collect();
    format!(
        "Passed only when run again: {}. Each is a fault that comes and goes, to look at.",
        each.join("; ")
    )
}

type ScenarioSlot = Mutex<Option<(String, PathBuf, ScenarioRun)>>;

/// Run one UI scenario binary on its own Xvfb display, under the shared
/// session bus the whole run sits in. Its own display gives the app its own
/// window manager, pointer and keyboard focus. The driver finds the app that
/// it launched by its process id, so neighbours on the bus and on other
/// displays never mix.
fn run_one_linux_scenario(
    context: &LinuxUiContext<'_>,
    name: &str,
    binary: &Path,
    display: u32,
    again_alone: bool,
) -> Result<(PathBuf, ScenarioRun, String)> {
    use crate::running_scenarios::{
        STILL_RUNNING_EVERY, starts_line, still_running_line, test_running,
    };
    let dir = fresh_profiles_dir(context.profiles, "ui", name)?;
    let printed_so_far = context.stage.output_path(name);
    let errors = context.stage.errors_path(name);
    // The scenario's output is printed as one block when it ends. Until
    // then this line is all that names it, so it comes first.
    println!("{}", starts_line(name, display, again_alone));
    // `xvfb-run -n` takes the display number as given, so it does not race
    // the scenarios beside it for the next free number. `$0` is the openbox
    // configuration, and `"$@"` is the binary and its harness flags. The
    // binary's stderr goes to a file of its own and is printed after the
    // binary's own lines. xvfb-run merges stderr into stdout, and the app's
    // stderr would otherwise break the harness's `test … ok <time>` line in
    // two; the timings reader parses that line. Both files are written as
    // the output comes, so a run that is stopped still finds it there. Each
    // scenario also gets its own XDG_CACHE_HOME, so the window managers
    // beside it never share a cache.
    let mut command = Command::new("xvfb-run");
    command
        .arg("-n")
        .arg(display.to_string())
        .arg("bash")
        .arg("-c")
        .arg(
            "d=$(mktemp -d); export XDG_CACHE_HOME=\"$d\"; \
             openbox --config-file \"$0\" & sleep 1; \"$@\" 2>\"$SCENARIO_ERRORS\"; \
             s=$?; rm -rf \"$d\"; exit $s",
        )
        .arg(&context.openbox_config)
        // A scenario that stops answering is ended, so the run goes on to
        // the next one and reports it, instead of waiting for good.
        .arg("timeout")
        .arg(format!("--kill-after={KILL_AFTER_SECS}"))
        .arg(context.limit.to_string())
        .arg(binary)
        .args(context.harness);
    command
        .current_dir(&context.work_dir)
        .envs(context.env.iter())
        .env("SCENARIO_ERRORS", &errors)
        .env("LLVM_PROFILE_FILE", dir.join("%8m.profraw"))
        .env("GDK_BACKEND", "x11")
        .env("GTK_A11Y", "atspi");
    if context.timeout {
        command.env("LOVELETTER_UI_TIMEOUT_SECS", "180");
    }
    let started = std::time::Instant::now();
    let last_resort = std::time::Duration::from_secs(u64::from(
        context.limit + KILL_AFTER_SECS + LAST_RESORT_SECS,
    ));
    let read = |path: &Path| {
        std::fs::read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
    };
    let run = crate::timings::run_command_into(
        command,
        &printed_so_far,
        STILL_RUNNING_EVERY,
        last_resort,
        |elapsed| {
            let test = test_running(&read(&printed_so_far));
            println!("{}", still_running_line(name, elapsed, test.as_deref()));
        },
    )?;
    let running = test_running(&run.printed);
    let output = format!("{}{}", run.printed, read(&errors));
    // A scenario that printed no test result ran no test, whatever its exit
    // status: ten scenarios once exited cleanly with nothing but "X
    // connection broken" on their output, and the run counted them as passed.
    let passed = run.exited_well && output.contains("test result: ok");
    let wall_seconds = started.elapsed().as_secs_f64();
    let note = ended_by_the_limit(
        name,
        passed,
        wall_seconds,
        &run.tests,
        context.limit,
        running.as_deref(),
    );
    // The record and the account at the end name the limit as the step.
    let limit_step = note
        .as_ref()
        .map(|_| crate::running_scenarios::limit_step(context.limit, running.as_deref()));
    let output = match note {
        Some(note) => format!("{output}{note}\n"),
        None => output,
    };
    let output = if run.ended_from_outside {
        format!(
            "{output}ui: `timeout` did not end the scenario {name}, so the run ended its processes itself after {wall_seconds:.0} s.\n"
        )
    } else {
        output
    };
    Ok((
        dir,
        ScenarioRun {
            passed,
            failed_step: if passed {
                None
            } else {
                limit_step.or_else(|| crate::timings::failed_step(&output))
            },
            failed_first: None,
            tests: run.tests,
            cpu: run.cpu,
            wall_seconds,
        },
        output,
    ))
}

/// How the closing line names a layer that failed: its title, and the
/// tests that failed in it, a few by name. On 2026-11-23 the line said
/// "Crate integration and unit tests" on three platforms, and the one test
/// behind it had to be found in a log of ten thousand lines.
fn failed_layer(title: &str, tests: &[crate::timings::TestTime]) -> String {
    const NAMED: usize = 3;
    let failed: Vec<&str> = tests
        .iter()
        .filter(|t| t.outcome == "FAILED")
        .map(|t| t.name.as_str())
        .collect();
    match failed.len() {
        0 => title.to_owned(),
        n if n <= NAMED => format!("{title} ({})", failed.join(", ")),
        n => format!(
            "{title} ({} and {} more)",
            failed[..NAMED].join(", "),
            n - NAMED
        ),
    }
}

/// What the run says after a scenario that the limit ended: `timeout`
/// prints nothing, so the output would stop in the middle of a test with no
/// reason. None for a scenario that passed or that failed before the limit.
fn ended_by_the_limit(
    name: &str,
    passed: bool,
    wall_seconds: f64,
    tests: &[crate::timings::TestTime],
    limit: u32,
    running: Option<&str>,
) -> Option<String> {
    (!passed && wall_seconds >= f64::from(limit)).then(|| {
        // The tests that reported before the end, and how long they took.
        // When they alone fill most of the limit, the file is too long for
        // a run as loaded as this one: `join_letters` was ended twice with
        // six tests done in 897 s and 973 s beside four other files, and
        // takes 357 s alone. A run alone passes then, and the next whole
        // run ends the file again, so the lasting step is to split it.
        let done: Vec<&crate::timings::TestTime> =
            tests.iter().filter(|t| t.outcome == "ok").collect();
        let took: f64 = done.iter().map(|t| t.seconds).sum();
        let advice = if took >= TOO_LONG_SHARE * f64::from(limit) {
            format!(
                "The file is too long for a run this loaded, and the next whole run will end it again: move some of its tests into a file of their own (files run side by side). To see it pass once, run it alone: cargo xtask linux {name}"
            )
        } else {
            format!("On a busy machine, run the scenario again alone: cargo xtask linux {name}")
        };
        format!(
            "{} Its {} tests that finished took {took:.0} s. {advice}",
            crate::running_scenarios::limit_note(name, wall_seconds.round() as u64, limit, running),
            done.len()
        )
    })
}

/// The share of the limit that a file's finished tests may fill before the
/// message says that the file itself is too long.
const TOO_LONG_SHARE: f64 = 0.7;

/// Record a scenario's run in its slot. A poisoned lock (which nothing here
/// causes) leaves the slot empty, and the run is reported as incomplete at
/// the end.
fn set_slot(slots: &[ScenarioSlot], index: usize, name: String, dir: PathBuf, run: ScenarioRun) {
    if let Some(slot) = slots.get(index)
        && let Ok(mut slot) = slot.lock()
    {
        *slot = Some((name, dir, run));
    }
}

/// A scenario that was not run, because the run stopped (the disk ran low,
/// or a neighbour could not start). Its own empty profile directory still
/// exists, so the coverage export sees a scenario that wrote nothing rather
/// than one whose directory is missing.
fn skipped_run(profiles: &Path, name: &str) -> (PathBuf, ScenarioRun) {
    let dir = fresh_profiles_dir(profiles, "ui", name).unwrap_or_default();
    (
        dir,
        ScenarioRun {
            passed: false,
            failed_step: None,
            failed_first: None,
            tests: Vec::new(),
            cpu: None,
            wall_seconds: 0.0,
        },
    )
}

/// Record why the run stopped; only the first reason is kept.
fn say_stopped(stopped: &std::sync::atomic::AtomicBool, reason: &Mutex<String>, why: String) {
    if !stopped.swap(true, std::sync::atomic::Ordering::Relaxed)
        && let Ok(mut reason) = reason.lock()
    {
        *reason = why;
    }
}

/// The Linux UI scenario binaries, several at a time, each on a display of
/// its own. The gate wraps the whole run in one `dbus-run-session`, so every
/// app shares the session bus and the AT-SPI registry; each scenario brings
/// its own Xvfb display and window manager under that bus, so the windows,
/// pointer and keyboard it sees are its own. The test binaries are built
/// once (`cargo test --no-run`, above) and then run directly, not through
/// `cargo test` again. `harness` holds the harness flags and whether the
/// timeout default applies; `tree` is the tree that the records of failed
/// scenarios name. Returns the runs in the order in which the scenarios
/// were named, and the stage's wall time from the first start to the last end.
fn linux_ui_scenarios(
    sh: &Shell,
    env: &BTreeMap<String, String>,
    profiles: &Path,
    names: &[String],
    scenarios: &BTreeMap<String, PathBuf>,
    (harness, timeout): (&[&str], bool),
    tree: &Stamp,
) -> Result<LinuxUiRun> {
    use crate::running_scenarios::{Outcome, Stage, stage_dir};
    let slots: Vec<ScenarioSlot> = (0..names.len()).map(|_| Mutex::new(None)).collect();
    let work_dir = sh.current_dir().to_path_buf();
    // The run on the Mac shares the report's folder with the container, so
    // it reads there what a stopped run left (see `running_scenarios`).
    let stage = Stage::begin(&stage_dir(&report_dir(&work_dir), os_tag()), names)?;
    // The second run of a scenario writes over the first one's files in the
    // stage, so a first run that failed is copied out as soon as it ends.
    let records = Records {
        report_dir: report_dir(&work_dir),
        tree,
    };
    let limit = crate::running_scenarios::limit_of_this_run();
    if let Some(line) = crate::running_scenarios::other_limit_line(limit) {
        eprintln!("{line}");
    }
    let context = LinuxUiContext {
        work_dir: work_dir.clone(),
        openbox_config: work_dir.join("tools/linux/openbox-rc.xml"),
        env,
        profiles,
        harness,
        timeout,
        stage: &stage,
        limit,
    };
    // A scenario that is not run, and why: its result line says so.
    let not_run = |index: usize, name: String, why: String| {
        stage.keep_result(&name, &Outcome::NotRun(why));
        let (dir, run) = skipped_run(profiles, &name);
        set_slot(&slots, index, name, dir, run);
    };
    // One app per display, so as many displays run together as the machine
    // has cores. There are never more than that, never more than there are
    // scenarios, and never more than the instrumented app and the shared
    // registry can handle.
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, names.len().max(1))
        .min(UI_PARALLEL_MAX);
    // The display number that each scenario takes. This code hands out the
    // numbers rather than leaving it to `xvfb-run -a`, which would race its
    // neighbours for the next free number (two could take the same one).
    let next_display = std::sync::atomic::AtomicU32::new(100);
    let next = std::sync::atomic::AtomicUsize::new(0);
    // Each worker's place in the first wave, so that the apps launch one
    // after another. Otherwise every first app would race the shared session
    // bus at once as it activates the AT-SPI registry.
    let first_wave = std::sync::atomic::AtomicUsize::new(0);
    // Set once a scenario cannot start (the disk is nearly full, or its
    // command could not run): the scenarios still queued then fail fast
    // instead of grinding on toward a full disk.
    let stopped = std::sync::atomic::AtomicBool::new(false);
    let stop_reason = Mutex::new(String::new());
    let stage_started = std::time::Instant::now();

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let place = first_wave.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if place < workers {
                    std::thread::sleep(std::time::Duration::from_millis(place as u64 * 400));
                }
                for index in std::iter::from_fn(|| {
                    let taken = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    (taken < names.len()).then_some(taken)
                }) {
                    let name = names[index].clone();
                    if stopped.load(std::sync::atomic::Ordering::Relaxed) {
                        let why = "the run had stopped before its turn".to_owned();
                        not_run(index, name, why);
                        continue;
                    }
                    let Some(binary) = scenarios.get(&name).cloned() else {
                        let why = format!("no binary was built for scenario {name}");
                        say_stopped(&stopped, &stop_reason, why.clone());
                        not_run(index, name, why);
                        continue;
                    };
                    if free_bytes_on(profiles)
                        .is_some_and(|free| free < UI_PARALLEL_DISK_TIGHT_BYTES)
                    {
                        let why = format!(
                            "less than {:.0} GB free on the disk holding {}",
                            UI_PARALLEL_DISK_TIGHT_BYTES as f64 / 1e9,
                            profiles.display()
                        );
                        say_stopped(&stopped, &stop_reason, why.clone());
                        not_run(index, name, why);
                        continue;
                    }
                    let display = next_display.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let outcome = run_one_linux_scenario(&context, &name, &binary, display, false);
                    match outcome {
                        Ok((dir, run, output)) => {
                            // Write the whole block at once, so that a
                            // scenario's output never interleaves with its
                            // neighbours' output.
                            let block = format!(
                                "=== ui scenario {name} (display :{display}) ===\n{output}"
                            );
                            let mut stdout = std::io::stdout().lock();
                            let _ = std::io::Write::write_all(&mut stdout, block.as_bytes());
                            drop(stdout);
                            // One that failed runs again below, and has
                            // its result after that. Its first run is kept
                            // now, whatever stops the stage later.
                            if run.passed {
                                stage.keep_result(&name, &Outcome::Passed);
                            } else {
                                keep_first_run(
                                    &records.report_dir,
                                    &name,
                                    &output,
                                    None,
                                    run.failed_step.as_deref(),
                                    records.tree,
                                );
                            }
                            set_slot(&slots, index, name, dir, run);
                        }
                        Err(e) => {
                            let why = format!("scenario {name} did not run: {e:#}");
                            say_stopped(&stopped, &stop_reason, why.clone());
                            not_run(index, name, why);
                        }
                    }
                }
            });
        }
    });

    let mut runs: Vec<(String, PathBuf, ScenarioRun)> = slots
        .into_iter()
        .filter_map(|slot| slot.into_inner().ok().flatten())
        .collect();
    // What a scenario's result line says once no second run will change it.
    let ended = |run: &ScenarioRun| match run.passed {
        true => Outcome::Passed,
        false => Outcome::Failed(run.failed_step.clone()),
    };
    if let Ok(reason) = stop_reason.into_inner()
        && !reason.is_empty()
    {
        // No scenario runs again, so each one that failed has its result.
        let known = stage.results();
        for (name, _, run) in runs.iter().filter(|(name, _, _)| !known.contains_key(name)) {
            stage.keep_result(name, &ended(run));
        }
        for line in crate::running_scenarios::account(names, &stage.results(), true).lines {
            eprintln!("{line}");
        }
        bail!("linux UI scenarios stopped: {reason}");
    }
    // A scenario that failed while others ran beside it gets a second run on
    // its own. Six at a time kept a container of 9 cores at a load of 27, and
    // scenarios whose waits ran out for lack of a core failed (2026-11-16:
    // main_window_layout and navigate, each saying that the machine was busy).
    // One that fails again is a fault. One that passes alone may be the
    // load's or a race in the app or the driver: the run cannot tell, so it
    // names the scenario and keeps the step that failed (item 507: `navigate`
    // failed at one step in two whole runs, passed alone, and nobody looked).
    for (name, dir, run) in runs.iter_mut().filter(|(_, _, run)| !run.passed) {
        let Some(binary) = scenarios.get(name.as_str()) else {
            continue;
        };
        let display = next_display.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match run_one_linux_scenario(&context, name, binary, display, true) {
            Ok((again_dir, again, output)) => {
                println!(
                    "=== ui scenario {name}, run again alone (display :{display}) ===\n{output}"
                );
                let record = record_after_the_second_run(&records.report_dir, name, again.passed);
                eprintln!("{}", run_again_line(name, again.passed, record));
                *dir = again_dir;
                *run = second_run(run, again);
            }
            Err(e) => eprintln!("ui: {name} could not run again alone: {e:#}"),
        }
        stage.keep_result(name, &ended(run));
    }
    let stage_wall_seconds = stage_started.elapsed().as_secs_f64();
    let summed: f64 = runs.iter().map(|(_, _, r)| r.wall_seconds).sum();
    eprintln!(
        "ui: {} scenario binaries, {} at a time, in {:.0} s of wall; the scenario times sum to {:.0} s",
        runs.len(),
        workers,
        stage_wall_seconds,
        summed
    );
    Ok(LinuxUiRun {
        runs,
        wall_seconds: stage_wall_seconds,
    })
}

/// An executable that cargo built (or found already built).
#[derive(Debug, Clone, PartialEq)]
struct Built {
    name: String,
    /// The target's first kind: `bin`, `test`, `lib`…
    kind: String,
    /// Built for `cargo test`.
    test: bool,
    executable: PathBuf,
}

fn built(sh: &Shell, args: &[&str]) -> Result<Vec<Built>> {
    let build = || {
        cmd!(
            sh,
            "cargo {args...} --message-format=json-render-diagnostics"
        )
        .read()
        .with_context(|| format!("`cargo {}` did not build", args.join(" ")))
    };
    match build() {
        Ok(out) => Ok(parse_built(&out)),
        Err(first) => {
            // A build script cut short (a run stopped during a write, a prune
            // racing a build) stays on disk as a file that the system cannot
            // run. Cargo never rebuilds it, so every later build fails the
            // same way. Remove those scripts and build once more.
            let removed = remove_unrunnable_build_scripts(sh);
            if removed == 0 {
                return Err(first);
            }
            eprintln!(
                "build: took out {removed} build script(s) left unrunnable by an earlier run; building again"
            );
            Ok(parse_built(&build()?))
        }
    }
}

/// Remove the build-script folders whose script is not an executable at all
/// (empty, or not Mach-O or ELF), so cargo builds them again. Returns how
/// many it removed.
fn remove_unrunnable_build_scripts(sh: &Shell) -> usize {
    let target = sh
        .var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| sh.current_dir().join("target"));
    let runnable = |path: &Path| {
        let mut magic = [0u8; 4];
        std::fs::File::open(path)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
            .is_ok_and(|()| {
                matches!(
                    magic,
                    [0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe] | [0x7f, b'E', b'L', b'F']
                )
            })
    };
    let mut removed = 0;
    for profile in ["debug", "release"] {
        let Ok(dirs) = std::fs::read_dir(target.join(profile).join("build")) else {
            continue;
        };
        for dir in dirs.flatten().map(|d| d.path()) {
            let Ok(files) = std::fs::read_dir(&dir) else {
                continue;
            };
            let broken = files.flatten().map(|f| f.path()).any(|f| {
                f.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("build-script-") && !n.contains('.'))
                    && !runnable(&f)
            });
            if broken && std::fs::remove_dir_all(&dir).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// The executables in cargo's JSON messages.
fn parse_built(messages: &str) -> Vec<Built> {
    let mut out = Vec::new();
    for line in messages.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v["reason"] != "compiler-artifact" {
            continue;
        }
        let Some(exe) = v["executable"].as_str() else {
            continue;
        };
        out.push(Built {
            name: v["target"]["name"].as_str().unwrap_or_default().to_owned(),
            kind: v["target"]["kind"][0]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            test: v["profile"]["test"].as_bool().unwrap_or(false),
            executable: PathBuf::from(exe),
        });
    }
    out
}

/// llvm-profdata and llvm-cov from the toolchain's llvm-tools component.
#[derive(Debug)]
struct LlvmTools {
    profdata: PathBuf,
    cov: PathBuf,
}

impl LlvmTools {
    fn find(sh: &Shell) -> Result<Self> {
        let sysroot = cmd!(sh, "rustc --print sysroot").quiet().read()?;
        let version = cmd!(sh, "rustc -vV").quiet().read()?;
        let host = version
            .lines()
            .find_map(|l| l.strip_prefix("host: "))
            .context("rustc -vV names the host")?;
        let bin = Path::new(sysroot.trim())
            .join("lib/rustlib")
            .join(host.trim())
            .join("bin");
        let tools = LlvmTools {
            profdata: bin.join(format!("llvm-profdata{}", std::env::consts::EXE_SUFFIX)),
            cov: bin.join(format!("llvm-cov{}", std::env::consts::EXE_SUFFIX)),
        };
        if !tools.cov.exists() || !tools.profdata.exists() {
            bail!(
                "the coverage tools are not installed for this toolchain. Install them with `rustup component add llvm-tools-preview` and run again"
            );
        }
        Ok(tools)
    }
}

/// The environment that builds the workspace's own crates instrumented
/// (dependencies stay uninstrumented, as with cargo-llvm-cov) into `target`.
fn instrumented_env(sh: &Shell, target: &Path) -> Result<BTreeMap<String, String>> {
    let _t = sh.push_env("CARGO_TARGET_DIR", target);
    let out = cmd!(sh, "cargo llvm-cov show-env --sh")
        .quiet()
        .ignore_stderr()
        .read()
        .context(
            "cargo-llvm-cov is not installed; install it with `cargo install cargo-llvm-cov --locked`",
        )?;
    let mut env = BTreeMap::new();
    for line in out.lines() {
        let Some(rest) = line.strip_prefix("export ") else {
            continue;
        };
        let Some((k, v)) = rest.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('\'').trim_matches('"').to_owned();
        env.insert(k.to_owned(), v);
    }
    if !env.contains_key("RUSTC_WRAPPER") {
        bail!(
            "cargo llvm-cov show-env did not say how to build instrumented; update it with `cargo install cargo-llvm-cov --locked`"
        );
    }
    // Each slice names its own profile files.
    env.remove("LLVM_PROFILE_FILE");
    env.insert("CARGO_TARGET_DIR".to_owned(), target.display().to_string());
    // The instrumentation keeps a mapping of its own, so the build needs no
    // debug information. With it, the build took 41 GB of the Windows VM's
    // 79 GB disk; without it, the crate layer counted the same 133,594 code
    // lines in every file and ran the same lines but for three tests that
    // vary run to run (2026-11-22, item 394).
    env.insert("CARGO_PROFILE_DEV_DEBUG".to_owned(), "0".to_owned());
    Ok(env)
}

/// Whether a measured file belongs in this platform's slices: a workspace
/// source, not tooling, and not the other platform's shell, which compiles
/// here but can only be driven through its own accessibility API.
pub fn keep_file(platform: &str, path: &str) -> bool {
    // A path that is still whole lies outside the workspace: a dependency's
    // source or the standard library. Windows writes such a path with a
    // drive letter (`C:\Users\…`) or as a share (`\\server\…`).
    let outside =
        path.starts_with('/') || path.starts_with('\\') || path.as_bytes().get(1) == Some(&b':');
    if outside || path.starts_with("target") || path.starts_with("xtask/") {
        return false;
    }
    if GENERATED.contains(&path) {
        return false;
    }
    // Each platform counts its own app and its own half of the driver.
    const SHELLS: [(&str, [&str; 2]); 3] = [
        (
            "macos",
            [
                "crates/loveletter-ui-macos/",
                "crates/loveletter-ui-driver/src/macos.rs",
            ],
        ),
        (
            "linux",
            [
                "crates/loveletter-ui-gtk/",
                "crates/loveletter-ui-driver/src/linux.rs",
            ],
        ),
        (
            "windows",
            [
                "crates/loveletter-ui-windows/",
                "crates/loveletter-ui-driver/src/windows.rs",
            ],
        ),
    ];
    !SHELLS
        .iter()
        .filter(|(shell, _)| *shell != platform)
        .any(|(_, paths)| paths.iter().any(|p| path.starts_with(p)))
}

/// Files that a program writes and nobody edits. The report measures what
/// the tests cover of the code that people write, so these stay out, as the
/// tests themselves do. The Windows app's bindings are made from the
/// Windows App SDK's metadata by `cargo xtask winappsdk`: 22,429 lines, of
/// which the app calls a small part, and no test could call the rest.
const GENERATED: [&str; 1] = ["crates/loveletter-ui-windows/src/bindings.rs"];

/// Turn each job's profiles into a slice, several at once, and write them.
fn export_all(
    tools: &LlvmTools,
    root: &Path,
    jobs: Vec<Job>,
    stamp: &Stamp,
    sources: &BTreeMap<String, String>,
    into: &Path,
) -> Result<usize> {
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let queue = Mutex::new(jobs);
    let written = Mutex::new(0usize);
    let errors = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(job) = queue.lock().ok().and_then(|mut q| q.pop()) {
                    match export(tools, root, &job, stamp, sources) {
                        Ok(Some(slice)) => match slice.write(into) {
                            Ok(_) => {
                                if let Ok(mut n) = written.lock() {
                                    *n += 1;
                                }
                            }
                            Err(e) => {
                                if let Ok(mut errs) = errors.lock() {
                                    errs.push(format!("{} {}: {e:#}", job.layer, job.part));
                                }
                            }
                        },
                        Ok(None) => eprintln!(
                            "coverage: {} {} wrote no profiles (did its build fail?), so its earlier slice, if any, stays",
                            job.layer, job.part
                        ),
                        Err(e) => {
                            if let Ok(mut errs) = errors.lock() {
                                errs.push(format!("{} {}: {e:#}", job.layer, job.part));
                            }
                        }
                    }
                }
            });
        }
    });
    let errors = errors.into_inner().unwrap_or_default();
    if !errors.is_empty() {
        bail!("coverage could not be read for {}", errors.join("; "));
    }
    Ok(written.into_inner().unwrap_or_default())
}

/// One job's profiles, merged and read out as a slice; `None` when the run
/// wrote no profiles.
fn export(
    tools: &LlvmTools,
    root: &Path,
    job: &Job,
    stamp: &Stamp,
    sources: &BTreeMap<String, String>,
) -> Result<Option<Slice>> {
    let raws: Vec<PathBuf> = std::fs::read_dir(&job.profiles)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "profraw"))
        .collect();
    if raws.is_empty() {
        return Ok(None);
    }
    let list = job.profiles.join("profiles.txt");
    std::fs::write(
        &list,
        raws.iter()
            .map(|p| p.display().to_string() + "\n")
            .collect::<String>(),
    )?;
    let profdata = job.profiles.join("merged.profdata");
    let merged = Command::new(&tools.profdata)
        .args(["merge", "-sparse", "-f"])
        .arg(&list)
        .arg("-o")
        .arg(&profdata)
        .output()
        .context("run llvm-profdata")?;
    if !merged.status.success() {
        bail!(
            "llvm-profdata could not merge the profiles: {}",
            String::from_utf8_lossy(&merged.stderr).trim()
        );
    }
    let mut objects: Vec<&PathBuf> = Vec::new();
    for o in &job.objects {
        if o.exists() && !objects.contains(&o) {
            objects.push(o);
        }
    }
    let Some((first, rest)) = objects.split_first() else {
        bail!("no instrumented program was built to read the profiles with");
    };
    let mut export = Command::new(&tools.cov);
    export
        .args(["export", "-format=lcov", "-skip-expansions"])
        .arg(format!("-instr-profile={}", profdata.display()))
        .arg(first);
    for o in rest {
        export.arg("-object").arg(o);
    }
    let out = export.output().context("run llvm-cov")?;
    if !out.status.success() {
        bail!(
            "llvm-cov could not read the profiles: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let platform = os_tag();
    let mut measured = Tracefile::parse(
        &String::from_utf8_lossy(&out.stdout),
        &root.display().to_string(),
    );
    measured.retain_files(|p| keep_file(platform, p));
    let slice = Slice::new(
        (platform, job.layer, &job.part),
        stamp.clone(),
        job.passed,
        &measured,
        sources,
    )
    .after_a_first_failure(job.failed_first.clone());
    std::fs::remove_dir_all(&job.profiles)?;
    Ok(Some(slice))
}

/// Whether the scenario file `name` runs on this platform. A file that is
/// written for one platform says so in a crate attribute
/// (`#![cfg(all(feature = "ui", target_os = "macos"))]`), and running it
/// elsewhere makes a slice that passed and measured nothing: the wrong kind
/// of "green" (item 251's lesson).
fn runs_here(root: &Path, name: &str) -> bool {
    runs_on(
        if cfg!(target_os = "linux") {
            "linux"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else {
            "macos"
        },
        root,
        name,
    )
}

/// [`runs_here`], asking for a named platform: the report covers both.
/// Whether the scenario `name` drives the app. The driver's own scenarios
/// drive a small window of the platform's controls instead
/// (`test_window_binary`), so they count no line of the app, by design, and
/// their slices are not blind (`windows_driver`, 2026-11-17).
fn drives_the_app(root: &Path, name: &str) -> bool {
    let path = root
        .join("tests/ui-blackbox/tests")
        .join(format!("{name}.rs"));
    std::fs::read_to_string(&path).map_or(true, |text| !text.contains("test_window_binary"))
}

fn runs_on(platform: &str, root: &Path, name: &str) -> bool {
    let path = root
        .join("tests/ui-blackbox/tests")
        .join(format!("{name}.rs"));
    let Ok(text) = std::fs::read_to_string(&path) else {
        return true;
    };
    // Windows runs every file whose `cfg` lets it compile there.
    if platform == "windows" {
        return crate::windows_vm::is_for_windows(&text);
    }
    if text.contains("target_os = \"macos\"") {
        return platform == "macos";
    }
    if text.contains("target_os = \"linux\"") {
        return platform == "linux";
    }
    // A file for another system altogether runs nowhere here. It names
    // Windows in either of the two ways that Rust has.
    if text.contains("feature = \"ui\", windows") || text.contains("target_os = \"windows\"") {
        return false;
    }
    true
}

// Why not the CLI or the UI: this reads the crate attributes of a scenario
// file, which no command and no window looks at, and words a line of a
// coverage run's log, which only a run of hours prints.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod platform_tests {
    use super::{runs_here, the_run_goes_on};

    #[test]
    fn a_run_that_goes_on_says_why_the_other_ended_in_one_line() {
        let line = the_run_goes_on(
            "the Linux container",
            "the Linux container: the Linux gate failed\n\nCaused by: exit status 125",
        );
        assert_eq!(
            line,
            "coverage: the run inside the Linux container ended with: the Linux container: the Linux gate failed. This run goes on, and its last line lists every failure"
        );
    }

    #[test]
    fn a_scenario_written_for_another_platform_is_not_run_here() {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests/ui-blackbox/tests");
        std::fs::create_dir_all(&tests).unwrap();
        std::fs::write(tests.join("both.rs"), "#![cfg(feature = \"ui\")]").unwrap();
        std::fs::write(
            tests.join("mac_only.rs"),
            "#![cfg(all(feature = \"ui\", target_os = \"macos\"))]",
        )
        .unwrap();
        std::fs::write(
            tests.join("windows_only.rs"),
            "#![cfg(all(feature = \"ui\", windows))]",
        )
        .unwrap();
        std::fs::write(
            tests.join("windows_by_name.rs"),
            "#![cfg(all(feature = \"ui\", target_os = \"windows\"))]",
        )
        .unwrap();
        assert!(!runs_here(dir.path(), "windows_by_name"));
        assert!(runs_here(dir.path(), "both"));
        assert_eq!(
            runs_here(dir.path(), "mac_only"),
            cfg!(target_os = "macos"),
            "the macOS file runs only on a Mac"
        );
        assert!(!runs_here(dir.path(), "windows_only"));
        assert!(
            runs_here(dir.path(), "not_there"),
            "a missing file is no reason to skip"
        );
    }
}

/// The UI scenario files that exist now.
fn scenario_names(root: &Path) -> BTreeSet<String> {
    std::fs::read_dir(root.join("tests/ui-blackbox/tests"))
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.strip_suffix(".rs").map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the slices of a layer still describe this tree: every slice
/// passed, and every source file a slice covers has the fingerprint that the
/// slice was taken with. A layer with no slices is not current.
pub fn layer_is_current(root: &Path, platform: &str, layer: &str) -> bool {
    let Ok(all) = coverage_slices::read_all(&slices_dir(root)) else {
        return false;
    };
    // The slices that the report counts, as `assemble` takes them: not a
    // slice of a scenario whose file is gone, nor one of a scenario that
    // this platform does not run. Such a slice stays on disk from the day
    // its scenario last ran. One of 2026-11-01 (`notes_error`, failed, its
    // file since deleted) kept the macOS UI layer from ever counting as
    // current, so every coverage run took the VM through all its scenarios
    // again, about 47 minutes.
    let scenarios = scenario_names(root);
    let slices: Vec<&coverage_slices::Slice> = all
        .iter()
        .filter(|s| s.platform == platform && s.layer == layer)
        .filter(|s| {
            layer != "ui" || (scenarios.contains(&s.part) && runs_on(platform, root, &s.part))
        })
        .collect();
    if slices.is_empty() {
        return false;
    }
    let mut current = |path: &str| {
        std::fs::read(root.join(path))
            .ok()
            .map(|bytes| coverage_slices::fingerprint(&bytes))
    };
    if !slices
        .iter()
        .all(|slice| slice.passed && slice.changed_files(&mut current).is_empty())
    {
        return false;
    }
    // A slice lists the product's files only, so a new scenario or a changed
    // test leaves every fingerprint as it was. The layer's own tests are
    // compared with the commit that each slice was taken from: a layer whose
    // tests moved has tests that never ran on this code.
    let commits: BTreeSet<&str> = slices.iter().map(|s| s.stamp.commit.as_str()).collect();
    commits
        .into_iter()
        .all(|commit| match tests_moved_since(root, commit, layer) {
            Some(moved) => moved.is_empty(),
            // No git to ask (a copy of the tree): the fingerprints decide.
            None => true,
        })
}

/// The folders that hold the tests of each layer, as git pathspecs. The
/// crate layer is every other `tests/` folder of the tree. The unit tests
/// beside the code are part of the product's files, which the slices'
/// fingerprints cover.
fn test_paths(layer: &str) -> Vec<&'static str> {
    match layer {
        "ui" => vec!["tests/ui-blackbox"],
        "cli" => vec!["crates/loveletter-cli/tests"],
        _ => vec![
            ":(glob)**/tests/**",
            ":(exclude)tests/ui-blackbox",
            ":(exclude)crates/loveletter-cli/tests",
            ":(exclude)tests/coverage",
            ":(exclude)tests/corpus",
        ],
    }
}

/// The test files of `layer` that differ from `commit`: changed, deleted,
/// or new and not yet committed. `None` when `root` is not a git checkout.
/// A commit that git does not know counts as every test moved, since
/// nothing can be said about it.
fn tests_moved_since(root: &Path, commit: &str, layer: &str) -> Option<Vec<String>> {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .args(test_paths(layer))
            .output()
            .ok()
    };
    let inside = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .ok()?;
    if !inside.status.success() {
        return None;
    }
    let lines = |out: &std::process::Output| -> Vec<String> {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let unknown = || {
        Some(vec![format!(
            "the commit `{commit}` is not in this checkout"
        )])
    };
    if commit.is_empty() {
        return unknown();
    }
    let changed = git(&["diff", "--name-only", commit, "--"])?;
    if !changed.status.success() {
        return unknown();
    }
    let new = git(&["ls-files", "--others", "--exclude-standard", "--"])?;
    let mut moved = lines(&changed);
    moved.extend(lines(&new));
    Some(moved)
}

// Why not the CLI or the UI: this asks the slices on disk a question about the
// files on disk; the coverage command prints the answer, and the scenario of a
// skipped layer is a run that must not happen.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod current_tests {
    use super::*;
    use crate::coverage_slices::{Slice, SliceFile, fingerprint};
    use serde_json::json;

    fn slice(dir: &Path, file: &str, source: &str) -> Slice {
        let mut files = BTreeMap::new();
        files.insert(
            file.to_owned(),
            SliceFile {
                source: source.to_owned(),
                lines: String::new(),
                lines_run: String::new(),
                functions: String::new(),
                functions_run: String::new(),
            },
        );
        let slice: Slice = serde_json::from_value(json!({
            "platform": "macos",
            "layer": "cli",
            "part": "all",
            "taken_at": 1,
            "commit": "abc",
            "dirty": false,
            "passed": true,
            "files": files,
        }))
        .unwrap();
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(format!("{}.json", slice.part)),
            serde_json::to_string(&slice).unwrap(),
        )
        .unwrap();
        slice
    }

    #[test]
    fn a_layer_is_current_until_a_file_it_covers_changes() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("crates/x/src/lib.rs");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(
            &source,
            "fn x() {}
",
        )
        .unwrap();
        let dir = slices_dir(root.path()).join("macos").join("cli");
        let _ = slice(
            &dir,
            "crates/x/src/lib.rs",
            &fingerprint(
                "fn x() {}
"
                .as_bytes(),
            ),
        );
        assert!(layer_is_current(root.path(), "macos", "cli"));
        // The file moves: the layer that covers it is not current any more.
        std::fs::write(
            &source,
            "fn x() { }
",
        )
        .unwrap();
        assert!(!layer_is_current(root.path(), "macos", "cli"));
    }

    fn git(root: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    #[test]
    fn a_layer_is_not_current_once_its_tests_change() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("crates/x/src/lib.rs");
        let test = root.path().join("tests/ui-blackbox/tests/one.rs");
        for (path, text) in [(&source, "fn x() {}\n"), (&test, "// one\n")] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        // The slices live in target/, which a checkout ignores.
        std::fs::write(root.path().join(".gitignore"), "target/\n").unwrap();
        git(root.path(), &["init", "-q"]);
        git(root.path(), &["add", "-A"]);
        git(root.path(), &["commit", "-q", "-m", "first"]);
        let commit = git(root.path(), &["rev-parse", "--short", "HEAD"]);
        for layer in ["ui", "cli"] {
            let dir = slices_dir(root.path()).join("macos").join(layer);
            let mut taken = slice(&dir, "crates/x/src/lib.rs", &fingerprint(b"fn x() {}\n"));
            taken.layer = layer.to_owned();
            taken.stamp.commit = commit.clone();
            // A UI slice carries its scenario's name.
            let part = if layer == "ui" { "one" } else { "all" };
            taken.part = part.to_owned();
            // The helper wrote the slice under its first name.
            std::fs::remove_file(dir.join("all.json")).unwrap();
            std::fs::write(
                dir.join(format!("{part}.json")),
                serde_json::to_string(&taken).unwrap(),
            )
            .unwrap();
        }
        assert!(layer_is_current(root.path(), "macos", "ui"));
        // A slice that failed long ago, of a scenario whose file is gone,
        // is not part of the report, and does not make the layer stale.
        let dir = slices_dir(root.path()).join("macos/ui");
        let mut gone = slice(&dir, "crates/x/src/lib.rs", "an older fingerprint");
        gone.layer = "ui".to_owned();
        gone.part = "gone".to_owned();
        gone.passed = false;
        std::fs::remove_file(dir.join("all.json")).unwrap();
        std::fs::write(dir.join("gone.json"), serde_json::to_string(&gone).unwrap()).unwrap();
        assert!(layer_is_current(root.path(), "macos", "ui"));
        // A scenario that nobody has committed yet: the UI layer has a test
        // that never ran. The CLI layer's tests did not move.
        std::fs::write(test.with_file_name("two.rs"), "// two\n").unwrap();
        assert!(!layer_is_current(root.path(), "macos", "ui"));
        assert!(layer_is_current(root.path(), "macos", "cli"));
        // Committed, the scenario still differs from the slice's commit.
        git(root.path(), &["add", "-A"]);
        git(root.path(), &["commit", "-q", "-m", "second"]);
        assert!(!layer_is_current(root.path(), "macos", "ui"));
        // A changed scenario counts as a new one does.
        git(root.path(), &["reset", "-q", "--hard", &commit]);
        assert!(layer_is_current(root.path(), "macos", "ui"));
        std::fs::write(&test, "// one, changed\n").unwrap();
        assert!(!layer_is_current(root.path(), "macos", "ui"));
    }

    #[test]
    fn a_layer_with_no_slices_or_a_failed_one_is_not_current() {
        let root = tempfile::tempdir().unwrap();
        assert!(!layer_is_current(root.path(), "macos", "cli"));
        let dir = slices_dir(root.path()).join("macos").join("cli");
        let mut failed = slice(&dir, "crates/x/src/lib.rs", "");
        failed.passed = false;
        std::fs::write(
            dir.join("all.json"),
            serde_json::to_string(&failed).unwrap(),
        )
        .unwrap();
        assert!(!layer_is_current(root.path(), "macos", "cli"));
    }
}

/// The state of the slices of one layer on one platform.
#[derive(Debug, Clone, Default, PartialEq)]
struct GroupState {
    parts: usize,
    oldest: u64,
    newest: u64,
    trees: BTreeSet<String>,
    stale: Vec<String>,
    failed: Vec<String>,
    /// Scenarios that passed in their second run.
    again: Vec<String>,
    blind: Vec<String>,
}

/// Whether a slice measured the files under `prefix` but counts none of
/// their lines as run. That means the program built from that source wrote
/// no profile that this slice could read.
fn counts_nothing_of(tracefile: &Tracefile, prefix: &str) -> bool {
    let mut measured = tracefile
        .files
        .iter()
        .filter(|(path, _)| path.starts_with(prefix))
        .peekable();
    measured.peek().is_some() && measured.all(|(_, hits)| hits.lines.values().all(|h| *h == 0))
}

/// Assemble the report from every slice: tests/coverage/index.html,
/// report.md and totals.json (committed), and merged/lcov.info,
/// merged/totals.json and summary.md.
pub fn assemble(root: &Path) -> Result<Totals> {
    let dir = report_dir(root);
    let mut slices = coverage_slices::read_all(&slices_dir(root))?;
    if slices.is_empty() {
        bail!(
            "There are no coverage slices in {} yet. Run `cargo xtask test` (CLI and crate layers), `cargo xtask ui-macos` or `cargo xtask linux`; in CI each test job uploads its slices and the coverage job downloads them there.",
            slices_dir(root).display()
        );
    }
    // When a scenario file is gone, its slices go too, and so do slices of a
    // scenario that this platform does not run (one written for the other
    // platform leaves a slice that measures nothing).
    let scenarios = scenario_names(root);
    slices.retain(|s| {
        s.layer != "ui" || (scenarios.contains(&s.part) && runs_on(&s.platform, root, &s.part))
    });

    let mut fingerprints: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut current = |path: &str| {
        fingerprints
            .entry(path.to_owned())
            .or_insert_with(|| {
                std::fs::read(root.join(path))
                    .ok()
                    .map(|b| coverage_slices::fingerprint(&b))
            })
            .clone()
    };

    // The report covers every platform. A platform with no slices yet
    // appears as not run, so the index says so, and `coverage-check` refuses
    // to pass until it has run.
    let mut platforms: Vec<String> = slices.iter().map(|s| s.platform.clone()).collect();
    platforms.extend(PLATFORMS.iter().map(|p| (*p).to_owned()));
    platforms.sort();
    platforms.dedup();
    let mut groups = Vec::new();
    let mut states: BTreeMap<(String, String), GroupState> = BTreeMap::new();
    // For each file, which groups hold slices taken before it changed.
    let mut stale_files: BTreeMap<String, BTreeMap<(String, String), usize>> = BTreeMap::new();
    let mut platform_totals = Vec::new();
    let mut merged = Tracefile::default();
    let mut stale = Vec::new();
    let mut passed_again = Vec::new();
    let mut missing = Vec::new();
    let mut blind = Vec::new();
    // The tests themselves are not what the report measures: test files and
    // `#[cfg(test)]` modules are taken out of every group before counting.
    let mut test_ranges: BTreeMap<String, Vec<std::ops::Range<u32>>> = BTreeMap::new();
    for platform in &platforms {
        let mut above = Tracefile::default();
        let mut layers = Vec::new();
        for layer in LAYERS {
            let mine: Vec<&Slice> = slices
                .iter()
                .filter(|s| &s.platform == platform && s.layer == layer.tag)
                .collect();
            let mut totals = LayerTotals {
                tag: layer.tag.to_owned(),
                title: layer.title.to_owned(),
                ran: !mine.is_empty(),
                alone: Counts::default(),
                added_lines: 0,
            };
            if mine.is_empty() {
                // A layer with no run at all: the whole of it is missing
                // (the scenarios that this platform runs, for the UI; its
                // one run otherwise). A platform that runs no scenario yet
                // has no UI layer to miss.
                let parts: Vec<String> = if layer.tag == "ui" {
                    scenarios
                        .iter()
                        .filter(|s| runs_on(platform, root, s))
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                if layer.tag != "ui" || !parts.is_empty() {
                    missing.push(SliceGap {
                        platform: platform.clone(),
                        layer: layer.tag.to_owned(),
                        parts,
                    });
                }
                layers.push(totals);
                continue;
            }
            let mut united = Tracefile::default();
            let mut state = GroupState {
                oldest: u64::MAX,
                ..GroupState::default()
            };
            for s in &mine {
                united.merge(&s.tracefile());
                state.parts += 1;
                state.oldest = state.oldest.min(s.stamp.taken_at);
                state.newest = state.newest.max(s.stamp.taken_at);
                state.trees.insert(tree_words(&s.stamp));
                if !s.passed {
                    state.failed.push(s.part.clone());
                }
                if let Some(step) = s.failed_first.as_ref().filter(|_| s.passed) {
                    state.again.push(s.part.clone());
                    passed_again.push(PassedAgain {
                        platform: platform.clone(),
                        scenario: s.part.clone(),
                        step: step.clone(),
                    });
                }
                if layer.tag == "ui"
                    && s.passed
                    && drives_the_app(root, &s.part)
                    && counts_nothing_of(&s.tracefile(), app_crate(platform))
                {
                    state.blind.push(s.part.clone());
                }
                let changed = s.changed_files(&mut current);
                if !changed.is_empty() {
                    state.stale.push(s.part.clone());
                    for f in changed {
                        *stale_files
                            .entry(f)
                            .or_default()
                            .entry((platform.clone(), layer.tag.to_owned()))
                            .or_default() += 1;
                    }
                }
            }
            crate::test_code::strip_tests(root, &mut united, &mut test_ranges);
            if !state.stale.is_empty() {
                stale.push(SliceGap {
                    platform: platform.clone(),
                    layer: layer.tag.to_owned(),
                    parts: state.stale.clone(),
                });
            }
            if !state.blind.is_empty() {
                blind.push(SliceGap {
                    platform: platform.clone(),
                    layer: layer.tag.to_owned(),
                    parts: state.blind.clone(),
                });
            }
            if layer.tag == "ui" {
                let have: BTreeSet<&str> = mine.iter().map(|s| s.part.as_str()).collect();
                let absent: Vec<String> = scenarios
                    .iter()
                    .filter(|s| runs_on(platform, root, s))
                    .filter(|s| !have.contains(s.as_str()))
                    .cloned()
                    .collect();
                if !absent.is_empty() {
                    missing.push(SliceGap {
                        platform: platform.clone(),
                        layer: layer.tag.to_owned(),
                        parts: absent,
                    });
                }
            }
            let before = above.counts().lines_covered;
            above.merge(&united);
            totals.alone = united.counts();
            totals.added_lines = above.counts().lines_covered - before;
            layers.push(totals);
            states.insert((platform.clone(), layer.tag.to_owned()), state);
            groups.push(Group {
                platform: platform.clone(),
                layer: layer.tag.to_owned(),
                hits: united,
            });
        }
        merged.merge(&above);
        platform_totals.push(PlatformTotals {
            platform: platform.clone(),
            total: above.counts(),
            layers,
        });
    }
    let totals = Totals {
        scope: "merged".to_owned(),
        total: merged.counts(),
        platforms: platform_totals,
        stale,
        missing,
        blind,
        passed_again,
        compiler: std::fs::read_to_string(root.join("rust-toolchain.toml"))
            .ok()
            .and_then(|text| crate::pinned_channel(&text)),
    };

    // The report is rewritten whole; only the slices, each layer's test
    // times (see `timings`), main's downloaded baseline and the records of
    // the scenarios that failed (see `scenario_records`) stay.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == "slices"
                || name == "baseline"
                || name == "timings"
                || scenario_records::PLACES
                    .iter()
                    .any(|place| name == place.folder())
            {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
    }
    let out = dir.join("merged");
    std::fs::create_dir_all(&out)?;
    std::fs::write(out.join("lcov.info"), merged.to_lcov())?;
    write_totals(&out.join("totals.json"), &totals)?;
    std::fs::write(dir.join("summary.md"), summary_markdown(&totals))?;
    let notes: BTreeMap<String, Vec<String>> = stale_files
        .into_iter()
        .map(|(file, by)| {
            let words = by
                .into_iter()
                .map(|((platform, layer), n)| {
                    let what = if layer == "ui" {
                        format!("{n} scenario{}", if n == 1 { "" } else { "s" })
                    } else {
                        "its run".to_owned()
                    };
                    format!(
                        "{} {}: {what} taken before this file last changed",
                        platform_name(&platform),
                        layer_name(&layer)
                    )
                })
                .collect();
            (file, words)
        })
        .collect();
    let head = head_html(&totals, &states);
    // Times that cannot be read leave a note on the page; the coverage is
    // still written.
    let tests = crate::timings::tests_section(root).unwrap_or_else(|e| {
        format!(
            "<p>The test times could not be read: {}.</p>\n",
            escape(&format!("{e:#}"))
        )
    });
    let pages = Pages {
        root,
        groups: &groups,
        stale: &notes,
        head: &head,
        tests: &tests,
    };
    // The report belongs to the repository: `tests/coverage/`, committed
    // from the main checkout. A person opens `tests/coverage/index.html`
    // from git and reads every file's lines, run or not. `coverage-check`
    // compares a change with the committed total. A worktree commits no
    // report, so there the same page goes to the build folder (see
    // `report_home`). The page is written whole, so it holds this run alone.
    let kept = report_home(root);
    std::fs::create_dir_all(&kept).with_context(|| format!("create {}", kept.display()))?;
    coverage_pages::write(&kept, &pages)?;
    std::fs::write(
        kept.join(COMMITTED_REPORT),
        coverage_pages::markdown(&pages, &summary_markdown(&totals)),
    )
    .with_context(|| format!("write {}", kept.join(COMMITTED_REPORT).display()))?;
    write_totals(&kept.join(COMMITTED_TOTALS), &totals)?;
    // The test times as a table in target/coverage, from every layer's last
    // run.
    crate::timings::write_table(root)?;
    Ok(totals)
}

/// Where the repository keeps the coverage report, `tests/coverage/`. It
/// holds three files:
/// - `index.html`, one page with the totals, every line of each file marked
///   run or not, and every layer's last test run;
/// - `report.md`, every file as a table;
/// - `totals.json`, the baseline that a change is compared with.
pub fn committed_dir(root: &Path) -> PathBuf {
    root.join("tests").join("coverage")
}

/// Whether `root` is a linked git worktree: its `.git` is a file that names
/// a folder inside the main checkout's `.git`. The main checkout, and a copy
/// of the tree without git (in the VM or the container), are not.
pub fn is_worktree(root: &Path) -> bool {
    root.join(".git").is_file()
}

/// Where this checkout keeps the assembled report. AGENTS.md measures
/// coverage on `main` alone, and a change's worktree commits no report. So
/// the main checkout keeps it in `tests/coverage/`, which it commits, and a
/// worktree keeps the same page in `target/coverage/`, which git ignores,
/// and leaves `tests/coverage/` as it is.
pub fn report_home(root: &Path) -> PathBuf {
    if is_worktree(root) {
        report_dir(root)
    } else {
        committed_dir(root)
    }
}

/// Where the report went, in words: the committed page, or the page in the
/// build folder of a worktree, which leaves `tests/coverage/` as it is.
pub fn where_the_report_is(root: &Path) -> String {
    let page = report_home(root).join(coverage_pages::PAGE);
    if is_worktree(root) {
        format!(
            "report in {} (a worktree commits no report, so tests/coverage/ is left as it is)",
            page.display()
        )
    } else {
        format!("report in {}", page.display())
    }
}
pub const COMMITTED_REPORT: &str = "report.md";
pub const COMMITTED_TOTALS: &str = "totals.json";

/// `cargo xtask coverage-merge`: assemble the report from the slices that
/// exist (this machine's, the VM's, the container's, or those of CI's test
/// jobs).
pub fn merge(root: &Path) -> Result<()> {
    let totals = assemble(root)?;
    println!("{}", summary_markdown(&totals));
    println!("coverage: {}", where_the_report_is(root));
    Ok(())
}

/// Assemble the report after a test command, and print where it is. If the
/// report cannot be written, print that; it does not change the command's
/// own result.
pub fn refresh_report(root: &Path) {
    match assemble(root) {
        Ok(totals) => {
            let stale = if totals.stale.is_empty() {
                String::new()
            } else {
                format!(" ({} groups of slices are stale)", totals.stale.len())
            };
            eprintln!(
                "coverage: {:.1}% of lines across every slice; {}{stale}{}",
                totals.total.lines_percent(),
                where_the_report_is(root),
                without_a_slice(&totals)
            );
        }
        Err(e) => eprintln!("coverage: the report was not refreshed: {e:#}"),
    }
}

/// What the total leaves out because it has no slice: a layer that lost its
/// container, a scenario that failed. The total is lower for that reason
/// alone: on 2026-11-24 a run read 87.9% against a committed 88.1% with
/// every layer that ran passing, and nothing said that the Linux crate tests
/// and one Windows scenario were not in the sum.
fn without_a_slice(totals: &Totals) -> String {
    if totals.missing.is_empty() {
        return String::new();
    }
    let (what, commands) = gaps_in_words(&totals.missing);
    format!(
        ". The total leaves out what has no slice: {what}; it is lower for that alone. Run {commands}"
    )
}

fn tree_words(stamp: &Stamp) -> String {
    match (stamp.commit.is_empty(), stamp.dirty) {
        (true, _) => "an unknown tree".to_owned(),
        (false, false) => stamp.commit.clone(),
        (false, true) => format!("{} with local changes", stamp.commit),
    }
}

/// The command that refreshes the given slices.
pub fn refresh_command(platform: &str, layer: &str, parts: &[String]) -> String {
    let named = |base: &str| {
        if parts.is_empty() || parts.len() > 6 {
            base.to_owned()
        } else {
            format!("{base} {}", parts.join(" "))
        }
    };
    match (platform, layer) {
        ("linux", _) => "cargo xtask linux".to_owned(),
        ("macos", "ui") => named("cargo xtask ui-macos"),
        ("windows", "ui") if !parts.is_empty() => named("cargo xtask ui-windows"),
        ("windows", _) => "cargo xtask windows".to_owned(),
        (_, "ui") => named("cargo xtask test --layer ui"),
        (_, layer) => format!("cargo xtask test --layer {layer}"),
    }
}

fn gaps_in_words(gaps: &[SliceGap]) -> (String, String) {
    let what: Vec<String> = gaps
        .iter()
        .map(|g| {
            let shown: Vec<&str> = g.parts.iter().take(6).map(String::as_str).collect();
            let more = g.parts.len().saturating_sub(shown.len());
            if g.layer == "ui" {
                format!(
                    "{} UI ({} scenario{}: {}{})",
                    platform_name(&g.platform),
                    g.parts.len(),
                    if g.parts.len() == 1 { "" } else { "s" },
                    shown.join(", "),
                    if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    }
                )
            } else {
                format!("{} {}", platform_name(&g.platform), layer_name(&g.layer))
            }
        })
        .collect();
    let mut commands: Vec<String> = gaps
        .iter()
        .map(|g| refresh_command(&g.platform, &g.layer, &g.parts))
        .collect();
    commands.dedup();
    let commands: Vec<String> = commands.into_iter().map(|c| format!("`{c}`")).collect();
    (what.join(", "), commands.join(" and "))
}

/// `a` and `b` in backticks become code, so the commands look the same in
/// Markdown and on the page.
fn code_spans(text: &str) -> String {
    let mut out = String::new();
    for (i, piece) in text.split('`').enumerate() {
        if i % 2 == 1 {
            out.push_str(&format!("<code>{piece}</code>"));
        } else {
            out.push_str(piece);
        }
    }
    out
}

/// The top of the page: the total, what to refresh, and every layer's
/// share with the age and tree of its slices.
fn head_html(totals: &Totals, states: &BTreeMap<(String, String), GroupState>) -> String {
    let mut out = String::from("<h1>Coverage</h1>\n");
    let several = totals.platforms.len() > 1;
    out.push_str(&format!(
        "<p class=total>{}: {:.1}% of lines run ({} of {}), {:.1}% of functions.</p>\n",
        if several {
            "All platforms".to_owned()
        } else {
            totals
                .platforms
                .first()
                .map_or("This report", |p| platform_name(&p.platform))
                .to_owned()
        },
        totals.total.lines_percent(),
        totals.total.lines_covered,
        totals.total.lines_count,
        totals.total.functions_percent()
    ));
    out.push_str("<p>Every test command refreshes its own slice of this report: <code>cargo xtask test</code> the CLI and crate layers, <code>cargo xtask ui-macos</code> the macOS UI scenarios it ran, <code>cargo xtask linux</code> Linux. “Added” counts the lines a layer covers that no layer above it does, so the test pyramid is measured, not assumed.</p>\n");
    if !totals.stale.is_empty() {
        let (what, commands) = gaps_in_words(&totals.stale);
        out.push_str(&format!(
            "<div class=warn role=note><p><strong>Some slices are older than the code they cover:</strong> {}. Their lines still count, but may sit off where the code moved. Refresh them with {}.</p></div>\n",
            escape(&what),
            code_spans(&escape(&commands))
        ));
    }
    if !totals.blind.is_empty() {
        let (what, commands) = gaps_in_words(&totals.blind);
        out.push_str(&format!(
            "<div class=warn role=note><p><strong>Blind slices:</strong> {} passed but counted no line of the app they drove: their profiles were read against a program other than the one that wrote them (a later build replaced it). Run them again with {}.</p></div>\n",
            escape(&what),
            code_spans(&escape(&commands))
        ));
    }
    if !totals.missing.is_empty() {
        let (what, commands) = gaps_in_words(&totals.missing);
        out.push_str(&format!(
            "<div class=warn role=note><p><strong>Not run yet:</strong> {}. Run them with {}.</p></div>\n",
            escape(&what),
            code_spans(&escape(&commands))
        ));
    }
    out.push_str("<h2>Layers</h2>\n<div class=scroll><table>\n<thead><tr><th scope=col>Platform</th><th scope=col>Layer</th><th scope=col class=num>Lines it covers alone</th><th scope=col class=num>Added</th><th scope=col>Slices</th><th scope=col>Taken</th><th scope=col>From</th></tr></thead>\n<tbody>\n");
    for p in &totals.platforms {
        for l in &p.layers {
            let name = platform_name(&p.platform);
            let Some(state) = states.get(&(p.platform.clone(), l.tag.clone())) else {
                out.push_str(&format!(
                    "<tr><td>{name}</td><td>{}</td><td colspan=5>not run (<code>{}</code>)</td></tr>\n",
                    escape(&l.title),
                    escape(&refresh_command(&p.platform, &l.tag, &[]))
                ));
                continue;
            };
            let parts = if l.tag == "ui" {
                format!(
                    "{} scenario{}",
                    state.parts,
                    if state.parts == 1 { "" } else { "s" }
                )
            } else {
                "1".to_owned()
            };
            let mut notes = Vec::new();
            if !state.stale.is_empty() {
                notes.push(format!(
                    "<span class=stale>{} stale</span>",
                    state.stale.len()
                ));
            }
            if !state.failed.is_empty() {
                notes.push(format!(
                    "{} failed: {}",
                    state.failed.len(),
                    escape(&state.failed.join(", "))
                ));
            }
            if !state.again.is_empty() {
                notes.push(format!(
                    "{} passed only when run again: {}",
                    state.again.len(),
                    escape(&state.again.join(", "))
                ));
            }
            // Absolute, UTC: the page is kept in git and read later.
            let taken = if state.oldest / 60 == state.newest / 60 {
                crate::timings::utc_minute(state.newest)
            } else {
                format!(
                    "{} to {}",
                    crate::timings::utc_minute(state.oldest),
                    crate::timings::utc_minute(state.newest)
                )
            };
            out.push_str(&format!(
                "<tr><td>{name}</td><td>{}</td><td class=num>{:.1}% <span class=of>{} of {}</span></td><td class=num>+{}</td><td>{parts}{}</td><td>{taken}</td><td>{}</td></tr>\n",
                escape(&l.title),
                l.alone.lines_percent(),
                l.alone.lines_covered,
                l.alone.lines_count,
                l.added_lines,
                if notes.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", notes.join(", "))
                },
                escape(&state.trees.iter().cloned().collect::<Vec<_>>().join(", "))
            ));
        }
        out.push_str(&format!(
            "<tr class=total><td>{}</td><td>All layers</td><td class=num>{:.1}% <span class=of>{} of {}</span></td><td colspan=4></td></tr>\n",
            platform_name(&p.platform),
            p.total.lines_percent(),
            p.total.lines_covered,
            p.total.lines_count
        ));
    }
    out.push_str("</tbody></table></div>\n");
    out
}

/// The totals in Markdown, for the terminal and the CI run page.
fn summary_markdown(totals: &Totals) -> String {
    let mut md = String::from("# Coverage\n\n");
    md.push_str(&format!(
        "**{}: {:.1}% of lines ({} of {}), {:.1}% of functions**\n\n",
        if totals.platforms.len() > 1 {
            "All platforms".to_owned()
        } else {
            totals
                .platforms
                .first()
                .map_or("This report", |p| platform_name(&p.platform))
                .to_owned()
        },
        totals.total.lines_percent(),
        totals.total.lines_covered,
        totals.total.lines_count,
        totals.total.functions_percent()
    ));
    if !totals.stale.is_empty() {
        let (what, commands) = gaps_in_words(&totals.stale);
        md.push_str(&format!(
            "Stale slices (taken before the code they cover changed): {what}. Refresh with {commands}.\n\n"
        ));
    }
    if !totals.blind.is_empty() {
        let (what, commands) = gaps_in_words(&totals.blind);
        md.push_str(&format!(
            "Blind slices (passed, yet counted no line of the app they drove): {what}. Run again with {commands}.\n\n"
        ));
    }
    if !totals.missing.is_empty() {
        let (what, commands) = gaps_in_words(&totals.missing);
        md.push_str(&format!("Not run yet: {what}. Run with {commands}.\n\n"));
    }
    if !totals.passed_again.is_empty() {
        md.push_str(&passed_again_in_words(&totals.passed_again));
        md.push_str("\n\n");
    }
    for p in &totals.platforms {
        md.push_str(&format!(
            "## {}: {:.1}% of lines ({} of {})\n\n",
            platform_name(&p.platform),
            p.total.lines_percent(),
            p.total.lines_covered,
            p.total.lines_count
        ));
        md.push_str(
            "| Layer | Lines it covers alone | Added beyond the layers above |\n|---|---:|---:|\n",
        );
        for l in &p.layers {
            if l.ran {
                md.push_str(&format!(
                    "| {} | {:.1}% ({}) | +{} |\n",
                    l.title,
                    l.alone.lines_percent(),
                    l.alone.lines_covered,
                    l.added_lines
                ));
            } else {
                md.push_str(&format!("| {} | not run | |\n", l.title));
            }
        }
        md.push('\n');
    }
    md
}

/// Compare the report's total with main's. The report is assembled first,
/// so staleness is measured against the current tree. `baseline` is a
/// `totals.json` to compare with; without it, main's is fetched from GitHub
/// with `gh`.
pub fn check(sh: &Shell, root: &Path, baseline: Option<PathBuf>) -> Result<()> {
    let dir = report_dir(root);
    // Read the committed total before the run assembles a new report over it.
    let committed = committed_baseline(sh, root);
    let current = assemble(root)?;
    let found = match baseline {
        Some(path) => read_totals(&path).map(|t| (t, path.display().to_string())),
        None => committed.or_else(|_| fetch_main_baseline(sh, &dir.join("baseline"))),
    };
    let verdict = match found {
        Ok((baseline, source)) => compare(&current, &baseline, &source),
        Err(why) => blind_refusal(&current)
            .or_else(|| below_floor(&current))
            .unwrap_or_else(|| {
            Verdict::NotCompared(format!(
                "Coverage was not compared with main: {why:#}. Nothing to hold this run to, so the check passes."
            ))
        }),
    };
    let mut message = verdict.message().to_owned();
    if let Some(note) = stale_note(&current) {
        message.push(' ');
        message.push_str(&note);
    }
    if let Ok(path) = std::env::var("GITHUB_STEP_SUMMARY") {
        let mut summary = std::fs::read_to_string(&path).unwrap_or_default();
        summary.push_str(&format!("\n{message}\n"));
        std::fs::write(&path, summary)?;
    }
    match verdict {
        Verdict::Dropped(_) | Verdict::Refused(_) => bail!(message),
        Verdict::NotCompared(_) if std::env::var_os("GITHUB_ACTIONS").is_some() => {
            println!("::notice title=Coverage not compared::{message}");
        }
        _ => println!("{message}"),
    }
    Ok(())
}

/// The newest of `reports` (newest first) whose slices are all of one tree:
/// it has no stale slice. A report with stale slices counts a file's lines as
/// they stood in each of the trees that its slices were taken from. On
/// 2026-11-25 such a report said 88.6% of 182,584 lines, where one tree had
/// 178,333, and the whole report that followed, at 88.2%, was called a drop.
pub fn last_of_one_tree(
    reports: impl IntoIterator<Item = (Totals, String)>,
) -> Option<(Totals, String)> {
    reports
        .into_iter()
        .find(|(totals, _)| totals.stale.is_empty())
}

/// The outcome of comparing a total with main's.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Held(String),
    Dropped(String),
    NotCompared(String),
    /// The report cannot honestly be compared: some of it is stale.
    Refused(String),
}

impl Verdict {
    pub fn message(&self) -> &str {
        match self {
            Verdict::Held(m)
            | Verdict::Dropped(m)
            | Verdict::NotCompared(m)
            | Verdict::Refused(m) => m,
        }
    }
}

/// Compare at the precision that the report shows, a tenth of a percent, so
/// that a line that moves between runs of the same code does not fail the
/// build.
pub fn compare(current: &Totals, baseline: &Totals, source: &str) -> Verdict {
    if let Some(refused) = blind_refusal(current) {
        return refused;
    }
    if !current.missing.is_empty() {
        let (what, commands) = gaps_in_words(&current.missing);
        return Verdict::Refused(format!(
            "Coverage was not compared with main: the report has not run {what}, so it is not the whole report. Next step: run {commands}, then `cargo xtask coverage-check` again."
        ));
    }
    let scope = &current.scope;
    let theirs = if scope == "merged" {
        (baseline.scope == "merged").then_some(baseline.total)
    } else {
        baseline
            .platforms
            .iter()
            .find(|p| &p.platform == scope)
            .map(|p| p.total)
    };
    let Some(theirs) = theirs else {
        return Verdict::NotCompared(format!(
            "Coverage was not compared with main: main's baseline ({source}) has no {scope} total. The check passes."
        ));
    };
    for ours in &current.platforms {
        let Some(base) = baseline
            .platforms
            .iter()
            .find(|p| p.platform == ours.platform)
        else {
            continue;
        };
        for layer in ours.layers.iter().filter(|l| !l.ran) {
            if base.layers.iter().any(|b| b.tag == layer.tag && b.ran) {
                return Verdict::NotCompared(format!(
                    "Coverage was not compared with main: this report has no {} on {}, which main's total includes. Run `{}` to compare.",
                    layer.title,
                    ours.platform,
                    refresh_command(&ours.platform, &layer.tag, &[])
                ));
            }
        }
    }
    if scope == "merged" {
        for base in &baseline.platforms {
            if !current
                .platforms
                .iter()
                .any(|p| p.platform == base.platform)
            {
                return Verdict::NotCompared(format!(
                    "Coverage was not compared with main: main's total includes {}, which this report has no slices from. Run `{}` to compare.",
                    base.platform,
                    refresh_command(&base.platform, "ui", &[])
                ));
            }
        }
    }
    if let Some(floor) = below_floor(current) {
        return floor;
    }
    let ours = current.total;
    // A report counted by another compiler than main's is a new baseline.
    // Rust 1.100 counted `boxes.rs`, which no commit had touched, as 191 of
    // 250 lines where 1.99.1 counted 214 of 264: the same tests on the same
    // code read 0.9 points lower, and no report could be committed. The
    // floor above still holds, whatever the compiler.
    if let Some(now) = &current.compiler
        && baseline.compiler.as_ref() != Some(now)
    {
        return Verdict::Held(format!(
            "Coverage starts a new baseline: {:.1}% of lines are covered ({} of {}), counted by Rust {now}. Main's {:.1}% ({source}) was counted by {}, and two compilers count the lines of one file differently, so the two totals are not compared. The floor of {LINES_FLOOR_PERCENT}% holds.",
            ours.lines_percent(),
            ours.lines_covered,
            ours.lines_count,
            theirs.lines_percent(),
            baseline
                .compiler
                .as_ref()
                .map_or_else(|| "an earlier compiler".to_owned(), |c| format!("Rust {c}")),
        ));
    }
    let tenths = |c: &Counts| (c.lines_percent() * 10.0).round() as i64;
    // A platform that main's report never measured changes what the total
    // is a share of: Windows joined with 22,000 lines at 87.6% (2026-11-17)
    // and moved the total from 88.4% to 87.9% while every platform held.
    // So the total is a new baseline, and each platform that both reports
    // measured has to hold its own share.
    let measured = |t: &Totals| -> BTreeSet<String> {
        t.platforms
            .iter()
            .filter(|p| p.total.lines_count > 0)
            .map(|p| p.platform.clone())
            .collect()
    };
    let joined: Vec<String> = measured(current)
        .difference(&measured(baseline))
        .cloned()
        .collect();
    if !joined.is_empty() {
        for now in &current.platforms {
            let Some(then) = baseline
                .platforms
                .iter()
                .find(|then| then.platform == now.platform && then.total.lines_count > 0)
            else {
                continue;
            };
            if tenths(&now.total) < tenths(&then.total) {
                return Verdict::Dropped(format!(
                    "Coverage dropped on {}: {:.1}% of its lines are covered, main has {:.1}% ({source}). \
                     Next step: open the report (tests/coverage/index.html), \
                     find the files whose share fell, and cover the new or changed code with a blackbox UI scenario or a CLI test.",
                    now.platform,
                    now.total.lines_percent(),
                    then.total.lines_percent(),
                ));
            }
        }
        return Verdict::Held(format!(
            "Coverage starts a new baseline: {:.1}% of lines are covered ({} of {}), with {} measured for the first time. Main's {:.1}% ({source}) did not measure {}, so the two totals are not compared; every platform that both measured holds its share. The floor of {LINES_FLOOR_PERCENT}% holds.",
            ours.lines_percent(),
            ours.lines_covered,
            ours.lines_count,
            joined.join(" and "),
            theirs.lines_percent(),
            if joined.len() == 1 { "it" } else { "them" },
        ));
    }
    if tenths(&ours) < tenths(&theirs) {
        Verdict::Dropped(format!(
            "Coverage dropped: {:.1}% of lines are covered ({} of {}), main has {:.1}% ({} of {}, {source}). \
             Next step: open the report (tests/coverage/index.html), \
             find the files whose share fell, and cover the new or changed code with a blackbox UI scenario or a CLI test.",
            ours.lines_percent(),
            ours.lines_covered,
            ours.lines_count,
            theirs.lines_percent(),
            theirs.lines_covered,
            theirs.lines_count,
        ))
    } else {
        Verdict::Held(format!(
            "Coverage holds: {:.1}% of lines are covered ({} of {}), main has {:.1}% ({source}).",
            ours.lines_percent(),
            ours.lines_covered,
            ours.lines_count,
            theirs.lines_percent(),
        ))
    }
}

/// The combined total of lines stays above this share (AGENTS.md, section 5).
pub const LINES_FLOOR_PERCENT: f64 = 80.0;

/// A whole combined report at the floor or below fails, whatever main had. A
/// report that lacks a platform, a layer or a scenario is not held to it:
/// its total is not the whole total.
fn below_floor(current: &Totals) -> Option<Verdict> {
    let whole = current.scope == "merged"
        && current.missing.is_empty()
        && current
            .platforms
            .iter()
            .all(|p| p.layers.iter().all(|l| l.ran));
    let ours = current.total;
    let tenths = (ours.lines_percent() * 10.0).round() as i64;
    let floor = (LINES_FLOOR_PERCENT * 10.0).round() as i64;
    (whole && tenths <= floor).then(|| {
        Verdict::Dropped(format!(
            "Coverage is at the floor or below it: {:.1}% of lines are covered ({} of {}), and the combined total must stay above {LINES_FLOOR_PERCENT:.0}%. \
             Next step: open the report (tests/coverage/index.html), find the files with the most lines not run, \
             and cover them with a blackbox UI scenario or a CLI test.",
            ours.lines_percent(),
            ours.lines_covered,
            ours.lines_count,
        ))
    })
}

/// A report with stale slices is not compared with anything.
fn blind_refusal(current: &Totals) -> Option<Verdict> {
    if !current.blind.is_empty() {
        let (what, commands) = gaps_in_words(&current.blind);
        return Some(Verdict::Refused(format!(
            "Coverage was not compared with main: the report holds slices that passed yet counted no line of the app they drove ({what}); their profiles were read against a program other than the one that wrote them, so they measure nothing. Next step: run {commands}, then `cargo xtask coverage-check` again."
        )));
    }
    None
}

/// The line that says which slices are older than files merged since they
/// were taken. Merges go on while a run measures `main` (the owner,
/// 2026-11-23, item 390): the report measures the commits that its slices
/// name, it is compared as it stands, and the next run on `main` refreshes
/// what the merges made stale. Before, a stale slice refused the report,
/// and every merge waited for the six hours of a run.
fn stale_note(current: &Totals) -> Option<String> {
    if current.stale.is_empty() {
        return None;
    }
    let (what, commands) = gaps_in_words(&current.stale);
    Some(format!(
        "The report measures the commits that its slices name; {what} are older than files merged since. They count as they were measured, and the next coverage run on main ({commands}) refreshes them."
    ))
}

/// The run that made the newest unexpired baseline on main, from the
/// GitHub artifacts listing.
pub fn latest_main_run(listing: &str) -> Result<Option<u64>> {
    let listing: serde_json::Value =
        serde_json::from_str(listing).context("GitHub's artifact listing is not JSON")?;
    let artifacts = listing["artifacts"]
        .as_array()
        .context("GitHub's artifact listing has no artifacts list")?;
    Ok(artifacts
        .iter()
        .filter(|a| a["name"] == BASELINE_ARTIFACT && a["expired"] != true)
        .filter(|a| a["workflow_run"]["head_branch"] == "main")
        .max_by_key(|a| a["created_at"].as_str().unwrap_or_default().to_owned())
        .and_then(|a| a["workflow_run"]["id"].as_u64()))
}

/// Main's totals, downloaded into `into` from its latest baseline artifact.
/// The error explains in words why there is none.
fn fetch_main_baseline(sh: &Shell, into: &Path) -> Result<(Totals, String)> {
    let endpoint =
        format!("repos/{{owner}}/{{repo}}/actions/artifacts?name={BASELINE_ARTIFACT}&per_page=100");
    let listing = cmd!(sh, "gh api {endpoint}").quiet().read().context(
        "GitHub could not be asked for main's total (is the gh CLI installed and signed in?)",
    )?;
    let Some(run) = latest_main_run(&listing)? else {
        bail!(
            "main has no {BASELINE_ARTIFACT} artifact yet; the next run on main keeps one (they expire after 90 days)"
        );
    };
    sh.remove_path(into)?;
    let run = run.to_string();
    cmd!(
        sh,
        "gh run download {run} --name {BASELINE_ARTIFACT} --dir {into}"
    )
    .quiet()
    .run()
    .with_context(|| format!("main's baseline from run {run} could not be downloaded"))?;
    let totals = read_totals(&into.join("totals.json"))?;
    Ok((totals, format!("main's run {run}")))
}

/// The total committed on main (`coverage/totals.json` as `git show` reads
/// it, from `origin/main` or `main`). It is the baseline that a change is
/// compared with. For a tree with no such file yet, or without git, the
/// error says so.
fn committed_baseline(sh: &Shell, root: &Path) -> Result<(Totals, String)> {
    let file = format!(
        "{}/{COMMITTED_TOTALS}",
        committed_dir(root)
            .strip_prefix(root)
            .map_or("tests/coverage".to_owned(), |p| p.display().to_string())
    );
    let mut last = None;
    for branch in ["origin/main", "main"] {
        let spec = format!("{branch}:{file}");
        match cmd!(sh, "git -C {root} show {spec}")
            .quiet()
            .ignore_stderr()
            .read()
        {
            Ok(text) => {
                let totals: Totals = serde_json::from_str(&text)
                    .with_context(|| format!("{spec} is not a coverage total"))?;
                if totals.stale.is_empty() {
                    return Ok((totals, spec));
                }
                // The branch's report was put together from slices of more
                // than one tree, so its total is no number to hold a later
                // one to. The last report with no stale slice is.
                let earlier = cmd!(sh, "git -C {root} log --format=%H -n 60 {branch} -- {file}")
                    .quiet()
                    .ignore_stderr()
                    .read()
                    .unwrap_or_default();
                let reports = earlier.lines().skip(1).filter_map(|commit| {
                    let spec = format!("{commit}:{file}");
                    let text = cmd!(sh, "git -C {root} show {spec}")
                        .quiet()
                        .ignore_stderr()
                        .read()
                        .ok()?;
                    let totals: Totals = serde_json::from_str(&text).ok()?;
                    Some((totals, format!("{}:{file}", &commit[..commit.len().min(8)])))
                });
                return Ok(match last_of_one_tree(reports) {
                    Some((whole, source)) => (
                        whole,
                        format!(
                            "{source}, the last report with no stale slice; the report at {spec} has {} and counts the lines of more than one tree",
                            totals.stale.len()
                        ),
                    ),
                    None => (totals, spec),
                });
            }
            Err(e) => last = Some(e),
        }
    }
    Err(last.map_or_else(
        || anyhow::anyhow!("no committed coverage total"),
        |e| anyhow::Error::from(e).context("no committed coverage total on main"),
    ))
}

fn read_totals(path: &Path) -> Result<Totals> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text)
        .with_context(|| format!("{} is not a coverage total", path.display()))
}

fn write_totals(path: &Path, totals: &Totals) -> Result<()> {
    std::fs::write(path, serde_json::to_string_pretty(totals)? + "\n")
        .with_context(|| format!("write {}", path.display()))
}

// Why not the CLI or the UI: no command or window runs xtask. Through
// `cargo xtask`, each case of the comparison, the baseline lookup and the
// assembly would need an instrumented run of every layer on two platforms.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_failed_layer_names_its_failed_tests() {
        let t = |name: &str, outcome: &str| crate::timings::TestTime {
            name: name.to_owned(),
            outcome: outcome.to_owned(),
            seconds: 1.0,
        };
        assert_eq!(
            failed_layer("Crate tests", &[t("a", "ok"), t("b", "FAILED")]),
            "Crate tests (b)"
        );
        let many: Vec<_> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|n| t(n, "FAILED"))
            .collect();
        assert_eq!(
            failed_layer("Crate tests", &many),
            "Crate tests (a, b, c and 2 more)"
        );
        assert_eq!(failed_layer("Crate tests", &[]), "Crate tests");
    }

    #[test]
    fn a_run_measures_the_platforms_named_and_only_a_mac_reaches_the_others() {
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            platforms_to_measure(false, &[], true).unwrap(),
            names(&["macos", "linux", "windows"])
        );
        assert_eq!(
            platforms_to_measure(true, &[], true).unwrap(),
            names(&["macos"])
        );
        // The order of the stages, whatever the order of the flags.
        assert_eq!(
            platforms_to_measure(false, &names(&["linux", "macos", "linux"]), true).unwrap(),
            names(&["macos", "linux"])
        );
        assert_eq!(
            platforms_to_measure(true, &[], false).unwrap(),
            names(&["linux"])
        );
        let refused = platforms_to_measure(false, &names(&["windows"]), false).unwrap_err();
        assert!(refused.to_string().contains("--this-platform"), "{refused}");
        assert!(platforms_to_measure(false, &[], false).is_err());
    }

    #[test]
    fn a_scenario_with_no_passing_test_counts_toward_the_stop() {
        let test = |outcome: &str| crate::timings::TestTime {
            name: "a".into(),
            outcome: outcome.into(),
            seconds: 1.0,
        };
        assert!(passed_no_test(false, &[test("FAILED"), test("FAILED")]));
        // A scenario that ended before any test reported is as dead.
        assert!(passed_no_test(false, &[]));
        // One passing test shows that the app came up.
        assert!(!passed_no_test(false, &[test("ok"), test("FAILED")]));
        assert!(!passed_no_test(true, &[test("ok")]));
        let said = the_machine_is_at_fault(&["about", "add_style", "advance"], 140);
        assert!(said.contains("about, add_style, advance"), "{said}");
        assert!(said.contains("140 did not run"), "{said}");
    }

    #[test]
    fn the_busiest_programs_are_counted_together_and_ranked_by_processor_share() {
        let ps = "  0.0 /sbin/launchd\n 90.5 /repo/target/debug/loveletter\n 80.0 /repo/target/debug/loveletter\n\
                  120.0 /usr/bin/cargo\n  3.1 /System/Apps/Some App.app/Contents/MacOS/Some App\n\
                  not a line\n";
        assert_eq!(
            busiest_programs(ps, 3),
            "loveletter ×2 170%, cargo ×1 120%, Some App ×1 3%"
        );
        assert_eq!(busiest_programs("", 3), "");
    }

    #[test]
    fn a_layer_beside_other_runs_gets_a_small_pool_unless_the_person_set_one() {
        assert_eq!(pool_beside_other_runs(true, false), Some("2"));
        assert_eq!(pool_beside_other_runs(true, true), None);
        assert_eq!(pool_beside_other_runs(false, false), None);
    }

    #[test]
    fn a_scenario_that_the_limit_ended_says_so_and_names_the_next_step() {
        let test = |seconds: f64, outcome: &str| crate::timings::TestTime {
            name: "a".into(),
            outcome: outcome.into(),
            seconds,
        };
        // Two short tests done: the machine is the likely reason.
        let few = [test(40.0, "ok"), test(55.0, "ok")];
        let note =
            ended_by_the_limit("join_letters", false, 930.2, &few, 900, Some("the_third")).unwrap();
        assert!(
            note.contains("the limit of 900 s while it ran the test the_third."),
            "{note}"
        );
        assert!(note.contains("join_letters ran for 930 s"), "{note}");
        assert!(
            note.contains("Its 2 tests that finished took 95 s"),
            "{note}"
        );
        assert!(note.contains("cargo xtask linux join_letters"), "{note}");
        // Six tests done in 897 s: the file is too long, whatever the machine.
        let many = [
            test(175.0, "ok"),
            test(106.0, "ok"),
            test(296.0, "ok"),
            test(76.0, "ok"),
            test(100.0, "ok"),
            test(144.0, "ok"),
            test(3.0, "FAILED"),
        ];
        let note = ended_by_the_limit("join_letters", false, 901.0, &many, 900, None).unwrap();
        assert!(
            note.contains("the limit of 900 s between two tests."),
            "{note}"
        );
        assert!(
            note.contains("Its 6 tests that finished took 897 s"),
            "{note}"
        );
        assert!(note.contains("too long for a run this loaded"), "{note}");
        assert!(note.contains("a file of their own"), "{note}");
        assert!(!note.contains("On a busy machine"), "{note}");
        assert_eq!(
            ended_by_the_limit("join_letters", false, 120.0, &few, 900, None),
            None
        );
        // A limit that the person set for a look at a hang counts as the limit.
        assert!(ended_by_the_limit("join_letters", false, 120.0, &few, 100, None).is_some());
        assert_eq!(
            ended_by_the_limit("join_letters", true, 930.2, &few, 900, None),
            None
        );
    }

    // Unit: the self-repair before a second build is a file check; a UI or
    // CLI run reaches it only when an earlier run left a script cut short.
    #[test]
    fn a_build_script_cut_short_is_taken_out_and_a_whole_one_kept() {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("debug").join("build");
        let cut = build.join("fontc-1");
        let whole = build.join("serde-2");
        std::fs::create_dir_all(&cut).unwrap();
        std::fs::create_dir_all(&whole).unwrap();
        std::fs::write(cut.join("build-script-build"), b"").unwrap();
        std::fs::write(
            whole.join("build-script-build"),
            [0xcf, 0xfa, 0xed, 0xfe, 0],
        )
        .unwrap();
        std::fs::write(whole.join("build-script-build.d"), b"").unwrap();
        let sh = Shell::new().unwrap();
        sh.set_var("CARGO_TARGET_DIR", dir.path());
        assert_eq!(remove_unrunnable_build_scripts(&sh), 1);
        assert!(!cut.exists());
        assert!(whole.exists());
    }

    fn counts(covered: u64, count: u64) -> Counts {
        Counts {
            lines_covered: covered,
            lines_count: count,
            functions_covered: 0,
            functions_count: 0,
        }
    }

    fn platform(name: &str, total: Counts, ui_ran: bool) -> PlatformTotals {
        PlatformTotals {
            platform: name.to_owned(),
            total,
            layers: LAYERS
                .iter()
                .map(|l| LayerTotals {
                    tag: l.tag.to_owned(),
                    title: l.title.to_owned(),
                    ran: l.tag != "ui" || ui_ran,
                    alone: Counts::default(),
                    added_lines: 0,
                })
                .collect(),
        }
    }

    fn merged(total: Counts) -> Totals {
        Totals {
            scope: "merged".into(),
            total,
            platforms: vec![
                platform("linux", counts(1, 2), true),
                platform("macos", counts(1, 2), true),
            ],
            stale: Vec::new(),
            missing: Vec::new(),
            blind: Vec::new(),
            passed_again: Vec::new(),
            compiler: None,
        }
    }

    #[test]
    fn a_total_that_lacks_slices_says_so_where_a_run_ends_and_is_not_compared() {
        let mut ours = merged(counts(879, 1000));
        ours.missing = vec![SliceGap {
            platform: "linux".into(),
            layer: "crate".into(),
            parts: Vec::new(),
        }];
        // The line that closes a run says why the total is lower.
        let closing = without_a_slice(&ours);
        assert!(closing.contains("Linux crate tests"), "{closing}");
        assert!(closing.contains("lower for that alone"), "{closing}");
        assert_eq!(without_a_slice(&merged(counts(879, 1000))), "");
        // And the check does not call it a drop: it names what has not run.
        let v = compare(&ours, &merged(counts(881, 1000)), "main's report");
        let Verdict::Refused(m) = v else {
            panic!("{v:?}")
        };
        assert!(m.contains("has not run Linux crate tests"), "{m}");
    }

    #[test]
    fn a_drop_fails_with_both_numbers_and_a_next_step() {
        let v = compare(
            &merged(counts(870, 1000)),
            &merged(counts(877, 1000)),
            "main's run 7",
        );
        let Verdict::Dropped(m) = v else {
            panic!("{v:?}")
        };
        assert!(m.contains("87.0%") && m.contains("87.7%"), "{m}");
        assert!(m.contains("Next step"), "{m}");
    }

    #[test]
    fn a_platform_measured_for_the_first_time_starts_a_new_baseline_if_the_others_hold() {
        let with_windows = |total: Counts, linux: Counts| {
            let mut t = merged(total);
            t.platforms[0].total = linux;
            t.platforms
                .push(platform("windows", counts(876, 1000), true));
            t.platforms[2].total = counts(876, 1000);
            t
        };
        let before = |linux: Counts| {
            let mut t = merged(counts(884, 1000));
            t.platforms[0].total = linux;
            t
        };
        let v = compare(
            &with_windows(counts(879, 1000), counts(882, 1000)),
            &before(counts(882, 1000)),
            "x",
        );
        let Verdict::Held(said) = &v else {
            panic!("{v:?}")
        };
        assert!(
            said.contains("new baseline") && said.contains("windows"),
            "{said}"
        );
        // A platform that both measured and that fell is still a drop.
        let v = compare(
            &with_windows(counts(879, 1000), counts(870, 1000)),
            &before(counts(882, 1000)),
            "x",
        );
        let Verdict::Dropped(said) = &v else {
            panic!("{v:?}")
        };
        assert!(said.contains("on linux"), "{said}");
    }

    #[test]
    fn the_baseline_is_the_last_report_whose_slices_are_of_one_tree() {
        let stale = |total: Counts, gaps: usize| Totals {
            stale: (0..gaps)
                .map(|_| SliceGap {
                    platform: "linux".to_owned(),
                    layer: "cli".to_owned(),
                    parts: vec!["all".to_owned()],
                })
                .collect(),
            ..merged(total)
        };
        // Newest first: a report of two trees (9 stale slices, 182,584 lines
        // counted), then the whole report before it.
        let reports = vec![
            (stale(counts(161_797, 182_584), 9), "newest".to_owned()),
            (stale(counts(156_438, 177_449), 0), "whole".to_owned()),
            (stale(counts(150_000, 175_000), 0), "older".to_owned()),
        ];
        let Some((baseline, source)) = last_of_one_tree(reports) else {
            panic!("no whole report was chosen");
        };
        assert_eq!(source, "whole");
        // A whole report at 88.2% holds against it, where the mixed 88.6%
        // called it a drop.
        let now = merged(counts(157_268, 178_333));
        assert!(matches!(
            compare(&now, &baseline, &source),
            Verdict::Held(_)
        ));
        assert!(matches!(
            compare(&now, &stale(counts(161_797, 182_584), 9), "newest"),
            Verdict::Dropped(_)
        ));
        // Nothing but mixed reports: none is chosen, and the caller keeps
        // the newest.
        assert!(last_of_one_tree(vec![(stale(counts(1, 2), 1), "a".to_owned())]).is_none());
    }

    #[test]
    fn a_report_of_another_compiler_starts_a_new_baseline_above_the_floor() {
        let counted_by = |total: Counts, compiler: Option<&str>| Totals {
            compiler: compiler.map(str::to_owned),
            ..merged(total)
        };
        // The same compiler: a lower total is a drop, as ever.
        let v = compare(
            &counted_by(counts(884, 1000), Some("1.100.0")),
            &counted_by(counts(893, 1000), Some("1.100.0")),
            "x",
        );
        assert!(matches!(v, Verdict::Dropped(_)), "{v:?}");
        // Another compiler than main's, or main's report names none: the
        // lower total is a new baseline, and the message says why.
        for theirs in [Some("1.99.1"), None] {
            let v = compare(
                &counted_by(counts(884, 1000), Some("1.100.0")),
                &counted_by(counts(893, 1000), theirs),
                "x",
            );
            let Verdict::Held(said) = &v else {
                panic!("{v:?}");
            };
            assert!(said.contains("new baseline"), "{said}");
            assert!(said.contains("Rust 1.100.0"), "{said}");
        }
        // The floor holds whatever the compiler.
        let v = compare(
            &counted_by(counts(790, 1000), Some("1.100.0")),
            &counted_by(counts(893, 1000), Some("1.99.1")),
            "x",
        );
        assert!(!matches!(v, Verdict::Held(_)), "{v:?}");
        // A report that names no compiler is compared as before.
        let v = compare(&merged(counts(884, 1000)), &merged(counts(893, 1000)), "x");
        assert!(matches!(v, Verdict::Dropped(_)), "{v:?}");
    }

    #[test]
    fn same_or_higher_at_a_tenth_of_a_percent_holds() {
        // 87.71% and 87.69% both show as 87.7%.
        let v = compare(
            &merged(counts(8769, 10000)),
            &merged(counts(8771, 10000)),
            "x",
        );
        assert!(matches!(v, Verdict::Held(_)), "{v:?}");
        let v = compare(&merged(counts(900, 1000)), &merged(counts(877, 1000)), "x");
        assert!(matches!(v, Verdict::Held(_)), "{v:?}");
    }

    #[test]
    fn a_whole_report_at_the_floor_or_below_fails_whatever_main_had() {
        let v = compare(&merged(counts(800, 1000)), &merged(counts(700, 1000)), "x");
        assert!(
            matches!(&v, Verdict::Dropped(m) if m.contains("80.0%") && m.contains("above 80%") && m.contains("Next step")),
            "{v:?}"
        );
        let v = compare(&merged(counts(801, 1000)), &merged(counts(700, 1000)), "x");
        assert!(matches!(v, Verdict::Held(_)), "{v:?}");
    }

    #[test]
    fn a_report_without_a_layer_main_ran_is_not_compared() {
        let mut ours = merged(counts(10, 100));
        ours.platforms[0] = platform("linux", counts(10, 100), false);
        let v = compare(&ours, &merged(counts(99, 100)), "x");
        assert!(
            matches!(&v, Verdict::NotCompared(m) if m.contains("no Blackbox UI tests on linux") && m.contains("cargo xtask linux")),
            "{v:?}"
        );
    }

    #[test]
    fn a_report_missing_a_platform_is_not_compared() {
        let mut ours = merged(counts(10, 100));
        ours.platforms.remove(0);
        let v = compare(&ours, &merged(counts(99, 100)), "x");
        assert!(
            matches!(&v, Verdict::NotCompared(m) if m.contains("linux")),
            "{v:?}"
        );
    }

    /// Merges go on while a run measures `main` (item 390): a report whose
    /// slices are older than files merged since is compared as it stands,
    /// and the note names the slices and the commands that refresh them.
    #[test]
    fn a_report_with_stale_slices_is_compared_and_names_what_to_refresh() {
        let mut ours = merged(counts(990, 1000));
        ours.stale = vec![
            SliceGap {
                platform: "macos".into(),
                layer: "ui".into(),
                parts: vec!["editor".into(), "kern".into()],
            },
            SliceGap {
                platform: "macos".into(),
                layer: "cli".into(),
                parts: vec!["all".into()],
            },
        ];
        let v = compare(&ours, &merged(counts(10, 1000)), "x");
        assert!(matches!(v, Verdict::Held(_)), "{v:?}");
        let note = stale_note(&ours).unwrap();
        assert!(
            note.contains("macOS UI (2 scenarios: editor, kern)"),
            "{note}"
        );
        assert!(
            note.contains("`cargo xtask ui-macos editor kern` and `cargo xtask test --layer cli`"),
            "{note}"
        );
        assert_eq!(stale_note(&merged(counts(990, 1000))), None);
    }

    /// A report with a missing run is not the whole report. The check refuses
    /// it rather than passing with a note (a stale one passes with a note).
    #[test]
    fn a_report_missing_scenarios_is_refused() {
        let mut ours = merged(counts(990, 1000));
        ours.missing = vec![SliceGap {
            platform: "linux".into(),
            layer: "ui".into(),
            parts: vec!["about".into()],
        }];
        let v = compare(&ours, &merged(counts(10, 1000)), "x");
        assert!(
            matches!(&v, Verdict::Refused(m) if m.contains("Linux UI (1 scenario: about)") && m.contains("`cargo xtask linux`")),
            "{v:?}"
        );
    }

    #[test]
    fn refresh_commands_name_the_runner_of_each_slice() {
        assert_eq!(refresh_command("linux", "ui", &[]), "cargo xtask linux");
        assert_eq!(
            refresh_command("macos", "ui", &["a".into(), "b".into()]),
            "cargo xtask ui-macos a b"
        );
        let many: Vec<String> = (0..7).map(|i| format!("s{i}")).collect();
        assert_eq!(
            refresh_command("macos", "ui", &many),
            "cargo xtask ui-macos"
        );
        assert_eq!(
            refresh_command("macos", "crate", &[]),
            "cargo xtask test --layer crate"
        );
    }

    #[test]
    fn the_baseline_is_mains_newest_unexpired_artifact() {
        let listing = r#"{"total_count":4,"artifacts":[
            {"name":"coverage-baseline","expired":false,"created_at":"2026-10-01T10:00:00Z","workflow_run":{"id":11,"head_branch":"main"}},
            {"name":"coverage-baseline","expired":false,"created_at":"2026-10-03T10:00:00Z","workflow_run":{"id":12,"head_branch":"feature"}},
            {"name":"coverage-baseline","expired":true,"created_at":"2026-10-04T10:00:00Z","workflow_run":{"id":13,"head_branch":"main"}},
            {"name":"coverage-baseline","expired":false,"created_at":"2026-10-02T10:00:00Z","workflow_run":{"id":14,"head_branch":"main"}}
        ]}"#;
        assert_eq!(latest_main_run(listing).unwrap(), Some(14));
        assert_eq!(
            latest_main_run(r#"{"total_count":0,"artifacts":[]}"#).unwrap(),
            None
        );
        assert!(latest_main_run("not json").is_err());
    }

    #[test]
    fn totals_round_trip_through_json_and_old_baselines_still_read() {
        let t = merged(counts(3, 4));
        let text = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Totals>(&text).unwrap(), t);
        // main's baselines from before slices have no stale or missing lists.
        let old = r#"{"scope":"merged","total":{"lines_covered":1,"lines_count":2,"functions_covered":0,"functions_count":0},"platforms":[]}"#;
        assert!(
            serde_json::from_str::<Totals>(old)
                .unwrap()
                .stale
                .is_empty()
        );
    }

    #[test]
    fn only_this_platforms_workspace_sources_are_kept() {
        assert!(keep_file("macos", "crates/loveletter-font/src/lib.rs"));
        assert!(!keep_file("macos", "crates/loveletter-ui-gtk/src/main.rs"));
        assert!(keep_file("linux", "crates/loveletter-ui-gtk/src/main.rs"));
        assert!(!keep_file(
            "linux",
            "crates/loveletter-ui-driver/src/macos.rs"
        ));
        assert!(!keep_file("macos", "xtask/src/main.rs"));
        assert!(!keep_file("macos", "/Users/lume/.cargo/registry/src/x.rs"));
        // Windows counts its own app and its own half of the driver, and
        // the other two platforms leave those out.
        assert!(keep_file(
            "windows",
            "crates/loveletter-ui-windows/src/shell.rs"
        ));
        assert!(keep_file(
            "windows",
            "crates/loveletter-ui-driver/src/windows.rs"
        ));
        assert!(!keep_file(
            "windows",
            "crates/loveletter-ui-gtk/src/main.rs"
        ));
        assert!(!keep_file(
            "windows",
            "crates/loveletter-ui-macos/src/app.rs"
        ));
        assert!(!keep_file(
            "macos",
            "crates/loveletter-ui-windows/src/shell.rs"
        ));
        assert!(!keep_file(
            "linux",
            "crates/loveletter-ui-driver/src/windows.rs"
        ));
        // A file outside the workspace, as Windows names it.
        assert!(!keep_file(
            "windows",
            "C:\\Users\\loveletter\\.cargo\\registry\\src\\x\\lib.rs"
        ));
        // The bindings that a program writes are not what the tests cover.
        assert!(!keep_file(
            "windows",
            "crates/loveletter-ui-windows/src/bindings.rs"
        ));
        assert!(!keep_file("linux", "target-linux/debug/build/x/out/y.rs"));
    }

    #[test]
    fn cargo_messages_name_the_executables() {
        let messages = r#"{"reason":"compiler-artifact","target":{"name":"loveletter","kind":["bin"]},"profile":{"test":false},"executable":"/t/debug/loveletter","fresh":true}
{"reason":"compiler-artifact","target":{"name":"loveletter_font","kind":["lib"]},"profile":{"test":false},"executable":null}
{"reason":"compiler-artifact","target":{"name":"editor","kind":["test"]},"profile":{"test":true},"executable":"/t/debug/deps/editor-1a2b"}
{"reason":"build-finished","success":true}
not json"#;
        let b = parse_built(messages);
        assert_eq!(b.len(), 2);
        assert_eq!(
            (b[0].name.as_str(), b[0].kind.as_str(), b[0].test),
            ("loveletter", "bin", false)
        );
        assert_eq!(b[1].executable, PathBuf::from("/t/debug/deps/editor-1a2b"));
        assert!(b[1].test);
    }

    /// A workspace with one source file and two scenario files.
    fn workspace() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let p = root.path().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write("crates/a/src/lib.rs", "fn a() {\n    b();\n    c();\n}\n");
        write("tests/ui-blackbox/tests/editor.rs", "");
        write("tests/ui-blackbox/tests/kern.rs", "");
        root
    }

    fn slice(root: &Path, platform: &str, layer: &str, part: &str, run: &[u32]) -> Slice {
        let lcov: String = [1, 2, 3]
            .iter()
            .map(|n| format!("DA:{n},{}\n", u64::from(run.contains(n))))
            .collect();
        let t = Tracefile::parse(
            &format!("SF:crates/a/src/lib.rs\n{lcov}end_of_record\n"),
            "",
        );
        let sources = coverage_slices::snapshot_sources(root).unwrap();
        let stamp = Stamp {
            taken_at: coverage_slices::unix_now(),
            commit: "fc557a6".into(),
            dirty: false,
        };
        Slice::new((platform, layer, part), stamp, true, &t, &sources)
    }

    // A gate in a worktree must leave tests/coverage/ alone (AGENTS.md: a
    // worktree commits no report). The main checkout and a tree without git
    // keep the committed place.
    #[test]
    fn a_worktree_keeps_its_report_in_the_build_folder_and_tests_coverage_as_it_is() {
        let root = workspace();
        std::fs::write(
            root.path().join(".git"),
            "gitdir: /somewhere/loveletter/.git/worktrees/change\n",
        )
        .unwrap();
        assert!(is_worktree(root.path()));
        assert_eq!(report_home(root.path()), report_dir(root.path()));
        slice(root.path(), "macos", "cli", "cli", &[1, 2])
            .write(&slices_dir(root.path()))
            .unwrap();
        assemble(root.path()).unwrap();
        assert!(!committed_dir(root.path()).exists());
        assert!(report_dir(root.path()).join(coverage_pages::PAGE).is_file());
        assert!(report_dir(root.path()).join(COMMITTED_TOTALS).is_file());
        assert!(where_the_report_is(root.path()).contains("tests/coverage/ is left as it is"));

        let main = workspace();
        std::fs::create_dir(main.path().join(".git")).unwrap();
        assert!(!is_worktree(main.path()));
        assert_eq!(report_home(main.path()), committed_dir(main.path()));
        let copy = workspace();
        assert!(!is_worktree(copy.path()));
        assert_eq!(report_home(copy.path()), committed_dir(copy.path()));
    }

    #[test]
    fn a_passed_scenario_that_counted_nothing_of_its_app_is_blind_and_refused() {
        let root = workspace();
        let dir = slices_dir(root.path());
        std::fs::create_dir_all(root.path().join("crates/loveletter-ui-gtk/src")).unwrap();
        std::fs::write(
            root.path().join("crates/loveletter-ui-gtk/src/app.rs"),
            "fn a() {\n    b();\n}\n",
        )
        .unwrap();
        let sources = coverage_slices::snapshot_sources(root.path()).unwrap();
        let stamp = Stamp {
            taken_at: coverage_slices::unix_now(),
            commit: "fc557a6".into(),
            dirty: false,
        };
        // The scenario's own test binary counted, the app that it drove did not:
        // the app was built again before its profile was read.
        let blind = Tracefile::parse(
            "SF:crates/a/src/lib.rs\nDA:1,1\nDA:2,0\nDA:3,0\nend_of_record\nSF:crates/loveletter-ui-gtk/src/app.rs\nDA:1,0\nDA:2,0\nend_of_record\n",
            "",
        );
        Slice::new(
            ("linux", "ui", "editor"),
            stamp.clone(),
            true,
            &blind,
            &sources,
        )
        .write(&dir)
        .unwrap();
        let seeing = Tracefile::parse(
            "SF:crates/a/src/lib.rs\nDA:1,1\nDA:2,0\nDA:3,0\nend_of_record\nSF:crates/loveletter-ui-gtk/src/app.rs\nDA:1,1\nDA:2,0\nend_of_record\n",
            "",
        );
        Slice::new(("linux", "ui", "kern"), stamp, true, &seeing, &sources)
            .write(&dir)
            .unwrap();
        let totals = assemble(root.path()).unwrap();
        assert_eq!(
            totals.blind,
            [SliceGap {
                platform: "linux".into(),
                layer: "ui".into(),
                parts: vec!["editor".into()],
            }]
        );
        let verdict = compare(&totals, &totals, "main");
        assert!(
            matches!(&verdict, Verdict::Refused(m) if m.contains("counted no line of the app they drove (Linux UI (1 scenario: editor))") && m.contains("`cargo xtask linux`")),
            "{verdict:?}"
        );
        let index = std::fs::read_to_string(committed_dir(root.path()).join("index.html")).unwrap();
        assert!(
            index.contains("Blind slices:</strong> Linux UI (1 scenario: editor) passed"),
            "{index}"
        );
    }

    #[test]
    fn fresh_and_stale_slices_merge_and_the_stale_ones_are_named() {
        let root = workspace();
        let dir = slices_dir(root.path());
        slice(root.path(), "macos", "ui", "editor", &[1])
            .write(&dir)
            .unwrap();
        slice(root.path(), "linux", "cli", "all", &[2])
            .write(&dir)
            .unwrap();
        // A scenario file that is gone: its slice is left out.
        slice(root.path(), "macos", "ui", "removed", &[3])
            .write(&dir)
            .unwrap();
        let totals = assemble(root.path()).unwrap();
        assert_eq!(
            (totals.total.lines_covered, totals.total.lines_count),
            (2, 3)
        );
        assert!(totals.stale.is_empty());
        // What the whole report still lacks: the kern scenario on the Mac,
        // and every layer with no run at all on any platform (the report
        // covers all three, whatever slices there are).
        assert_eq!(
            totals.missing,
            [
                SliceGap {
                    platform: "linux".into(),
                    layer: "ui".into(),
                    parts: vec!["editor".into(), "kern".into()],
                },
                SliceGap {
                    platform: "linux".into(),
                    layer: "crate".into(),
                    parts: vec![],
                },
                SliceGap {
                    platform: "macos".into(),
                    layer: "ui".into(),
                    parts: vec!["kern".into()],
                },
                SliceGap {
                    platform: "macos".into(),
                    layer: "cli".into(),
                    parts: vec![],
                },
                SliceGap {
                    platform: "macos".into(),
                    layer: "crate".into(),
                    parts: vec![],
                },
                // Windows runs both fixture scenarios too, and none of its
                // layers has run.
                SliceGap {
                    platform: "windows".into(),
                    layer: "ui".into(),
                    parts: vec!["editor".into(), "kern".into()],
                },
                SliceGap {
                    platform: "windows".into(),
                    layer: "cli".into(),
                    parts: vec![],
                },
                SliceGap {
                    platform: "windows".into(),
                    layer: "crate".into(),
                    parts: vec![],
                },
            ]
        );
        let index = std::fs::read_to_string(committed_dir(root.path()).join("index.html")).unwrap();
        assert!(
            index.contains("All platforms: 66.7% of lines run"),
            "{index}"
        );
        assert!(
            index.contains("Not run yet:</strong> Linux UI (2 scenarios: editor, kern), Linux crate tests, macOS UI (1 scenario: kern), macOS CLI, macOS crate tests, Windows UI (2 scenarios: editor, kern), Windows CLI, Windows crate tests. Run them with <code>cargo xtask linux</code> and <code>cargo xtask ui-macos kern</code> and <code>cargo xtask test --layer cli</code> and <code>cargo xtask test --layer crate</code> and <code>cargo xtask ui-windows editor kern</code> and <code>cargo xtask windows</code>."),
            "{index}"
        );

        // The source changes; then the kern scenario runs on the new code.
        std::fs::write(
            root.path().join("crates/a/src/lib.rs"),
            "fn a() {\n    b();\n    c(); d();\n}\n",
        )
        .unwrap();
        slice(root.path(), "macos", "ui", "kern", &[3])
            .write(&dir)
            .unwrap();
        let totals = assemble(root.path()).unwrap();
        // Every slice still counts: lines 1, 2 and 3 ran somewhere. The kern
        // scenario is no longer missing; the layers that never ran still are.
        assert_eq!(totals.total.lines_covered, 3);
        assert!(
            !totals
                .missing
                .iter()
                .any(|g| g.platform == "macos" && g.layer == "ui"),
            "{:?}",
            totals.missing
        );
        // Two layers on each platform still have no run, and the Windows UI
        // layer has run none of the fixture scenarios.
        assert_eq!(totals.missing.len(), 7, "{:?}", totals.missing);
        assert_eq!(
            totals.stale,
            [
                SliceGap {
                    platform: "linux".into(),
                    layer: "cli".into(),
                    parts: vec!["all".into()],
                },
                SliceGap {
                    platform: "macos".into(),
                    layer: "ui".into(),
                    parts: vec!["editor".into()],
                },
            ]
        );
        let report = committed_dir(root.path());
        // One page holds the report, with its style inside it.
        let names: BTreeSet<String> = std::fs::read_dir(&report)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            BTreeSet::from(["index.html", "report.md", "totals.json"].map(str::to_owned))
        );
        let page = std::fs::read_to_string(report.join("index.html")).unwrap();
        assert!(page.contains("<style>\n"), "inline style");
        assert!(!page.contains("<link"), "no style sheet beside the page");
        assert!(
            page.contains("<details id=\"crates/a/src/lib.rs\">"),
            "{page}"
        );
        assert!(
            page.contains("macOS UI: 1 scenario taken before this file last changed"),
            "{page}"
        );
        assert!(
            page.contains("Linux CLI: its run taken before this file last changed"),
            "{page}"
        );
        let local = report_dir(root.path());
        let summary = std::fs::read_to_string(local.join("summary.md")).unwrap();
        assert!(
            summary.contains("`cargo xtask linux` and `cargo xtask ui-macos editor`"),
            "{summary}"
        );
        let saved = read_totals(&local.join("merged/totals.json")).unwrap();
        assert_eq!(saved, totals);
        // The committed copy of the totals is the baseline that a change is
        // compared with.
        assert_eq!(read_totals(&report.join(COMMITTED_TOTALS)).unwrap(), totals);
        let md = std::fs::read_to_string(report.join(COMMITTED_REPORT)).unwrap();
        assert!(md.contains("| `crates/a/src/lib.rs` |"), "{md}");
        assert!(matches!(compare(&saved, &saved, "x"), Verdict::Refused(_)));
        // The slices survive the report's rewrite.
        assert_eq!(coverage_slices::read_all(&dir).unwrap().len(), 4);
    }

    #[test]
    fn no_slices_says_which_commands_make_them() {
        let root = workspace();
        let e = assemble(root.path()).unwrap_err().to_string();
        assert!(e.contains("cargo xtask test"), "{e}");
    }

    fn scenario_run(passed: bool, step: Option<&str>) -> ScenarioRun {
        ScenarioRun {
            passed,
            failed_step: step.map(str::to_owned),
            failed_first: None,
            tests: Vec::new(),
            cpu: None,
            wall_seconds: 1.0,
        }
    }

    // Item 508: the run said "its last run took 1 min" of the Linux UI
    // layer, and after two whole runs of 42 and 19 minutes it still did.
    #[test]
    fn the_ui_layers_time_is_its_last_whole_run_end_to_end() {
        let root = tempfile::tempdir().unwrap();
        let last = || crate::timings::last_wall_seconds(root.path(), "linux", "ui");
        let scenario = |name: &str, wall_seconds: f64| {
            let run = ScenarioRun {
                wall_seconds,
                ..scenario_run(true, None)
            };
            (name.to_owned(), PathBuf::from(name), run)
        };
        let layer = |wall_seconds: f64| crate::timings::LayerTimes {
            layer: "ui".to_owned(),
            platform: "linux".to_owned(),
            wall_seconds,
            cpu_seconds: None,
            stamp: Stamp {
                taken_at: 0,
                commit: "abc1234".to_owned(),
                dirty: false,
            },
            tests: Vec::new(),
        };
        // What an older build left: one named scenario, kept as the layer.
        crate::timings::keep(root.path(), &layer(60.0)).unwrap();
        // A whole run: 180 scenarios of 34 s, six at a time, 19 minutes from
        // the first start to the last end. One of them failed and ran again
        // alone for a minute, which the 19 minutes hold already.
        let mut runs: Vec<_> = (0..180)
            .map(|at| scenario(&format!("s{at}"), 34.0))
            .collect();
        runs[7].2 = second_run(&runs[7].2, scenario("s7", 61.0).2);
        let wall = ui_layer_wall(Some(1140.0), &runs);
        assert_eq!(wall, 1140.0);
        // Where the scenarios run one after another, their times add up.
        assert_eq!(ui_layer_wall(None, &runs[..3]), 102.0);
        // The layer ends and its time is kept. The run may then end in a
        // later layer: nothing more is needed for the time to stand.
        crate::timings::keep_and_report(root.path(), layer(wall), true).unwrap();
        assert_eq!(last(), Some(1140.0));
        // A run of two named scenarios leaves it alone.
        let named = [scenario("s1", 30.0), scenario("s2", 31.0)];
        crate::timings::keep_and_report(
            root.path(),
            layer(ui_layer_wall(Some(40.0), &named)),
            false,
        )
        .unwrap();
        assert_eq!(last(), Some(1140.0));
    }

    // Item 507: `navigate` failed at one step in two whole runs, passed when
    // it ran again, and the layer was reported as passed with no word of it.
    #[test]
    fn a_second_run_that_passed_keeps_the_step_that_failed_first() {
        let step = "[navigate] step 26: ExpectValueContains(\"editor-view\", \"editor:l:\")";
        let first = scenario_run(false, Some(step));
        let again = second_run(&first, scenario_run(true, None));
        assert!(again.passed);
        assert_eq!(again.failed_first.as_deref(), Some(step));

        // A first run that named no step is still a first run that failed.
        let silent = second_run(&scenario_run(false, None), scenario_run(true, None));
        assert_eq!(silent.failed_first.as_deref(), Some(NO_STEP_NAMED));

        // A scenario that failed twice is a failure, with the second run's step.
        let twice = second_run(&first, scenario_run(false, Some("[navigate] step 3")));
        assert!(!twice.passed);
        assert_eq!(twice.failed_first, None);
        assert_eq!(twice.failed_step.as_deref(), Some("[navigate] step 3"));
    }

    #[test]
    fn every_platform_names_a_second_run_in_the_same_words() {
        assert_eq!(
            run_again_line("navigate", true, None),
            "coverage: navigate failed, and run again it passed: a fault that comes and goes, to look at"
        );
        assert_eq!(
            run_again_line("navigate", false, None),
            "coverage: navigate failed, and run again it failed again"
        );
        // Each line names the folder that keeps the first run (item 533).
        let here = os_tag();
        assert_eq!(
            run_again_line("navigate", true, Some(Place::CameAndWent)),
            format!(
                "coverage: navigate failed, and run again it passed: a fault that comes and goes, to look at; its first run is kept in target/coverage/came-and-went/{here}/navigate/"
            )
        );
        assert_eq!(
            run_again_line("navigate", false, Some(Place::Failed)),
            format!(
                "coverage: navigate failed, and run again it failed again; its first run is kept in target/coverage/failed/{here}/navigate/"
            )
        );
        assert_eq!(
            passed_only_when_run_again("linux", ["navigate", "kern"].into_iter()).as_deref(),
            Some(
                "coverage: passed only when run again: navigate (target/coverage/came-and-went/linux/navigate/), kern (target/coverage/came-and-went/linux/kern/)"
            )
        );
        assert_eq!(
            passed_only_when_run_again("linux", std::iter::empty()),
            None
        );
    }

    #[test]
    fn the_report_lists_the_scenarios_that_passed_only_when_run_again() {
        let root = workspace();
        let dir = slices_dir(root.path());
        let step = "[editor] step 26: ExpectValueContains(\"editor-view\", \"editor:l:\")";
        slice(root.path(), "linux", "ui", "editor", &[1, 2])
            .after_a_first_failure(Some(step.to_owned()))
            .write(&dir)
            .unwrap();
        slice(root.path(), "linux", "ui", "kern", &[1])
            .write(&dir)
            .unwrap();
        let totals = assemble(root.path()).unwrap();
        assert_eq!(
            totals.passed_again,
            [PassedAgain {
                platform: "linux".into(),
                scenario: "editor".into(),
                step: step.into(),
            }]
        );
        let report = std::fs::read_to_string(report_home(root.path()).join("report.md")).unwrap();
        assert!(
            report.contains("Passed only when run again: Linux `editor` ([editor] step 26:"),
            "{report}"
        );
        assert!(
            report.contains(
                "; where the run was made, its first run is kept in `target/coverage/came-and-went/linux/editor/`)"
            ),
            "{report}"
        );
        let page =
            std::fs::read_to_string(report_home(root.path()).join(coverage_pages::PAGE)).unwrap();
        assert!(
            page.contains("1 passed only when run again: editor"),
            "{page}"
        );
        let kept = read_totals(&report_home(root.path()).join(COMMITTED_TOTALS)).unwrap();
        assert_eq!(kept.passed_again, totals.passed_again);
        // The report is written anew after every run, and the folder that
        // it names is still there afterwards: the first Linux run of this
        // change lost its records to the report that followed it.
        let record = scenario_records::keep(
            &report_dir(root.path()),
            &scenario_records::FirstRun {
                platform: "linux",
                scenario: "editor",
                output: "the first run\n",
                app_log: None,
                step: Some(step),
                taken: "2026-11-27 19:35 UTC",
            },
        )
        .unwrap();
        scenario_records::after_the_second_run(&report_dir(root.path()), "linux", "editor", true)
            .unwrap();
        assemble(root.path()).unwrap();
        assert!(!record.exists());
        assert_eq!(
            std::fs::read_to_string(
                report_dir(root.path()).join("came-and-went/linux/editor/output.txt")
            )
            .unwrap(),
            "the first run\n"
        );

        // The scenario runs again and passes at once: its new slice takes
        // the old one's place, and the report no longer names it.
        slice(root.path(), "linux", "ui", "editor", &[1, 2])
            .write(&dir)
            .unwrap();
        let totals = assemble(root.path()).unwrap();
        assert!(totals.passed_again.is_empty());
        let text =
            std::fs::read_to_string(report_home(root.path()).join(COMMITTED_TOTALS)).unwrap();
        assert!(!text.contains("passed_again"), "{text}");
    }
}
