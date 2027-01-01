//! Markdown for pull request comments and job summaries.
//!
//! All text from the report goes through [`prose`] or [`code`]. Collapsed
//! sections hide what is less urgent, so [`Style`] has no effect here.

use super::Style;
use super::clean::clean;
use super::phrase;
use crate::report::{DoubtKind, Finding, Hit, Report, ScanReport, Severity};

/// An action finds and updates its comment by this.
const MARKER: &str = "<!-- argbreak -->";
/// GitHub refuses comments past 65,536 characters.
const LIMIT: usize = 59_999;
/// Room for the line that says how many rows were left out.
const NOTE: usize = 40;
/// Most characters of one text from the report.
const CELL: usize = 300;
/// Most characters of a name or version in the heading.
const NAME: usize = 80;
/// Most characters of a source line, kept around the affected word.
const SOURCE: usize = 160;

pub fn render(report: &Report, scan: Option<&ScanReport>, _style: Style) -> String {
    let top = top(report, scan);
    let mut sections = Vec::new();
    if let Some(scan) = scan {
        sections.push(hits(scan));
    }
    for severity in [Severity::Breaking, Severity::Risky, Severity::Compatible] {
        sections.push(findings(report, severity));
    }
    if let Some(scan) = scan {
        sections.push(unresolved(scan));
    }
    sections.push(doubts(report));
    sections.retain(|s| !s.rows.is_empty());
    assemble(top, &sections)
}

/// A heading with a table. Rows are what gets dropped when space runs out.
struct Section {
    head: String,
    rows: Vec<String>,
    foot: &'static str,
}

impl Section {
    fn open(title: &str, columns: &[&str], rows: Vec<String>) -> Self {
        Self { head: format!("\n### {title} ({})\n\n{}", rows.len(), header(columns)), rows, foot: "" }
    }

    fn closed(summary: &str, columns: &[&str], rows: Vec<String>) -> Self {
        let head = format!("\n<details>\n<summary>{summary}</summary>\n\n{}", header(columns));
        Self { head, rows, foot: "\n</details>\n" }
    }
}

fn header(columns: &[&str]) -> String {
    format!("{}{}", row(columns), row(&vec!["---"; columns.len()]))
}

fn row<S: AsRef<str>>(cells: &[S]) -> String {
    let cells: Vec<&str> = cells.iter().map(AsRef::as_ref).collect();
    format!("| {} |\n", cells.join(" | "))
}

/// Puts the sections together within the size limit. Every section first gets
/// an equal share, then what is left goes to the sections in order, so that the
/// urgent ones come first and none is empty because of another.
fn assemble(top: String, sections: &[Section]) -> String {
    let size = |text: &str| text.chars().count();
    let fixed: usize = sections.iter().map(|s| size(&s.head) + size(s.foot) + NOTE).sum();
    let mut room = LIMIT.saturating_sub(size(&top) + fixed);
    let share = room / sections.len().max(1);
    let mut taken = vec![0; sections.len()];
    for limit in [share, LIMIT] {
        for (section, taken) in sections.iter().zip(&mut taken) {
            let mut left = limit;
            for row in section.rows.iter().skip(*taken) {
                let length = size(row);
                if length > left || length > room {
                    break;
                }
                left -= length;
                room -= length;
                *taken += 1;
            }
        }
    }
    let mut out = top;
    for (section, taken) in sections.iter().zip(taken) {
        out.push_str(&section.head);
        out.extend(section.rows.iter().take(taken).map(String::as_str));
        let dropped = section.rows.len() - taken;
        if dropped > 0 {
            out.push_str(&format!("\n… and {dropped} more\n"));
        }
        out.push_str(section.foot);
    }
    out
}

/// Marker, verdict and version numbers.
fn top(report: &Report, scan: Option<&ScanReport>) -> String {
    let breaking = report.count(Severity::Breaking);
    let risky = report.count(Severity::Risky);
    let lost = scan.map_or(0, |s| s.unresolved.len());
    let unclear = report.has_doubts() || lost > 0;
    let mut verdict = match (breaking, risky) {
        (0, 0) if unclear => "no breaking change found, but not everything could be read".to_owned(),
        (0, 0) if report.findings.is_empty() => "no interface changes".to_owned(),
        (0, 0) => "no breaking or risky changes".to_owned(),
        (0, _) if unclear => format!("{risky} risky, but not everything could be read"),
        (0, _) => format!("{}, nothing breaking", phrase::plural(risky, "risky change")),
        (_, 0) => phrase::plural(breaking, "breaking change"),
        _ => format!("{}, {risky} risky", phrase::plural(breaking, "breaking change")),
    };
    if let Some(scan) = scan.filter(|s| !s.hits.is_empty()) {
        verdict.push_str(&format!(", {} affected", phrase::plural(lines(scan), "script line")));
    }
    let mut subject = prose(&cap(phrase::program(report), NAME));
    if let Some(versions) = phrase::versions(report) {
        subject.push(' ');
        subject.push_str(&prose(&cap(&versions, NAME)));
    }
    let mut top = format!("{MARKER}\n## {subject}: {verdict}\n");
    if report.findings.is_empty() {
        top.push_str(&format!("\n{}\n", phrase::no_changes(report)));
    }
    if unclear && breaking == 0 {
        top.push_str("\n**This is not an all-clear.** See what could not be read below.\n");
    }
    if let Some(scan) = scan {
        let found = if scan.hits.is_empty() { "No script line is affected. " } else { "" };
        top.push_str(&format!(
            "\n{found}Searched {} with {}{}.\n",
            phrase::plural(scan.files as usize, "file"),
            phrase::plural(scan.calls as usize, "call"),
            if lost > 0 { format!(", {lost} could not be followed") } else { String::new() }
        ));
    }
    if let Some(trials) = phrase::trials(report) {
        top.push_str(&format!("\nTried with the new version: {trials}.\n"));
    }
    top.push_str(&format!("\nSuggested bump: **{}**.", phrase::bump(report.semver.suggested)));
    if let Some(actual) = report.semver.actual {
        top.push_str(&format!(" Released as: **{}**.", phrase::bump(actual)));
    }
    top.push('\n');
    if let Some(warning) = phrase::understated(report) {
        top.push_str(&format!("\n**{warning}**\n"));
    }
    top
}

/// Affected source lines, counted once however many words in them are hit.
fn lines(scan: &ScanReport) -> usize {
    let mut lines: Vec<(&str, u32)> = scan.hits.iter().map(|h| (h.file.as_str(), h.line)).collect();
    lines.dedup();
    lines.len()
}

fn hits(scan: &ScanReport) -> Section {
    let rows = scan
        .hits
        .iter()
        .map(|hit| {
            let finding = &hit.finding;
            let severity = phrase::severity(finding.severity);
            let mut change = format!("**{severity}:** {}.", change(finding));
            if let Some(replacement) = phrase::replacement(finding) {
                change.push_str(&format!(" Use {}.", code(&cap(replacement, CELL))));
            }
            row(&[place(&hit.file, hit.line), code(&source(hit)), change])
        })
        .collect();
    let mut section = Section::open("Affected script lines", &["Where", "Line", "Change"], rows);
    section.head = section.head.replacen(&format!("({})", scan.hits.len()), &format!("({})", lines(scan)), 1);
    section
}

fn findings(report: &Report, severity: Severity) -> Section {
    let group: Vec<&Finding> = report.findings.iter().filter(|f| f.severity == severity).collect();
    let replaced = group.iter().any(|f| phrase::replacement(f).is_some());
    let rows = group
        .iter()
        .map(|finding| {
            let command = code(&cap(&phrase::command(report, &finding.command), CELL));
            let mut cells = vec![command, change(finding)];
            if replaced {
                cells.push(phrase::replacement(finding).map_or_else(String::new, |r| code(&cap(r, CELL))));
            }
            row(&cells)
        })
        .collect();
    let columns: &[&str] =
        if replaced { &["Command", "Change", "Use instead"] } else { &["Command", "Change"] };
    match severity {
        Severity::Breaking => Section::open("Breaking", columns, rows),
        Severity::Risky => Section::open("Risky", columns, rows),
        Severity::Compatible => {
            let summary = phrase::plural(group.len(), "compatible change");
            Section::closed(&summary, columns, rows)
        }
    }
}

fn unresolved(scan: &ScanReport) -> Section {
    let rows: Vec<String> = scan
        .unresolved
        .iter()
        .map(|call| {
            let text = code(&cap(call.text.trim(), SOURCE));
            row(&[place(&call.file, call.line), text, prose(&cap(&call.reason, CELL))])
        })
        .collect();
    let summary = phrase::plural(rows.len(), "unresolved call");
    Section::closed(&summary, &["Where", "Line", "Why"], rows)
}

fn doubts(report: &Report) -> Section {
    let rows = [("old", &report.old), ("new", &report.new)]
        .into_iter()
        .flat_map(|(name, side)| side.doubts.iter().map(move |doubt| (name, doubt)))
        .map(|(name, doubt)| {
            let command = code(&cap(&phrase::command(report, &doubt.command), CELL));
            let (line, text, why) = match &doubt.what {
                DoubtKind::Unread { reason } => {
                    let why = format!("help page not read: {}", prose(&cap(reason, CELL)));
                    (String::new(), String::new(), why)
                }
                DoubtKind::Line(line) => (
                    line.line.to_string(),
                    code(&cap(line.text.trim(), SOURCE)),
                    phrase::doubt(line.reason).to_owned(),
                ),
            };
            row(&[name.to_owned(), command, line, text, why])
        })
        .collect();
    let summary =
        format!("Not read (old: {}; new: {})", phrase::unread(&report.old), phrase::unread(&report.new));
    Section::closed(&summary, &["Version", "Command", "Help line", "Text", "Why"], rows)
}

fn change(finding: &Finding) -> String {
    let text = if finding.message.is_empty() { &finding.subject } else { &finding.message };
    let mut change = prose(&cap(text, CELL));
    if finding.uncertain {
        change.push_str(" _(uncertain: unread help text may explain it away)_");
    }
    if let Some(open) = phrase::open(finding) {
        change.push_str(&format!(" _({})_", prose(&cap(&open, CELL))));
    }
    change
}

fn place(file: &str, line: u32) -> String {
    // The end of a long path says more than its start.
    let skip = file.chars().count().saturating_sub(CELL);
    let mark = if skip > 0 { "…" } else { "" };
    let file: String = file.chars().skip(skip).collect();
    code(&format!("{mark}{file}:{line}"))
}

/// The source line of a hit, shortened around the affected word.
fn source(hit: &Hit) -> String {
    let length = hit.text.chars().count();
    let from = (hit.column as usize).saturating_sub(SOURCE / 2).min(length.saturating_sub(SOURCE));
    let mut text: String = hit.text.chars().skip(from).take(SOURCE).collect();
    if from + SOURCE < length {
        text.push('…');
    }
    if from > 0 {
        text.insert(0, '…');
    }
    text.trim().to_owned()
}

fn cap(text: &str, most: usize) -> String {
    let mut short: String = text.chars().take(most).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}

/// A code span for a table cell. The fence is one backtick longer than any run
/// inside, and pipes are escaped because they end a cell even in code.
fn code(text: &str) -> String {
    let text = clean(text);
    if text.is_empty() {
        return text;
    }
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let spaces = text.starts_with(' ') && text.ends_with(' ');
    let pad = if spaces || text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    format!("{fence}{pad}{}{pad}{fence}", text.replace('|', "\\|"))
}

/// Running text. Flags are set as code. So is every word that GitHub would turn
/// into a mention, a link, a reference, a formula or an emoji, because escaping
/// does not stop that.
pub(super) fn prose(text: &str) -> String {
    let words: Vec<String> = clean(text)
        .split(' ')
        .map(|word| {
            // Punctuation stays outside the code, except around `:emoji:`, whose
            // colons are part of the word.
            let around: &[char] = if word.starts_with(':') { &[] } else { &phrase::PUNCTUATION };
            let start = word.len() - word.trim_start_matches(|c| around.contains(&c)).len();
            let (before, rest) = word.split_at_checked(start).unwrap_or(("", word));
            let end = rest.trim_end_matches(|c| around.contains(&c)).len();
            let (core, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
            if is_code(word) && !core.is_empty() {
                format!("{}{}{}", escape(before), code(core), escape(after))
            } else {
                escape(word)
            }
        })
        .collect();
    words.join(" ")
}

fn is_code(word: &str) -> bool {
    let bare = word.trim_matches(phrase::PUNCTUATION);
    let reference = word.contains('#') || word.contains("GH-");
    bare.starts_with('-')
        || word.contains(['@', '$', '`'])
        || word.contains("://")
        || word.contains("www.")
        || (reference && word.chars().any(|c| c.is_ascii_digit()))
        || word.matches(':').count() > 1
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\\' | '`' | '*' | '_' | '[' | ']' | '|' | '~' | '#' | '!' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}
