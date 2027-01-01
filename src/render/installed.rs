//! Output of `argbreak installed`: one row per program, then the script lines of
//! those that an update would break.

use serde::Serialize;

use super::clean::{clean, width};
use super::report::Places;
use super::text::{self, BOLD, DIM, GREEN, Out, PLAIN, RED, Word, YELLOW, word, words};
use super::{Style, markdown, phrase};
use crate::installed::{Checked, Outcome, Used};
use crate::report::{Report, SCHEMA, ScanReport, Severity};

/// What is known about the update of one program, worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    Breaking,
    Risky,
    Failed,
    Unclear,
    Fine,
}

impl Verdict {
    fn label(self) -> &'static str {
        match self {
            Self::Breaking => "BREAKING",
            Self::Risky => "RISKY",
            Self::Failed => "FAILED",
            Self::Unclear => "UNCLEAR",
            Self::Fine => "OK",
        }
    }

    fn color(self) -> &'static str {
        match self {
            Self::Breaking | Self::Failed => RED,
            Self::Risky | Self::Unclear => YELLOW,
            Self::Fine => GREEN,
        }
    }
}

fn judge(checked: &Checked) -> (Verdict, String) {
    let (report, scan) = match &checked.outcome {
        Outcome::Compared { report, scan } => (report, scan),
        Outcome::Failed { error } => return (Verdict::Failed, format!("not compared: {error}")),
    };
    let has = |severity| scan.hits.iter().any(|h| h.finding.severity == severity);
    let affected = || phrase::plural(phrase::lines(scan), "affected line");
    if has(Severity::Breaking) {
        return (Verdict::Breaking, affected());
    }
    if has(Severity::Risky) {
        return (Verdict::Risky, affected());
    }
    match (report.has_doubts(), scan.unresolved.len()) {
        (false, 0) => {
            let calls = phrase::plural(scan.calls as usize, "call");
            (Verdict::Fine, format!("{calls}, no affected line"))
        }
        (true, 0) => (Verdict::Unclear, "no affected line found, but some help text was not read".to_owned()),
        (_, lost) => {
            let lost = phrase::plural(lost, "call");
            (Verdict::Unclear, format!("no affected line found, but {lost} could not be followed"))
        }
    }
}

fn versions(checked: &Checked) -> String {
    match &checked.outcome {
        Outcome::Compared { report, .. } => phrase::versions(report).unwrap_or_default(),
        Outcome::Failed { .. } => String::new(),
    }
}

/// The comparison of a program, if there is a line to show for it.
fn affected(checked: &Checked) -> Option<(&Report, &ScanReport)> {
    match &checked.outcome {
        Outcome::Compared { report, scan } if !scan.hits.is_empty() => Some((report, scan)),
        _ => None,
    }
}

pub fn text(programs: &[Checked], without_new: &[Used], style: Style) -> String {
    let mut out = Out::new(style);
    if programs.is_empty() {
        list(&mut out, without_new);
        return out.text;
    }
    let columns: Vec<(String, String)> =
        programs.iter().map(|c| (clean(&c.used.name), clean(&versions(c)))).collect();
    let names = columns.iter().map(|(name, _)| width(name)).max().unwrap_or(0);
    let numbers = columns.iter().map(|(_, version)| width(version)).max().unwrap_or(0);
    let labels = programs.iter().map(|c| judge(c).0.label().len()).max().unwrap_or(0);
    for (checked, (name, version)) in programs.iter().zip(&columns) {
        let (verdict, text) = judge(checked);
        let mut row = vec![word(name, BOLD)];
        let mut gap = names - width(name) + 2;
        if !version.is_empty() {
            row.push(word(version, PLAIN).after(gap));
            gap = 0;
        }
        if numbers > 0 {
            gap += numbers - width(version) + 2;
        }
        row.push(word(verdict.label(), verdict.color()).after(gap));
        let mut text = words(&text, PLAIN);
        if let Some(first) = text.first_mut() {
            first.gap = labels - verdict.label().len() + 2;
        }
        row.extend(text);
        out.put(&[], 2, &row);
    }
    for (report, scan) in programs.iter().filter_map(|checked| match &checked.outcome {
        Outcome::Compared { report, scan } => Some((report, scan)),
        Outcome::Failed { .. } => None,
    }) {
        if style.all {
            out.gap();
            out.text.push_str(&text::render(report, Some(scan), style));
        } else if !scan.hits.is_empty() {
            out.gap();
            text::header(&mut out, report);
            for hit in &scan.hits {
                out.gap();
                out.hit(hit);
            }
        }
    }
    if !without_new.is_empty() {
        out.gap();
        out.put(&[("no new version given for", DIM), ("  ", PLAIN)], 2, &names_with_calls(without_new));
    }
    if !style.all {
        out.gap();
        out.put(&[], 0, &words("show every change with --all", DIM));
    }
    out.text
}

/// What the scripts use, when there is nothing to compare it with yet.
fn list(out: &mut Out, used: &[Used]) {
    if used.is_empty() {
        out.put(&[], 0, &words("No installed program is called in these files.", PLAIN));
        return;
    }
    let calls = |used: &Used| phrase::plural(used.calls as usize, "call");
    let names = used.iter().map(|u| width(&clean(&u.name))).max().unwrap_or(0);
    let counts = used.iter().map(|u| calls(u).len()).max().unwrap_or(0);
    for program in used {
        let (name, calls) = (clean(&program.name), calls(program));
        let row = [
            word(&name, BOLD),
            word(&calls, PLAIN).after(names - width(&name) + 2),
            word(&program.installed.to_string_lossy(), DIM).after(counts - calls.len() + 2),
        ];
        out.put(&[], 2, &row);
    }
    out.gap();
    out.put(&[], 0, &words("compare them with their new versions with --new", DIM));
}

fn names_with_calls(used: &[Used]) -> Vec<Word> {
    let last = used.len().saturating_sub(1);
    used.iter()
        .enumerate()
        .map(|(at, u)| {
            let calls = phrase::plural(u.calls as usize, "call");
            word(&format!("{} ({calls}){}", u.name, if at < last { "," } else { "" }), PLAIN)
        })
        .collect()
}

/// For a pull request or an issue, so without the directories of this machine.
pub fn markdown(programs: &[Checked], without_new: &[Used], places: &Places) -> String {
    let broken = programs.iter().filter(|c| judge(c).0 == Verdict::Breaking).count();
    let title = match (programs.len(), broken) {
        (0, _) => "Programs that scripts use".to_owned(),
        (1, 0) => "1 update checked, no breaking line found".to_owned(),
        (1, _) => "1 update checked, it breaks script lines".to_owned(),
        (all, 0) => format!("{all} updates checked, no breaking line found"),
        (all, broken) => format!("{broken} of {all} updates break script lines"),
    };
    let rows = programs
        .iter()
        .map(|checked| {
            let (verdict, text) = judge(checked);
            markdown::row(&[
                markdown::code(&markdown::cap(&checked.used.name, markdown::NAME)),
                markdown::prose(&markdown::cap(&versions(checked), markdown::NAME)),
                format!("**{}**", verdict.label().to_lowercase()),
                markdown::prose(&markdown::cap(&places.scrub(&text), markdown::CELL)),
            ])
        })
        .collect();
    let mut sections = vec![markdown::Section::open("Result", &["Program", "Versions", "", ""], rows)];
    for (report, scan) in programs.iter().filter_map(affected) {
        let title = format!("Affected lines: {}", markdown::code(phrase::program(report)));
        sections.push(markdown::hits(&title, scan));
    }
    let rows = without_new
        .iter()
        .map(|used| {
            let name = markdown::code(&markdown::cap(&used.name, markdown::NAME));
            markdown::row(&[name, used.calls.to_string()])
        })
        .collect();
    sections.push(markdown::Section::open("No new version given", &["Program", "Calls"], rows));
    markdown::assemble_filled(format!("## {title}\n"), sections)
}

#[derive(Serialize)]
struct Json<'a> {
    schema: u32,
    programs: &'a [Checked],
    without_new: &'a [Used],
}

pub fn json(programs: &[Checked], without_new: &[Used]) -> Result<String, String> {
    super::pretty(&Json { schema: SCHEMA, programs, without_new })
}
