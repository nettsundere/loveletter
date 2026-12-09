//! Native alerts: a message that must not be missed, or a question that needs
//! an answer, shown as a sheet on the window that it is about. This is the
//! platform alert, so its buttons, keyboard and screen reader behave as they
//! do everywhere else on macOS.

use block2::RcBlock;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSButton, NSModalResponse,
    NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSRect, NSString};

/// One button: its caption and its accessibility id. The first button is the
/// default (Return presses it). The last button is the one that changes
/// nothing (Cancel, or OK where there is nothing to decide), and Escape
/// presses it, in every language.
pub struct Button<'a> {
    pub caption: &'a str,
    pub id: &'a str,
}

/// What an alert says and offers.
pub struct Alert<'a> {
    /// The accessibility id of the window of the alert.
    pub id: &'a str,
    pub title: &'a str,
    pub detail: &'a str,
    pub buttons: &'a [Button<'a>],
    /// A destructive question: the first button is the destructive one, and
    /// Return presses the last button (Cancel) instead, as the HIG asks. A
    /// destructive action is never the default.
    pub critical: bool,
}

/// Show an alert on `parent`, and call `answer` with the index of the button
/// that was pressed, in the order given.
pub fn show(
    mtm: MainThreadMarker,
    parent: &NSWindow,
    alert_text: &Alert<'_>,
    answer: impl Fn(usize) + 'static,
) {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(alert_text.title));
    alert.setInformativeText(&NSString::from_str(alert_text.detail));
    alert.setAlertStyle(if alert_text.critical {
        NSAlertStyle::Critical
    } else {
        NSAlertStyle::Warning
    });
    let count = alert_text.buttons.len();
    for (i, button) in alert_text.buttons.iter().enumerate() {
        let b = alert.addButtonWithTitle(&NSString::from_str(button.caption));
        b.setAccessibilityIdentifier(Some(&NSString::from_str(button.id)));
        if alert_text.critical && count > 1 {
            if i == 0 {
                b.setKeyEquivalent(&NSString::from_str(""));
                b.setHasDestructiveAction(true);
            } else if i == count - 1 {
                b.setKeyEquivalent(&NSString::from_str("\r"));
            }
        }
    }
    if let Some(last) = alert.buttons().lastObject() {
        escape_presses(&alert, &last);
    }
    let window = alert.window();
    window.setAccessibilityIdentifier(Some(&NSString::from_str(alert_text.id)));
    if std::env::var("LOVELETTER_UI_TEST").is_ok() {
        window.setAlphaValue(0.0);
    }
    let handler = RcBlock::new(move |response: NSModalResponse| {
        let index = response - NSAlertFirstButtonReturn;
        answer(usize::try_from(index).unwrap_or(0));
    });
    crate::app::sheet_takes_keyboard_under_test(parent);
    alert.beginSheetModalForWindow_completionHandler(parent, Some(&handler));
    crate::app::hand_back_focus_under_test(mtm);
}

/// Make Escape press `button`, the last button of the alert. AppKit gives
/// Escape only to a button whose caption is its own English "Cancel". So in
/// Russian or Chinese, or on an OK, Escape would do nothing. A button takes
/// one key. A button that has no key takes Escape itself. A button that
/// Return already presses (a lone OK, or Cancel in a destructive question)
/// keeps Return. A hidden button beside it then takes Escape and clicks it,
/// so that both keys give the same answer, as `cancelOperation:` does in
/// every other window.
fn escape_presses(alert: &NSAlert, button: &NSButton) {
    const ESCAPE: &str = "\u{1b}";
    let key = button.keyEquivalent().to_string();
    if key.is_empty() || key == ESCAPE {
        button.setKeyEquivalent(&NSString::from_str(ESCAPE));
        return;
    }
    // Lay out the alert now, so that its window holds its views and finds the
    // hidden button when it looks for Escape.
    alert.layout();
    let mtm = alert.mtm();
    let proxy = NSButton::initWithFrame(NSButton::alloc(mtm), NSRect::ZERO);
    proxy.setTransparent(true);
    proxy.setRefusesFirstResponder(true);
    proxy.setAccessibilityElement(false);
    proxy.setKeyEquivalent(&NSString::from_str(ESCAPE));
    // SAFETY: the target is the alert's own button, which lives as long as
    // the alert, and so as long as `proxy`. `performClick:` is an NSButton
    // method that takes a sender.
    unsafe {
        proxy.setTarget(Some(button));
        proxy.setAction(Some(sel!(performClick:)));
    }
    match alert.window().contentView() {
        Some(content) => content.addSubview(&proxy),
        None => button.addSubview(&proxy),
    }
}
