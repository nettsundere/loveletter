//! Where the main window's preview stands. While the preview sets a line,
//! it is the strip under the preview's row, above the glyphs. While it sets
//! a column (the Vertical box), it stands in a pane at the window's right
//! edge, as tall as the window, and the rows and the glyphs keep the room on
//! the left. The window's content is a split view, so a person can drag the
//! pane's divider. The app keeps the width that the person leaves the pane
//! at in the settings file. Until the person drags it, the pane is as wide
//! as its column needs.

use std::cell::{Cell, RefCell};

use loveletter_font::Settings;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSLayoutConstraint, NSLayoutPriority, NSScrollView,
    NSSplitView, NSSplitViewDividerStyle, NSStackView, NSTextField, NSView, NSWindow,
    NSWindowOrderingMode,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSRect, NSSize, NSString};

use crate::auto_layout;
use crate::preview::{AxisSliders, PreviewView};

/// How tall the strip is while the preview sets a line.
pub const LINE_HEIGHT: f64 = 96.0;
/// The room between the window's edge and the controls in it.
const MARGIN: f64 = 16.0;
/// Room for the caption under the column: two lines of small text and the
/// gap above them.
const CAPTION_ROOM: f64 = 40.0;
/// The left part gives up width to a resized window before the pane does.
const MAIN_HOLDS: NSLayoutPriority = 250.0;
const PANE_HOLDS: NSLayoutPriority = 260.0;

/// The pane's width, as the app last knew it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    /// The app has just placed the pane, and AppKit may still settle its
    /// width. The next look takes the width as it is.
    Settling,
    /// The width that the app placed or saved. A different width on a later
    /// look means that the person dragged the divider.
    Width(u32),
}

/// The views that move between the two places, and the constraints that
/// hold them in the current place.
#[derive(Debug)]
pub struct PreviewPlace {
    window: Retained<NSWindow>,
    split: Retained<NSSplitView>,
    /// The left part: the rows, the glyphs and the status line.
    main: Retained<NSView>,
    /// The pane at the right edge, in the split view only while the
    /// preview sets a column.
    pane: Retained<NSView>,
    preview: Retained<PreviewView>,
    caption: Retained<NSTextField>,
    /// The preview's row: the text, Features, Vertical and the master.
    row: Retained<NSStackView>,
    sliders: Retained<AxisSliders>,
    scroll: Retained<NSScrollView>,
    /// The sliders' height while the preview sets a column: one row per axis.
    sliders_height: Retained<NSLayoutConstraint>,
    /// The constraints of the current place.
    placed: RefCell<Vec<Retained<NSLayoutConstraint>>>,
    column: Cell<bool>,
    /// The smallest size that the left part needs.
    main_min: Cell<NSSize>,
    kept: Cell<Kept>,
}

/// The window's content: a split view, and its first part, which the caller
/// fills with the rows, the grid and the status line.
pub fn split_content(
    mtm: MainThreadMarker,
    window: &NSWindow,
) -> (Retained<NSSplitView>, Retained<NSView>) {
    let frame = window
        .contentView()
        .map(|c| c.frame())
        .unwrap_or(NSRect::ZERO);
    let split = NSSplitView::initWithFrame(NSSplitView::alloc(mtm), frame);
    split.setVertical(true);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    let main = NSView::initWithFrame(NSView::alloc(mtm), frame);
    split.addArrangedSubview(&main);
    split.setHoldingPriority_forSubviewAtIndex(MAIN_HOLDS, 0);
    window.setContentView(Some(&split));
    (split, main)
}

impl PreviewPlace {
    /// Take the views that the window was built with, put the caption into
    /// the pane, and place the preview as a line. `split` and `main` are
    /// what [`split_content`] made, and `main` holds `row`, `sliders` and
    /// `scroll`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mtm: MainThreadMarker,
        window: &NSWindow,
        split: &NSSplitView,
        main: &NSView,
        row: &NSStackView,
        preview: &PreviewView,
        sliders: &AxisSliders,
        scroll: &NSScrollView,
        caption: &NSTextField,
    ) -> Self {
        let pane = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        pane.setAccessibilityElement(true);
        // SAFETY: a constant string exported by AppKit, valid for the process lifetime.
        pane.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        pane.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PREVIEW_PANE)));
        pane.setAccessibilityLabel(Some(&NSString::from_str(tr!("Vertical preview"))));
        pane.addSubview(caption);
        // The caption wraps in a narrow pane rather than widen it.
        caption.setContentCompressionResistancePriority_forOrientation(
            auto_layout::STRETCHES,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        let gap = auto_layout::SPACING;
        auto_layout::activate(&[
            caption
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&pane.leadingAnchor(), gap),
            caption
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&pane.trailingAnchor(), -gap),
            caption
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&pane.bottomAnchor(), -MARGIN),
            pane.widthAnchor()
                .constraintGreaterThanOrEqualToConstant(ids::PREVIEW_PANE_MIN_WIDTH),
        ]);
        let sliders_height = sliders.heightAnchor().constraintEqualToConstant(0.0);
        let place = Self {
            window: window.retain(),
            split: split.retain(),
            main: main.retain(),
            pane,
            preview: preview.retain(),
            caption: caption.retain(),
            row: row.retain(),
            sliders: sliders.retain(),
            scroll: scroll.retain(),
            sliders_height,
            placed: RefCell::new(Vec::new()),
            column: Cell::new(false),
            main_min: Cell::new(NSSize::new(0.0, 0.0)),
            kept: Cell::new(Kept::Settling),
        };
        place.place_line();
        place
    }

    /// The window's smallest size is the one that the left part needs, and
    /// the pane's narrowest width beside it while the pane shows. Called
    /// once the window is built, when AppKit can work the size out.
    pub fn settle_min_size(&self) {
        self.main.layoutSubtreeIfNeeded();
        self.main_min.set(self.main.fittingSize());
        self.window.setContentMinSize(self.min_size());
    }

    fn min_size(&self) -> NSSize {
        let main = self.main_min.get();
        if self.column.get() {
            NSSize::new(
                main.width + self.split.dividerThickness() + ids::PREVIEW_PANE_MIN_WIDTH,
                main.height,
            )
        } else {
            main
        }
    }

    /// Show the preview as a column in the pane (`true`) or as a line in the
    /// strip (`false`). Nothing moves when it is already there.
    pub fn show_column(&self, column: bool) {
        if self.column.get() == column {
            return;
        }
        self.unplace();
        self.column.set(column);
        if column {
            self.place_column();
        } else {
            self.place_line();
        }
        self.window.setContentMinSize(self.min_size());
    }

    /// The sliders' height follows the font's axes while the preview sets a
    /// column. Called after the sliders are built again.
    pub fn fit_sliders(&self) {
        self.sliders_height
            .setConstant(AxisSliders::height_for(self.sliders.rows()));
    }

    /// The pane's name in the language in effect.
    pub fn recaption(&self) {
        self.pane
            .setAccessibilityLabel(Some(&NSString::from_str(tr!("Vertical preview"))));
    }

    /// Keep the width that the person dragged the pane to. Called on every
    /// tick: a drag sends nothing that says when it ends, and one write after
    /// it is enough.
    pub fn keep_dragged_width(&self) {
        if !self.column.get() {
            return;
        }
        let width = self.pane.frame().size.width.round().max(0.0) as u32;
        match self.kept.get() {
            Kept::Width(kept) if kept == width => {}
            Kept::Settling => self.kept.set(Kept::Width(width)),
            Kept::Width(_) => {
                self.kept.set(Kept::Width(width));
                // The width is a convenience. A settings file that cannot be
                // written costs only the next session's fit.
                let _ = Settings::update(|s| s.preview_pane_width = Some(width));
            }
        }
    }

    fn unplace(&self) {
        let placed = std::mem::take(&mut *self.placed.borrow_mut());
        let refs: Vec<&NSLayoutConstraint> = placed.iter().map(|c| &**c).collect();
        NSLayoutConstraint::deactivateConstraints(&NSArray::from_slice(&refs));
        self.preview.removeFromSuperview();
    }

    fn place(&self, constraints: Vec<Retained<NSLayoutConstraint>>) {
        auto_layout::activate(&constraints);
        *self.placed.borrow_mut() = constraints;
    }

    /// The strip under the preview's row, the sliders beside it, and the
    /// glyphs under both.
    fn place_line(&self) {
        let gap = auto_layout::SPACING;
        self.split.removeArrangedSubview(&self.pane);
        self.pane.removeFromSuperview();
        // After the row in the window's reading order, which Tab follows.
        self.main.addSubview_positioned_relativeTo(
            &self.preview,
            NSWindowOrderingMode::Above,
            Some(&self.row),
        );
        let (main, preview, sliders) = (&self.main, &self.preview, &self.sliders);
        self.place(vec![
            preview
                .topAnchor()
                .constraintEqualToAnchor_constant(&self.row.bottomAnchor(), gap),
            preview
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&main.leadingAnchor(), MARGIN),
            preview
                .heightAnchor()
                .constraintEqualToConstant(LINE_HEIGHT),
            preview
                .widthAnchor()
                .constraintGreaterThanOrEqualToConstant(160.0),
            sliders
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&preview.trailingAnchor(), gap),
            sliders
                .topAnchor()
                .constraintEqualToAnchor(&preview.topAnchor()),
            sliders
                .heightAnchor()
                .constraintEqualToConstant(LINE_HEIGHT),
            self.scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&preview.bottomAnchor(), MARGIN),
        ]);
    }

    /// The pane at the right edge, the preview over its caption, and the
    /// sliders under the preview's row, against the pane.
    fn place_column(&self) {
        let gap = auto_layout::SPACING;
        let width = self.pane_width();
        self.make_room(width);
        self.pane.addSubview_positioned_relativeTo(
            &self.preview,
            NSWindowOrderingMode::Below,
            Some(&self.caption),
        );
        self.split.addArrangedSubview(&self.pane);
        self.split
            .setHoldingPriority_forSubviewAtIndex(PANE_HOLDS, 1);
        self.fit_sliders();
        let (main, pane, preview, sliders) = (&self.main, &self.pane, &self.preview, &self.sliders);
        self.place(vec![
            preview
                .topAnchor()
                .constraintEqualToAnchor_constant(&pane.topAnchor(), MARGIN),
            preview
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&pane.leadingAnchor(), gap),
            preview
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&pane.trailingAnchor(), -gap),
            self.caption
                .topAnchor()
                .constraintEqualToAnchor_constant(&preview.bottomAnchor(), gap),
            sliders
                .topAnchor()
                .constraintEqualToAnchor_constant(&self.row.bottomAnchor(), gap),
            sliders
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&main.leadingAnchor(), MARGIN),
            self.sliders_height.clone(),
            self.scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&sliders.bottomAnchor(), gap),
        ]);
        self.split.adjustSubviews();
        self.split.layoutSubtreeIfNeeded();
        let total = self.split.frame().size.width;
        self.split
            .setPosition_ofDividerAtIndex(total - width - self.split.dividerThickness(), 0);
        self.kept.set(Kept::Settling);
    }

    /// The width that the person left the pane at, or else the width that
    /// draws the column as tall as the pane.
    fn pane_width(&self) -> f64 {
        if let Some(kept) = Settings::load().preview_pane_width {
            return f64::from(kept).max(ids::PREVIEW_PANE_MIN_WIDTH);
        }
        let height = self.split.frame().size.height - 2.0 * MARGIN - CAPTION_ROOM;
        let (ink_width, ink_height) = self.preview.ink_size().unwrap_or((0.0, 0.0));
        ids::column_pane_width(ink_width, ink_height, height, crate::cell::PADDING)
            + 2.0 * auto_layout::SPACING
    }

    /// Widen the window when the left part and the pane do not both fit,
    /// keeping it on its screen.
    fn make_room(&self, width: f64) {
        let needed = self.main_min.get().width + self.split.dividerThickness() + width;
        let mut frame = self.window.frame();
        let short = needed - self.window.contentRectForFrameRect(frame).size.width;
        if short <= 0.0 {
            return;
        }
        frame.size.width += short;
        if let Some(screen) = self.window.screen() {
            let visible = screen.visibleFrame();
            let right = visible.origin.x + visible.size.width;
            if frame.origin.x + frame.size.width > right {
                frame.origin.x = (right - frame.size.width).max(visible.origin.x);
            }
        }
        self.window.setFrame_display(frame, true);
    }
}
