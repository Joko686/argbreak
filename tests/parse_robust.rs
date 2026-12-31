//! Help text is untrusted input. Damaged pages must neither crash nor stall a
//! parser, and the time to read a page must grow with its size, not its square.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

use argbreak::parse::text::HelpText;
use argbreak::parse::{self, Context};

/// Every fixture page, in a fixed order.
fn pages() -> Vec<String> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut files = Vec::new();
    for dir in std::fs::read_dir(root).unwrap() {
        files.extend(std::fs::read_dir(dir.unwrap().path()).unwrap().map(|f| f.unwrap().path()));
    }
    files.retain(|f| f.extension().is_some_and(|e| e == "txt"));
    files.sort();
    assert!(files.len() > 20);
    files.iter().map(|f| std::fs::read_to_string(f).unwrap()).collect()
}

/// xorshift64, so that a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % limit.max(1) as u64).unwrap()
    }
}

const BITS: &[&str] = &[
    "[",
    "]",
    "(",
    ")",
    "<",
    ">",
    "{",
    "}",
    "-",
    "--",
    "=",
    ",",
    "|",
    "/",
    "...",
    "…",
    " ",
    "  ",
    "\n",
    "\t",
    ":",
    "`",
    "'",
    "\"",
    "*",
    "é",
    "漢",
    "\u{1b}[",
    "\u{8}",
    "│",
    "╭─ ",
    "Options:",
    "usage: ",
    "default: ",
    "[aliases: ",
    "[-a|",
    "--[no-]x",
    "{a,b} ...",
];

fn damage(page: &str, random: &mut Random) -> String {
    let mut lines: Vec<String> = page.lines().map(str::to_owned).collect();
    for _ in 0..=random.below(8) {
        if lines.is_empty() {
            break;
        }
        let at = random.below(lines.len());
        match random.below(5) {
            0 => {
                lines.remove(at);
            }
            1 => lines.insert(at, lines[random.below(lines.len())].clone()),
            2 => lines[at] = lines[at].trim_start().to_owned(),
            3 => {
                // Cut the line at a random character.
                let keep = random.below(lines[at].chars().count() + 1);
                lines[at] = lines[at].chars().take(keep).collect();
            }
            _ => {
                let mut chars: Vec<char> = lines[at].chars().collect();
                let place = random.below(chars.len() + 1);
                let bit = BITS[random.below(BITS.len())];
                chars.splice(place..place, bit.chars());
                lines[at] = chars.into_iter().collect();
            }
        }
    }
    lines.join("\n")
}

/// Runs every parser, not only the one that would be chosen.
fn read_all(raw: &str) {
    let help = HelpText::new(raw);
    let path = ["run".to_owned()];
    let context = Context { program: "gizmo", path: &path };
    for parser in parse::parsers() {
        parser.confidence(&help);
        parser.parse(&help, context);
    }
    parse::parse(&help, context);
}

#[test]
fn damaged_pages_neither_crash_nor_stall() {
    let pages = pages();
    let mut random = Random(0x5eed_1234_abcd_0001);
    let start = Instant::now();
    for round in 0..ROUNDS {
        let page = &pages[round % pages.len()];
        let damaged = damage(page, &mut random);
        let begin = Instant::now();
        read_all(&damaged);
        assert!(begin.elapsed() < Duration::from_secs(2), "slow on:\n{damaged}");
        // A slow machine stops early instead of failing.
        if start.elapsed() > Duration::from_secs(10) {
            break;
        }
    }
}

const ROUNDS: usize = 6000;

/// `unit` repeated to one megabyte.
fn large(head: &str, unit: impl Fn(usize) -> String) -> String {
    let mut page = String::from(head);
    let mut n = 0;
    while page.len() < std::env::var("KB").map_or(1 << 20, |k| k.parse::<usize>().unwrap() * 1024) {
        page.push_str(&unit(n));
        n += 1;
    }
    page
}

#[test]
fn a_page_of_one_megabyte_is_read_in_linear_time() {
    let head = "Usage: gizmo [OPTIONS]\n\nOptions:\n";
    // Lines that make the clap and the cobra parser take the page.
    let clap = format!("{head}  -h, --help  Print help\n");
    let cobra = format!("Use \"gizmo x\" for more information.\n{head}");
    let shapes: Vec<(&str, String)> = vec![
        ("cobra", large(&cobra, |n| format!("      --f{n} --g{n}   Text\n"))),
        ("flags", large(head, |n| format!("      --flag-{n} <V>  Text {n}\n"))),
        ("commands", large("Usage: gizmo <command>\n\nCommands:\n", |n| format!("  cmd{n}  Text\n"))),
        ("mentions", large(head, |n| format!("  Also see --other-{n} and `git log --x`.\n"))),
        ("titles", large("", |n| format!("Group {n}:\n-x\n"))),
        ("wrapped", large(head, |_| "                 more text [default: 1]\n".to_owned())),
        ("one long line", large(head, |_| "--a [".to_owned())),
        ("open brackets", large(head, |_| "[".to_owned())),
        ("spellings", large(head, |n| format!("--a{n} b, "))),
        ("alias notes", large(&format!("{clap}  --x  "), |n| format!("[aliases: y{n}] "))),
        (
            "positionals",
            large("usage: gizmo a b c\n\npositional arguments:\n", |n| format!("  p{n}  Text\n")),
        ),
        ("long usage", large("usage: gizmo", |n| format!(" p{n} ..."))),
        ("usage forms", large("Usage:\n", |n| format!("  gizmo --f{n} <X>\n"))),
        (
            "argparse",
            large("usage: gizmo COMMAND ...\n\npositional arguments:\n  COMMAND\n", |n| {
                format!("    c{n}  Text\n")
            }),
        ),
        (
            "box",
            large("Usage: gizmo [OPTIONS]\n\n╭─ Options ─╮\n", |n| {
                format!("│ --b{n}  <int>  Text │\n")
            }),
        ),
        ("npm", large(head, |n| format!("[--n{n}|--no-n{n}]\n"))),
        ("quotes", large(head, |_| "  it's 'a b' `".to_owned())),
    ];
    let mut slow = Vec::new();
    for (name, page) in shapes {
        let start = Instant::now();
        let help = HelpText::new(&page);
        let context = Context { program: "gizmo", path: &[] };
        parse::parse(&help, context);
        let time = start.elapsed();
        eprintln!("{name}: {time:?}");
        // Quadratic work on a megabyte takes minutes. The limit leaves room for
        // a debug build on a slow machine.
        if time > Duration::from_secs(20) {
            slow.push((name, time));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}
