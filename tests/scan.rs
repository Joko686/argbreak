//! Scans small scripts against two hand-made versions of a program.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use argbreak::diff;
use argbreak::model::{Command, Dialect, Interface};
use argbreak::parse::text::HelpText;
use argbreak::parse::{self, Context};
use argbreak::progress::Phase;
use argbreak::report::{Bump, Finding, Hit, Kind, Report, SCHEMA, ScanReport, Semver, Severity, Side};
use argbreak::scan::scan;

const OLD: &[(&str, &str)] = &[
    ("", "Usage: gizmo <command>\n\nGlobal options:\n  -v, --verbose  More\n  --config <FILE>  Settings\n"),
    (
        "push",
        "Usage: gizmo push [options] <DIR> [TAG]\n\nOptions:\n  -f, --force  Overwrite\n  --mode <M>  How [possible values: fast, safe]\n  \
         --format <F>  Style [default: text]\n  --wait  Wait\n  -q  Quiet\n",
    ),
    ("logs", "Usage: gizmo logs\n\nOptions:\n  --all  Everything\n"),
    ("status", "Usage: gizmo status\n\nOptions:\n  --all  Everything\n"),
];

const NEW: &[(&str, &str)] = &[
    ("", "Usage: gizmo <command>\n\nGlobal options:\n  -v, --verbose  More\n  --settings <FILE>  Settings\n"),
    (
        "push",
        "Usage: gizmo push [options] <DIR>\n\nOptions:\n  --mode <M>  How [possible values: safe]\n  \
         --format <F>  Style [default: json]\n  --wait <SECONDS>  Wait\n  --region <R>  Where [required]\n  \
         --formula <X>  New\n  -q  Quit\n",
    ),
    ("status", "Usage: gizmo status\n\nOptions:\n  --all  Everything\n"),
];

fn interface(pages: &[(&str, &str)]) -> Interface {
    let mut tool = Interface::new("gizmo");
    for (path, help) in pages {
        let words: Vec<String> = path.split_whitespace().map(str::to_owned).collect();
        let page = parse::parse(&HelpText::new(help), Context { program: "gizmo", path: &words });
        let command =
            Command { dialect: Dialect::Argparse, flags: page.flags, args: page.args, ..Command::default() };
        tool.commands.insert((*path).to_owned(), command);
    }
    tool
}

fn finding(kind: Kind, severity: Severity, command: &str, subject: &str) -> Finding {
    Finding {
        severity,
        kind,
        command: command.into(),
        subject: subject.into(),
        message: format!("{subject} changed"),
        before: None,
        after: None,
        replacement: None,
        uncertain: false,
        probe: None,
    }
}

fn report() -> Report {
    use Severity::{Breaking, Risky};
    Report {
        schema: SCHEMA,
        old: Side::default(),
        new: Side::default(),
        findings: vec![
            finding(Kind::FlagRenamed, Breaking, "", "--config"),
            finding(Kind::CommandRemoved, Breaking, "logs", "logs"),
            finding(Kind::FlagRemoved, Breaking, "push", "--force"),
            finding(Kind::ChoiceRemoved, Breaking, "push", "--mode"),
            finding(Kind::FlagNeedsValue, Breaking, "push", "--wait"),
            finding(Kind::FlagRebound, Breaking, "push", "-q"),
            finding(Kind::FlagAdded, Breaking, "push", "--region"),
            finding(Kind::ArgRemoved, Breaking, "push", "TAG"),
            finding(Kind::DefaultChanged, Risky, "push", "--format"),
            finding(Kind::FlagAdded, Severity::Compatible, "push", "--formula"),
        ],
        semver: Semver { suggested: Bump::Major, actual: None },
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("argbreak-scan-{}-{number}", std::process::id()));
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(files: &[(&str, &str)]) -> ScanReport {
    let dir = Dir::new(files);
    scan(&interface(OLD), &interface(NEW), &report(), std::slice::from_ref(&dir.0), None, &Phase::default())
        .unwrap()
}

/// The affected word.
fn word(hit: &Hit) -> String {
    hit.text.chars().skip(hit.column as usize - 1).take(hit.width as usize).collect()
}

/// The findings for one line of shell, with the affected word.
fn hits(line: &str) -> Vec<(Kind, String)> {
    let found = run(&[("a.sh", line)]);
    found.hits.iter().map(|h| (h.finding.kind, word(h))).collect()
}

/// What a comparison of two pages of `gizmo set` finds in one line of shell.
fn compared(old: &str, new: &str, line: &str) -> Vec<(Kind, String)> {
    let page = |help: &str| interface(&[("", "Usage: gizmo <command>\n"), ("set", help)]);
    let (old, new) = (page(old), page(new));
    let dir = Dir::new(&[("a.sh", line)]);
    let report = diff::compare(&old, &new);
    let found = scan(&old, &new, &report, std::slice::from_ref(&dir.0), None, &Phase::default()).unwrap();
    found.hits.iter().map(|h| (h.finding.kind, word(h))).collect()
}

/// Everything a complete, unaffected call of `push` needs.
const OK: &str = "--format text --region eu";

#[test]
fn lines_that_use_nothing_that_changed_are_quiet() {
    for line in [
        "gizmo status --all",
        "gizmo -v status",
        "echo gizmo push --force",
        "gizmo --help",
        "gizmo push --region x",
    ] {
        let kinds: Vec<_> =
            hits(line).into_iter().map(|h| h.0).filter(|k| *k != Kind::DefaultChanged).collect();
        assert!(kinds.is_empty() || line.contains("--region"), "{line}: {kinds:?}");
    }
}

#[test]
fn each_change_hits_the_word_that_causes_it() {
    for (line, kind, word) in [
        ("gizmo --config x status", Kind::FlagRenamed, "--config"),
        ("gizmo status --config=x", Kind::FlagRenamed, "--config=x"),
        ("gizmo logs --all", Kind::CommandRemoved, "logs"),
        ("gizmo push -f d", Kind::FlagRemoved, "-f"),
        ("gizmo push --mode fast d", Kind::ChoiceRemoved, "--mode"),
        ("gizmo push --wait d", Kind::FlagNeedsValue, "--wait"),
        ("gizmo push -q d", Kind::FlagRebound, "-q"),
        ("gizmo push d tag", Kind::ArgRemoved, "tag"),
        ("gizmo push d", Kind::FlagAdded, "push"),
        ("gizmo push d", Kind::DefaultChanged, "push"),
    ] {
        let hits = hits(line);
        assert!(hits.contains(&(kind, word.to_owned())), "{line}: {hits:?}");
    }
}

#[test]
fn values_decide_whether_a_choice_matters() {
    let choice = |line: String| hits(&line).iter().any(|h| h.0 == Kind::ChoiceRemoved);
    assert!(!choice(format!("gizmo push --mode safe d {OK}")));
    assert!(!choice(format!("gizmo push --mode \"$MODE\" d {OK}")));
    assert!(choice(format!("gizmo push --mode=fast d {OK}")));
}

#[test]
fn a_value_that_an_argument_no_longer_takes_is_found() {
    let page = |usage: &str, values: &str| {
        format!("Usage: gizmo set {usage}\n\nArguments:\n  <MODE>  How [possible values: {values}]\n")
    };
    let (old, new) = (page("<MODE>", "a, b"), page("<MODE>", "b"));
    let removed = |word: &str| vec![(Kind::ChoiceRemoved, word.to_owned())];
    assert_eq!(compared(&old, &new, "gizmo set a"), removed("a"));
    assert_eq!(compared(&old, &new, "gizmo set 'a'"), removed("'a'"));
    for fine in ["gizmo set b", "gizmo set \"$MODE\"", "gizmo set $MODE", "gizmo set"] {
        assert_eq!(compared(&old, &new, fine), [], "{fine}");
    }

    // Only the words at the place of the argument count.
    let (old, new) = (page("[FILE]... <MODE>", "a, b"), page("[FILE]... <MODE>", "b"));
    assert_eq!(compared(&old, &new, "gizmo set a a b"), []);
    assert_eq!(compared(&old, &new, "gizmo set b b a"), removed("a"));

    let any = "Usage: gizmo set <MODE>\n";
    let limited = page("<MODE>", "b, c");
    assert_eq!(compared(any, &limited, "gizmo set a"), [(Kind::ChoicesRestricted, "a".to_owned())]);
    assert_eq!(compared(any, &limited, "gizmo set c"), []);
}

#[test]
fn a_short_form_that_becomes_ambiguous_is_found() {
    let found = run(&[("a.sh", "gizmo push --for text d")]);
    let hit = found.hits.iter().find(|h| h.finding.subject == "--for");
    // `--for` already fits --force and --format in the old version.
    assert!(hit.is_none());
    assert_eq!(found.unresolved.len(), 1);

    let found = run(&[("a.sh", "gizmo push --form text d")]);
    let hit = found.hits.iter().find(|h| h.finding.subject == "--form").unwrap();
    assert_eq!(hit.finding.message, "--form was short for --format and now also fits --formula");
    assert_eq!(hit.finding.replacement.as_deref(), Some("--format"));
}

#[test]
fn what_cannot_be_followed_is_listed() {
    let found = run(&[("a.sh", "gizmo $CMD\ngizmo push $ARGS d\ngizmo nope\ngizmo status --unknown\n")]);
    assert_eq!(found.calls, 4);
    let lines: Vec<_> = found.unresolved.iter().map(|u| u.line).collect();
    assert_eq!(lines, [1, 2, 3, 4]);
}

#[test]
fn a_word_that_is_no_name_is_an_argument() {
    // yq lists commands, but its help does not say that it also takes an
    // expression.
    let found = run(&[("a.sh", "gizmo -v '.image.tag = 1' values.yaml --config x\n")]);
    assert!(found.unresolved.is_empty(), "{:?}", found.unresolved);
    assert_eq!(found.hits[0].finding.subject, "--config");
}

#[test]
fn every_kind_of_file_is_searched_in_a_stable_order() {
    let call = "gizmo logs";
    let files = [
        ("z.sh", call.to_owned()),
        ("a/ci.yml", format!("steps:\n  - run: {call}\n")),
        ("Dockerfile", format!("FROM x\nRUN {call}\n")),
        ("Makefile", format!("all:\n\t{call}\n")),
        ("README.md", format!("```sh\n{call}\n```\n")),
        ("package.json", format!("{{\"scripts\": {{\"x\": \"{call}\"}}}}")),
        ("tool", format!("#!/bin/sh\n{call}\n")),
        ("notes.txt", call.to_owned()),
        ("node_modules/x/a.sh", call.to_owned()),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(n, t)| (*n, t.as_str())).collect();
    let found = run(&files);
    assert_eq!(found.files, 7);
    assert_eq!(found.hits.len(), 7);
    let names: Vec<_> = found.hits.iter().map(|h| h.file.clone()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn missing_paths_are_an_error() {
    let missing = [PathBuf::from("does/not/exist")];
    assert!(scan(&interface(OLD), &interface(NEW), &report(), &missing, None, &Phase::default()).is_err());
}
