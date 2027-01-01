//! The failure report: one document per comparison that can be attached to an
//! issue or sent to a colleague.
//!
//! [`Doc`] collects what the page says, and `html` and `markdown` only set it.
//! All text is shortened and freed of personal paths here, so that neither
//! writer can forget it. Escaping is left to the writers.

mod entry;
mod html;
mod markdown;
mod paths;

use std::path::Path;

use super::phrase;
use crate::model::Interface;
use crate::report::{Answer, DoubtKind, Finding, Hit, Kind, Report, ScanReport, Severity};
use entry::Entry;
pub use paths::Places;

/// Most characters of one sentence, name or reason.
const TEXT: usize = 600;
/// Most characters of a source line, kept around the marked word.
const SOURCE: usize = 240;
/// Most lines of what a program answered.
const DETAIL: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Html,
    Markdown,
}

impl Format {
    /// The format that the ending of `path` asks for.
    pub fn of(path: &Path) -> Option<Self> {
        let ending = path.extension()?.to_str()?.to_ascii_lowercase();
        match ending.as_str() {
            "html" | "htm" => Some(Self::Html),
            "md" | "markdown" => Some(Self::Markdown),
            _ => None,
        }
    }
}

/// How the help of a command was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelpCall {
    /// `tool sub --help`
    Flag(Vec<String>),
    /// `tool help sub`
    Command,
}

/// Everything a report is made from.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    pub report: &'a Report,
    pub scan: Option<&'a ScanReport>,
    pub old: &'a Interface,
    pub new: &'a Interface,
    pub help: &'a HelpCall,
    pub places: &'a Places,
}

/// The same input gives the same bytes: nothing here depends on the time, the
/// machine or a hash order.
pub fn render(format: Format, input: Input<'_>) -> String {
    let doc = Doc::new(input);
    match format {
        Format::Html => html::render(&doc),
        Format::Markdown => markdown::render(&doc),
    }
}

/// Whether `text` starts like a report, which may be written over.
pub fn is_report(text: &str) -> bool {
    text.starts_with(markdown::MARKER) || text.starts_with(html::MARKER)
}

struct Doc {
    program: String,
    versions: Option<String>,
    old: String,
    new: String,
    /// Breaking, risky and compatible changes.
    counts: [usize; 3],
    bump: &'static str,
    released: Option<&'static str>,
    understated: Option<String>,
    /// Set when there is no finding at all.
    unchanged: Option<String>,
    scan: Option<Scanned>,
    /// Breaking and risky. Those that hit a script line come first.
    items: Vec<Item>,
    /// How much of the old and the new version was not read.
    unread: [String; 2],
    doubts: Vec<Doubted>,
}

struct Scanned {
    files: u32,
    calls: u32,
    /// Affected lines over all findings.
    lines: usize,
    unresolved: Vec<Call>,
}

struct Call {
    place: String,
    text: String,
    reason: String,
}

struct Item {
    severity: Severity,
    command: String,
    sentence: String,
    uncertain: bool,
    lines: Vec<Line>,
    old: Entry,
    new: Entry,
    replacement: Option<String>,
    probe: Option<Answered>,
    reproduce: String,
}

/// A script line, split around the word that the finding is about.
struct Line {
    place: String,
    before: String,
    word: String,
    after: String,
}

struct Answered {
    answer: &'static str,
    detail: Vec<String>,
}

struct Doubted {
    version: &'static str,
    command: String,
    line: Option<u32>,
    text: String,
    why: String,
}

impl Doc {
    fn new(input: Input<'_>) -> Self {
        let Input { report, scan, places, .. } = input;
        let short = |text: &str| cap(&places.scrub(text), TEXT);
        let items = items(input);
        let count = |severity| items.iter().filter(|i| i.severity == severity).count();
        let counts = [count(Severity::Breaking), count(Severity::Risky), report.count(Severity::Compatible)];
        let side = |version: &Option<String>, name: &str| {
            version.as_deref().map_or_else(|| name.to_owned(), |v| format!("{name} {}", short(v)))
        };
        let scanned = scan.map(|scan| {
            let mut lines: Vec<(&str, u32)> = scan.hits.iter().map(|h| (h.file.as_str(), h.line)).collect();
            lines.sort_unstable();
            lines.dedup();
            let unresolved = scan
                .unresolved
                .iter()
                .map(|call| Call {
                    place: place(places, &call.file, call.line),
                    text: cap(&places.scrub(call.text.trim()), SOURCE),
                    reason: short(&call.reason),
                })
                .collect();
            Scanned { files: scan.files, calls: scan.calls, lines: lines.len(), unresolved }
        });
        let doubts = [("old", &report.old), ("new", &report.new)]
            .into_iter()
            .flat_map(|(version, side)| side.doubts.iter().map(move |doubt| (version, doubt)))
            .map(|(version, doubt)| {
                let command = short(&phrase::command(report, &doubt.command));
                match &doubt.what {
                    DoubtKind::Unread { reason } => Doubted {
                        version,
                        command,
                        line: None,
                        text: String::new(),
                        why: format!("help page not read: {}", short(reason)),
                    },
                    DoubtKind::Line(line) => Doubted {
                        version,
                        command,
                        line: Some(line.line),
                        text: cap(&places.scrub(line.text.trim()), SOURCE),
                        why: phrase::doubt(line.reason).to_owned(),
                    },
                }
            })
            .collect();
        Self {
            program: short(phrase::program(report)),
            versions: phrase::versions(report).map(|v| short(&v)),
            old: side(&report.old.version, "old version"),
            new: side(&report.new.version, "new version"),
            counts,
            bump: phrase::bump(report.semver.suggested),
            released: report.semver.actual.map(phrase::bump),
            understated: phrase::understated(report),
            unchanged: report.findings.is_empty().then(|| phrase::no_changes(report)),
            scan: scanned,
            items,
            unread: [phrase::unread(&report.old), phrase::unread(&report.new)],
            doubts,
        }
    }

    /// Whether part of a version or of a script could not be read.
    fn unclear(&self) -> bool {
        !self.doubts.is_empty() || self.scan.as_ref().is_some_and(|s| !s.unresolved.is_empty())
    }

    /// One line that cannot be taken for more than was checked.
    fn verdict(&self) -> String {
        let [breaking, risky, _] = self.counts;
        let mut verdict = match (breaking, risky) {
            (0, 0) if self.unclear() => {
                "No breaking change found, but not everything could be read".to_owned()
            }
            (0, 0) => "No breaking or risky change found".to_owned(),
            (0, _) => format!("{}, nothing breaking", phrase::plural(risky, "risky change")),
            (_, 0) => phrase::plural(breaking, "breaking change"),
            _ => format!("{}, {risky} risky", phrase::plural(breaking, "breaking change")),
        };
        if let Some(scan) = self.scan.as_ref().filter(|s| s.lines > 0) {
            verdict.push_str(&format!(", {} affected", phrase::plural(scan.lines, "script line")));
        }
        verdict
    }

    /// What was searched, or that nothing was.
    fn searched(&self) -> String {
        let Some(scan) = &self.scan else {
            return "No script was scanned, so this report cannot say which of your lines are affected. \
                    Run argbreak scan for that."
                .to_owned();
        };
        let found = if scan.lines == 0 { "No script line is affected. " } else { "" };
        let lost = match scan.unresolved.len() {
            0 => String::new(),
            n => format!(", {n} could not be followed"),
        };
        format!(
            "{found}Searched {} with {}{lost}.",
            phrase::plural(scan.files as usize, "file"),
            phrase::plural(scan.calls as usize, "call")
        )
    }

    fn limits(&self) -> String {
        format!(
            "Help that could not be read. Old version: {}. New version: {}. argbreak compares help \
             texts, so a change that the help does not show is not here. This page is not an all-clear.",
            self.unread[0], self.unread[1]
        )
    }

    /// `compatible` changes are only counted.
    fn compatible(&self) -> String {
        let count = self.counts[2];
        format!("{} not listed here.", phrase::plural(count, "compatible change"))
    }
}

/// `--probe` may fill in the answer on one copy of a finding only.
fn same(a: &Finding, b: &Finding) -> bool {
    (a.severity, a.kind, &a.command, &a.subject, &a.message)
        == (b.severity, b.kind, &b.command, &b.subject, &b.message)
}

fn items(input: Input<'_>) -> Vec<Item> {
    let hits: &[Hit] = input.scan.map_or(&[], |s| &s.hits);
    let mut findings: Vec<&Finding> =
        input.report.findings.iter().filter(|f| f.severity != Severity::Compatible).collect();
    // The scanner has findings of its own, such as a shortened flag.
    for hit in hits {
        let finding = &hit.finding;
        if finding.severity != Severity::Compatible && !findings.iter().any(|f| same(f, finding)) {
            findings.push(finding);
        }
    }
    let mut items: Vec<Item> = findings.into_iter().map(|f| item(input, f, hits)).collect();
    items.sort_by_key(|item| (item.lines.is_empty(), item.severity));
    items
}

fn item(input: Input<'_>, finding: &Finding, hits: &[Hit]) -> Item {
    let Input { report, places, .. } = input;
    let short = |text: &str| cap(&places.scrub(text), TEXT);
    let mine: Vec<&Hit> = hits.iter().filter(|h| same(&h.finding, finding)).collect();
    let probe = finding.probe.as_ref().or_else(|| mine.iter().find_map(|h| h.finding.probe.as_ref()));
    let mut lines: Vec<Line> = mine.iter().map(|hit| line(places, hit)).collect();
    lines.dedup_by(|a, b| (&a.place, &a.before, &a.word) == (&b.place, &b.before, &b.word));
    let path = entry::new_path(report, input.new, &finding.command);
    // A command that is gone is asked for by the name that scripts use.
    let asked = match finding.kind {
        Kind::CommandRemoved | Kind::CommandRenamed | Kind::CommandAliasRemoved => &finding.command,
        _ => &path,
    };
    let reproduce = probe.and_then(|p| p.command.clone());
    let reproduce = reproduce.unwrap_or_else(|| help_call(report, input.help, asked));
    let sentence = if finding.message.is_empty() { &finding.subject } else { &finding.message };
    let (old, new) = entry::entries(input, finding, &path);
    Item {
        severity: finding.severity,
        command: short(&phrase::command(report, &finding.command)),
        sentence: short(sentence),
        uncertain: finding.uncertain,
        lines,
        old,
        new,
        replacement: finding.replacement.as_deref().filter(|r| !r.is_empty()).map(short),
        probe: probe.map(|probe| Answered {
            answer: match probe.answer {
                Answer::Accepted => "accepted: the new version still reads the old spelling",
                Answer::Rejected => "rejected: the new version stops or no longer knows it",
                Answer::Unclear => "unclear: the answer can mean either",
                Answer::NotTried => "not tried",
            },
            detail: probe.detail.iter().flat_map(|d| d.lines()).take(DETAIL).map(short).collect(),
        }),
        reproduce: short(&reproduce),
    }
}

/// The help call for `path`. Names come from help text and end up in a shell
/// when someone copies the line, so anything unusual is quoted.
fn help_call(report: &Report, help: &HelpCall, path: &str) -> String {
    let mut words = vec![word(phrase::program(report))];
    let path = path.split_whitespace().map(word);
    match help {
        HelpCall::Flag(flag) => {
            words.extend(path);
            words.extend(flag.iter().map(|f| word(f)));
        }
        HelpCall::Command => {
            words.push("help".to_owned());
            words.extend(path);
        }
    }
    words.join(" ")
}

fn word(text: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_.:/@+=?,".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

fn place(places: &Places, file: &str, line: u32) -> String {
    let file = places.file(file);
    // The end of a long path says more than its start.
    let skip = file.chars().count().saturating_sub(TEXT);
    let mark = if skip > 0 { "…" } else { "" };
    let file: String = file.chars().skip(skip).collect();
    format!("{mark}{file}:{line}")
}

fn line(places: &Places, hit: &Hit) -> Line {
    let length = hit.text.chars().count();
    let at = (hit.column as usize).saturating_sub(1).min(length);
    let width = (hit.width as usize).min(SOURCE);
    let from = at.saturating_sub(SOURCE / 2);
    let take = |from: usize, most: usize| hit.text.chars().skip(from).take(most).collect::<String>();
    let mut before = places.scrub(&take(from, at - from));
    if from > 0 {
        before.insert(0, '…');
    }
    let word = places.scrub(&take(at, width));
    let mut after = places.scrub(&take(at + width, SOURCE / 2));
    if length > at + width + SOURCE / 2 {
        after.push('…');
    }
    let before = before.trim_start().to_owned();
    Line { place: place(places, &hit.file, hit.line), before, word, after: after.trim_end().to_owned() }
}

fn cap(text: &str, most: usize) -> String {
    let mut short: String = text.chars().take(most).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}
