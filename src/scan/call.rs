//! Follows one call of the program through its interface.

use super::shell::{self, Command, Syntax, Word};
use crate::model::{Arg, Dialect, Flag, Interface, Takes};
use crate::parse::is_command_name;

/// A flag as a script uses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use<'a> {
    pub word: &'a Word,
    /// The spelling in the help. Differs from the script for `--forc` or `-xv`.
    pub name: String,
    /// What the script wrote, without an attached value.
    pub typed: String,
    pub value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub text: String,
    pub dynamic: bool,
    /// Written as `--x=value` or `-xvalue`.
    pub attached: bool,
}

/// A call, read with the interface of the version it was written for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call<'a> {
    pub program: &'a Word,
    /// Path in the old interface, and the word for each step.
    pub path: String,
    pub steps: Vec<&'a Word>,
    pub uses: Vec<Use<'a>>,
    pub positionals: Vec<&'a Word>,
    /// The number of arguments is only known at run time.
    pub open_ended: bool,
    /// Why the call could not be followed completely.
    pub doubt: Option<String>,
}

/// Programs that run the command given to them, with those of their options that
/// take a value, and the number of own arguments before the command.
const WRAPPERS: &[(&str, &[&str], usize)] = &[
    ("sudo", &["-u", "-g", "-h", "-p", "-C", "-r", "-t", "--user", "--group"], 0),
    ("doas", &["-u", "-C"], 0),
    ("env", &["-u", "-C", "-S", "--unset", "--chdir"], 0),
    ("time", &["-f", "-o"], 0),
    ("nice", &["-n"], 0),
    ("ionice", &["-c", "-n"], 0),
    ("nohup", &[], 0),
    ("exec", &["-a"], 0),
    ("command", &[], 0),
    ("builtin", &[], 0),
    ("timeout", &["-s", "-k", "--signal", "--kill-after"], 1),
    ("watch", &["-n", "--interval"], 0),
    ("xargs", &["-I", "-n", "-P", "-L", "-d", "-a", "-s", "-E"], 0),
    ("npx", &["-p", "--package"], 0),
    ("start", &[], 0),
];

/// Words that may stand in front of a command in the shell itself.
const KEYWORDS: &[&str] =
    &["if", "then", "else", "elif", "while", "until", "do", "!", "{", "&", "&&", "call"];

/// Whether a program with this name is looked for.
pub type Wanted<'a> = &'a dyn Fn(&str) -> bool;

/// The words of `command` from the program on, if a wanted one is called.
pub fn find<'a>(command: &'a [Word], wanted: Wanted<'_>) -> Option<&'a [Word]> {
    let mut rest = command;
    loop {
        let (first, tail) = rest.split_first()?;
        let text = first.text();
        let text = text.trim_start_matches('@');
        if is_assignment(first, text) || (!first.quoted && KEYWORDS.contains(&text)) {
            rest = tail;
            continue;
        }
        let base = base_name(text);
        if is_python(&base) && tail.first().is_some_and(|w| w.text() == "-m") {
            let module = tail.get(1..).unwrap_or_default();
            if module.first().is_some_and(|name| wanted(&name.text())) {
                return Some(module);
            }
        }
        if wanted(&base) {
            return Some(rest);
        }
        let (_, with_value, own) = WRAPPERS.iter().find(|(name, ..)| *name == base)?;
        rest = skip_options(tail, with_value, *own);
    }
}

/// Programs that only start another one, which is the one that matters.
pub fn is_wrapper(name: &str) -> bool {
    WRAPPERS.iter().any(|(wrapper, ..)| *wrapper == name)
}

/// The script inside `bash -c '...'`.
pub fn inner_script(command: &[Word]) -> Option<&Word> {
    let at = command
        .iter()
        .position(|w| matches!(base_name(&w.text()).as_str(), "sh" | "bash" | "zsh" | "dash"))?;
    let mut rest = command.get(at + 1..)?.iter();
    rest.find(|w| {
        let text = w.text();
        text.starts_with('-') && !text.starts_with("--") && text.ends_with('c')
    })?;
    rest.next().filter(|w| w.quoted)
}

fn skip_options<'a>(words: &'a [Word], with_value: &[&str], own: usize) -> &'a [Word] {
    let mut at = 0;
    let mut own = own;
    while let Some(word) = words.get(at) {
        let text = word.text();
        if with_value.contains(&text.as_str()) {
            at += 2;
        } else if text.starts_with('-') || is_assignment(word, &text) {
            at += 1;
        } else if own > 0 {
            own -= 1;
            at += 1;
        } else {
            break;
        }
    }
    words.get(at..).unwrap_or_default()
}

fn is_assignment(word: &Word, text: &str) -> bool {
    let Some((name, _)) = text.split_once('=') else { return false };
    let name = name.trim_end_matches('+');
    // A quoted "a=b" may still be an assignment, but never starts with a quote.
    let bare = word.chars.first().is_some_and(|c| c.column == word.column);
    bare && !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_python(base: &str) -> bool {
    base.strip_prefix("python").is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        || base == "py"
}

/// `./bin/tool.exe` is `tool`.
pub fn base_name(text: &str) -> String {
    let file = text.rsplit(['/', '\\']).next().unwrap_or(text);
    let lower = file.to_ascii_lowercase();
    let ending = [".exe", ".cmd", ".bat"].iter().find(|e| lower.ends_with(**e));
    ending
        .and_then(|e| file.strip_suffix(e).or_else(|| file.get(..file.len() - e.len())))
        .unwrap_or(file)
        .to_owned()
}

/// Reads `words`, which start with the program, by the rules of `tool`.
pub fn read<'a>(words: &'a [Word], tool: &Interface) -> Option<Call<'a>> {
    let (program, words) = words.split_first()?;
    let mut call = Call {
        program,
        path: String::new(),
        steps: Vec::new(),
        uses: Vec::new(),
        positionals: Vec::new(),
        open_ended: false,
        doubt: None,
    };
    let mut only_positionals = false;
    let mut words = words.iter().peekable();
    while let Some(word) = words.next() {
        let text = word.text();
        if word.dynamic && may_hold_several(word, &text) {
            call.open_ended = true;
            if sounds_like_flags(&text) || expects_command(tool, &call) {
                call.doubt.get_or_insert(format!("the value of {text} is only known at run time"));
            }
            continue;
        }
        if only_positionals {
            call.positionals.push(word);
            continue;
        }
        if text == "--" {
            only_positionals = true;
            continue;
        }
        if text.len() > 1 && text.starts_with('-') {
            match flags(word, &text, &call.path, tool) {
                Ok(mut uses) => {
                    let open = uses.last_mut().filter(|u| u.value.is_none());
                    let takes = open.as_ref().and_then(|u| tool.flag(&call.path, &u.name)).map(|f| f.1.takes);
                    if let (Some(open), Some(Takes::Value)) = (open, takes) {
                        open.value = words.next().map(|w| Value {
                            text: w.text(),
                            dynamic: w.dynamic,
                            attached: false,
                        });
                    }
                    call.uses.append(&mut uses);
                }
                Err(reason) => {
                    // Whether the next word is its value is unknown.
                    call.open_ended = true;
                    call.doubt.get_or_insert(reason);
                }
            }
            continue;
        }
        if call.positionals.is_empty()
            && !word.dynamic
            && let Some((path, _)) = tool.child(&call.path, &text)
        {
            call.path = path.to_owned();
            call.steps.push(word);
            continue;
        }
        // yq's `'.image.tag = 1'` cannot be a command, so the help left out that
        // the program takes arguments.
        let may_be_command = word.dynamic || is_command_name(&text);
        if call.positionals.is_empty() && may_be_command && expects_command(tool, &call) {
            let what =
                if word.dynamic { "is only known at run time" } else { "is no command of the old version" };
            call.doubt.get_or_insert(format!("{text} {what}"));
            call.open_ended = true;
            // What follows belongs to a command that is not known.
            break;
        }
        call.positionals.push(word);
    }
    Some(call)
}

/// An unquoted `$X` can be any number of words, and so can `"$@"`.
fn may_hold_several(word: &Word, text: &str) -> bool {
    let list = ["$@", "$*", "[@]", "[*]"].iter().any(|l| text.contains(l));
    list || (!word.quoted && text.starts_with(['$', '%', '!', '*']))
}

fn sounds_like_flags(text: &str) -> bool {
    let upper = text.to_uppercase();
    ["ARG", "OPT", "FLAG", "PARAM", "$@", "$*", "[@]"].iter().any(|w| upper.contains(w))
}

fn expects_command(tool: &Interface, call: &Call<'_>) -> bool {
    let takes_args = tool.commands.get(&call.path).is_some_and(|c| !c.args.is_empty());
    !takes_args && tool.children(&call.path).next().is_some()
}

/// Reads one word that starts with a dash. `-xvf` can be three flags.
fn flags<'a>(word: &'a Word, text: &str, path: &str, tool: &Interface) -> Result<Vec<Use<'a>>, String> {
    let (typed, value) = match text.split_once(['=']) {
        Some((typed, value)) => (typed, Some(value)),
        None => (text, None),
    };
    let attach = |text: &str| Value { text: text.to_owned(), dynamic: word.dynamic, attached: true };
    let used = |name: &str, typed: &str, value: Option<Value>| Use {
        word,
        name: name.to_owned(),
        typed: typed.to_owned(),
        value,
    };
    if tool.flag(path, typed).is_some() {
        return Ok(vec![used(typed, typed, value.map(attach))]);
    }
    if typed.starts_with("--") {
        return match abbreviated(tool, path, typed).as_slice() {
            [only] => Ok(vec![used(only, typed, value.map(attach))]),
            _ => Err(format!("{typed} is not in the help of the old version")),
        };
    }
    // Bundled short flags; the first one that takes a value gets the rest.
    let mut found = Vec::new();
    let mut letters = text.chars().skip(1);
    while let Some(letter) = letters.next() {
        let name = format!("-{letter}");
        let Some((_, flag)) = tool.flag(path, &name) else {
            // `-10` is a number for many programs.
            if found.is_empty() && letter.is_ascii_digit() {
                return Ok(Vec::new());
            }
            return Err(format!("{typed} is not in the help of the old version"));
        };
        if flag.takes == Takes::Nothing {
            found.push(used(&name, &name, None));
            continue;
        }
        let rest: String = letters.collect();
        let rest = rest.strip_prefix('=').unwrap_or(&rest);
        found.push(used(&name, &name, (!rest.is_empty()).then(|| attach(rest))));
        break;
    }
    Ok(found)
}

/// Long flags that `typed` is a prefix of, one spelling per flag. Only parsers
/// that accept such short forms count.
pub fn abbreviated(tool: &Interface, path: &str, typed: &str) -> Vec<String> {
    let accepts = tool
        .commands
        .get(path)
        .is_some_and(|c| c.dialect == Dialect::Argparse || c.dialect == Dialect::Generic);
    if !accepts || typed.len() < 3 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut above = Some(path);
    while let Some(at) = above {
        let flags = tool.commands.get(at).into_iter().flat_map(|c| &c.flags);
        for flag in flags.filter(|f| at == path || f.global) {
            // `--no-x` and `--x` do different things, so both spellings count.
            found.extend(flag.names.iter().filter(|n| n.starts_with(typed)).cloned());
        }
        above = (!at.is_empty()).then(|| at.rsplit_once(' ').map_or("", |(parent, _)| parent));
    }
    found.sort();
    found.dedup();
    found
}

/// Which of `args` each of `given` words is for. Optional arguments share what
/// the required ones leave over, and one that repeats takes all of that.
pub fn places(args: &[Arg], given: usize) -> Vec<usize> {
    let required = args.iter().filter(|a| a.required).count();
    let mut spare = given.saturating_sub(required);
    let mut places = Vec::new();
    for (at, arg) in args.iter().enumerate() {
        if !arg.required && spare == 0 {
            continue;
        }
        spare -= usize::from(!arg.required);
        places.push(at);
        if arg.repeatable {
            places.extend(std::iter::repeat_n(at, std::mem::take(&mut spare)));
        }
    }
    places.truncate(given);
    places
}

/// Same option apart from its wording.
pub fn same_option(a: &Flag, b: &Flag) -> bool {
    a.takes == b.takes && a.default == b.default && a.names.iter().any(|n| b.has(n))
}

/// All calls of a wanted program in a piece of script, including those inside
/// `bash -c '...'`.
pub fn calls(block: &[shell::Ch], syntax: Syntax, wanted: Wanted<'_>) -> Vec<Command> {
    let mut found = Vec::new();
    for command in shell::commands(block, syntax) {
        if let Some(script) = inner_script(&command) {
            for inner in shell::commands(&script.chars, Syntax::Posix) {
                found.extend(find(&inner, wanted).map(<[Word]>::to_vec));
            }
        } else if let Some(words) = find(&command, wanted) {
            found.push(words.to_vec());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::text::HelpText;
    use crate::parse::{Context, parse};

    fn found(text: &str) -> Vec<String> {
        let block = shell::positioned(text);
        let calls = calls(&block, Syntax::Posix, &|name| name == "tool");
        calls.iter().map(|c| c.iter().map(Word::text).collect::<Vec<_>>().join(" ")).collect()
    }

    #[test]
    fn finds_the_program_behind_wrappers() {
        for text in [
            "tool a",
            "./bin/tool a",
            "X=1 Y='2 3' tool a",
            "sudo -u me tool a",
            "env -i X=1 tool a",
            "timeout 10 tool a",
            "timeout -k 5 10 tool a",
            "find . | xargs -n 1 tool a",
            "if ! tool a; then",
            "python3 -m tool a",
            "bash -ec 'cd x && tool a'",
            "out=$(tool a)",
            "C:/x/tool.exe a",
        ] {
            let found = found(text);
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert!(found[0].ends_with(" a"), "{text}: {found:?}");
        }
    }

    #[test]
    fn mentions_are_no_calls() {
        for text in [
            "apt install tool",
            "sudo apt install tool -y",
            "echo tool a",
            "cd tool",
            "tool=1",
            "tool-x a",
            "# tool a",
        ] {
            assert!(found(text).is_empty(), "{text}");
        }
    }

    fn tool() -> Interface {
        let mut tool = Interface::new("tool");
        let mut add = |path: &str, help: &str| {
            let words: Vec<String> = path.split_whitespace().map(str::to_owned).collect();
            let page = parse(&HelpText::new(help), Context { program: "tool", path: &words });
            tool.commands.insert(
                path.to_owned(),
                crate::model::Command { flags: page.flags, args: page.args, ..Default::default() },
            );
        };
        add(
            "",
            "Usage: tool <command>\n\nGlobal options:\n  -v, --verbose  More\n  -c, --config <F>  File\n",
        );
        add(
            "push",
            "Usage: tool push <DIR> [REST]...\n\nOptions:\n  -f, --force  x\n  -n, --name <N>  x\n  --color[=W]  x\n",
        );
        tool
    }

    fn follow(text: &str) -> (String, Vec<String>, usize, bool) {
        let block = shell::positioned(text);
        let calls = calls(&block, Syntax::Posix, &|name| name == "tool");
        let call = read(&calls[0], &tool()).unwrap();
        let show = |u: &Use<'_>| match &u.value {
            Some(v) => format!("{}={}", u.name, v.text),
            None => u.name.clone(),
        };
        (
            call.path.clone(),
            call.uses.iter().map(show).collect(),
            call.positionals.len(),
            call.doubt.is_some(),
        )
    }

    #[test]
    fn words_find_their_argument() {
        // A capital is required, a star can be repeated.
        let args = |usage: &str| -> Vec<Arg> {
            let arg = |name: &str| Arg {
                name: name.to_owned(),
                required: name.starts_with(char::is_uppercase),
                repeatable: name.ends_with('*'),
                choices: Vec::new(),
            };
            usage.split(' ').map(arg).collect()
        };
        let cases: &[(&str, usize, &[usize])] = &[
            ("A b", 1, &[0]),
            ("A b", 2, &[0, 1]),
            ("A b", 3, &[0, 1]),
            ("a B", 1, &[1]),
            ("a B", 2, &[0, 1]),
            ("A* B", 3, &[0, 0, 1]),
            ("a* B", 1, &[1]),
            ("A b* C", 4, &[0, 1, 1, 2]),
            ("A B", 1, &[0]),
            ("a b", 0, &[]),
        ];
        for (usage, given, expected) in cases {
            assert_eq!(places(&args(usage), *given), *expected, "{usage} {given}");
        }
    }

    #[test]
    fn follows_flags_values_and_commands() {
        let cases: &[(&str, &str, &[&str], usize, bool)] = &[
            ("tool -c f push -f d", "push", &["-c=f", "-f"], 1, false),
            ("tool push -fn x d e", "push", &["-f", "-n=x"], 2, false),
            ("tool push -nx d", "push", &["-n=x"], 1, false),
            ("tool push --name=x d", "push", &["--name=x"], 1, false),
            ("tool push --color d", "push", &["--color"], 1, false),
            ("tool push --forc d", "push", &["--force"], 1, false),
            ("tool push -- --force", "push", &[], 1, false),
            ("tool push d -v", "push", &["-v"], 1, false),
            ("tool push --nope d", "push", &[], 1, true),
            ("tool push \"$D\" -f", "push", &["-f"], 1, false),
            ("tool push $FLAGS d", "push", &[], 1, true),
            ("tool push $D -f", "push", &["-f"], 0, false),
            ("tool $CMD -f", "", &[], 0, true),
            ("tool pull -f", "", &[], 0, true),
        ];
        for (text, path, uses, positionals, doubt) in cases {
            let uses: Vec<String> = uses.iter().map(|u| (*u).to_owned()).collect();
            assert_eq!(follow(text), ((*path).to_owned(), uses, *positionals, *doubt), "{text}");
        }
    }
}
