//! Wording that the terminal and the Markdown output share.

use crate::model::Doubt;
use crate::report::{Answer, Bump, DoubtKind, Finding, Kind, Report, ScanReport, Severity, Side};

pub fn plural(count: usize, one: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {one}{s}")
}

/// Name of the program as scripts know it.
pub fn program(report: &Report) -> &str {
    [&report.old.name, &report.new.name].into_iter().find(|n| !n.is_empty()).map_or("program", String::as_str)
}

/// `old → new`, or nothing when neither version is known.
pub fn versions(report: &Report) -> Option<String> {
    match (&report.old.version, &report.new.version) {
        (None, None) => None,
        (old, new) => Some(format!(
            "{} → {}",
            old.as_deref().unwrap_or("old version"),
            new.as_deref().unwrap_or("new version")
        )),
    }
}

/// Affected source lines, counted once however many words in them are hit.
pub fn lines(scan: &ScanReport) -> usize {
    let mut lines: Vec<(&str, u32)> = scan.hits.iter().map(|h| (h.file.as_str(), h.line)).collect();
    lines.dedup();
    lines.len()
}

/// The command as a script would type it.
pub fn command(report: &Report, path: &str) -> String {
    let program = program(report);
    if path.is_empty() { program.to_owned() } else { format!("{program} {path}") }
}

/// The replacement to suggest, unless the message already says so.
pub fn replacement(finding: &Finding) -> Option<&str> {
    let replacement = finding.replacement.as_deref().filter(|r| !r.is_empty())?;
    // A flag that changed its meaning is named in the message without advice.
    let advises = matches!(finding.kind, Kind::CommandRenamed | Kind::FlagRenamed | Kind::FlagAliasRemoved);
    let said = finding.message.split_whitespace().any(|word| word.trim_matches(PUNCTUATION) == replacement);
    (!(advises && said)).then_some(replacement)
}

/// Why trying a finding left it open.
pub fn open(finding: &Finding) -> Option<String> {
    let probe = finding.probe.as_ref()?;
    let detail = probe.detail.as_deref().unwrap_or("no reason given");
    match probe.answer {
        Answer::Unclear => Some(format!("tried, but the answer is unclear: {detail}")),
        Answer::NotTried => Some(format!("not tried: {detail}")),
        Answer::Accepted | Answer::Rejected => None,
    }
}

/// The command line that was tried and what the program said.
pub fn tried(finding: &Finding) -> Option<String> {
    let probe = finding.probe.as_ref()?;
    let command = probe.command.as_deref()?;
    let detail = match (&probe.detail, probe.answer) {
        (Some(detail), _) => detail,
        (None, Answer::Accepted) => "prints its help without a complaint",
        (None, _) => "no message",
    };
    Some(format!("tried {command} → {detail}"))
}

/// How the trials went, if there were any.
pub fn trials(report: &Report) -> Option<String> {
    let count = |answer| {
        report.findings.iter().filter(|f| f.probe.as_ref().is_some_and(|p| p.answer == answer)).count()
    };
    let parts: Vec<String> = [
        (Answer::Rejected, "rejected"),
        (Answer::Accepted, "still accepted"),
        (Answer::Unclear, "unclear"),
        (Answer::NotTried, "not tried"),
    ]
    .into_iter()
    .map(|(answer, what)| (count(answer), what))
    .filter(|&(count, _)| count > 0)
    .map(|(count, what)| format!("{count} {what}"))
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// What can cling to a word in a sentence.
pub const PUNCTUATION: [char; 8] = [',', '.', ';', ':', '(', ')', '\'', '"'];

pub fn severity(severity: Severity) -> &'static str {
    match severity {
        Severity::Breaking => "breaking",
        Severity::Risky => "risky",
        Severity::Compatible => "compatible",
    }
}

pub fn bump(bump: Bump) -> &'static str {
    match bump {
        Bump::Patch => "patch",
        Bump::Minor => "minor",
        Bump::Major => "major",
    }
}

/// Set when the version numbers promise less change than there is.
pub fn understated(report: &Report) -> Option<String> {
    let needed = report.semver.suggested;
    let actual = report.semver.actual.filter(|&actual| actual < needed)?;
    Some(format!(
        "The release claims a {} bump, but these changes need a {} one.",
        bump(actual),
        bump(needed)
    ))
}

/// How much of one side could not be read.
pub fn unread(side: &Side) -> String {
    let lines = side.doubts.iter().filter(|d| matches!(d.what, DoubtKind::Line(_))).count();
    let commands = side.doubts.len().saturating_sub(lines);
    let parts: Vec<String> = [(lines, "help line"), (commands, "command")]
        .into_iter()
        .filter(|&(count, _)| count > 0)
        .map(|(count, what)| plural(count, what))
        .collect();
    if parts.is_empty() { "nothing".to_owned() } else { parts.join(", ") }
}

pub fn doubt(doubt: Doubt) -> &'static str {
    match doubt {
        Doubt::UnreadableFlag => "starts like a flag, but its spelling could not be read",
        Doubt::UnreadableRow => "sits in a list of commands or arguments, but is not a readable entry",
        Doubt::UnlistedFlag => "the text mentions a flag that no list contains",
        Doubt::ConflictingFlag => "two entries claim the same flag with different meanings",
        Doubt::Truncated => "the help output was cut off at the size limit",
    }
}

/// The line for a comparison without findings.
pub fn no_changes(report: &Report) -> String {
    format!(
        "No interface changes found in {} and {}.",
        plural(report.old.commands as usize, "command"),
        plural(report.old.flags as usize, "flag")
    )
}
