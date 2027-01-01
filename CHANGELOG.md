# Changelog

Versions follow [semantic versioning](https://semver.org). Before 1.0, a new minor
version can contain breaking changes.

## Unreleased

- `--probe` starts the new version with the options and commands that seem gone. What it
  still accepts is reported as risky instead of breaking
- Fixed: clap shows the current value of environment variables in its help, as in
  `[env: TOKEN=...]`. These values are no longer stored in snapshots or shown. Check
  snapshots made with 0.1.0 if your program reads secrets from the environment
- Fixed: an argparse option with a single allowed value, as in `--style {red}`, was read as
  one that takes any value, so values that were removed went unnoticed
- `installed` finds the installed programs that scripts use, compares them with downloaded
  new versions and shows the lines that an update would break
- Reads the help of cobra programs that use fang, such as goreleaser 2
- Fixed: a flag that now takes an optional value after `=`, as in `--wait[=MODE]`, was
  reported as risky, although old calls keep working. `--wait MODE` is now breaking
- Fixed: a new flag was suggested as the new name of a removed one when it only belonged to
  the same family, such as `--yaml-indent-width` for `--json-indent-size`
- Fixed: when the help of a command could not be read, its subcommands were reported as moved
  to another command that has one of the same name
- Calls such as `yq '.image.tag = 1' values.yaml` are followed, although the help of yq only
  lists commands
- When a program changed how it prints its help, arguments that seem to be required or gone
  are reported as a doubt
- Fixed: `<none|NUMBER>` was taken for a list of two allowed values
- Fixed: a short flag that a help page lists twice joined two different flags into one
- JSON findings have a `probe` field with the answer, the command line and the message
- `--report FILE` writes the result of `diff`, `scan` or `check` as a self-contained
  HTML page or as Markdown, to open, attach or send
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
