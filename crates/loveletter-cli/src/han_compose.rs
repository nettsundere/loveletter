//! `glyph compose`, `font compose` and `glyph position-form`. The first
//! composes a Han character from its structure (an ideographic description
//! sequence). The second composes a set of them from a file. The third
//! records that a glyph is one position form of another.

use std::path::Path;

use loveletter_font::han_compose::{
    ComposeStatus, compose_font as compose_font_op, compose_glyph as compose_glyph_op,
    read_structure_file,
};
use loveletter_font::model::{Position, PositionForm};
use loveletter_font::ops::Op;
use loveletter_font::{Error, ErrorCode, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::execute;
use crate::parts::with_part_drawings;

fn to_value<T: serde::Serialize>(v: &T) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// `glyph compose <name> --ids <sequence> [--redraw]`: the character's row,
/// and the op's reply (the glyph, with how each part is drawn) when
/// something changed.
pub(crate) fn compose_glyph(
    session: &mut Session<UfoStore>,
    name: &str,
    ids: &str,
    redraw: bool,
    dry_run: bool,
) -> Result<Value> {
    let composition = compose_glyph_op(session.font(), name, ids, redraw)?;
    // A glyph drawn by hand is left alone, and the command says so as a
    // refusal, not as a reply that reads like a success with a hint in it.
    if composition.composed.status == ComposeStatus::DrawnByHand && !redraw {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` is drawn by hand and was left alone"),
        )
        .with_detail("glyph", name)
        .with_detail("structure", ids)
        .with_hint(format!(
            "Pass --redraw to compose `{name}` from {ids} instead; undo brings the drawing back."
        )));
    }
    let mut v = to_value(&composition.composed)?;
    if let Some(op) = composition.op {
        let mut reply = execute(session, op, dry_run)?;
        // When one batch adds and composes a glyph, its reply lists only the
        // names that it changed. The caller asked for the glyph itself.
        if reply.get("glyph").is_none()
            && !dry_run
            && let Ok(glyph) = session.font().glyph(name)
            && let Value::Object(m) = &mut reply
        {
            m.insert("glyph".into(), to_value(glyph)?);
        }
        let reply = with_part_drawings(session.font(), reply);
        if let Value::Object(m) = &mut v {
            m.insert("reply".into(), reply);
        }
    }
    Ok(v)
}

/// `glyph compose [<name>...] [--all] [--stale] [--operator <ops>]`: the
/// chosen characters laid out again from the structures that they keep, as
/// one undo step, with the counts, a sample and the characters left.
pub(crate) fn compose_again(
    session: &mut Session<UfoStore>,
    names: &[String],
    all: bool,
    stale: bool,
    operator: Option<&str>,
    dry_run: bool,
) -> Result<Value> {
    if names.is_empty() && !all && !stale && operator.is_none() {
        return Err(
            Error::new(ErrorCode::Usage, "say which characters to compose").with_hint(
                "Name the glyphs to lay out again from the structures they keep \
             (`glyph compose uni82C1 uni82FE`), or choose them: --all for every composed \
             character, --stale for those an older layout rule laid out, --operator ⿱⿳ for \
             those whose structure uses an operator. To compose from a structure of your own, \
             add --ids <sequence> to one name.",
            ),
        );
    }
    let operators = match operator {
        Some(text) => loveletter_font::han_compose::parse_operators(text)?,
        None => Vec::new(),
    };
    let again =
        loveletter_font::han_compose::compose_again(session.font(), names, stale, &operators)?;
    let mut v = to_value(&again)?;
    let next_step = if again.chosen == 0 && stale {
        "No composed character was laid out by an older rule, so nothing changed.".to_owned()
    } else if again.chosen == 0 {
        "No composed character matched the choice, so nothing changed.".to_owned()
    } else if again.op.is_none() {
        "Every chosen character is already laid out by this rule; nothing changed.".to_owned()
    } else if dry_run {
        "Run the same command without --dry-run to lay them out; it is one undo step.".to_owned()
    } else if again.composed == 0 {
        format!(
            "No part moved: the change only records this rule's version on {} characters. Undo \
             takes it back in one step.",
            again.version_updated
        )
    } else {
        let chars: String = again.sample.iter().filter_map(|r| r.ch).collect();
        format!(
            "Read the characters again (`render text \"{chars}\"` shows the first of them); undo \
             brings back the old layout in one step."
        )
    };
    if let Some(op) = again.op {
        take_batch_reply(&mut v, execute(session, op, dry_run)?);
    }
    v["next_step"] = Value::String(if again.left.is_empty() {
        next_step
    } else {
        format!(
            "{next_step} {} were left as they were: `left` says why and what to do about each.",
            again.left.len()
        )
    });
    Ok(v)
}

/// `font compose --ids-file <path> [--redraw]`: a row per line of the file,
/// the counts, and one undo step for everything composed.
pub(crate) fn compose_font(
    session: &mut Session<UfoStore>,
    path: &Path,
    redraw: bool,
    dry_run: bool,
) -> Result<Value> {
    let lines = read_structure_file(path)?;
    let shown = path.display().to_string();
    compose_lines(session, &shown, &lines, redraw, dry_run)
}

/// `font compose --han [chars|n|all] [--redraw]` composes one of three sets:
/// - the characters named;
/// - the first `n` that the font lacks in the list that it is checked against;
/// - with no value, or `all`, every character that the shipped structures
///   decompose.
///
/// Each character comes after those of its parts that are composed too.
pub(crate) fn compose_shipped(
    session: &mut Session<UfoStore>,
    spec: &str,
    redraw: bool,
    dry_run: bool,
) -> Result<Value> {
    let spec = spec.trim();
    let chars: Vec<char> = if spec == "all" {
        loveletter_font::han_ids::all_chars()
    } else {
        match spec.parse::<usize>() {
            Ok(n) => loveletter_font::han_frequency::first_missing_han(session.font(), n),
            Err(_) => spec
                .chars()
                .filter(|c| loveletter_font::score::script_of_char(*c) == Some("han"))
                .collect(),
        }
    };
    if chars.is_empty() {
        let message = if spec.parse::<usize>().is_ok() {
            "the font lacks no ideograph of the list it is judged on".to_owned()
        } else {
            format!("`{spec}` holds no Han character")
        };
        return Err(Error::new(ErrorCode::Validation, message)
            .with_detail("han", spec)
            .with_hint(
                "Give the characters to compose (`--han 海品林`), how many of the characters \
                 the font lacks to compose, in the order of its list (`--han 100`), or `--han` \
                 alone (or `--han all`) for every character the shipped structures decompose; \
                 `font coverage` lists them.",
            ));
    }
    let lines = loveletter_font::han_ids::lines_for(session.font(), &chars);
    let mut v = compose_lines(session, "built-in structures", &lines, redraw, dry_run)?;
    v["source"] = json!(loveletter_font::han_ids::SOURCE);
    v["asked"] = json!(chars.len());
    Ok(v)
}

/// `font compose --han --missing [--block <range>] [--placeholders]`: every
/// character of the block that the font lacks, parts first, in one undo step.
/// The reply lists the parts drawn from an alternative, the parts left to
/// draw, the characters that the structures leave whole, and those that the
/// built-in table has no structure for.
pub(crate) fn compose_missing(
    session: &mut Session<UfoStore>,
    spec: &str,
    block: Option<&str>,
    placeholders: bool,
    redraw: bool,
    dry_run: bool,
) -> Result<Value> {
    use loveletter_font::han_missing::{Block, compose_missing as compose_missing_op};
    if spec.trim() != "all" {
        return Err(Error::new(
            ErrorCode::Usage,
            "--missing composes a block, not the characters given",
        )
        .with_detail("han", spec)
        .with_hint(
            "Either `font compose --han --missing [--block U+4E00..U+9FFF]` for every character \
             of a block the font lacks, or `font compose --han <characters>` for those.",
        ));
    }
    let block = match block {
        Some(text) => Block::parse(text)?,
        None => Block::UNIFIED,
    };
    let started = std::time::Instant::now();
    let missing = compose_missing_op(session.font(), block, placeholders, redraw)?;
    let rows = &missing.composition.characters;
    let left: Vec<&loveletter_font::han_compose::Composed> = rows
        .iter()
        .filter(|c| !matches!(c.status, ComposeStatus::Composed | ComposeStatus::Unchanged))
        .collect();
    let undecomposable: String = missing.undecomposable.iter().collect();
    let no_structure: String = missing.no_structure.iter().collect();
    let mut v = json!({
        "block": block.shown(),
        "source": loveletter_font::han_ids::SOURCE,
        "alternatives_source": loveletter_font::han_variants::SOURCE,
        "asked": missing.asked,
        "lines": rows.len(),
        "composed": missing.composition.count(ComposeStatus::Composed),
        "unchanged": missing.composition.count(ComposeStatus::Unchanged),
        "missing_parts": missing.composition.count(ComposeStatus::MissingParts),
        "drawn_by_hand": missing.composition.count(ComposeStatus::DrawnByHand),
        "added": rows.iter().filter(|c| c.added).count(),
        "undecomposable": {
            "count": missing.undecomposable.len(),
            "chars": undecomposable,
            "why": "the structures (hfhchan/ids) leave each whole: it is drawn, not composed",
        },
        "no_structure": {
            "count": missing.no_structure.len(),
            "chars": no_structure,
            "why": "the built-in table has no structure for each: it is drawn, or composed from a structure of your own",
        },
        "stand_ins": to_value(&missing.stand_ins)?,
        "to_draw": to_value(&missing.to_draw)?,
        "placeholders_added": placeholders && !missing.to_draw.is_empty(),
        "left": to_value(&left.iter().take(ROWS_SHOWN).collect::<Vec<_>>())?,
    });
    if let Some(op) = missing.op {
        take_batch_reply(&mut v, execute(session, op, dry_run)?);
    }
    v["seconds"] = json!((started.elapsed().as_secs_f64() * 100.0).round() / 100.0);
    let mut steps = Vec::new();
    if !missing.to_draw.is_empty() {
        let first: Vec<String> = missing
            .to_draw
            .iter()
            .take(10)
            .map(|p| format!("{} ({}, {} wait on it)", p.ch, p.code_point, p.serves))
            .collect();
        if placeholders {
            steps.push(format!(
                "draw the {} parts added as placeholder crosses, the most used first: {}; each \
                 character built on one follows it",
                missing.to_draw.len(),
                first.join(", ")
            ));
        } else {
            steps.push(format!(
                "{} parts the font lacks look like nothing it draws, and {} characters wait on \
                 them; draw them, the most used first ({}), or pass --placeholders to add each \
                 as a placeholder cross so those compose now",
                missing.to_draw.len(),
                missing.composition.count(ComposeStatus::MissingParts),
                first.join(", ")
            ));
        }
    }
    if !missing.undecomposable.is_empty() {
        steps.push(format!(
            "{} characters are whole in the structures (`undecomposable`): draw each, or \
             compose it from a structure of your own with `glyph compose <name> --ids <sequence>`",
            missing.undecomposable.len()
        ));
    }
    if !missing.no_structure.is_empty() {
        steps.push(format!(
            "the built-in table has no structure for {} characters (`no_structure`): draw \
             each, or compose it from a structure of your own with `glyph compose <name> --ids \
             <sequence>`",
            missing.no_structure.len()
        ));
    }
    let by_hand = missing.composition.count(ComposeStatus::DrawnByHand);
    if by_hand > 0 && !redraw {
        steps.push(format!(
            "{by_hand} drawn by hand were left alone; pass --redraw to compose those too"
        ));
    }
    if !steps.is_empty() {
        let mut s = steps.join("; ");
        if let Some(first) = s.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        s.push('.');
        v["hint"] = Value::String(s);
    }
    Ok(v)
}

/// Compose `lines` as `font compose` does, whatever they were read from.
fn compose_lines(
    session: &mut Session<UfoStore>,
    shown: &str,
    lines: &[loveletter_font::han_compose::StructureLine],
    redraw: bool,
    dry_run: bool,
) -> Result<Value> {
    let composition = compose_font_op(session.font(), shown, lines, redraw)?;
    let mut v = json!({
        "file": shown,
        "lines": lines.len(),
        "composed": composition.count(ComposeStatus::Composed),
        "unchanged": composition.count(ComposeStatus::Unchanged),
        "missing_parts": composition.count(ComposeStatus::MissingParts),
        "drawn_by_hand": composition.count(ComposeStatus::DrawnByHand),
        "atomic": composition.count(ComposeStatus::Atomic),
        "no_structure": composition.count(ComposeStatus::NoStructure),
        "part_of_itself": composition.count(ComposeStatus::PartOfItself),
        "added": composition.characters.iter().filter(|c| c.added).count(),
        "characters": to_value(&composition.characters)?,
    });
    let hint = next_step(session.font(), &composition.characters, redraw);
    if let Some(op) = composition.op {
        let reply = execute(session, op, dry_run)?;
        v["reply"] = reply;
    }
    if let Some(hint) = hint {
        v["hint"] = Value::String(hint);
    }
    Ok(v)
}

/// The next steps, read from the rows: the parts to add, and the hand
/// drawings that were left alone.
fn next_step(
    font: &loveletter_font::model::Font,
    rows: &[loveletter_font::han_compose::Composed],
    redraw: bool,
) -> Option<String> {
    let mut steps = Vec::new();
    let missing: Vec<String> = rows
        .iter()
        .filter(|c| c.status == ComposeStatus::MissingParts)
        .flat_map(|c| {
            c.missing
                .iter()
                .map(|m| format!("{} ({})", m.ch, m.code_point))
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if !missing.is_empty() {
        steps.push(format!(
            "add the parts the font lacks ({}), each as `missing` says, then run `font compose` \
             again: it composes what it can now and changes nothing already composed",
            missing.join(", ")
        ));
    }
    // A missing part that looks like a part that the font draws can be drawn
    // from it. Name that part, and the command that draws from it.
    let look_alikes: Vec<String> = rows
        .iter()
        .filter(|c| c.status == ComposeStatus::MissingParts)
        .flat_map(|c| c.missing.iter().map(|m| m.ch))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter_map(|part| {
            loveletter_font::han_variants::alternatives(part)
                .into_iter()
                .find(|(c, _)| {
                    loveletter_font::han_structure::glyph_for_char(font, *c).is_some_and(|g| {
                        !g.strokes.is_empty() || !g.components.is_empty() || !g.shapes.is_empty()
                    })
                })
                .map(|(c, kind)| format!("{part} from {c} ({})", kind.words()))
        })
        .collect();
    if !look_alikes.is_empty() {
        steps.push(format!(
            "`font compose --han --missing` draws {} instead",
            look_alikes.join(", ")
        ));
    }
    // A character that the built-in table has no structure for needs a
    // structure of the person's own, or a drawing.
    let without: Vec<String> = rows
        .iter()
        .filter(|c| c.status == ComposeStatus::NoStructure)
        .filter_map(|c| Some(format!("{} ({})", c.ch?, c.code_point.as_deref()?)))
        .collect();
    if !without.is_empty() {
        let shown: Vec<&str> = without.iter().take(10).map(String::as_str).collect();
        let more = if without.len() > shown.len() {
            format!(" and {} more", without.len() - shown.len())
        } else {
            String::new()
        };
        steps.push(format!(
            "the built-in table has no structure for {}{more} (`no_structure`): compose each \
             from a structure of your own (`glyph compose <name> --ids <sequence>`, or a file \
             for `font compose --ids-file`), or draw it",
            shown.join(", ")
        ));
    }
    let by_hand = rows
        .iter()
        .filter(|c| c.status == ComposeStatus::DrawnByHand)
        .count();
    if by_hand > 0 && !redraw {
        steps.push(format!(
            "{by_hand} drawn by hand were left alone; pass --redraw to compose those too (undo \
             brings each drawing back)"
        ));
    }
    (!steps.is_empty()).then(|| {
        let mut s = steps.join("; ");
        if let Some(first) = s.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        s.push('.');
        s
    })
}

/// `glyph position-form <name> --of <glyph> --position <slot> | --clear`.
pub(crate) fn position_form(
    session: &mut Session<UfoStore>,
    name: &str,
    of: Option<&str>,
    position: Option<&str>,
    clear: bool,
    dry_run: bool,
) -> Result<Value> {
    let form = match (of, position, clear) {
        (None, None, true) => None,
        (Some(of), Some(position), false) => Some(PositionForm {
            of: of.to_owned(),
            position: Position::parse(position)?,
        }),
        (_, _, true) => {
            return Err(Error::new(
                ErrorCode::Usage,
                "--clear takes no --of or --position",
            )
            .with_hint(format!(
                "Either `glyph position-form {name} --clear`, or `--of <glyph> --position <slot>`."
            )));
        }
        _ => {
            return Err(Error::new(
                ErrorCode::Usage,
                "say which glyph this one is a form of, and where it stands",
            )
            .with_hint(format!(
                "`glyph position-form {name} --of uni6C34 --position left` (left, right, top, \
                 bottom, middle, outer, inner), or `--clear`."
            )));
        }
    };
    let clearing = form.is_none();
    let mut reply = execute(
        session,
        Op::SetPositionForm {
            glyph: name.to_owned(),
            form,
        },
        dry_run,
    )?;
    // Composition also takes a glyph as a form by its name alone
    // (`<base>.right`). A clear cannot change that, so say so rather than
    // report a change that nothing shows.
    if clearing && let Some(slot) = form_by_name(session.font(), name) {
        reply["note"] = json!(format!(
            "`{name}` is still the {slot} form of `{}` by its name, so characters keep taking \
             it; rename or delete the glyph to stop that.",
            name.split_once('.').map_or(name, |(base, _)| base)
        ));
    }
    Ok(reply)
}

/// The slot whose form the glyph is by its name alone (`uni4E8D.right` for
/// the right of 亍), when the font draws the base.
fn form_by_name(font: &loveletter_font::Font, name: &str) -> Option<&'static str> {
    let (base, _) = name.split_once('.')?;
    if !font.glyphs.contains_key(base) {
        return None;
    }
    ["left", "right", "top", "bottom", "middle", "outer", "inner"]
        .into_iter()
        .find(|slot| {
            Position::parse(slot).is_ok_and(|p| {
                loveletter_font::han_structure::form_names(base, p)
                    .iter()
                    .any(|n| n == name)
            })
        })
}

/// The number of rows of uncomposed syllables that a reply lists. The counts
/// and `missing` report the rest.
const ROWS_SHOWN: usize = 50;

/// `font compose --hangul [common|all] [--redraw]` composes in one undo step.
/// Its reply holds:
/// - the counts, and how many syllables each layout took;
/// - the forms taken, and the jamo that the font lacks;
/// - a few rows (한 among them when it is in the set).
pub(crate) fn compose_hangul(
    session: &mut Session<UfoStore>,
    set: &str,
    redraw: bool,
    dry_run: bool,
) -> Result<Value> {
    use loveletter_font::hangul::{SyllableSet, compose_hangul as compose_hangul_op};
    let set = SyllableSet::parse(set)?;
    let started = std::time::Instant::now();
    let composition = compose_hangul_op(session.font(), set, redraw)?;
    let left: Vec<&loveletter_font::hangul::Syllable> = composition
        .syllables
        .iter()
        .filter(|s| !matches!(s.status, ComposeStatus::Composed | ComposeStatus::Unchanged))
        .collect();
    let missing = composition.missing();
    let mut v = json!({
        "set": to_value(&composition.set)?,
        "syllables": composition.syllables.len(),
        "composed": composition.count(ComposeStatus::Composed),
        "unchanged": composition.count(ComposeStatus::Unchanged),
        "missing_parts": composition.count(ComposeStatus::MissingParts),
        "drawn_by_hand": composition.count(ComposeStatus::DrawnByHand),
        "added": composition.syllables.iter().filter(|s| s.added && s.status == ComposeStatus::Composed).count(),
        "layouts": to_value(&composition.layouts())?,
        "forms": to_value(&composition.forms())?,
        "missing": to_value(&missing)?,
        "left": to_value(&left.iter().take(ROWS_SHOWN).collect::<Vec<_>>())?,
        "example": to_value(&composition.syllables.iter().find(|s| s.ch == Some('한')))?,
    });
    let mut steps = Vec::new();
    if !missing.is_empty() {
        steps.push(format!(
            "add the jamo the font lacks ({}), each as `missing` says, then run `font compose \
             --hangul` again: it composes what it can now and changes nothing already composed",
            missing
                .iter()
                .map(|m| format!("{} ({})", m.ch, m.code_point))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let by_hand = composition.count(ComposeStatus::DrawnByHand);
    if by_hand > 0 && !redraw {
        steps.push(format!(
            "{by_hand} drawn by hand were left alone; pass --redraw to compose those too (undo \
             brings each drawing back)"
        ));
    }
    if let Some(op) = composition.op {
        take_batch_reply(&mut v, execute(session, op, dry_run)?);
    }
    v["seconds"] = json!((started.elapsed().as_secs_f64() * 100.0).round() / 100.0);
    if !steps.is_empty() {
        let mut s = steps.join("; ");
        if let Some(first) = s.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        s.push('.');
        v["hint"] = Value::String(s);
    }
    Ok(v)
}

/// Fold the batch's reply into the command's reply. The batch adds thousands
/// of glyphs, so its list of them becomes a count. Everything else in it is
/// kept (`dry_run`, the styles that it reached, what it kerned again). A dry
/// run therefore still reads as a dry run, and a family run names its styles.
pub(crate) fn take_batch_reply(v: &mut Value, reply: Value) {
    let Value::Object(fields) = reply else {
        return;
    };
    for (key, value) in fields {
        match key.as_str() {
            "glyphs" => v["changed"] = json!(value.as_array().map_or(0, Vec::len)),
            "reply" => {}
            _ => {
                if v.get(&key).is_none() {
                    v[key] = value;
                }
            }
        }
    }
}
