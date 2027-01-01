//! Tries changes with the new version itself, because help text cannot tell a
//! removed flag from a hidden one.
//!
//! The rules that keep this harmless:
//!
//! - Every command line carries the help flag, and only commands that printed
//!   their help before are asked.
//! - Options whose name sounds like an action are left out.
//! - The program runs in an empty directory, without the user's settings and
//!   tokens, without input and with a time limit.
//! - Once it writes a file there, it is not started again.

mod apply;
mod ask;
mod reply;

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::crawl::{Ask, Options};
use crate::model::{Flag, Interface, Takes};
use crate::parse::is_command_name;
use crate::progress::Phase;
use crate::report::{Answer, Finding, Kind, Probe, Report, ScanReport, Severity};
use crate::target::Target;
use ask::{Asker, Question, Runner, is_long, not_tried};

/// Programs whose first argument is a package or script to run, not a command.
const RUNNERS: &[&str] = &["npx", "bunx", "pnpx", "uvx", "pipx"];
/// The same for subcommands.
const RUNNING: &[&str] = &["exec", "run", "dlx", "x", "runx"];

/// Parts of option names that may do something before the help is printed.
const ACTIONS: &[&str] = &[
    "apply",
    "clean",
    "clear",
    "delete",
    "deploy",
    "destroy",
    "drop",
    "erase",
    "format",
    "init",
    "install",
    "kill",
    "login",
    "logout",
    "migrate",
    "prune",
    "publish",
    "purge",
    "push",
    "register",
    "reload",
    "remove",
    "reset",
    "restart",
    "rm",
    "send",
    "serve",
    "setup",
    "shutdown",
    "start",
    "stop",
    "sync",
    "uninstall",
    "unregister",
    "update",
    "upgrade",
    "upload",
    "wipe",
];
/// The same for options with a value, which can be a command to run.
const COMMANDS: &[&str] = &["cmd", "command", "eval", "exec", "execute", "run", "script"];

/// Asks the new version about every finding that can be tried and writes the
/// answers into the report. With a scan, only what the scripts use is tried.
/// `progress` is the phase that counts questions.
pub fn probe(
    target: &Target,
    options: &Options,
    (old, new): (&Interface, &Interface),
    report: &mut Report,
    scan: Option<&mut ScanReport>,
    progress: &Phase,
) -> Result<(), String> {
    let wanted = |f: &&Finding| {
        f.severity != Severity::Compatible
            && scan.as_deref().is_none_or(|s| s.hits.iter().any(|h| h.finding == **f))
    };
    let findings: Vec<Finding> = report.findings.iter().filter(wanted).cloned().collect();
    let plans: Vec<Vec<Step>> = findings.iter().map(|f| plan(f, old, new)).collect();
    let answers = match &options.ask {
        Ask::Flag(help) => {
            let runner = Runner::new(target, help, options)?;
            let questions = plans.iter().flatten().filter(|s| matches!(s, Step::Ask(..))).count();
            progress.found(questions, format_args!("questions to ask: {questions}"));
            ask_all(&runner, new, options.jobs, &plans, progress)
        }
        Ask::Command => {
            progress.found(0, "nothing can be asked");
            let why = "only a help flag makes it safe, and the help was read with `help`";
            plans.iter().map(|p| p.iter().map(|_| not_tried(why)).collect()).collect()
        }
    };
    let answers = findings.into_iter().zip(answers).filter_map(|(f, all)| Some((f, worst(all)?))).collect();
    apply::apply(report, scan, answers);
    Ok(())
}

/// One thing to find out for a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Ask the command with this path.
    Ask(String, Question),
    Leave(&'static str),
}

/// What to ask about a finding. Nothing for changes that cannot be tried.
fn plan(finding: &Finding, old: &Interface, new: &Interface) -> Vec<Step> {
    match finding.kind {
        Kind::FlagRemoved | Kind::FlagRenamed | Kind::FlagAliasRemoved => flag(finding, old, new),
        Kind::ChoiceRemoved => choices(finding, old, new),
        Kind::CommandRemoved | Kind::CommandRenamed | Kind::CommandAliasRemoved => command(finding, new),
        _ => Vec::new(),
    }
}

const ELSEWHERE: &str = "the command itself is gone or its help could not be read";

fn flag(finding: &Finding, old: &Interface, new: &Interface) -> Vec<Step> {
    let Some((_, before)) = old.flag(&finding.command, &finding.subject) else { return Vec::new() };
    // A finding stands for all spellings that are gone, or for the one it names.
    let names: Vec<&String> =
        before.names.iter().filter(|n| finding.kind == Kind::FlagRemoved || **n == finding.subject).collect();
    let mut steps = Vec::new();
    for path in places(finding, before, old) {
        if !is_read(new, path) {
            steps.push(Step::Leave(ELSEWHERE));
            continue;
        }
        for name in names.iter().filter(|n| new.flag(path, n).is_none()) {
            steps.push(if !is_flag(name) {
                Step::Leave("its spelling cannot be passed on safely")
            } else if may_act(before) {
                Step::Leave("its name sounds like an action, which could run before the help is shown")
            } else {
                let value = before.choices.first().filter(|v| is_value(v)).cloned();
                let question = Question::Flag { name: (*name).clone(), takes: before.takes, value };
                Step::Ask(path.to_owned(), question)
            });
        }
    }
    steps
}

/// The command of a finding, and those below it that lost the same flag. They
/// are one finding, but the answers can differ.
fn places<'a>(finding: &'a Finding, flag: &Flag, old: &'a Interface) -> Vec<&'a str> {
    let below = old.commands.iter().filter(|(path, command)| {
        let inside = path
            .strip_prefix(finding.command.as_str())
            .is_some_and(|rest| finding.command.is_empty() || rest.starts_with(' '));
        inside && **path != finding.command && command.flags.iter().any(|f| f.names == flag.names)
    });
    let below = below.map(|(path, _)| path.as_str());
    let shared = finding.message.contains(", also in ");
    std::iter::once(finding.command.as_str()).chain(below.filter(|_| shared)).collect()
}

fn choices(finding: &Finding, old: &Interface, new: &Interface) -> Vec<Step> {
    let path = &finding.command;
    let (Some((_, before)), Some((_, now))) =
        (old.flag(path, &finding.subject), new.flag(path, &finding.subject))
    else {
        // The value of an argument. Trying it could start the real work.
        return vec![Step::Leave("it is an argument, not an option")];
    };
    if !is_read(new, path) {
        return vec![Step::Leave(ELSEWHERE)];
    }
    if may_act(now) || now.takes != Takes::Value || !is_flag(&finding.subject) {
        return vec![Step::Leave("its value cannot be tried safely")];
    }
    let gone = before.choices.iter().filter(|v| !now.choices.contains(v));
    gone.map(|value| {
        if is_value(value) {
            let question = Question::Value { flag: finding.subject.clone(), value: value.clone() };
            Step::Ask(path.clone(), question)
        } else {
            Step::Leave("its value cannot be tried safely")
        }
    })
    .collect()
}

fn command(finding: &Finding, new: &Interface) -> Vec<Step> {
    let parent = finding.command.rsplit_once(' ').map_or("", |(parent, _)| parent);
    let name = &finding.subject;
    let runs = RUNNERS.contains(&new.name.as_str())
        || parent.split(' ').next_back().is_some_and(|last| RUNNING.contains(&last));
    vec![if !is_read(new, parent) {
        Step::Leave(ELSEWHERE)
    } else if runs || name == "help" || !is_command_name(name) {
        Step::Leave("the name could be taken for something to run")
    } else {
        Step::Ask(parent.to_owned(), Question::Command { name: name.clone() })
    }]
}

fn is_read(tool: &Interface, path: &str) -> bool {
    tool.commands.get(path).is_some_and(crate::model::Command::is_read)
}

/// Whether the option may do something by itself. A wrong "yes" costs an
/// answer, a wrong "no" could cost more.
fn may_act(flag: &Flag) -> bool {
    let parts = |name: &String| {
        name.trim_start_matches('-')
            .to_lowercase()
            .split(['-', '_', '.'])
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let mut names = flag.names.iter().map(parts);
    match flag.takes {
        // `--no-clean` keeps the program from doing something.
        Takes::Nothing | Takes::OptionalValue => names.any(|parts| {
            parts.first().is_some_and(|p| p != "no") && parts.iter().any(|p| ACTIONS.contains(&p.as_str()))
        }),
        // `-c` and `-e` take a script in every shell and interpreter.
        Takes::Value => {
            !flag.names.iter().any(|n| is_long(n)) && flag.has("-c") | flag.has("-e")
                || names.any(|parts| parts.iter().any(|p| COMMANDS.contains(&p.as_str())))
        }
    }
}

/// Snapshots can come from strangers, so their spellings are not trusted.
fn is_flag(name: &str) -> bool {
    let bare = name.trim_start_matches('-');
    name.len() - bare.len() < 3
        && name.starts_with('-')
        && name.len() <= 64
        && bare.starts_with(|c: char| c.is_ascii_alphanumeric())
        && bare.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

fn is_value(value: &str) -> bool {
    value.len() <= 64
        && value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c))
}

/// Asks everything, one thread per command, and returns the answers in the
/// order of `plans`.
fn ask_all(
    runner: &Runner<'_>,
    new: &Interface,
    jobs: usize,
    plans: &[Vec<Step>],
    progress: &Phase,
) -> Vec<Vec<Probe>> {
    let mut groups: BTreeMap<&str, Vec<(usize, usize, &Question)>> = BTreeMap::new();
    let mut answers: Vec<Vec<Option<Probe>>> = Vec::new();
    for (at, plan) in plans.iter().enumerate() {
        let mut slots = Vec::new();
        for (step, what) in plan.iter().enumerate() {
            slots.push(match what {
                Step::Ask(path, question) => {
                    groups.entry(path).or_default().push((at, step, question));
                    None
                }
                Step::Leave(why) => Some(not_tried(*why)),
            });
        }
        answers.push(slots);
    }
    let groups: Vec<_> = groups.into_iter().collect();
    let answers = Mutex::new(answers);
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, groups.len().max(1)) {
            scope.spawn(|| {
                while let Some((path, questions)) = groups.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let asker = Asker::new(runner, new, path);
                    for (at, step, question) in questions {
                        let probe = match &asker {
                            Ok(asker) => asker.ask(question),
                            Err(why) => not_tried(why.clone()),
                        };
                        let asked = format!("{} {path}", new.name);
                        progress.advance(format_args!("asked about {}", asked.trim_end()));
                        if let Ok(mut answers) = answers.lock()
                            && let Some(slot) = answers.get_mut(*at).and_then(|a| a.get_mut(*step))
                        {
                            *slot = Some(probe);
                        }
                    }
                }
            });
        }
    });
    let answers = answers.into_inner().unwrap_or_default();
    answers.into_iter().map(|a| a.into_iter().flatten().collect()).collect()
}

/// One rejection is enough to break a script, and one open question enough to
/// keep the finding.
fn worst(probes: Vec<Probe>) -> Option<Probe> {
    let rank = |p: &Probe| match p.answer {
        Answer::Rejected => 0,
        Answer::Unclear => 1,
        Answer::NotTried => 2,
        Answer::Accepted => 3,
    };
    probes.into_iter().min_by_key(rank)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str], takes: Takes) -> Flag {
        Flag { names: names.iter().map(|n| (*n).to_owned()).collect(), takes, ..Flag::default() }
    }

    #[test]
    fn options_that_sound_like_actions_are_left_out() {
        for name in ["--install-completion", "--delete", "--self-update", "--Purge", "--cache_clear"] {
            assert!(may_act(&named(&[name], Takes::Nothing)), "{name}");
        }
        for name in ["--no-clean", "--force", "--installed", "--use-pep517", "-x"] {
            assert!(!may_act(&named(&[name], Takes::Nothing)), "{name}");
        }
        for names in [&["--exec"][..], &["-c"], &["-e"], &["--run-script"], &["-x", "--cmd"]] {
            assert!(may_act(&named(names, Takes::Value)), "{names:?}");
        }
        for names in [&["--install-option"][..], &["-c", "--config"], &["--repo"]] {
            assert!(!may_act(&named(names, Takes::Value)), "{names:?}");
        }
    }

    #[test]
    fn only_plain_spellings_are_passed_on() {
        for ok in ["-x", "--force", "-force", "--a.b_c-d"] {
            assert!(is_flag(ok), "{ok}");
        }
        for bad in ["force", "-", "--", "---x", "--a b", "--a=b", "--a;b", "--ä", ""] {
            assert!(!is_flag(bad), "{bad}");
        }
        assert!(is_value("json-lines") && is_value("1.5"));
        assert!(!is_value("--delete") && !is_value("../x") && !is_value("a b") && !is_value(""));
    }

    #[test]
    fn one_rejection_outweighs_everything_else() {
        let probe = |answer| Probe { answer, command: None, detail: None };
        use Answer::{Accepted, NotTried, Rejected, Unclear};
        let of = |all: &[Answer]| worst(all.iter().map(|a| probe(*a)).collect()).map(|p| p.answer);
        assert_eq!(of(&[Accepted, Rejected, Unclear]), Some(Rejected));
        assert_eq!(of(&[Accepted, NotTried]), Some(NotTried));
        assert_eq!(of(&[Accepted, Accepted]), Some(Accepted));
        assert_eq!(of(&[]), None);
    }
}
