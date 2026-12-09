//! Wall-clock timing of the blocks that a slow command is made of, for
//! finding the one that costs the most. With `LOVELETTER_TIMING` set, each
//! timed block prints one line to stderr when it ends: `timing: <what> <ms>
//! ms`. Where the block reports it, the line also gives the size of what the
//! block moved. Without the variable, nothing is printed. The CLI's replies
//! stay on stdout, so these lines never disturb a parse of them. The numbers
//! in a performance change are taken from these lines, so they are measured,
//! not guessed.

use std::sync::OnceLock;
use std::time::Instant;

/// The environment variable that turns the timing lines on.
pub const ENV: &str = "LOVELETTER_TIMING";

/// Whether the timing lines are wanted. The variable is read once per process.
pub fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var_os(ENV).is_some())
}

/// Run `f` as the block `what`, and print how long it took when wanted.
pub fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let started = wanted().then(Instant::now);
    let out = f();
    if let Some(started) = started {
        eprintln!(
            "timing: {what} {:.1} ms",
            started.elapsed().as_secs_f64() * 1e3
        );
    }
    out
}

/// [`timed`], where the block also reports how much it moved. `sized` returns
/// the size line for its result: a count of glyphs, ops or bytes.
pub fn timed_sized<T>(what: &str, f: impl FnOnce() -> T, sized: impl FnOnce(&T) -> String) -> T {
    let started = wanted().then(Instant::now);
    let out = f();
    if let Some(started) = started {
        eprintln!(
            "timing: {what} {:.1} ms ({})",
            started.elapsed().as_secs_f64() * 1e3,
            sized(&out)
        );
    }
    out
}

/// A note beside the timing lines: the size of something that a block moved,
/// where the block itself is not timed.
pub fn note(what: &str, size: impl std::fmt::Display) {
    if wanted() {
        eprintln!("timing: {what} ({size})");
    }
}

/// A running total for a block that runs many times inside one timed
/// block, such as a stage of applying each op of a batch. It adds up the
/// time over every run. [`Tally::report`] prints the total once and then
/// resets it, so a batch of thousands of ops gives one line per stage, not
/// one per op.
#[derive(Debug)]
pub struct Tally {
    what: &'static str,
    nanos: std::sync::atomic::AtomicU64,
    runs: std::sync::atomic::AtomicU64,
}

impl Tally {
    pub const fn new(what: &'static str) -> Tally {
        Tally {
            what,
            nanos: std::sync::atomic::AtomicU64::new(0),
            runs: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Run `f`, adding its time to the total when timing is wanted.
    pub fn tallied<T>(&self, f: impl FnOnce() -> T) -> T {
        let started = wanted().then(Instant::now);
        let out = f();
        if let Some(started) = started {
            use std::sync::atomic::Ordering::Relaxed;
            self.nanos
                .fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
            self.runs.fetch_add(1, Relaxed);
        }
        out
    }

    /// How many times the block ran since the last report, when timing is
    /// wanted. Without it, nothing is counted.
    pub fn runs(&self) -> u64 {
        self.runs.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Print the total so far as one line, and start again from nothing.
    /// Prints nothing when nothing ran.
    pub fn report(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        let runs = self.runs.swap(0, Relaxed);
        let nanos = self.nanos.swap(0, Relaxed);
        if wanted() && runs > 0 {
            eprintln!(
                "timing:   {} {:.1} ms over {runs} runs",
                self.what,
                nanos as f64 / 1e6
            );
        }
    }
}
