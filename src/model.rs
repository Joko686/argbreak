//! The interface model: everything argbreak knows about one version of a program.
//!
//! A snapshot file is this model as JSON. Every collection has a fixed order and
//! nothing depends on time or machine, so the same program gives the same file.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Version of the snapshot format. Raise it when old files can no longer be read.
pub const SCHEMA: u32 = 1;

/// The whole command-line interface of one version of a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interface {
    pub schema: u32,
    /// Program name as a script would type it, without directory or `.exe`.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Keyed by the space-joined command path; the program itself is `""`.
    pub commands: BTreeMap<String, Command>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    pub dialect: Dialect,
    #[serde(default)]
    pub status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deprecated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<Flag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<Arg>,
    /// Help lines that could not be read with confidence. Never dropped silently.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncertain: Vec<Uncertain>,
    #[serde(default)]
    pub lines: Lines,
}

/// Whether the help page of a command was read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "state", content = "reason")]
pub enum Status {
    #[default]
    Read,
    /// Left out on purpose, such as `help` itself or a `--skip` match.
    Skipped,
    /// Listed by its parent, but its own page could not be read. The text says why.
    Unread(String),
}

/// The help layout a page was read as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dialect {
    Clap,
    Cobra,
    /// cobra with the help layout of fang, which leaves out the values of flags.
    Fang,
    Argparse,
    Click,
    Commander,
    GoFlag,
    /// GNU-style or any other sectioned layout.
    #[default]
    Generic,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flag {
    /// Every spelling with its dashes, in the order the help lists them.
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Takes::is_nothing")]
    pub takes: Takes,
    /// The help shows the value behind `=`. An optional value then never is the
    /// next word. For a required one only clap is that strict, others merely
    /// recommend it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub attached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeatable: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deprecated: bool,
    /// Listed as global or inherited, so it also exists on the parent.
    #[serde(default, skip_serializing_if = "is_false")]
    pub global: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// Whether a flag consumes a value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Takes {
    #[default]
    Nothing,
    /// `--color[=WHEN]`
    OptionalValue,
    Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arg {
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeatable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// One help line that was not understood, or only half understood.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uncertain {
    /// 1-based line in the help output.
    pub line: u32,
    pub text: String,
    pub reason: Doubt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Doubt {
    /// Starts like a flag, but the spelling could not be read.
    UnreadableFlag,
    /// Sits in a list of commands or arguments, but is not a readable entry.
    UnreadableRow,
    /// Prose mentions a flag that no list contains.
    UnlistedFlag,
    /// Two entries claim the same flag with different meanings.
    ConflictingFlag,
    /// The output was cut off at the size limit.
    Truncated,
}

/// How much of a help page was read. Blank lines do not count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub total: u32,
    pub uncertain: u32,
}

impl Interface {
    pub fn new(name: impl Into<String>) -> Self {
        Self { schema: SCHEMA, name: name.into(), version: None, commands: BTreeMap::new() }
    }

    pub fn root(&self) -> Option<&Command> {
        self.commands.get("")
    }

    /// Direct children of `path`, as `(leaf name, full path, command)`.
    pub fn children(&self, path: &str) -> impl Iterator<Item = (&str, &str, &Command)> {
        self.commands.iter().filter_map(move |(key, command)| {
            let leaf =
                if path.is_empty() { key.as_str() } else { key.strip_prefix(path)?.strip_prefix(' ')? };
            (!leaf.is_empty() && !leaf.contains(' ')).then_some((leaf, key.as_str(), command))
        })
    }

    /// The child of `path` that `token` selects, by name or by alias.
    pub fn child(&self, path: &str, token: &str) -> Option<(&str, &Command)> {
        let mut by_alias = None;
        for (leaf, key, command) in self.children(path) {
            if leaf == token {
                return Some((key, command));
            }
            if by_alias.is_none() && command.aliases.iter().any(|a| a == token) {
                by_alias = Some((key, command));
            }
        }
        by_alias
    }

    /// The flag `name` as seen from `path`: its own flags first, then global
    /// flags of the commands above it. Returns the path that declares it.
    pub fn flag(&self, path: &str, name: &str) -> Option<(&str, &Flag)> {
        let (key, command) = self.commands.get_key_value(path)?;
        if let Some(flag) = command.flag(name) {
            return Some((key.as_str(), flag));
        }
        let mut above = path;
        while !above.is_empty() {
            above = above.rsplit_once(' ').map_or("", |(parent, _)| parent);
            if let Some((key, command)) = self.commands.get_key_value(above)
                && let Some(flag) = command.flag(name).filter(|f| f.global)
            {
                return Some((key.as_str(), flag));
            }
        }
        None
    }

    /// Lines read and lines in doubt, over all commands.
    pub fn lines(&self) -> Lines {
        self.commands.values().fold(Lines::default(), |sum, c| Lines {
            total: sum.total.saturating_add(c.lines.total),
            uncertain: sum.uncertain.saturating_add(c.lines.uncertain),
        })
    }
}

impl Command {
    pub fn flag(&self, name: &str) -> Option<&Flag> {
        self.flags.iter().find(|f| f.has(name))
    }

    pub fn is_read(&self) -> bool {
        self.status == Status::Read
    }
}

impl Flag {
    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    /// The spelling to show people: the first long one, else the first.
    pub fn label(&self) -> &str {
        self.names.iter().find(|n| n.starts_with("--")).or(self.names.first()).map_or("", String::as_str)
    }
}

impl Takes {
    pub fn is_nothing(&self) -> bool {
        *self == Self::Nothing
    }
}

fn is_false(b: &bool) -> bool {
    !b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Interface {
        let mut tool = Interface::new("tool");
        let global = Flag { names: vec!["-v".into(), "--verbose".into()], global: true, ..Flag::default() };
        let local = Flag { names: vec!["--config".into()], ..Flag::default() };
        tool.commands.insert(String::new(), Command { flags: vec![global, local], ..Command::default() });
        tool.commands.insert("remote".into(), Command { aliases: vec!["r".into()], ..Command::default() });
        tool.commands.insert("remote add".into(), Command::default());
        tool.commands.insert("remotes".into(), Command::default());
        tool
    }

    #[test]
    fn children_are_direct_and_do_not_match_name_prefixes() {
        let tool = sample();
        let names = |path| tool.children(path).map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(names(""), ["remote", "remotes"]);
        assert_eq!(names("remote"), ["add"]);
        assert!(names("remote add").is_empty());
    }

    #[test]
    fn a_child_is_found_by_alias() {
        let tool = sample();
        assert_eq!(tool.child("", "r").map(|c| c.0), Some("remote"));
        assert!(tool.child("", "x").is_none());
    }

    #[test]
    fn only_global_flags_reach_subcommands() {
        let tool = sample();
        assert_eq!(tool.flag("remote add", "-v").map(|f| f.0), Some(""));
        assert!(tool.flag("remote add", "--config").is_none());
        assert!(tool.flag("", "--config").is_some());
    }

    #[test]
    fn json_round_trip() {
        let tool = sample();
        let json = serde_json::to_string(&tool).unwrap();
        assert_eq!(serde_json::from_str::<Interface>(&json).unwrap(), tool);
    }
}
