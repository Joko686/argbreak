//! Asks one command of the new version whether it still reads something.
//!
//! Every command line carries the help flag, so a program that understands it
//! prints its help and does nothing else. What differs is how it treats an
//! argument it does not know: that is found out with a made-up one before the
//! real one is tried.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use super::reply::{Plain, Reply};
use crate::crawl;
use crate::model::{Interface, Takes};
use crate::parse::Context;
use crate::report::{Answer, Probe};
use crate::run::{self, Failure, Limits, Scratch, Surroundings};
use crate::target::Target;

/// An argument that no program knows.
const UNKNOWN: &str = "argbreak-probe";
/// Letters for a short flag that no program knows, rare ones first.
const LETTERS: &str = "QZYJXKWU";
/// Values that fit most options: a number that is also a word, and a path.
const VALUES: [&str; 2] = ["1", "."];

/// What may still be accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    Flag {
        name: String,
        takes: Takes,
        value: Option<String>,
    },
    /// A value of a flag that still exists.
    Value {
        flag: String,
        value: String,
    },
    /// A subcommand of the asked command.
    Command {
        name: String,
    },
}

/// Starts the program. Shared by all threads.
pub struct Runner<'a> {
    target: &'a Target,
    help: &'a [String],
    limits: Limits,
    work: Scratch,
    home: Scratch,
    /// Set once the program did something else than print.
    acted: AtomicBool,
}

const ACTED: &str = "the program wrote files although it was asked for help";

impl<'a> Runner<'a> {
    pub fn new(target: &'a Target, help: &'a [String], options: &crawl::Options) -> Result<Self, String> {
        let scratch = || Scratch::new().map_err(|e| format!("cannot create a temporary directory: {e}"));
        Ok(Self {
            target,
            help,
            limits: options.limits,
            work: scratch()?,
            home: scratch()?,
            acted: AtomicBool::new(false),
        })
    }

    fn run(&self, args: &[String]) -> Result<run::Output, String> {
        if self.acted.load(Ordering::Relaxed) {
            return Err(ACTED.into());
        }
        let args = [self.target.args.as_slice(), args].concat();
        let surroundings = Surroundings::Sealed { home: self.home.path() };
        let output = run::capture(&self.target.program, &args, self.work.path(), surroundings, self.limits);
        if self.work.is_used() {
            self.acted.store(true, Ordering::Relaxed);
            return Err(ACTED.into());
        }
        let mut output = output.map_err(|failure| match failure {
            Failure::Start(e) => format!("it could not be started: {e}"),
            Failure::Timeout => format!("no answer within {} s", self.limits.timeout.as_secs_f32()),
        })?;
        for (dir, name) in [(&self.work, "."), (&self.home, "~")] {
            output.stdout = run::hide(&output.stdout, dir.path(), name);
            output.stderr = run::hide(&output.stderr, dir.path(), name);
        }
        Ok(output)
    }
}

/// Asks questions about one command.
pub struct Asker<'a> {
    runner: &'a Runner<'a>,
    new: &'a Interface,
    path: &'a str,
    words: Vec<String>,
    plain: Plain,
    /// Answers to made-up arguments. Many questions share them.
    controls: RefCell<Vec<(Vec<String>, Reply)>>,
}

/// Where the help flag stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// Nothing behind it is acted on by parsers that read everything before
    /// they act.
    HelpBefore,
    /// For parsers that print the help as soon as they see the flag. There are
    /// two, because an option can take the next word as its value.
    HelpBehind,
}

impl<'a> Asker<'a> {
    /// Fails if the command does not print the known help page in an empty
    /// environment. Without that nothing can be compared.
    pub fn new(runner: &'a Runner<'a>, new: &'a Interface, path: &'a str) -> Result<Self, String> {
        let words: Vec<String> = path.split_whitespace().map(str::to_owned).collect();
        let output = runner.run(&[words.as_slice(), runner.help].concat())?;
        let context = Context { program: &new.name, path: &words };
        let plain = Plain::new(&output, context).ok_or("it prints no help without the user's settings")?;
        let mut known = new.commands.get(path).into_iter().flat_map(|c| &c.flags).flat_map(|f| &f.names);
        if !known.all(|n| plain.flags().contains(n)) {
            return Err("it prints another help page without the user's settings".into());
        }
        Ok(Self { runner, new, path, words, plain, controls: RefCell::default() })
    }

    pub fn ask(&self, question: &Question) -> Probe {
        let answer = match question {
            Question::Flag { name, takes, value } => self.flag(name, *takes, value.as_deref()),
            Question::Value { flag, value } => self.value(flag, value),
            Question::Command { name } => self.command(name),
        };
        answer.unwrap_or_else(not_tried)
    }

    fn flag(&self, name: &str, takes: Takes, value: Option<&str>) -> Result<Probe, String> {
        let unknown = self.unknown_like(name).ok_or("every letter is in use")?;
        let values: Vec<&str> = match takes {
            Takes::Value => value.into_iter().chain(VALUES).collect(),
            Takes::OptionalValue | Takes::Nothing => Vec::new(),
        };
        let with = |name: &str, value: Option<&&str>| -> Vec<String> {
            std::iter::once(name).chain(value.copied()).map(str::to_owned).collect()
        };
        let control = with(&unknown, values.first());
        let Some((order, complaint)) = self.complaint(&control, bare(&unknown))? else {
            return self.misuse(name, &unknown, takes);
        };
        let mut last = None;
        for value in values.iter().map(Some).chain(values.is_empty().then_some(None)) {
            let args = self.args(order, &with(name, value));
            let reply = self.reply(&args)?;
            let line = reply.line(bare(name)).map(str::to_owned);
            if reply.help {
                let probe = self.probe(Answer::Accepted, &args, line);
                return self.unless_short_for_another(probe, name, order, value.copied());
            }
            if reply.repeats(&complaint, bare(&unknown), bare(name)) {
                return Ok(self.probe(Answer::Rejected, &args, line));
            }
            // The option may be known and only the made-up value wrong.
            let answer = if value.is_some() { Answer::Unclear } else { Answer::Rejected };
            last = Some(self.probe(answer, &args, line));
        }
        last.ok_or_else(|| "there is no value to try".into())
    }

    /// Some parsers print the help without a word about unknown arguments, but
    /// do complain about a known option that is used wrongly. A listed option
    /// shows whether this one does.
    fn misuse(&self, name: &str, unknown: &str, takes: Takes) -> Result<Probe, String> {
        let wrong = |name: &str| match takes {
            Takes::Nothing => Some(format!("{name}=1")),
            Takes::Value => Some(name.to_owned()),
            // There is no wrong way to use it.
            Takes::OptionalValue => None,
        };
        let silent = "it prints its help whatever else is asked";
        let (Some(tried), Some(control)) = (wrong(name), wrong(unknown)) else { return Err(silent.into()) };
        let listed = self.new.commands.get(self.path).into_iter().flat_map(|c| &c.flags);
        let listed: Vec<&String> = listed
            .filter(|f| f.takes == takes && !super::may_act(f))
            .filter_map(|f| f.names.iter().find(|n| is_long(n) == is_long(name)))
            .filter(|n| !self.runner.help.contains(n))
            .take(2)
            .collect();
        for order in [Order::HelpBehind, Order::HelpBefore] {
            if !self.reply(&self.args(order, std::slice::from_ref(&control)))?.help {
                continue;
            }
            let mut complains = false;
            for known in &listed {
                let Some(misused) = wrong(known) else { continue };
                let reply = self.reply(&self.args(order, &[misused]))?;
                complains |= !reply.help && reply.names(bare(known));
            }
            if !complains {
                continue;
            }
            let args = self.args(order, std::slice::from_ref(&tried));
            let reply = self.reply(&args)?;
            let unclear = |detail: &str| Ok(self.probe(Answer::Unclear, &args, Some(detail.into())));
            // argparse reads `-ac=1` as `-a` with a value, and some programs
            // turn `-ac` into `--ac` before they look.
            if reply.help && !name.starts_with("--") {
                return unclear(
                    "it prints its help without a complaint, but may have read it as another option",
                );
            }
            // An option that no longer takes a value is not missing one.
            if reply.help && takes == Takes::Value {
                let with_value = self.reply(&self.args(order, &[format!("{name}=1")]))?;
                if !with_value.help && with_value.names(bare(name)) {
                    return unclear("the program knows it, but it may no longer take a value");
                }
            }
            if reply.help {
                let detail = "the program does not know it, and would complain about a known option";
                return Ok(self.probe(Answer::Rejected, &args, Some(detail.into())));
            }
            let line = reply.line(bare(name)).map(str::to_owned);
            let probe = if reply.names(bare(name)) {
                let probe = self.probe(Answer::Accepted, &args, line);
                self.unless_short_for_another(probe, name, order, None)?
            } else {
                self.probe(Answer::Unclear, &args, line)
            };
            return Ok(probe);
        }
        Err(silent.into())
    }

    fn value(&self, flag: &str, value: &str) -> Result<Probe, String> {
        let pair = |value: &str| vec![flag.to_owned(), value.to_owned()];
        let Some((order, complaint)) = self.complaint(&pair(UNKNOWN), UNKNOWN)? else {
            return Err("it prints its help whatever value is given".into());
        };
        let args = self.args(order, &pair(value));
        let reply = self.reply(&args)?;
        let line = reply.line(value).map(str::to_owned);
        let answer = if reply.help {
            Answer::Accepted
        } else if reply.repeats(&complaint, UNKNOWN, value) {
            Answer::Rejected
        } else {
            Answer::Unclear
        };
        Ok(self.probe(answer, &args, line))
    }

    /// A subcommand that is no longer listed may still have a help page.
    fn command(&self, name: &str) -> Result<Probe, String> {
        let ask = |name: &str| [self.words.as_slice(), &[name.to_owned()], self.runner.help].concat();
        let answer = self.runner.run(&ask(UNKNOWN))?;
        let unknown = self.plain.read(&answer, Context { program: &self.new.name, path: &self.words });
        let args = ask(name);
        let output = self.runner.run(&args)?;
        let words = [self.words.as_slice(), &[name.to_owned()]].concat();
        let context = Context { program: &self.new.name, path: &words };
        let reply = self.plain.read(&output, context);
        let line = reply.line(name).map(str::to_owned);
        let complaint = unknown.line(UNKNOWN);
        // goreleaser runs a default command for names it does not know.
        let like_real = !unknown.names(UNKNOWN) && answer.status == self.plain.status();
        if !unknown.help && (complaint.is_none() || like_real) {
            return Err("it answers a made-up command like a real one".into());
        }
        let same = complaint.is_some_and(|c| reply.repeats(c, UNKNOWN, name));
        let answer = if same || (unknown.help && reply.help) {
            Answer::Rejected
        } else if Plain::new(&output, context).is_some() && output.status == self.plain.status() {
            return Ok(self.probe(Answer::Accepted, &args, None));
        } else {
            Answer::Unclear
        };
        Ok(self.probe(answer, &args, line))
    }

    /// `--col` can be read as `--colour`. That it is accepted then says nothing
    /// about an option of its own.
    fn unless_short_for_another(
        &self,
        mut probe: Probe,
        name: &str,
        order: Order,
        value: Option<&str>,
    ) -> Result<Probe, String> {
        let listed =
            self.plain.flags().iter().find(|n| is_long(name) && n.len() > name.len() && n.starts_with(name));
        let Some(longer) = listed else { return Ok(probe) };
        // A shorter form of the listed option that nobody would define.
        let mut cut = longer.clone();
        cut.pop();
        let abbreviates = cut == name || {
            let args: Vec<String> = std::iter::once(cut.as_str()).chain(value).map(str::to_owned).collect();
            self.reply(&self.args(order, &args))?.help
        };
        if abbreviates {
            probe.answer = Answer::Unclear;
            probe.detail = Some(format!("it may only be read as short for {longer}"));
        }
        Ok(probe)
    }

    /// How the program rejects an argument it does not know, and where the help
    /// flag has to stand for that.
    fn complaint(&self, unknown: &[String], word: &str) -> Result<Option<(Order, String)>, String> {
        for order in [Order::HelpBefore, Order::HelpBehind] {
            let reply = self.control(&self.args(order, unknown))?;
            // Some programs print their help below the complaint.
            if (!reply.help || reply.names(word))
                && let Some(line) = reply.line(word)
                // It may only mind the value, as in "unknown command '1'".
                && (reply.names(word) || !unknown.iter().skip(1).any(|value| reply.names(value)))
            {
                return Ok(Some((order, line.to_owned())));
            }
        }
        Ok(None)
    }

    fn control(&self, args: &[String]) -> Result<Reply, String> {
        if let Some((_, reply)) = self.controls.borrow().iter().find(|(known, _)| known == args) {
            return Ok(reply.clone());
        }
        let reply = self.reply(args)?;
        self.controls.borrow_mut().push((args.to_vec(), reply.clone()));
        Ok(reply)
    }

    fn args(&self, order: Order, tried: &[String]) -> Vec<String> {
        let help = self.runner.help;
        match order {
            Order::HelpBefore => [self.words.as_slice(), help, tried].concat(),
            Order::HelpBehind => [self.words.as_slice(), tried, help, help].concat(),
        }
    }

    fn reply(&self, args: &[String]) -> Result<Reply, String> {
        let output = self.runner.run(args)?;
        Ok(self.plain.read(&output, Context { program: &self.new.name, path: &self.words }))
    }

    fn unknown_like(&self, name: &str) -> Option<String> {
        if name.starts_with("--") {
            return Some(format!("--{UNKNOWN}"));
        }
        if is_long(name) {
            return Some(format!("-{UNKNOWN}"));
        }
        let free = |c: &char| self.new.flag(self.path, &format!("-{c}")).is_none();
        LETTERS.chars().find(free).map(|c| format!("-{c}"))
    }

    fn probe(&self, answer: Answer, args: &[String], detail: Option<String>) -> Probe {
        let words = std::iter::once(self.new.name.as_str()).chain(args.iter().map(String::as_str));
        Probe { answer, command: Some(words.collect::<Vec<_>>().join(" ")), detail }
    }
}

pub fn not_tried(reason: impl Into<String>) -> Probe {
    Probe { answer: Answer::NotTried, command: None, detail: Some(reason.into()) }
}

/// `--force` and Go's `-force`, but not `-f`.
pub fn is_long(name: &str) -> bool {
    bare(name).chars().count() > 1
}

fn bare(name: &str) -> &str {
    name.trim_start_matches('-')
}
