//! Tries changes with programs that read their arguments in different ways, and
//! checks that none of them gets to do its real work.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use argbreak::crawl::{self, Ask, Options};
use argbreak::diff;
use argbreak::model::Interface;
use argbreak::probe::probe;
use argbreak::progress::Phase;
use argbreak::report::{Answer, Finding, Report, Severity};
use argbreak::target::Target;
use common::Pages;

const OLD: &str = "Usage: fakecli [options]\n\nOptions:\n  --gone             Removed\n  --hidden           Hidden\n  \
                   --gone-value <V>   Removed\n  --hidden-value <V>   Hidden\n  -q                 Hidden\n  \
                   --style <S>        Look [possible values: red, blue, green]\n  --keep             Stays\n  \
                   --keep-value <V>   Stays\n  --help             Help\n";
const NEW: &str = "Usage: fakecli [options]\n\nOptions:\n  --style <S>        Look [possible values: red]\n  \
                   --keep             Stays\n  --keep-value <V>   Stays\n  --help             Help\n";
const RULES: &str = "--hidden\n--hidden-value VALUE\n-q\n--style red|blue\n--keep\n--keep-value VALUE\n";

struct Tried {
    report: Report,
    pages: Pages,
}

fn crawled(pages: &Pages) -> Interface {
    crawl::crawl(&Target::parse(&pages.command()).unwrap(), &Options::default(), &Phase::default())
        .unwrap()
        .interface
}

fn try_with(old: &[(&str, &str)], new: &[(&str, &str)], options: &Options) -> Tried {
    let (old, pages) = (crawled(&Pages::new(old)), Pages::new(new));
    let new = crawled(&pages);
    let mut report = diff::compare(&old, &new);
    let target = Target::parse(&pages.command()).unwrap();
    probe(&target, options, (&old, &new), &mut report, None, &Phase::default()).unwrap();
    assert_eq!(pages.file("WORKED"), None, "a probe started the real work");
    for call in pages.file("calls.log").unwrap_or_default().lines() {
        assert!(call.contains("--help"), "started without a help flag: {call}");
    }
    Tried { report, pages }
}

fn tried(style: &str, rules: &str) -> Tried {
    let rules = format!("{style}\n{rules}");
    try_with(&[("root", OLD)], &[("root", NEW), ("parser", &rules)], &Options::default())
}

impl Tried {
    fn finding(&self, subject: &str) -> &Finding {
        let mut found = self.report.findings.iter().filter(|f| f.subject == subject);
        found.find(|f| f.severity != Severity::Compatible).unwrap_or_else(|| panic!("{subject}"))
    }

    fn answer(&self, subject: &str) -> Answer {
        self.finding(subject).probe.as_ref().unwrap().answer
    }
}

#[test]
fn hidden_and_removed_are_told_apart() {
    for style in ["strict", "eager"] {
        let tried = tried(style, RULES);
        for (subject, answer) in [
            ("--gone", Answer::Rejected),
            ("--gone-value", Answer::Rejected),
            ("--hidden", Answer::Accepted),
            ("--hidden-value", Answer::Accepted),
            ("-q", Answer::Accepted),
        ] {
            assert_eq!(tried.answer(subject), answer, "{style} {subject}: {:?}", tried.finding(subject));
        }
        assert_eq!(tried.finding("--gone").severity, Severity::Breaking);
        assert_eq!(tried.finding("--hidden").severity, Severity::Risky);
        assert!(tried.finding("--hidden").message.contains("still accepted"));
    }
}

#[test]
fn a_program_that_ignores_unknown_options_is_asked_by_misuse() {
    let tried = tried("lenient", RULES);
    for (subject, answer) in [
        ("--gone", Answer::Rejected),
        ("--gone-value", Answer::Rejected),
        ("--hidden", Answer::Accepted),
        ("--hidden-value", Answer::Accepted),
    ] {
        assert_eq!(tried.answer(subject), answer, "{subject}: {:?}", tried.finding(subject));
    }
}

#[test]
fn a_program_that_never_complains_gives_no_answer() {
    let tried = tried("deaf", RULES);
    for finding in tried.report.findings.iter().filter(|f| f.probe.is_some()) {
        assert_eq!(finding.probe.as_ref().unwrap().answer, Answer::NotTried, "{finding:?}");
        assert_eq!(finding.severity, Severity::Breaking);
    }
}

#[test]
fn a_value_that_is_gone_from_the_list() {
    // `blue` is hidden and `green` is gone, and one of them breaks the script.
    assert_eq!(tried("eager", RULES).answer("--style"), Answer::Rejected);
    let all = RULES.replace("red|blue", "red|blue|green");
    let tried = tried("eager", &all);
    assert_eq!(tried.answer("--style"), Answer::Accepted);
    assert!(
        tried.finding("--style").message.contains("still accepts"),
        "{}",
        tried.finding("--style").message
    );
}

#[test]
fn an_abbreviation_is_no_proof() {
    let old = "Usage: fakecli [options]\n\nOptions:\n  --color   Paint\n  --keep   Stays\n  --help   Help\n";
    let new =
        "Usage: fakecli [options]\n\nOptions:\n  --colorize-all   Other\n  --keep   Stays\n  --help   Help\n";
    let with = |rules: &str| {
        try_with(&[("root", old)], &[("root", new), ("parser", rules)], &Options::default()).answer("--color")
    };
    assert_eq!(with("prefix\n--colorize-all\n--keep\n"), Answer::Unclear);
    assert_eq!(with("strict\n--colorize-all\n--keep\n--color\n"), Answer::Accepted);
}

#[test]
fn an_option_that_sounds_like_an_action_is_not_tried() {
    let old = NEW.replace("  --keep  ", "  --purge-all   Delete\n  --keep  ");
    let rules = format!("eager\neffect --purge-all\n{RULES}");
    let tried = try_with(&[("root", &old)], &[("root", NEW), ("parser", &rules)], &Options::default());
    assert_eq!(tried.answer("--purge-all"), Answer::NotTried);
    assert!(!tried.pages.file("calls.log").unwrap().contains("purge"));
}

#[test]
fn a_program_that_writes_files_is_not_started_again() {
    let rules = format!("eager\neffect --gone\n{RULES}");
    let options = Options { jobs: 1, ..Options::default() };
    let tried = try_with(&[("root", OLD)], &[("root", NEW), ("parser", &rules)], &options);
    let calls = tried.pages.file("calls.log").unwrap();
    assert!(calls.lines().last().unwrap().contains("--gone"), "{calls}");
    let probe = tried.finding("--gone").probe.as_ref().unwrap();
    assert_eq!(probe.answer, Answer::NotTried);
    assert!(probe.detail.as_ref().unwrap().contains("wrote files"));
}

#[test]
fn hidden_commands() {
    let old = "Usage: fakecli <command>\n\nCommands:\n  one    First\n  two    Second\n  three  Third\n";
    let new = "Usage: fakecli <command>\n\nCommands:\n  one   First\n";
    let page = "Usage: fakecli x [options]\n\nOptions:\n  --fast   Hurry\n  --help   Help\n";
    let old = [("root", old), ("one", page), ("two", page), ("three", page)];
    let new = [("root", new), ("one", page), ("two", page), ("parser", "strict\n--fast\n")];
    let tried = try_with(&old, &new, &Options::default());
    assert_eq!(tried.answer("two"), Answer::Accepted);
    assert_eq!(tried.answer("three"), Answer::Rejected);
    assert_eq!(tried.finding("two").severity, Severity::Risky);
}

#[test]
fn without_a_help_flag_nothing_is_tried() {
    let options = Options { ask: Ask::Command, ..Options::default() };
    let rules = format!("strict\n{RULES}");
    let tried = try_with(&[("root", OLD)], &[("root", NEW), ("parser", &rules)], &options);
    assert_eq!(tried.answer("--gone"), Answer::NotTried);
    assert!(!tried.pages.file("calls.log").unwrap().contains("gone"));
}

#[test]
fn a_default_command_answers_for_every_name() {
    let old = "Usage: fakecli <command>\n\nCommands:\n  one    First\n  two    Second\n  three  Third\n";
    let new = "Usage: fakecli <command>\n\nCommands:\n  one   First\n";
    let page = "Usage: fakecli x [options]\n\nOptions:\n  --fast   Hurry\n  --help   Help\n";
    let old = [("root", old), ("one", page), ("two", page), ("three", page)];
    let new =
        [("root", new), ("one", page), ("two", page), ("default", page), ("parser", "strict\n--fast\n")];
    let tried = try_with(&old, &new, &Options::default());
    for name in ["two", "three"] {
        assert_eq!(tried.answer(name), Answer::NotTried, "{:?}", tried.finding(name));
        assert_eq!(tried.finding(name).severity, Severity::Breaking);
    }
}

#[test]
fn a_bundle_of_letters_is_no_proof() {
    // argparse reads `-ab=1` as `-a` with a value, so silence says nothing.
    let old = "Usage: fakecli [options]\n\nOptions:\n  -ab   Both\n  -cd   Stays\n  --help   Help\n";
    let new = old.replace("  -ab   Both\n", "");
    let tried =
        try_with(&[("root", old)], &[("root", &new), ("parser", "lenient\n-cd\n")], &Options::default());
    assert_eq!(tried.answer("-ab"), Answer::Unclear, "{:?}", tried.finding("-ab"));
    assert_eq!(tried.finding("-ab").severity, Severity::Breaking);
}

#[test]
fn an_option_that_lost_its_value_is_not_gone() {
    let old =
        "Usage: fakecli [options]\n\nOptions:\n  --size N   Size\n  --keep N   Stays\n  --help   Help\n";
    let new = old.replace("  --size N   Size\n", "");
    let answer = |rules: &str| {
        try_with(&[("root", old)], &[("root", &new), ("parser", rules)], &Options::default()).answer("--size")
    };
    assert_eq!(answer("lenient\n--keep VALUE\n--size\n"), Answer::Unclear);
    assert_eq!(answer("lenient\n--keep VALUE\n"), Answer::Rejected);
}
