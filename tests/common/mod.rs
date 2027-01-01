//! Help pages in a temporary directory, served by `examples/fakecli.rs`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct Pages {
    dir: PathBuf,
}

impl Pages {
    /// `pages` maps names such as `root` or `remote-add` to their help text.
    pub fn new(pages: &[(&str, &str)]) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("argbreak-test-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in pages {
            std::fs::write(dir.join(format!("{name}.txt")), text).unwrap();
        }
        Self { dir }
    }

    /// What a program left in its own directory, if it did.
    #[allow(dead_code)]
    pub fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(name)).ok()
    }

    /// The command line that serves these pages.
    pub fn command(&self) -> String {
        let binaries = Path::new(env!("CARGO_BIN_EXE_argbreak")).parent().unwrap();
        let program = binaries.join("examples").join(format!("fakecli{}", std::env::consts::EXE_SUFFIX));
        assert!(program.is_file(), "run `cargo test` or `cargo build --examples` first");
        format!("\"{}\" \"{}\"", program.display(), self.dir.display())
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
