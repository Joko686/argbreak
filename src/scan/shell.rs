//! Splits script text into commands and words, keeping the position of every
//! character.
//!
//! This is no shell. It knows quoting, line continuation, substitution,
//! redirection, comments and here-documents, which is what it takes to find the
//! words of a call. Everything that is only known at run time is marked as such.

/// A character and where it stands in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ch {
    pub c: char,
    /// 1-based.
    pub line: u32,
    /// 1-based, in characters.
    pub column: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Posix,
    /// Like POSIX, but `$(X)` is a variable and `$$` a dollar sign.
    Make,
    PowerShell,
    Batch,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Word {
    /// The characters without quotes. Expansions stay as written.
    pub chars: Vec<Ch>,
    /// Some of it is only known at run time.
    pub dynamic: bool,
    pub quoted: bool,
    /// Position of the first character, quotes included.
    pub line: u32,
    pub column: u32,
    /// Characters on the first line, quotes included.
    pub width: u32,
}

impl Word {
    pub fn text(&self) -> String {
        self.chars.iter().map(|c| c.c).collect()
    }
}

pub type Command = Vec<Word>;

/// Nested substitutions beyond this are read as plain text.
const MAX_DEPTH: usize = 32;

pub fn commands(text: &[Ch], syntax: Syntax) -> Vec<Command> {
    let mut reader = Reader { text, at: 0, syntax, found: Vec::new(), heredocs: Vec::new() };
    while reader.at < text.len() {
        reader.read(None, 0);
    }
    reader.found
}

struct Reader<'a> {
    text: &'a [Ch],
    at: usize,
    syntax: Syntax,
    found: Vec<Command>,
    heredocs: Vec<String>,
}

/// The command being read. Substitutions inside it open a new one.
#[derive(Default)]
struct Open {
    words: Vec<Word>,
    word: Option<Word>,
    /// The next word is a file name behind `>` or `<`.
    redirect: bool,
    heredoc: bool,
}

impl Open {
    fn push(&mut self, ch: Ch) {
        self.start(ch).chars.push(ch);
    }

    /// The current word, begun at `ch` if there is none, and extended to it.
    fn start(&mut self, ch: Ch) -> &mut Word {
        let word =
            self.word.get_or_insert_with(|| Word { line: ch.line, column: ch.column, ..Word::default() });
        if ch.line == word.line {
            word.width = (ch.column + 1).saturating_sub(word.column);
        }
        word
    }
}

impl Reader<'_> {
    fn peek(&self, offset: usize) -> Option<char> {
        self.text.get(self.at + offset).map(|c| c.c)
    }

    fn next(&mut self) -> Option<Ch> {
        let ch = self.text.get(self.at).copied();
        self.at += 1;
        ch
    }

    fn escape(&self) -> char {
        match self.syntax {
            Syntax::Posix | Syntax::Make => '\\',
            Syntax::PowerShell => '`',
            Syntax::Batch => '^',
        }
    }

    /// Reads commands until `end` or the end of the text.
    fn read(&mut self, end: Option<char>, depth: usize) {
        let mut open = Open::default();
        while let Some(ch) = self.next() {
            let c = ch.c;
            if Some(c) == end {
                break;
            }
            if c == self.escape() {
                self.escaped(ch, &mut open);
                continue;
            }
            match c {
                '\n' => {
                    self.end_command(&mut open);
                    self.skip_heredocs();
                }
                c if c.is_whitespace() => self.end_word(&mut open),
                '\'' if self.syntax != Syntax::Batch => self.single_quoted(ch, &mut open),
                '"' => self.double_quoted(ch, &mut open, depth),
                '#' if open.word.is_none() && self.syntax != Syntax::Batch => self.skip_line(),
                '<' if self.syntax == Syntax::PowerShell && self.peek(0) == Some('#') => {
                    self.skip_past('#', '>');
                }
                '&' if self.peek(0) == Some('>') => {}
                '>' | '<' => self.redirect(c, &mut open, depth),
                ';' | '|' | '&' | ')' => self.end_command(&mut open),
                '{' | '}' if self.syntax == Syntax::PowerShell => self.end_command(&mut open),
                '(' if depth < MAX_DEPTH => {
                    if open.word.is_none() {
                        self.end_command(&mut open);
                    } else {
                        open.start(ch).dynamic = true;
                    }
                    self.read(Some(')'), depth + 1);
                }
                _ => self.plain(ch, &mut open, depth),
            }
        }
        self.end_command(&mut open);
    }

    fn end_word(&mut self, open: &mut Open) {
        let Some(word) = open.word.take() else { return };
        if open.heredoc {
            self.heredocs.push(word.text());
        } else if !open.redirect {
            open.words.push(word);
        }
        open.redirect = false;
        open.heredoc = false;
    }

    fn end_command(&mut self, open: &mut Open) {
        self.end_word(open);
        open.redirect = false;
        open.heredoc = false;
        if !open.words.is_empty() {
            self.found.push(std::mem::take(&mut open.words));
        }
    }

    fn escaped(&mut self, ch: Ch, open: &mut Open) {
        match self.peek(0) {
            Some('\n') => {
                self.at += 1;
            }
            // Windows paths in POSIX-like files are rare; `\x` means `x`.
            Some(_) => {
                open.start(ch);
                if let Some(next) = self.next() {
                    open.push(next);
                }
            }
            None => {}
        }
    }

    fn single_quoted(&mut self, quote: Ch, open: &mut Open) {
        open.start(quote).quoted = true;
        while let Some(ch) = self.next() {
            if ch.c == '\'' {
                open.start(ch);
                return;
            }
            open.push(ch);
        }
    }

    fn double_quoted(&mut self, quote: Ch, open: &mut Open, depth: usize) {
        open.start(quote).quoted = true;
        while let Some(ch) = self.next() {
            let c = ch.c;
            if c == '"' {
                open.start(ch);
                return;
            }
            if c == self.escape() && self.syntax != Syntax::Batch {
                let special = self.peek(0).is_some_and(|n| "\"\\$`\n".contains(n));
                if special {
                    if let Some(next) = self.next().filter(|n| n.c != '\n') {
                        open.push(next);
                    }
                    continue;
                }
            }
            if !self.expansion(ch, open, depth) {
                open.push(ch);
            }
        }
    }

    fn plain(&mut self, ch: Ch, open: &mut Open, depth: usize) {
        if self.expansion(ch, open, depth) {
            return;
        }
        open.push(ch);
        if "*?".contains(ch.c) || (ch.c == '{' && self.peek(0).is_some_and(|c| !c.is_whitespace())) {
            open.start(ch).dynamic = true;
        }
    }

    /// Reads `$X`, `${X}`, `$(...)`, `` `...` `` or `%X%`. Returns false if `ch`
    /// starts none of them.
    fn expansion(&mut self, ch: Ch, open: &mut Open, depth: usize) -> bool {
        match (self.syntax, ch.c) {
            (Syntax::Batch, '%' | '!') => {
                open.push(ch);
                let rest = self.text.get(self.at..).unwrap_or_default();
                let closes =
                    rest.iter().take_while(|c| c.c != '\n' && !c.c.is_whitespace()).any(|c| c.c == ch.c);
                let argument =
                    ch.c == '%' && self.peek(0).is_some_and(|c| c.is_ascii_digit() || "*~%".contains(c));
                if closes || argument {
                    open.start(ch).dynamic = true;
                }
                true
            }
            (Syntax::Batch, _) => false,
            (Syntax::Posix | Syntax::Make, '`') if depth < MAX_DEPTH => {
                open.start(ch).dynamic = true;
                self.read(Some('`'), depth + 1);
                true
            }
            (_, '$') => {
                open.push(ch);
                self.dollar(ch, open, depth);
                true
            }
            _ => false,
        }
    }

    fn dollar(&mut self, ch: Ch, open: &mut Open, depth: usize) {
        let Some(next) = self.peek(0) else { return };
        let variable = self.syntax == Syntax::Make && next == '(';
        match next {
            '(' if self.peek(1) == Some('(') => {
                open.start(ch).dynamic = true;
                self.balanced('(', ')', open);
            }
            '(' if !variable && depth < MAX_DEPTH => {
                open.start(ch).dynamic = true;
                self.at += 1;
                self.read(Some(')'), depth + 1);
            }
            '(' => {
                open.start(ch).dynamic = true;
                self.balanced('(', ')', open);
            }
            '{' => {
                open.start(ch).dynamic = true;
                self.balanced('{', '}', open);
            }
            c if c.is_alphanumeric() || "_@*#?!$-".contains(c) => {
                open.start(ch).dynamic = true;
                while let Some(next) = self.peek(0) {
                    let colon = next == ':' && self.syntax == Syntax::PowerShell;
                    if !(next.is_alphanumeric() || next == '_' || colon) {
                        break;
                    }
                    if let Some(ch) = self.next() {
                        open.push(ch);
                    }
                }
                if "@*#?!$-".contains(c)
                    && let Some(ch) = self.next()
                {
                    open.push(ch);
                }
            }
            _ => {}
        }
    }

    /// Takes everything up to the matching closing character into the word.
    fn balanced(&mut self, left: char, right: char, open: &mut Open) {
        let mut depth = 0usize;
        while let Some(ch) = self.next() {
            open.push(ch);
            if ch.c == left {
                depth += 1;
            } else if ch.c == right {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
        }
    }

    fn redirect(&mut self, c: char, open: &mut Open, depth: usize) {
        // `2>`: the digit is a stream, not an argument.
        let stream = |w: &Word| !w.quoted && w.chars.iter().all(|c| c.c.is_ascii_digit());
        if open.word.as_ref().is_some_and(stream) {
            open.word = None;
        }
        self.end_word(open);
        if self.peek(0) == Some('(') && depth < MAX_DEPTH {
            self.at += 1;
            self.read(Some(')'), depth + 1);
            return;
        }
        let mut arrows = 1;
        while self.peek(0) == Some(c) {
            self.at += 1;
            arrows += 1;
        }
        while self.peek(0).is_some_and(|n| "&|-".contains(n)) {
            self.at += 1;
        }
        open.redirect = true;
        open.heredoc = c == '<' && arrows == 2 && self.syntax == Syntax::Posix;
    }

    fn skip_line(&mut self) {
        while self.peek(0).is_some_and(|c| c != '\n') {
            self.at += 1;
        }
    }

    fn skip_past(&mut self, first: char, second: char) {
        while let Some(ch) = self.next() {
            if ch.c == first && self.peek(0) == Some(second) {
                self.at += 1;
                return;
            }
        }
    }

    fn skip_heredocs(&mut self) {
        for end in std::mem::take(&mut self.heredocs) {
            while self.at < self.text.len() {
                let start = self.at;
                self.skip_line();
                let line: String =
                    self.text.get(start..self.at).unwrap_or_default().iter().map(|c| c.c).collect();
                self.at += 1;
                if line.trim() == end {
                    break;
                }
            }
        }
    }
}

/// Gives every character of `text` its position.
pub fn positioned(text: &str) -> Vec<Ch> {
    let (mut line, mut column) = (1, 1);
    let mut chars = Vec::with_capacity(text.len());
    for c in text.chars() {
        // The carriage return of `\r\n` still counts as a column, but it would
        // break line continuation.
        if c != '\r' {
            chars.push(Ch { c, line, column });
        }
        if c == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    chars
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_as(text: &str, syntax: Syntax) -> Vec<Vec<String>> {
        let found = commands(&positioned(text), syntax);
        found.iter().map(|c| c.iter().map(Word::text).collect()).collect()
    }

    fn read(text: &str) -> Vec<String> {
        read_as(text, Syntax::Posix).iter().map(|c| c.join("·")).collect()
    }

    #[test]
    fn separators_quotes_and_comments() {
        assert_eq!(
            read("a b && c 'd e' || f \"g\"; h | i & j # k\nl"),
            ["a·b", "c·d e", "f·g", "h", "i", "j", "l"]
        );
        assert_eq!(read("a \\\n  --b"), ["a·--b"]);
        assert_eq!(read("a#b '#c'"), ["a#b·#c"]);
    }

    #[test]
    fn substitutions_are_commands_of_their_own() {
        assert_eq!(read("x=$(a -b) c"), ["a·-b", "x=$·c"]);
        assert_eq!(read("echo \"n: $(a \"b c\")\" d"), ["a·b c", "echo·n: $·d"]);
        assert_eq!(read("echo `a b`"), ["a·b", "echo·"]);
        assert_eq!(read("(a; b)"), ["a", "b"]);
        assert_eq!(read("a <(b c) d"), ["b·c", "a·d"]);
    }

    #[test]
    fn redirections_are_no_arguments() {
        assert_eq!(read("a > f 2>&1 b < in c &> all d >> x"), ["a·b·c·d"]);
        assert_eq!(read("a 2>/dev/null"), ["a"]);
    }

    #[test]
    fn here_documents_are_skipped() {
        assert_eq!(read("cat <<EOF > f\ntool --x\nEOF\nb"), ["cat", "b"]);
        assert_eq!(read("cat <<-'E'\n\ttool\n\tE\nb"), ["cat", "b"]);
        assert_eq!(read("cat <<< word b"), ["cat·b"]);
    }

    #[test]
    fn run_time_values_are_marked() {
        for text in ["$X", "${X:-a b}", "a$X", "\"$X\"", "*.txt", "$((1 + 2))", "${{ a.b }}", "$@", "{a,b}"] {
            let found = commands(&positioned(text), Syntax::Posix);
            assert_eq!(found[0].len(), 1, "{text}");
            assert!(found[0][0].dynamic, "{text}");
        }
        for text in ["'$X'", "\\$X", "plain", "a=b"] {
            let found = commands(&positioned(text), Syntax::Posix);
            assert!(!found[0][0].dynamic, "{text}");
        }
    }

    #[test]
    fn positions_survive_continuations() {
        let found = commands(&positioned("  a \\\r\n   \"b c\" d"), Syntax::Posix);
        let at: Vec<_> = found[0].iter().map(|w| (w.line, w.column, w.width)).collect();
        assert_eq!(at, [(1, 3, 1), (2, 4, 5), (2, 10, 1)]);
    }

    #[test]
    fn other_shells() {
        assert_eq!(
            read_as("a `\n -b C:\\x; if ($y) { c $env:Z }", Syntax::PowerShell),
            [vec!["a", "-b", "C:\\x"], vec!["if"], vec!["$y"], vec!["c", "$env:Z"]]
        );
        assert_eq!(
            read_as("a ^\n %X% \"b c\" & d 'e'", Syntax::Batch),
            [vec!["a", "%X%", "b c"], vec!["d", "'e'"]]
        );
        assert_eq!(read_as("a $(DIR) $$x", Syntax::Make), [vec!["a", "$(DIR)", "$$x"]]);
    }

    #[test]
    fn hostile_nesting_ends() {
        for piece in ["$(", "\"$(", "`", "(", "${", "<(", "'", "\\", "<<", "$((", "{"] {
            for syntax in [Syntax::Posix, Syntax::Make, Syntax::PowerShell, Syntax::Batch] {
                commands(&positioned(&piece.repeat(5000)), syntax);
            }
        }
    }
}
