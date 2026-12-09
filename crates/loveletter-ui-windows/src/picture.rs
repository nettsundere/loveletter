//! A picture: a canvas that draws a shared `Scene`, with a UI Automation
//! provider of its own. Narrator reads it as an image with a name in words;
//! its value says in data what it shows (`outline:<sha>`, `layout:<sha>`),
//! as the drawings in the other two apps do, so a blackbox scenario can
//! prove what was drawn without looking at pixels.
//!
//! The canvas derives from WinUI's `UserControl` to answer
//! `OnCreateAutomationPeer` with a peer of its own, and that peer derives
//! from `FrameworkElementAutomationPeer` to add the Value pattern. Every
//! other question goes to the base class, as it would without the override.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use loveletter_render::Scene;
use windows_collections::IIterable;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, name};
use crate::scene::Palette;

/// A canvas with a picture on it.
#[derive(Debug)]
pub struct Picture {
    /// The control to put in a panel.
    pub element: UserControl,
    host: Canvas,
    /// What the picture shows, in data, as the Value pattern reports it.
    value: Rc<RefCell<String>>,
    scene: RefCell<Option<Scene>>,
}

impl Picture {
    /// A picture with the identifier `id` and the name `words`, empty until
    /// [`Picture::show`].
    pub fn new(id: &str, words: &str) -> Result<Rc<Picture>> {
        let value = Rc::new(RefCell::new(String::new()));
        let element = UserControl::compose(PictureElement {
            value: value.clone(),
            kind: AutomationControlType::Image,
            invoke: None,
        })?;
        identify(&element, id)?;
        name(&element, words)?;
        let host = Canvas::new()?;
        // A transparent background makes the canvas fill the picture's
        // place. Without one, UI Automation reports the frame of the shapes
        // drawn, not of the picture: a column of glyphs read as a strip 13 px
        // wide in the middle of its pane (main_window_layout).
        let clear = Color {
            a: 0,
            r: 0,
            g: 0,
            b: 0,
        };
        host.cast::<IPanel>()?
            .SetBackground(&SolidColorBrush::CreateInstanceWithColor(clear)?)?;
        element.SetContent(&host)?;
        let picture = Rc::new(Picture {
            element,
            host,
            value,
            scene: RefCell::new(None),
        });
        // The canvas fits its scene to its size, so it draws again when the
        // size changes. The handler holds the picture weakly: the control
        // holds the handler.
        let weak: Weak<Picture> = Rc::downgrade(&picture);
        picture
            .element
            .cast::<IFrameworkElement>()?
            .SizeChanged(move |_, _| {
                if let Some(picture) = weak.upgrade() {
                    let _ = picture.redraw();
                }
            })?
            .forget();
        // The ink takes its colour from the theme, so the picture draws
        // again when Windows changes between light and dark.
        let weak: Weak<Picture> = Rc::downgrade(&picture);
        picture
            .element
            .cast::<IFrameworkElement>()?
            .ActualThemeChanged(move |_, _| {
                if let Some(picture) = weak.upgrade() {
                    let _ = picture.redraw();
                }
            })?
            .forget();
        Ok(picture)
    }

    /// Show `scene` (or nothing), and report `value` as what is shown.
    pub fn show(&self, scene: Option<Scene>, value: String) -> Result<()> {
        *self.scene.borrow_mut() = scene;
        *self.value.borrow_mut() = value;
        self.redraw()
    }

    /// Draw the scene again into the canvas at its current size.
    fn redraw(&self) -> Result<()> {
        let frame: IFrameworkElement = self.element.cast()?;
        let (width, height) = (frame.ActualWidth()?, frame.ActualHeight()?);
        let children = self.host.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        let scene = self.scene.borrow();
        let Some(scene) = scene.as_ref() else {
            return Ok(());
        };
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        let dark = frame.ActualTheme()? == ElementTheme::Dark;
        let palette = Palette::for_theme(dark, accent_colour());
        for shape in crate::scene::shapes(scene, width, height, &palette)? {
            children.Append(&shape)?;
        }
        Ok(())
    }
}

/// The colours to draw with on `element`: its theme's, with the system's
/// accent.
pub fn palette_of(element: &IFrameworkElement) -> Palette {
    let dark = element
        .ActualTheme()
        .is_ok_and(|theme| theme == ElementTheme::Dark);
    Palette::for_theme(dark, accent_colour())
}

/// The system's accent colour, as the person chose it in Settings.
fn accent_colour() -> Color {
    UISettings::new()
        .and_then(|s| s.cast::<IUISettings3>())
        .and_then(|s| s.GetColorValue(UIColorType::Accent))
        .unwrap_or(Color {
            a: 0xff,
            r: 0x00,
            g: 0x78,
            b: 0xd4,
        })
}

/// A pane: a control that holds `content` and is in the accessibility tree
/// with the identifier `id` and the name `words`, where a panel of XAML's
/// own would not be (a panel has no automation peer). The window's root
/// and the pages are panes.
pub fn pane(id: &str, words: &str, content: &UIElement) -> Result<UserControl> {
    let element = UserControl::compose(PictureElement {
        value: Rc::new(RefCell::new(String::new())),
        kind: AutomationControlType::Pane,
        invoke: None,
    })?;
    identify(&element, id)?;
    name(&element, words)?;
    element.SetContent(content)?;
    Ok(element)
}

/// A divider that a person drags, or moves with the arrow keys once it has
/// the keyboard, to make the pane beside it wider or narrower: a control
/// that holds `content` (its line) and is in the accessibility tree as a
/// thumb with the name `words` and, as its value, what the cell `value`
/// holds (the pane's width).
pub fn divider(
    words: &str,
    value: Rc<RefCell<String>>,
    content: &UIElement,
) -> Result<UserControl> {
    let element = UserControl::compose(PictureElement {
        value,
        kind: AutomationControlType::Thumb,
        invoke: None,
    })?;
    name(&element, words)?;
    element.SetContent(content)?;
    let control = element.cast::<IUIElement>()?;
    control.SetIsTabStop(true)?;
    control.SetUseSystemFocusVisuals(true)?;
    // The pointer over the divider is the system's resize pointer, which
    // says that the divider moves sideways. Only the control itself may set
    // it, and this control is one of the app's own. Without the pointer
    // the divider still works, so a refusal only leaves the arrow.
    let _ = element.cast::<IUIElementProtected>().and_then(|e| {
        e.SetProtectedCursor(&InputSystemCursor::Create(
            InputSystemCursorShape::SizeWestEast,
        )?)
    });
    Ok(element)
}

/// An image that a sheet shows from a file: a control that holds
/// `content` (the image) and is in the accessibility tree as an image with
/// the identifier `id`, the name `words`, and a value that names the file
/// it shows, as the other two apps report it. The caller writes the value
/// into the cell that comes back.
pub fn shown_file(
    id: &str,
    words: &str,
    content: &UIElement,
) -> Result<(UserControl, Rc<RefCell<String>>)> {
    let value = Rc::new(RefCell::new(String::new()));
    let element = UserControl::compose(PictureElement {
        value: value.clone(),
        kind: AutomationControlType::Image,
        invoke: None,
    })?;
    identify(&element, id)?;
    name(&element, words)?;
    element.SetContent(content)?;
    Ok((element, value))
}

/// A list: a control that holds `content` (its rows) and is in the
/// accessibility tree as a list with the identifier `id` and the name
/// `words`. Its value says in data what the rows say, as the lists in the
/// other two apps do; the caller writes it into the cell that comes back.
pub fn list(
    id: &str,
    words: &str,
    content: &UIElement,
) -> Result<(UserControl, Rc<RefCell<String>>)> {
    let value = Rc::new(RefCell::new(String::new()));
    let element = UserControl::compose(PictureElement {
        value: value.clone(),
        kind: AutomationControlType::List,
        invoke: None,
    })?;
    identify(&element, id)?;
    name(&element, words)?;
    element.SetContent(content)?;
    Ok((element, value))
}

/// What a press on a control does, when a screen reader or a test presses
/// it through the Invoke pattern.
type Press = Rc<dyn Fn()>;

/// A control that a screen reader presses, and whose value says where it
/// stands: a point of a drawing, which XAML's own button cannot be, since a
/// button has a name and no value. Narrator reads it as a button named
/// `words`; its value is `value`; the Invoke pattern runs `press`.
pub fn pressable(
    id: &str,
    words: &str,
    value: Rc<RefCell<String>>,
    press: impl Fn() + 'static,
) -> Result<UserControl> {
    let element = UserControl::compose(PictureElement {
        value,
        kind: AutomationControlType::Button,
        invoke: Some(Rc::new(press)),
    })?;
    identify(&element, id)?;
    name(&element, words)?;
    Ok(element)
}

/// The part of the control that WinUI asks for the automation peer.
#[implement(IUIElementOverrides)]
struct PictureElement {
    value: Rc<RefCell<String>>,
    /// What the peer says the control is: an image or a list, which have
    /// a value, a pane, which has none, or a button, which a press acts on.
    kind: AutomationControlType,
    invoke: Option<Press>,
}

impl PictureElement_Impl {
    /// The base class's own answers, for every question that this control
    /// does not answer itself.
    fn base(&self) -> Result<IUIElementOverrides> {
        self.base
            .as_option()
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?
            .cast()
    }
}

impl IUIElementOverrides_Impl for PictureElement_Impl {
    fn OnCreateAutomationPeer(&self) -> Result<AutomationPeer> {
        let owner: FrameworkElement = self.to_object().to_interface::<IInspectable>().cast()?;
        let peer = FrameworkElementAutomationPeer::CreateInstanceWithOwner_compose(
            &owner,
            PicturePeer {
                value: self.value.clone(),
                kind: self.kind,
                invoke: self.invoke.clone(),
            },
        )?;
        peer.cast()
    }

    fn OnDisconnectVisualChildren(&self) -> Result<()> {
        self.base()?.OnDisconnectVisualChildren()
    }

    fn FindSubElementsForTouchTargeting(
        &self,
        point: &Point,
        bounding_rect: &Rect,
    ) -> Result<IIterable<IIterable<Point>>> {
        self.base()?
            .FindSubElementsForTouchTargeting(*point, *bounding_rect)
    }

    fn GetChildrenInTabFocusOrder(&self) -> Result<IIterable<DependencyObject>> {
        self.base()?.GetChildrenInTabFocusOrder()
    }

    fn OnKeyboardAcceleratorInvoked(
        &self,
        args: Ref<KeyboardAcceleratorInvokedEventArgs>,
    ) -> Result<()> {
        self.base()?.OnKeyboardAcceleratorInvoked(args.as_ref())
    }

    fn OnProcessKeyboardAccelerators(
        &self,
        args: Ref<ProcessKeyboardAcceleratorEventArgs>,
    ) -> Result<()> {
        self.base()?.OnProcessKeyboardAccelerators(args.as_ref())
    }

    fn OnBringIntoViewRequested(&self, e: Ref<BringIntoViewRequestedEventArgs>) -> Result<()> {
        self.base()?.OnBringIntoViewRequested(e.as_ref())
    }

    fn PopulatePropertyInfoOverride(
        &self,
        property_name: &HSTRING,
        animation_property_info: Ref<AnimationPropertyInfo>,
    ) -> Result<()> {
        self.base()?.PopulatePropertyInfoOverride(
            &property_name.to_string_lossy(),
            animation_property_info.as_ref(),
        )
    }
}

/// The peer: an image whose value is what the picture shows, or a pane.
#[implement(IAutomationPeerOverrides, IValueProvider, IInvokeProvider)]
struct PicturePeer {
    value: Rc<RefCell<String>>,
    kind: AutomationControlType,
    invoke: Option<Press>,
}

impl IInvokeProvider_Impl for PicturePeer_Impl {
    fn Invoke(&self) -> Result<()> {
        if let Some(press) = &self.invoke {
            press();
        }
        Ok(())
    }
}

impl PicturePeer_Impl {
    fn base(&self) -> Result<IAutomationPeerOverrides> {
        self.base
            .as_option()
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?
            .cast()
    }
}

impl IValueProvider_Impl for PicturePeer_Impl {
    fn IsReadOnly(&self) -> Result<bool> {
        Ok(true)
    }

    fn Value(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.value.borrow().as_str()))
    }

    fn SetValue(&self, _value: &HSTRING) -> Result<()> {
        Err(Error::from_hresult(E_ACCESSDENIED))
    }
}

impl IAutomationPeerOverrides_Impl for PicturePeer_Impl {
    fn GetPatternCore(&self, pattern_interface: PatternInterface) -> Result<IInspectable> {
        if pattern_interface == PatternInterface::Value && self.kind != AutomationControlType::Pane
        {
            return Ok(self.to_object().to_interface::<IInspectable>());
        }
        if pattern_interface == PatternInterface::Invoke && self.invoke.is_some() {
            return Ok(self.to_object().to_interface::<IInspectable>());
        }
        self.base()?.GetPatternCore(pattern_interface)
    }

    fn GetAutomationControlTypeCore(&self) -> Result<AutomationControlType> {
        Ok(self.kind)
    }

    fn GetClassNameCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(
            if self.kind == AutomationControlType::Image {
                "Picture"
            } else if self.kind == AutomationControlType::Button {
                "Point"
            } else if self.kind == AutomationControlType::List {
                "List"
            } else {
                "Pane"
            },
        ))
    }

    fn GetAcceleratorKeyCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetAcceleratorKeyCore()?))
    }

    fn GetAccessKeyCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetAccessKeyCore()?))
    }

    fn GetAutomationIdCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetAutomationIdCore()?))
    }

    fn GetBoundingRectangleCore(&self) -> Result<Rect> {
        self.base()?.GetBoundingRectangleCore()
    }

    fn GetChildrenCore(&self) -> Result<windows_collections::IVector<AutomationPeer>> {
        self.base()?.GetChildrenCore()
    }

    fn NavigateCore(&self, direction: AutomationNavigationDirection) -> Result<IInspectable> {
        self.base()?.NavigateCore(direction)
    }

    fn GetClickablePointCore(&self) -> Result<Point> {
        self.base()?.GetClickablePointCore()
    }

    fn GetHelpTextCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetHelpTextCore()?))
    }

    fn GetItemStatusCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetItemStatusCore()?))
    }

    fn GetItemTypeCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetItemTypeCore()?))
    }

    fn GetLabeledByCore(&self) -> Result<AutomationPeer> {
        self.base()?.GetLabeledByCore()
    }

    fn GetLocalizedControlTypeCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetLocalizedControlTypeCore()?))
    }

    fn GetNameCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetNameCore()?))
    }

    fn GetOrientationCore(&self) -> Result<AutomationOrientation> {
        self.base()?.GetOrientationCore()
    }

    fn HasKeyboardFocusCore(&self) -> Result<bool> {
        self.base()?.HasKeyboardFocusCore()
    }

    fn IsContentElementCore(&self) -> Result<bool> {
        self.base()?.IsContentElementCore()
    }

    fn IsControlElementCore(&self) -> Result<bool> {
        self.base()?.IsControlElementCore()
    }

    fn IsEnabledCore(&self) -> Result<bool> {
        self.base()?.IsEnabledCore()
    }

    fn IsKeyboardFocusableCore(&self) -> Result<bool> {
        self.base()?.IsKeyboardFocusableCore()
    }

    fn IsOffscreenCore(&self) -> Result<bool> {
        self.base()?.IsOffscreenCore()
    }

    fn IsPasswordCore(&self) -> Result<bool> {
        self.base()?.IsPasswordCore()
    }

    fn IsRequiredForFormCore(&self) -> Result<bool> {
        self.base()?.IsRequiredForFormCore()
    }

    fn SetFocusCore(&self) -> Result<()> {
        self.base()?.SetFocusCore()
    }

    fn GetPeerFromPointCore(&self, point: &Point) -> Result<AutomationPeer> {
        self.base()?.GetPeerFromPointCore(*point)
    }

    fn GetElementFromPointCore(&self, point_in_window_coordinates: &Point) -> Result<IInspectable> {
        self.base()?
            .GetElementFromPointCore(*point_in_window_coordinates)
    }

    fn GetFocusedElementCore(&self) -> Result<IInspectable> {
        self.base()?.GetFocusedElementCore()
    }

    fn GetLiveSettingCore(&self) -> Result<AutomationLiveSetting> {
        self.base()?.GetLiveSettingCore()
    }

    fn ShowContextMenuCore(&self) -> Result<()> {
        self.base()?.ShowContextMenuCore()
    }

    fn GetControlledPeersCore(&self) -> Result<windows_collections::IVectorView<AutomationPeer>> {
        self.base()?.GetControlledPeersCore()
    }

    fn GetAnnotationsCore(&self) -> Result<windows_collections::IVector<AutomationPeerAnnotation>> {
        self.base()?.GetAnnotationsCore()
    }

    fn GetPositionInSetCore(&self) -> Result<i32> {
        self.base()?.GetPositionInSetCore()
    }

    fn GetSizeOfSetCore(&self) -> Result<i32> {
        self.base()?.GetSizeOfSetCore()
    }

    fn GetLevelCore(&self) -> Result<i32> {
        self.base()?.GetLevelCore()
    }

    fn GetLandmarkTypeCore(&self) -> Result<AutomationLandmarkType> {
        self.base()?.GetLandmarkTypeCore()
    }

    fn GetLocalizedLandmarkTypeCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetLocalizedLandmarkTypeCore()?))
    }

    fn IsPeripheralCore(&self) -> Result<bool> {
        self.base()?.IsPeripheralCore()
    }

    fn IsDataValidForFormCore(&self) -> Result<bool> {
        self.base()?.IsDataValidForFormCore()
    }

    fn GetFullDescriptionCore(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.base()?.GetFullDescriptionCore()?))
    }

    fn GetDescribedByCore(&self) -> Result<IIterable<AutomationPeer>> {
        self.base()?.GetDescribedByCore()
    }

    fn GetFlowsToCore(&self) -> Result<IIterable<AutomationPeer>> {
        self.base()?.GetFlowsToCore()
    }

    fn GetFlowsFromCore(&self) -> Result<IIterable<AutomationPeer>> {
        self.base()?.GetFlowsFromCore()
    }

    fn GetCultureCore(&self) -> Result<i32> {
        self.base()?.GetCultureCore()
    }

    fn GetHeadingLevelCore(&self) -> Result<AutomationHeadingLevel> {
        self.base()?.GetHeadingLevelCore()
    }

    fn IsDialogCore(&self) -> Result<bool> {
        self.base()?.IsDialogCore()
    }
}
