//! fang, which draws the help of newer cobra programs such as goreleaser. It
//! does not show whether a flag takes a value, which `diff` has to know.

use super::generic::read_with;
use super::text::HelpText;
use super::{Context, HelpParser, Page};
use crate::model::Dialect;

/// Stands for all flags in usage lines and in the list of commands.
const FLAGS: &str = "[--flags]";

pub struct Fang;

impl HelpParser for Fang {
    fn dialect(&self) -> Dialect {
        Dialect::Fang
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        let usage = help.filled().any(|l| l.indent == 0 && l.text == "USAGE");
        let flags = || help.filled().any(|l| l.text.ends_with(FLAGS) || l.text.contains("[--flags]  "));
        if usage && flags() { 95 } else { 0 }
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        read_with(help, context, |form| form.replace(FLAGS, "[flags]"), |_, _| {})
    }
}
