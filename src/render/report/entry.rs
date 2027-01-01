//! Rebuilds a help entry from the model, for the old and the new side of a
//! finding. The original text is not kept, so this is what argbreak read.

use super::{Input, Places, TEXT, cap};
use crate::model::{Arg, Command, Flag, Interface, Status, Takes};
use crate::report::{Finding, Kind, Report};

/// Most flags named in the entry of a command.
const FLAGS: usize = 40;

pub(super) enum Entry {
    /// A heading such as `-f, --force <WHEN>` and what is said about it.
    Shown {
        head: String,
        facts: Vec<(&'static str, String)>,
    },
    Absent(String),
}

fn absent() -> Entry {
    Entry::Absent("not listed".to_owned())
}

/// Where the command `path` of the old version is in the new one. Findings keep
/// the old path, and a renamed parent moves everything below it.
pub(super) fn new_path(report: &Report, new: &Interface, path: &str) -> String {
    let mut old = String::new();
    let mut now = String::new();
    for name in path.split(' ').filter(|n| !n.is_empty()) {
        if !old.is_empty() {
            old.push(' ');
        }
        old.push_str(name);
        let renamed = report
            .findings
            .iter()
            .filter(|f| f.kind == Kind::CommandRenamed && f.command == old)
            .find_map(|f| f.replacement.clone());
        now = renamed
            .or_else(|| new.child(&now, name).map(|(key, _)| key.to_owned()))
            .unwrap_or_else(|| if now.is_empty() { name.to_owned() } else { format!("{now} {name}") });
    }
    now
}

pub(super) fn entries(input: Input<'_>, finding: &Finding, path: &str) -> (Entry, Entry) {
    let Input { report, old, new, places, .. } = input;
    let old_path = finding.command.as_str();
    let subject = finding.subject.as_str();
    let (before, after) = (old.commands.get(old_path), new.commands.get(path));
    match finding.kind {
        Kind::CommandRemoved
        | Kind::CommandRenamed
        | Kind::CommandAliasRemoved
        | Kind::CommandAliasAdded
        | Kind::CommandAdded
        | Kind::CommandDeprecated
        | Kind::CommandUnread => {
            let gone = finding.kind == Kind::CommandRemoved;
            let shown = |name: &str, command: Option<&Command>| {
                command.map_or_else(absent, |c| self::command(places, report, name, c))
            };
            (shown(old_path, before), shown(path, after.filter(|_| !gone)))
        }
        _ if subject.starts_with('-') || old.flag(old_path, subject).is_some() => {
            // A renamed flag that changed in other ways is named by its new
            // spelling in those findings, and the other way round.
            let renamed = |name: &str| {
                report
                    .findings
                    .iter()
                    .filter(|f| f.kind == Kind::FlagRenamed && f.command == old_path)
                    .find_map(|f| {
                        let to = f.replacement.as_deref()?;
                        if f.subject == name {
                            Some(to.to_owned())
                        } else {
                            (to == name).then(|| f.subject.clone())
                        }
                    })
            };
            let find = |tool: &Interface, at: &str, name: &str| {
                tool.flag(at, name)
                    .map(|(_, f)| f.clone())
                    .or_else(|| renamed(name).and_then(|other| tool.flag(at, &other).map(|(_, f)| f.clone())))
            };
            let was = find(old, old_path, subject).map_or_else(absent, |f| flag(places, &f));
            let now = match after.map(|c| &c.status) {
                Some(Status::Unread(reason)) => unread(places, reason),
                _ => find(new, path, subject)
                    .or_else(|| {
                        let other = finding.replacement.as_deref()?;
                        new.flag(path, other).map(|(_, f)| f.clone())
                    })
                    .map_or_else(absent, |f| flag(places, &f)),
            };
            (was, now)
        }
        Kind::ArgMoved => {
            let usage = |command: Option<&Command>| {
                command.map_or_else(absent, |c| Entry::Shown {
                    head: "arguments".to_owned(),
                    facts: vec![("order", cap(&places.scrub(&arguments(&c.args)), TEXT))],
                })
            };
            (usage(before), usage(after))
        }
        _ => {
            let named = |a: &&Arg| a.name.eq_ignore_ascii_case(subject);
            let old = before.map_or(&[] as &[Arg], |c| &c.args);
            let new = after.map_or(&[] as &[Arg], |c| &c.args);
            let at = old.iter().position(|a| named(&a));
            let was = at.and_then(|at| old.get(at));
            // As the comparison does: the same name, else the same place.
            let now = new.iter().find(named).or_else(|| {
                (finding.kind != Kind::ArgRemoved).then(|| at.and_then(|at| new.get(at))).flatten()
            });
            let shown = |arg: Option<&Arg>| arg.map_or_else(absent, |a| argument(places, a));
            (shown(was), shown(now))
        }
    }
}

fn unread(places: &Places, reason: &str) -> Entry {
    Entry::Absent(format!("help page not read: {}", cap(&places.scrub(reason), TEXT)))
}

fn command(places: &Places, report: &Report, path: &str, command: &Command) -> Entry {
    let text = |t: &str| cap(&places.scrub(t), TEXT);
    let head = text(&super::phrase::command(report, path));
    if let Status::Unread(reason) = &command.status {
        return unread(places, reason);
    }
    let mut facts = Vec::new();
    if !command.summary.is_empty() {
        facts.push(("description", text(&command.summary)));
    }
    if !command.aliases.is_empty() {
        facts.push(("aliases", text(&command.aliases.join(", "))));
    }
    if command.deprecated {
        facts.push(("status", "deprecated".to_owned()));
    }
    if command.status == Status::Skipped {
        facts.push(("status", "help page skipped".to_owned()));
    }
    if !command.args.is_empty() {
        facts.push(("arguments", text(&arguments(&command.args))));
    }
    if !command.flags.is_empty() {
        let mut names: Vec<&str> = command.flags.iter().take(FLAGS).map(Flag::label).collect();
        let more = command.flags.len().saturating_sub(FLAGS);
        let rest = format!("and {more} more");
        if more > 0 {
            names.push(&rest);
        }
        facts.push(("flags", cap(&places.scrub(&names.join(" ")), TEXT * 2)));
    }
    Entry::Shown { head, facts }
}

fn flag(places: &Places, flag: &Flag) -> Entry {
    let text = |t: &str| cap(&places.scrub(t), TEXT);
    let name = flag.value_name.as_deref().unwrap_or("VALUE");
    let value = match flag.takes {
        Takes::Nothing => String::new(),
        Takes::Value => format!(" <{name}>"),
        Takes::OptionalValue => format!(" [<{name}>]"),
    };
    let head = text(&format!("{}{value}", flag.names.join(", ")));
    let mut facts = Vec::new();
    if !flag.description.is_empty() {
        facts.push(("description", text(&flag.description)));
    }
    if let Some(default) = &flag.default {
        facts.push(("default", text(default)));
    }
    if !flag.choices.is_empty() {
        facts.push(("allowed values", text(&flag.choices.join(", "))));
    }
    let traits = [
        (flag.required, "required"),
        (flag.repeatable, "can be repeated"),
        (flag.deprecated, "deprecated"),
        (flag.global, "also on subcommands"),
    ];
    let traits: Vec<&str> = traits.iter().filter(|t| t.0).map(|t| t.1).collect();
    if !traits.is_empty() {
        facts.push(("marked", traits.join(", ")));
    }
    Entry::Shown { head, facts }
}

fn argument(places: &Places, arg: &Arg) -> Entry {
    let text = |t: &str| cap(&places.scrub(t), TEXT);
    let head = text(&arguments(std::slice::from_ref(arg)));
    let mut facts = vec![("marked", if arg.required { "required" } else { "optional" }.to_owned())];
    if arg.repeatable {
        facts.push(("count", "can be given more than once".to_owned()));
    }
    if !arg.choices.is_empty() {
        facts.push(("allowed values", text(&arg.choices.join(", "))));
    }
    Entry::Shown { head, facts }
}

/// `<NAME> [FILE]...`
fn arguments(args: &[Arg]) -> String {
    let one = |a: &Arg| {
        let more = if a.repeatable { "..." } else { "" };
        if a.required { format!("<{}>{more}", a.name) } else { format!("[{}]{more}", a.name) }
    };
    args.iter().map(one).collect::<Vec<_>>().join(" ")
}
