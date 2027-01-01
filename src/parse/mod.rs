//! Reads help output into the interface model.
//!
//! [`HelpParser`] is the seam for framework support. A parser says how sure it is
//! that a page is written in its layout; the surest one reads the page. The
//! generic parser accepts everything, so no page goes unread.
//!
//! The rule for every parser: a line that is not understood becomes an
//! [`Uncertain`] entry. It is never dropped and never guessed at.

pub mod argparse;
mod bracket;
pub mod clap;
pub mod click;
pub mod cobra;
pub mod commander;
pub mod describe;
pub mod fang;
pub mod generic;
pub mod goflag;
pub mod layout;
pub mod rows;
pub mod spec;
pub mod text;
pub mod usage;

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Arg, Dialect, Flag, Lines, Takes, Uncertain};
use text::HelpText;

/// Where a help page comes from.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    pub program: &'a str,
    /// Subcommand names that lead to this page, empty for the program itself.
    pub path: &'a [String],
}

/// Everything read from one help page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub dialect: Dialect,
    pub summary: String,
    /// Version number, if the page states one.
    pub version: Option<String>,
    pub aliases: Vec<String>,
    pub deprecated: bool,
    pub flags: Vec<Flag>,
    pub args: Vec<Arg>,
    pub subcommands: Vec<Subcommand>,
    pub uncertain: Vec<Uncertain>,
    pub lines: Lines,
    index: Index,
}

/// Finds flags and commands by name without searching the lists, so that a huge
/// page takes no longer per entry than a small one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Index {
    /// Spelling to position in `flags`.
    flags: BTreeMap<String, usize>,
    commands: BTreeSet<String>,
}

/// A command as its parent lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subcommand {
    pub name: String,
    pub aliases: Vec<String>,
    pub summary: String,
    pub deprecated: bool,
}

pub trait HelpParser: Sync {
    fn dialect(&self) -> Dialect;

    /// 0 for "not my layout" up to 100 for an unmistakable mark of the framework.
    fn confidence(&self, help: &HelpText) -> u8;

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page;
}

/// Every known parser. On a tie the earlier one wins.
pub fn parsers() -> &'static [&'static dyn HelpParser] {
    &[
        &clap::Clap,
        &fang::Fang,
        &cobra::Cobra,
        &argparse::Argparse,
        &click::Click,
        &commander::Commander,
        &goflag::GoFlag,
        &generic::Generic,
    ]
}

/// Reads a page with the parser that is surest about it.
pub fn parse(help: &HelpText, context: Context<'_>) -> Page {
    let mut best: (&dyn HelpParser, u8) = (&generic::Generic, 0);
    for parser in parsers() {
        let confidence = parser.confidence(help);
        if confidence > best.1 {
            best = (*parser, confidence);
        }
    }
    let mut page = best.0.parse(help, context);
    page.dialect = best.0.dialect();
    if page.dialect != Dialect::Clap {
        for flag in page.flags.iter_mut().filter(|f| f.takes == Takes::Value) {
            flag.attached = false;
        }
    }
    page.finish(help);
    page
}

/// Whether the page describes an interface at all. Output without a usage line,
/// a flag or a command is most likely not help.
pub fn looks_like_help(help: &HelpText, page: &Page) -> bool {
    let has_usage = help.filled().any(|l| layout::strip_usage(&l.text).is_some());
    let listed = page.flags.len() + page.subcommands.len();
    // Go's flag package prints no usage line, and a program may have one flag.
    let go = page.dialect == Dialect::GoFlag && listed > 0;
    (has_usage && help.filled().count() > 1) || listed > 1 || go
}

/// Whether `name` can be passed to a program as a subcommand. Never true for
/// anything that starts with a dash, so a crawl cannot pick up stray flags.
pub fn is_command_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "-_.:+@".contains(c))
        && name.len() <= 64
}

impl Page {
    /// The listed flag with this spelling.
    fn flag_mut(&mut self, name: &str) -> Option<&mut Flag> {
        let at = *self.index.flags.get(name)?;
        self.flags.get_mut(at)
    }

    fn has_command(&self, name: &str) -> bool {
        self.index.commands.contains(name)
    }

    /// Lists a command unless its name is listed already.
    fn add_command(&mut self, command: Subcommand) {
        if self.index.commands.insert(command.name.clone()) {
            self.subcommands.push(command);
        }
    }

    fn finish(&mut self, help: &HelpText) {
        self.uncertain.sort_by_key(|u| u.line);
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        self.lines = Lines { total: count(help.filled().count()), uncertain: count(self.uncertain.len()) };
    }
}
