//! Reads what a program printed: its help, or a complaint about an argument.

use std::collections::BTreeSet;

use crate::parse::text::HelpText;
use crate::parse::{self, Context};
use crate::run::Output;

/// The help page that a command prints when nothing else is asked. Every other
/// answer is compared with it.
#[derive(Debug, Clone)]
pub struct Plain {
    status: Option<i32>,
    flags: BTreeSet<String>,
    lines: BTreeSet<String>,
}

/// One answer, seen against the plain help page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The same help page came back, with the same exit code.
    pub help: bool,
    /// What was printed beyond the help page.
    pub extra: Vec<String>,
}

impl Plain {
    /// `None` if the output is no help page.
    pub fn new(output: &Output, context: Context<'_>) -> Option<Self> {
        let mut lines = BTreeSet::new();
        for text in [&output.stdout, &output.stderr] {
            lines.extend(HelpText::new(text).filled().map(|l| l.text.clone()));
        }
        Some(Self { status: output.status, flags: flags(output, context)?, lines })
    }

    pub fn status(&self) -> Option<i32> {
        self.status
    }

    pub fn flags(&self) -> &BTreeSet<String> {
        &self.flags
    }

    pub fn read(&self, output: &Output, context: Context<'_>) -> Reply {
        let help =
            output.status == self.status && flags(output, context).is_some_and(|flags| flags == self.flags);
        let mut extra = Vec::new();
        // Complaints belong on standard error, so they come first.
        for text in [&output.stderr, &output.stdout] {
            let text = HelpText::new(text);
            let new = text.filled().map(|l| &l.text).filter(|l| !self.lines.contains(*l));
            extra.extend(new.cloned());
        }
        Reply { help, extra }
    }
}

/// Spellings of all flags on the help page in `output`.
fn flags(output: &Output, context: Context<'_>) -> Option<BTreeSet<String>> {
    [&output.stdout, &output.stderr].into_iter().find_map(|text| {
        let help = HelpText::new(text);
        let page = parse::parse(&help, context);
        let is_help = parse::looks_like_help(&help, &page);
        is_help.then(|| page.flags.into_iter().flat_map(|f| f.names).collect())
    })
}

impl Reply {
    /// The line that explains the answer: one that names `word`, else one that
    /// is not part of a usage text.
    pub fn line(&self, word: &str) -> Option<&str> {
        let named = self.extra.iter().find(|l| !is_usage(l) && positions(l, word).next().is_some());
        named.or_else(|| self.extra.iter().find(|l| !is_usage(l))).map(String::as_str)
    }

    pub fn names(&self, word: &str) -> bool {
        self.extra.iter().any(|l| positions(l, word).next().is_some())
    }

    /// Whether the program says about `word` what `complaint` says about
    /// `unknown`. A program may add a suggestion at the end.
    pub fn repeats(&self, complaint: &str, unknown: &str, word: &str) -> bool {
        let expected = replace(complaint, unknown, word);
        self.extra.iter().any(|l| l.starts_with(&expected))
    }
}

fn is_usage(line: &str) -> bool {
    parse::layout::strip_usage(line).is_some()
}

/// Places where `word` stands on its own: `Q` in `-Q` and `'Q'`, not in `Quit`.
fn positions<'a>(line: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(word).map(|(at, _)| at).filter(move |at| {
        let before = line.get(..*at).and_then(|s| s.chars().next_back());
        let after = line.get(at + word.len()..).and_then(|s| s.chars().next());
        !word.is_empty() && !before.is_some_and(part) && !after.is_some_and(|c| part(c) || c == '-')
    })
}

fn replace(line: &str, from: &str, to: &str) -> String {
    let mut text = String::new();
    let mut done = 0;
    for at in positions(line, from) {
        text.push_str(line.get(done..at).unwrap_or_default());
        text.push_str(to);
        done = at + from.len();
    }
    text.push_str(line.get(done..).unwrap_or_default());
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELP: &str = "Usage: tool [flags]\n\nFlags:\n  -f, --force  Do it\n  -h, --help   Help\n";

    fn output(status: i32, stdout: &str, stderr: &str) -> Output {
        Output { status: Some(status), stdout: stdout.into(), stderr: stderr.into(), truncated: false }
    }

    fn plain() -> Plain {
        Plain::new(&output(0, HELP, ""), Context::default()).unwrap()
    }

    #[test]
    fn a_warning_beside_the_help_does_not_hide_the_help() {
        let reply = plain().read(&output(0, HELP, "Flag --yes is deprecated\n"), Context::default());
        assert!(reply.help);
        assert_eq!(reply.line("yes"), Some("Flag --yes is deprecated"));
    }

    #[test]
    fn an_error_with_the_whole_help_below_is_no_help() {
        let text = format!("unknown flag: --yes\n{HELP}");
        let reply = plain().read(&output(1, "", &text), Context::default());
        assert!(!reply.help);
        assert_eq!(reply.extra, ["unknown flag: --yes"]);
    }

    #[test]
    fn another_page_is_no_help() {
        let other = "Usage: tool sub [flags]\n\nFlags:\n  --other  x\n  --more  x\n";
        assert!(!plain().read(&output(0, other, ""), Context::default()).help);
        assert!(Plain::new(&output(0, "Deleted 3 files\n", ""), Context::default()).is_none());
    }

    #[test]
    fn the_same_complaint_about_another_word() {
        let cases = [
            ("unknown flag: --nope", "nope", "yes", "unknown flag: --yes", true),
            ("unknown shorthand flag: 'Q' in -Q", "Q", "r", "unknown shorthand flag: 'r' in -r", true),
            ("No such option: --nope", "nope", "yes", "No such option: --yes (Possible options: --y)", true),
            ("error: --nope is unknown", "nope", "yes", "error: --yes needs a value", false),
            ("unknown flag: --nope", "nope", "yes", "unknown flag: --yes-really", true),
            ("unknown option", "nope", "yes", "unknown option", true),
            ("unknown flag: --nope", "nope", "yes", "invalid value 'x' for '--yes'", false),
        ];
        for (complaint, unknown, word, said, expected) in cases {
            let reply = Reply { help: false, extra: vec![said.into()] };
            assert_eq!(reply.repeats(complaint, unknown, word), expected, "{said}");
        }
    }

    #[test]
    fn a_word_counts_only_on_its_own() {
        assert_eq!(replace("Quit -Q, 'Q' or -Qx", "Q", "r"), "Quit -r, 'r' or -Qx");
        assert_eq!(positions("--nope-not", "nope").count(), 0);
        assert_eq!(positions("x", "").count(), 0);
    }
}
