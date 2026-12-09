//! The progress of a long change while it runs. A rebuild that replays its
//! entries reports which entry it is on and how many there are. A person at
//! the sheet or an agent at the terminal then sees it move, instead of
//! waiting on nothing. This module keeps the latest state for whoever asks
//! (an app's timer tick reads it). It also tells an observer that the binary
//! installs about each step as it happens (the CLI prints a line to stderr).

use std::sync::{Mutex, OnceLock};

/// One step of a long change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// The change, in a word: `rebuild`.
    pub what: &'static str,
    /// Steps done so far, of `of`.
    pub done: usize,
    pub of: usize,
    /// The step just done, in the words that its history entry uses.
    pub detail: String,
}

type Observer = Box<dyn Fn(&Progress) + Send + Sync>;

fn latest() -> &'static Mutex<Option<Progress>> {
    static LATEST: OnceLock<Mutex<Option<Progress>>> = OnceLock::new();
    LATEST.get_or_init(|| Mutex::new(None))
}

fn observer() -> &'static Mutex<Option<Observer>> {
    static OBSERVER: OnceLock<Mutex<Option<Observer>>> = OnceLock::new();
    OBSERVER.get_or_init(|| Mutex::new(None))
}

/// Tell `f` about every step from now on. A process has one observer; a
/// later call replaces it.
pub fn observe(f: impl Fn(&Progress) + Send + Sync + 'static) {
    if let Ok(mut o) = observer().lock() {
        *o = Some(Box::new(f));
    }
}

/// Report the progress of a change: keep it as the latest step and tell the
/// observer.
pub fn report(progress: Progress) {
    if let Ok(o) = observer().lock()
        && let Some(f) = o.as_ref()
    {
        f(&progress);
    }
    if let Ok(mut l) = latest().lock() {
        *l = Some(progress);
    }
}

fn beside_slot() -> &'static Mutex<Option<Progress>> {
    static BESIDE: OnceLock<Mutex<Option<Progress>>> = OnceLock::new();
    BESIDE.get_or_init(|| Mutex::new(None))
}

/// Tell the observer about a step of work that runs beside the changes,
/// such as a reading by the text recogniser, without keeping it as the
/// latest step. A sheet that shows a change's progress (an app's rebuild
/// sheet reads [`current`]) then never shows a reading's. The step is kept
/// for the window that follows the reading, which reads it with [`beside`].
pub fn tell(progress: &Progress) {
    if let Ok(o) = observer().lock()
        && let Some(f) = o.as_ref()
    {
        f(progress);
    }
    if let Ok(mut b) = beside_slot().lock() {
        *b = Some(progress.clone());
    }
}

/// The latest step of the work that runs beside the changes: the text
/// recogniser's, while it reads.
pub fn beside() -> Option<Progress> {
    beside_slot().lock().ok().and_then(|b| b.clone())
}

/// The work that runs beside the changes ended: nothing is under way.
pub fn clear_beside() {
    if let Ok(mut b) = beside_slot().lock() {
        *b = None;
    }
}

/// The latest step reported, if a change is under way.
pub fn current() -> Option<Progress> {
    latest().lock().ok().and_then(|l| l.clone())
}

/// The change ended: nothing is under way.
pub fn clear() {
    if let Ok(mut l) = latest().lock() {
        *l = None;
    }
}

// Why not the CLI or the UI: the CLI test reads the lines that the observer prints; how the
// latest step is kept and cleared for the apps' timer is internal.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_step_beside_the_changes_is_kept_until_it_ends() {
        clear_beside();
        assert!(beside().is_none());
        tell(&Progress {
            what: "text recogniser",
            done: 2,
            of: 5,
            detail: "reading".into(),
        });
        assert_eq!(beside().map(|p| p.done), Some(2));
        clear_beside();
        assert!(beside().is_none());
    }

    #[test]
    fn the_latest_step_is_kept_until_the_change_ends() {
        report(Progress {
            what: "rebuild",
            done: 3,
            of: 9,
            detail: "add template latin-basic".into(),
        });
        let now = current().unwrap();
        assert_eq!((now.done, now.of), (3, 9));
        clear();
        assert_eq!(current(), None);
    }
}
