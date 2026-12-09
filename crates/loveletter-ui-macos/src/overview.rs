//! Data source for the specimen grid. Each item is a `GlyphItem` carrying
//! the shared accessibility identifiers, so the blackbox driver finds cells
//! the way a screen reader would.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSCollectionView, NSCollectionViewDataSource, NSCollectionViewItem,
    NSIndexPathNSCollectionViewAdditions, NSUserInterfaceItemIdentifier,
};
use objc2_foundation::{MainThreadMarker, NSIndexPath, NSInteger, NSObject, NSObjectProtocol};

use crate::cell::{CellContent, GlyphItem};

#[derive(Debug, Default)]
pub struct OverviewIvars {
    cells: RefCell<Vec<CellContent>>,
    /// The font each cell's drawing is built from, kept beside the cells
    /// so a cell is drawn only when the grid asks for it: the grid asks
    /// for the cells on screen, not every glyph.
    font: RefCell<Option<Rc<loveletter_font::Font>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `GlyphOverview` has no Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = OverviewIvars]
    #[derive(Debug)]
    pub struct GlyphOverview;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for GlyphOverview {}

    // SAFETY: NSCollectionViewDataSource has no safety requirements.
    unsafe impl NSCollectionViewDataSource for GlyphOverview {
        #[unsafe(method(collectionView:numberOfItemsInSection:))]
        fn number_of_items(&self, _cv: &NSCollectionView, _section: NSInteger) -> NSInteger {
            self.ivars().cells.borrow().len() as NSInteger
        }

        #[unsafe(method_id(collectionView:itemForRepresentedObjectAtIndexPath:))]
        fn item_for_index_path(
            &self,
            cv: &NSCollectionView,
            index_path: &NSIndexPath,
        ) -> Retained<NSCollectionViewItem> {
            let item = cv.makeItemWithIdentifier_forIndexPath(
                &NSUserInterfaceItemIdentifier::from_str(GlyphItem::REUSE_ID),
                index_path,
            );
            if let Some(glyph_item) = item.downcast_ref::<GlyphItem>()
                && let Some(content) = self.content_at(index_path.item())
                && let Some(font) = self.ivars().font.borrow().clone()
                && let Some(glyph) = font.glyphs.get(content.name.as_str())
            {
                let scene = loveletter_render::glyph_scene(
                    &font,
                    glyph,
                    &loveletter_render::SceneOptions::SHAPE,
                )
                .unwrap_or_default();
                glyph_item.configure(&content, &scene);
            }
            item
        }
    }
);

impl GlyphOverview {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(OverviewIvars::default());
        // SAFETY: NSObject's `init` takes no arguments and returns an initialised object.
        unsafe { msg_send![super(this), init] }
    }

    pub fn set_cells(&self, cells: Vec<CellContent>, font: Rc<loveletter_font::Font>) {
        *self.ivars().cells.borrow_mut() = cells;
        *self.ivars().font.borrow_mut() = Some(font);
    }

    fn content_at(&self, index: NSInteger) -> Option<CellContent> {
        let cells = self.ivars().cells.borrow();
        cells.get(usize::try_from(index).ok()?).cloned()
    }
}
