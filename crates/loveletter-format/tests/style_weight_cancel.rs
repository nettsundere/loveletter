//! Crate integration test: cancelling the addition of a style leaves the
//! family as it was.

// Why not the CLI or the UI: the CLI has no Cancel, and a test that drives the
// accessibility tree cannot choose when Cancel lands (before, during or after the drawing).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use loveletter_font::{Font, Metrics};
use loveletter_format::{StyleWeight, UfoStore, add_style_at_weight};

#[test]
fn a_style_called_off_leaves_the_family_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let ds = dir.path().join("Demo.designspace");
    let place = BTreeMap::from([("Weight".to_owned(), 700.0)]);

    let called_off = add_style_at_weight(
        &ds,
        "Bold",
        &place,
        None,
        StyleWeight::FromPlace,
        "test",
        &AtomicBool::new(true),
    )
    .unwrap();
    assert!(called_off.is_none());
    assert_eq!(UfoStore::family_styles(&ds).unwrap().len(), 1);
    assert!(!dir.path().join("styles").join("Bold").exists());

    // The same name is free again, and adding the style succeeds.
    let added = add_style_at_weight(
        &ds,
        "Bold",
        &place,
        None,
        StyleWeight::FromPlace,
        "test",
        &AtomicBool::new(false),
    )
    .unwrap()
    .expect("not called off");
    assert_eq!(added.added.name, "Bold");
    assert_eq!(added.weight.map(|w| w.to), Some(700));
    assert_eq!(UfoStore::family_styles(&ds).unwrap().len(), 2);
}
