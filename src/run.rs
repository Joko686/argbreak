//! Runs one command and captures what it prints.
//!
//! This is the only place that starts a program. The caller decides the
//! arguments; this module guarantees that the program gets no input, cannot run
//! past its time limit and cannot fill the memory.
//!
//! It also knows every program and temporary directory that still exists, so
//! that [`cancel`] can get rid of them.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub timeout: Duration,
    /// Bytes kept per stream. A program that prints more is stopped.
    pub output: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    /// Exit code, or `None` if the program was stopped.
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

#[derive(Debug)]
pub enum Failure {
    Start(io::Error),
    Timeout,
}

/// What the program gets to see of the user's environment.
#[derive(Debug, Clone, Copy)]
pub enum Surroundings<'a> {
    /// The environment of argbreak itself.
    Inherited,
    /// Only what a program needs to start. Tokens and settings stay out, and
    /// this empty directory takes the place of the home directory.
    Sealed { home: &'a Path },
}

/// Variables that make programs print plain, wide, English text and keep them
/// from opening a pager.
const SET: &[(&str, &str)] = &[
    ("NO_COLOR", "1"),
    ("CLICOLOR", "0"),
    ("TERM", "dumb"),
    ("COLUMNS", "200"),
    ("PAGER", "cat"),
    ("MANPAGER", "cat"),
    ("GIT_PAGER", "cat"),
    ("GH_PAGER", "cat"),
    ("AWS_PAGER", ""),
    ("CI", "1"),
    ("LC_ALL", "C.UTF-8"),
    ("LANG", "C.UTF-8"),
    ("LANGUAGE", "en"),
    ("PYTHONIOENCODING", "utf-8"),
    ("PYTHONDONTWRITEBYTECODE", "1"),
];
const REMOVE: &[&str] = &["FORCE_COLOR", "CLICOLOR_FORCE", "LESS"];

/// All that a sealed program inherits: where programs and system files are.
const NEEDED: &[&str] = &[
    "PATH",
    "LD_LIBRARY_PATH",
    "JAVA_HOME",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "OS",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
];
/// Where programs look for settings and put their caches.
const HOMES: &[&str] = &[
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "TMPDIR",
    "TEMP",
    "TMP",
];
/// A proxy that does not answer. It keeps programs that respect these variables
/// off the network. Programs are free to ignore them.
const PROXIES: &[&str] =
    &["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];
const DEAD_PROXY: &str = "http://127.0.0.1:9";

/// What has to go if the run is cancelled.
struct Live {
    cancelled: bool,
    programs: BTreeSet<u32>,
    dirs: BTreeSet<PathBuf>,
}

static LIVE: Mutex<Live> =
    Mutex::new(Live { cancelled: false, programs: BTreeSet::new(), dirs: BTreeSet::new() });

/// The exit code of a cancelled run, as shells report Ctrl+C.
const CANCELLED: i32 = 130;

fn lock() -> MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The list, unless the run is cancelled. Then the caller never returns: what it
/// would report next is a result of the cancelling, and the process ends soon.
fn live() -> MutexGuard<'static, Live> {
    let live = lock();
    if !live.cancelled {
        return live;
    }
    drop(live);
    loop {
        thread::park();
    }
}

/// Waits for the end of the process if the run is cancelled. Call it before
/// anything that must not happen then.
pub fn halt_if_cancelled() {
    drop(live());
}

/// Runs `work` so that a cancel waits for it. For writing files, which would
/// otherwise be left half written.
pub fn uninterrupted<T>(work: impl FnOnce() -> T) -> T {
    let _live = live();
    work()
}

/// Stops every program that was started, with its children, removes the
/// temporary directories and ends the process. Programs are started while the
/// list is locked, so none can slip through or be started afterwards.
pub fn cancel() -> ! {
    let mut live = lock();
    live.cancelled = true;
    let programs: Vec<u32> = std::mem::take(&mut live.programs).into_iter().collect();
    let dirs = std::mem::take(&mut live.dirs);
    drop(live);
    kill_trees(&programs);
    // Windows keeps the directory of a program that is still ending.
    let deadline = Instant::now() + Duration::from_secs(1);
    for dir in dirs {
        while std::fs::remove_dir_all(&dir).is_err() && dir.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
    }
    std::process::exit(CANCELLED)
}

pub fn capture(
    program: &Path,
    args: &[String],
    dir: &Path,
    surroundings: Surroundings<'_>,
    limits: Limits,
) -> Result<Output, Failure> {
    let mut command = Command::new(program);
    if let Surroundings::Sealed { home } = surroundings {
        command.env_clear();
        command.envs(NEEDED.iter().filter_map(|name| Some((name, std::env::var_os(name)?))));
        command.envs(HOMES.iter().map(|name| (name, home)));
        command.envs(PROXIES.iter().map(|name| (name, DEAD_PROXY)));
    }
    command
        .args(args)
        .current_dir(dir)
        .envs(SET.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in REMOVE {
        command.env_remove(name);
    }
    own_group(&mut command);
    let mut list = live();
    let mut child = command.spawn().map_err(Failure::Start)?;
    let id = child.id();
    list.programs.insert(id);
    drop(list);
    let stdout = child.stdout.take().map(|s| read_limited(s, limits.output));
    let stderr = child.stderr.take().map(|s| read_limited(s, limits.output));

    let deadline = Instant::now() + limits.timeout;
    let status = wait(&mut child, deadline);
    if status.is_none() {
        kill_tree(&mut child);
    }
    // A grandchild may keep the pipes open, so never wait for them without limit.
    let grace = Duration::from_millis(500);
    let stdout = stdout.and_then(|s| s.recv_timeout(grace).ok());
    let stderr = stderr.and_then(|s| s.recv_timeout(grace).ok());
    let (stdout, cut_out) = stdout.unwrap_or_default();
    let (stderr, cut_err) = stderr.unwrap_or_default();
    let truncated = cut_out || cut_err;
    live().programs.remove(&id);
    if status.is_none() && !truncated {
        return Err(Failure::Timeout);
    }
    Ok(Output {
        status: status.and_then(|s| s.code()),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        truncated,
    })
}

/// Reads on a separate thread and sends the result once the stream ends or the
/// limit is reached. Dropping the stream then makes the writer fail.
fn read_limited(stream: impl Read + Send + 'static, limit: usize) -> Receiver<(Vec<u8>, bool)> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let most = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
        // An error ends the stream; what was read so far still counts.
        let _ = stream.take(most).read_to_end(&mut bytes);
        let cut = bytes.len() > limit;
        bytes.truncate(limit);
        let _ = sender.send((bytes, cut));
    });
    receiver
}

fn wait(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    let mut pause = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(16));
            }
            _ => return None,
        }
    }
}

#[cfg(unix)]
fn own_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn own_group(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Stops the program and everything it started.
fn kill_tree(child: &mut Child) {
    kill_trees(&[child.id()]);
    let _ = child.kill();
    let _ = child.wait();
}

/// On Windows a child is only found while its parents still run, and one that is
/// born while `taskkill` works can be missed. Closing that gap takes a job
/// object, which the standard library does not offer.
fn kill_trees(ids: &[u32]) {
    if ids.is_empty() {
        return;
    }
    #[cfg(unix)]
    let mut killer = {
        let mut kill = Command::new("kill");
        kill.args(["-KILL", "--"]).args(ids.iter().map(|id| format!("-{id}")));
        kill
    };
    #[cfg(windows)]
    let mut killer = {
        let mut kill = Command::new("taskkill");
        kill.args(["/T", "/F"]);
        for id in ids {
            kill.args(["/PID", &id.to_string()]);
        }
        kill
    };
    // Its own group, so that a second Ctrl+C does not stop the one that stops.
    own_group(&mut killer);
    let _ = killer.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Replaces the path of a temporary directory. It is another one in every run,
/// which would look like a change.
pub fn hide(text: &str, dir: &Path, name: &str) -> String {
    // macOS reports the directory behind a link. That path contains the other
    // one, so it goes first.
    let real = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    text.replace(real.to_string_lossy().as_ref(), name).replace(dir.to_string_lossy().as_ref(), name)
}

/// An empty directory that is removed again. Programs run in it, so a program
/// that ignores the help flag and writes files does not hit the user's project.
#[derive(Debug)]
pub struct Scratch {
    path: PathBuf,
}

impl Scratch {
    pub fn new() -> io::Result<Self> {
        let base = std::env::temp_dir();
        let mut list = live();
        for attempt in 0..1000u32 {
            let path = base.join(format!("argbreak-{}-{attempt}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    list.dirs.insert(path.clone());
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("no free name for a temporary directory"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether a program left something behind.
    pub fn is_used(&self) -> bool {
        std::fs::read_dir(&self.path).is_ok_and(|mut entries| entries.next().is_some())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
        lock().dirs.remove(&self.path);
    }
}

/// A run that was killed could not clean up. Its directories are only removed
/// after a day: no run takes that long, and the number in the name cannot tell
/// whether its process still lives, because systems use such numbers again.
const LEFT_OVER: Duration = Duration::from_secs(24 * 60 * 60);

/// Removes the directories that earlier runs left behind.
pub fn remove_left_overs() {
    sweep(&std::env::temp_dir(), SystemTime::now());
}

fn sweep(base: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(base) else { return };
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(is_scratch_name) {
            continue;
        }
        // This does not follow links, so a link is no directory here.
        let Ok(meta) = entry.metadata() else { continue };
        let age = meta.modified().ok().and_then(|at| now.duration_since(at).ok());
        if meta.is_dir() && age.is_some_and(|age| age > LEFT_OVER) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Exactly `argbreak-<pid>-<n>`.
fn is_scratch_name(name: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let rest = name.strip_prefix("argbreak-").and_then(|rest| rest.split_once('-'));
    rest.is_some_and(|(pid, n)| number(pid) && number(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_directories_of_runs_are_removed() {
        let base = Scratch::new().unwrap();
        let dir = |name: &str| {
            let path = base.path().join(name);
            std::fs::create_dir_all(path.join("inside")).unwrap();
            path
        };
        let old = dir("argbreak-123-0");
        let others =
            ["argbreak-test-1-0", "argbreak-1", "argbreak-1-0-x", "argbreak--0", "other-1-0"].map(dir);
        let file = base.path().join("argbreak-9-9");
        std::fs::write(&file, "x").unwrap();
        #[cfg(unix)]
        let link = {
            let link = base.path().join("argbreak-7-7");
            std::os::unix::fs::symlink(&others[0], &link).unwrap();
            link
        };

        sweep(base.path(), SystemTime::now());
        assert!(old.exists(), "it is not a day old yet");

        sweep(base.path(), SystemTime::now() + LEFT_OVER + Duration::from_secs(60));
        assert!(!old.exists());
        assert!(others.iter().all(|p| p.join("inside").exists()));
        assert!(file.exists());
        #[cfg(unix)]
        assert!(link.symlink_metadata().is_ok());
    }
}
