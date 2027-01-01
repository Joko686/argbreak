<h1 align="center">argbreak</h1>

<p align="center">
  Will the new version of a command-line program break your scripts?<br>
  argbreak compares both versions and points at the lines.
</p>

<p align="center">
  <a href="https://github.com/Joko686/argbreak/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Joko686/argbreak/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/Joko686/argbreak/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Joko686/argbreak?color=2f81f7"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-2f81f7"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/scan-dark.svg">
    <img alt="argbreak shows the workflow line that breaks when ruff is updated from 0.1.15 to 0.9.0" src="docs/assets/scan-light.svg">
  </picture>
</p>

It reads the `--help` pages of both versions, subcommands included, and reports what
changed for someone who already calls the program: removed and renamed flags, flags
that now need a value, new required arguments, other defaults, fewer allowed values.
It needs no source code. It knows the layouts of clap, cobra, argparse, click, Typer,
commander, Go's `flag` and npm, and reads other help pages by the conventions they share.

- **For users of a tool:** check an update before it reaches your CI, Dockerfiles and scripts.
- **For authors of a tool:** see in every pull request what it does to your users, and
  whether the version number says so.

## Install

Download a binary for Linux, macOS or Windows from the
[latest release](https://github.com/Joko686/argbreak/releases/latest), or build it with
Rust 1.88 or newer:

```sh
cargo install --locked --git https://github.com/Joko686/argbreak
```

## Use

```sh
argbreak old/gh new/gh                       # what changed
argbreak scan old/gh new/gh .github scripts  # which of my lines are affected
argbreak old/gh new/gh --format markdown     # for a pull request
argbreak old/gh new/gh --json                # for another program
argbreak old/gh new/gh --probe               # does it still accept what seems gone?
argbreak scan old/gh new/gh . --report gh.html  # a page to attach to an issue
```

A comparison looks like this, here with two small snapshots of a made-up program `gizmo`:

<!-- redtape files=tests/action exit=1 -->
```console
$ argbreak old.json new.json
gizmo

BREAKING  2
  gizmo deploy  --confirm was renamed to --yes
                --wait now needs a value and takes the next word as such

RISKY  1
  gizmo deploy  the default of --region changed from eu to us

1 compatible change hidden, show it with --all

suggested bump  major
```

`--report FILE` writes one document about the comparison in addition to the normal
output, as HTML or Markdown by the ending of the file: each breaking and risky change
with the affected script lines, the old and the new help entry as argbreak read them,
and a command to try it. The HTML file needs no network and no scripts. Personal paths
are shortened and the values that clap prints in `[env: ...]` are left out, but read a
report before you send it: it quotes your script lines.

A version can be a path, a command line such as `"python -m pip"`, or a snapshot file:

```sh
argbreak snapshot ./mytool -o mytool.json    # commit this file
argbreak check mytool.json ./mytool          # later: what did we change?
argbreak check mytool.json ./mytool --update # accept the change
```

| Verdict | Meaning | Examples |
| --- | --- | --- |
| **breaking** | A call that worked before can fail or do something else | flag gone from the help, `-f` now belongs to another option, `--wait` now needs a value |
| **risky** | It still runs, but the result can differ | another default, flag is now deprecated |
| **compatible** | Old calls keep working | new flag, new alias, more allowed values |

### Before you update installed programs

```sh
argbreak installed .github scripts                  # which installed programs do they use?
argbreak installed .github scripts --new downloads  # what would the new versions break?
```

`installed` finds the calls in your files that lead to a program on your `PATH`. Put the
new versions into a directory, unpacked but not installed, and name it with `--new`. A
file such as `gh_2.95.0_linux_amd64` or `gh-2.95/bin/gh` belongs to `gh`. argbreak compares
each pair and shows the affected lines. It downloads and installs nothing, and it only
starts programs that have a new version to compare with. `--report update.html` writes one
page per program, `update-gh.html` for example.

Files that are not self-contained, such as the start script of a Python package, need
their environment around them: name the script inside a virtual environment with the new
version.

### Exit status

The exit status is 0 when nothing reaches `--fail-on` (default `breaking`), 1 when
something does, and 2 for errors. With `scan` and `installed`, only changes that your files
use count. `installed` also ends with 2 if a program could not be compared and no other one
breaks.

Programs that drive argbreak: [docs/json.md](docs/json.md) has the result, progress lines and cancelling.

`scan` reads shell scripts, CI workflows, Dockerfiles, Makefiles, `package.json` and code
blocks in Markdown. It understands wrappers such as `sudo` or `xargs`, line continuations
and `$(...)`. Calls it cannot resolve, such as `$TOOL --force`, are listed as unresolved.

## In CI

```yaml
on: pull_request
permissions:
  contents: read
  pull-requests: write

jobs:
  interface:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: make build
      - uses: Joko686/argbreak@v0.2.0
        with:
          old: mytool.json      # the committed snapshot
          new: ./build/mytool
          scripts: |            # optional
            docs
            examples
```

The action writes one comment on the pull request and keeps it up to date. If the token
may not write, as in pull requests from forks, the report is in the job summary. All
inputs are described in [action.yml](action.yml).

## What it can and cannot see

argbreak knows what the help text says, nothing more.

- **Undocumented flags are invisible.** If a flag is dropped from the help, argbreak
  calls it removed, even if the program still accepts it with a warning. `--probe`
  finds that out.
- **Changed behaviour behind the same flag is invisible.** No finding is not a
  guarantee.
- **Help text is written for people.** Lines that argbreak cannot read are counted under
  `NOT READ` and listed with `--all`. If such a line may explain a finding away, the
  finding is marked as uncertain.

In 13 real updates, among them Helm 3 → 4, Deno 1 → 2 and golangci-lint 1 → 2, the help
text alone gives 218 breaking findings, and 96 of them are real. Most of the others are
flags that are hidden but still accepted. With `--probe`, 117 are left, with the same 96
among them. [docs/accuracy.md](docs/accuracy.md) has the details, misses included.

### It runs the program

To read the help, argbreak starts the program once per subcommand, only ever with a help
flag (`--help`, or what you set with `--help-flag`) or with `help` in front. Without
`--probe` it adds no other arguments. Each call gets a time limit, no input, a limit on its output, and an
empty temporary directory to run in.

A badly written program can ignore `--help` and do its real work anyway. That is rare,
but argbreak cannot prevent it. For a program you do not trust, use a container or a
virtual machine, and leave out single commands with `--skip`.

With `--probe`, the new version is also started with the options that seem gone, for example
`gh repo delete --help --confirm`. How it treats a made-up option shows what a refusal looks
like. To keep this harmless:

- Every start has the help flag, so a program that understands it prints its help and stops.
- Options whose name sounds like an action, such as `--purge`, are reported as not tried.
- The program sees an empty home directory and none of your other environment variables, so
  no tokens and no settings. Proxy variables point nowhere, which keeps many programs off
  the network, but not all.
- If it writes a file into its working directory, it is not started again.

An accepted option is one the program still reads. That it still has its old effect is
likely, but not proven.

## Similar tools

- [helpdiff](https://github.com/Nithinfgs/helpdiff) has the same idea in Python: it
  snapshots help output, compares it and finds scripts. Choose it if you prefer a Python
  package without dependencies. argbreak compares two programs in one step, says
  which version bump fits, lists the lines it could not read, and comes as a single binary
  with a GitHub Action.
- [usage](https://usage.jdx.dev) has a `diff` command for its own specification format.
  If you describe your CLI with usage, that is more exact than reading help text.
- `diff <(old --help) <(new --help)` needs no installation. It shows every change of
  wording, does not follow subcommands and leaves the judgement to you.

## Contributing

A help text that is read wrongly is the most useful report. See
[CONTRIBUTING.md](CONTRIBUTING.md), and [docs/design.md](docs/design.md) for how it works.

MIT license.
