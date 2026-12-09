//! The editor's panel beside the canvas: the glyph's pen, its strokes
//! (bake, extract, trace, add, delete, and the selected stroke's kind and
//! end), its join and apex, its ligature, and its place in the family. Each
//! control runs the op that its CLI command runs, as one change.

use std::cell::Cell;
use std::rc::Rc;

use loveletter_font::stroke_end::{EndChoice, end_of_handle};
use loveletter_font::{Font, Glyph, LigatureKind, Op, Pen, PenShape, StrokeRole};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use windows_core::*;

use super::{EDITOR, Editor};
use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

pub(super) struct Inspector {
    pub(super) panel: StackPanel,
    shape: ComboBox,
    width: TextBox,
    contrast: TextBox,
    angle: TextBox,
    contrast_row: StackPanel,
    pressure_row: StackPanel,
    speed: Slider,
    hairline: Slider,
    shade: Slider,
    follow: CheckBox,
    /// The glyph's share of its style's pen, in percent.
    pen_share: TextBox,
    script_style: CheckBox,
    bake: Button,
    extract: Button,
    role: ComboBox,
    end: ComboBox,
    end_source: TextBlock,
    join: ComboBox,
    apex: ComboBox,
    ligature: TextBlock,
    ligature_field: TextBox,
    whole_word: CheckBox,
    style_only: CheckBox,
    match_family: Button,
    /// True while the panel fills its own controls, so that their handlers
    /// do not take that as the person's choice.
    filling: Cell<bool>,
}

fn text_of(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

fn ticked(check: &CheckBox) -> bool {
    check
        .cast::<IToggleButton>()
        .and_then(|t| t.IsChecked())
        .unwrap_or(false)
}

fn tick(check: &CheckBox, on: bool) {
    let _ = check
        .cast::<IToggleButton>()
        .and_then(|t| t.SetIsChecked(Some(on)));
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

fn chosen(menu: &ComboBox) -> usize {
    menu.cast::<ISelector>()
        .and_then(|s| s.SelectedIndex())
        .ok()
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0)
}

fn choose(menu: &ComboBox, index: usize) {
    let _ = menu
        .cast::<ISelector>()
        .and_then(|s| s.SetSelectedIndex(i32::try_from(index).unwrap_or(0)));
}

fn show_if<E: Interface>(element: &E, shown: bool) {
    let _ = element.cast::<IUIElement>().and_then(|e| {
        e.SetVisibility(if shown {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        })
    });
}

fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

impl Inspector {
    /// The pen that the panel's fields describe, as `glyph set-pen` takes
    /// it.
    pub(super) fn pen(&self) -> loveletter_font::Result<Pen> {
        let read = |field: &TextBox, what: &str| {
            text_of(field).trim().parse::<f64>().map_err(|_| {
                loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Validation,
                    trf!("{} must be a number", what),
                )
            })
        };
        // Round to a hundredth, as the slider shows it.
        let hundredth = |slider: &Slider| {
            let value = slider
                .cast::<IRangeBase>()
                .and_then(|r| r.Value())
                .unwrap_or(0.0);
            (value * 100.0).round() / 100.0
        };
        let pointed = chosen(&self.shape) == 3;
        let pen = Pen {
            shape: match chosen(&self.shape) {
                0 => PenShape::Round,
                2 => PenShape::Rect,
                3 => PenShape::Pointed,
                _ => PenShape::Ellipse,
            },
            width: read(&self.width, tr!("Width"))?,
            // A pointed tip is round, so the broad pen's rows do not apply.
            contrast: if pointed {
                0.0
            } else {
                read(&self.contrast, tr!("Contrast"))?
            },
            angle_deg: if pointed {
                0.0
            } else {
                read(&self.angle, tr!("Angle"))?
            },
            join: loveletter_font::Join::Round,
            speed: hundredth(&self.speed),
            hairline: pointed.then(|| hundredth(&self.hairline)),
            shade: pointed.then(|| hundredth(&self.shade)),
        };
        pen.validate()?;
        Ok(pen)
    }

    /// The pointed pen shows Hairline and Shade; the broad pens show
    /// Contrast and Angle.
    fn follow_shape(&self) {
        let pointed = chosen(&self.shape) == 3;
        show_if(&self.contrast_row, !pointed);
        show_if(&self.pressure_row, pointed);
    }

    /// Fill the panel from `glyph` of `font`.
    pub(super) fn show(&self, editor: &Editor, font: &Font, glyph: &Glyph) {
        self.filling.set(true);
        let pen = font.pen_of(glyph);
        choose(
            &self.shape,
            match pen.shape {
                PenShape::Round => 0,
                PenShape::Ellipse => 1,
                PenShape::Rect => 2,
                PenShape::Pointed => 3,
            },
        );
        self.follow_shape();
        let (hairline, shade) = pen.pressure().unwrap_or((
            loveletter_font::DEFAULT_HAIRLINE,
            loveletter_font::DEFAULT_SHADE,
        ));
        let set = |slider: &Slider, v: f64| {
            let _ = slider.cast::<IRangeBase>().and_then(|r| r.SetValue(v));
        };
        set(&self.hairline, hairline);
        set(&self.shade, shade);
        set(&self.speed, pen.speed);
        let _ = self.width.SetText(&number(pen.width));
        let _ = self.contrast.SetText(&number(pen.contrast));
        let _ = self.angle.SetText(&number(pen.angle_deg));
        let caption = ids::follow_style_caption(glyph);
        let _ = self
            .follow
            .cast::<IContentControl>()
            .and_then(|c| c.SetContent(&PropertyValue::CreateString(&caption)?));
        let _ = AutomationProperties::SetName(&self.follow, &caption);
        tick(&self.follow, glyph.pen.is_none());
        let _ = self.pen_share.SetText(&ids::pen_share_text(glyph));
        let script = font.script_of_glyph(glyph);
        let caption = ids::script_style_caption(script);
        let _ = self
            .script_style
            .cast::<IContentControl>()
            .and_then(|c| c.SetContent(&PropertyValue::CreateString(&caption)?));
        let _ = AutomationProperties::SetName(&self.script_style, &caption);
        enable(&self.script_style, script.is_some());
        tick(
            &self.script_style,
            script.is_some_and(|s| font.script_styles.contains_key(s)),
        );
        let bake = if glyph.baked {
            tr!("Unbake Outline")
        } else {
            tr!("Bake Outline")
        };
        let _ = self
            .bake
            .cast::<IContentControl>()
            .and_then(|c| c.SetContent(&PropertyValue::CreateString(bake)?));
        let _ = AutomationProperties::SetName(&self.bake, bake);
        // There is nothing to extract strokes from until the outline is baked.
        enable(&self.extract, glyph.baked);
        let _ = self
            .ligature
            .SetText(&ids::ligature_line(&glyph.ligature_of));
        let _ = self.ligature_field.SetText(&glyph.ligature_of.join(","));
        tick(
            &self.whole_word,
            glyph.ligature_kind == LigatureKind::WholeWord,
        );
        choose(
            &self.join,
            ids::JOIN_CHOICES
                .iter()
                .position(|c| *c == glyph.joins)
                .unwrap_or(0),
        );
        enable(&self.join, loveletter_font::cursive::joinable(glyph));
        choose(
            &self.apex,
            ids::APEX_CHOICES
                .iter()
                .position(|c| *c == glyph.apex)
                .unwrap_or(0),
        );
        enable(&self.apex, !glyph.strokes.is_empty() && !glyph.baked);
        if let Some(shell) = Shell::current() {
            let (in_family, own_drawing, only) = shell.family_state(&glyph.name);
            enable(&self.style_only, in_family);
            tick(&self.style_only, only);
            enable(&self.match_family, in_family && own_drawing);
        }
        self.filling.set(false);
        self.follow_selection(editor);
    }

    /// The selected handle's stroke: its kind, and its end when the handle
    /// is the first or last point of the stroke.
    pub(super) fn follow_selection(&self, editor: &Editor) {
        self.filling.set(true);
        let glyph = editor.glyph.borrow().clone();
        let font = editor.font.borrow().clone();
        let stroke = editor.selected_stroke();
        let role = stroke.as_ref().and_then(|id| {
            glyph
                .as_ref()
                .and_then(|g| g.strokes.iter().find(|s| s.id == *id).map(|s| s.role))
        });
        match role {
            Some(role) => {
                choose(
                    &self.role,
                    StrokeRole::ALL.iter().position(|r| *r == role).unwrap_or(0),
                );
                enable(&self.role, true);
            }
            None => enable(&self.role, false),
        }
        let end = match (glyph.as_ref(), editor.selected_handle()) {
            (Some(glyph), Some(handle)) => end_of_handle(glyph, &handle).ok().flatten(),
            _ => None,
        };
        match (end, glyph.as_ref(), font.as_ref()) {
            (Some((i, at_start)), Some(glyph), Some(font)) => {
                let stroke = &glyph.strokes[i];
                let own = if at_start { stroke.start } else { stroke.end };
                let report =
                    loveletter_font::stroke_ends(glyph, font.style_of(glyph), &font.metrics)
                        .ok()
                        .and_then(|ends| {
                            ends.get(i).map(|e| if at_start { e.start } else { e.end })
                        });
                // A plain end that the serif rule decides shows as Plain.
                let ruled =
                    report.is_some_and(|r| r.from == loveletter_font::expand::EndSource::Rule);
                let choice = if ruled && loveletter_font::model::Terminal::is_plain(own) {
                    EndChoice::Plain
                } else {
                    EndChoice::of(own)
                };
                choose(
                    &self.end,
                    EndChoice::ALL
                        .iter()
                        .position(|c| *c == choice)
                        .unwrap_or(0),
                );
                enable(&self.end, true);
                let line = ids::end_source_line(report.as_ref().map(|r| {
                    (
                        EndChoice::of(Some(r.terminal)).word(),
                        r.from.word(),
                        r.kind.map(|k| k.word()),
                    )
                }));
                let _ = self.end_source.SetText(&line);
            }
            _ => {
                enable(&self.end, false);
                let _ = self.end_source.SetText(&ids::end_source_line(None));
            }
        }
        self.filling.set(false);
    }
}

/// The editor, the shell, and the open glyph's name, for an action.
fn target() -> Option<(Rc<Editor>, Rc<Shell>, String)> {
    let editor = EDITOR.with(|e| e.borrow().clone())?;
    let shell = Shell::current()?;
    let name = editor.glyph_name()?;
    Some((editor, shell, name))
}

/// Run `op` as one change; a failure goes to the editor's status line.
fn execute(editor: &Editor, shell: &Shell, op: Op, failed: &str) {
    if let Err(text) = shell.op_execute(op, failed) {
        editor.set_status(&text);
    }
}

fn apply_pen() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(pen) = editor.inspector().map(|i| i.pen()) else {
        return;
    };
    match pen {
        Ok(pen) => execute(
            &editor,
            &shell,
            Op::SetGlyphPen {
                glyph: name,
                pen: Some(pen),
            },
            tr!("Could not apply the pen"),
        ),
        Err(e) => editor.set_status(&plain_error(tr!("Could not apply the pen"), &e)),
    }
}

/// Set beside Pen share: the share of the style's pen that the glyph is
/// drawn with, as `glyph set-pen-scale` sets it. An empty field draws it with
/// the whole pen again.
fn pen_share_set_action() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    let text = inspector
        .pen_share
        .Text()
        .map(|t| t.to_string())
        .unwrap_or_default();
    let text = text.trim().trim_end_matches('%').trim();
    let scale = if text.is_empty() {
        None
    } else {
        match text.replace(',', ".").parse::<f64>() {
            Ok(percent) if percent > 0.0 => Some(percent / 100.0),
            _ => {
                editor.set_status(tr!(
                    "Write the pen share as a number of percent, such as 90."
                ));
                return;
            }
        }
    };
    execute(
        &editor,
        &shell,
        Op::SetPenScale {
            glyph: name,
            scale,
            at_most: false,
        },
        tr!("Could not change the glyph"),
    );
}

fn follow_style() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    let pen = if ticked(&inspector.follow) {
        None
    } else {
        shell
            .of_font(|font| font.glyph(&name).ok().map(|g| font.following_pen(g)))
            .flatten()
    };
    execute(
        &editor,
        &shell,
        Op::SetGlyphPen { glyph: name, pen },
        tr!("Could not change the glyph"),
    );
}

/// "Cyrillic uses this pen": the glyph's script takes the panel's pen, as
/// `font set-script-style` does, or follows the font style again, as `font
/// clear-script-style` does.
fn script_style_toggled() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    let pen = if ticked(&inspector.script_style) {
        match inspector.pen() {
            Ok(pen) => Some(pen),
            Err(e) => {
                editor.set_status(&plain_error(tr!("Could not apply the pen"), &e));
                shell.refresh();
                return;
            }
        }
    } else {
        None
    };
    match shell.of_font(|font| loveletter_font::script_style_op(font, &name, pen)) {
        Some(Ok(op)) => execute(&editor, &shell, op, tr!("Could not change the glyph")),
        Some(Err(e)) => editor.set_status(&plain_error(tr!("Could not change the glyph"), &e)),
        None => {}
    }
}

fn bake() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let baked = shell
        .of_font(|font| font.glyph(&name).map(|g| g.baked).unwrap_or(false))
        .unwrap_or(false);
    let op = if baked {
        Op::Unbake { glyph: name }
    } else {
        Op::Bake { glyph: name }
    };
    execute(&editor, &shell, op, tr!("Could not change the glyph"));
}

/// Extract Strokes: recover strokes from the baked outline, keeping the
/// outline underneath as the reference, as `glyph extract-strokes
/// --keep-reference` does, and say how faithfully the pen draws it again.
fn extract_strokes() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let failed = tr!("Could not extract strokes");
    let Some((store, font)) = shell.store_and_font() else {
        return;
    };
    let before = match font.glyph(&name) {
        Ok(g) => g.outline.clone(),
        Err(e) => return editor.set_status(&plain_error(failed, &e)),
    };
    let op = match loveletter_font::extract_strokes_keeping_reference(
        &font,
        loveletter_font::FontStore::root(&store),
        &name,
    ) {
        Ok((op, _reference)) => op,
        Err(e) => return editor.set_status(&plain_error(failed, &e)),
    };
    if let Err(text) = shell.op_execute(op, failed) {
        return editor.set_status(&text);
    }
    let measured = shell.of_font(|font| {
        font.glyph(&name).and_then(|after| {
            loveletter_font::mismatch(&before, &after.outline)
                .map(|m| (after.strokes.len(), (1.0 - m).max(0.0)))
        })
    });
    match measured {
        Some(Ok((found, fidelity))) => editor.set_status(&ids::fidelity_line(found, fidelity)),
        Some(Err(e)) => editor.set_status(&plain_error(failed, &e)),
        None => {}
    }
}

/// From a Picture…: the picture window, looking for a box for this glyph.
fn trace_picture() {
    let Some((_, _, name)) = target() else {
        return;
    };
    crate::boxes::show_for_glyph(Some(&name));
}

/// Add Stroke: a stem at the glyph's centre, with an id that no other
/// stroke has, selected at once, as `glyph add-stroke` adds it.
fn add_stroke() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let found = shell.of_font(|font| {
        font.glyph(&name)
            .ok()
            .map(|g| (g.strokes.clone(), font.metrics.x_height, g.advance, g.baked))
    });
    let Some(Some((mut strokes, x_height, advance, baked))) = found else {
        return;
    };
    if baked {
        return editor.set_status(tr!("The outline is baked; unbake it to add a stroke."));
    }
    let mut n = strokes.len() + 1;
    while strokes.iter().any(|s| s.id == format!("stroke-{n}")) {
        n += 1;
    }
    let id = format!("stroke-{n}");
    let x = advance / 2.0;
    strokes.push(loveletter_font::Stroke {
        flourish: None,
        id: id.clone(),
        role: StrokeRole::Stem,
        skeleton: loveletter_font::SvgPath::new(format!("M {x} {x_height} L {x} 0")),
        start: None,
        end: None,
        width: loveletter_font::WidthProfile::Uniform,
    });
    if let Err(text) = shell.op_execute(
        Op::SetStrokes {
            glyph: name,
            strokes,
        },
        tr!("Could not change the glyph"),
    ) {
        return editor.set_status(&text);
    }
    editor.select_stroke(&id);
    editor.set_status(tr!("A new stem at the centre: drag it, or use the arrows."));
}

/// Delete Stroke: remove the selected point's stroke, as `glyph
/// delete-stroke` does.
fn delete_stroke() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(stroke) = editor.selected_stroke() else {
        return editor.set_status(tr!("Press a point on the stroke to delete first."));
    };
    let strokes = shell.of_font(|font| {
        font.glyph(&name).ok().map(|g| {
            g.strokes
                .iter()
                .filter(|s| s.id != stroke)
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let Some(Some(strokes)) = strokes else {
        return;
    };
    editor.select(None);
    execute(
        &editor,
        &shell,
        Op::SetStrokes {
            glyph: name,
            strokes,
        },
        tr!("Could not change the glyph"),
    );
}

fn role_chosen() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let (Some(inspector), Some(stroke)) = (editor.inspector(), editor.selected_stroke()) else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    let Some(role) = StrokeRole::ALL.get(chosen(&inspector.role)).copied() else {
        return;
    };
    let failed = tr!("Could not set the stroke kind");
    match shell.of_font(|font| {
        font.glyph(&name)
            .and_then(|g| loveletter_font::stroke_role::set_role_op(g, &stroke, role))
    }) {
        Some(Ok(op)) => execute(&editor, &shell, op, failed),
        Some(Err(e)) => editor.set_status(&plain_error(failed, &e)),
        None => {}
    }
}

fn end_chosen() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let (Some(inspector), Some(handle)) = (editor.inspector(), editor.selected_handle()) else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    let Some(choice) = EndChoice::ALL.get(chosen(&inspector.end)).copied() else {
        return;
    };
    let failed = tr!("Could not set the end");
    let op = shell.of_font(|font| {
        let glyph = font.glyph(&name)?;
        let Some((i, at_start)) = end_of_handle(glyph, &handle)? else {
            return Err(loveletter_font::Error::new(
                loveletter_font::ErrorCode::Validation,
                tr!("Select the first or last point of a stroke"),
            ));
        };
        loveletter_font::stroke_end::set_end_op(
            glyph,
            &glyph.strokes[i].id,
            at_start,
            choice.terminal(),
        )
    });
    match op {
        Some(Ok(op)) => execute(&editor, &shell, op, failed),
        Some(Err(e)) => editor.set_status(&plain_error(failed, &e)),
        None => {}
    }
}

fn join_chosen() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    let Some(choice) = ids::JOIN_CHOICES.get(chosen(&inspector.join)).copied() else {
        return;
    };
    let failed = tr!("Could not set the join");
    match shell.of_font(|font| loveletter_font::cursive::set_join(font, &name, choice)) {
        Some(Ok(op)) => execute(&editor, &shell, op, failed),
        Some(Err(e)) => editor.set_status(&plain_error(failed, &e)),
        None => {}
    }
}

fn apex_chosen() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    let Some(apex) = ids::APEX_CHOICES.get(chosen(&inspector.apex)).copied() else {
        return;
    };
    let unchanged = shell
        .of_font(|font| font.glyphs.get(&name).map(|g| g.apex == apex))
        .flatten()
        .unwrap_or(true);
    if !unchanged {
        execute(
            &editor,
            &shell,
            Op::SetGlyphApex { glyph: name, apex },
            tr!("Could not change the glyph"),
        );
    }
}

/// Set Ligature: the components typed, as `glyph set-ligature` takes them.
fn set_ligature() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    let components: Vec<String> = text_of(&inspector.ligature_field)
        .split(',')
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .collect();
    let kind = shell
        .of_font(|font| font.glyphs.get(&name).map(|g| g.ligature_kind))
        .flatten()
        .unwrap_or(LigatureKind::Liga)
        .with_whole_word(ticked(&inspector.whole_word));
    execute(
        &editor,
        &shell,
        Op::SetLigature {
            glyph: name,
            components,
            kind,
        },
        tr!("Could not change the glyph"),
    );
}

fn style_only() {
    let Some((editor, shell, _)) = target() else {
        return;
    };
    let Some(inspector) = editor.inspector() else {
        return;
    };
    if inspector.filling.get() {
        return;
    }
    shell.set_scope_only(ticked(&inspector.style_only));
}

fn match_family() {
    let Some((editor, shell, name)) = target() else {
        return;
    };
    if let Err(text) = shell.match_family(&name) {
        editor.set_status(&text);
    }
}

/// Build the panel.
pub(super) fn build() -> Result<Rc<Inspector>> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="6">
  <TextBlock x:Name="PenHeading" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <TextBlock x:Name="ShapeCaption"/>
  <ComboBox x:Name="Shape" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="WidthCaption"/>
  <TextBox x:Name="Width"/>
  <StackPanel x:Name="ContrastRow" Spacing="6">
    <TextBlock x:Name="ContrastCaption"/>
    <TextBox x:Name="Contrast"/>
    <TextBlock x:Name="AngleCaption"/>
    <TextBox x:Name="Angle"/>
  </StackPanel>
  <TextBlock x:Name="SpeedCaption"/>
  <Slider x:Name="Speed" Minimum="0" Maximum="1" StepFrequency="0.05"/>
  <StackPanel x:Name="PressureRow" Spacing="6" Visibility="Collapsed">
    <TextBlock x:Name="HairlineCaption"/>
    <Slider x:Name="Hairline" Minimum="0.05" Maximum="1" StepFrequency="0.05"/>
    <TextBlock x:Name="ShadeCaption"/>
    <Slider x:Name="Shade" Minimum="0" Maximum="1" StepFrequency="0.05"/>
  </StackPanel>
  <StackPanel Orientation="Horizontal" Spacing="8">
    <Button x:Name="ApplyPen" Style="{{ThemeResource AccentButtonStyle}}"/>
    <Button x:Name="PenAdvice"/>
  </StackPanel>
  <CheckBox x:Name="Follow"/>
  <TextBlock x:Name="PenShareCaption"/>
  <StackPanel Orientation="Horizontal" Spacing="8">
    <TextBox x:Name="PenShare" MinWidth="96"/>
    <Button x:Name="PenShareSet"/>
  </StackPanel>
  <CheckBox x:Name="ScriptStyle"/>
  <TextBlock x:Name="StrokesHeading" Margin="0,8,0,0" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <StackPanel Orientation="Horizontal" Spacing="8">
    <Button x:Name="Bake"/>
    <Button x:Name="Extract"/>
  </StackPanel>
  <Button x:Name="TracePicture"/>
  <StackPanel Orientation="Horizontal" Spacing="8">
    <Button x:Name="AddStroke"/>
    <Button x:Name="DeleteStroke"/>
  </StackPanel>
  <TextBlock x:Name="RoleCaption"/>
  <ComboBox x:Name="Role" HorizontalAlignment="Stretch" IsEnabled="False"/>
  <TextBlock x:Name="EndCaption"/>
  <ComboBox x:Name="End" HorizontalAlignment="Stretch" IsEnabled="False"/>
  <TextBlock x:Name="EndSource" TextWrapping="Wrap" Opacity="0.7"/>
  <TextBlock x:Name="JoinCaption"/>
  <ComboBox x:Name="Join" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="ApexCaption"/>
  <ComboBox x:Name="Apex" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="LigatureHeading" Margin="0,8,0,0" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <TextBlock x:Name="Ligature" TextWrapping="Wrap" Opacity="0.7"/>
  <TextBox x:Name="LigatureField"/>
  <CheckBox x:Name="WholeWord"/>
  <Button x:Name="SetLigature"/>
  <TextBlock x:Name="FamilyHeading" Margin="0,8,0,0" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <CheckBox x:Name="StyleOnly"/>
  <Button x:Name="MatchFamily"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    for (name, words) in [
        ("PenHeading", tr!("Pen")),
        ("ShapeCaption", tr!("Shape")),
        ("WidthCaption", tr!("Width")),
        ("ContrastCaption", tr!("Contrast")),
        ("AngleCaption", tr!("Angle")),
        ("SpeedCaption", tr!("Speed")),
        ("PenShareCaption", tr!("Pen share")),
        ("HairlineCaption", tr!("Hairline")),
        ("ShadeCaption", tr!("Shade")),
        ("StrokesHeading", tr!("Strokes")),
        ("RoleCaption", tr!("Stroke:")),
        ("EndCaption", tr!("End:")),
        ("JoinCaption", tr!("Joins the next:")),
        ("ApexCaption", tr!("Apex:")),
        ("LigatureHeading", tr!("Ligature")),
        ("FamilyHeading", tr!("Family")),
    ] {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)?;
    }
    let menu = |name: &str, id: &str, words: &str, items: &[String]| -> Result<ComboBox> {
        let menu: ComboBox = crate::markup::find(&panel, name)?;
        identify_named(&menu, id, words)?;
        let entries = menu.cast::<IItemsControl>()?.Items()?;
        for item in items {
            entries.Append(&PropertyValue::CreateString(item)?)?;
        }
        Ok(menu)
    };
    let shape = menu(
        "Shape",
        ids::EDITOR_PEN_SHAPE,
        tr!("Shape"),
        &[
            tr!("Round").to_owned(),
            tr!("Ellipse").to_owned(),
            tr!("Rect").to_owned(),
            tr!("Pointed (pressure)").to_owned(),
        ],
    )?;
    let field = |name: &str, id: &str, words: &str, placeholder: &str| -> Result<TextBox> {
        let field: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&field, id, words)?;
        field.SetPlaceholderText(placeholder)?;
        Ok(field)
    };
    let width = field("Width", ids::EDITOR_PEN_WIDTH, tr!("Width"), "font units")?;
    // The share of the style's pen that the glyph is drawn with, as `glyph
    // set-pen-scale` sets it, in percent; Set applies it.
    let pen_share = field(
        "PenShare",
        ids::EDITOR_PEN_SHARE,
        tr!("Pen share (percent)"),
        "100",
    )?;
    ToolTipService::SetToolTip(
        &pen_share,
        &PropertyValue::CreateString(tr!(
            "The share of the style's pen that this glyph is drawn with, in percent: 90 lighter, 110 heavier; empty for the whole pen"
        ))?,
    )?;
    let contrast = field(
        "Contrast",
        ids::EDITOR_PEN_CONTRAST,
        tr!("Contrast"),
        "0 to 1",
    )?;
    let angle = field("Angle", ids::EDITOR_PEN_ANGLE, tr!("Angle"), "degrees")?;
    let slider = |name: &str, id: &str, words: &str, help: &str| -> Result<Slider> {
        let slider: Slider = crate::markup::find(&panel, name)?;
        identify_named(&slider, id, words)?;
        ToolTipService::SetToolTip(&slider, &PropertyValue::CreateString(help)?)?;
        AutomationProperties::SetHelpText(&slider, help)?;
        Ok(slider)
    };
    let speed = slider(
        "Speed",
        ids::EDITOR_PEN_SPEED,
        tr!("Speed"),
        tr!(
            "How fast the hand moves: at 0 the pen draws as it is; more thins upstrokes and long straight runs and leaves more ink in tight turns and at stroke ends"
        ),
    )?;
    let hairline = slider(
        "Hairline",
        ids::EDITOR_PEN_HAIRLINE,
        tr!("Hairline"),
        tr!(
            "How thin upstrokes and joins run, as a share of the pen: the nib with no pressure on it"
        ),
    )?;
    let shade = slider(
        "Shade",
        ids::EDITOR_PEN_SHADE,
        tr!("Shade"),
        tr!(
            "How quickly the width follows the stroke's direction: low swells and fades slowly along a curve, high answers each turn at once"
        ),
    )?;
    let button = |name: &str, id: &str, words: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, words)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(words)?)?;
        Ok(button)
    };
    let apply = button("ApplyPen", ids::EDITOR_PEN_APPLY, tr!("Apply Pen"))?;
    let pen_share_set = button("PenShareSet", ids::EDITOR_PEN_SHARE_SET, tr!("Set"))?;
    let advice = button(
        "PenAdvice",
        ids::EDITOR_PEN_ADVICE,
        tr!("Pen Advice\u{2026}"),
    )?;
    let check = |name: &str, id: &str, words: &str| -> Result<CheckBox> {
        let check: CheckBox = crate::markup::find(&panel, name)?;
        identify_named(&check, id, words)?;
        check
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(words)?)?;
        Ok(check)
    };
    let follow = check("Follow", ids::EDITOR_FOLLOW_STYLE, tr!("Follow font style"))?;
    let script_style = check(
        "ScriptStyle",
        ids::EDITOR_SCRIPT_STYLE,
        &ids::script_style_caption(None),
    )?;
    let bake = button("Bake", ids::EDITOR_BAKE, tr!("Bake Outline"))?;
    let extract = button(
        "Extract",
        ids::EDITOR_EXTRACT_STROKES,
        tr!("Extract Strokes"),
    )?;
    let trace = button(
        "TracePicture",
        ids::EDITOR_TRACE_PICTURE,
        tr!("From a Picture\u{2026}"),
    )?;
    let add = button("AddStroke", ids::EDITOR_ADD_STROKE, tr!("Add Stroke"))?;
    let delete = button(
        "DeleteStroke",
        ids::EDITOR_DELETE_STROKE,
        tr!("Delete Stroke"),
    )?;
    let role = menu(
        "Role",
        ids::EDITOR_STROKE_ROLE,
        tr!("Stroke kind"),
        &StrokeRole::ALL
            .iter()
            .map(|r| ids::stroke_role_caption(r.word()))
            .collect::<Vec<_>>(),
    )?;
    let end = menu(
        "End",
        ids::EDITOR_END,
        tr!("End:"),
        &EndChoice::ALL
            .iter()
            .map(|c| ids::end_choice_caption(c.word()))
            .collect::<Vec<_>>(),
    )?;
    let end_source: TextBlock = crate::markup::find(&panel, "EndSource")?;
    identify(&end_source, ids::EDITOR_END_SOURCE)?;
    end_source.SetText(&ids::end_source_line(None))?;
    let join = menu(
        "Join",
        ids::EDITOR_JOIN,
        tr!("Joins the next:"),
        &ids::JOIN_CHOICES
            .iter()
            .map(|c| ids::join_choice_caption(*c))
            .collect::<Vec<_>>(),
    )?;
    let apex = menu(
        "Apex",
        ids::EDITOR_APEX,
        tr!("Apex:"),
        &ids::APEX_CHOICES
            .iter()
            .map(|c| ids::apex_choice_caption(*c))
            .collect::<Vec<_>>(),
    )?;
    AutomationProperties::SetHelpText(
        &apex,
        tr!("How the glyph's apexes are drawn, whatever its style's rule says"),
    )?;
    let ligature: TextBlock = crate::markup::find(&panel, "Ligature")?;
    identify(&ligature, ids::EDITOR_LIGATURE)?;
    let ligature_field = field(
        "LigatureField",
        ids::EDITOR_LIGATURE_FIELD,
        tr!("Ligature of"),
        tr!("Ligature of, e.g. f,i"),
    )?;
    let whole_word = check(
        "WholeWord",
        ids::EDITOR_LIGATURE_WHOLE_WORD,
        tr!("Whole word only"),
    )?;
    let set_ligature_button = button(
        "SetLigature",
        ids::EDITOR_LIGATURE_APPLY,
        tr!("Set Ligature"),
    )?;
    let style_only_check = check("StyleOnly", ids::EDITOR_STYLE_ONLY, tr!("This style only"))?;
    let match_family_button = button("MatchFamily", ids::EDITOR_MATCH_FAMILY, tr!("Match Family"))?;

    let contrast_row: StackPanel = crate::markup::find(&panel, "ContrastRow")?;
    let pressure_row: StackPanel = crate::markup::find(&panel, "PressureRow")?;
    let inspector = Rc::new(Inspector {
        panel,
        shape: shape.clone(),
        width,
        contrast,
        angle,
        contrast_row,
        pressure_row,
        speed,
        hairline,
        shade,
        follow: follow.clone(),
        pen_share: pen_share.clone(),
        script_style: script_style.clone(),
        bake: bake.clone(),
        extract: extract.clone(),
        role: role.clone(),
        end: end.clone(),
        end_source,
        join: join.clone(),
        apex: apex.clone(),
        ligature,
        ligature_field,
        whole_word,
        style_only: style_only_check.clone(),
        match_family: match_family_button.clone(),
        filling: Cell::new(false),
    });

    for (b, act) in [
        (&apply, apply_pen as fn()),
        (&pen_share_set, pen_share_set_action),
        (&bake, bake_action),
        (&extract, extract_strokes),
        (&trace, trace_picture),
        (&add, add_stroke),
        (&delete, delete_stroke),
        (&set_ligature_button, set_ligature),
        (&match_family_button, match_family),
    ] {
        b.cast::<IButtonBase>()?.Click(move |_, _| act())?.forget();
    }
    advice
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some((_, shell, name)) = target() {
                shell.name_in_field(&name);
                crate::pen_advice::show();
            }
        })?
        .forget();
    for (c, act) in [
        (&follow, follow_style as fn()),
        (&script_style, script_style_toggled),
        (&style_only_check, style_only),
    ] {
        c.cast::<IButtonBase>()?.Click(move |_, _| act())?.forget();
    }
    for (m, act) in [
        (&role, role_chosen as fn()),
        (&end, end_chosen),
        (&join, join_chosen),
        (&apex, apex_chosen),
    ] {
        m.cast::<ISelector>()?
            .SelectionChanged(move |_, _| act())?
            .forget();
    }
    shape
        .cast::<ISelector>()?
        .SelectionChanged(|_, _| {
            if let Some(inspector) = EDITOR
                .with(|e| e.borrow().clone())
                .and_then(|e| e.inspector())
            {
                inspector.follow_shape();
            }
        })?
        .forget();
    Ok(inspector)
}

/// Bake Outline and Unbake Outline, as `glyph bake` and `glyph unbake`.
fn bake_action() {
    bake();
}
