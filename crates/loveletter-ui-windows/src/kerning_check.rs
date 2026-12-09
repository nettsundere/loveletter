//! Font › Kerning Check…: the pairs most worth a look, one at a time, most
//! telling first. These are the pairs that `kern check` lists. Each pair on
//! show is a "look". The sheet draws the pair and the words that hold it in
//! the font, with the kern being tried. Accept sets that kern by hand on the
//! sides that the look names, as `kern set` does, in one undo step. The next
//! look then comes up. The sheet does nothing that the CLI cannot do.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::{CheckPair, Font, Op, Reading, TextPairs, VoiceSource, layout_text};
use loveletter_render::{SceneOptions, text_scene};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::picture::Picture;
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The sheet while it is open. The shell has it read the font again
    /// whenever the font changes, so an answer given here, an undo, or a
    /// change that another process made all show at once.
    static OPEN: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
}

struct Sheet {
    /// The word lists of the font's scripts, read once when the sheet opens.
    texts: Vec<TextPairs>,
    /// The sides of the looks skipped while the sheet is open.
    skipped: RefCell<Vec<(String, String)>>,
    /// The look on show.
    look: RefCell<Option<CheckPair>>,
    /// The open font as it was when the look came up. The sheet sets the
    /// kern being tried on a copy of it, never on the font itself.
    base: RefCell<Option<Font>>,
    /// Whether the font has automatic kerning yet (`kerned` of `kern
    /// check`): without it an answer reaches its own pair only.
    kerned: Cell<bool>,
    /// Whether the number field has the keyboard focus: then the arrow
    /// keys move its caret, not the kern.
    typing: Cell<bool>,
    progress: TextBlock,
    /// Everything about one look; collapsed when there is none.
    look_box: StackPanel,
    pair: Rc<Picture>,
    words: Rc<Picture>,
    names: TextBlock,
    value: TextBox,
    tighter: Button,
    looser: Button,
    measured: TextBlock,
    alike: TextBlock,
    this_pair_only: CheckBox,
    voice: TextBlock,
    state: TextBlock,
    empty: TextBlock,
    error: TextBlock,
    /// The hand pairs whose ink runs together in this style, and the
    /// button that gives them back to the measure: hidden while there are
    /// none.
    collisions: TextBlock,
    hand_back: Button,
    accept: Button,
    skip: Button,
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

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

fn ticked(check: &CheckBox) -> bool {
    check
        .cast::<IToggleButton>()
        .and_then(|t| t.IsChecked())
        .unwrap_or(false)
}

/// A number as `kern set` takes it.
fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl Sheet {
    fn field(&self) -> String {
        self.value.Text().map(|t| t.to_string()).unwrap_or_default()
    }

    fn say_error(&self, text: &str) {
        let _ = self.error.SetText(text);
        show_if(&self.error, !text.is_empty());
    }

    /// Read the font as it is now and show the first look that was not
    /// skipped, or report that there is none.
    fn load(&self, shell: &Shell) {
        self.read(shell, true);
    }

    fn read(&self, shell: &Shell, again: bool) {
        let most = self.skipped.borrow().len() + 1;
        let read = shell.of_font(|font| {
            loveletter_font::kern_check_in(font, &self.texts, most).and_then(|check| {
                let source = loveletter_font::effective_voice(font)
                    .map(|(_, source)| source)
                    .unwrap_or(VoiceSource::Plain);
                let collisions = loveletter_font::hand_collisions(font)?;
                Ok((
                    check,
                    ids::voice_line(source),
                    ids::kerning_state_line(font),
                    font.clone(),
                    ids::kerning_check_collisions_line(&collisions),
                ))
            })
        });
        let (check, voice, state, font, collisions) = match read {
            Some(Ok(read)) => read,
            Some(Err(e)) => {
                self.show_nothing("");
                self.say_error(&plain_error(tr!("Could not read the pairs to check"), &e));
                return;
            }
            // The font was closed under the sheet.
            None => {
                self.show_nothing(tr!("Open or create a font first."));
                return;
            }
        };
        let look = {
            let skipped = self.skipped.borrow();
            check
                .pairs
                .iter()
                .find(|look| {
                    !skipped
                        .iter()
                        .any(|(l, r)| *l == look.answer.left && *r == look.answer.right)
                })
                .cloned()
        };
        // Every remaining look was skipped, so they come round again.
        if look.is_none() && again && !self.skipped.borrow().is_empty() {
            self.skipped.borrow_mut().clear();
            return self.read(shell, false);
        }
        self.say_error("");
        let _ = self
            .progress
            .SetText(&ids::kerning_check_progress_line(&check));
        let _ = self.voice.SetText(&voice);
        let _ = self.state.SetText(&state);
        // The line stays, empty when no pair collides, as in the other two
        // apps; Hand Back shows only while there is a pair to hand back.
        let _ = self.collisions.SetText(&collisions);
        show_if(&self.hand_back, !collisions.is_empty());
        let Some(look) = look else {
            self.show_nothing(&ids::kerning_check_empty_line(&check));
            return;
        };
        show_if(&self.empty, false);
        show_if(&self.look_box, true);
        for control in [&self.accept, &self.skip, &self.tighter, &self.looser] {
            enable(control, true);
        }
        let _ = self
            .names
            .SetText(&format!("{} \u{b7} {}", look.left, look.right));
        let _ = self
            .measured
            .SetText(&ids::kerning_check_measured_line(&look));
        self.kerned.set(check.kerned);
        // In a font with no classes yet the sides are the pair itself.
        enable(
            &self.this_pair_only,
            look.answer.left != look.left || look.answer.right != look.right,
        );
        let kern = ids::trim_number(look.kern);
        *self.base.borrow_mut() = Some(font);
        *self.look.borrow_mut() = Some(look);
        // Each look starts with its own sides.
        let _ = self
            .this_pair_only
            .cast::<IToggleButton>()
            .and_then(|t| t.SetIsChecked(Some(false)));
        self.say_alike();
        // The field shows the kern being tried, and the look is drawn with
        // it. A field that is not on screen yet raises no TextChanged, so
        // this code draws the look itself.
        if self.field() != kern {
            let _ = self.value.SetText(&kern);
        }
        self.draw_look();
    }

    /// No look to show: `text` in its place, and nothing to accept or skip.
    fn show_nothing(&self, text: &str) {
        *self.look.borrow_mut() = None;
        *self.base.borrow_mut() = None;
        let _ = self.pair.show(None, String::new());
        let _ = self.words.show(None, String::new());
        show_if(&self.look_box, false);
        let _ = self.empty.SetText(text);
        show_if(&self.empty, !text.is_empty());
        for control in [&self.accept, &self.skip, &self.tighter, &self.looser] {
            enable(control, false);
        }
    }

    /// Show on the alike line what else the answer sets: the pairs on the
    /// look's sides, or nothing more with "This pair only" ticked.
    fn say_alike(&self) {
        let line = match self.look.borrow().as_ref() {
            Some(_) if ticked(&self.this_pair_only) => ids::kerning_check_this_pair_line(),
            Some(look) => ids::kerning_check_alike_line(look, self.kerned.get()),
            None => String::new(),
        };
        let _ = self.alike.SetText(&line);
    }

    /// The sides that the answer goes on: the look's sides, or its two
    /// glyphs for "This pair only".
    fn sides(&self, look: &CheckPair) -> (String, String) {
        if ticked(&self.this_pair_only) {
            (look.left.clone(), look.right.clone())
        } else {
            (look.answer.left.clone(), look.answer.right.clone())
        }
    }

    /// Draw the pair and its words with the kern in the field, on a copy
    /// of the font: nothing is recorded until Accept.
    fn draw_look(&self) {
        let look = self.look.borrow().clone();
        let drawn = match (look, self.base.borrow().as_ref()) {
            (Some(look), Some(base)) => {
                let mut font = base.clone();
                if let Some(value) = number(&self.field()) {
                    let (left, right) = self.sides(&look);
                    // A kern that the font refuses is simply not drawn;
                    // Accept explains why.
                    let _ = loveletter_font::apply(
                        &mut font,
                        &Op::SetKern {
                            left,
                            right,
                            value: Some(value),
                            by_hand: true,
                        },
                    );
                }
                let scene = |text: &str| {
                    text_scene(&font, &layout_text(&font, text), &SceneOptions::SHAPE).ok()
                };
                Some((
                    scene(&look.text),
                    look.text.clone(),
                    scene(&look.words.join(" ")),
                    ids::kerning_check_words_value(&look),
                ))
            }
            _ => None,
        };
        let (pair, pair_value, words, words_value) =
            drawn.unwrap_or((None, String::new(), None, String::new()));
        let _ = self.pair.show(pair, pair_value);
        let _ = self.words.show(words, words_value);
    }

    /// Move the kern being tried.
    fn nudge(&self, by: f64) {
        let Some(shown) = self.look.borrow().as_ref().map(|look| look.kern) else {
            return;
        };
        let from = number(&self.field()).unwrap_or(shown);
        let _ = self.value.SetText(&ids::trim_number(from + by));
    }

    /// Record the answer. Once the font changes, the shell has the sheet
    /// read it again, which brings the next look up.
    fn accept(&self, shell: &Shell) {
        let Some(look) = self.look.borrow().clone() else {
            return;
        };
        let Some(value) = number(&self.field()) else {
            self.say_error(tr!("Kern must be a number."));
            return;
        };
        let (left, right) = self.sides(&look);
        if let Err(text) =
            shell.set_hand_pair(&left, &right, value, tr!("Could not record the answer"))
        {
            self.say_error(&text);
        }
    }

    /// Give every colliding hand pair back to the measure, in one undo
    /// step. Once the font changes, the shell has the sheet read it again.
    fn hand_back(&self, shell: &Shell) {
        let failed = tr!("Could not hand the pairs back");
        let op = shell.of_font(|font| {
            loveletter_font::hand_collisions(font)
                .map(|collisions| loveletter_font::hand_back_ops(font, &collisions))
        });
        let outcome = match op {
            Some(Ok(Some(op))) => shell.op_execute(op, failed),
            Some(Ok(None)) | None => Ok(()),
            Some(Err(e)) => Err(plain_error(failed, &e)),
        };
        if let Err(text) = outcome {
            self.say_error(&text);
        }
    }

    /// The next look, and nothing recorded for this one.
    fn skip(&self, shell: &Shell) {
        let Some(sides) = self
            .look
            .borrow()
            .as_ref()
            .map(|look| (look.answer.left.clone(), look.answer.right.clone()))
        else {
            return;
        };
        self.skipped.borrow_mut().push(sides);
        self.load(shell);
    }
}

/// The open sheet reads the font again; the shell calls this after every
/// change.
pub fn refresh(shell: &Shell) {
    if let Some(sheet) = OPEN.with(|o| o.borrow().clone()) {
        sheet.load(shell);
    }
}

/// Run `act` on the open sheet with the shell.
fn on_sheet(act: impl Fn(&Sheet, &Shell) + 'static) -> impl Fn() + 'static {
    move || {
        if let (Some(sheet), Some(shell)) = (OPEN.with(|o| o.borrow().clone()), Shell::current()) {
            act(&sheet, &shell);
        }
    }
}

/// Font › Kerning Check…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if OPEN.with(|o| o.borrow().is_some()) {
        return;
    }
    let Some(texts) = shell.of_font(|font| loveletter_font::text_pairs(font, &Reading::MIXED))
    else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    if let Err(e) = build(&shell, texts) {
        crate::log::line(&format!("the Kerning Check sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>, texts: Vec<TextPairs>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="10" MaxWidth="540">
  <TextBlock x:Name="Progress" TextWrapping="Wrap" Opacity="0.7"/>
  <StackPanel x:Name="Look" Spacing="8">
    <ContentControl x:Name="PairHost" Height="120" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
    <TextBlock x:Name="Names" Opacity="0.7"/>
    <ContentControl x:Name="WordsHost" Height="64" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
    <StackPanel Orientation="Horizontal" Spacing="8">
      <TextBlock x:Name="KernCaption" VerticalAlignment="Center"/>
      <Button x:Name="Tighter" AllowFocusOnInteraction="False"/>
      <TextBox x:Name="Value" Width="90" TextAlignment="Center"/>
      <Button x:Name="Looser" AllowFocusOnInteraction="False"/>
    </StackPanel>
    <TextBlock x:Name="Measured" TextWrapping="Wrap"/>
    <TextBlock x:Name="Alike" TextWrapping="Wrap"/>
    <CheckBox x:Name="ThisPairOnly" AllowFocusOnInteraction="False"/>
    <TextBlock x:Name="Hint" TextWrapping="Wrap" Opacity="0.7" Style="{{ThemeResource CaptionTextBlockStyle}}"/>
  </StackPanel>
  <TextBlock x:Name="Empty" TextWrapping="Wrap" Visibility="Collapsed"/>
  <TextBlock x:Name="Voice" TextWrapping="Wrap" Opacity="0.7"/>
  <TextBlock x:Name="State" TextWrapping="Wrap" Opacity="0.7"/>
  <TextBlock x:Name="Collisions" TextWrapping="Wrap" Foreground="{{ThemeResource SystemFillColorCautionBrush}}"/>
  <TextBlock x:Name="Error" TextWrapping="Wrap" Foreground="{{ThemeResource SystemFillColorCriticalBrush}}" Visibility="Collapsed"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Accept" Style="{{ThemeResource AccentButtonStyle}}"/>
    <Button x:Name="Skip" AllowFocusOnInteraction="False"/>
    <Button x:Name="HandBack" AllowFocusOnInteraction="False" Visibility="Collapsed"/>
    <Button x:Name="Done"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Kerning Check");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::KERNING_CHECK_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let text = |name: &str, id: &str| -> Result<TextBlock> {
        let block: TextBlock = crate::markup::find(&panel, name)?;
        if !id.is_empty() {
            identify(&block, id)?;
        }
        Ok(block)
    };
    let pair = Picture::new(ids::KERNING_CHECK_PAIR, tr!("Pair"))?;
    crate::markup::find::<_, ContentControl>(&panel, "PairHost")?
        .cast::<IContentControl>()?
        .SetContent(&pair.element)?;
    let words = Picture::new(ids::KERNING_CHECK_WORDS, tr!("The pair in words"))?;
    crate::markup::find::<_, ContentControl>(&panel, "WordsHost")?
        .cast::<IContentControl>()?
        .SetContent(&words.element)?;
    text("KernCaption", "")?.SetText(tr!("Kern"))?;
    text("Hint", "")?.SetText(ids::kerning_check_hint())?;
    let value: TextBox = crate::markup::find(&panel, "Value")?;
    identify_named(&value, ids::KERNING_CHECK_VALUE, tr!("Kern value"))?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let tighter = button("Tighter", ids::KERNING_CHECK_TIGHTER, tr!("Tighter"))?;
    let looser = button("Looser", ids::KERNING_CHECK_LOOSER, tr!("Looser"))?;
    let this_pair_only: CheckBox = crate::markup::find(&panel, "ThisPairOnly")?;
    identify_named(
        &this_pair_only,
        ids::KERNING_CHECK_THIS_PAIR_ONLY,
        tr!("This pair only"),
    )?;
    this_pair_only
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("This pair only"))?)?;
    let hand_back = button(
        "HandBack",
        ids::KERNING_CHECK_HAND_BACK,
        tr!("Hand Back Colliding Pairs"),
    )?;
    AutomationProperties::SetHelpText(
        &hand_back,
        tr!("Clear the hand values of these pairs so the measure kerns them, in one undo step"),
    )?;
    let skip = button("Skip", ids::KERNING_CHECK_SKIP, tr!("Skip"))?;
    let done = button("Done", ids::KERNING_CHECK_DONE, tr!("Done"))?;
    let accept = button("Accept", ids::KERNING_CHECK_ACCEPT, tr!("Accept"))?;

    let sheet = Rc::new(Sheet {
        texts,
        skipped: RefCell::new(Vec::new()),
        look: RefCell::new(None),
        base: RefCell::new(None),
        kerned: Cell::new(false),
        typing: Cell::new(false),
        progress: text("Progress", ids::KERNING_CHECK_PROGRESS)?,
        look_box: crate::markup::find(&panel, "Look")?,
        pair,
        words,
        names: text("Names", "")?,
        value: value.clone(),
        tighter: tighter.clone(),
        looser: looser.clone(),
        measured: text("Measured", ids::KERNING_CHECK_MEASURED)?,
        alike: text("Alike", ids::KERNING_CHECK_ALIKE)?,
        this_pair_only: this_pair_only.clone(),
        voice: text("Voice", ids::KERNING_CHECK_VOICE)?,
        state: text("State", ids::KERNING_CHECK_STATE)?,
        empty: text("Empty", ids::KERNING_CHECK_EMPTY)?,
        error: text("Error", ids::KERNING_CHECK_ERROR)?,
        collisions: text("Collisions", ids::KERNING_CHECK_COLLISIONS)?,
        hand_back: hand_back.clone(),
        accept: accept.clone(),
        skip: skip.clone(),
    });
    OPEN.with(|o| *o.borrow_mut() = Some(sheet.clone()));

    let click = |b: &Button, act: Box<dyn Fn()>| -> Result<()> {
        b.cast::<IButtonBase>()?.Click(move |_, _| act())?.forget();
        Ok(())
    };
    click(
        &tighter,
        Box::new(on_sheet(|s, _| s.nudge(-ids::KERNING_CHECK_STEP))),
    )?;
    click(
        &looser,
        Box::new(on_sheet(|s, _| s.nudge(ids::KERNING_CHECK_STEP))),
    )?;
    click(&accept, Box::new(on_sheet(|s, shell| s.accept(shell))))?;
    click(&skip, Box::new(on_sheet(|s, shell| s.skip(shell))))?;
    click(
        &hand_back,
        Box::new(on_sheet(|s, shell| s.hand_back(shell))),
    )?;
    let closing = dialog.clone();
    click(
        &done,
        Box::new(move || {
            let _ = closing.Hide();
        }),
    )?;
    let toggled = on_sheet(|s, _| {
        s.say_alike();
        s.draw_look();
    });
    this_pair_only
        .cast::<IButtonBase>()?
        .Click(move |_, _| toggled())?
        .forget();
    let typed = on_sheet(|s, _| s.draw_look());
    value.TextChanged(move |_, _| typed())?.forget();
    // Return in the number field keeps the kern, as Accept does.
    let entered = on_sheet(|s, shell| s.accept(shell));
    value
        .cast::<IUIElement>()?
        .KeyDown(move |_, args| {
            if let Some(args) = args.as_ref()
                && args.Key().ok() == Some(VirtualKey::Enter)
            {
                let _ = args.SetHandled(true);
                entered();
            }
        })?
        .forget();
    let focused = sheet.clone();
    value
        .cast::<IUIElement>()?
        .GotFocus(move |_, _| focused.typing.set(true))?
        .forget();
    let unfocused = sheet.clone();
    value
        .cast::<IUIElement>()?
        .LostFocus(move |_, _| unfocused.typing.set(false))?
        .forget();
    // Left and Right move the kern while the number is not being typed.
    for (key, by) in [
        (VirtualKey::Left, -ids::KERNING_CHECK_STEP),
        (VirtualKey::Right, ids::KERNING_CHECK_STEP),
    ] {
        let accelerator = KeyboardAccelerator::new()?;
        accelerator.SetKey(key)?;
        accelerator.SetModifiers(VirtualKeyModifiers::None)?;
        accelerator
            .Invoked(move |_, args| {
                let Some(args) = args.as_ref() else {
                    return;
                };
                let sheet = OPEN.with(|o| o.borrow().clone());
                match sheet {
                    Some(sheet) if !sheet.typing.get() && sheet.look.borrow().is_some() => {
                        sheet.nudge(by);
                        let _ = args.SetHandled(true);
                    }
                    _ => {
                        let _ = args.SetHandled(false);
                    }
                }
            })?
            .forget();
        panel
            .cast::<IUIElement>()?
            .KeyboardAccelerators()?
            .Append(&accelerator)?;
    }
    panel
        .cast::<IUIElement>()?
        .SetKeyboardAcceleratorPlacementMode(KeyboardAcceleratorPlacementMode::Hidden)?;

    dialog
        .Closed(|_, _| {
            OPEN.with(|o| o.borrow_mut().take());
        })?
        .forget();
    // The focus starts on Accept, not on the number field, so that the
    // arrow keys move the kern while the person watches the words.
    let first = accept.clone();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &first.cast::<UIElement>()?)?;
    sheet.load(shell);
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
