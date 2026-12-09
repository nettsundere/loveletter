//! Crate integration test: what kerning keeps in memory about pairs during a
//! sitting never changes a table. A sitting is one session that stays open
//! while a person works on the font.

// Why not the CLI or the UI: every CLI command is a process of its own. Only a session that
// stays open, as an app's does, kerns again from what it kept in memory, and no window
// shows whether those tables match a run that forgot.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_font::{Font, Groups, Kerning, Metrics, Op, Session, Voice};
use loveletter_format::UfoStore;

/// One sitting on a font from the Latin template, run the way the Kerning
/// Check runs it:
///
/// - the whole font is kerned;
/// - three looks are answered by hand, and each answer moves the voice,
///   which kerns the whole font again;
/// - one edit;
/// - a voice set by hand.
///
/// With `forget`, kerning forgets everything that it kept about pairs before
/// every step, as if a newly started process made each step. Returns the
/// tables after each step.
fn sitting(forget: bool) -> Vec<(Kerning, Groups)> {
    let dir = tempfile::tempdir().unwrap();
    let template = loveletter_font::template::builtin("latin-basic").unwrap();
    let font = Font::from_template("Demo", "Regular", Metrics::default(), Some(&template)).unwrap();
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");
    // Open the session as a person's surface, because only a person's answers
    // change the voice.
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "gui-macos").unwrap();
    let mut tables = Vec::new();
    let mut step = |session: &mut Session<UfoStore>, op: Op| {
        session.execute(op).unwrap();
        tables.push((
            session.font().kerning.clone(),
            session.font().groups.clone(),
        ));
        if forget {
            loveletter_font::kern_pairs::forget();
        }
    };
    let derive = loveletter_font::derive_all_op(session.font()).unwrap();
    step(&mut session, derive);
    let auto = loveletter_font::auto_kern(session.font(), None, None).unwrap();
    step(
        &mut session,
        Op::Batch {
            label: Some("kern".into()),
            ops: auto.ops,
        },
    );
    // Three answers that each move the voice. An answer close to the
    // measure can leave every other pair where it was, as a judgement that
    // agrees with the measure does; such an answer is a step too, and the
    // next look is answered until one moves the voice.
    let mut moved = 0;
    let mut looks = 0;
    while moved < 3 {
        looks += 1;
        assert!(looks <= 12, "twelve answers moved fewer than three voices");
        let check = loveletter_font::kern_check(session.font(), 1).unwrap();
        let pair = check.pairs.first().expect("a pair to look at");
        let value = ((pair.measured * 1.5 - 20.0) / 5.0).round() * 5.0;
        let op = Op::SetKern {
            left: pair.answer.left.clone(),
            right: pair.answer.right.clone(),
            value: Some(value),
            by_hand: true,
        };
        step(&mut session, op);
        if session.last_rekern() > 0 {
            moved += 1;
        }
    }
    let wider = Op::SetAdvance {
        glyph: "o".into(),
        advance: session.font().glyph("o").unwrap().advance + 40.0,
    };
    step(&mut session, wider);
    let louder = Op::SetVoice {
        voice: Some(Voice {
            capitals: 1.4,
            ..Voice::default()
        }),
    };
    step(&mut session, louder);
    tables
}

#[test]
fn a_sitting_kerns_the_same_from_what_it_kept_as_from_nothing() {
    let kept = sitting(false);
    let read_again = sitting(true);
    assert_eq!(kept.len(), read_again.len());
    for (step, (kept, read_again)) in kept.iter().zip(&read_again).enumerate() {
        assert!(kept == read_again, "the tables differ after step {step}");
    }
    // The sitting did kern: the table changed with every answer.
    assert!(kept[1].0 != kept[2].0 && kept[2].0 != kept[3].0);
}
