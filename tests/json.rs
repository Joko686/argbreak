//! Other programs read `--json`. These documents must stay readable as they are:
//! new optional fields are fine, anything else needs a higher `schema`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::PathBuf;

use argbreak::installed::{Checked, Outcome, Used};
use argbreak::render;
use argbreak::report::{Kind, Report, SCHEMA, ScanReport};
use serde_json::{Value, json};

fn finding() -> Value {
    json!({
        "severity": "breaking",
        "kind": "flag-renamed",
        "command": "push",
        "subject": "--force",
        "message": "--force was renamed to --overwrite",
        "before": "--force",
        "after": "--overwrite",
        "replacement": "--overwrite",
        "uncertain": true,
        "probe": {
            "answer": "rejected",
            "command": "gizmo push --help --force",
            "detail": "error: unknown option '--force'"
        }
    })
}

/// A report in which every field has a value.
fn report() -> Value {
    let side = |version: &str| {
        json!({
            "name": "gizmo",
            "version": version,
            "commands": 2,
            "flags": 3,
            "lines": { "total": 12, "uncertain": 1 },
            "doubts": [
                { "command": "pull", "kind": "unread", "reason": "no answer within 10 s" },
                { "command": "", "kind": "line", "line": 4, "text": "-x --y", "reason": "unreadable-flag" }
            ]
        })
    };
    json!({
        "schema": 1,
        "old": side("1.4.0"),
        "new": side("2.0.0"),
        "findings": [finding()],
        "semver": { "suggested": "major", "actual": "minor" }
    })
}

fn scan() -> Value {
    json!({
        "files": 1,
        "calls": 2,
        "hits": [{
            "file": "scripts/deploy.sh",
            "line": 2,
            "column": 12,
            "width": 7,
            "text": "gizmo push --force",
            "finding": finding()
        }],
        "unresolved": [{
            "file": "scripts/deploy.sh",
            "line": 3,
            "text": "gizmo $ARGS",
            "reason": "the value of $ARGS is only known at run time"
        }]
    })
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn written(json: Result<String, String>) -> Value {
    serde_json::from_str(&json.unwrap()).unwrap()
}

#[test]
fn a_comparison_keeps_its_fields() {
    assert_eq!(SCHEMA, 1, "write down the new format here and in the documentation");
    let (report, scan): (Report, ScanReport) = (read(&self::report()), read(&self::scan()));
    assert_eq!(written(render::json(&report, None)), self::report());

    let mut expected = self::report();
    expected["scan"] = self::scan();
    assert_eq!(written(render::json(&report, Some(&scan))), expected);
}

#[test]
fn a_check_of_installed_programs_keeps_its_fields() {
    let used = |name: &str| Used { name: name.into(), installed: PathBuf::from("bin").join(name), calls: 2 };
    let programs = [
        Checked {
            used: used("gizmo"),
            new: Some("new".into()),
            outcome: Outcome::Compared { report: Box::new(read(&report())), scan: read(&scan()) },
        },
        Checked { used: used("widget"), new: None, outcome: Outcome::Failed { error: "why".into() } },
    ];
    let path = |name: &str| PathBuf::from("bin").join(name);
    let expected = json!({
        "schema": 1,
        "programs": [
            { "name": "gizmo", "installed": path("gizmo"), "calls": 2, "new": "new",
              "report": report(), "scan": scan() },
            { "name": "widget", "installed": path("widget"), "calls": 2, "error": "why" }
        ],
        "without_new": [{ "name": "sprocket", "installed": path("sprocket"), "calls": 2 }]
    });
    assert_eq!(written(render::installed::json(&programs, &[used("sprocket")])), expected);
}

#[test]
fn words_keep_their_spelling() {
    let same = |words: &[&str], back: &dyn Fn(Value) -> Value| {
        for word in words {
            assert_eq!(back(json!(word)), json!(word));
        }
    };
    let finding_with = |field: &'static str| {
        move |word: Value| {
            let mut value = finding();
            value[field] = word;
            let finding: argbreak::report::Finding = read(&value);
            serde_json::to_value(finding).unwrap()[field].clone()
        }
    };
    same(&["breaking", "risky", "compatible"], &finding_with("severity"));
    same(&["accepted", "rejected", "unclear", "not-tried"], &|word| {
        serde_json::to_value(read::<argbreak::report::Answer>(&word)).unwrap()
    });
    same(&["patch", "minor", "major"], &|word| {
        serde_json::to_value(read::<argbreak::report::Bump>(&word)).unwrap()
    });
    let kinds = [
        "command-removed",
        "command-renamed",
        "command-added",
        "command-alias-removed",
        "command-alias-added",
        "command-deprecated",
        "command-unread",
        "flag-removed",
        "flag-renamed",
        "flag-added",
        "flag-alias-removed",
        "flag-alias-added",
        "flag-deprecated",
        "flag-rebound",
        "flag-needs-value",
        "flag-takes-no-value",
        "flag-value-optional",
        "flag-required",
        "flag-optional",
        "default-changed",
        "choice-removed",
        "choice-added",
        "choices-restricted",
        "choices-lifted",
        "arg-added",
        "arg-removed",
        "arg-required",
        "arg-optional",
        "arg-moved",
        "arg-single",
        "arg-repeatable",
    ];
    same(&kinds, &|word| serde_json::to_value(read::<Kind>(&word)).unwrap());
}
