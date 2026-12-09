//! Crate integration tests: a window's session reads in a change from
//! another process while that process still holds the font. After reading
//! only the files that moved, the session holds the font exactly as a full
//! read would give it. A session also opens while another works out a change,
//! and reads the font as the last save left it.

// Why not the CLI or the UI: the hold has to start between the other process's save and the
// watcher's next poll, or while a change is worked out. No pair of commands can set up that
// timing, and no window can either.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::model::{Component, Contour, SvgPath};
use loveletter_font::{Font, FontStore, Glyph, Metrics, Op, Session, hold_against_edits};
use loveletter_format::UfoStore;

fn new_font(dir: &Path) -> PathBuf {
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir, &font).unwrap();
    dir.join("Demo.designspace")
}

fn open(path: &Path, actor: &str) -> Session<UfoStore> {
    Session::open(UfoStore::open(path).unwrap(), actor).unwrap()
}

fn add(name: &str) -> Op {
    Op::AddGlyph {
        name: name.into(),
        unicodes: Vec::new(),
        advance: 500.0,
    }
}

/// A glyph drawn as a square of `size`, whose outline is its whole drawing.
fn square(name: &str, size: f64) -> Op {
    let mut glyph = Glyph::new(name, Vec::new(), 600.0);
    glyph.baked = true;
    glyph.outline = vec![Contour {
        path: SvgPath::new(format!("M0,0 L{size},0 L{size},{size} L0,{size} Z")),
    }];
    Op::RestoreGlyph { glyph }
}

/// A glyph drawn from `parts` placed as components, with no outline of its own.
fn built_from(name: &str, parts: &[(&str, f64)]) -> Op {
    let mut glyph = Glyph::new(name, Vec::new(), 600.0);
    glyph.components = parts
        .iter()
        .map(|(base, dy)| Component {
            base: (*base).to_owned(),
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, *dy],
        })
        .collect();
    Op::RestoreGlyph { glyph }
}

#[test]
fn a_watcher_takes_a_change_in_while_another_process_holds_the_font() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_font(dir.path());
    let mut app = open(&path, "gui-macos");
    let mut agent = open(&path, "designer");
    agent.execute(add("comet")).unwrap();

    // The agent's next command holds the font while the app polls, as a save
    // does halfway through. The app reads without the lock.
    let hold = hold_against_edits(dir.path()).expect("the font is free to hold");
    let change = app
        .reload_if_changed()
        .unwrap()
        .expect("the change is taken in while the font is held");
    assert_eq!(change.actor, "designer");
    assert_eq!(change.summary, "add glyph comet");
    assert!(app.font().glyph("comet").is_ok());
    drop(hold);

    // And the agent never waited for the app: its next change is applied at
    // once while the app keeps polling.
    agent.execute(add("moon")).unwrap();
    assert_eq!(
        app.reload_if_changed().unwrap().map(|c| c.summary),
        Some("add glyph moon".to_owned())
    );
}

#[test]
fn a_session_opens_while_another_works_out_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_font(dir.path());
    let mut agent = open(&path, "designer");
    agent.execute(add("comet")).unwrap();

    // The agent works out its next change, as a batch of thousands of ops
    // does for minutes. It holds the font until the reader below is done.
    let (working, is_working) = std::sync::mpsc::channel();
    let (read, is_read) = std::sync::mpsc::channel::<()>();
    let writer = std::thread::spawn(move || {
        agent
            .execute_built(|_| {
                working.send(()).unwrap();
                is_read.recv().unwrap();
                Ok(add("moon"))
            })
            .unwrap();
    });
    is_working.recv().unwrap();

    // A new session reads the font as the last save left it, at once. It
    // does not wait for the change, which has saved nothing yet.
    let mut reader = open(&path, "reader");
    assert!(reader.font().glyph("comet").is_ok());
    assert!(reader.font().glyph("moon").is_err());
    read.send(()).unwrap();
    writer.join().unwrap();

    // Once the change is saved, the reader takes it in.
    let change = reader
        .reload_if_changed()
        .unwrap()
        .expect("the change, once saved");
    assert_eq!(change.summary, "add glyph moon");
    assert!(reader.font().glyph("moon").is_ok());
}

#[test]
fn after_reading_only_the_files_that_moved_the_font_is_as_a_whole_read_gives_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_font(dir.path());
    let mut agent = open(&path, "designer");
    agent.execute(square("a", 100.0)).unwrap();
    agent.execute(square("grave", 20.0)).unwrap();
    agent
        .execute(built_from("agrave", &[("a", 0.0), ("grave", 200.0)]))
        .unwrap();
    let mut app = open(&path, "gui-gtk");

    // For the first change, the app reads the whole font, and from then on
    // it knows every file. The second change moves one glyph's file, the
    // file of `a`. `agrave` is drawn on `a` and keeps its own file, but the
    // app reads both files again.
    agent.execute(add("b")).unwrap();
    app.reload_if_changed().unwrap().expect("the first change");
    agent.execute(square("a", 300.0)).unwrap();
    let change = app.reload_if_changed().unwrap().expect("the second change");
    assert_eq!(change.actor, "designer");

    let fresh = UfoStore::open(&path).unwrap().load().unwrap();
    assert_eq!(
        *app.font(),
        fresh,
        "the font read file by file differs from a whole read"
    );
    let a = app.font().glyph("a").unwrap();
    assert!(a.outline[0].path.as_str().contains("300"), "{a:?}");
    let agrave = app.font().glyph("agrave").unwrap();
    assert_eq!(agrave.outline, fresh.glyph("agrave").unwrap().outline);

    // The agent undoes the change, and the app follows it back the same way.
    let (tail, _) = agent.history_tail(1).unwrap();
    agent.undo(&[tail[0].id]).unwrap();
    let change = app.reload_if_changed().unwrap().expect("the undo");
    assert_eq!(change.summary, format!("undo {}", tail[0].summary));
    let fresh = UfoStore::open(&path).unwrap().load().unwrap();
    assert_eq!(*app.font(), fresh);
    assert!(
        app.font().glyph("a").unwrap().outline[0]
            .path
            .as_str()
            .contains("100")
    );
}
