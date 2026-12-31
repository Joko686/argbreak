//! Finds scripts and cuts out the parts that are shell code.

use std::fs;
use std::path::{Path, PathBuf};

use super::shell::{Ch, Syntax, positioned};

/// Directories that hold other people's code or build results.
const SKIPPED: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".tox",
    "vendor",
    ".terraform",
];
const MAX_BYTES: u64 = 4 << 20;
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Shell(Syntax),
    Yaml,
    Markdown,
    Dockerfile,
    Makefile,
    Justfile,
    PackageJson,
}

/// A piece of shell code from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub text: Vec<Ch>,
    pub syntax: Syntax,
}

/// Every script below `paths`, sorted and without duplicates. A file that is
/// named directly is always included.
pub fn collect(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for path in paths {
        let meta = fs::metadata(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if meta.is_dir() {
            walk(path, 0, &mut found);
        } else {
            found.push(path.clone());
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    // A directory without permission is no reason to give up on the others.
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        // Symbolic links are neither, so a cycle is impossible.
        if kind.is_dir() {
            let name = entry.file_name();
            if depth < MAX_DEPTH && !SKIPPED.iter().any(|s| name == *s) {
                walk(&path, depth + 1, found);
            }
        } else if kind.is_file() && (format_by_name(&path).is_some() || has_shell_shebang(&path)) {
            found.push(path);
        }
    }
}

/// The text of a script, or `None` if it is too large or not text.
pub fn read(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if let Some(wide) = bytes.strip_prefix(&[0xff, 0xfe]) {
        // Windows PowerShell writes UTF-16 by default.
        let units = wide.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
        return Some(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect());
    }
    if bytes.contains(&0) {
        return None;
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    Some(String::from_utf8_lossy(bytes).into_owned())
}

pub fn blocks(path: &Path, text: &str) -> Vec<Block> {
    let format = format_by_name(path).unwrap_or(Format::Shell(Syntax::Posix));
    let chars = positioned(text);
    match format {
        Format::Shell(syntax) => vec![Block { text: chars, syntax }],
        Format::Yaml => yaml(&chars),
        Format::Markdown => markdown(&chars),
        Format::Dockerfile => dockerfile(&chars),
        Format::Makefile => makefile(&chars),
        Format::Justfile => recipes(&chars, Syntax::Posix),
        Format::PackageJson => package_json(&chars),
    }
}

fn format_by_name(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    match name.as_str() {
        "makefile" | "gnumakefile" => return Some(Format::Makefile),
        "justfile" | ".justfile" => return Some(Format::Justfile),
        "package.json" => return Some(Format::PackageJson),
        ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | ".envrc" => {
            return Some(Format::Shell(Syntax::Posix));
        }
        _ if name.starts_with("dockerfile") || name.starts_with("containerfile") => {
            return Some(Format::Dockerfile);
        }
        _ => {}
    }
    match name.rsplit_once('.')?.1 {
        "sh" | "bash" | "zsh" | "ksh" | "fish" | "bats" => Some(Format::Shell(Syntax::Posix)),
        "ps1" | "psm1" => Some(Format::Shell(Syntax::PowerShell)),
        "cmd" | "bat" => Some(Format::Shell(Syntax::Batch)),
        "yml" | "yaml" => Some(Format::Yaml),
        "md" | "markdown" => Some(Format::Markdown),
        "dockerfile" => Some(Format::Dockerfile),
        "mk" => Some(Format::Makefile),
        "just" => Some(Format::Justfile),
        _ => None,
    }
}

/// Scripts without extension are recognised by their first line.
fn has_shell_shebang(path: &Path) -> bool {
    use std::io::Read;
    if path.extension().is_some() {
        return false;
    }
    let mut start = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(128).read_to_end(&mut start));
    let start = String::from_utf8_lossy(&start);
    let first = start.lines().next().unwrap_or_default();
    read.is_ok() && first.starts_with("#!") && first.contains("sh")
}

type Line<'a> = &'a [Ch];

fn lines(text: &[Ch]) -> impl Iterator<Item = Line<'_>> {
    text.split_inclusive(|c| c.c == '\n')
}

fn string(line: Line<'_>) -> String {
    line.iter().map(|c| c.c).collect()
}

fn indent(line: Line<'_>) -> usize {
    line.iter().take_while(|c| c.c == ' ' || c.c == '\t').count()
}

fn is_blank(line: Line<'_>) -> bool {
    line.iter().all(|c| c.c.is_whitespace())
}

fn from(line: Line<'_>, start: usize) -> Line<'_> {
    line.get(start..).unwrap_or_default()
}

/// Keys whose value is a shell command in CI files, compose files and the like.
const YAML_KEYS: &[&str] = &[
    "run",
    "script",
    "command",
    "cmd",
    "cmds",
    "shell",
    "exec",
    "entrypoint",
    "args",
    "before_script",
    "after_script",
    "install",
    "bash",
    "powershell",
    "pwsh",
    "before_install",
    "after_success",
    "build",
    "test",
    "commands",
    "sh",
    "postcreatecommand",
    "entry",
];

/// Reads `run: ...`, block scalars, and list items below such a key.
fn yaml(text: &[Ch]) -> Vec<Block> {
    let lines: Vec<Line<'_>> = lines(text).collect();
    let mut blocks = Vec::new();
    // Indent of the last shell key; deeper list items belong to it.
    let mut list_under: Option<usize> = None;
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if is_blank(line) {
            continue;
        }
        let mut start = indent(line);
        let outer = start;
        let mut item = false;
        while from(line, start).first().is_some_and(|c| c.c == '-')
            && from(line, start + 1).first().is_none_or(|c| c.c.is_whitespace())
        {
            item = true;
            start += 1;
            start += indent(from(line, start));
        }
        if list_under.is_some_and(|key| outer < key || (outer == key && !item)) {
            list_under = None;
        }
        let rest = from(line, start);
        // A block belongs to its key, which may stand behind the dash of an item.
        let mut parent = start;
        let value = match yaml_key(rest) {
            Some((key, value)) => {
                if !YAML_KEYS.contains(&key.to_lowercase().as_str()) {
                    continue;
                }
                list_under = Some(outer);
                from(rest, value)
            }
            None if item && list_under.is_some() => {
                parent = outer;
                rest
            }
            None => continue,
        };
        let shown = string(value);
        let shown = shown.trim();
        if shown.starts_with(['|', '>']) && shown.chars().skip(1).all(|c| "+-0123456789 ".contains(c)) {
            let folded = shown.starts_with('>');
            let mut body: Vec<Ch> = Vec::new();
            while let Some(line) = lines.get(at).filter(|l| is_blank(l) || indent(l) > parent) {
                at += 1;
                let mut line = line.to_vec();
                // `>` joins lines with a blank.
                if folded && !is_blank(&line) {
                    for ch in line.iter_mut().filter(|c| c.c == '\n') {
                        ch.c = ' ';
                    }
                }
                body.extend(line);
            }
            blocks.push(Block { text: body, syntax: Syntax::Posix });
        } else if !shown.is_empty() {
            blocks.push(Block { text: inline_value(value), syntax: Syntax::Posix });
        }
    }
    blocks
}

/// The key of `key: value` and where the value starts.
fn yaml_key(line: Line<'_>) -> Option<(String, usize)> {
    let end = line.iter().position(|c| !(c.c.is_alphanumeric() || "_-.\"'".contains(c.c)))?;
    let after = line.get(end + 1).is_none_or(|c| c.c.is_whitespace());
    if end == 0 || line.get(end)?.c != ':' || !after {
        return None;
    }
    let key = string(line.get(..end)?);
    let start = end + 1;
    Some((key.trim_matches(['"', '\'']).to_owned(), start + indent(from(line, start))))
}

/// Unwraps `"quoted"` values and turns `["a", "b"]` into words.
fn inline_value(value: Line<'_>) -> Vec<Ch> {
    let end = value.iter().rposition(|c| !c.c.is_whitespace()).map_or(0, |i| i + 1);
    let value = value.get(..end).unwrap_or_default();
    let (Some(first), Some(last)) = (value.first(), value.last()) else {
        return Vec::new();
    };
    let inner = || value.get(1..value.len() - 1).unwrap_or_default();
    if value.len() > 1 && first.c == '[' && last.c == ']' {
        let mut quote = None;
        let split = inner().iter().map(|ch| {
            match quote {
                Some(q) if ch.c == q => quote = None,
                Some(_) => {}
                None if ch.c == '"' || ch.c == '\'' => quote = Some(ch.c),
                None if ch.c == ',' => return Ch { c: ' ', ..*ch },
                None => {}
            }
            *ch
        });
        return split.collect();
    }
    let quoted = value.len() > 1 && first.c == last.c && (first.c == '"' || first.c == '\'');
    if quoted && !inner().iter().any(|c| c.c == first.c) {
        return inner().to_vec();
    }
    value.to_vec()
}

/// Reads fenced code blocks. In a block with prompts, only prompt lines count.
fn markdown(text: &[Ch]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut open: Option<(String, Option<Syntax>, Vec<Line<'_>>)> = None;
    for line in lines(text) {
        let shown = string(line);
        let trimmed = shown.trim();
        let fence: String = trimmed.chars().take_while(|c| *c == '`' || *c == '~').collect();
        match &mut open {
            Some((start, syntax, body)) => {
                if fence.len() >= start.len() && fence == trimmed && fence.starts_with(start.as_str()) {
                    blocks.extend(fenced(*syntax, body));
                    open = None;
                } else {
                    body.push(line);
                }
            }
            None if fence.len() >= 3 => {
                let language = trimmed.trim_start_matches(['`', '~']).trim().to_lowercase();
                let language = language.split([' ', ',', '{']).next().unwrap_or_default();
                let syntax = match language {
                    "sh" | "bash" | "shell" | "zsh" | "console" | "shell-session" | "terminal" | "" => {
                        Some(Syntax::Posix)
                    }
                    "powershell" | "ps1" | "pwsh" => Some(Syntax::PowerShell),
                    "bat" | "batch" | "cmd" => Some(Syntax::Batch),
                    _ => None,
                };
                open = Some((fence, syntax, Vec::new()));
            }
            None => {}
        }
    }
    if let Some((_, syntax, body)) = open {
        blocks.extend(fenced(syntax, &body));
    }
    blocks
}

fn fenced(syntax: Option<Syntax>, body: &[Line<'_>]) -> Option<Block> {
    let syntax = syntax?;
    let prompt = |line: Line<'_>| {
        let start = indent(line);
        let shown = string(from(line, start));
        ["$ ", "PS> ", "> ", "% "].iter().find(|p| shown.starts_with(**p)).map(|p| start + p.len())
    };
    let has_prompts = body.iter().any(|l| string(l).trim_start().starts_with("$ "));
    let mut text = Vec::new();
    let mut continued = false;
    for line in body {
        let start = prompt(line);
        if has_prompts && start.is_none() && !continued {
            continue;
        }
        text.extend_from_slice(from(line, start.unwrap_or(0)));
        continued = string(line).trim_end().ends_with('\\');
    }
    Some(Block { text, syntax })
}

fn dockerfile(text: &[Ch]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = lines(text);
    while let Some(line) = lines.next() {
        let mut start = indent(line);
        let mut word = first_word(from(line, start));
        if word.eq_ignore_ascii_case("healthcheck") {
            let shown = string(line).to_uppercase();
            let Some(at) = shown.find("CMD") else { continue };
            start = shown.get(..at).map_or(start, |s| s.chars().count());
            word = "CMD".into();
        }
        if !["run", "cmd", "entrypoint"].iter().any(|w| word.eq_ignore_ascii_case(w)) {
            continue;
        }
        start += word.len();
        loop {
            start += indent(from(line, start));
            let option = first_word(from(line, start));
            if !option.starts_with("--") {
                break;
            }
            start += option.chars().count();
        }
        let mut body = from(line, start).to_vec();
        let mut last = line;
        while string(last).trim_end().ends_with('\\') {
            let Some(next) = lines.next() else { break };
            // Comments between continued lines do not end the command.
            if string(next).trim_start().starts_with('#') {
                continue;
            }
            body.extend_from_slice(next);
            last = next;
        }
        let text = if body.first().is_some_and(|c| c.c == '[') { inline_value(&body) } else { body };
        blocks.push(Block { text, syntax: Syntax::Posix });
    }
    blocks
}

fn first_word(line: Line<'_>) -> String {
    line.iter().map(|c| c.c).take_while(|c| !c.is_whitespace()).collect()
}

fn makefile(text: &[Ch]) -> Vec<Block> {
    recipes(text, Syntax::Make)
}

/// Indented lines are commands; `@`, `-` and `+` in front of them are not.
fn recipes(text: &[Ch], syntax: Syntax) -> Vec<Block> {
    let mut body = Vec::new();
    let mut continued = false;
    for line in lines(text) {
        let start = indent(line);
        let is_recipe = match syntax {
            Syntax::Make => line.first().is_some_and(|c| c.c == '\t'),
            _ => start > 0,
        };
        if !is_recipe && !continued {
            continue;
        }
        let marks =
            if continued { 0 } else { from(line, start).iter().take_while(|c| "@-+".contains(c.c)).count() };
        body.extend_from_slice(from(line, start + marks));
        continued = string(line).trim_end().ends_with('\\');
    }
    vec![Block { text: body, syntax }]
}

/// Reads the values of `"scripts": { ... }`.
fn package_json(text: &[Ch]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut depth = 0usize;
    let mut scripts_at = None;
    let mut key: Option<String> = None;
    let mut is_value = false;
    let mut at = 0;
    while let Some(ch) = text.get(at) {
        at += 1;
        match ch.c {
            '{' | '[' => {
                depth += 1;
                if depth == 2 && is_value && key.as_deref() == Some("scripts") {
                    scripts_at = Some(depth);
                }
                is_value = false;
            }
            '}' | ']' => {
                if scripts_at == Some(depth) {
                    scripts_at = None;
                }
                depth = depth.saturating_sub(1);
            }
            ':' => is_value = true,
            ',' => is_value = false,
            '"' => {
                let mut value = Vec::new();
                while let Some(ch) = text.get(at) {
                    at += 1;
                    match ch.c {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = text.get(at) {
                                at += 1;
                                let c = if next.c == 'n' { '\n' } else { next.c };
                                value.push(Ch { c, ..*next });
                            }
                        }
                        _ => value.push(*ch),
                    }
                }
                if !is_value {
                    key = Some(string(&value));
                } else if scripts_at == Some(depth) {
                    blocks.push(Block { text: value, syntax: Syntax::Posix });
                }
            }
            _ => {}
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::super::shell::{self, Word};
    use super::*;

    /// Every command in `text`, words joined, with the line it starts on.
    fn read(name: &str, text: &str) -> Vec<(u32, String)> {
        let blocks = blocks(Path::new(name), text);
        let commands = blocks.iter().flat_map(|b| shell::commands(&b.text, b.syntax));
        commands.map(|c| (c[0].line, c.iter().map(Word::text).collect::<Vec<_>>().join(" "))).collect()
    }

    fn texts(name: &str, text: &str) -> Vec<String> {
        read(name, text).into_iter().map(|c| c.1).collect()
    }

    #[test]
    fn github_and_gitlab_workflows() {
        let text = "on: push\njobs:\n  x:\n    steps:\n      - name: tool --bad\n        run: tool a # c\n      \
                    - run: |\n          tool b\n          tool c\n        env:\n          tool: d\n      \
                    - run: >-\n          tool e\n          --f\n";
        assert_eq!(
            read("ci.yml", text),
            [(6, "tool a".into()), (8, "tool b".into()), (9, "tool c".into()), (13, "tool e --f".into())]
        );
        let text = "job:\n  script:\n    - tool a\n    - \"tool b\"\n  only:\n    - tool-branch\n";
        assert_eq!(texts("ci.yaml", text), ["tool a", "tool b"]);
        let text = "services:\n  a:\n    command: [\"tool\", \"run\", \"--x=1,2\"]\n";
        assert_eq!(texts("compose.yml", text), ["tool run --x=1,2"]);
        let text = "script:\n- tool a\nother:\n- tool b\n";
        assert_eq!(texts("a.yml", text), ["tool a"]);
    }

    #[test]
    fn markdown_code_blocks() {
        let text = "Use tool --x\n\n```sh\ntool a\n```\n\n```console\n$ tool b \\\n    --c\noutput tool\n```\n\n\
                    ```rust\ntool d\n```\n";
        assert_eq!(texts("README.md", text), ["tool a", "tool b --c"]);
    }

    #[test]
    fn dockerfiles() {
        let text = "FROM tool\nRUN --mount=type=cache,target=/x tool a && \\\n    # why\n    tool b\n\
                    CMD [\"tool\", \"c\"]\nHEALTHCHECK --interval=5s CMD tool d\n";
        assert_eq!(texts("Dockerfile", text), ["tool a", "tool b", "tool c", "tool d"]);
    }

    #[test]
    fn makefiles_and_justfiles() {
        assert_eq!(
            texts("Makefile", "X = tool\nall: tool\n\t@tool a $(X)\n\t-tool b\n"),
            ["tool a $(X)", "tool b"]
        );
        assert_eq!(texts("justfile", "all:\n    @tool a\n"), ["tool a"]);
    }

    #[test]
    fn package_scripts() {
        let text = "{\"name\": \"tool x\", \"scripts\": {\"a\": \"tool \\\"q r\\\" && tool b\"},\n \"bin\": {\"c\": \"tool d\"}}";
        assert_eq!(texts("package.json", text), ["tool q r", "tool b"]);
    }

    #[test]
    fn broken_files_do_not_panic() {
        for name in ["a.yml", "a.md", "Dockerfile", "Makefile", "package.json", "a.ps1", "a.bat", "a.sh"] {
            for text in [
                "",
                "\n",
                "run:",
                "- ",
                "-",
                "[",
                "\"",
                "\\",
                "```",
                "```sh\n$ ",
                "RUN \\",
                "\t",
                "run: \"",
                "run: [",
            ] {
                read(name, text);
            }
        }
    }
}
