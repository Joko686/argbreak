//! cobra and its flag library pflag, as used by gh, kubectl and docker. pflag
//! writes the type of a value where others write a name.

use super::generic::read_with;
use super::layout::{Section, SectionKind};
use super::rows::{self, Item, split_columns};
use super::text::HelpText;
use super::{Context, HelpParser, Page};
use crate::model::{Dialect, Flag, Takes};

pub struct Cobra;

impl HelpParser for Cobra {
    fn dialect(&self) -> Dialect {
        Dialect::Cobra
    }

    fn confidence(&self, help: &HelpText) -> u8 {
        let mut best = 0;
        for line in help.filled() {
            let text = line.text.as_str();
            let closing = (text.starts_with("Use \"") && text.contains("for more information"))
                || (text.starts_with("Use \"") && text.contains("global command-line options"))
                || (text.starts_with("Run '") && text.contains("COMMAND --help"));
            let help_flag = text.starts_with("-h, --help") && split_columns(text).1.starts_with("help for ");
            if closing || help_flag {
                return 90;
            }
            if text == "Global Flags:" || text == "INHERITED FLAGS" {
                best = 80;
            }
            // kubectl writes `--all=false:` and the text on the next line.
            let alone = split_columns(text).1.is_empty() && text.ends_with(':');
            if line.indent > 0 && alone && text.starts_with('-') && text.contains("=") {
                best = best.max(75);
            }
        }
        best
    }

    fn parse(&self, help: &HelpText, context: Context<'_>) -> Page {
        read_with(
            help,
            context,
            |form| form.to_owned(),
            |page, sections| {
                for flag in &mut page.flags {
                    types(flag);
                }
                specs(page, sections);
            },
        )
    }
}

/// What the type names of pflag say about a flag.
fn types(flag: &mut Flag) {
    let Some(name) = flag.value_name.clone() else {
        return;
    };
    // `--color string[="always"]`: the value can be left out.
    let name = match name.split_once("[=") {
        Some((kind, _)) => {
            flag.takes = Takes::OptionalValue;
            flag.attached = true;
            flag.value_name = Some(kind.to_owned());
            kind.to_owned()
        }
        None => name,
    };
    if name == "count" {
        flag.takes = Takes::Nothing;
        flag.value_name = None;
        flag.repeatable = true;
    }
    let many = name.ends_with("Array") || name.ends_with("Slice") || name.starts_with("stringTo");
    flag.repeatable |=
        many || matches!(name.as_str(), "strings" | "ints" | "uints" | "bools" | "list" | "map");
}

/// What only the text of an entry shows.
fn specs(page: &mut Page, sections: &[Section<'_>]) {
    let options = |k| matches!(k, SectionKind::Options | SectionKind::GlobalOptions | SectionKind::Untitled);
    for section in sections.iter().filter(|s| options(s.kind)) {
        for item in rows::flag_items(section.body) {
            let Item::Row(row) = item else { continue };
            // kubectl: `--filename=[]:` can be given more than once.
            if row.spec.ends_with("=[]:") {
                let name = row.spec.trim_end_matches("=[]:").rsplit([' ', ',']).next().unwrap_or_default();
                if let Some(flag) = page.flag_mut(name) {
                    flag.repeatable = true;
                }
            }
        }
    }
}
