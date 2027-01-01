//! Matches the commands of two versions, including renamed and moved ones.

use std::collections::{BTreeMap, BTreeSet};

use super::{Pair, finding, may_contain, similar};
use crate::model::{Command, Dialect, Interface, Status};
use crate::report::{Finding, Kind, Severity};

/// Paths above `path`, nearest first, ending with the program itself.
pub fn above(path: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut at = path;
    while !at.is_empty() {
        at = parent(at);
        found.push(at);
    }
    found
}

pub fn is_below(path: &str, above: &str) -> bool {
    path != above && (above.is_empty() || path.strip_prefix(above).is_some_and(|rest| rest.starts_with(' ')))
}

fn parent(path: &str) -> &str {
    path.rsplit_once(' ').map_or("", |(parent, _)| parent)
}

fn leaf(path: &str) -> &str {
    path.rsplit_once(' ').map_or(path, |(_, leaf)| leaf)
}

/// Pairs up commands and reports those that are gone, renamed or new.
pub fn compare<'a>(old: &'a Interface, new: &'a Interface, found: &mut Vec<Finding>) -> Vec<Pair<'a>> {
    let mut matched: BTreeMap<&str, &str> = BTreeMap::new();
    let mut gone: Vec<&str> = Vec::new();
    // Parents sort before their children, so a parent's fate is always known.
    for path in old.commands.keys() {
        if path.is_empty() {
            if new.commands.contains_key("") {
                matched.insert("", "");
            }
            continue;
        }
        let Some(above) = matched.get(parent(path)) else { continue };
        match new.child(above, leaf(path)) {
            Some((to, _)) => {
                matched.insert(path, to);
            }
            None => {
                let renamed = replacement(old, new, path, above, &matched);
                match renamed {
                    Some(to) => {
                        matched.insert(path, to);
                    }
                    None => gone.push(path),
                }
            }
        }
    }
    for path in &gone {
        removed(old, new, path, matched.get(parent(path)).copied(), found);
    }
    for (path, to) in &matched {
        if let (Some(before), Some(after)) = (old.commands.get(*path), new.commands.get(*to)) {
            changed(new, path, to, before, after, matched.get(parent(path)).copied(), found);
        }
    }
    added(new, &matched, found);
    matched.into_iter().map(|(old, new)| Pair { old, new }).collect()
}

/// The best new command that could be the renamed or moved `path`.
fn replacement<'a>(
    old: &Interface,
    new: &'a Interface,
    path: &str,
    above: &str,
    matched: &BTreeMap<&str, &'a str>,
) -> Option<&'a str> {
    let before = old.commands.get(path)?;
    // Without the page that lists it, nothing says that it is gone.
    if !new.commands.get(above)?.is_read() {
        return None;
    }
    let taken: BTreeSet<&str> = matched.values().copied().collect();
    let mut best: Option<(f64, &str)> = None;
    for (to, after) in &new.commands {
        // A command that also existed before is no replacement.
        let existed = to.is_empty() || taken.contains(to.as_str()) || old.commands.contains_key(to);
        if existed {
            continue;
        }
        let siblings = parent(to) == above;
        let score = likeness(path, before, to, after, siblings);
        let needed = if siblings { 0.55 } else { 0.7 };
        if score >= needed && best.is_none_or(|(most, _)| score > most) {
            best = Some((score, to));
        }
    }
    best.map(|(_, to)| to)
}

fn likeness(path: &str, before: &Command, to: &str, after: &Command, siblings: bool) -> f64 {
    let name = similar::names(leaf(path), leaf(to));
    if !siblings && name < 1.0 {
        // A moved command keeps its name. Anything else is a guess.
        return 0.0;
    }
    if before.aliases.iter().any(|a| after.aliases.contains(a)) {
        return 0.95;
    }
    let summary = similar::descriptions(&before.summary, &after.summary);
    let names = |c: &Command| c.flags.iter().flat_map(|f| f.names.clone()).collect::<BTreeSet<_>>();
    let (a, b) = (names(before), names(after));
    let shared = f64::from(u32::try_from(a.intersection(&b).count()).unwrap_or(0));
    let all = f64::from(u32::try_from(a.union(&b).count()).unwrap_or(u32::MAX)).max(1.0);
    // Pages with only --help agree on that and prove nothing.
    let flags = if a.len().min(b.len()) > 3 { shared / all } else { 0.0 };
    let evidence = 0.4 * name + 0.35 * summary + 0.25 * flags;
    evidence.max(if name >= 0.8 { name * 0.7 } else { 0.0 }).max(if summary >= 0.8 {
        summary * 0.6 + 0.1 * flags
    } else {
        0.0
    })
}

fn removed(old: &Interface, new: &Interface, path: &str, above: Option<&str>, found: &mut Vec<Finding>) {
    let page = above.and_then(|a| new.commands.get(a));
    // The page that would list it was not read, which is reported on its own.
    if page.is_none_or(|p| !p.is_read()) {
        return;
    }
    let children = old.commands.keys().filter(|k| is_below(k, path)).count();
    let message = match children {
        0 if leaf(path) == "help" => format!("command {path} is no longer listed"),
        0 => format!("command {path} was removed"),
        1 => format!("command {path} was removed together with its subcommand"),
        n => format!("command {path} was removed together with its {n} subcommands"),
    };
    // Frameworks add `help` by themselves and often stop listing it.
    let doubt = leaf(path) == "help" || page.is_some_and(|p| may_contain(p, leaf(path)));
    found.push(finding(Severity::Breaking, Kind::CommandRemoved, path, leaf(path), message).doubt_if(doubt));
}

fn changed(
    new: &Interface,
    path: &str,
    to: &str,
    before: &Command,
    after: &Command,
    above: Option<&str>,
    found: &mut Vec<Finding>,
) {
    let above = above.unwrap_or_default();
    let name = leaf(path);
    // A renamed parent is one change; its children only moved along.
    let moved = !path.is_empty() && (leaf(to) != name || parent(to) != above);
    if moved {
        let still_works = new.child(above, name).is_some_and(|(k, _)| k == to);
        let (severity, message) = if still_works {
            (
                Severity::Compatible,
                format!("command {path} is now called {to} and keeps its old name as an alias"),
            )
        } else if leaf(to) == name {
            (Severity::Breaking, format!("command {path} moved to {to}"))
        } else {
            (Severity::Breaking, format!("command {path} was renamed to {to}"))
        };
        let mut renamed = finding(severity, Kind::CommandRenamed, path, name, message).change(path, to);
        renamed.replacement = Some(to.to_owned());
        found.push(renamed);
    }
    for alias in &before.aliases {
        let now = new.child(parent(to), alias).map(|(k, _)| k);
        if now == Some(to) {
            continue;
        }
        let message = match now {
            Some(other) => format!("alias {alias} of command {path} now calls {other}"),
            None => format!("alias {alias} of command {path} was removed"),
        };
        let mut gone = finding(Severity::Breaking, Kind::CommandAliasRemoved, path, alias, message);
        gone.replacement = Some(to.to_owned());
        // fang lists no aliases.
        found.push(gone.doubt_if(!after.is_read() || after.dialect == Dialect::Fang));
    }
    for alias in after.aliases.iter().filter(|a| !before.aliases.contains(a) && *a != name) {
        let message = format!("command {path} has the new alias {alias}");
        found.push(finding(Severity::Compatible, Kind::CommandAliasAdded, path, alias, message));
    }
    let shown = if path.is_empty() { "the program" } else { path };
    if after.deprecated && !before.deprecated {
        let message = format!("command {shown} is now deprecated");
        found.push(finding(Severity::Risky, Kind::CommandDeprecated, path, name, message));
    }
    if before.is_read()
        && let Status::Unread(reason) = &after.status
    {
        let message = format!("the help of command {shown} can no longer be read: {reason}");
        found.push(finding(Severity::Risky, Kind::CommandUnread, path, name, message).doubt_if(true));
    }
}

fn added(new: &Interface, matched: &BTreeMap<&str, &str>, found: &mut Vec<Finding>) {
    let known: BTreeSet<&str> = matched.values().copied().collect();
    for path in new.commands.keys() {
        // Only the top of a new branch counts.
        if known.contains(path.as_str()) || !known.contains(parent(path)) {
            continue;
        }
        let children = new.commands.keys().filter(|k| is_below(k, path)).count();
        let message = match children {
            0 => format!("command {path} is new"),
            n => format!("command {path} is new, with {n} subcommand{}", if n == 1 { "" } else { "s" }),
        };
        found.push(finding(Severity::Compatible, Kind::CommandAdded, path, leaf(path), message));
    }
}
