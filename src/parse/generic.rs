//! Reads any sectioned help page. Framework parsers build on [`read`].

use std::collections::{BTreeMap, BTreeSet};

use super::layout::{self, Section, SectionKind};
use super::rows::{self, Item, Row};
use super::text::{HelpText, Line};
use super::usage::{self, Usage};
use super::{Context, HelpParser, Page, Subcommand, bracket, describe, is_command_name, spec};
use crate::model::{Arg, Dialect, Doubt, Flag, Takes, Uncertain};

pub struct Generic;

impl HelpParser for Generic {
    fn dialect(&self) -> Dialect {
        Dialect::Generic
    }

    fn confidence(&self, _: &HelpText) -> u8 {
        1
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        read(help, context)
    }
}

/// Reads a page by the conventions that most frameworks share.
pub fn read(help: &HelpText, context: Context<'_>) -> Page {
    read_with(help, context, |form| form.to_owned(), |_, _| {})
}

/// [`read`] with the two places where a framework differs: `usage` rewrites each
/// usage form before it is read, and `fix` adjusts the page before the prose is
/// checked for flags that no list contains.
pub fn read_with(
    help: &HelpText,
    context: Context<'_>,
    usage: fn(&str) -> String,
    fix: impl FnOnce(&mut Page, &[Section<'_>]),
) -> Page {
    let mut page = Page::default();
    let sections = layout::sections(help);
    let forms = usage_forms(&sections, context);
    let usage = usage::merge(forms.iter().map(|f| usage::parse(&usage(f), context.path)).collect());
    let mut prose: Vec<&Line> = Vec::new();
    for section in &sections {
        match section.kind {
            SectionKind::Options => flags(section.body, false, &mut page, &mut prose),
            SectionKind::GlobalOptions => flags(section.body, true, &mut page, &mut prose),
            SectionKind::Commands => commands(section.body, context, &mut page),
            SectionKind::Arguments => arguments(section.body, &usage, &mut page),
            SectionKind::Aliases => aliases(section.body, context, &mut page),
            SectionKind::Untitled => {
                flags(section.body, false, &mut page, &mut prose);
            }
            SectionKind::Usage | SectionKind::Examples | SectionKind::Other => {}
        }
    }
    apply_usage(usage, &mut page);
    preamble(&sections, context, &mut page);
    fix(&mut page, &sections);
    add_opposites(&mut page);
    doubt_unlisted_flags(&prose, context, &mut page);
    if help.truncated {
        let last = help.lines.last().map_or(1, |l| l.number);
        page.uncertain.push(Uncertain { line: last, text: String::new(), reason: Doubt::Truncated });
    }
    page
}

/// Collects the usage forms of a page, wrapped lines joined.
pub fn usage_forms(sections: &[Section<'_>], context: Context<'_>) -> Vec<String> {
    let mut forms: Vec<String> = Vec::new();
    for section in sections.iter().filter(|s| s.kind == SectionKind::Usage) {
        let inline = section.inline.and_then(|l| layout::strip_usage(&l.text)).filter(|t| !t.is_empty());
        let program = inline.and_then(|t| t.split_whitespace().next()).unwrap_or(context.program).to_owned();
        let start = forms.len();
        forms.extend(inline.map(str::to_owned));
        // Indent and first word of the first form below the title.
        let mut lead: Option<(usize, &str)> = None;
        for line in section.body.iter().filter(|l| !l.is_blank()) {
            let text = line.text.as_str();
            let text = text.strip_prefix("or:").map_or(text, str::trim);
            let text = text.strip_prefix("$ ").unwrap_or(text);
            let first = text.split_whitespace().next().unwrap_or_default();
            // pip writes several forms that start with the full path of Python,
            // which is not the name of the program.
            let again = lead == Some((line.indent, first));
            lead = lead.or(Some((line.indent, first)));
            let starts = again || first == program || program_matches(first, context.program);
            if starts || forms.len() == start {
                forms.push(text.to_owned());
            } else if let Some(form) = forms.last_mut() {
                form.push(' ');
                form.push_str(text);
            }
        }
    }
    forms
}

fn program_matches(word: &str, program: &str) -> bool {
    let word = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let word = word.strip_suffix(".exe").unwrap_or(word);
    !program.is_empty() && word == program
}

/// Reads every flag entry in `body`. Other lines go to `prose`.
pub fn flags<'a>(body: &'a [Line], global: bool, page: &mut Page, prose: &mut Vec<&'a Line>) {
    let (brackets, body) = bracket::split(body);
    let bracketed = bracket::read(brackets, &mut page.uncertain);
    let npm = !bracketed.is_empty();
    for (mut flag, number) in bracketed {
        flag.global = global;
        // `--color|--no-color|--color always`: with and without a value.
        match twin(page, &flag) {
            Some(twin) if twin.takes != flag.takes => twin.takes = Takes::OptionalValue,
            _ => add_flag(flag, &Line { number, indent: 0, text: String::new() }, page),
        }
    }
    for item in rows::flag_items(body) {
        match item {
            Item::Prose(line) => prose.push(line),
            Item::Row(row) => {
                if let Some(mut flag) = flag(&row, page) {
                    flag.global = global;
                    // The entries below npm's brackets only describe the flags.
                    match twin_at(page, &flag).filter(|_| npm) {
                        Some(at) if flag.takes == Takes::Nothing => describe_twin(at, flag, page),
                        _ => add_flag(flag, row.line, page),
                    }
                }
                // The entry's own spellings are listed by now, so only mentions
                // of other flags remain to be checked.
                prose.push(row.line);
                prose.extend(row.more);
            }
        }
    }
}

fn flag(row: &Row<'_>, page: &mut Page) -> Option<Flag> {
    let read = spec::parse(row.spec);
    if read.as_ref().is_none_or(|s| !s.complete) {
        page.uncertain.push(doubt(row.line, Doubt::UnreadableFlag));
    }
    let read = read?;
    let mut flag = read.flag;
    if row.description.is_empty() && !read.rest.is_empty() {
        let row = Row { description: read.rest, ..row.clone() };
        describe::apply(&mut flag, &row);
    } else {
        describe::apply(&mut flag, row);
    }
    Some(flag)
}

fn describe_twin(at: usize, entry: Flag, page: &mut Page) {
    merge_names(at, entry.names, page);
    let Some(twin) = page.flags.get_mut(at) else { return };
    twin.description = entry.description;
    twin.deprecated |= entry.deprecated;
}

/// pip writes `(use --no-x to ...)` below `--x`, ripgrep and ruff write `can be
/// disabled with --no-x`. Such a flag exists although it has no row of its own.
/// It is not another spelling: it does the opposite.
pub fn add_opposites(page: &mut Page) {
    let mut found: Vec<Flag> = Vec::new();
    for flag in &page.flags {
        let mentioned: BTreeSet<String> = mentioned_flags(&flag.description).into_iter().collect();
        for name in &flag.names {
            let Some(stem) = name.strip_prefix("--") else { continue };
            let opposite =
                stem.strip_prefix("no-").map_or_else(|| format!("--no-{stem}"), |s| format!("--{s}"));
            if mentioned.contains(&opposite) && !page.index.flags.contains_key(&opposite) {
                found.push(Flag {
                    names: vec![opposite],
                    global: flag.global,
                    description: format!("Opposite of {name}"),
                    ..Flag::default()
                });
            }
        }
    }
    for flag in found {
        if let Some(name) = flag.names.first()
            && !page.index.flags.contains_key(name)
        {
            page.index.flags.insert(name.clone(), page.flags.len());
            page.flags.push(flag);
        }
    }
}

/// Adds a flag, or merges it if the page lists the same spelling again.
pub fn add_flag(mut flag: Flag, line: &Line, page: &mut Page) {
    // deno 1 lists both `-S, --allow-sys` and `-S, --deny-sys`. The first one
    // gets the letter.
    let is_long = |n: &String| n.starts_with("--");
    let another = twin_at(page, &flag).and_then(|at| page.flags.get(at)).is_some_and(|twin| {
        twin.names.iter().any(is_long) && !flag.names.iter().any(|n| is_long(n) && twin.has(n))
    });
    if another && flag.names.iter().any(is_long) {
        page.uncertain.push(doubt(line, Doubt::ConflictingFlag));
        flag.names.retain(|n| !page.index.flags.contains_key(n));
    }
    let Some(at) = twin_at(page, &flag) else {
        let at = page.flags.len();
        page.index.flags.extend(flag.names.iter().map(|n| (n.clone(), at)));
        page.flags.push(flag);
        return;
    };
    let Some(twin) = page.flags.get_mut(at) else { return };
    if twin.takes != flag.takes {
        page.uncertain.push(doubt(line, Doubt::ConflictingFlag));
        return;
    }
    merge_names(at, flag.names, page);
}

/// The position of the first listed flag that shares a spelling with `flag`.
fn twin_at(page: &Page, flag: &Flag) -> Option<usize> {
    flag.names.iter().filter_map(|n| page.index.flags.get(n)).min().copied()
}

fn twin<'a>(page: &'a mut Page, flag: &Flag) -> Option<&'a mut Flag> {
    let at = twin_at(page, flag)?;
    page.flags.get_mut(at)
}

fn merge_names(at: usize, names: Vec<String>, page: &mut Page) {
    let Some(flag) = page.flags.get_mut(at) else { return };
    for name in names {
        // The index also answers whether this flag has the name already.
        if *page.index.flags.entry(name.clone()).or_insert(at) == at && !flag.has(&name) {
            flag.names.push(name);
        }
    }
}

/// Reads a list of subcommands.
pub fn commands(body: &[Line], context: Context<'_>, page: &mut Page) {
    let mut listing = false;
    for row in rows::name_rows(body) {
        // npm lists bare names: `access, adduser, audit,`
        let names: Vec<&str> = row.spec.split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
        let bare_list = row.description.is_empty()
            && (listing || names.len() > 2 || row.spec.ends_with(','))
            && names.iter().all(|n| is_command_name(n));
        listing = bare_list;
        if bare_list {
            let more = row.more.iter().flat_map(|l| l.text.split(','));
            for name in names.into_iter().chain(more.map(str::trim)) {
                if is_command_name(name) {
                    add_command(name, Vec::new(), "", page);
                }
            }
            continue;
        }
        let Some((name, aliases)) = command_names(row.spec, context) else {
            // A lone sentence in a list is a comment, not a broken entry.
            if !row.description.is_empty() {
                page.uncertain.push(doubt(row.line, Doubt::UnreadableRow));
            }
            continue;
        };
        add_command(&name, aliases, &row.full_description(), page);
    }
}

fn add_command(name: &str, aliases: Vec<String>, summary: &str, page: &mut Page) {
    page.add_command(Subcommand {
        name: name.to_owned(),
        aliases,
        deprecated: describe::facts(summary).deprecated,
        summary: summary.to_owned(),
    });
}

/// Name and aliases from `build, b`, `build|b`, `build <TARGET>` or `tool build`.
fn command_names(spec: &str, context: Context<'_>) -> Option<(String, Vec<String>)> {
    let mut spec = spec.trim().trim_end_matches(':');
    if let Some(rest) = spec.strip_prefix(context.program).filter(|_| !context.program.is_empty())
        && let Some(rest) = rest.strip_prefix(' ')
    {
        spec = rest.trim_start();
        for name in context.path {
            spec = spec.strip_prefix(name.as_str()).map_or(spec, str::trim_start);
        }
    }
    let mut names: Vec<String> = Vec::new();
    for (at, word) in spec.split([' ', ',', '|']).filter(|w| !w.is_empty()).enumerate() {
        let word = word.trim_end_matches(['*', ':']);
        if word.starts_with(['<', '[', '-', '{', '(']) || word.contains("...") {
            break;
        }
        if !is_command_name(word) {
            return None;
        }
        let separated = spec.contains(',') || spec.contains('|');
        if at > 0 && !separated {
            // Two plain words: `help topic`, or prose with a wide gap.
            return None;
        }
        names.push(word.to_owned());
    }
    let mut names = names.into_iter();
    let name = names.next()?;
    Some((name, names.collect()))
}

/// Another spelling of a command: a name, or a short flag as in clap's `-S`.
pub fn is_alias(name: &str) -> bool {
    is_command_name(name.strip_prefix('-').unwrap_or(name))
}

/// Reads descriptions of positional arguments. The usage line decides which
/// arguments exist and in which order; a list alone is used as it stands.
pub fn arguments(body: &[Line], usage: &Usage, page: &mut Page) {
    let named: BTreeMap<String, &Arg> = usage.args.iter().map(|a| (a.name.to_ascii_lowercase(), a)).collect();
    for row in rows::name_rows(body) {
        let name = row.spec.trim_matches(['<', '>', '[', ']', '.', '{', '}', ' ']);
        let facts = describe::facts(&row.full_description());
        let known = named.get(&name.to_ascii_lowercase()).copied();
        if known.is_none() && (name.is_empty() || name.contains(char::is_whitespace)) {
            if !row.description.is_empty() {
                page.uncertain.push(doubt(row.line, Doubt::UnreadableRow));
            }
            continue;
        }
        let mut arg = known.cloned().unwrap_or_else(|| Arg {
            name: name.to_owned(),
            required: row.spec.starts_with('<') || facts.required,
            repeatable: row.spec.contains("..."),
            choices: spec::choices(row.spec),
        });
        if arg.choices.is_empty() {
            arg.choices = facts.choices;
        }
        page.args.push(arg);
    }
}

/// cobra: `  remove, rm, delete`; gh: `  gh pr rm`.
fn aliases(body: &[Line], context: Context<'_>, page: &mut Page) {
    let own = context.path.last().map(String::as_str);
    for line in body.iter().filter(|l| !l.is_blank()) {
        for name in line.text.split(',') {
            let name = name.split_whitespace().last().unwrap_or_default();
            if is_command_name(name) && Some(name) != own && !page.aliases.iter().any(|a| a == name) {
                page.aliases.push(name.to_owned());
            }
        }
    }
}

fn apply_usage(usage: Usage, page: &mut Page) {
    for name in &usage.required_flags {
        if let Some(flag) = page.flag_mut(name) {
            flag.required = true;
        }
    }
    let mut args = usage.args;
    let mut listed_args = BTreeMap::new();
    for arg in &page.args {
        listed_args.entry(arg.name.to_ascii_lowercase()).or_insert(arg);
    }
    for arg in &mut args {
        if let Some(listed) = listed_args.get(&arg.name.to_ascii_lowercase()) {
            arg.choices.clone_from(&listed.choices);
        }
    }
    if !args.is_empty() {
        page.args = args;
    }
    // `tool {init,run} ...`: the choices are the subcommands.
    if !page.subcommands.is_empty() {
        let commands = &page.index.commands;
        page.args.retain(|a| a.choices.is_empty() || !a.choices.iter().all(|c| commands.contains(c)));
        if usage.takes_command {
            page.args.retain(|a| !matches!(a.name.as_str(), "ARGS" | "args"));
        }
    }
}

/// Summary and version from the first text without a title.
fn preamble(sections: &[Section<'_>], context: Context<'_>, page: &mut Page) {
    let Some(first) = sections.iter().find(|s| s.title.is_empty()) else {
        return;
    };
    let mut lines = first.body.iter().filter(|l| !l.is_blank());
    let Some(line) = lines.next() else { return };
    let mut words = line.text.split_whitespace();
    let named = words.next().is_some_and(|w| program_matches(w, context.program));
    let stated = words.next().filter(|_| named).and_then(version);
    if let Some(version) = stated.or_else(|| banner(&line.text)) {
        page.version = Some(version);
        if let Some(next) = lines.next().filter(|l| !rows::starts_like_flag(&l.text)) {
            page.summary.clone_from(&next.text);
        }
    } else if !rows::starts_like_flag(&line.text) {
        page.summary.clone_from(&line.text);
    }
    page.deprecated = describe::facts(&page.summary).deprecated;
}

/// A first line that is only `name 1.2.3`. It counts even if the program file has
/// another name, as with a copy saved as `gizmo-old`.
fn banner(line: &str) -> Option<String> {
    let mut words = line.split_whitespace();
    let (name, number) = (words.next()?, words.next()?);
    // ripgrep: `ripgrep 14.1.1 (rev 4649aa9700)`
    let rest = words.collect::<Vec<_>>().join(" ");
    let noted = rest.starts_with('(') && rest.ends_with(')');
    let alone = (rest.is_empty() || noted) && is_command_name(name);
    let dotted = number.trim_start_matches('v').split('.').take(2);
    let numbers = dotted.filter(|p| p.starts_with(|c: char| c.is_ascii_digit())).count() == 2;
    version(number).filter(|_| alone && numbers)
}

/// `1.2.3` or `v1.2.3-rc1`, without the `v`.
fn version(word: &str) -> Option<String> {
    let word = word.trim_matches(['(', ')', ',', ':']);
    let word = word.strip_prefix('v').unwrap_or(word);
    let numeric = word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.');
    numeric.then(|| word.to_owned())
}

/// Prose that names a flag which no list contains is a hint that the page has
/// flags this parser did not see.
pub fn doubt_unlisted_flags(prose: &[&Line], context: Context<'_>, page: &mut Page) {
    let known: BTreeSet<&str> = page.flags.iter().flat_map(|f| f.names.iter().map(String::as_str)).collect();
    let mut doubted: BTreeSet<u32> = page.uncertain.iter().map(|u| u.line).collect();
    let mut found = Vec::new();
    // Shell examples call other programs with other flags.
    for line in prose.iter().filter(|l| !l.text.starts_with("$ ")) {
        let unlisted = mentioned_flags(&without_other_calls(&line.text, context.program))
            .into_iter()
            .any(|name| name != "--help" && !known.contains(name.as_str()));
        if unlisted && doubted.insert(line.number) {
            found.push(doubt(line, Doubt::UnlistedFlag));
        }
    }
    page.uncertain.extend(found);
}

/// Drops quoted command lines of other commands, as in `run 'git fetch --tags'`.
/// Their flags are not flags of this page.
fn without_other_calls(text: &str, program: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(['`', '\'']) {
        let (before, quoted) = rest.split_at_checked(open).unwrap_or((rest, ""));
        kept.push_str(before);
        let mut chars = quoted.chars();
        let quote = chars.next().unwrap_or('`');
        let inside = chars.as_str();
        // An apostrophe inside a word, as in `don't`, opens nothing.
        let opens = quote == '`' || !kept.ends_with(char::is_alphanumeric);
        let span = inside.split_once(quote).filter(|_| opens);
        match span {
            Some((call, after)) if is_other_call(call, program) => rest = after,
            _ => {
                kept.push(quote);
                rest = inside;
            }
        }
    }
    kept.push_str(rest);
    kept
}

/// Two words or more that start with the name of something else.
fn is_other_call(call: &str, program: &str) -> bool {
    let mut words = call.split_whitespace();
    let first = words.next().unwrap_or_default();
    let command = first.starts_with(|c: char| c.is_ascii_lowercase()) && is_command_name(first);
    command && !program_matches(first, program) && words.next().is_some()
}

/// Long flags in running text.
pub fn mentioned_flags(text: &str) -> Vec<String> {
    // A value shown for an environment variable is not a flag of the program.
    let text = match text.split_once("[env: ") {
        Some((before, env)) => {
            let after = env.split_once(']').map_or("", |(_, after)| after);
            format!("{before} {after}")
        }
        None => text.to_owned(),
    };
    let words = text.split(|c: char| c.is_whitespace() || "`'\"()[]{}<>,;=|/".contains(c));
    words
        .filter_map(|word| {
            let name = word.trim_end_matches(['.', ':', '!', '?', '*']);
            let stem = name.strip_prefix("--")?;
            let valid = stem.starts_with(|c: char| c.is_ascii_alphabetic())
                && stem.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
            valid.then(|| name.to_owned())
        })
        .collect()
}

pub fn doubt(line: &Line, reason: Doubt) -> Uncertain {
    Uncertain { line: line.number, text: line.text.clone(), reason }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Takes;

    fn page(raw: &str, program: &str, path: &[&str]) -> Page {
        let path: Vec<String> = path.iter().map(|p| (*p).to_owned()).collect();
        let context = Context { program, path: &path };
        super::super::parse(&HelpText::new(raw), context)
    }

    #[test]
    fn a_whole_page() {
        let page = page(
            "tool 1.2.0\nDoes things\n\nUsage: tool [OPTIONS] --id <ID> <FILE> [COMMAND]\n\n\
             Commands:\n  build, b  Build it\n  help      Print help\n\n\
             Arguments:\n  <FILE>  Input [possible values: a, b]\n\n\
             Options:\n  -i, --id <ID>  The id\n  -s, --size <N>  Size [default: 3]\n  -h, --help  Print help\n",
            "tool",
            &[],
        );
        assert_eq!(page.version.as_deref(), Some("1.2.0"));
        assert_eq!(page.summary, "Does things");
        let names: Vec<_> = page.subcommands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["build", "help"]);
        assert_eq!(page.subcommands[0].aliases, ["b"]);
        assert_eq!(page.args.len(), 1);
        assert!(page.args[0].required);
        assert_eq!(page.args[0].choices, ["a", "b"]);
        assert!(page.flags[0].required);
        assert_eq!(page.flags[1].default.as_deref(), Some("3"));
        assert!(page.uncertain.is_empty(), "{:?}", page.uncertain);
    }

    #[test]
    fn gnu_help_without_titles() {
        let page = page(
            "Usage: ls [OPTION]... [FILE]...\nList information.\n\n\
             Mandatory arguments to long options too.\n\
             \x20 -a, --all                  do not ignore entries\n\
             \x20     --block-size=SIZE      scale sizes\n\
             \x20                              by SIZE\n\
             \x20     --color[=WHEN]         colour\n",
            "ls",
            &[],
        );
        let labels: Vec<_> = page.flags.iter().map(Flag::label).collect();
        assert_eq!(labels, ["--all", "--block-size", "--color"]);
        assert_eq!(page.flags[1].takes, Takes::Value);
        assert_eq!(page.flags[1].description, "scale sizes by SIZE");
        assert_eq!(page.args[0].name, "FILE");
    }

    #[test]
    fn unreadable_text_is_reported() {
        let page = page(
            "Usage: t [options]\n\nOptions:\n  -<number>  Limit\n  --force remove it anyway\n  --ok  See --hidden\n                 and --secret\n",
            "t",
            &[],
        );
        let reasons: Vec<_> = page.uncertain.iter().map(|u| (u.line, u.reason)).collect();
        assert_eq!(
            reasons,
            [
                (4, Doubt::UnreadableFlag),
                (5, Doubt::UnreadableFlag),
                (6, Doubt::UnlistedFlag),
                (7, Doubt::UnlistedFlag)
            ]
        );
        assert_eq!(page.lines.uncertain, 4);
        assert!(page.flags.iter().any(|f| f.has("--force")));
    }

    #[test]
    fn a_version_line_under_another_file_name() {
        let raw = "gizmo 1.9.0\nManage gizmos\n\nUsage: gizmo [-f]\n\n  -f  Force\n";
        let read = page(raw, "gizmo-old", &[]);
        assert_eq!(read.version.as_deref(), Some("1.9.0"));
        assert_eq!(read.summary, "Manage gizmos");
        let raw = "Python 3\nUsage: t [-f]\n\n  -f  Force\n";
        assert_eq!(page(raw, "t", &[]).version, None);
    }

    #[test]
    fn an_opposite_named_in_the_text_is_a_flag_of_its_own() {
        let raw = "Usage: t\n\nOptions:\n\
                   \x20 --fast       Go (use --no-fast to stop), see --slow\n\
                   \x20 --heading    Can be disabled with --no-heading.\n\
                   \x20 --fix        Use `--no-fix` to disable\n\
                   \x20 --no-unicode  Can be disabled with --unicode.\n\
                   \x20 --a          Also see --no-b\n\
                   \x20 --color      Use --no-color\n\
                   \x20 --no-color   Off\n";
        let page = page(raw, "t", &[]);
        let names: Vec<_> = page.flags.iter().map(|f| f.names.join(" ")).collect();
        let listed = ["--fast", "--heading", "--fix", "--no-unicode", "--a", "--color", "--no-color"];
        assert_eq!(names[..7], listed);
        assert_eq!(names[7..], ["--no-fast", "--no-heading", "--no-fix", "--unicode"]);
        assert_eq!(page.flags[8].description, "Opposite of --heading");
        assert_eq!(page.flags[8].takes, Takes::Nothing);
        let lines: Vec<_> = page.uncertain.iter().map(|u| u.line).collect();
        assert_eq!(lines, [4, 8], "--slow and --no-b are still in doubt");
    }

    #[test]
    fn usage_forms_that_start_with_a_path_stay_apart() {
        let python = r"C:\v\Scripts\python.exe -m pip cache";
        let raw = format!(
            "Usage:   \n  {python} dir\n  {python} info\n  {python} list [<pattern>]\n\n\
                           Options:\n  -h, --help  Help\n  --no-input  No input\n"
        );
        let read = page(&raw, "pip", &["cache"]);
        assert!(read.args.is_empty(), "{:?}", read.args);
    }

    #[test]
    fn a_version_line_with_a_build_note() {
        let raw = "ripgrep 14.1.1 (rev 4649aa9700)\n\nUSAGE:\n  rg [OPTIONS]\n\nOPTIONS:\n  -a  All\n";
        assert_eq!(page(raw, "rg", &[]).version.as_deref(), Some("14.1.1"));
    }

    #[test]
    fn flags_of_other_commands_in_quotes() {
        let raw = "Usage: t\n\nOptions:\n\
                   \x20 --a  run 'maintenance --auto' after it\n\
                   \x20 --b  then `git fetch --tags origin`\n\
                   \x20 --c  or `t run --missing`, don't use `--gone x`\n";
        let page = page(raw, "t", &[]);
        let lines: Vec<_> = page.uncertain.iter().map(|u| u.line).collect();
        assert_eq!(lines, [6]);
    }

    #[test]
    fn npm_lists_flags_in_brackets() {
        let raw = "Usage:\nnpm install\n\nOptions:\n\
                   [-S|--save|--no-save|--save-dev] [-g|--global]\n\
                   [--omit <dev|peer> [--omit <dev|peer> ...]] [--color|--color always]\n\n\
                   \x20 -S|--save\n    Save it.\n\n  --omit\n    Leave out.\n";
        let page = page(raw, "npm", &["install"]);
        let names: Vec<_> = page.flags.iter().map(|f| f.names.join(" ")).collect();
        assert_eq!(names, ["-S --save", "--no-save", "--save-dev", "-g --global", "--omit", "--color"]);
        let omit = &page.flags[4];
        assert_eq!((omit.takes, omit.repeatable), (Takes::Value, true));
        assert_eq!(omit.choices, ["dev", "peer"]);
        assert_eq!(omit.description, "Leave out.");
        assert_eq!(page.flags[0].description, "Save it.");
        assert_eq!(page.flags[5].takes, Takes::OptionalValue);
        assert!(page.uncertain.is_empty(), "{:?}", page.uncertain);
    }

    #[test]
    fn broken_brackets_are_reported() {
        let page = page("Usage: t\n\nOptions:\n[--a] [--b\n[--c|d] loose\n", "t", &[]);
        let lines: Vec<_> = page.uncertain.iter().map(|u| u.line).collect();
        assert_eq!(lines, [4, 5]);
        assert!(page.flags.iter().any(|f| f.has("--a")));
    }

    #[test]
    fn bare_name_lists() {
        let page = page(
            "Usage: npm <command>\n\nAll commands:\n\n    access, audit,\n    bugs, cache\n",
            "npm",
            &[],
        );
        let names: Vec<_> = page.subcommands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["access", "audit", "bugs", "cache"]);
    }

    #[test]
    fn cobra_aliases_exclude_the_command_itself() {
        let page =
            page("Remove\n\nUsage:\n  t remove [flags]\n\nAliases:\n  remove, rm, del\n", "t", &["remove"]);
        assert_eq!(page.aliases, ["rm", "del"]);
    }
}
