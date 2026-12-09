//! Crate integration test: a batch that fails part way leaves the session's
//! font as it was. In a joined hand with variants, a change of the pen
//! draws every joined form and every variant again. When a later step of
//! the same batch fails, each of them must stand again as it stood before,
//! in the session as on disk: an app keeps its session after a failure.

// Why not the CLI or the UI: a CLI command ends after a failed batch and
// writes nothing, so the font on disk never shows what the session held. An
// app keeps the session, but no window shows a glyph's every point.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_font::model::{Pen, PenShape};
use loveletter_font::{Font, FontStore, Metrics, Op, Session};
use loveletter_format::UfoStore;

#[test]
fn a_change_that_fails_leaves_every_form_and_variant_as_it_was_executed_or_staged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Hand.designspace");
    let mut session = hand(dir.path());
    let before = session.font().clone();
    assert!(
        before.glyphs.keys().any(|name| name.contains(".join_")),
        "the hand has joined forms"
    );

    let mut style = before.style.clone();
    style.pen = Pen {
        shape: PenShape::Ellipse,
        width: 66.0,
        contrast: 0.15,
        ..style.pen.clone()
    };
    let failed = session.execute(Op::Batch {
        label: None,
        ops: vec![
            Op::SetStyle { style },
            Op::SetAdvance {
                glyph: "no-such-glyph".into(),
                advance: 500.0,
            },
        ],
    });
    assert!(
        failed.is_err(),
        "the second step names a glyph that is not there"
    );

    let differing: Vec<&String> = before
        .glyphs
        .iter()
        .filter(|(name, glyph)| session.font().glyphs.get(*name) != Some(*glyph))
        .map(|(name, _)| name)
        .collect();
    assert!(
        differing.is_empty(),
        "{} glyphs differ in the session after the failed batch: {:?}",
        differing.len(),
        &differing[..differing.len().min(8)]
    );
    assert_eq!(*session.font(), before, "the font as a whole");
    // And the disk holds what the session holds.
    let on_disk = UfoStore::open(&path).unwrap().load().unwrap();
    assert_eq!(on_disk, before);

    // The same holds for staged ops, on the same font: making a joined hand
    // with variants takes most of this test's time, so it is made once.
    // One staged op that applies: the letters move, the forms follow.
    session
        .stage(Op::SetAdvance {
            glyph: "o".into(),
            advance: 500.0,
        })
        .unwrap();
    let after_the_first = session.font().clone();
    // A staged batch that fails part way, after a change of the pen.
    let mut style = after_the_first.style.clone();
    style.pen = Pen {
        shape: PenShape::Ellipse,
        width: 66.0,
        contrast: 0.15,
        ..style.pen.clone()
    };
    let failed = session.stage(Op::Batch {
        label: None,
        ops: vec![
            Op::SetStyle { style },
            Op::SetAdvance {
                glyph: "no-such-glyph".into(),
                advance: 500.0,
            },
        ],
    });
    assert!(failed.is_err());
    let differing: Vec<&String> = after_the_first
        .glyphs
        .iter()
        .filter(|(name, glyph)| session.font().glyphs.get(*name) != Some(*glyph))
        .map(|(name, _)| name)
        .collect();
    assert!(
        differing.is_empty(),
        "{} glyphs differ in the session after the staged op failed: {:?}",
        differing.len(),
        &differing[..differing.len().min(8)]
    );
    assert_eq!(*session.font(), after_the_first);
    session.discard_staged();
}

/// A joined hand with variants, opened in a session.
fn hand(dir: &std::path::Path) -> Session<UfoStore> {
    let template = loveletter_font::template::builtin("latin-cursive").unwrap();
    let font = Font::from_template("Hand", "Regular", Metrics::default(), Some(&template)).unwrap();
    UfoStore::create(dir, &font).unwrap();
    let path = dir.join("Hand.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "test").unwrap();
    session
        .execute_built(loveletter_font::derive_all_op)
        .unwrap();
    session
        .execute_built(|font| {
            Ok(loveletter_font::cursive::join_on(font)?
                .op
                .expect("a fresh hand has letters to join"))
        })
        .unwrap();
    session
        .execute_built(|font| {
            Ok(
                loveletter_font::natural_variation::variants_on(font, Default::default())?
                    .op
                    .expect("a joined hand has letters to vary"),
            )
        })
        .unwrap();
    session
}

/// A batch that only accepts drawings (`glyph derive --all`) lets the joined
/// forms and the variants wait and draws them together. When it fails, what
/// they drew is put back by record. A rebuild relies on this: it tries a
/// recorded entry as one batch, and replays it step by step when the batch
/// refuses.
#[test]
fn a_failed_batch_that_only_accepts_drawings_leaves_the_font_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let template = loveletter_font::template::builtin("latin-cursive").unwrap();
    let font = Font::from_template("Hand", "Regular", Metrics::default(), Some(&template)).unwrap();
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Hand.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "test").unwrap();
    // A cursive template comes joined. Its letters are varied while they
    // are still the template's own, and the drawings are accepted last, as
    // the README's recipe for a hand does it.
    session
        .execute_built(|font| {
            Ok(
                loveletter_font::natural_variation::variants_on(font, Default::default())?
                    .op
                    .expect("a joined hand has letters to vary"),
            )
        })
        .unwrap();
    assert!(
        session
            .font()
            .glyphs
            .keys()
            .any(|name| name.contains(".join_")),
        "the template's hand is joined"
    );
    let before = session.font().clone();
    let Op::Batch { label, mut ops } = loveletter_font::derive_all_op(&before).unwrap() else {
        panic!("deriving a whole font is a batch");
    };
    assert!(ops.len() > 100, "{} drawings to accept", ops.len());
    // The last step names a glyph that is not there.
    let mut bad = ops[0].clone();
    if let Op::DeriveGlyph { glyph, .. } = &mut bad {
        *glyph = "no-such-glyph".into();
    } else {
        panic!("a step of derive --all accepts a drawing: {bad:?}");
    }
    ops.push(bad);
    assert!(session.execute(Op::Batch { label, ops }).is_err());
    // The session puts its own copy back, so the batch is asked directly too.
    let mut font = before.clone();
    let Op::Batch { label, mut ops } = loveletter_font::derive_all_op(&before).unwrap() else {
        panic!("deriving a whole font is a batch");
    };
    let mut bad = ops[0].clone();
    if let Op::DeriveGlyph { glyph, .. } = &mut bad {
        *glyph = "no-such-glyph".into();
    }
    ops.push(bad);
    assert!(loveletter_font::apply(&mut font, &Op::Batch { label, ops }).is_err());
    let differing: Vec<&String> = before
        .glyphs
        .iter()
        .filter(|(name, glyph)| font.glyphs.get(*name) != Some(*glyph))
        .map(|(name, _)| name)
        .collect();
    assert!(
        differing.is_empty(),
        "{} glyphs differ after the failed batch of drawings: {:?}",
        differing.len(),
        &differing[..differing.len().min(8)]
    );
    assert_eq!(font, before);
}
