//! The menu bar: File, Edit, Font, Glyph, Help, in the order of Windows apps. Each item
//! carries the identifier that the other apps give the same action, and
//! the Windows accelerator where it has one (Ctrl+O, Ctrl+Z, Ctrl+Y). Each
//! menu of the bar has an access key for the Alt key; the items inside a
//! menu have none yet. The bar grows a menu with each view that the app
//! gains.

use std::rc::Rc;

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::captions::Captions;
use crate::identify::identify;
use crate::shell::Shell;

/// The items that the shell captions or enables again later.
#[derive(Debug)]
pub struct Menus {
    pub bar: MenuBar,
    pub undo: MenuFlyoutItem,
    pub redo: MenuFlyoutItem,
    pub recent: MenuFlyoutSubItem,
    /// Ticked while the font is set vertically.
    pub vertical_text: ToggleMenuFlyoutItem,
    /// Ticked while the font carries proportional advances.
    pub proportional: ToggleMenuFlyoutItem,
    /// Offered while the font has automatic kerning to stop.
    pub stop_auto_kern: MenuFlyoutItem,
    /// Offered while the font is set vertically.
    pub auto_kern_vertical: MenuFlyoutItem,
    /// Ticked while the font's letters join.
    pub join_letters: ToggleMenuFlyoutItem,
    /// Ticked while the font varies its letters.
    pub natural_variation: ToggleMenuFlyoutItem,
    /// Ticked while every ideograph is drawn with one pen.
    pub one_pen: ToggleMenuFlyoutItem,
    /// Grey while the font draws every ideograph with one pen.
    pub even_colour: MenuFlyoutItem,
    /// Offered while the field names a Han part that lacks the form.
    pub left_form: MenuFlyoutItem,
    pub wide_form: MenuFlyoutItem,
    /// Offered while the field names a glyph that takes a flourish that it
    /// does not have yet, and one that carries a flourish.
    pub add_flourish: MenuFlyoutItem,
    pub remove_flourish: MenuFlyoutItem,
    /// Offered while the field names a ligature of letters.
    pub redraw_ligature: MenuFlyoutItem,
    /// Offered while the field names a glyph with corrections, and one
    /// with a baked outline.
    pub absorb: MenuFlyoutItem,
    pub fit_skeleton: MenuFlyoutItem,
}

/// One menu of the bar.
fn menu(
    bar: &MenuBar,
    captions: &Captions,
    title: fn() -> &'static str,
    id: &str,
    access_key: &str,
) -> Result<MenuBarItem> {
    let item = MenuBarItem::new()?;
    captions.menu_title(&item, move || title().to_owned())?;
    identify(&item, id)?;
    item.cast::<IUIElement>()?.SetAccessKey(access_key)?;
    bar.Items()?.Append(&item)?;
    Ok(item)
}

/// An item of a menu that runs `action` when chosen. Its text is set once;
/// the caller registers a caption that follows the language where the text
/// is a caption.
pub fn item(
    into: &windows_collections::IVector<MenuFlyoutItemBase>,
    text: &str,
    id: &str,
    action: impl Fn() + 'static,
) -> Result<MenuFlyoutItem> {
    let item = MenuFlyoutItem::new()?;
    item.SetText(text)?;
    identify(&item, id)?;
    // Exit answers at once. Every other item acts on the font, so it waits
    // for an undo or a redo that is on its way (`Shell::when_settled`).
    if id == ids::MENU_QUIT {
        item.Click(move |_, _| action())?.forget();
    } else {
        let action = Rc::new(action);
        item.Click(move |_, _| {
            let action = action.clone();
            match Shell::current() {
                Some(shell) => shell.when_settled(move || action()),
                None => action(),
            }
        })?
        .forget();
    }
    into.Append(&item)?;
    Ok(item)
}

/// An item whose text follows the language.
fn captioned(
    into: &windows_collections::IVector<MenuFlyoutItemBase>,
    captions: &Captions,
    text: fn() -> &'static str,
    id: &str,
    action: impl Fn() + 'static,
) -> Result<MenuFlyoutItem> {
    let item = item(into, text(), id, action)?;
    captions.menu_text(&item, move || text().to_owned())?;
    Ok(item)
}

/// Give `item` a keyboard accelerator: `key` with the modifiers.
fn accelerator(
    item: &MenuFlyoutItem,
    key: VirtualKey,
    modifiers: VirtualKeyModifiers,
) -> Result<()> {
    let accelerator = KeyboardAccelerator::new()?;
    accelerator.SetKey(key)?;
    accelerator.SetModifiers(modifiers)?;
    item.cast::<IUIElement>()?
        .KeyboardAccelerators()?
        .Append(&accelerator)
}

/// An item that is a state of the font too: it shows a tick, and choosing
/// it hands `action` the other state than the font's, which `state` reads.
/// The choice is carried out once an undo or a redo on its way has landed
/// (`Shell::when_settled`), and it switches the font as it is then: a tick
/// that the window had not yet set after an undo must not choose the state
/// that the font already has.
fn ticked(
    into: &windows_collections::IVector<MenuFlyoutItemBase>,
    captions: &Captions,
    text: fn() -> &'static str,
    id: &str,
    state: fn(&loveletter_font::Font) -> bool,
    action: impl Fn(bool) + 'static,
) -> Result<ToggleMenuFlyoutItem> {
    let item = ToggleMenuFlyoutItem::new()?;
    let plain: MenuFlyoutItem = item.cast()?;
    plain.SetText(text())?;
    identify(&item, id)?;
    let chosen = item.clone();
    let action = Rc::new(action);
    plain
        .Click(move |_, _| {
            let ticked = chosen.IsChecked().unwrap_or(false);
            let action = action.clone();
            let switch = move || {
                let other = Shell::current()
                    .and_then(|shell| shell.of_font(state))
                    .map_or(ticked, |now| !now);
                action(other);
            };
            match Shell::current() {
                Some(shell) => shell.when_settled(switch),
                None => switch(),
            }
        })?
        .forget();
    into.Append(&item)?;
    captions.menu_text(&plain, move || text().to_owned())?;
    Ok(item)
}

fn separator(into: &windows_collections::IVector<MenuFlyoutItemBase>) -> Result<()> {
    into.Append(&MenuFlyoutSeparator::new()?)
}

/// The comma key, which `VirtualKey` has no name for: Ctrl+, opens
/// Settings in Windows apps.
const VK_COMMA: VirtualKey = VirtualKey(188);

/// Build the bar for `shell`. The handlers hold the shell weakly; the shell
/// holds the bar.
pub fn build(shell: &Rc<Shell>, captions: &Captions) -> Result<Menus> {
    let bar = MenuBar::new()?;
    let weak = Rc::downgrade(shell);
    let on = move |f: fn(&Shell)| {
        let weak = weak.clone();
        move || {
            if let Some(shell) = weak.upgrade() {
                f(&shell);
            }
        }
    };

    // File
    let file = menu(&bar, captions, || tr!("File"), ids::MENU_FILE, "F")?;
    let items = file.Items()?;
    let new_font = captioned(
        &items,
        captions,
        || tr!("New Font\u{2026}"),
        ids::MENU_NEW_FONT,
        crate::new_font::show,
    )?;
    accelerator(&new_font, VirtualKey::N, VirtualKeyModifiers::Control)?;
    let open = captioned(
        &items,
        captions,
        || tr!("Open\u{2026}"),
        ids::MENU_OPEN,
        on(Shell::choose_font),
    )?;
    accelerator(&open, VirtualKey::O, VirtualKeyModifiers::Control)?;
    let recent = MenuFlyoutSubItem::new()?;
    captions.submenu_text(&recent, || tr!("Open Recent").to_owned())?;
    identify(&recent, ids::MENU_OPEN_RECENT)?;
    items.Append(&recent)?;
    captioned(
        &items,
        captions,
        || tr!("Import Font\u{2026}"),
        ids::MENU_IMPORT_FONT,
        crate::import_font::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Import Letters from a Picture\u{2026}"),
        ids::MENU_IMPORT_LETTERS,
        crate::boxes::show,
    )?;
    separator(&items)?;
    captioned(
        &items,
        captions,
        || tr!("Export\u{2026}"),
        ids::MENU_EXPORT,
        crate::export::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Export Web Specimen\u{2026}"),
        ids::MENU_WEB_SPECIMEN,
        crate::web_specimen::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Release for the Web\u{2026}"),
        ids::MENU_RELEASE_WEB,
        crate::release_web::show,
    )?;
    let print_sample = captioned(
        &items,
        captions,
        || tr!("Print Sample Page\u{2026}"),
        ids::MENU_PRINT_SAMPLE,
        crate::print_sample::show,
    )?;
    accelerator(&print_sample, VirtualKey::P, VirtualKeyModifiers::Control)?;
    captioned(
        &items,
        captions,
        || tr!("Sample Page Phrases\u{2026}"),
        ids::MENU_SAMPLE_PHRASES,
        crate::sheets::sample_phrases,
    )?;
    separator(&items)?;
    let settings = captioned(
        &items,
        captions,
        || tr!("Settings\u{2026}"),
        ids::MENU_SETTINGS,
        on(Shell::open_settings),
    )?;
    accelerator(&settings, VK_COMMA, VirtualKeyModifiers::Control)?;
    separator(&items)?;
    captioned(
        &items,
        captions,
        || tr!("Exit"),
        ids::MENU_QUIT,
        on(Shell::quit),
    )?;

    // Edit
    let edit = menu(&bar, captions, || tr!("Edit"), ids::MENU_EDIT, "E")?;
    let items = edit.Items()?;
    let undo = item(&items, tr!("Undo"), ids::MENU_UNDO, on(Shell::undo))?;
    accelerator(&undo, VirtualKey::Z, VirtualKeyModifiers::Control)?;
    let redo = item(&items, tr!("Redo"), ids::MENU_REDO, on(Shell::redo))?;
    accelerator(&redo, VirtualKey::Y, VirtualKeyModifiers::Control)?;
    separator(&items)?;
    // Ctrl+H, as Edge opens its history.
    let history = item(
        &items,
        tr!("History\u{2026}"),
        ids::MENU_HISTORY,
        crate::history::show,
    )?;
    accelerator(&history, VirtualKey::H, VirtualKeyModifiers::Control)?;

    // Font
    let font = menu(&bar, captions, || tr!("Font"), ids::MENU_FONT, "O")?;
    let items = font.Items()?;
    captioned(
        &items,
        captions,
        || tr!("Metrics\u{2026}"),
        ids::MENU_METRICS,
        crate::sheets::metrics,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Apply Suggested Style"),
        ids::MENU_APPLY_SUGGESTION,
        crate::actions::apply_suggestion,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Copy Agent Briefing"),
        ids::MENU_COPY_BRIEFING,
        crate::actions::copy_briefing,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Masters\u{2026}"),
        ids::MENU_MASTERS,
        crate::masters::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Add Style\u{2026}"),
        ids::MENU_ADD_STYLE,
        crate::sheets::add_style,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Remove Style\u{2026}"),
        ids::MENU_REMOVE_STYLE,
        crate::sheets::remove_style,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Notes\u{2026}"),
        ids::MENU_NOTES,
        crate::notes::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Set Kern Pair\u{2026}"),
        ids::MENU_KERN_SET,
        crate::kern_set::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Auto Kern"),
        ids::MENU_AUTO_KERN,
        || crate::long_work::auto_kern(false),
    )?;
    captioned(
        &items,
        captions,
        || tr!("Auto Kern from Words"),
        ids::MENU_AUTO_KERN_WORDS,
        || crate::long_work::auto_kern(true),
    )?;
    let auto_kern_vertical = captioned(
        &items,
        captions,
        || tr!("Auto Kern Vertical"),
        ids::MENU_AUTO_KERN_VERTICAL,
        crate::long_work::auto_kern_vertical,
    )?;
    let stop_auto_kern = captioned(
        &items,
        captions,
        || tr!("Stop Auto Kern"),
        ids::MENU_STOP_AUTO_KERN,
        crate::actions::stop_auto_kern,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Kerning Voice\u{2026}"),
        ids::MENU_KERN_VOICE,
        crate::kern_voice::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Reference Fonts\u{2026}"),
        ids::MENU_REFERENCE_FONTS,
        crate::references::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Kerning Check\u{2026}"),
        ids::MENU_KERNING_CHECK,
        crate::kerning_check::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Join Check\u{2026}"),
        ids::MENU_JOIN_CHECK,
        crate::join_check::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Compare With\u{2026}"),
        ids::MENU_COMPARE,
        crate::compare::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Compare Characters\u{2026}"),
        ids::MENU_COMPARE_CHARS,
        crate::compare_chars::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Compare Text\u{2026}"),
        ids::MENU_COMPARE_TEXT,
        crate::compare_text::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Blind Reading\u{2026}"),
        ids::MENU_BLIND_READING,
        crate::reading::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Pen Advice\u{2026}"),
        ids::MENU_PEN_ADVICE,
        crate::pen_advice::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Hinting Check\u{2026}"),
        ids::MENU_HINT_CHECK,
        crate::hint_check::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Rebuild\u{2026}"),
        ids::MENU_REBUILD,
        crate::rebuild::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Proof\u{2026}"),
        ids::MENU_PROOF,
        crate::proof::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Check\u{2026}"),
        ids::MENU_CHECK,
        crate::check::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Names and Licence\u{2026}"),
        ids::MENU_RENAME,
        crate::sheets::rename,
    )?;
    let vertical_text = ticked(
        &items,
        captions,
        || tr!("Vertical Text"),
        ids::MENU_VERTICAL_TEXT,
        |font| font.vertical,
        crate::actions::set_vertical_text,
    )?;
    let proportional = ticked(
        &items,
        captions,
        || tr!("Proportional Advances"),
        ids::MENU_PROPORTIONAL,
        |font| !font.proportional.is_empty(),
        crate::actions::set_proportional,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Monospace\u{2026}"),
        ids::MENU_MONOSPACE,
        crate::sheets::monospace,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Overshoot and Ink Traps\u{2026}"),
        ids::MENU_OVERSHOOT,
        crate::sheets::overshoot,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Marks\u{2026}"),
        ids::MENU_FONT_MARKS,
        crate::marks::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Kerning Groups\u{2026}"),
        ids::MENU_KERNING_GROUPS,
        crate::groups::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Kerning Pairs\u{2026}"),
        ids::MENU_KERNING_PAIRS,
        crate::kerning_pairs::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Link Look-alikes"),
        ids::MENU_LINK_LOOKALIKES,
        crate::parts::link_look_alikes,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Add Glyphs from Template\u{2026}"),
        ids::MENU_ADD_TEMPLATE,
        crate::add_template::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Add Standard Features\u{2026}"),
        ids::MENU_ADD_FEATURES,
        crate::add_features::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Compose Ligatures\u{2026}"),
        ids::MENU_COMPOSE_LIGATURES,
        crate::sheets::compose_ligatures,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Compose Han\u{2026}"),
        ids::MENU_COMPOSE_HAN,
        crate::compose_han::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Add Code Ligatures"),
        ids::MENU_ADD_CODE_LIGATURES,
        crate::actions::add_code_ligatures,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Spacing & Kerning\u{2026}"),
        ids::MENU_SPACING,
        crate::spacing::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Even the Letters"),
        ids::MENU_EVEN_LETTERS,
        crate::actions::even_letters,
    )?;
    let stale = captioned(
        &items,
        captions,
        || tr!("Lay Out Stale Han Characters"),
        ids::MENU_COMPOSE_STALE,
        crate::long_work::compose_stale,
    )?;
    AutomationProperties::SetHelpText(
        &stale,
        tr!(
            "Lay out again, from the structures that they keep, the composed Han characters that an older layout rule laid out"
        ),
    )?;
    captioned(
        &items,
        captions,
        || tr!("Space All Glyphs"),
        ids::MENU_SPACE_FONT,
        crate::actions::space_font,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Redraw All Glyphs"),
        ids::MENU_REDRAW_FONT,
        crate::long_work::redraw_font,
    )?;
    let join_letters = ticked(
        &items,
        captions,
        || tr!("Join Letters"),
        ids::MENU_JOIN_LETTERS,
        loveletter_font::cursive::is_joined,
        crate::join_letters::set_joining,
    )?;
    let natural_variation = ticked(
        &items,
        captions,
        || tr!("Natural Variation"),
        ids::MENU_NATURAL_VARIATION,
        |font| font.natural_variation.is_some(),
        crate::long_work::natural_variation,
    )?;
    let one_pen = ticked(
        &items,
        captions,
        || tr!("One Pen for Ideographs"),
        ids::MENU_ONE_PEN,
        |font| !font.weight_policy.is_even_colour(),
        crate::long_work::set_one_pen,
    )?;
    let even_colour = captioned(
        &items,
        captions,
        || tr!("Even the Colour"),
        ids::MENU_EVEN_COLOUR,
        crate::long_work::even_colour,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Balance the Set"),
        ids::MENU_BALANCE,
        crate::long_work::balance_set,
    )?;
    separator(&items)?;
    captioned(
        &items,
        captions,
        || tr!("More Commands\u{2026}"),
        ids::MENU_MORE_COMMANDS,
        on(Shell::more_commands),
    )?;

    // Glyph
    let glyph = menu(&bar, captions, || tr!("Glyph"), ids::MENU_GLYPH, "G")?;
    let items = glyph.Items()?;
    captioned(
        &items,
        captions,
        || tr!("New Glyph\u{2026}"),
        ids::MENU_GLYPH_NEW,
        crate::sheets::new_glyph,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Derive Glyph"),
        ids::MENU_GLYPH_DERIVE,
        crate::actions::derive_glyph,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Derive All Glyphs"),
        ids::MENU_GLYPH_DERIVE_ALL,
        crate::actions::derive_all,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Delete Glyph"),
        ids::MENU_GLYPH_DELETE,
        crate::actions::delete_glyph,
    )?;
    let redraw_ligature = captioned(
        &items,
        captions,
        || tr!("Redraw Ligature"),
        ids::MENU_GLYPH_REDRAW_LIGATURE,
        crate::actions::redraw_ligature,
    )?;
    let absorb = captioned(
        &items,
        captions,
        || tr!("Absorb Outline Overrides"),
        ids::MENU_GLYPH_ABSORB,
        crate::actions::absorb_overrides,
    )?;
    let fit_skeleton = captioned(
        &items,
        captions,
        || tr!("Fit Skeleton to Outline"),
        ids::MENU_GLYPH_FIT_SKELETON,
        crate::actions::fit_skeleton,
    )?;
    let left_form = captioned(
        &items,
        captions,
        || tr!("Draw Left Form"),
        ids::MENU_GLYPH_LEFT_FORM,
        crate::actions::draw_left_form,
    )?;
    let wide_form = captioned(
        &items,
        captions,
        || tr!("Draw Wide Form"),
        ids::MENU_GLYPH_WIDE_FORM,
        crate::actions::draw_wide_form,
    )?;
    let add_flourish = captioned(
        &items,
        captions,
        || tr!("Add Flourish"),
        ids::MENU_GLYPH_FLOURISH,
        crate::actions::add_flourish,
    )?;
    let remove_flourish = captioned(
        &items,
        captions,
        || tr!("Remove Flourish"),
        ids::MENU_GLYPH_REMOVE_FLOURISH,
        crate::actions::remove_flourish,
    )?;
    separator(&items)?;
    captioned(
        &items,
        captions,
        || tr!("Advance\u{2026}"),
        ids::MENU_GLYPH_ADVANCE,
        crate::sheets::advance,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Sidebearings\u{2026}"),
        ids::MENU_GLYPH_SIDEBEARINGS,
        crate::sheets::sidebearings,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Transform\u{2026}"),
        ids::MENU_GLYPH_TRANSFORM,
        crate::sheets::transform,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Aperture\u{2026}"),
        ids::MENU_GLYPH_APERTURE,
        crate::sheets::aperture,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Unicode\u{2026}"),
        ids::MENU_GLYPH_UNICODES,
        crate::sheets::unicodes,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Make Alternate\u{2026}"),
        ids::MENU_GLYPH_ALTERNATE,
        crate::alternate::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Shaping\u{2026}"),
        ids::MENU_GLYPH_SHAPING,
        crate::sheets::shaping,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Reordering\u{2026}"),
        ids::MENU_GLYPH_REORDERING,
        crate::sheets::reordering,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Compose from Structure\u{2026}"),
        ids::MENU_GLYPH_STRUCTURE,
        crate::sheets::compose_structure,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Copy From Font\u{2026}"),
        ids::MENU_GLYPH_COPY,
        crate::sheets::copy_glyph,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Anchors\u{2026}"),
        ids::MENU_GLYPH_ANCHORS,
        crate::sheets::anchors,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Marks in Glyph\u{2026}"),
        ids::MENU_GLYPH_MARKS,
        crate::placements::show,
    )?;
    captioned(
        &items,
        captions,
        || tr!("Parts in Glyph\u{2026}"),
        ids::MENU_GLYPH_PARTS,
        crate::parts::show,
    )?;

    // Help
    let help = menu(&bar, captions, || tr!("Help"), ids::MENU_HELP, "H")?;
    let items = help.Items()?;
    captioned(
        &items,
        captions,
        || tr!("About Loveletter"),
        ids::MENU_ABOUT,
        on(Shell::about),
    )?;

    Ok(Menus {
        bar,
        undo,
        redo,
        recent,
        vertical_text,
        proportional,
        one_pen,
        stop_auto_kern,
        auto_kern_vertical,
        join_letters,
        natural_variation,
        even_colour,
        left_form,
        wide_form,
        add_flourish,
        remove_flourish,
        redraw_ligature,
        absorb,
        fit_skeleton,
    })
}
