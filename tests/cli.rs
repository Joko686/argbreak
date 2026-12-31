//! Runs the real binary the way a user or a CI job does.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::process::{Command, Output};

use common::Pages;

const OLD: &str =
    "gizmo 1.4.0\n\nUsage: gizmo [options]\n\nOptions:\n  --force  Do it\n  --out <F>  Style [default: a]\n";
const NEW: &str = "gizmo 1.5.0\n\nUsage: gizmo [options]\n\nOptions:\n  --out <F>  Style [default: b]\n";

fn argbreak(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_argbreak")).args(args).output().unwrap()
}

fn code(args: &[&str]) -> i32 {
    argbreak(args).status.code().unwrap()
}

#[test]
fn the_short_form_and_diff_do_the_same() {
    let (old, new) = (Pages::new(&[("root", OLD)]), Pages::new(&[("root", NEW)]));
    let (old, new) = (old.command(), new.command());
    let short = argbreak(&[&old, &new, "--json"]);
    let long = argbreak(&["diff", &old, &new, "--json"]);
    assert_eq!(short.status.code(), Some(1));
    assert_eq!(short.stdout, long.stdout);
    let json: serde_json::Value = serde_json::from_slice(&short.stdout).unwrap();
    assert_eq!(json["findings"][0]["message"], "--force was removed");
}

#[test]
fn exit_codes() {
    let (old, new) = (Pages::new(&[("root", OLD)]), Pages::new(&[("root", NEW)]));
    let risky = Pages::new(&[("root", &OLD.replace("default: a", "default: b"))]);
    let (old, new, risky) = (old.command(), new.command(), risky.command());
    assert_eq!(code(&[&old, &old]), 0);
    assert_eq!(code(&[&old, &new]), 1);
    assert_eq!(code(&[&old, &new, "--fail-on", "never"]), 0);
    assert_eq!(code(&[&old, &risky]), 0);
    assert_eq!(code(&[&old, &risky, "--fail-on", "risky"]), 1);
    for wrong in [
        vec![old.as_str()],
        vec![],
        vec!["no-such-program-7f3a", &new],
        vec!["missing.json", &new],
        vec![&old, &new, "--help-flag=--delete"],
    ] {
        let output = argbreak(&wrong);
        assert_eq!(output.status.code(), Some(2), "{wrong:?}");
        assert!(!output.stderr.is_empty(), "{wrong:?} failed without a word");
    }
}

#[test]
fn stated_versions_judge_the_release() {
    let plain = |page: &str| Pages::new(&[("root", page.split_once("\n\n").unwrap().1)]);
    let (old, new) = (plain(OLD), plain(NEW));
    let (old, new) = (old.command(), new.command());
    let semver = |more: &[&str]| {
        let output = argbreak(&[&[old.as_str(), &new, "--json"], more].concat());
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["semver"].clone()
    };
    assert_eq!(semver(&[])["actual"], serde_json::Value::Null);
    let stated = semver(&["--old-version", "1.4.0", "--new-version", "v1.5.0"]);
    assert_eq!((&stated["suggested"], &stated["actual"]), (&"major".into(), &"minor".into()));
}

#[test]
fn a_snapshot_stands_in_for_the_program() {
    let (old, new) = (Pages::new(&[("root", OLD)]), Pages::new(&[("root", NEW)]));
    let file = std::env::temp_dir().join(format!("argbreak-cli-{}.json", std::process::id()));
    let path = file.to_str().unwrap();
    assert_eq!(code(&["snapshot", &old.command(), "-o", path]), 0);
    assert_eq!(code(&["check", path, &old.command()]), 0);
    assert_eq!(code(&["check", path, &new.command()]), 1);
    assert_eq!(code(&[path, &new.command()]), 1);
    assert_eq!(code(&["check", path, &new.command(), "--update"]), 0);
    assert_eq!(code(&["check", path, &new.command()]), 0);
    std::fs::remove_file(file).unwrap();
}
