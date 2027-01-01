//! A stand-in for real programs in the tests: `fakecli DIR [SUB]... --help`.
//!
//! Prints `DIR/sub-sub.txt` (`DIR/root.txt` for the program itself). If the file
//! starts with `!`, it does what the first line says instead of printing help.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;
use std::path::Path;
use std::time::Duration;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.remove(0);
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
