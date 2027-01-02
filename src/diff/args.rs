//! Compares positional arguments.

use super::{finding, flags};
use crate::model::{Arg, Command};
use crate::report::{Finding, Kind, Severity};
use Severity::{Breaking, Compatible, Risky};

/// For each old argument, the place of the new one that is the same.
pub fn partners(old: &[Arg], new: &[Arg]) -> Vec<Option<usize>> {
    let mut partner: Vec<Option<usize>> =
        old.iter().map(|a| new.iter().position(|b| b.name.eq_ignore_ascii_case(&a.name))).collect();
    // The name of an argument is only a label. What is left over at the same
    // place is the same argument with a new label.
    for (at, slot) in partner.clone().iter().enumerate() {
        if slot.is_none()
            && at < new.len()
            && !partner.contains(&Some(at))
            && let Some(slot) = partner.get_mut(at)
        {
            *slot = Some(at);
        }
    }
    partner
}

pub fn compare(path: &str, before: &Command, after: &Command, found: &mut Vec<Finding>) {
    let (old, new) = (&before.args, &after.args);
    let partner = partners(old, new);
    let matched: Vec<(&Arg, usize)> =
        old.iter().zip(&partner).filter_map(|(a, p)| Some((a, (*p)?))).collect();
    let moved = matched.windows(2).any(|w| matches!(w, [a, b] if a.1 > b.1));
    if moved {
        let order = |args: &[Arg]| args.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(" ");
        let message = format!("the arguments changed their order to {}", order(new));
        let subject = new.first().map(|a| a.name.clone()).unwrap_or_default();
        found.push(finding(Breaking, Kind::ArgMoved, path, subject, message).change(order(old), order(new)));
    }
    for (arg, slot) in old.iter().zip(&partner) {
        let name = &arg.name;
        let Some(now) = slot.and_then(|at| new.get(at)) else {
            let message = format!("argument {name} was removed");
            found.push(finding(Breaking, Kind::ArgRemoved, path, name, message));
            continue;
        };
        if now.required && !arg.required {
            found.push(finding(
                Breaking,
                Kind::ArgRequired,
                path,
                name,
                format!("argument {name} is now required"),
            ));
        } else if arg.required && !now.required {
            let message = format!("argument {name} is no longer required");
            found.push(finding(Compatible, Kind::ArgOptional, path, name, message));
        }
        if arg.repeatable && !now.repeatable {
            let message = format!("argument {name} can no longer be given more than once");
            found.push(finding(Breaking, Kind::ArgSingle, path, name, message));
        } else if now.repeatable && !arg.repeatable {
            let message = format!("argument {name} can now be given more than once");
            found.push(finding(Compatible, Kind::ArgRepeatable, path, name, message));
        }
        flags::choices(path, name, &arg.choices, &now.choices, found);
    }
    for (at, arg) in new.iter().enumerate().filter(|(at, _)| !partner.contains(&Some(*at))) {
        let name = &arg.name;
        let next = matched.iter().find(|(_, to)| *to > at).map(|(a, _)| &a.name);
        let (severity, message) = match (arg.required, next) {
            (true, Some(next)) => {
                (Breaking, format!("argument {name} is new, required and comes before {next}"))
            }
            (true, None) => (Breaking, format!("argument {name} is new and required")),
            (false, Some(next)) => {
                (Risky, format!("optional argument {name} is new and comes before {next}"))
            }
            (false, None) => (Compatible, format!("optional argument {name} is new")),
        };
        found.push(finding(severity, Kind::ArgAdded, path, name, message));
    }
}
