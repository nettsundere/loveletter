//! Crate integration test: a save that writes only the files that a change
//! moved leaves the package byte for byte as a whole save would. The test
//! uses a joined font with glyphs built from parts, and checks after an edit
//! and after its undo.

// Why not the CLI or the UI: no command makes a whole save. Every command saves the short
// way, so only the store's own API can write both saves into two folders to compare.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_font::model::{Component, Contour, SvgPath};
use loveletter_font::{Font, FontStore, Glyph, LigatureKind, Metrics, Op, Session};
use loveletter_format::UfoStore;

/// Every file of the package, by its path in it, with its bytes.
fn files(ufo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path.strip_prefix(root).unwrap().to_path_buf(), bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(ufo, ufo, &mut out);
    out
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A glyph drawn as a square of `size`, whose outline is its whole drawing.
fn square(name: &str, size: f64) -> Op {
    upright(name, 0.0, size)
}

/// A glyph drawn as a bar from `bottom` up to `top`, whose outline is its
/// whole drawing.
fn upright(name: &str, bottom: f64, top: f64) -> Op {
    let mut glyph = Glyph::new(name, Vec::new(), 600.0);
    glyph.baked = true;
    glyph.outline = vec![Contour {
        path: SvgPath::new(format!("M0,{bottom} L100,{bottom} L100,{top} L0,{top} Z")),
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

/// A joined font with glyphs built from parts, in `dir`: the joined Latin
/// template drawn and joined, plus a part and a glyph that places it
/// twice by its outline.
fn joined_font_with_parts(dir: &Path) -> Session<UfoStore> {
    let template = loveletter_font::template::builtin("latin-cursive").unwrap();
    let font = Font::from_template_in(
        "Demo",
        "Regular",
        Metrics::default(),
        Some(&template),
        loveletter_font::template::FontProportions::Template,
    )
    .unwrap();
    UfoStore::create(dir, &font).unwrap();
    let path = dir.join("Demo.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    let derive = loveletter_font::derive_all_op(session.font()).unwrap();
    session.execute(derive).unwrap();
    let joining = loveletter_font::cursive::join_on(session.font()).unwrap();
    session
        .execute(joining.op.expect("the template's letters join"))
        .unwrap();
    session.execute(square("part", 100.0)).unwrap();
    session
        .execute(built_from("whole", &[("part", 0.0), ("part", 200.0)]))
        .unwrap();
    session
}

/// A font of the plain Latin template, drawn, with a ligature so it has
/// feature code, in `dir`: a font that joins nothing, so its feature code
/// reads no drawing.
fn plain_font_with_a_ligature(dir: &Path) -> Session<UfoStore> {
    let template = loveletter_font::template::builtin("latin-basic").unwrap();
    let font = Font::from_template_in(
        "Demo",
        "Regular",
        Metrics::default(),
        Some(&template),
        loveletter_font::template::FontProportions::Template,
    )
    .unwrap();
    UfoStore::create(dir, &font).unwrap();
    let path = dir.join("Demo.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    let derive = loveletter_font::derive_all_op(session.font()).unwrap();
    session.execute(derive).unwrap();
    session.execute(square("f_i", 300.0)).unwrap();
    session
        .execute(Op::SetLigature {
            glyph: "f_i".into(),
            components: vec!["f".into(), "i".into()],
            kind: LigatureKind::Liga,
        })
        .unwrap();
    session
}

/// The file at `path` in the package at `dir`, as text.
fn package_text(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join("Demo-Regular.ufo").join(path)).unwrap_or_default()
}

/// Assert that the package at `short` (saved the short way, by the session)
/// holds byte for byte what a whole save of `font` leaves at `whole`. Before
/// the save, `whole` holds the files as they were before the change.
fn assert_as_a_whole_save(short: &Path, whole: &Path, font: &Font, what: &str) {
    UfoStore::open(whole.join("Demo.designspace"))
        .unwrap()
        .save(font)
        .unwrap();
    let short = files(&short.join("Demo-Regular.ufo"));
    let whole = files(&whole.join("Demo-Regular.ufo"));
    let differ: Vec<&PathBuf> = short
        .keys()
        .chain(whole.keys())
        .filter(|p| short.get(*p) != whole.get(*p))
        .collect();
    assert!(
        differ.is_empty(),
        "after {what}, these files differ: {differ:?}"
    );
}

#[test]
fn a_change_saved_the_short_way_leaves_the_files_as_a_whole_save_would() {
    let dir = tempfile::tempdir().unwrap();
    let short = dir.path().join("short");
    let whole = dir.path().join("whole");
    std::fs::create_dir_all(&short).unwrap();
    let mut session = joined_font_with_parts(&short);

    // An advance that the letter's joined forms follow: several glyph files
    // move.
    copy_dir(&short, &whole);
    session
        .execute(Op::SetAdvance {
            glyph: "a".into(),
            advance: 620.0,
        })
        .unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "an advance");

    // A part drawn again. The glyph that places it keeps a reference in its
    // file, which the part's drawing tells apart from the glyph's own
    // contours. So its file moves with the part's file.
    copy_dir(&short, &whole);
    session.execute(square("part", 140.0)).unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a part drawn again");

    // A glyph removed: its file goes, and the glyphs placed on it stay.
    copy_dir(&short, &whole);
    session
        .execute(Op::DeleteGlyph {
            name: "whole".into(),
        })
        .unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a deletion");

    // Something that every glyph's file depends on: the package is written
    // whole.
    copy_dir(&short, &whole);
    let mut metrics = session.font().metrics.clone();
    metrics.x_height += 10.0;
    session.execute(Op::SetMetrics { metrics }).unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "the metrics");

    // Undo, change by change, writes the restored glyphs back.
    let (entries, _) = session.history().unwrap();
    for entry in entries.iter().rev().take(4) {
        copy_dir(&short, &whole);
        session.undo(&[entry.id]).unwrap();
        assert_as_a_whole_save(
            &short,
            &whole,
            session.font(),
            &format!("undoing {}", entry.summary),
        );
    }
    assert!(session.font().glyph("whole").is_ok());
}

// The win box is read from the box that the files hold and the ink of what
// moved, not from every glyph. A glyph that sets a side and then shrinks is
// the case where the rest must be read after all.
#[test]
fn the_win_box_follows_its_extreme_glyph_up_and_down() {
    let dir = tempfile::tempdir().unwrap();
    let short = dir.path().join("short");
    let whole = dir.path().join("whole");
    std::fs::create_dir_all(&short).unwrap();
    let mut session = joined_font_with_parts(&short);

    // Far above and below the box: the glyph sets both sides.
    let as_drawn = package_text(&short, "fontinfo.plist");
    copy_dir(&short, &whole);
    session.execute(upright("tower", -700.0, 2000.0)).unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a glyph past the box");
    let info = package_text(&short, "fontinfo.plist");
    assert!(
        info.contains("<integer>2000</integer>") && info.contains("<integer>700</integer>"),
        "the box follows the tower: {info}"
    );

    // Another glyph, within what the tower reaches: the box stays.
    copy_dir(&short, &whole);
    session.execute(upright("pillar", -400.0, 1500.0)).unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a glyph within the box");

    // The tower shrinks: the pillar sets the box now.
    copy_dir(&short, &whole);
    session.execute(upright("tower", -100.0, 1200.0)).unwrap();
    assert_as_a_whole_save(
        &short,
        &whole,
        session.font(),
        "the extreme glyph shrinking",
    );
    let info = package_text(&short, "fontinfo.plist");
    assert!(
        info.contains("<integer>1500</integer>") && info.contains("<integer>400</integer>"),
        "the box follows the pillar: {info}"
    );

    // Both back within the letters: the box is the letters' again.
    for (name, what) in [
        ("pillar", "the pillar shrinking"),
        ("tower", "the tower shrinking"),
    ] {
        copy_dir(&short, &whole);
        session.execute(upright(name, 0.0, 300.0)).unwrap();
        assert_as_a_whole_save(&short, &whole, session.font(), what);
    }
    assert_eq!(
        package_text(&short, "fontinfo.plist"),
        as_drawn,
        "the box is the letters' own"
    );

    // After the undo, the tower is back.
    let (entries, _) = session.history().unwrap();
    for entry in entries.iter().rev().take(3) {
        copy_dir(&short, &whole);
        session.undo(&[entry.id]).unwrap();
        assert_as_a_whole_save(
            &short,
            &whole,
            session.font(),
            &format!("undoing {}", entry.summary),
        );
    }
}

// The feature code is kept as the files hold it when nothing that it is made
// from moved, and made again when something did. Either way, the package is
// what a whole save leaves.
#[test]
fn the_feature_code_is_made_again_only_when_what_it_reads_moves() {
    let dir = tempfile::tempdir().unwrap();
    let short = dir.path().join("short");
    let whole = dir.path().join("whole");
    std::fs::create_dir_all(&short).unwrap();
    let mut session = plain_font_with_a_ligature(&short);
    assert!(
        package_text(&short, "features.fea").contains("sub f i by f_i;"),
        "the ligature is in the code"
    );

    // A drawing, which the code of a font that joins nothing does not read.
    copy_dir(&short, &whole);
    session
        .execute(Op::SetPenScale {
            glyph: "f".into(),
            scale: Some(1.2),
            at_most: false,
        })
        .unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a letter's pen");

    // A pair kerned: kerning is not part of the code.
    copy_dir(&short, &whole);
    session
        .execute(Op::SetKern {
            left: "f".into(),
            right: "i".into(),
            value: Some(-40.0),
            by_hand: true,
        })
        .unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a kerned pair");

    // One more ligature: the code changes.
    copy_dir(&short, &whole);
    session.execute(square("f_l", 300.0)).unwrap();
    session
        .execute(Op::SetLigature {
            glyph: "f_l".into(),
            components: vec!["f".into(), "l".into()],
            kind: LigatureKind::Liga,
        })
        .unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a ligature");
    assert!(package_text(&short, "features.fea").contains("sub f l by f_l;"));

    // A ligature removed: the code changes.
    copy_dir(&short, &whole);
    session
        .execute(Op::DeleteGlyph { name: "f_l".into() })
        .unwrap();
    assert_as_a_whole_save(&short, &whole, session.font(), "a ligature taken out");

    // In a font that joins, the code reads a letter's drawing (its ends set
    // the heights by which the forms are picked). The code is made again,
    // and the package still matches a whole save.
    let joined = dir.path().join("joined");
    let joined_whole = dir.path().join("joined-whole");
    std::fs::create_dir_all(&joined).unwrap();
    let mut session = joined_font_with_parts(&joined);
    copy_dir(&joined, &joined_whole);
    session
        .execute(Op::SetPenScale {
            glyph: "n".into(),
            scale: Some(1.2),
            at_most: false,
        })
        .unwrap();
    assert_as_a_whole_save(
        &joined,
        &joined_whole,
        session.font(),
        "a joined letter's pen",
    );
    copy_dir(&joined, &joined_whole);
    session
        .execute(Op::SetKern {
            left: "n".into(),
            right: "o".into(),
            value: Some(-30.0),
            by_hand: true,
        })
        .unwrap();
    assert_as_a_whole_save(
        &joined,
        &joined_whole,
        session.font(),
        "a joined pair kerned",
    );
}

// In a font that joins and varies, the code reads a letter's drawing only
// for the heights of its ends and whether it varies. A letter redrawn with
// its ends where they were keeps the code that the files hold. For a letter
// whose ends moved, the code is made again. Either way the package matches
// a whole save.
#[test]
fn a_joined_letter_redrawn_with_its_ends_in_place_keeps_the_code() {
    use loveletter_font::cursive::drawn_ends_read;
    let dir = tempfile::tempdir().unwrap();
    let short = dir.path().join("short");
    let whole = dir.path().join("whole");
    std::fs::create_dir_all(&short).unwrap();
    let mut session = joined_font_with_parts(&short);
    let varying = loveletter_font::natural_variation::variants_on(
        session.font(),
        loveletter_font::natural_variation::NaturalVariation::default(),
    )
    .unwrap();
    session.execute(varying.op.unwrap()).unwrap();
    let code = package_text(&short, "features.fea");
    assert!(
        code.contains("loveletter_join"),
        "the joins are in the code"
    );

    // The bowl of `o` bent, its ends where they were.
    let before = session.font().clone();
    let mut strokes = before.glyphs["o"].strokes.clone();
    for stroke in &mut strokes {
        let path = stroke.skeleton.to_bezpath().unwrap();
        let els: Vec<kurbo::PathEl> = path
            .elements()
            .iter()
            .map(|el| match *el {
                kurbo::PathEl::CurveTo(a, b, c) => kurbo::PathEl::CurveTo(
                    a + kurbo::Vec2::new(4.0, 0.0),
                    b + kurbo::Vec2::new(4.0, 0.0),
                    c,
                ),
                other => other,
            })
            .collect();
        stroke.skeleton = SvgPath::from_bezpath(&kurbo::BezPath::from_vec(els));
    }
    assert_ne!(strokes, before.glyphs["o"].strokes, "the bowl is bent");
    copy_dir(&short, &whole);
    session
        .execute(Op::SetStrokes {
            glyph: "o".into(),
            strokes,
        })
        .unwrap();
    assert_eq!(
        drawn_ends_read(&before, &before.glyphs["o"]),
        drawn_ends_read(session.font(), &session.font().glyphs["o"]),
        "the ends sit where they did"
    );
    assert_as_a_whole_save(
        &short,
        &whole,
        session.font(),
        "a joined letter's bowl bent",
    );
    assert_eq!(package_text(&short, "features.fea"), code);

    // `n` left with no strokes: what the code reads of its ends changed, so
    // the code is made again from the font as it is.
    let before = session.font().clone();
    copy_dir(&short, &whole);
    session
        .execute(Op::SetStrokes {
            glyph: "n".into(),
            strokes: Vec::new(),
        })
        .unwrap();
    assert_ne!(
        drawn_ends_read(&before, &before.glyphs["n"]),
        drawn_ends_read(session.font(), &session.font().glyphs["n"]),
        "what the ends of `n` say moved"
    );
    assert_as_a_whole_save(
        &short,
        &whole,
        session.font(),
        "a joined letter's strokes taken out",
    );
}

// When the save keeps the feature code, it ignores only changes to what
// `features_from` never reads. This test proves that over every built-in
// template and a font that joins. So a generator that starts reading one of
// those things fails this test, rather than leaving a stale `features.fea`
// behind. The save's own decision is not public, so the test checks its
// premise through the generator itself.
#[test]
fn the_feature_code_reads_nothing_the_save_lets_pass() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("joined")).unwrap();
    let mut fonts: Vec<(String, Font)> = loveletter_font::template::NAMES
        .iter()
        .map(|name| {
            let template = loveletter_font::template::builtin(name).unwrap();
            let font = Font::from_template_in(
                "Demo",
                "Regular",
                Metrics::default(),
                Some(&template),
                loveletter_font::template::FontProportions::Template,
            )
            .unwrap();
            ((*name).to_owned(), font)
        })
        .collect();
    let mut joined = joined_font_with_parts(&dir.path().join("joined"));
    fonts.push(("latin-cursive, joined".into(), joined.font().clone()));
    let varying = loveletter_font::natural_variation::variants_on(
        joined.font(),
        loveletter_font::natural_variation::NaturalVariation::default(),
    )
    .unwrap();
    joined
        .execute(varying.op.expect("the letters vary"))
        .unwrap();
    assert!(
        !loveletter_font::natural_variation::feature_code(joined.font()).is_empty(),
        "the variants are in the code"
    );
    fonts.push((
        "latin-cursive, joined and varied".into(),
        joined.font().clone(),
    ));
    let mut drawings_checked = 0;
    let mut joined_drawings_checked = 0;
    for (name, font) in fonts {
        let code = loveletter_format::features_from(&font);
        let reads_outlines = !loveletter_font::indic_clusters::reach_feature_code(&font).is_empty();
        let reads_drawings = reads_outlines
            || font.natural_variation.is_some()
            || loveletter_font::cursive::is_joined(&font);
        let mut changed = font.clone();
        let first = font.glyphs.keys().next().cloned().unwrap();
        changed
            .kerning
            .entry(first.clone())
            .or_default()
            .insert(first.clone(), -10.0);
        changed
            .groups
            .insert("public.kern1.probe".into(), vec![first.clone()]);
        changed
            .hand_kerning
            .entry(first.clone())
            .or_default()
            .insert(first.clone());
        changed.notes.clear();
        changed.join_marks.clear();
        changed.join_weights = None;
        changed.reference_marks.clear();
        for glyph in changed.glyphs.values_mut() {
            glyph.status = match glyph.status {
                loveletter_font::GlyphStatus::Designed => loveletter_font::GlyphStatus::Derived,
                _ => loveletter_font::GlyphStatus::Designed,
            };
            glyph.background = Some("#123456".into());
            glyph.foreground = Some("#654321".into());
            glyph.layers.clear();
            glyph.join_form_by_hand = None;
            glyph.joins_drawn_from = None;
            glyph.ligature_by_hand = None;
            if !reads_outlines {
                // An anchor's position along the line: the compiler reads
                // it, never the code (the code reads its height for the band
                // that a plug falls in), except where a vowel sign's reach
                // is read.
                for anchor in &mut glyph.anchors {
                    anchor.x += 3.0;
                }
                // A part placed a little further along: the code reads it
                // only through the drawing that it makes (see below).
                for component in &mut glyph.components {
                    component.transform[4] += 2.0;
                }
                // Any width except a full-width glyph's, which the code
                // halves for `halt`.
                if !font.full_width(&font.glyphs[&glyph.name]) {
                    glyph.advance += 5.0;
                }
                glyph.outline = vec![Contour {
                    path: SvgPath::new("M0,0 L10,0 L10,10 Z"),
                }];
            }
            if !reads_drawings {
                glyph.strokes.clear();
                glyph.shapes.clear();
                glyph.pen = Some(loveletter_font::Pen::default());
                glyph.pen_scale = Some(1.7);
            }
        }
        if !reads_drawings {
            drawings_checked += 1;
        } else if !reads_outlines {
            // The code of a font that joins or varies reads a drawing only
            // through its letters' ends and strokes (`drawn_ends_read`,
            // `varies`). With every drawing redrawn heavier and its curves
            // bent wherever that reading stays the same, the code is the same.
            joined_drawings_checked += redrawn_where_read_alike(&font, &mut changed);
        }
        assert_eq!(
            loveletter_format::features_from(&changed),
            code,
            "the feature code of {name} read something the save lets pass"
        );
    }
    assert!(
        joined_drawings_checked > 20,
        "letters of the joined fonts were redrawn ({joined_drawings_checked})"
    );
    assert!(
        drawings_checked > 5,
        "the drawings were let pass in most fonts"
    );
}

/// Draw every glyph of `changed` (a copy of `font`) heavier, bend its
/// strokes' curves and remove its shapes. The exception is a glyph where that
/// changes what the joining or varying code reads of it (its ends' heights,
/// whether it varies); that glyph keeps its drawing as in `font`. Returns how
/// many glyphs keep the new drawing.
fn redrawn_where_read_alike(font: &Font, changed: &mut Font) -> usize {
    use loveletter_font::cursive::drawn_ends_read;
    use loveletter_font::natural_variation::varies;
    let bent = |path: &SvgPath| -> SvgPath {
        let Ok(p) = path.to_bezpath() else {
            return path.clone();
        };
        // Every control point moved, the ends left where they are.
        let els: Vec<kurbo::PathEl> = p
            .elements()
            .iter()
            .map(|el| match *el {
                kurbo::PathEl::CurveTo(a, b, c) => kurbo::PathEl::CurveTo(
                    a + kurbo::Vec2::new(3.0, -2.0),
                    b + kurbo::Vec2::new(-2.0, 3.0),
                    c,
                ),
                kurbo::PathEl::QuadTo(a, b) => {
                    kurbo::PathEl::QuadTo(a + kurbo::Vec2::new(3.0, 2.0), b)
                }
                other => other,
            })
            .collect();
        SvgPath::from_bezpath(&kurbo::BezPath::from_vec(els))
    };
    for glyph in changed.glyphs.values_mut() {
        glyph.pen_scale = Some(1.3);
        glyph.shapes.clear();
        for stroke in &mut glyph.strokes {
            stroke.skeleton = bent(&stroke.skeleton);
        }
    }
    // A glyph built on another depends on its base's drawing. Each glyph
    // whose reading differs is put back together with what it is built on,
    // until every reading matches the font's.
    for _ in 0..32 {
        let off: Vec<String> = changed
            .glyphs
            .values()
            .filter(|g| {
                let was = &font.glyphs[&g.name];
                drawn_ends_read(font, was) != drawn_ends_read(changed, g)
                    || varies(font, was) != varies(changed, g)
            })
            .map(|g| g.name.clone())
            .collect();
        if off.is_empty() {
            break;
        }
        let mut back: Vec<String> = off.clone();
        for name in &off {
            back.extend(font.glyphs[name].components.iter().map(|c| c.base.clone()));
        }
        for name in back {
            let (Some(was), Some(g)) = (font.glyphs.get(&name), changed.glyphs.get_mut(&name))
            else {
                continue;
            };
            g.strokes = was.strokes.clone();
            g.pen_scale = was.pen_scale;
            g.shapes = was.shapes.clone();
            g.components = was.components.clone();
        }
    }
    changed
        .glyphs
        .values()
        .filter(|g| font.glyphs[&g.name].strokes != g.strokes)
        .count()
}

/// A glyph that the package already holds keeps its file when a new glyph's
/// file name would clash with it. `x_` is stored in `x_.glif`. Adding `X`
/// (whose file is `X_.glif`, the same name on a case-insensitive disk) must
/// not move `x_` to `x_01.glif` in the index while its file stays unwritten
/// and the old one is swept. That once lost the glyph. The index names the
/// files on disk, and only the new glyph gets a new name.
#[test]
fn a_new_glyph_whose_file_name_clashes_leaves_the_old_glyphs_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let font = Font::new("Demo", "Regular", Metrics::default());
    UfoStore::create(dir.path(), &font).unwrap();
    let path = dir.path().join("Demo.designspace");
    let mut session = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    session.execute(square("x_", 100.0)).unwrap();
    let glyphs = dir.path().join("Demo-Regular.ufo").join("glyphs");
    let before = files(&glyphs);
    assert!(before.contains_key(Path::new("x_.glif")), "{before:?}");

    session.execute(square("X", 200.0)).unwrap();
    let after = files(&glyphs);
    // `x_` keeps its file, byte for byte; `X` gets a name that no file has.
    assert_eq!(
        after.get(Path::new("x_.glif")),
        before.get(Path::new("x_.glif"))
    );
    let index = String::from_utf8(after[Path::new("contents.plist")].clone()).unwrap();
    let file_of = |name: &str| {
        index
            .split(&format!("<key>{name}</key>"))
            .nth(1)
            .and_then(|rest| rest.split("<string>").nth(1))
            .and_then(|rest| rest.split("</string>").next())
            .unwrap_or_else(|| panic!("{name} in the index: {index}"))
            .to_owned()
    };
    assert_eq!(file_of("x_"), "x_.glif", "{index}");
    let x_file = file_of("X");
    assert_ne!(x_file.to_lowercase(), "x_.glif", "{index}");
    assert!(
        after.contains_key(Path::new(&x_file)),
        "{x_file} missing: {after:?}"
    );
    // Read back, both glyphs are there with their drawings.
    let reopened = Session::open(UfoStore::open(&path).unwrap(), "cli").unwrap();
    assert_eq!(reopened.font().glyphs["x_"].outline.len(), 1);
    assert_eq!(reopened.font().glyphs["X"].outline.len(), 1);
}
