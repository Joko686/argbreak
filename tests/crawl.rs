//! Crawls a fake program and checks that every way a program can misbehave ends
//! in a report instead of a hang, a crash or a silent gap.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::time::{Duration, Instant};

use argbreak::crawl::{self, Ask, Crawl, Error, Options};
use argbreak::model::Status;
use argbreak::progress::Phase;
use argbreak::run::Limits;
use argbreak::target::Target;
use common::Pages;

const ROOT: &str = "Usage: fakecli <command>\n\nCommands:\n  one   First\n  two   Second\n";
const LEAF: &str = "Usage: fakecli one [flags]\n\nFlags:\n  -f, --force   Do it\n";

fn options() -> Options {
    Options { limits: Limits { timeout: Duration::from_secs(20), output: 1 << 16 }, ..Options::default() }
}

fn crawl_with(pages: &Pages, options: &Options) -> Result<Crawl, Error> {
    crawl::crawl(&Target::parse(&pages.command()).unwrap(), options, &Phase::default())
}

#[test]
fn follows_nested_commands() {
    let pages = Pages::new(&[
        ("root", ROOT),
        (
            "one",
            "Usage: fakecli one <command>\n\nCommands:\n  deep  Deeper\n\nGlobal Flags:\n  -v  Verbose\n",
        ),
        ("one-deep", LEAF),
        ("two", LEAF),
    ]);
    for ask in [Ask::Flag(vec!["--help".into()]), Ask::Command] {
        let tool = crawl_with(&pages, &Options { ask, ..options() }).unwrap().interface;
        let paths: Vec<_> = tool.commands.keys().map(String::as_str).collect();
        assert_eq!(paths, ["", "one", "one deep", "two"]);
        assert!(tool.commands.values().all(|c| c.is_read()));
        assert!(tool.flag("one deep", "-v").is_some());
    }
}

#[test]
fn results_do_not_depend_on_the_number_of_jobs() {
    let pages = Pages::new(&[("root", ROOT), ("one", LEAF), ("two", LEAF)]);
    let one = crawl_with(&pages, &Options { jobs: 1, ..options() }).unwrap();
    let many = crawl_with(&pages, &Options { jobs: 8, ..options() }).unwrap();
    assert_eq!(one, many);
}

#[test]
fn a_command_without_readable_help_is_kept_with_a_reason() {
    let pages = Pages::new(&[("root", ROOT), ("one", ROOT)]);
    let tool = crawl_with(&pages, &options()).unwrap().interface;
    let reason = |path: &str| match &tool.commands[path].status {
        Status::Unread(reason) => reason.clone(),
        other => panic!("{path}: {other:?}"),
    };
    assert!(reason("one").contains("its parent"));
    assert!(reason("two").contains("readable help"));
}

#[test]
fn limits_leave_a_trace() {
    let pages = Pages::new(&[("root", ROOT), ("one", LEAF), ("two", LEAF)]);
    for limited in [Options { max_depth: 0, ..options() }, Options { max_commands: 2, ..options() }] {
        let tool = crawl_with(&pages, &limited).unwrap().interface;
        assert!(matches!(tool.commands["two"].status, Status::Unread(_)));
    }
    let skipping = Options { skip: vec!["two".into()], ..options() };
    let tool = crawl_with(&pages, &skipping).unwrap().interface;
    assert_eq!(tool.commands["two"].status, Status::Skipped);
}

#[test]
fn a_hanging_program_is_stopped() {
    let pages = Pages::new(&[("root", "!hang")]);
    let limits = Limits { timeout: Duration::from_millis(300), output: 1 << 16 };
    let start = Instant::now();
    let error = crawl_with(&pages, &Options { limits, ..options() }).unwrap_err();
    assert!(matches!(error, Error::Timeout(..)), "{error}");
    assert!(start.elapsed() < Duration::from_secs(15));
}

#[test]
fn endless_output_is_cut_off() {
    let pages = Pages::new(&[("root", "!spam")]);
    let start = Instant::now();
    let error = crawl_with(&pages, &options()).unwrap_err();
    assert!(matches!(error, Error::NotHelp(_)), "{error}");
    assert!(start.elapsed() < Duration::from_secs(15));
}

#[test]
fn help_on_standard_error_counts() {
    let pages = Pages::new(&[("root", "!stderr\nUsage: fakecli [-f]\n\n  -f  Force\n  -g  Go\n")]);
    let tool = crawl_with(&pages, &options()).unwrap().interface;
    assert_eq!(tool.root().unwrap().flags.len(), 2);
}

#[test]
fn written_files_are_noticed_and_stay_out_of_the_way() {
    let pages = Pages::new(&[("root", "!write\nUsage: fakecli [-f]\n\n  -f  Force\n")]);
    let crawl = crawl_with(&pages, &options()).unwrap();
    assert_eq!(crawl.warnings.len(), 1);
    assert!(!std::path::Path::new("leftover").exists());
}

#[test]
fn output_that_is_no_help_is_an_error() {
    let pages = Pages::new(&[("root", "Done. 3 files deleted.\n")]);
    assert!(matches!(crawl_with(&pages, &options()), Err(Error::NotHelp(_))));
}

#[test]
fn the_temporary_directory_does_not_look_like_a_default() {
    let page = "!cwd\nUsage: fakecli [flags]\n\nFlags:\n  --root <DIR>  Start [default: HERE]\n";
    let pages = Pages::new(&[("root", page)]);
    let tool = crawl_with(&pages, &options()).unwrap().interface;
    assert_eq!(tool.commands[""].flags[0].default.as_deref(), Some("."));
}
