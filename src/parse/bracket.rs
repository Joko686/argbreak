//! npm lists its flags in brackets below `Options:` and explains them further down:
//!
//! ```text
//! [-S|--save|--no-save] [--omit <dev|peer> [--omit <dev|peer> ...]]
//! ```

use super::generic::doubt;
use super::spec;
use super::text::Line;
use crate::model::{Doubt, Flag, Takes, Uncertain};

/// Splits the leading bracket lines off a list of options.
pub fn split(body: &[Line]) -> (&[Line], &[Line]) {
    let mut end = 0;
    let mut found = false;
    for line in body {
        if line.text.starts_with("[-") {
            found = true;
        } else if !line.is_blank() {
            break;
        }
        end += 1;
    }
    let end = if found { end } else { 0 };
    body.split_at_checked(end).unwrap_or((&[], body))
}

/// The flags of the bracket lines. What does not fit is added to `uncertain`.
pub fn read(lines: &[Line], uncertain: &mut Vec<Uncertain>) -> Vec<(Flag, u32)> {
    let mut found = Vec::new();
    for line in lines.iter().filter(|l| !l.is_blank()) {
        let (groups, clean) = groups(&line.text);
        let mut readable = clean;
        for group in groups {
            readable &= read_group(group, line.number, &mut found);
        }
        if !readable {
            uncertain.push(doubt(line, Doubt::UnreadableFlag));
        }
    }
    found
}

/// The contents of the outermost brackets, and whether nothing else is there.
fn groups(text: &str) -> (Vec<&str>, bool) {
    let mut found = Vec::new();
    let mut clean = true;
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '[' => {
                if depth == 0 {
                    start = at + 1;
                }
                depth += 1;
            }
            ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    found.extend(text.get(start..at));
                }
            }
            c if depth == 0 && !c.is_whitespace() => clean = false,
            _ => {}
        }
    }
    (found, clean && depth == 0)
}

/// One `[...]`. Returns false if some of it could not be read.
fn read_group(group: &str, line: u32, found: &mut Vec<(Flag, u32)>) -> bool {
    // `[--x <v> [--x <v> ...]]` says that the flag can be given again.
    let (group, repeatable) = match group.split_once(" [") {
        Some((first, again)) if again.ends_with("...]") => (first, true),
        _ => (group, false),
    };
    let mut readable = true;
    // A short spelling right before a long one names the same flag. All other
    // alternatives are flags of their own.
    let mut short: Option<String> = None;
    for part in alternatives(group) {
        let read = spec::parse(part).filter(|s| s.complete && part.starts_with('-'));
        let Some(read) = read else {
            readable = false;
            continue;
        };
        let mut flag = read.flag;
        flag.repeatable |= repeatable;
        let is_long = flag.names.iter().all(|n| n.starts_with("--"));
        if let Some(name) = short.take() {
            if is_long {
                flag.names.insert(0, name);
            } else {
                found.push((Flag { names: vec![name], ..Flag::default() }, line));
            }
        }
        match flag.names.as_slice() {
            [name] if !name.starts_with("--") && flag.takes == Takes::Nothing => short = Some(name.clone()),
            _ => found.push((flag, line)),
        }
    }
    if let Some(name) = short {
        found.push((Flag { names: vec![name], ..Flag::default() }, line));
    }
    readable
}

/// Splits at the bars outside `<...>`.
fn alternatives(group: &str) -> Vec<&str> {
    let mut depth = 0usize;
    group
        .split(|c| {
            match c {
                '<' | '[' => depth += 1,
                '>' | ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
            c == '|' && depth == 0
        })
        .map(str::trim)
        .collect()
}
