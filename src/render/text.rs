//! Terminal output.
//!
//! Every line goes through [`Out::put`] or [`Out::source`], which clean the text
//! and keep it inside the width.

use std::collections::BTreeSet;

use super::Style;
use super::clean::{char_width, clean, visible, width};
use super::phrase;
use crate::report::{DoubtKind, Finding, Hit, Report, ScanReport, Severity, Side};

/// SGR parameters. Colour only supports the words; none of them carries meaning
/// on its own.
pub(super) const PLAIN: &str = "";
pub(super) const BOLD: &str = "1";
pub(super) const DIM: &str = "2";
pub(super) const RED: &str = "1;31";
pub(super) const YELLOW: &str = "1;33";
pub(super) const GREEN: &str = "32";

/// Narrower terminals get lines of this width and wrap them themselves.
const MIN_WIDTH: usize = 20;
/// Least room for messages beside the command column before they move below it.
const MIN_MESSAGE: usize = 40;
const SOURCE_INDENT: usize = 4;
const TAB: usize = 4;

pub fn render(report: &Report, scan: Option<&ScanReport>, style: Style) -> String {
    let mut out = Out::new(style);
    header(&mut out, report);
    verdict(&mut out, report, scan, style.all);
    if let Some(scan) = scan {
        for hit in &scan.hits {
            out.gap();
            out.hit(hit);
        }
        summary(&mut out, scan, style.all);
    }
    findings(&mut out, report, scan, style.all);
    trials(&mut out, report);
    doubts(&mut out, report, style.all);
    semver(&mut out, report);
    out.text
}

fn paint(color: bool, sgr: &str, text: &str) -> String {
    if color && !sgr.is_empty() && !text.is_empty() {
        format!("\x1b[{sgr}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// A piece of a line that wrapping does not split unless it must.
pub(super) struct Word {
    text: String,
    sgr: &'static str,
    /// Spaces before it when it does not start a line.
    pub(super) gap: usize,
}

impl Word {
    pub(super) fn after(self, gap: usize) -> Self {
        Self { gap, ..self }
    }
}

pub(super) fn word(text: &str, sgr: &'static str) -> Word {
    Word { text: clean(text), sgr, gap: 1 }
}

pub(super) fn words(text: &str, sgr: &'static str) -> Vec<Word> {
    clean(text).split(' ').filter(|w| !w.is_empty()).map(|w| word(w, sgr)).collect()
}

pub(super) struct Out {
    pub(super) text: String,
    width: usize,
    color: bool,
}

impl Out {
    pub(super) fn new(style: Style) -> Self {
        Self { text: String::new(), width: style.width.max(MIN_WIDTH), color: style.color }
    }

    /// One blank line between blocks.
    pub(super) fn gap(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push('\n');
        }
    }

    /// Writes `words` after `prefix`, wrapping with `hang` spaces in front of
    /// every further line. `prefix` is not wrapped, so it must be short.
    pub(super) fn put(&mut self, prefix: &[(&str, &str)], hang: usize, words: &[Word]) {
        let hang = hang.min(self.width / 2);
        let mut line = String::new();
        let mut used = 0;
        for &(text, sgr) in prefix {
            line.push_str(&paint(self.color, sgr, text));
            used += width(text);
        }
        let mut fresh = true;
        for word in words {
            let length = width(&word.text);
            let gap = if fresh { 0 } else { word.gap };
            if used + gap + length > self.width && (!fresh || (used > hang && hang + length <= self.width)) {
                self.line(&line);
                line = " ".repeat(hang);
                used = hang;
                fresh = true;
            }
            if !fresh {
                line.push_str(&" ".repeat(word.gap));
                used += word.gap;
            }
            // A word longer than a whole line is split, never cut off.
            let mut piece = String::new();
            for c in word.text.chars() {
                let w = char_width(c);
                if used + w > self.width && used > hang {
                    line.push_str(&paint(self.color, word.sgr, &piece));
                    piece.clear();
                    self.line(&line);
                    line = " ".repeat(hang);
                    used = hang;
                }
                piece.push(c);
                used += w;
            }
            line.push_str(&paint(self.color, word.sgr, &piece));
            fresh = false;
        }
        self.line(&line);
    }

    fn line(&mut self, line: &str) {
        self.text.push_str(line.trim_end());
        self.text.push('\n');
    }

    /// Text indented by `indent`, wrapped to the same indent.
    fn indented(&mut self, indent: usize, words: &[Word]) {
        self.put(&[(&" ".repeat(indent.min(self.width / 2)), PLAIN)], indent, words);
    }

    /// The source line of a hit with a marker under the affected word. A line
    /// that is too long is shown as a window around that word.
    fn source(&mut self, hit: &Hit) {
        // One entry per column; the second column of a wide character is empty.
        let mut cells: Vec<String> = Vec::new();
        let first = (hit.column as usize).saturating_sub(1);
        let last = first.saturating_add((hit.width as usize).max(1));
        let (mut start, mut end) = (None, 0);
        for (index, c) in hit.text.trim_end_matches(['\r', '\n']).chars().enumerate() {
            if index == first {
                start = Some(cells.len());
            }
            if c == '\t' {
                let spaces = TAB - cells.len() % TAB;
                cells.extend(std::iter::repeat_n(" ".to_owned(), spaces));
            } else {
                let c = visible(c);
                match (char_width(c), cells.iter_mut().rev().find(|cell| !cell.is_empty())) {
                    (0, Some(cell)) => cell.push(c),
                    (wide, _) => {
                        cells.push(c.to_string());
                        if wide == 2 {
                            cells.push(String::new());
                        }
                    }
                }
            }
            if index >= first && index < last {
                end = cells.len();
            }
        }
        // A column past the end of the line points just behind it.
        let start = start.unwrap_or(cells.len());
        let end = end.max(start + 1);

        let room = self.width - SOURCE_INDENT;
        let total = cells.len().max(end);
        let (mut from, mut to) = (0, total);
        if total > room {
            // Two columns stay free for the marks of what is left out.
            let inner = room - 2;
            let before = inner.saturating_sub(end - start) / 2;
            from = start.saturating_sub(before).min(total - inner);
            to = from + inner;
        }
        let shown = |at: usize| at >= from && at < to;
        let mut source = String::new();
        if from > 0 {
            source.push('…');
        }
        for (at, cell) in cells.iter().enumerate().filter(|&(at, _)| shown(at)) {
            // Half a wide character at the edge of the window becomes a space.
            let halved = (at == from && cell.is_empty())
                || (at + 1 == to && cells.get(to).is_some_and(String::is_empty));
            source.push_str(if halved { " " } else { cell });
        }
        if to < cells.len() {
            source.push('…');
        }
        let indent = " ".repeat(SOURCE_INDENT);
        self.line(&format!("{indent}{source}"));
        let lead = usize::from(from > 0) + start.saturating_sub(from);
        let marks = "^".repeat(end.min(to).saturating_sub(start).max(1));
        let marks = paint(self.color, severity_color(hit.finding.severity), &marks);
        self.line(&format!("{indent}{}{marks}", " ".repeat(lead)));
    }

    pub(super) fn hit(&mut self, hit: &Hit) {
        let place = format!("{}:{}:{}:", hit.file, hit.line, hit.column);
        // A path too long for the line breaks after a slash where possible.
        let mut head: Vec<Word> = place.split_inclusive('/').map(|part| word(part, BOLD)).collect();
        head.iter_mut().for_each(|part| part.gap = 0);
        let severity = hit.finding.severity;
        let label = phrase::severity(severity).to_uppercase();
        head.push(word(&label, severity_color(severity)));
        self.put(&[], 2, &head);
        self.source(hit);
        self.indented(SOURCE_INDENT, &message(&hit.finding));
        self.replacement(SOURCE_INDENT, &hit.finding);
        self.trial(SOURCE_INDENT, &hit.finding, true);
    }

    /// What came of trying a finding. An answer that settles it is already part
    /// of the message, so it is only shown in full with `all`.
    fn trial(&mut self, indent: usize, finding: &Finding, all: bool) {
        let settled = || phrase::tried(finding).filter(|_| all);
        if let Some(text) = phrase::open(finding).or_else(settled) {
            self.indented(indent, &words(&text, DIM));
        }
    }

    fn replacement(&mut self, indent: usize, finding: &Finding) {
        if let Some(replacement) = phrase::replacement(finding) {
            let mut text = vec![word("use", DIM)];
            text.extend(words(replacement, DIM));
            let arrow = format!("{}→ ", " ".repeat(indent.min(self.width / 2)));
            self.put(&[(&arrow, DIM)], indent + 2, &text);
        }
    }
}

fn severity_color(severity: Severity) -> &'static str {
    match severity {
        Severity::Breaking => RED,
        Severity::Risky => YELLOW,
        Severity::Compatible => GREEN,
    }
}

/// The message of a finding with the affected word set apart.
fn message(finding: &Finding) -> Vec<Word> {
    let text = if finding.message.is_empty() { &finding.subject } else { &finding.message };
    let subject = clean(&finding.subject);
    // A set, because a hostile subject and message can both be very long.
    let subject: BTreeSet<&str> = subject.split(' ').collect();
    let mut words = words(text, PLAIN);
    for word in &mut words {
        let bare = word.text.trim_matches(phrase::PUNCTUATION);
        if subject.contains(bare) {
            word.sgr = BOLD;
        }
    }
    if finding.uncertain {
        words.push(word("(uncertain)", DIM));
    }
    words
}

pub(super) fn header(out: &mut Out, report: &Report) {
    let mut title = vec![word(phrase::program(report), BOLD)];
    if let Some(versions) = phrase::versions(report) {
        let mut versions = words(&versions, PLAIN);
        if let Some(first) = versions.first_mut() {
            first.gap = 2;
        }
        title.extend(versions);
    }
    out.put(&[], 2, &title);
}

/// One or two sentences on top where the groups below do not speak for
/// themselves.
fn verdict(out: &mut Out, report: &Report, scan: Option<&ScanReport>, all: bool) {
    let breaking = report.count(Severity::Breaking);
    let text = if report.findings.is_empty() {
        phrase::no_changes(report)
    } else if breaking == 0 && report.has_doubts() {
        "No breaking change found.".to_owned()
    } else if breaking == 0 && report.count(Severity::Risky) == 0 && !all {
        "No breaking or risky changes.".to_owned()
    } else {
        String::new()
    };
    if !text.is_empty() {
        out.gap();
        out.put(&[], 0, &words(&text, PLAIN));
        if breaking == 0 && report.has_doubts() {
            out.put(&[], 0, &words("This is not an all-clear: some help text could not be read.", YELLOW));
        }
    }
    let Some(scan) = scan else { return };
    if scan.hits.is_empty() {
        out.gap();
        let lost = scan.unresolved.len();
        if lost == 0 {
            out.put(&[], 0, &words("No script line is affected.", PLAIN));
        } else {
            let text = format!(
                "No affected script line found, but {} could not be followed.",
                phrase::plural(lost, "call")
            );
            out.put(&[], 0, &words(&text, YELLOW));
        }
    }
}

fn summary(out: &mut Out, scan: &ScanReport, all: bool) {
    let lines = phrase::lines(scan);
    let mut parts =
        vec![phrase::plural(scan.files as usize, "file"), phrase::plural(scan.calls as usize, "call")];
    if lines > 0 {
        parts.push(phrase::plural(lines, "affected line"));
    }
    let lost = scan.unresolved.len();
    if lost > 0 {
        parts.push(phrase::plural(lost, "unresolved call"));
    }
    // Each count is one word, so that no line ends between a number and its noun.
    let hint = lost > 0 && !all;
    let last = parts.len() - 1;
    let mut counts: Vec<Word> = parts
        .iter()
        .enumerate()
        .map(|(at, part)| word(&format!("{part}{}", if at < last || hint { "," } else { "" }), PLAIN))
        .collect();
    if hint {
        counts.extend(words("list them with --all", PLAIN));
    }
    out.gap();
    out.put(&[], 2, &counts);
    if all {
        for call in &scan.unresolved {
            out.indented(2, &[word(&format!("{}:{}", call.file, call.line), BOLD)]);
            out.indented(SOURCE_INDENT, &words(&call.text, PLAIN));
            out.indented(SOURCE_INDENT, &words(&call.reason, DIM));
        }
    }
}

/// The findings by severity, one row each, the command named once per run.
fn findings(out: &mut Out, report: &Report, scan: Option<&ScanReport>, all: bool) {
    let shown = |f: &&Finding| all || f.severity != Severity::Compatible;
    let listed: Vec<&Finding> = report.findings.iter().filter(shown).collect();
    let column = listed.iter().map(|f| width(&clean(&phrase::command(report, &f.command)))).max();
    // Beside the messages when there is room, else on a line of its own.
    let column = column.filter(|&c| c + 4 + MIN_MESSAGE <= out.width);

    if scan.is_some() && !listed.is_empty() {
        out.gap();
        out.put(&[], 0, &[word("Interface changes", BOLD)]);
    }
    for severity in [Severity::Breaking, Severity::Risky, Severity::Compatible] {
        let group: Vec<&&Finding> = listed.iter().filter(|f| f.severity == severity).collect();
        if group.is_empty() {
            continue;
        }
        out.gap();
        let mut count = word(&group.len().to_string(), PLAIN);
        count.gap = 2;
        let label = phrase::severity(severity).to_uppercase();
        out.put(&[], 2, &[word(&label, severity_color(severity)), count]);
        let mut above = None;
        for finding in group {
            let command = clean(&phrase::command(report, &finding.command));
            let new = above != Some(&finding.command);
            above = Some(&finding.command);
            let indent = match column {
                Some(column) => {
                    let name = if new { command.as_str() } else { "" };
                    let pad = " ".repeat(column - width(name) + 2);
                    out.put(&[("  ", PLAIN), (name, DIM), (&pad, PLAIN)], column + 4, &message(finding));
                    column + 4
                }
                None => {
                    if new {
                        out.indented(2, &words(&command, DIM));
                    }
                    out.indented(4, &message(finding));
                    4
                }
            };
            // A script hit above already says what to use.
            if !scan.is_some_and(|s| s.hits.iter().any(|h| h.finding == **finding)) {
                out.replacement(indent, finding);
                out.trial(indent, finding, all);
            }
        }
    }
    if listed.iter().any(|f| f.uncertain) {
        out.gap();
        out.put(&[], 2, &words("(uncertain): unread help text may explain it away.", DIM));
    }
    let hidden = report.findings.len() - listed.len();
    if hidden > 0 {
        out.gap();
        let them = if hidden == 1 { "it" } else { "them" };
        let text = format!("{} hidden, show {them} with --all", phrase::plural(hidden, "compatible change"));
        out.put(&[], 2, &words(&text, DIM));
    }
}

fn trials(out: &mut Out, report: &Report) {
    if let Some(counts) = phrase::trials(report) {
        out.gap();
        out.put(&[("tried with the new version", DIM), ("  ", PLAIN)], 2, &words(&counts, PLAIN));
    }
}

fn doubts(out: &mut Out, report: &Report, all: bool) {
    if !report.has_doubts() {
        return;
    }
    out.gap();
    out.put(&[], 0, &[word("NOT READ", YELLOW)]);
    let sides = [("old", &report.old), ("new", &report.new)];
    let label = |name: &str, side: &Side| match &side.version {
        Some(version) => clean(&format!("{name} {version}")),
        None => name.to_owned(),
    };
    let column = sides.iter().map(|(name, side)| width(&label(name, side))).max().unwrap_or(0);
    for (name, side) in sides {
        let label = label(name, side);
        let count = words(&phrase::unread(side), PLAIN);
        if column + 4 < out.width / 2 {
            let pad = " ".repeat(column - width(&label) + 2);
            out.put(&[("  ", PLAIN), (&label, PLAIN), (&pad, PLAIN)], column + 4, &count);
        } else {
            out.indented(2, &words(&label, PLAIN));
            out.indented(4, &count);
        }
    }
    if !all {
        out.indented(2, &words("show them with --all", DIM));
        return;
    }
    for (name, side) in sides {
        for doubt in &side.doubts {
            out.gap();
            let mut place = format!("{name}: {}", phrase::command(report, &doubt.command));
            match &doubt.what {
                DoubtKind::Unread { reason } => {
                    out.indented(2, &words(&place, BOLD));
                    let why = format!("its help page was not read: {reason}");
                    out.indented(SOURCE_INDENT, &words(&why, DIM));
                }
                DoubtKind::Line(line) => {
                    place.push_str(&format!(", help line {}", line.line));
                    out.indented(2, &words(&place, BOLD));
                    out.indented(SOURCE_INDENT, &words(&line.text, PLAIN));
                    out.indented(SOURCE_INDENT, &words(phrase::doubt(line.reason), DIM));
                }
            }
        }
    }
}

fn semver(out: &mut Out, report: &Report) {
    out.gap();
    let mut line = words("suggested bump", DIM);
    let mut value = word(phrase::bump(report.semver.suggested), BOLD);
    value.gap = 2;
    line.push(value);
    if let Some(actual) = report.semver.actual {
        let mut label = words("released as", DIM);
        let mut value = word(phrase::bump(actual), BOLD);
        value.gap = 2;
        if let Some(first) = label.first_mut() {
            first.gap = 4;
        }
        label.push(value);
        let length: usize = line.iter().chain(&label).map(|w| w.gap + width(&w.text)).sum();
        if length > out.width {
            out.put(&[], 2, &line);
            // Keeps the two values in one column.
            if let Some(value) = label.last_mut() {
                value.gap = 5;
            }
            line = label;
        } else {
            line.extend(label);
        }
    }
    out.put(&[], 2, &line);
    if let Some(warning) = phrase::understated(report) {
        out.put(&[], 0, &words(&warning, YELLOW));
    }
}
