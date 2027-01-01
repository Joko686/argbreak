//! Lines for `--progress json`: one object per line on standard error, for
//! programs that show how far a run is. Other command line tools of the author
//! use the same five fields, so none of them may be renamed or left out.
//!
//! The default of both types is silent.

use std::fmt::Display;
use std::io::{self, Write};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

/// The shortest time between two `step` lines of a phase.
const PAUSE: Duration = Duration::from_millis(100);

/// Whether anybody wants to hear about this run.
#[derive(Debug, Clone, Copy, Default)]
pub struct Progress {
    on: bool,
}

impl Progress {
    pub fn json() -> Self {
        Self { on: true }
    }

    /// Starts a phase and says so.
    pub fn phase(self, name: &'static str, total: Option<u64>) -> Phase {
        let phase = Phase { on: self.on, name, state: Mutex::new(State { total, ..State::default() }) };
        if phase.on {
            write("started", name, 0, total, "started");
        }
        phase
    }
}

/// One phase of a run. Threads may share it: a line is written while the counts
/// are locked, so that they never fall from one line to the next.
#[derive(Debug, Default)]
pub struct Phase {
    on: bool,
    name: &'static str,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    done: u64,
    total: Option<u64>,
    written: Option<Instant>,
    /// The message of a step that came too soon after the one before.
    held: Option<String>,
}

impl Phase {
    /// Adds to the number of things to do.
    pub fn expect(&self, more: usize) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.total = Some(state.total.unwrap_or(0).saturating_add(count(more)));
    }

    /// States the number of things to do, once it is known.
    pub fn found(&self, total: usize, message: impl Display) {
        self.step(message, |state| state.total = Some(count(total)));
    }

    /// One more thing is done.
    pub fn advance(&self, message: impl Display) {
        self.step(message, |state| state.done = state.done.saturating_add(1));
    }

    /// Only for a phase that succeeded. One that failed just stops.
    pub fn finish(self) {
        if !self.on {
            return;
        }
        let mut state = self.state.into_inner().unwrap_or_else(PoisonError::into_inner);
        if let Some(message) = state.held.take() {
            write("step", self.name, state.done, state.total, &message);
        }
        write("finished", self.name, state.total.unwrap_or(state.done), state.total, "finished");
    }

    fn step(&self, message: impl Display, change: impl FnOnce(&mut State)) {
        if !self.on {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);
        if state.written.is_some_and(|at| at.elapsed() < PAUSE) {
            state.held = Some(message.to_string());
        } else {
            state.held = None;
            state.written = Some(Instant::now());
            write("step", self.name, state.done, state.total, &message.to_string());
        }
    }
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[derive(Serialize)]
struct Line<'a> {
    event: &'a str,
    name: &'a str,
    done: u64,
    total: Option<u64>,
    message: &'a str,
}

fn write(event: &str, name: &str, done: u64, total: Option<u64>, message: &str) {
    if let Ok(mut line) = serde_json::to_string(&Line { event, name, done, total, message }) {
        line.push('\n');
        // One call, so that lines of two threads cannot mix. Whoever closed the
        // pipe no longer wants to know, which is no reason to stop.
        let _ = io::stderr().write_all(line.as_bytes());
    }
}
