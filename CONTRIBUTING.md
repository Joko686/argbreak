# Contributing

The most useful contribution is a help text that argbreak reads wrongly:

```sh
tool --help | argbreak parse --name tool
```

Open an issue with the text and what you expected.

## Working on the code

[docs/design.md](docs/design.md) has the rules and the map of the code. Before a
pull request, run what CI runs:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests that need a program use `examples/fakecli.rs`, which prints help pages from
a directory. Do not commit help text of other projects unless their licence
allows it; write a small page in the same layout instead.
