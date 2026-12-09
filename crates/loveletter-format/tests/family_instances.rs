//! Crate integration test: a family's styles are written to the designspace
//! as named instances, for other tools that read the file.

// Why not the CLI or the UI: moves up to the CLI: a CLI test could add the styles with
// `font add-style` and read the designspace that it writes. No CLI test reads the named
// instances yet.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;

use loveletter_font::{Font, Metrics};
use loveletter_format::UfoStore;
use norad::designspace::DesignSpaceDocument;

fn at(axis: &str, value: f64) -> BTreeMap<String, f64> {
    BTreeMap::from([(axis.to_owned(), value)])
}

#[test]
fn every_style_is_a_named_instance_other_tools_can_read() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let ds = dir.path().join("Demo.designspace");
    UfoStore::add_style(&ds, "Bold", &at("Weight", 700.0), None, "test").unwrap();
    UfoStore::add_style(&ds, "Italic", &at("Italic", 1.0), None, "test").unwrap();
    let mut both = at("Weight", 700.0);
    both.insert("Italic".into(), 1.0);
    UfoStore::add_style(&ds, "Bold Italic", &both, Some("Bold"), "test").unwrap();

    let doc = DesignSpaceDocument::load(&ds).unwrap();
    let names: Vec<_> = doc
        .instances
        .iter()
        .map(|i| i.stylename.clone().unwrap())
        .collect();
    assert_eq!(names, ["Regular", "Bold", "Italic", "Bold Italic"]);
    let bold_italic = &doc.instances[3];
    assert_eq!(bold_italic.familyname.as_deref(), Some("Demo"));
    assert_eq!(bold_italic.stylemapfamilyname.as_deref(), Some("Demo"));
    assert_eq!(
        bold_italic.stylemapstylename.as_deref(),
        Some("bold italic")
    );
    assert_eq!(
        bold_italic.postscriptfontname.as_deref(),
        Some("Demo-BoldItalic")
    );
    // Every instance gives a value for every axis, so no location is ambiguous.
    for instance in &doc.instances {
        assert_eq!(instance.location.len(), doc.axes.len(), "{instance:?}");
    }
    let regular = &doc.instances[0];
    for d in &regular.location {
        let axis = doc.axes.iter().find(|a| a.name == d.name).unwrap();
        assert_eq!(
            d.xvalue,
            Some(axis.default),
            "Regular sits at every axis default"
        );
    }

    // The family still opens, style by style.
    let styles = UfoStore::family_styles(&ds).unwrap();
    assert_eq!(styles.len(), 4);

    // Removing a style removes its instance too.
    UfoStore::remove_style(&ds, "Italic", "test").unwrap();
    let doc = DesignSpaceDocument::load(&ds).unwrap();
    let names: Vec<_> = doc
        .instances
        .iter()
        .map(|i| i.stylename.clone().unwrap())
        .collect();
    assert_eq!(names, ["Regular", "Bold", "Bold Italic"]);
}
