//! Crate integration tests for an app's edit that is queued behind another
//! process's hold on the font. The queued edit waits until the hold ends,
//! however long it lasts, where a command's edit gives up. The queued edit
//! also finds the gaps between an agent's commands. A session that opens
//! during another process's save waits the save out in the same way. The UI
//! scenario `edit_while_held` shows the edit landing after a hold that is
//! longer than the app's edit wait.
//!
//! This file is a test binary of its own because it shortens the process's
//! edit wait. That change would affect every other test in the same process.

// Why not the CLI or the UI: these tests depend on races of milliseconds: whether a probe
// lands in a gap between two commands, or whether the font is read the moment a hold ends.
// No window or pair of commands can set up such a race on cue.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use loveletter_font::{ErrorCode, Font, FontStore, Metrics, Op, hold_against_edits};
use loveletter_format::{FamilySession, UfoStore};

/// The process's edit wait in these tests, and how long each hold lasts. A
/// hold lasts several edit waits, so a wait with a deadline gives up long
/// before the hold ends.
const EDIT_WAIT: Duration = Duration::from_millis(150);
const HELD_FOR: Duration = Duration::from_millis(700);

fn new_font(dir: &Path) -> PathBuf {
    let mut font = Font::new("Demo", "Regular", Metrics::default());
    font.glyphs.insert(
        "n".into(),
        loveletter_font::Glyph::new("n", vec!['n'], 580.0),
    );
    UfoStore::create(dir, &font).unwrap();
    dir.join("Demo.designspace")
}

fn advance(to: f64) -> Op {
    Op::SetAdvance {
        glyph: "n".into(),
        advance: to,
    }
}

/// Hold the font at `root` for [`HELD_FOR`], as another process does in the
/// middle of a save. Returns once the font is held.
fn hold(root: &Path) -> std::thread::JoinHandle<()> {
    let (held, is_held) = mpsc::channel();
    let root = root.to_path_buf();
    let holder = std::thread::spawn(move || {
        let hold = hold_against_edits(&root).expect("the font is free to hold");
        held.send(()).unwrap();
        std::thread::sleep(HELD_FOR);
        drop(hold);
    });
    is_held.recv().unwrap();
    holder
}

fn advance_on_disk(path: &Path) -> f64 {
    let session = FamilySession::open(path, None, "check").unwrap();
    session.font().glyphs["n"].advance
}

#[test]
fn an_edit_waiting_out_a_hold_lands_where_a_command_gives_up() {
    loveletter_font::session::set_edit_wait(EDIT_WAIT);
    let dir = tempfile::tempdir().unwrap();
    let path = new_font(dir.path());
    let window = FamilySession::open(&path, None, "gui-macos").unwrap();
    let root = window.store().root().to_path_buf();
    let place = window.place();
    let mut waiting = place.open_waiting_out_holds().unwrap();
    let mut command = place.open().unwrap();

    let holder = hold(&root);
    let started = Instant::now();
    // A command's edit gives up after the edit wait, with a plain error.
    let refused = command.execute(advance(500.0)).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Locked);
    assert!(
        started.elapsed() < HELD_FOR,
        "the command waited the hold out"
    );
    // The queued edit waits for as long as the font is held, then lands.
    waiting.execute(advance(400.0)).unwrap();
    assert!(
        started.elapsed() >= HELD_FOR,
        "the edit landed while the font was held"
    );
    holder.join().unwrap();
    assert_eq!(advance_on_disk(&path), 400.0);
}

/// Mark a save of the font at `root` as under way for [`HELD_FOR`], as another
/// process does while it writes its files. Returns once the save is marked.
fn save_under_way(root: &Path) -> std::thread::JoinHandle<()> {
    let (held, is_held) = mpsc::channel();
    let mark = root
        .join(loveletter_font::session::HISTORY_DIR)
        .join(loveletter_font::session::SAVE_MARK_FILE);
    let saver = std::thread::spawn(move || {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&mark)
            .unwrap();
        file.lock().unwrap();
        held.send(()).unwrap();
        std::thread::sleep(HELD_FOR);
        drop(file);
    });
    is_held.recv().unwrap();
    saver
}

#[test]
fn a_session_opened_during_a_save_waits_the_save_out() {
    loveletter_font::session::set_edit_wait(EDIT_WAIT);
    let dir = tempfile::tempdir().unwrap();
    let path = new_font(dir.path());
    let window = FamilySession::open(&path, None, "gui-macos").unwrap();
    let root = window.store().root().to_path_buf();
    let place = window.place();

    // A hold alone stops no reader: the files do not move until a save.
    let holder = hold(&root);
    let started = Instant::now();
    place.open().unwrap();
    assert!(
        started.elapsed() < HELD_FOR,
        "the font was read only once the hold ended"
    );
    holder.join().unwrap();

    let saver = save_under_way(&root);
    let started = Instant::now();
    // Opening a session reads the font once no save is under way, so a
    // command's open gives up...
    let refused = place.open().unwrap_err();
    assert_eq!(refused.code, ErrorCode::Locked);
    // ...and the queued edit's open waits until the save is done, then the
    // edit writes.
    let mut waiting = place.open_waiting_out_holds().unwrap();
    assert!(
        started.elapsed() >= HELD_FOR,
        "the font was read while it was being saved"
    );
    waiting.execute(advance(400.0)).unwrap();
    saver.join().unwrap();
    assert_eq!(advance_on_disk(&path), 400.0);
}

#[test]
fn an_edit_waiting_out_a_hold_finds_the_gaps_between_an_agents_commands() {
    loveletter_font::session::set_edit_wait(EDIT_WAIT);
    let dir = tempfile::tempdir().unwrap();
    let path = new_font(dir.path());
    let window = FamilySession::open(&path, None, "gui-macos").unwrap();
    let root = window.store().root().to_path_buf();
    let mut waiting = window.place().open_waiting_out_holds().unwrap();

    // An agent runs command after command, for longer than any edit wait.
    // Each command holds the font for a moment, and the next takes it again
    // soon after. The edit lands between two of them, not after the last.
    let (held, is_held) = mpsc::channel();
    let (done, is_done) = mpsc::channel::<()>();
    let agent = std::thread::spawn(move || {
        let mut first = Some(held);
        let started = Instant::now();
        let mut commands = 0u32;
        while is_done.try_recv().is_err() && started.elapsed() < Duration::from_secs(20) {
            if let Some(hold) = hold_against_edits(&root) {
                if let Some(held) = first.take() {
                    held.send(()).unwrap();
                }
                commands += 1;
                std::thread::sleep(Duration::from_millis(40));
                drop(hold);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        commands
    });
    is_held.recv().unwrap();
    waiting.execute(advance(400.0)).unwrap();
    done.send(()).unwrap();
    let commands = agent.join().unwrap();
    assert!(
        commands < 200,
        "the edit waited for the agent to stop ({commands} commands)"
    );
    assert_eq!(advance_on_disk(&path), 400.0);
}
