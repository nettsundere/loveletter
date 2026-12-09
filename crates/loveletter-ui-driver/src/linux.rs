//! Linux driver over AT-SPI2 (the GNOME accessibility bus) via `atspi`.
//!
//! The driver finds a control by its AT-SPI `AccessibleId`, the field that
//! AT-SPI keeps for tests and that no screen reader reads aloud. GTK fills
//! it from GTK 4.22 on, so the app under test needs GTK 4.22 or later.
//!
//! Run under a session bus and a display, for example:
//! `dbus-run-session -- xvfb-run -a env GTK_A11Y=atspi cargo test -p loveletter-ui-blackbox --features ui`

use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};

use atspi::ObjectRefOwned;
use atspi::proxy::accessible::{AccessibleProxy, ObjectRefExt};
use atspi::proxy::proxy_ext::ProxyExt;
use tokio::runtime::Runtime;

mod unanswered;
use unanswered::asked;

use crate::{
    Chord, DriveError, Driver, Element, FOCUSED_FIELD, FocusNode, FocusPath, Frame, Presence,
    QUIT_TIMEOUT, Result, TreeNode, find_timeout, poll,
};

#[derive(Debug, Clone)]
pub struct RawElement(ObjectRefOwned);

/// The result of each `find`, memoized by identifier. An expectation that
/// polls for its value then searches once and reads the cached node after
/// that. The cache is dropped after every action that changes the tree. A
/// cached node that no longer responds is dropped on the next lookup and
/// looked up afresh.
#[derive(Debug, Default)]
struct TreeCache(HashMap<String, ObjectRefOwned>);

#[derive(Debug)]
pub struct LinuxDriver {
    child: Child,
    rt: Runtime,
    conn: AccessibilityBus,
    app: ObjectRefOwned,
    /// The title of the window that the scenario last pressed or typed into.
    /// Keys go to it, as they go to the window that a person last clicked.
    touched_window: std::cell::RefCell<Option<String>>,
    /// After a press that no window has followed yet: the X window that had
    /// the keyboard focus when the press was made. The app may still move
    /// the keyboard to another of its windows, so the next key looks again
    /// (see `follow_the_keyboard`). Empty once a window followed, and after
    /// every later touch.
    keyboard_at_press: std::cell::RefCell<Option<String>>,
    /// The identifiers seen so far, dropped after every action that
    /// changes the tree (a press, set, key or focus).
    cache: std::cell::RefCell<TreeCache>,
    /// Whether `LOVELETTER_UI_TIMES` requests the walk totals at quit.
    times: bool,
    /// How long the tree walks took and how many there were, for `times`.
    walk_ns: std::cell::Cell<u128>,
    walk_runs: std::cell::Cell<u64>,
}

/// The driver's connection to the accessibility bus.
///
/// atspi's own `AccessibilityConnection` also keeps a list of peers. For
/// that it reads the bus's `NameOwnerChanged` signals in a task, and for
/// each name that joins the bus it asks that name for an address and waits
/// for the answer. Another driver's connection never answers such a call,
/// so the task stopped reading the signals. The connection keeps 64 unread
/// signals, and then it reads nothing more from the bus, the replies to the
/// driver's own calls among them. In a run of scenarios side by side, one
/// scenario's driver then got no answer at all (item 559). The driver needs
/// none of the peers, so it opens a plain connection and subscribes to no
/// signal.
#[derive(Debug, Clone)]
struct AccessibilityBus(atspi::zbus::Connection);

impl AccessibilityBus {
    /// Ask the session bus where the accessibility bus is, and connect to it.
    async fn open() -> atspi::zbus::Result<Self> {
        let session = atspi::zbus::Connection::session().await?;
        let address = atspi::proxy::bus::BusProxy::new(&session)
            .await?
            .get_address()
            .await?;
        let bus = atspi::zbus::connection::Builder::address(address.as_str())?
            .build()
            .await?;
        Ok(AccessibilityBus(bus))
    }

    fn connection(&self) -> &atspi::zbus::Connection {
        &self.0
    }

    /// The desktop: the registry's root, whose children are the
    /// applications.
    async fn root_accessible_on_registry(&self) -> atspi::zbus::Result<AccessibleProxy<'_>> {
        AccessibleProxy::builder(&self.0)
            .destination("org.a11y.atspi.Registry")?
            .cache_properties(atspi::zbus::proxy::CacheProperties::No)
            .build()
            .await
    }
}

/// The title of the window that `obj` sits in.
async fn window_title_of(conn: &AccessibilityBus, obj: &ObjectRefOwned) -> Option<String> {
    let mut current = obj.clone();
    for _ in 0..40 {
        let p = proxy(conn, &current).await?;
        let role = asked("GetRole", &current, p.get_role()).await.ok()?;
        if matches!(role, atspi::Role::Frame | atspi::Role::Window) {
            return p.name().await.ok().filter(|n| !n.is_empty());
        }
        let parent = asked("Get Parent", &current, p.parent()).await.ok()?;
        if parent.is_null() {
            return None;
        }
        // A dialog that is a window of its own (GTK's print dialog) sits
        // right under the application. A dialog drawn inside a window (a
        // libadwaita dialog) belongs to that window, so the walk goes on.
        if role == atspi::Role::Dialog
            && let Some(above) = proxy(conn, &parent).await
            && above.get_role().await.ok() == Some(atspi::Role::Application)
        {
            return p.name().await.ok().filter(|n| !n.is_empty());
        }
        current = parent;
    }
    None
}

/// A proxy for `obj`, or `None` when `obj` is the null reference.
///
/// AT-SPI marks the top of the tree with the null reference: an empty bus
/// name and the path `/org/a11y/atspi/null`. The registry gives it as the
/// parent of the desktop. atspi reads a `Parent` property into an ordinary
/// reference, so `is_null()` misses it there. A call to it would go out with
/// an empty destination. The bus drops a connection that sends such a
/// message, and every later call of the driver then fails with a broken
/// pipe. So no call goes to it: a walk up the tree ends here.
async fn proxy<'a>(
    conn: &'a AccessibilityBus,
    obj: &'a ObjectRefOwned,
) -> Option<AccessibleProxy<'a>> {
    if obj.is_null()
        || obj.name_as_str().is_none_or(str::is_empty)
        || obj.path_as_str() == "/org/a11y/atspi/null"
    {
        return None;
    }
    obj.as_accessible_proxy(conn.connection()).await.ok()
}

/// The application node of the process that this driver launched. Every
/// loveletter on the bus has the same name. A scenario whose Quit could not
/// be reached leaves its app behind. So the name alone could attach the next
/// driver to a stale app, whose deleted font fills its status line. The bus
/// knows which process owns each connection, and the driver matches on that.
async fn find_application(conn: &AccessibilityBus, pid: u32) -> Option<ObjectRefOwned> {
    let root = conn.root_accessible_on_registry().await.ok()?;
    let apps = root.get_children().await.ok()?;
    let bus = atspi::zbus::fdo::DBusProxy::new(conn.connection())
        .await
        .ok()?;
    for app in apps {
        let Some(name) = app.name() else {
            continue;
        };
        let owner = bus
            .get_connection_unix_process_id(name.clone().into())
            .await
            .ok();
        if owner == Some(pid) {
            return Some(app);
        }
    }
    None
}

/// The index of a node's activation action, when it has one. GTK calls it
/// `click` and exposes it only on the widget that is really the control. A
/// drop-down or a menu button has none of its own: the button that it draws
/// inside itself has it (see `inner_button`).
async fn click_index(p: &AccessibleProxy<'_>) -> Option<i32> {
    let proxies = p.proxies().await.ok()?;
    let action = proxies.action().await.ok()?;
    let count = action.n_actions().await.ok()?;
    // A button names its action "click", and a check button or a switch may
    // name it "activate" or "toggle". A widget with a single action of
    // another name means that action.
    for index in 0..count {
        let name = action.get_name(index).await.unwrap_or_default();
        if matches!(name.as_str(), "click" | "press" | "activate" | "toggle") {
            return Some(index);
        }
    }
    (count == 1).then_some(0)
}

/// How many nodes the driver queries at once. Each query is a round trip
/// over the bus, and GTK answers them one after another on its main thread
/// either way. Sent together, the queries for a level of a thousand cells
/// cost the thousand answers, not a thousand waits.
const IN_FLIGHT: usize = 64;

/// Whether an object still responds on the bus. A node cached from an
/// earlier walk is gone (closed, rebuilt) if its role can no longer be read.
async fn alive(conn: &AccessibilityBus, obj: &ObjectRefOwned) -> bool {
    let Some(p) = proxy(conn, obj).await else {
        return false;
    };
    asked("GetRole", obj, p.get_role()).await.is_ok()
}

/// What a node returns when queried about `id`: whether it carries the
/// identifier, and its children.
struct Answer {
    obj: ObjectRefOwned,
    identified: bool,
    kids: Vec<ObjectRefOwned>,
}

/// Whether a remembered node is still shown. An app can hide a widget and
/// keep it (a progress line that goes when the work ends). GTK then leaves
/// the node off its parent's children, so a walk no longer finds it, but
/// the node itself can still answer, and "it answers" then reads as "it is
/// there". A hidden node often carries no `Showing` state, but not always
/// (see [`listed_by_its_parent`]). A node that does not say counts as shown,
/// so that nothing else changes.
async fn shown(conn: &AccessibilityBus, obj: &ObjectRefOwned) -> bool {
    let Some(p) = proxy(conn, obj).await else {
        return false;
    };
    asked("GetState", obj, p.get_state())
        .await
        .map_or(true, |state| state.contains(atspi::State::Showing))
}

/// Whether the parent of a remembered node still lists it among its
/// children. GTK takes a hidden widget off its parent's children, and the
/// widget's own node can go on answering with `Showing` and `Visible` in
/// its state: on 2026-11-27 the hidden progress line of the command sheet
/// did, while a walk of the tree no longer found it. A walk is what a
/// screen reader does, so the parent's list says what a person meets. A
/// node whose parent does not answer counts as listed, so that nothing
/// else changes.
async fn listed_by_its_parent(conn: &AccessibilityBus, obj: &ObjectRefOwned) -> bool {
    let Some(p) = proxy(conn, obj).await else {
        return false;
    };
    let Ok(parent) = asked("Get Parent", obj, p.parent()).await else {
        return true;
    };
    let Some(parent_proxy) = proxy(conn, &parent).await else {
        return true;
    };
    asked("GetChildren", &parent, parent_proxy.get_children())
        .await
        .map_or(true, |children| children.contains(obj))
}

/// The identifier that the shell gave a node: its AT-SPI `AccessibleId`.
/// AT-SPI keeps this field for tests, apart from the name and the
/// description that a screen reader reads aloud. GTK fills it from the
/// widget's buildable id, from GTK 4.22 on.
/// What a screen reader reads for the node besides its value: its name and
/// its description. Empty texts are left out.
async fn said(p: &AccessibleProxy<'_>) -> Vec<String> {
    [p.name().await, p.description().await]
        .into_iter()
        .flatten()
        .filter(|said| !said.trim().is_empty())
        .collect()
}

async fn identifier_of(p: &AccessibleProxy<'_>) -> String {
    p.accessible_id().await.unwrap_or_default()
}

/// Query one node for its identifier and its children.
async fn ask(conn: AccessibilityBus, obj: ObjectRefOwned, id: &str) -> Option<Answer> {
    let p = proxy(&conn, &obj).await?;
    let identified = asked("Get AccessibleId", &obj, identifier_of(&p)).await == id;
    let kids = asked("GetChildren", &obj, p.get_children())
        .await
        .map(|kids| kids.into_iter().filter(|k| !k.is_null()).collect())
        .unwrap_or_default();
    Some(Answer {
        obj,
        identified,
        kids,
    })
}

/// Query every node of one level of the tree at once, in the level's order.
/// Each query is a round trip over the bus, and GTK answers them one after
/// another on its main thread either way. Sent together, the queries for a
/// level of a thousand cells cost the thousand answers, not a thousand waits.
async fn ask_all(
    conn: &AccessibilityBus,
    level: &[ObjectRefOwned],
    id: &str,
) -> Vec<Option<Answer>> {
    let mut answers: Vec<Option<Answer>> = Vec::with_capacity(level.len());
    answers.resize_with(level.len(), || None);
    for chunk_start in (0..level.len()).step_by(IN_FLIGHT) {
        let mut set = tokio::task::JoinSet::new();
        for (index, obj) in level.iter().enumerate().skip(chunk_start).take(IN_FLIGHT) {
            let conn = conn.clone();
            let obj = obj.clone();
            let id = id.to_owned();
            set.spawn(async move { (index, ask(conn, obj, &id).await) });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((index, answer)) = joined {
                answers[index] = answer;
            }
        }
    }
    answers
}

/// Walk the tree looking for the node whose identifier is `id`, breadth
/// first. The shell gives each identifier to one control, so the walk stops
/// at the first node that carries it. A long list (the glyph grid) is
/// searched last.
async fn find_by_id(
    conn: &AccessibilityBus,
    root: &ObjectRefOwned,
    id: &str,
) -> Option<ObjectRefOwned> {
    let mut level: Vec<ObjectRefOwned> = vec![root.clone()];
    let mut long_lists: Vec<ObjectRefOwned> = Vec::new();
    let mut asked = 0usize;
    loop {
        if level.is_empty() {
            if long_lists.is_empty() {
                break;
            }
            level = std::mem::take(&mut long_lists);
        }
        let mut next: Vec<ObjectRefOwned> = Vec::new();
        for answer in ask_all(conn, &level, id).await.into_iter().flatten() {
            if answer.identified {
                return Some(answer.obj);
            }
            if answer.kids.len() > LONG_LIST {
                long_lists.extend(answer.kids);
            } else {
                next.extend(answer.kids);
            }
        }
        asked += level.len();
        if asked + next.len() + long_lists.len() > 20_000 {
            break;
        }
        level = next;
    }
    None
}

/// The first node under `root` whose name is `name` and that shows, breadth
/// first: an item of a list, as a person reads it.
async fn find_by_name(
    conn: &AccessibilityBus,
    root: &ObjectRefOwned,
    name: &str,
) -> Option<ObjectRefOwned> {
    let mut queue: Vec<ObjectRefOwned> = vec![root.clone()];
    let mut seen = 0usize;
    while seen < queue.len() {
        let obj = queue[seen].clone();
        seen += 1;
        let Some(p) = proxy(conn, &obj).await else {
            continue;
        };
        if seen > 1
            && asked("Get Name", &obj, p.name())
                .await
                .is_ok_and(|n| n == name)
            && shown(conn, &obj).await
        {
            return Some(obj);
        }
        if let Ok(kids) = asked("GetChildren", &obj, p.get_children()).await {
            queue.extend(kids.into_iter().filter(|k| !k.is_null()));
        }
        if queue.len() > 20_000 {
            break;
        }
    }
    None
}

/// The button that a drop-down or a menu button draws inside itself. GTK
/// gives the outer widget no action: a person presses the button inside it,
/// and so does the driver. `None` for any other control.
async fn inner_button(conn: &AccessibilityBus, p: &AccessibleProxy<'_>) -> Option<ObjectRefOwned> {
    if !matches!(
        p.get_role().await.ok()?,
        atspi::Role::ComboBox | atspi::Role::Button
    ) {
        return None;
    }
    for kid in p.get_children().await.ok()? {
        let Some(k) = proxy(conn, &kid).await else {
            continue;
        };
        if matches!(
            k.get_role().await,
            Ok(atspi::Role::ToggleButton | atspi::Role::Button)
        ) && click_index(&k).await.is_some()
        {
            return Some(kid);
        }
    }
    None
}

/// How many children make a list long enough to search last.
const LONG_LIST: usize = 200;

/// `control` and the nodes above it, which are never mistaken for the
/// drop-down's list. A preferences row is a list item too, and keeps the
/// focus of its own window.
async fn own_line(conn: &AccessibilityBus, control: &ObjectRefOwned) -> Vec<ObjectRefOwned> {
    let mut own = vec![control.clone()];
    let mut current = control.clone();
    for _ in 0..12 {
        let Some(p) = proxy(conn, &current).await else {
            break;
        };
        match p.parent().await {
            Ok(parent) if !parent.is_null() => {
                own.push(parent.clone());
                current = parent;
            }
            _ => break,
        }
    }
    own
}

/// What one node of the tree reports about itself, for the search for an
/// open list's current item: its state when it is a list item, and its
/// children.
struct ItemAnswer {
    obj: ObjectRefOwned,
    state: Option<atspi::StateSet>,
    kids: Vec<ObjectRefOwned>,
}

async fn ask_item(conn: AccessibilityBus, obj: ObjectRefOwned) -> Option<ItemAnswer> {
    let p = proxy(&conn, &obj).await?;
    let state = if asked("GetRole", &obj, p.get_role()).await.ok() == Some(atspi::Role::ListItem) {
        asked("GetState", &obj, p.get_state()).await.ok()
    } else {
        None
    };
    let kids = asked("GetChildren", &obj, p.get_children())
        .await
        .map(|kids| kids.into_iter().filter(|k| !k.is_null()).collect())
        .unwrap_or_default();
    Some(ItemAnswer { obj, state, kids })
}

/// What a node returns when asked whether it has the keyboard focus.
struct FocusAnswer {
    obj: ObjectRefOwned,
    focused: bool,
    kids: Vec<ObjectRefOwned>,
}

async fn ask_focus(conn: AccessibilityBus, obj: ObjectRefOwned) -> Option<FocusAnswer> {
    let p = proxy(&conn, &obj).await?;
    let focused = asked("GetState", &obj, p.get_state())
        .await
        .is_ok_and(|s| s.contains(atspi::State::Focused));
    let kids = asked("GetChildren", &obj, p.get_children())
        .await
        .map(|kids| kids.into_iter().filter(|k| !k.is_null()).collect())
        .unwrap_or_default();
    Some(FocusAnswer { obj, focused, kids })
}

/// Under `root`, the node whose state holds FOCUSED. GTK sets it on the
/// focus widget of the active window only. The tree is asked a level at a
/// time, every node of a level at once, and a long list (the glyph grid) is
/// searched last, as `find_by_id` does.
async fn find_focused(conn: &AccessibilityBus, root: &ObjectRefOwned) -> Option<ObjectRefOwned> {
    let mut level: Vec<ObjectRefOwned> = vec![root.clone()];
    let mut long_lists: Vec<ObjectRefOwned> = Vec::new();
    let mut asked = 0usize;
    loop {
        if level.is_empty() {
            if long_lists.is_empty() {
                return None;
            }
            level = std::mem::take(&mut long_lists);
        }
        let mut answers: Vec<Option<FocusAnswer>> = Vec::with_capacity(level.len());
        answers.resize_with(level.len(), || None);
        for chunk_start in (0..level.len()).step_by(IN_FLIGHT) {
            let mut set = tokio::task::JoinSet::new();
            for (index, obj) in level.iter().enumerate().skip(chunk_start).take(IN_FLIGHT) {
                let conn = conn.clone();
                let obj = obj.clone();
                set.spawn(async move { (index, ask_focus(conn, obj).await) });
            }
            while let Some(joined) = set.join_next().await {
                if let Ok((index, answer)) = joined {
                    answers[index] = answer;
                }
            }
        }
        let mut next = Vec::new();
        for answer in answers.into_iter().flatten() {
            if answer.focused {
                return Some(answer.obj);
            }
            if answer.kids.len() > LONG_LIST {
                long_lists.extend(answer.kids);
            } else {
                next.extend(answer.kids);
            }
        }
        asked += level.len();
        if asked + next.len() + long_lists.len() > 20_000 {
            return None;
        }
        level = next;
    }
}

/// Under `root`, the text field that has the keyboard focus. GTK may set
/// FOCUSED on the editor inside an entry, so the node that takes text is the
/// focused node or one of the two nodes above it. `None` when the focus is
/// on no text field.
async fn focused_text_field(
    conn: &AccessibilityBus,
    root: &ObjectRefOwned,
) -> Option<ObjectRefOwned> {
    let mut current = find_focused(conn, root).await?;
    for _ in 0..3 {
        let p = proxy(conn, &current).await?;
        if p.proxies().await.ok()?.editable_text().await.is_ok() {
            return Some(current);
        }
        current = p.parent().await.ok()?;
    }
    None
}

/// Under `root`, the current item of an open list and its text. It is the
/// list item with the keyboard focus, else a selected one on screen (a
/// drop-down's list selects the item that the keys move to). List items in
/// `own` do not count.
///
/// Only the items on screen exist in the tree, since a long list builds rows
/// only for what it shows. So the driver walks a drop-down's list with the
/// keyboard rather than reading it whole. It looks up the current item
/// afresh after every key, because the rows are rebuilt as the list scrolls.
/// The tree is queried a level at a time, every node of a level at once, and
/// a long list (the glyph grid) is not entered.
async fn current_item_reading(
    conn: &AccessibilityBus,
    root: &ObjectRefOwned,
    own: &[ObjectRefOwned],
) -> Option<(ObjectRefOwned, String)> {
    let mut level: Vec<ObjectRefOwned> = vec![root.clone()];
    let mut asked = 0usize;
    let mut selected: Option<ObjectRefOwned> = None;
    let mut focused: Option<ObjectRefOwned> = None;
    while !level.is_empty() && asked < 20_000 && focused.is_none() {
        let mut answers: Vec<Option<ItemAnswer>> = Vec::with_capacity(level.len());
        answers.resize_with(level.len(), || None);
        for chunk_start in (0..level.len()).step_by(IN_FLIGHT) {
            let mut set = tokio::task::JoinSet::new();
            for (index, obj) in level.iter().enumerate().skip(chunk_start).take(IN_FLIGHT) {
                let conn = conn.clone();
                let obj = obj.clone();
                set.spawn(async move { (index, ask_item(conn, obj).await) });
            }
            while let Some(joined) = set.join_next().await {
                if let Ok((index, answer)) = joined {
                    answers[index] = answer;
                }
            }
        }
        asked += level.len();
        let mut next = Vec::new();
        for answer in answers.into_iter().flatten() {
            if let Some(state) = &answer.state
                && !own.contains(&answer.obj)
            {
                if state.contains(atspi::State::Focused) {
                    focused = Some(answer.obj.clone());
                    break;
                }
                if selected.is_none()
                    && state.contains(atspi::State::Selected)
                    && state.contains(atspi::State::Showing)
                {
                    selected = Some(answer.obj.clone());
                }
            }
            if answer.kids.len() <= LONG_LIST {
                next.extend(answer.kids);
            }
        }
        level = next;
    }
    let item = focused.or(selected)?;
    let reading = item_reading(conn, &item).await;
    Some((item, reading))
}

/// The text of a list item: its own name, or the first name among what it
/// holds (a drop-down's row is a label in a box).
async fn item_reading(conn: &AccessibilityBus, item: &ObjectRefOwned) -> String {
    let mut queue = vec![item.clone()];
    let mut seen = 0usize;
    while seen < queue.len() && seen < 16 {
        let obj = queue[seen].clone();
        seen += 1;
        let Some(node) = proxy(conn, &obj).await else {
            continue;
        };
        if let Ok(name) = node.name().await
            && !name.is_empty()
        {
            return name;
        }
        if let Ok(kids) = node.get_children().await {
            queue.extend(kids.into_iter().filter(|k| !k.is_null()));
        }
    }
    String::new()
}

/// The current item of `list` and its text: the selected one, else the one
/// with the keyboard focus. On Return, a drop-down's list chooses its
/// selected row, whichever row has the focus. The arrows move both
/// together, but a row that the pointer enters is selected alone.
async fn list_current_item(
    conn: &AccessibilityBus,
    list: &ObjectRefOwned,
) -> Option<(ObjectRefOwned, String)> {
    let items = proxy(conn, list).await?.get_children().await.ok()?;
    let mut states = Vec::with_capacity(items.len());
    for item in items.into_iter().filter(|k| !k.is_null()) {
        if let Some(p) = proxy(conn, &item).await
            && let Ok(state) = p.get_state().await
        {
            states.push((item, state));
        }
    }
    let item = states
        .iter()
        .find(|(_, s)| s.contains(atspi::State::Selected))
        .or_else(|| {
            states
                .iter()
                .find(|(_, s)| s.contains(atspi::State::Focused))
        })
        .map(|(item, _)| item.clone())?;
    let reading = item_reading(conn, &item).await;
    Some((item, reading))
}

/// What a GTK drop-down shows: the label of the chosen item, drawn inside
/// its button. The driver finds a drop-down by its own identifier, and may
/// be handed the button inside it. Once a caption names the drop-down (a
/// label whose mnemonic widget it is), its own accessible name differs from
/// what it shows. A screen reader then announces "Compose:" and then the
/// item. `None` for any other control, or a drop-down that shows nothing.
async fn drop_down_shows(conn: &AccessibilityBus, obj: &ObjectRefOwned) -> Option<String> {
    let p = proxy(conn, obj).await?;
    let button = match p.get_role().await.ok()? {
        atspi::Role::ComboBox => {
            let mut button = None;
            for kid in p.get_children().await.ok()? {
                if let Some(k) = proxy(conn, &kid).await
                    && k.get_role().await.ok() == Some(atspi::Role::ToggleButton)
                {
                    button = Some(kid);
                    break;
                }
            }
            button?
        }
        atspi::Role::ToggleButton => {
            let parent = p.parent().await.ok().filter(|o| !o.is_null())?;
            let parent_role = proxy(conn, &parent).await?.get_role().await.ok()?;
            if parent_role != atspi::Role::ComboBox {
                return None;
            }
            obj.clone()
        }
        _ => return None,
    };
    // The button holds a box, the item's row and its label, and the arrow.
    let mut queue = vec![button];
    let mut seen = 0usize;
    while seen < queue.len() && seen < 32 {
        let node = queue[seen].clone();
        seen += 1;
        let Some(n) = proxy(conn, &node).await else {
            continue;
        };
        if seen > 1
            && n.get_role().await.ok() == Some(atspi::Role::Label)
            && let Ok(name) = n.name().await
            && !name.is_empty()
        {
            return Some(name);
        }
        if let Ok(kids) = n.get_children().await {
            queue.extend(kids.into_iter().filter(|k| !k.is_null()));
        }
    }
    None
}

/// Whether a node of `role` shows what it is through its name. Any other
/// node that has no text says what it shows in its description.
fn shows_its_name(role: atspi::Role) -> bool {
    matches!(
        role,
        atspi::Role::Button
            | atspi::Role::ToggleButton
            | atspi::Role::CheckBox
            | atspi::Role::RadioButton
            | atspi::Role::MenuItem
            | atspi::Role::CheckMenuItem
            | atspi::Role::RadioMenuItem
            | atspi::Role::Link
            | atspi::Role::ListItem
            | atspi::Role::PageTab
            | atspi::Role::Heading
            | atspi::Role::Frame
            | atspi::Role::Window
            | atspi::Role::Dialog
    )
}

/// The list that `item` sits in.
async fn list_of(conn: &AccessibilityBus, item: &ObjectRefOwned) -> Option<ObjectRefOwned> {
    proxy(conn, item)
        .await?
        .parent()
        .await
        .ok()
        .filter(|list| !list.is_null())
}

/// Where an X window is on the display and how large it is: `(x, y, width,
/// height)`. A window that starts left of or above the display counts from
/// the display's edge.
fn x_geometry(id: &str) -> Option<(u32, u32, u32, u32)> {
    let out = Command::new("xdotool")
        .args(["getwindowgeometry", "--shell", id])
        .output()
        .ok()?;
    geometry_from(&String::from_utf8_lossy(&out.stdout))
}

/// Read xdotool's `--shell` lines (`X=280`, `Y=272`, `WIDTH=720`,
/// `HEIGHT=480`).
fn geometry_from(text: &str) -> Option<(u32, u32, u32, u32)> {
    let value = |key: &str| -> Option<i64> {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))?
            .parse()
            .ok()
    };
    let (x, y) = (value("X")?, value("Y")?);
    let (width, height) = (value("WIDTH")?, value("HEIGHT")?);
    // A part that hangs off the display's left or top edge is not in the
    // picture of the display.
    let width = width + x.min(0);
    let height = height + y.min(0);
    Some((
        u32::try_from(x.max(0)).ok()?,
        u32::try_from(y.max(0)).ok()?,
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
    ))
}

/// Send one key chord, in xdotool's spelling, to whatever window has the
/// keyboard focus now. `chord` is the scenario's spelling, for the error.
/// The keys of `chord` as `xdotool` names them, joined by `+`.
fn xdotool_keys(chord: &str) -> Result<String> {
    let c = Chord::parse(&crate::normalize_chord(chord))?;
    let mut parts = Vec::new();
    if c.ctrl {
        parts.push("ctrl");
    }
    if c.cmd {
        parts.push("super");
    }
    if c.alt {
        parts.push("alt");
    }
    if c.shift {
        parts.push("shift");
    }
    // xdotool takes X keysym names, which differ from the scenario's own
    // spelling: it wants `Right`, not `right`. It *ignores* a name that it
    // does not know, so a step would pass without the key ever arriving.
    let key = match c.key.as_str() {
        "return" | "enter" => "Return".to_owned(),
        "home" => "Home".to_owned(),
        "escape" | "esc" => "Escape".to_owned(),
        "delete" | "backspace" => "BackSpace".to_owned(),
        "tab" => "Tab".to_owned(),
        "left" => "Left".to_owned(),
        "right" => "Right".to_owned(),
        "up" => "Up".to_owned(),
        "down" => "Down".to_owned(),
        "page_up" | "pageup" => "Prior".to_owned(),
        "page_down" | "pagedown" => "Next".to_owned(),
        "[" => "bracketleft".to_owned(),
        "]" => "bracketright".to_owned(),
        "=" => "equal".to_owned(),
        "-" => "minus".to_owned(),
        k => k.to_owned(),
    };
    parts.push(&key);
    Ok(parts.join("+"))
}

fn send_key(chord: &str, verb: &str, keys: &str) -> Result<()> {
    let out = Command::new("xdotool")
        .arg(verb)
        .arg(keys)
        .output()
        .map_err(|e| DriveError::Key(format!("{chord}: xdotool: {e}")))?;
    if !out.status.success() {
        return Err(DriveError::Key(format!(
            "{chord}: xdotool exited {}",
            out.status
        )));
    }
    // For a name that it does not know, xdotool prints a warning on stdout,
    // exits with status 0, and sends no key. Report it, rather than let the
    // step look as if the app had ignored a real press.
    let said = String::from_utf8_lossy(&out.stdout);
    if said.contains("No such key name") {
        return Err(DriveError::Key(format!(
            "{chord}: xdotool: {}",
            said.trim()
        )));
    }
    Ok(())
}

/// A popover on screen: where its coordinates start, and the window that it is.
#[derive(Debug, Clone, Copy)]
struct Popup {
    origin: (i32, i32),
    area: (i32, i32, i32, i32),
}

/// Move the pointer onto `(x, y)` to click there, as a person's hand does.
/// When the pointer already rests on the spot (the last click's, a control
/// clicked again), it is first moved a pixel off and back. Once the window
/// under a resting pointer had changed (the editor opened on another
/// glyph), GTK 4 on X11 let a click with no motion before it reach nothing.
/// A check box clicked a second time then stayed as it was.
fn pointer_onto(x: i32, y: i32) {
    if pointer_location() == Some((x, y)) {
        pointer_to(x, y - 1);
    }
    pointer_to(x, y);
}

/// Move the pointer to `(x, y)` and wait until it is there. xdotool's
/// `mousemove --sync` waits for the pointer to move. When the pointer is
/// there already, it waits for a move that never comes (a Join Letters press
/// lost seventeen seconds that way). So a pointer in place is left where it
/// is.
fn pointer_to(x: i32, y: i32) {
    let here = Command::new("xdotool")
        .args(["getmouselocation", "--shell"])
        .output()
        .ok()
        .and_then(|o| {
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            let field = |name: &str| -> Option<i32> {
                text.lines()
                    .find_map(|l| l.strip_prefix(name)?.strip_prefix('=')?.trim().parse().ok())
            };
            Some((field("X")?, field("Y")?))
        });
    if here == Some((x, y)) {
        return;
    }
    let _ = Command::new("xdotool")
        .args(["mousemove", "--sync", &x.to_string(), &y.to_string()])
        .output();
}

/// `LOVELETTER_UI_TREE=1`: write to the error output which window the
/// driver sends a key to, and why. The time is the clock's, in
/// milliseconds, so that the lines sort with the app's own lines.
fn say_keyboard(what: impl FnOnce() -> String) {
    if std::env::var_os("LOVELETTER_UI_TREE").is_some() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        eprintln!("keyboard: {now} driver: {}", what());
    }
}

/// Whether the keyboard focus went from the window `before` to another of
/// the app's `windows`: `now` has it, and `now` is the app's. A focus that
/// stayed, or that went to another program's window, did not.
fn moved_within_the_app(before: Option<&str>, now: &str, windows: &[String]) -> bool {
    Some(now) != before && windows.iter().any(|w| w == now)
}

/// Whether the window manager manages the X window `window`, so that it can
/// give the window the keyboard focus. A window manager that follows the
/// desktop standard (EWMH, which openbox and the desktops follow) names the
/// desktop of each window that it manages. A popup and GDK's hidden window
/// are not managed, and have no desktop.
fn managed(window: &str) -> bool {
    Command::new("xdotool")
        .args(["get_desktop_for_window", window])
        .output()
        .is_ok_and(|o| {
            o.status.success()
                && String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<i64>()
                    .is_ok()
        })
}

/// The X window that the window manager has given the keyboard focus to.
fn active_x_window() -> Option<String> {
    Command::new("xdotool")
        .arg("getactivewindow")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|w| !w.is_empty())
}

impl LinuxDriver {
    /// Run one accessibility call to its end. A request that the bus loses
    /// never answers, and the driver waited for it for good: the step's own
    /// time limit cannot fire while a call holds the thread, and one lost
    /// reply held `add_template` and the whole Linux gate for 53 minutes. So
    /// a call gets twice the step's limit, and then the scenario fails with
    /// what happened: the place of the call, the calls that still waited,
    /// and which side (the bus, the registry or the app) still answers (see
    /// `unanswered`).
    #[track_caller]
    fn block<T>(&self, f: impl std::future::Future<Output = T>) -> T {
        let place = std::panic::Location::caller();
        let limit = find_timeout() * 2;
        unanswered::forget_waiting_calls();
        // The timer belongs to the runtime, so it is made inside it.
        match self
            .rt
            .block_on(async { tokio::time::timeout(limit, f).await })
        {
            Ok(out) => out,
            Err(_) => panic!(
                "{}",
                unanswered::report(
                    &self.rt,
                    &self.conn,
                    &self.app,
                    self.child.id(),
                    limit,
                    place
                )
            ),
        }
    }

    /// Drop the identifier snapshot: the next `find` walks the tree again.
    /// Called after every action that can change what the tree holds.
    fn invalidate(&self) {
        *self.cache.borrow_mut() = TreeCache::default();
    }

    /// Count one tree walk for the totals printed at quit.
    fn note_walk(&self, started: std::time::Instant) {
        if self.times {
            self.walk_ns
                .set(self.walk_ns.get() + started.elapsed().as_nanos());
            self.walk_runs.set(self.walk_runs.get() + 1);
        }
    }

    /// `find`, served from the memoized results of earlier finds. A cached
    /// node that still responds is returned without a walk. One that no
    /// longer responds is dropped and looked up afresh. The first lookup of
    /// an element walks the tree exactly as `find` always has, and remembers
    /// the node that it returned, so the polls after it cost a lookup. The
    /// cache is taken out of the cell and put back whole, so a walk never
    /// holds a borrow across an await.
    async fn cached_find(&self, id: &str) -> Option<ObjectRefOwned> {
        let mut cache = self.cache.take();
        let found = self.cached_find_in(&mut cache, id).await;
        *self.cache.borrow_mut() = cache;
        found
    }

    async fn cached_find_in(&self, cache: &mut TreeCache, id: &str) -> Option<ObjectRefOwned> {
        if let Some(obj) = cache.0.get(id).cloned() {
            if alive(&self.conn, &obj).await {
                return Some(obj);
            }
            cache.0.remove(id);
        }
        let started = std::time::Instant::now();
        let found = find_by_id(&self.conn, &self.app, id).await;
        self.note_walk(started);
        if let Some(obj) = &found {
            cache.0.insert(id.to_owned(), obj.clone());
        }
        found
    }

    /// `present`, served from the memoized results of earlier finds. A
    /// cached node needs one liveness check. When it no longer responds,
    /// either the element went or the app stopped responding. The app node's
    /// own liveness tells the two apart. Only an element never found before
    /// costs a walk, and then just the one. The cache is taken out of the
    /// cell and put back whole, so a walk never holds a borrow across an
    /// await.
    async fn cached_present(&self, id: &str) -> Presence {
        let mut cache = self.cache.take();
        let result = self.cached_present_in(&mut cache, id).await;
        *self.cache.borrow_mut() = cache;
        result
    }

    async fn cached_present_in(&self, cache: &mut TreeCache, id: &str) -> Presence {
        if let Some(obj) = cache.0.get(id).cloned() {
            // One liveness check on the memoized node: still there, still
            // shown, and still a child of its parent. A node that fails one
            // of these is looked for again by a walk, which says whether the
            // tree still holds it: `command_sheet` twice waited ten minutes
            // for a progress line that the app had hidden and whose node
            // went on answering, the second time with `Showing` in its state.
            if alive(&self.conn, &obj).await
                && shown(&self.conn, &obj).await
                && listed_by_its_parent(&self.conn, &obj).await
            {
                return Presence::Found;
            }
            // The node is gone: closed because the element went, or the app
            // stopped responding. The app node itself shows which. A closed
            // element may have been made again under the same name (a dialog
            // presented afresh), so one walk checks before reporting it absent.
            cache.0.remove(id);
            if !alive(&self.conn, &self.app).await {
                return Presence::Unanswered;
            }
        }
        // Uncached: one walk to learn whether the element is in the tree.
        let started = std::time::Instant::now();
        let found = find_by_id(&self.conn, &self.app, id).await;
        self.note_walk(started);
        if let Some(obj) = found {
            cache.0.insert(id.to_owned(), obj);
            return Presence::Found;
        }
        if alive(&self.conn, &self.app).await {
            Presence::Absent
        } else {
            Presence::Unanswered
        }
    }

    /// The X window of this app whose title is exactly `title`. The window is
    /// looked up by process and its title compared as text. xdotool's own
    /// title search takes a pattern, and misses titles such as "Demo Regular
    /// — Loveletter".
    ///
    /// Only a window that the window manager manages counts (see
    /// [`managed`]). GDK keeps a hidden window of its own that carries the
    /// program's name, "loveletter-gtk", and a popup carries the same name.
    /// Once the keys went to that name, every key first asked the window
    /// manager to activate the hidden window, and `xdotool windowactivate
    /// --sync` waited 16.7 s for it each time (item 559).
    fn x_window(&self, title: &str) -> Option<String> {
        let out = Command::new("xdotool")
            .args(["search", "--pid", &self.child.id().to_string()])
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .find(|id| {
                Command::new("xdotool")
                    .args(["getwindowname", id])
                    .output()
                    .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim_end() == title)
                    && managed(id)
            })
            .map(str::to_owned)
    }

    /// This app's visible X windows.
    fn x_windows(&self) -> Vec<String> {
        Command::new("xdotool")
            .args([
                "search",
                "--onlyvisible",
                "--pid",
                &self.child.id().to_string(),
            ])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .map(|l| l.trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The window that the last press gave the keyboard focus to takes the
    /// keys. It is either a window that the press opened, as a window manager
    /// focuses a window as it appears, or one of the app's windows that the
    /// press brought forward (`present()` on a window already open: the
    /// editor opened again from the main window). `active` is the window that
    /// had the keyboard focus when the press was made.
    ///
    /// The app asks the window manager for the focus, and the window manager
    /// gives it later, at a time that the driver cannot know. So the driver
    /// looks a few times here, for a key that comes right after the press,
    /// and it looks once more when the next key is sent (see
    /// `follow_the_keyboard`). On a busy machine the app asked for the
    /// focus 800 ms after the press, when the looks here were over. The
    /// driver then gave the key to the main window, and `navigate` failed in
    /// twelve runs of twenty.
    fn follow_new_window(&self, before: &[String], active: Option<&str>) {
        let started = std::time::Instant::now();
        for attempt in 0..10 {
            let windows = self.x_windows();
            // A popup (a menu, a tooltip, a drop-down's list) is a window
            // of its own on X, and it takes no keys from the window manager.
            let fresh = windows
                .iter()
                .filter(|w| !before.contains(w) && managed(w))
                .find_map(|w| self.x_window_name(w));
            let brought_forward = || {
                active_x_window()
                    .filter(|now| moved_within_the_app(active, now, &windows))
                    .and_then(|now| self.x_window_name(&now))
            };
            if let Some(name) = fresh.or_else(brought_forward) {
                say_keyboard(|| {
                    format!(
                        "after the press the keys follow to {name:?} (look {} of 10, {} ms)",
                        attempt + 1,
                        started.elapsed().as_millis()
                    )
                });
                *self.touched_window.borrow_mut() = Some(name);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        say_keyboard(|| {
            format!(
                "after the press no other window became active in 10 looks ({} ms); the next key looks again",
                started.elapsed().as_millis()
            )
        });
        *self.keyboard_at_press.borrow_mut() = active.map(str::to_owned);
    }

    /// The title of the X window `window`.
    fn x_window_name(&self, window: &str) -> Option<String> {
        Command::new("xdotool")
            .args(["getwindowname", window])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_owned())
            .filter(|name| !name.is_empty())
    }

    /// Before a key is sent: when the app has moved the keyboard to another
    /// of its windows since the last press, the keys follow it there. The
    /// choice is made now, from the window that has the keyboard focus now,
    /// and not from what the driver saw in the moments after the press.
    fn follow_the_keyboard(&self) {
        let Some(at_press) = self.keyboard_at_press.borrow().clone() else {
            return;
        };
        let moved = active_x_window()
            .filter(|now| moved_within_the_app(Some(&at_press), now, &self.x_windows()))
            .and_then(|now| self.x_window_name(&now));
        if let Some(name) = moved {
            say_keyboard(|| {
                format!("since the press the app moved the keyboard to {name:?}; the keys follow")
            });
            *self.touched_window.borrow_mut() = Some(name);
            *self.keyboard_at_press.borrow_mut() = None;
        }
    }

    /// A press is a click in its window, and a click gives that window the
    /// keyboard focus. So the touched window is made the active one, unless
    /// it is already. Returns the X window that is active now, so the press
    /// can tell whether the app moved the keyboard focus elsewhere.
    fn click_into_touched(&self) -> Option<String> {
        let active = active_x_window();
        let touched = self.touched_window.borrow().clone();
        let Some(window) = touched.as_deref().and_then(|title| self.x_window(title)) else {
            return active;
        };
        if active.as_deref() == Some(window.as_str()) {
            return active;
        }
        let _ = Command::new("xdotool")
            .args(["windowactivate", "--sync", &window])
            .output();
        active_x_window()
    }

    /// Remember the window that `e` sits in: the next keys go there.
    fn touch(&self, e: &Element) {
        // The scenario works in this window now, whatever a press before it
        // may still move.
        *self.keyboard_at_press.borrow_mut() = None;
        if let Some(title) = self.block(window_title_of(&self.conn, &e.raw.0)) {
            *self.touched_window.borrow_mut() = Some(title);
        }
    }

    /// Bring the window that the scenario last touched to the front, so that
    /// keys reach it. Best effort: when the window is gone, the keys go where
    /// they went before.
    fn activate_touched(&self, why: &str) {
        let touched = self.touched_window.borrow().clone();
        let window = touched.as_deref().and_then(|title| self.x_window(title));
        say_keyboard(|| {
            format!(
                "{why}: the keys go to {touched:?}, X window {window:?}; X window {:?} is active",
                active_x_window()
            )
        });
        if let Some(window) = window {
            let _ = Command::new("xdotool")
                .args(["windowactivate", "--sync", &window])
                .output();
        }
    }

    /// Whether a check box (or radio button) is on; `None` for
    /// any other control.
    fn checkbox_state(&self, e: &Element) -> Option<bool> {
        self.block(async {
            let p = proxy(&self.conn, &e.raw.0).await?;
            let role = p.get_role().await.ok()?;
            if !matches!(role, atspi::Role::CheckBox | atspi::Role::RadioButton) {
                return None;
            }
            let states = p.get_state().await.ok()?;
            Some(states.contains(atspi::State::Checked))
        })
    }

    /// The popover that holds `e`, when `e` is in one. GTK draws a popover on
    /// a surface of its own: a window of the app on screen besides `own` (the
    /// window that `e` belongs to). The popover is the ancestor of `e` that is
    /// as large as that window. Its extents and `e`'s are measured from the
    /// same origin. So on screen, `e` sits where the window sits, plus `e`'s
    /// place inside the popover.
    fn popup_holding(&self, e: &Element, own: &str) -> Option<Popup> {
        let popups: Vec<(i32, i32, i32, i32)> = self
            .x_windows()
            .into_iter()
            .filter(|w| w != own)
            .filter_map(|w| window_geometry(&w))
            .collect();
        if popups.is_empty() {
            return None;
        }
        let ancestors = self.block(async {
            let mut out = Vec::new();
            let mut current = proxy(&self.conn, &e.raw.0).await?.parent().await.ok()?;
            for _ in 0..12 {
                if current.is_null() {
                    break;
                }
                let p = proxy(&self.conn, &current).await?;
                if matches!(
                    p.get_role().await,
                    Ok(atspi::Role::Frame | atspi::Role::Window | atspi::Role::Application)
                ) {
                    break;
                }
                if let Ok(proxies) = p.proxies().await
                    && let Ok(component) = proxies.component().await
                    && let Ok(extents) = component.get_extents(atspi::CoordType::Window).await
                {
                    out.push(extents);
                }
                current = p.parent().await.ok()?;
            }
            Some(out)
        })?;
        if std::env::var("LOVELETTER_UI_TREE").is_ok() {
            eprintln!(
                "popup for {}: windows {popups:?}, ancestors {ancestors:?}",
                e.id
            );
        }
        popups.into_iter().find_map(|(px, py, pw, ph)| {
            ancestors
                .iter()
                .find(|&&(_, _, w, h)| (w, h) == (pw, ph))
                .map(|&(ax, ay, _, _)| Popup {
                    origin: (px - ax, py - ay),
                    area: (px, py, pw, ph),
                })
        })
    }

    /// `e`'s extents, measured from the origin that its window's coordinates
    /// start at.
    fn extents(&self, e: &Element) -> Option<(i32, i32, i32, i32)> {
        self.block(async {
            let p = proxy(&self.conn, &e.raw.0).await?;
            let component = p.proxies().await.ok()?.component().await.ok()?;
            component.get_extents(atspi::CoordType::Window).await.ok()
        })
        .filter(|&(_, _, w, h)| w > 0 && h > 0)
    }

    /// Scroll the popover until `e` is inside the part of it on screen, as
    /// a person scrolls a menu taller than the screen: with the wheel, over
    /// the popover. Returns `e`'s extents once it is in view.
    fn scroll_into_popup(
        &self,
        e: &Element,
        popup: &Popup,
        mut extents: (i32, i32, i32, i32),
    ) -> (i32, i32, i32, i32) {
        let display_height = Command::new("xdotool")
            .arg("getdisplaygeometry")
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .split_whitespace()
                    .nth(1)
                    .and_then(|h| h.parse::<i32>().ok())
            })
            .unwrap_or(i32::MAX);
        let (px, py, pw, ph) = popup.area;
        let top = py.max(0) + 8;
        let bottom = (py + ph).min(display_height) - 8;
        let middle = (top + bottom) / 2;
        // The first wheel click shows how far one click moves the menu. Then
        // the driver sends as many clicks at once as the remaining distance
        // needs. So an item at the foot of a long menu is reached in a few
        // turns, not one step per turn (which took twenty seconds for Font ›
        // Join Letters).
        let mut step: Option<i32> = None;
        pointer_to(px + pw / 2, middle);
        for _ in 0..60 {
            let (_, y, _, h) = extents;
            let cy = popup.origin.1 + y + h / 2;
            let wheel = if cy > bottom {
                "5"
            } else if cy < top {
                "4"
            } else {
                break;
            };
            let clicks = step.map_or(1, |s| ((cy - middle).abs() / s).clamp(1, 30));
            let _ = Command::new("xdotool")
                .args([
                    "click",
                    "--repeat",
                    &clicks.to_string(),
                    "--delay",
                    "15",
                    wheel,
                ])
                .output();
            std::thread::sleep(std::time::Duration::from_millis(60));
            match self.extents(e) {
                Some(now) => {
                    let moved = (now.1 - extents.1).abs() / clicks;
                    if moved > 0 {
                        step = Some(moved);
                    }
                    extents = now;
                }
                None => break,
            }
        }
        extents
    }

    /// Put the pointer on the middle of `e`, as a person would before a
    /// click or a drag: the element's window raised, and a cell of a grid
    /// taller than its window scrolled into view first. The point on screen,
    /// in pixels.
    fn pointer_to_middle(&self, e: &Element) -> Result<(i32, i32)> {
        let Some(extents) = self.extents(e) else {
            return Err(DriveError::Action(
                e.id.clone(),
                "it has no place on screen to click".into(),
            ));
        };
        let title = self
            .block(window_title_of(&self.conn, &e.raw.0))
            .ok_or_else(|| DriveError::Action(e.id.clone(), "it sits in no window".into()))?;
        let window = self.x_window(&title).ok_or_else(|| {
            DriveError::Action(
                e.id.clone(),
                format!("cannot find the window {title:?} on screen"),
            )
        })?;
        let geometry = Command::new("xdotool")
            .args(["getwindowgeometry", "--shell", &window])
            .output()
            .map_err(|err| DriveError::Action(e.id.clone(), format!("xdotool: {err}")))?;
        let text = String::from_utf8_lossy(&geometry.stdout);
        let field = |name: &str| -> Option<i32> {
            text.lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix('=')?.trim().parse().ok())
        };
        let (Some(wx), Some(wy)) = (field("X"), field("Y")) else {
            return Err(DriveError::Action(
                e.id.clone(),
                format!("cannot find the window {title:?} on screen"),
            ));
        };
        // A cell in a grid taller than its window is scrolled into view
        // first, as a person would, so the click lands on the cell itself.
        let popup = self.popup_holding(e, &window);
        let (x, y, w, h) = match &popup {
            Some(popup) => self.scroll_into_popup(e, popup, extents),
            None => match self.pane_holding(e) {
                Some(pane) => self.scroll_into_pane(e, (wx, wy), pane, extents),
                None => extents,
            },
        };
        let (wx, wy) = popup.as_ref().map_or((wx, wy), |p| p.origin);
        let (cx, cy) = (wx + x + w / 2, wy + y + h / 2);
        // Raise the cell's window first, as a person would, so that a dialog
        // lying over it does not take the click.
        if popup.is_none() && active_x_window().as_deref() != Some(window.as_str()) {
            let _ = Command::new("xdotool")
                .args(["windowactivate", "--sync", &window])
                .output();
        }
        pointer_onto(cx, cy);
        Ok((cx, cy))
    }

    /// The scroll pane that `e` sits in, when it sits in one in its own
    /// window (a list taller than its dialog, the glyph grid): its extents,
    /// measured from the same origin as `e`'s.
    fn pane_holding(&self, e: &Element) -> Option<(i32, i32, i32, i32)> {
        self.block(async {
            let mut current = proxy(&self.conn, &e.raw.0).await?.parent().await.ok()?;
            for _ in 0..12 {
                if current.is_null() {
                    return None;
                }
                let p = proxy(&self.conn, &current).await?;
                match p.get_role().await.ok()? {
                    atspi::Role::ScrollPane => {
                        let component = p.proxies().await.ok()?.component().await.ok()?;
                        return component.get_extents(atspi::CoordType::Window).await.ok();
                    }
                    atspi::Role::Frame | atspi::Role::Window | atspi::Role::Application => {
                        return None;
                    }
                    _ => {}
                }
                current = p.parent().await.ok()?;
            }
            None
        })
        .filter(|&(_, _, w, h)| w > 0 && h > 0)
    }

    /// Scroll the pane until `e` is inside the part of it on screen, as a
    /// person scrolls a list taller than its dialog: with the wheel, over the
    /// pane. `origin` is where the window's coordinates start on screen.
    /// Returns `e`'s extents once it is in view.
    fn scroll_into_pane(
        &self,
        e: &Element,
        origin: (i32, i32),
        pane: (i32, i32, i32, i32),
        mut extents: (i32, i32, i32, i32),
    ) -> (i32, i32, i32, i32) {
        let (px, py, pw, ph) = pane;
        let top = py + 8;
        let bottom = py + ph - 8;
        pointer_to(origin.0 + px + pw / 2, origin.1 + py + ph / 2);
        for _ in 0..60 {
            let (_, y, _, h) = extents;
            let cy = y + h / 2;
            let wheel = if cy > bottom {
                "5"
            } else if cy < top {
                "4"
            } else {
                break;
            };
            let _ = Command::new("xdotool").args(["click", wheel]).output();
            std::thread::sleep(std::time::Duration::from_millis(60));
            match self.extents(e) {
                Some(now) => extents = now,
                None => break,
            }
        }
        extents
    }

    /// Where the window that holds `e` starts on screen.
    fn window_origin(&self, e: &Element) -> Option<(i32, i32)> {
        let title = self.block(window_title_of(&self.conn, &e.raw.0))?;
        let window = self.x_window(&title)?;
        let geometry = Command::new("xdotool")
            .args(["getwindowgeometry", "--shell", &window])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&geometry.stdout);
        let field = |name: &str| -> Option<i32> {
            text.lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix('=')?.trim().parse().ok())
        };
        Some((field("X")?, field("Y")?))
    }

    /// The scroll bar of the scroll pane that holds `e`.
    async fn scroll_bar_of(&self, e: &Element) -> Option<ObjectRefOwned> {
        let mut current = proxy(&self.conn, &e.raw.0).await?.parent().await.ok()?;
        for _ in 0..12 {
            if current.is_null() {
                return None;
            }
            let p = proxy(&self.conn, &current).await?;
            if p.get_role().await.ok()? == atspi::Role::ScrollPane {
                for kid in p.get_children().await.ok()? {
                    let Some(k) = proxy(&self.conn, &kid).await else {
                        continue;
                    };
                    if k.get_role().await.ok() == Some(atspi::Role::ScrollBar) {
                        return Some(kid);
                    }
                }
                return None;
            }
            current = p.parent().await.ok()?;
        }
        None
    }

    /// How far the scroll pane that holds `e` is scrolled down: the value of
    /// its scroll bar.
    fn scrolled(&self, e: &Element) -> Option<f64> {
        self.block(async {
            let bar = self.scroll_bar_of(e).await?;
            let p = proxy(&self.conn, &bar).await?;
            p.proxies()
                .await
                .ok()?
                .value()
                .await
                .ok()?
                .current_value()
                .await
                .ok()
        })
    }

    /// Move the scroll bar `bar` to `to`, as a person drags it, and return
    /// where it then stands (the bar keeps the value within its range).
    /// `None` when the bar takes no value from outside; the caller then
    /// turns the wheel.
    fn scroll_to(&self, bar: &ObjectRefOwned, to: f64) -> Option<f64> {
        self.block(async {
            let p = proxy(&self.conn, bar).await?;
            let value = p.proxies().await.ok()?.value().await.ok()?;
            value.set_current_value(to).await.ok()?;
            value.current_value().await.ok()
        })
    }

    /// Whether the cell `id` is among what the grid `grid` holds now. Only
    /// the grid's own part of the tree is walked: a few dozen cells, where a
    /// walk from the app's root asks every control of the window.
    fn in_grid_now(&self, grid: &Element, id: &str) -> bool {
        self.block(find_by_id(&self.conn, &grid.raw.0, id))
            .is_some()
    }

    /// Scroll the grid `grid` from its top down, a little less than its
    /// height at a time, until the cell `id` shows. `None` once the grid
    /// scrolls no further.
    ///
    /// The scroll bar is moved a page at a time, as a person drags it, and
    /// after each page only the grid's own cells are looked at. The wheel,
    /// three clicks at a time with a walk of the whole window after each,
    /// took 54 s and 59 s to reach two cells at the end of 870 and 990
    /// glyphs on a free machine, and five to nine minutes on a loaded one.
    /// The wheel is still used where a scroll bar takes no value.
    fn page_through(&self, grid: &Element, id: &str) -> Option<Element> {
        let (x, y, w, h) = self.extents(grid)?;
        let found = |this: &Self| {
            this.invalidate();
            this.find(id).ok()
        };
        // The bar is looked up once: it is the same for every page.
        let bar = self.block(self.scroll_bar_of(grid));
        // The end first: a glyph that was just added stands there, and a
        // person who looks for it drags the bar to the bottom. In a window
        // whose grid shows one row, the last of 870 glyphs is 212 pages
        // from the top.
        if let Some(bar) = &bar
            && self.scroll_to(bar, f64::MAX).is_some()
        {
            std::thread::sleep(std::time::Duration::from_millis(120));
            if self.in_grid_now(grid, id) {
                if self.times {
                    eprintln!("time: the grid showed `{id}` at its end");
                }
                return found(self);
            }
        }
        if let Some(bar) = &bar
            && let Some(mut at) = self.scroll_to(bar, 0.0)
        {
            // A page less a fifth, so that a row cut by the edge of one
            // page shows whole on the next.
            let page = (f64::from(h) * 0.8).max(40.0);
            for pages in 0..2000 {
                std::thread::sleep(std::time::Duration::from_millis(60));
                if self.in_grid_now(grid, id) {
                    if self.times {
                        eprintln!(
                            "time: the grid showed `{id}` after {pages} pages of its scroll bar"
                        );
                    }
                    return found(self);
                }
                let next = self.scroll_to(bar, at + page)?;
                if next <= at {
                    return self.in_grid_now(grid, id).then(|| found(self)).flatten();
                }
                at = next;
            }
            return None;
        }
        if self.times {
            eprintln!("time: the grid's scroll bar takes no value, so the wheel pages to `{id}`");
        }
        let (wx, wy) = self.window_origin(grid)?;
        pointer_to(wx + x + w / 2, wy + y + h / 2);
        let wheel = |clicks: u32, which: &str| {
            let _ = Command::new("xdotool")
                .args([
                    "click",
                    "--repeat",
                    &clicks.to_string(),
                    "--delay",
                    "5",
                    which,
                ])
                .output();
            std::thread::sleep(std::time::Duration::from_millis(80));
        };
        // Up to the top first, until the grid scrolls no further.
        let mut at = self.scrolled(grid);
        for _ in 0..40 {
            wheel(50, "4");
            let now = self.scrolled(grid);
            if now.is_none() || now >= at {
                break;
            }
            at = now;
        }
        // Then down: one wheel click moves the grid by a fraction of a row,
        // and three keep the step under a screen.
        for _ in 0..2000 {
            if self.in_grid_now(grid, id) {
                return found(self);
            }
            let before = self.scrolled(grid)?;
            wheel(3, "5");
            if self.scrolled(grid)? <= before {
                return self.in_grid_now(grid, id).then(|| found(self)).flatten();
            }
        }
        None
    }

    /// What a person does with a control that offers no accessible action
    /// (GTK 4 gives a check button none, and a drop-down's items need a click
    /// to be chosen): click its middle. GTK reports where the control sits
    /// inside its window, and xdotool reports where that window is.
    fn click_middle(&self, e: &Element) -> Result<()> {
        let checked_before = self.checkbox_state(e);
        if std::env::var("LOVELETTER_UI_TREE").is_ok() {
            eprintln!("click {}: check box state before {checked_before:?}", e.id);
        }
        // An element drawn on a canvas is in the tree before the canvas has
        // drawn it, and has no place until then. So the click waits for the
        // place, as a find waits for the element: `marks_canvas` found its
        // mark in the tree and failed in the same instant with "no place on
        // screen", at a load of 18 on 5 cores.
        let Some(extents) = poll(find_timeout(), || self.extents(e)) else {
            return Err(DriveError::Action(
                e.id.clone(),
                "it has no action and no place on screen to click".into(),
            ));
        };
        let title = self
            .block(window_title_of(&self.conn, &e.raw.0))
            .ok_or_else(|| DriveError::Action(e.id.clone(), "it sits in no window".into()))?;
        let window = self.x_window(&title).ok_or_else(|| {
            DriveError::Action(
                e.id.clone(),
                format!("cannot find the window {title:?} on screen"),
            )
        })?;
        let geometry = Command::new("xdotool")
            .args(["getwindowgeometry", "--shell", &window])
            .output()
            .map_err(|err| DriveError::Action(e.id.clone(), format!("xdotool: {err}")))?;
        let text = String::from_utf8_lossy(&geometry.stdout);
        let field = |name: &str| -> Option<i32> {
            text.lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix('=')?.trim().parse().ok())
        };
        let (Some(wx), Some(wy)) = (field("X"), field("Y")) else {
            return Err(DriveError::Action(
                e.id.clone(),
                format!("cannot find the window {title:?} on screen"),
            ));
        };
        // A control in a popover (a menu's check box) is located from the
        // popover's own surface, a window of its own on screen. It is first
        // scrolled into view when the menu is taller than the screen.
        // A control in a list taller than its dialog (or a cell of the
        // glyph grid) is scrolled into view first, as a person would do.
        let popup = self.popup_holding(e, &window);
        let (x, y, w, h) = match &popup {
            Some(popup) => self.scroll_into_popup(e, popup, extents),
            None => match self.pane_holding(e) {
                Some(pane) => self.scroll_into_pane(e, (wx, wy), pane, extents),
                None => extents,
            },
        };
        let (wx, wy) = popup.as_ref().map_or((wx, wy), |p| p.origin);
        let (cx, cy) = (wx + x + w / 2, wy + y + h / 2);
        if std::env::var("LOVELETTER_UI_TREE").is_ok() {
            let display = Command::new("xdotool")
                .arg("getdisplaygeometry")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default();
            eprintln!(
                "click {}: point {cx},{cy}; control {x},{y} {w}x{h} in window {title:?} at {wx},{wy} size {:?}x{:?}; display {display}",
                e.id,
                field("WIDTH"),
                field("HEIGHT"),
            );
        }
        // The click goes to whatever window is on top at that point. So raise
        // the control's own window first, as a person would, so that an
        // editor or dialog lying over it does not take the click. A window
        // that is already active is left alone, because activating it again
        // would close its open popover.
        if popup.is_none() && active_x_window().as_deref() != Some(window.as_str()) {
            let _ = Command::new("xdotool")
                .args(["windowactivate", "--sync", &window])
                .output();
        }
        pointer_onto(cx, cy);
        let out = Command::new("xdotool")
            .args(["click", "1"])
            .output()
            .map_err(|err| DriveError::Action(e.id.clone(), format!("xdotool: {err}")))?;
        if out.status.success() {
            // A check box shows whether the click reached it. The click does
            // not reach a check box that lies under another window of the app
            // (the editor stays above the main window). Then move the windows
            // that lie over it aside, as a person would, click again, and put
            // them back.
            if let Some(was) = checked_before.filter(|_| popup.is_none()) {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if self.checkbox_state(e) == Some(was) {
                    let own = (wx, wy, field("WIDTH"), field("HEIGHT"));
                    let mut moved = Vec::new();
                    for other in self.x_windows() {
                        if other == window {
                            continue;
                        }
                        let Some((ox, oy, ow, oh)) = window_geometry(&other) else {
                            continue;
                        };
                        if (ox, oy, Some(ow), Some(oh)) == own {
                            continue;
                        }
                        if (ox..ox + ow).contains(&cx) && (oy..oy + oh).contains(&cy) {
                            let _ = Command::new("xdotool")
                                .args([
                                    "windowmove",
                                    "--sync",
                                    &other,
                                    &(cx + 40).to_string(),
                                    &oy.to_string(),
                                ])
                                .output();
                            moved.push((other, ox, oy));
                        }
                    }
                    if moved.is_empty() {
                        // Nothing lies over it, and the click still did not
                        // reach it: a dialog that is still sliding in takes no
                        // input until it is in place. Click again once it is,
                        // as a person would.
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    } else {
                        let _ = Command::new("xdotool")
                            .args(["windowactivate", "--sync", &window])
                            .output();
                    }
                    pointer_onto(cx, cy);
                    let _ = Command::new("xdotool").args(["click", "1"]).output();
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    for (other, ox, oy) in &moved {
                        let _ = Command::new("xdotool")
                            .args([
                                "windowmove",
                                "--sync",
                                other,
                                &ox.to_string(),
                                &oy.to_string(),
                            ])
                            .output();
                    }
                    if std::env::var("LOVELETTER_UI_TREE").is_ok() {
                        eprintln!(
                            "click {}: was {was}, unchanged by the click; moved {} window(s) aside; now {:?}",
                            e.id,
                            moved.len(),
                            self.checkbox_state(e)
                        );
                    }
                }
            }
            Ok(())
        } else {
            Err(DriveError::Action(
                e.id.clone(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ))
        }
    }

    /// Quit through the app's own Quit action, the way a person would.
    fn quit_through_the_menu(&self) -> Result<()> {
        let menu = self.find(loveletter_ui_ids::MENU_PRIMARY)?;
        self.press(&menu)?;
        let quit = self.find(loveletter_ui_ids::MENU_QUIT)?;
        self.press(&quit)
    }

    /// Move the pointer off the drop-down's list, as a keyboard user's
    /// pointer rests away from the list that the keys choose in. GTK's
    /// drop-down list chooses on a single click, so the row that the pointer
    /// enters is selected. Return takes the selected row, not the one with the
    /// keyboard focus. So a pointer left where the list opens (a click of an
    /// earlier step, or the middle of the screen where X starts it) would
    /// choose instead of the keys. Before the list opens (`popup` is `None`),
    /// the pointer goes to a place on screen outside every window of the app.
    /// Once the list is open, the pointer moves off the list's own window if
    /// it lies there all the same.
    fn keep_pointer_off_the_list(&self, e: &Element, popup: Option<&str>) {
        let Some((width, height)) = display_size() else {
            return;
        };
        let (avoid, spots): (Vec<_>, Vec<_>) = match popup.and_then(window_geometry) {
            Some(list @ (x, y, w, h)) => {
                let Some(pointer) = pointer_location().filter(|&p| lies_on(p, list)) else {
                    return;
                };
                // Just beside the list, level with the pointer, or just
                // above or below it.
                let spots = vec![
                    (x - 4, pointer.1),
                    (x + w + 4, pointer.1),
                    (pointer.0, y - 4),
                    (pointer.0, y + h + 4),
                ];
                (vec![list], spots)
            }
            None => {
                let windows = self
                    .x_windows()
                    .iter()
                    .filter_map(|w| window_geometry(w))
                    .collect();
                let (r, b) = (width - 1, height - 1);
                let spots = vec![(r, b), (0, b), (r, 0), (0, 0), (r / 2, b), (r, b / 2)];
                (windows, spots)
            }
        };
        let on_screen = |&(x, y): &(i32, i32)| (0..width).contains(&x) && (0..height).contains(&y);
        let spot = spots
            .iter()
            .copied()
            .filter(on_screen)
            .find(|&spot| !avoid.iter().any(|&w| lies_on(spot, w)))
            // The app covers the whole screen: use its bottom right corner.
            // A list opening under a drop-down rarely reaches it, and the
            // driver checks it again once the list is open.
            .or_else(|| popup.is_none().then_some((width - 1, height - 1)));
        if let Some((x, y)) = spot {
            pointer_to(x, y);
        }
        if std::env::var("LOVELETTER_UI_TREE").is_ok() {
            eprintln!(
                "{}: pointer moved to {spot:?}, off {} window(s) {avoid:?}",
                e.id,
                avoid.len()
            );
        }
    }

    /// Open the drop-down `e` and walk its list to the item whose text is
    /// `value` (see `set_value`).
    fn choose_in_drop_down(
        &self,
        e: &Element,
        value: &str,
        started: std::time::Instant,
    ) -> Result<()> {
        let before = self.x_windows();
        self.keep_pointer_off_the_list(e, None);
        self.press(e)?;
        let not_found =
            || DriveError::Action(e.id.clone(), format!("no list item reads {value:?}"));
        let opened = std::time::Instant::now();
        // The keys wait for the popup to be on screen and settled.
        let popup = poll(std::time::Duration::from_secs(5), || {
            self.x_windows().into_iter().rfind(|w| !before.contains(w))
        });
        self.keep_pointer_off_the_list(e, popup.as_deref());
        std::thread::sleep(std::time::Duration::from_millis(500));
        // The list hangs under the drop-down. The driver looks for it there
        // first, then in the whole app. It takes the list's current item once
        // that item can be read.
        let own = self.block(own_line(&self.conn, &e.raw.0));
        let dropdown = e.raw.0.clone();
        let (root, item, mut last) = poll(find_timeout(), || {
            let root = if opened.elapsed() > std::time::Duration::from_secs(3) {
                self.app.clone()
            } else {
                dropdown.clone()
            };
            let (item, reading) = self.block(current_item_reading(&self.conn, &root, &own))?;
            Some((root, item, reading))
        })
        .ok_or_else(not_found)?;
        // The driver queries only the item's state and text. Querying the
        // names of the nodes above it (the popover, the drop-down) left GTK
        // 4.14 unable to answer at all after the next key.
        if std::env::var("LOVELETTER_UI_TREE").is_ok() {
            eprintln!(
                "{}: its list found in {} ms (pressed in {} ms)",
                e.id,
                opened.elapsed().as_millis(),
                opened.duration_since(started).as_millis()
            );
        }
        // The current item is read through its list. When the list no longer
        // names one, the driver looks for it afresh (under the drop-down, then
        // in the whole app). It keeps the list where it found the item for
        // the next read.
        let live = std::cell::RefCell::new(self.block(list_of(&self.conn, &item)));
        let read = || {
            self.block(async {
                let kept = live.borrow().clone();
                if let Some(list) = kept
                    && let Some((_, reading)) = list_current_item(&self.conn, &list).await
                {
                    return Some(reading);
                }
                for root in [&dropdown, &root, &self.app] {
                    if let Some((item, reading)) =
                        current_item_reading(&self.conn, root, &own).await
                    {
                        *live.borrow_mut() = list_of(&self.conn, &item).await;
                        return Some(reading);
                    }
                }
                None
            })
        };
        let say = |what: &str| {
            if std::env::var("LOVELETTER_UI_TREE").is_ok() {
                eprintln!("{}: {what} at {} ms", e.id, opened.elapsed().as_millis());
            }
        };
        say(&format!("the list reads {last:?}"));
        // The list's text once it has settled: the same twice running, a
        // moment apart. A key that GTK takes late shows here, not as a skip.
        let settled = || {
            let mut then = read();
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(150));
                let now = read();
                if now == then {
                    return now;
                }
                then = now;
            }
            then
        };
        // The list moves once GTK has taken a key. A list that does not
        // move in a second is at its end, or the key went elsewhere. The
        // result is what the list settles on, whatever the key was meant to
        // do.
        let step = |key: &str, from: &str| -> Result<Option<String>> {
            send_key(key, "key", key)?;
            let moved = poll(std::time::Duration::from_secs(1), || {
                read().filter(|now| now != from)
            });
            Ok(moved.and_then(|_| settled()).filter(|now| now != from))
        };
        // Before anything is chosen, the driver must see a key move the list,
        // and one more key bring it back. Until the list has the keyboard
        // focus, the item that it reports as current may be only the first,
        // not the one that Return would choose. GTK usually gives the open
        // list the keyboard focus. When it has not (a preferences dialog), the
        // driver gives the focus to the list's popup, a surface of its own,
        // through the window manager, or else directly. The drop-down's own
        // window is never brought forward, because that window handles a key
        // that reaches it (the editor's arrows move the selection).
        let mut proven = false;
        for remedy in [None, Some("windowactivate"), Some("windowfocus")] {
            if let Some(remedy) = remedy {
                let Some(popup) = popup.as_deref() else {
                    break;
                };
                let _ = Command::new("xdotool").args([remedy, popup]).output();
                std::thread::sleep(std::time::Duration::from_millis(200));
                say(&format!("gave the popup the keyboard ({remedy})"));
            }
            if let Some(now) = read() {
                last = now;
            }
            for (there, back) in [("Down", "Up"), ("Up", "Down")] {
                if let Some(moved) = step(there, &last)? {
                    step(back, &moved)?;
                    proven = true;
                    break;
                }
            }
            if proven {
                break;
            }
            say("the keys did not move the list");
        }
        if let Some(now) = settled() {
            last = now;
        }
        say(&format!(
            "the keys reach the list: {proven}; it reads {last:?}"
        ));
        // A list of one item cannot move: its item is what it is.
        if !proven {
            if last == value {
                return send_key("Return", "key", "Return");
            }
            let _ = send_key("Escape", "key", "Escape");
            return Err(not_found());
        }
        let mut down = true;
        for _ in 0..1000 {
            // The item is chosen only once the list has settled on it.
            if last == value {
                match settled() {
                    Some(now) if now == value => {
                        say("chosen");
                        return send_key("Return", "key", "Return");
                    }
                    Some(now) => {
                        last = now;
                        continue;
                    }
                    None => {}
                }
            }
            // A key that does not move the list is tried twice more before
            // the list counts as at its end. Under load, GTK may take a key
            // late, or rebuild the rows that it scrolls to before it reports
            // which one is current.
            let key = if down { "Down" } else { "Up" };
            let mut moved = None;
            for _ in 0..3 {
                moved = step(key, &last)?;
                if moved.is_some() {
                    break;
                }
            }
            match moved {
                Some(now) => last = now,
                // The end of the list: turn back, or the item is not in it.
                None if down => down = false,
                None => break,
            }
        }
        let _ = send_key("Escape", "key", "Escape");
        Err(not_found())
    }
}

impl Driver for LinuxDriver {
    fn launch(bin: &Path, font: Option<&Path>, env: &[(&str, &str)]) -> Result<Self> {
        let rt = Runtime::new().map_err(|e| DriveError::Other(e.to_string()))?;
        // A wave of launches (the Linux runner starts several scenarios at
        // once) races the session bus's first activation of the AT-SPI
        // registry. So a connection that fails once is retried briefly, until
        // the registry responds.
        let mut conn = rt.block_on(AccessibilityBus::open());
        for delay in [1u64, 2, 4, 8, 16] {
            if conn.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100 * delay));
            conn = rt.block_on(AccessibilityBus::open());
        }
        let conn = conn.map_err(|e| DriveError::NotTrusted(format!("no AT-SPI bus: {e}")))?;
        let mut cmd = Command::new(bin);
        if let Some(f) = font {
            cmd.arg(f);
        }
        cmd.env("LOVELETTER_UI_TEST", "1").env("GTK_A11Y", "atspi");
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| DriveError::Launch(bin.display().to_string(), e))?;
        let pid = child.id();
        let Some(app) = poll(find_timeout(), || rt.block_on(find_application(&conn, pid))) else {
            // The app showed no accessibility tree. End it here: a launch
            // that gives up must not leave the app running.
            let _ = child.kill();
            let _ = child.wait();
            return Err(DriveError::NoTree(find_timeout()));
        };
        Ok(LinuxDriver {
            child,
            rt,
            conn,
            app,
            touched_window: std::cell::RefCell::new(None),
            keyboard_at_press: std::cell::RefCell::new(None),
            cache: std::cell::RefCell::new(TreeCache::default()),
            times: std::env::var_os("LOVELETTER_UI_TIMES").is_some(),
            walk_ns: std::cell::Cell::new(0),
            walk_runs: std::cell::Cell::new(0),
        })
    }

    fn find(&self, id: &str) -> Result<Element> {
        let started = std::time::Instant::now();
        let raw = poll(find_timeout(), || self.block(self.cached_find(id)));
        if std::env::var("LOVELETTER_UI_TREE").is_ok() {
            eprintln!(
                "find {id}: {} in {} ms",
                if raw.is_some() { "found" } else { "not found" },
                started.elapsed().as_millis()
            );
        }
        let raw = raw.ok_or_else(|| DriveError::NotFound(id.to_owned(), find_timeout()))?;
        Ok(Element {
            id: id.to_owned(),
            raw: RawElement(raw),
        })
    }

    fn present(&self, id: &str) -> Presence {
        self.block(self.cached_present(id))
    }

    /// The grid gives AT-SPI only the cells on screen, as the macOS
    /// collection view gives AX. So the driver scrolls through it with the
    /// wheel, from the top, until the cell shows or the end is reached, as a
    /// person would.
    fn find_in_grid(&self, grid: &str, id: &str) -> Result<Element> {
        let grid = self.find(grid)?;
        poll(find_timeout(), || {
            self.invalidate();
            if matches!(self.present(id), Presence::Found) {
                return self.find(id).ok();
            }
            self.page_through(&grid, id)
        })
        .ok_or_else(|| DriveError::NotFound(id.to_owned(), find_timeout()))
    }

    fn tree(&self) -> Result<Vec<TreeNode>> {
        let started = std::time::Instant::now();
        let out = self.block(async {
            let mut out = Vec::new();
            let mut queue: Vec<ObjectRefOwned> = vec![self.app.clone()];
            let mut seen = 0usize;
            while seen < queue.len() {
                let obj = queue[seen].clone();
                seen += 1;
                let Some(p) = proxy(&self.conn, &obj).await else {
                    continue;
                };
                let role = p
                    .get_role()
                    .await
                    .map(|r| format!("{r:?}"))
                    .unwrap_or_default();
                let attributes = p
                    .get_attributes()
                    .await
                    .map(|a| {
                        a.iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                out.push(TreeNode {
                    role,
                    id: identifier_of(&p).await,
                    name: said(&p).await.join("; "),
                    value: format!("[{attributes}]"),
                });
                if let Ok(kids) = p.get_children().await {
                    queue.extend(kids.into_iter().filter(|k| !k.is_null()));
                }
                if queue.len() > 20_000 {
                    break;
                }
            }
            out
        });
        self.note_walk(started);
        Ok(out)
    }

    fn press(&self, e: &Element) -> Result<()> {
        self.touch(e);
        let active = self.click_into_touched();
        let before = self.x_windows();
        let pressed = self.block(async {
            let p = proxy(&self.conn, &e.raw.0)
                .await
                .ok_or_else(|| DriveError::Action(e.id.clone(), "no proxy".into()))?;
            // A check box or radio button in GTK 4 has no action, and an
            // action above it (the menu button that its popover hangs from) is
            // never what pressing it means. So the driver clicks it.
            if matches!(
                p.get_role().await,
                Ok(atspi::Role::CheckBox | atspi::Role::RadioButton)
            ) && click_index(&p).await.is_none()
            {
                return Err(DriveError::Action(e.id.clone(), "a check box".into()));
            }
            // Press what the platform names rather than assuming index 0.
            if let Some(index) = click_index(&p).await {
                let action = p
                    .proxies()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?
                    .action()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                return action
                    .do_action(index)
                    .await
                    .map(|_| ())
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()));
            }
            if let Some(button) = inner_button(&self.conn, &p).await
                && let Some(inner) = proxy(&self.conn, &button).await
                && let Some(index) = click_index(&inner).await
            {
                let action = inner
                    .proxies()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?
                    .action()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                return action
                    .do_action(index)
                    .await
                    .map(|_| ())
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()));
            }
            // A row in a list has no action of its own in GTK: pressing it
            // means selecting it, and the list carries the Selection
            // interface. The pressed element may be the row's label, a level
            // or two below the row. So climb until an ancestor can select the
            // child on the way up, or has an action of its own.
            let mut child_ref = e.raw.0.clone();
            for _ in 0..4 {
                let Some(child) = proxy(&self.conn, &child_ref).await else {
                    break;
                };
                let index = child
                    .get_index_in_parent()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                let parent_ref = child
                    .parent()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                let Some(parent) = proxy(&self.conn, &parent_ref).await else {
                    break;
                };
                if let Ok(proxies) = parent.proxies().await
                    && let Ok(selection) = proxies.selection().await
                    && selection.select_child(index).await.unwrap_or(false)
                {
                    return Ok(());
                }
                if let Some(action_index) = click_index(&parent).await
                    && let Ok(proxies) = parent.proxies().await
                    && let Ok(action) = proxies.action().await
                {
                    return action
                        .do_action(action_index)
                        .await
                        .map(|_| ())
                        .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()));
                }
                child_ref = parent_ref.clone();
            }
            Err(DriveError::Action(
                e.id.clone(),
                "element has no action and nothing above it can select it".into(),
            ))
        });
        let pressed = match pressed {
            Err(DriveError::Action(..)) => self.click_middle(e),
            other => other,
        };
        if pressed.is_ok() {
            self.follow_new_window(&before, active.as_deref());
        }
        self.invalidate();
        pressed
    }

    fn drag(&self, e: &Element, dx: f64, dy: f64) -> Result<()> {
        // A press at the middle of the element, a few steps of the pointer
        // with the button held, and the release, as a hand drags.
        let (cx, cy) = self.pointer_to_middle(e)?;
        let xdotool = |args: &[&str]| -> Result<()> {
            let out = Command::new("xdotool")
                .args(args)
                .output()
                .map_err(|err| DriveError::Action(e.id.clone(), format!("xdotool: {err}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(DriveError::Action(
                    e.id.clone(),
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ))
            }
        };
        xdotool(&["mousedown", "1"])?;
        const STEPS: i32 = 8;
        for i in 1..=STEPS {
            let x = cx + (dx * f64::from(i) / f64::from(STEPS)).round() as i32;
            let y = cy + (dy * f64::from(i) / f64::from(STEPS)).round() as i32;
            xdotool(&["mousemove", &x.to_string(), &y.to_string()])?;
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        xdotool(&["mouseup", "1"])?;
        self.invalidate();
        Ok(())
    }

    fn right_click(&self, e: &Element) -> Result<()> {
        // A right-click on the cell opens its context menu. It needs the same
        // coordinate work as `click_middle`, but with button 3, and no check
        // box state to confirm (the next steps find the menu's buttons).
        self.pointer_to_middle(e)?;
        let out = Command::new("xdotool")
            .args(["click", "3"])
            .output()
            .map_err(|err| DriveError::Action(e.id.clone(), format!("xdotool: {err}")))?;
        self.invalidate();
        if out.status.success() {
            Ok(())
        } else {
            Err(DriveError::Action(
                e.id.clone(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ))
        }
    }

    fn clipboard(&self) -> Result<String> {
        // xclip requests the selection from its owner (the app under test)
        // and waits for the answer. An app busy on its main thread would hold
        // the step for ever, so the request has a time limit, and the step
        // requests again.
        let out = Command::new("timeout")
            .args(["5", "xclip", "-selection", "clipboard", "-o"])
            .output()
            .map_err(|e| DriveError::Other(format!("xclip: {e}")))?;
        if !out.status.success() {
            return Err(DriveError::Other(format!("xclip exited {}", out.status)));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn set_value(&self, e: &Element, value: &str) -> Result<()> {
        self.touch(e);
        let result = self
            .block(async {
                let p = proxy(&self.conn, &e.raw.0)
                    .await
                    .ok_or_else(|| DriveError::Action(e.id.clone(), "no proxy".into()))?;
                let proxies = p
                    .proxies()
                    .await
                    .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                if let Ok(editable) = proxies.editable_text().await {
                    editable
                        .set_text_contents(value)
                        .await
                        .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                    return Ok(true);
                }
                if let (Ok(v), Ok(n)) = (proxies.value().await, value.parse::<f64>()) {
                    v.set_current_value(n)
                        .await
                        .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                    return Ok(true);
                }
                // A drop-down: select the child named like the value.
                if let Ok(selection) = proxies.selection().await
                    && let Ok(children) = p.get_children().await
                {
                    for (index, child) in children.iter().enumerate() {
                        if let Some(child) = proxy(&self.conn, child).await
                            && child.name().await.ok().as_deref() == Some(value)
                        {
                            selection
                                .select_child(index as i32)
                                .await
                                .map_err(|err| DriveError::Action(e.id.clone(), err.to_string()))?;
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            })
            .and_then(|done: bool| {
                if done {
                    return Ok(());
                }
                // A GTK drop-down offers neither text nor selection. So open
                // it, then walk its list with the keyboard to the item whose
                // text matches the value, and choose it, as a keyboard user
                // does. Its popup measures positions from its own surface, so a
                // click there cannot be placed from outside. A long list holds
                // rows only for the items on screen, so the item may not exist
                // until the walk scrolls to it. The list opens on the current
                // item, and the walk goes down to the end, then up. The
                // drop-down's window comes to the front before the list opens,
                // and not again until the walk is over (see
                // `choose_in_drop_down`).
                //
                // What the drop-down shows afterwards is the proof. When a
                // choice did not take, the driver makes it again, as a person
                // who sees the wrong item chooses once more.
                let started = std::time::Instant::now();
                let touched = self.touched_window.borrow().clone();
                let mut attempts = 0;
                loop {
                    attempts += 1;
                    self.activate_touched("open drop-down");
                    let chosen = self.choose_in_drop_down(e, value, started);
                    // The list's popup is gone once the walk ends. The next keys
                    // go to the window that the drop-down is in, not to the popup.
                    *self.touched_window.borrow_mut() = touched.clone();
                    chosen?;
                    let shows = poll(std::time::Duration::from_secs(2), || {
                        self.value(e).ok().filter(|now| now == value)
                    });
                    // A drop-down that does not report what it shows cannot be
                    // checked, so the walk's own result stands.
                    let now = match (shows, self.value(e)) {
                        (Some(_), _) | (None, Err(_)) => return Ok(()),
                        (None, Ok(now)) => now,
                    };
                    if std::env::var("LOVELETTER_UI_TREE").is_ok() {
                        eprintln!(
                            "{}: chose {value:?} but it shows {now:?} (attempt {attempts})",
                            e.id
                        );
                    }
                    if attempts == 3 {
                        return Err(DriveError::Action(
                            e.id.clone(),
                            format!("chose {value:?} three times, but it shows {now:?}"),
                        ));
                    }
                }
            });
        self.invalidate();
        result
    }

    fn enabled(&self, e: &Element) -> Result<bool> {
        self.block(async {
            let p = proxy(&self.conn, &e.raw.0)
                .await
                .ok_or_else(|| DriveError::NoAttribute {
                    id: e.id.clone(),
                    what: "proxy".into(),
                })?;
            let states = p
                .get_state()
                .await
                .map_err(|err| DriveError::Other(err.to_string()))?;
            if !states.contains(atspi::State::Sensitive) {
                return Ok(false);
            }
            // A control inside a disabled one is disabled for a person too:
            // GTK marks only the outer widget of a group insensitive.
            let mut current = p.parent().await.ok();
            for _ in 0..4 {
                let Some(obj) = current.filter(|o| !o.is_null()) else {
                    break;
                };
                let Some(ancestor) = proxy(&self.conn, &obj).await else {
                    break;
                };
                if matches!(
                    ancestor.get_role().await,
                    Ok(atspi::Role::Frame | atspi::Role::Window | atspi::Role::Dialog)
                ) {
                    break;
                }
                if let Ok(s) = ancestor.get_state().await
                    && !s.contains(atspi::State::Sensitive)
                {
                    return Ok(false);
                }
                current = ancestor.parent().await.ok();
            }
            Ok(true)
        })
    }

    fn value(&self, e: &Element) -> Result<String> {
        self.block(async {
            let p = proxy(&self.conn, &e.raw.0)
                .await
                .ok_or_else(|| DriveError::NoAttribute {
                    id: e.id.clone(),
                    what: "proxy".into(),
                })?;
            if let Some(shown) = drop_down_shows(&self.conn, &e.raw.0).await {
                return Ok(shown);
            }
            let proxies = p
                .proxies()
                .await
                .map_err(|err| DriveError::Other(err.to_string()))?;
            // GTK's Text interface takes `-1` as "to the end" for a label, but
            // clamps it to 0 for an entry, which then reads back as empty. So
            // query how long the text is, and read exactly that.
            if let Ok(text) = proxies.text().await
                && let Ok(count) = text.character_count().await
                && let Ok(s) = text.get_text(0, count).await
            {
                return Ok(s);
            }
            if let Ok(v) = proxies.value().await
                && let Ok(n) = v.current_value().await
            {
                return Ok(n.to_string());
            }
            let role = p
                .get_role()
                .await
                .map_err(|err| DriveError::Other(err.to_string()))?;
            // A button, a check box, a row or a window shows what it is
            // through its name: the text on it, or the place of an editor
            // handle. Its description is a hint for people (a tooltip).
            if shows_its_name(role) {
                return p
                    .name()
                    .await
                    .map_err(|err| DriveError::Other(err.to_string()));
            }
            // A drawn widget (a glyph cell, a preview, a list drawn as text)
            // says what it shows in its description, the way an image carries
            // its alt text. An empty description means that it shows nothing
            // (a proof that differs nowhere lists no rows).
            p.description()
                .await
                .map_err(|err| DriveError::Other(err.to_string()))
        })
    }

    fn heard(&self, e: &Element) -> Result<String> {
        self.block(async {
            let p = proxy(&self.conn, &e.raw.0)
                .await
                .ok_or_else(|| DriveError::NoAttribute {
                    id: e.id.clone(),
                    what: "proxy".into(),
                })?;
            Ok(said(&p).await.join("\n"))
        })
    }

    fn key(&self, chord: &str) -> Result<()> {
        let keys = xdotool_keys(chord)?;
        // The window manager (openbox in the container, the real one on a
        // desktop) focuses the editor or sheet when it appears, so `xdotool
        // key` reaches the right window on its own.
        self.follow_the_keyboard();
        self.activate_touched(chord);
        let sent = send_key(chord, "key", &keys);
        self.invalidate();
        sent
    }

    fn hold_key(&self, chord: &str, presses: u32) -> Result<()> {
        let keys = xdotool_keys(chord)?;
        self.follow_the_keyboard();
        self.activate_touched(chord);
        // X drops a second press of a key that is already down: only its
        // own timer repeats a held key (2026-11-22: ten downs moved a handle
        // by one unit, a hold of 1.5 s by 26). So the key goes down once and
        // stays down for X's delay before the first repeat (660 ms) and one
        // repeat interval (40 ms) per press. The number of repeats is close
        // to `presses`, not exact.
        let held = std::time::Duration::from_millis(660 + 40 * u64::from(presses.max(1)));
        let sent = send_key(chord, "keydown", &keys);
        std::thread::sleep(held);
        let sent = sent.and_then(|()| send_key(chord, "keyup", &keys));
        self.invalidate();
        sent
    }

    fn select_named(&self, within: &Element, name: &str) -> Result<()> {
        self.invalidate();
        let started = std::time::Instant::now();
        let found = poll(find_timeout(), || {
            self.block(find_by_name(&self.conn, &within.raw.0, name))
        });
        self.note_walk(started);
        let item = Element {
            id: name.to_owned(),
            raw: RawElement(found.ok_or_else(|| {
                DriveError::NotFound(format!("the item {name:?}"), find_timeout())
            })?),
        };
        // The name may be on a label inside the row, and the list is what
        // selects. So the driver climbs until a list above the item selects
        // the child on the way up.
        let selected = self.block(async {
            let mut child_ref = item.raw.0.clone();
            for _ in 0..4 {
                if child_ref == within.raw.0 {
                    break;
                }
                let Some(child) = proxy(&self.conn, &child_ref).await else {
                    break;
                };
                let Ok(index) = child.get_index_in_parent().await else {
                    break;
                };
                let Ok(parent_ref) = child.parent().await else {
                    break;
                };
                let Some(parent) = proxy(&self.conn, &parent_ref).await else {
                    break;
                };
                if let Ok(proxies) = parent.proxies().await
                    && let Ok(selection) = proxies.selection().await
                    && selection.select_child(index).await.unwrap_or(false)
                {
                    return true;
                }
                child_ref = parent_ref.clone();
            }
            false
        });
        // A list of GTK 4 that offers no Selection (the list of a file
        // chooser) selects the item that a person clicks.
        let selected = if selected {
            Ok(())
        } else {
            self.click_middle(&item)
        };
        self.invalidate();
        selected
    }

    fn focus(&self, e: &Element) -> Result<()> {
        self.touch(e);
        self.activate_touched("focus");
        let grabbed = self.block(async {
            let p = proxy(&self.conn, &e.raw.0).await?;
            let component = p.proxies().await.ok()?.component().await.ok()?;
            component.grab_focus().await.ok()
        });
        let focused = match grabbed {
            Some(true) => Ok(()),
            // A widget that does not take the keyboard focus from AT-SPI takes
            // it from a click, as it does from a person.
            _ => self.click_middle(e),
        };
        self.invalidate();
        focused
    }

    fn focused(&self) -> Result<Vec<String>> {
        let started = std::time::Instant::now();
        let ids = self.block(async {
            let mut ids = Vec::new();
            let mut current = find_focused(&self.conn, &self.app).await;
            for _ in 0..40 {
                let Some(obj) = current else {
                    break;
                };
                let Some(p) = proxy(&self.conn, &obj).await else {
                    break;
                };
                let id = identifier_of(&p).await;
                if !id.is_empty() {
                    ids.push(id);
                }
                current = p.parent().await.ok();
            }
            ids
        });
        self.note_walk(started);
        Ok(ids)
    }

    fn focus_path(&self) -> Result<FocusPath> {
        let started = std::time::Instant::now();
        let (focused, nodes) = self.block(async {
            let focused = find_focused(&self.conn, &self.app).await;
            let mut nodes = Vec::new();
            let mut current = focused.clone();
            for _ in 0..40 {
                let Some(obj) = current else {
                    break;
                };
                let Some(p) = proxy(&self.conn, &obj).await else {
                    break;
                };
                let role = p.get_role().await.ok();
                // The application is above every window, and is no element
                // of any of them.
                if role == Some(atspi::Role::Application) {
                    break;
                }
                nodes.push(FocusNode {
                    id: identifier_of(&p).await,
                    role: role.map(|r| format!("{r:?}")).unwrap_or_default(),
                    name: said(&p).await.join("; "),
                });
                current = p.parent().await.ok();
            }
            (focused, nodes)
        });
        let frame = focused.and_then(|raw| {
            self.frame(&Element {
                id: FOCUSED_FIELD.into(),
                raw: RawElement(raw),
            })
            .ok()
        });
        self.note_walk(started);
        Ok(FocusPath { nodes, frame })
    }

    fn set_focused(&self, value: &str) -> Result<()> {
        let started = std::time::Instant::now();
        let field = || {
            let raw = self.block(focused_text_field(&self.conn, &self.app))?;
            Some(Element {
                id: FOCUSED_FIELD.into(),
                raw: RawElement(raw),
            })
        };
        let set = crate::set_until_it_stays(self, field, value);
        self.note_walk(started);
        set
    }

    fn frame(&self, e: &Element) -> Result<Frame> {
        self.extents(e)
            .map(frame_of)
            .ok_or_else(|| DriveError::NoAttribute {
                id: e.id.clone(),
                what: "extents".into(),
            })
    }

    fn frames(&self, window: &Element, ids: &[&str]) -> Result<Vec<(String, Frame)>> {
        self.block(async {
            // Each node carries the part that its scroll panes show. Nothing else clips,
            // so a control past the window's edge is reported there. A node
            // that is not showing is left out, with all that it holds.
            let mut out = Vec::new();
            let mut queue: Vec<(ObjectRefOwned, Option<Frame>)> = Vec::new();
            if let Some(p) = proxy(&self.conn, &window.raw.0).await
                && let Ok(kids) = p.get_children().await
            {
                queue.extend(kids.into_iter().filter(|k| !k.is_null()).map(|k| (k, None)));
            }
            let mut seen = 0usize;
            while seen < queue.len() {
                let (obj, clip) = queue[seen].clone();
                seen += 1;
                let Some(p) = proxy(&self.conn, &obj).await else {
                    continue;
                };
                if !p
                    .get_state()
                    .await
                    .is_ok_and(|s| s.contains(atspi::State::Showing))
                {
                    continue;
                }
                let frame = match p.proxies().await.ok() {
                    Some(proxies) => match proxies.component().await.ok() {
                        Some(component) => component
                            .get_extents(atspi::CoordType::Window)
                            .await
                            .ok()
                            .map(frame_of),
                        None => None,
                    },
                    None => None,
                };
                let id = Some(identifier_of(&p).await).filter(|id| ids.contains(&id.as_str()));
                if let Some(id) = id {
                    if let Some(visible) = frame.and_then(|f| crate::clipped(f, clip)) {
                        out.push((id, visible));
                    }
                    continue;
                }
                let clip = match (p.get_role().await.ok(), frame) {
                    (Some(atspi::Role::ScrollPane), Some(f)) => match crate::clipped(f, clip) {
                        Some(c) => Some(c),
                        None => continue,
                    },
                    _ => clip,
                };
                if let Ok(kids) = p.get_children().await {
                    queue.extend(kids.into_iter().filter(|k| !k.is_null()).map(|k| (k, clip)));
                }
                if queue.len() > 20_000 {
                    break;
                }
            }
            Ok(out)
        })
    }

    fn resize(&self, window: &Element, width: f64, height: f64) -> Result<()> {
        // GTK offers no size through AT-SPI. The window manager does, as it
        // does for a person dragging the corner, and it respects the window's
        // smallest size.
        let title = self
            .block(window_title_of(&self.conn, &window.raw.0))
            .ok_or_else(|| DriveError::Action(window.id.clone(), "window has no title".into()))?;
        let x_window = self.x_window(&title).ok_or_else(|| {
            DriveError::Action(window.id.clone(), format!("no X window titled {title:?}"))
        })?;
        let status = Command::new("xdotool")
            .args([
                "windowsize",
                "--sync",
                &x_window,
                &format!("{}", width.round() as i64),
                &format!("{}", height.round() as i64),
            ])
            .status()
            .map_err(|e| DriveError::Action(window.id.clone(), format!("xdotool: {e}")))?;
        let resized = if status.success() {
            Ok(())
        } else {
            Err(DriveError::Action(
                window.id.clone(),
                format!("xdotool windowsize exited {status}"),
            ))
        };
        self.invalidate();
        resized
    }

    fn screenshot(&self) -> Result<image::RgbaImage> {
        let dir = std::env::temp_dir().join(format!("loveletter-shot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| DriveError::Screenshot(e.to_string()))?;
        let file = dir.join(format!("{}.png", self.child.id()));
        let status = Command::new("import")
            .args(["-window", "root"])
            .arg(&file)
            .status()
            .map_err(|e| DriveError::Screenshot(format!("ImageMagick import: {e}")))?;
        if !status.success() {
            return Err(DriveError::Screenshot(format!("import exited {status}")));
        }
        let screen = image::open(&file)
            .map(|i| i.to_rgba8())
            .map_err(|e| DriveError::Screenshot(e.to_string()))?;
        // ImageMagick gives the whole display. The picture is of the main
        // window, as on the other platforms, so the rest is cut away. The
        // accessibility tree places a window at its own corner, not on the
        // display, so the place comes from the X server: the largest
        // visible window of the app is its main one. When no place can be
        // read, the display stays whole.
        let Some((x, y, width, height)) = self
            .x_windows()
            .iter()
            .filter_map(|id| x_geometry(id))
            .max_by_key(|(_, _, width, height)| u64::from(*width) * u64::from(*height))
        else {
            return Ok(screen);
        };
        let width = width.min(screen.width().saturating_sub(x));
        let height = height.min(screen.height().saturating_sub(y));
        if width == 0 || height == 0 {
            return Ok(screen);
        }
        Ok(image::imageops::crop_imm(&screen, x, y, width, height).to_image())
    }

    fn quit(mut self) -> Result<ExitStatus> {
        if self.times {
            eprintln!(
                "time: [driver] tree walks {:.2}s over {} walks",
                self.walk_ns.get() as f64 / 1e9,
                self.walk_runs.get()
            );
        }
        if let Err(e) = self.quit_through_the_menu() {
            // An app left behind still responds on the accessibility bus once
            // its test is gone, and the next scenario's driver attaches to it.
            // Its font is a temporary directory that was deleted with the test,
            // so its window reports reload errors that the next scenario takes
            // for its own. Quitting through the app is the rule, because that
            // flushes the coverage profile. A Quit that cannot be reached is
            // the one case where the app must not outlive the test.
            let _ = self.child.kill();
            let _ = self.child.wait();
            return Err(e);
        }
        crate::wait_graceful(&mut self.child, QUIT_TIMEOUT)
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

/// AT-SPI's `(x, y, width, height)` as a [`Frame`].
fn frame_of((x, y, width, height): (i32, i32, i32, i32)) -> Frame {
    Frame {
        x: f64::from(x),
        y: f64::from(y),
        width: f64::from(width),
        height: f64::from(height),
    }
}

/// Where an X window is and how big it is: `(x, y, width, height)`.
fn window_geometry(window: &str) -> Option<(i32, i32, i32, i32)> {
    let out = Command::new("xdotool")
        .args(["getwindowgeometry", "--shell", window])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |name: &str| -> Option<i32> {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('=')?.trim().parse().ok())
    };
    Some((field("X")?, field("Y")?, field("WIDTH")?, field("HEIGHT")?))
}

/// Where the pointer is on screen.
fn pointer_location() -> Option<(i32, i32)> {
    let out = Command::new("xdotool")
        .args(["getmouselocation", "--shell"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |name: &str| -> Option<i32> {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('=')?.trim().parse().ok())
    };
    Some((field("X")?, field("Y")?))
}

/// How big the screen is.
fn display_size() -> Option<(i32, i32)> {
    let out = Command::new("xdotool")
        .arg("getdisplaygeometry")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut numbers = text.split_whitespace().map(|n| n.parse::<i32>().ok());
    Some((numbers.next()??, numbers.next()??))
}

/// Whether the point `(x, y)` lies on the window `(wx, wy, ww, wh)`.
fn lies_on((x, y): (i32, i32), (wx, wy, ww, wh): (i32, i32, i32, i32)) -> bool {
    (wx..wx + ww).contains(&x) && (wy..wy + wh).contains(&y)
}

// Why not the CLI or the UI: xdotool's answer for a window that hangs off
// the display's edge cannot be made in a scenario, where the window manager
// places every window whole.
#[cfg(test)]
mod geometry_tests {
    use super::geometry_from;

    #[test]
    fn a_window_place_is_read_and_cut_at_the_displays_edge() {
        let whole = "WINDOW=4194311\nX=280\nY=272\nWIDTH=720\nHEIGHT=480\nSCREEN=0\n";
        assert_eq!(geometry_from(whole), Some((280, 272, 720, 480)));
        let off = "X=-20\nY=10\nWIDTH=720\nHEIGHT=480\n";
        assert_eq!(geometry_from(off), Some((0, 10, 700, 480)));
        assert_eq!(geometry_from("X=1\nY=2\n"), None);
    }
}

// Why not the CLI or the UI: the scenario `navigate` proves the rule on a
// real window manager, but only a busy machine gives the focus late there.
// The choice itself is tested here for each case, on any machine.
#[cfg(test)]
mod keyboard_tests {
    use super::moved_within_the_app;

    #[test]
    fn the_keys_follow_a_focus_that_moved_to_another_window_of_the_app() {
        let windows = ["41".to_owned(), "52".to_owned()];
        // The editor took the focus from the main window.
        assert!(moved_within_the_app(Some("41"), "52", &windows));
        // The focus stayed where the press was made.
        assert!(!moved_within_the_app(Some("41"), "41", &windows));
        // Another program's window has the focus: the keys do not follow it.
        assert!(!moved_within_the_app(Some("41"), "77", &windows));
        // No window had the focus at the press, and one of the app's has it now.
        assert!(moved_within_the_app(None, "52", &windows));
    }
}
