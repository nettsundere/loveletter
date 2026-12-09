//! The coverage report as one page, `index.html`, written from the line data
//! of the slices without genhtml or llvm-cov HTML. The page holds the totals
//! and each layer's share, a table per crate, and the files in three orders.
//! It also holds every layer's last test run and each source file with its
//! lines marked as run (and by which platform and layer), not run, or not
//! code. Its style sits inside it. A short script opens the section that a
//! link names; without the script, a click on the section's title opens it.
//!
//! The page stays small because it marks blocks, not lines. A block is a run
//! of lines that the same platforms and layers ran, or that no test ran. Each
//! block is one element with a short class. The style names, once for the
//! whole page, the platforms and layers behind each class.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};

use crate::lcov::{FileHits, Tracefile};

/// What one layer measured on one platform, with all its slices merged.
#[derive(Debug, Clone)]
pub struct Group {
    pub platform: String,
    pub layer: String,
    pub hits: Tracefile,
}

/// Everything the pages show.
pub struct Pages<'a> {
    /// Where the sources are read from.
    pub root: &'a Path,
    /// Platform by platform, each in pyramid order.
    pub groups: &'a [Group],
    /// For a file that is newer than some slices, what to tell the reader.
    pub stale: &'a BTreeMap<String, Vec<String>>,
    /// The top of the page: totals, layers, slices.
    pub head: &'a str,
    /// Every layer's last test run, under the page's heading "Tests" (see
    /// `timings`). Empty when no test command has kept its times.
    pub tests: &'a str,
}

/// The report's page, in the folder that the report is written to.
pub const PAGE: &str = "index.html";

pub fn platform_name(tag: &str) -> &str {
    match tag {
        "macos" => "macOS",
        "linux" => "Linux",
        "windows" => "Windows",
        other => other,
    }
}

pub fn layer_name(tag: &str) -> &str {
    match tag {
        "ui" => "UI",
        "cli" => "CLI",
        "crate" => "crate tests",
        other => other,
    }
}

/// One file's numbers for the index.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    path: String,
    lines: u64,
    run: u64,
    functions: u64,
    functions_run: u64,
    /// For each platform, the lines run out of the lines measured there;
    /// `None` when the platform does not build the file.
    platforms: Vec<Option<(u64, u64)>>,
    /// For each layer, the lines that it runs on any platform.
    layers: Vec<u64>,
    stale: bool,
}

impl Row {
    fn not_run(&self) -> u64 {
        self.lines - self.run
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Order {
    NotRun,
    Path,
    Share,
}

impl Order {
    /// The anchor of the order's table on the page.
    fn id(self) -> &'static str {
        match self {
            Order::NotRun => "most-not-run",
            Order::Share => "smallest-share",
            Order::Path => "by-path",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Order::NotRun => "Most lines not run first",
            Order::Share => "Smallest share run first",
            Order::Path => "In path order",
        }
    }
}

/// How a line of source is marked on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    NotCode,
    NotRun,
    /// Run, by the groups whose bits are set (bit `i` is `groups[i]`).
    Run(u64),
}

/// The bit of the group at `index` in a `Mark::Run`.
fn bit(index: usize) -> u64 {
    u32::try_from(index)
        .ok()
        .and_then(|i| 1u64.checked_shl(i))
        .unwrap_or(0)
}

struct Model<'a> {
    pages: &'a Pages<'a>,
    platforms: Vec<String>,
    layers: Vec<String>,
    merged: Tracefile,
}

impl<'a> Model<'a> {
    fn new(pages: &'a Pages<'a>) -> Self {
        let mut platforms: Vec<String> = Vec::new();
        let mut layers: Vec<String> = Vec::new();
        let mut merged = Tracefile::default();
        for g in pages.groups {
            if !platforms.contains(&g.platform) {
                platforms.push(g.platform.clone());
            }
            if !layers.contains(&g.layer) {
                layers.push(g.layer.clone());
            }
            merged.merge(&g.hits);
        }
        let order = |tag: &String| {
            crate::coverage::LAYERS
                .iter()
                .position(|l| l.tag == tag)
                .unwrap_or(usize::MAX)
        };
        layers.sort_by_key(order);
        Model {
            pages,
            platforms,
            layers,
            merged,
        }
    }

    fn several_platforms(&self) -> bool {
        self.platforms.len() > 1
    }

    fn label(&self, g: &Group) -> String {
        if self.several_platforms() {
            format!("{} {}", platform_name(&g.platform), layer_name(&g.layer))
        } else {
            layer_name(&g.layer).to_owned()
        }
    }

    /// The groups whose bits are set in `groups`, as words. With one
    /// platform the label names the layers: `UI, CLI`. With several, it
    /// names each layer once with the platforms that ran it, and joins the
    /// layers that ran on the same platforms: `UI, CLI on both; crate tests
    /// on macOS`. Layers on every platform come first.
    fn groups_label(&self, groups: u64) -> String {
        let ran: Vec<&Group> = self
            .pages
            .groups
            .iter()
            .enumerate()
            .filter(|(i, _)| groups & bit(*i) != 0)
            .map(|(_, g)| g)
            .collect();
        if !self.several_platforms() {
            let layers: Vec<&str> = ran.iter().map(|g| layer_name(&g.layer)).collect();
            return layers.join(", ");
        }
        // Each phrase: the platforms, and the layers that ran on just those.
        let mut phrases: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
        for layer in &self.layers {
            let platforms: Vec<&str> = self
                .platforms
                .iter()
                .filter(|p| ran.iter().any(|g| &g.layer == layer && &g.platform == *p))
                .map(String::as_str)
                .collect();
            if platforms.is_empty() {
                continue;
            }
            match phrases.iter_mut().find(|(p, _)| *p == platforms) {
                Some((_, layers)) => layers.push(layer_name(layer)),
                None => phrases.push((platforms, vec![layer_name(layer)])),
            }
        }
        phrases.sort_by_key(|(platforms, _)| std::cmp::Reverse(platforms.len()));
        let words: Vec<String> = phrases
            .iter()
            .map(|(platforms, layers)| {
                let on = match platforms.len() {
                    2 if self.platforms.len() == 2 => "both".to_owned(),
                    n if n == self.platforms.len() => "every platform".to_owned(),
                    _ => {
                        let names: Vec<&str> = platforms.iter().map(|p| platform_name(p)).collect();
                        names.join(" and ")
                    }
                };
                format!("{} on {on}", layers.join(", "))
            })
            .collect();
        words.join("; ")
    }

    fn row(&self, path: &str, file: &FileHits) -> Row {
        let run_lines = |hits: &FileHits| hits.lines.values().filter(|h| **h > 0).count() as u64;
        let platforms = self
            .platforms
            .iter()
            .map(|p| {
                let mut united = FileHits::default();
                let mut seen = false;
                for g in self.pages.groups.iter().filter(|g| &g.platform == p) {
                    if let Some(h) = g.hits.files.get(path) {
                        seen = true;
                        merge_file(&mut united, h);
                    }
                }
                seen.then(|| (run_lines(&united), united.lines.len() as u64))
            })
            .collect();
        let layers = self
            .layers
            .iter()
            .map(|l| {
                let mut united = FileHits::default();
                for g in self.pages.groups.iter().filter(|g| &g.layer == l) {
                    if let Some(h) = g.hits.files.get(path) {
                        merge_file(&mut united, h);
                    }
                }
                run_lines(&united)
            })
            .collect();
        Row {
            path: path.to_owned(),
            lines: file.lines.len() as u64,
            run: run_lines(file),
            functions: file.functions.len() as u64,
            functions_run: file.functions.values().filter(|(_, h)| *h > 0).count() as u64,
            platforms,
            layers,
            stale: self.pages.stale.contains_key(path),
        }
    }

    fn rows(&self) -> Vec<Row> {
        self.merged
            .files
            .iter()
            .map(|(path, file)| self.row(path, file))
            .collect()
    }
}

fn merge_file(into: &mut FileHits, from: &FileHits) {
    for (n, h) in &from.lines {
        *into.lines.entry(*n).or_default() += h;
    }
    for (name, (start, h)) in &from.functions {
        let e = into.functions.entry(name.clone()).or_default();
        e.0 = *start;
        e.1 += h;
    }
}

/// Write the report's page into `dir` as `index.html`.
pub fn write(dir: &Path, pages: &Pages) -> Result<()> {
    let model = Model::new(pages);
    let rows = model.rows();
    std::fs::create_dir_all(dir)?;
    let mut body = String::from(
        "<nav><a href=\"#files\">Files</a> · <a href=\"#tests\">Tests</a> · \
         <a href=\"#lines\">Lines of each file</a> · <a href=\"report.md\">As a table</a></nav>\n",
    );
    body.push_str(pages.head);
    body.push_str(&crate_table(&rows));
    body.push_str(&files_tables(&model, &rows));
    body.push_str("<h2 id=tests>Tests</h2>\n");
    if pages.tests.is_empty() {
        body.push_str(
            "<p>No test command has kept its times yet. <code>cargo xtask test</code> keeps them.</p>\n",
        );
    } else {
        body.push_str(pages.tests);
    }
    let mut labels = BTreeMap::new();
    body.push_str(
        "<h2 id=lines>Lines of each file</h2>\n<p class=legend>A file's title opens its source. \
         <span class=\"key run\">A green block</span> ran in a test. The label beside its first \
         line names the test layers that ran it, and on which platforms. “Both” means Linux and \
         macOS. A block with the same label as the block above it shows the label only under the \
         pointer. <span class=\"key miss\">A red block</span> ran in no test. Lines without \
         colour are not code.</p>\n",
    );
    for (row, (path, file)) in rows.iter().zip(&model.merged.files) {
        file_section(&mut body, &model, row, path, file, &mut labels);
    }
    let path = dir.join(PAGE);
    std::fs::write(&path, document("Loveletter coverage", &labels, &body))
        .with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

/// The report as Markdown for the repository: every file with its lines run,
/// the layers that ran it on which platform, and whether a slice is stale.
/// `head` is the totals paragraph that `summary_markdown` writes. Rows are
/// sorted by path, so that a diff of two runs goes file by file.
pub fn markdown(pages: &Pages, head: &str) -> String {
    let model = Model::new(pages);
    let mut rows = model.rows();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    let mut md = String::new();
    md.push_str(head.trim_end());
    md.push_str(
        "\n\nRefreshed by every coverage run (`cargo xtask coverage`, `--all` for both \
         platforms) and committed with the change: what is tested and what is not, per \
         file, in git. `index.html` in this folder marks every line of each file.\n\n",
    );
    let platform_tags: Vec<&str> = model.platforms.iter().map(String::as_str).collect();
    let several = model.several_platforms();
    md.push_str("| File | Lines run | Of | Share |");
    for p in &platform_tags {
        if several {
            md.push_str(&format!(" {} |", platform_name(p)));
        }
    }
    for l in &model.layers {
        md.push_str(&format!(" {} |", layer_name(l)));
    }
    md.push_str(" Stale |\n|---|--:|--:|--:|");
    if several {
        for _ in &platform_tags {
            md.push_str("--:|");
        }
    }
    for _ in &model.layers {
        md.push_str("--:|");
    }
    md.push_str("---|\n");
    for row in &rows {
        md.push_str(&format!(
            "| `{}` | {} | {} | {} |",
            row.path,
            row.run,
            row.lines,
            percent(row.run, row.lines)
        ));
        if several {
            for p in &row.platforms {
                match p {
                    Some((run, of)) => md.push_str(&format!(" {} |", percent(*run, *of))),
                    None => md.push_str(" – |"),
                }
            }
        }
        for l in &row.layers {
            md.push_str(&format!(" {l} |"));
        }
        md.push_str(if row.stale { " stale |\n" } else { " |\n" });
    }
    md
}

/// The whole page: its style (with a label for each set of groups that
/// `labels` names by its bits), its body and its script.
fn document(title: &str, labels: &BTreeMap<u64, String>, body: &str) -> String {
    let mut style = String::from(STYLE);
    for (groups, label) in labels {
        let _ = writeln!(
            style,
            ".r{groups}::before {{ content: \"{}\"; }}",
            label.replace('\\', "\\\\").replace('"', "\\\"")
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>\n{style}</style>\n</head>\n<body>\n{body}<script>\n{SCRIPT}</script>\n</body>\n</html>\n",
        escape(title)
    )
}

fn percent(run: u64, of: u64) -> String {
    if of == 0 {
        "–".to_owned()
    } else {
        format!("{:.1}%", run as f64 * 100.0 / of as f64)
    }
}

/// A share (lines run out of lines measured) as text with a bar under it,
/// for a cell of a table. The bar is decoration; a screen reader reads the
/// number.
fn share(run: u64, of: u64) -> String {
    if of == 0 {
        return "–".to_owned();
    }
    let width = (run as f64 * 100.0 / of as f64).round();
    format!(
        "{} <span class=of>{run} of {of}</span><span class=bar aria-hidden=true><span style=\"width:{width}%\"></span></span>",
        percent(run, of)
    )
}

/// Files grouped by the crate (or top folder) that they belong to.
fn crate_table(rows: &[Row]) -> String {
    let mut groups: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
    for r in rows {
        let parts: Vec<&str> = r.path.split('/').collect();
        let key = match parts.as_slice() {
            [top @ ("crates" | "tests"), name, _, ..] => format!("{top}/{name}"),
            [top, _, ..] => (*top).to_owned(),
            _ => ".".to_owned(),
        };
        let e = groups.entry(key).or_default();
        e.0 += r.run;
        e.1 += r.lines;
        e.2 += r.not_run();
    }
    let mut out = String::from(
        "<h2>By crate</h2>\n<div class=scroll><table class=numbers>\n<thead><tr><th scope=col>Crate</th><th scope=col>Lines run</th><th scope=col>Not run</th></tr></thead>\n<tbody>\n",
    );
    for (name, (run, lines, not_run)) in groups {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{not_run}</td></tr>",
            escape(&name),
            share(run, lines)
        );
    }
    out.push_str("</tbody></table></div>\n");
    out
}

/// Every file in three orders, each order in a section of its own. The
/// first order is open; a link above them opens the others.
fn files_tables(model: &Model, rows: &[Row]) -> String {
    let mut out = String::from(
        "<h2 id=files>Files</h2>\n<p class=orders>Order: \
         <a href=\"#most-not-run\">most lines not run</a> · \
         <a href=\"#smallest-share\">smallest share run</a> · \
         <a href=\"#by-path\">path</a>. A file's name links to its lines.</p>\n",
    );
    for order in [Order::NotRun, Order::Share, Order::Path] {
        let _ = writeln!(
            out,
            "<details id={}{}><summary><h3>{}</h3></summary>",
            order.id(),
            if order == Order::NotRun { " open" } else { "" },
            order.title()
        );
        out.push_str(&files_table(model, rows, order));
        out.push_str("</details>\n");
    }
    out
}

fn files_table(model: &Model, rows: &[Row], order: Order) -> String {
    let mut rows = rows.to_vec();
    match order {
        Order::NotRun => {
            rows.sort_by(|a, b| b.not_run().cmp(&a.not_run()).then(a.path.cmp(&b.path)))
        }
        Order::Path => rows.sort_by(|a, b| a.path.cmp(&b.path)),
        Order::Share => rows.sort_by(|a, b| {
            let share = |r: &Row| {
                if r.lines == 0 {
                    1.0
                } else {
                    r.run as f64 / r.lines as f64
                }
            };
            share(a)
                .total_cmp(&share(b))
                .then(b.not_run().cmp(&a.not_run()))
                .then(a.path.cmp(&b.path))
        }),
    }
    // Every column after the first is a number. The style of the table
    // aligns them, so the cells carry no class.
    let mut out = String::from(
        "<div class=scroll><table class=numbers>\n<thead><tr><th scope=col>File</th><th scope=col>Lines run</th><th scope=col>Not run</th><th scope=col>Functions run</th>",
    );
    if model.several_platforms() {
        for p in &model.platforms {
            let _ = write!(out, "<th scope=col>{}</th>", platform_name(p));
        }
    }
    for l in &model.layers {
        let _ = write!(out, "<th scope=col>{}</th>", layer_name(l));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for r in &rows {
        let path = escape(&r.path);
        let _ = write!(
            out,
            "<tr><td class=path><a href=\"#{path}\">{path}</a>{}</td><td>{}</td><td>{}</td><td>{} <span class=of>{} of {}</span></td>",
            if r.stale { STALE_MARK } else { "" },
            share(r.run, r.lines),
            r.not_run(),
            percent(r.functions_run, r.functions),
            r.functions_run,
            r.functions
        );
        if model.several_platforms() {
            for p in &r.platforms {
                match p {
                    Some((run, of)) => {
                        let _ = write!(out, "<td>{}</td>", percent(*run, *of));
                    }
                    None => out.push_str("<td title=\"not built on this platform\">–</td>"),
                }
            }
        }
        for run in &r.layers {
            let _ = write!(out, "<td>{}</td>", percent(*run, r.lines));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table></div>\n");
    out
}

const STALE_MARK: &str = " <span class=stale title=\"Some slices were taken before this file last changed\">stale</span>";

/// One file's section of the page: its title with its share run, its
/// numbers, which groups ran how much of it, the notes on stale slices, links
/// to the blocks not run, and its source with each block marked. `labels`
/// gathers the words for each set of groups that a block names.
fn file_section(
    out: &mut String,
    model: &Model,
    row: &Row,
    path: &str,
    file: &FileHits,
    labels: &mut BTreeMap<u64, String>,
) {
    let id = escape(path);
    let _ = writeln!(
        out,
        "<details id=\"{id}\"><summary><h3>{id}</h3>{} <span class=of>{} run, {} not run</span></summary>",
        if row.stale { STALE_MARK } else { "" },
        percent(row.run, row.lines),
        row.not_run()
    );
    let _ = writeln!(
        out,
        "<p class=total>Lines run: <strong>{}</strong> ({} of {}), {} not run. Functions run: {} of {}.</p>",
        percent(row.run, row.lines),
        row.run,
        row.lines,
        row.not_run(),
        row.functions_run,
        row.functions
    );
    // Which groups ran how much of this file.
    out.push_str("<div class=\"scroll who\"><table class=numbers>\n<thead><tr><th scope=col>Run by</th><th scope=col>Lines run</th></tr></thead>\n<tbody>\n");
    for g in model.pages.groups {
        let cell = match g.hits.files.get(path) {
            Some(h) => {
                let run = h.lines.values().filter(|x| **x > 0).count() as u64;
                let of = h.lines.len() as u64;
                format!("{} <span class=of>{run} of {of}</span>", percent(run, of))
            }
            None => "not built there".to_owned(),
        };
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{cell}</td></tr>",
            escape(&model.label(g))
        );
    }
    out.push_str("</tbody></table></div>\n");
    if let Some(notes) = model.pages.stale.get(path) {
        out.push_str("<div class=warn role=note><p><strong>Some of this file's coverage predates its current source</strong>, so a mark may sit a few lines off:</p><ul>\n");
        for n in notes {
            let _ = writeln!(out, "<li>{}</li>", escape(n));
        }
        out.push_str("</ul></div>\n");
    }
    match std::fs::read_to_string(model.pages.root.join(path)) {
        Ok(source) => {
            let marked = mark_lines(model, path, file, &source, labels);
            if !marked.not_run.is_empty() {
                let links: Vec<String> = marked
                    .not_run
                    .iter()
                    .map(|(first, last)| {
                        let span = if first == last {
                            first.to_string()
                        } else {
                            format!("{first}–{last}")
                        };
                        format!("<a href=\"#{id}:{first}\">{span}</a>")
                    })
                    .collect();
                let _ = writeln!(out, "<p class=jump>Not run: {}</p>", links.join(", "));
            }
            // The labels sit to the left of the code, in a margin as wide as
            // the longest label of this file (`--by`, in characters).
            let _ = write!(
                out,
                "<div class=src style=\"--by:{}\"><pre class=n aria-hidden=true>{}</pre><pre class=c>\n{}</pre></div>\n",
                marked.widest, marked.numbers, marked.code
            );
        }
        Err(_) => {
            out.push_str(
                "<p>This file's source is not in this tree, so only its numbers are shown.</p>\n",
            );
        }
    }
    out.push_str("</details>\n");
}

/// A file's source as marked blocks, with what goes beside it.
struct Marked {
    /// The source, escaped, with an element around each block of code.
    code: String,
    /// The line numbers, one to a line.
    numbers: String,
    /// The first and last line of each block that ran in no test.
    not_run: Vec<(u32, u32)>,
    /// The length of the longest label, in characters.
    widest: usize,
}

/// Mark the lines of `source` in blocks. A block is a run of lines with the
/// same mark: run by the same groups, or run by none. Each block is one
/// `span`, whose class names its groups (`r3` for the groups of bits 1 and
/// 2) or `m` when no test ran it. A block not run carries the anchor
/// `<path>:<first line>`. A block whose mark equals the mark of the block
/// above it, across lines that are not code, also has the class `s`, and the
/// style hides its label until the pointer rests on it. Lines that are not
/// code sit outside any block.
fn mark_lines(
    model: &Model,
    path: &str,
    file: &FileHits,
    source: &str,
    labels: &mut BTreeMap<u64, String>,
) -> Marked {
    let mut by: BTreeMap<u32, u64> = BTreeMap::new();
    for (i, g) in model.pages.groups.iter().enumerate() {
        if let Some(hits) = g.hits.files.get(path) {
            for (n, h) in &hits.lines {
                if *h > 0 {
                    *by.entry(*n).or_default() |= bit(i);
                }
            }
        }
    }
    let id = escape(path);
    let mut marked = Marked {
        code: String::with_capacity(source.len() + source.len() / 4),
        numbers: String::new(),
        not_run: Vec::new(),
        widest: 0,
    };
    let mut open = Mark::NotCode;
    let mut above: Option<Mark> = None;
    for (i, text) in source.lines().enumerate() {
        let n = i as u32 + 1;
        let mark = match file.lines.get(&n) {
            Some(h) if *h > 0 => Mark::Run(by.get(&n).copied().unwrap_or_default()),
            Some(_) => Mark::NotRun,
            None => Mark::NotCode,
        };
        if mark != open {
            if open != Mark::NotCode {
                marked.code.push_str("</span>");
            }
            let same = above == Some(mark);
            match mark {
                Mark::NotCode => {}
                Mark::NotRun => {
                    let class = if same { "\"m s\"" } else { "m" };
                    let _ = write!(marked.code, "<span class={class} id=\"{id}:{n}\">");
                    marked.not_run.push((n, n));
                    marked.widest = marked.widest.max("not run".len());
                }
                Mark::Run(groups) => {
                    let label = labels
                        .entry(groups)
                        .or_insert_with(|| model.groups_label(groups));
                    marked.widest = marked.widest.max(label.chars().count());
                    if same {
                        let _ = write!(marked.code, "<span class=\"r{groups} s\">");
                    } else {
                        let _ = write!(marked.code, "<span class=r{groups}>");
                    }
                }
            }
            if mark != Mark::NotCode {
                above = Some(mark);
            }
            open = mark;
        }
        if mark == Mark::NotRun
            && let Some(block) = marked.not_run.last_mut()
        {
            block.1 = n;
        }
        escape_text_into(&mut marked.code, text);
        marked.code.push('\n');
        let _ = writeln!(marked.numbers, "{n}");
    }
    if open != Mark::NotCode {
        marked.code.push_str("</span>");
    }
    marked
}

/// Escape text that sits between tags: only `&` and `<` need it. A quote or
/// `>` stays as it is, which keeps the page's source short.
fn escape_text_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            c => out.push(c),
        }
    }
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

const STYLE: &str = r#":root { color-scheme: light dark; --fg: #1d1d1f; --muted: #6e6e73; --bg: #fff; --rule: #d2d2d7; --link: #0066cc;
  --run: #e3f5e1; --run-mark: #2e7d32; --miss: #fde7e7; --miss-mark: #c62828; --warn: #fff4d6; --bar: #34a853; --bar-bg: #e5e5ea; }
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) { --fg: #f5f5f7; --muted: #a1a1a6; --bg: #1d1d1f; --rule: #424245; --link: #2997ff;
  --run: #1e3a22; --run-mark: #81c784; --miss: #4a1f1f; --miss-mark: #ef9a9a; --warn: #3d3420; --bar: #4caf50; --bar-bg: #3a3a3c; } }
:root[data-theme="dark"] { --fg: #f5f5f7; --muted: #a1a1a6; --bg: #1d1d1f; --rule: #424245; --link: #2997ff;
  --run: #1e3a22; --run-mark: #81c784; --miss: #4a1f1f; --miss-mark: #ef9a9a; --warn: #3d3420; --bar: #4caf50; --bar-bg: #3a3a3c; }
body { font: 13px/1.55 "Lucida Grande", "Lucida Sans Unicode", -apple-system, system-ui, sans-serif; color: var(--fg); background: var(--bg); max-width: 72rem; margin: 2rem auto; padding: 0 16px; -webkit-font-smoothing: antialiased; }
h1 { font-size: 1.7rem; font-weight: 600; letter-spacing: -.01em; margin: .5rem 0; } h2 { font-size: 1.15rem; font-weight: 600; margin-top: 2rem; }
nav { color: var(--muted); font-size: .95em; }
a { color: var(--link); text-decoration: none; } a:hover { text-decoration: underline; }
.scroll { overflow-x: auto; border: 1px solid var(--rule); border-radius: 10px; background: var(--bg); }
table { border-collapse: separate; border-spacing: 0; width: 100%; }
th, td { text-align: left; padding: .35rem .7rem; border-bottom: 1px solid var(--rule); vertical-align: top; }
tr:last-child td { border-bottom: 0; }
thead th { position: sticky; top: 0; background: var(--bg); font-weight: 600; white-space: nowrap; color: var(--muted); font-size: .9em; }
tbody tr:nth-child(even) td { background: color-mix(in srgb, var(--fg) 3%, var(--bg)); }
.num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.of { color: var(--muted); font-size: .85em; margin-left: .3em; }
.bar { display: block; height: 3px; background: var(--bar-bg); margin-top: 2px; }
.bar span { display: block; height: 3px; background: var(--bar); }
td.path { word-break: break-all; }
tr.total td, p.total { font-weight: 600; }
.stale { font-size: .8em; color: var(--fg); background: var(--warn); border-radius: 3px; padding: 0 .3em; }
.warn { background: var(--warn); padding: .5rem 1rem; border-radius: 6px; margin: 1rem 0; }
.legend .key { padding: 0 .4em; border-radius: 3px; }
.key.run { background: var(--run); } .key.miss { background: var(--miss); }
table.numbers :is(th, td) + :is(th, td) { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.scroll.who { display: inline-block; max-width: 100%; margin: .5rem 0 1rem; } .who table { width: auto; }
details { margin: .15rem 0; }
summary { cursor: pointer; padding: .15rem 0; }
summary h3 { display: inline; font-size: 1em; font-weight: 600; word-break: break-all; }
details[open] > summary { margin-bottom: .4rem; }
details > .scroll, details > .src { margin-bottom: 1.2rem; }
:target > summary { outline: 2px solid var(--link); outline-offset: 2px; border-radius: 3px; }
.src { display: flex; overflow-x: auto; border: 1px solid var(--rule); border-radius: 10px; }
.src pre { margin: 0; font: 12.5px/18px ui-monospace, SFMono-Regular, Menlo, monospace; tab-size: 4; }
.src .n { position: sticky; left: 0; z-index: 1; padding: 0 .6rem; text-align: right; color: var(--muted); background: var(--bg); border-right: 1px solid var(--rule); user-select: none; }
.src .c { flex: 1 0 auto; padding: 0 1rem 0 calc(var(--by, 8) * .88ch + 1.5ch); }
.c > span { display: block; position: relative; background: var(--run); }
.c > .m { background: var(--miss); }
.c > span::before { position: absolute; top: 0; right: 100%; padding-right: 1ch; font: 11px/18px ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--run-mark); white-space: nowrap; }
.c > .m::before { content: "not run"; color: var(--miss-mark); font-weight: 600; }
.c > .s::before { visibility: hidden; }
.c > .s:hover::before { visibility: visible; }
.c > span:target { outline: 2px solid var(--link); }
"#;

/// Open the section that a link names, and every section around it, so
/// that a link to a file or a block shows it. Without the script, a click
/// on the section's title opens it.
const SCRIPT: &str = r#"function openNamed() {
  var id; try { id = decodeURIComponent(location.hash.slice(1)); } catch (e) { return; }
  var target = id && document.getElementById(id);
  for (var e = target; e; e = e.parentElement) if (e.tagName === "DETAILS") e.open = true;
  if (target) target.scrollIntoView();
}
addEventListener("hashchange", openNamed);
document.addEventListener("click", function (e) {
  var a = e.target.closest && e.target.closest("a[href^='#']");
  if (a && a.hash === location.hash) setTimeout(openNamed);
});
openNamed();
"#;

// Why not the CLI or the UI: no command or window runs xtask. Through
// `cargo xtask`, each case of the report's pages would need an instrumented
// build and a test run.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const MAC_UI: &str = "SF:/Users/lume/loveletter/crates/a/src/lib.rs\nFN:1,f\nFNDA:1,f\nDA:1,1\nDA:2,1\nDA:3,0\nDA:5,0\nend_of_record\n";
    const LINUX_CLI: &str = "SF:/work/crates/a/src/lib.rs\nFN:1,f\nFNDA:1,f\nDA:1,4\nDA:3,2\nDA:5,0\nend_of_record\n\
        SF:/work/crates/gtk/src/main.rs\nDA:1,0\nend_of_record\n";

    fn groups() -> Vec<Group> {
        vec![
            Group {
                platform: "linux".into(),
                layer: "cli".into(),
                hits: Tracefile::parse(LINUX_CLI, "/work"),
            },
            Group {
                platform: "macos".into(),
                layer: "ui".into(),
                hits: Tracefile::parse(MAC_UI, "/Users/lume/loveletter"),
            },
        ]
    }

    fn written() -> (tempfile::TempDir, std::path::PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("crates/a/src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("lib.rs"),
            "fn f() {\n    a();\n    b(1 < 2);\n\n    c(\"x\");\n}\n",
        )
        .unwrap();
        let out = root.path().join("report");
        let groups = groups();
        let stale = BTreeMap::from([(
            "crates/a/src/lib.rs".to_owned(),
            vec!["macOS UI: 1 scenario taken before this file changed".to_owned()],
        )]);
        write(
            &out,
            &Pages {
                root: root.path(),
                groups: &groups,
                stale: &stale,
                head: "<h1>Coverage</h1>\n",
                tests: "<details><summary><h3>CLI blackbox tests on macOS</h3></summary></details>\n",
            },
        )
        .unwrap();
        (root, out)
    }

    /// The committed report: one row per file in path order, with the same
    /// numbers that the HTML shows, the lines per layer and the stale mark.
    #[test]
    fn the_markdown_report_lists_every_file_in_path_order() {
        let root = tempfile::tempdir().unwrap();
        let groups = groups();
        let stale = BTreeMap::from([(
            "crates/a/src/lib.rs".to_owned(),
            vec!["macOS UI: 1 scenario taken before this file changed".to_owned()],
        )]);
        let md = markdown(
            &Pages {
                root: root.path(),
                groups: &groups,
                stale: &stale,
                head: "<h1>Coverage</h1>\n",
                tests: "",
            },
            "# Coverage\n\n**All platforms: 60.0% of lines**\n",
        );
        assert!(
            md.starts_with("# Coverage\n\n**All platforms: 60.0% of lines**"),
            "{md}"
        );
        assert!(
            md.contains("| File | Lines run | Of | Share | Linux | macOS | UI | CLI | Stale |")
                || md.contains(
                    "| File | Lines run | Of | Share | macOS | Linux | UI | CLI | Stale |"
                ),
            "{md}"
        );
        // a/lib.rs: 3 of 4 run, UI 2, CLI 2, stale; gtk/main.rs: 0 of 1, Linux only.
        assert!(
            md.contains("| `crates/a/src/lib.rs` | 3 | 4 | 75.0% |"),
            "{md}"
        );
        assert!(md.contains("| 2 | 2 | stale |"), "{md}");
        assert!(
            md.contains("| `crates/gtk/src/main.rs` | 0 | 1 | 0.0% |"),
            "{md}"
        );
        assert!(
            md.contains("| – |"),
            "a file one platform does not build: {md}"
        );
        let a = md.find("`crates/a/src/lib.rs`").unwrap();
        let g = md.find("`crates/gtk/src/main.rs`").unwrap();
        assert!(a < g, "path order: {md}");
    }

    #[test]
    fn the_report_is_one_page_with_its_style_inside() {
        let (_root, out) = written();
        let names: Vec<String> = std::fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["index.html"], "the page is the only file written");
        let page = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(page.contains("<style>\n:root {"), "{page}");
        assert!(!page.contains("<link"), "{page}");
        assert!(
            !page.contains(".html\""),
            "every link stays on the page: {page}"
        );
        // Every section that the navigation names is on the page.
        for id in [
            "files",
            "most-not-run",
            "smallest-share",
            "by-path",
            "tests",
            "lines",
        ] {
            assert!(
                page.contains(&format!("<h2 id={id}>"))
                    || page.contains(&format!("<details id={id}")),
                "{id}: {page}"
            );
            assert!(page.contains(&format!("href=\"#{id}\"")), "{id}: {page}");
        }
        assert!(
            page.contains("<h3>CLI blackbox tests on macOS</h3>"),
            "{page}"
        );
        assert!(page.contains("<script>"), "{page}");
    }

    #[test]
    fn two_platforms_merge_into_one_row_per_file() {
        let (_root, out) = written();
        let index = std::fs::read_to_string(out.join("index.html")).unwrap();
        // a/lib.rs: lines 1, 2, 3 run somewhere, 5 nowhere: 3 of 4.
        assert!(
            index.contains("75.0% <span class=of>3 of 4</span>"),
            "{index}"
        );
        // Per platform: macOS ran 2 of 4, Linux 2 of 3; per layer UI 2, CLI 2.
        assert!(
            index.contains("<td>50.0%</td><td>66.7%</td>")
                || index.contains("<td>66.7%</td><td>50.0%</td>"),
            "{index}"
        );
        assert!(index.contains("<th scope=col>macOS</th>"), "{index}");
        assert!(
            index.contains("<th scope=col>UI</th><th scope=col>CLI</th>"),
            "{index}"
        );
        // The gtk file is built only on Linux.
        assert!(
            index.contains("href=\"#crates/gtk/src/main.rs\""),
            "{index}"
        );
        assert!(index.contains("not built on this platform"), "{index}");
        // Most lines not run first: a/lib.rs (1) and gtk (1) tie, path order.
        let first = index.find("<details id=most-not-run open>").unwrap();
        let a = index[first..]
            .find("href=\"#crates/a/src/lib.rs\"")
            .unwrap();
        let g = index[first..]
            .find("href=\"#crates/gtk/src/main.rs\"")
            .unwrap();
        assert!(a < g);
        // Each order lists every file.
        assert_eq!(index.matches("href=\"#crates/a/src/lib.rs\"").count(), 3);
        assert!(index.contains("stale</span>"), "{index}");
        assert!(index.contains("<td>crates/a</td>"), "{index}");
    }

    #[test]
    fn each_file_marks_its_lines_in_blocks_and_names_who_ran_them() {
        let (_root, out) = written();
        let page = std::fs::read_to_string(out.join("index.html")).unwrap();
        let start = page.find("<details id=\"crates/a/src/lib.rs\">").unwrap();
        let section = &page[start..];
        let section = &section[..section.find("</details>").unwrap()];
        assert!(
            section.contains("<summary><h3>crates/a/src/lib.rs</h3>"),
            "{section}"
        );
        assert!(
            section.contains("<td>Linux CLI</td><td>66.7% <span class=of>2 of 3</span></td>"),
            "{section}"
        );
        // Line 1 ran on both, 2 on the Mac, 3 on Linux; 4 and 6 are not
        // code; 5 ran nowhere. `<` is escaped, quotes are not.
        assert!(
            section.contains(
                "<pre class=c>\n<span class=r3>fn f() {\n</span><span class=r2>    a();\n</span><span class=r1>    b(1 &lt; 2);\n</span>\n<span class=m id=\"crates/a/src/lib.rs:5\">    c(\"x\");\n</span>}\n</pre>"
            ),
            "{section}"
        );
        assert!(
            section.contains("<pre class=n aria-hidden=true>1\n2\n3\n4\n5\n6\n</pre>"),
            "{section}"
        );
        // The labels: bit 1 is Linux CLI (the first group), bit 2 macOS UI.
        // Each layer is named once, with the platforms that ran it.
        assert!(
            page.contains(".r3::before { content: \"UI on macOS; CLI on Linux\"; }"),
            "{page}"
        );
        assert!(
            page.contains(".r2::before { content: \"UI on macOS\"; }"),
            "{page}"
        );
        assert!(
            page.contains(".r1::before { content: \"CLI on Linux\"; }"),
            "{page}"
        );
        // The margin fits the longest label of the file, in characters.
        assert!(section.contains("style=\"--by:25\""), "{section}");
        assert!(
            section.contains("Not run: <a href=\"#crates/a/src/lib.rs:5\">5</a>"),
            "{section}"
        );
        assert!(
            section.contains("taken before this file changed"),
            "{section}"
        );
        let start = page
            .find("<details id=\"crates/gtk/src/main.rs\">")
            .unwrap();
        let gtk = &page[start..];
        let gtk = &gtk[..gtk.find("</details>").unwrap()];
        assert!(gtk.contains("not in this tree"), "{gtk}");
        assert!(
            gtk.contains("<td>macOS UI</td><td>not built there</td>"),
            "{gtk}"
        );
    }

    #[test]
    fn a_label_names_each_layer_once_with_the_platforms_that_ran_it() {
        let root = tempfile::tempdir().unwrap();
        let groups: Vec<Group> = ["linux", "macos"]
            .iter()
            .flat_map(|p| {
                ["ui", "cli", "crate"].map(|l| Group {
                    platform: (*p).into(),
                    layer: l.into(),
                    hits: Tracefile::default(),
                })
            })
            .collect();
        let stale = BTreeMap::new();
        let pages = Pages {
            root: root.path(),
            groups: &groups,
            stale: &stale,
            head: "",
            tests: "",
        };
        let model = Model::new(&pages);
        assert_eq!(model.groups_label(0b111111), "UI, CLI, crate tests on both");
        // Linux CLI, macOS UI and macOS CLI.
        assert_eq!(model.groups_label(0b011010), "CLI on both; UI on macOS");
        assert_eq!(model.groups_label(0b000001), "UI on Linux");
    }

    #[test]
    fn a_block_with_the_mark_of_the_block_above_shows_its_label_on_hover() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("lib.rs"), "a\n\nb\nc\n\nd\n").unwrap();
        let groups = vec![Group {
            platform: "macos".into(),
            layer: "ui".into(),
            hits: Tracefile::parse(
                "SF:lib.rs\nDA:1,1\nDA:3,1\nDA:4,0\nDA:6,0\nend_of_record\n",
                "",
            ),
        }];
        let stale = BTreeMap::new();
        let pages = Pages {
            root: root.path(),
            groups: &groups,
            stale: &stale,
            head: "",
            tests: "",
        };
        let model = Model::new(&pages);
        let mut labels = BTreeMap::new();
        let marked = mark_lines(
            &model,
            "lib.rs",
            &model.merged.files["lib.rs"],
            "a\n\nb\nc\n\nd\n",
            &mut labels,
        );
        assert_eq!(
            marked.code,
            "<span class=r1>a\n</span>\n<span class=\"r1 s\">b\n</span><span class=m id=\"lib.rs:4\">c\n</span>\n<span class=\"m s\" id=\"lib.rs:6\">d\n</span>"
        );
        assert_eq!(marked.not_run, [(4, 4), (6, 6)]);
        assert_eq!(labels, BTreeMap::from([(1, "UI".to_owned())]));
        assert_eq!(marked.widest, "not run".len());
    }

    #[test]
    fn one_platform_names_layers_only() {
        let root = tempfile::tempdir().unwrap();
        let groups = vec![groups().remove(1)];
        let out = root.path().join("r");
        write(
            &out,
            &Pages {
                root: root.path(),
                groups: &groups,
                stale: &BTreeMap::new(),
                head: "",
                tests: "",
            },
        )
        .unwrap();
        let page = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(page.contains("<td>UI</td>"), "{page}");
        assert!(!page.contains("<th scope=col>macOS</th>"), "{page}");
        assert!(
            page.contains("No test command has kept its times yet."),
            "{page}"
        );
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape("a<b & \"c\">"), "a&lt;b &amp; &quot;c&quot;&gt;");
    }
}
