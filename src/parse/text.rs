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
        let lines = clean(raw)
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
