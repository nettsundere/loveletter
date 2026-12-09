//! The menu items that act at once, with no sheet: each makes the change
//! that the command of the same name makes, as one undo step, and says on
//! the status line what went wrong when the font refuses it.

use loveletter_font::Op;
use loveletter_ui_text::tr;

use crate::sheets::glyph_in_view;
use crate::shell::Shell;

/// Glyph › Derive Glyph: accept the placeholder that the field names, as
/// `glyph derive` does.
pub fn derive_glyph() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    if let Err(words) = shell.op_execute(
        Op::DeriveGlyph { glyph: name },
        tr!("Could not derive the glyph"),
    ) {
        shell.set_status(&words);
    }
}

/// Delete `name` as `glyph delete` does with `on_dependents`.
fn delete(shell: &Shell, name: &str, on_dependents: loveletter_font::dependents::OnDependents) {
    let failed = tr!("Could not delete the glyph");
    let Some(deletion) =
        shell.of_font(|font| loveletter_font::dependents::delete_op(font, name, on_dependents))
    else {
        return;
    };
    let done = deletion
        .map_err(|e| crate::shell::plain_error(failed, &e))
        .and_then(|deletion| shell.op_execute(deletion.op, failed));
    if let Err(words) = done {
        shell.set_status(&words);
    }
}

/// Glyph › Delete Glyph: delete the glyph that the field names, as `glyph
/// delete` does. When other glyphs are built on it, the app asks first:
/// keep them, each drawn as it stands, or delete them too.
pub fn delete_glyph() {
    use loveletter_font::dependents::{OnDependents, built_on};
    use loveletter_ui_text::trf;
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let Some(dependents) = shell.of_font(|font| built_on(font, &name)) else {
        return;
    };
    if dependents.is_empty() {
        delete(&shell, &name, OnDependents::Refuse);
        return;
    }
    let answer = |id: &'static str, caption: &str, how: Option<OnDependents>| {
        let name = name.clone();
        crate::ask::Answer {
            id,
            caption: caption.to_owned(),
            act: how
                .map(|how| -> crate::ask::Act { Box::new(move |shell| delete(shell, &name, how)) }),
        }
    };
    // Return keeps them: deleting them too is never the first answer.
    let asked = crate::ask::show(
        &shell,
        loveletter_ui_ids::DELETE_GLYPH_ALERT,
        &trf!("Other glyphs are built on {}", name),
        &trf!(
            "{}. Keep them, each drawn as it stands, or delete them too? Either way {} goes, in one change that Undo takes back.",
            loveletter_ui_text::built_on(&dependents),
            name
        ),
        vec![
            answer(
                loveletter_ui_ids::DELETE_GLYPH_DETACH,
                tr!("Keep Them as Drawn"),
                Some(OnDependents::Detach),
            ),
            answer(
                loveletter_ui_ids::DELETE_GLYPH_WITH_DEPENDENTS,
                tr!("Delete Them Too"),
                Some(OnDependents::Delete),
            ),
            answer(loveletter_ui_ids::DELETE_GLYPH_CANCEL, tr!("Cancel"), None),
        ],
    );
    if let Err(e) = asked {
        crate::log::line(&format!(
            "the question about deleting could not be shown: {e}"
        ));
    }
}

/// Font › Apply Suggested Style: what `font suggest --apply` does, as one
/// undo step.
pub fn apply_suggestion() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some(ops) = shell.of_font(|font| loveletter_font::suggest(font).ops(font)) else {
        return;
    };
    let op = Op::Batch {
        label: Some("apply suggested style".into()),
        ops,
    };
    match shell.op_execute(op, tr!("Could not apply the style")) {
        Ok(()) => shell.set_last_change(tr!("Applied the suggested style")),
        Err(words) => shell.set_status(&words),
    }
}

/// Put `text` on the clipboard, where it stays after the app has closed.
pub fn copy_text(text: &str) -> windows_core::Result<()> {
    use crate::bindings::{Clipboard, DataPackage};
    // The bindings give the class no `new`, so it is made through its
    // factory, as the bindings make every other class.
    static FACTORY: windows_core::imp::FactoryCache<
        DataPackage,
        windows_core::imp::IGenericFactory,
    > = windows_core::imp::FactoryCache::new();
    let package: DataPackage = FACTORY.call(|f| f.ActivateInstance::<DataPackage>())?;
    package.SetText(text)?;
    Clipboard::SetContent(&package)?;
    Clipboard::Flush()
}

/// Font › Copy Agent Briefing: put what `prompt` prints on the clipboard,
/// so that a person can hand the font to an agent.
pub fn copy_briefing() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some(text) = shell.of_font(loveletter_font::briefing) else {
        return;
    };
    match copy_text(&text) {
        Ok(()) => shell.set_last_change(loveletter_ui_ids::briefing_copied()),
        Err(e) => shell.set_status(&format!(
            "{}: {}",
            tr!("Could not copy the briefing"),
            e.message()
        )),
    }
}

/// Font › Vertical Text set to `on`: what `font vertical on` (or `off`)
/// does, as one undo step. The last-change line says how many vertical
/// forms the font has.
pub fn set_vertical_text(on: bool) {
    let Some(shell) = Shell::current() else {
        return;
    };
    // The tick follows the font, whatever comes of the choice.
    if !shell.has_font() || shell.of_font(|f| f.vertical) != Some(!on) {
        shell.refresh();
        return;
    }
    let op = shell.of_font(|font| {
        if on {
            loveletter_font::vertical::vertical_on_op(font).map(|(op, _)| op)
        } else {
            Ok(loveletter_font::vertical::vertical_off_op(font).0)
        }
    });
    let failed = tr!("Could not set the font vertically");
    let done = match op {
        Some(Ok(Some(op))) => shell.op_execute(op, failed),
        Some(Ok(None)) | None => {
            shell.refresh();
            return;
        }
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
    };
    match done {
        Ok(()) => {
            let (vertical, forms) = shell
                .of_font(|font| {
                    let forms = font
                        .glyphs
                        .values()
                        .filter(|g| {
                            g.alternate.as_ref().is_some_and(|a| {
                                a.feature == loveletter_font::AlternateFeature::Vert
                            })
                        })
                        .count();
                    (font.vertical, forms)
                })
                .unwrap_or((false, 0));
            shell.set_last_change(&loveletter_ui_ids::vertical_text_line(vertical, forms));
        }
        Err(words) => {
            shell.refresh();
            shell.set_status(&words);
        }
    }
}

/// Font › Proportional Advances set to `on`: what `font proportional on`
/// (or `off`) does, as one undo step.
pub fn set_proportional(on: bool) {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() || shell.of_font(|f| f.proportional.is_empty()) != Some(on) {
        shell.refresh();
        return;
    }
    let op = shell.of_font(|font| {
        if on {
            loveletter_font::proportional::proportional_on_op(font).map(|(op, _)| op)
        } else {
            Ok(loveletter_font::proportional::proportional_off_op(font).0)
        }
    });
    let failed = tr!("Could not change the proportional advances");
    let done = match op {
        Some(Ok(Some(op))) => shell.op_execute(op, failed),
        Some(Ok(None)) | None => {
            shell.refresh();
            shell.set_status(&loveletter_ui_ids::no_proportional_line());
            return;
        }
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
    };
    match done {
        Ok(()) => {
            let glyphs = shell.of_font(|f| f.proportional.len()).unwrap_or(0);
            shell.set_last_change(&loveletter_ui_ids::proportional_line(glyphs > 0, glyphs));
        }
        Err(words) => {
            shell.refresh();
            shell.set_status(&words);
        }
    }
}

/// Font › Space All Glyphs: what `font space` does, as one undo step. The
/// status line says how many glyphs it spaced and how tightly.
pub fn space_font() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let failed = tr!("Could not space the font");
    let Some(worked) = shell.of_font(|font| {
        let tightness = font.spacing.map_or(0.6, |run| run.tightness);
        loveletter_font::space_font(font, loveletter_font::model::SpacingRun { tightness }, None)
            .map(|spaced| (spaced, tightness))
    }) else {
        return;
    };
    let (spaced, tightness) = match worked {
        Ok(worked) => worked,
        Err(e) => return shell.set_status(&crate::shell::plain_error(failed, &e)),
    };
    let n = spaced.spaced.len();
    if spaced.ops.is_empty() {
        return shell.set_status(tr!("Nothing to space: draw or accept glyphs first."));
    }
    let op = Op::Batch {
        label: Some(format!("space {n} glyphs")),
        ops: spaced.ops,
    };
    match shell.op_execute(op, failed) {
        Ok(()) => shell.set_status(&loveletter_ui_ids::space_font_line(n, tightness)),
        Err(words) => shell.set_status(&words),
    }
}

/// Font › Add Code Ligatures: what `font add-code-ligatures` does, as one
/// undo step. The status line reports what was added and what the font's
/// letters could not draw.
pub fn add_code_ligatures() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let failed = tr!("Could not add the code ligatures");
    let Some(found) = shell.of_font(loveletter_font::code_ligatures::add_standard_set) else {
        return;
    };
    let addition = match found {
        Ok(addition) => addition,
        Err(e) => return shell.set_status(&crate::shell::plain_error(failed, &e)),
    };
    let skipped: Vec<String> = addition.skipped.iter().map(|s| s.glyph.clone()).collect();
    if let Err(words) = shell.op_execute(addition.op, failed) {
        return shell.set_status(&words);
    }
    shell.set_status(&loveletter_ui_ids::code_ligatures_line(
        addition.added.len(),
        addition.replaced.len(),
        &skipped,
    ));
    // The new glyphs are at the end of a long grid.
    if let Some(first) = addition.added.first() {
        shell.reveal_group_in_grid(first);
    }
}

/// Glyph › Draw Left Form: give the field's Han part a left form drawn from
/// its strokes, and compose again the characters that have it on their
/// left, as `glyph draw-left-form` does. One undo step.
pub fn draw_left_form() {
    draw_form(
        loveletter_font::reduced_forms::draw_left_forms,
        loveletter_ui_ids::left_form_line,
        tr!("Could not draw the left form"),
    );
}

/// Glyph › Draw Wide Form: give the field's Han part a wide form drawn from
/// its strokes, and compose again the characters that have it in a stack,
/// as `glyph draw-wide-form` does. One undo step.
pub fn draw_wide_form() {
    draw_form(
        loveletter_font::reduced_forms::draw_wide_forms,
        loveletter_ui_ids::wide_form_line,
        tr!("Could not draw the wide form"),
    );
}

/// What draws a form of the named parts.
type DrawForms = fn(
    &loveletter_font::Font,
    &[String],
) -> loveletter_font::Result<loveletter_font::reduced_forms::DrawnForms>;

/// Draw a form of the field's Han part with `draw`, and say what was drawn
/// with `line`.
fn draw_form(
    draw: DrawForms,
    line: fn(&loveletter_font::reduced_forms::DrawnForms) -> String,
    failed: &str,
) {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let Some(drawn) = shell.of_font(|font| draw(font, &[name])) else {
        return;
    };
    let drawn = match drawn {
        Ok(drawn) => drawn,
        Err(e) => return shell.set_status(&crate::shell::plain_error(failed, &e)),
    };
    let Some(op) = drawn.op.clone() else {
        return;
    };
    match shell.op_execute(op, failed) {
        Ok(()) => shell.set_status(&line(&drawn)),
        Err(words) => shell.set_status(&words),
    }
}

/// Glyph › Add Flourish: give the field's glyph the flourish that fits it,
/// as `glyph flourish` does. One undo step.
pub fn add_flourish() {
    flourish_field_glyph(false);
}

/// Glyph › Remove Flourish: take the flourish off the field's glyph, as
/// `glyph flourish --remove` does. One undo step.
pub fn remove_flourish() {
    flourish_field_glyph(true);
}

fn flourish_field_glyph(remove: bool) {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let failed = if remove {
        tr!("Could not remove the flourish")
    } else {
        tr!("Could not add the flourish")
    };
    let request = loveletter_font::flourish::Request {
        remove,
        ..loveletter_font::flourish::Request::one(&name)
    };
    let Some(done) = shell.of_font(|font| loveletter_font::flourish::flourish(font, &request))
    else {
        return;
    };
    let done = match done {
        Ok(done) => done,
        Err(e) => return shell.set_status(&crate::shell::plain_error(failed, &e)),
    };
    let Some(op) = done.op.clone() else {
        return shell.set_status(&loveletter_ui_ids::flourish_line(&done));
    };
    match shell.op_execute(op, failed) {
        Ok(()) => shell.set_status(&loveletter_ui_ids::flourish_line(&done)),
        Err(words) => shell.set_status(&words),
    }
}

/// Glyph › Redraw Ligature: draw the field's ligature again from its
/// letters as they are now, as `glyph redraw-ligature` does. One undo
/// step.
pub fn redraw_ligature() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let failed = tr!("Could not redraw the ligature");
    let Some(redraw) = shell.of_font(|font| loveletter_font::compose::redraw_op(font, &name))
    else {
        return;
    };
    let redraw = match redraw {
        Ok(redraw) => redraw,
        Err(e) => return shell.set_status(&crate::shell::plain_error(failed, &e)),
    };
    let Some(op) = redraw.op.clone() else {
        return shell.set_status(&loveletter_ui_ids::redraw_ligature_line(&redraw));
    };
    match shell.op_execute(op, failed) {
        Ok(()) => shell.set_status(&loveletter_ui_ids::redraw_ligature_line(&redraw)),
        Err(words) => shell.set_status(&words),
    }
}

/// Font › Stop Auto Kern: the kerning stops following the shapes and the
/// table stays as it is, as `kern auto --off` does, in one undo step. The
/// menu offers it while the font has automatic kerning to stop.
pub fn stop_auto_kern() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if shell.of_font(|font| font.auto_kerning.is_none()) != Some(false) {
        return;
    }
    match shell.op_execute(
        Op::SetAutoKerning { run: None },
        tr!("Could not stop Auto Kern"),
    ) {
        Ok(()) => shell.set_last_change(&loveletter_ui_ids::auto_kern_stopped_line()),
        Err(words) => shell.set_status(&words),
    }
}

/// Glyph › Derive All Glyphs: accept every placeholder into the font, as
/// `glyph derive --all` does, in one undo step.
pub fn derive_all() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let failed = tr!("Could not derive the glyphs");
    match shell.of_font(loveletter_font::derive_all_op) {
        Some(Ok(op)) => {
            if let Err(words) = shell.op_execute(op, failed) {
                shell.set_status(&words);
            }
        }
        Some(Err(e)) => shell.set_status(&crate::shell::plain_error(failed, &e)),
        None => {}
    }
}

/// Glyph › Absorb Outline Overrides: take the corrections that the pen can
/// draw into the field's glyph, as `glyph override absorb` does, in one
/// undo step.
pub fn absorb_overrides() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let failed = tr!("Could not take the corrections into the skeleton");
    let op = shell.of_font(|font| {
        loveletter_font::skeleton_fit::absorb_op(font, &name, 1.0).map(|(op, _)| op)
    });
    let done = match op {
        Some(Ok(op)) => shell.op_execute(op, failed),
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
        None => return,
    };
    match done {
        Ok(()) => shell.set_status(&loveletter_ui_text::trf!(
            "Took the corrections of {} into its skeleton.",
            name
        )),
        Err(words) => shell.set_status(&words),
    }
}

/// Glyph › Fit Skeleton to Outline: find the skeleton that draws the
/// field's baked outline, as `glyph fit-skeleton` does, in one undo step.
pub fn fit_skeleton() {
    let Some((shell, name)) = glyph_in_view() else {
        return;
    };
    let failed = tr!("Could not fit a skeleton to the outline");
    let op = shell.of_font(|font| {
        loveletter_font::skeleton_fit::fit_skeleton_op(font, &name, 1.0).map(|(op, _)| op)
    });
    let done = match op {
        Some(Ok(op)) => shell.op_execute(op, failed),
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
        None => return,
    };
    match done {
        Ok(()) => shell.set_status(&loveletter_ui_text::trf!(
            "Fitted a skeleton to the outline of {}.",
            name
        )),
        Err(words) => shell.set_status(&words),
    }
}

/// Font › Even the Letters: even the colour of the letters within each set
/// of related letters, as `font even --letters` does, in one undo step.
/// The work runs off the main thread; the status line says so meanwhile.
pub fn even_letters() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    shell.set_status(&loveletter_ui_ids::even_letters_working_line());
    crate::long_work::later(
        &shell,
        |session| {
            let mut evening = loveletter_font::letter_colour::even_letters(session.font(), &[])?;
            let counts = (evening.evened.len(), evening.sets.len());
            match evening.op.take() {
                Some(op) => session.execute(op).map(|_| Some(counts)),
                None => Ok(None),
            }
        },
        |shell, outcome| {
            shell.refresh();
            match outcome {
                Ok(Some((letters, sets))) => {
                    shell.set_last_change(&loveletter_ui_ids::evened_letters_line(letters, sets));
                }
                Ok(None) => shell.set_status(&loveletter_ui_ids::letters_even_line()),
                Err(e) => shell.set_status(&crate::shell::plain_error(
                    tr!("Could not even the letters"),
                    &e,
                )),
            }
        },
    );
}
