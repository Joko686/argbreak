//! Compares two interfaces and judges every difference.
//!
//! The view is always that of an existing script: a change matters by what it
//! does to command lines that worked before.

mod args;
mod commands;
mod flags;
mod semver;
mod similar;

use std::collections::BTreeSet;

use crate::model::{Command, Doubt, Interface, Status};
use crate::parse::generic::mentioned_flags;
use crate::report::{CommandDoubt, DoubtKind, Finding, Kind, Report, SCHEMA, Severity, Side};

pub(crate) use args::partners as matching_args;

/// Compares two versions of a program.
pub fn compare(old: &Interface, new: &Interface) -> Report {
    let mut findings = Vec::new();
    let pairs = commands::compare(old, new, &mut findings);
    for pair in &pairs {
        let (Some(before), Some(after)) = (old.commands.get(pair.old), new.commands.get(pair.new)) else {
            continue;
        };
        if !before.is_read() || !after.is_read() {
            continue;
        }
        let from = findings.len();
        flags::compare(old, new, pair, before, after, &mut findings);
        args::compare(pair.old, before, after, &mut findings);
        // Another layout means another parser. Small differences may come from
        // how the page is read instead of from the program.
        if before.dialect != after.dialect {
            for finding in findings.iter_mut().skip(from) {
                finding.uncertain |=
                    !matches!(finding.kind, Kind::FlagAdded | Kind::FlagRemoved | Kind::FlagRenamed);
            }
        }
    }
    // Help pages are vague about arguments. When the program changed how it
    // prints them, `[FILE]...` and `<FILE>` may mean the same.
    let relaid = pairs.iter().any(|pair| {
        let layout = |tool: &Interface, path: &str| tool.commands.get(path).map(|c| c.dialect);
        layout(old, pair.old) != layout(new, pair.new)
    });
    let vague = [Kind::ArgRequired, Kind::ArgSingle, Kind::ArgRemoved];
    let findings = findings.into_iter().map(|f| {
        let doubt = relaid && vague.contains(&f.kind);
        f.doubt_if(doubt)
    });
    let findings = findings.collect();
    let semver = semver::judge(&[], None, None);
    let findings = collapse(findings, old);
    let mut report = Report { schema: SCHEMA, old: side(old), new: side(new), findings, semver };
    settle(&mut report);
    report
}

/// Sorts the findings and derives what depends on them. Needed again after a
/// finding was changed.
pub fn settle(report: &mut Report) {
    report.findings.sort_by(|a, b| key(a).cmp(&key(b)));
    report.findings.dedup();
    let (old, new) = (report.old.version.as_deref(), report.new.version.as_deref());
    report.semver = semver::judge(&report.findings, old, new);
}

fn key(f: &Finding) -> (Severity, &str, &str, Kind, &str) {
    (f.severity, &f.command, &f.subject, f.kind, &f.message)
}

/// A command of the old version and the one that took its place.
struct Pair<'a> {
    old: &'a str,
    new: &'a str,
}

/// Starts a finding. The builders below fill in the rest.
fn finding(
    severity: Severity,
    kind: Kind,
    command: &str,
    subject: impl Into<String>,
    message: impl Into<String>,
) -> Finding {
    Finding {
        severity,
        kind,
        command: command.to_owned(),
        subject: subject.into(),
        message: message.into(),
        before: None,
        after: None,
        replacement: None,
        uncertain: false,
        probe: None,
    }
}

impl Finding {
    fn change(mut self, before: impl Into<String>, after: impl Into<String>) -> Self {
        self.before = Some(before.into()).filter(|s: &String| !s.is_empty());
        self.after = Some(after.into()).filter(|s: &String| !s.is_empty());
        self
    }

    /// Lowers a claim that unread help text may explain away.
    fn doubt_if(mut self, doubt: bool) -> Self {
        if doubt {
            self.uncertain = true;
            self.severity = self.severity.max(Severity::Risky);
        }
        self
    }
}

/// Whether a line that could not be read may contain `name`.
fn may_contain(page: &Command, name: &str) -> bool {
    page.uncertain.iter().any(|u| {
        let words = u.text.split(|c: char| c.is_whitespace() || ",|/=[]<>(){}'\"`".contains(c));
        u.reason == Doubt::Truncated
            || mentioned_flags(&u.text).iter().any(|m| m == name)
            || words.into_iter().any(|w| w == name)
    })
}

/// Many programs print the options of a parent on every page below it. A change
/// that shows up on a command and on one above it is one change.
fn collapse(findings: Vec<Finding>, old: &Interface) -> Vec<Finding> {
    type Change = (Severity, Kind, String, String, Option<String>, Option<String>, Option<String>);
    let change = |f: &Finding| -> Change {
        let f = f.clone();
        (f.severity, f.kind, f.subject, f.message, f.before, f.after, f.replacement)
    };
    let about_flags = |f: &Finding| (Kind::FlagRemoved..=Kind::ChoicesLifted).contains(&f.kind);
    let known: BTreeSet<(String, Change)> =
        findings.iter().filter(|f| about_flags(f)).map(|f| (f.command.clone(), change(f))).collect();
    let mut below = std::collections::BTreeMap::new();
    let mut kept: Vec<Finding> = Vec::new();
    for finding in findings {
        let top = about_flags(&finding)
            .then(|| {
                let change = change(&finding);
                let mut above = commands::above(&finding.command).into_iter().rev();
                above.find(|path| known.contains(&((*path).to_owned(), change.clone()))).map(str::to_owned)
            })
            .flatten();
        match top {
            Some(top) => *below.entry((top, change(&finding))).or_insert(0u32) += 1,
            None => kept.push(finding),
        }
    }
    for finding in &mut kept {
        if let Some(count) = below.get(&(finding.command.clone(), change(finding))) {
            let all = old.commands.keys().filter(|k| commands::is_below(k, &finding.command)).count();
            let plural = if *count == 1 { "" } else { "s" };
            let scope = if usize::try_from(*count).is_ok_and(|n| n >= all && n > 1) {
                format!("all {count} subcommands")
            } else {
                format!("{count} subcommand{plural}")
            };
            finding.message = format!("{}, also in {scope}", finding.message);
        }
    }
    kept
}

fn side(tool: &Interface) -> Side {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut doubts = Vec::new();
    for (path, command) in &tool.commands {
        if let Status::Unread(reason) = &command.status {
            let what = DoubtKind::Unread { reason: reason.clone() };
            doubts.push(CommandDoubt { command: path.clone(), what });
        }
        let lines = command.uncertain.iter().cloned().map(DoubtKind::Line);
        doubts.extend(lines.map(|what| CommandDoubt { command: path.clone(), what }));
    }
    Side {
        name: tool.name.clone(),
        version: tool.version.clone(),
        commands: count(tool.commands.len()),
        flags: count(tool.commands.values().map(|c| c.flags.len()).sum()),
        lines: tool.lines(),
        doubts,
    }
}
