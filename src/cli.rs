//! The command line of argbreak itself.

use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};

use crate::crawl::{self, Ask};
use crate::installed::{Checked, Outcome};
use crate::model::Interface;
use crate::parse::text::HelpText;
use crate::parse::{self, Context};
use crate::render::report::{self as page, HelpCall, Places};
use crate::render::{self, Style};
use crate::report::{Report, ScanReport, Severity};
use crate::run::Limits;
use crate::target::Target;
use crate::{diff, installed, probe, scan, snapshot};

/// Find out whether a new version of a command-line program breaks the scripts
/// that use it.
#[derive(Debug, Parser)]
#[command(version, args_conflicts_with_subcommands = true, arg_required_else_help = true)]
#[command(after_help = "\
OLD and NEW are programs, command lines such as \"python -m pip\", or snapshot files.\n\
Programs are started with a help flag, and with other options beside it only with --probe.\n\
Only compare programs you trust.\n\n\
Exit status: 0 nothing found, 1 findings at or above --fail-on, 2 error")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Version that scripts use today
    #[arg(required = true)]
    old: Option<String>,
    /// Version to move to
    #[arg(required = true)]
    new: Option<String>,
    #[command(flatten)]
    versions: VersionArgs,
    #[command(flatten)]
    probe: ProbeArgs,
    #[command(flatten)]
    output: OutputArgs,
    #[command(flatten)]
    crawl: CrawlArgs,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Compare two versions (same as `argbreak OLD NEW`)
    Diff(DiffArgs),
    /// Compare two versions and list the script lines that are affected
    Scan(ScanArgs),
    /// Before an update: find installed programs that scripts use and compare
    /// them with their new versions
    Installed(InstalledArgs),
    /// Write the interface of a program to a file that can be committed
    Snapshot(SnapshotArgs),
    /// Compare a program with its committed snapshot
    Check(CheckArgs),
    /// Show how a help text is read, to report parser problems
    Parse(ParseArgs),
}

#[derive(Debug, Args)]
struct DiffArgs {
    /// Version that scripts use today
    old: String,
    /// Version to move to
    new: String,
    #[command(flatten)]
    versions: VersionArgs,
    #[command(flatten)]
    probe: ProbeArgs,
    #[command(flatten)]
    output: OutputArgs,
    #[command(flatten)]
    crawl: CrawlArgs,
}

/// Help pages rarely name the version, and argbreak does not run
/// `--version`, because not every program knows it.
#[derive(Debug, Args)]
struct VersionArgs {
    /// Version number of OLD, to check the size of the release
    #[arg(long, value_name = "VERSION")]
    old_version: Option<String>,
    /// Version number of NEW
    #[arg(long, value_name = "VERSION")]
    new_version: Option<String>,
}

#[derive(Debug, Args)]
struct ScanArgs {
    /// Version that scripts use today
    old: String,
    /// Version to move to
    new: String,
    /// Files and directories to search
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// Name that scripts use, if it is not the file name of OLD or NEW
    #[arg(long)]
    name: Option<String>,
    #[command(flatten)]
    versions: VersionArgs,
    #[command(flatten)]
    probe: ProbeArgs,
    #[command(flatten)]
    output: OutputArgs,
    #[command(flatten)]
    crawl: CrawlArgs,
}

#[derive(Debug, Args)]
struct InstalledArgs {
    /// Files and directories to search
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// New version, or a directory with new versions, such as an unpacked
    /// archive. Without it, the programs are only listed
    ///
    /// A file belongs to the installed program of the same name. Version and
    /// platform in the name do not matter, as in `gh_2.95.0_linux_amd64`.
    #[arg(long, value_name = "PATH")]
    new: Vec<PathBuf>,
    #[command(flatten)]
    probe: ProbeArgs,
    #[command(flatten)]
    output: OutputArgs,
    #[command(flatten)]
    crawl: CrawlArgs,
}

#[derive(Debug, Args)]
struct SnapshotArgs {
    /// Program or command line
    program: String,
    /// File to write, standard output if left out
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Version number to record, if the help text does not state it
    #[arg(long, value_name = "VERSION")]
    release: Option<String>,
    #[command(flatten)]
    crawl: CrawlArgs,
}

#[derive(Debug, Args)]
struct CheckArgs {
    /// Snapshot file
    snapshot: PathBuf,
    /// Program or command line
    program: String,
    /// Write the current interface to the snapshot file
    #[arg(long)]
    update: bool,
    /// Version number of PROGRAM, if the help text does not state it
    #[arg(long, value_name = "VERSION")]
    release: Option<String>,
    #[command(flatten)]
    probe: ProbeArgs,
    #[command(flatten)]
    output: OutputArgs,
    #[command(flatten)]
    crawl: CrawlArgs,
}

#[derive(Debug, Args)]
struct ParseArgs {
    /// Help text, standard input if left out
    file: Option<PathBuf>,
    /// Program name the text belongs to
    #[arg(long, default_value = "")]
    name: String,
}

#[derive(Debug, Args)]
struct ProbeArgs {
    /// Start the new version with options that seem gone, to see whether it
    /// still accepts them
    ///
    /// Every start also has the help flag, so the program should print its help
    /// and stop. It runs in an empty directory without your settings. Still, do
    /// this only with a program you would run yourself.
    #[arg(long)]
    probe: bool,
}

#[derive(Debug, Args)]
struct OutputArgs {
    /// Output format
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Short for --format json
    #[arg(long, conflicts_with = "format")]
    json: bool,
    /// Also show compatible changes and every help line in doubt
    #[arg(short, long)]
    all: bool,
    /// Lowest severity that gives exit status 1
    #[arg(long, value_enum, default_value_t = FailOn::Breaking, value_name = "SEVERITY")]
    fail_on: FailOn,
    /// When to use colour
    #[arg(long, value_enum, default_value_t = When::Auto, value_name = "WHEN")]
    color: When,
    /// Also write a report to pass on, as HTML or Markdown by its ending
    #[arg(long, value_name = "FILE", value_parser = report_file)]
    report: Vec<ReportFile>,
}

#[derive(Debug, Clone)]
struct ReportFile {
    path: PathBuf,
    format: page::Format,
}

#[derive(Debug, Args)]
struct CrawlArgs {
    /// Flag that prints help
    #[arg(long, default_value = "--help", value_name = "FLAG", allow_hyphen_values = true)]
    help_flag: String,
    /// Ask with `tool help sub` instead of `tool sub --help`
    #[arg(long, conflicts_with = "help_flag")]
    help_command: bool,
    /// Seconds to wait for each help page, three times as long for the first
    #[arg(long, default_value_t = 10, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..=600))]
    timeout: u64,
    /// Levels of subcommands to follow
    #[arg(long, default_value_t = 4, value_name = "LEVELS")]
    max_depth: usize,
    /// Most help pages to read per version
    #[arg(long, default_value_t = 1000, value_name = "COUNT")]
    max_commands: usize,
    /// Help pages to read at the same time, by default up to 8
    #[arg(short, long, value_name = "COUNT")]
    jobs: Option<usize>,
    /// Subcommand to leave out, such as "plugin run"
    #[arg(long, value_name = "COMMAND")]
    skip: Vec<String>,
    /// Run the program in this directory instead of an empty temporary one
    #[arg(long, value_name = "DIR")]
    workdir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Text,
    Markdown,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum FailOn {
    /// Changes that make a working command line fail
    Breaking,
    /// Also changes that can alter the result
    Risky,
    /// Also help text that could not be read
    Uncertain,
    /// Always exit with 0 unless there is an error
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum When {
    Auto,
    Always,
    Never,
}

/// Rejects an unknown ending before any program is started.
fn report_file(path: &str) -> Result<ReportFile, String> {
    let path = PathBuf::from(path);
    let format = page::Format::of(&path).ok_or("a report ends in .html, .htm, .md or .markdown")?;
    Ok(ReportFile { path, format })
}

/// Refuses to write a report over something that is about to be read.
fn keep_inputs(reports: &[ReportFile], files: &[&Path], scanned: &[PathBuf]) -> Result<(), String> {
    for report in reports {
        // A file that does not exist yet cannot be lost.
        let Ok(target) = std::fs::canonicalize(&report.path) else { continue };
        let is = |path: &Path| std::fs::canonicalize(path).is_ok_and(|p| p == target);
        let inside =
            |dir: &PathBuf| dir.is_dir() && std::fs::canonicalize(dir).is_ok_and(|d| target.starts_with(d));
        // A scan reads every Markdown file below a directory. An earlier report
        // there may be replaced.
        let script = report.format == page::Format::Markdown
            && scanned.iter().any(inside)
            && !std::fs::read(&target).is_ok_and(|b| page::is_report(&String::from_utf8_lossy(&b)));
        if files.iter().any(|f| is(f)) || scanned.iter().any(|f| is(f)) || script {
            return Err(format!("the report would overwrite the input {}", report.path.display()));
        }
    }
    Ok(())
}

pub fn main() -> ExitCode {
    let cli = Cli::parse();
    let command = match (cli.command, cli.old, cli.new) {
        (Some(command), ..) => command,
        (None, Some(old), Some(new)) => Command::Diff(DiffArgs {
            old,
            new,
            versions: cli.versions,
            probe: cli.probe,
            output: cli.output,
            crawl: cli.crawl,
        }),
        _ => Cli::command().error(ErrorKind::MissingRequiredArgument, "OLD and NEW are both needed").exit(),
    };
    match run(command) {
        Ok(code) => code,
        Err(error) => {
            // Nothing sensible is left to do if standard error is gone.
            let _ = writeln!(io::stderr(), "argbreak: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(command: Command) -> Result<ExitCode, String> {
    if let Some((wanted, source)) = match &command {
        Command::Diff(args) => Some((&args.probe, &args.new)),
        Command::Scan(args) => Some((&args.probe, &args.new)),
        Command::Check(args) => Some((&args.probe, &args.program)),
        Command::Installed(_) | Command::Snapshot(_) | Command::Parse(_) => None,
    } && wanted.probe
        && is_snapshot(source)
    {
        return Err(format!("--probe has to start the new version, but {source} is a snapshot"));
    }
    match command {
        Command::Diff(args) => {
            keep_inputs(&args.output.report, &[args.old.as_ref(), args.new.as_ref()], &[])?;
            let (old, new) = both(&args.old, &args.new, &args.versions, &args.crawl)?;
            let mut report = diff::compare(&old, &new);
            probe(&args.probe, &args.new, &args.crawl, (&old, &new), &mut report, None)?;
            finish(&report, None, (&old, &new), &args.output, &args.crawl)
        }
        Command::Scan(args) => {
            keep_inputs(&args.output.report, &[args.old.as_ref(), args.new.as_ref()], &args.paths)?;
            let (old, new) = both(&args.old, &args.new, &args.versions, &args.crawl)?;
            let mut report = diff::compare(&old, &new);
            let mut found = scan::scan(&old, &new, &report, &args.paths, args.name.as_deref())?;
            let tools = (&old, &new);
            probe(&args.probe, &args.new, &args.crawl, tools, &mut report, Some(&mut found))?;
            finish(&report, Some(&found), (&old, &new), &args.output, &args.crawl)
        }
        Command::Installed(args) => check_installed(&args),
        Command::Snapshot(args) => {
            let mut interface = read(&args.program, &args.crawl)?;
            state_version(&mut interface, args.release.as_deref());
            match &args.output {
                Some(path) => snapshot::save(path, &interface)?,
                None => print(&snapshot::to_json(&interface)?)?,
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Check(args) => {
            keep_inputs(&args.output.report, &[&args.snapshot, args.program.as_ref()], &[])?;
            let old = snapshot::load(&args.snapshot)?;
            let mut new = read(&args.program, &args.crawl)?;
            state_version(&mut new, args.release.as_deref());
            let mut report = diff::compare(&old, &new);
            probe(&args.probe, &args.program, &args.crawl, (&old, &new), &mut report, None)?;
            if args.update {
                snapshot::save(&args.snapshot, &new)?;
            }
            let code = finish(&report, None, (&old, &new), &args.output, &args.crawl)?;
            Ok(if args.update { ExitCode::SUCCESS } else { code })
        }
        Command::Parse(args) => {
            let raw = match &args.file {
                Some(path) => {
                    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?
                }
                None => {
                    let mut raw = Vec::new();
                    io::stdin().read_to_end(&mut raw).map_err(|e| e.to_string())?;
                    raw
                }
            };
            let help = HelpText::new(&String::from_utf8_lossy(&raw));
            let context = Context { program: &args.name, path: &[] };
            let page = parse::parse(&help, context);
            print(&format!("{page:#?}\n"))?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// Compares every installed program that has a new version. One that fails does
/// not stop the others.
fn check_installed(args: &InstalledArgs) -> Result<ExitCode, String> {
    // A wrong option is an error of its own, not one of every program.
    let options = options(&args.crawl)?;
    if args.new.is_empty() && (args.probe.probe || !args.output.report.is_empty()) {
        return Err("--probe and --report need a new version, name it with --new".into());
    }
    let plan = installed::plan(&args.paths, &args.new)?;
    for (used, new) in &plan.ready {
        let reports = reports_for(&used.name, &args.output.report);
        keep_inputs(&reports, &[&used.installed, new], &args.paths)?;
    }
    let mut failed = false;
    let mut programs: Vec<Checked> = Vec::new();
    for (used, new) in plan.ready {
        let outcome = match update(&used, &new, args, &options) {
            Ok((report, scan)) => {
                failed |= reaches(args.output.fail_on, &report, Some(&scan));
                Outcome::Compared { report: Box::new(report), scan }
            }
            Err(error) => Outcome::Failed { error },
        };
        programs.push(Checked { used, new: Some(new), outcome });
    }
    let stuck = plan.stuck.into_iter();
    programs.extend(stuck.map(|(used, error)| Checked {
        used,
        new: None,
        outcome: Outcome::Failed { error },
    }));
    programs.sort_by(|a, b| a.used.name.cmp(&b.used.name));
    let text = match args.output.format() {
        Format::Text => render::installed::text(&programs, &plan.without_new, args.output.style()),
        Format::Markdown => render::installed::markdown(&programs, &plan.without_new, &Places::here()),
        Format::Json => render::installed::json(&programs, &plan.without_new)?,
    };
    print(&text)?;
    let missing = programs.iter().any(|p| matches!(p.outcome, Outcome::Failed { .. }));
    Ok(ExitCode::from(if failed { 1 } else { u8::from(missing) * 2 }))
}

/// What the update of one program does to the scripts.
fn update(
    used: &installed::Used,
    new: &Path,
    args: &InstalledArgs,
    options: &crawl::Options,
) -> Result<(Report, ScanReport), String> {
    let (from, to) = (Target::file(&used.name, &used.installed), Target::file(&used.name, new));
    let (old, new) = at_once(|| start(&from, options), || start(&to, options))?;
    let mut report = diff::compare(&old, &new);
    let mut found = scan::scan(&old, &new, &report, &args.paths, Some(&used.name))?;
    if args.probe.probe {
        probe::probe(&to, options, (&old, &new), &mut report, Some(&mut found))?;
    }
    let reports = reports_for(&used.name, &args.output.report);
    write_reports(&reports, &report, Some(&found), (&old, &new), &args.crawl)?;
    Ok((report, found))
}

/// One file for each program: `update.html` becomes `update-gh.html`.
fn reports_for(name: &str, reports: &[ReportFile]) -> Vec<ReportFile> {
    let named = |report: &ReportFile| {
        let stem = report.path.file_stem().unwrap_or_default().to_string_lossy();
        let ending = report.path.extension().unwrap_or_default().to_string_lossy();
        let path = report.path.with_file_name(format!("{stem}-{name}.{ending}"));
        ReportFile { path, format: report.format }
    };
    reports.iter().map(named).collect()
}

/// Reads both versions at the same time.
fn both(
    old: &str,
    new: &str,
    versions: &VersionArgs,
    args: &CrawlArgs,
) -> Result<(Interface, Interface), String> {
    let (mut old, mut new) = at_once(|| read(old, args), || read(new, args))?;
    state_version(&mut old, versions.old_version.as_deref());
    state_version(&mut new, versions.new_version.as_deref());
    Ok((old, new))
}

fn at_once<T: Send>(
    old: impl FnOnce() -> Result<T, String> + Send,
    new: impl FnOnce() -> Result<T, String>,
) -> Result<(T, T), String> {
    std::thread::scope(|scope| {
        let old = scope.spawn(old);
        let new = new();
        let old = old.join().map_err(|_| "reading the old version failed".to_owned())?;
        Ok((old?, new?))
    })
}

fn state_version(tool: &mut Interface, version: Option<&str>) {
    if let Some(version) = version {
        tool.version = Some(version.trim().to_owned());
    }
}

fn is_snapshot(source: &str) -> bool {
    Path::new(source).extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

/// Loads a snapshot file, or runs a program.
fn read(source: &str, args: &CrawlArgs) -> Result<Interface, String> {
    if is_snapshot(source) {
        return snapshot::load(Path::new(source));
    }
    start(&Target::parse(source)?, &options(args)?)
}

fn start(target: &Target, options: &crawl::Options) -> Result<Interface, String> {
    let crawled = crawl::crawl(target, options).map_err(|e| e.to_string())?;
    for warning in &crawled.warnings {
        let _ = writeln!(io::stderr(), "argbreak: warning: {warning}");
    }
    Ok(crawled.interface)
}

/// Asks the new version itself, if that is wanted.
fn probe(
    wanted: &ProbeArgs,
    source: &str,
    args: &CrawlArgs,
    tools: (&Interface, &Interface),
    report: &mut Report,
    scan: Option<&mut ScanReport>,
) -> Result<(), String> {
    if wanted.probe {
        probe::probe(&Target::parse(source)?, &options(args)?, tools, report, scan)?;
    }
    Ok(())
}

fn options(args: &CrawlArgs) -> Result<crawl::Options, String> {
    Ok(crawl::Options {
        ask: if args.help_command { Ask::Command } else { Ask::Flag(help_flag(&args.help_flag)?) },
        limits: Limits { timeout: Duration::from_secs(args.timeout), ..crawl::Options::default().limits },
        max_depth: args.max_depth,
        max_commands: args.max_commands,
        jobs: args.jobs.unwrap_or(crawl::Options::default().jobs).clamp(1, 64),
        skip: args.skip.clone(),
        workdir: args.workdir.clone(),
    })
}

/// Accepts only flags that ask for help, so that a typo cannot start real work.
fn help_flag(flag: &str) -> Result<Vec<String>, String> {
    let mut words = flag.split_whitespace();
    let first = words.next().unwrap_or_default();
    let name = first.trim_start_matches(['-', '/']).to_ascii_lowercase();
    let asks = first.starts_with(['-', '/'])
        && matches!(name.as_str(), "h" | "?" | "help" | "help-all" | "helpfull" | "usage");
    // curl: `--help all`
    let topic = words.next().is_none_or(|w| matches!(w, "all" | "full"));
    if asks && topic && words.next().is_none() {
        Ok(flag.split_whitespace().map(str::to_owned).collect())
    } else {
        Err(format!(
            "`{flag}` is not a help flag; use --help, -h, -help, -?, --help-all, --helpfull, --usage or \"--help all\""
        ))
    }
}

fn finish(
    report: &Report,
    scan: Option<&ScanReport>,
    tools: (&Interface, &Interface),
    args: &OutputArgs,
    crawl: &CrawlArgs,
) -> Result<ExitCode, String> {
    let text = match args.format() {
        Format::Text => render::text::render(report, scan, args.style()),
        Format::Markdown => render::markdown::render(report, scan, args.style()),
        Format::Json => render::json(report, scan)?,
    };
    print(&text)?;
    write_reports(&args.report, report, scan, tools, crawl)?;
    Ok(ExitCode::from(u8::from(reaches(args.fail_on, report, scan))))
}

fn write_reports(
    files: &[ReportFile],
    report: &Report,
    scan: Option<&ScanReport>,
    (old, new): (&Interface, &Interface),
    crawl: &CrawlArgs,
) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    let help = if crawl.help_command {
        HelpCall::Command
    } else {
        HelpCall::Flag(crawl.help_flag.split_whitespace().map(str::to_owned).collect())
    };
    let places = Places::here();
    let input = page::Input { report, scan, old, new, help: &help, places: &places };
    for file in files {
        std::fs::write(&file.path, page::render(file.format, input))
            .map_err(|e| format!("cannot write {}: {e}", file.path.display()))?;
    }
    Ok(())
}

/// Whether the result counts as a failure.
fn reaches(fail_on: FailOn, report: &Report, scan: Option<&ScanReport>) -> bool {
    // With scripts at hand, only what they use counts.
    let has = |severity| match scan {
        Some(scan) => scan.hits.iter().any(|h| h.finding.severity == severity),
        None => report.count(severity) > 0,
    };
    let unclear = || report.has_doubts() || scan.is_some_and(|s| !s.unresolved.is_empty());
    match fail_on {
        FailOn::Never => false,
        FailOn::Breaking => has(Severity::Breaking),
        FailOn::Risky => has(Severity::Breaking) || has(Severity::Risky),
        FailOn::Uncertain => has(Severity::Breaking) || has(Severity::Risky) || unclear(),
    }
}

impl OutputArgs {
    fn format(&self) -> Format {
        if self.json { Format::Json } else { self.format }
    }

    fn style(&self) -> Style {
        Style {
            color: use_color(self.color),
            width: terminal_size::terminal_size().map_or(100, |(width, _)| usize::from(width.0)),
            all: self.all,
        }
    }
}

fn use_color(when: When) -> bool {
    match when {
        When::Always => true,
        When::Never => false,
        When::Auto => {
            let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
            io::stdout().is_terminal()
                && !set("NO_COLOR")
                && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
        }
    }
}

/// Prints to standard output. A closed pipe, as in `argbreak ... | head`, is fine.
fn print(text: &str) -> Result<(), String> {
    match io::stdout().write_all(text.as_bytes()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(format!("cannot write the result: {e}")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn only_help_flags_are_passed_on() {
        for ok in ["--help", "-h", "-help", "/?", "--helpfull", "--help all"] {
            assert!(help_flag(ok).is_ok(), "{ok}");
        }
        for bad in ["--delete", "help", "-x", "", "--help; rm", "--help x", "--help all x"] {
            assert!(help_flag(bad).is_err(), "{bad}");
        }
    }
}
