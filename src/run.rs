//! Runs one help command and captures what it prints.
//!
//! This is the only place that starts a program. The caller decides the
//! arguments; this module guarantees that the program gets no input, cannot run
//! past its time limit and cannot fill the memory.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub timeout: Duration,
    /// Bytes kept per stream. A program that prints more is stopped.
    pub output: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

#[derive(Debug)]
pub enum Failure {
    Start(io::Error),
    Timeout,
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

pub fn capture(program: &Path, args: &[String], dir: &Path, limits: Limits) -> Result<Output, Failure> {
    let mut command = Command::new(program);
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
    let mut child = command.spawn().map_err(Failure::Start)?;
    let stdout = child.stdout.take().map(|s| read_limited(s, limits.output));
    let stderr = child.stderr.take().map(|s| read_limited(s, limits.output));

    let deadline = Instant::now() + limits.timeout;
    let finished = wait(&mut child, deadline);
    if !finished {
        kill_tree(&mut child);
    }
    // A grandchild may keep the pipes open, so never wait for them without limit.
    let grace = Duration::from_millis(500);
    let stdout = stdout.and_then(|s| s.recv_timeout(grace).ok());
    let stderr = stderr.and_then(|s| s.recv_timeout(grace).ok());
    let (stdout, cut_out) = stdout.unwrap_or_default();
    let (stderr, cut_err) = stderr.unwrap_or_default();
    let truncated = cut_out || cut_err;
    if !finished && !truncated {
        return Err(Failure::Timeout);
    }
    Ok(Output {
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

fn wait(child: &mut Child, deadline: Instant) -> bool {
    let mut pause = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(16));
            }
            _ => return false,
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
    let id = child.id();
    #[cfg(unix)]
    let mut killer = {
        let mut kill = Command::new("kill");
        kill.args(["-KILL", "--", &format!("-{id}")]);
        kill
    };
    #[cfg(windows)]
    let mut killer = {
        let mut kill = Command::new("taskkill");
        kill.args(["/T", "/F", "/PID", &id.to_string()]);
        own_group(&mut kill);
        kill
    };
    let _ = killer.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
    let _ = child.wait();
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
        for attempt in 0..1000u32 {
            let path = base.join(format!("argbreak-{}-{attempt}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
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
    }
}
