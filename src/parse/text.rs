//! Turns raw program output into clean, indented lines.

/// One line of help, without leading or trailing blanks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// 1-based position in the output.
    pub number: u32,
    /// Leading columns, tabs expanded.
    pub indent: usize,
    pub text: String,
}

/// Help output without colour codes, overstrikes, tabs or control characters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HelpText {
    pub lines: Vec<Line>,
    /// The crawler stopped reading at its size limit.
    pub truncated: bool,
}

const TAB: usize = 8;

impl HelpText {
    pub fn new(raw: &str) -> Self {
        let mut lines: Vec<Line> = clean(&without_env_values(raw))
            .iter()
            .zip(1u32..)
            .map(|(line, number)| {
                let text = line.trim_start();
                Line {
                    number,
                    indent: line.chars().count() - text.chars().count(),
                    text: text.trim_end().to_owned(),
                }
            })
            .collect();
        join_split_values(&mut lines);
        // fang indents the whole page, titles included.
        let least = lines.iter().filter(|l| !l.is_blank()).map(|l| l.indent).min().unwrap_or(0);
        let titled = lines.iter().any(|l| l.indent == least && l.text == "USAGE");
        let margin = if titled { least } else { 0 };
        for line in &mut lines {
            line.indent = line.indent.saturating_sub(margin);
        }
        Self { lines, truncated: false }
    }

    /// Lines that are not blank.
    pub fn filled(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(|l| !l.is_blank())
    }
}

impl Line {
    pub fn is_blank(&self) -> bool {
        self.text.is_empty()
    }
}

/// bpaf breaks the line between `--format=` and a long `<a|b|c>`.
fn join_split_values(lines: &mut [Line]) {
    for at in 1..lines.len() {
        let Some((flag, value)) = lines.get_mut(at - 1..=at).and_then(|pair| match pair {
            [flag, value] => Some((flag, value)),
            _ => None,
        }) else {
            continue;
        };
        if flag.text.starts_with('-') && flag.text.ends_with('=') && value.text.starts_with('<') {
            flag.text.push_str(&std::mem::take(&mut value.text));
        }
    }
}

/// clap prints `[env: NAME=value]` with the value that is set right now. That can
/// be a token, which must not end up in a snapshot or a comment, and it differs
/// from machine to machine.
fn without_env_values(raw: &str) -> String {
    const MARK: &str = "[env: ";
    let mut parts = raw.split(MARK);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str(MARK);
        let is_name = |name: &str| !name.is_empty() && !name.contains([']', ' ', '\n']);
        let Some((name, rest)) = part.split_once('=').filter(|(name, _)| is_name(name)) else {
            out.push_str(part);
            continue;
        };
        out.push_str(name);
        out.push('=');
        // The value can contain `]` and can be wrapped. Without an end, it is
        // taken to go on until the next blank line.
        let closes = |&(at, _): &(usize, &str)| {
            rest.get(at + 1..).is_none_or(|t| t.is_empty() || t.starts_with(char::is_whitespace))
        };
        let end = rest.match_indices(']').find(closes).map(|(at, _)| at);
        let blank = || ["\n\n", "\n\r\n"].iter().filter_map(|gap| rest.find(gap)).min();
        let end = end.or_else(blank).unwrap_or(rest.len());
        let (value, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
        // Lines keep their numbers.
        out.extend(value.chars().filter(|c| *c == '\n'));
        out.push_str(after);
    }
    out
}

fn clean(raw: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut width = 0;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => skip_escape(&mut chars),
            '\u{8}' => {
                if line.pop().is_some() {
                    width -= 1;
                }
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut line));
                width = 0;
            }
            '\t' => {
                let mut pad = TAB - width % TAB;
                // A tab between two columns must stay recognisable as a gap.
                if pad == 1 && !line.trim().is_empty() {
                    pad += TAB;
                }
                line.extend(std::iter::repeat_n(' ', pad));
                width += pad;
            }
            '\u{a0}' => {
                line.push(' ');
                width += 1;
            }
            c if c.is_control() => {}
            c => {
                line.push(c);
                width += 1;
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.next() {
        // CSI: ends with a byte in @..~
        Some('[') => {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
        // OSC, such as a hyperlink: ends with BEL or ESC \
        Some(']') => {
            while let Some(c) = chars.next() {
                if c == '\u{7}' {
                    break;
                }
                if c == '\u{1b}' {
                    chars.next();
                    break;
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(raw: &str) -> Vec<(usize, String)> {
        let lines = HelpText::new(raw).lines;
        lines.into_iter().map(|l| (l.indent, l.text)).collect()
    }

    #[test]
    fn strips_colour_links_and_overstrikes() {
        let raw =
            "\u{1b}[1mUsage:\u{1b}[0m x\nN\u{8}NA\u{8}AME\n\u{1b}]8;;http://a\u{1b}\\link\u{1b}]8;;\u{7}";
        assert_eq!(texts(raw), [(0, "Usage: x".into()), (0, "NAME".into()), (0, "link".into())]);
    }

    #[test]
    fn values_from_the_environment_are_dropped() {
        for (raw, expected) in [
            ("-t  Token [env: TOKEN=s3cr3t] [default: a]", "-t  Token [env: TOKEN=] [default: a]"),
            ("x [env: LIST=[\"s3cr3t\"]] y", "x [env: LIST=] y"),
            ("x [env: A=s3cr3t\n  s3cr3t]\nnext", "x [env: A=\n]\nnext"),
            ("x [env: A=s3cr3t\n\nnext", "x [env: A=\n\nnext"),
            ("x [env: A=s3cr3t\r\n\r\nnext", "x [env: A=\n\r\nnext"),
            ("x [env: A] b=c [env: B=]", "x [env: A] b=c [env: B=]"),
            ("x [env: A=s3cr3t", "x [env: A="),
        ] {
            assert_eq!(without_env_values(raw), expected, "{raw}");
        }
        assert_eq!(texts("a [env: A=s3cr3t\r\n  b]\r\nc").len(), 3);
    }

    #[test]
    fn expands_tabs_and_keeps_column_gaps() {
        assert_eq!(texts("\t-a\tall"), [(8, "-a      all".into())]);
        // The tab after seven characters would only be one column wide.
        assert_eq!(texts("--seven\tx"), [(0, "--seven         x".into())]);
    }

    #[test]
    fn accepts_every_line_ending() {
        assert_eq!(texts("a\r\nb\rc\n\nd").len(), 5);
        assert!(texts("").is_empty());
    }

    #[test]
    fn unfinished_escapes_end_quietly() {
        for raw in ["\u{1b}", "\u{1b}[", "\u{1b}]8;", "\u{8}\u{8}a", "\u{1b}[31"] {
            HelpText::new(raw);
        }
    }
}
