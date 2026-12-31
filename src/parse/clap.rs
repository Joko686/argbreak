//! clap. Alias notes are all it needs on top of the generic reader.

use super::generic::{self, read_with};
use super::text::HelpText;
use super::{Context, HelpParser, Page};
use crate::model::Dialect;

pub struct Clap;

/// No real entry has more spellings. It bounds the work on a broken page.
const MOST_NAMES: usize = 64;

impl HelpParser for Clap {
    fn dialect(&self) -> Dialect {
        Dialect::Clap
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        let mut best = 0;
        for line in help.filled() {
            let text = line.text.as_str();
            // Texts that clap writes itself, in versions 2 to 4.
            if text.contains("Print this message or the help of the given subcommand")
                || text.contains("Prints help information")
                || text.starts_with("Print help (see ")
                || (text.starts_with("-h, --help") && text.contains("Print help"))
            {
                return 90;
            }
            if text.contains("[possible values: ") {
                best = 70;
            }
        }
        best
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        read_with(help, context, |form| form.to_owned(), |page, _| aliases(page))
    }
}

/// `[aliases: -p, --parallel]` on flags, `[aliases: b]` on commands.
fn aliases(page: &mut Page) {
    for flag in &mut page.flags {
        let (names, description) = take_aliases(&flag.description);
        for (name, short) in names {
            let name = match name.starts_with('-') {
                true => name,
                false if short => format!("-{name}"),
                false => format!("--{name}"),
            };
            if flag.names.len() < MOST_NAMES && !flag.has(&name) {
                flag.names.push(name);
            }
        }
        flag.description = description;
    }
    for command in &mut page.subcommands {
        let (names, summary) = take_aliases(&command.summary);
        for (name, _) in names {
            let room = command.aliases.len() < MOST_NAMES;
            if room && generic::is_alias(&name) && !command.aliases.contains(&name) {
                command.aliases.push(name);
            }
        }
        command.summary = summary;
    }
}

/// The names in alias notes, each with whether it is a short one, and the text
/// without those notes.
fn take_aliases(text: &str) -> (Vec<(String, bool)>, String) {
    const MARKS: [(&str, bool); 4] =
        [("[aliases: ", false), ("[alias: ", false), ("[short aliases: ", true), ("[short alias: ", true)];
    let mut names = Vec::new();
    let mut kept = String::new();
    let mut parts = text.split('[');
    kept.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let part = format!("[{part}");
        let note = MARKS.iter().find_map(|(mark, short)| {
            let (inside, after) = part.strip_prefix(mark)?.split_once(']')?;
            Some((inside, after, *short))
        });
        match note {
            Some((inside, after, short)) => {
                names.extend(inside.split(", ").filter(|n| !n.is_empty()).map(|n| (n.to_owned(), short)));
                kept.truncate(kept.trim_end().len());
                kept.push_str(after);
            }
            None => kept.push_str(&part),
        }
    }
    (names, kept.trim().to_owned())
}
