//! Marks and shapes: the CLI's part of drawing shapes exactly from their
//! numbers and of placing marks by reference. The ops come from the font
//! crate (`loveletter_font::shapes`), so the apps make exactly the same ops.

use loveletter_font::shapes::{
    mark_delete_op, mark_list, mark_set_op, place_mark_op, placed_in, placements_of,
    remove_placements_op,
};
use loveletter_font::{Error, ErrorCode, Op, Result, Session, Shape, mark_glyph_name};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::MarkCommand;
use crate::commands::{execute, json_arg};

/// One shape as a JSON object, or several as an array.
fn shapes_arg(what: &str, arg: &str) -> Result<Vec<Shape>> {
    let value: Value = json_arg(what, arg)?;
    let shapes = if value.is_array() {
        serde_json::from_value::<Vec<Shape>>(value)
    } else {
        serde_json::from_value::<Shape>(value).map(|s| vec![s])
    };
    shapes.map_err(|e| {
        Error::new(ErrorCode::Validation, format!("{what} is not a shape: {e}")).with_hint(
            "A shape is an object with a `kind` (circle, ellipse, arc, drop, flame) and its numbers, e.g. {\"kind\":\"drop\",\"r\":45}; `loveletter schema` has every field.",
        )
    })
}

pub(crate) fn point_arg(at: &str) -> Result<(f64, f64)> {
    let mut parts = at.split(',').map(|p| p.trim().parse::<f64>());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(x)), Some(Ok(y)), None) if x.is_finite() && y.is_finite() => Ok((x, y)),
        _ => Err(
            Error::new(ErrorCode::Usage, format!("--at `{at}` is not a point"))
                .with_hint("Give x,y in font units, e.g. --at 240,700."),
        ),
    }
}

pub(crate) fn mark_command(
    session: &mut Session<UfoStore>,
    cmd: MarkCommand,
    dry_run: bool,
) -> Result<Value> {
    match cmd {
        MarkCommand::Set { name, shape } => {
            let op = mark_set_op(session.font(), &name, shapes_arg("shape", &shape)?)?;
            let mut reply = execute(session, op, dry_run)?;
            if let Value::Object(m) = &mut reply {
                m.insert("mark".into(), json!(name));
                m.insert(
                    "placed_in".into(),
                    json!(placed_in(session.font(), &mark_glyph_name(&name))),
                );
            }
            Ok(reply)
        }
        MarkCommand::List => Ok(json!({ "marks": mark_list(session.font()) })),
        MarkCommand::Delete { name } => {
            let op = mark_delete_op(session.font(), &name)?;
            execute(session, op, dry_run)
        }
    }
}

pub(crate) fn place_mark(
    session: &mut Session<UfoStore>,
    name: String,
    mark: String,
    at: &str,
    scale: f64,
    rotate: f64,
    dry_run: bool,
) -> Result<Value> {
    let op = place_mark_op(session.font(), &name, &mark, point_arg(at)?, scale, rotate)?;
    execute(session, op, dry_run)
}

pub(crate) fn remove_mark(
    session: &mut Session<UfoStore>,
    name: String,
    mark: String,
    at: Option<&str>,
    dry_run: bool,
) -> Result<Value> {
    let placed: Vec<_> = placements_of(session.font(), &name, &mark)?;
    if placed.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` does not place the mark `{mark}`"),
        )
        .with_hint(format!(
            "Run `loveletter glyph show {name}` to see its components."
        )));
    }
    let indices: Vec<usize> = match at {
        None => placed.iter().map(|p| p.index).collect(),
        Some(at) => {
            let (x, y) = point_arg(at)?;
            placed
                .iter()
                .min_by(|a, b| {
                    (a.x - x)
                        .hypot(a.y - y)
                        .total_cmp(&(b.x - x).hypot(b.y - y))
                })
                .map(|p| p.index)
                .into_iter()
                .collect()
        }
    };
    let op = remove_placements_op(session.font(), &name, &indices)?;
    execute(session, op, dry_run)
}

pub(crate) fn add_shape(
    session: &mut Session<UfoStore>,
    name: String,
    shape: &str,
    dry_run: bool,
) -> Result<Value> {
    let mut shapes = session.font().glyph(&name)?.shapes.clone();
    shapes.extend(shapes_arg("shape", shape)?);
    execute(
        session,
        Op::SetShapes {
            glyph: name,
            shapes,
        },
        dry_run,
    )
}

pub(crate) fn set_shapes(
    session: &mut Session<UfoStore>,
    name: String,
    shapes: &str,
    dry_run: bool,
) -> Result<Value> {
    let shapes = shapes_arg("shapes", shapes)?;
    execute(
        session,
        Op::SetShapes {
            glyph: name,
            shapes,
        },
        dry_run,
    )
}
