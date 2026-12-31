//! Go's `flag` package: `Usage of tool:` and names behind a single dash.

use super::generic::read;
use super::text::HelpText;
use super::{Context, HelpParser, Page};
use crate::model::Dialect;

pub struct GoFlag;

impl HelpParser for GoFlag {
    fn dialect(&self) -> Dialect {
        Dialect::GoFlag
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        let header = |text: &str| text.starts_with("Usage of ") && text.ends_with(':');
        if help.filled().any(|l| header(&l.text)) { 85 } else { 0 }
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        let mut page = read(help, context);
        // A long program path keeps the header from being read as a title.
        if page.summary.starts_with("Usage of ") {
            page.summary.clear();
        }
        page
    }
}
