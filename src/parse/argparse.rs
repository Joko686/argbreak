//! Python's argparse. Subcommands hide in the list of positional arguments, and
//! a lone `...` in the usage line stands for whatever follows.

use std::collections::BTreeSet;

use super::generic::read_with;
use super::layout::{Section, SectionKind};
use super::rows::{self, Row};
use super::spec;
use super::text::{HelpText, Line};
use super::{Context, HelpParser, Page, Subcommand, is_command_name};
use crate::model::{Arg, Dialect};

pub struct Argparse;

impl HelpParser for Argparse {
    fn dialect(&self) -> Dialect {
        Dialect::Argparse
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        let lower_usage = help.filled().next().is_some_and(|l| l.text.starts_with("usage: "));
        if help.filled().any(|l| l.text.contains("show this help message and exit")) {
            95
        } else if lower_usage && help.filled().any(|l| l.text == "positional arguments:") {
            85
        } else {
            0
        }
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        let lines: Vec<&Line> = help.lines.iter().collect();
        // Braces followed by `...` mark subcommands.
        let usage = usage_block(&lines);
        let mut page =
            read_with(help, context, without_dots, |page, sections| positionals(page, sections, &usage));
        // A list with one value looks like a placeholder elsewhere, but
        // argparse puts nothing else in braces.
        for flag in page.flags.iter_mut().filter(|f| f.choices.is_empty()) {
            let only = flag.value_name.iter().filter(|name| usage.contains(&format!("{{{name}}}")));
            flag.choices = only.cloned().collect();
        }
        page
    }
}

/// argparse writes repetition as `[x ...]`. A lone `...` follows subcommands or
/// the arguments that are passed on.
fn without_dots(form: &str) -> String {
    form.split(' ').filter(|word| *word != "...").collect::<Vec<_>>().join(" ")
}

/// The usage lines joined, up to the first blank line.
fn usage_block(lines: &[&Line]) -> String {
    let block = lines.iter().skip_while(|l| l.is_blank()).take_while(|l| !l.is_blank());
    block.map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")
}

fn positionals(page: &mut Page, sections: &[Section<'_>], usage: &str) {
    let mut listed: Vec<String> = Vec::new();
    let mut grouped_names: BTreeSet<String> = BTreeSet::new();
    let arguments = sections.iter().filter(|s| s.kind == SectionKind::Arguments);
    for row in arguments.flat_map(|s| rows::name_rows(s.body)) {
        let name = row.spec.to_owned();
        let braces = name.starts_with('{') && name.ends_with('}');
        // Entries of subcommands sit two columns below their group.
        let nested: Vec<&Line> =
            row.more.iter().copied().filter(|l| l.indent == row.line.indent + 2).collect();
        let grouped = !nested.is_empty();
        if grouped {
            subcommands(page, &row);
        } else if braces && usage.contains(&format!("{name} ...")) {
            // Subcommands without help texts: the braces are the only list.
            for command in spec::choices(&name) {
                add(page, &command, Vec::new(), String::new());
            }
        } else {
            listed.push(name);
            continue;
        }
        grouped_names.insert(name.trim_matches(['{', '}']).to_owned());
    }
    page.args.retain(|a| !grouped_names.contains(&a.name));
    // Arguments that the usage line only shows as `...`.
    if usage.split(' ').any(|word| word == "...") {
        let words: BTreeSet<&str> = usage.split([' ', '[', ']']).collect();
        let present: BTreeSet<String> = page.args.iter().map(|a| a.name.clone()).collect();
        for name in listed {
            let shown = name.trim_matches(['{', '}']);
            let in_usage = present.contains(shown) || words.contains(name.as_str());
            if !in_usage && !name.contains(' ') {
                page.args.push(Arg { name: shown.to_owned(), repeatable: true, ..Arg::default() });
            }
        }
    }
}

/// `    init (new)  create a project`, with wrapped text below.
fn subcommands(page: &mut Page, group: &Row<'_>) {
    let mut entries: Vec<(&Line, String)> = Vec::new();
    for line in &group.more {
        if line.indent == group.line.indent + 2 {
            entries.push((line, String::new()));
        } else if let Some((_, wrapped)) = entries.last_mut() {
            wrapped.push(' ');
            wrapped.push_str(&line.text);
        }
    }
    for (line, wrapped) in entries {
        let (spec, description) = rows::split_columns(&line.text);
        let summary = format!("{description}{wrapped}").trim().to_owned();
        let (name, aliases) = spec.split_once(" (").unwrap_or((spec, ""));
        let aliases = aliases.trim_end_matches(')').split(", ").filter(|a| is_command_name(a));
        add(page, name, aliases.map(str::to_owned).collect(), summary);
    }
}

fn add(page: &mut Page, name: &str, aliases: Vec<String>, summary: String) {
    if is_command_name(name) {
        page.add_command(Subcommand { name: name.to_owned(), aliases, summary, deprecated: false });
    }
}
