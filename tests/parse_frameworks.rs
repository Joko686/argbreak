//! Each framework fixture in `tests/fixtures` against the model expected from it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use argbreak::model::{Arg, Dialect, Flag, Takes};
use argbreak::parse::text::HelpText;
use argbreak::parse::{self, Context, Page};

fn page(raw: &str, path: &[&str]) -> Page {
    let path: Vec<String> = path.iter().map(|p| (*p).to_owned()).collect();
    parse::parse(&HelpText::new(raw), Context { program: "gizmo", path: &path })
}

/// A flag as one line: names, value, then what else is known.
fn flag(flag: &Flag) -> String {
    let mut text = flag.names.join(" ");
    let value = flag.value_name.as_deref().unwrap_or_default();
    match flag.takes {
        Takes::Nothing => {}
        Takes::Value => text += &format!(" <{value}>"),
        Takes::OptionalValue => text += &format!(" [{value}]"),
    }
    if let Some(default) = &flag.default {
        text += &format!(" ={default}");
    }
    if !flag.choices.is_empty() {
        text += &format!(" {{{}}}", flag.choices.join("|"));
    }
    for (set, word) in [
        (flag.required, " required"),
        (flag.repeatable, " repeat"),
        (flag.deprecated, " deprecated"),
        (flag.global, " global"),
    ] {
        if set {
            text += word;
        }
    }
    text
}

fn arg(arg: &Arg) -> String {
    let mut text = if arg.required { format!("<{}>", arg.name) } else { format!("[{}]", arg.name) };
    if arg.repeatable {
        text += "...";
    }
    if !arg.choices.is_empty() {
        text += &format!(" {{{}}}", arg.choices.join("|"));
    }
    text
}

/// Flags, arguments, commands (with aliases) and lines in doubt.
#[track_caller]
fn check(page: &Page, flags: &[&str], args: &[&str], commands: &[&str], doubts: &[u32]) {
    assert_eq!(page.flags.iter().map(flag).collect::<Vec<_>>(), flags);
    assert_eq!(page.args.iter().map(arg).collect::<Vec<_>>(), args);
    let names: Vec<String> = page
        .subcommands
        .iter()
        .map(|c| std::iter::once(&c.name).chain(&c.aliases).cloned().collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(names, commands);
    assert_eq!(page.uncertain.iter().map(|u| u.line).collect::<Vec<_>>(), doubts, "{:?}", page.uncertain);
}

#[test]
fn clap_short_and_long_help_give_the_same_interface() {
    let pairs: [(&str, &str, &[&str]); 3] = [
        (include_str!("fixtures/clap/root-short.txt"), include_str!("fixtures/clap/root-long.txt"), &[]),
        (
            include_str!("fixtures/clap/init-short.txt"),
            include_str!("fixtures/clap/init-long.txt"),
            &["init"],
        ),
        (include_str!("fixtures/clap/run-short.txt"), include_str!("fixtures/clap/run-long.txt"), &["run"]),
    ];
    for (short, long, path) in pairs {
        let (short, mut long) = (page(short, path), page(long, path));
        assert_eq!((short.dialect, long.dialect), (Dialect::Clap, Dialect::Clap));
        for (flag, other) in long.flags.iter_mut().zip(&short.flags) {
            flag.description.clone_from(&other.description);
        }
        assert_eq!(short.flags, long.flags);
        assert_eq!(short.args, long.args);
        assert_eq!(short.subcommands, long.subcommands);
    }
}

#[test]
fn clap_root() {
    let root = page(include_str!("fixtures/clap/root-long.txt"), &[]);
    assert_eq!(root.version.as_deref(), Some("1.9.0"));
    assert_eq!(root.summary, "Manage gizmos");
    check(
        &root,
        &["-v --verbose repeat", "-h --help", "-V --version"],
        &[],
        &["init -N new", "run", "help"],
        &[],
    );
    assert_eq!(root.subcommands[0].summary, "Create a project");
}

#[test]
fn clap_commands() {
    check(
        &page(include_str!("fixtures/clap/init-long.txt"), &["init"]),
        &["-t --template <KIND> =bin {bin|lib}", "-v --verbose repeat", "-h --help"],
        &["<NAME>"],
        &[],
        &[],
    );
    check(
        &page(include_str!("fixtures/clap/run-short.txt"), &["run"]),
        &[
            "--name <NAME> required",
            "-v --verbose repeat",
            "-j --jobs -p --parallel <N> =4",
            "--mode <MODE> =safe {fast|safe|paranoid}",
            "--color [WHEN]",
            "--tag <TAG>",
            "--header <KEY>",
            "-h --help",
            "--retries <N>",
            "--offline",
        ],
        &["<SCRIPT>", "[ARGS]..."],
        &[],
        &[],
    );
}

#[test]
fn clap_older_alias_notes() {
    let raw = "Usage: gizmo [OPTIONS]\n\nOptions:\n  \
               -j, --jobs <N>  Jobs [aliases: parallel] [short aliases: p, P]\n  -h, --help  Print help\n";
    let read = page(raw, &[]);
    check(&read, &["-j --jobs --parallel -p -P <N>", "-h --help"], &[], &[], &[]);
    assert_eq!(read.flags[0].description, "Jobs");
}

#[test]
fn cobra_default_template() {
    let root = page(include_str!("fixtures/cobra/root.txt"), &[]);
    assert_eq!(root.dialect, Dialect::Cobra);
    check(
        &root,
        &["--config <string> =gizmo.toml", "-h --help", "-v --verbose repeat", "--version"],
        &[],
        &["init", "run", "completion", "help"],
        &[],
    );
    let run = page(include_str!("fixtures/cobra/run.txt"), &["run"]);
    assert_eq!(run.aliases, ["start", "r"]);
    check(
        &run,
        &[
            "--color [string] =auto",
            "--header <stringArray> repeat",
            "-h --help",
            "-j --jobs <int> =4",
            "--name <string> required",
            "--ratio <float> =0.5",
            "--tag <strings> =[a,b] repeat",
            "--timeout <duration> =30s",
            "--old <string> deprecated",
            "--mode <string> =safe",
            "--config <string> =gizmo.toml global",
            "-v --verbose repeat global",
        ],
        &["<script>", "[args]..."],
        &[],
        &[],
    );
}

#[test]
fn cobra_as_gh_writes_it() {
    let read = page(include_str!("fixtures/cobra/gh.txt"), &["issue"]);
    assert_eq!(read.dialect, Dialect::Cobra);
    assert_eq!(read.aliases, ["issues"]);
    check(&read, &["-R --repo <[HOST/]OWNER/REPO>", "--help global"], &[], &["create", "list", "close"], &[]);
}

#[test]
fn cobra_as_kubectl_writes_it() {
    let read = page(include_str!("fixtures/cobra/kubectl.txt"), &["get"]);
    assert_eq!(read.dialect, Dialect::Cobra);
    check(
        &read,
        &["-A --all-namespaces =false", "--chunk-size <> =500", "-o --output <>", "-l --selector <>"],
        &["<TYPE>"],
        &[],
        &[],
    );
    let raw = "Options:\n    -f, --filename=[]:\n\tFiles to use.\n";
    check(&page(raw, &[]), &["-f --filename <> repeat"], &[], &[], &[]);
}

#[test]
fn cobra_as_docker_writes_it() {
    let read = page(include_str!("fixtures/cobra/docker.txt"), &[]);
    assert_eq!(read.dialect, Dialect::Cobra);
    check(
        &read,
        &[
            "--config <string> =/home/me/.gizmo global",
            "-c --context <string> global",
            "-D --debug global",
            "-H --host <list> repeat global",
            "-l --log-level <string> =info global",
        ],
        &[],
        &["run", "build", "buildx", "compose", "image"],
        &[],
    );
}

#[test]
fn cobra_backquoted_words_are_no_spellings() {
    // What gh prints for flags whose usage text quotes another flag.
    let raw = "USAGE\n  gizmo edit [flags]\n\nFLAGS\n  -f, --force --hostname   Force it\n      \
               --value --field      The value\n  -h, --hostname string    The host\n\nINHERITED FLAGS\n  --help   Show help for command\n";
    let read = page(raw, &["edit"]);
    check(&read, &["-f --force", "--value", "-h --hostname <string>", "--help global"], &[], &[], &[5, 6]);
}

#[test]
fn argparse_subcommands_and_groups() {
    let root = page(include_str!("fixtures/argparse/root.txt"), &[]);
    assert_eq!(root.dialect, Dialect::Argparse);
    check(
        &root,
        &["-h --help", "-V --version", "-v --verbose", "--config <FILE> =gizmo.toml"],
        &[],
        &["init", "run"],
        &[],
    );
    assert_eq!(root.subcommands[1].summary, "run a project");
    check(
        &page(include_str!("fixtures/argparse/bare.txt"), &[]),
        &["-h --help"],
        &["[files]..."],
        &["init", "run"],
        &[],
    );
    check(
        &page(include_str!("fixtures/argparse/init.txt"), &["init"]),
        &["-h --help", "--template <bin,lib> =bin {bin|lib}", "-f --force"],
        &["<name>"],
        &[],
        &[],
    );
}

#[test]
fn argparse_every_kind_of_flag() {
    let flags = [
        "-h --help",
        "--name <NAME> required",
        "-o --output --out-file <OUTPUT>",
        "--a-very-long-option-name <VALUE>",
        "--color --no-color",
        "--jobs <JOBS> =4",
        "--tag <TAG>",
        "--fast",
        "--safe",
        "-q --quiet",
        "--debug [AREA]",
        "--retries <RETRIES>",
        "--header <KEY>",
        "--host <HOST> repeat",
        "--exclude [EXCLUDE] repeat",
    ];
    // Python 3.13 writes the value once, older versions after every spelling.
    for raw in [include_str!("fixtures/argparse/run.txt"), include_str!("fixtures/argparse/run-3.13.txt")] {
        check(&page(raw, &["run"]), &flags, &["<script>", "[args]..."], &[], &[]);
    }
}

#[test]
fn argparse_a_single_choice_is_a_choice() {
    let help = "usage: tool [-h] [--style {red}] [--out FILE]\n\noptions:\n  \
                -h, --help     show this help message and exit\n  --style {red}  Look\n  --out FILE     Where\n";
    let page = page(help, &[]);
    let choices = |name: &str| page.flags.iter().find(|f| f.has(name)).unwrap().choices.clone();
    assert_eq!(choices("--style"), ["red"]);
    assert!(choices("--out").is_empty());
}

#[test]
fn argparse_named_subcommands_with_aliases() {
    let raw = "usage: gizmo [-h] COMMAND ...\n\npositional arguments:\n  COMMAND\n    \
               init (new)  create a project, with a text that is\n                \
               wrapped\n    run         run a project\n\noptions:\n  -h, --help  show this help message and exit\n";
    let read = page(raw, &[]);
    check(&read, &["-h --help"], &[], &["init new", "run"], &[]);
    assert_eq!(read.subcommands[0].summary, "create a project, with a text that is wrapped");
}

#[test]
fn argparse_choices_that_are_no_subcommands() {
    let raw = "usage: gizmo [-h] {red,blue}\n\npositional arguments:\n  {red,blue}  pick one\n\n\
               options:\n  -h, --help  show this help message and exit\n";
    check(&page(raw, &[]), &["-h --help"], &["<red,blue> {red|blue}"], &[], &[]);
}

#[test]
fn click_pages() {
    let root = page(include_str!("fixtures/click/root.txt"), &[]);
    assert_eq!(root.dialect, Dialect::Click);
    check(&root, &["--version", "-v --verbose", "--config <PATH>", "-h --help"], &[], &["init", "run"], &[]);
    check(
        &page(include_str!("fixtures/click/init.txt"), &["init"]),
        &["--template <bin|lib> =bin {bin|lib}", "--shout --no-shout", "-f --force", "-h --help"],
        &["<NAME>"],
        &[],
        &[],
    );
    check(
        &page(include_str!("fixtures/click/run.txt"), &["run"]),
        &[
            "--name <TEXT> required",
            "--jobs <INTEGER> =4 required",
            "--level <INTEGER> =1",
            "--tag <TEXT>",
            "--header <TEXT> repeat",
            "--a-very-long-option-name-that-needs-room <VALUE>",
            "--mode <fast|safe|paranoid> =safe {fast|safe|paranoid}",
            "--old deprecated",
            "-h --help",
        ],
        &["<SCRIPT>", "[ARGS]..."],
        &[],
        &[],
    );
}

#[test]
fn click_typer_boxes() {
    let root = page(include_str!("fixtures/click/typed-root.txt"), &[]);
    assert_eq!(root.dialect, Dialect::Click);
    check(
        &root,
        &["--verbose -v", "--install-completion", "--show-completion", "--help"],
        &[],
        &["init", "run"],
        &[],
    );
    assert!(root.flags[2].description.ends_with("copy it or customize the installation."));
    check(
        &page(include_str!("fixtures/click/typed-init.txt"), &["init"]),
        &["--template <bin|lib> =bin {bin|lib}", "--shout --no-shout =no-shout", "--help"],
        &["<name>"],
        &[],
        &[],
    );
    // The name of line 14 is cut off with `…`, so it is reported and not guessed.
    check(
        &page(include_str!("fixtures/click/typed-run.txt"), &["run"]),
        &["--name <str> required", "--jobs -j <int> =4", "--help", "--force"],
        &[],
        &[],
        &[14],
    );
}

#[test]
fn click_rich_click_boxes() {
    check(&page(include_str!("fixtures/click/rich-root.txt"), &[]), &["--help"], &[], &["init"], &[]);
    let square = include_str!("fixtures/click/rich-init.txt");
    // The corners of a terminal that can draw them round.
    let round = square.replace('┌', "╭").replace('┐', "╮").replace('└', "╰").replace('┘', "╯");
    for raw in [square.to_owned(), round] {
        check(
            &page(&raw, &["init"]),
            &[
                "--template <bin|lib> =bin {bin|lib}",
                "--shout --no-shout",
                "--jobs -j <INTEGER> =4 required",
                "--help",
            ],
            &["<NAME>"],
            &[],
            &[],
        );
    }
}

#[test]
fn click_wrapped_cells_that_are_not_text_are_reported() {
    let raw = "Usage: gizmo [OPTIONS]\n\n╭─ Options ──────────────╮\n\
               │ --mode  [fast|sa  Pick │\n\
               │         fe]            │\n\
               │ --help            Show this message and exit. │\n\
               ╰────────────────────────╯\n";
    let read = page(raw, &[]);
    assert_eq!(read.uncertain.iter().map(|u| u.line).collect::<Vec<_>>(), [4]);
}

#[test]
fn commander_pages() {
    let root = page(include_str!("fixtures/commander/root.txt"), &[]);
    assert_eq!(root.dialect, Dialect::Commander);
    check(
        &root,
        &["-V --version", "-v --verbose", "--config <file> =gizmo.toml", "-h --help"],
        &[],
        &["init new", "run", "help"],
        &[],
    );
    let init = page(include_str!("fixtures/commander/init.txt"), &["init"]);
    assert_eq!(init.aliases, ["new"]);
    check(
        &init,
        &[
            "-t --template <kind> =bin {bin|lib}",
            "--no-color",
            "-f --force",
            "-h --help",
            "-V --version global",
            "-v --verbose global",
            "--config <file> =gizmo.toml global",
        ],
        &["<name>", "[dir]"],
        &[],
        &[],
    );
    check(
        &page(include_str!("fixtures/commander/run.txt"), &["run"]),
        &[
            "--name <name>",
            "-j --jobs <n> =4",
            "--debug [area]",
            "--tag <tags> repeat",
            "--mode <mode> =safe {fast|safe|paranoid}",
            "--old deprecated",
            "-h --help",
            "-V --version global",
            "-v --verbose global",
            "--config <file> =gizmo.toml global",
        ],
        &["<script>", "[args]..."],
        &[],
        &[],
    );
}

#[test]
fn go_flag_page() {
    let read = page(include_str!("fixtures/goflag/root.txt"), &[]);
    assert_eq!(read.dialect, Dialect::GoFlag);
    check(
        &read,
        &[
            "-color =true",
            "-config <file>",
            "-count <int> =5",
            "-dry-run",
            "-name <string> =world",
            "-ratio <float> =0.5",
            "-tag <value>",
            "-timeout <duration> =30s",
            "-v",
        ],
        &[],
        &[],
        &[],
    );
}

#[test]
fn go_flag_with_one_flag_and_a_long_program_path_is_still_help() {
    let raw = "Usage of C:\\Users\\someone\\AppData\\Local\\Temp\\go-build1234567\\b001\\exe\\gizmo.exe:\n  -v\tsay more\n";
    let help = HelpText::new(raw);
    let read = parse::parse(&help, Context { program: "gizmo", path: &[] });
    assert_eq!(read.summary, "");
    assert!(parse::looks_like_help(&help, &read));
    check(&read, &["-v"], &[], &[], &[]);
}

#[test]
fn fang_indents_the_page_and_shows_no_values() {
    let raw = "\n  Builds gizmos.\n         \n  USAGE  \n         \n    gizmo [command] [--flags]  \n            \n  \
               EXAMPLES  \n            \n    # A trial:\n    gizmo build --snapshot\n            \n  COMMANDS  \n            \n    \
               build [--flags]                Builds it\n    check [settings files] [--flags]  Checks it\n    \
               help [command]                 Help about any command\n         \n  FLAGS  \n         \n    \
               -f --config     Load settings\n    -h --help       Help for gizmo\n";
    let read = page(raw, &[]);
    assert_eq!(read.dialect, Dialect::Fang);
    assert_eq!(read.summary, "Builds gizmos.");
    let commands: Vec<&str> = read.subcommands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(commands, ["build", "check", "help"]);
    assert_eq!(read.flags.iter().map(flag).collect::<Vec<_>>(), ["-f --config", "-h --help"]);
    assert!(read.uncertain.is_empty(), "{:?}", read.uncertain);
}

#[test]
fn a_value_on_the_next_line_belongs_to_its_flag() {
    // bpaf breaks the line when the list of values is long.
    let raw = "Usage: gizmo [--style=<plain|long>]\n\nAvailable options:\n        --style=\n    \
               <plain|long>  How it\n                  looks\n        --other=N  Number\n";
    let read = page(raw, &[]);
    assert_eq!(read.flags[0].choices, ["plain", "long"]);
    assert_eq!(read.flags[0].description, "How it looks");
    assert_eq!(read.flags.len(), 2);
}

#[test]
fn a_letter_listed_twice_stays_with_the_first_flag() {
    let raw = "Usage: gizmo [OPTIONS]\n\nOptions:\n  -S, --allow-sys  Allow\n  -S, --deny-sys  Deny\n  \
               -h, --help  Print help\n";
    let read = page(raw, &[]);
    check(&read, &["-S --allow-sys", "--deny-sys", "-h --help"], &[], &[], &[5]);
}

#[test]
fn values_that_need_an_equals_sign() {
    let clap =
        "Usage: gizmo\n\nOptions:\n  --a[=<X>]  x\n  --b=<X>  x\n  --c <X>  x\n  -h, --help  Print help\n";
    let attached = |raw: &str| page(raw, &[]).flags.iter().map(|f| f.attached).collect::<Vec<_>>();
    assert_eq!(attached(clap), [true, true, false, false]);
    // Elsewhere `--b=X` only shows one of two ways to write it.
    let gnu = "Usage: gizmo\n\nOptions:\n  --a[=X]  x\n  --b=X  x\n  --c [X]  x\n";
    assert_eq!(attached(gnu), [true, false, false]);
    let cobra = "Usage:\n  gizmo [flags]\n\nFlags:\n      --a string[=\"x\"]   x\n      --b string   x\n  \
                 -h, --help   help for gizmo\n";
    assert_eq!(attached(cobra), [true, false, false]);
}
