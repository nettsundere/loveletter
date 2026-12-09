//! What the driver reports when the accessibility bus gives no answer.
//!
//! Three sides take part in every call of the driver. The bus (the
//! `dbus-daemon` that `at-spi-bus-launcher` starts) carries the call. The
//! registry (`at-spi2-registryd`) answers for the desktop and lists the
//! applications. The app answers for its own nodes. Twice on 2026-11-30 a
//! scenario in a run of six side by side waited 120 s and failed with
//! "the app or its registry stopped answering", and nothing said which.
//! So the driver keeps the calls of its walks that wait for an answer.
//! When a wait runs out, it asks each side one cheap question with a short
//! limit of its own, and it reads from `/proc` what the app, the registry
//! and the bus were doing. The failure then names the call that waited and
//! the side that stopped. A fourth side can stop too: the driver's own
//! connection. A new connection tells it apart, and the first report that
//! this module wrote named it (see `AccessibilityBus` above).

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::AccessibilityBus;
use atspi::ObjectRefOwned;
use atspi::proxy::accessible::ObjectRefExt;

/// How long each side gets to answer its question after a wait ran out.
const QUESTION_LIMIT: Duration = Duration::from_secs(5);

/// How many of the calls that still wait the failure names.
const NAMED_CALLS: usize = 3;

/// A call that the driver sent and that has no answer yet.
struct WaitingCall {
    method: &'static str,
    path: String,
    destination: String,
    since: Instant,
}

/// The calls that wait for their answers, by the order in which they went
/// out. A call that is answered leaves the list. A call whose wait was given
/// up (the time limit dropped it) stays, so the failure can name it; the
/// next wait starts with an empty list.
static WAITING: Mutex<(u64, BTreeMap<u64, WaitingCall>)> = Mutex::new((0, BTreeMap::new()));

/// Send `call`, a call of `method` to `obj`, and keep it on the list of
/// waiting calls until its answer comes.
pub(super) async fn asked<T>(
    method: &'static str,
    obj: &ObjectRefOwned,
    call: impl Future<Output = T>,
) -> T {
    let ticket = WAITING.lock().ok().map(|mut waiting| {
        let ticket = waiting.0;
        waiting.0 += 1;
        waiting.1.insert(
            ticket,
            WaitingCall {
                method,
                path: obj.path_as_str().to_owned(),
                destination: obj.name_as_str().unwrap_or_default().to_owned(),
                since: Instant::now(),
            },
        );
        ticket
    });
    let answer = call.await;
    if let (Some(ticket), Ok(mut waiting)) = (ticket, WAITING.lock()) {
        waiting.1.remove(&ticket);
    }
    answer
}

/// Empty the list before a new wait begins.
pub(super) fn forget_waiting_calls() {
    if let Ok(mut waiting) = WAITING.lock() {
        waiting.1.clear();
    }
}

/// The calls that still wait, oldest first, in words. `app` is the bus name
/// of the app under test, so that its calls say so.
fn waiting_calls(app: &str) -> String {
    let Ok(waiting) = WAITING.lock() else {
        return "The list of waiting calls could not be read.".to_owned();
    };
    if waiting.1.is_empty() {
        return "No call of a tree walk was waiting: the wait was in a single call at the place named above.".to_owned();
    }
    let named: Vec<String> = waiting
        .1
        .values()
        .take(NAMED_CALLS)
        .map(|call| {
            let side = if call.destination == app {
                format!("the app ({})", call.destination)
            } else if call.destination == "org.a11y.atspi.Registry" {
                "the registry".to_owned()
            } else {
                call.destination.clone()
            };
            format!(
                "{} on {} at {side}, for {:.1} s",
                call.method,
                call.path,
                call.since.elapsed().as_secs_f64()
            )
        })
        .collect();
    format!(
        "The calls still waiting, oldest first ({} in all): {}.",
        waiting.1.len(),
        named.join("; ")
    )
}

/// One side's answer to its question, in words: "answered GetId in 2 ms".
async fn question<T, E: std::fmt::Display>(
    method: &str,
    call: impl Future<Output = std::result::Result<T, E>>,
) -> (bool, String) {
    let started = Instant::now();
    match tokio::time::timeout(QUESTION_LIMIT, call).await {
        Ok(Ok(_)) => (
            true,
            format!("answered {method} in {} ms", started.elapsed().as_millis()),
        ),
        Ok(Err(e)) => (true, format!("refused {method}: {e}")),
        Err(_) => (
            false,
            format!(
                "gave no answer to {method} within {} s",
                QUESTION_LIMIT.as_secs()
            ),
        ),
    }
}

/// Which sides answered their question.
struct Answers {
    bus: bool,
    registry: bool,
    app: bool,
    app_on_a_new_connection: Option<bool>,
    said: Vec<String>,
}

/// Ask the bus, the registry and the app one cheap question each, over the
/// driver's own connection, and ask the app once more over a new one. A side
/// that answers only over the new connection points at the driver's own
/// connection.
async fn ask_each_side(conn: &AccessibilityBus, app: &ObjectRefOwned) -> Answers {
    let (bus, bus_said) = question("GetId", async {
        let proxy = atspi::zbus::fdo::DBusProxy::new(conn.connection())
            .await
            .map_err(|e| e.to_string())?;
        proxy.get_id().await.map_err(|e| e.to_string())
    })
    .await;
    let (registry, registry_said) = question("GetChildren on the desktop", async {
        let root = conn
            .root_accessible_on_registry()
            .await
            .map_err(|e| e.to_string())?;
        root.get_children().await.map_err(|e| e.to_string())
    })
    .await;
    let (app_answered, app_said) = question("GetRole on its root", async {
        let p = app
            .as_accessible_proxy(conn.connection())
            .await
            .map_err(|e| e.to_string())?;
        p.get_role().await.map_err(|e| e.to_string())
    })
    .await;
    let mut said = vec![
        format!("the bus {bus_said}"),
        format!("the registry {registry_said}"),
        format!("the app {app_said}"),
    ];
    let fresh = tokio::time::timeout(QUESTION_LIMIT, AccessibilityBus::open()).await;
    let app_on_a_new_connection = match fresh {
        Ok(Ok(fresh)) => {
            let (answered, fresh_said) = question("GetRole on its root", async {
                let p = app
                    .as_accessible_proxy(fresh.connection())
                    .await
                    .map_err(|e| e.to_string())?;
                p.get_role().await.map_err(|e| e.to_string())
            })
            .await;
            said.push(format!("over a new connection, the app {fresh_said}"));
            Some(answered)
        }
        Ok(Err(e)) => {
            said.push(format!("a new connection to the bus failed: {e}"));
            None
        }
        Err(_) => {
            said.push(format!(
                "a new connection to the bus was not made within {} s",
                QUESTION_LIMIT.as_secs()
            ));
            None
        }
    };
    Answers {
        bus,
        registry,
        app: app_answered,
        app_on_a_new_connection,
        said,
    }
}

/// Which side stopped, from the answers, in one sentence. The answer over a
/// new connection counts first. When the app answers a new connection and
/// not the driver's own, the bus and the app work, and the driver's
/// connection is what stopped. On 2026-11-30 the bus, the registry and the
/// app gave no answer over the driver's connection, while the app answered
/// a new connection in 1 ms and the bus sat idle.
fn verdict(answers: &Answers) -> &'static str {
    match answers {
        Answers {
            app_on_a_new_connection: Some(true),
            bus,
            registry,
            app,
            ..
        } if !(*bus && *registry && *app) => {
            "So the driver's connection stopped reading its replies: the bus and the app answer a new connection."
        }
        Answers { bus: false, .. } => "So the bus itself stopped answering.",
        Answers { app: false, .. } => "So the app stopped answering.",
        Answers {
            registry: false, ..
        } => "So the registry stopped answering, while the app still answers.",
        _ => {
            "Every side answers now: the answer was lost or came after the limit, so the bus or the app was held for a time."
        }
    }
}

/// A process's or a thread's state and the processor time that it has used,
/// read from its `stat` file in `/proc`.
#[derive(Clone, Copy)]
struct Use {
    state: char,
    /// Processor time in clock ticks: user and system.
    ticks: u64,
}

/// The kernel counts processor time in ticks of 1/100 s on every platform
/// that loveletter runs on (`USER_HZ`, fixed by the kernel's interface).
const TICKS_PER_SECOND: f64 = 100.0;

fn use_of(stat: &str) -> Option<Use> {
    // The name in brackets may hold spaces, so the fields are counted from
    // its closing bracket: state is the third field, the processor times
    // the fourteenth and fifteenth.
    let after = stat.get(stat.rfind(')')? + 1..)?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    let state = fields.first()?.chars().next()?;
    let user: u64 = fields.get(11)?.parse().ok()?;
    let system: u64 = fields.get(12)?.parse().ok()?;
    Some(Use {
        state,
        ticks: user + system,
    })
}

fn read_use(path: &str) -> Option<Use> {
    use_of(&std::fs::read_to_string(path).ok()?)
}

fn state_word(state: char) -> &'static str {
    match state {
        'R' => "running",
        'S' => "waiting for an event",
        'D' => "waiting for the disk",
        'T' | 't' => "stopped",
        'Z' => "ended (a zombie)",
        _ => "in another state",
    }
}

/// The processes of the registry and of the accessibility bus in this
/// session, by their pid: their command lines name them.
fn registry_and_bus() -> Vec<(String, u32)> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(line) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let line = String::from_utf8_lossy(&line).replace('\0', " ");
        if line.contains("at-spi2-registryd") {
            found.push(("the registry".to_owned(), pid));
        } else if line.contains("dbus-daemon") && line.contains("at-spi2") {
            found.push(("the accessibility bus".to_owned(), pid));
        }
    }
    found
}

/// What the app's main thread, the whole app, the registry and the bus did
/// over one second, and the machine's load, in words.
fn what_the_processes_did(app_pid: u32) -> String {
    let sides = registry_and_bus();
    let main_path = format!("/proc/{app_pid}/task/{app_pid}/stat");
    let app_path = format!("/proc/{app_pid}/stat");
    let paths: Vec<String> = [main_path.clone(), app_path.clone()]
        .into_iter()
        .chain(sides.iter().map(|(_, pid)| format!("/proc/{pid}/stat")))
        .collect();
    let before: Vec<Option<Use>> = paths.iter().map(|p| read_use(p)).collect();
    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let seconds = started.elapsed().as_secs_f64();
    let after: Vec<Option<Use>> = paths.iter().map(|p| read_use(p)).collect();
    let used = |index: usize| -> Option<(Use, f64)> {
        let (b, a) = (before.get(index).copied()??, after.get(index).copied()??);
        Some((a, a.ticks.saturating_sub(b.ticks) as f64 / TICKS_PER_SECOND))
    };
    let mut said = Vec::new();
    match used(0) {
        Some((now, cpu)) => said.push(format!(
            "the app's main thread was {} and used {cpu:.2} s of processor",
            state_word(now.state)
        )),
        None => said.push("the app's main thread could not be read".to_owned()),
    }
    let threads = std::fs::read_dir(format!("/proc/{app_pid}/task"))
        .map(|d| d.count())
        .unwrap_or(0);
    if let Some((_, cpu)) = used(1) {
        said.push(format!(
            "the whole app used {cpu:.2} s on {threads} threads"
        ));
    }
    for (index, (name, pid)) in sides.iter().enumerate() {
        if let Some((now, cpu)) = used(index + 2) {
            said.push(format!(
                "{name} (pid {pid}) was {} and used {cpu:.2} s",
                state_word(now.state)
            ));
        }
    }
    let load = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|l| l.split_whitespace().next().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned());
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    format!(
        "In {seconds:.1} s after the questions: {}. The load average was {load} on {cores} cores.",
        said.join("; ")
    )
}

/// The failure of a wait that ran out after `limit`, for the call made at
/// `place`: which calls waited, what each side answered when asked, and what
/// the processes did.
pub(super) fn report(
    rt: &tokio::runtime::Runtime,
    conn: &AccessibilityBus,
    app: &ObjectRefOwned,
    app_pid: u32,
    limit: Duration,
    place: &std::panic::Location<'_>,
) -> String {
    let app_name = app.name_as_str().unwrap_or_default().to_owned();
    let waited = waiting_calls(&app_name);
    let answers = rt.block_on(ask_each_side(conn, app));
    let processes = what_the_processes_did(app_pid);
    format!(
        "the accessibility bus gave no answer within {} s to the driver's call at {}:{}.\n{waited}\nAsked afterwards, each with {} s to answer: {}.\n{}\n{processes}",
        limit.as_secs(),
        place.file(),
        place.line(),
        QUESTION_LIMIT.as_secs(),
        answers.said.join("; "),
        verdict(&answers),
    )
}

// Why not the CLI or the UI: these read a `stat` line of `/proc` that a
// scenario cannot make the kernel write, and choose a verdict from answers
// that a scenario cannot make the bus give; a scenario reaches this code
// only when a wait runs out, and then reads the report, not its parts.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_stat_line_gives_the_state_and_the_processor_time() {
        let line = "4242 (loveletter gtk) R 1 4242 4242 0 -1 4194304 900 0 0 0 150 25 0 0 20 0 9 0 1000 0 0";
        let read = use_of(line).expect("the line is whole");
        assert_eq!(read.state, 'R');
        assert_eq!(read.ticks, 175);
    }

    fn answers(bus: bool, registry: bool, app: bool, fresh: Option<bool>) -> Answers {
        Answers {
            bus,
            registry,
            app,
            app_on_a_new_connection: fresh,
            said: Vec::new(),
        }
    }

    #[test]
    fn silence_on_the_drivers_connection_alone_names_that_connection() {
        let said = verdict(&answers(false, false, false, Some(true)));
        assert!(said.contains("the driver's connection stopped"), "{said}");
    }

    #[test]
    fn silence_on_every_connection_names_the_side_that_stopped() {
        let bus = verdict(&answers(false, false, false, Some(false)));
        assert!(bus.contains("the bus itself stopped"), "{bus}");
        let app = verdict(&answers(true, true, false, Some(false)));
        assert!(app.contains("the app stopped"), "{app}");
        let registry = verdict(&answers(true, false, true, Some(true)));
        assert!(
            registry.contains("the driver's connection stopped"),
            "{registry}"
        );
        let registry = verdict(&answers(true, false, true, None));
        assert!(registry.contains("the registry stopped"), "{registry}");
    }

    #[test]
    fn a_cut_stat_line_gives_nothing() {
        assert!(use_of("4242 (loveletter) S 1 2").is_none());
    }
}
