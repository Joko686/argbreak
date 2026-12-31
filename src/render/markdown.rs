//! Markdown for pull request comments and job summaries.

use super::Style;
use crate::report::{Report, ScanReport};

pub fn render(report: &Report, scan: Option<&ScanReport>, _style: Style) -> String {
    let hits = scan.map_or(0, |s| s.hits.len());
    format!("{} findings, {hits} affected lines\n", report.findings.len())
}
