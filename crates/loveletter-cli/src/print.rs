//! `print printers`, `print phrases` and `print sample`: the font's sample
//! page, set by `loveletter_render::sample_pages`, written as PNG files and
//! sent to a printer.
//!
//! Printing goes through CUPS, which macOS and Linux both use. loveletter
//! runs its two commands from PATH: `lpstat` lists the printers and the
//! default one, and `lp` sends the pages. Windows has no CUPS, so there
//! loveletter writes the pages to files for another program to print. The pages are drawn at 300 dots
//! per inch, exactly the size of the paper, so `lp -o ppi=300` prints them
//! at their true size.

use std::path::{Path, PathBuf};
use std::process::Command;

use loveletter_font::sample_page::{
    DEFAULT_SIZES, PageChoice, choose_styles, sample_phrases, set_phrases_op,
};
use loveletter_font::{Error, ErrorCode, Result, Session};
use loveletter_format::UfoStore;
use loveletter_render::{PRINT_DPI, Paper, SampleRequest, SampleStyle, StyleSample, sample_pages};
use serde_json::{Value, json};

use crate::commands::{execute, file_part, to_value};

/// What the caller asked `print sample` for.
pub(crate) struct SampleAsk<'a> {
    /// Only these styles of the family (`--styles`); empty for every one.
    pub styles: &'a [String],
    /// Only these pages of each style (`--pages`).
    pub pages: Option<&'a str>,
    pub sizes: &'a [f64],
    pub paper: &'a str,
    pub vertical: bool,
    pub out: Option<&'a Path>,
    /// The printer to send the pages to. An empty name is the default
    /// printer.
    pub printer: Option<&'a str>,
    /// Only this style, as `--in-style` names it.
    pub only_this_style: bool,
    pub dry_run: bool,
}

/// The printers that CUPS knows, and which of them is the default.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Printers {
    names: Vec<String>,
    default: Option<String>,
}

/// Run one of the CUPS commands with English messages, so that its output
/// reads the same on every system.
fn cups(program: &str, args: &[&str]) -> Result<std::process::Output> {
    Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound && cfg!(windows) {
                Error::new(
                    ErrorCode::NotFound,
                    "loveletter prints through CUPS, and Windows has no CUPS",
                )
                .with_detail("program", program)
                .with_hint(
                    "Write the pages with `print sample --out <file.png>` and print them from another program, such as Photos.",
                )
            } else if e.kind() == std::io::ErrorKind::NotFound {
                Error::new(
                    ErrorCode::NotFound,
                    format!("printing needs CUPS, and `{program}` is not on PATH"),
                )
                .with_detail("program", program)
                .with_hint(
                    "Install the CUPS client (`sudo apt install cups-client` on Debian or Ubuntu; macOS has it), or write the pages with `print sample --out <file.png>` and print them from another program.",
                )
            } else {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot run `{program}`: {e}"),
                )
                .with_detail("program", program)
            }
        })
}

/// What a failed CUPS command said, as one line.
fn said(output: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let text = if text.trim().is_empty() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        text
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn list_printers() -> Result<Printers> {
    let listed = cups("lpstat", &["-e"])?;
    let names: Vec<String> = if listed.status.success() {
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        let why = said(&listed);
        if why.contains("No destinations") {
            Vec::new()
        } else if why.contains("not running") || why.contains("connect") {
            return Err(Error::new(
                ErrorCode::Io,
                "the print service (CUPS) is not running",
            )
            .with_detail("lpstat", why)
            .with_hint(
                "Start it (`sudo systemctl start cups` on Linux; on macOS it starts by itself when a printer is set up), or write the pages with `print sample --out <file.png>`.",
            ));
        } else {
            return Err(Error::new(
                ErrorCode::Io,
                format!("`lpstat` could not list the printers: {why}"),
            )
            .with_hint("Check that CUPS works with `lpstat -t`, or write the pages with `print sample --out <file.png>`."));
        }
    };
    let default = cups("lpstat", &["-d"])
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            let line = text.lines().find(|l| l.contains("default destination"))?;
            if line.trim_start().starts_with("no ") {
                return None;
            }
            let name = line.rsplit(':').next()?.trim().to_owned();
            (!name.is_empty()).then_some(name)
        });
    Ok(Printers { names, default })
}

/// Where to add a printer, on this system.
const ADD_PRINTER: &str = if cfg!(target_os = "macos") {
    "System Settings › Printers & Scanners"
} else {
    "Settings › Printers"
};

/// `print printers`: every printer that CUPS knows, the default one marked,
/// with its state and the alerts that keep a job from printing.
pub(crate) fn printers() -> Result<Value> {
    let found = list_printers()?;
    let states = loveletter_render::printer_states().unwrap_or_default();
    let mut troubles = Vec::new();
    let rows: Vec<Value> = found
        .names
        .iter()
        .map(|name| {
            let mut row = json!({ "name": name, "default": found.default.as_ref() == Some(name) });
            if let Some(state) = states.iter().find(|s| s.is_named(name)) {
                row["description"] = json!(state.description);
                row["status"] = json!(state.status);
                row["alerts"] = json!(state.alerts);
                if let Some(trouble) = state.trouble() {
                    troubles.push(format!("{name}: {trouble}."));
                }
            }
            row
        })
        .collect();
    let next = match (&found.default, found.names.first()) {
        (_, None) => format!(
            "No printer is set up. Add one in {ADD_PRINTER}, or write the pages with `print sample --out <file.png>`."
        ),
        (Some(name), _) => format!(
            "`print sample --printer` sends the sample page to {name}, the default printer; `--printer <name>` sends it to another."
        ),
        (None, Some(first)) => {
            format!("No printer is the default: name one, as in `print sample --printer {first}`.")
        }
    };
    let next = if troubles.is_empty() {
        next
    } else {
        format!("{} {next}", troubles.join(" "))
    };
    Ok(json!({
        "printers": rows,
        "default": found.default,
        "next": next,
    }))
}

/// The printer that `--printer` names, checked against the ones that CUPS
/// knows. An empty name is the default printer.
fn resolve_printer(asked: &str) -> Result<String> {
    let found = list_printers()?;
    if found.names.is_empty() {
        return Err(Error::new(ErrorCode::NotFound, "no printer is set up")
            .with_hint(format!(
                "Add one in {ADD_PRINTER}, then run `print printers`. The pages are written already: open them to print from another program."
            )));
    }
    let asked = asked.trim();
    if asked.is_empty() {
        return found.default.ok_or_else(|| {
            Error::new(ErrorCode::NotFound, "no printer is the default")
                .with_detail("printers", found.names.join(", "))
                .with_hint(format!(
                    "Name one, as in `print sample --printer {}`.",
                    found.names[0]
                ))
        });
    }
    match found.names.iter().find(|n| n.eq_ignore_ascii_case(asked)) {
        Some(name) => Ok(name.clone()),
        None => Err(Error::new(
            ErrorCode::NotFound,
            format!("there is no printer named `{asked}`"),
        )
        .with_detail("printers", found.names.join(", "))
        .with_hint("`print printers` lists the printers that CUPS knows.")),
    }
}

/// `1 page`, `3 pages`.
fn page_count(n: usize) -> String {
    match n {
        1 => "1 page".to_owned(),
        n => format!("{n} pages"),
    }
}

/// The media name that CUPS gives the paper.
fn media(paper: &Paper) -> String {
    match paper.name.as_str() {
        "a4" => "A4".to_owned(),
        "letter" => "Letter".to_owned(),
        _ => format!(
            "Custom.{:.0}x{:.0}mm",
            paper.width_mm.round(),
            paper.height_mm.round()
        ),
    }
}

/// `print phrases`: the font's own phrases, and the phrases that the page
/// sets in lines and in columns. With `set`, the font keeps those phrases
/// (an empty list returns it to the built-in ones), as one undo step.
pub(crate) fn phrases(
    session: &mut Session<UfoStore>,
    set: Option<&[String]>,
    dry_run: bool,
) -> Result<Value> {
    let reply = match set {
        Some(phrases) => match set_phrases_op(session.font(), phrases)? {
            Some(op) => Some(execute(session, op, dry_run)?),
            None => Some(json!("unchanged")),
        },
        None => None,
    };
    let font = session.font();
    let lines = sample_phrases(font, false);
    let columns = sample_phrases(font, true);
    let next = if font.sample_phrases.is_empty() {
        "The page sets the built-in phrase of each script that the font draws. `print phrases --set <phrase>...` gives the font phrases of its own; `print sample` writes the page."
    } else {
        "The page sets these phrases. `print phrases --clear` returns it to the built-in ones; `print sample` writes the page."
    };
    let mut v = json!({
        "own": font.sample_phrases,
        "lines": to_value(&lines)?,
        "columns": to_value(&columns)?,
        "next": next,
    });
    if let Some(reply) = reply {
        v["reply"] = reply;
    }
    Ok(v)
}

/// The files that the pages go to: the file that `--out` names (numbered
/// when there are several pages), the folder that it names, or the font's
/// `.loveletter/sample/` folder.
fn page_files(
    root: &Path,
    out: Option<&Path>,
    family: &str,
    pages: &[(String, usize)],
) -> Result<(PathBuf, Vec<PathBuf>)> {
    let named = |dir: &Path| -> Vec<PathBuf> {
        pages
            .iter()
            .map(|(style, n)| {
                dir.join(format!(
                    "{}-{}-sample-{n}.png",
                    file_part(family),
                    file_part(style)
                ))
            })
            .collect()
    };
    let make = |dir: &Path| {
        std::fs::create_dir_all(dir).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot make the folder {}: {e}", dir.display()),
            )
            .with_hint("Pass --out with a folder that you can write to.")
        })
    };
    match out {
        Some(file)
            if file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png")) =>
        {
            let dir = file
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_path_buf();
            make(&dir)?;
            if pages.len() == 1 {
                return Ok((dir, vec![file.to_path_buf()]));
            }
            let stem = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let files = (1..=pages.len())
                .map(|n| dir.join(format!("{stem}-{n}.png")))
                .collect();
            Ok((dir, files))
        }
        Some(dir) => {
            make(dir)?;
            Ok((dir.to_path_buf(), named(dir)))
        }
        None => {
            let dir = root
                .join(loveletter_font::session::HISTORY_DIR)
                .join("sample");
            make(&dir)?;
            // The folder is the font's own, and holds the last sample only.
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().is_some_and(|e| e == "png") {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
            Ok((dir.clone(), named(&dir)))
        }
    }
}

/// Refuse a page that is past the last page of a chosen style, and say how
/// many pages each style takes.
fn check_pages(choice: &PageChoice, spec: &str, styles: &[StyleSample]) -> Result<()> {
    let wanted = choice.last();
    let Some(short) = styles.iter().find(|s| s.pages < wanted) else {
        return Ok(());
    };
    let counts: Vec<String> = styles
        .iter()
        .map(|s| format!("{} {}", s.style, s.pages))
        .collect();
    let has = page_count(short.pages);
    let range = if short.pages == 1 {
        "`--pages 1`".to_owned()
    } else {
        format!("`--pages 1-{}`", short.pages)
    };
    Err(Error::new(
        ErrorCode::Validation,
        format!(
            "{} has {has}, so there is no page {wanted} to set",
            short.style
        ),
    )
    .with_detail("pages", spec)
    .with_detail("pages_of_styles", counts.join(", "))
    .with_hint(format!(
        "Count the pages from 1 within each style: {range} sets every page of {}. With other sizes or paper, the number of pages changes.",
        short.style
    )))
}

/// `print sample`: every style of the family (or the ones that `--styles`
/// or `--in-style` names) set on pages, all of them or those that
/// `--pages` names. The pages are written as PNG files, and sent to a
/// printer when `--printer` is given.
pub(crate) fn sample(session: &Session<UfoStore>, ask: &SampleAsk<'_>) -> Result<Value> {
    let paper = Paper::named(ask.paper)?;
    let sizes: Vec<f64> = if ask.sizes.is_empty() {
        DEFAULT_SIZES.to_vec()
    } else {
        ask.sizes.to_vec()
    };
    let choice = ask.pages.map(PageChoice::parse).transpose()?;
    // The styles and the printer are checked before anything is drawn, so
    // a wrong name costs nothing.
    let chosen = if ask.styles.is_empty() {
        None
    } else {
        let names = loveletter_format::family_style_names(session.store(), session.font())?;
        Some(choose_styles(&names, ask.styles)?)
    };
    let printer = ask.printer.map(resolve_printer).transpose()?;
    let family = match &chosen {
        Some(chosen) => {
            loveletter_format::proof_family_of(session.store(), session.font(), chosen)?
        }
        None => {
            loveletter_format::proof_family(session.store(), session.font(), ask.only_this_style)?
        }
    };
    let styles: Vec<SampleStyle<'_>> = family
        .styles
        .iter()
        .map(|(name, font)| SampleStyle { name, font })
        .collect();
    let family_name = session.font().info.family.clone();
    let mut set = sample_pages(&SampleRequest {
        family: &family_name,
        styles: &styles,
        sizes: &sizes,
        paper: &paper,
        vertical: ask.vertical,
    })?;
    if let (Some(choice), Some(spec)) = (&choice, ask.pages) {
        check_pages(choice, spec, &set.styles)?;
        // Only the chosen pages are drawn.
        set.pages.retain(|page| choice.keeps(page.number));
    }
    let pngs = set.pngs()?;
    let numbered: Vec<(String, usize)> = set
        .pages
        .iter()
        .map(|p| (p.style.clone(), p.number))
        .collect();
    let (folder, files) = page_files(&family.root, ask.out, &family_name, &numbered)?;
    let (width, height) = paper.pixels();
    let mut pages = Vec::new();
    for ((page, png), file) in set.pages.iter().zip(&pngs).zip(&files) {
        std::fs::write(file, png).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot write {}: {e}", file.display()),
            )
            .with_hint("Pass --out with a file or folder that you can write to.")
        })?;
        use sha2::Digest;
        pages.push(json!({
            "path": file.display().to_string(),
            "style": page.style,
            "page": page.number,
            "of": page.of,
            "width": width,
            "height": height,
            "sha256": hex::encode(sha2::Sha256::digest(png)),
        }));
    }
    let notes: Vec<&str> = set
        .styles
        .iter()
        .filter_map(|s| s.phrases.note.as_deref())
        .collect();
    let mut v = json!({
        "folder": folder.display().to_string(),
        "pages": pages,
        "paper": to_value(&paper)?,
        "dpi": PRINT_DPI,
        "sizes": sizes,
        "vertical": ask.vertical,
        "styles": to_value(&set.styles)?,
    });
    if let Some(note) = notes.first() {
        v["note"] = json!(note);
    }
    let missing: usize = set
        .styles
        .iter()
        .flat_map(|s| &s.phrases.phrases)
        .map(|p| p.missing.len())
        .sum();
    let lacking = if missing > 0 {
        " Characters that the font does not draw yet show as empty boxes; each phrase's `missing` lists them."
    } else {
        ""
    };
    let next = match &printer {
        Some(name) => {
            let title = format!("{family_name} sample page");
            let media = format!("media={}", media(&paper));
            let ppi = format!("ppi={PRINT_DPI}");
            let mut args: Vec<String> = vec![
                "-d".into(),
                name.clone(),
                "-t".into(),
                title,
                "-o".into(),
                media,
                "-o".into(),
                ppi,
            ];
            args.extend(files.iter().map(|f| f.display().to_string()));
            let command: Vec<&str> = std::iter::once("lp")
                .chain(args.iter().map(String::as_str))
                .collect();
            let mut printed = json!({ "name": name, "command": command });
            if ask.dry_run {
                printed["sent"] = json!(false);
                let state = loveletter_render::printer_state(name);
                let trouble = state
                    .as_ref()
                    .and_then(|s| s.trouble())
                    .map(|t| format!(" {name} reports: {t}."))
                    .unwrap_or_default();
                if let Some(state) = &state {
                    printed["status"] = json!(state.status);
                    printed["alerts"] = json!(state.alerts);
                }
                v["printer"] = printed;
                format!(
                    "Nothing was sent (--dry-run). Without it, {} {} to {name}.{trouble}{lacking}",
                    page_count(files.len()),
                    if files.len() == 1 { "goes" } else { "go" }
                )
            } else {
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let output = cups("lp", &refs)?;
                if !output.status.success() {
                    return Err(Error::new(
                        ErrorCode::Io,
                        format!("{name} did not take the pages: {}", said(&output)),
                    )
                    .with_detail("printer", name.as_str())
                    .with_detail("folder", folder.display().to_string())
                    .with_hint("Check the printer with `print printers` and `lpstat -t`. The pages are written: open them to print from another program."));
                }
                let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                let job = stdout
                    .split("request id is ")
                    .nth(1)
                    .and_then(|rest| rest.split_whitespace().next())
                    .map(str::to_owned);
                printed["sent"] = json!(true);
                printed["job"] = json!(job);
                // A printer that is out of paper takes the job and waits:
                // say so, rather than let the job wait silently.
                let state = loveletter_render::printer_state(name);
                let trouble = state.as_ref().and_then(|s| s.trouble());
                if let Some(state) = &state {
                    printed["status"] = json!(state.status);
                    printed["alerts"] = json!(state.alerts);
                }
                v["printer"] = printed;
                let sent = format!(
                    "Sent {} to {name}{}.",
                    page_count(files.len()),
                    job.map(|j| format!(" as job {j}")).unwrap_or_default()
                );
                match trouble {
                    Some(trouble) => format!(
                        "{sent} The job waits, because {name} reports: {trouble}. It prints once that is fixed; `lpstat -o` lists the jobs that wait to print.{lacking}"
                    ),
                    None => {
                        format!("{sent} `lpstat -o` lists the jobs that wait to print.{lacking}")
                    }
                }
            }
        }
        None => format!(
            "Open the pages in {} to look at them. `print sample --printer` sends them to the default printer; `print printers` lists the printers.{lacking}",
            folder.display()
        ),
    };
    // A long sample may be more paper than the person wants: say how to
    // print less.
    let next = match (&choice, files.len(), set.styles.len()) {
        (None, 2.., 2..) => {
            format!("{next} `--styles <name> --pages 1` sets only the first page of one style.")
        }
        (None, 2.., _) => format!("{next} `--pages 1` sets only the first page."),
        _ => next,
    };
    v["next"] = json!(next);
    Ok(v)
}
