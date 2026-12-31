# argparse fixture

`app.py` is a small program. The pages are its output with Python 3.12 and 80
columns. Run `sh generate.sh` in this directory to write them again.

| Page | Command |
| --- | --- |
| `root.txt` | `gizmo --help` |
| `init.txt` | `gizmo init --help` |
| `run.txt` | `gizmo run --help` |
| `bare.txt` | subcommands without help texts |

`run-3.13.txt` was edited by hand from `run.txt`: Python 3.13 writes
`-o, --output, --out-file OUTPUT` instead of repeating the value.
