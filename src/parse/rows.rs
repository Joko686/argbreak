//! Groups the lines of a section into entries: a spec on the left and the
//! description to its right or below it.

use super::text::Line;

/// One entry of a list, such as `-o, --output <FILE>  Where to write`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row<'a> {
    pub line: &'a Line,
    pub spec: &'a str,
    /// Description on the first line, may be empty.
    pub description: &'a str,
    /// Lines below that belong to this entry.
    pub more: Vec<&'a Line>,
}

impl Row<'_> {
    /// First line and continuation lines joined with spaces.
    pub fn full_description(&self) -> String {
        let mut text = self.description.to_owned();
        for line in &self.more {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&line.text);
        }
        text
    }
}

/// What a section consists of, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item<'a> {
    Row(Row<'a>),
    /// A line that belongs to no entry.
    Prose(&'a Line),
}

/// Splits `spec  description` at the first gap of two or more blanks. A gap
/// right after a comma, as in `-v,  --verbose`, does not count.
pub fn split_columns(text: &str) -> (&str, &str) {
    let mut from = 0;
    while let Some(tail) = text.get(from..) {
        let Some(gap) = tail.find("  ") else { break };
        let (left, right) = text.split_at_checked(from + gap).unwrap_or((text, ""));
        let right_trimmed = right.trim_start();
        if left.ends_with(',') && right_trimmed.starts_with('-') {
            from += gap + (right.len() - right_trimmed.len());
            continue;
        }
        return (left, right_trimmed);
    }
    (text, "")
}

/// Column where the description of a first line starts.
fn description_column(line: &Line) -> Option<usize> {
    let (_, description) = split_columns(&line.text);
    (!description.is_empty()).then(|| line.indent + line.text.chars().count() - description.chars().count())
}

/// The column where most descriptions of a list start.
fn usual_column(body: &[Line]) -> Option<usize> {
    let mut counts = std::collections::BTreeMap::new();
    let flags = body.iter().filter(|l| starts_like_flag(&l.text));
    for column in flags.filter_map(description_column) {
        *counts.entry(column).or_insert(0u32) += 1;
    }
    counts.into_iter().filter(|(_, n)| *n > 1).max_by_key(|(_, n)| *n).map(|(column, _)| column)
}

/// Like [`split_columns`], but also splits after a single blank if the text
/// there starts exactly where the other descriptions do.
fn split_at_usual(line: &Line, usual: Option<usize>) -> (&str, &str) {
    let (spec, description) = split_columns(&line.text);
    if description.is_empty()
        && let Some(at) = usual.and_then(|column| column.checked_sub(line.indent + 1))
        && let Some((blank, ' ')) = line.text.char_indices().nth(at)
        && let Some((left, right)) = line.text.split_at_checked(blank)
        // node: `--experimental-x, --no-x` is as long as the column is wide.
        && !(left.ends_with(',') && right.trim_start().starts_with('-'))
    {
        return (left.trim_end(), right.trim_start());
    }
    (spec, description)
}

/// Reads a list of flags. An entry starts with a dash; everything indented
/// below it belongs to it.
pub fn flag_items(body: &[Line]) -> Vec<Item<'_>> {
    let mut items: Vec<Item<'_>> = Vec::new();
    // Indent and description column of the entry being read.
    let mut open: Option<(usize, Option<usize>)> = None;
    let mut outermost = usize::MAX;
    let usual = usual_column(body);
    for line in body.iter().filter(|l| !l.is_blank()) {
        let is_flag = starts_like_flag(&line.text);
        if let Some((indent, column)) = open {
            let inside = match column {
                Some(column) => line.indent + 1 >= column,
                None if is_flag => line.indent > indent + 6,
                None => line.indent > indent,
            };
            let inside = inside || (!is_flag && line.indent > indent);
            if inside
                && line.indent > outermost
                && let Some(Item::Row(row)) = items.last_mut()
            {
                row.more.push(line);
                if column.is_none() && !is_flag {
                    open = Some((indent, Some(line.indent)));
                }
                continue;
            }
        }
        if is_flag {
            let (spec, description) = split_at_usual(line, usual);
            items.push(Item::Row(Row { line, spec, description, more: Vec::new() }));
            outermost = outermost.min(line.indent);
            open = Some((line.indent, description_column(line)));
        } else {
            items.push(Item::Prose(line));
            open = None;
        }
    }
    items
}

/// Reads a list of names, such as commands or arguments. The least indented
/// lines start an entry.
pub fn name_rows(body: &[Line]) -> Vec<Row<'_>> {
    let filled = || body.iter().filter(|l| !l.is_blank());
    let base = filled().map(|l| l.indent).min().unwrap_or(0);
    let mut rows: Vec<Row<'_>> = Vec::new();
    for line in filled() {
        match rows.last_mut() {
            Some(row) if line.indent > base => row.more.push(line),
            _ => {
                let (spec, description) = split_columns(&line.text);
                rows.push(Row { line, spec, description, more: Vec::new() });
            }
        }
    }
    rows
}

/// `-x`, `--long` or `--[no-]x`, but not a bullet, a rule or a negative number.
pub fn starts_like_flag(text: &str) -> bool {
    let body = text.trim_start_matches('-');
    let dashes = text.len() - body.len();
    let Some(first) = body.chars().next() else {
        return false;
    };
    match dashes {
        // ripgrep has `-.`
        1 => first.is_alphanumeric() || "?#@<[".contains(first) || body == "." || body.starts_with(".,"),
        2 => first.is_alphanumeric() || first == '[' || first == '<',
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::text::HelpText;
    use super::*;

    fn read(raw: &str) -> Vec<(String, String)> {
        let help = HelpText::new(raw);
        flag_items(&help.lines)
            .iter()
            .map(|item| match item {
                Item::Row(row) => (row.spec.to_owned(), row.full_description()),
                Item::Prose(line) => (String::new(), line.text.clone()),
            })
            .collect()
    }

    #[test]
    fn short_and_long_flags_with_wrapped_text() {
        let raw = "  -a, --all      Show all\n                 entries\n      --beta     Second\n";
        assert_eq!(
            read(raw),
            [("-a, --all".into(), "Show all entries".into()), ("--beta".into(), "Second".into())]
        );
    }

    #[test]
    fn descriptions_below_the_flag() {
        let raw =
            "  -a, --all\n          Show all\n\n          --all is slow\n\n      --beta\n          Second\n";
        assert_eq!(
            read(raw),
            [("-a, --all".into(), "Show all --all is slow".into()), ("--beta".into(), "Second".into())]
        );
    }

    #[test]
    fn prose_between_groups_stays_prose() {
        let raw = "  Pick one.\n  --a  x\n  And more.\n  --b  y\n";
        assert_eq!(read(raw).len(), 4);
    }

    #[test]
    fn one_blank_is_enough_at_the_usual_column() {
        let raw = "  --a      One\n  --b      Two\n  --cccccc Three words here\n";
        assert_eq!(read(raw)[2], ("--cccccc".into(), "Three words here".into()));
    }

    #[test]
    fn a_second_spelling_at_the_usual_column_is_no_description() {
        let raw = "  --a         One\n  --b         Two\n  --cccccccc, --no-c\n              Three\n";
        assert_eq!(read(raw)[2], ("--cccccccc, --no-c".into(), "Three".into()));
    }

    #[test]
    fn gap_after_a_comma_is_not_a_column() {
        assert_eq!(split_columns("-v,  --verbose  More"), ("-v,  --verbose", "More"));
        assert_eq!(split_columns("plain"), ("plain", ""));
    }

    #[test]
    fn what_starts_like_a_flag() {
        for yes in ["-a", "--all", "-?", "-.", "-., --hidden", "--[no-]x", "-<n>", "-1"] {
            assert!(starts_like_flag(yes), "{yes}");
        }
        for no in ["- item", "---", "--", "-", "----x", "a-b", ""] {
            assert!(!starts_like_flag(no), "{no}");
        }
    }
}
