//! Reads usage lines: positional arguments and flags that must be given.

use std::collections::BTreeSet;

use super::spec;
use crate::model::Arg;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    pub args: Vec<Arg>,
    /// Spellings of flags outside brackets, as in `tool --name <NAME>`.
    pub required_flags: Vec<String>,
    /// The line has a placeholder for a subcommand.
    pub takes_command: bool,
}

/// Reads one usage form without the word `usage:`. `path` holds the subcommand
/// names that lead to this page.
pub fn parse(form: &str, path: &[String]) -> Usage {
    let mut usage = Usage::default();
    let tokens = tokens(form);
    let mut at = skip_program(&tokens, path);
    while let Some(token) = tokens.get(at) {
        at += 1;
        // `--` only separates the arguments that follow it.
        if token == "--" {
            continue;
        }
        // clap: `[-- <ARGS>...]`
        if let Some(inner) = token.strip_prefix("[-- ").and_then(|t| t.strip_suffix(']')) {
            // gh: `[-- [<scp flags>...]]` passes flags on, which are no argument.
            if ["flag", "option"].iter().any(|word| inner.contains(word)) {
                continue;
            }
            let before = usage.args.len();
            read_arg(&format!("[{}]", inner.trim_matches(['[', ']', '<', '>', '.'])), &mut usage);
            if let Some(arg) = usage.args.get_mut(before) {
                arg.repeatable = inner.contains("...");
            }
            continue;
        }
        if let Some(names) = flag_group(token) {
            // The value of a flag is not an argument of its own.
            if token.starts_with('-') {
                usage.required_flags.extend(names);
                let has_value = tokens
                    .get(at)
                    .is_some_and(|next| next.starts_with('<') || next.starts_with('{') || is_shouted(next));
                if has_value && !token.contains('=') {
                    at += 1;
                }
            }
            continue;
        }
        read_arg(token, &mut usage);
    }
    usage
}

/// Combines several forms. An argument only counts if every form has it at the
/// same place, and it is only required if every form requires it.
pub fn merge(forms: Vec<Usage>) -> Usage {
    let mut forms = forms.into_iter();
    let Some(mut all) = forms.next() else {
        return Usage::default();
    };
    for form in forms {
        let shared = all.args.iter().zip(&form.args);
        let shared = shared.take_while(|(a, b)| a.name == b.name).count();
        all.args.truncate(shared);
        for (arg, other) in all.args.iter_mut().zip(&form.args) {
            arg.required &= other.required;
            arg.repeatable |= other.repeatable;
        }
        let required: BTreeSet<&String> = form.required_flags.iter().collect();
        all.required_flags.retain(|f| required.contains(f));
        all.takes_command |= form.takes_command;
    }
    all
}

/// Splits at blanks outside brackets.
fn tokens(form: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut token = String::new();
    let mut depth = 0usize;
    for c in form.chars() {
        match c {
            '[' | '<' | '{' | '(' => depth += 1,
            ']' | '>' | '}' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c.is_whitespace() && depth == 0 {
            if !token.is_empty() {
                found.push(std::mem::take(&mut token));
            }
        } else {
            token.push(c);
        }
    }
    if !token.is_empty() {
        found.push(token);
    }
    // `[FILE] ...` means `[FILE]...`
    let mut joined: Vec<String> = Vec::new();
    for token in found {
        match joined.last_mut() {
            Some(last) if token == "..." => last.push_str("..."),
            _ => joined.push(token),
        }
    }
    joined
}

fn skip_program(tokens: &[String], path: &[String]) -> usize {
    let is = |at: usize, word: &str| tokens.get(at).is_some_and(|t| t == word);
    let mut at = 1;
    // `python -m tool`, where Python may be written as a full path with spaces.
    let python = |t: &String| t.rsplit(['/', '\\']).next().is_some_and(|f| f.starts_with("python"));
    let module = tokens
        .windows(2)
        .take(6)
        .position(|w| w.first().is_some_and(python) && w.get(1).is_some_and(|t| t == "-m"));
    if let Some(module) = module {
        at = module + 3;
    } else if is(at, "-m") {
        at += 2;
    }
    for name in path {
        // commander writes `tool init|new`.
        let named = |at: usize| tokens.get(at).is_some_and(|t| t.split('|').any(|word| word == name));
        // click writes `tool [OPTIONS] sub [ARGS]` for nested groups.
        while tokens.get(at).is_some_and(|t| t.starts_with('[')) && !is(at, name) {
            at += 1;
        }
        if named(at) {
            at += 1;
        }
    }
    at
}

/// The spellings in `--x`, `[--x X]` or `[-a | -b]`, or `None` if the token is
/// not about flags.
fn flag_group(token: &str) -> Option<Vec<String>> {
    let inner = token.trim_start_matches(['[', '(']);
    if !inner.starts_with('-') {
        return None;
    }
    let inner = inner.trim_end_matches([']', ')']);
    Some(spec::parse(inner).map_or_else(Vec::new, |s| s.flag.names))
}

fn is_shouted(word: &str) -> bool {
    word.chars().any(char::is_alphabetic) && !word.chars().any(char::is_lowercase)
}

fn read_arg(token: &str, usage: &mut Usage) {
    let repeatable = token.contains("...");
    let optional = token.starts_with('[');
    let mut name = token.replace("...", "").trim_matches(['[', ']', '(', ')', ',', ' ']).to_owned();
    // argparse: `[file [file ...]]` and `file [file ...]`
    if let Some((first, _)) = name.split_once([' ', '[']) {
        name = first.to_owned();
    }
    let choices = spec::choices(&name);
    let bare = name.trim_matches(['<', '>', '{', '}', '[', ']']).trim();
    if bare.is_empty() || matches!(bare, "|" | "--" | "&&" | "or") {
        return;
    }
    let lower = bare.to_lowercase();
    if ["option", "flag"].iter().any(|w| lower.contains(w)) {
        return;
    }
    if matches!(lower.as_str(), "command" | "subcommand" | "cmd" | "commands") {
        usage.takes_command = true;
        return;
    }
    if let Some(last) = usage.args.last_mut().filter(|a| a.name == bare) {
        last.repeatable = true;
        return;
    }
    usage.args.push(Arg { name: bare.to_owned(), required: !optional, repeatable, choices });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(form: &str, path: &[&str]) -> Vec<String> {
        let path: Vec<String> = path.iter().map(|p| (*p).to_owned()).collect();
        let show = |a: &Arg| {
            let dots = if a.repeatable { "..." } else { "" };
            if a.required { format!("<{}>{dots}", a.name) } else { format!("[{}]{dots}", a.name) }
        };
        parse(form, &path).args.iter().map(show).collect()
    }

    #[test]
    fn arguments_of_every_framework() {
        assert_eq!(args("tool [OPTIONS] <FILE> [OUT]...", &[]), ["<FILE>", "[OUT]..."]);
        assert_eq!(args("tool sub add [flags] <name>", &["sub", "add"]), ["<name>"]);
        assert_eq!(args("tool [OPTIONS] sub [OPTIONS] SRC... DST", &["sub"]), ["<SRC>...", "<DST>"]);
        assert_eq!(args("tool.py [-h] [--x X] file [file ...]", &[]), ["<file>..."]);
        assert_eq!(args("tool [FILE] ...", &[]), ["[FILE]..."]);
        assert_eq!(args("python -m tool <a>", &[]), ["<a>"]);
        assert_eq!(args(r"C:\Program Files\Py\python.exe -m pip cache <a>", &["cache"]), ["<a>"]);
    }

    #[test]
    fn arguments_after_two_dashes() {
        assert_eq!(args("tool run <SCRIPT> [-- [ARGS]...]", &["run"]), ["<SCRIPT>", "[ARGS]..."]);
        assert_eq!(args("tool [-- <ARGS>...]", &[]), ["[ARGS]..."]);
        assert_eq!(args("tool -- <ARGS>...", &[]), ["<ARGS>..."]);
        assert_eq!(args("tool <dir> [-- <flags>...]", &[]), ["<dir>"]);
        assert_eq!(args("tool [-- [<scp flags>...]] <dest>", &[]), ["<dest>"]);
    }

    #[test]
    fn a_command_written_with_its_alias() {
        assert_eq!(args("tool init|new [options] <name>", &["init"]), ["<name>"]);
    }

    #[test]
    fn a_subcommand_placeholder_is_no_argument() {
        let usage = parse("tool [OPTIONS] <COMMAND>", &[]);
        assert!(usage.takes_command && usage.args.is_empty());
    }

    #[test]
    fn flags_outside_brackets_are_required() {
        let usage = parse("tool [-h] --name NAME [--size SIZE] --id=ID file", &[]);
        assert_eq!(usage.required_flags, ["--name", "--id"]);
        assert_eq!(usage.args.len(), 1);
    }

    #[test]
    fn several_forms_keep_what_they_share() {
        let forms = ["cp <A> <B>", "cp <A> [C]"].map(|f| parse(f, &[]));
        let usage = merge(forms.to_vec());
        assert_eq!(usage.args.len(), 1);
    }
}
