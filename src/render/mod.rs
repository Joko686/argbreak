//! Turns reports into text for terminals, Markdown and JSON.

mod clean;
pub mod installed;
pub mod markdown;
mod phrase;
pub mod report;
pub mod text;

use serde::Serialize;

use crate::report::{Report, ScanReport};

#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub color: bool,
    /// Terminal width in columns.
    pub width: usize,
    /// Also show compatible changes and every line in doubt.
    pub all: bool,
}

#[derive(Serialize)]
struct Json<'a> {
    #[serde(flatten)]
    report: &'a Report,
    #[serde(skip_serializing_if = "Option::is_none")]
    scan: Option<&'a ScanReport>,
}

/// The whole result as one JSON object. Nothing is left out or shortened.
pub fn json(report: &Report, scan: Option<&ScanReport>) -> Result<String, String> {
    pretty(&Json { report, scan })
}

fn pretty(value: &impl Serialize) -> Result<String, String> {
    let mut json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    json.push('\n');
    Ok(json)
}
