//! Runs `argbreak installed` with a `PATH` that only has stand-ins on it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const OLD: &str =
    "Usage: tool [options]\n\nOptions:\n  --force  Overwrite\n  --quiet  Say less\n  --help  Help\n";
const NEW: &str = "Usage: tool [options]\n\nOptions:\n  --quiet  Say less\n  --help  Help\n";

/// A computer with `bin` on its path, `new` for downloads and a script.
struct Computer(PathBuf);

impl Computer {
    fn new(test: &str, script: &str) -> Self {
        // Beside the stand-in, so that it can be linked. A copy that was just
        // written may still be open for writing when it is started.
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("installed-{test}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("new")).unwrap();
        fs::write(root.join("deploy.sh"), script).unwrap();
        Self(root)
    }

    /// A program that prints `help`. Without one it fails.
    fn program(self, file: &str, help: Option<&str>) -> Self {
        let binaries = Path::new(env!("CARGO_BIN_EXE_argbreak")).parent().unwrap();
        let stand_in = binaries.join("examples").join(format!("fakecli{EXE_SUFFIX}"));
        let program = self.0.join(format!("{file}{EXE_SUFFIX}"));
        let pages = self.0.join(format!("{file}.pages"));
        fs::create_dir_all(&pages).unwrap();
        fs::hard_link(stand_in, program).expect("run `cargo test` first");
        if let Some(help) = help {
            fs::write(pages.join("root.txt"), help).unwrap();
        }
        self
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_argbreak"))
            .args(["installed", "deploy.sh"])
            .args(args)
            .current_dir(&self.0)
            .env("PATH", self.0.join("bin"))
            .output()
            .unwrap()
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn without_new_versions_programs_are_listed_and_not_started() {
    // It would fail if it was started.
    let computer = Computer::new("list", "gizmo --force\ngizmo --quiet\nmissing --force\n")
        .program("bin/gizmo", None)
        .program("bin/unused", None);
    let output = computer.run(&["--json"]);
    assert_eq!(output.status.code(), Some(0));
    let result = json(&output);
    assert_eq!(result["programs"].as_array().unwrap().len(), 0);
    let used = result["without_new"].as_array().unwrap();
    assert_eq!(used.len(), 1, "{used:?}");
    assert_eq!((&used[0]["name"], &used[0]["calls"]), (&"gizmo".into(), &2.into()));

    let text = stdout(&computer.run(&[]));
    assert!(text.starts_with("gizmo  2 calls"), "{text}");
    assert!(text.contains("--new"), "{text}");
}

#[test]
fn every_program_with_a_new_version_is_compared() {
    let computer = Computer::new("compare", "gizmo --force\nwidget --quiet\nsprocket --force\n")
        .program("bin/gizmo", Some(OLD))
        .program("bin/widget", Some(OLD))
        .program("bin/sprocket", Some(OLD))
        .program("new/gizmo_2.0.0_linux_amd64", Some(NEW))
        .program("new/widget-v3", Some(NEW));
    let output = computer.run(&["--new", "new"]);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let rows: Vec<&str> = text.lines().take(2).collect();
    assert_eq!(rows, ["gizmo   BREAKING  1 affected line", "widget  OK        1 call, no affected line"]);
    assert!(text.contains("deploy.sh:1:7: BREAKING"), "{text}");
    assert!(!text.contains("deploy.sh:3"), "{text}");
    assert!(text.contains("no new version given for  sprocket (1 call)"), "{text}");

    let result = json(&computer.run(&["--new", "new", "--json"]));
    assert_eq!(result["schema"], 1);
    assert_eq!(result["programs"][0]["scan"]["hits"][0]["finding"]["subject"], "--force");
    assert_eq!(result["programs"][1]["scan"]["hits"].as_array().unwrap().len(), 0);
    assert_eq!(result["without_new"][0]["name"], "sprocket");
}

#[test]
fn one_program_that_fails_does_not_stop_the_others() {
    let computer = Computer::new("fail", "gizmo --quiet\nwidget --quiet\n")
        .program("bin/gizmo", Some(OLD))
        .program("bin/widget", Some(OLD))
        .program("new/gizmo", None)
        .program("new/widget", Some(NEW));
    let output = computer.run(&["--new", "new"]);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(2), "{text}");
    assert!(text.starts_with("gizmo   FAILED  not compared: "), "{text}");
    assert!(text.contains("widget  OK "), "{text}");

    // Meant for a pull request, so it must not name directories of this machine.
    let page = stdout(&computer.run(&["--new", "new", "--format", "markdown"]));
    assert!(page.starts_with("## 2 updates checked, no breaking line found\n"), "{page}");
    assert!(page.contains("| `gizmo` |  | **failed** |"), "{page}");
    let root = computer.0.to_string_lossy().replace('\\', "/");
    assert!(!page.replace('\\', "/").contains(&root), "{page}");
}

#[test]
fn a_new_version_must_be_clear() {
    let computer = Computer::new("clear", "gizmo --force\n")
        .program("bin/gizmo", Some(OLD))
        .program("new/gizmo-1.0", Some(NEW))
        .program("new/gizmo-2.0", Some(NEW));
    let output = computer.run(&["--new", "new"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains("more than one new version"), "{}", stdout(&output));

    let installed = format!("bin/gizmo{EXE_SUFFIX}");
    let output = computer.run(&["--new", &installed]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains("the new version is the installed one"), "{}", stdout(&output));
}

#[test]
fn nothing_to_compare_is_not_a_good_result() {
    let computer = Computer::new("nothing", "gizmo --force\n")
        .program("bin/gizmo", Some(OLD))
        .program("new/other", Some(NEW));
    for (new, message) in [
        ("new", "the scripts call no installed program named other"),
        ("deploy.sh", "deploy.sh is not a program"),
        ("nowhere", "cannot read nowhere"),
        ("bin/gizmo.pages", "there is no program in --new"),
    ] {
        let output = computer.run(&["--new", new]);
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{new}: {error}");
        assert!(error.contains(message), "{new}: {error}");
    }
    let output = computer.run(&["--probe"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn every_program_gets_its_own_report() {
    let computer = Computer::new("report", "gizmo --force\nwidget --force\n")
        .program("bin/gizmo", Some(OLD))
        .program("bin/widget", Some(OLD))
        .program("new/gizmo", Some(NEW))
        .program("new/widget", Some(NEW));
    let output = computer.run(&["--new", "new", "--report", "update.html", "--report", "update.md"]);
    assert_eq!(output.status.code(), Some(1));
    for name in ["gizmo", "widget"] {
        for ending in ["html", "md"] {
            let page = fs::read_to_string(computer.0.join(format!("update-{name}.{ending}"))).unwrap();
            assert!(page.contains(name) && page.contains("deploy.sh:"), "{page}");
        }
    }
    assert!(!computer.0.join("update.html").exists());
}
