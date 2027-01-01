# Changelog

Versions follow [semantic versioning](https://semver.org). Before 1.0, a new minor
version can contain breaking changes.

## Unreleased

- `--probe` starts the new version with the options and commands that seem gone. What it
  still accepts is reported as risky instead of breaking
- JSON findings have a `probe` field with the answer, the command line and the message
- `--progress json` reports how far a run is, for programs that drive argbreak
- Ctrl+C, signals and the input line `cancel` stop the started programs and clean up (exit 130)

## 0.1.0

First release.

- Compare two versions of a program by their help pages, subcommands included
- Knows the help layouts of clap, cobra, argparse, click, Typer, commander, Go's `flag`
  and npm, and reads others by common conventions
- Verdict for every change (breaking, risky, compatible) and a suggested version bump
- `scan` finds the lines in scripts, CI files, Dockerfiles and Markdown that a change breaks
- `snapshot` and `check` keep the interface as a file in the repository
- Output for terminals, as Markdown for pull requests, and as JSON
- GitHub Action that comments on pull requests
- Help lines that could not be read are reported instead of ignored
