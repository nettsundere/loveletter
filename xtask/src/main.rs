//! Repository automation: the coverage report across every test layer,
//! the macOS app bundle, and the Linux gate in a container. Same commands
//! locally and in CI.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

mod build_folder;
mod checked_download;
mod corpus;
mod coverage;
mod coverage_pages;
mod coverage_slices;
mod docker_engine;
mod file_metadata;
mod font_diff;
mod han_ids;
mod han_variants;
mod heavy_runs;
mod held_down;
mod host_reader;
mod lcov;
mod macos_vm;
mod merge;
mod one_test;
mod picture;
mod prune;
mod run_lock;
mod running_scenarios;
mod scenario_names;
mod scenario_records;
mod snapshot;
mod suite;
mod templates;
mod test_code;
mod test_reasons;
mod timings;
mod unihan;
mod vm_watcher;
mod winappsdk;
mod windows_parity;
mod windows_programs;
mod windows_toolchain;
mod windows_vm;
use clap::{Parser, Subcommand};
use xshell::{Shell, cmd};

#[derive(Debug, Parser)]
#[command(name = "xtask")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the workspace tests the documented way. They run instrumented, in
    /// a target directory of their own, so plain `cargo test` builds stay as
    /// they are. Each layer's coverage is kept as its slice of the report, and
    /// tests/coverage/index.html is refreshed. Runs the CLI and crate layers
    /// by default. First it checks that every test module and test file below
    /// the CLI and the UI says why those could not own its tests.
    Test {
        /// The layers to run; repeat for more (default: cli and crate).
        /// `ui` runs the blackbox UI suite on this machine's display.
        #[arg(long = "layer", value_parser = ["ui", "cli", "crate"])]
        layers: Vec<String>,
        /// UI scenario files to run (`launch_and_quit editor`); every one if empty.
        scenarios: Vec<String>,
        /// On a Mac, let `--layer ui` drive this Mac's own screen (CI and the
        /// VM do); otherwise use `cargo xtask ui-macos`.
        #[arg(long)]
        host: bool,
        /// Keep the slices but leave the report alone (for the VM and the
        /// container, where the Mac assembles the report).
        #[arg(long, hide = true)]
        no_report: bool,
        /// Write the slices here instead of target/coverage/slices.
        #[arg(long, hide = true)]
        slices_into: Option<PathBuf>,
    },
    /// Run every test layer on the three platforms (the macOS UI layer in
    /// its VM, the Linux layers in the container, the Windows layers in
    /// their VM, last) and refresh the committed report:
    /// tests/coverage/index.html, every file across the platforms and
    /// every layer. The report is whole by default; `--platform` names the
    /// platforms to measure, and `--this-platform` limits the run to this
    /// machine when the container cannot run.
    Coverage {
        /// Skip the blackbox UI layer.
        #[arg(long)]
        no_ui: bool,
        /// Run only this layer; repeat for more.
        #[arg(long = "layer", value_parser = ["ui", "cli", "crate"])]
        layers: Vec<String>,
        /// Run only this machine's layers, leaving the other platform's
        /// slices as they are: the report then shows what is stale.
        #[arg(long, conflicts_with = "platforms")]
        this_platform: bool,
        /// Measure only this platform; repeat for more. The others' slices
        /// stay as they are, and the report marks the stale ones: so a run
        /// can leave out the Windows VM while other work holds it.
        #[arg(long = "platform", value_parser = ["macos", "linux", "windows"])]
        platforms: Vec<String>,
        /// Run every layer, even one whose slices still describe this tree.
        #[arg(long)]
        force: bool,
    },
    /// Assemble the report from the coverage slices in target/coverage/slices
    /// (this machine's, the VM's, the Linux container's, or CI's test jobs').
    CoverageMerge,
    /// Fail when the coverage total dropped below main's, or when the report
    /// holds slices older than the code they cover. Main's total comes from
    /// its latest CI run (with the gh CLI) unless --baseline names a totals.json.
    CoverageCheck {
        /// A totals.json to compare with instead of main's.
        #[arg(long)]
        baseline: Option<PathBuf>,
    },
    /// Build Loveletter.app in target/ from the release binary.
    BundleMacos,
    /// Write the Windows app's WinUI bindings
    /// (crates/loveletter-ui-windows/src/bindings.rs) from the Windows App
    /// SDK's metadata, for the types that winappsdk-filter.txt names. The
    /// SDK's NuGet packages are downloaded once into the cache.
    WinappsdkBindings,
    /// Render the template alphabet under three pens into target/specimen/ for eyeballing.
    Specimen,
    /// Check the built-in template JSON files and rewrite each in its
    /// canonical form, keeping every glyph and key as it is: every one,
    /// or only those named (`latin-basic kana-basic`).
    Templates { names: Vec<String> },
    /// Take a fresh font of every template, and every local font named,
    /// through what a release goes through (derive, check, release with the
    /// OFL, release-check, a picture of a sample), and compare the pictures
    /// with the kept ones in tests/corpus/. A picture that moved stops the
    /// run until it is accepted.
    Corpus {
        /// Keep this run's pictures as the ones to compare with.
        #[arg(long)]
        accept: bool,
        /// A local font (a designspace, or a folder holding one) to take
        /// through the gate too, style by style; never written.
        #[arg(long = "font")]
        fonts: Vec<PathBuf>,
    },
    /// Write the Han facts that the font crate ships (frequency order, the
    /// 通用规范汉字表 levels, radicals, strokes, simplified and traditional
    /// forms, Japan's and Korea's lists) from a directory that holds the
    /// unpacked Unihan.zip and CJKRadicals.txt of one Unicode version. Uses no
    /// network.
    Unihan { dir: PathBuf },
    /// Write the Han structures that the font crate ships (`font compose
    /// --han`) from Henry Chan's ideographic description sequences
    /// (hfhchan/ids, `release/ids-<date>.txt`, MIT), for the CJK Unified
    /// Ideographs block, the characters that the Unihan facts name in any
    /// block, and the parts that they are built from. Uses no network.
    HanIds { file: PathBuf },
    /// Write the drawn alternatives that the font crate ships for Han parts
    /// (`font compose --han --missing`: ⻀ is 艹, 戶 is 户) from a directory
    /// that holds Unihan_Variants.txt and EquivalentUnifiedIdeograph.txt of
    /// one Unicode version. Uses no network.
    HanVariants { dir: PathBuf },
    /// Render a word in the system reference fonts, one line each, to a PNG (macOS).
    Reference { text: String, out: PathBuf },
    /// Render a word with loveletter and with the system reference fonts, side
    /// by side in target/compare, so the shapes can be judged together.
    Compare { text: String },
    /// Write the committed comparison page docs/compare.md: the Demo font's
    /// qualities beside the four Apple system reference fonts, with the
    /// rendered word sheet. macOS only.
    ComparePage {
        /// The word to render and measure.
        #[arg(long, default_value = "Hamburgefonstiv")]
        text: String,
    },
    /// Run the macOS blackbox UI suite. By default it runs inside a macOS
    /// virtual machine, so it runs while this Mac is locked or in use: take
    /// a copy of the tree (HEAD and the files that differ from it), start
    /// the VM, build the copy there, run the scenarios one at a time, prune,
    /// stop the VM. Edits made after the copy do not reach the run. `--host`
    /// runs it on this Mac instead.
    ///
    /// A name of the form `<file>::<test>` (`history::history_lists_changes`)
    /// runs that one test alone, with programs that this Mac builds plainly,
    /// its output as it comes, and nothing measured: for a person in the
    /// middle of a fault, not for a gate.
    UiMacos {
        /// Scenario files to run (`launch_and_quit editor`); every one if
        /// empty. Or single tests, each as `<file>::<test>`.
        tests: Vec<String>,
        /// Run the single tests named this many times in a row, and stop at
        /// the first run that fails: the cheap way to see whether a fault
        /// comes and goes. It needs a name of the form `<file>::<test>`.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..), conflicts_with_all = ["host", "setup", "run"])]
        times: Option<u32>,
        /// Take only these files and folders from the working tree, and
        /// every other file as HEAD has it (`--files xtask,tools`), so that
        /// other workers' edits stay out of the run.
        #[arg(long, value_name = "PATH", value_delimiter = ',', conflicts_with_all = ["host", "setup"])]
        files: Vec<PathBuf>,
        /// Run on this Mac, not in the VM. The app under test never comes to
        /// the front, and the run reports every app that was in front
        /// meanwhile. It needs an unlocked session.
        #[arg(long, conflicts_with = "setup")]
        host: bool,
        /// Create the VM (lume, a fixed 60 GB disk, 6 cores, 8 GB, no sound)
        /// and prepare it: automatic login, no automatic software updates,
        /// Command Line Tools, Rust, the Accessibility grant. Resumes where
        /// an earlier setup stopped, and brings an existing VM up to date.
        #[arg(long)]
        setup: bool,
        /// The macOS version a new VM gets with `--setup`: the newest release
        /// of this major version that Apple publishes for virtual Macs.
        #[arg(long, default_value = "27", requires = "setup")]
        macos: String,
        /// Start the VM, run this shell command in it, and stop it
        /// (`--run "df -g /; du -sg ~/target"`), as `ui-windows --run` does
        /// in the Windows VM: a look inside without the VM's address or key.
        #[arg(long, value_name = "COMMAND", conflicts_with_all = ["host", "setup", "tests", "files"])]
        run: Option<String>,
    },
    /// Drive the Windows test machine: a Windows 11 ARM64 virtual machine in
    /// UTM, without a window. `--setup` makes it once from the Windows ISO
    /// with an unattended install. Every other run takes a copy of the tree
    /// (HEAD and the files that differ from it), starts the VM, copies the
    /// tree in, and stops the VM at the end. In between, it runs the blackbox
    /// UI scenarios named (those that are for Windows when none is named) in the desktop
    /// session through UI Automation, or the command that `--run` gives.
    ///
    /// A name of the form `<file>::<test>` runs that one test alone, plainly,
    /// with its output as it comes and nothing measured.
    UiWindows {
        /// Scenario files to run (`windows_driver`); those that are for
        /// Windows if empty. Or single tests, each as `<file>::<test>`.
        #[arg(conflicts_with_all = ["run", "setup"])]
        tests: Vec<String>,
        /// Run the single tests named this many times in a row, and stop at
        /// the first run that fails: the cheap way to see whether a fault
        /// comes and goes. It needs a name of the form `<file>::<test>`.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..), conflicts_with_all = ["run", "setup", "from", "measured", "screen", "keys", "stop_when_idle"])]
        times: Option<u32>,
        /// Create the VM (UTM, 6 cores, 8 GB, an 80 GB disk that grows as it
        /// fills, TPM 2.0 and Secure Boot), install Windows 11 Pro without
        /// a person, and install rustup and llvm-mingw in it. Run again, it
        /// finishes a setup that stopped after the install; an install that
        /// stopped starts over.
        #[arg(long, conflicts_with = "run")]
        setup: bool,
        /// The Windows 11 ARM64 ISO for --setup (default: the newest one in
        /// ~/Downloads).
        #[arg(long, requires = "setup")]
        iso: Option<PathBuf>,
        /// A PowerShell command to run in the VM, in its copy of the tree
        /// (`--run "cargo test -p loveletter-format"`).
        #[arg(long, value_name = "COMMAND")]
        run: Option<String>,
        /// Run the command in the desktop session that is logged on, where
        /// UI Automation sees the windows, instead of the SSH session.
        #[arg(long, requires = "run")]
        desktop: bool,
        /// Take only these files and folders from the working tree, and
        /// every other file as HEAD has it (`--files xtask,tools`).
        #[arg(
            long,
            value_name = "PATH",
            value_delimiter = ',',
            conflicts_with = "setup"
        )]
        files: Vec<PathBuf>,
        /// Run every scenario for Windows from this one on, in order: the rest
        /// of a run that stopped (a lost VM names the scenario to go on from).
        #[arg(long, value_name = "SCENARIO", conflicts_with_all = ["tests", "run", "setup"])]
        from: Option<String>,
        /// In a worktree, run the scenarios with the instrumented build, as
        /// `main` does, instead of the plain one: a race that shows only in
        /// the slower build can then be checked before the merge. The
        /// coverage report goes to the worktree's target/coverage/.
        #[arg(long, conflicts_with_all = ["run", "setup"])]
        measured: bool,
        /// Run the scenarios with the x86_64 app, the CLI and the reader,
        /// under Windows' own emulation, plainly: the build that most
        /// Windows PCs take, which the ARM64 VM can run too.
        #[arg(long, conflicts_with_all = ["run", "setup", "measured"])]
        x64: bool,
        /// While the scenarios run, save the VM's screen into this folder
        /// every few seconds, each picture named by its scenario, and keep
        /// only those that differ from the one before: a look at how the
        /// sheets look, without a loop written by hand.
        #[arg(long, value_name = "FOLDER", conflicts_with_all = ["run", "setup", "screen", "keys"])]
        screens: Option<PathBuf>,
        /// Save the VM's screen as a PNG and do nothing else: a look at a VM
        /// that does not answer, while a run may be using it.
        #[arg(long, value_name = "PNG", conflicts_with_all = ["tests", "run", "setup", "keys"])]
        screen: Option<PathBuf>,
        /// Press keys in the VM and do nothing else, as QEMU names them
        /// (`ret`, `tab`, `down`; held together: `shift+tab`): to answer a
        /// screen that a boot stopped at.
        #[arg(long, value_name = "KEY", num_args = 1.., conflicts_with_all = ["tests", "run", "setup"])]
        keys: Vec<String>,
        /// Watch a VM that a run left up, and shut it down when no run comes
        /// (a run starts this itself).
        #[arg(long, hide = true, conflicts_with_all = ["tests", "run", "setup"])]
        stop_when_idle: bool,
    },
    /// Which glyphs of two loveletter fonts differ, and in which fields:
    /// the glyphs only in one, those that differ in what they are, and
    /// those that differ only in their records (what a joined form was
    /// drawn from, edits by hand). To prove that two ways to a font end the
    /// same. Fails when the fonts differ in more than their records.
    FontDiff {
        /// The first font (a .designspace, a .ufo, or a folder holding one).
        a: PathBuf,
        /// The second font.
        b: PathBuf,
        /// How many glyphs to name in each list.
        #[arg(long, default_value_t = 20)]
        most: usize,
    },
    /// Run every test layer on Windows, measured: the CLI, crate and UI
    /// layers in the Windows VM, as `cargo xtask linux` runs them in the
    /// container. The slices come back to this Mac and the report is
    /// assembled again. Needs `cargo xtask ui-windows --setup` once.
    Windows {
        /// The layers to run; repeat for more (default: every one).
        #[arg(long = "layer", value_parser = ["ui", "cli", "crate"])]
        layers: Vec<String>,
        /// Take only these files and folders from the working tree, and
        /// every other file as HEAD has it (`--files xtask,tools`).
        #[arg(long, value_name = "PATH", value_delimiter = ',')]
        files: Vec<PathBuf>,
    },
    /// Merge a finished change into `main` as a fast-forward, once the
    /// branch's tree passes the checks that a rebase can break: fmt, clippy
    /// (and the Windows ARM64 cross-check when llvm-mingw is found, on the
    /// PATH or fetched by `cargo xtask windows-toolchain`),
    /// the reason line of every test below the CLI and the UI, every command
    /// in the README and running from both apps, and `cargo deny check` when
    /// the branch changed Cargo.lock. Refuses a branch that is not rebased on
    /// `main`, has no worktree, or has changes that are not committed. Run
    /// it in the main checkout.
    /// Start a change: a worktree of its own at ../loveletter-<change> on a
    /// new branch from `main`, with a build folder copied from the main
    /// checkout's, so that nothing builds again. The build folders are
    /// `target.noindex` behind a `target` link, which keeps Spotlight out of
    /// them; the main checkout's moves there the first time.
    Worktree {
        /// The change's name: the branch, and the worktree's folder.
        change: String,
    },
    /// Run the whole CLI suite (`cargo test -p loveletter-cli --test cli`)
    /// in its turn: one run of it at a time on this machine, and a run that
    /// waits says what it waits for. A whole run that passed on a tree with
    /// every file committed is recorded, and `cargo xtask merge` of that
    /// tree then does not run the suite again.
    Suite {
        /// Run only the tests whose names hold one of these, in the same
        /// turn. Such a run is not the whole suite and leaves no record.
        tests: Vec<String>,
        /// Run nothing: say whether a run that passed is recorded for this
        /// checkout's tree, as a merge would say it.
        #[arg(long, conflicts_with = "tests")]
        recorded: bool,
    },
    Merge {
        /// The branch to merge; its worktree is where the checks run.
        branch: String,
        /// After the merge, remove the branch's worktree and the branch.
        #[arg(long)]
        remove: bool,
    },
    /// Fetch llvm-mingw, the linker and C compiler for Windows ARM64, into a
    /// fixed place in the cache, so that `cargo xtask merge` and cargo's own
    /// Windows commands find it. The release is the one the Windows test
    /// machine gets.
    WindowsToolchain,
    /// Take commands that the Windows app now runs off the list of commands
    /// that wait for it (`COMMANDS_ON_MACOS_AND_LINUX_ONLY`), and lower the
    /// ceiling of that list to its new length. Run it once a command's
    /// scenario passed in the Windows VM. Without `--done`, print the list.
    WindowsParity {
        /// The commands that the Windows app runs now, as the CLI's command
        /// table names them (`"font proof"`).
        #[arg(long, num_args = 1.., value_name = "COMMAND")]
        done: Vec<String>,
    },
    /// Run blackbox UI scenarios on the three apps, one after another: in the
    /// macOS VM, the Linux container and the Windows VM, as `ui-macos`,
    /// `linux` and `ui-windows` run them. A platform that fails does not
    /// stop the others, and the run ends with one line per platform.
    /// Names of the form `<file>::<test>` run those single tests alone on
    /// each platform, with nothing measured.
    UiAll {
        /// The scenario files to run (`history notes`), or single tests,
        /// each as `<file>::<test>`.
        #[arg(required = true)]
        tests: Vec<String>,
        /// Run the single tests named this many times in a row, and stop at
        /// the first run that fails: the cheap way to see whether a fault
        /// comes and goes. It needs a name of the form `<file>::<test>`.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        times: Option<u32>,
    },
    /// Take a picture of each app's main window with a font open: the
    /// scenario `window_picture` runs in the Linux container, the macOS VM
    /// and the Windows VM, and its pictures come back as `linux.png`,
    /// `macos.png` and `windows.png`. `cli.svg` shows the CLI at work in a
    /// terminal, drawn from what this build's commands answer.
    Picture {
        /// The folder that the pictures go into.
        #[arg(long)]
        out: PathBuf,
        /// The pictures to take (`cli linux macos windows`); every one if empty.
        platforms: Vec<String>,
    },
    /// Delete the build outputs that no build will use again: older copies of
    /// each crate and test binary that no kept build depends on, copies that
    /// cargo would build again because a crate that they were built against
    /// is gone, the object files that no program reads, the fingerprint
    /// folders of builds whose files are gone, and the incremental caches.
    /// Leaves alone any directory that a running build is using. A gate with
    /// room on the disk starts a prune in the background for every
    /// directory, which waits for a build there to end; a gate short of room
    /// prunes itself and waits for the builds, for at most five minutes.
    /// Lists the programs at the top of a directory that no build has made
    /// for two weeks; a gate short of room deletes them.
    Prune {
        /// The target directory (default: $CARGO_TARGET_DIR, else target/).
        #[arg(long)]
        target_dir: Option<PathBuf>,
        /// Delete nothing: say what the prune would delete, and what a gate
        /// that is short of room would delete on top.
        #[arg(long)]
        dry_run: bool,
        /// Wait for the build that holds this profile directory, and prune
        /// the directory once the build ends, writing to its log in
        /// <target>/prune/. A gate starts this in the background.
        #[arg(long, hide = true, conflicts_with = "dry_run")]
        in_background: Option<PathBuf>,
        /// With --in-background: first wait for the gate that started the
        /// prune to end, which closes the prune's standard input.
        #[arg(long, hide = true, requires = "in_background")]
        after_gate: bool,
        /// First wait, for two minutes at most, for the prunes that a gate
        /// left in the background in this target directory. The macOS VM and
        /// the Linux container end with this prune, and stop the prunes
        /// still running when they shut down.
        #[arg(long, hide = true, conflicts_with_all = ["in_background", "dry_run"])]
        after_background: bool,
    },
    /// Run the Linux gate (build, clippy, every test layer under Xvfb and AT-SPI, coverage)
    /// in a container built from tools/linux/Dockerfile, on this machine.
    /// With scenario names, run only those blackbox UI scenarios there,
    /// without the lints and the other layers: the quick check of one
    /// change to the Linux app. A name of the form `<file>::<test>` runs
    /// that one test alone, with the plain build, its output as it comes
    /// and nothing measured.
    Linux {
        /// UI scenario files to run alone (`shortcuts settings`); the whole
        /// gate if empty. Or single tests, each as `<file>::<test>`.
        #[arg(conflicts_with_all = ["build_only", "no_ui"])]
        scenarios: Vec<String>,
        /// Run the single tests named this many times in a row, and stop at
        /// the first run that fails: the cheap way to see whether a fault
        /// comes and goes. It needs a name of the form `<file>::<test>`.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..), conflicts_with_all = ["build_only", "no_ui", "run"])]
        times: Option<u32>,
        /// Run one shell command in the container instead of the gate, with
        /// the tree, the build volume and the cargo cache in place
        /// (`--run "cargo test -p loveletter-cli --test cli reading_sheets::"`).
        #[arg(long, value_name = "COMMAND", conflicts_with_all = ["scenarios", "build_only", "no_ui"])]
        run: Option<String>,
        /// Only build the image.
        #[arg(long)]
        build_only: bool,
        /// Skip the blackbox UI layer.
        #[arg(long)]
        no_ui: bool,
        /// Take only these files and folders from the working tree, and
        /// every other file as HEAD has it (`--files xtask,tools`), so that
        /// other workers' edits stay out of the run.
        #[arg(
            long,
            value_name = "PATH",
            value_delimiter = ',',
            conflicts_with = "build_only"
        )]
        files: Vec<PathBuf>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let sh = Shell::new()?;
    // The watcher of the Windows VM runs from a copy of this program in the
    // cache and outlives the checkout that started it. So it comes before
    // everything that reads a checkout: the root, the note of a heavy run,
    // the prune of a build folder.
    if let Command::UiWindows {
        stop_when_idle: true,
        ..
    } = cli.command
    {
        return windows_vm::watch_until_idle(&sh);
    }
    let root = workspace_root()?;
    sh.change_dir(&root);
    // A run of single tests says what it is before any other line, and a
    // name that cannot run is refused before anything starts.
    let single = single_tests(&root, &cli.command)?;
    note_a_build_outside_the_checkout(&root);
    // A gate that starts on a nearly full disk fails halfway, and its
    // failures look like test failures: make room first, or refuse. Each
    // gate names the profile directories that it builds in itself, so that a
    // prune in the background leaves them alone until the gate ends. The
    // flag says that the gate also builds in this checkout's own folder
    // (`gate_folder`).
    let builds_in: Option<(&[&str], bool)> = match cli.command {
        // Every layer builds instrumented, in a target directory of its own.
        Command::Test { .. } => Some((&["instrumented/debug"], false)),
        // `--host` builds the suite in target/debug. The VM run builds this
        // Mac's text reader in the checkout's own folder.
        Command::UiMacos { host: true, .. } => Some((&["debug"], false)),
        // The suite builds in target/debug. A look at the record builds
        // nothing.
        Command::Suite {
            recorded: false, ..
        } => Some((&["debug"], false)),
        // A run of single tests builds the macOS programs on this Mac, in
        // the checkout's plain folder.
        Command::UiMacos { .. } | Command::UiAll { .. } if single.is_some() => {
            Some((&["debug"], true))
        }
        Command::UiMacos { .. } | Command::UiAll { .. } => Some((&[], true)),
        Command::Coverage { .. } => Some((&["instrumented/debug"], true)),
        // The container builds in a Docker volume of its own, and the
        // Windows VM on its own disk.
        Command::Linux { .. } | Command::UiWindows { .. } | Command::Windows { .. } => {
            Some((&[], false))
        }
        _ => None,
    };
    // A heavy run says what else runs beside it, and how loaded the machine
    // is, and leaves a note for the runs that start after it. Besides the
    // gates, a merge checks a branch, and a picture runs the apps in the
    // container and both VMs.
    let heavy = builds_in.is_some()
        || matches!(cli.command, Command::Merge { .. } | Command::Picture { .. });
    let _heavy = heavy.then(heavy_runs::begin);
    if let Some((builds_in, in_gate_folder)) = builds_in {
        let target = target_dir_in_use()?;
        let gates = gate_folder(&root);
        let mut builds_in: Vec<String> = builds_in.iter().map(|p| (*p).to_owned()).collect();
        let own = gates.strip_prefix(&target).map(|p| p.join("debug"));
        if in_gate_folder && let Ok(own) = &own {
            builds_in.push(own.display().to_string());
        }
        let builds_in: Vec<&str> = builds_in.iter().map(String::as_str).collect();
        prune::make_room(&target, &builds_in)?;
        // A worktree that builds in the main checkout's folder keeps its own
        // xtask apart. Nobody waits for it, and it is small, so a prune in
        // the background takes it whatever room the disk has.
        if own.is_err() {
            prune::prune_later(&gates, if in_gate_folder { &["debug"] } else { &[] });
        }
    }
    match cli.command {
        Command::Test {
            layers,
            scenarios,
            host,
            no_report,
            slices_into,
        } => {
            let layers = if layers.is_empty() {
                vec!["cli".to_owned(), "crate".to_owned()]
            } else {
                layers
            };
            let ui = layers.iter().any(|l| l == "ui");
            if !ui && !scenarios.is_empty() {
                bail!("scenarios belong to the UI layer; add `--layer ui`");
            }
            if ui && cfg!(target_os = "macos") && !host {
                bail!(
                    "the macOS UI suite runs in the VM: `cargo xtask ui-macos`. To drive this Mac's own screen instead, add --host"
                );
            }
            // The CLI layer reads text with the platform's recogniser. Prepare
            // it once, before the tests fan out, so the tests that depend on it
            // start warm. Otherwise each would start the one-time model compile
            // and abandon it. A locked Mac reads nothing. This is reported once
            // here, and the tests that read report it themselves and pass.
            if layers.iter().any(|l| l == "cli") {
                if cfg!(target_os = "macos") && screen_is_locked() {
                    println!("{LOCKED_FOR_READING}");
                } else {
                    warm_reader();
                }
            }
            let root = workspace_root()?;
            // Every test below the CLI and the UI says why it is there. The
            // check reads the sources in a moment, so it reports first, and
            // the tests still run.
            let reasons = test_reasons::check(&root)?;
            println!("{}", test_reasons::report(&reasons));
            let mut failures = coverage::run_tests(
                &sh,
                &root,
                &coverage::TestRun {
                    layers,
                    scenarios,
                    slices_into,
                },
            )?;
            if !no_report {
                coverage::refresh_report(&root);
            }
            if !reasons.missing.is_empty() {
                eprintln!("{}", test_reasons::report(&reasons));
                failures.push(format!(
                    "{} test modules and test files without a reason (listed above)",
                    reasons.missing.len()
                ));
            }
            if !failures.is_empty() {
                bail!("tests failed: {}", failures.join("; "));
            }
            Ok(())
        }
        Command::Coverage {
            no_ui,
            layers,
            this_platform,
            platforms,
            force,
        } => {
            let layers = match (no_ui, layers.is_empty()) {
                (true, true) => vec!["cli".to_owned(), "crate".to_owned()],
                (true, false) => layers.into_iter().filter(|l| l != "ui").collect(),
                (false, _) => layers,
            };
            if no_ui && layers.is_empty() {
                bail!(
                    "--no-ui leaves no layer to run; drop it, or name another layer with --layer cli or --layer crate"
                );
            }
            let platforms = coverage::platforms_to_measure(
                this_platform,
                &platforms,
                cfg!(target_os = "macos"),
            )?;
            coverage::coverage(&sh, &workspace_root()?, &layers, &platforms, force)
        }
        Command::CoverageMerge => coverage::merge(&workspace_root()?),
        Command::CoverageCheck { baseline } => coverage::check(&sh, &workspace_root()?, baseline),
        Command::BundleMacos => bundle_macos(&sh),
        Command::Specimen => specimen(&sh),
        Command::Linux {
            scenarios,
            build_only,
            no_ui,
            files,
            run,
            times: _,
        } => {
            if build_only {
                let toolchain = pinned_toolchain_arg(&root);
                cmd!(
                    sh,
                    "docker build --build-arg {toolchain} -t loveletter-linux tools/linux"
                )
                .run()?;
                return Ok(());
            }
            if let Some(command) = run {
                return linux_tests(&sh, false, false, &files, &[], &[], Some(&command));
            }
            if let Some((tests, times)) = &single {
                return linux_one_test(&sh, &files, tests, *times);
            }
            scenario_names::check(&root, "cargo xtask linux", "launch_and_quit", &scenarios)?;
            if scenarios.is_empty() {
                linux_tests(&sh, no_ui, true, &files, &[], &[], None)
            } else {
                linux_tests(
                    &sh,
                    false,
                    false,
                    &files,
                    &["ui".to_owned()],
                    &scenarios,
                    None,
                )
            }
        }
        Command::UiMacos {
            tests, host: true, ..
        } => {
            if let Some(name) = tests.iter().find(|name| name.contains("::")) {
                bail!(
                    "`--host` runs whole files on this Mac. One test runs alone in the VM: `cargo xtask ui-macos {name}`"
                );
            }
            ui_macos(&sh, &tests)
        }
        Command::UiMacos {
            run: Some(command), ..
        } => macos_vm::run_in_vm(&sh, &workspace_root()?, &command),
        Command::UiMacos { files, .. } if single.is_some() => {
            let (tests, times) = single.unwrap_or_default();
            macos_vm::one_test(&sh, &root, &tests, times, &files)
        }
        Command::UiMacos {
            tests,
            setup,
            macos,
            files,
            ..
        } => macos_vm::ui_macos_vm(
            &sh,
            &workspace_root()?,
            &tests,
            setup.then_some(macos.as_str()),
            true,
            &files,
        ),
        Command::WinappsdkBindings => winappsdk::bindings(&sh, &workspace_root()?),
        Command::UiWindows {
            tests,
            setup,
            iso,
            run,
            desktop,
            files,
            screen,
            keys,
            from,
            measured,
            x64,
            screens,
            times: _,
            stop_when_idle: _,
        } => {
            if single.is_some() && measured {
                bail!(
                    "a run of one test measures nothing, so it takes no --measured. Drop the flag, or name the whole file to run it measured"
                );
            }
            let task = match (&run, setup) {
                _ if single.is_some() => {
                    let (tests, times) = single.as_ref().map_or((&[][..], 1), |(t, n)| (t, *n));
                    windows_vm::Task::OneTest {
                        tests,
                        times,
                        x64,
                        screens: screens.as_deref(),
                    }
                }
                _ if screen.is_some() || !keys.is_empty() => windows_vm::Task::Look {
                    screen: screen.as_deref(),
                    keys: &keys,
                },
                (Some(command), _) => windows_vm::Task::Run { command, desktop },
                (None, true) => windows_vm::Task::Setup {
                    iso: iso.as_deref(),
                },
                (None, false) => windows_vm::Task::Scenarios {
                    tests: &tests,
                    from: from.as_deref(),
                    measured,
                    x64,
                    screens: screens.as_deref(),
                },
            };
            windows_vm::ui_windows(&sh, &workspace_root()?, task, &files)
        }
        Command::FontDiff { a, b, most } => font_diff::font_diff(&workspace_root()?, &a, &b, most),
        Command::Windows { layers, files } => windows_vm::ui_windows(
            &sh,
            &workspace_root()?,
            windows_vm::Task::Gate { layers: &layers },
            &files,
        ),
        Command::Picture { out, platforms } => {
            picture::take(&sh, &workspace_root()?, &out, &platforms)
        }
        Command::UiAll { tests, .. } => ui_all(&sh, &workspace_root()?, &tests, single.as_ref()),
        Command::Prune {
            target_dir,
            dry_run,
            in_background,
            after_gate,
            after_background,
        } => {
            let target = match target_dir {
                Some(dir) => dir,
                None => target_dir_in_use()?,
            };
            if after_background {
                prune::wait_for_background(&target);
            }
            if let Some(profile) = in_background {
                let mut gate = std::io::stdin();
                let gate: Option<&mut dyn std::io::Read> = after_gate.then_some(&mut gate);
                prune::prune_in_background(&target, &profile, gate)
            } else if dry_run {
                prune::dry_run_and_report(&target)
            } else {
                prune::prune_and_report(&target).map(|_| ())
            }
        }
        Command::Merge { branch, remove } => merge::merge(&sh, &root, &branch, remove),
        Command::Suite { recorded: true, .. } => suite::say_what_is_recorded(&root),
        Command::Suite { tests, .. } => suite::run(&root, "suite", &tests),
        Command::Worktree { change } => start_a_change(&sh, &root, &change),
        Command::WindowsToolchain => windows_toolchain::install(&sh),
        Command::WindowsParity { done } => windows_parity::run(&workspace_root()?, &done),
        Command::Templates { names } => templates::run(&workspace_root()?, &names),
        Command::Corpus { accept, fonts } => corpus::run(&workspace_root()?, accept, &fonts),
        Command::Unihan { dir } => unihan::run(&workspace_root()?, &dir),
        Command::HanIds { file } => han_ids::run(&workspace_root()?, &file),
        Command::HanVariants { dir } => han_variants::run(&workspace_root()?, &dir),
        Command::Reference { text, out } => {
            cmd!(
                sh,
                "cargo run -p loveletter-ui-macos --bin reference -- {text} {out}"
            )
            .run()?;
            Ok(())
        }
        Command::Compare { text } => compare(&sh, &text),
        Command::ComparePage { text } => compare_page(&sh, &text),
    }
}

/// The single tests that a command line asks for, and how many times to run
/// them: `Some` when the names are of the form `<file>::<test>` (see
/// `one_test`). The run's first line is printed here, before any other, and
/// a name that cannot run is refused before a container or a VM starts.
fn single_tests(root: &Path, command: &Command) -> Result<Option<(Vec<one_test::OneTest>, u32)>> {
    let (tag, command, example, names, times) = match command {
        Command::Linux {
            scenarios,
            times,
            build_only: false,
            run: None,
            ..
        } => (
            "linux",
            "cargo xtask linux",
            "launch_and_quit",
            scenarios,
            times,
        ),
        Command::UiMacos {
            tests,
            times,
            host: false,
            setup: false,
            run: None,
            ..
        } => (
            "ui-macos",
            "cargo xtask ui-macos",
            "launch_and_quit",
            tests,
            times,
        ),
        Command::UiWindows {
            tests,
            times,
            setup: false,
            run: None,
            from: None,
            screen: None,
            stop_when_idle: false,
            keys,
            ..
        } if keys.is_empty() => (
            "ui-windows",
            "cargo xtask ui-windows",
            "windows_driver",
            tests,
            times,
        ),
        Command::UiAll { tests, times } => (
            "ui-all",
            "cargo xtask ui-all",
            "launch_and_quit",
            tests,
            times,
        ),
        _ => return Ok(None),
    };
    let asked = one_test::Asked {
        command,
        example,
        names,
        times: *times,
    };
    let Some(tests) = one_test::read(root, &asked)? else {
        return Ok(None);
    };
    let times = times.unwrap_or(1);
    println!("{}", one_test::first_line(tag, command, &tests, times));
    Ok(Some((tests, times)))
}

/// The Linux gate in a container. The container builds a copy of the tree
/// (HEAD and the files that differ from it, or only the `files` named),
/// mounted at /work, so that edits made during the run cannot reach it
/// (see `snapshot`). It builds into its own target directory and cargo
/// registry (named volumes, kept between runs) so nothing collides with the
/// host's. Its tests run instrumented (`cargo xtask test`) and keep their
/// coverage as Linux slices in target/coverage/slices/linux/: this tree's
/// target/coverage is mounted over the copy's. The report is then assembled
/// here, with this Mac's slices beside them. `checks` runs fmt and clippy
/// first, as the gate does; `cargo xtask coverage --all` leaves them out.
///
/// The build volume outlives every container. A run that stops short (a
/// disk that filled, a container ended from outside) leaves its caches
/// behind. So every run prunes the volume before it starts and after it
/// ends. It reads Docker's disk both times and reports what it found. A
/// volume that would fill the disk is removed, and the next run rebuilds it.
fn linux_tests(
    sh: &Shell,
    no_ui: bool,
    checks: bool,
    files: &[PathBuf],
    layers: &[String],
    scenarios: &[String],
    command: Option<&str>,
) -> Result<()> {
    let image = "loveletter-linux";
    let root = workspace_root()?;
    // The parts of the run are timed, for the line at its end: a run of one
    // scenario took 7 to 9 minutes on 2026-11-27, and nothing said which
    // part of it the two tests' one minute was (item 538).
    let started = std::time::Instant::now();
    snapshot::check_files(&root, files)?;
    docker_ready(sh)?;
    let copy = snapshot::take(&root, &snapshot::place()?, "linux", files)?;
    eprintln!("linux: {}", copy.summary());
    let copied = started.elapsed();
    let tools = copy.dir.join("tools/linux");
    let toolchain = pinned_toolchain_arg(&root);
    cmd!(
        sh,
        "docker build --build-arg {toolchain} -t {image} {tools}"
    )
    .run()?;
    let image_built = started.elapsed();
    let mount = format!("{}:/work", copy.dir.display());
    let coverage = coverage::report_dir(&root);
    std::fs::create_dir_all(&coverage).with_context(|| format!("create {}", coverage.display()))?;
    let coverage = format!("{}:/work/target/coverage", coverage.display());
    wait_for_the_build_volume(sh, image, std::time::Duration::from_secs(20))?;
    let volume_free = started.elapsed();
    containers_start(image)?;
    care_for_volume(sh, image, "before the run");
    let cared_before = started.elapsed();
    // Only the shared session bus is started here: every app joins the same
    // AT-SPI registry. The UI layer gives each scenario its own Xvfb display
    // and window manager (see coverage::linux_ui_scenarios). A window manager
    // makes window focus real: without one, `present()` cannot route a key to
    // a newly opened editor or sheet. The window manager runs with the
    // configuration in tools/linux, which binds no keys of its own. So every
    // chord that a scenario sends reaches the app.
    let lint = if no_ui {
        "cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && "
    } else {
        "cargo fmt --all -- --check && cargo clippy --workspace --all-targets --features loveletter-ui-blackbox/ui -- -D warnings && "
    };
    // The container runs the xtask that it builds in the volume, not
    // through the alias, which would build it in the copy's target folder on
    // this Mac's disk.
    // The layers to run: those the caller named, or every one. A layer whose
    // slices still describe the tree is not among them (see `coverage`).
    let chosen: Vec<String> = if layers.is_empty() {
        let mut all = vec!["ui".to_owned(), "cli".to_owned(), "crate".to_owned()];
        if no_ui {
            all.retain(|l| l != "ui");
        }
        all
    } else {
        layers.to_vec()
    };
    let flags: Vec<String> = chosen.iter().map(|l| format!("--layer {l}")).collect();
    // Scenario names follow the layer flags; none means every scenario.
    let flags = format!("{} {}", flags.join(" "), scenarios.join(" "));
    let flags = flags.trim();
    let tests = if chosen.iter().any(|l| l == "ui") {
        format!(
            "dbus-run-session -- env GTK_A11Y=atspi GDK_BACKEND=x11 {XTASK_IN_VOLUME} test {flags} --no-report"
        )
    } else {
        format!("{XTASK_IN_VOLUME} test {flags} --no-report")
    };
    let checks = format!("{}{tests}", if checks { lint } else { "" });
    // `--run`: the person's own command in place of the gate. Running one
    // test in the container took a `docker run` put together by hand, with
    // the volumes and a copy of the tree (2026-11-22, item 383).
    let checks = command.map_or(checks, str::to_owned);
    // The target volume outlives the container. So the run ends with a
    // prune, whether the gate passed or failed, and reports the gate's own
    // result. It first waits for the prunes that the gate left in the
    // background, since the container stops them when it ends. The prune is
    // built first and run as a binary, so it still runs when the gate failed
    // to compile or the disk filled up. A tree whose
    // xtask does not build falls back on the last run's binary. With neither,
    // the `care_for_volume` call after the run does the prune. Incremental
    // caches give no benefit in a run that compiles each crate once.
    // The xtask's build and the prune say how long they took: they are
    // the parts of a run in the container that no test's time shows.
    let gate = format!(
        "began=$(date +%s); cargo build -q -p xtask --target-dir /work/target-linux/xtask; echo \"linux: the build of the xtask in the container took $(($(date +%s) - began)) s\"; ({checks}); status=$?; began=$(date +%s); {XTASK_IN_VOLUME} prune --after-background || echo 'linux: the build volume was not pruned by the gate'; echo \"linux: the prune in the container took $(($(date +%s) - began)) s\"; exit $status"
    );
    // The container has no git of its own, so the slices name the copy.
    let tree: Vec<String> = coverage_slices::Stamp::env_for_copy(&copy.commit, copy.dirty())
        .into_iter()
        .flat_map(|(k, v)| ["-e".to_owned(), format!("{k}={v}")])
        .collect();
    // The container is named, so that a run which goes silent can be asked
    // what it last said, and stopped (item 251). It takes fewer cores than
    // the machine has, so a run beside this Mac's own layers still leaves
    // them one.
    let name = format!("loveletter-gate-{}", std::process::id());
    let parent = std::process::id().to_string();
    let cpus = cores_for_the_container();
    let cpus = cpus.to_string();
    let rustup = toolchain_in_the_container(&toolchain);
    // A `cargo xtask picture` run gives the container the folder that its
    // picture goes into.
    let mut tree = tree;
    if let Some(out) = picture::wanted() {
        tree.extend([
            "-v".to_owned(),
            format!("{}:/pictures", out.display()),
            "-e".to_owned(),
            format!("{}=/pictures", picture::DIR_SWITCH),
        ]);
    }
    // What a person set to look into a scenario reaches the container too:
    // the time of each step and the tree that a failed step prints. Without
    // this, a slow scenario on Linux could only be timed as a whole.
    tree.extend(switches_for_the_container());
    say_when_docker_is_held_down();
    // The container keeps what its UI scenarios print in a folder that this
    // Mac shares with it. A stage of an earlier run must not pass for this
    // one's, so its files go before the container starts.
    let stage = running_scenarios::stage_dir(&coverage::report_dir(&root), "linux");
    if command.is_none() {
        running_scenarios::clear(&stage)?;
    }
    let began = std::time::SystemTime::now();
    let watcher = watch_the_gate(&name);
    stop_when_this_run_is_gone(&format!("docker stop {name}"), 5);
    let run = cmd!(
        sh,
        "docker run --rm --name {name} --label loveletter-gate-parent={parent} --cpus {cpus} -v {mount} -v {coverage} -v {TARGET_VOLUME}:/work/target-linux -v loveletter-linux-registry:/usr/local/cargo/registry -e CARGO_TARGET_DIR=/work/target-linux -e CARGO_INCREMENTAL=0 -e {rustup} -e LOVELETTER_UI_TIMEOUT_SECS=60 {tree...} -w /work {image} bash -lc {gate}"
    );
    eprintln!("$ {run}");
    let run = until_the_watcher_gives_up(run.into(), &watcher);
    let container_ended = started.elapsed();
    let lost_at = watcher.engine_lost_at();
    let engine_answered = watcher.engine_answered();
    let stalled = watcher.finish();
    let watcher_ended = started.elapsed();
    // Whatever stopped the run, the scenarios that had not ended are named
    // last, each with the test that it ran, and its last lines right
    // above that.
    let left = if command.is_none() {
        running_scenarios::Stage::at(&stage).not_ended()
    } else {
        Vec::new()
    };
    let print_what_was_left = || {
        for block in left.iter().filter_map(running_scenarios::not_ended_block) {
            eprintln!("{block}");
        }
    };
    let left_in_words = running_scenarios::not_ended_in_words(&left);
    if let Some(at) = lost_at {
        // The engine is gone, so nothing is asked of it that this run would
        // wait for: the container gets one request to stop, in case the
        // engine comes back, and the volume waits for the next run's care.
        let _ = std::process::Command::new("docker")
            .args(["stop", &name])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if command.is_none() {
            coverage::refresh_report(&root);
        }
        let slices = coverage::slices_dir(&root).join("linux");
        let without = docker_engine::without_a_slice(&chosen, began, |layer| {
            docker_engine::newest_file(&slices.join(layer))
        });
        // A command of the person's own leaves no slices to speak of.
        let without = command.is_none().then_some(without.as_slice());
        print_what_was_left();
        bail!(
            "{}{left_in_words}",
            docker_engine::lost_message(&at, without, &docker_engine::run_this_again("linux"))
        );
    }
    care_for_volume(sh, image, "after the run");
    let cared_after = started.elapsed();
    if command.is_none() {
        coverage::refresh_report(&root);
    }
    eprintln!(
        "{}",
        one_test::parts_line(
            "linux",
            &[
                ("for the copy of the tree", copied),
                ("for the image", image_built.saturating_sub(copied)),
                (
                    "until no other container held the build volume",
                    volume_free.saturating_sub(image_built)
                ),
                (
                    "for a container to start and Docker's disk to be read",
                    cared_before.saturating_sub(volume_free)
                ),
                (
                    "in the container",
                    container_ended.saturating_sub(cared_before)
                ),
                (
                    "for the container's watcher to end",
                    watcher_ended.saturating_sub(container_ended)
                ),
                (
                    "for Docker's disk to be read again",
                    cared_after.saturating_sub(watcher_ended)
                ),
                (
                    "for the report",
                    started.elapsed().saturating_sub(cared_after)
                ),
            ]
        )
    );
    print_what_was_left();
    if let Some(last) = stalled {
        bail!(
            "{}{}",
            running_scenarios::silent_container_message(
                SILENT_MINUTES,
                &last,
                engine_answered,
                &left
            ),
            copy.failure_hint(&root)
        );
    }
    let hint = copy.failure_hint(&root);
    match run {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => {
            bail!("the Linux gate failed: `docker run` ended with {status}.{left_in_words}{hint}")
        }
        Err(e) => Err(anyhow::Error::from(e).context(format!(
            "the Linux gate failed: `docker run` could not start.{hint}"
        ))),
    }
}

/// `cargo xtask linux <file>::<test>`: single tests of UI scenarios in the
/// container, alone (see `one_test`). The run takes the copy of the tree,
/// the image and the build volume as a whole run does, and leaves out what
/// a gate adds: the build of the xtask in the container, the instrumented
/// build, the coverage, the second run, the prune, the two readings of
/// Docker's disk and the report. The container builds plainly in the
/// volume's `debug` folder, which stays between runs, and
/// `tools/linux/run-one-test.sh` runs the tests with their output as it
/// comes. A run that fails leaves its record in `target/coverage/failed/`,
/// which the container shares with this Mac.
fn linux_one_test(
    sh: &Shell,
    files: &[PathBuf],
    tests: &[one_test::OneTest],
    times: u32,
) -> Result<()> {
    let image = "loveletter-linux";
    let root = workspace_root()?;
    let started = std::time::Instant::now();
    snapshot::check_files(&root, files)?;
    docker_ready(sh)?;
    let copy = snapshot::take(&root, &snapshot::place()?, "linux", files)?;
    eprintln!("linux: {}", copy.summary());
    let copied = started.elapsed();
    let tools = copy.dir.join("tools/linux");
    let toolchain = pinned_toolchain_arg(&root);
    cmd!(
        sh,
        "docker build -q --build-arg {toolchain} -t {image} {tools}"
    )
    .ignore_stdout()
    .run()?;
    let image_built = started.elapsed();
    // A second look three seconds after an empty answer, not twenty: this
    // run prunes nothing, and cargo's own lock keeps two builds in one
    // folder apart.
    wait_for_the_build_volume(sh, image, std::time::Duration::from_secs(3))?;
    containers_start(image)?;
    let volume_free = started.elapsed();
    let mount = format!("{}:/work", copy.dir.display());
    let coverage = coverage::report_dir(&root);
    std::fs::create_dir_all(&coverage).with_context(|| format!("create {}", coverage.display()))?;
    let coverage = format!("{}:/work/target/coverage", coverage.display());
    let switches = switches_for_the_container();
    let name = format!("loveletter-gate-{}", std::process::id());
    let parent = std::process::id().to_string();
    let cpus = cores_for_the_container().to_string();
    let rustup = toolchain_in_the_container(&toolchain);
    let script = format!(
        "dbus-run-session -- env GTK_A11Y=atspi GDK_BACKEND=x11 bash tools/linux/run-one-test.sh {}",
        one_test::script_arguments(tests, times).join(" ")
    );
    say_when_docker_is_held_down();
    let watcher = watch_the_gate(&name);
    stop_when_this_run_is_gone(&format!("docker stop {name}"), 5);
    let run = cmd!(
        sh,
        "docker run --rm --name {name} --label loveletter-gate-parent={parent} --cpus {cpus} -v {mount} -v {coverage} -v {TARGET_VOLUME}:/work/target-linux -v loveletter-linux-registry:/usr/local/cargo/registry -e CARGO_TARGET_DIR=/work/target-linux -e CARGO_INCREMENTAL=0 -e {rustup} -e LOVELETTER_UI_TIMEOUT_SECS=60 {switches...} -w /work {image} bash -lc {script}"
    );
    eprintln!("$ {run}");
    let run = until_the_watcher_gives_up(run.into(), &watcher);
    let container_ended = started.elapsed();
    let lost_at = watcher.engine_lost_at();
    let stalled = watcher.finish();
    eprintln!(
        "{}",
        one_test::parts_line(
            "linux",
            &[
                ("for the copy of the tree", copied),
                ("for the image", image_built.saturating_sub(copied)),
                (
                    "until no other container held the build volume and one started",
                    volume_free.saturating_sub(image_built)
                ),
                (
                    "in the container",
                    container_ended.saturating_sub(volume_free)
                ),
                (
                    "for the container's watcher to end",
                    started.elapsed().saturating_sub(container_ended)
                ),
            ]
        )
    );
    let again = format!(
        "cargo xtask linux {}",
        one_test::script_arguments(tests, times)[1..].join(" ")
    );
    if let Some(at) = lost_at {
        bail!(
            "Docker's engine stopped answering at {at}, so the run of the test was cut short. Once Docker answers again, run `{again}`"
        );
    }
    if let Some(last) = stalled {
        bail!(
            "the container wrote nothing for {SILENT_MINUTES} minutes and was stopped. Its last line was: {last}"
        );
    }
    let hint = copy.failure_hint(&root);
    match run {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => {
            bail!(
                "the run of single tests failed in the container: `docker run` ended with {status}. The test's output is above.{hint}"
            )
        }
        Err(e) => Err(anyhow::Error::from(e).context(format!(
            "the run of single tests failed: `docker run` could not start.{hint}"
        ))),
    }
}

/// The switches of this run that reach the scenarios in the container, as
/// `-e` arguments of `docker run` (see [`PASSED_INTO_THE_CONTAINER`]). A
/// scenario that fails prints what the driver could see, unless the person
/// set that switch themselves: a failure in a whole run cannot be had again
/// on demand, and `join_hand_forms` failed three whole runs with "element
/// not found" and nothing to read why.
fn switches_for_the_container() -> Vec<String> {
    let mut switches = Vec::new();
    for switch in PASSED_INTO_THE_CONTAINER {
        if let Some(value) = std::env::var_os(switch) {
            switches.extend([
                "-e".to_owned(),
                format!("{switch}={}", value.to_string_lossy()),
            ]);
        }
    }
    if std::env::var_os("LOVELETTER_UI_TREE").is_none() {
        switches.extend(["-e".to_owned(), "LOVELETTER_UI_TREE=1".to_owned()]);
    }
    switches
}

/// How many cores the container takes. It takes fewer than the machine
/// has, so a run beside this Mac's own layers still leaves them one, and
/// half of them when a VM run, this Mac's layers or the whole CLI suite
/// use the machine too.
fn cores_for_the_container() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let vm_runs = [macos_vm::run_lock_path(), windows_vm::run_lock_path()]
        .into_iter()
        .flatten()
        .any(|lock| run_lock::held(&lock));
    let beside_this_macs_layers =
        BESIDE_THIS_MACS_LAYERS.load(std::sync::atomic::Ordering::Relaxed);
    // A run of the whole CLI suite on this Mac takes every core that it
    // gets (see `suite`).
    let suite_runs = suite::runs_now();
    let cpus = container_cores(cores, vm_runs || beside_this_macs_layers || suite_runs);
    if beside_this_macs_layers {
        eprintln!(
            "linux: this Mac's own layers run beside the container, so it takes {cpus} of the {cores} cores"
        );
    } else if vm_runs {
        eprintln!(
            "linux: a VM run is using this Mac too, so the container takes {cpus} of its {cores} cores"
        );
    } else if suite_runs {
        eprintln!(
            "linux: the whole CLI suite runs on this Mac too, so the container takes {cpus} of its {cores} cores"
        );
    }
    cpus
}

/// Wait until no other container of `image` runs. Two runs would share the
/// target volume and interfere with each other's build, so the second waits
/// for the first. Docker under load can answer late, or not at all: a
/// question that fails is asked again, and one empty answer is not believed
/// until a second one agrees, `confirm_after` later. A Docker that never
/// answers stops the run with its error rather than letting it share the
/// volume.
fn wait_for_the_build_volume(
    sh: &Shell,
    image: &str,
    confirm_after: std::time::Duration,
) -> Result<()> {
    let mut said = false;
    let mut empty_answers = 0;
    let mut failures = 0;
    loop {
        match cmd!(sh, "docker ps -q --filter ancestor={image}")
            .quiet()
            .read()
        {
            Ok(ids) if ids.trim().is_empty() => {
                empty_answers += 1;
                if empty_answers == 2 {
                    break;
                }
            }
            Ok(ids) => {
                empty_answers = 0;
                // A gate killed from outside leaves its container running, and
                // this loop would wait for it for hours. The container carries
                // the pid of the gate that started it, so a container whose
                // gate is gone can be stopped (item 251).
                if let Some(orphan) = orphaned_gate(sh, ids.trim()) {
                    eprintln!(
                        "linux: stopping {orphan}, whose gate is no longer running; it still held the build volume"
                    );
                    // A stop that works leaves no container, and the next
                    // look finds none. A stop that fails counts as a failed
                    // question, so a container that cannot be stopped ends
                    // the run instead of holding it in this loop.
                    if cmd!(sh, "docker stop {orphan}").quiet().run().is_err() {
                        failures += 1;
                        if failures == 9 {
                            bail!(
                                "Docker could not stop {orphan}, a gate container whose gate is gone and which holds the build volume. Stop it by hand (`docker rm -f {orphan}`) and run the gate again"
                            );
                        }
                    }
                }
                if !said {
                    eprintln!(
                        "linux: another loveletter-linux container is running; waiting for it to finish"
                    );
                    said = true;
                }
            }
            Err(error) => {
                empty_answers = 0;
                failures += 1;
                if failures == 9 {
                    return Err(error).context(
                        "Docker did not answer `docker ps` nine times, so this run cannot tell \
                         whether another container is using the volume",
                    );
                }
                if !said {
                    eprintln!("linux: Docker did not answer `docker ps`; asking again");
                    said = true;
                }
            }
        }
        // An empty answer is asked again after `confirm_after`; a container
        // that runs, or a Docker that did not answer, after 20 seconds.
        std::thread::sleep(if empty_answers > 0 {
            confirm_after
        } else {
            std::time::Duration::from_secs(20)
        });
    }
    Ok(())
}

/// Run `docker run` and wait for it, or for the watcher to give up on its
/// container. `docker run` waits without end for an engine that is gone: on
/// 2026-11-25 the watcher's `docker stop` got a 500 from the engine, and
/// the run stood for 15 minutes until a person stopped it (item 505). So
/// once the watcher gives up, this ends `docker run` itself.
fn until_the_watcher_gives_up(
    mut run: std::process::Command,
    watcher: &Watcher,
) -> std::io::Result<std::process::ExitStatus> {
    let mut child = run.spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if watcher.gave_up() {
            let _ = child.kill();
            return child.wait();
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// The programs that run Docker's VM on a Mac, the one that does the work
/// first: the system's own service that runs a VM, then Docker's programs
/// that start it.
const DOCKER_HOSTS: [&str; 3] = [
    "com.apple.Virtualization.VirtualMachine",
    "com.docker.virtualization",
    "Docker Desktop",
];

/// Say so when macOS holds Docker down while it favours another program
/// (see `held_down`). The run goes on: Docker was seen at priority 4 beside
/// a favoured program once, and nobody has measured what a container loses there.
fn say_when_docker_is_held_down() {
    if let Some(held) = held_down::held_down_now(&DOCKER_HOSTS) {
        eprintln!(
            "linux: {}, so the container may run slowly or go quiet; the run goes on and asks Docker's engine whenever the container is quiet for a minute",
            held.facts("Docker")
        );
    }
}

/// Set by `cargo xtask coverage` when it runs this Mac's own layers and
/// then the macOS VM beside the Linux container: the container then takes
/// half of the cores from its start.
pub static BESIDE_THIS_MACS_LAYERS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Give this run's gate container every core but one, once nothing else of
/// the run needs them. A coverage run starts the container on half of the
/// cores, beside this Mac's own layers and the VM. Those end first, and the
/// container then went on alone on its half: on 2026-11-13 the Linux CLI
/// layer took 73 minutes on 5 of 10 cores, with every one of them busy,
/// while the Mac's layer had ended after 22. Docker changes the cores of a
/// running container; the test programs that start after that see them.
pub fn give_the_container_the_idle_cores() {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let cpus = container_cores(cores, false).to_string();
    let name = format!("loveletter-gate-{}", std::process::id());
    let changed = std::process::Command::new("docker")
        .args(["update", "--cpus", &cpus, &name])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match changed {
        Ok(status) if status.success() => eprintln!(
            "linux: this Mac's own layers are done, so the container now takes {cpus} of the {cores} cores"
        ),
        // The container may have ended in this moment; nothing is lost.
        _ => eprintln!("linux: the container kept its cores (docker update did not take)"),
    }
}

/// How many of the machine's `cores` the gate container takes. Alone, it
/// leaves one core to the Mac. Beside a VM run, or beside this Mac's own
/// test layers, it takes half: the two
/// together otherwise ask for more cores than there are, and a scenario in
/// either then misses a wait that it makes on an idle machine (item 261).
fn container_cores(cores: usize, shared: bool) -> usize {
    let taken = if shared {
        cores / 2
    } else {
        cores.saturating_sub(1)
    };
    taken.max(1)
}

/// Watch a named gate container while it runs: a container that has written
/// no line on either stream for [`SILENT_MINUTES`] is stopped, and the run
/// then fails with the last line it wrote. A UI scenario that runs writes a
/// line every minute (`running_scenarios::STILL_RUNNING_EVERY`), so a
/// scenario that hangs is ended by its own limit and not taken for silence. A wedged Docker daemon otherwise holds a run for
/// hours (item 251).
struct Watcher {
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    stalled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The time of day at which Docker's engine stopped answering, once the
    /// watcher has found it lost (see `docker_engine`).
    engine_lost: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// Whether the engine gave its version when the watcher last asked it.
    /// True until a question brings none.
    engine_answered: std::sync::Arc<std::sync::atomic::AtomicBool>,
    last: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn watch_the_gate(name: &str) -> Watcher {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let done = Arc::new(AtomicBool::new(false));
    let stalled = Arc::new(AtomicBool::new(false));
    let last: Arc<std::sync::Mutex<Option<String>>> = Arc::new(std::sync::Mutex::new(None));
    let engine_lost: Arc<std::sync::Mutex<Option<String>>> = Arc::new(std::sync::Mutex::new(None));
    let (done_for, stalled_for, last_for, name) =
        (done.clone(), stalled.clone(), last.clone(), name.to_owned());
    let lost_for = engine_lost.clone();
    let engine_answered = Arc::new(AtomicBool::new(true));
    let answered_for = engine_answered.clone();
    let thread = std::thread::spawn(move || {
        let mut quiet_since = std::time::Instant::now();
        // What the engine answered since the container last wrote a line or
        // the engine last lived, and when it first gave no version.
        let mut answers: Vec<docker_engine::Answer> = Vec::new();
        let mut first_refusal = String::new();
        while !done_for.load(Ordering::Relaxed) {
            // The 30 seconds between two looks pass in short waits, so that
            // a run which has ended is not kept for the rest of them: a run
            // of one scenario waited 1, 13 and 26 seconds for this thread to
            // end (2026-11-28).
            let look_at = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while std::time::Instant::now() < look_at && !done_for.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            if done_for.load(Ordering::Relaxed) {
                break;
            }
            let line = last_line_written(&name);
            let changed = {
                let mut last = last_for.lock().unwrap_or_else(|p| p.into_inner());
                if !line.is_empty() && Some(&line) != last.as_ref() {
                    *last = Some(line.clone());
                    true
                } else {
                    false
                }
            };
            if changed {
                quiet_since = std::time::Instant::now();
                answers.clear();
                continue;
            }
            // A quiet container is a long test or a lost engine, and only
            // the engine can say which. It gets two questions each time, so
            // that two refusals end the wait ten seconds apart.
            if quiet_since.elapsed() >= docker_engine::QUIET_BEFORE_ASKING {
                for question in 0..2 {
                    if question == 1 {
                        std::thread::sleep(docker_engine::ASK_AGAIN_AFTER);
                    }
                    if done_for.load(Ordering::Relaxed) {
                        return;
                    }
                    match docker_engine::ask() {
                        docker_engine::Answer::Lives => {
                            answered_for.store(true, Ordering::Relaxed);
                            answers.clear();
                            break;
                        }
                        answer => {
                            answered_for.store(false, Ordering::Relaxed);
                            if answers.is_empty() {
                                first_refusal = docker_engine::time_of_day();
                            }
                            answers.push(answer);
                        }
                    }
                    if docker_engine::is_lost(&answers) {
                        *lost_for.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some(first_refusal.clone());
                        return;
                    }
                }
            }
            if quiet_since.elapsed() > std::time::Duration::from_secs(SILENT_MINUTES * 60) {
                // The stop has a limit of its own: an engine that answers
                // nothing would hold this thread, and the run with it.
                let mut stop = std::process::Command::new("docker");
                stop.args(["stop", &name]);
                let _ = finished_within(&mut stop, std::time::Duration::from_secs(60));
                stalled_for.store(true, Ordering::Relaxed);
                break;
            }
        }
    });
    Watcher {
        done,
        stalled,
        engine_lost,
        engine_answered,
        last,
        thread: Some(thread),
    }
}

/// The newest line that the container wrote, on either of its streams, with
/// the time that Docker stamped it with; empty when Docker gave none. Cargo
/// writes its progress to the standard error, so a build is only heard there.
/// The stamp tells two equal lines apart, so a test that prints the same line
/// twice still counts as written.
fn last_line_written(name: &str) -> String {
    let mut logs = std::process::Command::new("docker");
    logs.args(["logs", "--timestamps", "--tail", "1", name]);
    // An engine that answers nothing would hold the watcher here.
    let Some(out) = output_within(&mut logs, std::time::Duration::from_secs(20)) else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    // Each stream gives its own newest line. The later stamp sorts last.
    let mut lines: Vec<String> = [out.stdout, out.stderr]
        .iter()
        .flat_map(|stream| {
            String::from_utf8_lossy(stream)
                .lines()
                .map(|l| l.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|l| !l.is_empty())
        .collect();
    lines.sort();
    lines.pop().unwrap_or_default()
}

impl Watcher {
    /// Whether the watcher has given up on the container: it stopped it for
    /// silence, or Docker's engine is lost.
    fn gave_up(&self) -> bool {
        self.stalled.load(std::sync::atomic::Ordering::Relaxed) || self.engine_lost_at().is_some()
    }

    /// When Docker's engine stopped answering, if the watcher found it lost.
    fn engine_lost_at(&self) -> Option<String> {
        self.engine_lost
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Whether Docker's engine gave its version when the watcher last asked.
    fn engine_answered(&self) -> bool {
        self.engine_answered
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Stop watching, and say whether the container was stopped for silence.
    fn finish(mut self) -> Option<String> {
        self.done.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if self.stalled.load(std::sync::atomic::Ordering::Relaxed) {
            let last = self.last.lock().unwrap_or_else(|p| p.into_inner()).clone();
            return Some(last.unwrap_or_default());
        }
        None
    }
}

/// How long the gate container may print nothing before the run stops it.
const SILENT_MINUTES: u64 = 10;

/// The variables of this run that the scenarios in the container get as
/// well: `LOVELETTER_UI_TIMES` prints how long each step took, and
/// `LOVELETTER_UI_TREE` prints what the driver could see when a step fails.
/// `LOVELETTER_UI_TIMEOUT_SECS` is how long a step waits for a control; it
/// comes after the container's own 60 in the command, and docker takes the
/// last value. Without it, a look at a new dialog through a step that
/// fails on purpose waited the whole minute, whatever the person had set.
/// `LOVELETTER_UI_SCENARIO_LIMIT_SECS` is how long one scenario may run.
const PASSED_INTO_THE_CONTAINER: [&str; 4] = [
    "LOVELETTER_UI_TIMES",
    "LOVELETTER_UI_TREE",
    "LOVELETTER_UI_TIMEOUT_SECS",
    running_scenarios::LIMIT_SWITCH,
];

/// Run `stop` once this run is gone, however it ended. A run that is
/// stopped from outside cannot stop its own container: it gets no chance to
/// act. So a small shell loop watches for it: every `seconds` it asks
/// whether this process still lives (`kill -0`), and when it does not, it
/// runs `stop`. The loop stands in a process group of its own, so that what
/// ends this run and its children leaves the loop alive. After a run that
/// ended by itself the container is gone already, and `stop` finds nothing
/// to do. Until 2026-11-13 a stopped gate left its container with the build
/// volume and five cores until the next gate found it (item 251).
fn stop_when_this_run_is_gone(stop: &str, seconds: u64) {
    stop_when_gone(std::process::id(), stop, seconds);
}

/// Run `stop` once the process `run` is gone (see
/// [`stop_when_this_run_is_gone`]).
fn stop_when_gone(run: u32, stop: &str, seconds: u64) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let script = format!(
            "while kill -0 {run} 2>/dev/null; do sleep {seconds}; done; {stop} >/dev/null 2>&1"
        );
        let watching = std::process::Command::new("sh")
            .args(["-c", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn();
        if let Err(e) = watching {
            eprintln!(
                "linux: nothing watches for this run's end ({e}); if the run is stopped, stop its container by hand with `{stop}`"
            );
        }
    }
    #[cfg(not(unix))]
    let _ = (run, stop, seconds);
}

/// The first container in `ids` whose gate process is gone: it carries
/// `loveletter-gate-parent=<pid>`, and a pid that no process answers to means
/// the gate died without stopping its container.
fn orphaned_gate(sh: &Shell, ids: &str) -> Option<String> {
    for id in ids.split_whitespace() {
        let format = "{{index .Config.Labels \"loveletter-gate-parent\"}}";
        let label = cmd!(sh, "docker inspect -f {format} {id}")
            .quiet()
            .ignore_stderr()
            .read()
            .unwrap_or_default();
        let Ok(pid) = label.trim().parse::<u32>() else {
            continue;
        };
        let alive = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|status| status.success());
        if !alive {
            let format = "{{.Name}}";
            let name = cmd!(sh, "docker inspect -f {format} {id}")
                .quiet()
                .ignore_stderr()
                .read()
                .unwrap_or_default();
            let name = name.trim().trim_start_matches('/').to_owned();
            return Some(if name.is_empty() { id.to_owned() } else { name });
        }
    }
    None
}

/// The xtask that the Linux gate builds in its volume and runs.
const XTASK_IN_VOLUME: &str = "/work/target-linux/xtask/debug/xtask";

/// The volume the container builds into, kept between runs. It is named
/// after the container's Ubuntu (26.04), so builds made against another
/// release's libraries are never reused.
const TARGET_VOLUME: &str = "loveletter-linux-target-2604";

/// Below this much free space on Docker's disk a full Linux run may fill it.
const DOCKER_DISK_LOW_BYTES: u64 = 15_000_000_000;

/// A build volume this large, on a disk that is nearly full, is what fills
/// the disk. A fresh gate leaves about 6 GB. Anything more was left behind by
/// earlier runs, and a prune could not tell it apart from the build in use.
const VOLUME_WORTH_REMOVING_BYTES: u64 = 10_000_000_000;

/// The build argument that names the toolchain for the image: the channel
/// that `rust-toolchain.toml` pins, or `stable` when the file names none.
fn pinned_toolchain_arg(root: &Path) -> String {
    let pinned = std::fs::read_to_string(root.join("rust-toolchain.toml"))
        .ok()
        .and_then(|text| pinned_channel(&text));
    format!("RUST_TOOLCHAIN={}", pinned.as_deref().unwrap_or("stable"))
}

/// The variable that names the toolchain to rustup in the container, from
/// the build argument of the image ([`pinned_toolchain_arg`]). The image
/// holds that toolchain. Without the variable, rustup reads
/// `rust-toolchain.toml` in every new container, finds that the image lacks
/// the two Windows targets that the file names for the Mac, and downloads
/// them before the first cargo command: about 10 seconds of every run, for
/// two libraries that nothing in the container builds against (measured
/// 2026-11-28: "the build took 10 s" with nothing to build).
fn toolchain_in_the_container(build_arg: &str) -> String {
    let channel = build_arg
        .strip_prefix("RUST_TOOLCHAIN=")
        .unwrap_or("stable");
    format!("RUSTUP_TOOLCHAIN={channel}")
}

/// The channel that the text of a `rust-toolchain.toml` pins.
pub(crate) fn pinned_channel(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix("channel")?.trim_start();
        let value = value.strip_prefix('=')?.trim();
        Some(value.trim_matches('"').to_owned()).filter(|v| !v.is_empty())
    })
}

/// Whether Docker responds. If not, the reason in plain words, instead of
/// the first `docker build` failing with a socket error. A Docker Desktop
/// whose backend runs without its engine answers with an error of the
/// server (2026-11-16, item 368); the gate restarts it once and waits for
/// the engine.
fn docker_ready(sh: &Shell) -> Result<()> {
    let answers = || {
        std::process::Command::new("docker")
            .args(["version", "--format", "{{.Server.Version}}"])
            .current_dir(sh.current_dir())
            .output()
            .is_ok_and(|out| out.status.success() && !out.stdout.trim_ascii().is_empty())
    };
    if answers() {
        return Ok(());
    }
    // Docker Desktop runs, but its engine does not answer: restart it.
    let desktop_runs = std::process::Command::new("docker")
        .args(["desktop", "status"])
        .output()
        .is_ok_and(|out| out.status.success());
    if desktop_runs {
        eprintln!(
            "linux: Docker Desktop runs, but its engine does not answer; restarting it (docker desktop restart)"
        );
        let _ = std::process::Command::new("docker")
            .args(["desktop", "restart", "--timeout", "300"])
            .status();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while std::time::Instant::now() < deadline {
            if answers() {
                eprintln!("linux: Docker's engine answers again");
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        bail!(
            "Docker Desktop runs, but its engine did not come back after a restart. Quit Docker Desktop, open it again, then run again"
        );
    }
    // Docker Desktop is installed but not running, as after the Mac
    // restarts: start it, as a person would, and wait for its engine.
    let desktop_installed = std::process::Command::new("docker")
        .args(["desktop", "version"])
        .output()
        .is_ok_and(|out| out.status.success());
    if desktop_installed {
        eprintln!("linux: Docker Desktop is not running; starting it (docker desktop start)");
        let _ = std::process::Command::new("docker")
            .args(["desktop", "start", "--timeout", "300"])
            .status();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while std::time::Instant::now() < deadline {
            if answers() {
                eprintln!("linux: Docker's engine answers");
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        bail!(
            "Docker Desktop was started, but its engine did not answer within two minutes. Open Docker Desktop to see why, then run again"
        );
    }
    bail!(
        "Docker is not running, so the Linux gate cannot start. Start Docker Desktop (or the docker daemon), then run again"
    );
}

/// How long a container that does nothing may take to start and end.
const CONTAINER_START: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether Docker starts containers at all. Docker Desktop can answer every
/// question and still leave each new container in the state Created, and
/// `docker run` then waits without end before the gate has printed a line
/// (item 265). So a container that does nothing runs first, with a limit.
/// When it does not end in time, the run stops and names the recovery, or
/// runs the recovery itself when `LOVELETTER_DOCKER_RECOVER=1`.
fn containers_start(image: &str) -> Result<()> {
    if container_starts(image) {
        return Ok(());
    }
    let recovery = "docker desktop restart";
    if std::env::var("LOVELETTER_DOCKER_RECOVER").as_deref() != Ok("1") {
        bail!(
            "Docker did not start a container within {} seconds, so the Linux gate cannot run. Docker Desktop is probably stuck: `docker ps -a --filter status=created` lists the containers that never started. Restart it with `{recovery}` and run the gate again, or set LOVELETTER_DOCKER_RECOVER=1 and the gate restarts it itself",
            CONTAINER_START.as_secs()
        );
    }
    eprintln!("linux: Docker did not start a container; running `{recovery}`");
    let mut restart = std::process::Command::new("docker");
    restart.args(["desktop", "restart"]);
    let restarted = finished_within(&mut restart, 5 * CONTAINER_START);
    if restarted.is_some_and(|status| status.success()) && container_starts(image) {
        return Ok(());
    }
    bail!(
        "Docker did not start a container, and `{recovery}` did not help. Quit Docker Desktop and open it again, check that `docker run --rm {image} true` ends, then run the gate again"
    );
}

/// Whether a container of `image` that does nothing starts and ends within
/// [`CONTAINER_START`]. One that did not is removed without waiting for
/// Docker's answer, which may never come.
fn container_starts(image: &str) -> bool {
    let name = format!("loveletter-start-check-{}", std::process::id());
    let mut run = std::process::Command::new("docker");
    run.args(["run", "--rm", "--name", &name, image, "true"]);
    if finished_within(&mut run, CONTAINER_START).is_some_and(|status| status.success()) {
        return true;
    }
    let _ = std::process::Command::new("docker")
        .args(["rm", "-f", &name])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    false
}

/// Run `command` and wait for it for at most `limit`. A command that could
/// not start, or that is still running at the limit, gives `None`; the one
/// still running is stopped first.
fn finished_within(
    command: &mut std::process::Command,
    limit: std::time::Duration,
) -> Option<std::process::ExitStatus> {
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let started = std::time::Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Run `command` for at most `limit` and give what it printed on both
/// streams. `None` when it could not start or did not end in time; one that
/// still runs at the limit is stopped. Each stream goes to a file, so a
/// command that prints much does not wait for a reader.
fn output_within(
    command: &mut std::process::Command,
    limit: std::time::Duration,
) -> Option<std::process::Output> {
    let (mut out, mut err) = (tempfile::tempfile().ok()?, tempfile::tempfile().ok()?);
    command.stdout(out.try_clone().ok()?);
    command.stderr(err.try_clone().ok()?);
    let mut child = command.stdin(std::process::Stdio::null()).spawn().ok()?;
    let started = std::time::Instant::now();
    let status = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let read = |file: &mut std::fs::File| {
        use std::io::{Read, Seek};
        let mut bytes = Vec::new();
        let _ = file.rewind();
        let _ = file.read_to_end(&mut bytes);
        bytes
    };
    Some(std::process::Output {
        status,
        stdout: read(&mut out),
        stderr: read(&mut err),
    })
}

/// Docker's disk as the build volume sees it, and the volume's own size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DockerDisk {
    free_bytes: u64,
    volume_bytes: u64,
}

/// What to do with the build volume, from how full Docker's disk is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum VolumeCare {
    /// Enough room: nothing to report.
    Keep,
    /// The disk is nearly full, but not because of the volume: report what
    /// frees space.
    Warn(String),
    /// The volume is what fills the disk: remove it, and report that.
    Remove(String),
}

/// Prune the build volume in a container of its own, because a run that
/// stopped short left no prune behind. The prune is the volume's own `xtask
/// prune` where a run built one (in `xtask/`, or in `debug/` from before the
/// gates built xtask apart), or else it removes the caches alone. Then
/// read Docker's disk, report what it holds `when`, and give the volume the
/// care that this calls for. When Docker cannot be queried, report that and
/// leave Docker alone.
fn care_for_volume(sh: &Shell, image: &str, when: &str) {
    let prune = "x=/work/target-linux/xtask/debug/xtask; [ -x $x ] || x=/work/target-linux/debug/xtask; \
         if [ -x $x ]; then $x prune --target-dir /work/target-linux; \
         else rm -rf /work/target-linux/debug/incremental /work/target-linux/instrumented/debug/incremental; find /work/target-linux -name '*.profraw' -delete 2>/dev/null; fi; \
         df -Pk /work/target-linux; du -sk /work/target-linux";
    let output = cmd!(
        sh,
        "docker run --rm -v {TARGET_VOLUME}:/work/target-linux {image} sh -c {prune}"
    )
    .quiet()
    .ignore_stderr()
    .read();
    let Some(disk) = output.ok().as_deref().and_then(parse_docker_disk) else {
        eprintln!("linux: Docker's disk could not be read {when}; `docker system df` shows it");
        return;
    };
    eprintln!("{}", disk_state_line(&disk, when));
    match volume_care(&disk) {
        VolumeCare::Keep => {}
        VolumeCare::Warn(why) => eprintln!("{why}"),
        VolumeCare::Remove(why) => {
            eprintln!("{why}");
            if let Err(e) = cmd!(sh, "docker volume rm {TARGET_VOLUME}").quiet().run() {
                eprintln!(
                    "linux: the build volume could not be removed ({e}); run `docker volume rm {TARGET_VOLUME}` by hand"
                );
            }
        }
    }
}

/// `df -Pk` followed by `du -sk`, as the container prints them on the build
/// volume: the disk's free space and the volume's size.
fn parse_docker_disk(output: &str) -> Option<DockerDisk> {
    let mut lines = output.lines().map(str::trim).filter(|l| !l.is_empty());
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
    let volume_kib: u64 = lines.next_back()?.split_whitespace().next()?.parse().ok()?;
    Some(DockerDisk {
        free_bytes: free_kib * 1024,
        volume_bytes: volume_kib * 1024,
    })
}

/// One line that reports what Docker's disk and the build volume hold `when`.
fn disk_state_line(disk: &DockerDisk, when: &str) -> String {
    format!(
        "linux: {when}, Docker's disk has {:.1} GB free and the build volume `{TARGET_VOLUME}` holds {:.1} GB",
        disk.free_bytes as f64 / 1e9,
        disk.volume_bytes as f64 / 1e9
    )
}

/// What the build volume needs:
/// - nothing while the disk has room;
/// - a note about freeing space when the disk is nearly full and the volume
///   is small (the space went elsewhere);
/// - removal when the volume itself fills the disk, since a run on a full
///   disk dies mid-build with I/O errors.
fn volume_care(disk: &DockerDisk) -> VolumeCare {
    if disk.free_bytes >= DOCKER_DISK_LOW_BYTES {
        return VolumeCare::Keep;
    }
    let free = disk.free_bytes as f64 / 1e9;
    if disk.volume_bytes >= VOLUME_WORTH_REMOVING_BYTES {
        let after = (disk.free_bytes + disk.volume_bytes) as f64 / 1e9;
        let still_low = if disk.free_bytes + disk.volume_bytes < DOCKER_DISK_LOW_BYTES {
            " That leaves it short still: `docker system prune` removes stopped containers, unused images and build cache, or give Docker a larger disk in its settings."
        } else {
            ""
        };
        return VolumeCare::Remove(format!(
            "linux: Docker's disk has only {free:.1} GB free, and the build volume `{TARGET_VOLUME}` holds {:.1} GB of it: \
             a run on a full disk dies mid-build with I/O errors, so the volume is removed (about {after:.1} GB free after) and the next run rebuilds it.{still_low}",
            disk.volume_bytes as f64 / 1e9
        ));
    }
    VolumeCare::Warn(format!(
        "linux: Docker's disk has only {free:.1} GB free, and a full run can fill it and stop with I/O errors; \
         the build volume holds just {:.1} GB, so the space went elsewhere: `docker system prune` removes stopped containers, \
         unused images and build cache, or give Docker a larger disk in its settings",
        disk.volume_bytes as f64 / 1e9
    ))
}

/// The target directory cargo builds into here: `$CARGO_TARGET_DIR`, read
/// from the current folder as cargo reads it, else `target/` at the
/// workspace root.
fn target_dir_in_use() -> Result<PathBuf> {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => {
            let here = std::env::current_dir().context("the current directory is gone")?;
            Ok(here.join(dir))
        }
        _ => Ok(workspace_root()?.join("target")),
    }
}

/// The folder in which `cargo xtask` builds the xtask, in the checkout that
/// it runs from (the alias in .cargo/config.toml), apart from the target
/// directory: worktrees share that one, and `cargo run` in one of them
/// could run the xtask that another one built. The VM run builds this Mac's
/// text reader here too, so that it waits for no other build.
fn gate_folder(root: &Path) -> PathBuf {
    root.join("target/xtask")
}

/// Say so when `cargo xtask` ran from a folder below the checkout's root.
/// The alias then builds xtask in that folder's `target/xtask`, a second
/// copy that no gate prunes.
/// `cargo xtask ui-all`: the scenarios on macOS, Linux and Windows, one
/// after another, and a line for each platform at the end. Six times on
/// 2026-11-22 the same scenario ran by three commands, and three logs were
/// read to learn whether the three apps passed (item 397).
///
/// With `single`, the run is of single tests (see `one_test`): each
/// platform runs them alone and measures nothing.
fn ui_all(
    sh: &Shell,
    root: &Path,
    tests: &[String],
    single: Option<&(Vec<one_test::OneTest>, u32)>,
) -> Result<()> {
    if single.is_none() {
        scenario_names::check(root, "cargo xtask ui-all", "launch_and_quit", tests)?;
    }
    let mut lines = Vec::new();
    let mut failed = 0;
    for platform in ["macos", "linux", "windows"] {
        let started = std::time::Instant::now();
        let ran = match (platform, single) {
            ("macos", Some((tests, times))) => macos_vm::one_test(sh, root, tests, *times, &[]),
            ("linux", Some((tests, times))) => linux_one_test(sh, &[], tests, *times),
            (_, Some((tests, times))) => windows_vm::ui_windows(
                sh,
                root,
                windows_vm::Task::OneTest {
                    tests,
                    times: *times,
                    x64: false,
                    screens: None,
                },
                &[],
            ),
            (platform, None) => match platform {
                "macos" => macos_vm::ui_macos_vm(sh, root, tests, None, false, &[]),
                "linux" => linux_tests(sh, false, false, &[], &["ui".to_owned()], tests, None),
                _ => windows_vm::ui_windows(
                    sh,
                    root,
                    windows_vm::Task::Scenarios {
                        tests,
                        from: None,
                        measured: false,
                        x64: false,
                        screens: None,
                    },
                    &[],
                ),
            },
        };
        let minutes = started.elapsed().as_secs_f64() / 60.0;
        lines.push(match ran {
            Ok(()) => format!("ui-all: {platform} passed in {minutes:.1} min"),
            Err(e) => {
                failed += 1;
                let first = format!("{e:#}");
                let first = first.lines().next().unwrap_or_default().to_owned();
                format!("ui-all: {platform} failed in {minutes:.1} min: {first}")
            }
        });
    }
    for line in &lines {
        eprintln!("{line}");
    }
    if failed > 0 {
        bail!(
            "{failed} of 3 platforms failed (above); `cargo xtask ui-macos`, `linux` or `ui-windows` with the same names runs one again"
        );
    }
    Ok(())
}

fn note_a_build_outside_the_checkout(root: &Path) {
    // A worktree made by hand, with `target` linked to another checkout's
    // folder, builds there (2026-11-24: nearly done to spare a build).
    if let Some(other) = build_folder::borrowed_from(root) {
        eprintln!(
            "xtask: {}/target is a link to {}, which is another checkout's build folder: the two can then run each other's builds. Delete the link; `cargo xtask worktree <change>`, run in the main checkout, makes a worktree with a build folder of its own",
            root.display(),
            other.display()
        );
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let Some(folder) = program.parent().and_then(Path::parent) else {
        return;
    };
    let built_by_the_alias =
        folder.ends_with("target/xtask") && program.parent().is_some_and(|p| p.ends_with("debug"));
    let same = |a: &Path, b: &Path| {
        let resolved = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        resolved(a) == resolved(b)
    };
    if built_by_the_alias && !same(folder, &gate_folder(root)) {
        eprintln!(
            "xtask: this xtask was built in {}, not in {}: run `cargo xtask` from the checkout's root, where the alias builds it",
            folder.display(),
            gate_folder(root).display()
        );
    }
}

/// Prepare Apple Vision's text model once before the native CLI tests run.
/// The tests that depend on the recogniser then start warm, instead of
/// fanning out cold readers. Each cold reader abandons the one-time compile
/// and makes the next one start over. macOS-only and best-effort: Tesseract
/// on Linux has nothing to compile. A machine with no reader (or a locked
/// screen) skips this step, and the tests report "reader away" themselves.
fn warm_reader() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let helper = std::env::var_os("LOVELETTER_OCR")
        .map(PathBuf::from)
        .or_else(|| {
            target_dir_in_use()
                .ok()
                .map(|t| t.join("debug/loveletter-ocr"))
        });
    let Some(helper) = helper.filter(|h| h.is_file()) else {
        return;
    };
    println!(
        "Preparing this Mac's text recogniser for the CLI tests (once; minutes the first time)…"
    );
    match std::process::Command::new(&helper).arg("--warm").output() {
        Ok(out) if out.status.success() => println!(
            "The text recogniser is ready: {}",
            String::from_utf8_lossy(&out.stdout).trim()
        ),
        Ok(out) => println!(
            "The text recogniser could not prepare: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(e) => println!("cannot run {}: {e}", helper.display()),
    }
}

/// The macOS blackbox UI suite, watched for focus. The suite drives the app
/// through accessibility and posts its keys to the process, so the person
/// at the keyboard keeps their own app in front throughout. This run proves
/// it: it samples the front app every 50 ms and fails if the app under test
/// was ever in front.
///
/// A locked session cannot be driven: macOS then hands every element of
/// every window to an accessibility client as the bare application, so the
/// run refuses up front instead of failing every scenario at its first window.
fn ui_macos(sh: &Shell, tests: &[String]) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("ui-macos runs the AppKit suite on macOS; on Linux run `cargo xtask linux`");
    }
    if screen_is_locked() {
        bail!(
            "the screen is locked, and a locked Mac shows no window to accessibility, \
             so every scenario would fail at its first window. Unlock it and rerun; \
             or run it in the VM: `cargo xtask ui-macos` without --host"
        );
    }
    cmd!(
        sh,
        "cargo build -p loveletter-ui-macos -p loveletter-cli -p loveletter-ui-blackbox --features loveletter-ui-blackbox/ui --tests"
    )
    .run()?;
    let before = front_app();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = {
        let stop = std::sync::Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut seen: Vec<String> = Vec::new();
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                if let Some(front) = front_app()
                    && seen.last() != Some(&front)
                {
                    seen.push(front);
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            seen
        })
    };
    let started = std::time::Instant::now();
    let mut args: Vec<String> = Vec::new();
    for t in tests {
        args.push("--test".into());
        args.push(t.clone());
    }
    let suite = cmd!(
        sh,
        "cargo test -p loveletter-ui-blackbox --features ui --no-fail-fast {args...}"
    )
    .run();
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let fronts = watcher
        .join()
        .map_err(|_| anyhow::anyhow!("the focus watcher stopped unexpectedly"))?;
    let after = front_app();
    println!(
        "ui-macos: {:.1}s; front before: {}; after: {}; held the front meanwhile: {}",
        started.elapsed().as_secs_f64(),
        before.as_deref().unwrap_or("unknown"),
        after.as_deref().unwrap_or("unknown"),
        fronts.join(" -> ")
    );
    suite?;
    if fronts.iter().any(|f| f.starts_with("loveletter")) {
        bail!(
            "the app under test took the front during the run; a person typing would have lost keys to it"
        );
    }
    Ok(())
}

/// Whether the console session is locked, as `ioreg` reports it.
pub(crate) fn screen_is_locked() -> bool {
    std::process::Command::new("ioreg")
        .args(["-n", "Root", "-d1"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("\"IOConsoleLocked\" = Yes"))
}

/// The message that a test run on a locked Mac gets once, instead of a
/// reader refusing in every test that reads.
pub(crate) const LOCKED_FOR_READING: &str = "The screen is locked, and Apple Vision does not read \
    while it is: the tests that read through it (`legibility::`, the kana and capital readings, the \
    sheet import) will say `skipped: … screen is locked` and pass without reading, but for the \
    readings this Mac remembers from before. Unlock the Mac to run them.";

/// The name of the app in front, from Launch Services.
fn front_app() -> Option<String> {
    let asn = std::process::Command::new("lsappinfo")
        .arg("front")
        .output()
        .ok()?;
    let asn = String::from_utf8(asn.stdout).ok()?;
    let info = std::process::Command::new("lsappinfo")
        .args(["info", "-only", "name", asn.trim()])
        .output()
        .ok()?;
    let info = String::from_utf8(info.stdout).ok()?;
    let name = info.split_once("=\"")?.1.trim().trim_end_matches('"');
    Some(name.to_owned())
}

/// The workspace in which the task runs: the one that `cargo` names as it
/// starts the task, or else the nearest directory above the current one that
/// holds the xtask. Never the path at which the binary was built: a binary
/// built in another checkout (a worktree since removed) ran its builds there.
fn workspace_root() -> Result<PathBuf> {
    if let Some(manifest) = std::env::var_os("CARGO_MANIFEST_DIR") {
        return Ok(Path::new(&manifest)
            .parent()
            .context("xtask lives one level below the workspace root")?
            .to_path_buf());
    }
    let here = std::env::current_dir().context("the current directory is gone")?;
    here.ancestors()
        .find(|dir| dir.join("xtask/Cargo.toml").is_file())
        .map(Path::to_path_buf)
        .context("run cargo xtask inside the loveletter workspace")
}

/// One word under each cut that the suggestion engine proposes, and the
/// alphabet under three pens. The cuts are in one folder, with the same word
/// at the same size, so a person can compare sans, serif and italic side by
/// side. The alphabet is there to spot a broken glyph.
fn specimen(sh: &Shell) -> Result<()> {
    cmd!(sh, "cargo build -p loveletter-cli").run()?;
    let cli = Path::new("target/debug/loveletter");
    let dir = Path::new("target/specimen");
    sh.remove_path(dir)?;
    let cuts_dir = dir.join("cuts");
    sh.create_dir(&cuts_dir)?;
    let font_dir = dir.join("font");
    cmd!(sh, "{cli} font new {font_dir} --family Specimen").run()?;
    let ds = font_dir.join("Specimen.designspace");
    cmd!(sh, "{cli} --font {ds} glyph derive --all").run()?;

    // Each cut is the suggestion engine's own answer to a brief, so the sheet
    // shows what the engine proposes, not what this file assumes. The
    // classification is the engine's word for a serif. The style and the
    // metrics are reset before every cut, so no cut affects the next one.
    let word = "Hamburgefonstiv";
    let plain_pen = r#"{"shape":"ellipse","width":80}"#;
    let upright = r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.15}"#;
    let cuts = [
        ("sans", "a plain sans for text", "sans_serif", "0"),
        ("serif", "a serif book face", "serif", "0"),
        ("italic", "an italic for text", "sans_serif", "-12"),
        ("display", "a display cut for posters", "sans_serif", "0"),
    ];
    let cut_count = cuts.len();
    for (name, brief, category, angle) in cuts {
        cmd!(
            sh,
            "{cli} --font {ds} font set-style --pen {plain_pen} --rules {upright}"
        )
        .run()?;
        cmd!(
            sh,
            "{cli} --font {ds} font set-classification --category {category}"
        )
        .run()?;
        cmd!(sh, "{cli} --font {ds} font set-brief {brief}").run()?;
        cmd!(sh, "{cli} --font {ds} font suggest --apply").run()?;
        cmd!(
            sh,
            "{cli} --font {ds} font set-metrics --italic-angle {angle}"
        )
        .run()?;
        let out = cuts_dir.join(format!("{name}.png"));
        cmd!(
            sh,
            "{cli} --font {ds} render text {word} --out {out} --height 120"
        )
        .run()?;
    }

    // Back to a plain upright font, then the alphabet under three pens.
    cmd!(
        sh,
        "{cli} --font {ds} font set-classification --category sans_serif"
    )
    .run()?;
    cmd!(sh, "{cli} --font {ds} font set-style --rules {upright}").run()?;
    cmd!(sh, "{cli} --font {ds} font set-metrics --italic-angle 0").run()?;
    let pens = [
        ("round", r#"{"shape":"round","width":80}"#),
        (
            "ellipse",
            r#"{"shape":"ellipse","width":120,"contrast":0.5,"angle_deg":25,"join":"miter"}"#,
        ),
        (
            "rect",
            r#"{"shape":"rect","width":90,"contrast":0.3,"angle_deg":30}"#,
        ),
    ];
    for (name, pen) in pens {
        cmd!(sh, "{cli} --font {ds} font set-style --pen {pen}").run()?;
        for (line, text) in [
            ("caps", "ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
            ("lower", "abcdefghijklmnopqrstuvwxyz 0123456789.,-"),
        ] {
            let out = dir.join(format!("{name}-{line}.png"));
            cmd!(
                sh,
                "{cli} --font {ds} render text {text} --out {out} --height 120"
            )
            .run()?;
        }
    }
    eprintln!(
        "rendered {} specimen images into {}",
        cut_count + pens.len() * 2,
        dir.display()
    );
    eprintln!("the cuts side by side: {}", cuts_dir.display());
    Ok(())
}

/// Render the same word with loveletter and with the system reference fonts,
/// next to each other in `target/compare`, and print where they are.
fn compare(sh: &Shell, text: &str) -> Result<()> {
    cmd!(sh, "cargo build -p loveletter-cli").run()?;
    let cli = Path::new("target/debug/loveletter");
    let dir = Path::new("target/compare");
    sh.remove_path(dir)?;
    sh.create_dir(dir)?;
    let font_dir = dir.join("font");
    cmd!(sh, "{cli} font new {font_dir} --family Demo").run()?;
    let ds = font_dir.join("Demo.designspace");
    cmd!(sh, "{cli} --font {ds} glyph derive --all").run()?;
    let demo = dir.join("demo.png");
    cmd!(
        sh,
        "{cli} --font {ds} render text {text} --out {demo} --height 160"
    )
    .run()?;
    let reference = dir.join("reference.png");
    cmd!(
        sh,
        "cargo run -p loveletter-ui-macos --bin reference -- {text} {reference}"
    )
    .run()?;
    // The font's numeric signature, written as a page that a person can read.
    let qualities = cmd!(sh, "{cli} --font {ds} font qualities --pretty").read()?;
    let report = qualities_report(&qualities, text);
    let report_path = dir.join("report.md");
    sh.write_file(&report_path, &report)?;
    eprintln!("loveletter:  {}", demo.display());
    eprintln!("reference:   {}", reference.display());
    eprintln!("report:      {}", report_path.display());
    Ok(())
}

/// Turn the pretty-printed `font qualities` JSON into a short markdown page.
fn qualities_report(pretty: &str, text: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(pretty) else {
        return format!("# Demo \u{2014} `{text}`\n\n```\n{pretty}\n```\n");
    };
    let q = &v["result"];
    let num = |p: &str| -> String {
        q.pointer(p)
            .and_then(|x| x.as_f64())
            .map(|x| format!("{x:.3}"))
            .unwrap_or_else(|| "\u{2014}".into())
    };
    format!(
        "# Demo \u{2014} `{text}`\n\nThe ten numbers, as `font qualities` reports them.\n\n\n| quality | value |\n|---|---:|\n\n| x-height / upm | {} |\n| cap height / upm | {} |\n| ascender / upm | {} |\n| descender / upm | {} |\n| stem weight / upm | {} |\n| mean stem | {} |\n| set width (mean advance / upm) | {} |\n| left sidebearing mean | {} |\n| right sidebearing mean | {} |\n| overshoot rule | {} |\n| terminal default | {} |\n| join thinning | {} |\n| kerning pairs | {} |\n| kerning mean magnitude | {} |\n\n",
        num("/proportions/x_height_to_upm"),
        num("/proportions/cap_height_to_upm"),
        num("/proportions/ascender_to_upm"),
        num("/proportions/descender_to_upm"),
        num("/stem_weight/pen_width_to_upm"),
        num("/stem_weight/mean"),
        num("/set_width/mean_advance_to_upm"),
        num("/sidebearings/left_mean"),
        num("/sidebearings/right_mean"),
        num("/overshoot/rule"),
        q["terminals"]["default"].as_str().unwrap_or("\u{2014}"),
        num("/terminals/join_thinning"),
        q["kerning"]["pairs"],
        num("/kerning/mean_magnitude"),
    )
}

/// The four Apple system fonts that designers often use, read at their first
/// face. Helvetica, Avenir Next and Futura ship as collections (`.ttc`), and
/// Arial ships as a single font. `font measure --against` reads either.
const REFERENCE_FONTS: [(&str, &str); 4] = [
    ("Helvetica", "/System/Library/Fonts/Helvetica.ttc"),
    ("Arial", "/System/Library/Fonts/Supplemental/Arial.ttf"),
    ("Avenir Next", "/System/Library/Fonts/Avenir Next.ttc"),
    ("Futura", "/System/Library/Fonts/Supplemental/Futura.ttc"),
];

/// Write the committed comparison page. A Demo font is built from the default
/// template in a temp dir (so the committed tree only holds the page and its
/// images), measured with `font qualities`, and set beside each reference
/// font's `font measure --against` reply.
fn compare_page(sh: &Shell, text: &str) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("compare-page reads the Apple system fonts, so it only runs on macOS");
    }
    cmd!(sh, "cargo build -p loveletter-cli").run()?;
    let cli = Path::new("target/debug/loveletter");
    let docs = Path::new("docs");
    sh.create_dir(docs)?;

    let tmp = tempfile::Builder::new()
        .prefix("loveletter-compare-")
        .tempdir()?;
    let font_dir = tmp.path().join("font");
    cmd!(sh, "{cli} font new {font_dir} --family Demo").run()?;
    let ds = font_dir.join("Demo.designspace");
    cmd!(sh, "{cli} --font {ds} glyph derive --all").run()?;

    let demo = docs.join("compare-demo.png");
    cmd!(
        sh,
        "{cli} --font {ds} render text {text} --out {demo} --height 160"
    )
    .run()?;
    let reference = docs.join("compare-reference.png");
    cmd!(
        sh,
        "cargo run -p loveletter-ui-macos --bin reference -- {text} {reference}"
    )
    .run()?;

    let qualities = cmd!(sh, "{cli} --font {ds} font qualities --pretty").read()?;
    let mut measured = Vec::new();
    for (name, path) in REFERENCE_FONTS {
        let reply = cmd!(sh, "{cli} --font {ds} font measure --against {path}").read()?;
        measured.push(ReferenceMeasure { name, path, reply });
    }

    let page = comparison_page(text, &qualities, &measured)?;
    let page_path = docs.join("compare.md");
    sh.write_file(&page_path, &page)?;
    eprintln!("wrote {}", page_path.display());
    Ok(())
}

/// One reference font's `font measure --against` reply, kept with its name
/// and the file it was read from.
struct ReferenceMeasure {
    name: &'static str,
    path: &'static str,
    reply: String,
}

/// Turn the Demo font's qualities and each reference font's measure into the
/// committed markdown page.
fn comparison_page(text: &str, qualities: &str, measured: &[ReferenceMeasure]) -> Result<String> {
    let v: serde_json::Value = serde_json::from_str(qualities)?;
    let q = &v["result"];
    let results: Vec<serde_json::Value> = measured
        .iter()
        .map(|m| {
            let v: serde_json::Value = serde_json::from_str(&m.reply)?;
            Ok(v["result"].clone())
        })
        .collect::<Result<_>>()?;
    let theirs: Vec<serde_json::Value> = results.iter().map(|r| r["theirs"].clone()).collect();

    let mut md = String::new();
    md.push_str(&format!("# Demo \u{2014} `{text}`\n\n"));
    md.push_str(
        "The Demo font's numeric signature beside the four system fonts a designer reaches\n\
         for, on macOS. Demo is read with `font qualities`; each reference font is read with\n\
         `font measure --against`, which reports vertical metrics, the advance spread, stems\n\
         and sidebearings, measured overshoot and kerning. What a built font does not store \u{2014} terminals, the overshoot rule, pen angle and join thinning \u{2014} is design-only and stays blank for them. A `.ttc` collection is read at its first face.\n\n",
    );
    md.push_str(&format!(
        "![Demo renders \u{201C}{text}\u{201D}](compare-demo.png)\n\n"
    ));
    md.push_str(
        "![The same word in Helvetica, Arial, Avenir Next and Futura](compare-reference.png)\n\n",
    );

    md.push_str("| quality | Demo | Helvetica | Arial | Avenir Next | Futura |\n");
    md.push_str("|---|---:|---:|---:|---:|---:|\n");
    let rows: [Row; 17] = [
        Row::ratio("x-height / upm", "/proportions/x_height_to_upm", "x_height"),
        Row::ratio(
            "cap height / upm",
            "/proportions/cap_height_to_upm",
            "cap_height",
        ),
        Row::ratio("ascender / upm", "/proportions/ascender_to_upm", "ascender"),
        Row::ratio(
            "descender / upm",
            "/proportions/descender_to_upm",
            "descender",
        ),
        // The pen's own width is a rule a built font does not store.
        Row::absent("stem weight / upm", "/stem_weight/pen_width_to_upm"),
        Row::raw("mean stem", "/stem_weight/mean", "/theirs_stems/mean"),
        Row::ratio(
            "set width (mean advance / upm)",
            "/set_width/mean_advance_to_upm",
            "mean_advance",
        ),
        Row::raw(
            "left sidebearing mean",
            "/sidebearings/left_mean",
            "/theirs_sidebearings/left/mean",
        ),
        Row::raw(
            "right sidebearing mean",
            "/sidebearings/right_mean",
            "/theirs_sidebearings/right/mean",
        ),
        Row::absent("overshoot rule", "/overshoot/rule"),
        Row::raw(
            "measured overshoot",
            "/overshoot/measured_mean",
            "/theirs/overshoot/measured_mean",
        ),
        Row::absent("pen angle (deg)", "/stress/pen_angle_deg"),
        Row::absent("italic angle (deg)", "/stress/italic_angle_deg"),
        Row::absent("terminal default", "/terminals/default"),
        Row::absent("join thinning", "/terminals/join_thinning"),
        Row::count("kerning pairs", "/kerning/pairs", "/theirs/kerning/pairs"),
        Row::raw(
            "kerning mean magnitude",
            "/kerning/mean_magnitude",
            "/theirs/kerning/mean_magnitude",
        ),
    ];
    for row in &rows {
        md.push_str(&table_row(
            row.label,
            &demo_cell(q, row.demo),
            &ref_cells(&results, &theirs, &row.reference),
        ));
    }

    md.push_str("\nThe reference fonts were read from:\n\n");
    for m in measured {
        md.push_str(&format!("- {} \u{2014} `{}`\n", m.name, m.path));
    }
    md.push_str(
        "\nThe reference fonts are read from the macOS system fonts named below, not bundled\n\
         here; the images are rendered output of those fonts, not the font software. Do not\n\
         commit or serve the font files themselves.\n",
    );
    Ok(md)
}

/// One table row: its label, where the Demo number is read in the
/// `font qualities` reply, and how the reference fonts' cells are read.
struct Row {
    label: &'static str,
    demo: &'static str,
    reference: ReferenceCell,
}

impl Row {
    fn ratio(label: &'static str, demo: &'static str, field: &'static str) -> Self {
        Row {
            label,
            demo,
            reference: ReferenceCell::Ratio(field),
        }
    }

    fn raw(label: &'static str, demo: &'static str, pointer: &'static str) -> Self {
        Row {
            label,
            demo,
            reference: ReferenceCell::Raw(pointer),
        }
    }

    fn count(label: &'static str, demo: &'static str, pointer: &'static str) -> Self {
        Row {
            label,
            demo,
            reference: ReferenceCell::Count(pointer),
        }
    }

    fn absent(label: &'static str, demo: &'static str) -> Self {
        Row {
            label,
            demo,
            reference: ReferenceCell::Absent,
        }
    }
}

/// How one reference font's cell is read from its `font measure --against`
/// reply.
enum ReferenceCell {
    /// Design-only: a built font does not store it, so the cell stays blank.
    Absent,
    /// A field of `theirs`, shown as a ratio of that font's upm.
    Ratio(&'static str),
    /// A raw font-unit number in the reply, by JSON pointer from the result.
    Raw(&'static str),
    /// An integer count in the reply, by JSON pointer from the result.
    Count(&'static str),
}

/// One Demo quality cell by JSON pointer: numbers to three decimals, counts
/// as integers, strings verbatim, anything missing an em dash.
fn demo_cell(q: &serde_json::Value, pointer: &str) -> String {
    match q.pointer(pointer) {
        Some(serde_json::Value::Number(n)) => match n.as_u64() {
            Some(u) => u.to_string(),
            None => n.as_f64().map(|x| format!("{x:.3}")).unwrap_or_default(),
        },
        Some(serde_json::Value::String(s)) => s.clone(),
        _ => "\u{2014}".into(),
    }
}

/// One cell per reference font: a ratio of `theirs`, a raw number or count
/// elsewhere in the reply, or an em dash when the quality is one a built font
/// does not store.
fn ref_cells(
    results: &[serde_json::Value],
    theirs: &[serde_json::Value],
    cell: &ReferenceCell,
) -> Vec<String> {
    match cell {
        ReferenceCell::Absent => results.iter().map(|_| "\u{2014}".into()).collect(),
        ReferenceCell::Ratio(field) => theirs
            .iter()
            .map(|t| {
                let upm = t["upm"].as_f64().unwrap_or(0.0);
                if upm > 0.0
                    && let Some(x) = t[field].as_f64()
                {
                    return format!("{:.3}", x / upm);
                }
                "\u{2014}".into()
            })
            .collect(),
        ReferenceCell::Raw(pointer) => results
            .iter()
            .map(|r| match r.pointer(pointer) {
                Some(serde_json::Value::Number(n)) => n
                    .as_f64()
                    .map(|x| format!("{x:.3}"))
                    .unwrap_or_else(|| "\u{2014}".into()),
                _ => "\u{2014}".into(),
            })
            .collect(),
        ReferenceCell::Count(pointer) => results
            .iter()
            .map(|r| match r.pointer(pointer) {
                Some(serde_json::Value::Number(n)) => n
                    .as_u64()
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "\u{2014}".into()),
                _ => "\u{2014}".into(),
            })
            .collect(),
    }
}

/// One table row: the quality label, the Demo cell, then one cell per
/// reference font.
fn table_row(label: &str, demo: &str, cells: &[String]) -> String {
    format!("| {label} | {demo} | {} |\n", cells.join(" | "))
}

fn bundle_macos(sh: &Shell) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("bundle-macos only runs on macOS");
    }
    // The reader and the loveletter command ship inside the app: the
    // editor's tracing and the Join Check's legibility look for the reader
    // next to the app's own executable, and the Check sheet's Fix runs the
    // command from there.
    cmd!(
        sh,
        "cargo build --release -p loveletter-ui-macos -p loveletter-ocr -p loveletter-cli"
    )
    .run()?;
    let app = Path::new("target/Loveletter.app/Contents");
    sh.remove_path("target/Loveletter.app")?;
    sh.create_dir(app.join("MacOS"))?;
    sh.create_dir(app.join("Resources"))?;
    // The app's executable must not be called `Loveletter`: the disk of a Mac
    // ignores case, so the command `loveletter` copied beside it would
    // replace it, and the app would open as the command line.
    sh.copy_file(
        "target/release/loveletter-macos",
        app.join("MacOS/loveletter-app"),
    )?;
    sh.copy_file(
        "target/release/loveletter-ocr",
        app.join("MacOS/loveletter-ocr"),
    )?;
    // The reader inside the app carries the identifier that every reader
    // carries (see loveletter-ocr's `identity`), so Apple Vision keeps one
    // compiled text model for them all. A reader inside an app does not sign
    // itself, since the app's seal, made below, covers its file.
    let reader = app.join("MacOS/loveletter-ocr");
    cmd!(
        sh,
        "codesign --force --sign - --identifier loveletter-ocr {reader}"
    )
    .run()?;
    sh.copy_file("target/release/loveletter", app.join("MacOS/loveletter"))?;
    sh.copy_file(
        "assets/Loveletter.icns",
        app.join("Resources/Loveletter.icns"),
    )?;
    sh.write_file(
        app.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Loveletter</string>
  <key>CFBundleDisplayName</key><string>Loveletter</string>
  <key>CFBundleIdentifier</key><string>nettsundere.loveletter</string>
  <key>CFBundleVersion</key><string>0.1.0</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleExecutable</key><string>loveletter-app</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>Loveletter</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Font family</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Default</string>
      <key>LSItemContentTypes</key>
      <array><string>org.unifiedfontobject.designspace</string></array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Font source</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSTypeIsPackage</key><true/>
      <key>LSItemContentTypes</key>
      <array><string>org.unifiedfontobject.ufo</string></array>
    </dict>
  </array>
  <key>UTImportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>org.unifiedfontobject.designspace</string>
      <key>UTTypeDescription</key><string>Font family (designspace)</string>
      <key>UTTypeConformsTo</key><array><string>public.xml</string></array>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>designspace</string></array></dict>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key><string>org.unifiedfontobject.ufo</string>
      <key>UTTypeDescription</key><string>Unified Font Object</string>
      <key>UTTypeConformsTo</key><array><string>com.apple.package</string><string>public.directory</string></array>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>ufo</string></array></dict>
    </dict>
  </array>
</dict>
</plist>
"#,
    )?;
    cmd!(sh, "codesign --force --sign - target/Loveletter.app").run()?;
    eprintln!("built target/Loveletter.app");
    Ok(())
}

/// `cargo xtask worktree <change>`: the worktree, the branch and the build
/// folder of a new change (AGENTS.md, workflow step 2).
fn start_a_change(sh: &Shell, root: &Path, change: &str) -> Result<()> {
    if build_folder::keep_out_of_spotlight(root)? {
        println!(
            "worktree: the main checkout's build folder is now {}/{} behind the `target` link, which Spotlight leaves alone",
            root.display(),
            build_folder::REAL
        );
    }
    let place = root
        .parent()
        .context("the main checkout has no folder above it")?
        .join(format!("loveletter-{change}"));
    if place.exists() {
        bail!(
            "{} is there already; finish that change, or name this one otherwise",
            place.display()
        );
    }
    cmd!(sh, "git worktree add {place} -b {change} main").run()?;
    build_folder::copy_into(root, &place)?;
    println!(
        "worktree: {} on the branch `{change}`, with a build folder copied from the main checkout's",
        place.display()
    );
    Ok(())
}

// Why not the CLI or the UI: no command or window runs xtask, and no test run
// can fill or empty the Linux container's disk to reach these answers.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_image_gets_the_channel_that_the_toolchain_file_pins() {
        let text = "[toolchain]\nchannel = \"1.100.0\"\ncomponents = [\"rustfmt\"]\n";
        assert_eq!(pinned_channel(text).as_deref(), Some("1.100.0"));
        assert_eq!(pinned_channel("[toolchain]\ncomponents = []\n"), None);
        // This checkout's own file names a channel.
        let arg = pinned_toolchain_arg(&workspace_root().unwrap());
        assert!(arg.starts_with("RUST_TOOLCHAIN=1."), "{arg}");
    }

    #[cfg(unix)]
    #[test]
    fn the_stop_command_runs_once_the_watched_run_is_gone_and_not_before() {
        let dir = tempfile::tempdir().unwrap();
        let mark = dir.path().join("stopped");
        let mut run = std::process::Command::new("sleep")
            .arg("2")
            .spawn()
            .unwrap();
        stop_when_gone(run.id(), &format!("touch {}", mark.display()), 1);
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert!(!mark.exists(), "the stop ran while the run still lived");
        // Kill the run, as a stop from outside does, and collect it: until
        // then its number still answers.
        run.kill().unwrap();
        run.wait().unwrap();
        let ran = (0..100).any(|_| {
            mark.exists() || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                false
            }
        });
        assert!(
            ran,
            "the stop did not run within ten seconds of the run's end"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_run_ends_when_the_watcher_gives_up_and_else_gives_its_own_status() {
        use std::sync::{Arc, Mutex, atomic::AtomicBool};
        let watcher = |lost: Option<&str>| Watcher {
            done: Arc::new(AtomicBool::new(false)),
            stalled: Arc::new(AtomicBool::new(false)),
            engine_lost: Arc::new(Mutex::new(lost.map(str::to_owned))),
            engine_answered: Arc::new(AtomicBool::new(lost.is_none())),
            last: Arc::new(Mutex::new(None)),
            thread: None,
        };
        // `docker run` on an engine that is gone waits without end.
        let mut waits = std::process::Command::new("sleep");
        waits.arg("30");
        let lost = watcher(Some("03:02"));
        let started = std::time::Instant::now();
        let status = until_the_watcher_gives_up(waits, &lost).unwrap();
        assert!(!status.success());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "the run ends when the watcher gives up, not with the command"
        );
        assert_eq!(lost.engine_lost_at().as_deref(), Some("03:02"));
        assert_eq!(
            lost.finish(),
            None,
            "a lost engine is not a silent container"
        );
        let watching = watcher(None);
        let ends = std::process::Command::new("true");
        assert!(
            until_the_watcher_gives_up(ends, &watching)
                .unwrap()
                .success()
        );
        let fails = std::process::Command::new("false");
        assert!(
            !until_the_watcher_gives_up(fails, &watching)
                .unwrap()
                .success()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_question_with_a_limit_gives_what_was_printed_or_nothing_at_the_limit() {
        let mut version = std::process::Command::new("sh");
        version.args(["-c", "echo 28.5.2"]);
        let printed =
            docker_engine::printed_within(&mut version, std::time::Duration::from_secs(20));
        assert_eq!(printed, Some((true, "28.5.2\n".to_owned())));
        // The engine of 2026-11-25: an empty line, the error on the other
        // stream, and a failure.
        let mut refused = std::process::Command::new("sh");
        refused.args([
            "-c",
            "echo; echo 'request returned 500 Internal Server Error' >&2; exit 1",
        ]);
        let printed =
            docker_engine::printed_within(&mut refused, std::time::Duration::from_secs(20));
        assert_eq!(printed, Some((false, "\n".to_owned())));
        let mut hangs = std::process::Command::new("sleep");
        hangs.arg("30");
        let started = std::time::Instant::now();
        let printed =
            docker_engine::printed_within(&mut hangs, std::time::Duration::from_millis(300));
        assert_eq!(printed, None);
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        let mut logs = std::process::Command::new("sh");
        logs.args(["-c", "echo out; echo err >&2"]);
        let out = output_within(&mut logs, std::time::Duration::from_secs(20)).unwrap();
        assert_eq!(
            (out.stdout, out.stderr),
            (b"out\n".to_vec(), b"err\n".to_vec())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_outlasts_its_limit_is_stopped_and_one_that_ends_gives_its_status() {
        let mut slow = std::process::Command::new("sleep");
        slow.arg("30");
        let started = std::time::Instant::now();
        assert!(finished_within(&mut slow, std::time::Duration::from_millis(300)).is_none());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "the wait ends at the limit, not with the command"
        );
        let mut quick = std::process::Command::new("true");
        let status = finished_within(&mut quick, std::time::Duration::from_secs(20));
        assert!(status.is_some_and(|s| s.success()));
        let mut fails = std::process::Command::new("false");
        let status = finished_within(&mut fails, std::time::Duration::from_secs(20));
        assert!(status.is_some_and(|s| !s.success()));
        let mut missing = std::process::Command::new("loveletter-no-such-program");
        assert!(finished_within(&mut missing, std::time::Duration::from_secs(1)).is_none());
    }

    #[test]
    fn the_container_leaves_one_core_alone_and_half_beside_a_vm_run() {
        assert_eq!(container_cores(10, false), 9);
        assert_eq!(container_cores(10, true), 5);
        assert_eq!(container_cores(1, false), 1);
        assert_eq!(container_cores(1, true), 1);
    }

    fn container_says(available_kib: u64, volume_kib: u64) -> String {
        format!(
            "Filesystem     1024-blocks      Used Available Capacity Mounted on\n\
             /dev/vda1        61202244  50000000 {available_kib}      90% /work/target-linux\n\
             {volume_kib}\t/work/target-linux\n"
        )
    }

    // A unit test: what the container prints is read off the real volume,
    // which no test run can fill or empty.
    #[test]
    fn the_disks_free_space_and_the_volumes_size_are_read_off_what_the_container_prints() {
        let disk = parse_docker_disk(&container_says(4_000_000, 12_000_000)).unwrap();
        assert_eq!(
            disk,
            DockerDisk {
                free_bytes: 4_096_000_000,
                volume_bytes: 12_288_000_000
            }
        );
        assert_eq!(parse_docker_disk(""), None);
        assert_eq!(parse_docker_disk("Filesystem Available\n"), None);
        let line = disk_state_line(&disk, "before the run");
        assert!(line.contains("4.1 GB free"), "{line}");
        assert!(line.contains("holds 12.3 GB"), "{line}");
    }

    // A unit test: the volume is removed only when Docker's disk really is
    // nearly full and the volume is what fills it, which no test run can
    // arrange.
    #[test]
    fn a_roomy_disk_is_kept_a_full_one_is_warned_about_and_a_big_volume_on_it_is_removed() {
        let disk = |free_gb: u64, volume_gb: u64| DockerDisk {
            free_bytes: free_gb * 1_000_000_000,
            volume_bytes: volume_gb * 1_000_000_000,
        };
        assert_eq!(volume_care(&disk(40, 30)), VolumeCare::Keep);
        assert_eq!(volume_care(&disk(15, 30)), VolumeCare::Keep);
        match volume_care(&disk(4, 6)) {
            VolumeCare::Warn(why) => {
                assert!(why.contains("4.0 GB free"), "{why}");
                assert!(why.contains("docker system prune"), "{why}");
            }
            other => panic!("{other:?}"),
        }
        match volume_care(&disk(4, 30)) {
            VolumeCare::Remove(why) => {
                assert!(why.contains("holds 30.0 GB"), "{why}");
                assert!(why.contains("34.0 GB free after"), "{why}");
                assert!(!why.contains("docker system prune"), "{why}");
            }
            other => panic!("{other:?}"),
        }
        // When removing the volume alone does not make room, the message also
        // says what else does.
        match volume_care(&disk(2, 10)) {
            VolumeCare::Remove(why) => assert!(why.contains("docker system prune"), "{why}"),
            other => panic!("{other:?}"),
        }
    }
}
