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
   only passes help flags or `help`. Not even `--version`.
4. **No panics.** Help text and scripts are untrusted input. `unwrap`, `expect`,
   indexing and string slicing are denied outside tests, `unsafe` everywhere.
5. **Same input, same output.** No timestamps, no paths, no hash map order.
6. **Few dependencies.** `clap`, `serde`, `serde_json`, `terminal_size`.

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
| `diff.rs` | Two interfaces to a report |
| `scan.rs` | Script lines a report affects |
| `render/` | Output |

`model.rs` and `report.rs` are file formats. Changing a field needs a reason in the
pull request, and an incompatible change needs a new `SCHEMA` number.
