//! Finds out which installed programs scripts use and which of them have a new
//! version at hand, so that an update can be checked before it is made.
//!
//! Nothing is started or downloaded here. New versions are files that the user
//! names, such as the directory an archive was unpacked to.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::report::{Report, ScanReport};
use crate::{scan, target};

/// Archives and virtual environments keep their programs at most this deep.
const MAX_DEPTH: usize = 3;
/// A directory with more entries is not an unpacked program.
const MAX_ENTRIES: usize = 20_000;

/// Always there and not updated on their own. Only left out of the list of
/// programs without a new version.
const EVERYWHERE: &[&str] = &[
    "[", "basename", "cat", "chmod", "chown", "cp", "cut", "date", "dirname", "du", "echo", "env", "expr",
    "false", "find", "grep", "head", "id", "kill", "ln", "ls", "mkdir", "mktemp", "mv", "printf", "pwd",
    "rm", "rmdir", "sed", "sleep", "sort", "tail", "tee", "test", "touch", "tr", "true", "uname", "uniq",
    "wc", "where", "which", "whoami",
];

/// An installed program that scripts call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Used {
    pub name: String,
    /// The file that scripts get when they say `name`.
    pub installed: PathBuf,
    pub calls: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// With the new version to compare it with.
    pub ready: Vec<(Used, PathBuf)>,
    pub without_new: Vec<Used>,
    /// Programs that cannot be compared, with the reason.
    pub stuck: Vec<(Used, String)>,
}

/// The result for one program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checked {
    #[serde(flatten)]
    pub used: Used,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<PathBuf>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Outcome {
    Compared { report: Box<Report>, scan: ScanReport },
    Failed { error: String },
}

/// Searches `paths` for calls of installed programs and `new` for their new
/// versions.
pub fn plan(paths: &[PathBuf], new: &[PathBuf]) -> Result<Plan, String> {
    let known: RefCell<BTreeMap<String, Option<PathBuf>>> = RefCell::default();
    let locate = |name: &str| {
        // A name with a slash or a variable is not looked up on the path.
        let plain = !name.is_empty() && !name.contains(['/', '\\', '$', '*', '%']);
        let mut known = known.borrow_mut();
        known.entry(name.to_owned()).or_insert_with(|| target::on_path(name).filter(|_| plain)).clone()
    };
    let used = scan::programs(paths, &|name| locate(name).is_some())?;
    let candidates = candidates(new)?;
    let mut plan = Plan::default();
    for (name, calls) in used {
        let Some(installed) = locate(&name) else { continue };
        let used = Used { name, installed, calls };
        match candidates.get(&key(&used.name)).map(Vec::as_slice) {
            None | Some([]) => {
                if !EVERYWHERE.contains(&used.name.as_str()) {
                    plan.without_new.push(used);
                }
            }
            Some([only]) if same_file(only, &used.installed) => {
                plan.stuck.push((used, "the new version is the installed one".into()));
            }
            Some([only]) => plan.ready.push((used, only.clone())),
            Some([first, second, ..]) => {
                let why = format!("more than one new version: {}, {}", first.display(), second.display());
                plan.stuck.push((used, why));
            }
        }
    }
    if !new.is_empty() && plan.ready.is_empty() && plan.stuck.is_empty() {
        return Err(unused(&candidates));
    }
    Ok(plan)
}

/// Nothing to compare must not look like a good result.
fn unused(candidates: &BTreeMap<String, Vec<PathBuf>>) -> String {
    let names: Vec<&str> = candidates.keys().map(String::as_str).take(5).collect();
    match candidates.len() {
        0 => "there is no program in --new".into(),
        count => {
            let more = if count > names.len() { ", ..." } else { "" };
            format!("the scripts call no installed program named {}{more}", names.join(", "))
        }
    }
}

/// Every program in `new` by its plain name. Of several with the same name, the
/// ones closest to the top count.
fn candidates(new: &[PathBuf]) -> Result<BTreeMap<String, Vec<PathBuf>>, String> {
    let mut found: BTreeMap<String, (usize, Vec<PathBuf>)> = BTreeMap::new();
    for path in new {
        let meta = fs::metadata(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let path = std::path::absolute(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut programs = Vec::new();
        if meta.is_dir() {
            let mut left = MAX_ENTRIES;
            collect(&path, 0, &mut left, &mut programs);
        } else if target::is_program(&path) {
            programs.push((0, path));
        } else {
            return Err(format!("{} is not a program", path.display()));
        }
        programs.sort();
        for (depth, program) in programs {
            let name = key(scan::plain_name(&target::stem(&program.to_string_lossy())));
            let (best, files) = found.entry(name).or_insert((depth, Vec::new()));
            if depth < *best {
                *best = depth;
                files.clear();
            }
            if depth == *best && !files.contains(&program) {
                files.push(program);
            }
        }
    }
    Ok(found.into_iter().map(|(name, (_, files))| (name, files)).collect())
}

fn collect(dir: &Path, depth: usize, left: &mut usize, found: &mut Vec<(usize, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if *left == 0 {
            return;
        }
        *left -= 1;
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                collect(&path, depth + 1, left, found);
            }
        } else if target::is_program(&path) {
            found.push((depth, path));
        }
    }
}

/// Windows does not tell `GH` from `gh`.
fn key(name: &str) -> String {
    if cfg!(windows) { name.to_lowercase() } else { name.to_owned() }
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}
