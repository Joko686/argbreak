//! Turns what the user typed into a program to run.

use std::env;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Name as scripts type it, without directory or extension.
    pub name: String,
    pub program: PathBuf,
    /// Fixed arguments, as in `python -m pip`.
    pub args: Vec<String>,
}

/// Programs that run another program given as argument.
const LAUNCHERS: &[&str] = &[
    "python", "python3", "py", "node", "deno", "bun", "ruby", "perl", "php", "bash", "sh", "java", "npx",
    "uvx", "pipx",
];

impl Target {
    /// Accepts a path, a name on `PATH`, or a command line such as
    /// `python -m pip`. A path with spaces that exists is taken as one path.
    /// The program in this file, whatever the file is called.
    pub fn file(name: &str, program: &Path) -> Self {
        Self { name: name.to_owned(), program: program.to_owned(), args: Vec::new() }
    }

    pub fn parse(command: &str) -> Result<Self, String> {
        let command = command.trim();
        let mut words = if Path::new(command).is_file() { vec![command.to_owned()] } else { split(command)? };
        if words.is_empty() {
            return Err("the command is empty".into());
        }
        let first = words.remove(0);
        let program = find(&first).ok_or_else(|| format!("`{first}` was not found"))?;
        let name = name(&first, &words);
        // The program runs in another directory, so existing files need full paths.
        for word in &mut words {
            let path = Path::new(word.as_str());
            if !word.starts_with('-')
                && path.is_file()
                && let Ok(full) = std::path::absolute(path)
            {
                *word = full.to_string_lossy().into_owned();
            }
        }
        Ok(Self { name, program, args: words })
    }
}

fn name(first: &str, words: &[String]) -> String {
    let own = stem(first);
    let is_launcher = LAUNCHERS.contains(&own.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
        || LAUNCHERS.contains(&own.as_str());
    if is_launcher {
        let script = words.iter().find(|w| !w.starts_with('-'));
        if let Some(script) = script {
            return stem(script);
        }
    }
    own
}

/// File name without directory and program ending.
pub fn stem(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = file.to_ascii_lowercase();
    for ending in [".exe", ".cmd", ".bat", ".com", ".py", ".js", ".mjs", ".rb", ".pl", ".sh", ".jar"] {
        if lower.ends_with(ending) && lower.len() > ending.len() {
            return file.get(..file.len() - ending.len()).unwrap_or(file).to_owned();
        }
    }
    file.to_owned()
}

/// Splits at blanks, honouring single and double quotes. Backslashes stay as they
/// are because they separate Windows paths.
fn split(command: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err(format!("unclosed quote in `{command}`"));
    }
    words.extend(word);
    Ok(words)
}

fn find(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if program.contains(['/', '\\']) || path.is_absolute() {
        return with_extension(path).and_then(|p| std::path::absolute(p).ok());
    }
    // A bare file name in the current directory, as in `argbreak old.exe new.exe`.
    on_path(program).or_else(|| with_extension(path)).and_then(|p| std::path::absolute(p).ok())
}

/// The installed program that a script gets when it says `name`.
pub fn on_path(name: &str) -> Option<PathBuf> {
    let dirs = env::var_os("PATH")?;
    env::split_paths(&dirs).find_map(|dir| with_extension(&dir.join(name)))
}

/// Whether this file is a program that can be started.
#[cfg(windows)]
pub fn is_program(path: &Path) -> bool {
    let ending = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    ending.is_some_and(|e| ENDINGS.contains(&e.as_str())) && path.is_file()
}

#[cfg(not(windows))]
pub fn is_program(path: &Path) -> bool {
    with_extension(path).is_some()
}

#[cfg(windows)]
const ENDINGS: [&str; 4] = ["exe", "cmd", "bat", "com"];

#[cfg(windows)]
fn with_extension(path: &Path) -> Option<PathBuf> {
    if path.extension().is_some() && path.is_file() {
        return Some(path.to_owned());
    }
    ENDINGS.iter().find_map(|ending| {
        let mut full = path.as_os_str().to_owned();
        full.push(".");
        full.push(ending);
        let full = PathBuf::from(full);
        full.is_file().then_some(full)
    })
}

#[cfg(not(windows))]
fn with_extension(path: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let meta = path.metadata().ok()?;
    (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_a_shell_but_keeps_backslashes() {
        assert_eq!(split(r#"C:\a\b.exe "x y" 'z'"#).unwrap(), [r"C:\a\b.exe", "x y", "z"]);
        assert!(split("a \"b").is_err());
        assert_eq!(split("a ''").unwrap(), ["a", ""]);
    }

    #[test]
    fn names_without_directory_and_extension() {
        let words = |w: &[&str]| w.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(name(r"C:\x\Tool.EXE", &[]), "Tool");
        assert_eq!(name("/usr/bin/rg", &[]), "rg");
        assert_eq!(name("python3.12", &words(&["-m", "pip"])), "pip");
        assert_eq!(name("node", &words(&["dist/cli.js"])), "cli");
        assert_eq!(name("tool-1.2", &[]), "tool-1.2");
    }

    #[test]
    fn missing_programs_are_an_error() {
        assert!(Target::parse("definitely-not-a-program-7f3a").is_err());
        assert!(Target::parse("  ").is_err());
    }
}
