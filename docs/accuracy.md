# Accuracy

How well does reading help text work on real releases? These are five pairs of published
binaries, compared on Windows. Every breaking or risky finding was checked by hand against
the program itself, its changelog or its source code.

| Program | Versions | Commands | Flags | Breaking | Risky | Help lines not read |
| --- | --- | --- | --- | --- | --- | --- |
| ripgrep | 13.0.0 → 14.1.1 | 1 → 1 | 136 → 146 | 0 | 2 | 3 → 3 |
| ruff | 0.1.15 → 0.9.0 | 9 → 13 | 98 → 135 | 3 | 0 | 0 → 0 |
| Black | 22.12.0 → 25.1.0 | 1 → 1 | 26 → 29 | 0 | 3 | 0 → 0 |
| pip | 23.0 → 25.3 | 18 → 19 | 560 → 623 | 12 | 5 | 4 → 5 |
| GitHub CLI | 2.20.0 → 2.60.0 | 139 → 185 | 737 → 1053 | 11 | 3 | 2 → 2 |

GitHub CLI also has one command per version, `help`, that argbreak never opens.

## Breaking: 26 findings

Each one was tried with the new version of the program.

- **11 break a script at once.** The program stops with an error: `--show-source`,
  `--no-show-source` and `--output-format text` in ruff, and eight options of pip such as
  `--global-option`, `--install-option` and `--no-use-pep517`.
- **15 are gone from the help but still accepted.** GitHub CLI hides all eleven old flags,
  such as `--confirm` (now `--yes`) and `-r` (now `-R`), and warns when they are used. pip
  silently accepts `--no-python-version-warning` and, in three commands, `--use-pep517`.
  Changing the script is right, but not urgent. Help text cannot tell the two cases apart.

### With `--probe`

The same 26 findings, with the new version asked about each of them:

| Program | Findings | Rejected, stays breaking | Still accepted, now risky | No answer |
| --- | --- | --- | --- | --- |
| ruff | 3 | 3 | 0 | 0 |
| pip | 12 | 8 | 4 | 0 |
| GitHub CLI | 11 | 0 | 11 | 0 |
| **Together** | **26** | **11** | **15** | **0** |

All 26 answers match the trial by hand, so none of the 15 false alarms is left under
"breaking" and no real break was lost. What `--probe` did not improve: the risky findings
and the misses below. It asks about findings, so it cannot find new ones.

These programs use clap, optparse and cobra. argparse was tried with a script written for it;
click and programs that never complain
are covered by tests with small programs, not by this measurement.

## Risky: 13 findings

- **5 are real changes:** the default of `--progress-bar` in three commands of pip, the
  default of `--exclude` in Black, and `gh browse --commit`, which now accepts a value.
- **8 are only new wording.** The default is the same but the text states it differently,
  or the `help` command is no longer listed. argbreak marked seven of them as uncertain.
  The other one is `gh repo sync --branch`, where "main branch" became "default branch".

## Missed

These are in the changelogs and argbreak did not report them:

- `--format` was removed from `ruff rule` and `ruff linter`. It was an undocumented alias.
- `--experimental-string-processing` was removed from Black. It was hidden from the help.
- ripgrep 14 combines `-A`, `-B` and `-C` in a new way. The flags look the same.

This list covers what a search for flags in the changelogs turned up. It may not be complete.

## Try it yourself

```sh
argbreak path/to/old/rg path/to/new/rg --all
argbreak path/to/old/gh path/to/new/gh --probe --all
```

Changelogs: [ripgrep](https://github.com/BurntSushi/ripgrep/blob/14.1.1/CHANGELOG.md),
[ruff](https://github.com/astral-sh/ruff/blob/0.9.0/BREAKING_CHANGES.md),
[Black](https://github.com/psf/black/blob/25.1.0/CHANGES.md),
[pip](https://github.com/pypa/pip/blob/25.3/NEWS.rst),
[GitHub CLI](https://github.com/cli/cli/releases).
