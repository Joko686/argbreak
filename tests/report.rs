//! The HTML and Markdown reports: what they say, hostile text, and no personal
//! paths.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Output};

use argbreak::diff;
use argbreak::model::{Command, Flag, Interface, Status, Takes};
use argbreak::render::report::{self, Format, HelpCall, Input, Places};
use argbreak::report::{Answer, Finding, Hit, Kind, Probe, Report, ScanReport, Unresolved};
use common::Pages;

const FORMATS: [Format; 2] = [Format::Html, Format::Markdown];

fn flag(names: &[&str], description: &str) -> Flag {
    Flag {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        description: description.to_owned(),
        ..Flag::default()
    }
}

fn tool(version: &str, commands: Vec<(&str, Command)>) -> Interface {
    let mut tool = Interface::new("gizmo");
    tool.version = Some(version.to_owned());
    tool.commands = commands.into_iter().map(|(path, c)| (path.to_owned(), c)).collect();
    tool
}

fn page(flags: Vec<Flag>) -> Command {
    Command { flags, ..Command::default() }
}

fn versions() -> (Interface, Interface) {
    let mut style = flag(&["--style"], "How to print [default: long]");
    style.takes = Takes::Value;
    style.value_name = Some("STYLE".into());
    style.default = Some("long".into());
    let mut short = style.clone();
    short.default = Some("short".into());
    let old = tool(
        "1.0.0",
        vec![
            ("", page(vec![])),
            ("deploy", page(vec![flag(&["-f", "--force"], "Deploy even if dirty"), style])),
            ("wipe", Command { summary: "Delete everything".into(), ..Command::default() }),
        ],
    );
    let new = tool(
        "2.0.0",
        vec![
            ("", page(vec![])),
            ("deploy", page(vec![flag(&["--yes"], "Answer every question with yes"), short])),
        ],
    );
    (old, new)
}

fn of(report: &Report, kind: Kind) -> &Finding {
    report.findings.iter().find(|f| f.kind == kind).unwrap()
}

fn hit(file: &str, text: &str, word: &str, finding: &Finding) -> Hit {
    let column = text.find(word).map_or(1, |at| text[..at].chars().count() + 1);
    Hit {
        file: file.to_owned(),
        line: 7,
        column: u32::try_from(column).unwrap(),
        width: u32::try_from(word.chars().count()).unwrap(),
        text: text.to_owned(),
        finding: finding.clone(),
    }
}

fn places() -> Places {
    Places::new(Some(Path::new("/home/ann/app")), Some(Path::new("/home/ann")))
}

fn render(
    format: Format,
    report: &Report,
    scan: Option<&ScanReport>,
    old: &Interface,
    new: &Interface,
) -> String {
    let help = HelpCall::Flag(vec!["--help".into()]);
    let places = places();
    report::render(format, Input { report, scan, old, new, help: &help, places: &places })
}

fn has(page: &str, parts: &[&str]) {
    for part in parts {
        assert!(page.contains(part), "missing {part:?} in\n{page}");
    }
}

#[test]
fn a_finding_shows_the_line_both_entries_and_how_to_try_it() {
    let (old, new) = versions();
    let report = diff::compare(&old, &new);
    let removed = of(&report, Kind::FlagRemoved);
    let scan = ScanReport {
        files: 1,
        calls: 2,
        hits: vec![hit("ci/run.sh", "gizmo deploy --force", "--force", removed)],
        unresolved: vec![Unresolved {
            file: "ci/run.sh".into(),
            line: 9,
            text: "gizmo $ARGS".into(),
            reason: "the arguments come from a variable".into(),
        }],
    };
    for format in FORMATS {
        let page = render(format, &report, Some(&scan), &old, &new);
        has(
            &page,
            &[
                "gizmo deploy",
                "was removed",
                "ci/run.sh:7",
                "Deploy even if dirty",
                "not listed",
                "gizmo deploy --help",
                "command wipe was removed",
                "Delete everything",
                "default: long",
                "the arguments come from a variable",
                "not an all-clear",
                "1.0.0",
                "2.0.0",
            ],
        );
        // The finding with a script line comes before the others.
        assert!(page.find("Deploy even if dirty") < page.find("Delete everything"), "{page}");
    }
    let html = render(Format::Html, &report, Some(&scan), &old, &new);
    has(&html, &["<mark>--force</mark>", "href=\"#f1\"", "id=\"f1\"", "prefers-color-scheme"]);
    for outside in ["<script", "<link", "<img", "http://", "https://", "@import", "url("] {
        assert!(!html.contains(outside), "{outside}");
    }
    let markdown = render(Format::Markdown, &report, Some(&scan), &old, &new);
    has(&markdown, &["gizmo deploy --force\n             ^^^^^^^\n", "    default: long"]);
}

#[test]
fn without_a_scan_the_page_says_so() {
    let (old, new) = versions();
    let report = diff::compare(&old, &new);
    for format in FORMATS {
        has(&render(format, &report, None, &old, &new), &["No script was scanned"]);
    }
}

#[test]
fn a_renamed_flag_shows_its_replacement() {
    let old = tool("1", vec![("", page(vec![flag(&["--colour"], "Colour the output")]))]);
    let new = tool("2", vec![("", page(vec![flag(&["--color"], "Colour the output")]))]);
    let report = diff::compare(&old, &new);
    assert_eq!(report.findings[0].kind, Kind::FlagRenamed);
    let markdown = render(Format::Markdown, &report, None, &old, &new);
    has(&markdown, &["Use instead: `--color`", "```text\n--colour\n", "```text\n--color\n"]);
}

#[test]
fn a_renamed_command_is_found_in_the_new_version() {
    let sub = |flags| Command { summary: "List the remote servers".into(), ..page(flags) };
    let old = tool("1", vec![("", page(vec![])), ("remotes", sub(vec![flag(&["--all"], "All of them")]))]);
    let new = tool("2", vec![("", page(vec![])), ("remote", sub(vec![]))]);
    let report = diff::compare(&old, &new);
    let markdown = render(Format::Markdown, &report, None, &old, &new);
    has(
        &markdown,
        &["gizmo remotes\n    description", "gizmo remote\n    description", "gizmo remote --help"],
    );
}

#[test]
fn the_answer_of_the_program_is_shown() {
    let (old, new) = versions();
    let mut report = diff::compare(&old, &new);
    let finding = report.findings.iter_mut().find(|f| f.kind == Kind::FlagRemoved).unwrap();
    finding.probe = Some(Probe {
        answer: Answer::Rejected,
        command: Some("gizmo deploy --force --help".into()),
        detail: Some("error: unexpected argument\nsee /home/ann/app/gizmo.log".into()),
    });
    for format in FORMATS {
        let page = render(format, &report, None, &old, &new);
        has(&page, &["rejected", "gizmo deploy --force --help", "unexpected argument\nsee ./gizmo.log"]);
    }
}

#[test]
fn an_unread_command_keeps_the_page_from_being_an_all_clear() {
    let lost =
        Command { status: Status::Unread("no help in /home/ann/app/out".into()), ..Command::default() };
    let old = tool("1", vec![("", page(vec![])), ("sync", lost.clone())]);
    let new = tool("1", vec![("", page(vec![])), ("sync", lost)]);
    let report = diff::compare(&old, &new);
    for format in FORMATS {
        let page = render(format, &report, None, &old, &new);
        has(&page, &["not everything could be read", "help page not read: no help in ./out"]);
    }
}

/// Text that tries to leave its place in HTML and in Markdown.
const HOSTILE: &str =
    "</style><script>alert(1)</script> \"' & ````` ~~~ | @team #1 \u{1b}[31m \u{202e}gpj.exe";

fn hostile() -> (Interface, Interface, Report, ScanReport) {
    let mut bad = flag(&["--bad"], HOSTILE);
    bad.takes = Takes::Value;
    bad.value_name = Some(HOSTILE.into());
    bad.default = Some(HOSTILE.into());
    bad.choices = vec![HOSTILE.into(), "x".repeat(100_000)];
    let mut old = tool(HOSTILE, vec![("", page(vec![bad]))]);
    old.name = HOSTILE.into();
    let mut new = tool("2", vec![("", page(vec![]))]);
    new.name = HOSTILE.into();
    let mut report = diff::compare(&old, &new);
    report.findings[0].probe =
        Some(Probe { answer: Answer::Unclear, command: None, detail: Some(HOSTILE.into()) });
    let line = format!("```\n{HOSTILE} --bad {}", "y".repeat(100_000));
    let scan = ScanReport {
        files: 1,
        calls: 1,
        hits: vec![hit(HOSTILE, &line, "--bad", &report.findings[0])],
        unresolved: vec![Unresolved {
            file: HOSTILE.into(),
            line: 1,
            text: HOSTILE.into(),
            reason: HOSTILE.into(),
        }],
    };
    (old, new, report, scan)
}

#[test]
fn hostile_text_stays_text() {
    let (old, new, report, scan) = hostile();
    for format in FORMATS {
        let page = render(format, &report, Some(&scan), &old, &new);
        assert!(!page.contains(['\u{1b}', '\u{202e}']), "{page}");
        assert!(page.len() < 40_000, "long texts are cut: {}", page.len());
    }
    let html = render(Format::Html, &report, Some(&scan), &old, &new);
    assert!(!html.contains("<script"));
    assert_eq!(html.matches("</style>").count(), 1);

    // Outside fenced blocks and code spans nothing may be left that GitHub reads
    // as markup, a mention or a reference.
    let markdown = render(Format::Markdown, &report, Some(&scan), &old, &new);
    let mut fence: Option<usize> = None;
    for line in markdown.lines().skip(1) {
        let ticks = line.len() - line.trim_start_matches('`').len();
        match fence {
            Some(open) if ticks >= open && line.len() == ticks => fence = None,
            Some(_) => {}
            None if ticks >= 3 && line.ends_with("text") => fence = Some(ticks),
            None => {
                let outside = without_code_spans(line);
                assert!(!outside.contains(['<', '@']), "{line}");
            }
        }
    }
    assert_eq!(fence, None, "a fence was left open");
}

fn without_code_spans(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let (before, code) = rest.split_at(start);
        out.push_str(before);
        let ticks = code.len() - code.trim_start_matches('`').len();
        let body = &code[ticks..];
        let run = "`".repeat(ticks);
        let end = body
            .match_indices(&run)
            .find(|(at, _)| !body[at + ticks..].starts_with('`') && !body[..*at].ends_with('`'));
        match end {
            Some((at, _)) => rest = &body[at + ticks..],
            None => {
                // An escaped backtick, not the start of a span.
                out.push_str(&run);
                rest = body;
            }
        }
    }
    out + rest
}

#[test]
fn no_personal_paths() {
    let mut out = flag(&["--cache"], "Cache in /home/ann/.cache/gizmo or /Users/bob/gizmo");
    out.default = Some("/home/ann/.cache/gizmo".into());
    let old = tool("1", vec![("", page(vec![out]))]);
    let new = tool("2", vec![("", page(vec![]))]);
    let report = diff::compare(&old, &new);
    let scan = ScanReport {
        files: 1,
        calls: 1,
        hits: vec![hit(
            "/home/ann/app/ci/run.sh",
            r"/home/ann/bin/gizmo --cache C:\Users\ann\x",
            "--cache",
            &report.findings[0],
        )],
        unresolved: vec![Unresolved {
            file: "/srv/ann-corp/repo/ci/b.sh".into(),
            line: 1,
            text: "gizmo $X".into(),
            reason: "/home/ann/app/env is not known".into(),
        }],
    };
    for format in FORMATS {
        let page = render(format, &report, Some(&scan), &old, &new);
        for private in ["/home/", "/Users/", "Users\\", "ann", "bob", "/srv"] {
            assert!(!page.contains(private), "{private} in\n{page}");
        }
        has(&page, &["ci/run.sh:7", "…/ci/b.sh:1", "~/.cache/gizmo", "./env is not known"]);
    }
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let (old, new) = versions();
    for format in FORMATS {
        let page = |()| render(format, &diff::compare(&old, &new), None, &old, &new);
        assert_eq!(page(()), page(()));
    }
}

const OLD: &str = "gizmo 1.4.0\n\nUsage: gizmo [options]\n\nOptions:\n  --force  Do it\n";
const NEW: &str = "gizmo 1.5.0\n\nUsage: gizmo [options]\n\nOptions:\n  --yes  Do not ask\n";

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("argbreak-report-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str]) -> Output {
        Process::new(env!("CARGO_BIN_EXE_argbreak")).current_dir(&self.0).args(args).output().unwrap()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reports_are_written_beside_the_normal_output() {
    let (old, new) = (Pages::new(&[("root", OLD)]), Pages::new(&[("root", NEW)]));
    let (old, new) = (old.command(), new.command());
    let dir = Dir::new("write");
    std::fs::write(dir.0.join("run.sh"), "fakecli --force\n").unwrap();
    let plain = dir.run(&["scan", &old, &new, "run.sh", "--name", "fakecli"]);
    let with = dir
        .run(&["scan", &old, &new, "run.sh", "--name", "fakecli", "--report", "a.html", "--report", "a.MD"]);
    assert_eq!((with.status.code(), &with.stdout), (Some(1), &plain.stdout));
    has(&dir.read("a.html"), &["<!doctype html>", "<mark>--force</mark>", "run.sh:1"]);
    has(&dir.read("a.MD"), &["# argbreak report", "`run.sh:1`"]);
    assert_eq!(dir.run(&[&old, &new, "--report", "b.md", "--fail-on", "never"]).status.code(), Some(0));
    has(&dir.read("b.md"), &["No script was scanned"]);
}

#[test]
fn an_unknown_ending_stops_before_any_program_is_started() {
    let dir = Dir::new("ending");
    let out = dir.run(&["no-such-program-7f3a", "other-7f3a", "--report", "a.pdf"]);
    assert_eq!(out.status.code(), Some(2));
    has(&String::from_utf8_lossy(&out.stderr), &[".html, .htm, .md or .markdown"]);
}

#[test]
fn a_report_does_not_overwrite_an_input() {
    let (old, new) = (Pages::new(&[("root", OLD)]), Pages::new(&[("root", NEW)]));
    let (old, new) = (old.command(), new.command());
    let dir = Dir::new("keep");
    let notes = "```sh\nfakecli --force\n```\n";
    std::fs::write(dir.0.join("notes.md"), notes).unwrap();
    for paths in ["notes.md", "."] {
        let out = dir.run(&["scan", &old, &new, paths, "--report", "notes.md"]);
        assert_eq!(out.status.code(), Some(2), "{paths}");
        has(&String::from_utf8_lossy(&out.stderr), &["would overwrite"]);
        assert_eq!(dir.read("notes.md"), notes);
    }
    // An earlier report in the scanned directory may be replaced, and its quoted
    // lines are not taken for calls.
    let args = ["scan", &old, &new, ".", "--name", "fakecli", "--report", "report.md"];
    for _ in 0..2 {
        assert_eq!(dir.run(&args).status.code(), Some(1));
        has(&dir.read("report.md"), &["with 1 call."]);
    }
}

#[test]
fn a_report_shows_what_the_program_answered_to_probe() {
    let old = "Usage: fakecli [options]\n\nOptions:\n  --gone    Removed\n  --hidden  Kept quiet\n";
    let new = "Usage: fakecli [options]\n\nOptions:\n  --yes  Do not ask\n";
    let old = Pages::new(&[("root", old)]);
    // The new program still reads one of the two options that its help dropped.
    let new = Pages::new(&[("root", new), ("parser", "strict\n--hidden\n--yes")]);
    let dir = Dir::new("probe");
    let (old, new) = (old.command(), new.command());
    let out = dir.run(&[&old, &new, "--probe", "--report", "r.md"]);
    assert_eq!(out.status.code(), Some(1));
    has(
        &dir.read("r.md"),
        &[
            "`--hidden` is no longer listed, but still accepted",
            "accepted: the new version still reads the old spelling",
            "rejected: the new version stops or no longer knows it",
            "unknown option",
            "fakecli --help --gone",
            "fakecli --help --hidden",
        ],
    );
}
