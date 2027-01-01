//! Compares the command-line interfaces of two versions of a program.
//!
//! The pieces, in the order data flows through them:
//!
//! 1. [`target`] finds the program, [`run`] starts it, [`crawl`] walks its help.
//! 2. [`parse`] reads each page into the [`model`].
//! 3. [`diff`] compares two models and produces a [`report`].
//! 4. [`scan`] looks for script lines that the report affects.
//! 5. [`render`] prints the result; [`snapshot`] stores a model as JSON.
//!
//! [`progress`] tells another program how far all this is.
//!
//! The library exists for the binary and its tests. Its API may change in any
//! release.

pub mod cli;
pub mod crawl;
pub mod diff;
pub mod installed;
pub mod model;
pub mod parse;
pub mod probe;
pub mod progress;
pub mod render;
pub mod report;
pub mod run;
pub mod scan;
pub mod snapshot;
pub mod target;
