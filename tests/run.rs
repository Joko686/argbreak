//! What a started program gets to see, and what comes back.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::time::Duration;

use argbreak::run::{self, Limits, Output, Scratch, Surroundings};
use argbreak::target::Target;
use common::Pages;

fn run(surroundings: Surroundings<'_>) -> Output {
    let pages = Pages::new(&[("root", "!env")]);
    let target = Target::parse(&pages.command()).unwrap();
    let args = [target.args, vec!["--help".into()]].concat();
    let limits = Limits { timeout: Duration::from_secs(20), output: 1 << 20 };
    run::capture(&target.program, &args, &std::env::temp_dir(), surroundings, limits).unwrap()
}

/// Names in upper case, because Windows does not tell them apart.
fn variables(output: &Output) -> BTreeMap<String, String> {
    let pairs = output.stdout.lines().filter_map(|l| l.split_once('='));
    pairs.map(|(name, value)| (name.to_uppercase(), value.to_owned())).collect()
}

#[test]
fn the_exit_code_comes_back() {
    assert_eq!(run(Surroundings::Inherited).status, Some(7));
}

#[test]
fn a_sealed_program_sees_no_settings_and_no_secrets() {
    let home = Scratch::new().unwrap();
    // Cargo sets this one for every test, so it stands for anything private.
    let private = "CARGO_MANIFEST_DIR";
    assert!(variables(&run(Surroundings::Inherited)).contains_key(private));

    let sealed = variables(&run(Surroundings::Sealed { home: home.path() }));
    assert!(!sealed.contains_key(private));
    for name in ["HOME", "USERPROFILE", "APPDATA", "XDG_CONFIG_HOME", "TMPDIR", "TEMP"] {
        assert_eq!(sealed[name], home.path().to_string_lossy(), "{name}");
    }
    assert_eq!(sealed["HTTPS_PROXY"], "http://127.0.0.1:9");
    assert_eq!(sealed["NO_COLOR"], "1");
    assert!(sealed.contains_key("PATH"));
}
