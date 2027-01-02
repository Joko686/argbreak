//! Finds the script lines that a change breaks.
//!
//! Every call is read twice: with the old interface to learn what the script
//! means, and with the new one to see what is left of it. A finding only counts
//! for a line that really uses what changed.

mod call;
mod files;
mod shell;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::diff::matching_args;
use crate::model::{Flag, Interface};
use crate::progress::Phase;
use crate::report::{Finding, Hit, Kind, Report, ScanReport, Severity, Unresolved};
use call::{Call, Use};
use shell::Word;

/// Searches `paths` for calls that worked with `old` and are affected by
/// `report`. `name` is what scripts call the program, if it differs from the
/// name of the compared files. `progress` is the phase that counts files.
pub fn scan(
    old: &Interface,
    new: &Interface,
    report: &Report,
    paths: &[PathBuf],
    name: Option<&str>,
    progress: &Phase,
) -> Result<ScanReport, String> {
    let names = names(old, new, name);
    let mut found = ScanReport::default();
    let files = files::collect(paths)?;
    progress.found(files.len(), format_args!("files to search: {}", files.len()));
    for path in files {
        // The name alone, so that no line shows where the project lies.
        let short = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(text) = files::read(&path) else {
            progress.advance(format_args!("skipped {short}"));
            continue;
        };
        found.files += 1;
        let scan = Scan { old, new, report, lines: text.lines().collect(), file: shown(&path) };
        for block in files::blocks(&path, &text) {
            for words in call::calls(&block.text, block.syntax, &|name| names.iter().any(|n| n == name)) {
                if let Some(call) = call::read(&words, old) {
                    found.calls += 1;
                    scan.judge(&call, &mut found);
                }
            }
        }
        progress.advance(format_args!("searched {short}"));
    }
    found.hits.sort_by(|a, b| {
        let key = |h: &Hit| (h.file.clone(), h.line, h.column, h.finding.severity, h.finding.kind);
        key(a).cmp(&key(b))
    });
    found.hits.dedup();
    Ok(found)
}

/// Counts the calls of every program in `paths` that `is_program` knows.
pub fn programs(
    paths: &[PathBuf],
    is_program: &dyn Fn(&str) -> bool,
) -> Result<BTreeMap<String, u32>, String> {
    let wanted = |name: &str| !call::is_wrapper(name) && is_program(name);
    let mut found = BTreeMap::new();
    for path in files::collect(paths)? {
        let Some(text) = files::read(&path) else { continue };
        for block in files::blocks(&path, &text) {
            for words in call::calls(&block.text, block.syntax, &wanted) {
                let name = words.first().map(|w| call::base_name(w.text().trim_start_matches('@')));
                *found.entry(name.unwrap_or_default()).or_insert(0) += 1;
            }
        }
    }
    Ok(found)
}

fn names(old: &Interface, new: &Interface, name: Option<&str>) -> Vec<String> {
    if let Some(name) = name {
        return vec![name.to_owned()];
    }
    let mut names = Vec::new();
    for full in [&old.name, &new.name] {
        names.extend([full.clone(), plain_name(full).to_owned()]);
    }
    names.sort();
    names.dedup();
    names
}

/// `tool-1.9.0`, `tool_v2` and `tool-linux-amd64` are files; scripts say `tool`.
pub fn plain_name(full: &str) -> &str {
    const PLATFORMS: &[&str] = &[
        "linux", "darwin", "macos", "windows", "win32", "win64", "amd64", "arm64", "aarch64", "x86", "x64",
        "i686", "old", "new",
    ];
    let end = full.char_indices().filter(|(_, c)| "-_@".contains(*c)).find(|(at, _)| {
        let rest = full.get(at + 1..).unwrap_or_default();
        let rest = rest.strip_prefix('v').unwrap_or(rest);
        let word = rest.split(['-', '_', '.']).next().unwrap_or_default().to_ascii_lowercase();
        rest.starts_with(|c: char| c.is_ascii_digit()) || PLATFORMS.contains(&word.as_str())
    });
    end.and_then(|(at, _)| full.get(..at)).filter(|name| !name.is_empty()).unwrap_or(full)
}

fn shown(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    path.strip_prefix("./").unwrap_or(&path).to_owned()
}

struct Scan<'a> {
    old: &'a Interface,
    new: &'a Interface,
    report: &'a Report,
    lines: Vec<&'a str>,
    file: String,
}

impl Scan<'_> {
    fn judge(&self, call: &Call<'_>, found: &mut ScanReport) {
        if let Some(reason) = &call.doubt {
            found.unresolved.push(Unresolved {
                file: self.file.clone(),
                line: call.program.line,
                text: self.line(call.program.line),
                reason: reason.clone(),
            });
        }
        // A command that is gone or renamed needs no look at its flags.
        if self.commands(call, found) {
            return;
        }
        for used in &call.uses {
            self.flag(call, used, found);
        }
        self.missing_flags(call, found);
        self.arguments(call, found);
    }

    fn line(&self, number: u32) -> String {
        let at = usize::try_from(number).unwrap_or(usize::MAX).saturating_sub(1);
        self.lines.get(at).copied().unwrap_or_default().to_owned()
    }

    fn hit(&self, word: &Word, finding: &Finding, found: &mut ScanReport) {
        found.hits.push(Hit {
            file: self.file.clone(),
            line: word.line,
            column: word.column,
            width: word.width.max(1),
            text: self.line(word.line),
            finding: finding.clone(),
        });
    }

    /// Findings that change what existing command lines do.
    fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.report.findings.iter().filter(|f| f.severity != Severity::Compatible)
    }

    /// Reports steps of the path that no longer exist. Returns true if the call
    /// cannot get further than that.
    fn commands(&self, call: &Call<'_>, found: &mut ScanReport) -> bool {
        let mut path = String::new();
        for step in &call.steps {
            let typed = step.text();
            let Some((next, _)) = self.old.child(&path, &typed) else { break };
            let exists = self.new.child(&path, &typed).is_some();
            for finding in self.findings() {
                let hit = match finding.kind {
                    Kind::CommandRemoved | Kind::CommandRenamed => finding.command == next && !exists,
                    Kind::CommandAliasRemoved => {
                        finding.command == next && finding.subject.ends_with(&typed) && !exists
                    }
                    Kind::CommandDeprecated | Kind::CommandUnread => finding.command == next,
                    _ => false,
                };
                if hit {
                    self.hit(step, finding, found);
                }
            }
            if !exists {
                return true;
            }
            path = next.to_owned();
        }
        false
    }

    /// The flag findings that apply to `path`, most specific command first.
    fn about<'b>(&'b self, path: &'b str, flag: &'b Flag) -> impl Iterator<Item = &'b Finding> {
        let named = move |f: &&Finding| {
            let subject = f.subject.as_str();
            flag.has(subject) || f.subject.split([',', ' ', '/']).any(|s| flag.has(s))
        };
        let mut found: Vec<&Finding> =
            self.findings().filter(named).filter(|f| self.applies(f, path, flag)).collect();
        found.sort_by_key(|f| std::cmp::Reverse(f.command.len()));
        // The same change reported for a parent and for the command itself is
        // one change for the script.
        let mut kinds = Vec::new();
        found.retain(|f| {
            let new = !kinds.contains(&f.kind);
            kinds.push(f.kind);
            new
        });
        found.into_iter()
    }

    /// Whether a finding at `finding.command` is about the flag that `path` sees.
    fn applies(&self, finding: &Finding, path: &str, flag: &Flag) -> bool {
        if finding.command == path {
            return true;
        }
        let above = finding.command.is_empty()
            || path.strip_prefix(&finding.command).is_some_and(|r| r.starts_with(' '));
        let theirs =
            self.old.commands.get(&finding.command).and_then(|c| flag.names.iter().find_map(|n| c.flag(n)));
        above && theirs.is_some_and(|theirs| call::same_option(theirs, flag))
    }

    fn flag(&self, call: &Call<'_>, used: &Use<'_>, found: &mut ScanReport) {
        let Some((_, before)) = self.old.flag(&call.path, &used.name) else { return };
        let after = self.new.flag(&call.path, &used.name).map(|f| f.1);
        let mut gone = false;
        for finding in self.about(&call.path, before) {
            let value = used.value.as_ref();
            let hit = match finding.kind {
                Kind::FlagRemoved | Kind::FlagRenamed => after.is_none(),
                Kind::FlagAliasRemoved => finding.subject == used.name && after.is_none(),
                Kind::FlagRebound => finding.subject == used.name,
                // `--x=1` already carries a value.
                Kind::FlagNeedsValue => value.is_none(),
                Kind::FlagTakesNoValue => value.is_some(),
                Kind::FlagValueOptional => value.is_some_and(|v| !v.attached),
                Kind::ChoiceRemoved | Kind::ChoicesRestricted => {
                    let choices = after.map(|f| f.choices.as_slice()).unwrap_or_default();
                    value.is_some_and(|v| !v.dynamic && !choices.is_empty() && !choices.contains(&v.text))
                }
                Kind::FlagDeprecated => true,
                _ => false,
            };
            if hit {
                gone |= after.is_none();
                self.hit(used.word, finding, found);
            }
        }
        if used.typed != used.name && used.typed.starts_with("--") && !gone {
            self.abbreviation(call, used, found);
        }
    }

    /// `--forc` works until a second flag starts like that.
    fn abbreviation(&self, call: &Call<'_>, used: &Use<'_>, found: &mut ScanReport) {
        if self.new.flag(&call.path, &used.typed).is_some_and(|(_, f)| f.has(&used.name)) {
            return;
        }
        let now = call::abbreviated(self.new, &call.path, &used.typed);
        if now == [used.name.clone()] {
            return;
        }
        let (typed, name) = (&used.typed, &used.name);
        let message = if now.is_empty() {
            format!("{typed} was short for {name} and no longer works")
        } else {
            format!("{typed} was short for {name} and now also fits {}", others(&now, name))
        };
        let finding = Finding {
            severity: Severity::Breaking,
            kind: Kind::FlagAliasRemoved,
            command: call.path.clone(),
            subject: typed.clone(),
            message,
            before: Some(name.clone()),
            after: None,
            replacement: self.new.flag(&call.path, name).is_some().then(|| name.clone()),
            uncertain: false,
            probe: None,
        };
        self.hit(used.word, &finding, found);
    }

    /// Calls that leave out a flag which is now required, or that rely on a
    /// default which has changed.
    fn missing_flags(&self, call: &Call<'_>, found: &mut ScanReport) {
        if call.doubt.is_some() {
            return;
        }
        let word = call.steps.last().copied().unwrap_or(call.program);
        for finding in self.findings() {
            let Some((_, flag)) = self.new.flag(&call.path, &finding.subject) else { continue };
            let given = call.uses.iter().any(|u| flag.has(&u.name));
            let here = match finding.kind {
                Kind::FlagRequired | Kind::FlagAdded => finding.command == call.path && flag.required,
                Kind::DefaultChanged => match self.old.flag(&call.path, &finding.subject) {
                    Some((_, before)) => self.applies(finding, &call.path, before),
                    None => finding.command == call.path,
                },
                _ => false,
            };
            if here && !given {
                self.hit(word, finding, found);
            }
        }
    }

    fn arguments(&self, call: &Call<'_>, found: &mut ScanReport) {
        let (Some(before), Some(after)) =
            (self.old.commands.get(&call.path), self.new.commands.get(&call.path))
        else {
            return;
        };
        if call.open_ended || !after.is_read() || !before.is_read() {
            return;
        }
        let given = call.positionals.len();
        let needed = after.args.iter().filter(|a| a.required).count();
        let open = after.args.iter().any(|a| a.repeatable);
        let fits_before = given >= before.args.iter().filter(|a| a.required).count();
        let word = call.steps.last().copied().unwrap_or(call.program);
        let places = call::places(&before.args, given);
        let partners = matching_args(&before.args, &after.args);
        for finding in self.findings().filter(|f| f.command == call.path) {
            match finding.kind {
                Kind::ArgAdded | Kind::ArgRequired if fits_before && given < needed => {
                    self.hit(word, finding, found);
                }
                Kind::ArgMoved if given > 1 => self.hit(word, finding, found),
                Kind::ArgRemoved | Kind::ArgSingle if !open && given > after.args.len() => {
                    let extra = call.positionals.get(after.args.len()).copied().unwrap_or(word);
                    self.hit(extra, finding, found);
                }
                Kind::ChoiceRemoved | Kind::ChoicesRestricted => {
                    let Some(at) = before.args.iter().position(|a| a.name == finding.subject) else {
                        continue;
                    };
                    let now = partners.get(at).copied().flatten().and_then(|to| after.args.get(to));
                    let choices = now.map(|a| a.choices.as_slice()).unwrap_or_default();
                    for (word, _) in call.positionals.iter().zip(&places).filter(|(_, place)| **place == at) {
                        if !word.dynamic && !choices.is_empty() && !choices.contains(&word.text()) {
                            self.hit(word, finding, found);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn others(names: &[String], but: &str) -> String {
    names.iter().filter(|n| *n != but).cloned().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_downloaded_files() {
        for (full, plain) in [
            ("tool-1.9.0", "tool"),
            ("tool_v2", "tool"),
            ("tool-linux-amd64", "tool"),
            ("yq_windows_amd64", "yq"),
            ("docker-compose", "docker-compose"),
            ("docker-compose-linux-x86_64", "docker-compose"),
            ("tool-new", "tool"),
            ("tool-newer", "tool-newer"),
            ("python3.12", "python3.12"),
            ("-1", "-1"),
        ] {
            assert_eq!(plain_name(full), plain);
        }
    }
}
