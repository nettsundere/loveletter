//! Where the main window's preview stands. While the preview sets a line,
//! it is the strip under the preview's row, above the glyphs. While it sets
//! a column (the Vertical box), it stands in a pane at the window's right
//! edge, as tall as the window, and the rows and the glyphs keep the room on
//! the left. A person drags the divider at the pane's left edge to make it
//! wider or narrower, or gives it the keyboard (Tab) and presses the Left
//! and Right arrows (with Shift, in larger steps). The app keeps the width that the person leaves the
//! pane at in the settings file, as the other two apps do. Until the person
//! drags it, the pane is as wide as its column needs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::Settings;
use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::identify;

/// The room between the pane's drawing and its edges, and the caption's
/// room under it, in pixels.
const PADDING: f64 = 16.0;
const CAPTION_ROOM: f64 = 48.0;
/// How far an arrow key moves the divider, in pixels, and with Shift.
const KEY_STEP: f64 = 16.0;
const SHIFT_KEY_STEP: f64 = 64.0;

/// The pane and the preview that moves between the two places.
#[derive(Debug)]
pub struct PreviewPlace {
    /// The strip's host, in the left part.
    strip: Grid,
    /// The column at the right of the main content, and the pane in it.
    slot: Grid,
    pane: UserControl,
    /// Where the drawing goes in the pane, and the caption under it.
    host: Grid,
    pub pairs: TextBlock,
    /// The drawing that moves between the two.
    preview: UserControl,
    column: Cell<bool>,
    /// Set when the pane opens, until the column it shows has given the
    /// pane its width.
    fit_pending: Cell<bool>,
    /// While the divider is dragged: where the pointer was pressed, and the
    /// pane's width then.
    drag: Cell<Option<(f64, f64)>>,
    /// The divider's value: the pane's width, as a screen reader reads it.
    width_text: Rc<RefCell<String>>,
    /// The window's content, which stays where it is while the pane
    /// widens: the pointer is read against it, and the pane is as tall.
    window_content: UIElement,
}

impl PreviewPlace {
    /// The pane for the slot `slot` of the main content, from its markup
    /// parts: `strip` holds the preview while it sets a line, `content` is
    /// the pane's content, with its `host` and its caption `pairs`, and
    /// `line` in `divider_slot` is the edge that a person drags.
    /// `window_content` is the window's content.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window_content: UIElement,
        strip: Grid,
        slot: Grid,
        content: Grid,
        host: Grid,
        pairs: TextBlock,
        divider_slot: Grid,
        line: Border,
        preview: UserControl,
    ) -> Result<Rc<PreviewPlace>> {
        identify(&pairs, ids::PREVIEW_VERTICAL_PAIRS)?;
        // A panel has no automation peer, so the pane is a control that
        // holds the content and carries the identifier and the name.
        slot.cast::<IPanel>()?.Children()?.Clear()?;
        let pane =
            crate::picture::pane(ids::PREVIEW_PANE, tr!("Vertical preview"), &content.cast()?)?;
        slot.cast::<IPanel>()?.Children()?.Append(&pane)?;
        let width_text = Rc::new(RefCell::new(String::new()));
        divider_slot.cast::<IPanel>()?.Children()?.Clear()?;
        let divider = crate::picture::divider(
            tr!("Width of the vertical preview"),
            width_text.clone(),
            &line.cast()?,
        )?;
        crate::identify::help(
            &divider,
            tr!("Drag, or press the Left and Right arrows, to make the pane wider or narrower"),
        )?;
        divider_slot
            .cast::<IPanel>()?
            .Children()?
            .Append(&divider)?;
        let place = Rc::new(PreviewPlace {
            strip,
            slot,
            pane,
            host,
            pairs,
            preview,
            column: Cell::new(false),
            fit_pending: Cell::new(false),
            drag: Cell::new(None),
            width_text,
            window_content,
        });
        place.follow_divider(&divider)?;
        Ok(place)
    }

    /// Whether the preview sets a column now.
    pub fn is_column(&self) -> bool {
        self.column.get()
    }

    /// Show the preview as a column in the pane (`true`) or as a line in the
    /// strip (`false`). Nothing moves when it is already there. The pane
    /// takes its width from the first column that it shows ([`Self::fit`]).
    pub fn show_column(&self, column: bool) -> Result<()> {
        if self.column.replace(column) == column {
            return Ok(());
        }
        let strip = self.strip.cast::<IPanel>()?.Children()?;
        let host = self.host.cast::<IPanel>()?.Children()?;
        strip.Clear()?;
        host.Clear()?;
        if column {
            host.Append(&self.preview)?;
            self.fit_pending.set(true);
            // Until the column is drawn, the pane is as wide as a column
            // of nothing.
            self.set_width(self.width_for(None))?;
        } else {
            strip.Append(&self.preview)?;
        }
        self.strip.cast::<IUIElement>()?.SetVisibility(if column {
            Visibility::Collapsed
        } else {
            Visibility::Visible
        })?;
        self.slot.cast::<IUIElement>()?.SetVisibility(if column {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        })
    }

    /// How wide the pane is, with its margins, while it is shown; else 0.
    pub fn room(&self) -> f64 {
        if !self.column.get() {
            return 0.0;
        }
        let width = self
            .pane
            .cast::<IFrameworkElement>()
            .and_then(|f| f.Width())
            .unwrap_or(0.0);
        let margin = self
            .slot
            .cast::<IFrameworkElement>()
            .and_then(|f| f.Margin())
            .map_or(0.0, |m| m.left + m.right);
        width + margin
    }

    /// Give the pane the width that `scene`, the column it shows, needs,
    /// once after the pane opens.
    pub fn fit(&self, scene: Option<&Scene>) {
        if self.fit_pending.replace(false) {
            let _ = self.set_width(self.width_for(scene));
        }
    }

    fn set_width(&self, width: f64) -> Result<()> {
        *self.width_text.borrow_mut() = format!("{}", width.round());
        self.pane.cast::<IFrameworkElement>()?.SetWidth(width)
    }

    /// The pane's width now.
    fn width(&self) -> f64 {
        self.pane
            .cast::<IFrameworkElement>()
            .and_then(|f| f.Width())
            .unwrap_or(ids::PREVIEW_PANE_MIN_WIDTH)
    }

    /// Keep the width that the person left the pane at.
    fn keep_width(&self) {
        let width = self.width().round() as u32;
        let _ = Settings::update(|s| s.preview_pane_width = Some(width));
    }

    /// The width that the person left the pane at, or else the width that
    /// draws the column as tall as the pane.
    fn width_for(&self, scene: Option<&Scene>) -> f64 {
        if let Some(kept) = Settings::load().preview_pane_width {
            return f64::from(kept).max(ids::PREVIEW_PANE_MIN_WIDTH);
        }
        let height = self
            .window_content
            .cast::<IFrameworkElement>()
            .and_then(|p| p.ActualHeight())
            .unwrap_or(600.0)
            - CAPTION_ROOM;
        let (ink_width, ink_height) = scene.map_or((0.0, 0.0), |scene| {
            let ink = loveletter_render::ink_frame(scene);
            (ink.width(), ink.height())
        });
        ids::column_pane_width(ink_width, ink_height, height, PADDING)
    }

    /// A press on the divider takes the pointer; a drag makes the pane
    /// wider or narrower; the release keeps the width in the settings file.
    fn follow_divider(self: &Rc<Self>, divider: &UserControl) -> Result<()> {
        // The pointer is read against the window's content, which stays
        // where it is while the pane widens; the pane itself moves under it.
        let content = self.window_content.clone();
        let at = move |args: &PointerRoutedEventArgs| -> Option<f64> {
            let p = args.GetCurrentPoint(&content).ok()?.Position().ok()?;
            Some(f64::from(p.x))
        };
        let element = divider.cast::<IUIElement>()?;
        // The arrow keys: Left widens the pane, as a drag to the left does.
        let weak = Rc::downgrade(self);
        element
            .KeyDown(move |_, args| {
                let (Some(place), Some(args)) = (weak.upgrade(), args.as_ref()) else {
                    return;
                };
                let shift = InputKeyboardSource::GetKeyStateForCurrentThread(VirtualKey::Shift)
                    .is_ok_and(|s| (s.0 & CoreVirtualKeyStates::Down.0) != 0);
                let step = if shift { SHIFT_KEY_STEP } else { KEY_STEP };
                let by = match args.Key() {
                    Ok(VirtualKey::Left) => step,
                    Ok(VirtualKey::Right) => -step,
                    _ => return,
                };
                let _ = place.set_width((place.width() + by).max(ids::PREVIEW_PANE_MIN_WIDTH));
                place.keep_width();
                let _ = args.SetHandled(true);
            })?
            .forget();
        let weak = Rc::downgrade(self);
        let pressed_at = at.clone();
        let pressed_on = element.clone();
        element
            .PointerPressed(move |_, args| {
                let (Some(place), Some(args)) = (weak.upgrade(), args.as_ref()) else {
                    return;
                };
                let (Some(x), Ok(width)) = (
                    pressed_at(args),
                    place
                        .pane
                        .cast::<IFrameworkElement>()
                        .and_then(|f| f.Width()),
                ) else {
                    return;
                };
                place.drag.set(Some((x, width)));
                if let Ok(pointer) = args.Pointer() {
                    let _ = pressed_on.CapturePointer(&pointer);
                }
                let _ = args.SetHandled(true);
            })?
            .forget();
        let weak = Rc::downgrade(self);
        let moved_at = at.clone();
        element
            .PointerMoved(move |_, args| {
                let (Some(place), Some(args)) = (weak.upgrade(), args.as_ref()) else {
                    return;
                };
                if let (Some((from, width)), Some(x)) = (place.drag.get(), moved_at(args)) {
                    let _ = place.set_width((width - (x - from)).max(ids::PREVIEW_PANE_MIN_WIDTH));
                }
            })?
            .forget();
        let weak = Rc::downgrade(self);
        let released_on = element.clone();
        element
            .PointerReleased(move |_, _| {
                let Some(place) = weak.upgrade() else {
                    return;
                };
                let _ = released_on.ReleasePointerCaptures();
                if place.drag.take().is_none() {
                    return;
                }
                place.keep_width();
            })?
            .forget();
        Ok(())
    }
}
