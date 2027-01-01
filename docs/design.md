# Design

argbreak answers one question: which command lines that work with the old version
of a program fail, or mean something else, with the new one?

```
program ──crawl──▶ help pages ──parse──▶ Interface ─┐
                                                    ├─diff──▶ Report ──render──▶ text, Markdown, JSON
snapshot file ───────────────────────▶ Interface ───┘            │
                                              scripts ──scan─────┘
```

## Rules

1. **Nothing is dropped silently.** A help line that is not understood becomes an
   `Uncertain` entry, a command whose page cannot be read gets `Status::Unread`
   with a reason. Both reach the user.
2. **No guessing.** If a line can mean two things, keep what is certain and
   record the doubt.
3. **Help only.** `run.rs` is the only place that starts a program, and `crawl.rs`
   only passes help flags or `help`. Not even `--version`. `probe/` adds the options of
   findings, only when asked to with `--probe` and never without the help flag.
4. **No panics.** Help text and scripts are untrusted input. `unwrap`, `expect`,
   indexing and string slicing are denied outside tests, `unsafe` everywhere.
5. **Same input, same output.** No timestamps, no paths, no hash map order.
6. **Few dependencies.** `clap`, `serde`, `serde_json`, `terminal_size`, `ctrlc`.

## Severity

The view is always that of an existing script.

| Severity | Meaning |
| --- | --- |
| breaking | A command line that worked before now fails or does something else |
| risky | It still runs, but the result can differ |
| compatible | Existing command lines keep working |

`Finding::uncertain` is set when unread help text may explain a finding away, for
example when a flag is gone from a page that has unreadable lines.

## Modules

| File | Job |
| --- | --- |
| `model.rs` | `Interface`, the content of a snapshot |
| `report.rs` | `Report`, `Finding`, `ScanReport`, the content of `--json` |
| `target.rs`, `run.rs`, `crawl.rs` | Find, start and walk a program |
| `parse/` | Help text to `Page`. `HelpParser` is the seam for frameworks |
| `diff/` | Two interfaces to a report: matching commands, flags and arguments, then judging |
| `probe/` | Tries findings with the new version and corrects their severity |
| `progress.rs` | The lines of `--progress json`, described in [json.md](json.md) |
| `scan/` | Finds calls in files, splits them like a shell, and matches them with a report |
| `installed.rs` | Which installed programs scripts call, and which file is the new version of each |
| `render/` | Terminal, Markdown and JSON output. Text from programs is cleaned here |
| `action.yml`, `action/` | The GitHub Action, a thin layer over the binary |

## How two versions are matched

1. Commands with the same path belong together. For the rest, name, summary, aliases
   and shared flags decide whether a command was renamed or moved. Each command is used
   once.
2. Flags match by any long spelling. If only a short one is left, the descriptions have
   to agree, otherwise the flag was given to another option (`flag-rebound`).
3. A flag that is gone is compared with the new flags of the page. A close match is
   reported as a rename, with the replacement, unless a flag that both versions have fits
   as well.
4. The same finding on a command and on the commands below it is reported once.

## How a flag is tried

Parsers differ in when they print their help, so the order of the words decides what an
answer means. For each command, a made-up option finds the form that works:

| Form | Unknown option | Known option | Parsers |
| --- | --- | --- | --- |
| `tool --help --flag` | error | help | cobra, click |
| `tool --flag --help --help` | error | help | clap, Go, optparse, GNU |
| `tool --flag=1 --help --help`, or `--flag` without its value | help | error | argparse |

A single dash with several letters, such as `-ac`, gives no answer in the third form:
argparse reads `-ac=1` as `-a` with a value.

The help flag is there twice because an option may take the next word as its value. The
third form misuses the option on purpose; a listed option shows first that misuse is
noticed. If no form tells the two apart, the finding is not tried.

An answer counts as a refusal only if it is worded like the one for the made-up option.
Anything else that is no help page is unclear. A flag that the program may only read as
short for a longer one is unclear too.

Accepted findings become risky instead of breaking: the script runs today, but it uses
something that is no longer documented.

`model.rs` and `report.rs` are file formats. Changing a field needs a reason in the
pull request, and an incompatible change needs a new `SCHEMA` number.
