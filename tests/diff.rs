//! Compares small help pages and checks the verdict for every kind of change.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use Severity::{Breaking, Compatible, Risky};
use argbreak::diff::compare;
use argbreak::model::{Command, Dialect, Flag, Interface, Status, Takes};
use argbreak::parse::text::HelpText;
use argbreak::parse::{self, Context};
use argbreak::report::{Bump, DoubtKind, Finding, Kind, Report, Severity};

/// Builds an interface from `(path, usage arguments, flag rows)`.
fn tool(pages: &[(&str, &str, &str)]) -> Interface {
    let mut tool = Interface::new("gizmo");
    for (path, usage, rows) in pages {
        let words: Vec<String> = path.split_whitespace().map(str::to_owned).collect();
        let help = format!("About {path}.\n\nUsage: gizmo {path} {usage}\n\nOptions:\n{rows}\n");
        let page = parse::parse(&HelpText::new(&help), Context { program: "gizmo", path: &words });
        let command = Command {
            summary: page.summary,
            flags: page.flags,
            args: page.args,
            uncertain: page.uncertain,
            lines: page.lines,
            ..Command::default()
        };
        tool.commands.insert((*path).to_owned(), command);
    }
    tool
}

fn rows(old: &str, new: &str) -> Vec<Finding> {
    compare(&tool(&[("", "", old)]), &tool(&[("", "", new)])).findings
}

fn usage(old: &str, new: &str) -> Vec<Finding> {
    compare(&tool(&[("", old, "")]), &tool(&[("", new, "")])).findings
}

fn brief(findings: &[Finding]) -> Vec<(Severity, Kind, &str, &str)> {
    findings.iter().map(|f| (f.severity, f.kind, f.subject.as_str(), f.message.as_str())).collect()
}

#[test]
fn every_change_to_a_flag() {
    let cases: &[(&str, &str, Severity, Kind, &str, &str)] = &[
        ("  --force  Do it", "", Breaking, Kind::FlagRemoved, "--force", "--force was removed"),
        ("", "  --force  Do it", Compatible, Kind::FlagAdded, "--force", "--force is new"),
        ("", "  --id <N>  Id [required]", Breaking, Kind::FlagAdded, "--id", "--id is new and required"),
        (
            "  --config <F>  Path to the settings",
            "  --settings <F>  Path to the settings",
            Breaking,
            Kind::FlagRenamed,
            "--config",
            "--config was renamed to --settings",
        ),
        (
            "  -c, --config <F>  Path to settings",
            "  -c, --settings <F>  Path to settings",
            Breaking,
            Kind::FlagRenamed,
            "--config",
            "--config was renamed to --settings",
        ),
        (
            "  -f, --force  Do it",
            "  --force  Do it",
            Breaking,
            Kind::FlagAliasRemoved,
            "-f",
            "-f was removed, --force does the same",
        ),
        (
            "  --force  Do it",
            "  -f, --force  Do it",
            Compatible,
            Kind::FlagAliasAdded,
            "-f",
            "-f is a new spelling of --force",
        ),
        (
            "  --old  Do it",
            "  --old  Do it (deprecated)",
            Risky,
            Kind::FlagDeprecated,
            "--old",
            "--old is now deprecated",
        ),
        (
            "  --wait  Wait",
            "  --wait <S>  Wait",
            Breaking,
            Kind::FlagNeedsValue,
            "--wait",
            "--wait now needs a value and takes the next word as such",
        ),
        (
            "  --color[=<W>]  When",
            "  --color <W>  When",
            Breaking,
            Kind::FlagNeedsValue,
            "--color",
            "--color no longer works without a value",
        ),
        (
            "  --wait <S>  Wait",
            "  --wait  Wait",
            Breaking,
            Kind::FlagTakesNoValue,
            "--wait",
            "--wait no longer takes a value",
        ),
        (
            "  --color <W>  When",
            "  --color [<W>]  When",
            Risky,
            Kind::FlagValueOptional,
            "--color",
            "the value of --color is now optional and may have to be attached with =",
        ),
        (
            "  --id <N>  Id",
            "  --id <N>  Id [required]",
            Breaking,
            Kind::FlagRequired,
            "--id",
            "--id is now required",
        ),
        (
            "  --id <N>  Id [required]",
            "  --id <N>  Id",
            Compatible,
            Kind::FlagOptional,
            "--id",
            "--id is no longer required",
        ),
        (
            "  --out <F>  Style [default: text]",
            "  --out <F>  Style [default: json]",
            Risky,
            Kind::DefaultChanged,
            "--out",
            "the default of --out changed from text to json",
        ),
        (
            "  --out <F>  Style",
            "  --out <F>  Style [default: json]",
            Risky,
            Kind::DefaultChanged,
            "--out",
            "--out now states the default json",
        ),
        (
            "  --out <F>  Style [possible values: a, b]",
            "  --out <F>  Style [possible values: a]",
            Breaking,
            Kind::ChoiceRemoved,
            "--out",
            "--out no longer accepts b",
        ),
        (
            "  --out <F>  Style [possible values: a]",
            "  --out <F>  Style [possible values: a, b]",
            Compatible,
            Kind::ChoiceAdded,
            "--out",
            "--out now also accepts b",
        ),
        (
            "  --out <F>  Style",
            "  --out <F>  Style [possible values: a, b]",
            Risky,
            Kind::ChoicesRestricted,
            "--out",
            "--out is now limited to a, b",
        ),
        (
            "  --out <F>  Style [possible values: a, b]",
            "  --out <F>  Style",
            Compatible,
            Kind::ChoicesLifted,
            "--out",
            "--out no longer lists its allowed values",
        ),
    ];
    for (old, new, severity, kind, subject, message) in cases {
        let found = rows(old, new);
        assert_eq!(brief(&found), [(*severity, *kind, *subject, *message)], "{old} -> {new}");
    }
}

#[test]
fn a_short_name_given_to_another_option() {
    let found = rows(
        "  -v, --verbose  Print more output\n",
        "  --verbose  Print more output\n  -v, --version  Show the release number\n",
    );
    let rebound = found.iter().find(|f| f.kind == Kind::FlagRebound).unwrap();
    assert_eq!(rebound.message, "-v meant --verbose and now means --version");
    assert_eq!((rebound.severity, rebound.replacement.as_deref()), (Breaking, Some("--verbose")));
    assert!(!found.iter().any(|f| f.kind == Kind::FlagAliasRemoved));

    // The long name is gone as well.
    let found = rows("  -v, --verbose  Print more output", "  -v, --version  Show the release number");
    let kinds: Vec<_> = found.iter().map(|f| (f.kind, f.subject.as_str())).collect();
    assert_eq!(
        kinds,
        [(Kind::FlagRemoved, "--verbose"), (Kind::FlagRebound, "-v"), (Kind::FlagAdded, "--version")]
    );
}

#[test]
fn new_wording_is_no_change() {
    for (old, new) in [
        ("  -q  Quiet", "  -q  Suppress everything"),
        ("  -q, --quiet  Quiet", "  -q, --quiet  Suppress everything"),
        ("  --n <COUNT>  How many", "  --n <NUMBER>  Amount"),
        ("  --n <N>  Many [default: 5]", "  --n <N>  Many (default \"5\")"),
        ("  --to <B>  Target (default: main branch)", "  --to <B>  Target (default [main branch])"),
        ("  --skip <R>  Skip [default: a|build- out]", "  --skip <R>  Skip [default: a|build-out]"),
    ] {
        assert!(rows(old, new).is_empty(), "{old} -> {new}: {:?}", rows(old, new));
    }
}

#[test]
fn opposites_and_strangers_are_no_renames() {
    for (old, new) in [
        ("  --color  Use colour in output", "  --no-color  Use no colour in output"),
        ("  --include <G>  Files to include", "  --exclude <G>  Files to exclude"),
        ("  --force  Do it", "  --region <R>  Where to run"),
        ("  --alpha  One", "  --omega  Two"),
    ] {
        let kinds: Vec<_> = rows(old, new).iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [Kind::FlagRemoved, Kind::FlagAdded], "{old} -> {new}");
    }
}

#[test]
fn renames_are_one_to_one() {
    let found = rows(
        "  --out-dir <D>  Directory for output\n  --out-file <F>  File for output\n",
        "  --output-dir <D>  Directory for output\n  --output-file <F>  File for output\n",
    );
    let pairs: Vec<_> =
        found.iter().map(|f| (f.subject.as_str(), f.replacement.as_deref().unwrap())).collect();
    assert_eq!(pairs, [("--out-dir", "--output-dir"), ("--out-file", "--output-file")]);
}

#[test]
fn every_change_to_an_argument() {
    let cases: &[(&str, &str, Severity, Kind, &str)] = &[
        ("<A>", "<A> <B>", Breaking, Kind::ArgAdded, "argument B is new and required"),
        ("<A>", "<B> <A>", Breaking, Kind::ArgAdded, "argument B is new, required and comes before A"),
        ("<A>", "<A> [B]", Compatible, Kind::ArgAdded, "optional argument B is new"),
        ("<A> [B]", "<A>", Breaking, Kind::ArgRemoved, "argument B was removed"),
        ("[A]", "<A>", Breaking, Kind::ArgRequired, "argument A is now required"),
        ("<A>", "[A]", Compatible, Kind::ArgOptional, "argument A is no longer required"),
        ("<A>...", "<A>", Breaking, Kind::ArgSingle, "argument A can no longer be given more than once"),
        ("<A>", "<A>...", Compatible, Kind::ArgRepeatable, "argument A can now be given more than once"),
        ("<A> <B>", "<B> <A>", Breaking, Kind::ArgMoved, "the arguments changed their order to B A"),
    ];
    for (old, new, severity, kind, message) in cases {
        let found = usage(old, new);
        assert_eq!(found.len(), 1, "{old} -> {new}: {found:?}");
        assert_eq!(
            (found[0].severity, found[0].kind, found[0].message.as_str()),
            (*severity, *kind, *message)
        );
    }
    assert!(usage("<FILE>", "<PATH>").is_empty(), "a new label is no change");
}

fn with(mut tool: Interface, path: &str, change: impl FnOnce(&mut Command)) -> Interface {
    change(tool.commands.get_mut(path).unwrap());
    tool
}

const LOGS: &str =
    "  --follow  Keep going\n  --since <T>  Start\n  --lines <N>  Amount\n  --json  Machine readable\n";

#[test]
fn every_change_to_a_command() {
    let base = || tool(&[("", "", ""), ("logs", "", LOGS), ("run", "", "")]);
    let find = |new: &Interface, kind| {
        let found = compare(&base(), new).findings;
        found.into_iter().find(|f| f.kind == kind).unwrap_or_else(|| panic!("{kind:?}"))
    };

    let gone = find(&tool(&[("", "", ""), ("run", "", "")]), Kind::CommandRemoved);
    assert_eq!((gone.severity, gone.message.as_str()), (Breaking, "command logs was removed"));

    let new = find(
        &tool(&[("", "", ""), ("logs", "", LOGS), ("run", "", ""), ("top", "", "")]),
        Kind::CommandAdded,
    );
    assert_eq!((new.severity, new.command.as_str()), (Compatible, "top"));

    let moved = tool(&[("", "", ""), ("run", "", ""), ("service", "", ""), ("service logs", "", LOGS)]);
    let moved = with(moved, "service logs", |c| c.summary = "About logs.".into());
    let moved = find(&moved, Kind::CommandRenamed);
    assert_eq!(
        (moved.message.as_str(), moved.replacement.as_deref()),
        ("command logs moved to service logs", Some("service logs"))
    );

    let aliased = with(base(), "logs", |c| c.aliases = vec!["l".into()]);
    let added = find(&aliased, Kind::CommandAliasAdded);
    assert_eq!((added.severity, added.subject.as_str()), (Compatible, "l"));
    let removed = compare(&aliased, &base()).findings;
    assert_eq!(
        brief(&removed),
        [(Breaking, Kind::CommandAliasRemoved, "l", "alias l of command logs was removed")]
    );

    let old = find(&with(base(), "run", |c| c.deprecated = true), Kind::CommandDeprecated);
    assert_eq!(old.severity, Risky);

    let unread =
        find(&with(base(), "run", |c| c.status = Status::Unread("no answer".into())), Kind::CommandUnread);
    assert_eq!((unread.severity, unread.uncertain), (Risky, true));
}

#[test]
fn a_renamed_command_is_one_finding() {
    let old = tool(&[("", "", ""), ("logs", "", LOGS), ("logs clear", "", "  --all  Everything")]);
    let new = tool(&[("", "", ""), ("log", "", LOGS), ("log clear", "", "  --all  Everything")]);
    let found = compare(&old, &new).findings;
    assert_eq!(brief(&found), [(Breaking, Kind::CommandRenamed, "logs", "command logs was renamed to log")]);

    // With an alias for the old name nothing breaks.
    let kept = with(new, "log", |c| c.aliases = vec!["logs".into()]);
    let found = compare(&old, &kept).findings;
    assert!(found.iter().all(|f| f.severity == Compatible), "{found:?}");
}

#[test]
fn a_removed_command_takes_its_children_along() {
    let old = tool(&[("", "", ""), ("a", "", ""), ("a b", "", "  --x  X"), ("a c", "", "")]);
    let found = compare(&old, &tool(&[("", "", "")])).findings;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].message, "command a was removed together with its 2 subcommands");
}

#[test]
fn a_repeated_flag_is_reported_once() {
    let pages = |rows| tool(&[("", "", rows), ("a", "", rows), ("b", "", rows), ("b c", "", rows)]);
    let found = compare(&pages("  --config <F>  Path"), &pages("")).findings;
    assert_eq!(
        brief(&found),
        [(Breaking, Kind::FlagRemoved, "--config", "--config was removed, also in all 3 subcommands")]
    );
    assert_eq!(found[0].command, "");
}

#[test]
fn flags_may_move_between_a_command_and_its_parent() {
    let local = tool(&[("", "", ""), ("a", "", "  --config <F>  Path")]);
    let mut global = tool(&[("", "", "  --config <F>  Path"), ("a", "", "")]);
    global.commands.get_mut("").unwrap().flags[0].global = true;
    let found = compare(&local, &global).findings;
    assert!(found.iter().all(|f| f.severity == Compatible), "{found:?}");
    let back = compare(&global, &local).findings;
    assert_eq!(brief(&back), [(Breaking, Kind::FlagRemoved, "--config", "--config was removed")]);
    assert_eq!(back[0].command, "");
}

#[test]
fn an_unlisted_help_command_is_no_break() {
    let found = compare(&tool(&[("", "", ""), ("help", "", "")]), &tool(&[("", "", "")])).findings;
    assert_eq!((found[0].severity, found[0].uncertain), (Risky, true));
    assert_eq!(found[0].message, "command help is no longer listed");
}

#[test]
fn unread_text_softens_a_claim() {
    let found = rows("  --force  Do it", "  --<x> --force  odd line");
    let gone = found.iter().find(|f| f.kind == Kind::FlagRemoved).unwrap();
    assert_eq!((gone.severity, gone.uncertain), (Risky, true));

    let old = tool(&[("", "", "  --force  Do it")]);
    let unread = with(tool(&[("", "", "")]), "", |c| c.status = Status::Unread("no answer".into()));
    let report = compare(&old, &unread);
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].kind, Kind::CommandUnread);
    assert!(matches!(report.new.doubts[0].what, DoubtKind::Unread { .. }));
}

#[test]
fn a_new_layout_makes_small_differences_uncertain() {
    let old = tool(&[("", "", "  --out <F>  Style [default: a]")]);
    let new = with(tool(&[("", "", "  --out <F>  Style [default: b]")]), "", |c| c.dialect = Dialect::Click);
    assert!(compare(&old, &new).findings[0].uncertain);
}

#[test]
fn suggested_versions() {
    let version = |rows, version: &str| {
        let mut tool = tool(&[("", "", rows)]);
        tool.version = Some(version.into());
        tool
    };
    let bump = |old, a, new, b| compare(&version(old, a), &version(new, b)).semver;
    let semver = bump("  --a  A", "1.4.0", "", "1.5.0");
    assert_eq!((semver.suggested, semver.actual), (Bump::Major, Some(Bump::Minor)));
    assert_eq!(bump("  --a  A", "0.4.0", "", "0.5.0").suggested, Bump::Minor);
    assert_eq!(bump("", "1.0.0", "  --a  A", "1.1.0").suggested, Bump::Minor);
    assert_eq!(bump("", "1.0.0", "", "1.0.1").suggested, Bump::Patch);
}

/// A small xorshift generator, so that failures can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn word(&mut self) -> String {
        const PARTS: &[&str] = &[
            "log", "out", "dir", "file", "max", "min", "no", "color", "ü", "run", "x", "sync", "id", "deep",
            "all", "in",
        ];
        let count = 1 + self.below(3);
        (0..count).map(|_| PARTS[self.below(PARTS.len())]).collect::<Vec<_>>().join("-")
    }

    fn flag(&mut self, taken: &mut Vec<String>) -> Option<Flag> {
        let mut names = vec![format!("--{}", self.word())];
        if self.chance(40) {
            names.push(format!("-{}", (b'a' + self.below(26) as u8) as char));
        }
        if names.iter().any(|n| taken.contains(n)) {
            return None;
        }
        taken.extend(names.clone());
        let takes = [Takes::Nothing, Takes::OptionalValue, Takes::Value][self.below(3)];
        Some(Flag {
            names,
            takes,
            default: self.chance(30).then(|| self.word()),
            choices: if self.chance(20) { vec![self.word(), self.word()] } else { Vec::new() },
            required: self.chance(10),
            global: self.chance(20),
            description: format!("{} {}", self.word(), self.word()),
            ..Flag::default()
        })
    }

    fn interface(&mut self) -> Interface {
        let mut tool = Interface::new("gizmo");
        let mut paths = vec![String::new()];
        for _ in 0..self.below(12) {
            let above = paths[self.below(paths.len())].clone();
            paths.push(format!("{above} {}", self.word()).trim().to_owned());
        }
        for path in paths {
            let mut taken = Vec::new();
            let flags = (0..self.below(8)).filter_map(|_| self.flag(&mut taken)).collect();
            tool.commands.insert(path, Command { summary: self.word(), flags, ..Command::default() });
        }
        tool
    }
}

#[test]
fn an_interface_equals_itself() {
    let mut random = Random(0x5eed);
    for _ in 0..500 {
        let tool = random.interface();
        let found = compare(&tool, &tool).findings;
        assert!(found.is_empty(), "{found:?}\n{tool:?}");
    }
}

#[test]
fn any_two_interfaces_compare_the_same_way_every_time() {
    let mut random = Random(0xbeef);
    for _ in 0..500 {
        let (old, new) = (random.interface(), random.interface());
        let report: Report = compare(&old, &new);
        let mut shuffled = (old.clone(), new.clone());
        for command in shuffled.0.commands.values_mut().chain(shuffled.1.commands.values_mut()) {
            command.flags.reverse();
        }
        let again = compare(&shuffled.0, &shuffled.1);
        assert_eq!(report.findings, again.findings);
        assert!(report.findings.is_sorted_by_key(|f| (f.severity, f.command.clone(), f.subject.clone())));
    }
}

#[test]
fn one_removed_flag_is_one_breaking_finding() {
    let mut random = Random(0xcafe);
    let mut checked = 0;
    for _ in 0..500 {
        let old = random.interface();
        let mut new = old.clone();
        let paths: Vec<String> = new.commands.keys().cloned().collect();
        let path = &paths[random.below(paths.len())];
        let flags = &mut new.commands.get_mut(path).unwrap().flags;
        if flags.is_empty() {
            continue;
        }
        let at = random.below(flags.len());
        let gone = flags.remove(at);
        // Still offered by a command above, so nothing is lost.
        if gone.names.iter().any(|n| new.flag(path, n).is_some()) {
            continue;
        }
        checked += 1;
        let found = compare(&old, &new).findings;
        assert_eq!(found.len(), 1, "{gone:?}\n{found:?}");
        assert_eq!((found[0].severity, found[0].kind), (Breaking, Kind::FlagRemoved));
        assert_eq!(&found[0].command, path);
    }
    assert!(checked > 200);
}

#[test]
fn an_optional_value_behind_an_equals_sign() {
    let change = |old, new| {
        let found = rows(old, new);
        assert_eq!(found.len(), 1, "{found:?}");
        (found[0].severity, found[0].message.clone())
    };
    let optional = "  --wait[=WHO]  Wait";
    assert_eq!(
        change("  --wait  Wait", optional),
        (Compatible, "--wait now also accepts a value after =".into())
    );
    assert_eq!(
        change("  --wait <WHO>  Wait", optional),
        (Breaking, "--wait no longer takes the next word as its value, only after =".into())
    );
    assert_eq!(change("  --wait  Wait", "  --wait [WHO]  Wait").0, Risky);
}

#[test]
fn only_clap_insists_on_an_equals_sign() {
    let (old, new) = ("  --wait=<WHO>  Wait", "  --wait[=<WHO>]  Wait");
    let found = rows(old, new);
    assert_eq!((found[0].severity, found[0].uncertain), (Risky, true), "{found:?}");
    let clap = with(tool(&[("", "", old)]), "", |c| c.dialect = Dialect::Clap);
    let found = compare(&clap, &tool(&[("", "", new)])).findings;
    assert_eq!(
        (found[0].severity, found[0].message.as_str()),
        (Compatible, "the value of --wait is now optional")
    );
}

#[test]
fn a_member_of_a_family_is_no_new_name() {
    // `--json-indent-width` was there before, so `--yaml-indent-width` does not
    // replace `--json-indent-size`.
    let kept = "  --json-indent-width <N>  The size of the indentation in JSON files\n";
    let old = format!("{kept}  --json-indent-size <N>  The size of the indentation in JSON files\n");
    let new = format!("{kept}  --yaml-indent-width <N>  The size of the indentation in YAML files\n");
    let found = rows(&old, &new);
    let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [Kind::FlagRemoved, Kind::FlagAdded]);

    // The others of the family may be gone as well.
    let found = rows(
        "  --try-html  Enable formatting HTML files\n  --try-yaml  Enable formatting YAML files\n",
        "  --try-sql  Enable formatting SQL files\n",
    );
    let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [Kind::FlagRemoved, Kind::FlagRemoved, Kind::FlagAdded]);
}

#[test]
fn a_layout_without_values_says_nothing_about_them() {
    let old = tool(&[("", "", "  --out <F>  Target\n  --gone  Old")]);
    let new = with(tool(&[("", "", "  --out  Target")]), "", |c| c.dialect = Dialect::Fang);
    let found = compare(&old, &new).findings;
    assert_eq!(found.iter().map(|f| f.subject.as_str()).collect::<Vec<_>>(), ["--gone"]);
}

#[test]
fn commands_below_an_unread_page_did_not_move() {
    let old = tool(&[("", "", ""), ("box", "", ""), ("box logs", "", LOGS)]);
    let new = tool(&[("", "", ""), ("box", "", ""), ("run", "", ""), ("run logs", "", LOGS)]);
    let moved = compare(&old, &new).findings;
    assert!(moved.iter().any(|f| f.message == "command box logs moved to run logs"), "{moved:?}");

    let new = with(new, "box", |c| c.status = Status::Unread("no answer within 10 s".into()));
    let found = compare(&old, &new).findings;
    let kinds: Vec<_> = found.iter().filter(|f| f.severity != Compatible).map(|f| f.kind).collect();
    assert_eq!(kinds, [Kind::CommandUnread], "{found:?}");
}

#[test]
fn a_new_layout_leaves_arguments_in_doubt() {
    let old = tool(&[("", "", ""), ("add", "[NAME]...", "")]);
    let new = tool(&[("", "", ""), ("add", "<NAME>", "")]);
    let severities = |new: &Interface| {
        let found = compare(&old, new).findings;
        found.iter().map(|f| (f.kind, f.severity, f.uncertain)).collect::<Vec<_>>()
    };
    assert_eq!(severities(&new), [(Kind::ArgRequired, Breaking, false), (Kind::ArgSingle, Breaking, false)]);
    // Another page shows that the program prints its help in another way now.
    let new = with(new, "", |c| c.dialect = Dialect::Click);
    assert_eq!(severities(&new), [(Kind::ArgRequired, Risky, true), (Kind::ArgSingle, Risky, true)]);
}

#[test]
fn a_placeholder_among_values_is_no_value() {
    assert!(rows("  --max <N>  Limit", "  --max <none|NUMBER>  Limit").is_empty());
    let kinds: Vec<_> =
        rows("  --max <N>  Limit", "  --max <none|all>  Limit").iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [Kind::ChoicesRestricted]);
}
