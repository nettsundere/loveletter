//! How long each test takes. Every test command keeps these times beside
//! the coverage report and prints them slowest first at the end of the run.
//! So a test that slowly gets slower is noticed on the run that made it
//! slow. Each layer keeps the times of its last run
//! (`target/coverage/timings/<layer>.json`), as the coverage slices do. The
//! table (`target/coverage/timings.md`) is assembled from every layer that
//! has times, each with its budget. A budget is the time that the layer took
//! on the owner's Mac when the budget was set, rounded up.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::coverage::report_dir;
use crate::coverage_slices::Stamp;

/// One test's time, as the test harness reported it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestTime {
    pub name: String,
    /// `ok`, `FAILED` or `ignored`.
    pub outcome: String,
    pub seconds: f64,
}

/// One layer's times from its last run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerTimes {
    pub layer: String,
    /// Where the layer ran (`macos`, `linux`). The Mac and the container
    /// keep their times apart, as the slices do. So a container run does
    /// not replace the Mac's run, and the Mac's budget does not apply to it.
    /// A run that was kept before this field existed counts as the Mac's.
    #[serde(default = "macos_platform")]
    pub platform: String,
    /// How long the layer's test commands took end to end, with the tests
    /// already built.
    pub wall_seconds: f64,
    /// The processor time (user and system) of the layer's test commands
    /// and of every process that they waited for, as the shell's `times`
    /// reports it. This shows what the work costs, whatever else the machine
    /// runs; the wall time does not. `None` for a run taken before this
    /// field was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_seconds: Option<f64>,
    pub stamp: Stamp,
    pub tests: Vec<TestTime>,
}

fn macos_platform() -> String {
    "macos".to_owned()
}

/// The processor seconds that a layer is allowed: user and system time of
/// the test commands and of every process that they waited for (see
/// [`LayerTimes::cpu_seconds`]). Each budget is 1.5 times what the layer took
/// on the owner's Mac (10 cores) on 2026-10-15, on a snapshot of a5a3474,
/// rounded up to the hundred:
///
/// - the CLI layer: 13,694 s of processor time (582 tests);
/// - the crate layer: 2,467 s (464 tests).
///
/// So the table marks a run that takes half again as long as these numbers.
///
/// The budget uses processor time, not wall time. Other workers' builds and
/// a VM kept the load average between 85 and 185 for both runs (never under
/// 8). At that load the wall time shows how busy the machine was, not what
/// the tests cost. The CLI layer took 4,007 s end to end in one run and
/// 4,947 s in the next; the crate layer took 863 s and 754 s. Processor time
/// varies far less with load. A crowded machine still adds some, because
/// cores shared with other work run slower, so a quiet run stays under these
/// budgets. The table marks a layer that is over its budget. The budget
/// changes when a layer's cost is understood, not when a test goes over it.
/// The UI layers run one scenario at a time in a VM or a container and have
/// no budget yet.
pub fn budget_seconds(platform: &str, layer: &str) -> Option<f64> {
    // The budgets were set on the Mac, and the container's processors are
    // not the Mac's. So the container's runs are reported but not checked
    // against a budget, until a quiet run there sets a budget of its own.
    if platform != "macos" {
        return None;
    }
    match layer {
        "cli" => Some(BUDGET_CLI),
        "crate" => Some(BUDGET_CRATE),
        _ => None,
    }
}

const BUDGET_CLI: f64 = 20_600.0;
const BUDGET_CRATE: f64 = 3_800.0;

/// What a layer's budget says about a run: within it, over it by so many
/// seconds, or not judged at all.
enum Budget {
    Within(f64),
    Over {
        budget: f64,
        by: f64,
    },
    /// The run kept no processor time, so there is nothing to compare: the
    /// budgets are processor seconds, and a wall time would pass any of them
    /// on a machine with ten cores.
    NotJudged(f64),
    None,
}

/// How `times` stands against its layer's budget. Only processor time is
/// compared: a run kept before processor time was recorded, or whose `times`
/// line could not be read, is reported as not judged.
fn against_budget(times: &LayerTimes) -> Budget {
    let Some(budget) = budget_seconds(&times.platform, &times.layer) else {
        return Budget::None;
    };
    match times.cpu_seconds {
        Some(cpu) if cpu > budget => Budget::Over {
            budget,
            by: cpu - budget,
        },
        Some(_) => Budget::Within(budget),
        None => Budget::NotJudged(budget),
    }
}

/// The harness flags that make it print every test's time after its result
/// (`test a::b ... ok <1.234s>`). The flags are unstable in the harness. It
/// accepts them on stable when `RUSTC_BOOTSTRAP` is set in its environment,
/// as it is for the instrumented build (see `coverage::run_tests`).
pub const HARNESS_FLAGS: [&str; 3] = ["-Z", "unstable-options", "--report-time"];

/// The line that the shell prints before its `times`, so that the processor
/// time can be told apart from the tests' own output.
pub(crate) const CPU_MARK: &str = "loveletter-xtask-cpu";

/// The same command, run so that its processor time can be read at its
/// end. On Unix it runs under `sh`, whose `times` prints the time of the
/// shell's children after [`CPU_MARK`]. Windows has no such shell, so the
/// command runs as it is there, and the processor time stays unknown.
pub(crate) fn under_the_shell(command: &Command) -> Command {
    let mut wrapped = if cfg!(windows) {
        let mut plain = Command::new(command.get_program());
        plain.args(command.get_args());
        plain
    } else {
        let mut shell = Command::new("sh");
        shell
            .arg("-c")
            .arg(format!(r#""$@"; s=$?; echo {CPU_MARK}; times; exit $s"#))
            .arg("sh")
            .arg(command.get_program())
            .args(command.get_args());
        shell
    };
    if let Some(dir) = command.get_current_dir() {
        wrapped.current_dir(dir);
    }
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => wrapped.env(key, value),
            None => wrapped.env_remove(key),
        };
    }
    wrapped
}

/// Run a `cargo test` command and pass every line of its output through as
/// it comes. Keep what the harness reported:
///
/// - whether every test passed;
/// - each test's time;
/// - the processor time of the command and of every process it waited for.
///
/// The command runs under `sh`, whose `times` reports that processor time
/// when it ends. This is a safe way to read what `getrusage` keeps for the
/// children. The time is `None` when the shell's line cannot be parsed.
/// `label` names the run in its progress lines (`the cli layer on linux`).
/// What [`run_cargo_test`] learned: whether the tests passed, their times,
/// the processor time, and the first failed step of a UI scenario.
pub type CargoTestRun = (bool, Vec<TestTime>, Option<f64>, Option<String>);

/// The line that says why a UI scenario failed: the first that names a step
/// (`[held_arrow] step 5: AwaitValue(…): … after 180s, expected …`). The run
/// prints it among a thousand lines of the accessibility tree, and its
/// closing line repeats it, so that a reader of the end knows what failed.
pub fn failed_step(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with('[') && l.contains("] step "))
        .map(str::to_owned)
}

pub fn run_cargo_test(command: Command, label: &str) -> Result<CargoTestRun> {
    run_cargo_test_into(command, label, None, None).map(|(run, _)| run)
}

/// The two files that keep what a command printed, as it comes: its
/// standard output and its error output.
pub struct Kept<'a> {
    pub output: &'a Path,
    pub errors: &'a Path,
}

/// A limit on the time of one UI scenario in a run of scenarios one after
/// another, with a line while it runs (see `running_scenarios`).
pub struct Clock<'a> {
    /// The longest that the command may run.
    pub limit: std::time::Duration,
    /// How often `still_running` is called.
    pub every: std::time::Duration,
    /// Called every `every` with the time since the start and the test
    /// that runs, when the harness has named one.
    pub still_running: &'a (dyn Fn(std::time::Duration, Option<&str>) + Sync),
}

/// A command that its [`Clock`] ended at the limit.
#[derive(Debug, Clone, PartialEq)]
pub struct AtTheLimit {
    /// How long it ran.
    pub ran: std::time::Duration,
    /// The test that it was in, when the harness had named one.
    pub running: Option<String>,
}

/// [`run_cargo_test`], and with `kept` every line is also written to a file
/// as it comes: the standard output to one, the error output to another.
/// The lines still pass through to the terminal. A UI scenario that fails
/// then leaves its run on the disk, where a second run does not scroll it
/// away (see `scenario_records`). A file that cannot be written is said
/// once, and the command runs all the same.
///
/// With `clock`, a command that runs past the limit is ended with every
/// process that it started, the app among them, and the second value
/// says so.
pub fn run_cargo_test_into(
    command: Command,
    label: &str,
    kept: Option<&Kept<'_>>,
    clock: Option<&Clock<'_>>,
) -> Result<(CargoTestRun, Option<AtTheLimit>)> {
    use std::io::{Read, Write};
    let create = |path: &Path| match std::fs::File::create(path) {
        Ok(file) => Some(file),
        Err(e) => {
            eprintln!(
                "coverage: {label}: its output is not kept in {} ({e})",
                path.display()
            );
            None
        }
    };
    let mut output = kept.and_then(|kept| create(kept.output));
    let errors = kept.and_then(|kept| create(kept.errors));
    let mut wrapped = under_the_shell(&command);
    let mut child = wrapped
        .stdout(Stdio::piped())
        .stderr(if errors.is_some() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .spawn()
        .context("cargo did not start")?;
    // The error output is read beside the standard output, so that neither
    // waits for the other.
    let errors_read = child.stderr.take().zip(errors).map(|(err, mut file)| {
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(|line| line.ok()) {
                eprintln!("{line}");
                let _ = writeln!(file, "{line}");
            }
        })
    });
    let mut times = Vec::new();
    let mut step = None;
    let mut after_mark: Vec<String> = Vec::new();
    let mut marked = false;
    let mut progress = Progress {
        label: label.to_owned(),
        ..Progress::default()
    };
    // The test that runs, for the clock's lines. The harness prints
    // `test <name> ... ` when a test starts and the rest of the line when
    // it ends, so the name stands in a line that has not ended yet.
    let running: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let finished = std::sync::atomic::AtomicBool::new(false);
    let at_the_limit: std::sync::Mutex<Option<AtTheLimit>> = std::sync::Mutex::new(None);
    let pid = child.id();
    let stdout = child.stdout.take();
    let read: Result<()> = std::thread::scope(|scope| {
        if let Some(clock) = clock {
            let (running, finished, at_the_limit) = (&running, &finished, &at_the_limit);
            scope.spawn(move || {
                let started = std::time::Instant::now();
                let mut said = 0;
                while !finished.load(std::sync::atomic::Ordering::Relaxed) {
                    let elapsed = started.elapsed();
                    let test = running.lock().ok().and_then(|test| test.clone());
                    if elapsed >= clock.limit {
                        if let Ok(mut ended) = at_the_limit.lock() {
                            *ended = Some(AtTheLimit {
                                ran: elapsed,
                                running: test,
                            });
                        }
                        end_what_it_started(pid, false);
                        // A process that held the output open and was
                        // not ended keeps the reading waiting: once more,
                        // the shell itself with them.
                        let since = std::time::Instant::now();
                        while !finished.load(std::sync::atomic::Ordering::Relaxed) {
                            if since.elapsed() >= ENDED_AGAIN_AFTER {
                                end_what_it_started(pid, true);
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(200));
                        }
                        return;
                    }
                    let due = elapsed.as_millis() / clock.every.as_millis().max(1);
                    if due > said {
                        said = due;
                        (clock.still_running)(elapsed, test.as_deref());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            });
        }
        let mut take = |line: &str| {
            if marked {
                after_mark.push(line.to_owned());
                return;
            }
            // A program that was ended in a test leaves `test <name> ... `
            // without its end of line, and the mark follows on that line.
            let line = match line.strip_suffix(CPU_MARK) {
                Some(before) => {
                    marked = true;
                    if before.is_empty() {
                        return;
                    }
                    before
                }
                None => line,
            };
            println!("{line}");
            if let Some(file) = output.as_mut() {
                let _ = writeln!(file, "{line}");
            }
            if step.is_none() {
                step = failed_step(line);
            }
            if line.starts_with("test ")
                && line.contains(" ...")
                && let Ok(mut test) = running.lock()
            {
                *test = crate::running_scenarios::test_running(line);
            }
            let finished = parse_line(line);
            if let Some(said) = progress.read(line, finished.is_some()) {
                eprintln!("{said}");
            }
            times.extend(finished);
        };
        if let Some(mut out) = stdout {
            let mut pending: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = match out.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        finished.store(true, std::sync::atomic::Ordering::Relaxed);
                        return Err(e.into());
                    }
                };
                pending.extend_from_slice(&chunk[..n]);
                while let Some(end) = pending.iter().position(|b| *b == b'\n') {
                    let whole: Vec<u8> = pending.drain(..=end).collect();
                    let text = String::from_utf8_lossy(&whole[..end]);
                    take(text.trim_end_matches('\r'));
                }
                // A test that started and has not ended yet.
                if pending.starts_with(b"test ")
                    && let Ok(mut test) = running.lock()
                {
                    *test =
                        crate::running_scenarios::test_running(&String::from_utf8_lossy(&pending));
                }
            }
            if !pending.is_empty() {
                take(String::from_utf8_lossy(&pending).trim_end_matches('\r'));
            }
        }
        finished.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    });
    let status = child.wait()?;
    read?;
    if let Some(reader) = errors_read {
        let _ = reader.join();
    }
    // `times` prints the shell's own time, then its children's.
    let cpu = after_mark.get(1).and_then(|l| parse_times(l));
    let step = step.filter(|_| !status.success());
    let ended = at_the_limit.into_inner().ok().flatten();
    Ok(((status.success(), times, cpu, step), ended))
}

/// How long a command that its clock ended may take to close its output
/// before the clock ends it again, with the shell around it.
const ENDED_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

/// End every process that the process `pid` started, and their own, at
/// once; with `itself`, `pid` too. On Unix `pid` is the shell that reports
/// the processor time (`under_the_shell`), which then ends by itself and
/// still reports it. Windows has no such shell, so `taskkill` ends `pid`
/// with its tree.
fn end_what_it_started(pid: u32, itself: bool) {
    let quiet = |command: &mut Command| {
        let _ = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    };
    if cfg!(windows) {
        quiet(
            Command::new("taskkill")
                .args(["/T", "/F", "/PID"])
                .arg(pid.to_string()),
        );
        return;
    }
    let mut started = descendants(&process_parents(), pid);
    if itself {
        started.push(pid);
    }
    if started.is_empty() {
        return;
    }
    let pids: Vec<String> = started.iter().map(u32::to_string).collect();
    // The shell's own `kill` takes several process ids in every shell.
    quiet(
        Command::new("sh")
            .arg("-c")
            .arg(format!("kill -KILL {}", pids.join(" "))),
    );
}

/// Every process with its parent, as (process, parent). Linux keeps them
/// in `/proc`, where a container may have no `ps`; macOS answers `ps`.
fn process_parents() -> Vec<(u32, u32)> {
    if let Ok(entries) = std::fs::read_dir("/proc") {
        return entries
            .flatten()
            .filter_map(|entry| {
                let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
                Some((pid, parent_in_stat(&stat)?))
            })
            .collect();
    }
    Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .output()
        .map(|out| parents_from_ps(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or_default()
}

/// The parent's process id in a line of `/proc/<pid>/stat`: the second
/// field after the program's name, which stands in brackets and may hold
/// spaces and brackets of its own.
fn parent_in_stat(stat: &str) -> Option<u32> {
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(1)?.parse().ok()
}

/// The pairs (process, parent) of what `ps -A -o pid= -o ppid=` printed.
fn parents_from_ps(ps: &str) -> Vec<(u32, u32)> {
    ps.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect()
}

/// The processes that `root` started, and the ones that those started, to
/// the end of the tree.
fn descendants(parents: &[(u32, u32)], root: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let mut next = vec![root];
    while let Some(parent) = next.pop() {
        for (pid, of) in parents {
            if *of == parent && *pid != root && !found.contains(pid) {
                found.push(*pid);
                next.push(*pid);
            }
        }
    }
    found
}

/// How far a test program has got, for a line at every tenth of its tests.
/// A layer that runs one large program (the CLI tests, three hours in the
/// Windows VM) otherwise said nothing between its first line and its last.
///
/// The line names the run and the size of the program: two layers run side
/// by side, and a line that said only "351 of 388 tests of this program"
/// read, forty minutes later, as a run that stood still (2026-11-22).
#[derive(Default)]
struct Progress {
    label: String,
    began: Option<std::time::Instant>,
    total: usize,
    done: usize,
}

/// Programs with fewer tests than this end too soon to need a line.
const PROGRESS_FROM: usize = 100;

impl Progress {
    /// Take one line of the harness, and return the line to say when the
    /// program has passed another tenth of its tests.
    fn read(&mut self, line: &str, finished: bool) -> Option<String> {
        // The harness names a test that runs long. Between the tenths, and
        // in a program too small for them, it is the one sign of what the
        // layer waits on: on 2026-11-23 the crate layer went silent for six
        // minutes after "about 0 min left", while it ran its other programs.
        if let Some(test) = line
            .strip_prefix("test ")
            .and_then(|rest| rest.strip_suffix(" has been running for over 60 seconds"))
        {
            return Some(format!(
                "coverage: {}: {test} has run for over a minute",
                self.label
            ));
        }
        if let Some(count) = line
            .strip_prefix("running ")
            .and_then(|rest| rest.strip_suffix(" tests"))
            .and_then(|n| n.parse().ok())
        {
            *self = Progress {
                label: std::mem::take(&mut self.label),
                began: Some(std::time::Instant::now()),
                total: count,
                done: 0,
            };
            return None;
        }
        if !finished || self.total < PROGRESS_FROM {
            return None;
        }
        self.done += 1;
        let tenth = self.total.div_ceil(10);
        if !self.done.is_multiple_of(tenth) || self.done == self.total {
            return None;
        }
        let minutes = self.began.map_or(0.0, |b| b.elapsed().as_secs_f64() / 60.0);
        let left = minutes * (self.total - self.done) as f64 / self.done as f64;
        Some(format!(
            "coverage: {}: {} of the {} tests of one program, {minutes:.0} min so far, about {left:.0} min left in it",
            self.label, self.done, self.total
        ))
    }
}

/// What [`run_command_into`] learned from a command that ended.
pub struct Captured {
    /// Whether the command ended with success.
    pub exited_well: bool,
    /// Each test's time, as the harness reported it.
    pub tests: Vec<TestTime>,
    /// The processor time of the command and of every process that it
    /// waited for. None when the shell's line cannot be parsed.
    pub cpu: Option<f64>,
    /// What the command wrote to its standard output.
    pub printed: String,
    /// Whether this run ended the command itself, because it ran past
    /// `give_up_after`.
    pub ended_from_outside: bool,
}

/// Run a `Command` and send its output to the file `output` as it comes,
/// instead of streaming it. A parallel runner can then print each command's
/// lines as one block when the command has ended, and a run that is stopped
/// before that still finds in the file what the command had printed.
///
/// While the command runs, `still_running` is called once every `every`
/// with the time since the start. A command that still runs after
/// `give_up_after` is ended with every process that it started.
pub fn run_command_into(
    command: Command,
    output: &Path,
    every: std::time::Duration,
    give_up_after: std::time::Duration,
    mut still_running: impl FnMut(std::time::Duration),
) -> Result<Captured> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(output)
        .with_context(|| format!("cannot write {}", output.display()))?;
    let mut wrapped = under_the_shell(&command);
    wrapped
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file);
    // A group of its own, so that the command can be ended with everything
    // that it started.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut wrapped, 0);
    let mut child = wrapped.spawn().context("the command did not start")?;
    let started = std::time::Instant::now();
    let mut said = 0;
    let mut ended_from_outside = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let elapsed = started.elapsed();
        if elapsed >= give_up_after {
            ended_from_outside = true;
            end_with_its_group(&mut child);
            break child.wait()?;
        }
        let due = elapsed.as_millis() / every.as_millis().max(1);
        if due > said {
            said = due;
            still_running(elapsed);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    let written = std::fs::read(output).unwrap_or_default();
    let (printed, tests, cpu) = read_captured(&String::from_utf8_lossy(&written));
    Ok(Captured {
        exited_well: status.success(),
        tests,
        cpu,
        printed,
        ended_from_outside,
    })
}

/// End `child` and, on Unix, every process of the group that it leads. The
/// shell's own `kill` takes the group as a negative number in every shell;
/// the `kill` programs differ in how they read one.
fn end_with_its_group(child: &mut std::process::Child) {
    if cfg!(unix) {
        let _ = Command::new("sh")
            .arg("-c")
            .arg(format!("kill -KILL -{}", child.id()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Take apart what a command under the shell wrote: its own lines, each
/// test's time among them, and the processor time after [`CPU_MARK`]. A
/// test binary that was ended in a test leaves `test <name> ... ` without
/// its end of line, and the mark then follows on the same line.
fn read_captured(written: &str) -> (String, Vec<TestTime>, Option<f64>) {
    let mut times = Vec::new();
    let mut after_mark: Vec<&str> = Vec::new();
    let mut marked = false;
    let mut printed = String::new();
    for line in written.lines() {
        if marked {
            after_mark.push(line);
            continue;
        }
        let line = match line.strip_suffix(CPU_MARK) {
            Some(before) => {
                marked = true;
                if before.is_empty() {
                    continue;
                }
                before
            }
            None => line,
        };
        printed.push_str(line);
        printed.push('\n');
        times.extend(parse_line(line));
    }
    let cpu = after_mark.get(1).and_then(|l| parse_times(l));
    (printed, times, cpu)
}

/// The user and system time of one line of the shell's `times`
/// (`1m2.345s 0m6.789s`), added up, in seconds.
pub(crate) fn parse_times(line: &str) -> Option<f64> {
    let seconds = |t: &str| -> Option<f64> {
        let (m, s) = t.strip_suffix('s')?.split_once('m')?;
        Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?)
    };
    let mut parts = line.split_whitespace();
    Some(seconds(parts.next()?)? + seconds(parts.next()?)?)
}

/// One harness line with a time: `test <name> ... ok <1.234s>`.
fn parse_line(line: &str) -> Option<TestTime> {
    let rest = line.strip_prefix("test ")?;
    let (name, rest) = rest.split_once(" ... ")?;
    let (outcome, time) = rest.rsplit_once(" <")?;
    let seconds: f64 = time.strip_suffix("s>")?.parse().ok()?;
    let outcome = if outcome.starts_with("ignored") {
        "ignored"
    } else {
        outcome
    };
    Some(TestTime {
        name: name.to_owned(),
        outcome: outcome.to_owned(),
        seconds,
    })
}

/// When a run was taken (UTC, to the minute) and from which tree.
pub fn describe(stamp: &Stamp) -> String {
    let tree = match (stamp.commit.is_empty(), stamp.dirty) {
        (true, _) => String::new(),
        (false, true) => format!(" from {} with changes", stamp.commit),
        (false, false) => format!(" from {}", stamp.commit),
    };
    format!("{}{tree}", utc_minute(stamp.taken_at))
}

/// A unix time as `YYYY-MM-DD HH:MM UTC`. A page kept in git shows when a
/// run was taken in this form, because a reader might see "3 h ago" a month
/// later.
pub fn utc_minute(taken_at: u64) -> String {
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let days = i64::try_from(taken_at / 86_400).unwrap_or(0);
    let secs = taken_at % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60
    )
}

fn timings_dir(root: &Path) -> PathBuf {
    report_dir(root).join("timings")
}

/// Keep a layer's times, in place of its earlier run's on the same
/// platform (`timings/<platform>/<layer>.json`).
pub fn keep(root: &Path, times: &LayerTimes) -> Result<()> {
    let dir = timings_dir(root).join(&times.platform);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", times.layer));
    std::fs::write(&path, serde_json::to_string_pretty(times)?)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// Where each UI scenario's last time on `platform` is kept.
pub fn scenario_times_path(root: &Path, platform: &str) -> PathBuf {
    timings_dir(root).join(platform).join("ui-scenarios.json")
}

/// How long each UI scenario took when it last ran on `platform`, in
/// seconds. A run of a few scenarios updates theirs and keeps the rest, so
/// one scenario run alone does not stand for the whole layer.
pub fn scenario_times(root: &Path, platform: &str) -> BTreeMap<String, f64> {
    std::fs::read_to_string(scenario_times_path(root, platform))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Keep the time of each scenario that ran, beside the others' last times.
pub fn keep_scenario_times(
    root: &Path,
    platform: &str,
    ran: impl IntoIterator<Item = (String, f64)>,
) -> Result<()> {
    let mut times = scenario_times(root, platform);
    times.extend(ran);
    let path = scenario_times_path(root, platform);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(&times)?)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// The minutes that the scenarios `left` will take, one after another, by
/// their last times. A scenario that has no time yet counts as the median of
/// the known ones. `None` when no scenario has a time.
pub fn minutes_left(last: &BTreeMap<String, f64>, left: &[String]) -> Option<f64> {
    let mut known: Vec<f64> = last.values().copied().collect();
    if known.is_empty() {
        return None;
    }
    known.sort_by(f64::total_cmp);
    let median = known[known.len() / 2];
    let seconds: f64 = left
        .iter()
        .map(|name| last.get(name).copied().unwrap_or(median))
        .sum();
    Some(seconds / 60.0)
}

/// The line that says a layer waits on its slowest test: when that one test
/// takes more than half the layer's time end to end, the cores sit idle
/// behind it, and a faster test anywhere else changes nothing (AGENTS.md's
/// step 4: wall time against processor time). On 2026-11-23 the README test
/// took 1,064 of the macOS CLI layer's 1,419 s, and only a ranking made by
/// hand said so.
fn waits_on(wall_seconds: f64, slowest: Option<&TestTime>) -> Option<String> {
    let slowest = slowest?;
    (wall_seconds > 0.0 && slowest.seconds > wall_seconds / 2.0).then(|| {
        format!(
            "The layer waits on its slowest test: `{}` takes {:.0} of its {:.0} s ({:.0}%), while the other tests finish beside it. Split that test to shorten the layer.",
            slowest.name,
            slowest.seconds,
            wall_seconds,
            100.0 * slowest.seconds / wall_seconds
        )
    })
}

/// How long, end to end, the last run of `layer` on `platform` took, in
/// seconds; `None` when it has not run there.
pub fn last_wall_seconds(root: &Path, platform: &str, layer: &str) -> Option<f64> {
    layers(root)
        .ok()?
        .into_iter()
        .find(|times| times.platform == platform && times.layer == layer)
        .map(|times| times.wall_seconds)
}

/// Every layer's last run on every platform: `timings/<platform>/<layer>.json`.
/// Also a file at `timings/<layer>.json` that a run left before the
/// platforms were kept apart; it counts as the Mac's.
fn layers(root: &Path) -> Result<Vec<LayerTimes>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(timings_dir(root)) else {
        return Ok(out);
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            for inner in std::fs::read_dir(&path)? {
                files.push(inner?.path());
            }
        } else {
            files.push(path);
        }
    }
    for path in files {
        // Each scenario's last time sits beside the layers' times, in a file
        // of its own shape (see `scenario_times`).
        let scenario_file = path
            .file_name()
            .is_some_and(|name| name == "ui-scenarios.json");
        if path.extension().is_some_and(|e| e == "json") && !scenario_file {
            let text = std::fs::read_to_string(&path)?;
            out.push(
                serde_json::from_str(&text)
                    .with_context(|| format!("{} is not a layer's times", path.display()))?,
            );
        }
    }
    out.sort_by_key(|l| {
        (
            l.platform != "macos",
            l.platform.clone(),
            crate::coverage::LAYERS
                .iter()
                .position(|k| k.tag == l.layer),
        )
    });
    Ok(out)
}

/// Assemble `target/coverage/timings.md` from every layer's last run.
/// Return its path, and the ten slowest tests across the layers as a table
/// to print.
pub fn write_table(root: &Path) -> Result<(PathBuf, String)> {
    let layers = layers(root)?;
    let path = report_dir(root).join("timings.md");
    if layers.is_empty() {
        return Ok((path, String::new()));
    }
    let mut md = String::from(
        "# Test times\n\nEach layer's last run, slowest test first; refreshed by the test \
         command that ran the layer (`cargo xtask test`, `cargo xtask ui-macos`, \
         `cargo xtask linux`). A layer's budget is in processor seconds, half as \
         much again as it took when the budget was set, so other work on the \
         machine does not move it: over it, find the test that crept, not a \
         bigger number.\n",
    );
    let mut all: Vec<(&str, &TestTime)> = Vec::new();
    for layer in &layers {
        let title = crate::coverage::LAYERS
            .iter()
            .find(|l| l.tag == layer.layer)
            .map_or(layer.layer.as_str(), |l| l.title);
        let budget = match against_budget(layer) {
            Budget::Over { budget, by } => format!("budget {budget:.0} s, OVER by {by:.0} s"),
            Budget::Within(b) => format!("budget {b:.0} s"),
            Budget::NotJudged(b) => format!("budget {b:.0} s, not judged"),
            Budget::None => "no budget".to_owned(),
        };
        let cpu = match layer.cpu_seconds {
            Some(c) => format!("{c:.0} s of processor"),
            None => "processor time not recorded".to_owned(),
        };
        md.push_str(&format!(
            "\n## {title} on {}: {} tests, {:.0} s end to end, {cpu} ({budget}), taken {}\n\n| s | test | outcome |\n|--:|---|---|\n",
            layer.platform,
            layer.tests.len(),
            layer.wall_seconds,
            describe(&layer.stamp),
        ));
        let mut tests: Vec<&TestTime> = layer.tests.iter().collect();
        tests.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
        if let Some(line) = waits_on(layer.wall_seconds, tests.first().copied()) {
            // The table follows the line, so the line goes before its header.
            let at = md.rfind("\n| s | test | outcome |").unwrap_or(md.len());
            md.insert_str(at, &format!("\n{line}\n"));
        }
        for t in &tests {
            md.push_str(&format!(
                "| {:.1} | {} | {} |\n",
                t.seconds, t.name, t.outcome
            ));
            all.push((layer.layer.as_str(), t));
        }
    }
    all.sort_by(|a, b| b.1.seconds.total_cmp(&a.1.seconds));
    let mut top = String::new();
    for (layer, t) in all.iter().take(10) {
        top.push_str(&format!("{:8.1} s  {layer:5}  {}\n", t.seconds, t.name));
    }
    std::fs::create_dir_all(report_dir(root))?;
    std::fs::write(&path, md).with_context(|| format!("cannot write {}", path.display()))?;
    Ok((path, top))
}

/// The same times as a section of the committed report's page, so that a
/// person can read from git how the tests went, beside the coverage. Empty
/// when no layer has kept its times.
pub fn tests_section(root: &Path) -> Result<String> {
    Ok(tests_html(&layers(root)?))
}

/// Every layer's last run on every platform. For each layer the section
/// shows its count of tests, its time, its processor time and whether it
/// kept its budget. Under that it lists each test slowest first with its
/// outcome, and marks a failed test. A layer with a failed test is open;
/// the others open with a click on their title.
fn tests_html(layers: &[LayerTimes]) -> String {
    use crate::coverage_pages::escape;
    if layers.is_empty() {
        return String::new();
    }
    let mut body = String::from(
        "<p>Each layer's last run on each platform, slowest test first. The test command that \
         ran a layer refreshes it: <code>cargo xtask test</code>, <code>cargo xtask ui-macos</code> \
         or <code>cargo xtask linux</code>. A layer's budget is in processor seconds: half as much \
         again as the layer took when the budget was set.</p>\n",
    );
    for layer in layers {
        let title = crate::coverage::LAYERS
            .iter()
            .find(|l| l.tag == layer.layer)
            .map_or(layer.layer.as_str(), |l| l.title);
        let budget = match against_budget(layer) {
            Budget::Over { budget, by } => {
                format!("budget {budget:.0} s, <span class=stale>over by {by:.0} s</span>")
            }
            Budget::Within(b) => format!("budget {b:.0} s"),
            Budget::NotJudged(b) => {
                format!("budget {b:.0} s, <span class=stale>not judged</span>")
            }
            Budget::None => "no budget".to_owned(),
        };
        let cpu = match layer.cpu_seconds {
            Some(c) => format!("{c:.0} s of processor"),
            None => "processor time not recorded".to_owned(),
        };
        let failed = layer
            .tests
            .iter()
            .filter(|t| t.outcome != "ok" && t.outcome != "ignored")
            .count();
        body.push_str(&format!(
            "<details{}><summary><h3>{} on {}</h3>: {} tests{}, {:.0} s end to end, {cpu} ({budget}), taken {}.</summary>\n",
            if failed > 0 { " open" } else { "" },
            escape(title),
            escape(crate::coverage_pages::platform_name(&layer.platform)),
            layer.tests.len(),
            if failed > 0 {
                format!(", <span class=stale>{failed} failed</span>")
            } else {
                String::new()
            },
            layer.wall_seconds,
            escape(&describe(&layer.stamp)),
        ));
        let mut tests: Vec<&TestTime> = layer.tests.iter().collect();
        tests.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
        body.push_str(
            "<div class=scroll><table>\n<thead><tr><th scope=col class=num>s</th><th scope=col>Test</th><th scope=col>Outcome</th></tr></thead>\n<tbody>\n",
        );
        for t in &tests {
            let outcome = if t.outcome == "ok" || t.outcome == "ignored" {
                escape(&t.outcome)
            } else {
                format!("<span class=stale>{}</span>", escape(&t.outcome))
            };
            body.push_str(&format!(
                "<tr><td class=num>{:.1}</td><td><code>{}</code></td><td>{outcome}</td></tr>\n",
                t.seconds,
                escape(&t.name)
            ));
        }
        body.push_str("</tbody></table></div>\n</details>\n");
    }
    body
}

/// Keep `layer`'s times and refresh the table. Then print where the table
/// is, and name the ten slowest tests of every layer that has times, with
/// each layer's budget beside its time.
pub fn keep_and_report(root: &Path, times: LayerTimes, whole_layer: bool) -> Result<()> {
    let over = match against_budget(&times) {
        Budget::Over { budget, .. } => {
            format!(" (OVER its budget of {budget:.0} s of processor)")
        }
        Budget::NotJudged(budget) => format!(
            " (not judged against its budget of {budget:.0} s: no processor time was recorded)"
        ),
        Budget::Within(_) | Budget::None => String::new(),
    };
    let cpu = times
        .cpu_seconds
        .map(|c| format!(", {c:.0} s of processor"))
        .unwrap_or_default();
    eprintln!(
        "timings: {} tests of the {} layer in {:.0} s end to end{cpu}{over}",
        times.tests.len(),
        times.layer,
        times.wall_seconds
    );
    if !whole_layer {
        eprintln!(
            "timings: only named scenarios ran, so the time of the {} layer's last whole run stays",
            times.layer
        );
        return Ok(());
    }
    keep(root, &times)?;
    let (path, top) = write_table(root)?;
    eprintln!("the ten slowest tests ({}):\n{top}", path.display());
    Ok(())
}

// Why not the CLI or the UI: no command or window runs xtask, and the lines
// that these tests read are the output of the test harness and the shell.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_command_writes_to_its_file_as_it_runs_and_is_ended_when_it_runs_too_long() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("hangs.out");
        let mut command = Command::new("sh");
        command.arg("-c").arg(
            "echo 'test first ... ok <0.100s>'; printf 'test second_hangs ... '; echo heard >&2; sleep 30 & wait",
        );
        let mut seen = Vec::new();
        let began = std::time::Instant::now();
        let run = run_command_into(
            command,
            &output,
            std::time::Duration::from_millis(400),
            std::time::Duration::from_millis(1500),
            |_| seen.push(std::fs::read_to_string(&output).unwrap()),
        )
        .unwrap();
        // The file held the lines while the command still ran.
        assert!(seen.len() >= 2, "{seen:?}");
        assert!(seen[0].contains("test second_hangs ... "), "{seen:?}");
        assert!(seen[0].contains("heard"), "{seen:?}");
        // The command and the `sleep` that it started were ended, not waited for.
        assert!(run.ended_from_outside);
        assert!(!run.exited_well);
        assert!(began.elapsed() < std::time::Duration::from_secs(20));
        assert_eq!(run.tests.len(), 1);
        assert!(run.printed.contains("test second_hangs ... "));
    }

    #[test]
    fn a_command_that_ends_gives_its_lines_its_times_and_its_processor_time() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("ends.out");
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("echo 'test first ... ok <0.100s>'; echo 'test result: ok. 1 passed'");
        let mut said = 0;
        let run = run_command_into(
            command,
            &output,
            std::time::Duration::from_secs(60),
            std::time::Duration::from_secs(120),
            |_| said += 1,
        )
        .unwrap();
        assert!(run.exited_well);
        assert!(!run.ended_from_outside);
        assert_eq!(said, 0);
        assert_eq!(
            run.printed,
            "test first ... ok <0.100s>\ntest result: ok. 1 passed\n"
        );
        assert_eq!(run.tests[0].name, "first");
        assert!(run.cpu.is_some());
    }

    #[test]
    fn the_mark_is_found_after_a_test_that_was_ended_in_its_line() {
        let written = format!(
            "test first ... ok <1.500s>\ntest second_hangs ... {CPU_MARK}\n0m0.010s 0m0.020s\n0m1.000s 0m0.500s\n"
        );
        let (printed, tests, cpu) = read_captured(&written);
        assert_eq!(
            printed,
            "test first ... ok <1.500s>\ntest second_hangs ... \n"
        );
        assert_eq!(tests.len(), 1);
        assert_eq!(cpu, Some(1.5));
    }

    #[test]
    fn the_failed_step_is_found_among_the_tree() {
        let output = "tree: ComboBox | Stem #editor-stroke-role\n\
            thread 'a_held_arrow_key_is_one_change' panicked at tests/ui-blackbox/tests/held_arrow.rs:63:25:\n\
            [held_arrow] step 5: AwaitValue(\"handle-stem-1\", \"127,0\"): `handle-stem-1` is Some(\"118,0\") after 180s, expected \"127,0\"\n\
            tree: ComboBox | Default #preview-master\n";
        assert_eq!(
            failed_step(output).as_deref(),
            Some(
                "[held_arrow] step 5: AwaitValue(\"handle-stem-1\", \"127,0\"): `handle-stem-1` is Some(\"118,0\") after 180s, expected \"127,0\""
            )
        );
        assert_eq!(failed_step("test result: ok. 1 passed"), None);
    }

    #[test]
    fn a_layer_that_waits_on_one_test_says_so() {
        let t = |name: &str, seconds: f64| TestTime {
            name: name.to_owned(),
            outcome: "ok".to_owned(),
            seconds,
        };
        let line = waits_on(1419.0, Some(&t("cli::the_readme_commands_run", 1063.5))).unwrap();
        assert!(
            line.contains("`cli::the_readme_commands_run` takes 1064 of its 1419 s (75%)"),
            "{line}"
        );
        assert_eq!(waits_on(1419.0, Some(&t("a", 600.0))), None);
        assert_eq!(waits_on(0.0, Some(&t("a", 600.0))), None);
    }

    #[test]
    fn a_large_test_program_says_each_tenth_and_a_small_one_says_nothing() {
        let mut progress = Progress {
            label: "the cli layer on linux".to_owned(),
            ..Progress::default()
        };
        assert_eq!(progress.read("running 200 tests", false), None);
        let said: Vec<String> = (0..200)
            .filter_map(|_| progress.read("test a ... ok <1.0s>", true))
            .collect();
        // Nine lines: at 20, 40 … 180 of 200, and none at the end.
        assert_eq!(said.len(), 9, "{said:?}");
        assert!(
            said[0].starts_with("coverage: the cli layer on linux: 20 of the 200 tests"),
            "{}",
            said[0]
        );
        let mut small = Progress::default();
        small.read("running 9 tests", false);
        assert!((0..9).all(|_| small.read("test a ... ok <1.0s>", true).is_none()));
    }

    // Item 510: on 2026-11-25 the Windows CLI layer was seen to say only
    // "has run for over a minute" for twenty minutes. No cause was found, and
    // the next whole run said every tenth. These lines are that run's
    // (2026-11-26), with the line ends that Windows sent them with, read as
    // `run_cargo_test` reads them.
    #[test]
    fn the_windows_cli_layer_says_each_tenth_of_its_tests() {
        let mut text = String::from(
            "     Running unittests src\\main.rs (C:\\loveletter-vm\\target\\instrumented\\debug\\build\\loveletter-cli/bdee092cd1b560b2\\out\\loveletter-bdee092cd1b560b2.exe)\r\n\
             \r\n\
             running 9 tests\r\n\
             test home_paths::tests::other_words_stay_as_they_are ... ok <0.004s>\r\n\
             \r\n\
             test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s\r\n\
             \r\n\
             \x20    Running tests\\cli\\main.rs (C:\\loveletter-vm\\target\\instrumented\\debug\\build\\loveletter-cli/ecbea64baf83b9c6\\out\\cli-ecbea64baf83b9c6.exe)\r\n\
             \r\n\
             running 925 tests\r\n",
        );
        for _ in 0..462 {
            text.push_str(
                "test agent_surface::the_first_briefing_needs_no_font_and_names_the_templates ... ok <0.512s>\r\n",
            );
            text.push_str(
                "test agent_surface::glyph_show_lists_the_names_that_it_did_not_find ... ok <11.450s>\r\n",
            );
        }
        text.push_str("test alternates::a_script_face_sets_word_ends_by_default_and_joins_its_alternates has been running for over 60 seconds\r\n");
        let mut progress = Progress {
            label: "the cli layer on windows".to_owned(),
            ..Progress::default()
        };
        let said: Vec<String> = BufReader::new(text.as_bytes())
            .lines()
            .map(Result::unwrap)
            .filter_map(|line| {
                let finished = parse_line(&line).is_some();
                progress.read(&line, finished)
            })
            .collect();
        // At 93, 186 … 837 of 925, and the test that runs long.
        assert_eq!(said.len(), 10, "{said:?}");
        assert!(
            said[0].starts_with(
                "coverage: the cli layer on windows: 93 of the 925 tests of one program, "
            ),
            "{}",
            said[0]
        );
        assert_eq!(
            said[9],
            "coverage: the cli layer on windows: alternates::a_script_face_sets_word_ends_by_default_and_joins_its_alternates has run for over a minute"
        );
    }

    #[test]
    fn a_test_that_runs_long_is_named_in_a_program_of_any_size() {
        let mut progress = Progress {
            label: "the crate layer on macos".to_owned(),
            ..Progress::default()
        };
        progress.read("running 3 tests", false);
        assert_eq!(
            progress
                .read(
                    "test the_proof_sheet_follows_a_change has been running for over 60 seconds",
                    false
                )
                .as_deref(),
            Some(
                "coverage: the crate layer on macos: the_proof_sheet_follows_a_change has run for over a minute"
            )
        );
    }

    #[test]
    fn the_time_left_adds_up_the_last_times_and_the_median_stands_for_a_new_scenario() {
        let last: BTreeMap<String, f64> = [("a", 60.0), ("b", 120.0), ("c", 600.0)]
            .into_iter()
            .map(|(n, s)| (n.to_owned(), s))
            .collect();
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(minutes_left(&last, &names(&["b", "c"])), Some(12.0));
        // `new` has no time yet: it counts as the median, 120 s.
        assert_eq!(minutes_left(&last, &names(&["a", "new"])), Some(3.0));
        assert_eq!(minutes_left(&BTreeMap::new(), &names(&["a"])), None);
    }

    // Unit: the shape of the harness line is the test binary's own output,
    // which no layer above can see.
    #[test]
    fn a_harness_line_with_a_time_is_read_and_others_are_not() {
        let t = parse_line("test cli::the_readme_commands_run ... ok <412.345s>").unwrap();
        assert_eq!(t.name, "cli::the_readme_commands_run");
        assert_eq!(t.outcome, "ok");
        assert_eq!(t.seconds, 412.345);
        let t = parse_line("test a::b ... FAILED <0.100s>").unwrap();
        assert_eq!(t.outcome, "FAILED");
        let t = parse_line("test a::b ... ignored, reads every font <0.000s>").unwrap();
        assert_eq!(t.outcome, "ignored");
        assert!(parse_line("test a::b ... ok").is_none());
        assert!(parse_line("running 3 tests").is_none());
        assert!(parse_line("test src/lib.rs - foo (line 3) ... ok").is_none());
    }

    // Unit: the shell's `times` line is the shell's own output, which no
    // layer above can see.
    #[test]
    fn the_shells_times_line_is_read_as_seconds_of_processor() {
        assert_eq!(parse_times("1m2.500s 0m0.500s"), Some(63.0));
        assert_eq!(parse_times("0m0.000000s 0m0.000000s"), Some(0.0));
        assert_eq!(parse_times("test a ... ok"), None);
    }

    // Unit: a command run under the shell still reports whether it passed
    // and what it printed, and its processor time comes back beside it.
    #[test]
    fn a_command_under_the_shell_keeps_its_status_and_reports_its_time() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo 'test a::b ... ok <0.100s>'; exit 3"]);
        let (passed, times, cpu, _) = run_cargo_test(command, "a test").unwrap();
        assert!(!passed);
        assert_eq!(times.len(), 1);
        assert!(cpu.is_some_and(|c| c >= 0.0), "{cpu:?}");
    }

    // Unit: a scenario that fails leaves what it printed in two files, which
    // only a failing scenario could show from above. The shell's own lines
    // after the mark are not the scenario's.
    #[test]
    fn a_command_that_is_kept_writes_its_output_and_its_errors_to_files() {
        let dir = tempfile::tempdir().unwrap();
        let kept = Kept {
            output: &dir.path().join("a.out"),
            errors: &dir.path().join("a.err"),
        };
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "echo 'test a::b ... FAILED <0.100s>'; echo '[a] step 2: Press(\"menu-quit\"): not found'; echo 'the app said this' >&2; exit 1",
        ]);
        let ((passed, times, _, step), ended) =
            run_cargo_test_into(command, "a test", Some(&kept), None).unwrap();
        assert_eq!(ended, None);
        assert!(!passed);
        assert_eq!(times.len(), 1);
        assert_eq!(
            step.as_deref(),
            Some("[a] step 2: Press(\"menu-quit\"): not found")
        );
        assert_eq!(
            std::fs::read_to_string(kept.output).unwrap(),
            "test a::b ... FAILED <0.100s>\n[a] step 2: Press(\"menu-quit\"): not found\n"
        );
        assert_eq!(
            std::fs::read_to_string(kept.errors).unwrap(),
            "the app said this\n"
        );
    }

    // Unit: a scenario that hangs in a VM is ended by its clock with what
    // it started; a test of the product cannot hang on purpose.
    #[cfg(unix)]
    #[test]
    fn a_command_past_its_limit_is_ended_with_what_it_started_and_names_its_test() {
        let dir = tempfile::tempdir().unwrap();
        let kept = Kept {
            output: &dir.path().join("a.out"),
            errors: &dir.path().join("a.err"),
        };
        // A test passes, the next one starts and waits in a process of its
        // own, as a test waits on the app that it started.
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "echo 'running 2 tests'; echo 'test a_passes ... ok <0.100s>'; printf 'test b_hangs ... '; sleep 600 & wait",
        ]);
        let said: std::sync::Mutex<Vec<(u64, Option<String>)>> = Default::default();
        let still_running = |elapsed: std::time::Duration, test: Option<&str>| {
            said.lock()
                .unwrap()
                .push((elapsed.as_secs(), test.map(str::to_owned)));
        };
        let clock = Clock {
            limit: std::time::Duration::from_secs(3),
            every: std::time::Duration::from_secs(1),
            still_running: &still_running,
        };
        let started = std::time::Instant::now();
        let ((passed, times, cpu, _), ended) =
            run_cargo_test_into(command, "a test", Some(&kept), Some(&clock)).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        assert!(!passed);
        assert_eq!(times.len(), 1);
        // The shell around the command was not ended, so it still says how
        // much processor time the command took.
        assert!(cpu.is_some(), "{cpu:?}");
        let ended = ended.unwrap();
        assert_eq!(ended.running.as_deref(), Some("b_hangs"));
        assert!(ended.ran >= std::time::Duration::from_secs(3));
        let said = said.lock().unwrap().clone();
        assert!(said.len() >= 2, "{said:?}");
        assert_eq!(said[0].1.as_deref(), Some("b_hangs"), "{said:?}");
        assert!(
            std::fs::read_to_string(kept.output)
                .unwrap()
                .contains("test b_hangs ... "),
        );
        // A command that ends in time is not ended, and says no line.
        let mut quick = Command::new("sh");
        quick.args(["-c", "echo 'test a ... ok <0.100s>'"]);
        let ((passed, _, _, _), ended) =
            run_cargo_test_into(quick, "a test", None, Some(&clock)).unwrap();
        assert!(passed);
        assert_eq!(ended, None);
    }

    // Unit: which processes a scenario started, from the two tables that
    // Linux and macOS keep.
    #[test]
    fn the_processes_that_a_scenario_started_are_found_to_the_end_of_the_tree() {
        let ps =
            "    1     0\n  100     1\n  101   100\n  102   101\n  103   101\n  200     1\n junk\n";
        let parents = parents_from_ps(ps);
        assert_eq!(parents.len(), 6);
        let mut started = descendants(&parents, 100);
        started.sort();
        assert_eq!(started, [101, 102, 103]);
        assert!(descendants(&parents, 200).is_empty());
        // The program's name may hold spaces and brackets.
        assert_eq!(
            parent_in_stat("4242 (a (b) c) S 4100 4242 4242 0 -1"),
            Some(4100)
        );
        assert_eq!(parent_in_stat("4242 broken"), None);
    }

    // Unit: these tests read the table's order and the budget mark from
    // files in a temporary target. No test command writes those files for a
    // test.
    #[test]
    fn a_run_of_named_scenarios_leaves_the_layers_time_as_its_last_whole_run_left_it() {
        let root = tempfile::tempdir().unwrap();
        let times = |wall_seconds: f64| LayerTimes {
            layer: "ui".into(),
            platform: "linux".into(),
            wall_seconds,
            cpu_seconds: None,
            stamp: Stamp {
                taken_at: 0,
                commit: "abc1234".into(),
                dirty: false,
            },
            tests: vec![TestTime {
                name: "metrics".into(),
                outcome: "ok".into(),
                seconds: 30.0,
            }],
        };
        // The whole layer, 42 minutes; then one scenario of it, 32 seconds.
        keep_and_report(root.path(), times(2520.0), true).unwrap();
        keep_and_report(root.path(), times(32.0), false).unwrap();
        assert_eq!(last_wall_seconds(root.path(), "linux", "ui"), Some(2520.0));
        // A whole run replaces it.
        keep_and_report(root.path(), times(2400.0), true).unwrap();
        assert_eq!(last_wall_seconds(root.path(), "linux", "ui"), Some(2400.0));
    }

    #[test]
    fn the_table_lists_slowest_first_and_marks_a_layer_over_budget() {
        let root = tempfile::tempdir().unwrap();
        let stamp = Stamp {
            taken_at: 0,
            commit: "abc1234".into(),
            dirty: false,
        };
        keep(
            root.path(),
            &LayerTimes {
                layer: "cli".into(),
                platform: "macos".into(),
                // Checked by its processor time, which is 600 s over.
                wall_seconds: 1.0,
                cpu_seconds: Some(BUDGET_CLI + 600.0),
                stamp: stamp.clone(),
                tests: vec![
                    TestTime {
                        name: "quick".into(),
                        outcome: "ok".into(),
                        seconds: 0.5,
                    },
                    TestTime {
                        name: "slow".into(),
                        outcome: "ok".into(),
                        seconds: 50.0,
                    },
                ],
            },
        )
        .unwrap();
        keep(
            root.path(),
            &LayerTimes {
                layer: "crate".into(),
                platform: "macos".into(),
                // A run kept before processor time was recorded: not judged,
                // whatever its wall time.
                wall_seconds: BUDGET_CRATE + 10.0,
                cpu_seconds: None,
                stamp,
                tests: vec![TestTime {
                    name: "middling".into(),
                    outcome: "ok".into(),
                    seconds: 5.0,
                }],
            },
        )
        .unwrap();
        let (path, top) = write_table(root.path()).unwrap();
        let md = std::fs::read_to_string(path).unwrap();
        assert!(md.contains("OVER by 600 s"), "{md}");
        assert!(
            md.contains(&format!("budget {BUDGET_CRATE:.0} s, not judged)")),
            "{md}"
        );
        assert!(!md.contains("OVER by 10 s"), "{md}");
        assert!(md.contains("processor time not recorded"), "{md}");
        let slow = md.find("| 50.0 | slow").unwrap();
        let quick = md.find("| 0.5 | quick").unwrap();
        assert!(slow < quick, "{md}");
        let lines: Vec<&str> = top.lines().collect();
        assert!(lines[0].contains("slow"), "{top}");
        assert!(lines[1].contains("middling"), "{top}");
        assert!(lines[2].contains("quick"), "{top}");
        // The same times as a section of the report's page; no page of
        // their own.
        let section = tests_section(root.path()).unwrap();
        assert!(
            section.contains("<details><summary><h3>CLI blackbox tests on macOS</h3>: 2 tests"),
            "{section}"
        );
        assert!(section.contains("over by 600 s"), "{section}");
        let slow = section.find("<code>slow</code>").unwrap();
        let quick = section.find("<code>quick</code>").unwrap();
        assert!(slow < quick, "{section}");
        assert!(
            !crate::coverage::committed_dir(root.path())
                .join("tests.html")
                .exists()
        );
    }
}
