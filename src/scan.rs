//! Finds the script lines that a change breaks.

use std::path::PathBuf;

use crate::model::Interface;
use crate::report::{Report, ScanReport};

/// Searches `paths` for calls that worked with `old` and are affected by `report`.
pub fn scan(
    _old: &Interface,
    _new: &Interface,
    _report: &Report,
    _paths: &[PathBuf],
) -> Result<ScanReport, String> {
    Err("scanning is not implemented yet".into())
}
