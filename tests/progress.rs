//! What a program that drives argbreak relies on: the lines of `--progress
//! json`, and that cancelling leaves nothing behind.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::Pages;
use serde_json::Value;

const ROOT: &str = "Usage: gizmo <command>\n\nCommands:\n  one   First\n  two   Second\n\n\
                    Flags:\n  --force  Do it\n";
const LESS: &str = "Usage: gizmo <command>\n\nCommands:\n  one   First\n  two   Second\n";
const LEAF: &str = "Usage: gizmo one [flags]\n\nFlags:\n  -f, --fast   Quickly\n";
const FAMILY: &str = "!family\n";
/// Windows only finds children that exist when it starts to end the parents, so
/// one that is born at that moment can stay. Process groups have no such gap.
const STARTING: &str = if cfg!(windows) { "!alone\n" } else { FAMILY };

fn pages(root: &str) -> Pages {
    Pages::new(&[("root", root), ("one", LEAF), ("two", LEAF)])
}

/// An empty directory of the test's own.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        Self::new_in(std::env::temp_dir())
    }

    fn new_in(base: PathBuf) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("argbreak-progress-{}-{number}", std::process::id());
        let dir = base.join(name);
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
/// whether the run succeeded. Inside `programs`, a phase starts again for every
/// program.
fn check(lines: &[Line], finished: bool) -> BTreeMap<&str, Vec<&Line>> {
    let mut phases: BTreeMap<&str, Vec<&Line>> = BTreeMap::new();
    let repeating = lines.iter().any(|l| l.name == "programs");
    for line in lines {
        let before = phases.entry(&line.name).or_default();
        let again =
            repeating && !matches!(line.name.as_str(), "compare" | "programs") && line.event == "started";
        match before.last().filter(|_| !again) {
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
    assert!(!repeating || phases.contains_key("compare"));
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

/// A computer with two programs, their new versions and a script that uses them.
fn computer(new_root: &str) -> Dir {
    let root = Dir::new_in(env!("CARGO_TARGET_TMPDIR").into());
    root.write("deploy.sh", "gizmo --force\ngadget --force\n");
    let binaries = Path::new(env!("CARGO_BIN_EXE_argbreak")).parent().unwrap();
    let suffix = std::env::consts::EXE_SUFFIX;
    // Linked, because a copy that was just written may not start yet.
    let stand_in = binaries.join("examples").join(format!("fakecli{suffix}"));
    for (dir, help) in [("bin", ROOT), ("new", new_root)] {
        let dir = root.0.join(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["gizmo", "gadget"] {
            std::fs::hard_link(&stand_in, dir.join(format!("{name}{suffix}"))).unwrap();
            let pages = dir.join(format!("{name}.pages"));
            std::fs::create_dir_all(&pages).unwrap();
            for (page, text) in [("root", help), ("one", LEAF), ("two", LEAF)] {
                std::fs::write(pages.join(format!("{page}.txt")), text).unwrap();
            }
        }
    }
    root
}

fn installed(root: &Dir) -> Command {
    let mut command = command(&["installed", "deploy.sh", "--new=new"]);
    let rest = std::env::var_os("PATH").unwrap_or_default();
    // The rest of the path is for the program that ends processes.
    let path = std::iter::once(root.0.join("bin")).chain(std::env::split_paths(&rest));
    command.current_dir(&root.0).env("PATH", std::env::join_paths(path).unwrap());
    command
}

#[test]
fn installed_repeats_the_phases_for_every_program() {
    let root = computer(LESS);
    let output = installed(&root).args(["--probe", "--progress=json"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", String::from_utf8_lossy(&output.stderr));
    let lines = progress(&output);
    let phases = check(&lines, true);
    assert_eq!(names(&phases), ["compare", "probe", "programs", "read-new", "read-old", "scan"]);
    assert_eq!(done(&phases, "programs"), 2);
    for name in ["read-old", "read-new", "scan", "probe"] {
        let finished = phases[name].iter().filter(|l| l.event == "finished").count();
        assert_eq!(finished, 2, "{name}");
    }
}

#[test]
fn cancel_during_installed_cleans_up_too() {
    let root = computer(FAMILY);
    let dirs = ["gizmo", "gadget"].map(|name| root.0.join("new").join(format!("{name}.pages")));
    let mut command = installed(&root);
    let mut run = Hanging::spawn(&mut command, dirs.to_vec());
    run.wait_for_processes(2);
    run.cancel();
    run.assert_cancelled();
}

#[test]
fn a_report_that_cannot_be_written_is_an_error() {
    let tool = pages(ROOT);
    let tool = tool.command();
    let output = argbreak(&[&tool, &tool, "--report=no-such-directory-7f3a/r.md", "--progress=json"]);
    assert_eq!(output.status.code(), Some(2));
    let text = String::from_utf8(output.stderr).unwrap();
    let lines: Vec<Line> = text.lines().filter(|l| l.starts_with('{')).map(line).collect();
    check(&lines, false);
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

#[test]
fn other_input_and_its_end_do_not_cancel() {
    let (old, new) = (pages(ROOT), pages(LESS));
    let mut child = command(&[&old.command(), &new.command(), "--progress=json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"cancelled\nplease do not cancel\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
}

/// A run of argbreak that hangs, with a temporary directory of its own.
struct Hanging {
    child: Child,
    temp: Dir,
    /// Where the fixture leaves its process numbers.
    dirs: Vec<PathBuf>,
    /// What was already read from standard error.
    seen: Vec<u8>,
}

fn directory(pages: &Pages) -> PathBuf {
    PathBuf::from(pages.command().split('"').nth(3).unwrap())
}

impl Hanging {
    fn start(args: &[&str], pages: &[&Pages]) -> Self {
        Self::spawn(&mut command(args), pages.iter().map(|p| directory(p)).collect())
    }

    fn spawn(command: &mut Command, dirs: Vec<PathBuf>) -> Self {
        for dir in &dirs {
            for file in numbers(dir) {
                std::fs::remove_file(file.1).unwrap();
            }
        }
        let temp = Dir::new();
        let child = command
            .args(["--timeout=60", "--progress=json"])
            .envs(["TMPDIR", "TEMP", "TMP"].map(|name| (name, temp.path())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Self { child, temp, dirs, seen: Vec::new() }
    }

    fn processes(&self) -> Vec<u32> {
        self.dirs.iter().flat_map(|dir| numbers(dir)).map(|n| n.0).collect()
    }

    fn wait_for_processes(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(40);
        while self.processes().len() < count {
            assert!(Instant::now() < deadline, "the fixture did not start");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn cancel(&mut self) {
        self.child.stdin.as_mut().unwrap().write_all(b"cancel\n").unwrap();
    }

    /// Waits for the end and checks that nothing is left.
    fn assert_cancelled(mut self) {
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() > Duration::from_secs(20) {
                let _ = self.child.kill();
                panic!("argbreak did not stop");
            }
            thread::sleep(Duration::from_millis(10));
        };
        // About two seconds are promised. Ending the programs took almost three on
        // a Windows machine that ran the tests four times at once.
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
        assert_eq!(status.code(), Some(130));

        // A program that slipped through would show up a moment later.
        thread::sleep(Duration::from_millis(300));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut left = self.processes();
        while !left.is_empty() && Instant::now() < deadline {
            left = alive(&left);
            thread::sleep(Duration::from_millis(50));
        }
        assert!(left.is_empty(), "still running: {left:?}");
        let dirs: Vec<_> = std::fs::read_dir(&self.temp.0).unwrap().map(|e| e.unwrap().path()).collect();
        assert!(dirs.is_empty(), "left behind: {dirs:?}");

        let mut out = String::new();
        self.child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        assert_eq!(out, "");
        let mut errors = std::mem::take(&mut self.seen);
        self.child.stderr.take().unwrap().read_to_end(&mut errors).unwrap();
        let errors = String::from_utf8(errors).unwrap();
        check(&errors.lines().map(line).collect::<Vec<_>>(), false);
    }
}

fn numbers(dir: &Path) -> Vec<(u32, PathBuf)> {
    let entries = std::fs::read_dir(dir).unwrap().flatten();
    entries
        .filter_map(|e| Some((e.file_name().to_str()?.strip_prefix("pid-")?.parse().ok()?, e.path())))
        .collect()
}

#[cfg(unix)]
fn alive(ids: &[u32]) -> Vec<u32> {
    let runs = |id: &u32| {
        let kill = Command::new("kill").args(["-0", &id.to_string()]).stderr(Stdio::null()).status();
        kill.unwrap().success()
    };
    ids.iter().copied().filter(runs).collect()
}

#[cfg(windows)]
fn alive(ids: &[u32]) -> Vec<u32> {
    let list = Command::new("tasklist").args(["/FO", "CSV", "/NH"]).output().unwrap();
    assert!(list.status.success());
    let list = String::from_utf8_lossy(&list.stdout);
    let runs = |id: &u32| list.lines().any(|l| l.split("\",\"").nth(1) == Some(&id.to_string()));
    ids.iter().copied().filter(runs).collect()
}

#[test]
fn cancel_stops_the_programs_and_their_children() {
    let (old, new) = (pages(FAMILY), pages(FAMILY));
    let both = [&old, &new];
    let mut run = Hanging::start(&[&old.command(), &new.command()], &both);
    run.wait_for_processes(4);
    assert_eq!(alive(&run.processes()).len(), 4);
    assert!(std::fs::read_dir(&run.temp.0).unwrap().count() >= 2);
    run.cancel();
    run.assert_cancelled();
}

#[test]
fn cancel_while_programs_are_being_started() {
    let root = "Usage: gizmo <command>\n\nCommands:\n  a  A\n  b  B\n  c  C\n  d  D\n  e  E\n  f  F\n";
    let mut all = vec![("root", root)];
    all.extend(["a", "b", "c", "d", "e", "f"].map(|name| (name, STARTING)));
    let (old, new) = (Pages::new(&all), Pages::new(&all));
    let both = [&old, &new];
    for delay in [0, 20, 60, 150, 400] {
        let mut run = Hanging::start(&[&old.command(), &new.command(), "--jobs=8"], &both);
        // The first line says that argbreak listens.
        let mut first = [0];
        run.child.stderr.as_mut().unwrap().read_exact(&mut first).unwrap();
        run.seen.extend(first);
        thread::sleep(Duration::from_millis(delay));
        run.cancel();
        run.assert_cancelled();
    }
}

#[test]
fn cancel_stops_a_probe() {
    let old = pages(ROOT);
    let new = pages(&format!("!family-sealed\n{LESS}"));
    let both = [&old, &new];
    let mut run = Hanging::start(&[&old.command(), &new.command(), "--probe"], &both);
    run.wait_for_processes(2);
    run.cancel();
    run.assert_cancelled();
}

/// Windows has no way to send Ctrl+C to one process without `unsafe`.
#[cfg(unix)]
#[test]
fn signals_cancel_too() {
    let (old, new) = (pages(FAMILY), pages(FAMILY));
    let both = [&old, &new];
    for signal in ["-INT", "-TERM", "-HUP"] {
        let run = Hanging::start(&[&old.command(), &new.command()], &both);
        run.wait_for_processes(4);
        let id = run.child.id().to_string();
        assert!(Command::new("kill").args([signal, &id]).status().unwrap().success());
        run.assert_cancelled();
    }
}
