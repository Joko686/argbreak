# clap fixture

`app.rs` is a small program. The pages are its output with clap 4.6.10. `-h`
pages end in `-short.txt`, `--help` pages in `-long.txt`. They were written on
Windows, so the usage lines say `gizmo.exe`.

To write them again, put `app.rs` into `src/main.rs` of a new package with
`clap = { version = "4", features = ["env", "string"] }` and run it with `-h`,
`--help`, `init -h`, `init --help`, `run -h` and `run --help`.
