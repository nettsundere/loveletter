//! Crate integration test: two sessions editing one font on disk.

// Why not the CLI or the UI: the failure needs one process to change the font between another
// process's open and its edit. No pair of commands, and no window, can hit that moment on cue.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_font::{ErrorCode, Font, Metrics, Op, Session};
use loveletter_format::UfoStore;

fn add(name: &str) -> Op {
    Op::AddGlyph {
        name: name.into(),
        unicodes: Vec::new(),
        advance: 500.0,
    }
}

#[test]
fn an_edit_from_a_stale_session_keeps_what_another_session_did() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");

    // A opens first, then spends a while computing (as `kern auto` does).
    let mut a = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    // Meanwhile the app adds a glyph.
    let mut b = Session::open(UfoStore::open(&path).unwrap(), "gui-macos").unwrap();
    b.execute(add("!")).unwrap();
    // A's edit applies to the font as it is now, not to A's old copy.
    a.execute(add("x")).unwrap();

    let reopened = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    assert!(
        reopened.font().glyph("!").is_ok(),
        "the app's glyph vanished"
    );
    assert!(reopened.font().glyph("x").is_ok());

    // Every change is recorded, so undo still walks back through the history
    // in order.
    let mut c = reopened;
    let (entries, _) = c.history().unwrap();
    let ids: Vec<u64> = entries.iter().map(|e| e.id).collect();
    for id in ids.iter().rev() {
        c.undo(&[*id]).unwrap();
    }
    assert!(c.font().glyph("!").is_err());
    assert!(c.font().glyph("x").is_err());
}

/// Ops staged in memory (`batch --commands`) are worked out from the font as
/// it was when they began. When another process saves the font before they
/// are saved, they are refused, and the other process's change stays. No two
/// CLI calls can save the font in the middle of a batch on demand.
#[test]
fn staged_ops_are_not_saved_over_another_sessions_edit() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");

    let mut batch = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    batch.stage(add("a")).unwrap();
    batch.stage(add("b")).unwrap();
    // Meanwhile the app adds a glyph.
    let mut app = Session::open(UfoStore::open(&path).unwrap(), "gui-macos").unwrap();
    app.execute(add("!")).unwrap();

    let refused = batch.commit_staged(Some("two glyphs".into())).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict, "{refused:?}");
    let reopened = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    assert!(
        reopened.font().glyph("!").is_ok(),
        "the app's glyph vanished"
    );
    assert!(
        reopened.font().glyph("a").is_err(),
        "a refused batch saved its ops"
    );
    let (entries, _) = reopened.history().unwrap();
    assert_eq!(entries.len(), 1, "a refused batch was recorded");
}

/// A session that caught up with another process's change while making its
/// own still tells its watcher about that change on the next poll: the app's
/// last-change line must not skip what an agent did a moment before.
#[test]
fn a_change_caught_up_with_is_still_reported_to_the_watcher() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");

    let mut app = Session::open(UfoStore::open(&path).unwrap(), "gui-macos").unwrap();
    let mut agent = Session::open(UfoStore::open(&path).unwrap(), "designer").unwrap();
    agent.execute(add("comet")).unwrap();
    // The app edits before its next poll: it catches up under the lock.
    app.execute(add("snowman")).unwrap();
    assert!(app.font().glyph("comet").is_ok());

    let told = app
        .reload_if_changed()
        .unwrap()
        .expect("the agent's change");
    assert_eq!(told.actor, "designer");
    assert_eq!(told.summary, "add glyph comet");
    // Reported once.
    assert_eq!(app.reload_if_changed().unwrap(), None);

    // A session that only made its own changes has nothing to report.
    app.execute(add("moon")).unwrap();
    assert_eq!(app.reload_if_changed().unwrap(), None);
}

/// A font from the Latin template with every glyph derived and the whole
/// font kerned, so its kerning follows its shapes.
fn following_font() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let template = loveletter_font::template::builtin("latin-basic").unwrap();
    let font = Font::from_template("Demo", "Regular", Metrics::default(), Some(&template)).unwrap();
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    let derive = loveletter_font::derive_all_op(session.font()).unwrap();
    session.execute(derive).unwrap();
    let auto = loveletter_font::auto_kern(session.font(), None, None).unwrap();
    session
        .execute(Op::Batch {
            label: Some("kern".into()),
            ops: auto.ops,
        })
        .unwrap();
    assert!(session.font().auto_kerning.is_some());
    (dir, path)
}

fn widen(font: &Font, glyph: &str) -> Op {
    Op::SetAdvance {
        glyph: glyph.into(),
        advance: font.glyph(glyph).unwrap().advance + 40.0,
    }
}

/// Two live sessions on a font whose kerning follows its shapes. Each
/// session kerns its own edit again on the table that the other one left.
/// So they end on the same table that one session gets by making both edits.
#[test]
fn two_sessions_on_a_following_font_agree_on_its_kerning() {
    let (_alone_dir, alone) = following_font();
    let mut one = Session::open(UfoStore::open(&alone).unwrap(), "cli").unwrap();
    let op = widen(one.font(), "o");
    one.execute(op).unwrap();
    let op = widen(one.font(), "T");
    one.execute(op).unwrap();

    let (_shared_dir, shared) = following_font();
    let mut app = Session::open(UfoStore::open(&shared).unwrap(), "gui-macos").unwrap();
    let mut agent = Session::open(UfoStore::open(&shared).unwrap(), "designer").unwrap();
    let op = widen(agent.font(), "o");
    agent.execute(op).unwrap();
    assert!(agent.last_rekern() > 0);
    // The app edits before its next poll: it catches up under the lock,
    // then kerns T against the table the agent left.
    let op = widen(app.font(), "T");
    app.execute(op).unwrap();
    assert!(app.last_rekern() > 0);
    assert_eq!(app.font().kerning, one.font().kerning);
    assert_eq!(app.font().groups, one.font().groups);
    // The agent's session reloads to the same table.
    agent.reload_if_changed().unwrap();
    assert_eq!(agent.font().kerning, one.font().kerning);

    // Undoing a change also takes back its own kerning. Once both changes
    // are undone in order, the table is again the one that a fresh font has.
    let (entries, _) = app.history().unwrap();
    let (_fresh_dir, fresh) = following_font();
    let after_run = Session::open(UfoStore::open(&fresh).unwrap(), "cli")
        .unwrap()
        .font()
        .kerning
        .clone();
    for entry in entries.iter().rev().take(2) {
        app.undo(&[entry.id]).unwrap();
    }
    assert_eq!(app.font().kerning, after_run);
}
