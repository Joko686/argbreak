//! The lines of `--progress json`, which programs that drive argbreak rely on.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use common::Pages;
use serde_json::Value;

const ROOT: &str = "Usage: gizmo <command>\n\nCommands:\n  one   First\n  two   Second\n\n\
                    Flags:\n  --force  Do it\n";
const LESS: &str = "Usage: gizmo <command>\n\nCommands:\n  one   First\n  two   Second\n";
const LEAF: &str = "Usage: gizmo one [flags]\n\nFlags:\n  -f, --fast   Quickly\n";

fn pages(root: &str) -> Pages {
    Pages::new(&[("root", root), ("one", LEAF), ("two", LEAF)])
}

/// An empty directory of the test's own.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("argbreak-progress-{}-{number}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_argbreak"));
    command.args(args);
    command
}

fn argbreak(args: &[&str]) -> Output {
    command(args).output().unwrap()
}

#[derive(Debug)]
struct Line {
    event: String,
    name: String,
    done: u64,
    total: Option<u64>,
}

/// Reads one line and checks its shape.
fn line(text: &str) -> Line {
    let value: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"));
    let object = value.as_object().unwrap();
    assert_eq!(object.len(), 5, "{text}");
    let keys = ["event", "name", "done", "total", "message"];
    let at = keys.map(|key| text.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("{key}: {text}")));
    assert!(at.is_sorted(), "{text}");
    let message = value["message"].as_str().unwrap();
    let temp = std::env::temp_dir();
    let temp = temp.to_str().unwrap().trim_end_matches(['/', '\\']);
    assert!(!message.contains(temp) && !message.starts_with('/'), "{text}");
    let total = &value["total"];
    assert!(total.is_null() || total.is_u64(), "{text}");
    Line {
        event: value["event"].as_str().unwrap().to_owned(),
        name: value["name"].as_str().unwrap().to_owned(),
        done: value["done"].as_u64().unwrap(),
        total: total.as_u64(),
    }
}

/// Checks the order of all lines and returns them by phase. `finished` says
/// whether the run succeeded.
fn check(lines: &[Line], finished: bool) -> BTreeMap<&str, Vec<&Line>> {
    let mut phases: BTreeMap<&str, Vec<&Line>> = BTreeMap::new();
    for line in lines {
        let before = phases.entry(&line.name).or_default();
        match before.last() {
            None => assert_eq!(line.event, "started", "{line:?}"),
            Some(last) => {
                assert_ne!(last.event, "finished", "{line:?}");
                assert_ne!(line.event, "started", "{line:?}");
                assert!(line.done >= last.done, "{line:?}");
                assert!(line.total >= last.total, "{line:?}");
            }
        }
        assert!(matches!(line.event.as_str(), "started" | "step" | "finished"), "{line:?}");
        assert!(line.total.is_none_or(|total| line.done <= total), "{line:?}");
        before.push(line);
    }
    let first = lines.first().unwrap();
    assert_eq!((first.name.as_str(), first.event.as_str()), ("compare", "started"));
    let last = lines.last().unwrap();
    if finished {
        assert_eq!((last.name.as_str(), last.event.as_str()), ("compare", "finished"));
        for (name, lines) in &phases {
            let end = lines.last().unwrap();
            assert_eq!(end.event, "finished", "{name}");
            assert_eq!(end.total, Some(end.done), "{name}");
        }
    } else {
        assert!(phases["compare"].iter().all(|l| l.event != "finished"));
    }
    phases
}

fn progress(output: &Output) -> Vec<Line> {
    String::from_utf8(output.stderr.clone()).unwrap().lines().map(line).collect()
}

fn names<'a>(phases: &BTreeMap<&'a str, Vec<&Line>>) -> Vec<&'a str> {
    phases.keys().copied().collect()
}

fn done(phases: &BTreeMap<&str, Vec<&Line>>, name: &str) -> u64 {
    phases[name].last().unwrap().done
}

#[test]
fn a_comparison_reports_its_phases_and_prints_the_same() {
    let (old, new) = (pages(ROOT), pages(LESS));
    let (old, new) = (old.command(), new.command());
    let quiet = argbreak(&[&old, &new, "--json"]);
    let loud = argbreak(&[&old, &new, "--json", "--progress", "json"]);
    assert!(quiet.stderr.is_empty());
    assert_eq!(quiet.stdout, loud.stdout);
    assert_eq!(loud.status.code(), Some(1));

    let lines = progress(&loud);
    let phases = check(&lines, true);
    assert_eq!(names(&phases), ["compare", "read-new", "read-old"]);
    assert_eq!(done(&phases, "read-old"), 3);
    assert_eq!(done(&phases, "read-new"), 3);
    assert_eq!(done(&phases, "compare"), 2);
    assert!(phases["read-old"].iter().any(|l| l.event == "step"));
}

#[test]
fn scanning_and_probing_are_phases_too() {
    let (old, new) = (pages(ROOT), pages(LESS));
    let scripts = Dir::new();
    for number in 0..300 {
        scripts.write(&format!("{number}.sh"), "fakecli --force\n");
    }
    let start = Instant::now();
    let output = argbreak(&[
        "scan",
        &old.command(),
        &new.command(),
        scripts.path(),
        "--name=fakecli",
        "--probe",
        "--progress=json",
    ]);
    let seconds = start.elapsed().as_secs_f64();
    assert_eq!(output.status.code(), Some(1), "{}", String::from_utf8_lossy(&output.stderr));

    let lines = progress(&output);
    let phases = check(&lines, true);
    assert_eq!(names(&phases), ["compare", "probe", "read-new", "read-old", "scan"]);
    assert_eq!(done(&phases, "scan"), 300);
    assert!(done(&phases, "probe") > 0);
    assert_eq!(done(&phases, "compare"), 4);
    for (name, lines) in &phases {
        let steps: Vec<_> = lines.iter().filter(|l| l.event == "step").collect();
        assert!(steps.len() as f64 <= seconds * 10.0 + 2.0, "{name}: {}", steps.len());
        if let Some(last) = steps.last() {
            assert_eq!(Some(last.done), last.total, "{name}: the last state is missing");
        }
    }
}

#[test]
fn snapshot_and_check_use_the_phases_that_fit() {
    let tool = pages(ROOT);
    let dir = Dir::new();
    let file = dir.0.join("tool.json");
    let file = file.to_str().unwrap();

    let output = argbreak(&["snapshot", &tool.command(), "--progress=json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(names(&check(&progress(&output), true)), ["compare", "read-new"]);
    std::fs::write(file, &output.stdout).unwrap();

    let output = argbreak(&["snapshot", &tool.command(), "-o", file, "--progress=json"]);
    check(&progress(&output), true);

    let output = argbreak(&["check", file, &tool.command(), "--update", "--progress=json"]);
    assert_eq!(output.status.code(), Some(0));
    let lines = progress(&output);
    let phases = check(&lines, true);
    assert_eq!(names(&phases), ["compare", "read-new", "read-old"]);
    assert_eq!(done(&phases, "read-old"), 1);

    let output = argbreak(&[file, file, "--progress=json"]);
    check(&progress(&output), true);
}

#[test]
fn an_error_ends_without_finished() {
    let tool = pages(ROOT);
    let tool = tool.command();
    for wrong in
        [vec!["no-such-program-7f3a", tool.as_str()], vec!["scan", &tool, &tool, "no-such-directory-7f3a"]]
    {
        let mut args = wrong.clone();
        args.push("--progress=json");
        let output = argbreak(&args);
        assert_eq!(output.status.code(), Some(2), "{wrong:?}");
        assert!(output.stdout.is_empty());
        let text = String::from_utf8(output.stderr).unwrap();
        let (errors, lines): (Vec<&str>, Vec<&str>) = text.lines().partition(|l| l.starts_with("argbreak: "));
        assert_eq!(errors.len(), 1, "{text}");
        assert!(text.lines().last().unwrap().starts_with("argbreak: "), "{text}");
        check(&lines.into_iter().map(line).collect::<Vec<_>>(), false);
    }
}

#[test]
fn a_reader_that_went_away_does_no_harm() {
    let (old, new) = (pages(ROOT), pages(LESS));
    let (old, new) = (old.command(), new.command());
    let expected = argbreak(&[&old, &new, "--json"]);
    let mut child = command(&[&old, &new, "--json", "--progress=json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stderr.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, expected.stdout);
}
