//! Exact output for hand-made reports, and hostile text in every field.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use argbreak::model::{Doubt, Lines, Uncertain};
use argbreak::render::{self, Style};
use argbreak::report::{
    Answer, Bump, CommandDoubt, DoubtKind, Finding, Hit, Kind, Probe, Report, SCHEMA, ScanReport, Semver,
    Severity, Side, Unresolved,
};

const SMALL_40: &str = r##"gizmo  1.9.0 → 2.0.0

BREAKING  1
  gizmo deploy
    --force was removed
    → use --yes

suggested bump  major
released as     major
"##;

const SMALL_80: &str = r##"gizmo  1.9.0 → 2.0.0

BREAKING  1
  gizmo deploy  --force was removed
                → use --yes

suggested bump  major    released as  major
"##;

const SMALL_SCAN_40: &str = r##"gizmo  1.9.0 → 2.0.0

scripts/deploy.sh:12:14: BREAKING
    gizmo deploy --force --env prod
                 ^^^^^^^
    --force was removed
    → use --yes

3 files, 12 calls, 1 affected line

Interface changes

BREAKING  1
  gizmo deploy
    --force was removed

suggested bump  major
released as     major
"##;

const SMALL_SCAN_80: &str = r##"gizmo  1.9.0 → 2.0.0

scripts/deploy.sh:12:14: BREAKING
    gizmo deploy --force --env prod
                 ^^^^^^^
    --force was removed
    → use --yes

3 files, 12 calls, 1 affected line

Interface changes

BREAKING  1
  gizmo deploy  --force was removed

suggested bump  major    released as  major
"##;

const LARGE_40: &str = r##"gizmo  1.9.0 → 2.0.0

BREAKING  4
  gizmo
    --config was renamed to --settings
  gizmo deploy
    --force was removed
    → use --yes
    --retries was removed (uncertain)
  gizmo remote add
    --protocol no longer accepts ftp,
    only https and ssh remain

RISKY  1
  gizmo deploy
    --format default changed from text
    to json
    → use --format text

(uncertain): unread help text may
  explain it away.

2 compatible changes hidden, show them
  with --all

NOT READ
  old 1.9.0  nothing
  new 2.0.0  1 help line, 1 command
  show them with --all

suggested bump  major
released as     minor
The release claims a minor bump, but
these changes need a major one.
"##;

const LARGE_80: &str = r##"gizmo  1.9.0 → 2.0.0

BREAKING  4
  gizmo             --config was renamed to --settings
  gizmo deploy      --force was removed
                    → use --yes
                    --retries was removed (uncertain)
  gizmo remote add  --protocol no longer accepts ftp, only https and ssh remain

RISKY  1
  gizmo deploy      --format default changed from text to json
                    → use --format text

(uncertain): unread help text may explain it away.

2 compatible changes hidden, show them with --all

NOT READ
  old 1.9.0  nothing
  new 2.0.0  1 help line, 1 command
  show them with --all

suggested bump  major    released as  minor
The release claims a minor bump, but these changes need a major one.
"##;

const LARGE_SCAN_40: &str = r##"gizmo  1.9.0 → 2.0.0

scripts/deploy.sh:12:14: BREAKING
    gizmo deploy --force --env prod
                 ^^^^^^^
    --force was removed
    → use --yes

scripts/release/
  nightly-build-and-publish.sh:128:41:
  BREAKING
    …-level debug --config "$ROOT/confi…
                  ^^^^^^^^
    --config was renamed to --settings

3 files, 12 calls, 2 affected lines,
  1 unresolved call, list them with
  --all

Interface changes

BREAKING  4
  gizmo
    --config was renamed to --settings
  gizmo deploy
    --force was removed
    --retries was removed (uncertain)
  gizmo remote add
    --protocol no longer accepts ftp,
    only https and ssh remain

RISKY  1
  gizmo deploy
    --format default changed from text
    to json
    → use --format text

(uncertain): unread help text may
  explain it away.

2 compatible changes hidden, show them
  with --all

NOT READ
  old 1.9.0  nothing
  new 2.0.0  1 help line, 1 command
  show them with --all

suggested bump  major
released as     minor
The release claims a minor bump, but
these changes need a major one.
"##;

const LARGE_SCAN_80: &str = r##"gizmo  1.9.0 → 2.0.0

scripts/deploy.sh:12:14: BREAKING
    gizmo deploy --force --env prod
                 ^^^^^^^
    --force was removed
    → use --yes

scripts/release/nightly-build-and-publish.sh:128:41: BREAKING
    …izmo --verbose --log-level debug --config "$ROOT/config/production.toml" s…
                                      ^^^^^^^^
    --config was renamed to --settings

3 files, 12 calls, 2 affected lines, 1 unresolved call, list them with --all

Interface changes

BREAKING  4
  gizmo             --config was renamed to --settings
  gizmo deploy      --force was removed
                    --retries was removed (uncertain)
  gizmo remote add  --protocol no longer accepts ftp, only https and ssh remain

RISKY  1
  gizmo deploy      --format default changed from text to json
                    → use --format text

(uncertain): unread help text may explain it away.

2 compatible changes hidden, show them with --all

NOT READ
  old 1.9.0  nothing
  new 2.0.0  1 help line, 1 command
  show them with --all

suggested bump  major    released as  minor
The release claims a minor bump, but these changes need a major one.
"##;

const LARGE_SCAN_120: &str = r##"gizmo  1.9.0 → 2.0.0

scripts/deploy.sh:12:14: BREAKING
    gizmo deploy --force --env prod
                 ^^^^^^^
    --force was removed
    → use --yes

scripts/release/nightly-build-and-publish.sh:128:41: BREAKING
        if ! gizmo --verbose --log-level debug --config "$ROOT/config/production.toml" sync; then
                                               ^^^^^^^^
    --config was renamed to --settings

3 files, 12 calls, 2 affected lines, 1 unresolved call, list them with --all

Interface changes

BREAKING  4
  gizmo             --config was renamed to --settings
  gizmo deploy      --force was removed
                    --retries was removed (uncertain)
  gizmo remote add  --protocol no longer accepts ftp, only https and ssh remain

RISKY  1
  gizmo deploy      --format default changed from text to json
                    → use --format text

(uncertain): unread help text may explain it away.

2 compatible changes hidden, show them with --all

NOT READ
  old 1.9.0  nothing
  new 2.0.0  1 help line, 1 command
  show them with --all

suggested bump  major    released as  minor
The release claims a minor bump, but these changes need a major one.
"##;

const EMPTY_40: &str = r##"gizmo

No interface changes found in 235
commands and 1398 flags.

suggested bump  patch
"##;

const EMPTY_80: &str = r##"gizmo

No interface changes found in 235 commands and 1398 flags.

suggested bump  patch
"##;

const EMPTY_SCAN_40: &str = r##"gizmo

No interface changes found in 235
commands and 1398 flags.

No script line is affected.

3 files, 12 calls

suggested bump  patch
"##;

const EMPTY_SCAN_80: &str = r##"gizmo

No interface changes found in 235 commands and 1398 flags.

No script line is affected.

3 files, 12 calls

suggested bump  patch
"##;

const MD_SMALL: &str = r##"<!-- argbreak -->
## gizmo 1.9.0 → 2.0.0: 1 breaking change

Suggested bump: **major**. Released as: **major**.

### Breaking (1)

| Command | Change | Use instead |
| --- | --- | --- |
| `gizmo deploy` | `--force` was removed | `--yes` |
"##;

const MD_SMALL_SCAN: &str = r##"<!-- argbreak -->
## gizmo 1.9.0 → 2.0.0: 1 breaking change, 1 script line affected

Searched 3 files with 12 calls.

Suggested bump: **major**. Released as: **major**.

### Affected script lines (1)

| Where | Line | Change |
| --- | --- | --- |
| `scripts/deploy.sh:12` | `gizmo deploy --force --env prod` | **breaking:** `--force` was removed. Use `--yes`. |

### Breaking (1)

| Command | Change | Use instead |
| --- | --- | --- |
| `gizmo deploy` | `--force` was removed | `--yes` |
"##;

const MD_LARGE: &str = r##"<!-- argbreak -->
## gizmo 1.9.0 → 2.0.0: 4 breaking changes, 1 risky

Suggested bump: **major**. Released as: **minor**.

**The release claims a minor bump, but these changes need a major one.**

### Breaking (4)

| Command | Change | Use instead |
| --- | --- | --- |
| `gizmo` | `--config` was renamed to `--settings` |  |
| `gizmo deploy` | `--force` was removed | `--yes` |
| `gizmo deploy` | `--retries` was removed _(uncertain: unread help text may explain it away)_ |  |
| `gizmo remote add` | `--protocol` no longer accepts ftp, only https and ssh remain |  |

### Risky (1)

| Command | Change | Use instead |
| --- | --- | --- |
| `gizmo deploy` | `--format` default changed from text to json | `--format text` |

<details>
<summary>2 compatible changes</summary>

| Command | Change |
| --- | --- |
| `gizmo` | status is a new command |
| `gizmo deploy` | `--dry-run` was added |

</details>

<details>
<summary>Not read (old: nothing; new: 1 help line, 1 command)</summary>

| Version | Command | Help line | Text | Why |
| --- | --- | --- | --- | --- |
| new | `gizmo deploy` | 12 | `-<n>   Number of retries` | starts like a flag, but its spelling could not be read |
| new | `gizmo plugin` |  |  | help page not read: timed out after 10 s |

</details>
"##;

const MD_LARGE_SCAN: &str = r##"<!-- argbreak -->
## gizmo 1.9.0 → 2.0.0: 4 breaking changes, 1 risky, 2 script lines affected

Searched 3 files with 12 calls, 1 could not be followed.

Suggested bump: **major**. Released as: **minor**.

**The release claims a minor bump, but these changes need a major one.**

### Affected script lines (2)

| Where | Line | Change |
| --- | --- | --- |
| `scripts/deploy.sh:12` | `gizmo deploy --force --env prod` | **breaking:** `--force` was removed. Use `--yes`. |
| `scripts/release/nightly-build-and-publish.sh:128` | `if ! gizmo --verbose --log-level debug --config "$ROOT/config/production.toml" sync; then` | **breaking:** `--config` was renamed to `--settings`. |

### Breaking (4)

| Command | Change | Use instead |
| --- | --- | --- |
| `gizmo` | `--config` was renamed to `--settings` |  |
| `gizmo deploy` | `--force` was removed | `--yes` |
| `gizmo deploy` | `--retries` was removed _(uncertain: unread help text may explain it away)_ |  |
| `gizmo remote add` | `--protocol` no longer accepts ftp, only https and ssh remain |  |

### Risky (1)

| Command | Change | Use instead |
| --- | --- | --- |
| `gizmo deploy` | `--format` default changed from text to json | `--format text` |

<details>
<summary>2 compatible changes</summary>

| Command | Change |
| --- | --- |
| `gizmo` | status is a new command |
| `gizmo deploy` | `--dry-run` was added |

</details>

<details>
<summary>1 unresolved call</summary>

| Where | Line | Why |
| --- | --- | --- |
| `scripts/ci.sh:4` | `gizmo $ARGS` | the arguments come from a variable |

</details>

<details>
<summary>Not read (old: nothing; new: 1 help line, 1 command)</summary>

| Version | Command | Help line | Text | Why |
| --- | --- | --- | --- | --- |
| new | `gizmo deploy` | 12 | `-<n>   Number of retries` | starts like a flag, but its spelling could not be read |
| new | `gizmo plugin` |  |  | help page not read: timed out after 10 s |

</details>
"##;

const MD_EMPTY: &str = r##"<!-- argbreak -->
## gizmo: no interface changes

No interface changes found in 235 commands and 1398 flags.

Suggested bump: **patch**.
"##;

const MD_EMPTY_SCAN: &str = r##"<!-- argbreak -->
## gizmo: no interface changes

No interface changes found in 235 commands and 1398 flags.

No script line is affected. Searched 3 files with 12 calls.

Suggested bump: **patch**.
"##;

fn side(version: Option<&str>, commands: u32, flags: u32) -> Side {
    Side {
        name: "gizmo".into(),
        version: version.map(Into::into),
        commands,
        flags,
        lines: Lines::default(),
        doubts: Vec::new(),
    }
}

fn finding(severity: Severity, kind: Kind, command: &str, subject: &str, message: &str) -> Finding {
    Finding {
        severity,
        kind,
        command: command.into(),
        subject: subject.into(),
        message: message.into(),
        before: None,
        after: None,
        replacement: None,
        uncertain: false,
        probe: None,
    }
}

fn replaced(mut finding: Finding, replacement: &str) -> Finding {
    finding.replacement = Some(replacement.into());
    finding
}

fn renamed() -> Finding {
    let message = "--config was renamed to --settings";
    replaced(finding(Severity::Breaking, Kind::FlagRenamed, "", "--config", message), "--settings")
}

fn force() -> Finding {
    let message = "--force was removed";
    replaced(finding(Severity::Breaking, Kind::FlagRemoved, "deploy", "--force", message), "--yes")
}

fn large() -> Report {
    use Severity::{Breaking, Compatible, Risky};
    let mut retries = finding(Breaking, Kind::FlagRemoved, "deploy", "--retries", "--retries was removed");
    retries.uncertain = true;
    let findings = vec![
        renamed(),
        force(),
        retries,
        finding(
            Breaking,
            Kind::ChoiceRemoved,
            "remote add",
            "--protocol",
            "--protocol no longer accepts ftp, only https and ssh remain",
        ),
        replaced(
            finding(
                Risky,
                Kind::DefaultChanged,
                "deploy",
                "--format",
                "--format default changed from text to json",
            ),
            "--format text",
        ),
        finding(Compatible, Kind::CommandAdded, "", "status", "status is a new command"),
        finding(Compatible, Kind::FlagAdded, "deploy", "--dry-run", "--dry-run was added"),
    ];
    let mut new = side(Some("2.0.0"), 14, 88);
    new.doubts = vec![
        CommandDoubt {
            command: "deploy".into(),
            what: DoubtKind::Line(Uncertain {
                line: 12,
                text: "  -<n>   Number of retries".into(),
                reason: Doubt::UnreadableFlag,
            }),
        },
        CommandDoubt {
            command: "plugin".into(),
            what: DoubtKind::Unread { reason: "timed out after 10 s".into() },
        },
    ];
    Report {
        schema: SCHEMA,
        old: side(Some("1.9.0"), 13, 85),
        new,
        findings,
        semver: Semver { suggested: Bump::Major, actual: Some(Bump::Minor) },
    }
}

fn small() -> Report {
    Report {
        schema: SCHEMA,
        old: side(Some("1.9.0"), 13, 85),
        new: side(Some("2.0.0"), 13, 85),
        findings: vec![force()],
        semver: Semver { suggested: Bump::Major, actual: Some(Bump::Major) },
    }
}

fn empty() -> Report {
    Report {
        schema: SCHEMA,
        old: side(None, 235, 1398),
        new: side(None, 235, 1398),
        findings: Vec::new(),
        semver: Semver { suggested: Bump::Patch, actual: None },
    }
}

fn hit(file: &str, line: u32, text: &str, word: &str, finding: Finding) -> Hit {
    assert!(text.contains(word));
    Hit {
        file: file.into(),
        line,
        column: u32::try_from(text.split(word).next().unwrap().chars().count()).unwrap() + 1,
        width: u32::try_from(word.chars().count()).unwrap(),
        text: text.into(),
        finding,
    }
}

fn scanned() -> ScanReport {
    ScanReport {
        files: 3,
        calls: 12,
        hits: vec![
            hit("scripts/deploy.sh", 12, "gizmo deploy --force --env prod", "--force", force()),
            hit(
                "scripts/release/nightly-build-and-publish.sh",
                128,
                "\tif ! gizmo --verbose --log-level debug --config \"$ROOT/config/production.toml\" sync; then",
                "--config",
                renamed(),
            ),
        ],
        unresolved: vec![Unresolved {
            file: "scripts/ci.sh".into(),
            line: 4,
            text: "gizmo $ARGS".into(),
            reason: "the arguments come from a variable".into(),
        }],
    }
}

fn plain(width: usize) -> Style {
    Style { color: false, width, all: false }
}

fn small_scan() -> ScanReport {
    let call = hit("scripts/deploy.sh", 12, "gizmo deploy --force --env prod", "--force", force());
    ScanReport { files: 3, calls: 12, hits: vec![call], unresolved: Vec::new() }
}

fn clean_scan() -> ScanReport {
    ScanReport { files: 3, calls: 12, hits: Vec::new(), unresolved: Vec::new() }
}

#[test]
fn small_report_in_a_terminal() {
    let (report, scan) = (small(), small_scan());
    for (width, without, with) in
        [(40, SMALL_40, SMALL_SCAN_40), (80, SMALL_80, SMALL_SCAN_80), (120, SMALL_80, SMALL_SCAN_80)]
    {
        assert_eq!(render::text::render(&report, None, plain(width)), without, "width {width}");
        assert_eq!(render::text::render(&report, Some(&scan), plain(width)), with, "width {width}, scan");
    }
}

#[test]
fn small_report_as_markdown() {
    let (report, scan) = (small(), small_scan());
    assert_eq!(render::markdown::render(&report, None, plain(80)), MD_SMALL);
    assert_eq!(render::markdown::render(&report, Some(&scan), plain(80)), MD_SMALL_SCAN);
}

#[test]
fn large_report_in_a_terminal() {
    let (report, scan) = (large(), scanned());
    for (width, without, with) in
        [(40, LARGE_40, LARGE_SCAN_40), (80, LARGE_80, LARGE_SCAN_80), (120, LARGE_80, LARGE_SCAN_120)]
    {
        assert_eq!(render::text::render(&report, None, plain(width)), without, "width {width}");
        assert_eq!(render::text::render(&report, Some(&scan), plain(width)), with, "width {width}, scan");
    }
}

#[test]
fn large_report_as_markdown() {
    let (report, scan) = (large(), scanned());
    assert_eq!(render::markdown::render(&report, None, plain(80)), MD_LARGE);
    assert_eq!(render::markdown::render(&report, Some(&scan), plain(80)), MD_LARGE_SCAN);
}

#[test]
fn empty_report_in_a_terminal() {
    let (report, scan) = (empty(), clean_scan());
    for (width, without, with) in
        [(40, EMPTY_40, EMPTY_SCAN_40), (80, EMPTY_80, EMPTY_SCAN_80), (120, EMPTY_80, EMPTY_SCAN_80)]
    {
        assert_eq!(render::text::render(&report, None, plain(width)), without, "width {width}");
        assert_eq!(render::text::render(&report, Some(&scan), plain(width)), with, "width {width}, scan");
    }
}

#[test]
fn empty_report_as_markdown() {
    let (report, scan) = (empty(), clean_scan());
    assert_eq!(render::markdown::render(&report, None, plain(80)), MD_EMPTY);
    assert_eq!(render::markdown::render(&report, Some(&scan), plain(80)), MD_EMPTY_SCAN);
}

/// Removes the colour codes argbreak writes, and nothing else.
fn uncolored(text: &str) -> String {
    let mut text = text.to_owned();
    for code in ["0", "1", "2", "32", "1;31", "1;33"] {
        text = text.replace(&format!("\x1b[{code}m"), "");
    }
    text
}

#[test]
fn color_adds_codes_and_changes_nothing_else() {
    for width in [40, 80] {
        let style = Style { color: true, width, all: true };
        let colored = render::text::render(&large(), Some(&scanned()), style);
        let plain = render::text::render(&large(), Some(&scanned()), Style { color: false, ..style });
        assert!(colored.contains("\x1b[1;31mBREAKING\x1b[0m"));
        assert!(colored.contains("\x1b[1m--force\x1b[0m"));
        assert!(!plain.contains('\x1b'));
        assert_eq!(uncolored(&colored), plain);
    }
}

#[test]
fn everything_is_listed_with_all() {
    let style = Style { all: true, ..plain(80) };
    let text = render::text::render(&large(), Some(&scanned()), style);
    for part in [
        "COMPATIBLE  2\n",
        "  gizmo             status is a new command\n",
        "  scripts/ci.sh:4\n    gizmo $ARGS\n    the arguments come from a variable\n",
        "  new: gizmo deploy, help line 12\n    -<n> Number of retries\n    starts like a flag,",
        "  new: gizmo plugin\n    its help page was not read: timed out after 10 s\n",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("--all"));
}

#[test]
fn doubts_without_findings_are_not_an_all_clear() {
    let mut report = empty();
    report.old.doubts = large().new.doubts;
    let text = render::text::render(&report, None, plain(80));
    assert!(text.contains("This is not an all-clear: some help text could not be read.\n"), "{text}");
    assert!(text.contains("  old  1 help line, 1 command\n  new  nothing\n"), "{text}");
    let markdown = render::markdown::render(&report, None, plain(80));
    assert!(markdown.contains("not everything could be read"), "{markdown}");
    assert!(markdown.contains("**This is not an all-clear.**"), "{markdown}");

    let mut scan = clean_scan();
    scan.unresolved = scanned().unresolved;
    let text = render::text::render(&empty(), Some(&scan), plain(80));
    assert!(text.contains("but 1 call could not be followed.\n"), "{text}");
}

/// Columns of a line, for the few kinds of characters these tests use.
fn columns(line: &str) -> usize {
    line.chars()
        .map(|c| match c {
            '\u{300}'..='\u{36f}' => 0,
            '\u{4e00}'..='\u{9fff}' => 2,
            _ => 1,
        })
        .sum()
}

fn hostile() -> Vec<String> {
    let mut texts: Vec<String> = [
        "",
        " ",
        "\x1b[31mred\x1b[0m \x1b]0;title\x07",
        "over\rwrite\nnext\tcolumn\0\x7f\u{9b}2J",
        "\u{202e}gnp.exe\u{2066}x\u{200b}\u{feff}",
        "a|b \\| c\\",
        "` `` ``` `x`",
        "<script>alert(1)</script> <!-- argbreak --> </details> &amp;",
        "@user @org/team #12 GH-3 $x$ :tada: [a](http://x.example) www.x.example ![i](y)",
        "--@user **bold** _under_ ~~gone~~",
        "漢字 e\u{301}\u{301} \u{301}",
    ]
    .map(String::from)
    .to_vec();
    texts.push("x".repeat(5000));
    texts.push("漢字".repeat(2500));
    texts.push("word |`@ ".repeat(600));
    texts
}

/// A report and a scan with `text` in every place that holds text.
fn filled(text: &str, column: u32, width: u32) -> (Report, ScanReport) {
    let mut bad = replaced(finding(Severity::Breaking, Kind::FlagRemoved, text, text, text), text);
    bad.uncertain = true;
    let side = Side {
        name: text.into(),
        version: Some(text.into()),
        doubts: vec![
            CommandDoubt { command: text.into(), what: DoubtKind::Unread { reason: text.into() } },
            CommandDoubt {
                command: text.into(),
                what: DoubtKind::Line(Uncertain { line: 1, text: text.into(), reason: Doubt::Truncated }),
            },
        ],
        ..side(None, 1, 1)
    };
    let mut risky = bad.clone();
    risky.severity = Severity::Risky;
    let mut compatible = bad.clone();
    compatible.severity = Severity::Compatible;
    let report = Report {
        schema: SCHEMA,
        old: side.clone(),
        new: side,
        findings: vec![bad.clone(), risky, compatible],
        semver: Semver { suggested: Bump::Major, actual: Some(Bump::Patch) },
    };
    let scan = ScanReport {
        files: 1,
        calls: 1,
        hits: vec![Hit { file: text.into(), line: 1, column, width, text: text.into(), finding: bad }],
        unresolved: vec![Unresolved { file: text.into(), line: 1, text: text.into(), reason: text.into() }],
    };
    (report, scan)
}

fn assert_nothing_hidden(output: &str) {
    let hidden = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{200b}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    };
    assert_eq!(output.chars().find(|&c| hidden(c)), None);
}

#[test]
fn hostile_text_stays_harmless_in_a_terminal() {
    for text in hostile() {
        for (column, marked) in [(0, 0), (1, 3), (4000, 5000), (u32::MAX, u32::MAX)] {
            let (report, scan) = filled(&text, column, marked);
            for width in [0, 1, 20, 40, 80, 120] {
                for color in [false, true] {
                    let style = Style { color, width, all: true };
                    let output = uncolored(&render::text::render(&report, Some(&scan), style));
                    assert_nothing_hidden(&output);
                    for line in output.lines() {
                        assert!(columns(line) <= width.max(20), "{width}: {line:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn long_text_is_wrapped_not_cut() {
    let (report, _) = filled(&"x".repeat(5000), 1, 1);
    let output = render::text::render(&report, None, plain(40));
    let compact: String = output.split_whitespace().collect();
    assert!(compact.contains(&"x".repeat(5000)));
}

#[test]
fn the_marker_follows_tabs_wide_characters_and_long_lines() {
    let marked = |text: &str, word: &str, width| {
        let scan = ScanReport { hits: vec![hit("a.sh", 1, text, word, force())], ..clean_scan() };
        let output = render::text::render(&small(), Some(&scan), plain(width));
        let mut lines = output.lines().skip_while(|l| !l.starts_with("a.sh")).skip(1);
        format!("{}\n{}", lines.next().unwrap(), lines.next().unwrap())
    };
    assert_eq!(marked("\tg\t--force", "--force", 80), "        g   --force\n            ^^^^^^^");
    assert_eq!(marked("g 漢字 --force", "--force", 80), "    g 漢字 --force\n           ^^^^^^^");
    assert_eq!(marked("g 漢字 x", "漢字", 80), "    g 漢字 x\n      ^^^^");
    let long = format!("{} --force {}", "a".repeat(100), "b".repeat(100));
    assert_eq!(marked(&long, "--force", 29), "    …aaaaaaa --force bbbbbbb…\n             ^^^^^^^");
    let start = format!("--force {}", "b".repeat(100));
    assert_eq!(marked(&start, "--force", 29), "    --force bbbbbbbbbbbbbbb…\n    ^^^^^^^");

    let beyond = Hit { column: 9, width: 3, ..hit("a.sh", 1, "gizmo", "gizmo", force()) };
    let scan = ScanReport { hits: vec![beyond], ..clean_scan() };
    let output = render::text::render(&small(), Some(&scan), plain(80));
    assert!(output.contains("    gizmo\n         ^\n"), "{output}");
}

/// Markdown without its code spans, where nothing is interpreted.
fn outside_code(markdown: &str) -> String {
    let mut out = String::new();
    for line in markdown.lines() {
        let chars: Vec<char> = line.chars().collect();
        let run = |from: usize| chars[from..].iter().take_while(|&&c| c == '`').count();
        let mut at = 0;
        while at < chars.len() {
            if chars[at] == '\\' {
                out.extend(chars[at..].iter().take(2));
                at += 2;
                continue;
            }
            let fence = run(at);
            if fence == 0 {
                out.push(chars[at]);
                at += 1;
                continue;
            }
            let mut end = at + fence;
            while end < chars.len() && run(end) != fence {
                end += run(end).max(1);
            }
            assert!(end < chars.len(), "open code span: {line}");
            at = end + fence;
        }
        out.push('\n');
    }
    out
}

/// Cells of a table row as GitHub splits it: at pipes without a backslash.
fn cells(row: &str) -> usize {
    row.replace("\\|", "").matches('|').count() - 1
}

#[test]
fn hostile_text_stays_harmless_in_markdown() {
    for text in hostile() {
        for (column, marked) in [(0, 0), (1, 3), (u32::MAX, u32::MAX)] {
            let (report, scan) = filled(&text, column, marked);
            let markdown = render::markdown::render(&report, Some(&scan), plain(80));
            assert!(markdown.starts_with("<!-- argbreak -->\n## "));
            assert!(markdown.chars().count() < 60_000);
            assert_nothing_hidden(&markdown);

            let mut columns = 0;
            for line in markdown.lines() {
                if !line.starts_with('|') {
                    columns = 0;
                } else if columns == 0 {
                    columns = cells(line);
                } else {
                    assert_eq!(cells(line), columns, "{line}");
                }
            }

            let mut rest = outside_code(&markdown);
            for own in ["<!-- argbreak -->", "<details>", "</details>", "<summary>", "</summary>"] {
                // Ours stand at the start or end of a line.
                rest = rest.replace(&format!("\n{own}"), "\n").replace(&format!("{own}\n"), "\n");
            }
            for danger in ["<", "@", "www.", "://", "$", ":tada:", "#1", "GH-3"] {
                assert!(!rest.contains(danger), "{danger} in {rest}");
            }
        }
    }
}

#[test]
fn markdown_drops_rows_to_stay_within_the_limit() {
    let mut report = large();
    report.findings = std::iter::repeat_n(force(), 5000).chain(large().findings).collect();
    report.new.doubts = std::iter::repeat_n(large().new.doubts, 2000).flatten().collect();
    let mut scan = scanned();
    scan.hits = std::iter::repeat_n(scan.hits[0].clone(), 3000).collect();
    let markdown = render::markdown::render(&report, Some(&scan), plain(80));
    let length = markdown.chars().count();
    assert!((55_000..60_000).contains(&length), "{length}");
    // No section is emptied by a larger one before it.
    for row in
        ["| `scripts/deploy.sh:12` |", "| `gizmo deploy` |", "`--format text` |", "| new | `gizmo plugin` |"]
    {
        assert!(markdown.contains(row), "{row}");
    }
    let left_out: usize = markdown
        .lines()
        .filter_map(|l| l.strip_prefix("… and ")?.strip_suffix(" more")?.parse::<usize>().ok())
        .sum();
    let rows = markdown.lines().filter(|l| l.starts_with("| ") && l.contains('`')).count();
    let all = scan.hits.len() + report.findings.len() + scan.unresolved.len() + report.new.doubts.len();
    assert_eq!(rows + left_out, all);
    assert_eq!(markdown.matches("<details>").count(), markdown.matches("</details>").count());
}

#[test]
fn what_was_tried_is_shown() {
    let mut report = small();
    let mut set = |answer, command: Option<&str>, detail: &str| {
        let detail = Some(detail.to_owned());
        report.findings[0].probe = Some(Probe { answer, command: command.map(str::to_owned), detail });
        let scan = ScanReport {
            hits: vec![hit("a.sh", 1, "gizmo deploy --force", "--force", report.findings[0].clone())],
            ..ScanReport::default()
        };
        let all = Style { all: true, ..plain(100) };
        [
            render::text::render(&report, None, plain(100)),
            render::text::render(&report, None, all),
            render::text::render(&report, Some(&scan), plain(100)),
            render::markdown::render(&report, None, plain(100)),
        ]
    };

    let rejected = set(Answer::Rejected, Some("gizmo deploy --help --force"), "unknown flag: --force");
    let evidence = "tried gizmo deploy --help --force → unknown flag: --force";
    assert_eq!(rejected.each_ref().map(|t| t.contains(evidence)), [false, true, true, false]);
    assert!(rejected[0].contains("tried with the new version  1 rejected\n"), "{}", rejected[0]);
    assert!(rejected[3].contains("Tried with the new version: 1 rejected."), "{}", rejected[3]);

    // An open question is never left out.
    for text in set(Answer::NotTried, None, "it could delete | things") {
        assert!(text.contains("not tried: it could delete"), "{text}");
    }
}
