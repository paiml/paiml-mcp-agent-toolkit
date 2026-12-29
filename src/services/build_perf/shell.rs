//! Splits a shell script into commands: enough of the grammar to say which program runs with
//! which words, on which line, in which branch, and whether it runs because another one failed.

/// One simple command of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Command {
    /// Line in the script, from 0.
    pub line: usize,
    pub words: Vec<String>,
    /// The list the command is in: `a && b || { c; d; }` is one list.
    pub list: usize,
    /// It runs only if the part of the list before it failed.
    pub fallback: bool,
    /// The arm of every `if` and `case` around it: (statement, arm). An even arm is a condition,
    /// which runs before the arms behind it.
    pub arms: Vec<(usize, usize)>,
}

impl Command {
    /// True if no run of the script reaches both commands.
    pub(super) fn excludes(&self, other: &Self) -> bool {
        self.arms
            .iter()
            .filter(|(_, arm)| arm % 2 == 1)
            .any(|(statement, arm)| {
                let mut arms = other.arms.iter();
                arms.any(|(s, a)| s == statement && a % 2 == 1 && a != arm)
            })
    }
}

/// Every simple command of `script`, in the order of the text.
pub(super) fn commands(script: &str) -> Vec<Command> {
    let mut splitter = Splitter::new(script, 0);
    splitter.run();
    splitter.out
}

/// What stood in front of a command.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    NewList,
    Failure,
    Same,
}

/// An open `{` or `(`.
struct Group {
    round: bool,
    /// It runs because something failed.
    fallback: bool,
}

struct Splitter<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
    word: String,
    has_word: bool,
    words: Vec<String>,
    words_line: usize,
    before: Before,
    /// `&&`, `||` or `|` was the last word: the list goes on behind the line break.
    open_operator: bool,
    list: usize,
    groups: Vec<Group>,
    arms: Vec<(usize, usize)>,
    statements: usize,
    heredocs: Vec<String>,
    out: Vec<Command>,
}

impl<'a> Splitter<'a> {
    fn new(text: &'a str, line: usize) -> Self {
        Self {
            text: text.as_bytes(),
            at: 0,
            line,
            word: String::new(),
            has_word: false,
            words: Vec::new(),
            words_line: line,
            before: Before::NewList,
            open_operator: false,
            list: 0,
            groups: Vec::new(),
            arms: Vec::new(),
            statements: 0,
            heredocs: Vec::new(),
            out: Vec::new(),
        }
    }

    fn peek(&self, ahead: usize) -> u8 {
        self.text.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn starts(&self, what: &str) -> bool {
        self.text[self.at..].starts_with(what.as_bytes())
    }

    fn run(&mut self) {
        while self.at < self.text.len() {
            match self.peek(0) {
                b'\\' => self.escape(),
                b'\'' | b'"' => self.quoted(),
                b'$' => self.dollar(),
                b'`' => self.substitution(1, "`"),
                b'#' if !self.has_word => self.skip_to(b'\n'),
                b' ' | b'\t' => {
                    self.end_word();
                    self.at += 1;
                }
                b'\n' => self.newline(),
                _ => self.operator_or_char(),
            }
        }
        self.end_command(Before::NewList);
    }

    fn push(&mut self, text: &str) {
        self.word.push_str(text);
        self.has_word = true;
    }

    /// Takes the text up to `end` over into the word as it is.
    fn take(&mut self, end: usize) {
        let end = end.min(self.text.len());
        let piece = String::from_utf8_lossy(&self.text[self.at..end]).into_owned();
        self.line += piece.matches('\n').count();
        self.push(&piece);
        self.at = end;
    }

    fn find(&self, from: usize, what: &str) -> Option<usize> {
        let rest = self.text.get(from..)?;
        rest.windows(what.len())
            .position(|w| w == what.as_bytes())
            .map(|i| from + i)
    }

    fn skip_to(&mut self, stop: u8) {
        while self.at < self.text.len() && self.peek(0) != stop {
            self.at += 1;
        }
    }

    fn escape(&mut self) {
        if self.peek(1) == b'\n' {
            self.line += 1;
            self.at += 2;
        } else {
            self.at += 1;
            self.take(self.at + utf8_len(self.peek(0)));
        }
    }

    fn quoted(&mut self) {
        let quote = self.peek(0);
        self.at += 1;
        self.has_word = true;
        while self.at < self.text.len() && self.peek(0) != quote {
            match self.peek(0) {
                b'\\' if quote == b'"' => self.escape(),
                b'$' if quote == b'"' => self.dollar(),
                c => self.take(self.at + utf8_len(c)),
            }
        }
        self.at += 1;
    }

    fn dollar(&mut self) {
        if self.starts("${{") {
            let end = self.find(self.at, "}}").map_or(self.text.len(), |i| i + 2);
            self.take(end);
        } else if self.starts("${") {
            let end = self.find(self.at, "}").map_or(self.text.len(), |i| i + 1);
            self.take(end);
        } else if self.starts("$((") {
            let end = self.find(self.at, "))").map_or(self.text.len(), |i| i + 2);
            self.take(end);
        } else if self.starts("$(") {
            self.substitution(2, ")");
        } else {
            self.take(self.at + 1);
        }
    }

    /// `$(..)`, `<(..)` and backticks: their commands count, their text is not part of the word.
    fn substitution(&mut self, open: usize, close: &str) {
        let start = self.at + open;
        let end = if close == ")" {
            self.closing_paren(start)
        } else {
            self.find(start, close).unwrap_or(self.text.len())
        };
        let inner = String::from_utf8_lossy(&self.text[start.min(end)..end]).into_owned();
        let mut splitter = Splitter::new(&inner, self.line);
        splitter.run();
        for mut command in splitter.out {
            command.list = self.list;
            command.fallback = false;
            // Its own statements are numbered behind the ones of this script.
            for (statement, _) in &mut command.arms {
                *statement += self.statements + 1;
            }
            command.arms.extend(self.arms.iter().copied());
            self.out.push(command);
        }
        self.statements += splitter.statements;
        self.line = splitter.line;
        self.push("$(..)");
        self.at = end + 1;
    }

    fn closing_paren(&self, from: usize) -> usize {
        let mut depth = 1;
        let mut at = from;
        let mut quote = 0;
        while at < self.text.len() {
            let c = self.text[at];
            match c {
                b'\\' => at += 1,
                b'\'' | b'"' if quote == 0 => quote = c,
                _ if c == quote => quote = 0,
                b'(' if quote == 0 => depth += 1,
                b')' if quote == 0 => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return at;
            }
            at += 1;
        }
        self.text.len()
    }

    fn newline(&mut self) {
        self.end_word();
        if !self.words.is_empty() || !self.open_operator {
            self.end_command(Before::NewList);
        }
        self.line += 1;
        self.at += 1;
        for word in std::mem::take(&mut self.heredocs) {
            self.skip_heredoc(&word);
        }
    }

    fn skip_heredoc(&mut self, word: &str) {
        while self.at < self.text.len() {
            let start = self.at;
            self.skip_to(b'\n');
            let line = String::from_utf8_lossy(&self.text[start..self.at]).into_owned();
            self.at += 1;
            self.line += 1;
            if line.trim() == word {
                break;
            }
        }
    }

    fn operator_or_char(&mut self) {
        for (text, before) in [("&&", Before::Same), ("||", Before::Failure)] {
            if self.starts(text) {
                self.end_command(before);
                self.open_operator = true;
                self.at += 2;
                return;
            }
        }
        if self.starts("<<") && !self.starts("<<<") {
            self.heredoc();
        } else if self.starts("<(") || self.starts(">(") {
            self.substitution(2, ")");
        } else if self.starts("&>") || self.starts(">&") || self.starts("<&") {
            self.take(self.at + 2);
        } else {
            self.separator_or_char();
        }
    }

    fn separator_or_char(&mut self) {
        match self.peek(0) {
            b';' => {
                let ends_arm = self.starts(";;");
                self.end_command(Before::NewList);
                self.at += if ends_arm { 2 } else { 1 };
                if ends_arm {
                    self.skip_arms(2);
                }
            }
            b'|' | b'&' => {
                let before = if self.peek(0) == b'|' {
                    Before::Same
                } else {
                    Before::NewList
                };
                self.end_command(before);
                self.open_operator = before == Before::Same;
                self.at += 1;
            }
            b'(' => {
                self.open_paren();
            }
            b')' => self.close_paren(),
            _ => {
                let len = utf8_len(self.peek(0));
                self.take(self.at + len);
            }
        }
    }

    fn open_paren(&mut self) {
        if self.word.ends_with('=') {
            // An array: `X=(a b)`.
            let end = self.closing_paren(self.at + 1);
            self.take(end + 1);
        } else {
            self.end_command(self.before);
            self.open_group(true);
            self.at += 1;
        }
    }

    /// The `)` of a group, or of a pattern in `case`.
    fn close_paren(&mut self) {
        self.at += 1;
        if !self.groups.last().is_some_and(|group| group.round) {
            // `pattern)`: the words so far are no command.
            self.word.clear();
            self.has_word = false;
            self.words.clear();
        } else {
            self.end_command(Before::Same);
            self.groups.pop();
        }
    }

    fn heredoc(&mut self) {
        self.at += 2;
        if self.peek(0) == b'-' {
            self.at += 1;
        }
        let start = self.at;
        while self.at < self.text.len()
            && !matches!(self.peek(0), b'\n' | b' ' | b')' | b'|' | b';' | b'&')
        {
            self.at += 1;
        }
        let word = String::from_utf8_lossy(&self.text[start..self.at]).into_owned();
        self.heredocs.push(word.replace(['\'', '"', '\\'], ""));
    }

    fn end_word(&mut self) {
        if !std::mem::take(&mut self.has_word) {
            return;
        }
        let word = std::mem::take(&mut self.word);
        if self.words.is_empty() && self.keyword(&word) {
            return;
        }
        if self.words.is_empty() {
            self.words_line = self.line;
        }
        self.words.push(word);
    }

    /// A word in front of a command that is not its name.
    fn keyword(&mut self, word: &str) -> bool {
        match word {
            "if" | "case" => {
                self.statements += 1;
                let is_if = word == "if";
                self.arms.push((self.statements, usize::from(!is_if)));
                is_if
            }
            "then" | "elif" => {
                self.skip_arms(1);
                true
            }
            "else" => {
                self.skip_arms(2);
                true
            }
            "fi" | "esac" => {
                self.arms.pop();
                true
            }
            "{" => {
                self.open_group(false);
                true
            }
            "}" => {
                self.groups.pop();
                true
            }
            "do" | "done" | "while" | "until" | "!" | "time" => true,
            _ => false,
        }
    }

    fn skip_arms(&mut self, count: usize) {
        if let Some((_, arm)) = self.arms.last_mut() {
            *arm += count;
        }
    }

    fn open_group(&mut self, round: bool) {
        let fallback = self.fallback();
        self.groups.push(Group { round, fallback });
        self.open_operator = false;
        self.before = Before::Same;
    }

    fn fallback(&self) -> bool {
        self.before == Before::Failure || self.groups.last().is_some_and(|group| group.fallback)
    }

    /// Ends the command, if there is one, and notes what stands behind it.
    fn end_command(&mut self, next: Before) {
        self.end_word();
        self.open_operator = false;
        if !self.words.is_empty() {
            self.out.push(Command {
                line: self.words_line,
                words: std::mem::take(&mut self.words),
                list: self.list,
                fallback: self.fallback(),
                arms: self.arms.clone(),
            });
        }
        // Inside a group the list goes on: `a || { b; c; }`.
        if next == Before::NewList && self.groups.is_empty() {
            self.list += 1;
        }
        self.before = next;
    }
}

fn utf8_len(first: u8) -> usize {
    match first {
        0..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}
