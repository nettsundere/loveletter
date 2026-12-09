//! Crate integration test: renaming a family changes every style and the
//! designspace (sources and named instances), and an undo writes the old
//! name back. The designspace entries and the font info of the other styles
//! are for other tools that read the files.

// Why not the CLI or the UI: moves up to the CLI: `a_family_rename_reaches_every_style`
// could read the designspace that `font set-info` writes, then undo and compare the file.
// It checks only the replies yet.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;

use loveletter_font::{Font, FontInfo, FontStore, Metrics, Op};
use loveletter_format::{FamilySession, UfoStore};
use norad::designspace::DesignSpaceDocument;

#[test]
fn a_family_renamed_in_one_style_is_renamed_everywhere_and_undo_brings_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let ds = dir.path().join("Demo.designspace");
    let bold = BTreeMap::from([("Weight".to_owned(), 700.0)]);
    UfoStore::add_style(&ds, "Bold", &bold, None, "test").unwrap();
    let before = std::fs::read_to_string(&ds).unwrap();

    let mut session = FamilySession::open(&ds, None, "test").unwrap();
    session
        .execute(Op::SetInfo {
            info: FontInfo {
                family: "Neft".into(),
                style_name: "Regular".into(),
                ..Default::default()
            },
        })
        .unwrap();

    // Every source and every instance carries the new family name, and the
    // style-map names change with it. Each style keeps its own name.
    let doc = DesignSpaceDocument::load(&ds).unwrap();
    for source in &doc.sources {
        assert_eq!(source.familyname.as_deref(), Some("Neft"), "{source:?}");
    }
    let styles: Vec<_> = doc
        .sources
        .iter()
        .map(|s| s.stylename.clone().unwrap())
        .collect();
    assert_eq!(styles, ["Regular", "Bold"]);
    assert_eq!(doc.sources[1].name.as_deref(), Some("Neft Bold"));
    for instance in &doc.instances {
        assert_eq!(instance.familyname.as_deref(), Some("Neft"), "{instance:?}");
        assert_eq!(instance.stylemapfamilyname.as_deref(), Some("Neft"));
    }
    assert_eq!(
        doc.instances[1].postscriptfontname.as_deref(),
        Some("Neft-Bold")
    );
    // The other style's own font was renamed too, keeping its style name.
    let bold_font = UfoStore::open_style(&ds, Some("Bold"))
        .unwrap()
        .load()
        .unwrap();
    assert_eq!(bold_font.info.family, "Neft");
    assert_eq!(bold_font.info.style_name, "Bold");

    // The rename is one change for the whole family. Undoing it here also
    // undoes Bold's part of it, from Bold's own record. The designspace is
    // then the same file as before.
    let id = session.history().unwrap().0.last().unwrap().id;
    session.undo(&[id]).unwrap();
    assert_eq!(session.last_carry()[0].style, "Bold");
    assert!(
        session.last_carry()[0].carried,
        "{:?}",
        session.last_carry()
    );
    let doc = DesignSpaceDocument::load(&ds).unwrap();
    assert_eq!(doc.sources[0].familyname.as_deref(), Some("Demo"));
    assert_eq!(std::fs::read_to_string(&ds).unwrap(), before);
}
