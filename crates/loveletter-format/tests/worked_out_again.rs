//! Crate integration test: a change that an app works out off its main
//! thread (Join Letters, Even the Colour) is worked out again when an agent
//! changes the font between the app's read and its write. The agent's change
//! is kept, and the app's change is made from the font as the agent left it.

// Why not the CLI or the UI: one command of the CLI cannot change the font in
// the middle of another one's work, and a blackbox UI run cannot choose the
// moment at which an agent's edit lands (join_letters only races it).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::time::{Duration, Instant};

use loveletter_font::{CommittingTask, Font, Metrics, Op, Polled};
use loveletter_format::{FamilySession, UfoStore, Worked};

const BRIEF: &str = "Handwriting for letters home";

#[test]
fn a_change_worked_out_while_an_agent_edits_is_worked_out_again_from_the_agents_font() {
    let dir = tempfile::tempdir().unwrap();
    UfoStore::create(
        dir.path(),
        &Font::new("Demo", "Regular", Metrics::default()),
    )
    .unwrap();
    let ds = dir.path().join("Demo.designspace");

    let at = ds.clone();
    let task = CommittingTask::start(move |commit| {
        let mut app = FamilySession::open(&at, None, "gui").unwrap();
        // The brief that each try of the work found in the font.
        let mut seen = Vec::new();
        let worked = app
            .execute_worked_out_or_nothing(
                |font| {
                    seen.push(font.brief.clone());
                    if seen.len() == 1 {
                        // The agent writes its edit while the app works.
                        let mut agent = FamilySession::open(&at, None, "agent").unwrap();
                        agent
                            .execute(Op::SetBrief {
                                brief: BRIEF.to_owned(),
                            })
                            .unwrap();
                    }
                    Ok((
                        Some(Op::AddGlyph {
                            name: "n".to_owned(),
                            unicodes: vec!['n'],
                            advance: 500.0,
                        }),
                        (),
                    ))
                },
                commit,
            )
            .unwrap();
        (matches!(worked, Some(Worked::Written(_))), seen)
    });
    let started = Instant::now();
    let (written, seen) = loop {
        match task.poll() {
            Polled::Done(done) => break done,
            Polled::Stopped => panic!("the work stopped without a result"),
            Polled::Running => {
                assert!(
                    started.elapsed() < Duration::from_secs(60),
                    "the work hangs"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };

    assert!(written);
    // The first try read the font before the agent's edit; the second, which
    // wrote, read the font that the agent left.
    assert_eq!(seen, ["", BRIEF]);
    let font = FamilySession::open(&ds, None, "test").unwrap();
    assert_eq!(font.font().brief, BRIEF);
    assert!(font.font().glyph("n").is_ok());
}
