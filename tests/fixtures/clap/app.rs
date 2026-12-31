//! Fixture program. Its help pages are committed next to it, see README.md.

use clap::builder::PossibleValue;
use clap::{Arg, ArgAction, Command};

fn main() {
    Command::new("gizmo")
        .version("1.9.0")
        .about("Manage gizmos")
        .help_template("{name} {version}\n{about}\n\n{usage-heading} {usage}\n\n{all-args}")
        .subcommand_required(true)
        .arg(Arg::new("verbose").short('v').long("verbose").action(ArgAction::Count).global(true).help("Say more"))
        .subcommand(
            Command::new("init")
                .about("Create a project")
                .visible_alias("new")
                .visible_short_flag_alias('N')
                .arg(Arg::new("name").value_name("NAME").required(true).help("Project name"))
                .arg(
                    Arg::new("template")
                        .short('t')
                        .long("template")
                        .value_name("KIND")
                        .default_value("bin")
                        .env("GIZMO_TEMPLATE")
                        .value_parser([
                            PossibleValue::new("bin").help("A program"),
                            PossibleValue::new("lib").help("A library"),
                        ])
                        .help("What to create")
                        .long_help("What to create.\n\nThe choice decides which files are written."),
                ),
        )
        .subcommand(
            Command::new("run")
                .about("Run a project")
                .arg(Arg::new("name").long("name").value_name("NAME").required(true).help("Which project"))
                .arg(
                    Arg::new("jobs")
                        .short('j')
                        .long("jobs")
                        .value_name("N")
                        .default_value("4")
                        .visible_alias("parallel")
                        .visible_short_alias('p')
                        .help("Parallel jobs"),
                )
                .arg(
                    Arg::new("mode")
                        .long("mode")
                        .value_name("MODE")
                        .value_parser(["fast", "safe", "paranoid"])
                        .default_value("safe")
                        .help("Which checks to run")
                        .long_help("Which checks to run.\n\nMore checks take more time."),
                )
                .arg(Arg::new("color").long("color").value_name("WHEN").num_args(0..=1).require_equals(true).help("Use colours"))
                .arg(Arg::new("tag").long("tag").value_name("TAG").action(ArgAction::Append).help("Add a tag"))
                .arg(Arg::new("header").long("header").value_names(["KEY", "VALUE"]).help("Send a header"))
                .next_help_heading("Network Settings")
                .arg(Arg::new("retries").long("retries").value_name("N").env("GIZMO_RETRIES").help("Retry this often"))
                .arg(Arg::new("offline").long("offline").action(ArgAction::SetTrue).help("Do not connect"))
                .next_help_heading(None)
                .arg(Arg::new("script").value_name("SCRIPT").required(true).help("Script to run"))
                .arg(Arg::new("args").value_name("ARGS").num_args(0..).last(true).help("Passed to the script")),
        )
        .get_matches();
}
