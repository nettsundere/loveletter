//! The sheets of the menu items that take one or two values: each is the
//! small form of `form.rs` with its own fields, and its Apply makes the
//! change that the command of the same name makes. The identifiers and
//! the captions are the ones that the other two apps give the same sheet.

use std::rc::Rc;

use loveletter_font::Op;
use loveletter_font::glyph_transform::TransformOrigin;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::form::{FieldKind, Form, FormField};
use crate::shell::Shell;

/// The window and the glyph that its field names, for a sheet about one
/// glyph. Without a font or a name, the status line says what to do.
pub(crate) fn glyph_in_view() -> Option<(Rc<Shell>, String)> {
    let shell = Shell::current()?;
    if !shell.has_font() {
        return None;
    }
    let name = shell.field_glyph_name()?;
    Some((shell, name))
}

/// A form with Apply and Cancel, as every sheet here has them.
fn form(
    sheet_id: &'static str,
    title: &str,
    fields: Vec<FormField>,
    error_id: &'static str,
    apply_id: &'static str,
    cancel_id: &'static str,
) -> Form {
    Form {
        sheet_id,
        title: title.to_owned(),
        fields,
        error_id,
        apply_id,
        apply_caption: tr!("Apply").to_owned(),
        cancel_id,
        cancel_caption: tr!("Cancel").to_owned(),
    }
}

/// A text field that starts with `start`.
fn field(caption: &str, id: &'static str, start: String) -> FormField {
    FormField {
        caption: caption.to_owned(),
        id,
        kind: FieldKind::Text { start },
        placeholder: None,
    }
}

/// A check box.
fn check(caption: &str, id: &'static str, on: bool) -> FormField {
    FormField {
        caption: caption.to_owned(),
        id,
        kind: FieldKind::Check { on },
        placeholder: None,
    }
}

/// A list of `items` that opens, with item `chosen` shown.
fn choice(caption: &str, id: &'static str, items: Vec<String>, chosen: usize) -> FormField {
    FormField {
        caption: caption.to_owned(),
        id,
        kind: FieldKind::Choice { items, chosen },
        placeholder: None,
    }
}

/// Show `form`, and write in the log when Windows refuses to.
fn show(
    shell: &Rc<Shell>,
    form: &Form,
    apply: impl Fn(&Shell, &[String]) -> std::result::Result<(), String> + 'static,
) {
    if let Err(e) = crate::form::show(shell, form, apply) {
        crate::log::line(&format!(
            "the sheet {} could not be shown: {e}",
            form.sheet_id
        ));
    }
}

/// A number, or nothing for an empty field. A text that is no number is
/// nothing too.
fn optional_number(text: &str) -> Option<f64> {
    text.trim().parse().ok()
}

/// Glyph › Advance…: the advance of the glyph that the field names, as
/// `glyph set-advance` sets it.
pub fn advance() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let current = shell.of_glyph(&name, |g| g.advance).unwrap_or(500.0);
    let form = form(
        ids::ADVANCE_SHEET,
        tr!("Advance"),
        vec![field(
            tr!("Width"),
            ids::ADVANCE_WIDTH,
            ids::trim_number(current),
        )],
        ids::ADVANCE_ERROR,
        ids::ADVANCE_APPLY,
        ids::ADVANCE_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let Ok(advance) = values[0].trim().parse::<f64>() else {
            return Err(tr!("Write the advance as a number, like 600.").to_owned());
        };
        let watch = shell.watch_relatives(&name);
        shell.op_execute(
            Op::SetAdvance {
                glyph: name.clone(),
                advance,
            },
            tr!("Could not set the advance"),
        )?;
        shell.add_relatives_left_behind(watch.as_ref());
        Ok(())
    });
}

/// Glyph › Sidebearings…: the white at the left and the right of the
/// glyph's ink, as `glyph set-sidebearings` sets it. An empty field leaves
/// that side as it is.
pub fn sidebearings() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let form = form(
        ids::SIDEBEARINGS_SHEET,
        tr!("Sidebearings"),
        vec![
            field(tr!("Left"), ids::SIDEBEARINGS_LEFT, String::new()),
            field(tr!("Right"), ids::SIDEBEARINGS_RIGHT, String::new()),
        ],
        ids::SIDEBEARINGS_ERROR,
        ids::SIDEBEARINGS_APPLY,
        ids::SIDEBEARINGS_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let (left, right) = (optional_number(&values[0]), optional_number(&values[1]));
        if left.is_none() && right.is_none() {
            return Err(tr!("Write the left side, the right side, or both.").to_owned());
        }
        let watch = shell.watch_relatives(&name);
        shell.op_execute(
            Op::SetSidebearings {
                glyph: name.clone(),
                left,
                right,
            },
            tr!("Could not set the sidebearings"),
        )?;
        shell.add_relatives_left_behind(watch.as_ref());
        Ok(())
    });
}

/// Glyph › Unicode…: the code points of the glyph that the field names, as
/// `glyph set-unicodes` sets them.
pub fn unicodes() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let current = shell
        .of_glyph(&name, |g| {
            g.unicodes
                .iter()
                .map(|c| format!("U+{:04X}", *c as u32))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let form = form(
        ids::UNICODES_SHEET,
        tr!("Unicode"),
        vec![field(tr!("Code"), ids::UNICODES_FIELD, current)],
        ids::UNICODES_ERROR,
        ids::UNICODES_APPLY,
        ids::UNICODES_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let unicodes = loveletter_font::parse_code_points(&values[0])
            .map_err(|e| crate::shell::plain_error(tr!("Could not set the code points"), &e))?;
        shell.op_execute(
            Op::SetUnicodes {
                glyph: name.clone(),
                unicodes,
            },
            tr!("Could not set the code points"),
        )
    });
}

/// Glyph › Anchors…: the anchors of the glyph that the field names, as JSON,
/// as `glyph set-anchors` takes them. An empty field clears them.
pub fn anchors() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let current = shell
        .of_glyph(&name, |g| {
            serde_json::to_string(&loveletter_font::mark_seating::anchors_to_edit(g)).ok()
        })
        .flatten()
        .unwrap_or_else(|| "[]".to_owned());
    let form = form(
        ids::ANCHORS_SHEET,
        tr!("Anchors"),
        vec![field(tr!("Anchors"), ids::ANCHORS_FIELD, current)],
        ids::ANCHORS_ERROR,
        ids::ANCHORS_APPLY,
        ids::ANCHORS_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let anchors: Vec<loveletter_font::Anchor> = match values[0].trim() {
            "" => Vec::new(),
            text => serde_json::from_str(text)
                .map_err(|e| loveletter_ui_text::trf!("Anchors is not valid JSON: {}", e))?,
        };
        shell.op_execute(
            Op::SetAnchors {
                glyph: name.clone(),
                anchors,
            },
            tr!("Could not set the anchors"),
        )
    });
}

/// One code point as a person writes it: `U+0041`, `0x41`, or the
/// character itself. Nothing for an empty field.
fn code_point(text: &str) -> Option<char> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    match text.strip_prefix("U+").or_else(|| text.strip_prefix("0x")) {
        Some(digits) => u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32),
        None => text.chars().next(),
    }
}

/// Glyph › New Glyph…: a glyph with a name, a code point and an advance, as
/// `glyph new` makes it; with parts named, a ligature of them.
pub fn new_glyph() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let mut form = form(
        ids::NEW_GLYPH_SHEET,
        tr!("New Glyph"),
        vec![
            field(tr!("Name"), ids::NEW_GLYPH_NAME, String::new()),
            field(tr!("Code"), ids::NEW_GLYPH_UNICODE, String::new()),
            field(tr!("Advance"), ids::NEW_GLYPH_ADVANCE, "500".to_owned()),
            field(
                tr!("Ligature of"),
                ids::NEW_GLYPH_LIGATURE_OF,
                String::new(),
            ),
        ],
        ids::NEW_GLYPH_ERROR,
        ids::NEW_GLYPH_CREATE,
        ids::NEW_GLYPH_CANCEL,
    );
    form.apply_caption = tr!("Create").to_owned();
    show(&shell, &form, move |shell, values| {
        let name = values[0].trim();
        if name.is_empty() {
            return Err(tr!("A glyph needs a name.").to_owned());
        }
        let advance_text = values[2].trim();
        let advance = advance_text.parse::<f64>().unwrap_or(500.0);
        let unicodes: Vec<char> = code_point(&values[1]).into_iter().collect();
        let parts: Vec<String> = values[3]
            .split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        let failed = tr!("Could not add the glyph");
        let op = if parts.is_empty() {
            Op::AddGlyph {
                name: name.to_owned(),
                unicodes,
                advance,
            }
        } else {
            // As wide as its parts, unless the advance was changed.
            let width = (advance_text != "500").then_some(advance);
            shell
                .of_font(|font| {
                    loveletter_font::ops::new_ligature_op(
                        font,
                        name,
                        &parts,
                        loveletter_font::model::LigatureKind::Liga,
                        unicodes,
                        width,
                    )
                })
                .ok_or_else(|| tr!("Open or create a font first.").to_owned())?
                .map_err(|e| crate::shell::plain_error(failed, &e))?
        };
        shell.op_execute(op, failed)
    });
}

/// A scale as typed: nothing when the field is empty, an error when it is
/// not a number.
fn scale(text: &str) -> std::result::Result<Option<f64>, ()> {
    match text.trim() {
        "" => Ok(None),
        text => text.parse::<f64>().map(Some).map_err(|_| ()),
    }
}

/// Glyph › Transform…: scale the glyph that the field names across and up,
/// as `glyph transform` does. Once the change is in, the last-change line
/// says how the advance and the width of the ink moved.
pub fn transform() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let form = form(
        ids::TRANSFORM_SHEET,
        tr!("Transform"),
        vec![
            field(tr!("Scale across:"), ids::TRANSFORM_SCALE_X, String::new()),
            field(tr!("Scale up:"), ids::TRANSFORM_SCALE_Y, String::new()),
            choice(
                tr!("Scale about:"),
                ids::TRANSFORM_ABOUT,
                vec![
                    ids::transform_about_left().to_owned(),
                    ids::transform_about_centre().to_owned(),
                ],
                0,
            ),
        ],
        ids::TRANSFORM_ERROR,
        ids::TRANSFORM_APPLY,
        ids::TRANSFORM_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let (Ok(x), Ok(y)) = (scale(&values[0]), scale(&values[1])) else {
            return Err(tr!("Write each scale as a number, such as 0.9.").to_owned());
        };
        if x.is_none() && y.is_none() {
            return Err(tr!("Write a scale across, a scale up, or both.").to_owned());
        }
        let about = if values[2] == "1" {
            TransformOrigin::Centre
        } else {
            TransformOrigin::Left
        };
        let before = shell.of_glyph(&name, Clone::clone);
        shell.op_execute(
            Op::TransformGlyph {
                glyph: name.clone(),
                scale_x: x.unwrap_or(1.0),
                scale_y: y.unwrap_or(1.0),
                about,
            },
            tr!("Could not scale the glyph"),
        )?;
        let moved = before.and_then(|before| {
            shell
                .of_glyph(&name, |after| {
                    loveletter_font::glyph_transform::Transformed::between(&before, after)
                        .ok()
                        .flatten()
                })
                .flatten()
        });
        shell
            .set_last_change(&moved.map_or_else(String::new, |m| ids::transformed_line(&name, &m)));
        Ok(())
    });
}

/// What a field holds as `T`, or nothing for an empty field or a text
/// that is no `T`.
fn optional<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.trim().parse().ok()
}

/// Font › Metrics…: the font's lines, as `font set-metrics` sets them. An
/// empty field keeps that line. With the box ticked, the glyphs move to
/// the new lines, as `font set-metrics --remap` moves them.
pub fn metrics() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let form = form(
        ids::METRICS_SHEET,
        tr!("Metrics"),
        vec![
            field(tr!("Upm"), ids::METRICS_UPM, String::new()),
            field(tr!("Ascender"), ids::METRICS_ASCENDER, String::new()),
            field(tr!("Descender"), ids::METRICS_DESCENDER, String::new()),
            field("x-height", ids::METRICS_X_HEIGHT, String::new()),
            field(tr!("Cap height"), ids::METRICS_CAP_HEIGHT, String::new()),
            field(
                tr!("Italic angle"),
                ids::METRICS_ITALIC_ANGLE,
                String::new(),
            ),
            check(
                tr!("Move glyphs to the new lines"),
                ids::METRICS_REMAP,
                false,
            ),
        ],
        ids::METRICS_ERROR,
        ids::METRICS_APPLY,
        ids::METRICS_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let failed = tr!("Could not set the metrics");
        let Some(now) = shell.of_font(|font| font.metrics.clone()) else {
            return Err(tr!("Open or create a font first.").to_owned());
        };
        let metrics = loveletter_font::Metrics {
            upm: optional(&values[0]).unwrap_or(now.upm),
            ascender: optional(&values[1]).unwrap_or(now.ascender),
            descender: optional(&values[2]).unwrap_or(now.descender),
            x_height: optional(&values[3]).unwrap_or(now.x_height),
            cap_height: optional(&values[4]).unwrap_or(now.cap_height),
            italic_angle: optional(&values[5]).unwrap_or(now.italic_angle),
        };
        let op = if values[6] == "true" {
            shell
                .of_font(|font| loveletter_font::remap::remap_op(font, &metrics))
                .ok_or_else(|| tr!("Open or create a font first.").to_owned())?
                .map_err(|e| crate::shell::plain_error(failed, &e))?
        } else {
            Op::SetMetrics { metrics }
        };
        shell.op_execute(op, failed)
    });
}

/// A line that is only read.
fn note(caption: &str, id: &'static str, text: String) -> FormField {
    FormField {
        caption: caption.to_owned(),
        id,
        kind: FieldKind::Note { text },
        placeholder: None,
    }
}

/// Glyph › Aperture…: open or close the mouth of the named letters, as
/// `glyph aperture` does, in one undo step. The sheet starts with the
/// glyph that the field names and shows its aperture as it is now. Once
/// the change is in, the last-change line says where each mouth went.
pub fn aperture() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let now = shell
        .of_font(|font| {
            loveletter_font::measure_glyph(font, font.glyph(&name).ok()?)
                .ok()?
                .aperture
        })
        .flatten();
    let mut glyphs = field(tr!("Glyphs:"), ids::APERTURE_GLYPHS, name);
    glyphs.placeholder = Some(tr!("Glyphs to change, separated by spaces").to_owned());
    let mut by = field(tr!("Change by:"), ids::APERTURE_BY, String::new());
    by.placeholder = Some(tr!("Change in x-heights: positive opens, negative closes").to_owned());
    let form = form(
        ids::APERTURE_SHEET,
        tr!("Aperture"),
        vec![
            glyphs,
            note(tr!("Now:"), ids::APERTURE_NOW, ids::aperture_now(now)),
            by,
        ],
        ids::APERTURE_ERROR,
        ids::APERTURE_APPLY,
        ids::APERTURE_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        let names: Vec<String> = values[0].split_whitespace().map(str::to_owned).collect();
        if names.is_empty() {
            return Err(tr!("Name at least one glyph.").to_owned());
        }
        let Ok(amount) = values[2].trim().parse::<f64>() else {
            return Err(tr!("Write the change as a number of x-heights, like -0.05.").to_owned());
        };
        let failed = tr!("Could not change the aperture");
        let (op, changes, skipped) = shell
            .of_font(|font| loveletter_font::aperture_op(font, &names, amount))
            .ok_or_else(|| tr!("Open or create a font first.").to_owned())?
            .map_err(|e| crate::shell::plain_error(failed, &e))?;
        shell.op_execute(op, failed)?;
        let changes: Vec<(&str, f64, f64, f64)> = changes
            .iter()
            .map(|c| (c.glyph.as_str(), c.before, c.after, c.asked))
            .collect();
        let skipped: Vec<&str> = skipped.iter().map(|s| s.glyph.as_str()).collect();
        shell.set_last_change(&ids::aperture_line(&changes, &skipped));
        Ok(())
    });
}

/// Font › Monospace…: one advance for every glyph, as `font monospace` sets
/// it; Proportional gives each glyph its own advance again.
pub fn monospace() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let mut width = field(tr!("Width"), ids::MONOSPACE_WIDTH, String::new());
    width.placeholder = Some(tr!("Every glyph shares this advance").to_owned());
    let form = form(
        ids::MONOSPACE_SHEET,
        tr!("Monospace"),
        vec![width],
        ids::MONOSPACE_ERROR,
        ids::MONOSPACE_APPLY,
        ids::MONOSPACE_CANCEL,
    );
    let proportional = crate::form::Other {
        id: ids::MONOSPACE_PROPORTIONAL,
        caption: tr!("Proportional").to_owned(),
        act: Box::new(|shell| {
            shell.op_execute(
                Op::SetMonospace { advance: None },
                tr!("Could not make the font proportional"),
            )
        }),
    };
    let shown = crate::form::show_with(
        &shell,
        &form,
        |shell, values| {
            let Ok(width) = values[0].trim().parse::<f64>() else {
                return Err(tr!("Write the shared width as a number, like 600.").to_owned());
            };
            shell.op_execute(
                Op::SetMonospace {
                    advance: Some(width),
                },
                tr!("Could not set the width"),
            )
        },
        Some(proportional),
    );
    if let Err(e) = shown {
        crate::log::line(&format!("the Monospace sheet could not be shown: {e}"));
    }
}

/// Font › Overshoot and Ink Traps…: how far round strokes pass each line,
/// and the two corrections of the style's rules, as `font set-style` sets
/// them. An empty zone is derived from the overshoot.
pub fn overshoot() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some(rules) = shell.of_font(|font| font.style.rules.clone()) else {
        return;
    };
    let mut fields = vec![field(
        tr!("Overshoot:"),
        ids::OVERSHOOT_ALL,
        ids::trim_number(rules.overshoot),
    )];
    let zones: Vec<loveletter_font::Zone> = ids::overshoot_zone_fields()
        .iter()
        .map(|(zone, _, _)| *zone)
        .collect();
    for (zone, id, caption) in ids::overshoot_zone_fields() {
        let mut zone_field = field(caption, id, ids::overshoot_zone_text(&rules, zone));
        zone_field.placeholder = Some(ids::overshoot_zone_placeholder(&rules, zone));
        fields.push(zone_field);
    }
    fields.push(note(
        "",
        "",
        tr!("Empty zones are derived from the overshoot.").to_owned(),
    ));
    fields.push(check(
        tr!("Ink traps in crotches"),
        ids::INK_TRAPS,
        rules.ink_traps,
    ));
    fields.push(check(
        tr!("Narrow strokes where they crowd"),
        ids::NARROW_WHERE_CROWDED,
        rules.narrow_where_crowded,
    ));
    let form = form(
        ids::OVERSHOOT_SHEET,
        tr!("Overshoot and Ink Traps"),
        fields,
        ids::OVERSHOOT_ERROR,
        ids::OVERSHOOT_APPLY,
        ids::OVERSHOOT_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        // The style as it is now: another surface may have changed it
        // since the sheet opened.
        let Some(mut style) = shell.of_font(|font| font.style.clone()) else {
            return Err(tr!("Open or create a font first.").to_owned());
        };
        let texts: Vec<(loveletter_font::Zone, String)> = zones
            .iter()
            .zip(&values[1..=zones.len()])
            .map(|(zone, text)| (*zone, text.clone()))
            .collect();
        let after = zones.len() + 2;
        style.rules = ids::overshoot_rules(
            &style.rules,
            &values[0],
            &texts,
            values[after] == "true",
            values[after + 1] == "true",
        )?;
        shell.op_execute(Op::SetStyle { style }, tr!("Could not set the overshoot"))
    });
}

/// Font › Names and Licence…: the family and style names and what the font
/// says of its makers and its licence, as `font set-info` sets them. With
/// the box ticked, the style's files take the new style name too, as
/// `font rename-style` renames them.
pub fn rename() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some(shown) = shell.of_font(|font| font.info.clone()) else {
        return;
    };
    let said = |text: &Option<String>| text.clone().unwrap_or_default();
    let form = form(
        ids::RENAME_SHEET,
        tr!("Names and Licence"),
        vec![
            field(tr!("Family"), ids::RENAME_FAMILY, shown.family.clone()),
            field(tr!("Style"), ids::RENAME_STYLE, shown.style_name.clone()),
            check(
                tr!("Rename the style's files too"),
                ids::RENAME_FILES,
                false,
            ),
            field(tr!("Version"), ids::RENAME_VERSION, said(&shown.version)),
            field(
                tr!("Copyright"),
                ids::RENAME_COPYRIGHT,
                said(&shown.copyright),
            ),
            field(tr!("Licence"), ids::RENAME_LICENSE, said(&shown.license)),
            field(
                tr!("Licence link"),
                ids::RENAME_LICENSE_URL,
                said(&shown.license_url),
            ),
            field(tr!("Designer"), ids::RENAME_DESIGNER, said(&shown.designer)),
            field(
                tr!("Designer's link"),
                ids::RENAME_DESIGNER_URL,
                said(&shown.designer_url),
            ),
            field(
                tr!("Manufacturer"),
                ids::RENAME_MANUFACTURER,
                said(&shown.manufacturer),
            ),
            field(
                tr!("Manufacturer's link"),
                ids::RENAME_MANUFACTURER_URL,
                said(&shown.manufacturer_url),
            ),
        ],
        ids::RENAME_ERROR,
        ids::RENAME_APPLY,
        ids::RENAME_CANCEL,
    );
    show(&shell, &form, move |shell, values| {
        if values[0].trim().is_empty() {
            return Err(tr!("A font needs a family name.").to_owned());
        }
        let typed = |i: usize| Some(values[i].clone());
        // Only what the person changed in the sheet is an edit.
        let edit = loveletter_font::InfoEdit {
            family: typed(0),
            style: typed(1),
            version: typed(3),
            copyright: typed(4),
            license: typed(5),
            license_url: typed(6),
            designer: typed(7),
            designer_url: typed(8),
            manufacturer: typed(9),
            manufacturer_url: typed(10),
        }
        .only_changed_from(&shown);
        let failed = tr!("Could not change the names and licence");
        let current = shell.of_font(|font| font.info.clone()).unwrap_or_default();
        // A version or a link that cannot be stored is refused here, with
        // the reason and the next step in the sheet.
        let info = edit
            .applied_to(&current)
            .map_err(|e| crate::shell::plain_error(failed, &e))?;
        if values[2] == "true"
            && let Some(outcome) = shell.rename_family_style(&info)
        {
            return outcome
                .map_err(|e| crate::shell::plain_error(tr!("Could not rename the font"), &e));
        }
        if info == current {
            return Ok(());
        }
        shell.op_execute(Op::SetInfo { info }, failed)
    });
}

/// Font › Add Style…: a style of its own in the family, as `font add-style`
/// adds it: a copy of the style to start from, at its place on the axes,
/// drawn at the weight that the place says unless the box is unticked. The
/// style is drawn off the main thread; the sheet says so meanwhile, and
/// Cancel calls the work off.
pub fn add_style() {
    use loveletter_font::{BackgroundTask, Polled};
    use loveletter_ui_text::trf;
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some((path, styles, current)) = shell.family_now() else {
        shell.set_status(tr!("Open or create a font to add a style to it."));
        return;
    };
    let mut name = field(tr!("Name:"), ids::ADD_STYLE_NAME, String::new());
    name.placeholder = Some("Bold".to_owned());
    let mut place = field(tr!("Place:"), ids::ADD_STYLE_LOCATION, String::new());
    place.placeholder = Some(tr!("Weight=700, Italic=1 — empty reads it off the name").to_owned());
    let chosen = styles.iter().position(|s| *s == current).unwrap_or(0);
    let mut form = form(
        ids::ADD_STYLE_SHEET,
        tr!("Add Style"),
        vec![
            name,
            place,
            choice(
                tr!("Start from:"),
                ids::ADD_STYLE_FROM,
                styles.clone(),
                chosen,
            ),
            check(tr!("Draw at its weight"), ids::ADD_STYLE_AT_WEIGHT, true),
        ],
        ids::ADD_STYLE_ERROR,
        ids::ADD_STYLE_APPLY,
        ids::ADD_STYLE_CANCEL,
    );
    form.apply_caption = tr!("Add").to_owned();
    let shown = crate::form::show_waiting(&shell, &form, move |_, values| {
        let failed = tr!("Could not add the style");
        let style = values[0].trim().to_owned();
        let located = if values[1].trim().is_empty() {
            Ok(loveletter_format::suggested_style_location(&style))
        } else {
            loveletter_format::parse_style_location(&values[1])
        }
        .map_err(|e| crate::shell::plain_error(failed, &e))?;
        let start = values[2]
            .parse::<usize>()
            .ok()
            .and_then(|i| styles.get(i).cloned());
        let weight = if values[3] == "true" {
            loveletter_format::StyleWeight::FromPlace
        } else {
            loveletter_format::StyleWeight::Keep
        };
        let says = match weight {
            loveletter_format::StyleWeight::Keep => trf!("Adding the style {}\u{2026}", style),
            _ => trf!("Drawing the style {} at its weight\u{2026}", style),
        };
        let family = path.clone();
        let task = Rc::new(BackgroundTask::start(move |cancelled| {
            loveletter_format::add_style_at_weight(
                &family,
                &style,
                &located,
                start.as_deref(),
                weight,
                crate::shell::ACTOR,
                cancelled,
            )
        }));
        let (running, family) = (task.clone(), path.clone());
        Ok(crate::form::Started {
            says,
            poll: Box::new(move |shell| {
                let outcome = match running.poll() {
                    Polled::Running => return None,
                    Polled::Done(outcome) => outcome,
                    Polled::Stopped => Ok(None),
                };
                Some(match outcome {
                    Ok(Some(added)) => {
                        shell.show_added_style(
                            &family,
                            &added.added.name,
                            added.weight.map(|w| w.to),
                        );
                        Ok(())
                    }
                    Ok(None) => Err(tr!("Adding the style was cancelled").to_owned()),
                    Err(e) => Err(crate::shell::plain_error(failed, &e)),
                })
            }),
            cancel: Box::new(move || task.cancel()),
            cancelled: tr!("Adding the style was cancelled").to_owned(),
        })
    });
    if let Err(e) = shown {
        crate::log::line(&format!("the Add Style sheet could not be shown: {e}"));
    }
}

/// Font › Remove Style…: ask, then take the shown style out of the family
/// as `font remove-style` does. It is one change in the family's history,
/// which the first style shows, so Edit › Undo puts the style back.
pub fn remove_style() {
    use loveletter_ui_text::trf;
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some((path, styles, current)) = shell.family_now() else {
        shell.set_status(tr!("Open or create a font to add a style to it."));
        return;
    };
    if styles
        .first()
        .is_none_or(|first| first.eq_ignore_ascii_case(&current))
    {
        shell.set_status(tr!(
            "The first style cannot be removed: the others are drawn from it."
        ));
        return;
    }
    let removed = current.clone();
    // Return keeps the style: removing it is never the first answer.
    let asked = crate::ask::show(
        &shell,
        ids::REMOVE_STYLE_ALERT,
        &trf!("Remove the style {} from the family?", current),
        tr!("Its files wait in the family's history folder; Edit > Undo puts the style back."),
        vec![
            crate::ask::Answer {
                id: ids::REMOVE_STYLE_CANCEL,
                caption: tr!("Cancel").to_owned(),
                act: None,
            },
            crate::ask::Answer {
                id: ids::REMOVE_STYLE_CONFIRM,
                caption: tr!("Remove").to_owned(),
                act: Some(Box::new(
                    move |shell| match loveletter_format::UfoStore::remove_style(
                        &path,
                        &removed,
                        crate::shell::ACTOR,
                    ) {
                        Ok(_) => shell.open_family_style(
                            &path,
                            None,
                            &trf!("Removed the style {}", removed),
                        ),
                        Err(e) => shell.set_status(&crate::shell::plain_error(
                            tr!("Could not remove the style"),
                            &e,
                        )),
                    },
                )),
            },
        ],
    );
    if let Err(e) = asked {
        crate::log::line(&format!(
            "the question about removing could not be shown: {e}"
        ));
    }
}

/// Glyph › Shaping…: which contextual form of a joining letter the glyph
/// is, as two check boxes for the joins that it makes. This is the
/// descriptor that `glyph set-shaping` takes; Clear is `--none`.
pub fn shaping() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let current = shell.of_glyph(&name, |g| g.shaping).flatten();
    let form = form(
        ids::SHAPING_SHEET,
        tr!("Shaping"),
        vec![
            check(
                tr!("Joins to the left"),
                ids::SHAPING_JOIN_LEFT,
                current.is_some_and(|s| s.join_left),
            ),
            check(
                tr!("Joins to the right"),
                ids::SHAPING_JOIN_RIGHT,
                current.is_some_and(|s| s.join_right),
            ),
            // What the four combinations mean, so nobody has to remember.
            note(
                "",
                "",
                tr!("Neither is the isolated form, both the medial; left alone is the initial, right alone the final.")
                    .to_owned(),
            ),
        ],
        ids::SHAPING_ERROR,
        ids::SHAPING_APPLY,
        ids::SHAPING_CANCEL,
    );
    let cleared = name.clone();
    let clear = crate::form::Other {
        id: ids::SHAPING_CLEAR,
        caption: tr!("Clear").to_owned(),
        act: Box::new(move |shell| {
            shell.op_execute(
                Op::SetShaping {
                    glyph: cleared.clone(),
                    shaping: None,
                },
                tr!("Could not set the shaping"),
            )
        }),
    };
    let shown = crate::form::show_with(
        &shell,
        &form,
        move |shell, values| {
            shell.op_execute(
                Op::SetShaping {
                    glyph: name.clone(),
                    shaping: Some(loveletter_font::Shaping {
                        join_left: values[0] == "true",
                        join_right: values[1] == "true",
                    }),
                },
                tr!("Could not set the shaping"),
            )
        },
        Some(clear),
    );
    if let Err(e) = shown {
        crate::log::line(&format!("the Shaping sheet could not be shown: {e}"));
    }
}

/// Glyph › Reordering…: which form of a reordered cluster the glyph is:
/// the consonants of a conjunct, the position of a reduced form, or the
/// reph. This is the descriptor that `glyph set-reordering` takes; Clear
/// is `--none`. The op checks that the descriptor names exactly one form.
pub fn reordering() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let current = shell.of_glyph(&name, |g| g.reordering.clone()).flatten();
    let mut conjunct = field(
        tr!("Conjunct of"),
        ids::REORDERING_CONJUNCT_OF,
        current
            .as_ref()
            .map(|r| r.conjunct_of.join(", "))
            .unwrap_or_default(),
    );
    conjunct.placeholder = Some("ka, ssa".to_owned());
    let half = current
        .as_ref()
        .and_then(|r| r.half_form)
        .and_then(|f| ids::HALF_FORMS.iter().position(|w| *w == f.word()))
        .unwrap_or(0);
    let form = form(
        ids::REORDERING_SHEET,
        tr!("Reordering"),
        vec![
            conjunct,
            choice(
                tr!("Form"),
                ids::REORDERING_HALF_FORM,
                ids::HALF_FORMS.iter().map(|w| (*w).to_owned()).collect(),
                half,
            ),
            check(
                tr!("Reph: the ra and virama that head a cluster"),
                ids::REORDERING_REPH,
                current.as_ref().is_some_and(|r| r.reph),
            ),
        ],
        ids::REORDERING_ERROR,
        ids::REORDERING_APPLY,
        ids::REORDERING_CANCEL,
    );
    let cleared = name.clone();
    let clear = crate::form::Other {
        id: ids::REORDERING_CLEAR,
        caption: tr!("Clear").to_owned(),
        act: Box::new(move |shell| {
            shell.op_execute(
                Op::SetReordering {
                    glyph: cleared.clone(),
                    reordering: None,
                },
                tr!("Could not set the reordering"),
            )
        }),
    };
    let shown = crate::form::show_with(
        &shell,
        &form,
        move |shell, values| {
            let conjunct_of = values[0]
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let half_form = values[1]
                .parse::<usize>()
                .ok()
                .and_then(|i| ids::HALF_FORMS.get(i))
                .and_then(|w| loveletter_font::HalfForm::of_word(w));
            shell.op_execute(
                Op::SetReordering {
                    glyph: name.clone(),
                    reordering: Some(loveletter_font::Reordering {
                        conjunct_of,
                        half_form,
                        reph: values[2] == "true",
                    }),
                },
                tr!("Could not set the reordering"),
            )
        },
        Some(clear),
    );
    if let Err(e) = shown {
        crate::log::line(&format!("the Reordering sheet could not be shown: {e}"));
    }
}

/// Glyph › Copy From Font…: the font to copy from (typed, or chosen with
/// the file picker), the glyph, and its name in this font. These are the
/// inputs that `glyph copy <name> --from <font> --as <name>` takes.
pub fn copy_glyph() {
    use crate::panel::{Action, Panel, Part, field};
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to copy a glyph into it."));
        return;
    }
    let mut glyph = field(tr!("Glyph"), ids::COPY_GLYPH, "");
    if let Part::Field { start, .. } = &mut glyph {
        *start = shell.field_text();
    }
    let panel = Panel {
        sheet_id: ids::COPY_SHEET,
        title: tr!("Copy From Font").to_owned(),
        parts: vec![
            Part::Path {
                caption: tr!("Font").to_owned(),
                id: ids::COPY_FROM,
                button_id: ids::COPY_CHOOSE,
                button_caption: tr!("Choose\u{2026}").to_owned(),
                kind: crate::panel::PathKind::Open,
            },
            glyph,
            field(tr!("As"), ids::COPY_AS, ""),
        ],
        error_id: ids::COPY_ERROR,
        actions: vec![Action {
            id: ids::COPY_APPLY,
            caption: tr!("Copy").to_owned(),
            help: String::new(),
        }],
        close_id: ids::COPY_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let made = crate::panel::show(
        &shell,
        panel,
        |_, _| {},
        |_, _, _| {},
        |shell, open, _| {
            let source = std::path::PathBuf::from(open.text(0).trim());
            if source.as_os_str().is_empty() {
                return open.say(tr!("Choose the font to copy from."));
            }
            let name = open.text(1).trim().to_owned();
            if name.is_empty() {
                return open.say(tr!("Name the glyph to copy."));
            }
            let as_name = open.text(2).trim().to_owned();
            let as_name = (!as_name.is_empty()).then_some(as_name);
            let label = source.display().to_string();
            let failed = tr!("Could not copy the glyph");
            let copied = shell.of_font(|font| {
                loveletter_format::open_font_to_borrow_from(&source).and_then(|from| {
                    loveletter_font::glyph_copy::copy_glyph(
                        font,
                        &from,
                        &label,
                        &name,
                        as_name.as_deref(),
                    )
                })
            });
            let copied = match copied {
                Some(Ok(copied)) => copied,
                Some(Err(e)) => return open.say(&crate::shell::plain_error(failed, &e)),
                None => return,
            };
            match shell.op_execute(copied.op.clone(), failed) {
                Ok(()) => {
                    shell.set_status(&ids::copied_with_parts_line(
                        &copied.glyph,
                        &label,
                        &copied.brought_along,
                    ));
                    open.close();
                }
                Err(words) => open.say(&words),
            }
        },
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Copy From Font sheet could not be shown: {e}"));
    }
}

/// Font › Compose Ligatures…: the letter whose ligatures to compose from
/// the font's own letters, the one input that `font add-ligatures
/// --compose` takes. The status line says what was composed and what the
/// letters could not draw.
pub fn compose_ligatures() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to compose its ligatures."));
        return;
    }
    let mut form = form(
        ids::COMPOSE_SHEET,
        tr!("Compose Ligatures"),
        vec![field(tr!("Letter"), ids::COMPOSE_LETTER, "f".to_owned())],
        ids::COMPOSE_ERROR,
        ids::COMPOSE_APPLY,
        ids::COMPOSE_CANCEL,
    );
    form.apply_caption = tr!("Compose").to_owned();
    show(&shell, &form, |shell, values| {
        let lead = values[0].trim().to_owned();
        if lead.is_empty() {
            return Err(tr!("Name the letter whose ligatures to compose.").to_owned());
        }
        let failed = tr!("Could not compose the ligatures");
        let composition = shell
            .of_font(|font| loveletter_font::compose::compose_ligatures(font, &lead))
            .ok_or_else(|| tr!("Open or create a font first.").to_owned())?
            .map_err(|e| crate::shell::plain_error(failed, &e))?;
        shell.op_execute(composition.op.clone(), failed)?;
        let skipped: Vec<String> = composition
            .skipped
            .iter()
            .map(|s| s.glyph.clone())
            .collect();
        shell.set_status(&ids::composed_line(
            composition.glyphs.len(),
            &lead,
            &skipped,
        ));
        Ok(())
    });
}

/// Glyph › Compose from Structure…: what `glyph compose <name> --ids
/// <structure> --redraw` does, in one undo step. The field starts with the
/// structure that the glyph remembers. The status line says what was
/// composed, and which parts were squeezed because a form was missing.
pub fn compose_structure() {
    use loveletter_font::han_compose::{ComposeStatus, compose_glyph, missing_parts_error};
    let Some((shell, glyph)) = glyph_in_view() else {
        return;
    };
    let remembered = shell
        .of_glyph(&glyph, |g| g.structure.clone())
        .flatten()
        .unwrap_or_default();
    let mut form = form(
        ids::STRUCTURE_SHEET,
        tr!("Compose from Structure"),
        vec![field(tr!("Structure:"), ids::STRUCTURE_FIELD, remembered)],
        ids::STRUCTURE_ERROR,
        ids::STRUCTURE_APPLY,
        ids::STRUCTURE_CANCEL,
    );
    form.apply_caption = tr!("Compose").to_owned();
    show(&shell, &form, move |shell, values| {
        let structure = values[0].trim().to_owned();
        if structure.is_empty() {
            return Err(tr!("Write the structure to compose from, e.g. ⿰氵每.").to_owned());
        }
        let failed = tr!("Could not compose from the structure");
        let c = shell
            .of_font(|font| {
                compose_glyph(font, &glyph, &structure, true).and_then(|c| {
                    if c.composed.status == ComposeStatus::MissingParts {
                        return Err(missing_parts_error(&c.composed));
                    }
                    Ok(c)
                })
            })
            .ok_or_else(|| tr!("Open or create a font first.").to_owned())?
            .map_err(|e| crate::shell::plain_error(failed, &e))?;
        if let Some(op) = c.op.clone() {
            shell.op_execute(op, failed)?;
        }
        let composed = c.composed;
        if composed.status == ComposeStatus::Unchanged {
            shell.set_status(&ids::unchanged_structure_line(&glyph, &composed.structure));
        } else {
            let squeezed: Vec<String> = composed
                .parts
                .iter()
                .filter(|p| p.note.is_some())
                .map(|p| p.ch.to_string())
                .collect();
            shell.set_status(&ids::composed_structure_line(
                &glyph,
                &composed.structure,
                &squeezed,
            ));
        }
        Ok(())
    });
}

/// File › Sample Page Phrases…: the font's own phrases for the sample
/// page, one to a line, as `print phrases --set` keeps them. An empty list
/// prints the built-in phrase of each script that the font draws, which
/// the sheet shows.
pub fn sample_phrases() {
    use crate::bindings::*;
    use crate::identify::{identify, identify_named};
    use windows_core::*;
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some((own, built_in)) = shell.of_font(|font| {
        let built_in: Vec<String> = loveletter_font::sample_page::built_in_phrases(font, false)
            .0
            .into_iter()
            .map(|p| p.text)
            .collect();
        (font.sample_phrases.clone(), built_in)
    }) else {
        shell.set_status(tr!("Open or create a font to give it phrases."));
        return;
    };
    let made = (|| -> Result<()> {
        let panel: StackPanel = crate::markup::load(&format!(
            r#"<StackPanel {namespaces} Spacing="12" MinWidth="440">
  <TextBlock x:Name="About" TextWrapping="Wrap"/>
  <TextBox x:Name="Text" AcceptsReturn="True" TextWrapping="Wrap" Height="160"/>
  <TextBlock x:Name="BuiltIn" TextWrapping="Wrap" Opacity="0.7"/>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Save"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        let title = tr!("Sample Page Phrases");
        let dialog = crate::markup::dialog()?;
        identify(&dialog, ids::SAMPLE_PHRASES_SHEET)?;
        AutomationProperties::SetName(&dialog, title)?;
        dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
        dialog.cast::<IContentControl>()?.SetContent(&panel)?;
        crate::markup::find::<_, TextBlock>(&panel, "About")?.SetText(tr!(
            "One phrase per line. Leave the list empty to print the built-in phrase of each script that the font draws."
        ))?;
        let text: TextBox = crate::markup::find(&panel, "Text")?;
        identify_named(&text, ids::SAMPLE_PHRASES_TEXT, tr!("Phrases"))?;
        text.SetText(&own.join("\n"))?;
        let shown: TextBlock = crate::markup::find(&panel, "BuiltIn")?;
        identify(&shown, ids::SAMPLE_PHRASES_BUILT_IN)?;
        shown.SetText(&ids::sample_phrases_built_in(&built_in))?;
        let error: TextBlock = crate::markup::find(&panel, "Error")?;
        identify(&error, ids::SAMPLE_PHRASES_ERROR)?;
        let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
            let button: Button = crate::markup::find(&panel, name)?;
            identify_named(&button, id, caption)?;
            button
                .cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(caption)?)?;
            Ok(button)
        };
        let save = button("Save", ids::SAMPLE_PHRASES_SAVE, tr!("Save"))?;
        let cancel = button("Cancel", ids::SAMPLE_PHRASES_CANCEL, tr!("Cancel"))?;
        let (closing, typed) = (dialog.clone(), text.clone());
        save.cast::<IButtonBase>()?
            .Click(move |_, _| {
                let Some(shell) = Shell::current() else {
                    return;
                };
                // A text box writes a line break as a carriage return.
                let words = typed.Text().map(|t| t.to_string()).unwrap_or_default();
                let words = words.replace("\r\n", "\n").replace('\r', "\n");
                let phrases: Vec<&str> = words.lines().collect();
                let failed = tr!("Could not keep the phrases");
                match shell
                    .of_font(|font| loveletter_font::sample_page::set_phrases_op(font, &phrases))
                {
                    Some(Ok(Some(op))) => match shell.op_execute(op, failed) {
                        Ok(()) => {
                            let _ = closing.Hide();
                        }
                        Err(words) => {
                            let _ = error.SetText(&words);
                        }
                    },
                    Some(Ok(None)) | None => {
                        let _ = closing.Hide();
                    }
                    Some(Err(e)) => {
                        let _ = error.SetText(&crate::shell::plain_error(failed, &e));
                    }
                }
            })?
            .forget();
        let closing = dialog.clone();
        cancel
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                let _ = closing.Hide();
            })?
            .forget();
        // The focus stays in the sheet when a closing menu takes it back.
        crate::form::focus_first(&dialog, &text.cast::<UIElement>()?)?;
        dialog
            .cast::<IUIElement>()?
            .SetXamlRoot(&shell.xaml_root()?)?;
        let _shown = dialog.ShowAsync()?;
        Ok(())
    })();
    if let Err(e) = made {
        crate::log::line(&format!(
            "the Sample Page Phrases sheet could not be shown: {e}"
        ));
    }
}
