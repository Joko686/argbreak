//! commander (Node.js). `tool init|new` in the usage line names an alias.

use super::generic::{self, read_with};
use super::layout::strip_usage;
use super::text::HelpText;
use super::{Context, HelpParser, Page};
use crate::model::Dialect;

pub struct Commander;

impl HelpParser for Commander {
    fn dialect(&self) -> Dialect {
        Dialect::Commander
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        // Texts that commander writes itself.
        let own = ["display help for command", "output the version number"];
        let found = help.filled().any(|l| own.iter().any(|text| l.text.contains(text)));
        if found { 90 } else { 0 }
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        let mut page = read_with(help, context, |form| form.to_owned(), |_, _| {});
        if let Some(own) = context.path.last() {
            let usage = help.filled().find_map(|l| strip_usage(&l.text)).unwrap_or_default();
            let word = usage.split_whitespace().find(|w| w.split('|').any(|name| name == own));
            for alias in word.into_iter().flat_map(|w| w.split('|')) {
                if alias != own && generic::is_alias(alias) && !page.aliases.iter().any(|a| a == alias) {
                    page.aliases.push(alias.to_owned());
                }
            }
        }
        page
    }
}
