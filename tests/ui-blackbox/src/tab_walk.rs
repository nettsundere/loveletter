//! The walk of a window or a sheet with the Tab key: what a person who uses
//! the keyboard alone meets there.
//!
//! The walk presses Tab until the keyboard focus is back on the control
//! that it began on, and then does the same with Shift+Tab. It names a
//! fault when a press leaves the focus on no control, puts it on a control
//! that has neither a name nor an identifier, takes it out of the sheet, or
//! does not move it; when the focus never comes back; and when Shift+Tab
//! does not visit the stops of Tab in reverse.
//!
//! The walk asserts no order of the stops, so a change of a layout does not
//! break it. It prints the stops, so that a reader can judge whether their
//! order follows the layout. Where the keys of the arrows move inside a
//! group (the rows of a list, the buttons of a radio group), the platform
//! gives Tab one stop for the group, and so the walk counts one.
//!
//! The walk cannot tell whether the focus is visible: the accessibility
//! tree says which control has the focus, and not whether the app draws a
//! ring around it. A person checks that by eye.

use loveletter_ui_driver::{FocusNode, FocusPath};

/// How many presses a walk gives the focus to come back to its start.
pub const PRESSES_AT_MOST: usize = 80;

/// What is wrong at one place of a walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TabFaultKind {
    /// The press left the focus on no control.
    OnNothing,
    /// The press put the focus on a control that has neither a name for a
    /// screen reader nor an identifier.
    Nameless,
    /// The press took the focus out of the window or sheet that the walk is
    /// of, to the window behind it.
    LeftTheSurface,
    /// The press did not move the focus, on a surface with more stops.
    DidNotMove,
    /// The focus did not come back to the control that the walk began on.
    NoReturn,
    /// Shift+Tab did not visit the stops of Tab in reverse.
    NotTheReverse,
    /// Tab met other stops each time that it went round: the ring did not
    /// come to rest.
    NotAtRest,
}

/// One fault of a walk: what is wrong, and at which stop. A scenario names
/// the faults that it knows of in a list that only shrinks, so the type is
/// plain data that two runs give alike.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TabFault {
    pub kind: TabFaultKind,
    /// Whether the key was Shift+Tab.
    pub backward: bool,
    /// The stop that the press was made on, as [`Stop::label`] writes it;
    /// empty for a fault of the whole walk ([`TabFaultKind::NotTheReverse`],
    /// [`TabFaultKind::NotAtRest`], and [`TabFaultKind::NoReturn`]: where a walk begins depends on what
    /// had the focus when the surface opened, and that may differ from run
    /// to run).
    pub at: String,
}

impl TabFault {
    pub fn new(kind: TabFaultKind, backward: bool, at: &str) -> Self {
        Self {
            kind,
            backward,
            at: at.to_owned(),
        }
    }

    fn key(&self) -> &'static str {
        if self.backward { "Shift+Tab" } else { "Tab" }
    }
}

impl std::fmt::Display for TabFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (key, at) = (self.key(), &self.at);
        match self.kind {
            TabFaultKind::OnNothing => {
                write!(f, "on {at}, {key} leaves the focus on no control")
            }
            TabFaultKind::Nameless => write!(
                f,
                "on {at}, {key} puts the focus on a control that has no name and no identifier"
            ),
            TabFaultKind::LeftTheSurface => {
                write!(f, "on {at}, {key} takes the focus out of the surface")
            }
            TabFaultKind::DidNotMove => write!(f, "on {at}, {key} does not move the focus"),
            TabFaultKind::NoReturn => write!(
                f,
                "{key} does not bring the focus back to where the walk began"
            ),
            TabFaultKind::NotTheReverse => {
                write!(f, "Shift+Tab does not visit the stops of Tab in reverse")
            }
            TabFaultKind::NotAtRest => write!(
                f,
                "Tab meets other stops each time that it goes round, so the ring never comes to rest"
            ),
        }
    }
}

/// A fault as a walk found it, with what the walk saw there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub fault: TabFault,
    /// What the driver read at the fault, for the reader of a failure.
    pub seen: String,
}

/// A control that a press of Tab stopped on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// The identifiers of the focused element and of the elements above it,
    /// up to the surface, the nearest first.
    pub ids: Vec<String>,
    /// The role of the focused element.
    pub role: String,
    /// What a screen reader reads for the stop: for the focused element, or
    /// for the nearest element above it that reads something, up to the
    /// first one that carries an identifier.
    pub name: String,
    /// The roles of the focused element and of the elements above it, up to
    /// the surface: where the stop stands in the surface.
    pub place: Vec<String>,
    /// Where the focused element stands, in whole units of the driver's
    /// frames: left, top, width and height. `None` when the driver gave no
    /// frame.
    pub frame: Option<(i64, i64, i64, i64)>,
}

/// A control that the system puts among the stops by itself, and that a
/// screen reader reads by its role alone. It passes without a name when the
/// thing that it belongs to is a stop of the same ring, so that a person
/// knows what it acts on.
///
/// There is one such control: on macOS, with Keyboard navigation on, AppKit
/// makes a scroll bar that shows (`AXScrollBar` in an `AXScrollArea`) a stop
/// of Tab, in Apple's own apps as in this one, and VoiceOver reads it as
/// "scroll bar" with its value. It passes when what its scroll area holds is
/// a stop of the ring. Two scroll areas that stand in the same place of one
/// sheet and carry no identifier cannot be told apart here. GTK and WinUI
/// put no such control in the ring: a pane of GTK that takes the focus is
/// the app's to name, and a ScrollViewer of WinUI is no stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemStop {
    /// The stop that the press was made on.
    pub after: String,
    /// The role of the control.
    pub role: String,
    /// The roles of the elements above it, up to the surface.
    place: Vec<String>,
    seen: String,
}

impl Stop {
    /// The stop in one phrase, for a line of the walk and for a fault: its
    /// identifiers from the focused part outwards (`button in marks-kind`
    /// for the button inside a drop-down), or its role and name when it has
    /// none.
    pub fn label(&self) -> String {
        if self.ids.is_empty() {
            format!("{} {:?}", self.role, self.name)
        } else {
            format!("`{}`", self.ids.join(" in "))
        }
    }

    /// Whether the two could be the same control: the same identifiers on
    /// the way up and the same role. The rows of a libadwaita list are all
    /// alike in this, since their parts carry the toolkit's own identifiers;
    /// a control with an identifier of the app's is alike to itself alone.
    fn alike(&self, other: &Stop) -> bool {
        self.ids == other.ids && self.role == other.role
    }

    /// Which of `earlier`, the stops of the walk so far, this stop is, if it
    /// is one of them. A stop with the name of an earlier stop that is
    /// alike is that stop. A stop with another name is the one earlier stop
    /// alike to it when it stands in that stop's place: a control whose
    /// name changes while the sheet is walked (a Cancel button that becomes
    /// Close) is still the same control. Where two or more earlier stops
    /// are alike, they are rows, and a row that a list has scrolled into
    /// the place of another is another row: only the name tells.
    fn among(&self, earlier: &[Stop]) -> Option<usize> {
        let alike: Vec<usize> = (0..earlier.len())
            .filter(|&i| self.alike(&earlier[i]))
            .collect();
        if let Some(&named) = alike.iter().find(|&&i| earlier[i].name == self.name) {
            return Some(named);
        }
        match alike.as_slice() {
            [one] if self.frame.is_some() && self.frame == earlier[*one].frame => Some(*one),
            _ => None,
        }
    }

    /// Whether this stop of the walk `own` and `other` of the walk `others`
    /// are the same control. Where each is the only one of its kind in its
    /// walk, they are the same whatever each reads at the moment; rows that
    /// are alike are told apart by their names.
    fn same_across(&self, own: &[Stop], other: &Stop, others: &[Stop]) -> bool {
        let only = |stop: &Stop, walk: &[Stop]| walk.iter().filter(|s| s.alike(stop)).count() == 1;
        self.alike(other) && (self.name == other.name || (only(self, own) && only(other, others)))
    }

    /// The line that the walk prints for the stop.
    fn line(&self) -> String {
        let id = if self.ids.is_empty() {
            "no identifier".to_owned()
        } else {
            self.ids.join(" in ")
        };
        let name = if self.name.is_empty() {
            "no name".to_owned()
        } else {
            format!("{:?}", self.name)
        };
        format!("{id} | {} | {name}", self.role)
    }
}

/// What one reading of the focus is, for a walk of `surface`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reading {
    Stop(Stop),
    /// No element has the focus, or the surface itself has it and none of
    /// its controls.
    Nothing(String),
    /// The focus is on a control of the surface that has neither a name nor
    /// an identifier.
    Nameless(String),
    /// The focus is on a control without a name that the system may have
    /// put there itself: its role, the roles above it, and what was read.
    Systems(String, Vec<String>, String),
    /// The focus is outside the surface.
    Outside(String),
}

/// The elements of a path in one phrase, the nearest first.
fn written(nodes: &[FocusNode]) -> String {
    if nodes.is_empty() {
        return "no element has the focus".to_owned();
    }
    let parts: Vec<String> = nodes
        .iter()
        .take(6)
        .map(|node| {
            let id = if node.id.is_empty() {
                String::new()
            } else {
                format!(" `{}`", node.id)
            };
            let name = if node.name.is_empty() {
                String::new()
            } else {
                format!(" {:?}", node.name)
            };
            format!("{}{id}{name}", node.role)
        })
        .collect();
    format!("the focus is on {}", parts.join(", in "))
}

fn read(surface: &str, path: &FocusPath) -> Reading {
    let nodes = &path.nodes;
    let Some(at) = nodes.iter().position(|node| node.id == surface) else {
        let named = nodes
            .iter()
            .any(|node| !node.id.is_empty() || !node.name.is_empty());
        return if named {
            Reading::Outside(written(nodes))
        } else {
            Reading::Nothing(written(nodes))
        };
    };
    let own = &nodes[..at];
    let Some(first) = own.first() else {
        return Reading::Nothing(format!("{}, and on none of its controls", written(nodes)));
    };
    let ids: Vec<String> = own
        .iter()
        .filter(|node| !node.id.is_empty())
        .map(|node| node.id.clone())
        .collect();
    // The part that holds the focus may read nothing itself (the editor
    // inside a text field). The control around it speaks for it. An element
    // beyond the first identifier is another control: a pane, a list.
    let mut name = String::new();
    for node in own {
        if !node.name.is_empty() {
            name.clone_from(&node.name);
            break;
        }
        if !node.id.is_empty() {
            break;
        }
    }
    let place: Vec<String> = own.iter().map(|node| node.role.clone()).collect();
    if ids.is_empty() && name.is_empty() {
        let scroll_bar = first.role == "AXScrollBar"
            && own.get(1).is_some_and(|area| area.role == "AXScrollArea");
        return if scroll_bar {
            Reading::Systems(first.role.clone(), place[1..].to_vec(), written(nodes))
        } else {
            Reading::Nameless(written(nodes))
        };
    }
    Reading::Stop(Stop {
        ids,
        role: first.role.clone(),
        name,
        place,
        frame: path.frame.map(|frame| {
            (
                frame.x.round() as i64,
                frame.y.round() as i64,
                frame.width.round() as i64,
                frame.height.round() as i64,
            )
        }),
    })
}

/// One time around a surface with one key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ring {
    /// The stops in the order of the presses; the first is where the walk
    /// began.
    pub stops: Vec<Stop>,
    pub faults: Vec<Found>,
    /// Whether the focus came back to the first stop.
    pub closed: bool,
    /// Whether no control had the focus before the first press. The walk
    /// then begins at the control that the first press gives it.
    pub began_on_nothing: bool,
    pub presses: usize,
    /// The stops that the system put in the ring by itself ([`SystemStop`]).
    pub systems: Vec<SystemStop>,
}

impl Ring {
    fn fault(&mut self, kind: TabFaultKind, backward: bool, at: &str, seen: String) {
        let fault = TabFault::new(kind, backward, at);
        if !self.faults.iter().any(|found| found.fault == fault) {
            self.faults.push(Found { fault, seen });
        }
    }
}

/// Walk once around `surface`. `first` is where the focus is now, and
/// `press` presses the key and gives where the focus is after it, once it
/// has come to rest.
///
/// `rows_prove_it` is for a surface that is known not to bring the focus
/// back: the walk then ends as soon as stop after stop of one list has
/// shown why ([`SAME_KIND_IN_A_ROW`]), instead of going on to the ceiling.
/// Elsewhere the rows of a list are walked to the end: a short list whose
/// rows are stops is the way of some systems (a boxed list of GNOME), and
/// its ring closes.
pub fn walk_ring<E>(
    surface: &str,
    backward: bool,
    rows_prove_it: bool,
    first: FocusPath,
    press: impl FnMut() -> Result<FocusPath, E>,
) -> Result<Ring, E> {
    let mut ring = Ring::default();
    pressed_round(surface, backward, rows_prove_it, first, press, &mut ring)?;
    // A control of the system's passes when what it belongs to is a stop of
    // the ring: a stop that stands in the same place. Otherwise it is a
    // stop that says nothing, like any other.
    let (systems, nameless): (Vec<SystemStop>, Vec<SystemStop>) = std::mem::take(&mut ring.systems)
        .into_iter()
        .partition(|system| {
            ring.stops
                .iter()
                .any(|stop| stop.place.len() > 1 && stop.place.ends_with(&system.place))
        });
    ring.systems = systems;
    for stop in nameless {
        ring.fault(TabFaultKind::Nameless, backward, &stop.after, stop.seen);
    }
    Ok(ring)
}

fn pressed_round<E>(
    surface: &str,
    backward: bool,
    rows_prove_it: bool,
    first: FocusPath,
    mut press: impl FnMut() -> Result<FocusPath, E>,
    ring: &mut Ring,
) -> Result<(), E> {
    let mut before = first;
    let start = match read(surface, &before) {
        Reading::Stop(stop) => stop,
        _ => {
            ring.began_on_nothing = true;
            before = press()?;
            ring.presses += 1;
            match read(surface, &before) {
                Reading::Stop(stop) => stop,
                Reading::Nothing(seen)
                | Reading::Nameless(seen)
                | Reading::Outside(seen)
                | Reading::Systems(_, _, seen) => {
                    ring.fault(TabFaultKind::OnNothing, backward, "the start", seen);
                    return Ok(());
                }
            }
        }
    };
    ring.stops.push(start);
    // The stop that the last press was made on, and what the readings
    // outside the surface were, to see a walk that goes round out there.
    let mut at = ring.stops[0].label();
    let mut on_a_stop = true;
    let mut outside: Vec<String> = Vec::new();
    loop {
        if ring.presses >= PRESSES_AT_MOST {
            if outside.is_empty() {
                let seen = format!("{} presses from {}", ring.presses, ring.stops[0].label());
                ring.fault(TabFaultKind::NoReturn, backward, "", seen);
            }
            return Ok(());
        }
        let now = press()?;
        ring.presses += 1;
        if now == before {
            if on_a_stop && ring.stops.len() == 1 {
                // The surface has one stop, and the focus stays on it.
                ring.closed = true;
            } else if on_a_stop {
                ring.fault(TabFaultKind::DidNotMove, backward, &at, written(&now.nodes));
            }
            return Ok(());
        }
        match read(surface, &now) {
            Reading::Stop(stop) => {
                outside.clear();
                let met = stop.among(&ring.stops);
                if met == Some(0) {
                    ring.closed = true;
                    return Ok(());
                }
                if met.is_some() {
                    // The focus goes round without the first stop.
                    let seen = format!(
                        "from {} the focus came to {} a second time: {}",
                        ring.stops[0].label(),
                        stop.label(),
                        written(&now.nodes)
                    );
                    ring.fault(TabFaultKind::NoReturn, backward, "", seen);
                    return Ok(());
                }
                at = stop.label();
                on_a_stop = true;
                ring.stops.push(stop);
                // Stop after stop of one kind in one place (row after row
                // of a list) is the proof that each of them is a stop of
                // Tab: the focus will not be back before the list ends,
                // and going on to the ceiling would prove no more.
                if rows_prove_it && let Some(seen) = same_kind_in_a_row(&ring.stops) {
                    ring.fault(TabFaultKind::NoReturn, backward, "", seen);
                    return Ok(());
                }
            }
            Reading::Nothing(seen) => {
                ring.fault(TabFaultKind::OnNothing, backward, &at, seen);
                on_a_stop = false;
            }
            Reading::Nameless(seen) => {
                ring.fault(TabFaultKind::Nameless, backward, &at, seen);
                on_a_stop = false;
            }
            Reading::Systems(role, place, seen) => {
                ring.systems.push(SystemStop {
                    after: at.clone(),
                    role,
                    place,
                    seen,
                });
                on_a_stop = false;
            }
            Reading::Outside(seen) => {
                if outside.contains(&seen) {
                    // The focus goes round in the window behind.
                    return Ok(());
                }
                if outside.is_empty() {
                    ring.fault(TabFaultKind::LeftTheSurface, backward, &at, seen.clone());
                }
                outside.push(seen);
                on_a_stop = false;
            }
        }
        before = now;
    }
}

/// How many stops of one kind in a row prove that every one of that kind
/// is a stop of Tab.
pub const SAME_KIND_IN_A_ROW: usize = 8;

/// What the last stops have in common when the last
/// [`SAME_KIND_IN_A_ROW`] of them are of one kind: the same role in the
/// same place under the same control (the rows of one list). `None` when
/// they are not.
fn same_kind_in_a_row(stops: &[Stop]) -> Option<String> {
    let last = stops.len().checked_sub(SAME_KIND_IN_A_ROW)?;
    let run = &stops[last..];
    let first = &run[0];
    let around = |stop: &Stop| stop.ids.get(1..).unwrap_or_default().to_vec();
    let alike = run.iter().all(|stop| {
        stop.role == first.role && stop.place == first.place && around(stop) == around(first)
    });
    // Stops with no control around them that carries an identifier are
    // neighbours (the fields of a form), not the items of one list.
    let of = match around(first).first() {
        Some(id) if alike => format!("`{id}`"),
        _ => return None,
    };
    Some(format!(
        "{SAME_KIND_IN_A_ROW} stops in a row are each a {} of {of}: every one of them is a stop of Tab, where the arrow keys should move among them and Tab should pass the whole of them in one press",
        first.role
    ))
}

/// The fault of a walk back that is not the walk forward in reverse, if it
/// is not. Both rings begin at the same stop.
pub fn reverse_fault(forward: &Ring, back: &Ring) -> Option<Found> {
    if !(forward.closed && back.closed) {
        return None;
    }
    let mirrored = forward.stops.len() == back.stops.len()
        && forward
            .stops
            .iter()
            .skip(1)
            .zip(back.stops.iter().skip(1).rev())
            .all(|(there, here)| there.same_across(&forward.stops, here, &back.stops));
    if mirrored {
        return None;
    }
    let labels = |ring: &Ring| {
        ring.stops
            .iter()
            .map(Stop::label)
            .collect::<Vec<_>>()
            .join(", ")
    };
    Some(Found {
        fault: TabFault::new(TabFaultKind::NotTheReverse, true, ""),
        seen: format!(
            "Tab stops on {}; Shift+Tab stops on {}",
            labels(forward),
            labels(back)
        ),
    })
}

/// Whether two walks met the same stops in the same order.
pub fn same_stops(one: &Ring, other: &Ring) -> bool {
    one.stops.len() == other.stops.len()
        && one
            .stops
            .iter()
            .zip(&other.stops)
            .all(|(a, b)| a.same_across(&one.stops, b, &other.stops))
}

/// The fault of a ring that met other stops in each of its walks forward:
/// `before` and `last` are the two newest of them.
pub fn not_at_rest(before: &Ring, last: &Ring) -> Found {
    let labels = |ring: &Ring| {
        ring.stops
            .iter()
            .map(Stop::label)
            .collect::<Vec<_>>()
            .join(", ")
    };
    Found {
        fault: TabFault::new(TabFaultKind::NotAtRest, false, ""),
        seen: format!(
            "one walk stops on {}; the next stops on {}",
            labels(before),
            labels(last)
        ),
    }
}

/// The lines that a walk prints for one ring: its stops in order, each with
/// its identifier, its role and its name.
pub fn lines(surface: &str, backward: bool, ring: &Ring) -> Vec<String> {
    let key = if backward { "Shift+Tab" } else { "Tab" };
    let mut lines = vec![format!(
        "tab walk: `{surface}` with {key}: {} stops in {} presses{}{}",
        ring.stops.len(),
        ring.presses,
        if ring.closed {
            ""
        } else {
            ", and the focus did not come back"
        },
        if ring.began_on_nothing {
            "; no control had the focus before the first press"
        } else {
            ""
        },
    )];
    for (number, stop) in ring.stops.iter().enumerate() {
        lines.push(format!("tab walk:   {}. {}", number + 1, stop.line()));
    }
    for system in &ring.systems {
        lines.push(format!(
            "tab walk:   after {}: {} (the system's)",
            system.after, system.role
        ));
    }
    for found in &ring.faults {
        lines.push(format!(
            "tab walk:   fault: {} ({})",
            found.fault, found.seen
        ));
    }
    lines
}

/// What a scenario says about the faults that a walk found, against the
/// faults that the scenario knows of: `None` when they are the same. A new
/// fault fails the walk, and so does a known fault that the walk no longer
/// finds, so the list of known faults only shrinks.
pub fn verdict(surface: &str, found: &[Found], known: &[TabFault]) -> Option<String> {
    let new: Vec<String> = found
        .iter()
        .filter(|found| !known.contains(&found.fault))
        .map(|found| format!("{} ({})", found.fault, found.seen))
        .collect();
    let gone: Vec<String> = known
        .iter()
        .filter(|known| !found.iter().any(|found| found.fault == **known))
        .map(ToString::to_string)
        .collect();
    let mut said = Vec::new();
    if !new.is_empty() {
        said.push(format!(
            "the walk of `{surface}` with Tab found {}: {}",
            if new.len() == 1 {
                "a fault".to_owned()
            } else {
                format!("{} faults", new.len())
            },
            new.join("; ")
        ));
    }
    if !gone.is_empty() {
        said.push(format!(
            "the walk of `{surface}` no longer finds what the scenario lists as known, so take it off the list: {}",
            gone.join("; ")
        ));
    }
    (!said.is_empty()).then(|| said.join(". "))
}

// Why not the CLI or the UI: the walk decides when a scenario's own step
// passes or fails, so a scenario cannot check it. Each kind of fault needs
// an app whose focus goes wrong in that way, and the real apps are fixed
// when the walk finds one. The walk takes the readings of the focus as
// values, so these tests press no key.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use loveletter_ui_driver::{FocusNode, FocusPath};

    use super::{
        PRESSES_AT_MOST, Ring, SAME_KIND_IN_A_ROW, TabFault, TabFaultKind, lines, reverse_fault,
        verdict, walk_ring,
    };

    const SHEET: &str = "history-sheet";

    fn node(id: &str, role: &str, name: &str) -> FocusNode {
        FocusNode {
            id: id.into(),
            role: role.into(),
            name: name.into(),
        }
    }

    /// The focus on a control of the sheet, which lies on the main window.
    fn on(id: &str, name: &str) -> FocusPath {
        FocusPath {
            nodes: vec![
                node(id, "button", name),
                node(SHEET, "dialog", "History"),
                node("window-main", "window", "Demo"),
            ],
            frame: None,
        }
    }

    /// The focus on an element of the sheet that says nothing of itself.
    fn on_a_holder() -> FocusPath {
        FocusPath {
            nodes: vec![
                node("", "pane", ""),
                node(SHEET, "dialog", "History"),
                node("window-main", "window", "Demo"),
            ],
            frame: None,
        }
    }

    /// The focus on a control of the window behind the sheet.
    fn behind(id: &str) -> FocusPath {
        FocusPath {
            nodes: vec![
                node(id, "button", "Glyphs"),
                node("window-main", "window", "Demo"),
            ],
            frame: None,
        }
    }

    fn nothing() -> FocusPath {
        FocusPath::default()
    }

    /// Walk a surface whose focus goes through `readings` and then round
    /// again, beginning on the first of them.
    fn walked(backward: bool, readings: &[FocusPath]) -> Ring {
        let mut next = 0usize;
        walk_ring(SHEET, backward, false, readings[0].clone(), || {
            next = (next + 1) % readings.len();
            Ok::<_, std::convert::Infallible>(readings[next].clone())
        })
        .unwrap_or_else(|never| match never {})
    }

    fn faults(ring: &Ring) -> Vec<TabFault> {
        ring.faults
            .iter()
            .map(|found| found.fault.clone())
            .collect()
    }

    fn labels(ring: &Ring) -> Vec<String> {
        ring.stops.iter().map(super::Stop::label).collect()
    }

    #[test]
    fn a_clean_ring_closes_with_its_stops_in_order_and_no_fault() {
        let ring = walked(
            false,
            &[
                on("since", "Since"),
                on("until", "Until"),
                on("close", "Close"),
            ],
        );
        assert!(ring.closed);
        assert_eq!(ring.presses, 3);
        assert_eq!(labels(&ring), ["`since`", "`until`", "`close`"]);
        assert_eq!(faults(&ring), []);
        assert_eq!(verdict(SHEET, &ring.faults, &[]), None);
        assert_eq!(
            lines(SHEET, false, &ring),
            [
                "tab walk: `history-sheet` with Tab: 3 stops in 3 presses",
                "tab walk:   1. since | button | \"Since\"",
                "tab walk:   2. until | button | \"Until\"",
                "tab walk:   3. close | button | \"Close\"",
            ]
        );
    }

    #[test]
    fn a_surface_with_one_stop_is_a_ring_of_one() {
        let ring = walked(false, &[on("ok", "OK")]);
        assert!(ring.closed);
        assert_eq!(faults(&ring), []);
    }

    #[test]
    fn a_press_that_leaves_the_focus_on_no_control_is_named_by_the_stop_before_it() {
        let ring = walked(
            false,
            &[
                on("since", "Since"),
                on("until", "Until"),
                nothing(),
                on("list", "Changes"),
            ],
        );
        // The walk goes on past the fault and still comes back.
        assert!(ring.closed);
        assert_eq!(labels(&ring), ["`since`", "`until`", "`list`"]);
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::OnNothing, false, "`until`")]
        );
        let said = verdict(SHEET, &ring.faults, &[]).unwrap();
        assert_eq!(
            said,
            "the walk of `history-sheet` with Tab found a fault: on `until`, Tab leaves the focus on no control (no element has the focus)"
        );
    }

    #[test]
    fn the_surface_itself_with_the_focus_is_no_control() {
        let on_the_sheet = FocusPath {
            nodes: vec![node(SHEET, "dialog", "History")],
            frame: None,
        };
        let ring = walked(
            false,
            &[on("since", "Since"), on_the_sheet, on("close", "Close")],
        );
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::OnNothing, false, "`since`")]
        );
    }

    #[test]
    fn a_stop_with_no_name_and_no_identifier_is_a_fault() {
        let ring = walked(
            false,
            &[on("until", "Until"), on_a_holder(), on("list", "Changes")],
        );
        assert!(ring.closed);
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::Nameless, false, "`until`")]
        );
        assert!(ring.faults[0].seen.contains("pane"), "{:?}", ring.faults);
    }

    /// The focus on a part of a scroll area of the sheet, as macOS names
    /// its roles.
    fn in_a_scroll_area(id: &str, role: &str, name: &str) -> FocusPath {
        FocusPath {
            nodes: vec![
                node(id, role, name),
                node("", "AXScrollArea", ""),
                node(SHEET, "AXSheet", ""),
                node("window-main", "AXWindow", "Demo"),
            ],
            frame: None,
        }
    }

    #[test]
    fn a_scroll_bar_of_the_system_passes_when_what_it_scrolls_is_a_stop() {
        let ring = walked(
            false,
            &[
                on("close", "Close"),
                in_a_scroll_area("history-table", "AXTable", "History"),
                in_a_scroll_area("", "AXScrollBar", ""),
            ],
        );
        assert!(ring.closed);
        assert_eq!(faults(&ring), []);
        assert_eq!(labels(&ring), ["`close`", "`history-table`"]);
        assert_eq!(
            lines(SHEET, false, &ring)[3],
            "tab walk:   after `history-table`: AXScrollBar (the system's)"
        );
        // A scroll bar of an area whose content is no stop says nothing of
        // what it scrolls: a stop without a name, as any other.
        let ring = walked(
            false,
            &[
                on("close", "Close"),
                in_a_scroll_area("", "AXScrollBar", ""),
            ],
        );
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::Nameless, false, "`close`")]
        );
        // Another control without a name in a scroll area is a fault.
        let ring = walked(
            false,
            &[
                on("close", "Close"),
                in_a_scroll_area("history-table", "AXTable", "History"),
                in_a_scroll_area("", "AXButton", ""),
            ],
        );
        assert_eq!(
            faults(&ring),
            [TabFault::new(
                TabFaultKind::Nameless,
                false,
                "`history-table`"
            )]
        );
    }

    #[test]
    fn a_part_without_a_name_takes_the_name_of_the_control_around_it() {
        // The editor inside a text field holds the focus and reads nothing.
        let inside = FocusPath {
            nodes: vec![
                node("", "Text", ""),
                node("since", "Entry", "Since"),
                node(SHEET, "dialog", "History"),
            ],
            frame: None,
        };
        let ring = walked(false, &[inside, on("close", "Close")]);
        assert_eq!(faults(&ring), []);
        assert_eq!(ring.stops[0].name, "Since");
        assert_eq!(ring.stops[0].role, "Text");
        // A control with a name and no identifier is a stop too.
        let named = FocusPath {
            nodes: vec![node("", "button", "Help"), node(SHEET, "dialog", "History")],
            frame: None,
        };
        let ring = walked(false, &[on("close", "Close"), named]);
        assert_eq!(faults(&ring), []);
        assert_eq!(labels(&ring), ["`close`", "button \"Help\""]);
    }

    #[test]
    fn a_focus_that_leaves_the_sheet_for_the_window_behind_is_a_fault() {
        let ring = walked(
            false,
            &[
                on("since", "Since"),
                on("close", "Close"),
                behind("glyph-list"),
                behind("preview"),
            ],
        );
        assert!(ring.closed);
        // One fault for the whole stretch outside.
        assert_eq!(
            faults(&ring),
            [TabFault::new(
                TabFaultKind::LeftTheSurface,
                false,
                "`close`"
            )]
        );
        assert!(ring.faults[0].seen.contains("`glyph-list`"));
        // A focus that stays in the window behind ends the walk there, with
        // that one fault.
        let mut readings = vec![on("close", "Close")];
        for _ in 0..3 {
            readings.extend([behind("glyph-list"), behind("preview")]);
        }
        let mut next = 0usize;
        let ring = walk_ring(SHEET, false, false, readings[0].clone(), || {
            next = (next + 1).min(readings.len() - 1);
            Ok::<_, std::convert::Infallible>(readings[next].clone())
        })
        .unwrap();
        assert!(!ring.closed);
        assert_eq!(
            faults(&ring),
            [TabFault::new(
                TabFaultKind::LeftTheSurface,
                false,
                "`close`"
            )]
        );
        assert!(ring.presses < 6, "{}", ring.presses);
    }

    #[test]
    fn a_focus_that_never_comes_back_fails_at_the_ceiling() {
        // Every press finds a new control, of another kind each time.
        let mut count = 0usize;
        let ring = walk_ring(SHEET, false, false, on("first", "First"), || {
            count += 1;
            let mut path = on(&format!("control-{count}"), "Control");
            path.nodes[0].role = format!("kind {}", count % 3);
            Ok::<_, std::convert::Infallible>(path)
        })
        .unwrap();
        assert!(!ring.closed);
        assert_eq!(ring.presses, PRESSES_AT_MOST);
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::NoReturn, false, "")]
        );
        // A ring that leaves the first stop out is seen at its second turn.
        let readings = [on("first", "First"), on("a", "A"), on("b", "B")];
        let mut next = 0usize;
        let ring = walk_ring(SHEET, false, false, readings[0].clone(), || {
            next = if next == 2 { 1 } else { next + 1 };
            Ok::<_, std::convert::Infallible>(readings[next].clone())
        })
        .unwrap();
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::NoReturn, false, "")]
        );
        assert_eq!(ring.presses, 3);
    }

    #[test]
    fn rows_of_one_list_that_are_each_a_stop_end_the_walk_with_that_reason() {
        let row = |n: usize| FocusPath {
            nodes: vec![
                node(&format!("check-row-{n}"), "Button", "A finding"),
                node("check-table", "List", "Check results"),
                node(SHEET, "dialog", "History"),
            ],
            frame: None,
        };
        let mut count = 0usize;
        let ring = walk_ring(SHEET, false, true, on("close", "Close"), || {
            count += 1;
            Ok::<_, std::convert::Infallible>(row(count))
        })
        .unwrap();
        assert!(!ring.closed);
        assert_eq!(ring.presses, SAME_KIND_IN_A_ROW);
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::NoReturn, false, "")]
        );
        assert_eq!(
            ring.faults[0].seen,
            "8 stops in a row are each a Button of `check-table`: every one of them is a stop of Tab, where the arrow keys should move among them and Tab should pass the whole of them in one press"
        );
        // Where the surface is not known for it, the rows are walked to the
        // end, and a list of twenty rows that are stops is a ring.
        let mut readings = vec![on("close", "Close")];
        readings.extend((1..=20).map(row));
        let ring = walked(false, &readings);
        assert!(ring.closed);
        assert_eq!(faults(&ring), []);
        assert_eq!(ring.stops.len(), 21);
    }

    #[test]
    fn a_press_that_does_not_move_the_focus_is_a_fault_where_there_are_more_stops() {
        let readings = [on("since", "Since"), on("notes", "Notes")];
        let mut next = 0usize;
        let ring = walk_ring(SHEET, false, false, readings[0].clone(), || {
            next = 1;
            Ok::<_, std::convert::Infallible>(readings[next].clone())
        })
        .unwrap();
        assert!(!ring.closed);
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::DidNotMove, false, "`notes`")]
        );
    }

    #[test]
    fn a_walk_that_begins_with_no_focus_begins_at_the_first_press() {
        let readings = [on("since", "Since"), on("close", "Close")];
        let mut next = 1usize;
        let ring = walk_ring(SHEET, false, false, nothing(), || {
            next = (next + 1) % 2;
            Ok::<_, std::convert::Infallible>(readings[next].clone())
        })
        .unwrap();
        assert!(ring.began_on_nothing && ring.closed);
        assert_eq!(labels(&ring), ["`since`", "`close`"]);
        assert_eq!(faults(&ring), []);
        // A surface that gives the first press no control either.
        let ring = walk_ring(SHEET, true, false, nothing(), || {
            Ok::<_, std::convert::Infallible>(nothing())
        })
        .unwrap();
        assert_eq!(
            faults(&ring),
            [TabFault::new(TabFaultKind::OnNothing, true, "the start")]
        );
    }

    #[test]
    fn shift_tab_must_visit_the_stops_of_tab_in_reverse() {
        let stops = [
            on("since", "Since"),
            on("until", "Until"),
            on("close", "Close"),
        ];
        let forward = walked(false, &stops);
        let mirrored = [stops[0].clone(), stops[2].clone(), stops[1].clone()];
        let back = walked(true, &mirrored);
        assert_eq!(reverse_fault(&forward, &back), None);
        // Shift+Tab that goes the way of Tab is not the reverse.
        let same_way = walked(true, &stops);
        let found = reverse_fault(&forward, &same_way).unwrap();
        assert_eq!(
            found.fault,
            TabFault::new(TabFaultKind::NotTheReverse, true, "")
        );
        assert_eq!(
            found.seen,
            "Tab stops on `since`, `until`, `close`; Shift+Tab stops on `since`, `until`, `close`"
        );
        // Shift+Tab that leaves a stop out is not the reverse either.
        let short = walked(true, &[stops[0].clone(), stops[2].clone()]);
        assert!(reverse_fault(&forward, &short).is_some());
        // A ring that did not close has its own fault, and no second one.
        let open = Ring::default();
        assert_eq!(reverse_fault(&forward, &open), None);
    }

    #[test]
    fn a_control_that_changes_its_name_is_the_same_control_where_it_stands() {
        let at = |id: &str, name: &str, x: f64| {
            let mut path = on(id, name);
            path.frame = Some(loveletter_ui_driver::Frame {
                x,
                y: 10.0,
                width: 80.0,
                height: 24.0,
            });
            path
        };
        // Cancel becomes Close between the two walks.
        let forward = walked(
            false,
            &[at("field", "Field", 0.0), at("close", "Cancel", 100.0)],
        );
        let later = walked(
            false,
            &[at("field", "Field", 0.0), at("close", "Close", 100.0)],
        );
        assert!(super::same_stops(&forward, &later));
        let back = walked(
            true,
            &[at("field", "Field", 0.0), at("close", "Close", 100.0)],
        );
        assert_eq!(reverse_fault(&forward, &back), None);
        // Rows with the toolkit's identifiers and other names are stops of
        // their own, also the row that the list has scrolled into the place
        // of another.
        let five = |last: &str| {
            walked(
                false,
                &[
                    at("row", "New Font", 0.0),
                    at("row", "Open", 40.0),
                    at("row", "Save", 80.0),
                    at("row", "Undo", 80.0),
                    at("row", last, 80.0),
                ],
            )
        };
        let rows = five("Redo");
        assert!(rows.closed);
        assert_eq!(faults(&rows), []);
        assert_eq!(rows.stops.len(), 5);
        // Two walks of such rows are the same walk when the names agree.
        assert!(super::same_stops(&rows, &five("Redo")));
        assert!(!super::same_stops(&rows, &five("Cut")));
    }

    #[test]
    fn a_ring_that_meets_other_stops_each_time_is_named_with_both() {
        let long = walked(
            false,
            &[on("field", "Field"), on("run", "Run"), on("close", "Close")],
        );
        let short = walked(false, &[on("field", "Field"), on("close", "Close")]);
        let found = super::not_at_rest(&long, &short);
        assert_eq!(
            found.fault,
            TabFault::new(TabFaultKind::NotAtRest, false, "")
        );
        assert_eq!(
            found.seen,
            "one walk stops on `field`, `run`, `close`; the next stops on `field`, `close`"
        );
        assert_eq!(
            found.fault.to_string(),
            "Tab meets other stops each time that it goes round, so the ring never comes to rest"
        );
    }

    #[test]
    fn the_list_of_known_faults_only_shrinks() {
        let ring = walked(
            false,
            &[on("until", "Until"), on_a_holder(), on("list", "Changes")],
        );
        let known = [TabFault::new(TabFaultKind::Nameless, false, "`until`")];
        // The known fault is still there: the walk passes.
        assert_eq!(verdict(SHEET, &ring.faults, &known), None);
        // The fault is fixed: the list must lose it.
        let clean = walked(false, &[on("until", "Until"), on("list", "Changes")]);
        assert_eq!(
            verdict(SHEET, &clean.faults, &known).unwrap(),
            "the walk of `history-sheet` no longer finds what the scenario lists as known, so take it off the list: on `until`, Tab puts the focus on a control that has no name and no identifier"
        );
        // Another fault beside the known one fails.
        let worse = walked(
            false,
            &[
                on("until", "Until"),
                on_a_holder(),
                on("list", "Changes"),
                nothing(),
            ],
        );
        let said = verdict(SHEET, &worse.faults, &known).unwrap();
        assert!(
            said.contains("on `list`, Tab leaves the focus on no control"),
            "{said}"
        );
        assert!(!said.contains("take it off"), "{said}");
    }
}
