# Accuracy

How well does reading help text work on real releases? Thirteen pairs of published
versions were compared, in two rounds:

| | Breaking by help alone | Of these real | Breaking with `--probe` | Of these real |
| --- | --- | --- | --- | --- |
| Round 1, five updates | 26 | 11 | 11 | 11 |
| Round 2, eight updates | 192 | 85 | 106 | 85 |
| **Together** | **218** | **96** | **117** | **96** |

So the help text alone raises a false alarm in more than half of the cases. With `--probe`
about one in five is left, and no real break was lost.

Round 2 was also used to find mistakes in argbreak. Its numbers were taken after more than
ten of them were fixed, so an update that nobody has looked at yet may do worse. The mistakes that
are left are listed below.

## Round 1: five updates

Compared on Windows. Every breaking or risky finding was checked by hand against the
program itself, its changelog or its source code.

| Program | Versions | Commands | Flags | Breaking | Risky | Help lines not read |
| --- | --- | --- | --- | --- | --- | --- |
| ripgrep | 13.0.0 → 14.1.1 | 1 → 1 | 136 → 146 | 0 | 2 | 3 → 3 |
| ruff | 0.1.15 → 0.9.0 | 9 → 13 | 98 → 135 | 3 | 0 | 0 → 0 |
| Black | 22.12.0 → 25.1.0 | 1 → 1 | 26 → 29 | 0 | 3 | 0 → 0 |
| pip | 23.0 → 25.3 | 18 → 19 | 560 → 623 | 12 | 5 | 4 → 5 |
| GitHub CLI | 2.20.0 → 2.60.0 | 139 → 185 | 737 → 1053 | 11 | 2 | 2 → 2 |

GitHub CLI also has one command per version, `help`, that argbreak never opens.

### Breaking: 26 findings

Each one was tried with the new version of the program.

- **11 break a script at once.** The program stops with an error: `--show-source`,
  `--no-show-source` and `--output-format text` in ruff, and eight options of pip such as
  `--global-option`, `--install-option` and `--no-use-pep517`.
- **15 are gone from the help but still accepted.** GitHub CLI hides all eleven old flags,
  such as `--confirm` (now `--yes`) and `-r` (now `-R`), and warns when they are used. pip
  silently accepts `--no-python-version-warning` and, in three commands, `--use-pep517`.
  Changing the script is right, but not urgent. Help text cannot tell the two cases apart.

#### With `--probe`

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

### Risky: 12 findings

- **4 are real changes:** the default of `--progress-bar` in three commands of pip and the
  default of `--exclude` in Black.
- **8 are only new wording.** The default is the same but the text states it differently,
  or the `help` command is no longer listed. argbreak marked seven of them as uncertain.
  The other one is `gh repo sync --branch`, where "main branch" became "default branch".

### Missed

These are in the changelogs and argbreak did not report them:

- `--format` was removed from `ruff rule` and `ruff linter`. It was an undocumented alias.
- `--experimental-string-processing` was removed from Black. It was hidden from the help.
- ripgrep 14 combines `-A`, `-B` and `-C` in a new way. The flags look the same.

This list covers what a search for flags in the changelogs turned up. It may not be complete.

## Round 2: eight updates

Measured on Linux by the job [Real updates](../.github/workflows/accuracy.yml), which
downloads the versions in [updates.tsv](../accuracy/updates.tsv).

| Program | Versions | Commands | Flags | Breaking by help | Breaking with `--probe` | Of these real | Risky |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Biome | 1.9.4 → 2.6.12 | 17 → 23 | 330 → 579 | 45 | 45 | 44 | 10 |
| Deno | 1.46.3 → 2.9.10 | 24 → 115 | 487 → 1764 | 65 | 1 | 1 | 93 |
| fd | 8.7.1 → 10.5.2 | 1 → 1 | 50 → 55 | 0 | 0 | 0 | 1 |
| Flake8 | 5.0.4 → 6.1.0 | 1 → 1 | 41 → 40 | 1 | 1 | 1 | 2 |
| golangci-lint | 1.64.8 → 2.16.0 | 17 → 20 | 115 → 142 | 23 | 22 | 22 | 3 |
| GoReleaser | 1.26.2 → 2.20.7 | 12 → 13 | 65 → 60 | 1 | 1 | 1 | 9 |
| Helm | 3.22.2 → 4.3.3 | 58 → 60 | 1353 → 1581 | 17 | 7 | 7 | 11 |
| isort | 4.3.21 → 5.13.2 | 1 → 1 | 59 → 99 | 40 | 29 | 9 | 13 |
| **Together** | | | | **192** | **106** | **85** | **142** |

### How it was checked

[recheck.py](../accuracy/recheck.py) does not use argbreak's judgement. It asks the new
version about every option that the old help lists, also about those without a finding, and
compares the answer with that to a made-up option. Of about 2300 options without a finding,
all but one were still accepted. What it disagreed on was looked up in the changelog or the source
code. Findings about defaults, arguments and allowed values were read by hand.

### The 21 false alarms

- **20 in isort.** Version 5 rewrites old options such as `-ac` to `--ac` before it reads
  them, and prints its help without a word about options it does not know. `--probe`
  answers "unclear" here, and an unclear finding stays breaking.
- **1 in Biome:** `biome search --stdin-file-path` is hidden but still accepted. Biome prints
  its help whatever else is asked, so `--probe` has no answer for any of its 45 findings.

### Risky: 142 findings

- **86 are gone from the help but still accepted.** Accepted is not the same as working:
  `isort -rc` and `deno run --unstable` are read and then ignored.
- **4 are other real changes**, such as the timeout of golangci-lint, which is now off by
  default.
- **52 are only new wording or another layout.** 51 of them are marked as uncertain. Deno, for
  example, now prints `<PACKAGES>...` where it printed `[packages]...`, and both versions
  fail without a package.

### Missed

The recheck found one option that stopped working without a finding: GoReleaser 2.20 still
lists `-v` for `--version`, but answers "unknown shorthand flag". argbreak trusts the help.

Other changes that do not show in the list of options stay invisible too. These are from the
changelogs:

- `helm install --post-renderer` now takes the name of a plugin instead of a program.
- `M` no longer means month in `fd --changed-within`.
- `deno test --jobs` and other options are gone. The old version no longer listed them.
- isort 5, golangci-lint 2 and GoReleaser 2 also changed their configuration files or what
  they do by default.

## Try it yourself

```sh
argbreak path/to/old/rg path/to/new/rg --all
argbreak path/to/old/gh path/to/new/gh --probe --all
```

Round 2 starts many downloaded programs, so run it in a container:

```sh
accuracy/measure.sh target/release/argbreak results
```

Changelogs: [ripgrep](https://github.com/BurntSushi/ripgrep/blob/14.1.1/CHANGELOG.md),
[ruff](https://github.com/astral-sh/ruff/blob/0.9.0/BREAKING_CHANGES.md),
[Black](https://github.com/psf/black/blob/25.1.0/CHANGES.md),
[pip](https://github.com/pypa/pip/blob/25.3/NEWS.rst),
[GitHub CLI](https://github.com/cli/cli/releases),
[Biome](https://biomejs.dev/guides/upgrade-to-biome-v2/),
[Deno](https://github.com/denoland/deno/blob/main/Releases.md),
[fd](https://github.com/sharkdp/fd/blob/v10.5.2/CHANGELOG.md),
[Flake8](https://flake8.pycqa.org/en/latest/release-notes/6.0.0.html),
[golangci-lint](https://golangci-lint.run/docs/product/migration-guide/),
[GoReleaser](https://goreleaser.com/blog/goreleaser-v2/),
[Helm](https://helm.sh/docs/overview/),
[isort](https://github.com/PyCQA/isort/blob/5.13.2/CHANGELOG.md).
