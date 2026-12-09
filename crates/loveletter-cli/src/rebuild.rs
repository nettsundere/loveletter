//! `font rebuild --onto <template|font> --from <id>`: loveletter replays the font's
//! recorded changes onto a new base (`loveletter_font::rebuild`). The apps' Rebuild
//! sheet runs the same code. With a template as the base, the font itself is rebuilt
//! on a fresh copy of that template. With another font as the base, that font
//! receives the changes. Either way, the font that changes gets one undo step.

use std::path::Path;

use loveletter_font::rebuild::{self, Rebuilt};
use loveletter_font::{Error, ErrorCode, FontStore, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

pub fn rebuild(
    session: &mut Session<UfoStore>,
    onto: &str,
    from: Option<u64>,
    dry_run: bool,
) -> Result<Value> {
    if loveletter_font::template::builtin(onto).is_ok() {
        let rebuilt = rebuild::onto_template(session, onto, from)?;
        let written = match dry_run {
            true => None,
            false => rebuild::write(session, &rebuilt, &rebuild::label(onto, None))?,
        };
        let path = session.store().root().display().to_string();
        return Ok(reply(
            onto, "template", &path, from, &rebuilt, written, dry_run,
        ));
    }
    let path = Path::new(onto);
    if !path.exists() {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("no template or font named `{onto}`"),
        )
        .with_detail("onto", onto)
        .with_hint(
            "Name a template (`loveletter template list`) or a font: a .designspace, a .ufo or a folder holding one.",
        ));
    }
    let store = UfoStore::open(path)?;
    let same = |a: &Path, b: &Path| {
        a.canonicalize()
            .ok()
            .zip(b.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
    };
    if same(store.root(), session.store().root()) {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font cannot be rebuilt onto itself",
        )
        .with_hint(format!(
            "To rebuild it on a fresh copy of its template, name the template: `--onto {}`.",
            session.font().template
        )));
    }
    let mut target = Session::open(store, session.actor())?;
    let rebuilt = rebuild::onto_font(session, &target, from)?;
    let label = rebuild::label(onto, Some(&session.font().info.family));
    let written = match dry_run {
        true => None,
        false => rebuild::write(&mut target, &rebuilt, &label)?,
    };
    Ok(reply(onto, "font", onto, from, &rebuilt, written, dry_run))
}

fn reply(
    onto: &str,
    base: &str,
    font: &str,
    from: Option<u64>,
    rebuilt: &Rebuilt,
    written: Option<u64>,
    dry_run: bool,
) -> Value {
    let next = match (dry_run, written, rebuilt.op.is_some()) {
        (true, _, true) => format!(
            "Nothing was changed. Run it again without --dry-run to make it one undo step in {font}."
        ),
        (_, _, false) => {
            "The font already stands as the rebuild would leave it: nothing to change.".to_owned()
        }
        (false, Some(id), true) => format!(
            "Done as one change, #{id} in {font}'s history: `loveletter --font {font} undo --id {id}` takes it back."
        ),
        (false, None, true) => "Done.".to_owned(),
    };
    // When the base now draws a glyph differently, the replayed edit still
    // stands over it. Name those glyphs, and say how to take the base's drawing instead.
    let next = match rebuilt.over_new_drawing.first() {
        Some(first) if base == "template" => {
            let names: Vec<&str> = rebuilt
                .over_new_drawing
                .iter()
                .map(|o| o.glyph.as_str())
                .collect();
            format!(
                "{next} Your edits stand over {} the template now draws differently ({}): `template show {onto}` holds its strokes, and `glyph set-skeleton {} --strokes` takes them.",
                if names.len() == 1 {
                    "a glyph"
                } else {
                    "glyphs"
                },
                names.join(", "),
                first.glyph
            )
        }
        _ => next,
    };
    let mut v = json!({
        "onto": onto,
        "base": base,
        "font": font,
        "from": from,
        "applied": rebuilt.applied,
        "changed": rebuilt.changed,
        "skipped": rebuilt.skipped,
        "counts": {
            "applied": rebuilt.applied.len(),
            "changed": rebuilt.changed.len(),
            "skipped": rebuilt.skipped.len(),
        },
        "glyphs": rebuilt.glyphs,
        "kerned": rebuilt.kerned,
        "next": next,
    });
    if !rebuilt.mapped.is_empty() {
        v["mapped"] = json!(rebuilt.mapped);
    }
    if !rebuilt.over_new_drawing.is_empty() {
        v["over_new_drawing"] = json!(rebuilt.over_new_drawing);
    }
    if let Some(id) = written {
        v["history_id"] = json!(id);
    }
    if dry_run {
        v["dry_run"] = json!(true);
    }
    v
}
