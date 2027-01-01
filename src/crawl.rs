//! Walks the help pages of a program and builds its [`Interface`].
//!
//! The crawler only ever appends a help flag, or puts `help` in front of the
//! subcommand path. It asks for nothing else, not even `--version`.

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::model::{Command, Doubt, Interface, Status};
use crate::parse::text::HelpText;
use crate::parse::{self, Context, Page, Subcommand};
use crate::progress::Phase;
use crate::run::{self, Failure, Limits, Scratch, Surroundings};
use crate::target::Target;

#[derive(Debug, Clone)]
pub struct Options {
    pub ask: Ask,
    pub limits: Limits,
    /// Levels of subcommands below the program.
    pub max_depth: usize,
    pub max_commands: usize,
    pub jobs: usize,
    /// Command paths to leave out, such as `plugin run`.
    pub skip: Vec<String>,
    /// Run here instead of in an empty temporary directory.
    pub workdir: Option<PathBuf>,
}

/// How to ask for help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// `tool sub --help`, or `tool --help all` with two words
    Flag(Vec<String>),
    /// `tool help sub`
    Command,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ask: Ask::Flag(vec!["--help".into()]),
            limits: Limits { timeout: Duration::from_secs(10), output: 1 << 20 },
            max_depth: 4,
            max_commands: 1000,
            jobs: thread::available_parallelism().map_or(4, usize::from).min(8),
            skip: Vec::new(),
            workdir: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crawl {
    pub interface: Interface,
    /// Things the user should know that do not belong into the snapshot.
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum Error {
    Scratch(std::io::Error),
    Start(String, std::io::Error),
    Timeout(String, Duration),
    /// The program printed something, but not a help page.
    NotHelp(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scratch(e) => write!(f, "cannot create a temporary directory: {e}"),
            Self::Start(command, e) => write!(f, "cannot run `{command}`: {e}"),
            Self::Timeout(command, limit) => write!(
                f,
                "`{command}` did not finish within {} s and was stopped; it may not know this help flag",
                limit.as_secs_f32()
            ),
            Self::NotHelp(command) => write!(
                f,
                "`{command}` did not print a readable help page; try --help-flag=-h or --help-command, \
                 or --workdir if the program needs its own directory"
            ),
        }
    }
}

impl std::error::Error for Error {}

/// A page that was fetched, or why it could not be.
type Fetched = Result<(HelpText, Page), String>;

/// `progress` is the phase that counts help pages. The caller expects one, for
/// the program itself.
pub fn crawl(target: &Target, options: &Options, progress: &Phase) -> Result<Crawl, Error> {
    let scratch = Scratch::new().map_err(Error::Scratch)?;
    let crawler = Crawler {
        target,
        options,
        progress,
        dir: options.workdir.clone().unwrap_or_else(|| scratch.path().to_owned()),
    };
    let mut warnings = Vec::new();
    let mut interface = Interface::new(&target.name);

    let (help, page) = crawler.root()?;
    progress.advance(format_args!("read the help of {}", target.name));
    interface.version.clone_from(&page.version);
    let mut level = vec![(Vec::new(), help, page)];
    let mut total = 1usize;
    let mut depth = 0;
    while !level.is_empty() {
        let mut wanted: Vec<Wanted> = Vec::new();
        for (at, (path, _, page)) in level.iter().enumerate() {
            for sub in &page.subcommands {
                let mut path: Vec<String> = path.clone();
                path.push(sub.name.clone());
                let key = path.join(" ");
                let status = if sub.name == "help" || options.skip.contains(&key) {
                    Some(Status::Skipped)
                } else if depth >= options.max_depth {
                    Some(Status::Unread(format!("deeper than --max-depth {}", options.max_depth)))
                } else if total >= options.max_commands {
                    Some(Status::Unread(format!("beyond --max-commands {}", options.max_commands)))
                } else {
                    None
                };
                if let Some(status) = status {
                    interface.commands.insert(key, listed(sub, status));
                    continue;
                }
                total += 1;
                wanted.push(Wanted { parent: at, path, sub: sub.clone() });
            }
        }
        progress.expect(wanted.len());
        let fetched = crawler.fetch_all(&wanted);
        let mut next = Vec::new();
        for (wanted, fetched) in wanted.into_iter().zip(fetched) {
            let key = wanted.path.join(" ");
            let parent = level.get(wanted.parent);
            match fetched {
                Ok((help, _)) if parent.is_some_and(|(_, above, _)| same_text(above, &help)) => {
                    let reason = "printed the help of its parent".to_owned();
                    interface.commands.insert(key, listed(&wanted.sub, Status::Unread(reason)));
                }
                Ok((help, mut page)) => {
                    page.aliases.extend(wanted.sub.aliases);
                    if page.summary.is_empty() {
                        page.summary = wanted.sub.summary;
                    }
                    page.deprecated |= wanted.sub.deprecated;
                    // A page that lists its parent's commands again would send
                    // the crawl around in circles.
                    if parent.is_some_and(|(_, _, above)| same_commands(above, &page)) {
                        page.subcommands.clear();
                    }
                    next.push((wanted.path, help, page));
                }
                Err(reason) => {
                    interface.commands.insert(key, listed(&wanted.sub, Status::Unread(reason)));
                }
            }
        }
        for (path, _, page) in level {
            interface.commands.insert(path.join(" "), command(page));
        }
        level = next;
        depth += 1;
    }
    forget_known_mentions(&mut interface);
    if options.workdir.is_none() && scratch.is_used() {
        warnings.push(format!(
            "{} wrote files while printing its help; they were in a temporary directory and are gone",
            target.name
        ));
    }
    Ok(Crawl { interface, warnings })
}

struct Wanted {
    /// Index of the parent in the current level.
    parent: usize,
    path: Vec<String>,
    sub: Subcommand,
}

struct Crawler<'a> {
    target: &'a Target,
    options: &'a Options,
    progress: &'a Phase,
    dir: PathBuf,
}

impl Crawler<'_> {
    fn root(&self) -> Result<(HelpText, Page), Error> {
        let args = self.args(&[]);
        let program = self.target.program.file_stem().unwrap_or_default().to_string_lossy();
        let shown = shown(&program, &args);
        // The first start of a freshly downloaded program can take much longer,
        // because a virus scanner looks at it.
        let limits = Limits { timeout: self.options.limits.timeout * 3, ..self.options.limits };
        let output = self.run(&args, limits);
        let output = output.map_err(|failure| match failure {
            Failure::Start(e) => Error::Start(shown.clone(), e),
            Failure::Timeout => Error::Timeout(shown.clone(), limits.timeout),
        })?;
        self.read(&output, &[]).ok_or(Error::NotHelp(shown))
    }

    fn page(&self, path: &[String]) -> Fetched {
        let args = self.args(path);
        let output = self.run(&args, self.options.limits);
        let output = output.map_err(|failure| match failure {
            Failure::Start(e) => format!("could not be started: {e}"),
            Failure::Timeout => format!("no answer within {} s", self.options.limits.timeout.as_secs_f32()),
        })?;
        self.read(&output, path).ok_or_else(|| "did not print a readable help page".to_owned())
    }

    fn run(&self, args: &[String], limits: Limits) -> Result<run::Output, Failure> {
        run::capture(&self.target.program, args, &self.dir, Surroundings::Inherited, limits)
    }

    /// Prefers standard output. Many programs print help to standard error.
    fn read(&self, output: &run::Output, path: &[String]) -> Option<(HelpText, Page)> {
        let context = Context { program: &self.target.name, path };
        [&output.stdout, &output.stderr].into_iter().find_map(|raw| {
            let mut help = HelpText::new(&self.without_scratch(raw));
            help.truncated = output.truncated;
            let page = parse::parse(&help, context);
            parse::looks_like_help(&help, &page).then_some((help, page))
        })
    }

    /// Some programs show the current directory as a default. Ours has a new
    /// name each time, which would look like a change.
    fn without_scratch(&self, text: &str) -> String {
        if self.options.workdir.is_some() {
            return text.to_owned();
        }
        run::hide(text, &self.dir, ".")
    }

    fn args(&self, path: &[String]) -> Vec<String> {
        let mut args = self.target.args.clone();
        match &self.options.ask {
            Ask::Flag(flag) => {
                args.extend(path.iter().cloned());
                args.extend(flag.iter().cloned());
            }
            Ask::Command => {
                args.push("help".into());
                args.extend(path.iter().cloned());
            }
        }
        args
    }

    /// Fetches pages in parallel and returns them in the order asked for.
    fn fetch_all(&self, wanted: &[Wanted]) -> Vec<Fetched> {
        let results: Vec<Mutex<Option<Fetched>>> = wanted.iter().map(|_| Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..self.options.jobs.clamp(1, wanted.len().max(1)) {
                scope.spawn(|| {
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let (Some(wanted), Some(slot)) = (wanted.get(at), results.get(at)) else {
                            break;
                        };
                        let page = self.page(&wanted.path);
                        let path = wanted.path.join(" ");
                        self.progress.advance(format_args!("read the help of {} {path}", self.target.name));
                        if let Ok(mut slot) = slot.lock() {
                            *slot = Some(page);
                        }
                    }
                });
            }
        });
        results
            .into_iter()
            .map(|slot| {
                let page = slot.into_inner().ok().flatten();
                page.unwrap_or_else(|| Err("could not be read".into()))
            })
            .collect()
    }
}

fn shown(name: &str, args: &[String]) -> String {
    std::iter::once(name).chain(args.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")
}

fn listed(sub: &Subcommand, status: Status) -> Command {
    Command {
        summary: sub.summary.clone(),
        aliases: sub.aliases.clone(),
        deprecated: sub.deprecated,
        status,
        ..Command::default()
    }
}

fn command(page: Page) -> Command {
    let mut seen = BTreeSet::new();
    let mut aliases = page.aliases;
    aliases.retain(|a| seen.insert(a.clone()));
    Command {
        summary: page.summary,
        dialect: page.dialect,
        status: Status::Read,
        aliases,
        deprecated: page.deprecated,
        flags: page.flags,
        args: page.args,
        uncertain: page.uncertain,
        lines: page.lines,
    }
}

fn same_text(a: &HelpText, b: &HelpText) -> bool {
    a.filled().map(|l| &l.text).eq(b.filled().map(|l| &l.text))
}

fn same_commands(above: &Page, page: &Page) -> bool {
    let names = |p: &Page| p.subcommands.iter().map(|c| c.name.clone()).collect::<BTreeSet<_>>();
    page.subcommands.len() > 1 && names(above) == names(page)
}

/// A page may mention a flag of another command. That is no gap in what was
/// read, so the doubt is dropped once the whole tree is known.
fn forget_known_mentions(interface: &mut Interface) {
    let flags = interface.commands.values().flat_map(|c| &c.flags);
    let known: BTreeSet<String> = flags.flat_map(|f| f.names.iter().cloned()).collect();
    for command in interface.commands.values_mut() {
        let before = command.uncertain.len();
        command.uncertain.retain(|u| {
            let mentioned = parse::generic::mentioned_flags(&u.text);
            u.reason != Doubt::UnlistedFlag
                || !mentioned.iter().all(|name| name == "--help" || known.contains(name))
        });
        let dropped = u32::try_from(before - command.uncertain.len()).unwrap_or(u32::MAX);
        command.lines.uncertain = command.lines.uncertain.saturating_sub(dropped);
    }
}
