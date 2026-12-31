//! click, and Typer and rich-click, which draw the same lists in boxes:
//!
//! ```text
//! ┌─ Options ──────────────────────────────┐
//! │ *  --jobs  -j  <int>  Parallel jobs.   │
//! └────────────────────────────────────────┘
//! ```
//!
//! The boxes are read cell by cell. The text around them is read as usual.

use super::generic::{self, add_flag, doubt, read_with};
use super::rows::Row;
use super::text::{HelpText, Line};
use super::{Context, HelpParser, Page, Subcommand, describe, is_command_name, spec};
use crate::model::{Dialect, Doubt, Flag, Takes};

pub struct Click;

impl HelpParser for Click {
    fn dialect(&self) -> Dialect {
        Dialect::Click
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        let own = help.filled().any(|l| l.text.contains("Show this message and exit."));
        let usage = help.filled().any(|l| l.text.starts_with("Usage: ") && l.text.contains("[OPTIONS]"));
        match (own, usage && help.filled().any(|l| panel_title(&l.text).is_some())) {
            (true, _) => 95,
            (false, true) => 75,
            (false, false) => 0,
        }
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        let (plain, panels) = cut_panels(help);
        read_with(
            &plain,
            context,
            |form| form.to_owned(),
            |page, _| {
                // Lines of the boxes, to be checked for flags that are not listed.
                let mut prose = Vec::new();
                for panel in &panels {
                    read_panel(panel, page, &mut prose);
                }
                generic::add_opposites(page);
                generic::doubt_unlisted_flags(&prose, context, page);
                // `[a|b]` lists the choices of a value that has to be given.
                for flag in &mut page.flags {
                    if flag.takes == Takes::OptionalValue && !flag.choices.is_empty() {
                        flag.takes = Takes::Value;
                    }
                }
                if !page.subcommands.is_empty() {
                    page.args.retain(|a| !matches!(a.name.as_str(), "ARGS" | "args"));
                }
            },
        )
    }
}

struct Panel {
    title: String,
    /// The lines inside the box, without its sides.
    body: Vec<Line>,
}

/// `╭─ Options ─╮` in any of the styles rich draws.
fn panel_title(text: &str) -> Option<&str> {
    let inner = ["╭─", "┌─", "┏━", "+-"].iter().find_map(|corner| text.strip_prefix(corner))?;
    let inner = inner.trim_end_matches(['╮', '┐', '┓', '+', '─', '━', '-']);
    let title = inner.trim();
    (inner.starts_with(' ') && !title.is_empty()).then_some(title)
}

/// Separates the boxes from the rest, which keeps its line numbers.
fn cut_panels(help: &HelpText) -> (HelpText, Vec<Panel>) {
    let mut plain = help.clone();
    let mut panels: Vec<Panel> = Vec::new();
    let mut open = false;
    for line in &mut plain.lines {
        let text = line.text.as_str();
        if let Some(title) = panel_title(text) {
            panels.push(Panel { title: title.to_owned(), body: Vec::new() });
            open = true;
        } else if let Some(panel) = panels.last_mut().filter(|_| open) {
            let side = ['│', '┃', '|'];
            match text.strip_prefix(side).and_then(|t| t.strip_suffix(side)) {
                Some(inside) => {
                    let cell = inside.trim_start();
                    let indent = inside.chars().count() - cell.chars().count();
                    let text = cell.trim_end().to_owned();
                    panel.body.push(Line { number: line.number, indent, text });
                }
                None => {
                    open = false;
                    // Anything but the lower edge is ordinary text again.
                    if !text.starts_with(['╰', '└', '┗', '+']) {
                        continue;
                    }
                }
            }
        } else {
            continue;
        }
        line.text.clear();
        line.indent = 0;
    }
    (plain, panels)
}

/// One entry of a box: its first line and the lines wrapped below.
struct Entry<'a> {
    first: &'a Line,
    /// Marked with `*`.
    required: bool,
    /// Cells of the first line and the column each starts at.
    cells: Vec<(usize, &'a str)>,
    more: Vec<&'a Line>,
}

/// Splits at gaps of two or more blanks.
fn cells(line: &Line) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut column = line.indent;
    for part in line.text.split("  ") {
        let cell = part.trim_start();
        if !cell.is_empty() {
            found.push((column + part.chars().count() - cell.chars().count(), cell.trim_end()));
        }
        column += part.chars().count() + 2;
    }
    found
}

/// Entries start at the leftmost column, or with `*` before it.
fn entries(body: &[Line]) -> Vec<Entry<'_>> {
    let starts = body.iter().filter(|l| !l.is_blank()).filter_map(|line| {
        let cells = cells(line);
        cells.iter().find(|c| c.1 != "*").map(|c| c.0)
    });
    let left = starts.min().unwrap_or(0);
    let mut found: Vec<Entry<'_>> = Vec::new();
    for line in body.iter().filter(|l| !l.is_blank()) {
        let mut cells = cells(line);
        let required = cells.first().is_some_and(|c| c.1 == "*");
        if required {
            cells.remove(0);
        }
        match found.last_mut() {
            Some(entry) if !required && line.indent > left => entry.more.push(line),
            _ => found.push(Entry { first: line, required, cells, more: Vec::new() }),
        }
    }
    found
}

fn read_panel<'a>(panel: &'a Panel, page: &mut Page, prose: &mut Vec<&'a Line>) {
    let entries = entries(&panel.body);
    let title = panel.title.to_lowercase();
    let is_flags = entries.first().is_some_and(|e| e.cells.first().is_some_and(|c| c.1.starts_with('-')));
    let typed = |e: &Entry<'_>| e.cells.get(1).is_some_and(|c| c.1.starts_with('<'));
    let is_arguments = title.contains("argument") || entries.iter().any(typed);
    for entry in &entries {
        if is_flags {
            option(entry, page, prose);
        } else if is_arguments {
            argument(entry, page);
        } else {
            command(entry, page);
        }
    }
}

/// `--name  -n  <str>  Text`, wrapped text below the text column.
fn option<'a>(entry: &Entry<'a>, page: &mut Page, prose: &mut Vec<&'a Line>) {
    let mut cells = entry.cells.iter().peekable();
    let mut names: Vec<&str> = Vec::new();
    while let Some(cell) = cells.next_if(|c| c.1.starts_with('-')) {
        names.push(cell.1);
    }
    let value = cells.next_if(|c| is_metavar(c.1)).map(|c| c.1);
    // `[fast|sa` is the start of a placeholder that was wrapped.
    let cut_off = value.is_none() && cells.peek().is_some_and(|c| is_open(c.1));
    let column = cells.peek().map(|c| c.0);
    let description = cells.map(|c| c.1).collect::<Vec<_>>().join(" ");

    let mut spec = names.join(", ");
    // Typer shows `<bool>` for flags that take nothing.
    if let Some(value) = value.filter(|v| *v != "<bool>") {
        spec.push(' ');
        spec.push_str(value);
    }
    // A name or placeholder that did not fit ends in `…` and cannot be known.
    let read = spec::parse(&spec).filter(|s| s.complete && !cut_off && !spec.contains('…'));
    let Some(read) = read else {
        page.uncertain.push(doubt(entry.first, Doubt::UnreadableFlag));
        return;
    };
    let mut flag = Flag { required: entry.required, ..read.flag };

    let mut more = Vec::new();
    for line in &entry.more {
        if column.is_some_and(|column| line.indent >= column) {
            more.push(*line);
        } else {
            // A wrapped name or placeholder.
            page.uncertain.push(doubt(line, Doubt::UnreadableFlag));
        }
    }
    prose.push(entry.first);
    prose.extend(more.iter().copied());
    let row = Row { line: entry.first, spec: "", description: &description, more };
    describe::apply(&mut flag, &row);
    add_flag(flag, entry.first, page);
}

/// A bracket at the start that this cell does not close.
fn is_open(cell: &str) -> bool {
    let count = |set: [char; 3]| cell.chars().filter(|c| set.contains(c)).count();
    cell.starts_with(['<', '[', '{']) && count(['<', '[', '{']) > count(['>', ']', '}'])
}

/// `<str>`, `[a|b]`, `INTEGER RANGE` or `TEXT...`.
fn is_metavar(cell: &str) -> bool {
    let enclosed = |open, close| cell.starts_with(open) && cell.trim_end_matches('.').ends_with(close);
    let shouted = cell.chars().any(char::is_alphabetic) && !cell.chars().any(char::is_lowercase);
    enclosed('<', '>') || enclosed('[', ']') || enclosed('{', '}') || shouted
}

/// The usage line decides which arguments exist. The box only adds choices.
fn argument(entry: &Entry<'_>, page: &mut Page) {
    let name = entry.cells.first().map_or("", |c| c.1);
    let Some(arg) = page.args.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) else {
        page.uncertain.push(doubt(entry.first, Doubt::UnreadableRow));
        return;
    };
    arg.required |= entry.required;
    if arg.choices.is_empty() {
        arg.choices = entry.cells.get(1).map(|c| spec::choices(c.1)).unwrap_or_default();
    }
}

fn command(entry: &Entry<'_>, page: &mut Page) {
    let name = entry.cells.first().map_or("", |c| c.1);
    if !is_command_name(name) {
        page.uncertain.push(doubt(entry.first, Doubt::UnreadableRow));
        return;
    }
    let first = entry.cells.iter().skip(1).map(|c| c.1);
    let summary = first.chain(entry.more.iter().map(|l| l.text.as_str())).collect::<Vec<_>>().join(" ");
    if !page.has_command(name) {
        let deprecated = describe::facts(&summary).deprecated;
        page.add_command(Subcommand { name: name.to_owned(), aliases: Vec::new(), summary, deprecated });
    }
}
