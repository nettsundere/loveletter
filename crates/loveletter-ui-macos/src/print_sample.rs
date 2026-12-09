//! File › Print Sample Page…: the pages that `print sample` sets, handed to
//! the system's print dialog, so the person prints on any printer that the
//! Mac knows.
//!
//! The pages of both settings (lines and columns) are drawn off the main
//! thread before the dialog opens, for every style of the family. The
//! dialog's Sample Page part then switches between the settings, and
//! between all styles and one, at once, and its preview follows. The pages
//! are the same PNG pages that the CLI writes, drawn at 300 dpi for the
//! paper that the print settings name. When the person chooses another
//! paper in the dialog, the pages are set again for it off the main thread,
//! as `print sample --paper` sets them, and the summary says so meanwhile.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use loveletter_font::{Font, Result};
use loveletter_format::UfoStore;
use loveletter_render::{Paper, SampleRequest, SampleStyle, sample_pages};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSCompositingOperation, NSImage, NSPopUpButton, NSPrintInfo,
    NSPrintPanelAccessorizing, NSPrintPanelAccessorySummaryItemDescriptionKey,
    NSPrintPanelAccessorySummaryItemNameKey, NSPrintPanelAccessorySummaryKey, NSTextField, NSView,
    NSViewController,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSData, NSDictionary, NSInteger, NSPoint, NSRange, NSRect, NSSet,
    NSSize, NSString, ns_string,
};

/// The pages of one setting, as PNG files, each with its style, and what
/// `print sample` notes about them.
#[derive(Debug, Clone)]
pub struct Pages {
    pub pngs: Vec<(String, Vec<u8>)>,
    pub note: Option<String>,
}

/// The font that the pages show, kept so that the dialog can set them again
/// for another paper.
#[derive(Debug)]
pub struct Source {
    pub store: UfoStore,
    pub font: Font,
}

/// Both settings' pages for one paper, ready for the dialog.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub source: Arc<Source>,
    pub paper: Paper,
    pub title: String,
    /// The family's styles, first style first.
    pub styles: Vec<String>,
    pub lines: Pages,
    pub columns: Pages,
}

/// Set every style of the family on `paper`, in lines and in columns, as
/// `print sample` does. Runs off the main thread. The dialog's style choice
/// then picks a style's pages from these.
pub fn prepare(source: Arc<Source>, paper: Paper) -> Result<Prepared> {
    let (store, font) = (&source.store, &source.font);
    let family = loveletter_format::proof_family(store, font, false)?;
    let styles: Vec<SampleStyle<'_>> = family
        .styles
        .iter()
        .map(|(name, font)| SampleStyle { name, font })
        .collect();
    let sizes = loveletter_font::sample_page::DEFAULT_SIZES;
    let make = |vertical: bool| -> Result<Pages> {
        let set = sample_pages(&SampleRequest {
            family: &font.info.family,
            styles: &styles,
            sizes: &sizes,
            paper: &paper,
            vertical,
        })?;
        let pngs = set.pngs()?;
        Ok(Pages {
            pngs: set
                .pages
                .iter()
                .map(|p| p.style.clone())
                .zip(pngs)
                .collect(),
            note: set.styles.iter().find_map(|s| s.phrases.note.clone()),
        })
    };
    Ok(Prepared {
        title: format!("{} sample page", font.info.family),
        styles: family.styles.iter().map(|(name, _)| name.clone()).collect(),
        lines: make(false)?,
        columns: make(true)?,
        paper: paper.clone(),
        source: source.clone(),
    })
}

/// Set the pages again on another thread, for the paper that the person
/// chose in the dialog.
fn prepare_off_main(source: Arc<Source>, paper: Paper) -> Receiver<Result<Prepared>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(prepare(source, paper));
    });
    rx
}

fn stopped() -> loveletter_font::Error {
    loveletter_font::Error::new(
        loveletter_font::ErrorCode::Internal,
        tr!("the sample page stopped without a result"),
    )
}

/// The paper as the dialog's summary names it.
pub fn paper_name(paper: &Paper) -> String {
    match paper.name.as_str() {
        "a4" => "A4".to_owned(),
        "letter" => "US Letter".to_owned(),
        _ => format!("{:.0} × {:.0} mm", paper.width_mm, paper.height_mm),
    }
}

#[derive(Debug, Default)]
pub struct PageViewIvars {
    pages: RefCell<Vec<Retained<NSImage>>>,
    /// One page's size, in points.
    page: Cell<(f64, f64)>,
    /// The Sample Page part, which checks the paper before the pages are
    /// counted.
    accessory: RefCell<Option<Weak<SampleAccessory>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling the
    // designated initialiser, which `new` does; no Drop impl.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = PageViewIvars]
    #[derive(Debug)]
    pub struct SamplePageView;

    impl SamplePageView {
        /// The pages stand one under another, the first at the top.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// The view says where each page is, so the print operation takes
        /// the pages as they are drawn.
        #[unsafe(method(knowsPageRange:))]
        fn knows_page_range(&self, range: *mut NSRange) -> bool {
            let accessory = self.ivars().accessory.borrow().as_ref().and_then(Weak::load);
            if let Some(accessory) = accessory {
                accessory.before_counting_pages();
            }
            let count = self.ivars().pages.borrow().len().max(1);
            if !range.is_null() {
                // SAFETY: AppKit passes a valid pointer to a range for the
                // view to fill in.
                unsafe { *range = NSRange::new(1, count) };
            }
            true
        }

        #[unsafe(method(rectForPage:))]
        fn rect_for_page(&self, page: NSInteger) -> NSRect {
            let (w, h) = self.ivars().page.get();
            let index = (page.max(1) - 1) as f64;
            NSRect::new(NSPoint::new(0.0, index * h), NSSize::new(w, h))
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let (w, h) = self.ivars().page.get();
            NSColor::whiteColor().setFill();
            objc2_app_kit::NSRectFill(dirty);
            for (i, image) in self.ivars().pages.borrow().iter().enumerate() {
                let rect = NSRect::new(NSPoint::new(0.0, i as f64 * h), NSSize::new(w, h));
                let top = rect.origin.y;
                let bottom = top + h;
                if bottom < dirty.origin.y || top > dirty.origin.y + dirty.size.height {
                    continue;
                }
                // SAFETY: a nil hints dictionary is allowed; the rects are
                // plain values.
                unsafe {
                    image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                        rect,
                        NSRect::ZERO,
                        NSCompositingOperation::SourceOver,
                        1.0,
                        true,
                        None,
                    );
                }
            }
        }
    }
);

impl SamplePageView {
    pub fn new(mtm: MainThreadMarker, paper: &Paper) -> Retained<Self> {
        let (w, h) = paper.points();
        let this = Self::alloc(mtm).set_ivars(PageViewIvars {
            pages: RefCell::new(Vec::new()),
            page: Cell::new((w, h)),
            accessory: RefCell::new(None),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h));
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    /// Show these pages, as PNG files, each the size of `paper`.
    fn show(&self, paper: &Paper, pngs: &[&[u8]]) {
        self.ivars().page.set(paper.points());
        let (w, h) = self.ivars().page.get();
        let images: Vec<Retained<NSImage>> = pngs
            .iter()
            .filter_map(|png| {
                let data = NSData::with_bytes(png);
                let image = NSImage::initWithData(NSImage::alloc(), &data)?;
                image.setSize(NSSize::new(w, h));
                Some(image)
            })
            .collect();
        let count = images.len().max(1) as f64;
        *self.ivars().pages.borrow_mut() = images;
        self.setFrameSize(NSSize::new(w, h * count));
        self.setNeedsDisplay(true);
    }
}

#[derive(Debug)]
pub struct AccessoryIvars {
    prepared: RefCell<Prepared>,
    /// The pages being set for another paper that the person chose.
    pending: RefCell<Option<(Paper, Receiver<Result<Prepared>>)>>,
    /// A paper that the pages could not be set for, so that it is not
    /// tried again on every tick.
    refused: RefCell<Option<Paper>>,
    /// Counts the times that the pages were set for another paper; the
    /// dialog watches it.
    paper_changes: Cell<NSInteger>,
    vertical: Cell<bool>,
    /// The one style that the pages set, by its place among the family's
    /// styles, or `None` for every style.
    style: Cell<Option<usize>>,
    pages: Retained<SamplePageView>,
    setting: RefCell<Option<Retained<NSPopUpButton>>>,
    style_choice: RefCell<Option<Retained<NSPopUpButton>>>,
    summary: RefCell<Option<Retained<NSTextField>>>,
    note: RefCell<Option<Retained<NSTextField>>>,
}

define_class!(
    // SAFETY: NSViewController's designated initialiser is called in `new`;
    // no Drop impl.
    #[unsafe(super(NSViewController, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = AccessoryIvars]
    #[derive(Debug)]
    pub struct SampleAccessory;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for SampleAccessory {}

    // SAFETY: both methods return what the protocol declares.
    unsafe impl NSPrintPanelAccessorizing for SampleAccessory {
        #[unsafe(method_id(localizedSummaryItems))]
        fn localized_summary_items(
            &self,
        ) -> Retained<NSArray<NSDictionary<NSPrintPanelAccessorySummaryKey, NSString>>> {
            // SAFETY: constant strings exported by AppKit.
            let keys = unsafe {
                [
                    NSPrintPanelAccessorySummaryItemNameKey,
                    NSPrintPanelAccessorySummaryItemDescriptionKey,
                ]
            };
            let name = NSString::from_str(tr!("Sample Page"));
            let described = NSString::from_str(&self.summary());
            let item = NSDictionary::from_slices(&keys, &[&*name, &*described]);
            NSArray::from_retained_slice(&[item])
        }

        #[unsafe(method_id(keyPathsForValuesAffectingPreview))]
        fn key_paths_for_values_affecting_preview(&self) -> Retained<NSSet<NSString>> {
            NSSet::from_slice(&[
                ns_string!("vertical"),
                ns_string!("chosenStyle"),
                ns_string!("paperChanges"),
            ])
        }
    }

    impl SampleAccessory {
        /// Whether the phrases are set in columns. The dialog watches it and
        /// draws its preview again when it changes.
        #[unsafe(method(vertical))]
        fn vertical_value(&self) -> bool {
            self.ivars().vertical.get()
        }

        /// The place of the one style that the pages set among the
        /// family's styles, or -1 for every style. The dialog watches it
        /// too.
        #[unsafe(method(chosenStyle))]
        fn chosen_style_value(&self) -> NSInteger {
            self.ivars()
                .style
                .get()
                .map_or(-1, |i| i as NSInteger)
        }

        /// How many times the pages were set for another paper. The dialog
        /// watches it too.
        #[unsafe(method(paperChanges))]
        fn paper_changes_value(&self) -> NSInteger {
            self.ivars().paper_changes.get()
        }

        #[unsafe(method(styleChanged:))]
        fn style_changed(&self, _sender: Option<&AnyObject>) {
            let picked = self
                .ivars()
                .style_choice
                .borrow()
                .as_ref()
                .map_or(0, |p| p.indexOfSelectedItem());
            // The first item is every style; the styles follow it.
            let style = usize::try_from(picked - 1).ok();
            self.set_style(style);
        }

        #[unsafe(method(settingChanged:))]
        fn setting_changed(&self, _sender: Option<&AnyObject>) {
            let picked = self
                .ivars()
                .setting
                .borrow()
                .as_ref()
                .map_or(0, |p| p.indexOfSelectedItem());
            self.set_vertical(picked == 1);
        }
    }
);

impl SampleAccessory {
    pub fn new(
        mtm: MainThreadMarker,
        prepared: Prepared,
        pages: Retained<SamplePageView>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AccessoryIvars {
            prepared: RefCell::new(prepared),
            pending: RefCell::new(None),
            refused: RefCell::new(None),
            paper_changes: Cell::new(0),
            vertical: Cell::new(false),
            style: Cell::new(None),
            pages,
            setting: RefCell::new(None),
            style_choice: RefCell::new(None),
            summary: RefCell::new(None),
            note: RefCell::new(None),
        });
        // SAFETY: `initWithNibName:bundle:` with no nib is NSViewController's
        // designated initialiser for a controller that makes its own view.
        let this: Retained<Self> = unsafe {
            msg_send![super(this), initWithNibName: None::<&NSString>, bundle: None::<&objc2_foundation::NSBundle>]
        };
        *this.ivars().pages.ivars().accessory.borrow_mut() = Some(Weak::from_retained(&this));
        this.build_view(mtm);
        this.show_pages();
        this.show_summary();
        this
    }

    /// The Sample Page part: Lines or Columns, every style or one, how many
    /// pages that prints, and what `print sample` notes about it.
    fn build_view(&self, mtm: MainThreadMarker) {
        const WIDTH: f64 = 420.0;
        const HEIGHT: f64 = 136.0;
        let view = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
        );
        let caption =
            NSTextField::labelWithString(&NSString::from_str(tr!("Set phrases in:")), mtm);
        caption.setFrame(NSRect::new(
            NSPoint::new(20.0, HEIGHT - 32.0),
            NSSize::new(130.0, 20.0),
        ));
        caption.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        let setting = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(NSPoint::new(156.0, HEIGHT - 36.0), NSSize::new(200.0, 26.0)),
            false,
        );
        setting.addItemWithTitle(&NSString::from_str(&ids::print_sample_setting(false)));
        setting.addItemWithTitle(&NSString::from_str(&ids::print_sample_setting(true)));
        setting.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PRINT_SAMPLE_SETTING)));
        setting.setAccessibilityLabel(Some(&NSString::from_str(tr!("Set phrases in"))));
        // SAFETY: `settingChanged:` is implemented by this controller, which
        // the print panel keeps while the dialog is up.
        unsafe {
            setting.setTarget(Some(self));
            setting.setAction(Some(sel!(settingChanged:)));
        }
        let style_caption = NSTextField::labelWithString(&NSString::from_str(tr!("Style:")), mtm);
        style_caption.setFrame(NSRect::new(
            NSPoint::new(20.0, HEIGHT - 64.0),
            NSSize::new(130.0, 20.0),
        ));
        style_caption.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        let style = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(NSPoint::new(156.0, HEIGHT - 68.0), NSSize::new(200.0, 26.0)),
            false,
        );
        // A lone font has one style, which the choice shows but does not
        // offer.
        let styles = &self.ivars().prepared.borrow().styles.clone();
        if styles.len() > 1 {
            style.addItemWithTitle(&NSString::from_str(&ids::print_sample_every_style(
                styles.len(),
            )));
        }
        for name in styles {
            style.addItemWithTitle(&NSString::from_str(name));
        }
        style.setEnabled(styles.len() > 1);
        style.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PRINT_SAMPLE_STYLE)));
        style.setAccessibilityLabel(Some(&NSString::from_str(tr!("Style"))));
        // SAFETY: `styleChanged:` is implemented by this controller, which
        // the print panel keeps while the dialog is up.
        unsafe {
            style.setTarget(Some(self));
            style.setAction(Some(sel!(styleChanged:)));
        }
        let summary = NSTextField::labelWithString(ns_string!(""), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(156.0, HEIGHT - 92.0),
            NSSize::new(240.0, 18.0),
        ));
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PRINT_SAMPLE_SUMMARY)));
        let note = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        note.setFrame(NSRect::new(
            NSPoint::new(20.0, 4.0),
            NSSize::new(WIDTH - 40.0, 34.0),
        ));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        note.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(
            objc2_app_kit::NSFont::smallSystemFontSize(),
        )));
        note.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PRINT_SAMPLE_NOTE)));
        view.addSubview(&caption);
        view.addSubview(&setting);
        view.addSubview(&style_caption);
        view.addSubview(&style);
        view.addSubview(&summary);
        view.addSubview(&note);
        self.setView(&view);
        *self.ivars().setting.borrow_mut() = Some(setting);
        *self.ivars().style_choice.borrow_mut() = Some(style);
        *self.ivars().summary.borrow_mut() = Some(summary);
        *self.ivars().note.borrow_mut() = Some(note);
    }

    /// The pages of the chosen setting and style, as `print sample
    /// --styles` sets them, handed to `f`.
    fn with_current<R>(&self, f: impl FnOnce(&Prepared, &[&[u8]]) -> R) -> R {
        let prepared = self.ivars().prepared.borrow();
        let setting = if self.ivars().vertical.get() {
            &prepared.columns
        } else {
            &prepared.lines
        };
        let style = self
            .ivars()
            .style
            .get()
            .and_then(|i| prepared.styles.get(i));
        let pngs: Vec<&[u8]> = setting
            .pngs
            .iter()
            .filter(|(of, _)| style.is_none_or(|s| s == of))
            .map(|(_, png)| png.as_slice())
            .collect();
        f(&prepared, &pngs)
    }

    /// The note that `print sample` gives for the chosen setting.
    fn note(&self) -> Option<String> {
        let prepared = self.ivars().prepared.borrow();
        let setting = if self.ivars().vertical.get() {
            &prepared.columns
        } else {
            &prepared.lines
        };
        setting.note.clone()
    }

    fn show_pages(&self) {
        self.with_current(|prepared, pngs| self.ivars().pages.show(&prepared.paper, pngs));
    }

    /// `3 pages, A4`: what the chosen setting and style print. While the
    /// pages are set for another paper, the summary says so.
    fn summary(&self) -> String {
        if let Some((paper, _)) = self.ivars().pending.borrow().as_ref() {
            return ids::print_sample_preparing(&paper_name(paper));
        }
        self.with_current(|prepared, pngs| {
            ids::print_sample_summary(pngs.len(), &paper_name(&prepared.paper))
        })
    }

    fn show_summary(&self) {
        if let Some(summary) = self.ivars().summary.borrow().as_ref() {
            summary.setStringValue(&NSString::from_str(&self.summary()));
        }
        let note = self
            .note()
            .as_deref()
            .map(loveletter_ui_text::message)
            .unwrap_or_default();
        if let Some(label) = self.ivars().note.borrow().as_ref() {
            label.setStringValue(&NSString::from_str(&note));
        }
    }

    /// Lines or columns: the pages swap, and the dialog's preview follows.
    fn set_vertical(&self, vertical: bool) {
        if self.ivars().vertical.get() == vertical {
            return;
        }
        let key = ns_string!("vertical");
        // SAFETY: the standard key-value observing notifications around a
        // change of the `vertical` property, which the print panel observes.
        let _: () = unsafe { msg_send![self, willChangeValueForKey: key] };
        self.ivars().vertical.set(vertical);
        self.show_pages();
        self.show_summary();
        // SAFETY: as above.
        let _: () = unsafe { msg_send![self, didChangeValueForKey: key] };
    }

    /// Every style or one: the pages swap, and the dialog's preview
    /// follows.
    fn set_style(&self, style: Option<usize>) {
        if self.ivars().style.get() == style {
            return;
        }
        let key = ns_string!("chosenStyle");
        // SAFETY: the standard key-value observing notifications around a
        // change of the `chosenStyle` property, which the print panel
        // observes.
        let _: () = unsafe { msg_send![self, willChangeValueForKey: key] };
        self.ivars().style.set(style);
        self.show_pages();
        self.show_summary();
        // SAFETY: as above.
        let _: () = unsafe { msg_send![self, didChangeValueForKey: key] };
    }

    /// How many pages the chosen setting and style print.
    pub fn page_count(&self) -> usize {
        self.with_current(|_, pngs| pngs.len())
    }

    /// The paper that the dialog's print settings name now. The print panel
    /// hands each part its print info as the represented object. The pages
    /// stand upright, so a sheet turned sideways is the same paper.
    fn dialog_paper(&self) -> Option<Paper> {
        let info = self.representedObject()?.downcast::<NSPrintInfo>().ok()?;
        let size = info.paperSize();
        let (short, long) = if size.width <= size.height {
            (size.width, size.height)
        } else {
            (size.height, size.width)
        };
        (short > 0.0).then(|| Paper::of_points(short, long))
    }

    /// Whether the print dialog is on screen. Once the person pressed
    /// Print, it is gone and the pages go to the printer.
    fn dialog_shown(&self) -> bool {
        self.viewIfLoaded()
            .and_then(|view| view.window())
            .is_some_and(|window| window.isVisible())
    }

    /// Follow the paper that the dialog names: set the pages again for a
    /// new paper off the main thread, and show them once they are set. On
    /// every tick of the app while the dialog is up.
    pub fn follow_paper(&self) {
        self.follow(false);
    }

    /// The print operation counts the pages: for the preview while the
    /// dialog is up, or for the printer once it closed. The printer must get
    /// pages for the paper that the person chose, so then the main thread
    /// waits for the pages that are still being set.
    fn before_counting_pages(&self) {
        self.follow(!self.dialog_shown());
    }

    fn follow(&self, wait: bool) {
        let Some(paper) = self.dialog_paper() else {
            return;
        };
        let ivars = self.ivars();
        // Pages for a paper that the person already left are not wanted.
        if ivars
            .pending
            .borrow()
            .as_ref()
            .is_some_and(|(pending, _)| *pending != paper)
        {
            *ivars.pending.borrow_mut() = None;
            self.show_summary();
        }
        let current = ivars.prepared.borrow().paper == paper;
        if current || ivars.refused.borrow().as_ref() == Some(&paper) {
            return;
        }
        if ivars.pending.borrow().is_none() {
            let source = ivars.prepared.borrow().source.clone();
            let rx = prepare_off_main(source, paper.clone());
            *ivars.pending.borrow_mut() = Some((paper.clone(), rx));
            self.show_summary();
        }
        let landed = match ivars.pending.borrow().as_ref() {
            Some((_, rx)) if wait => Some(rx.recv().unwrap_or_else(|_| Err(stopped()))),
            Some((_, rx)) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(stopped())),
            },
            None => None,
        };
        let Some(landed) = landed else {
            return;
        };
        *ivars.pending.borrow_mut() = None;
        match landed {
            Ok(prepared) => {
                let key = ns_string!("paperChanges");
                // SAFETY: the standard key-value observing notifications
                // around a change of the `paperChanges` property, which the
                // print panel observes.
                let _: () = unsafe { msg_send![self, willChangeValueForKey: key] };
                *ivars.prepared.borrow_mut() = prepared;
                ivars.paper_changes.set(ivars.paper_changes.get() + 1);
                self.show_pages();
                self.show_summary();
                // SAFETY: as above.
                let _: () = unsafe { msg_send![self, didChangeValueForKey: key] };
            }
            Err(e) => {
                *ivars.refused.borrow_mut() = Some(paper);
                self.show_summary();
                let text = crate::app::plain_error(tr!("Could not prepare the sample page"), &e);
                if let Some(label) = ivars.note.borrow().as_ref() {
                    label.setStringValue(&NSString::from_str(&text));
                }
            }
        }
    }
}
