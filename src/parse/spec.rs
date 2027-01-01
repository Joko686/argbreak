//! Reads the left column of a flag entry: spellings and value placeholder.

use crate::model::{Flag, Takes};

/// A flag read from its spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec<'a> {
    pub flag: Flag,
    /// Text that follows the spellings and values, usually a description that
    /// is only one blank away.
    pub rest: &'a str,
    /// False if some of the text did not fit. The spellings are still right.
    pub complete: bool,
}

/// Reads specs such as `-o, --output <FILE>`, `--color[=WHEN]`, `--[no-]pager`,
/// `-n NUM, --lines=NUM`, `--shout / --no-shout` or `-chdir=DIR`. Returns `None`
/// if no spelling can be read.
pub fn parse(spec: &str) -> Option<Spec<'_>> {
    let mut cursor = Cursor::new(spec);
    let mut flag = Flag::default();
    let mut complete = true;
    let mut spellings = 0;
    let mut after_long = false;
    loop {
        cursor.skip_blanks();
        let next_is_long = cursor.peek() == Some('-') && cursor.peek_at(1) == Some('-');
        // cobra: `-f, --force --hostname`. A word in backquotes in the usage text
        // took the place of the type. It is not another spelling of `--force`.
        if after_long && next_is_long && flag.takes == Takes::Nothing {
            complete = false;
            break;
        }
        cursor.skip_separators();
        if cursor.at_end() {
            break;
        }
        if cursor.peek() != Some('-') {
            // Text after the last flag that is not a value placeholder.
            complete = false;
            break;
        }
        let names = cursor.name();
        if names.is_empty() {
            complete = false;
            break;
        }
        // No real entry has this many. It bounds the work on a broken page.
        spellings += 1;
        if spellings > MOST_NAMES {
            complete = false;
            break;
        }
        after_long = names.iter().any(|n| n.starts_with("--"));
        for name in names {
            if !flag.has(&name) {
                flag.names.push(name);
            }
        }
        if cursor.take_str("...") {
            flag.repeatable = true;
        }
        match cursor.value(&mut flag) {
            Value::Read => {}
            Value::Description => break,
            Value::Unclear => {
                complete = false;
                break;
            }
        }
    }
    let text = spec.trim();
    let start = text.char_indices().nth(cursor.at).map_or(text.len(), |(at, _)| at);
    let rest = text.get(start..).unwrap_or_default().trim();
    (!flag.names.is_empty()).then_some(Spec { flag, rest, complete })
}

const MOST_NAMES: usize = 64;
/// How far a closing bracket is searched for. Placeholders are short, and a
/// line full of `[` must not take quadratic time.
const REACH: usize = 512;

/// The alternatives in `{a,b}`, `<a|b>`, `[a|b]` or `a|b`.
pub fn choices(placeholder: &str) -> Vec<String> {
    let inner = placeholder.trim_matches(|c| "[]<>(){}=.".contains(c)).trim();
    let separator = if inner.contains('|') {
        '|'
    } else if placeholder.trim_start().starts_with('{') && inner.contains(',') {
        ','
    } else {
        return Vec::new();
    };
    let parts: Vec<String> =
        inner.split(separator).map(|p| p.trim().trim_matches(['"', '\'']).to_owned()).collect();
    let literal =
        |p: &String| !p.is_empty() && !p.contains(char::is_whitespace) && !p.contains(['<', '>', '[', ']']);
    // In `<none|NUMBER>` one part stands for any number.
    let has = |kind: fn(char) -> bool| parts.iter().any(|p| p.len() > 1 && p.chars().all(kind));
    let mixed = has(|c| c.is_ascii_uppercase()) && has(|c| c.is_ascii_lowercase());
    if parts.iter().all(literal) && !mixed { parts } else { Vec::new() }
}

/// How reading a placeholder ended.
enum Value {
    /// Nothing or a placeholder, then the next spelling or the end.
    Read,
    /// The placeholder is certain and a description follows.
    Description,
    /// The text may be a value or a description.
    Unclear,
}

struct Cursor {
    chars: Vec<char>,
    at: usize,
}

impl Cursor {
    fn new(text: &str) -> Self {
        Self { chars: text.trim().chars().collect(), at: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.at + offset).copied()
    }

    fn at_end(&self) -> bool {
        self.at >= self.chars.len()
    }

    fn take_str(&mut self, text: &str) -> bool {
        let matches = text.chars().zip(0..).all(|(c, i)| self.peek_at(i) == Some(c));
        if matches {
            self.at += text.chars().count();
        }
        matches
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    fn skip_separators(&mut self) {
        loop {
            let start = self.at;
            while self.peek().is_some_and(|c| c.is_whitespace() || ",|/".contains(c)) {
                self.at += 1;
            }
            if self.peek_at(2) == Some(' ') {
                self.take_str("or");
            }
            if self.at == start {
                return;
            }
        }
    }

    /// Reads one spelling. `--[no-]x` gives both `--x` and `--no-x`.
    fn name(&mut self) -> Vec<String> {
        let start = self.at;
        let mut dashes = String::new();
        while self.peek() == Some('-') && dashes.len() < 2 {
            dashes.push('-');
            self.at += 1;
        }
        let mut prefix = None;
        if self.peek() == Some('[') {
            for word in ["no-", "no", "dont-", "disable-"] {
                if self.take_str(&format!("[{word}]")) {
                    prefix = Some(word);
                    break;
                }
            }
        }
        let mut stem = String::new();
        while let Some(c) = self.peek() {
            let dots = c == '.' && self.peek_at(1) == Some('.');
            let inside = c.is_alphanumeric() || (!stem.is_empty() && "-_.:+".contains(c));
            if dots || !(inside || (stem.is_empty() && "?#@".contains(c))) {
                break;
            }
            stem.push(c);
            self.at += 1;
        }
        // ripgrep's `-.`
        let dot = dashes == "-"
            && stem.is_empty()
            && self.peek() == Some('.')
            && self.peek_at(1).is_none_or(|c| c == ',' || c == ' ');
        if dot {
            self.at += 1;
            return vec!["-.".to_owned()];
        }
        let stem = stem.trim_end_matches([':', '.', '-']);
        if stem.is_empty() {
            self.at = start;
            return Vec::new();
        }
        let mut names = vec![format!("{dashes}{stem}")];
        if let Some(prefix) = prefix {
            names.push(format!("{dashes}{prefix}{stem}"));
        }
        names
    }

    /// Reads the placeholder after a spelling.
    fn value(&mut self, flag: &mut Flag) -> Value {
        let attached = !self.peek().is_some_and(char::is_whitespace);
        self.skip_blanks();
        let Some(first) = self.peek() else {
            return Value::Read;
        };
        if self.starts_separator() || first == '-' {
            return Value::Read;
        }
        if first == '=' {
            self.at += 1;
            // kubectl: `--output='':` states the default instead of a type.
            if self.chars.last() == Some(&':') {
                let rest: String = self.chars.iter().skip(self.at).collect();
                self.at = self.chars.len();
                literal_default(flag, rest.trim_end_matches(':'));
                return Value::Read;
            }
        }
        // `[HOST/]OWNER/REPO` is one required value, not an optional one.
        let optional = self.peek() == Some('[') && !self.glued();
        let equals = first == '=' || (optional && self.peek_at(1) == Some('='));
        flag.attached |= attached && equals;
        let mut words = 0;
        let mut certain = attached;
        loop {
            self.skip_blanks();
            let Some(c) = self.peek() else { break };
            if c == '-' || self.starts_separator() {
                break;
            }
            let start = self.at;
            let bracketed = "<[{(".contains(c);
            let word = match c {
                '[' if self.glued() => self.bracketed() + &self.word(),
                _ if bracketed => self.bracketed(),
                _ => self.word(),
            };
            let shouted = !word.chars().any(char::is_lowercase);
            let sentence = !bracketed && !shouted;
            let endless = words >= MOST_NAMES;
            if word.is_empty() || endless || (words > 0 && (c == '(' || sentence)) {
                self.at = start;
                return if certain { Value::Description } else { Value::Unclear };
            }
            if words == 0 && sentence && !attached {
                // `--force remove it`: is `remove` the value or a description?
                // Only a single word, as in `--output string`, is clear.
                let after = self.chars.get(self.at..).unwrap_or_default().iter();
                let next: String = after.skip_while(|c| c.is_whitespace()).take(4).collect();
                if !next.is_empty()
                    && !next.starts_with(['-', ',', '|', '/', '<', '['])
                    && !next.starts_with("or -")
                {
                    self.at = start;
                    return Value::Unclear;
                }
            }
            certain |= bracketed || shouted;
            words += 1;
            self.add_value(flag, &word, optional && (attached || words == 1));
        }
        Value::Read
    }

    fn add_value(&mut self, flag: &mut Flag, word: &str, optional: bool) {
        // `<FILE>...` and `HOST [HOST ...]` repeat. git's `<a>,<b>...` is one
        // value of several parts, and node's `--eval=...` only stands for it.
        let name = word.strip_suffix("...").unwrap_or(word);
        let inner = unwrap_brackets(name);
        let dotted = word.contains("...") && !inner.is_empty() && !inner.contains([',', '|', '[', '<']);
        if self.take_str("...") || dotted {
            flag.repeatable = true;
        }
        let takes = if optional { Takes::OptionalValue } else { Takes::Value };
        if flag.takes == Takes::Nothing {
            flag.takes = takes;
        }
        let choices = choices(name);
        if flag.choices.is_empty() {
            flag.choices = choices;
        }
        let bare = unwrap_brackets(name);
        if flag.value_name.is_none() && !bare.is_empty() {
            flag.value_name = Some(bare.to_owned());
        }
    }

    /// Whether the bracket that opens here is only the start of a longer word.
    fn glued(&self) -> bool {
        let mut depth = 0usize;
        for (offset, c) in self.chars.iter().skip(self.at).take(REACH).enumerate() {
            match c {
                '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                return self.peek_at(offset + 1).is_some_and(|c| c.is_alphanumeric() || c == '<');
            }
        }
        false
    }

    /// A comma, bar or slash that leads to the next spelling.
    fn starts_separator(&self) -> bool {
        if self.peek() == Some('o') && self.peek_at(1) == Some('r') && self.peek_at(2) == Some(' ') {
            return self.peek_at(3) == Some('-');
        }
        if !self.peek().is_some_and(|c| ",|/".contains(c)) {
            return false;
        }
        let next = self.chars.iter().skip(self.at + 1).find(|c| !c.is_whitespace());
        next.is_none_or(|c| *c == '-')
    }

    fn word(&mut self) -> String {
        let mut word = String::new();
        while let Some(c) = self.peek() {
            if c.is_whitespace() || self.starts_separator() || word.ends_with("...") {
                break;
            }
            word.push(c);
            self.at += 1;
        }
        word
    }

    /// Reads up to the matching closing bracket, or to the end of the word if
    /// there is none.
    fn bracketed(&mut self) -> String {
        let mut depth = 0usize;
        let mut word = String::new();
        for (offset, c) in self.chars.iter().skip(self.at).take(REACH).enumerate() {
            word.push(*c);
            match c {
                '<' | '[' | '{' | '(' => depth += 1,
                '>' | ']' | '}' | ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                self.at += offset + 1;
                return word;
            }
        }
        self.word()
    }
}

/// The name inside `<x>`, `[=<x>]` or `{a,b}`. Brackets that do not enclose the
/// whole word, as in `[host:]port`, are part of the name.
fn unwrap_brackets(word: &str) -> &str {
    let mut name = word.trim();
    loop {
        let inner = name.strip_prefix('=').or_else(|| enclosed(name));
        let Some(inner) = inner else { break };
        name = inner.trim().trim_end_matches(['.', ' ']);
    }
    name.trim_end_matches(['.', ' '])
}

fn enclosed(word: &str) -> Option<&str> {
    let mut chars = word.chars();
    let close = match chars.next()? {
        '<' => '>',
        '[' => ']',
        '{' => '}',
        '(' => ')',
        _ => return None,
    };
    let open = word.chars().next()?;
    let mut depth = 0usize;
    for (at, c) in word.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return (at + c.len_utf8() == word.len()).then(|| word.get(1..at)).flatten();
            }
        }
    }
    // No closing bracket: drop the opening one.
    word.get(1..)
}

fn literal_default(flag: &mut Flag, literal: &str) {
    let value = literal.trim().trim_matches(['\'', '"']);
    if !matches!(value, "true" | "false") {
        flag.takes = Takes::Value;
    }
    if !value.is_empty() && value != "[]" {
        flag.default = Some(value.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(spec: &str) -> (Vec<String>, Takes, Option<String>, bool) {
        let spec = parse(spec).unwrap();
        let flag = spec.flag;
        (flag.names, flag.takes, flag.value_name, spec.complete)
    }

    #[test]
    fn spellings_and_values() {
        use Takes::{Nothing, OptionalValue, Value};
        for (spec, names, takes, value) in [
            ("-v, --verbose", vec!["-v", "--verbose"], Nothing, None),
            ("-o, --output <FILE>", vec!["-o", "--output"], Value, Some("FILE")),
            ("--color[=WHEN]", vec!["--color"], OptionalValue, Some("WHEN")),
            ("--color [<when>]", vec!["--color"], OptionalValue, Some("when")),
            ("-n NUM, --lines=NUM", vec!["-n", "--lines"], Value, Some("NUM")),
            ("--[no-]pager", vec!["--pager", "--no-pager"], Nothing, None),
            ("--shout / --no-shout", vec!["--shout", "--no-shout"], Nothing, None),
            ("--shout/--no-shout", vec!["--shout", "--no-shout"], Nothing, None),
            ("-chdir=DIR", vec!["-chdir"], Value, Some("DIR")),
            ("-L <path>, --dir <path>", vec!["-L", "--dir"], Value, Some("path")),
            ("-h or --help", vec!["-h", "--help"], Nothing, None),
            ("--timeout duration", vec!["--timeout"], Value, Some("duration")),
            ("-C<n>", vec!["-C"], Value, Some("n")),
            ("-h | --help", vec!["-h", "--help"], Nothing, None),
            ("-?, -h", vec!["-?", "-h"], Nothing, None),
            ("-., --hidden", vec!["-.", "--hidden"], Nothing, None),
            ("--size W H", vec!["--size"], Value, Some("W")),
        ] {
            let expected: Vec<String> = names.into_iter().map(str::to_owned).collect();
            let got = read(spec);
            assert_eq!(got, (expected, takes, value.map(str::to_owned), true), "{spec}");
        }
    }

    #[test]
    fn repeats_and_choices() {
        assert!(parse("-v...").unwrap().flag.repeatable);
        assert!(parse("--file <FILE>...").unwrap().flag.repeatable);
        assert_eq!(parse("--when {a,b}").unwrap().flag.choices, ["a", "b"]);
        assert_eq!(parse("--when [a|b]").unwrap().flag.choices, ["a", "b"]);
        assert!(parse("--when <a,b>").unwrap().flag.choices.is_empty());
    }

    #[test]
    fn brackets_inside_a_value() {
        for (spec, takes, value) in [
            ("-R, --repo [HOST/]OWNER/REPO", Takes::Value, "[HOST/]OWNER/REPO"),
            ("--inspect-port=[host:]port", Takes::Value, "[host:]port"),
            ("--inspect[=[host:]port]", Takes::OptionalValue, "[host:]port"),
        ] {
            let flag = parse(spec).unwrap().flag;
            assert_eq!((flag.takes, flag.value_name.as_deref()), (takes, Some(value)), "{spec}");
        }
    }

    #[test]
    fn many_values_repeat_but_a_placeholder_of_dots_does_not() {
        for spec in ["--host HOST [HOST ...]", "--exclude [EXCLUDE ...]", "--tag <tags...>"] {
            let flag = parse(spec).unwrap().flag;
            assert!(flag.repeatable, "{spec}");
            assert!(!flag.value_name.unwrap().contains('.'), "{spec}");
        }
        assert!(!parse("-X <a>,<b>...").unwrap().flag.repeatable);
        let flag = parse("--eval=...").unwrap().flag;
        assert_eq!((flag.takes, flag.repeatable, flag.value_name), (Takes::Value, false, None));
    }

    #[test]
    fn kubectl_writes_the_default_as_value() {
        let flag = parse("-o, --output='json':").unwrap().flag;
        assert_eq!(flag.default.as_deref(), Some("json"));
        assert_eq!(flag.takes, Takes::Value);
        let flag = parse("--watch=false:").unwrap().flag;
        assert_eq!(flag.takes, Takes::Nothing);
    }

    #[test]
    fn leftovers_are_reported() {
        let spec = parse("--force remove it anyway").unwrap();
        assert!(!spec.complete);
        assert_eq!(spec.flag.names, ["--force"]);
        assert_eq!(spec.flag.takes, Takes::Nothing);
        assert_eq!(spec.rest, "remove it anyway");
        assert!(parse("-<number>").is_none());
        assert!(parse("--").is_none());
    }

    #[test]
    fn a_description_after_a_clear_value() {
        for (text, takes) in [
            ("--color[=<when>] use colored output", Takes::OptionalValue),
            ("--out-dir <DIR> Write output to DIR", Takes::Value),
            ("--config=FILE Read this é file", Takes::Value),
        ] {
            let spec = parse(text).unwrap();
            assert!(spec.complete, "{text}");
            assert_eq!(spec.flag.takes, takes, "{text}");
            assert!(spec.rest.ends_with(text.rsplit(' ').next().unwrap()), "{text}");
        }
    }

    #[test]
    fn broken_brackets_do_not_hang() {
        for spec in ["--a <", "--a [=", "--a {b,", "-a<b", "--a=", "-,-", "--a ><", "--x (", "--é=ü"] {
            parse(spec);
        }
    }
}
