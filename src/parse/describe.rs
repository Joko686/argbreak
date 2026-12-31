//! Finds facts that frameworks write into descriptions: `[default: 3]`,
//! `(choices: "a", "b")`, `[required]`, `(DEPRECATED: use --x)`.

use super::rows::Row;
use crate::model::Flag;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub default: Option<String>,
    pub choices: Vec<String>,
    pub required: bool,
    pub deprecated: bool,
}

pub fn facts(text: &str) -> Facts {
    let mut facts = Facts::default();
    for note in notes(text) {
        read_note(note, &mut facts);
    }
    facts.default = facts.default.or_else(|| stated_default(text));
    let lower = text.to_lowercase();
    if lower.starts_with("deprecated") || text.contains("DEPRECATED") {
        facts.deprecated = true;
    }
    facts
}

/// ripgrep: `The default value is auto, which ...`, with or without quotes.
fn stated_default(text: &str) -> Option<String> {
    let (_, after) = text.split_once("default value is ")?;
    let word = after.split_whitespace().next()?;
    // Only a single word that ends the clause is a value: `is the current
    // directory` is not.
    let word = word.strip_suffix([',', '.', ';'])?;
    let value = unquote(word);
    (!value.is_empty()).then(|| value.to_owned())
}

/// Adds what the description of `row` says to `flag`.
pub fn apply(flag: &mut Flag, row: &Row<'_>) {
    let text = row.full_description();
    let mut facts = facts(&text);
    if facts.choices.is_empty() {
        facts.choices = listed_values(row);
    }
    flag.default = flag.default.take().or(facts.default);
    if flag.choices.is_empty() {
        flag.choices = facts.choices;
    }
    flag.required |= facts.required;
    flag.deprecated |= facts.deprecated;
    flag.description = text;
}

/// clap's long help lists values as bullets below `Possible values:`.
fn listed_values(row: &Row<'_>) -> Vec<String> {
    let mut lines = row.more.iter().skip_while(|l| !l.text.eq_ignore_ascii_case("possible values:"));
    let Some(head) = lines.next() else {
        return Vec::new();
    };
    lines
        .take_while(|l| l.indent >= head.indent)
        .filter_map(|l| l.text.strip_prefix("- "))
        .filter_map(|l| l.split([':', ' ']).next())
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The contents of every outermost `[...]` and `(...)`.
fn notes(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut stack: Vec<char> = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (at, c) in text.char_indices() {
        if c == '"' && !stack.is_empty() {
            quoted = !quoted;
        }
        if quoted {
            continue;
        }
        match c {
            '[' | '(' => {
                if stack.is_empty() {
                    start = at + 1;
                }
                stack.push(if c == '[' { ']' } else { ')' });
            }
            ']' | ')' if stack.last() == Some(&c) => {
                stack.pop();
                if stack.is_empty() {
                    found.extend(text.get(start..at));
                }
            }
            _ => {}
        }
    }
    found
}

fn read_note(note: &str, facts: &mut Facts) {
    // click: `[default: 1; required]`
    for part in note.split("; ") {
        // commander: `(default: 4, env: JOBS)`
        let cut = [", env: ", ", preset: "].iter().filter_map(|mark| part.find(mark)).min();
        let part = cut.and_then(|at| part.get(..at)).unwrap_or(part).trim();
        if let Some(value) = after(part, &["default:", "default=", "default is ", "defaults to ", "default "])
        {
            // commander: `(choices: "a", "b", default: "a")` is handled below.
            let value = unquote(value);
            if facts.default.is_none() && !value.is_empty() {
                facts.default = Some(value.to_owned());
            }
        } else if let Some(values) =
            after(part, &["possible values:", "choices:", "one of:", "values:", "allowed values:"])
        {
            let (values, default) = match values.split_once(", default:") {
                Some((values, default)) => (values, Some(default)),
                None => (values, None),
            };
            facts.choices = list(values);
            if let Some(default) = default {
                facts.default = Some(unquote(default).to_owned());
            }
        } else if part.eq_ignore_ascii_case("required") {
            facts.required = true;
        } else if after(part, &["deprecated"]).is_some() {
            facts.deprecated = true;
        }
    }
}

fn list(values: &str) -> Vec<String> {
    let separator = if values.contains(',') { ',' } else { '|' };
    values.split(separator).map(|v| unquote(v).to_owned()).filter(|v| !v.is_empty()).collect()
}

fn after<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|prefix| {
        let (head, tail) = text.split_at_checked(prefix.len())?;
        head.eq_ignore_ascii_case(prefix).then(|| tail.trim())
    })
}

fn unquote(value: &str) -> &str {
    let value = value.trim();
    for quote in ['"', '\'', '`'] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|v| v.strip_suffix(quote)) {
            return inner;
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default(text: &str) -> Option<String> {
        facts(text).default
    }

    #[test]
    fn defaults_in_every_style() {
        for (text, value) in [
            ("Size [default: 3]", "3"),
            ("Size (default 3)", "3"),
            ("Size (default: 3)", "3"),
            ("Size (default \"a b\")", "a b"),
            ("Size (default: \"x)y\")", "x)y"),
            ("Size [env: SIZE=] [default: 3]", "3"),
            ("Size  [default: 3; required]", "3"),
            ("Size (default [a,b])", "[a,b]"),
            ("Size (default: 4, env: SIZE)", "4"),
            ("Size (default: \"a\", preset: \"b\")", "a"),
        ] {
            assert_eq!(default(text).as_deref(), Some(value), "{text}");
        }
        assert_eq!(default("Use the default (see above)"), None);
    }

    #[test]
    fn a_default_stated_in_a_sentence() {
        assert_eq!(default("The default value is 'auto', which detects.").as_deref(), Some("auto"));
        assert_eq!(default("The default value is auto, which detects.").as_deref(), Some("auto"));
        assert_eq!(default("The default value is --.").as_deref(), Some("--"));
        assert_eq!(default("The default value is the current directory."), None);
    }

    #[test]
    fn choices_in_every_style() {
        for text in [
            "When [possible values: a, b]",
            "When (choices: \"a\", \"b\")",
            "When (choices: \"a\", \"b\", default: \"a\")",
        ] {
            assert_eq!(facts(text).choices, ["a", "b"], "{text}");
        }
    }

    #[test]
    fn required_and_deprecated() {
        assert!(facts("Name  [required]").required);
        assert!(!facts("Name (required by x)").required);
        assert!(facts("Old (DEPRECATED: use --new)").deprecated);
        assert!(facts("Deprecated, use --new").deprecated);
        assert!(!facts("Hide deprecated entries").deprecated);
    }
}
