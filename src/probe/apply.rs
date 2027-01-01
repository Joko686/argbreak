//! Writes the answers of the program into the report.

use crate::diff;
use crate::report::{Answer, Finding, Kind, Probe, Report, ScanReport, Severity};

/// Each answer comes with the finding as it was before.
pub fn apply(report: &mut Report, scan: Option<&mut ScanReport>, answers: Vec<(Finding, Probe)>) {
    let changed: Vec<(Finding, Finding)> = answers
        .into_iter()
        .map(|(before, probe)| {
            let after = judge(before.clone(), probe);
            (before, after)
        })
        .collect();
    let renew = |finding: &mut Finding| {
        if let Some((_, after)) = changed.iter().find(|(before, _)| before == finding) {
            finding.clone_from(after);
        }
    };
    report.findings.iter_mut().for_each(renew);
    if let Some(scan) = scan {
        scan.hits.iter_mut().for_each(|hit| renew(&mut hit.finding));
    }
    diff::settle(report);
}

fn judge(mut finding: Finding, probe: Probe) -> Finding {
    match probe.answer {
        // The script still runs. It should be changed before the spelling goes
        // for good, so the finding stays.
        Answer::Accepted => {
            finding.severity = finding.severity.max(Severity::Risky);
            finding.uncertain = false;
            finding.message = still_accepted(&finding);
        }
        // No unread line can explain this away any more.
        Answer::Rejected if finding.uncertain => {
            finding.severity = Severity::Breaking;
            finding.uncertain = false;
            if finding.kind == Kind::FlagRemoved {
                finding.message = with_scope(&finding, format!("{} was removed", finding.subject));
            }
        }
        Answer::Rejected | Answer::Unclear | Answer::NotTried => {}
    }
    finding.probe = Some(probe);
    finding
}

fn still_accepted(finding: &Finding) -> String {
    let Finding { subject, message, .. } = finding;
    let replacement = finding.replacement.as_deref().unwrap_or_default();
    let text = match finding.kind {
        Kind::FlagRenamed => format!("{subject} was renamed to {replacement}, but is still accepted"),
        Kind::FlagAliasRemoved => {
            format!("{subject} is no longer listed, but still accepted; {replacement} does the same")
        }
        Kind::CommandRemoved => format!("command {} is no longer listed, but still works", finding.command),
        Kind::CommandRenamed | Kind::CommandAliasRemoved => return format!("{message}, but still works"),
        Kind::ChoiceRemoved => {
            return message.replacen("no longer accepts", "no longer lists, but still accepts,", 1);
        }
        _ => format!("{subject} is no longer listed, but still accepted"),
    };
    with_scope(finding, text)
}

/// Keeps the count of subcommands that the message of a shared finding ends with.
fn with_scope(finding: &Finding, text: String) -> String {
    match finding.message.rfind(", also in ").and_then(|at| finding.message.get(at..)) {
        Some(scope) => text + scope,
        None => text,
    }
}
