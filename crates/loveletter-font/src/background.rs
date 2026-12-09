//! Long work off the main thread. A task starts on a thread of its own, the
//! surface collects its result on its tick, and the surface can cancel it.
//! The apps run a font import and a voice fit this way, so the window keeps
//! responding during the seconds that they take. Work that ends in a write (the
//! letters joined) runs as a [`CommittingTask`], which Cancel stops only
//! before the write. Some work must decide for itself whether it can still
//! stop, such as a command line that the app started, which must not be killed
//! halfway through its save. That work responds to the Cancel itself
//! ([`BackgroundTask::start_answering`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The state that a tick finds when it checks a task.
#[derive(Debug, PartialEq)]
pub enum Polled<T> {
    /// Still working.
    Running,
    /// Finished with this result; the task is over.
    Done(T),
    /// Cancelled, or the thread ended without a result; the task is over.
    Stopped,
}

/// One piece of work running on its own thread.
#[derive(Debug)]
pub struct BackgroundTask<T> {
    result: Receiver<T>,
    cancelled: Arc<AtomicBool>,
    /// Whether the work responds to a Cancel itself. Its result then still arrives
    /// after a Cancel, and reports what became of the work.
    answers: bool,
}

impl<T: Send + 'static> BackgroundTask<T> {
    /// Start `work` on a thread. The work receives the flag that shows whether
    /// the task was cancelled. It checks the flag before any step that leaves
    /// something behind (a file written).
    pub fn start(work: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Self {
        Self::spawn(work, false)
    }

    /// [`BackgroundTask::start`] for long work that keeps every core busy
    /// (measuring a pen on the font, planning a rebuild). The work runs on a pool
    /// of worker threads of its own (see [`apart`]). So whatever the
    /// window does meanwhile on the shared pool (an edit that draws its
    /// glyphs, a save) never waits in a queue behind it.
    pub fn start_apart(work: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Self {
        Self::spawn(move |flag| apart(|| work(flag)), false)
    }

    /// Start `work` that treats a Cancel as a request and responds to it itself.
    /// The work checks the flag and stops if it still can. Its result always
    /// arrives, and reports whether the work stopped or finished. This is for work
    /// that cannot be stopped at any moment, such as a command line that saves the
    /// font and must not be killed halfway through. With [`BackgroundTask::start`],
    /// no result arrives after a Cancel, and the surface would report "stopped"
    /// although the font changed.
    pub fn start_answering(work: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Self {
        Self::spawn(work, true)
    }

    fn spawn(work: impl FnOnce(&AtomicBool) -> T + Send + 'static, answers: bool) -> Self {
        let (send, result) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        std::thread::spawn(move || {
            // The receiver may be gone (the task was dropped); then nobody needs the result.
            let _ = send.send(work(&flag));
        });
        BackgroundTask {
            result,
            cancelled,
            answers,
        }
    }

    /// Cancel the task. The work stops the next time it checks the flag, and
    /// its result is never delivered, unless the work responds to Cancels
    /// itself ([`BackgroundTask::start_answering`]).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Whether the task was cancelled.
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Check the task without waiting.
    pub fn poll(&self) -> Polled<T> {
        if self.cancelled() && !self.answers {
            return Polled::Stopped;
        }
        match self.result.try_recv() {
            Ok(result) => Polled::Done(result),
            Err(TryRecvError::Empty) => Polled::Running,
            Err(TryRecvError::Disconnected) => Polled::Stopped,
        }
    }
}

/// The state of a [`CommittingTask`].
const WORKING: u8 = 0;
const CALLED_OFF: u8 = 1;
const COMMITTED: u8 = 2;

/// What the work of a [`CommittingTask`] receives: whether the task was
/// cancelled, and the one moment when the work passes the point of no return.
#[derive(Debug)]
pub struct Commit {
    state: Arc<AtomicU8>,
}

impl Commit {
    /// Whether the task was cancelled. If so, the work stops without writing.
    pub fn called_off(&self) -> bool {
        self.state.load(Ordering::SeqCst) == CALLED_OFF
    }

    /// Pass the point of no return, just before the work writes. Returns `true`
    /// unless the task was cancelled first. From here on, Cancel no longer
    /// has an effect, and the result is always delivered.
    pub fn commit(&self) -> bool {
        match self
            .state
            .compare_exchange(WORKING, COMMITTED, Ordering::SeqCst, Ordering::SeqCst)
        {
            Ok(_) => true,
            Err(now) => now == COMMITTED,
        }
    }
}

/// Long work that ends in a write. Cancel stops it while it is still
/// computing, never halfway through the write. The caller of Cancel
/// learns which of the two happened, so a surface never reports "cancelled"
/// when the font changed.
#[derive(Debug)]
pub struct CommittingTask<T> {
    result: Receiver<T>,
    state: Arc<AtomicU8>,
}

impl<T: Send + 'static> CommittingTask<T> {
    /// Start `work` on a thread. The work checks [`Commit::called_off`] whenever it
    /// chooses, and calls [`Commit::commit`] right before it writes.
    pub fn start(work: impl FnOnce(&Commit) -> T + Send + 'static) -> Self {
        let (send, result) = channel();
        let state = Arc::new(AtomicU8::new(WORKING));
        let commit = Commit {
            state: state.clone(),
        };
        std::thread::spawn(move || {
            // Long work that ends in a write keeps every core busy. It runs on a
            // pool of its own, so the window's own edits never wait behind it.
            let done = apart(|| work(&commit));
            // The receiver may be gone (the task was dropped); then nobody needs the result.
            let _ = send.send(done);
        });
        CommittingTask { result, state }
    }

    /// Cancel the task. Returns `true` when the cancel took effect, and then the
    /// result never arrives. Returns `false` when the work is already writing and
    /// will finish.
    pub fn cancel(&self) -> bool {
        match self
            .state
            .compare_exchange(WORKING, CALLED_OFF, Ordering::SeqCst, Ordering::SeqCst)
        {
            Ok(_) => true,
            Err(now) => now == CALLED_OFF,
        }
    }

    /// Whether the work passed the point of no return, which means it is writing.
    pub fn committed(&self) -> bool {
        self.state.load(Ordering::SeqCst) == COMMITTED
    }

    /// Check the task without waiting.
    pub fn poll(&self) -> Polled<T> {
        if self.state.load(Ordering::SeqCst) == CALLED_OFF {
            return Polled::Stopped;
        }
        match self.result.try_recv() {
            Ok(result) => Polled::Done(result),
            Err(TryRecvError::Empty) => Polled::Running,
            Err(TryRecvError::Disconnected) => Polled::Stopped,
        }
    }
}

/// Run `work` with its parallel parts on a pool of worker threads of its
/// own, dropped when it is done. A window's own edit draws its glyphs and
/// saves on the shared pool. Work that fills every core for seconds
/// (measuring a pen on the whole font) would otherwise hold each core until its
/// current piece is done. The window's edit, in the same queue, would wait that
/// long, and the window with it. So two pools share the cores instead. If the
/// pool cannot be built, `work` runs on the shared one, as before.
///
/// The pool has one thread fewer than the machine has cores. With one per
/// core, the window's own thread got a seventh of the processor on a six-core
/// machine, and stopped answering a screen reader for the minutes that Pen
/// Advice took (2026-11-16, in the Windows VM).
pub fn apart<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let threads = std::thread::available_parallelism()
        .map_or(1, |cores| cores.get().saturating_sub(1).max(1));
    match rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("loveletter-apart-{i}"))
        .build()
    {
        Ok(pool) => pool.install(work),
        Err(_) => work(),
    }
}

// Why not the CLI or the UI: no CLI reply and no accessibility tree shows the threads, their
// timing or a cancel that arrives during the work. The apps' scenarios see only the outcome.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn wait<T: Send + 'static>(task: &BackgroundTask<T>) -> Polled<T> {
        for _ in 0..500 {
            match task.poll() {
                Polled::Running => std::thread::sleep(std::time::Duration::from_millis(2)),
                done => return done,
            }
        }
        Polled::Running
    }

    #[test]
    fn work_apart_runs_on_a_pool_of_its_own() {
        let outside = rayon::current_thread_index();
        let (inside, sum) = apart(|| {
            use rayon::prelude::*;
            (
                std::thread::current().name().map(str::to_owned),
                (1..=100u32).into_par_iter().sum::<u32>(),
            )
        });
        assert_eq!(outside, None);
        assert!(inside.is_some_and(|n| n.starts_with("loveletter-apart")));
        assert_eq!(sum, 5050);
    }

    #[test]
    fn a_task_delivers_its_result_once_it_is_done() {
        let task = BackgroundTask::start(|_| 6 * 7);
        assert_eq!(wait(&task), Polled::Done(42));
    }

    #[test]
    fn a_task_called_off_never_delivers_and_its_work_can_see_the_flag() {
        let (go, wait_for_go) = channel::<()>();
        let task = BackgroundTask::start(move |cancelled: &AtomicBool| {
            let _ = wait_for_go.recv();
            cancelled.load(Ordering::Relaxed)
        });
        task.cancel();
        go.send(()).unwrap();
        assert_eq!(task.poll(), Polled::Stopped);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(task.poll(), Polled::Stopped);
    }

    #[test]
    fn a_task_that_answers_its_cancel_delivers_what_became_of_the_work() {
        let (go, wait_for_go) = channel::<()>();
        let task = BackgroundTask::start_answering(move |cancelled: &AtomicBool| {
            let _ = wait_for_go.recv();
            if cancelled.load(Ordering::Relaxed) {
                "stopped"
            } else {
                "finished"
            }
        });
        task.cancel();
        assert_eq!(task.poll(), Polled::Running);
        go.send(()).unwrap();
        assert_eq!(wait(&task), Polled::Done("stopped"));
    }

    #[test]
    fn a_committing_task_called_off_before_its_write_never_writes() {
        let (go, wait_for_go) = channel::<()>();
        let task = CommittingTask::start(move |commit: &Commit| {
            let _ = wait_for_go.recv();
            (commit.called_off(), commit.commit())
        });
        assert!(task.cancel());
        go.send(()).unwrap();
        assert_eq!(task.poll(), Polled::Stopped);
        assert!(!task.committed());
    }

    #[test]
    fn a_committing_task_past_its_write_cannot_be_called_off_and_delivers() {
        let (go, wait_for_go) = channel::<()>();
        let (committed, wait_for_commit) = channel::<()>();
        let task = CommittingTask::start(move |commit: &Commit| {
            let wrote = commit.commit();
            let _ = committed.send(());
            let _ = wait_for_go.recv();
            wrote
        });
        wait_for_commit.recv().unwrap();
        assert!(task.committed());
        assert!(!task.cancel());
        go.send(()).unwrap();
        let mut polled = task.poll();
        for _ in 0..500 {
            if polled != Polled::Running {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            polled = task.poll();
        }
        assert_eq!(polled, Polled::Done(true));
    }
}
