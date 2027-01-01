# Driving argbreak from a program

`--json` (short for `--format json`) prints the result on standard output.
`--progress json` reports on standard error how far the run is. Both work with
`diff`, the short form `argbreak OLD NEW`, `scan`, `check` and `installed`.
`snapshot` takes `--progress` and always writes JSON.

## The result

One object, as [`src/report.rs`](../src/report.rs) defines it. Fields marked
"optional" are left out when they have no value.

| Field | Meaning |
| --- | --- |
| `schema` | Version of this format, `1`. It is raised on incompatible changes |
| `old`, `new` | The two versions that were compared |
| `findings` | What changed, sorted by severity, then command, then subject |
| `semver` | `suggested` is `patch`, `minor` or `major`. `actual` (optional) is the step between the two version numbers |
| `scan` | Only with `scan`: the script lines that are affected |

`old` and `new`: `name`, `version` (optional), `commands`, `flags`, `lines`
(`total` help lines and `uncertain` ones) and `doubts` (optional): what could not
be read, each with `command` and `kind`. The kind `unread` has a `reason`, the
kind `line` has `line`, `text` and `reason`.

A finding:

| Field | Meaning |
| --- | --- |
| `severity` | `breaking`, `risky` or `compatible` |
| `kind` | What happened, such as `flag-removed` or `default-changed` |
| `command` | Command path, `""` for the program itself |
| `subject` | The flag, argument or command, as a script would type it |
| `message` | One sentence for people |
| `before`, `after`, `replacement` | Optional. The old and new form, and what to use instead |
| `uncertain` | Optional, `true` if unread help text may explain the finding away |
| `probe` | Optional, only with `--probe` |

`probe`: `answer` is `accepted`, `rejected`, `unclear` or `not-tried`. `command`
(optional) is the command line that gave the answer, `detail` (optional) what the
program said or why it was not asked.

`scan`: `files` searched, `calls` of the program, `hits` and `unresolved`. A hit
has `file`, `line`, `column` and `width` (in characters, the column starts at 1),
`text` (the line) and `finding`. An unresolved call has `file`, `line`, `text` and
`reason`.

`installed` prints another object: `schema`, `programs` and `without_new`. Both
lists hold `name`, `installed` (the file) and `calls`. An entry of `programs` also
has `new` (optional) and either `report` (the object above) with `scan`, or
`error`.

An example from the program the tests use, `examples/fakecli.rs` under the name
`gizmo`, where `--force` is gone in 1.5.0 and a script still uses it:

```json
{
  "schema": 1,
  "old": { "name": "gizmo", "version": "1.4.0", "commands": 1, "flags": 2,
           "lines": { "total": 5, "uncertain": 0 } },
  "new": { "name": "gizmo", "version": "1.5.0", "commands": 1, "flags": 1,
           "lines": { "total": 4, "uncertain": 0 } },
  "findings": [
    {
      "severity": "breaking",
      "kind": "flag-removed",
      "command": "",
      "subject": "--force",
      "message": "--force was removed",
      "before": "--force",
      "probe": {
        "answer": "rejected",
        "command": "gizmo --help --force",
        "detail": "error: unknown option '--force'"
      }
    }
  ],
  "semver": { "suggested": "major", "actual": "minor" },
  "scan": {
    "files": 1,
    "calls": 1,
    "hits": [
      {
        "file": "scripts/deploy.sh",
        "line": 2,
        "column": 7,
        "width": 7,
        "text": "gizmo --force --out dist",
        "finding": {
          "severity": "breaking",
          "kind": "flag-removed",
          "command": "",
          "subject": "--force",
          "message": "--force was removed",
          "before": "--force",
          "probe": {
            "answer": "rejected",
            "command": "gizmo --help --force",
            "detail": "error: unknown option '--force'"
          }
        }
      }
    ],
    "unresolved": []
  }
}
```

## Progress

With `--progress json`, each progress line is one object with exactly these
fields:

| Field | Meaning |
| --- | --- |
| `event` | `started`, `step` or `finished` |
| `name` | `compare` for the whole run, otherwise a phase |
| `done` | Things done in this phase. It never falls and never exceeds `total` |
| `total` | Things to do, or `null` while that is not known |
| `message` | For display only. Its wording can change |

`compare` is the whole run, also for `snapshot` and `check`. Its `started` is the
first line and its `finished` the last one, written just before the result. It
counts phases.

| Phase | Counts | Notes |
| --- | --- | --- |
| `read-old`, `read-new` | help pages | Both run at once, so their lines mix. `total` is the number of pages known so far and can grow. A snapshot file is one step |
| `scan` | files | |
| `probe` | questions | Only with `--probe`. `total` can be `0` |
| `programs` | compared programs | Only with `installed`, `message` is the program name |

`snapshot` has `read-new` alone, `check` has `read-old`, `read-new` and with
`--probe` also `probe`.

`installed` has the phase `programs` and inside it, for each program, `read-old`,
`read-new`, `scan` and with `--probe` also `probe`. So these names repeat, each
time with `started` and counts from zero. A program that cannot be compared
leaves its phase without `finished`, and the next one starts.

A phase writes at most about ten `step` lines a second. Its last state is always
written. A run or phase that fails has no `finished`.

Standard error also carries plain text: `argbreak: warning: ...`, and on failure
one line `argbreak: ...`. A mistake in the command line itself is explained in
several lines. Treat every line that does not start with `{` as text.

The lines of the run above:

```json
{"event":"started","name":"compare","done":0,"total":4,"message":"started"}
{"event":"started","name":"read-old","done":0,"total":1,"message":"started"}
{"event":"started","name":"read-new","done":0,"total":1,"message":"started"}
{"event":"step","name":"read-new","done":1,"total":1,"message":"read the help of gizmo"}
{"event":"finished","name":"read-new","done":1,"total":1,"message":"finished"}
{"event":"step","name":"read-old","done":1,"total":1,"message":"read the help of gizmo"}
{"event":"finished","name":"read-old","done":1,"total":1,"message":"finished"}
{"event":"started","name":"scan","done":0,"total":null,"message":"started"}
{"event":"step","name":"scan","done":0,"total":1,"message":"files to search: 1"}
{"event":"step","name":"scan","done":1,"total":1,"message":"searched deploy.sh"}
{"event":"finished","name":"scan","done":1,"total":1,"message":"finished"}
{"event":"started","name":"probe","done":0,"total":null,"message":"started"}
{"event":"step","name":"probe","done":0,"total":1,"message":"questions to ask: 1"}
{"event":"step","name":"probe","done":1,"total":1,"message":"asked about gizmo"}
{"event":"finished","name":"probe","done":1,"total":1,"message":"finished"}
{"event":"finished","name":"compare","done":4,"total":4,"message":"finished"}
```

Read standard error while the program runs, or it can stall on a full pipe.
Closing the pipe is fine: argbreak carries on without the lines.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Nothing at or above `--fail-on`. `snapshot` and `check --update` succeeded |
| 1 | Findings at or above `--fail-on`. The result is complete |
| 2 | Error. No result, with two exceptions below |
| 130 | Cancelled. No result |

`installed` exits with 2 and still prints its result if some program could not be
compared. A `--report` file that cannot be written also gives 2 after the result,
and then `compare` has no `finished`.

## Cancelling

Write `cancel` and a line break to standard input, wait up to two seconds, then
kill the process. Input is only read with `--progress json`, and its end does not
cancel anything.

Ctrl+C cancels too, on Unix also `SIGTERM` and `SIGHUP`, on Windows also
Ctrl+Break. A Windows program that starts argbreak in its own process group can
send it Ctrl+Break (`CTRL_BREAK_EVENT`) through a console they share; Ctrl+C
does not reach such a group.

A cancelled run stops the programs it started, with their children, removes its
temporary directories and exits with 130. It prints no result. If the cancel
arrives while the result is being written, ignore what came.

Ending the programs takes longer on a busy machine: on Windows it was measured at
up to 2.7 seconds while four test runs worked at once.

A child of a program that has already ended is not stopped. On Windows, a child
that a program starts at the very moment of the cancel can survive too.

A run that is killed cannot clean up. A later run removes its `argbreak-*`
directories in the temporary folder once they are a day old.
