//! Matches the flags of one command and compares what they accept.

use super::commands::above;
use super::{Pair, finding, may_contain, similar};
use crate::model::{Command, Dialect, Flag, Interface, Takes};
use crate::report::{Finding, Kind, Severity};
use Severity::{Breaking, Compatible, Risky};

pub fn compare(
    old: &Interface,
    new: &Interface,
    pair: &Pair<'_>,
    before: &Command,
    after: &Command,
    found: &mut Vec<Finding>,
) {
    let mut matched: Vec<Option<&Flag>> =
        before.flags.iter().map(|f| same(f, new, pair.new, after)).collect();
    let is_taken =
        |flag: &Flag, matched: &[Option<&Flag>]| matched.iter().flatten().any(|m| std::ptr::eq(*m, flag));

    // Renames: the best pair first, each flag used once.
    let mut guesses: Vec<(f64, usize, usize)> = Vec::new();
    for (i, flag) in
        before.flags.iter().enumerate().filter(|(i, _)| matched.get(*i).is_some_and(|m| m.is_none()))
    {
        for (j, other) in after.flags.iter().enumerate() {
            let existed = other
                .names
                .iter()
                .any(|n| old.flag(pair.old, n).is_some_and(|(_, f)| is_long(n) && f.has(n)));
            if existed || is_taken(other, &matched) {
                continue;
            }
            let score = likeness(flag, other);
            // Another old flag that fits as well shows that the new one only
            // belongs to the same family.
            let family = || {
                let others = before.flags.iter().filter(|f| !std::ptr::eq(*f, flag));
                others.map(|f| likeness(flag, f)).fold(0.0, f64::max)
            };
            if score >= 0.6 && score > family() {
                guesses.push((score, i, j));
            }
        }
    }
    guesses.sort_by(|a, b| {
        let label = |g: &(f64, usize, usize)| {
            let name = |flags: &[Flag], at: usize| flags.get(at).map(|f| f.label().to_owned());
            (name(&before.flags, g.1), name(&after.flags, g.2))
        };
        b.0.total_cmp(&a.0).then_with(|| label(a).cmp(&label(b)))
    });
    for (_, i, j) in guesses {
        let Some(other) = after.flags.get(j) else { continue };
        if !is_taken(other, &matched)
            && let Some(slot @ None) = matched.get_mut(i)
        {
            *slot = Some(other);
        }
    }

    for (flag, now) in before.flags.iter().zip(&matched) {
        match now {
            Some(now) if hides_values(before, after) => {
                let now = Flag { takes: flag.takes, attached: flag.attached, ..(*now).clone() };
                changed(new, pair, flag, &now, before, after, found);
            }
            Some(now) => changed(new, pair, flag, now, before, after, found),
            None => removed(new, pair, flag, after, found),
        }
    }
    for flag in &after.flags {
        // A flag that a command above already offered is not new here.
        let known = flag.names.iter().any(|n| is_long(n) && old.flag(pair.old, n).is_some());
        if !known && !is_taken(flag, &matched) {
            found.push(added(pair.old, flag));
        }
    }
}

/// Whether the help of one version does not say which flags take a value.
fn hides_values(before: &Command, after: &Command) -> bool {
    [before, after].iter().any(|c| c.dialect == Dialect::Fang)
}

/// `--long` and Go's `-long`, but not `-x`.
fn is_long(name: &str) -> bool {
    name.trim_start_matches('-').chars().count() > 1
}

/// The same option in the new version, going by its spellings.
fn same<'a>(flag: &Flag, new: &'a Interface, path: &str, page: &'a Command) -> Option<&'a Flag> {
    let lookup = |name: &String| {
        page.flag(name).or_else(|| new.flag(path, name).map(|f| f.1)).or_else(|| {
            // A page may stop repeating what a command above still offers.
            let mut pages = above(path).into_iter().filter_map(|p| new.commands.get(p));
            let alike = |f: &&Flag| f.names == flag.names && f.takes == flag.takes;
            flag.global.then(|| pages.find_map(|p| p.flag(name).filter(alike))).flatten()
        })
    };
    if let Some(now) = flag.names.iter().filter(|n| is_long(n)).find_map(lookup) {
        return Some(now);
    }
    // Only a short name is left. It may have been given to something else.
    let now = flag.names.iter().filter(|n| !is_long(n)).find_map(lookup)?;
    let has_long = |f: &Flag| f.names.iter().any(|n| is_long(n));
    let names = best_name(flag, now);
    let words = similar::descriptions(&flag.description, &now.description);
    let alike = if has_long(flag) && has_long(now) {
        names >= 0.7 || words >= 0.5 || (names >= 0.5 && words >= 0.25)
    } else {
        // Without a second name only the wording and the value are left as
        // evidence, and wording alone proves nothing.
        words >= 0.2 || flag.takes == now.takes
    };
    alike.then_some(now)
}

fn best_name(a: &Flag, b: &Flag) -> f64 {
    let long = |f: &Flag| f.names.iter().filter(|n| is_long(n)).cloned().collect::<Vec<_>>();
    let (a, b) = (long(a), long(b));
    a.iter().flat_map(|x| b.iter().map(|y| similar::names(x, y))).fold(0.0, f64::max)
}

fn likeness(a: &Flag, b: &Flag) -> f64 {
    let name = best_name(a, b);
    let words = similar::descriptions(&a.description, &b.description);
    // `--no-x` for `--x` has no name in common, and must not be suggested
    // because of its description either.
    let opposite = name <= f64::EPSILON && a.names.iter().any(|x| b.names.iter().any(|y| negates(x, y)));
    if opposite || a.takes.is_nothing() != b.takes.is_nothing() {
        return 0.0;
    }
    let mut score = 0.5 * name + 0.4 * words;
    if a.takes == b.takes && !a.takes.is_nothing() {
        score += 0.05;
    }
    if !a.choices.is_empty() && a.choices == b.choices {
        score += 0.15;
    }
    if a.default.is_some() && a.default == b.default {
        score += 0.05;
    }
    if name >= 0.85 {
        score.max(name * 0.8)
    } else if words >= 0.8 && a.description.split_whitespace().count() > 2 {
        score.max(words * 0.75)
    } else {
        score
    }
}

fn negates(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_start_matches('-'), b.trim_start_matches('-'));
    a.strip_prefix("no-") == Some(b) || b.strip_prefix("no-") == Some(a)
}

fn all_names(flag: &Flag) -> String {
    flag.names.join(", ")
}

fn removed(new: &Interface, pair: &Pair<'_>, flag: &Flag, page: &Command, found: &mut Vec<Finding>) {
    let (rebound, gone): (Vec<&String>, Vec<&String>) =
        flag.names.iter().partition(|n| new.flag(pair.new, n).is_some());
    for name in rebound {
        found.extend(rebind(new, pair, flag, name));
    }
    let label = gone.iter().find(|n| is_long(n)).or(gone.first());
    if let Some(label) = label {
        let doubt = gone.iter().any(|n| may_contain(page, n));
        let message = if doubt {
            format!("{label} is no longer listed, but an unread line may mention it")
        } else {
            format!("{label} was removed")
        };
        let gone = finding(Breaking, Kind::FlagRemoved, pair.old, label.as_str(), message);
        found.push(gone.change(all_names(flag), "").doubt_if(doubt));
    }
}

/// `name` was one option and is now another.
fn rebind(new: &Interface, pair: &Pair<'_>, before: &Flag, name: &str) -> Option<Finding> {
    let now = new.flag(pair.new, name)?.1;
    let meaning = |flag: &Flag| {
        let long = flag.names.iter().find(|n| is_long(n) && *n != name).cloned();
        let words = || Some(flag.description.clone()).filter(|d| !d.is_empty() && d.chars().count() <= 60);
        long.or_else(words).unwrap_or_else(|| "another option".into())
    };
    let (was, is) = (meaning(before), meaning(now));
    let message = format!("{name} meant {was} and now means {is}");
    let mut rebound = finding(Breaking, Kind::FlagRebound, pair.old, name, message).change(was, is);
    let other = before.names.iter().filter(|n| *n != name);
    rebound.replacement =
        other.into_iter().find(|n| new.flag(pair.new, n).is_some_and(|(_, f)| !f.has(name))).cloned();
    Some(rebound)
}

fn added(path: &str, flag: &Flag) -> Finding {
    let label = flag.label();
    if flag.required {
        finding(Breaking, Kind::FlagAdded, path, label, format!("{label} is new and required"))
    } else {
        finding(Compatible, Kind::FlagAdded, path, label, format!("{label} is new"))
    }
    .change("", all_names(flag))
}

fn changed(
    new: &Interface,
    pair: &Pair<'_>,
    before: &Flag,
    now: &Flag,
    old_page: &Command,
    page: &Command,
    found: &mut Vec<Finding>,
) {
    let path = pair.old;
    spellings(new, pair, before, now, page, found);
    let label = before.names.iter().find(|n| is_long(n) && now.has(n)).map_or(now.label(), String::as_str);
    values(path, label, before, now, old_page.dialect, found);
    if now.required && !before.required {
        found.push(finding(Breaking, Kind::FlagRequired, path, label, format!("{label} is now required")));
    } else if before.required && !now.required {
        found.push(finding(
            Compatible,
            Kind::FlagOptional,
            path,
            label,
            format!("{label} is no longer required"),
        ));
    }
    if now.deprecated && !before.deprecated {
        found.push(finding(Risky, Kind::FlagDeprecated, path, label, format!("{label} is now deprecated")));
    }
}

fn spellings(
    new: &Interface,
    pair: &Pair<'_>,
    before: &Flag,
    now: &Flag,
    page: &Command,
    found: &mut Vec<Finding>,
) {
    let path = pair.old;
    let fresh = now.names.iter().find(|n| is_long(n) && !before.has(n));
    let kept_long = before.names.iter().any(|n| is_long(n) && now.has(n));
    let mut renamed = false;
    for name in before.names.iter().filter(|n| !now.has(n)) {
        if new.flag(pair.new, name).is_some() {
            found.extend(rebind(new, pair, before, name));
            continue;
        }
        let doubt = may_contain(page, name);
        let by_kind = is_long(name) || !before.names.iter().any(|n| is_long(n));
        let lost = match fresh {
            Some(to) if by_kind && !kept_long && !renamed => {
                renamed = true;
                let message = format!("{name} was renamed to {to}");
                let mut lost =
                    finding(Breaking, Kind::FlagRenamed, path, name.as_str(), message).change(name, to);
                lost.replacement = Some(to.clone());
                lost
            }
            _ => {
                let to = now.label();
                let message = format!("{name} was removed, {to} does the same");
                let mut lost = finding(Breaking, Kind::FlagAliasRemoved, path, name.as_str(), message);
                lost.replacement = Some(to.to_owned());
                lost
            }
        };
        found.push(lost.doubt_if(doubt));
    }
    // A new name that replaced an old one was reported above.
    for name in now.names.iter().filter(|n| !before.has(n) && !(renamed && Some(*n) == fresh)) {
        let label = before.names.iter().find(|n| now.has(n)).map_or(before.label(), String::as_str);
        let message = format!("{name} is a new spelling of {label}");
        found.push(finding(Compatible, Kind::FlagAliasAdded, path, name.as_str(), message));
    }
}

fn values(path: &str, label: &str, before: &Flag, now: &Flag, layout: Dialect, found: &mut Vec<Finding>) {
    use Takes::{Nothing, OptionalValue, Value};
    let placeholder = |f: &Flag| f.value_name.clone().unwrap_or_default();
    let change = match (before.takes, now.takes) {
        (Nothing, Value) => Some((
            Breaking,
            Kind::FlagNeedsValue,
            format!("{label} now needs a value and takes the next word as such"),
        )),
        (OptionalValue, Value) => {
            Some((Breaking, Kind::FlagNeedsValue, format!("{label} no longer works without a value")))
        }
        (Value | OptionalValue, Nothing) => {
            Some((Breaking, Kind::FlagTakesNoValue, format!("{label} no longer takes a value")))
        }
        (Nothing, OptionalValue) if now.attached => {
            Some((Compatible, Kind::FlagValueOptional, format!("{label} now also accepts a value after =")))
        }
        (Value, OptionalValue) if now.attached && !(before.attached && layout == Dialect::Clap) => Some((
            Breaking,
            Kind::FlagValueOptional,
            format!("{label} no longer takes the next word as its value, only after ="),
        )),
        (Value, OptionalValue) if now.attached => {
            Some((Compatible, Kind::FlagValueOptional, format!("the value of {label} is now optional")))
        }
        (Nothing, OptionalValue) => Some((
            Risky,
            Kind::FlagValueOptional,
            format!("{label} now accepts a value and may take the next word as such"),
        )),
        (Value, OptionalValue) => Some((
            Risky,
            Kind::FlagValueOptional,
            format!("the value of {label} is now optional and may have to be attached with ="),
        )),
        _ => None,
    };
    if let Some((severity, kind, message)) = change {
        found.push(
            finding(severity, kind, path, label, message)
                .change(placeholder(before), placeholder(now))
                // `--x=<V>` may have been the only way before as well.
                .doubt_if(before.attached && severity == Breaking && now.takes == OptionalValue),
        );
        if before.takes == Nothing || now.takes == Nothing {
            return;
        }
    }
    choices(path, label, &before.choices, &now.choices, found);
    let clean = |d: &Option<String>| d.as_deref().map(normal).filter(|d| !matches!(d.as_str(), "none" | ""));
    let (was, is) = (clean(&before.default), clean(&now.default));
    if was != is {
        let shown = |d: &Option<String>| d.clone().unwrap_or_default();
        let message = match (&before.default, &now.default) {
            (Some(was), Some(is)) => format!("the default of {label} changed from {was} to {is}"),
            (_, Some(is)) => format!("{label} now states the default {is}"),
            (Some(was), None) => format!("{label} no longer states its default {was}"),
            (None, None) => return,
        };
        let changed = finding(Risky, Kind::DefaultChanged, path, label, message);
        // A default that appears or vanishes may only be a change to the text.
        found.push(
            changed
                .change(shown(&before.default), shown(&now.default))
                .doubt_if(was.is_none() || is.is_none()),
        );
    }
}

/// `"5 times"` and `5` are the same default, and so are `main branch` and
/// `[main branch]`. Blanks do not count, because a long value can be wrapped
/// anywhere.
fn normal(default: &str) -> String {
    let mut text = default.trim().trim_matches(['"', '\'']).to_lowercase();
    if let Some(inner) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        text = inner.to_owned();
    }
    match text.split_once(' ') {
        Some((number, unit)) if number.parse::<f64>().is_ok() && unit.chars().all(char::is_alphabetic) => {
            number.to_owned()
        }
        _ => text.split_whitespace().collect(),
    }
}

pub fn choices(path: &str, label: &str, before: &[String], now: &[String], found: &mut Vec<Finding>) {
    let missing =
        |a: &[String], b: &[String]| a.iter().filter(|v| !b.contains(v)).cloned().collect::<Vec<_>>();
    let list = |values: &[String]| values.join(", ");
    let mut push = |severity, kind, message: String| {
        found.push(finding(severity, kind, path, label, message).change(list(before), list(now)));
    };
    match (before.is_empty(), now.is_empty()) {
        (true, true) => {}
        (true, false) => {
            push(Risky, Kind::ChoicesRestricted, format!("{label} is now limited to {}", list(now)));
        }
        (false, true) => {
            push(Compatible, Kind::ChoicesLifted, format!("{label} no longer lists its allowed values"));
        }
        (false, false) => {
            let gone = missing(before, now);
            if !gone.is_empty() {
                push(Breaking, Kind::ChoiceRemoved, format!("{label} no longer accepts {}", list(&gone)));
            }
            let fresh = missing(now, before);
            if !fresh.is_empty() {
                push(Compatible, Kind::ChoiceAdded, format!("{label} now also accepts {}", list(&fresh)));
            }
        }
    }
}
