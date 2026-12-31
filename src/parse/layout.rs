//! Splits a help page into titled sections.

use super::rows::{split_columns, starts_like_flag};
use super::text::{HelpText, Line};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    Usage,
    Options,
    /// Options that also apply to other commands.
    GlobalOptions,
    Commands,
    Arguments,
    Aliases,
    Examples,
    /// Environment variables, exit codes, links: text that lists no interface.
    Other,
    /// Text before the first title, or under a title that says nothing.
    Untitled,
}

#[derive(Debug, Clone)]
pub struct Section<'a> {
    pub kind: SectionKind,
    pub title: &'a str,
    /// Text on the title line itself, as in `Usage: tool [OPTIONS]`.
    pub inline: Option<&'a Line>,
    pub body: &'a [Line],
}

/// Cuts the page at its titles. Every line ends up in exactly one section or is
/// the title of one.
pub fn sections(help: &HelpText) -> Vec<Section<'_>> {
    let lines = help.lines.as_slice();
    let mut found: Vec<Section<'_>> = Vec::new();
    let mut open = Open { kind: SectionKind::Untitled, title: "", inline: None, start: 0 };
    let mut title_indent = 0;
    let mut body_indent = None;
    let mut gap = false;
    for (at, line) in lines.iter().enumerate() {
        if line.is_blank() {
            gap = true;
            continue;
        }
        let rest = lines.get(at + 1..).unwrap_or_default();
        let may_be_title = body_indent.is_none_or(|indent| line.indent < indent) || line.indent == 0;
        let title = if may_be_title { title(line, rest) } else { None };
        if let Some((kind, title, inline)) = title {
            open.close(lines, at, &mut found);
            open = Open { kind, title, inline: inline.then_some(line), start: at + 1 };
            title_indent = line.indent;
            body_indent = None;
        } else if body_indent.is_none() {
            body_indent = Some(line.indent);
        } else if gap
            && !open.title.is_empty()
            && line.indent <= title_indent
            && body_indent > Some(title_indent)
        {
            // Back at the margin: a closing remark, not part of the list above.
            open.close(lines, at, &mut found);
            open = Open { kind: SectionKind::Untitled, title: "", inline: None, start: at };
            body_indent = Some(line.indent);
        }
        gap = false;
    }
    open.close(lines, lines.len(), &mut found);
    found
}

struct Open<'a> {
    kind: SectionKind,
    title: &'a str,
    inline: Option<&'a Line>,
    start: usize,
}

impl<'a> Open<'a> {
    fn close(&self, lines: &'a [Line], end: usize, found: &mut Vec<Section<'a>>) {
        let body = lines.get(self.start..end).unwrap_or_default();
        if self.title.is_empty() && body.iter().all(Line::is_blank) {
            return;
        }
        let (body, tail) = match self.kind {
            SectionKind::Usage => split_usage(self.inline, body),
            _ => (body, Default::default()),
        };
        found.push(Section { kind: self.kind, title: self.title, inline: self.inline, body });
        if tail.iter().any(|l| !l.is_blank()) {
            found.push(Section { kind: SectionKind::Untitled, title: "", inline: None, body: tail });
        }
    }
}

/// Separates usage lines from the text below them. argparse and GNU programs put
/// the description, and sometimes the flags, there without a title.
fn split_usage<'a>(inline: Option<&Line>, body: &'a [Line]) -> (&'a [Line], &'a [Line]) {
    let mut program = inline.and_then(|l| strip_usage(&l.text)).and_then(|t| t.split_whitespace().next());
    let mut gap = false;
    for (at, line) in body.iter().enumerate() {
        if line.is_blank() {
            gap = program.is_some();
            continue;
        }
        let first = line.text.trim_start_matches("$ ").split_whitespace().next();
        let another_form = first == program || first == Some("or:");
        let entry = starts_like_flag(&line.text) && !split_columns(&line.text).1.is_empty();
        if program.is_none() {
            program = first;
        } else if entry || ((gap || line.indent == 0) && !another_form) {
            return body.split_at_checked(at).unwrap_or((body, Default::default()));
        }
    }
    (body, Default::default())
}

fn title<'a>(line: &'a Line, rest: &[Line]) -> Option<(SectionKind, &'a str, bool)> {
    let text = line.text.as_str();
    if let Some(usage) = strip_usage(text) {
        return Some((SectionKind::Usage, "Usage", !usage.is_empty()));
    }
    if text.starts_with('-') || text.contains("  ") || text.chars().count() > 70 {
        return None;
    }
    let next = rest.iter().find(|l| !l.is_blank())?;
    // npm starts the list below `Options:` with `[-x|--yes]` at the margin.
    let leads = next.indent > line.indent || next.text.starts_with('-') || next.text.starts_with("[-");
    if !leads {
        return None;
    }
    if let Some(name) = text.strip_suffix(':') {
        let known = classify(name);
        // "Set one of the following values:" is a sentence, not a title.
        let short = name.split_whitespace().count() <= 6;
        return (known.is_some() || short).then(|| {
            let kind = known.unwrap_or_else(|| by_content(rest, line.indent));
            (kind, name, false)
        });
    }
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    // Only at the margin: argparse indents a `COMMAND` metavar above its list.
    if line.indent == 0 && letters().count() >= 3 && letters().all(char::is_uppercase) {
        let kind = classify(text).unwrap_or_else(|| by_content(rest, line.indent));
        return Some((kind, text, false));
    }
    // git: "work on the current change (see also: git help everyday)" directly
    // above an indented two-column list.
    let close = rest.first().is_some_and(|l| !l.is_blank() && l.indent > 0);
    if line.indent == 0 && close {
        let kind = by_content(rest, 0);
        let listed = matches!(kind, SectionKind::Options | SectionKind::Commands);
        return listed.then_some((kind, text, false));
    }
    None
}

/// The text after `usage:`, in any capitalisation. A bare `USAGE` line counts.
pub fn strip_usage(text: &str) -> Option<&str> {
    for word in ["usage", "synopsis"] {
        let Some((head, tail)) = text.split_at_checked(word.len()) else {
            continue;
        };
        if head.eq_ignore_ascii_case(word) {
            if tail.is_empty() {
                return Some("");
            }
            if let Some(tail) = tail.strip_prefix(':') {
                return Some(tail.trim());
            }
        }
    }
    None
}

fn classify(title: &str) -> Option<SectionKind> {
    let title = title.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| title.contains(w));
    if has(&["example"]) {
        Some(SectionKind::Examples)
    } else if has(&[
        "environment",
        "exit ",
        "see also",
        "learn more",
        "more help",
        "help topics",
        "json fields",
    ]) {
        Some(SectionKind::Other)
    } else if has(&["option", "flag", "switch"]) {
        let shared = has(&["global", "inherited", "persistent"]);
        Some(if shared { SectionKind::GlobalOptions } else { SectionKind::Options })
    } else if has(&["command"]) {
        Some(SectionKind::Commands)
    } else if has(&["argument", "positional", "parameters"]) || title == "args" {
        Some(SectionKind::Arguments)
    } else if has(&["alias"]) {
        Some(SectionKind::Aliases)
    } else {
        None
    }
}

/// Judges a section with an unhelpful title by its rows.
fn by_content(rest: &[Line], title_indent: usize) -> SectionKind {
    let mut flags = 0;
    let mut pairs = 0;
    let mut other = 0;
    let mut base = None;
    // The first rows tell. Looking at all of them would make a page of many
    // titles take quadratic time.
    for line in rest.iter().filter(|l| !l.is_blank()).take(200) {
        if line.indent <= title_indent && !line.text.starts_with('-') {
            break;
        }
        if line.text.starts_with('-') {
            flags += 1;
            continue;
        }
        if line.indent > *base.get_or_insert(line.indent) {
            continue;
        }
        let name = line.text.split("  ").next().unwrap_or_default();
        if line.text.contains("  ") && super::is_command_name(name) && name.starts_with(char::is_lowercase) {
            pairs += 1;
        } else {
            other += 1;
        }
    }
    if flags > 0 && flags >= pairs {
        SectionKind::Options
    } else if pairs > other {
        SectionKind::Commands
    } else {
        SectionKind::Untitled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(raw: &str) -> Vec<(SectionKind, String)> {
        let help = HelpText::new(raw);
        let found = sections(&help);
        found.iter().map(|s| (s.kind, s.title.to_owned())).collect()
    }

    #[test]
    fn colon_and_capital_titles() {
        let raw =
            "A tool\n\nUSAGE\n  tool <command>\n\nCORE COMMANDS\n  auth: x\n\nGlobal Flags:\n  -h  help\n";
        assert_eq!(
            kinds(raw),
            [
                (SectionKind::Untitled, String::new()),
                (SectionKind::Usage, "Usage".into()),
                (SectionKind::Commands, "CORE COMMANDS".into()),
                (SectionKind::GlobalOptions, "Global Flags".into()),
            ]
        );
    }

    #[test]
    fn a_title_above_a_bracket_list() {
        assert_eq!(kinds("Options:\n[-a|--all] [--json]\n").first().map(|k| k.0), Some(SectionKind::Options));
    }

    #[test]
    fn an_indented_capital_word_is_no_title() {
        assert_eq!(kinds("positional arguments:\n  COMMAND\n    init  x\n").len(), 1);
    }

    #[test]
    fn a_colon_inside_a_description_is_no_title() {
        let raw = "Options:\n  --when <W>\n          One of:\n            now\n            later\n  --b  x\n";
        assert_eq!(kinds(raw).len(), 1);
    }

    #[test]
    fn untitled_groups_of_commands() {
        let raw =
            "start a working area (see also: git help tutorial)\n   clone     Clone\n   init      Create\n";
        assert_eq!(kinds(raw).first().map(|k| k.0), Some(SectionKind::Commands));
    }

    #[test]
    fn text_below_the_usage_lines_is_not_usage() {
        for raw in [
            "usage: t [-h]\n         [-x]\n\nDoes things.\n\n  -x  y\n",
            "Usage: t [-x]\nDoes things.\n\n  -x  y\n",
            "Usage: t [-x] <url>\n -x, --long  Curl does this\n",
        ] {
            let help = HelpText::new(raw);
            let found = sections(&help);
            assert_eq!(found[1].kind, SectionKind::Untitled, "{raw}");
        }
    }

    #[test]
    fn a_closing_remark_ends_the_list() {
        let raw = "Commands:\n    build  Build\n\nSee 'tool help' for more.\n";
        assert_eq!(kinds(raw)[1].0, SectionKind::Untitled);
    }

    #[test]
    fn unknown_titles_are_judged_by_their_rows() {
        let raw = "Networking:\n  --proxy URL  Use it\n\nNotes:\n  Some words here.\n";
        let kinds: Vec<_> = kinds(raw).into_iter().map(|k| k.0).collect();
        assert_eq!(kinds, [SectionKind::Options, SectionKind::Untitled]);
    }
}
