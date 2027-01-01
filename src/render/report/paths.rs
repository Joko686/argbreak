//! Takes personal paths out of everything a report shows. A report is sent to
//! other people, and a path often names the user, the employer or a project.

use std::path::Path;

/// The directories that paths are shown relative to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    current: Option<String>,
    home: Option<String>,
}

/// The same on every machine, so they say nothing about anyone.
const SYSTEM: [&str; 11] = [
    "bin",
    "dev",
    "etc",
    "lib",
    "opt",
    "proc",
    "sbin",
    "usr",
    "windows",
    "program files",
    "program files (x86)",
];

/// Parts of a path that are kept when its start is left out.
const KEPT: usize = 2;

/// Stands for the home directory until the path after it has been cut, so that
/// a `~` that the text already had is left alone.
const HOME: char = '\u{1}';

impl Places {
    pub fn new(current: Option<&Path>, home: Option<&Path>) -> Self {
        let text = |path: &Path| {
            let path = slashes(&path.to_string_lossy());
            let path = path.strip_prefix("//?/").unwrap_or(&path).trim_end_matches('/').to_owned();
            // The root alone would match every path.
            (path.len() > 3).then_some(path)
        };
        Self { current: current.and_then(text), home: home.and_then(text) }
    }

    /// Where this process runs.
    pub fn here() -> Self {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        Self::new(std::env::current_dir().ok().as_deref(), home.as_deref().map(Path::new))
    }

    /// A file name, which is a path as a whole, spaces included.
    pub(super) fn file(&self, path: &str) -> String {
        if starts_path(path) {
            self.shorten(path).unwrap_or_else(|| path.to_owned())
        } else {
            path.to_owned()
        }
    }

    /// Running text with every absolute path in it shortened.
    pub(crate) fn scrub(&self, text: &str) -> String {
        // Known directories first: they may contain spaces.
        let mut text = without_env_values(&text.replace(HOME, "\u{fffd}"));
        let home = HOME.to_string();
        for (directory, by) in [(&self.current, "."), (&self.home, home.as_str())] {
            if let Some(directory) = directory {
                for form in forms(directory) {
                    text = replace(&text, &form, by);
                }
            }
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        let mut previous = None;
        while let Some(c) = rest.chars().next() {
            let boundary = previous.is_none_or(|p: char| p.is_whitespace() || "\"'`=([{<>:,;|".contains(p))
                || out.ends_with("file://");
            // The home directory was found above, wherever it stood.
            let boundary = boundary || c == HOME;
            if boundary && starts_path(rest) {
                let end = match previous {
                    Some(quote @ ('"' | '\'' | '`')) => rest.find(quote),
                    _ => None,
                };
                let end = end.unwrap_or_else(|| end_of_path(rest));
                let (path, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
                let trimmed = path.trim_end_matches(['.', ':']);
                match self.shorten(trimmed) {
                    Some(short) => out.push_str(&short),
                    None => out.push_str(trimmed),
                }
                out.push_str(path.get(trimmed.len()..).unwrap_or_default());
                previous = path.chars().last();
                rest = after;
                continue;
            }
            out.push(c);
            previous = Some(c);
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
        }
        out
    }

    /// `None` if the path can stay as it is.
    fn shorten(&self, path: &str) -> Option<String> {
        let path = slashes(path);
        if let Some(rest) = path.strip_prefix(HOME) {
            let rest = parts(rest);
            return Some(if rest.is_empty() { "~".to_owned() } else { format!("~/{}", tail(&rest)) });
        }
        for (directory, by) in [(&self.current, "."), (&self.home, "~")] {
            let Some(rest) = directory.as_deref().and_then(|d| below(&path, d)) else { continue };
            return Some(match (by, rest.is_empty()) {
                (_, true) => by.to_owned(),
                (".", false) => rest.to_owned(),
                _ => format!("~/{}", tail(&parts(rest))),
            });
        }
        let mut parts = parts(&path);
        let drive = parts.first().is_some_and(|p| p.len() == 2 && p.ends_with(':'));
        if drive {
            parts.remove(0);
        }
        // `/c/Users/…` and `/mnt/c/Users/…` are the same place on Windows.
        let lower: Vec<String> = parts.iter().take(3).map(|p| p.to_ascii_lowercase()).collect();
        let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
        let user = match lower.as_slice() {
            ["home" | "users", _, ..] => Some(2),
            [letter, "users", _] if letter.len() == 1 => Some(3),
            ["mnt", _, "users"] => Some(4),
            ["root", ..] => Some(1),
            _ => None,
        };
        if let Some(skip) = user {
            let rest: Vec<&str> = parts.iter().skip(skip).copied().collect();
            return Some(if rest.is_empty() { "~".to_owned() } else { format!("~/{}", tail(&rest)) });
        }
        if lower.first().is_some_and(|first| SYSTEM.contains(first)) {
            return None;
        }
        // One part is a switch such as `/S` more often than a directory.
        if parts.len() < 2 && !drive && !path.starts_with("//") {
            return None;
        }
        let keep = parts.len().saturating_sub(1).min(KEPT);
        let kept: Vec<&str> = parts.iter().skip(parts.len() - keep).copied().collect();
        Some(format!("…/{}", kept.join("/")))
    }
}

/// clap prints `[env: NAME=value]` with the value that was set on the machine
/// that read the help. That can be a password, and it differs between runs.
fn without_env_values(text: &str) -> String {
    let mut parts = text.split("[env: ");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str("[env: ");
        match part.split_once('=').filter(|(name, _)| !name.contains(']')) {
            Some((name, value)) => {
                out.push_str(name);
                out.push('=');
                // A value that the text cut off before `]` goes as a whole.
                if let Some(end) = value.find(']') {
                    out.push_str(value.get(end..).unwrap_or_default());
                }
            }
            None => out.push_str(part),
        }
    }
    out
}

fn slashes(path: &str) -> String {
    path.replace('\\', "/")
}

fn parts(path: &str) -> Vec<&str> {
    path.split('/').filter(|p| !p.is_empty()).collect()
}

fn tail(parts: &[&str]) -> String {
    let skip = parts.len().saturating_sub(KEPT);
    let kept: Vec<&str> = parts.iter().skip(skip).copied().collect();
    let mark = if skip > 0 { "…/" } else { "" };
    format!("{mark}{}", kept.join("/"))
}

/// What is left of `path` below `directory`. Case is ignored, as Windows does.
fn below<'a>(path: &'a str, directory: &str) -> Option<&'a str> {
    let (start, rest) = path.split_at_checked(directory.len())?;
    if !start.eq_ignore_ascii_case(directory) {
        return None;
    }
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix('/') }
}

/// The ways a directory is written in scripts and error messages.
fn forms(directory: &str) -> Vec<String> {
    let mut forms = vec![directory.to_owned(), directory.replace('/', "\\")];
    forms.push(directory.replace('/', "\\\\"));
    if let Some((letter, rest)) = directory.split_once(":/") {
        let letter = letter.to_ascii_lowercase();
        forms.push(format!("/mnt/{letter}/{rest}"));
        forms.push(format!("/{letter}/{rest}"));
    }
    forms.dedup();
    forms
}

/// Replaces `directory` where it is a whole path or the start of one.
fn replace(text: &str, directory: &str, by: &str) -> String {
    // Only ASCII is folded, so byte offsets stay the same.
    let (folded, wanted) = (text.to_ascii_lowercase(), directory.to_ascii_lowercase());
    let mut out = String::new();
    let mut done = 0;
    for (at, found) in folded.match_indices(&wanted) {
        let end = at + found.len();
        let next = text.get(end..).and_then(|t| t.chars().next());
        // `/home/ann` is not part of `/home/anna`.
        if at < done || next.is_some_and(|c| c.is_alphanumeric() || "-_".contains(c)) {
            continue;
        }
        out.push_str(text.get(done..at).unwrap_or_default());
        out.push_str(by);
        done = end;
    }
    out.push_str(text.get(done..).unwrap_or_default());
    out
}

fn starts_path(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(HOME), ..) => true,
        (Some('/'), Some(next), _) => next != '/' && !next.is_whitespace(),
        (Some('\\'), Some('\\'), Some(next)) => next.is_alphanumeric(),
        (Some(drive), Some(':'), Some('/' | '\\')) => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

/// Bytes of the path at the start of `text`.
fn end_of_path(text: &str) -> usize {
    let ends =
        |&(at, c): &(usize, char)| c.is_whitespace() || "\"'`<>|()[]{},;".contains(c) || (c == ':' && at > 1);
    text.char_indices().find(ends).map_or(text.len(), |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places::new(Some(Path::new("/home/ann/work/app")), Some(Path::new("/home/ann")))
    }

    #[test]
    fn paths_are_relative_or_cut() {
        for (from, to) in [
            ("/home/ann/work/app/ci/run.sh", "./ci/run.sh"),
            ("cd /home/ann/work/app && ls", "cd . && ls"),
            ("cfg=/home/ann/.config/x/y/z.toml", "cfg=~/…/y/z.toml"),
            ("[default: /home/bob/.cache/tool]", "[default: ~/.cache/tool]"),
            (r"at C:\Users\Bob Smith\x.txt", r"at ~ Smith\x.txt"),
            (r#"at "C:\Users\Bob Smith\x.txt""#, r#"at "~/x.txt""#),
            ("/c/Users/bob/bin/tool.exe: not found", "~/bin/tool.exe: not found"),
            ("file:///home/bob/a.txt", "file://~/a.txt"),
            ("/srv/acme/secret/build/out.log.", "…/build/out.log."),
            (r"\\fileserver\team\plan.txt", "…/team/plan.txt"),
            ("/home/anna/x", "~/x"),
        ] {
            assert_eq!(places().scrub(from), to, "{from}");
        }
    }

    #[test]
    fn values_of_the_environment_are_left_out() {
        assert_eq!(
            places().scrub("Token [env: TOOL_TOKEN=s3cr3t] [env: DIR] [default: a]"),
            "Token [env: TOOL_TOKEN=] [env: DIR] [default: a]"
        );
        assert_eq!(places().scrub("[env: KEY=abc"), "[env: KEY=");
    }

    #[test]
    fn what_is_no_personal_path_stays() {
        for text in [
            "#!/usr/bin/env bash",
            "tool > /dev/null",
            "use /S or /help",
            "see https://example.com/a/b/c",
            "and/or ./x ../y/z",
            "a // b",
        ] {
            assert_eq!(places().scrub(text), text);
        }
    }

    #[test]
    fn windows_directories_are_found_in_every_spelling() {
        let places =
            Places::new(Some(Path::new(r"C:\Users\Ann Lee\app")), Some(Path::new(r"C:\Users\Ann Lee")));
        for (from, to) in [
            (r"c:\users\ann lee\app\a.ps1", r".\a.ps1"),
            ("/c/Users/Ann Lee/app/a.sh", "./a.sh"),
            ("/mnt/c/Users/Ann Lee/.ssh", "~/.ssh"),
        ] {
            assert_eq!(places.scrub(from), to, "{from}");
        }
        assert_eq!(places.file(r"C:\Users\Ann Lee\app\ci\a.sh"), "ci/a.sh");
        assert_eq!(places.file("D:/work/acme/ci/a.sh"), "…/ci/a.sh");
    }
}
