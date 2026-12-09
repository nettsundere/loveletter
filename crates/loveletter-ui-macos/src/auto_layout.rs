//! AppKit's own layout for a window whose controls must never overlap. A
//! row of controls is an `NSStackView`, and anchors tie the rows to the
//! window. AppKit works out every frame at every size. A longer caption
//! (another language, a feature named on a button) moves its neighbours
//! instead of covering them. The window's smallest size comes from what the
//! rows hold, rather than from a number kept beside them.

use objc2::rc::Retained;
use objc2_app_kit::{
    NSLayoutAttribute, NSLayoutConstraint, NSLayoutConstraintOrientation, NSLayoutPriority,
    NSStackView, NSStackViewDistribution, NSStackViewGravity, NSView,
};
use objc2_foundation::{MainThreadMarker, NSArray};

/// Room between two controls on a row, and between two rows.
pub const SPACING: f64 = 8.0;

/// Below the priority at which the window keeps its size (500), so a control
/// at this priority gives up width (and truncates) rather than widen the
/// window.
pub const GIVES_WAY: NSLayoutPriority = 250.0;
/// The lowest content-hugging priority: for the one control on a row that
/// takes the room that the others leave.
pub const STRETCHES: NSLayoutPriority = 1.0;

/// A row of controls, left to right, baselines aligned; the control with
/// the lowest hugging priority (see [`stretch`]) takes the spare width.
pub fn row(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setDistribution(NSStackViewDistribution::Fill);
    settle(&stack);
    stack
}

/// A row with two ends: `leading` from the left edge, `trailing` against
/// the right, the spare width between them. A hidden control takes no room,
/// and its neighbours close up.
pub fn row_with_ends(
    mtm: MainThreadMarker,
    leading: &[&NSView],
    trailing: &[&NSView],
) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    for view in leading {
        stack.addView_inGravity(view, NSStackViewGravity::Leading);
    }
    for view in trailing {
        stack.addView_inGravity(view, NSStackViewGravity::Trailing);
    }
    settle(&stack);
    stack
}

fn settle(stack: &NSStackView) {
    stack.setAlignment(NSLayoutAttribute::FirstBaseline);
    stack.setSpacing(SPACING);
    stack.setDetachesHiddenViews(true);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
}

/// The control takes the width that its row has to spare.
pub fn stretch(view: &NSView) {
    view.setContentHuggingPriority_forOrientation(
        STRETCHES,
        NSLayoutConstraintOrientation::Horizontal,
    );
    gives_way(view);
}

/// The control truncates rather than widen the window: a caption or a title
/// that can grow (a status line, the features named on a button).
pub fn gives_way(view: &NSView) {
    view.setContentCompressionResistancePriority_forOrientation(
        GIVES_WAY,
        NSLayoutConstraintOrientation::Horizontal,
    );
}

/// The control is never narrower than `min`, nor wider than `max` when one
/// is given.
pub fn width_between(view: &NSView, min: f64, max: Option<f64>) {
    let width = view.widthAnchor();
    let mut constraints = vec![width.constraintGreaterThanOrEqualToConstant(min)];
    if let Some(max) = max {
        constraints.push(width.constraintLessThanOrEqualToConstant(max));
    }
    activate(&constraints);
}

/// The control is exactly `width` wide.
pub fn fixed_width(view: &NSView, width: f64) {
    activate(&[view.widthAnchor().constraintEqualToConstant(width)]);
}

/// Turn the constraints on together, as AppKit prefers.
pub fn activate(constraints: &[Retained<NSLayoutConstraint>]) {
    let refs: Vec<&NSLayoutConstraint> = constraints.iter().map(|c| &**c).collect();
    NSLayoutConstraint::activateConstraints(&NSArray::from_slice(&refs));
}
