//! A stand-in for real programs in the tests: `fakecli DIR [SUB]... --help`.
//!
//! Prints `DIR/sub-sub.txt` (`DIR/root.txt` for the program itself). If the file
//! starts with `!`, it does what the first line says instead of printing help.
//!
//! A copy of it called `tool` takes no `DIR`, if there is a `tool.pages` beside it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;
use std::path::Path;
use std::time::Duration;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--linger") {
        linger(&args[1]);
        return;
    }
    let own = std::env::current_exe().unwrap();
    let name = own.file_name().unwrap().to_string_lossy().into_owned();
    let pages = own.with_file_name(format!("{}.pages", name.trim_end_matches(std::env::consts::EXE_SUFFIX)));
    let dir = if pages.is_dir() { pages.to_string_lossy().into_owned() } else { args.remove(0) };
    if let Ok(rules) = std::fs::read_to_string(Path::new(&dir).join("parser.txt")) {
        parser(&dir, &args, &rules);
        return;
    }
    if args.first().is_some_and(|a| a == "help") {
        args.remove(0);
    } else if args.last().is_some_and(|a| a == "--help" || a == "-h") {
        args.pop();
    } else {
        eprintln!("called without a help flag: {args:?}");
        std::process::exit(3);
    }
    let name = if args.is_empty() { "root".to_owned() } else { args.join("-") };
    let page = std::fs::read_to_string(Path::new(&dir).join(format!("{name}.txt")));
    let Ok(page) = page else {
        eprintln!("error: unknown command");
        std::process::exit(2);
    };
    match page.lines().next().unwrap_or_default() {
        "!hang" => std::thread::sleep(Duration::from_secs(60)),
        "!family" => family(&dir),
        "!alone" => {
            leave_number(&dir);
            std::thread::sleep(Duration::from_secs(60));
        }
        // Hangs only without the user's environment, as `--probe` starts it.
        "!family-sealed" if std::env::var_os("CARGO_MANIFEST_DIR").is_none() => family(&dir),
        "!family-sealed" => print!("{}", page.trim_start_matches("!family-sealed\n")),
        "!spam" => {
            let line = [b'x'; 4096];
            while std::io::stdout().write_all(&line).is_ok() {}
        }
        "!stderr" => eprint!("{}", page.trim_start_matches("!stderr\n")),
        "!write" => {
            std::fs::write("leftover", "x").unwrap();
            print!("{}", page.trim_start_matches("!write\n"));
        }
        "!env" => {
            for (name, value) in std::env::vars_os() {
                println!("{}={}", name.to_string_lossy(), value.to_string_lossy());
            }
            std::process::exit(7);
        }
        "!cwd" => {
            let here = std::env::current_dir().unwrap();
            print!("{}", page.trim_start_matches("!cwd\n").replace("HERE", &here.to_string_lossy()));
        }
        _ => print!("{page}"),
    }
}

/// Reads arguments like a real program, by the rules in `parser.txt`: the style
/// in the first line, then one accepted option per line, with ` VALUE` or
/// ` a|b` behind it if it takes one. `effect --x` marks one that acts at once.
///
/// - `strict`: reads everything, then prints help (cobra, click)
/// - `eager`: prints help where it meets the flag (clap, optparse)
/// - `lenient`: like `eager`, but ignores unknown options (argparse)
/// - `deaf`: prints help whatever else is there (npm)
/// - `prefix`: like `strict`, and accepts shortened options (GNU)
fn parser(dir: &str, args: &[String], rules: &str) {
    let log = Path::new(dir).join("calls.log");
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
    log.write_all(format!("{}\n", args.join(" ")).as_bytes()).unwrap();
    let style = rules.lines().next().unwrap();
    let options: Vec<(bool, &str, Option<&str>)> = rules
        .lines()
        .skip(1)
        .map(|rule| {
            let (effect, rule) = rule.strip_prefix("effect ").map_or((false, rule), |r| (true, r));
            let (name, value) = rule.split_once(' ').map_or((rule, None), |(n, v)| (n, Some(v)));
            (effect, name, value)
        })
        .collect();
    let fail = |text: String| -> ! {
        eprintln!("error: {text}");
        std::process::exit(2);
    };
    let mut help = args.iter().any(|a| a == "--help") && style == "deaf";
    let mut command = Vec::new();
    let mut words = args.iter();
    while let (Some(word), false) = (words.next(), help && matches!(style, "eager" | "lenient" | "deaf")) {
        if word == "--help" {
            help = true;
            continue;
        }
        let Some(typed) = word.strip_prefix('-').map(|_| word.split('=').next().unwrap()) else {
            command.push(word.clone());
            continue;
        };
        let attached = word.split_once('=').map(|(_, v)| v.to_owned());
        let fits = |name: &str| name == typed || (style == "prefix" && name.starts_with(typed));
        let Some((effect, name, value)) = options.iter().find(|o| fits(o.1)) else {
            if style == "lenient" {
                continue;
            }
            fail(format!("unknown option '{typed}'"));
        };
        if *effect {
            std::fs::write("effect", "x").unwrap();
        }
        let given = match (value, attached) {
            (None, Some(_)) => fail(format!("option {name} takes no value")),
            (None, None) => continue,
            (Some(_), Some(given)) => given,
            (Some(_), None) => match words.next() {
                // Argparse does not take an option for a value.
                Some(next) if style != "lenient" || !next.starts_with('-') => next.clone(),
                _ => fail(format!("option {name} expects a value")),
            },
        };
        let allowed = value.unwrap();
        if allowed != "VALUE" && !allowed.split('|').any(|v| v == given) {
            fail(format!("invalid value '{given}' for {name}"));
        }
    }
    if !help {
        std::fs::write(Path::new(dir).join("WORKED"), args.join(" ")).unwrap();
        println!("real work done");
        return;
    }
    let name = if command.is_empty() { "root".to_owned() } else { command.join("-") };
    let page = |name: &str| std::fs::read_to_string(Path::new(dir).join(format!("{name}.txt")));
    // `default.txt` is the page of the command that runs for unknown names.
    match page(&name).or_else(|_| page("default")) {
        Ok(page) => print!("{page}"),
        Err(_) => fail(format!("unknown command '{}'", command.join(" "))),
    }
}

/// Hangs together with a child process. Both leave their number in `dir`, so
/// that a test can see whether they are still there.
fn family(dir: &str) {
    // A file in the temporary directory, which has to go all the same.
    std::fs::write("here", "x").unwrap();
    leave_number(dir);
    let mut child =
        std::process::Command::new(std::env::current_exe().unwrap()).args(["--linger", dir]).spawn().unwrap();
    child.wait().unwrap();
}

fn linger(dir: &str) {
    leave_number(dir);
    std::thread::sleep(Duration::from_secs(60));
}

fn leave_number(dir: &str) {
    let id = std::process::id();
    std::fs::write(Path::new(dir).join(format!("pid-{id}")), "").unwrap();
}
