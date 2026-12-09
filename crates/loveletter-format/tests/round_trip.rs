//! Crate integration tests for UFO persistence.

// Why not the CLI or the UI: these tests compare the whole font in memory with the font that
// is read back, and the files with what norad writes. No reply shows the whole model.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_font::{
    Anchor, Category, Contour, Font, FontStore, GlyphStatus, Metrics, Op, Pen, PenShape,
    Reordering, Stroke, StrokeRole, SvgPath, VoxClass, apply,
};
use loveletter_format::UfoStore;

#[test]
fn create_then_load_gives_back_the_same_font() {
    let dir = tempfile::tempdir().unwrap();
    let mut font = Font::new("Demo", "Regular", Metrics::default());
    let store = UfoStore::create(dir.path(), &font).unwrap();
    assert!(dir.path().join("Demo.designspace").exists());
    assert!(dir.path().join("Demo-Regular.ufo").exists());

    apply(
        &mut font,
        &Op::AddGlyph {
            name: "n".into(),
            unicodes: vec!['n'],
            advance: 520.0,
        },
    )
    .unwrap();
    apply(
        &mut font,
        &Op::SetStrokes {
            glyph: "n".into(),
            strokes: vec![
                Stroke {
                    flourish: None,
                    id: "stem".into(),
                    role: StrokeRole::Stem,
                    skeleton: SvgPath::new("M 60 0 L 60 500"),
                    start: None,
                    end: None,
                    width: Default::default(),
                },
                Stroke {
                    flourish: None,
                    id: "arch".into(),
                    role: StrokeRole::Bowl,
                    skeleton: SvgPath::new("M 60 350 C 60 480 420 480 420 350 L 420 0"),
                    start: None,
                    end: None,
                    width: Default::default(),
                },
            ],
        },
    )
    .unwrap();
    apply(
        &mut font,
        &Op::SetGlyphPen {
            glyph: "n".into(),
            pen: Some(Pen {
                shape: PenShape::Ellipse,
                width: 90.0,
                contrast: 0.3,
                angle_deg: 20.0,
                ..Default::default()
            }),
        },
    )
    .unwrap();
    apply(
        &mut font,
        &Op::SetAnchors {
            glyph: "n".into(),
            anchors: vec![Anchor {
                name: "top".into(),
                x: 240.0,
                y: 520.0,
            }],
        },
    )
    .unwrap();
    apply(
        &mut font,
        &Op::AddGlyph {
            name: "o".into(),
            unicodes: vec!['o'],
            advance: 540.0,
        },
    )
    .unwrap();
    font.glyph_mut("o").unwrap().outline = vec![Contour {
        path: SvgPath::new(
            "M 270 0 C 400 0 500 120 500 250 C 500 380 400 500 270 500 C 140 500 40 380 40 250 C 40 120 140 0 270 0 Z",
        ),
    }];
    // UFO has no field for a reordering descriptor, so it is stored in the
    // glyph lib, like a joining form's, and it has to come back whole.
    apply(
        &mut font,
        &Op::AddGlyph {
            name: "ka_ssa".into(),
            unicodes: Vec::new(),
            advance: 780.0,
        },
    )
    .unwrap();
    font.glyph_mut("ka_ssa").unwrap().reordering = Some(Reordering {
        conjunct_of: vec!["ka".into(), "ssa".into()],
        half_form: None,
        reph: false,
    });
    apply(
        &mut font,
        &Op::SetKern {
            left: "n".into(),
            right: "o".into(),
            value: Some(-12.0),
            by_hand: true,
        },
    )
    .unwrap();
    apply(
        &mut font,
        &Op::SetGroup {
            name: "public.kern1.round".into(),
            members: vec!["o".into()],
        },
    )
    .unwrap();
    apply(
        &mut font,
        &Op::SetBrief {
            brief: "warm, condensed".into(),
        },
    )
    .unwrap();
    font.classification.category = Category::Serif;
    font.classification.class = Some(VoxClass::Garalde);

    store.save(&font).unwrap();
    let reopened = UfoStore::open(dir.path().join("Demo.designspace")).unwrap();
    let loaded = reopened.load().unwrap();

    assert_eq!(loaded.info, font.info);
    assert_eq!(loaded.metrics, font.metrics);
    assert_eq!(loaded.style, font.style);
    assert_eq!(loaded.classification, font.classification);
    assert_eq!(loaded.brief, font.brief);
    assert_eq!(loaded.glyph_order, font.glyph_order);
    assert_eq!(loaded.kerning, font.kerning);
    // A kern set by hand stays marked, so `kern auto` still keeps it.
    assert!(loaded.kerned_by_hand("n", "o"));
    assert_eq!(loaded.hand_kerning, font.hand_kerning);
    assert_eq!(loaded.groups, font.groups);
    let n = loaded.glyph("n").unwrap();
    assert_eq!(n.status, GlyphStatus::Designed);
    assert_eq!(n.strokes, font.glyph("n").unwrap().strokes);
    assert_eq!(n.pen, font.glyph("n").unwrap().pen);
    assert_eq!(n.anchors, font.glyph("n").unwrap().anchors);
    assert_eq!(n.unicodes, vec!['n']);
    let o = loaded.glyph("o").unwrap();
    assert_eq!(o.outline.len(), 1);
    assert_eq!(
        loaded.glyph("ka_ssa").unwrap().reordering,
        font.glyph("ka_ssa").unwrap().reordering
    );
    // A second save + load must be stable (idempotent on-disk form).
    reopened.save(&loaded).unwrap();
    assert_eq!(reopened.load().unwrap(), loaded);
}

#[test]
fn a_path_with_two_subpaths_becomes_two_ufo_contours() {
    let c = Contour {
        path: SvgPath::new("M 0 0 L 100 0 L 100 100 Z M 20 20 L 80 20 L 80 80 Z"),
    };
    let ufo = loveletter_format::svg_to_contours(&c).unwrap();
    assert_eq!(ufo.len(), 2);
    assert!(
        ufo.iter()
            .all(|k| k.points.iter().all(|p| p.typ != norad::PointType::Move))
    );
}

#[test]
fn open_accepts_directory_ufo_and_designspace() {
    let dir = tempfile::tempdir().unwrap();
    UfoStore::create(
        dir.path(),
        &Font::new("Demo", "Regular", Metrics::default()),
    )
    .unwrap();
    for p in [
        dir.path().to_path_buf(),
        dir.path().join("Demo.designspace"),
        dir.path().join("Demo-Regular.ufo"),
    ] {
        let s = UfoStore::open(&p).unwrap();
        assert!(s.ufo_path().ends_with("Demo-Regular.ufo"));
    }
    let err = UfoStore::open(dir.path().join("Nope.designspace")).unwrap_err();
    assert_eq!(err.code, loveletter_font::ErrorCode::NotFound);
}

#[test]
fn closed_and_open_contours_survive_the_ufo_point_model() {
    for d in [
        "M 0 0 L 100 0 L 100 100 Z",
        "M 0 0 C 10 20 30 40 50 60",
        "M 0 0 Q 50 100 100 0 Z",
    ] {
        let c = Contour {
            path: SvgPath::new(d),
        };
        let ufo = loveletter_format::svg_to_contours(&c).unwrap();
        assert_eq!(ufo.len(), 1);
        let back = loveletter_format::contour_to_svg(&ufo[0]).unwrap();
        let a = c.path.to_bezpath().unwrap();
        let b = back.path.to_bezpath().unwrap();
        assert_eq!(a.elements().len(), b.elements().len(), "{d}");
        let closed =
            |p: &kurbo::BezPath| matches!(p.elements().last(), Some(kurbo::PathEl::ClosePath));
        assert_eq!(closed(&a), closed(&b), "{d}");
    }
}

/// The glyphs of `a` that `b` holds differently, by name, with the first
/// difference spelled out. A whole `Font` is too much to read when a test fails.
fn glyph_differences(a: &Font, b: &Font) -> Vec<String> {
    let mut out = Vec::new();
    for (name, ga) in &a.glyphs {
        match b.glyphs.get(name) {
            None => out.push(format!("{name}: missing")),
            Some(gb) if ga != gb => {
                let what = if ga.outline != gb.outline {
                    format!("outline {:?} vs {:?}", ga.outline, gb.outline)
                } else {
                    format!("{ga:?} vs {gb:?}")
                };
                out.push(format!("{name}: {what}"));
            }
            Some(_) => {}
        }
    }
    for name in b.glyphs.keys() {
        if !a.glyphs.contains_key(name) {
            out.push(format!("{name}: extra"));
        }
    }
    out
}

/// What a session holds after a change is exactly what its files hold, on
/// every template. An outline goes to the file in the file's own form. The
/// session gives the outline that form before the save, instead of reading it
/// back after the save. So the two must agree to the character: for drawn and
/// hand-set outlines, after undo, and after redo.
#[test]
fn a_session_holds_what_its_files_hold_on_every_template() {
    use loveletter_font::Session;
    for name in loveletter_font::template::NAMES {
        let dir = tempfile::tempdir().unwrap();
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        loveletter_font::template::builtin(name)
            .unwrap()
            .seed(&mut font)
            .unwrap();
        UfoStore::create(dir.path(), &font).unwrap();
        let path = dir.path().join("Demo.designspace");
        let same = |session: &Session<UfoStore>, step: &str| {
            let on_disk = UfoStore::open(&path).unwrap().load().unwrap();
            let differences = glyph_differences(session.font(), &on_disk);
            assert!(
                differences.is_empty(),
                "{name}, after {step}: {} glyphs differ, first {}",
                differences.len(),
                differences[0]
            );
            assert!(
                session.font() == &on_disk,
                "{name}, after {step}: the fonts differ outside their glyphs"
            );
        };
        let mut session = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
        same(&session, "open");
        if let Ok(derive) = loveletter_font::ops::derive_all_op(session.font()) {
            session.execute(derive).unwrap();
            same(&session, "glyph derive --all");
        }
        // An outline set by hand, written the way a person writes it: with
        // spaces, a line back to its start, and two subpaths in one path.
        let first = session.font().glyph_order[0].clone();
        session
            .execute(Op::Bake {
                glyph: first.clone(),
            })
            .unwrap();
        same(&session, "bake");
        session
            .execute(Op::SetOutline {
                glyph: first.clone(),
                outline: vec![Contour {
                    path: SvgPath::new("M 0 0 L 100 0 L 100 100 L 0 0 Z M 20 20 L 80 20 L 80 80 Z"),
                }],
            })
            .unwrap();
        same(&session, "set outline by hand");
        assert_eq!(session.font().glyph(&first).unwrap().outline.len(), 2);
        let (entries, _) = session.history().unwrap();
        let last = entries.last().unwrap().id;
        session.undo(&[last]).unwrap();
        same(&session, "undo");
        session.redo(&[last]).unwrap();
        same(&session, "redo");
    }
}

/// `font join on` redraws every letter. In this scenario, the app's preview
/// must match the layout that the CLI reports.
#[test]
fn a_session_holds_what_its_files_hold_after_join_on() {
    use loveletter_font::Session;
    let dir = tempfile::tempdir().unwrap();
    let mut font = Font::new("Demo", "Regular", Metrics::default());
    loveletter_font::template::builtin("latin-basic")
        .unwrap()
        .seed(&mut font)
        .unwrap();
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    session
        .execute(loveletter_font::ops::derive_all_op(session.font()).unwrap())
        .unwrap();
    let joining = loveletter_font::cursive::join_on_tuned(session.font(), true).unwrap();
    session.execute(joining.op.unwrap()).unwrap();
    let on_disk = UfoStore::open(&path).unwrap().load().unwrap();
    let differences = glyph_differences(session.font(), &on_disk);
    assert!(
        differences.is_empty(),
        "{} glyphs differ, first {}",
        differences.len(),
        differences[0]
    );
    assert!(session.font() == &on_disk);
}

/// Every file under `dir`, relative, with its bytes.
fn files_under(dir: &std::path::Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        out: &mut std::collections::BTreeMap<String, Vec<u8>>,
    ) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                // Spelled with `/` on every platform, as the font names its files.
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The modification time of every file under `dir`, relative.
fn times_under(dir: &std::path::Path) -> std::collections::BTreeMap<String, std::time::SystemTime> {
    files_under(dir)
        .keys()
        .map(|name| {
            let modified = std::fs::metadata(dir.join(name))
                .unwrap()
                .modified()
                .unwrap();
            (name.clone(), modified)
        })
        .collect()
}

/// A package written in place is, byte for byte, the package that norad writes
/// from scratch. A save leaves the same files on disk as before, only sooner,
/// and any UFO tool reads it the same way.
#[test]
fn a_package_written_in_place_is_what_norad_writes() {
    let mut font = Font::new("Demo", "Regular", Metrics::default());
    loveletter_font::template::builtin("latin-basic")
        .unwrap()
        .seed(&mut font)
        .unwrap();
    let derive = loveletter_font::ops::derive_all_op(&font).unwrap();
    apply(&mut font, &derive).unwrap();
    apply(
        &mut font,
        &Op::SetKern {
            left: "n".into(),
            right: "o".into(),
            value: Some(-12.5),
            by_hand: true,
        },
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = UfoStore::create(dir.path(), &font).unwrap();
    // Saved twice: the second save finds every file already there.
    store.save(&font).unwrap();
    let in_place = files_under(store.ufo_path());
    let fresh = tempfile::tempdir().unwrap();
    norad::Font::load(store.ufo_path())
        .unwrap()
        .save(fresh.path().join("Demo-Regular.ufo"))
        .unwrap();
    let by_norad = files_under(&fresh.path().join("Demo-Regular.ufo"));
    assert_eq!(
        in_place.keys().collect::<Vec<_>>(),
        by_norad.keys().collect::<Vec<_>>()
    );
    for (name, bytes) in &in_place {
        assert!(bytes == &by_norad[name], "{name} is not what norad writes");
    }
    assert!(in_place.contains_key("kerning.plist"));
}

/// An edit to one glyph writes that glyph's file and no file of the other
/// glyphs. A glyph removed from the font loses its file.
#[test]
fn a_save_writes_only_the_files_that_changed() {
    let mut font = Font::new("Demo", "Regular", Metrics::default());
    loveletter_font::template::builtin("latin-basic")
        .unwrap()
        .seed(&mut font)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = UfoStore::create(dir.path(), &font).unwrap();
    let ufo = store.ufo_path().to_path_buf();
    let before = times_under(&ufo);
    std::thread::sleep(std::time::Duration::from_millis(20));

    let was = font.clone();
    apply(
        &mut font,
        &Op::SetAdvance {
            glyph: "n".into(),
            advance: 600.0,
        },
    )
    .unwrap();
    store.save(&font).unwrap();
    let after = times_under(&ufo);
    let written: Vec<&String> = after
        .iter()
        .filter(|(name, time)| before.get(*name) != Some(time))
        .map(|(name, _)| name)
        .collect();
    // The glyphs whose drawing or advance moved: `n`, and the accented
    // letters that take their advance from it.
    let moved: Vec<String> = font
        .glyphs
        .values()
        .filter(|g| was.glyphs.get(&g.name) != Some(g))
        .map(|g| format!("glyphs/{}.glif", g.name))
        .collect();
    assert!(moved.contains(&"glyphs/n.glif".to_owned()));
    assert_eq!(
        written,
        moved.iter().collect::<Vec<_>>(),
        "written after one advance"
    );

    apply(&mut font, &Op::DeleteGlyph { name: "b".into() }).unwrap();
    store.save(&font).unwrap();
    assert!(!ufo.join("glyphs").join("b.glif").exists());
    assert_eq!(
        UfoStore::open(&ufo).unwrap().load().unwrap().glyph_order,
        font.glyph_order
    );
}

// A save that skips the session (`font new`, `UfoStore::create`) writes the
// anchors as they are. A negative zero, which rounding a small negative number
// gives, is written as plain zero and reads back as zero.
#[test]
fn an_anchor_at_negative_zero_is_written_as_zero() {
    let dir = tempfile::tempdir().unwrap();
    let mut font = Font::new("Demo", "Regular", Metrics::default());
    let mut glyph = loveletter_font::Glyph::new("n", vec!['n'], 500.0);
    glyph.anchors = vec![Anchor {
        name: "bottom".into(),
        x: -0.0,
        y: -0.0,
    }];
    font.insert_glyph(glyph);
    let store = UfoStore::create(dir.path(), &font).unwrap();
    let glif = std::fs::read_to_string(dir.path().join("Demo-Regular.ufo/glyphs/n.glif")).unwrap();
    assert!(!glif.contains("\"-0\""), "{glif}");
    let anchor = &store.load().unwrap().glyphs["n"].anchors[0];
    assert!(anchor.x.is_sign_positive() && anchor.y.is_sign_positive());
}
