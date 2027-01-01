//! The same content for GitHub and for reading as plain text.
//!
//! Text from programs and scripts is in a fenced block, in a code span, or goes
//! through [`prose`].

use super::super::clean::{clean, width};
use super::super::markdown::prose;
use super::super::phrase;
use super::entry::Entry;
use super::{Doc, Item};

pub(super) const MARKER: &str = "<!-- argbreak report -->\n";

pub(super) fn render(doc: &Doc) -> String {
    let mut out = String::from(MARKER);
    let versions = doc.versions.as_ref().map_or_else(String::new, |v| format!(" {}", prose(v)));
    out.push_str(&format!("# argbreak report: {}{versions}\n\n", prose(&doc.program)));
    header(&mut out, doc);
    index(&mut out, doc);
    for (number, item) in (1..).zip(&doc.items) {
        finding(&mut out, doc, number, item);
    }
    unresolved(&mut out, doc);
    doubts(&mut out, doc);
    out
}

fn header(out: &mut String, doc: &Doc) {
    out.push_str(&format!("**{}**\n\n", doc.verdict()));
    let [breaking, risky, compatible] = doc.counts;
    let lines = doc.scan.as_ref().map_or_else(|| "not scanned".to_owned(), |s| s.lines.to_string());
    out.push_str(&format!(
        "- breaking: {breaking}\n- risky: {risky}\n- compatible: {compatible}\n\
         - affected script lines: {lines}\n- suggested bump: {}\n",
        doc.bump
    ));
    if let Some(released) = doc.released {
        out.push_str(&format!("- released as: {released}\n"));
    }
    out.push('\n');
    for text in [&doc.understated, &doc.unchanged].into_iter().flatten() {
        out.push_str(&format!("**{}**\n\n", prose(text)));
    }
    out.push_str(&format!("{}\n\n{}\n", doc.searched(), doc.limits()));
}

fn index(out: &mut String, doc: &Doc) {
    if doc.items.is_empty() {
        out.push_str(&format!("\n{}\n", doc.compatible()));
        return;
    }
    out.push_str("\n## Findings\n\n");
    for (number, item) in (1..).zip(&doc.items) {
        let lines = match item.lines.len() {
            0 => String::new(),
            n => format!(" ({})", phrase::plural(n, "script line")),
        };
        out.push_str(&format!(
            "{number}. **{}** {}: {}{lines}\n",
            phrase::severity(item.severity),
            span(&item.command),
            prose(&item.sentence)
        ));
    }
    out.push_str(&format!("\n{}\n", doc.compatible()));
}

fn finding(out: &mut String, doc: &Doc, number: usize, item: &Item) {
    out.push_str(&format!(
        "\n## {number}. {}: {}\n\n{}.\n",
        phrase::severity(item.severity).to_uppercase(),
        span(&item.command),
        prose(&item.sentence)
    ));
    if item.uncertain {
        out.push_str("\n**Uncertain:** help text that could not be read may explain this away.\n");
    }
    if let Some(replacement) = &item.replacement {
        out.push_str(&format!("\nUse instead: {}\n", span(replacement)));
    }
    if !item.lines.is_empty() {
        out.push_str("\n### Affected script lines\n");
        for line in &item.lines {
            let [before, word, after] = [&line.before, &line.word, &line.after].map(|t| clean(t));
            let marks = format!("{}{}", " ".repeat(width(&before)), "^".repeat(width(&word).max(1)));
            out.push_str(&format!("\n{}\n\n", span(&line.place)));
            fence(out, &[format!("{before}{word}{after}"), marks]);
        }
    } else if doc.scan.is_some() {
        out.push_str("\nNo scanned script line uses this.\n");
    }
    out.push_str("\n### Help entry, as argbreak read it\n");
    for (title, entry) in [(&doc.old, &item.old), (&doc.new, &item.new)] {
        out.push_str(&format!("\n{}:\n\n", prose(title)));
        let lines = match entry {
            Entry::Shown { head, facts } => {
                let facts = facts.iter().map(|(name, value)| format!("    {name}: {value}"));
                std::iter::once(head.clone()).chain(facts).collect()
            }
            Entry::Absent(why) => vec![format!("({why})")],
        };
        fence(out, &lines);
    }
    if let Some(probe) = &item.probe {
        out.push_str(&format!("\n### Answer of the program\n\n{}\n", probe.answer));
        if !probe.detail.is_empty() {
            out.push('\n');
            fence(out, &probe.detail);
        }
    }
    out.push_str("\n### Reproduce with the new version\n\n");
    fence(out, std::slice::from_ref(&item.reproduce));
}

fn unresolved(out: &mut String, doc: &Doc) {
    let Some(scan) = doc.scan.as_ref().filter(|s| !s.unresolved.is_empty()) else { return };
    out.push_str("\n## Calls that could not be followed\n\nThey may or may not be affected.\n");
    for call in &scan.unresolved {
        out.push_str(&format!("\n{}: {}\n\n", span(&call.place), prose(&call.reason)));
        fence(out, std::slice::from_ref(&call.text));
    }
}

fn doubts(out: &mut String, doc: &Doc) {
    if doc.doubts.is_empty() {
        return;
    }
    out.push_str("\n## What could not be read\n\n");
    for doubt in &doc.doubts {
        let line = doubt.line.map_or_else(String::new, |l| format!(", help line {l}"));
        out.push_str(&format!(
            "- {} version, {}{line}: {}",
            doubt.version,
            span(&doubt.command),
            prose(&doubt.why)
        ));
        if !doubt.text.is_empty() {
            out.push_str(&format!(": {}", span(&doubt.text)));
        }
        out.push('\n');
    }
}

/// Backticks in a row, at most.
fn backticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

/// A code span outside a table. The fence is longer than any run inside.
fn span(text: &str) -> String {
    let text = clean(text);
    if text.is_empty() {
        return text;
    }
    let fence = "`".repeat(backticks(&text) + 1);
    let spaces = text.starts_with(' ') && text.ends_with(' ');
    let pad = if spaces || text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// A fenced block. It is marked as text so that `argbreak scan` does not take
/// the quoted lines of a report for calls.
fn fence(out: &mut String, lines: &[String]) {
    let lines: Vec<String> = lines.iter().map(|l| clean(l)).collect();
    let longest = lines.iter().map(|l| backticks(l)).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    out.push_str(&format!("{fence}text\n"));
    for line in lines {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str(&format!("{fence}\n"));
}
