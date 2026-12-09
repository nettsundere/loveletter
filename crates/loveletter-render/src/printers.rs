//! What each printer reports: whether it is idle, printing or stopped, and
//! the alerts that keep a job from printing, such as an empty paper tray.
//!
//! CUPS, which macOS and Linux both use, keeps this for every printer, and
//! `lpstat -l -p` prints it. The CLI (`print printers`, `print sample
//! --printer`) and both apps (after the print dialog sent the pages) read
//! it the same way, so a job that waits for paper never waits silently.

use std::process::Command;

use schemars::JsonSchema;
use serde::Serialize;

/// Whether the printer is idle, printing, or stopped (it takes jobs, but
/// prints none until it is started again).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrinterStatus {
    Idle,
    Printing,
    Stopped,
}

/// An alert that keeps a job from printing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PrinterAlert {
    /// The alert as CUPS names it, such as `media-empty-error`.
    pub alert: String,
    /// What it means, and what to do, in plain words.
    pub says: String,
}

/// One printer as CUPS reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PrinterState {
    /// The printer's queue name, as `lp -d` takes it.
    pub name: String,
    /// The printer's description: the name that print dialogs show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub status: PrinterStatus,
    /// The alerts that keep a job from printing. CUPS reports others (a
    /// report on the printer's protocol, a job that waits to complete);
    /// they are left out.
    pub alerts: Vec<PrinterAlert>,
}

impl PrinterState {
    /// Whether this is the printer that `name` names: its queue name or its
    /// description, in any case.
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.trim();
        self.name.eq_ignore_ascii_case(name)
            || self
                .description
                .as_deref()
                .is_some_and(|d| d.trim().eq_ignore_ascii_case(name))
    }

    /// What keeps a job on this printer from printing, each in plain words:
    /// empty when nothing does.
    pub fn troubles(&self) -> Vec<&str> {
        let mut said: Vec<&str> = self.alerts.iter().map(|a| a.says.as_str()).collect();
        if self.status == PrinterStatus::Stopped {
            said.insert(0, STOPPED);
        }
        said
    }

    /// The [`troubles`](Self::troubles) as one line, or `None` when nothing
    /// keeps a job from printing.
    pub fn trouble(&self) -> Option<String> {
        let said = self.troubles();
        (!said.is_empty()).then(|| said.join("; "))
    }
}

/// What a stopped printer means.
const STOPPED: &str = "the printer is stopped: start it again in the system's printer settings";

/// What an alert means, for the alerts that keep a job from printing.
fn plain_alert(alert: &str) -> Option<&'static str> {
    let bare = alert
        .trim_end_matches("-error")
        .trim_end_matches("-warning")
        .trim_end_matches("-report");
    Some(match bare {
        "media-empty" | "media-needed" => "out of paper: load paper",
        "media-jam" => "paper jam: clear the jammed paper",
        "toner-empty" | "marker-supply-empty" => "out of toner or ink: replace the cartridge",
        "door-open" | "cover-open" | "interlock-open" => "a door or cover is open: close it",
        "offline" => "the printer is offline: turn it on and check its connection",
        _ => return None,
    })
}

/// Read what `lpstat -l -p` prints: a line per printer (`printer Office is
/// idle.`, `… now printing Office-42.`, `… disabled since …`), each followed
/// by indented lines such as `Description:` and `Alerts:`.
pub fn parse_printer_states(text: &str) -> Vec<PrinterState> {
    let mut states: Vec<PrinterState> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("printer ") {
            let mut words = rest.split_whitespace();
            let Some(name) = words.next() else {
                continue;
            };
            let after = rest[name.len()..].trim_start();
            let status = if after.starts_with("disabled") {
                PrinterStatus::Stopped
            } else if after.starts_with("now printing") {
                PrinterStatus::Printing
            } else {
                PrinterStatus::Idle
            };
            states.push(PrinterState {
                name: name.to_owned(),
                description: None,
                status,
                alerts: Vec::new(),
            });
            continue;
        }
        let Some(state) = states.last_mut() else {
            continue;
        };
        let detail = line.trim_start();
        if let Some(description) = detail.strip_prefix("Description:") {
            let description = description.trim();
            if !description.is_empty() {
                state.description = Some(description.to_owned());
            }
        } else if let Some(alerts) = detail.strip_prefix("Alerts:") {
            for alert in alerts.split_whitespace() {
                if let Some(says) = plain_alert(alert)
                    && !state.alerts.iter().any(|a| a.says == says)
                {
                    state.alerts.push(PrinterAlert {
                        alert: alert.to_owned(),
                        says: says.to_owned(),
                    });
                }
            }
        }
    }
    states
}

/// Every printer's state, as `lpstat -l -p` reports it now. `None` when
/// CUPS cannot say (no `lpstat` on PATH, or the print service is down):
/// the state is extra news, and printing goes on without it.
pub fn printer_states() -> Option<Vec<PrinterState>> {
    let output = Command::new("lpstat")
        .args(["-l", "-p"])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| parse_printer_states(&String::from_utf8_lossy(&output.stdout)))
}

/// The state of the printer that `name` names (its queue name or its
/// description), as [`printer_states`] reads it.
pub fn printer_state(name: &str) -> Option<PrinterState> {
    printer_states()?.into_iter().find(|s| s.is_named(name))
}
