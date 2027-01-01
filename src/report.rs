//! What a comparison found. The diff engine fills these types, the renderers and
//! the script scanner read them.

use serde::{Deserialize, Serialize};

use crate::model::{Lines, Uncertain};

/// Version of the `--json` output. Raise it on incompatible changes.
pub const SCHEMA: u32 = 1;

/// The result of comparing two versions of a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    pub old: Side,
    pub new: Side,
    /// Sorted by severity, then command, then subject.
    pub findings: Vec<Finding>,
    pub semver: Semver,
}

/// One of the two compared versions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub commands: u32,
    pub flags: u32,
    pub lines: Lines,
    /// Everything on this side that could not be read with confidence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doubts: Vec<CommandDoubt>,
}

/// A command that was not read, or a line of its help that was not understood.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandDoubt {
    /// Command path, `""` for the program itself.
    pub command: String,
    #[serde(flatten)]
    pub what: DoubtKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum DoubtKind {
    Unread { reason: String },
    Line(Uncertain),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub kind: Kind,
    /// Command path, `""` for the program itself. For something that was removed
    /// this is the path in the old version.
    pub command: String,
    /// The flag, argument or command that changed, as a script would type it.
    pub subject: String,
    /// One plain sentence without trailing period.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// What to use instead, if the engine has a good guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
    /// Set when help text that could not be read may explain the finding away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncertain: bool,
    /// What the new version did when the old spelling was tried. Only with
    /// `--probe`, and only for changes that can be tried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<Probe>,
}

/// The answer of the program itself, as opposed to its help text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probe {
    pub answer: Answer,
    /// The command line that gave the answer, as someone would type it. Missing
    /// if nothing was tried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// What the program said, or why there is no answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    /// The new version still reads the old spelling.
    Accepted,
    /// The new version stops with an error, or no longer knows the spelling.
    Rejected,
    /// It was tried, but the answer can mean either.
    Unclear,
    /// There was no way to try it that cannot do anything else.
    NotTried,
}

/// Ordered so that the worst comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    /// A command line that worked before now fails or does something else.
    Breaking,
    /// It still runs, but the result can differ.
    Risky,
    /// Existing command lines keep working.
    Compatible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    CommandRemoved,
    CommandRenamed,
    CommandAdded,
    CommandAliasRemoved,
    CommandAliasAdded,
    CommandDeprecated,
    /// The program itself, or a command, can no longer be read.
    CommandUnread,
    FlagRemoved,
    FlagRenamed,
    FlagAdded,
    FlagAliasRemoved,
    FlagAliasAdded,
    FlagDeprecated,
    /// The same spelling now belongs to a different option.
    FlagRebound,
    FlagNeedsValue,
    FlagTakesNoValue,
    FlagValueOptional,
    FlagRequired,
    FlagOptional,
    DefaultChanged,
    ChoiceRemoved,
    ChoiceAdded,
    ChoicesRestricted,
    ChoicesLifted,
    ArgAdded,
    ArgRemoved,
    ArgRequired,
    ArgOptional,
    /// The same arguments in another order.
    ArgMoved,
    ArgSingle,
    ArgRepeatable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bump {
    Patch,
    Minor,
    Major,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Semver {
    /// The smallest bump that fits the findings. Before 1.0 a breaking change
    /// asks for a minor bump, as Cargo reads it.
    pub suggested: Bump,
    /// The bump between the two version numbers, if both are known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<Bump>,
}

/// Script lines that a report affects.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanReport {
    pub files: u32,
    /// Lines that call the program.
    pub calls: u32,
    /// Sorted by file, then line, then column.
    pub hits: Vec<Hit>,
    /// Calls that could not be followed to the end, such as `tool $ARGS`.
    pub unresolved: Vec<Unresolved>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    /// Path with forward slashes, as given on the command line.
    pub file: String,
    pub line: u32,
    /// 1-based column in characters where the affected word starts.
    pub column: u32,
    /// Length of the affected word in characters.
    pub width: u32,
    /// The source line without its line break.
    pub text: String,
    pub finding: Finding,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unresolved {
    pub file: String,
    pub line: u32,
    pub text: String,
    pub reason: String,
}

impl Report {
    pub fn count(&self, severity: Severity) -> usize {
        self.findings.iter().filter(|f| f.severity == severity).count()
    }

    pub fn has_doubts(&self) -> bool {
        !self.old.doubts.is_empty() || !self.new.doubts.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_from_before_probing_can_still_be_read() {
        let old =
            r#"{"severity":"breaking","kind":"flag-removed","command":"","subject":"-x","message":"m"}"#;
        let mut finding: Finding = serde_json::from_str(old).unwrap();
        assert_eq!(finding.probe, None);
        assert_eq!(serde_json::to_string(&finding).unwrap(), old);

        finding.probe = Some(Probe { answer: Answer::NotTried, command: None, detail: Some("why".into()) });
        let json = serde_json::to_string(&finding).unwrap();
        assert!(json.ends_with(r#""probe":{"answer":"not-tried","detail":"why"}}"#), "{json}");
        assert_eq!(serde_json::from_str::<Finding>(&json).unwrap(), finding);
    }
}
