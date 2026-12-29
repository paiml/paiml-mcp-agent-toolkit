//! Claim-versus-diff check for `pmat review` (#2177, slice of #2174).
//!
//! Pure: no I/O, no git, no network. The caller passes the PR text (title,
//! body and commit messages) and the unified diff at head. Each checkable
//! claim in the text that the diff does not bear out becomes one `Mismatch`.
//! Fenced code, HTML comments and raw-text elements such as `<pre>` are quoted or hidden
//! material and are never checked. Where a line is ambiguous the check stays silent: a
//! false red is worse than a miss.

use std::collections::BTreeSet;
use std::iter::Peekable;
use std::ops::Range;
use std::str::Bytes;
use std::sync::LazyLock;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use regex::{Captures, Regex};

/// Kind of checkable claim that a mismatch refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClaimKind {
    /// A backticked repo file path, described as changed, that the diff does not touch.
    FilePath,
    /// `+N/-M`, or "N insertions" / "M deletions", that differ from the diff's line counts.
    LineCount,
    /// "N files changed" that differs from the number of files in the diff.
    FileCount,
    /// "adds test `name`" where no added `#[test]` defines `fn name`.
    TestName,
    /// "closes: N" or "close issue N": a closing keyword GitHub does not parse.
    CloseKeyword,
}

/// One false claim: what the text said, what the diff shows, and the quoted line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mismatch {
    pub(crate) kind: ClaimKind,
    pub(crate) claimed: String,
    pub(crate) observed: String,
    pub(crate) quote: String,
}

/// Check every checkable claim in `text` against `diff`.
///
/// Returns one `Mismatch` per claim the diff does not bear out. Empty text
/// or text without checkable claims returns an empty Vec. A claim checked
/// against an empty diff is a mismatch unless it states zero.
pub(crate) fn claim_vs_diff(text: &str, diff: &str) -> Vec<Mismatch> {
    // A cut diff would turn real changes into false reds, so an oversized diff is never judged.
    if diff.len() > MAX_INPUT_BYTES {
        return Vec::new();
    }
    let text = normalized(cap_text(text));
    let facts = DiffFacts::parse(diff);
    let mut out = Vec::new();
    for line in prose_lines(&text) {
        // The clauses are split once and shared by both count checks: splitting is regex work.
        let clauses = head_clauses(line);
        // Every path claim and every list item is a backticked token, so a line without a backtick
        // holds none and the clause scan cannot report anything.
        if line.contains('`') {
            check_file_paths(line, &facts, &mut out);
        }
        check_line_counts(&clauses, &facts, &mut out);
        check_file_count(&clauses, &facts, &mut out);
        check_test_names(line, &facts, &mut out);
        check_close_keywords(line, &mut out);
    }
    out
}

/// Whole words that mark a line as describing a change to a file. Matched
/// with word boundaries: "add" must not fire on "address", "edit" not on
/// "credit", "new" not on "renewal".
const CHANGE_VERBS: &str = r"(?i)\b(?:add|adds|added|adding|new|create|creates|created|creating|modif(?:y|ies|ied|ying)|change|changes|changed|changing|updat(?:e|es|ed|ing)|edit(?:s|ed|ing)?|touch(?:es|ed|ing)?|renam(?:e|es|ed|ing)|delet(?:e|es|ed|ing)|remov(?:e|es|ed|ing)|rewrit(?:e|es|ing)|rewrote|rewritten|introduc(?:e|es|ed|ing))\b";

/// Extensions that make a backticked token a repo file path rather than a command or a name.
const REPO_EXTENSIONS: &[&str] = &[
    "rs", "toml", "md", "yml", "yaml", "sh", "json", "lock", "txt", "svg", "html", "css", "js",
    "ts", "bats", "cfg", "conf", "ini", "sql", "proto", "wasm", "csv",
];

/// Largest text or diff the check reads. Text beyond it is dropped, and a larger diff is not judged.
const MAX_INPUT_BYTES: usize = 1 << 20;

/// The longest prefix of `text` within the size cap, cut at a char boundary.
fn cap_text(text: &str) -> &str {
    if text.len() <= MAX_INPUT_BYTES {
        return text;
    }
    let mut end = MAX_INPUT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Closing keywords, without the colon or issue forms that the check looks for.
const CLOSE_WORDS: &str = r"(?:closes?|closed|close|fix(?:es|ed)?|resolves?|resolved)";

/// A stretch of the text that is quoted or hidden rather than said.
struct Quoted {
    range: Range<usize>,
    /// Closing markers of a raw HTML block; text after one renders again. A fence has none.
    closers: &'static [&'static str],
}

impl Quoted {
    /// What `line` of this block says after a closing marker, if it holds one.
    fn after_closer<'a>(&self, line: &'a str) -> Option<&'a str> {
        let lower = line.to_ascii_lowercase();
        let end = self
            .closers
            .iter()
            .filter_map(|closer| lower.find(closer).map(|at| at + closer.len()))
            .min()?;
        Some(&line[end..])
    }
}

/// Elements whose HTML block (CommonMark type 1) holds raw text.
const RAW_TAGS: &[&str] = &["script", "pre", "style", "textarea"];

/// Closing tags of `RAW_TAGS`. Any one of them ends a type 1 block.
const RAW_END_TAGS: &[&str] = &["</script>", "</pre>", "</style>", "</textarea>"];

/// `text` with every CommonMark line ending (LF, CRLF or a bare CR) written as LF, and no
/// trailing spaces or tabs, which never change block structure. `str::lines` does not end a
/// line at a bare CR, and the parser does not close a fence that a tab follows.
fn normalized(text: &str) -> String {
    let lf = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = lf
        .split('\n')
        .map(|line| line.trim_end_matches([' ', '\t']))
        .collect();
    lines.join("\n")
}

/// What is said in `text`, line by line: everything outside fenced code, comments and raw-text
/// elements. A CommonMark parser finds those, so list items and block quotes end them as they
/// do on GitHub. `text` must be `normalized`.
fn prose_lines(text: &str) -> Vec<&str> {
    let blocks = quoted_blocks(text);
    let mut at = 0;
    let mut out = Vec::new();
    for raw in text.split_inclusive('\n') {
        out.extend(said(&blocks, raw.strip_suffix('\n').unwrap_or(raw), at));
        at += raw.len();
    }
    out
}

/// The quoted blocks of `text`, in text order. None of them holds another.
fn quoted_blocks(text: &str) -> Vec<Quoted> {
    Parser::new_ext(text, Options::ENABLE_FOOTNOTES)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let closers: &'static [&'static str] = match event {
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => &[],
                Event::Start(Tag::HtmlBlock) => raw_closers(&text[range.clone()])?,
                _ => return None,
            };
            Some(Quoted { range, closers })
        })
        .collect()
}

/// The closing markers of an HTML block that is a comment or holds raw text, once one of them
/// is there. An unclosed one, like any other HTML block, is checked like prose: a stray `<!--`
/// must not silence every later line.
fn raw_closers(block: &str) -> Option<&'static [&'static str]> {
    let closers = opened_closers(block)?;
    let lower = block.to_ascii_lowercase();
    closers
        .iter()
        .any(|closer| lower.contains(closer))
        .then_some(closers)
}

/// The closing markers that the opening of this HTML block calls for.
fn opened_closers(block: &str) -> Option<&'static [&'static str]> {
    let block = block.trim_start();
    if block.starts_with("<!--") {
        return Some(&["-->"]);
    }
    let tag = block.strip_prefix('<')?;
    let end = tag
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(tag.len());
    let (name, after) = tag.split_at(end);
    let complete = after.is_empty() || after.starts_with([' ', '\t', '\n', '>']);
    (complete && RAW_TAGS.contains(&name.to_ascii_lowercase().as_str())).then_some(RAW_END_TAGS)
}

/// The prose of the line that starts at byte `at`, if it has any.
fn said<'a>(blocks: &[Quoted], line: &'a str, at: usize) -> Option<&'a str> {
    // A block inside a list item or quote starts after the marker, and one that has ended may
    // reach into the next line's indent, so the line's first visible byte is what counts.
    let content = at + line.len() - line.trim_start_matches([' ', '\t']).len();
    let next = blocks.partition_point(|block| block.range.end <= content);
    match blocks.get(next).filter(|b| b.range.start < at + line.len()) {
        Some(block) => block.after_closer(line),
        None => Some(line),
    }
}

/// Facts read from a unified diff: changed files, added and removed line counts, added lines.
#[derive(Debug, Default)]
struct DiffFacts {
    files: BTreeSet<String>,
    added: usize,
    removed: usize,
    added_lines: Vec<String>,
    /// Function names defined directly after an added `#[test]` or similar attribute.
    test_fn_names: BTreeSet<String>,
    /// True when the last diff line was an added test attribute.
    after_test_attr: bool,
    /// Comment and string state of the new-side lines of the current hunk.
    lexer: Lexer,
    /// Unclosed `[` of an attribute that started on an earlier new-side line.
    attr_depth: usize,
    /// False inside a file that is not Rust: its lines are prose or data, never test fns.
    rust: bool,
}

impl DiffFacts {
    fn parse(diff: &str) -> Self {
        let mut facts = Self {
            rust: true,
            ..Self::default()
        };
        // Old and new lines the current hunk still owes. While either is nonzero,
        // a `---` or `+++` line is hunk body, not a file header.
        let mut left: (usize, usize) = (0, 0);
        // The `--- a/` path of the current file. It counts only when the file is
        // deleted (`+++ /dev/null`); otherwise the `+++ b/` path names the same
        // file, and a rename would count it twice.
        let mut pending_old: Option<String> = None;
        for line in diff.lines() {
            if let Some(rest) = line.strip_prefix("diff --git ") {
                left = (0, 0);
                facts.reset_file();
                flush_old(&mut facts, &mut pending_old);
                facts.add_git_header(rest);
            } else if line.starts_with("@@") {
                left = hunk_counts(line).unwrap_or((0, 0));
                facts.reset_hunk();
            } else if left != (0, 0) {
                facts.add_hunk_line(line, &mut left);
            } else {
                if line.starts_with("--- ") {
                    facts.reset_file();
                }
                read_file_header(&mut facts, &mut pending_old, line);
            }
        }
        flush_old(&mut facts, &mut pending_old);
        facts
    }

    /// Record the `b/` path of a `diff --git` header line.
    fn add_git_header(&mut self, rest: &str) {
        if let Some(path) = git_header_b_path(rest) {
            self.enter_file(&path);
            self.files.insert(path);
        }
    }

    /// Count one hunk body line and spend it from the hunk's owed lines.
    /// `+` adds a line, `-` removes one, `\` marks no newline, anything else is context.
    fn add_hunk_line(&mut self, line: &str, left: &mut (usize, usize)) {
        let (old, new) = if let Some(added) = line.strip_prefix('+') {
            self.added += 1;
            self.add_line(added);
            (0, 1)
        } else if line.starts_with('-') {
            // A removed line is not on the new side, so it leaves the carry alone: git may
            // put one between an added attribute and the added fn it owns.
            self.removed += 1;
            (1, 0)
        } else if line.starts_with('\\') {
            (0, 0)
        } else {
            self.add_context_line(line.get(1..).unwrap_or(""));
            (1, 1)
        };
        left.0 = left.0.saturating_sub(old);
        left.1 = left.1.saturating_sub(new);
    }

    /// Lex one new-side line (added or context). Returns its code with comments and strings
    /// blanked, and whether it holds only blank, comment or attribute text.
    fn scan(&mut self, text: &str) -> (String, bool) {
        let code = self.lexer.scan(text);
        let trimmed = code.trim();
        let between = if self.attr_depth > 0 {
            self.attr_depth = bracket_depth(trimmed, self.attr_depth);
            true
        } else if trimmed.starts_with("#[") || trimmed.starts_with("#![") {
            self.attr_depth = bracket_depth(trimmed, 0);
            true
        } else {
            trimmed.is_empty()
        };
        (code, between)
    }

    /// A context line is on the new side: it lexes like an added line and a test attribute on
    /// it owns the next added fn (git may slide an insertion past a shared `#[test]`), but
    /// its own fn is not an added one.
    fn add_context_line(&mut self, text: &str) {
        if !self.rust {
            return;
        }
        let (code, between) = self.scan(text);
        if !between {
            self.reset_carry();
        } else if is_test_attr(&code) && test_fn_names(&code, false).is_empty() {
            self.after_test_attr = true;
        }
    }

    /// Record one added line, and whether it directly follows an added test attribute.
    /// Only code counts: a `fn` inside a comment or a string never defines a test.
    fn add_line(&mut self, text: &str) {
        self.added_lines.push(text.to_string());
        if !self.rust {
            return;
        }
        let depth_before = self.attr_depth;
        let (code, between) = self.scan(text);
        let owned =
            self.after_test_attr && (!between || self.completes_attr_item(&code, depth_before));
        let names = test_fn_names(&code, owned);
        if !names.is_empty() {
            self.after_test_attr = false;
        } else if !(self.after_test_attr && between) {
            self.after_test_attr = is_test_attr(&code);
        }
        self.test_fn_names.extend(names);
    }

    /// `#[test]` then `#[ignore] fn real() {}`: the item sits on a line whose attribute is
    /// complete. A line inside an attribute that is still open owns no item.
    fn completes_attr_item(&self, code: &str, depth_before: usize) -> bool {
        !is_test_attr(code)
            && self.attr_depth == 0
            && (depth_before > 0 || code.trim_start().starts_with("#["))
    }

    /// A context line, a removed line, a hunk or a file ends a test attribute's carry.
    fn reset_carry(&mut self) {
        self.after_test_attr = false;
    }

    /// A hunk starts. The lines between two hunks are not in the diff, so a comment or string
    /// the last hunk left open is assumed to still be open: the lexer state carries over. A
    /// comment that closed in the gap makes a real test unseen, which the author can fix.
    fn reset_hunk(&mut self) {
        self.reset_carry();
        self.attr_depth = 0;
    }

    /// A file starts: nothing of the previous file's lexing applies.
    fn reset_file(&mut self) {
        self.reset_hunk();
        self.lexer = Lexer::default();
        self.rust = true;
    }

    /// The file whose hunks follow: only `.rs` files hold test fns.
    fn enter_file(&mut self, path: &str) {
        self.rust = path.ends_with(".rs");
    }

    /// True when `token` names a changed file, by full path or by a trailing path suffix.
    fn has_file(&self, token: &str) -> bool {
        let suffix = format!("/{token}");
        self.files
            .iter()
            .any(|f| f == token || f.ends_with(&suffix))
    }
}

/// One `---`/`+++` line outside a hunk. See `DiffFacts::parse` for why `--- a/` waits.
fn read_file_header(facts: &mut DiffFacts, pending_old: &mut Option<String>, line: &str) {
    if let Some(path) = side_path(line, "--- ", "a/") {
        flush_old(facts, pending_old);
        *pending_old = Some(path);
    } else if let Some(path) = side_path(line, "+++ ", "b/") {
        *pending_old = None;
        facts.enter_file(&path);
        facts.files.insert(path);
    } else if line.starts_with("+++ /dev/null") {
        flush_old(facts, pending_old);
    }
}

/// The path on a `---`/`+++` line, unquoted, with its `a/` or `b/` side prefix removed.
fn side_path(line: &str, marker: &str, side: &str) -> Option<String> {
    let raw = line.strip_prefix(marker)?;
    let path = unquote_git_path(&header_path(raw));
    path.strip_prefix(side).map(str::to_string)
}

/// The `b/` path at the end of a `diff --git a/x b/x` line, quoted or not.
/// Git quotes a path that holds a quote, backslash or control byte, so a quoted
/// `b/` token always opens with ` "b/`.
fn git_header_b_path(rest: &str) -> Option<String> {
    if let Some((_, tail)) = rest.rsplit_once(" \"b/") {
        return unquote_git_path(&format!("\"b/{tail}"))
            .strip_prefix("b/")
            .map(str::to_string);
    }
    rest.rsplit_once(" b/").map(|(_, tail)| tail.to_string())
}

/// Old and new line counts from a `@@ -a[,b] +c[,d] @@` header. A missing count is 1.
fn hunk_counts(line: &str) -> Option<(usize, usize)> {
    let mut ranges = line.split_whitespace().skip(1);
    let old = ranges.next()?.strip_prefix('-')?;
    let new = ranges.next()?.strip_prefix('+')?;
    Some((range_len(old), range_len(new)))
}

fn range_len(range: &str) -> usize {
    range
        .split_once(',')
        .map_or(1, |(_, count)| count.parse().unwrap_or(0))
}

/// Undo git's C-quoting: surrounding quotes, then `\"`, `\\`, `\t`, `\n` and
/// three-digit octal bytes such as `\303`. Unquoted input is returned as is.
fn unquote_git_path(raw: &str) -> String {
    let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return raw.to_string();
    };
    let mut bytes = inner.bytes().peekable();
    let mut out = Vec::with_capacity(inner.len());
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'\\' {
            unescape_byte(&mut bytes)
        } else {
            byte
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decode the escape after a backslash. Octal takes up to three digits; an
/// unknown escape yields its own byte.
fn unescape_byte(bytes: &mut Peekable<Bytes<'_>>) -> u8 {
    match bytes.next() {
        Some(b'n') => b'\n',
        Some(b't') => b'\t',
        Some(first @ b'0'..=b'7') => octal_value(first, bytes),
        Some(other) => other,
        None => b'\\',
    }
}

/// Value of an octal escape whose first digit is already read; up to two more digits follow.
fn octal_value(first: u8, bytes: &mut Peekable<Bytes<'_>>) -> u8 {
    let mut value = first - b'0';
    for _ in 0..2 {
        let Some(&digit) = bytes.peek() else {
            break;
        };
        if !(b'0'..=b'7').contains(&digit) {
            break;
        }
        value = value.wrapping_mul(8).wrapping_add(digit - b'0');
        bytes.next();
    }
    value
}

fn flush_old(facts: &mut DiffFacts, pending_old: &mut Option<String>) {
    if let Some(old) = pending_old.take() {
        facts.files.insert(old);
    }
}

/// The path field of a header line, without the tab-separated timestamp git may append.
fn header_path(path: &str) -> String {
    path.split('\t').next().unwrap_or(path).to_string()
}

#[cfg(test)]
thread_local! {
    /// How many patterns this thread has compiled.
    static PATTERNS_COMPILED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Compile a static pattern once; panics at first use (caught by `review_claims_patterns_all_compile`).
fn static_regex(pattern: &str) -> Regex {
    #[cfg(test)]
    PATTERNS_COMPILED.with(|n| n.set(n.get() + 1));
    Regex::new(pattern).expect("static review_claims regex must compile")
}

/// A captured count, with any thousands separators removed: "1,000" is 1000.
fn group_number(cap: &Captures<'_>, idx: usize) -> Option<usize> {
    cap.get(idx)?.as_str().replace(',', "").parse().ok()
}

fn push(out: &mut Vec<Mismatch>, kind: ClaimKind, claimed: String, observed: String, line: &str) {
    out.push(Mismatch {
        kind,
        claimed,
        observed,
        quote: line.trim().to_string(),
    });
}

/// Clause breaks: punctuation and contrast words. A change verb applies only
/// to the path in its own clause, so "Unlike the old `x.rs`, this change keeps
/// the handler" does not claim `x.rs` changed.
const CLAUSE_BREAKS: &str = r"(?i)[,;:]|\s+(?:but|while|unlike|whereas)\s+";

static CHANGE_VERBS_RE: LazyLock<Regex> = LazyLock::new(|| static_regex(CHANGE_VERBS));
static CLAUSE_BREAKS_RE: LazyLock<Regex> = LazyLock::new(|| static_regex(CLAUSE_BREAKS));
static LIST_ITEM_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"(?i)^\s*(?:(?:and|or)\s+)?`[^`\s]+`\s*\.?\s*$"));
static BACKTICK_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| static_regex(r"`([^`\s]+)`"));

fn check_file_paths(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    // A bare backticked path after a comma or semicolon continues the list of a change clause.
    let mut listing = false;
    let mut prev_sep = "";
    let mut start = 0;
    for brk in CLAUSE_BREAKS_RE
        .find_iter(line)
        .map(Some)
        .chain(std::iter::once(None))
    {
        let (end, sep) = match brk {
            Some(m) => (m.start(), m.as_str()),
            None => (line.len(), ""),
        };
        let clause = &line[start..end];
        let names_change = CHANGE_VERBS_RE.is_match(clause);
        let list_item = listing && matches!(prev_sep, "," | ";") && LIST_ITEM_RE.is_match(clause);
        if names_change || list_item {
            check_clause_paths(clause, line, facts, out);
        }
        listing = names_change || list_item;
        prev_sep = sep;
        start = end + sep.len();
    }
}

/// Backticked repo paths in one clause that names a change. `line` is quoted in the mismatch.
fn check_clause_paths(clause: &str, line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    for cap in BACKTICK_TOKEN_RE.captures_iter(clause) {
        let Some(token) = cap.get(1).map(|m| m.as_str()) else {
            continue;
        };
        if is_repo_file_token(token) && !facts.has_file(token) {
            push(
                out,
                ClaimKind::FilePath,
                token.to_string(),
                "not among the files in the diff".to_string(),
                line,
            );
        }
    }
}

/// A repo-relative path with a known extension: `src/a/b.rs`, `review_claims.rs`, `.github/x.yml`.
/// Rejects URLs, flags, absolute paths, directories, `..` segments and dotted domains like `github.com/x`.
fn is_repo_file_token(token: &str) -> bool {
    if !has_path_chars(token) {
        return false;
    }
    let segments: Vec<&str> = token.split('/').collect();
    if segments.iter().any(|s| s.is_empty() || *s == "..") {
        return false;
    }
    let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
        return false;
    };
    if segments.len() > 1 && first.contains('.') && !first.starts_with('.') {
        return false;
    }
    has_repo_extension(last)
}

/// Only path characters, and not an absolute path or a flag.
fn has_path_chars(token: &str) -> bool {
    token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
        && !token.starts_with('/')
        && !token.starts_with('-')
}

/// A file name with a non-empty stem and a known repo extension.
fn has_repo_extension(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((stem, ext)) => !stem.is_empty() && REPO_EXTENSIONS.contains(&ext),
        None => false,
    }
}

/// Where the next character of a Rust source line sits.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Lex {
    #[default]
    Code,
    /// Inside a (nested) block comment of this depth.
    Block(usize),
    /// Inside a `"` string that has not closed.
    Str,
    /// Inside a raw string closed by `"` and this many `#`.
    Raw(usize),
}

/// A lexer that carries comment and string state from one line to the next.
#[derive(Debug, Default)]
struct Lexer {
    state: Lex,
}

impl Lexer {
    /// The line with every comment and string body blanked to spaces, so what is left is code.
    fn scan(&mut self, text: &str) -> String {
        let c: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < c.len() {
            let (next, keep) = self.step(&c, i);
            for &ch in &c[i..next] {
                out.push(if keep { ch } else { ' ' });
            }
            i = next;
        }
        out
    }

    /// Consume the token at `i`: where it ends, and whether it is code.
    fn step(&mut self, c: &[char], i: usize) -> (usize, bool) {
        match self.state {
            Lex::Block(depth) => (self.block_step(c, i, depth), false),
            Lex::Str => (self.str_step(c, i), false),
            Lex::Raw(hashes) => (self.raw_step(c, i, hashes), false),
            Lex::Code => self.code_step(c, i),
        }
    }

    /// One token inside a block comment of `depth`: `*/` closes one level, `/*` opens one.
    fn block_step(&mut self, c: &[char], i: usize, depth: usize) -> usize {
        match (c[i], c.get(i + 1).copied()) {
            ('*', Some('/')) => {
                self.state = match depth {
                    1 => Lex::Code,
                    _ => Lex::Block(depth - 1),
                };
                i + 2
            }
            ('/', Some('*')) => {
                self.state = Lex::Block(depth + 1);
                i + 2
            }
            _ => i + 1,
        }
    }

    /// One token inside a `"` string: a backslash takes the next character, `"` closes it.
    fn str_step(&mut self, c: &[char], i: usize) -> usize {
        match c[i] {
            '\\' => (i + 2).min(c.len()),
            '"' => {
                self.state = Lex::Code;
                i + 1
            }
            _ => i + 1,
        }
    }

    /// One token inside a raw string: `"` followed by `hashes` `#` closes it.
    fn raw_step(&mut self, c: &[char], i: usize, hashes: usize) -> usize {
        if c[i] == '"' && (1..=hashes).all(|k| c.get(i + k) == Some(&'#')) {
            self.state = Lex::Code;
            return (i + 1 + hashes).min(c.len());
        }
        i + 1
    }

    /// One token of code: a comment or string opener changes the state.
    fn code_step(&mut self, c: &[char], i: usize) -> (usize, bool) {
        if c[i] == '\'' {
            return char_literal_end(c, i).map_or((i + 1, true), |end| (end, false));
        }
        match (c[i], c.get(i + 1).copied()) {
            ('/', Some('/')) => (c.len(), false),
            ('/', Some('*')) => {
                self.state = Lex::Block(1);
                (i + 2, false)
            }
            ('"', _) => {
                self.state = Lex::Str;
                (i + 1, false)
            }
            ('r', _) => self.raw_open(c, i),
            _ => (i + 1, true),
        }
    }

    /// An `r` that may open a raw string: `r"`, `r#"`, `r##"` and so on, alone or after a `b` or `c` prefix. Anything else is code.
    fn raw_open(&mut self, c: &[char], i: usize) -> (usize, bool) {
        if prev_is_ident(c, i) && !prev_is_byte_prefix(c, i) {
            return (i + 1, true);
        }
        let hashes = c[i + 1..].iter().take_while(|&&h| h == '#').count();
        if c.get(i + 1 + hashes) != Some(&'"') {
            return (i + 1, true);
        }
        self.state = Lex::Raw(hashes);
        (i + 2 + hashes, false)
    }
}

/// Where a character literal that opens at `i` ends: `'\n'`, `'a'`. A lifetime is not one.
fn char_literal_end(c: &[char], i: usize) -> Option<usize> {
    match c.get(i + 1) {
        Some('\\') => {
            let close = (i + 3..c.len()).find(|&k| c[k] == '\'');
            Some(close.map_or(c.len(), |k| k + 1))
        }
        Some(_) if c.get(i + 2) == Some(&'\'') => Some(i + 3),
        _ => None,
    }
}

/// True when the character before `i` can continue an identifier.
fn prev_is_ident(c: &[char], i: usize) -> bool {
    i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_')
}

/// True when the character before `i` is a lone `b` or `c`: the `br"..."` and `cr"..."` prefixes.
fn prev_is_byte_prefix(c: &[char], i: usize) -> bool {
    i > 0 && matches!(c[i - 1], 'b' | 'c') && !(i > 1 && prev_is_ident(c, i - 1))
}

/// The `[` depth after `code`, starting from `depth`.
fn bracket_depth(code: &str, depth: usize) -> usize {
    code.chars().fold(depth, |d, ch| match ch {
        '[' => d + 1,
        ']' => d.saturating_sub(1),
        _ => d,
    })
}

static FN_DEF_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)"));

/// The fn names a test attribute names on this code line. Only the first `fn` after an
/// attribute is its test: `fn real() {} fn ghost() {}` or a fn nested in the test is not one.
/// `carried` is true when an attribute on an earlier line owns this line's first `fn`.
fn test_fn_names(code: &str, carried: bool) -> Vec<String> {
    let attrs = code
        .match_indices("#[")
        .filter(|&(at, _)| starts_test_attr(&code[at..]))
        .map(|(at, _)| at);
    carried
        .then_some(0)
        .into_iter()
        .chain(attrs)
        .filter_map(|from| FN_DEF_RE.captures(&code[from..]))
        .map(|caps| caps[1].to_string())
        .collect()
}

/// Attributes that make the next fn a test, as the text they start with. `#[rstest::fixture]`
/// and `#[rstest_reuse::template]` are not here: they mark a fixture or a template.
const TEST_ATTRS: [&str; 13] = [
    "#[test]",
    "#[tokio::test",
    "#[async_std::test",
    "#[actix_web::test",
    "#[actix_rt::test",
    "#[sqlx::test",
    "#[test_log::test",
    "#[wasm_bindgen_test",
    "#[rstest]",
    "#[rstest(",
    "#[rstest::rstest",
    "#[test_case",
    "#[quickcheck",
];

/// True when `text` begins with a test attribute.
fn starts_test_attr(text: &str) -> bool {
    TEST_ATTRS.iter().any(|attr| text.starts_with(attr))
}

/// A test attribute line: `#[test]` (alone or with its fn on the same line), `#[tokio::test]`,
/// `#[rstest]` or `#[test_case(..)]`, with or without arguments.
fn is_test_attr(text: &str) -> bool {
    starts_test_attr(text.trim())
}

/// Sentence and clause breaks for counts.
const COUNT_CLAUSE_BREAKS: &str = r"(?i);|\.\s+|\s+(?:but|while|unlike|whereas)\s+";

static COUNT_CLAUSE_BREAKS_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(COUNT_CLAUSE_BREAKS));
/// A comma breaks a clause only when a space follows it: in "1,000 files" the comma
/// is a thousands separator. Only clauses without an "in commit" phrase are split.
static COUNT_ITEM_BREAK_RE: LazyLock<Regex> = LazyLock::new(|| static_regex(r",\s+"));
/// "in commit <sha>" or "per commit": the clause is exempt, as on master. The sha
/// may be any 7-40 hex-letter word here.
static IN_COMMIT_SCOPE_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"(?i)\bin\s+commit\s+`?[0-9a-f]{7,40}\b|\bper[\s-]commit\b"));
/// A commit named by sha (group 1): "Commit <sha> was ...". The sha must hold a
/// digit (see `names_commit`): "commit defaced" names no commit.
static COMMIT_SCOPE_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"(?i)\bcommit\s+`?([0-9a-f]{7,40})\b"));
static INSERTIONS_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"(?i)\b(\d{1,3}(?:,\d{3})+|\d+)\s+insertions?\b"));
static DELETIONS_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"(?i)\b(\d{1,3}(?:,\d{3})+|\d+)\s+deletions?\b"));
/// Closing keywords for the `issue N` form: excludes bare `fix` so prose like
/// "Fix issue 17 where the parser panics." is not treated as a broken closing keyword.
const ISSUE_CLOSE_WORDS: &str = r"(?:closes?|closed|close|fixes|fixed|resolves?|resolved)";

/// Common prose words that follow "adds test ..." without naming a Rust test fn.
const TEST_NAME_STOPWORDS: &[&str] = &[
    "for",
    "to",
    "that",
    "in",
    "on",
    "of",
    "with",
    "from",
    "coverage",
    "suite",
    "cases",
    "case",
    "file",
    "files",
    "helper",
    "helpers",
    "fixture",
    "fixtures",
    "data",
    "harness",
    "matrix",
    "mode",
    "runner",
    "output",
    "support",
    "utility",
    "utilities",
    "infrastructure",
    "scaffolding",
    "only",
    "code",
    "checks",
    "check",
    "assertions",
    "runs",
    "run",
    "targets",
    "target",
    "timeout",
    "timeouts",
    "isolation",
    "flakiness",
    "regression",
    "regressions",
    "script",
    "scripts",
    "plan",
    "results",
    "result",
    "report",
    "reports",
    "logging",
    "logs",
    "env",
    "setup",
    "teardown",
    "cleanup",
];

static PAIR_COUNTS_RE: LazyLock<Regex> = LazyLock::new(|| {
    static_regex(
        r"(?:^|[^\w+])\+(\d{1,3}(?:,\d{3})+|\d+)\s*/\s*[-−]\s*(\d{1,3}(?:,\d{3})+|\d+)(?:[^\w]|$)",
    )
});
static FILES_CHANGED_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(r"(?i)\b(\d{1,3}(?:,\d{3})+|\d+)\s+files?\s+changed\b"));
static TEST_NAME_CLAIM_RE: LazyLock<Regex> = LazyLock::new(|| {
    static_regex(
        r"(?i)\b(?:adds?|added|new|introduces?|introduced)\s+(?:an?\s+|the\s+)?(?:unit\s+)?tests?\s+(?:named\s+|called\s+)?(?:`([A-Za-z_][A-Za-z0-9_]*)`|([A-Za-z_][A-Za-z0-9_]*)\b)",
    )
});
static COUNT_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    static_regex(&format!(
        r"(?i)^\s*(?:[-*+]\s+)?(?:{COUNTED_NOUNS})\s+(?:closed|fixed|resolved)\s*:\s*\d{{1,2}}\s*[.;,]?\s*$"
    ))
});
static COLON_CLOSE_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(&format!(r"(?i)\b{CLOSE_WORDS}\s*:\s*\d+\s*[.;,]?\s*$")));
static ISSUE_CLOSE_RE: LazyLock<Regex> =
    LazyLock::new(|| static_regex(&format!(r"(?i)\b{ISSUE_CLOSE_WORDS}\s+issues?\s+#?\d+\b")));

/// True when `clause` names a commit by a sha that holds a digit: "commit <sha>".
/// Hex-letter words such as "defaced" are prose, not shas.
fn names_commit(clause: &str) -> bool {
    COMMIT_SCOPE_RE.captures_iter(clause).any(|cap| {
        cap.get(1)
            .is_some_and(|sha| sha.as_str().bytes().any(|b| b.is_ascii_digit()))
    })
}

/// The clauses of `line` that do not talk about a commit. "+3/-0 in commit abc"
/// describes that commit, not the PR head, so only its own clause is exempt:
/// "Changes 9 files changed; see commit abc1234." still checks the first clause,
/// and "Reverts commit abc1234, +99/-99 overall." still checks the second.
/// A clause holding "in commit <sha>" or "per commit" is exempt whole, so a comma
/// inside it ("In commit abc1234, +9/-9.") keeps its counts with that commit.
fn head_clauses(line: &str) -> Vec<&str> {
    let mut clauses = Vec::new();
    let mut start = 0;
    for m in COUNT_CLAUSE_BREAKS_RE.find_iter(line) {
        clauses.push(&line[start..m.start()]);
        start = m.end();
    }
    clauses.push(&line[start..]);
    let mut items = Vec::new();
    for clause in clauses {
        if IN_COMMIT_SCOPE_RE.is_match(clause) {
            continue;
        }
        // The sha may be written as code: "commit `abc1234`".
        items.extend(
            COUNT_ITEM_BREAK_RE
                .split(clause)
                .filter(|item| !names_commit(item)),
        );
    }
    items
}

fn check_line_counts(clauses: &[&str], facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    for &clause in clauses {
        check_clause_line_counts(clause, facts, out);
    }
}

fn check_clause_line_counts(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    // Each count pattern needs a digit (`\d` matches every Unicode Nd digit, all `is_numeric`).
    if !has_digit(line) {
        return;
    }
    check_pair_counts(line, facts, out);
    check_word_count(line, &INSERTIONS_RE, "insertions", facts.added, out);
    check_word_count(line, &DELETIONS_RE, "deletions", facts.removed, out);
}

/// `+N/-M` claims against the diff's added and removed counts.
fn check_pair_counts(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    let observed_pair = format!("+{}/-{} in diff", facts.added, facts.removed);
    for cap in PAIR_COUNTS_RE.captures_iter(line) {
        let (Some(n), Some(m)) = (group_number(&cap, 1), group_number(&cap, 2)) else {
            continue;
        };
        if n != facts.added || m != facts.removed {
            push(
                out,
                ClaimKind::LineCount,
                format!("+{n}/-{m}"),
                observed_pair.clone(),
                line,
            );
        }
    }
}

/// "N insertions" or "M deletions" against the diff's count of that kind.
fn check_word_count(line: &str, re: &Regex, noun: &str, observed: usize, out: &mut Vec<Mismatch>) {
    for cap in re.captures_iter(line) {
        if let Some(n) = group_number(&cap, 1).filter(|n| *n != observed) {
            push(
                out,
                ClaimKind::LineCount,
                format!("{n} {noun}"),
                format!("{observed} {noun}"),
                line,
            );
        }
    }
}

fn check_file_count(clauses: &[&str], facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    for &clause in clauses {
        check_clause_file_count(clause, facts, out);
    }
}

/// True when `text` holds a character that `\d` can match. `is_numeric` covers all of `\d`.
fn has_digit(text: &str) -> bool {
    text.chars().any(char::is_numeric)
}

fn check_clause_file_count(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    if !has_digit(line) {
        return;
    }
    for cap in FILES_CHANGED_RE.captures_iter(line) {
        if let Some(n) = group_number(&cap, 1).filter(|n| *n != facts.files.len()) {
            push(
                out,
                ClaimKind::FileCount,
                format!("{n} files changed"),
                format!("{} files in diff", facts.files.len()),
                line,
            );
        }
    }
}

fn is_test_name_stopword(name: &str) -> bool {
    TEST_NAME_STOPWORDS
        .iter()
        .any(|w| w.eq_ignore_ascii_case(name))
}

fn check_test_names(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    for cap in TEST_NAME_CLAIM_RE.captures_iter(line) {
        let (name, backticked) = match (cap.get(1), cap.get(2)) {
            (Some(m), _) => (m.as_str(), true),
            (None, Some(m)) => (m.as_str(), false),
            (None, None) => continue,
        };
        if (!backticked && is_test_name_stopword(name)) || defines_test_fn(facts, name) {
            continue;
        }
        push(
            out,
            ClaimKind::TestName,
            name.to_string(),
            format!("no added test defines `fn {name}`"),
            line,
        );
    }
}

/// True when an added test attribute directly precedes an added line that defines `fn name`.
fn defines_test_fn(facts: &DiffFacts, name: &str) -> bool {
    facts.test_fn_names.contains(name)
}

fn check_close_keywords(line: &str, out: &mut Vec<Mismatch>) {
    // A whole line that is a status count ("Findings resolved: 3") is not a closing claim.
    // Every other line is checked exactly as before, so no clause or prefix can hide a claim.
    // "closes: 2177" at the end of a line, wherever the sentence starts ("This PR closes: 2177."):
    // a bare number after a colon is never a reference.
    let colon_claim = COLON_CLOSE_RE
        .find(line)
        .filter(|_| !COUNT_LINE_RE.is_match(line));
    // "close issue 2177": the word "issue" is never part of GitHub's closing syntax.
    if let Some(m) = colon_claim.or_else(|| ISSUE_CLOSE_RE.find(line)) {
        push(
            out,
            ClaimKind::CloseKeyword,
            m.as_str().trim().to_string(),
            "not a closing keyword GitHub parses (needs `closes #N`)".to_string(),
            line,
        );
    }
}

/// Nouns that make "<noun> resolved: 3" a count of things, as a regex alternation.
const COUNTED_NOUNS: &str = "findings|tests|issues|bugs|items|checks|comments|failures|errors|warnings|problems|tickets|cases|defects|prs";

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = r"diff --git a/src/cli/handlers/review_claims.rs b/src/cli/handlers/review_claims.rs
--- a/src/cli/handlers/review_claims.rs
+++ b/src/cli/handlers/review_claims.rs
@@ -0,0 +1,4 @@
+pub fn alpha() {}
+#[test]
+fn adds_thing() {
+}
diff --git a/src/cli/handlers/mod.rs b/src/cli/handlers/mod.rs
--- a/src/cli/handlers/mod.rs
+++ b/src/cli/handlers/mod.rs
@@ -1 +1,2 @@
 pub fn x() {}
-mod old;
+mod review_claims;
";

    /// A rename with one edit: git reports one file, with `--- a/` and `+++ b/` naming two paths.
    const RENAME_DIFF: &str = r"diff --git a/src/old_name.rs b/src/new_name.rs
similarity index 80%
rename from src/old_name.rs
rename to src/new_name.rs
--- a/src/old_name.rs
+++ b/src/new_name.rs
@@ -1 +1 @@
-fn a() {}
+fn b() {}
";

    #[test]
    fn plain_diff_rename_counts_one_file() {
        let plain = "--- a/src/old_name.rs\n+++ b/src/new_name.rs\n@@ -1 +1 @@\n-x\n+y\n";
        assert_eq!(DiffFacts::parse(plain).files.len(), 1);
        assert_eq!(DiffFacts::parse(RENAME_DIFF).files.len(), 1);
    }

    #[test]
    fn plain_diff_deletion_is_counted() {
        let plain = "--- a/src/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
        assert!(DiffFacts::parse(plain).files.contains("src/gone.rs"));
    }

    /// Each case is (label, text, diff, the claim kinds it must report).
    fn assert_kinds(cases: &[(&str, &str, &str, &[ClaimKind])]) {
        for &(label, text, diff, expect) in cases {
            let kinds: Vec<ClaimKind> = claim_vs_diff(text, diff).iter().map(|m| m.kind).collect();
            assert_eq!(kinds.as_slice(), expect, "{label}");
        }
    }

    #[test]
    fn review_claims_table() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &str, &[ClaimKind])] = &[
            ("empty text and empty diff", "", "", &[]),
            (
                "contrast clause naming a path is not a change claim",
                "Unlike the old `src/legacy.rs`, this change keeps the handler as it was.",
                DIFF,
                &[],
            ),
            (
                "change verb in its own clause still checks its path",
                "Keeps the handler, adds `src/cli/handlers/ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            ("empty diff, no claims", "Refactors the parser.", "", &[]),
            (
                "no claims with diff",
                "Refactors the parser.\nNo numbers here.",
                DIFF,
                &[],
            ),
            ("empty text with diff", "", DIFF, &[]),
            (
                "path false claim",
                "Adds `src/cli/handlers/ghost.rs` for the parser.",
                DIFF,
                &[FilePath],
            ),
            (
                "path true claim",
                "Adds `src/cli/handlers/review_claims.rs` for the parser.",
                DIFF,
                &[],
            ),
            ("path true basename", "Adds `review_claims.rs`.", DIFF, &[]),
            (
                "path not a change claim",
                "See `src/cli/handlers/ghost.rs` for context.",
                DIFF,
                &[],
            ),
            (
                "command, flag, URL not a path",
                "Adds `cargo`, `--flag` and `https://x.io/a.rs`.",
                DIFF,
                &[],
            ),
            (
                "line count false claim",
                "Changes +9/-1 overall.",
                DIFF,
                &[LineCount],
            ),
            (
                "line count true claim",
                "Changes +5/-1 overall, 5 insertions(+), 1 deletion(-).",
                DIFF,
                &[],
            ),
            (
                "insertions false claim",
                "Adds 7 insertions.",
                DIFF,
                &[LineCount],
            ),
            (
                "previous commit count is checked",
                "Previous commit was +9/-9.",
                DIFF,
                &[LineCount],
            ),
            ("dotted domain is not a path", "Adds `github.com/x.rs`.", DIFF, &[]),
            ("parent segment is not a path", "Adds `../x.rs`.", DIFF, &[]),
            (
                "file count false claim",
                "Touches 3 files changed in total.",
                DIFF,
                &[FileCount],
            ),
            ("file count true claim", "2 files changed.", DIFF, &[]),
            (
                "test name false claim",
                "Adds test `missing_case` for coverage.",
                DIFF,
                &[TestName],
            ),
            (
                "test name true claim",
                "Adds test `adds_thing` for coverage.",
                DIFF,
                &[],
            ),
            (
                "new test true claim",
                "New test `adds_thing` covers it.",
                DIFF,
                &[],
            ),
            (
                "non-test fn is not a test",
                "New test `alpha` covers it.",
                DIFF,
                &[TestName],
            ),
            (
                "close colon bare number false",
                "closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "close issue false",
                "Close issue 2177 with this change.",
                DIFF,
                &[CloseKeyword],
            ),
            ("closes hash true claim", "Closes #2177", DIFF, &[]),
            (
                "closes colon with hash not flagged",
                "Closes: #2177",
                DIFF,
                &[],
            ),
            (
                "fix count prose not flagged",
                "Fix 3 bugs in parser.",
                DIFF,
                &[],
            ),
            (
                "verb inside a longer word is not a change verb",
                "Read `docs/spec.md` for the address mapping and the credit terms, see renewal notes.",
                DIFF,
                &[],
            ),
            (
                "edit verb as a word still checked",
                "Edits `src/cli/handlers/ghost.rs` for the parser.",
                DIFF,
                &[FilePath],
            ),
            (
                "renamed file with edits counts once",
                "1 files changed in total.",
                RENAME_DIFF,
                &[],
            ),
            (
                "false red: findings resolved",
                "Findings resolved: 3",
                DIFF,
                &[],
            ),
            ("false red: tests fixed", "Tests fixed: 4", DIFF, &[]),
            ("false red: issues closed", "Issues closed: 2", DIFF, &[]),
            (
                "close colon mid-line still flagged",
                "This PR closes: 2177.",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "numbered closes colon still flagged",
                "1. closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "task-list closes colon still flagged",
                "- [ ] closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            ("false red: bugs fixed", "Bugs fixed: 5", DIFF, &[]),
            (
                "noun ending a sentence does not exempt",
                "Fixed 3 bugs. Closes: 2177.",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "noun with its own colon does not exempt",
                "Tests: closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "colon number not at line end is prose",
                "Fixes: 12 in parser",
                DIFF,
                &[],
            ),
            (
                "noun without punctuation, present tense keyword",
                "Fixed 3 bugs Closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "prs noun, present tense keyword",
                "Merged 2 PRs closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "issues noun, present tense keyword",
                "Issues closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "issue-sized past tense with noun still flagged",
                "Fixed 3 bugs closed: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "bugs closed issue number",
                "Bugs closed: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "tests fixed issue number",
                "Tests fixed: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "prs closed issue number",
                "PRs closed: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "twelve is still a number after a noun and a keyword",
                "Fixed 3 bugs closed: 12",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "noun then bare keyword clause",
                "Findings resolved: 3 and closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "count line with bullet and period is exempt",
                "- Tests fixed: 4.",
                DIFF,
                &[],
            ),
            (
                "bulleted closes colon still flagged",
                "- closes: 2177",
                DIFF,
                &[CloseKeyword],
            ),
            (
                "this commit count is checked",
                "This commit is +900/-2.",
                DIFF,
                &[LineCount],
            ),
            (
                "committed count is checked",
                "committed +900/-2",
                DIFF,
                &[LineCount],
            ),
            ("per commit count not checked", "Per commit +9/-9.", DIFF, &[]),
            (
                "in commit sha count not checked",
                "Net +9/-9 in commit abc1234.",
                DIFF,
                &[],
            ),
            (
                "in commit sha written as code is not checked",
                "Net +9/-9 in commit `abc1234`.",
                DIFF,
                &[],
            ),
        ];
        assert_kinds(cases);
    }

    #[test]
    fn review_claims_table_quoting_and_lists() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &str, &[ClaimKind])] = &[
            (
                "fenced block is quoted, not checked",
                "```\nAdds `ghost.rs`, +9/-9, 9 files changed, adds test `nope`, closes: 1\n```",
                DIFF,
                &[],
            ),
            (
                "list continuation of a change clause is checked",
                "Adds `src/cli/handlers/review_claims.rs`, `src/cli/handlers/ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "list continuation of a true path is silent",
                "Adds `src/cli/handlers/review_claims.rs`, `src/cli/handlers/mod.rs`.",
                DIFF,
                &[],
            ),
            (
                "contrast list item is not carried over",
                "Adds `src/cli/handlers/review_claims.rs`, but `src/cli/handlers/ghost.rs` stays.",
                DIFF,
                &[],
            ),
            (
                "plain list without a change verb is not checked",
                "Keeps the handler, `src/cli/handlers/ghost.rs`.",
                DIFF,
                &[],
            ),
            (
                "commit-scoped file count is checked",
                "This commit: 3 files changed.",
                DIFF,
                &[FileCount],
            ),
            (
                "tilde line does not close a backtick fence",
                "```\n~~~\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "backtick line does not close a tilde fence",
                "~~~\n```\nAdds `ghost.rs`.\n~~~",
                DIFF,
                &[],
            ),
            (
                "shorter fence does not close a longer one",
                "````\n```\nAdds `ghost.rs`.\n````",
                DIFF,
                &[],
            ),
            (
                "claim after a closed fence is checked",
                "```\nx\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "trailing spaces and tabs still close a fence",
                "```\nx\n```  \t\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a CR line ending still closes a fence",
                "```\r\nx\r\n```\r\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "trailing no-break space does not close a fence",
                "```\nx\n```\u{a0}\n```\nAdds `ghost2.rs`.\n```",
                DIFF,
                &[FilePath],
            ),
            (
                "text after the closing marker does not close a fence",
                "```\nx\n``` y\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "no-break space before a fence is not an indent",
                "\u{a0}```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "inline code with three backticks is prose, not a fence",
                "```x``` Adds `ghost.rs`.\nAdds `ghost2.rs`.",
                DIFF,
                &[FilePath, FilePath],
            ),
            (
                "indented three backticks is indented code, not a fence",
                "    ```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "tab indented fence is indented code, not a fence",
                "\t```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "three space indent still opens a fence",
                "   ```\nAdds `ghost.rs`.\n   ```",
                DIFF,
                &[],
            ),
            (
                "tilde fence may carry a backtick in its info string",
                "~~~ a`b\nAdds `ghost.rs`.\n~~~",
                DIFF,
                &[],
            ),
            (
                "backtick fence with an info string still opens",
                "```rust\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
        ];
        assert_kinds(cases);
    }

    #[test]
    fn review_claims_table_line_endings() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &str, &[ClaimKind])] = &[
            (
                "a bare CR after a closing fence ends its line",
                "```\nx\n```\rAdds `ghost.rs`.\nAdds `ghost2.rs`.",
                DIFF,
                &[FilePath, FilePath],
            ),
            (
                "a bare CR separates two prose claims",
                "Adds `ghost.rs`.\rAdds `ghost2.rs`.",
                DIFF,
                &[FilePath, FilePath],
            ),
            (
                "bare CR line endings open and close a fence",
                "Notes.\r```\rAdds `ghost.rs`.\r```\rAdds `ghost2.rs`.",
                DIFF,
                &[FilePath],
            ),
        ];
        assert_kinds(cases);
    }

    #[test]
    fn review_claims_table_html_blocks() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &str, &[ClaimKind])] = &[
            (
                "no fence opens inside a details block",
                "<details>\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a fence after the blank line in a details block opens",
                "<details><summary>Log</summary>\n\n```\nAdds `ghost.rs`.\n```\n\n</details>\nAdds `ghost2.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a line of spaces and tabs is blank",
                "<div>\n \t\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a no-break space line is not blank",
                "<details>\n\u{a0}\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a closing block tag starts a block",
                "</details>\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "block tag names ignore case",
                "<DETAILS open>\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a self-closed block tag starts a block",
                "<hr/>\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "an inline tag does not start a block",
                "<b>x</b>\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "an autolink does not start a block",
                "<https://example.com>\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a longer tag name with text after it does not start a block",
                "<divx> x\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "any complete tag alone on its line starts a block",
                "<divx>\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[FilePath],
            ),
            (
                "an indented tag is code, not a block",
                "    <details>\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a blank line does not end a pre block",
                "<pre>\n\n```\n</pre>\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a fence inside a pre block is quoted",
                "<pre>\n```\nAdds `ghost.rs`.\n```\n</pre>",
                DIFF,
                &[],
            ),
            (
                "text after a closing pre tag is checked",
                "<pre>\nAdds `ghost.rs`.\n</pre> Adds `ghost2.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a pre block may end on its first line",
                "<pre>x</PRE>\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a blank line does not end a comment",
                "<!--\n\n```\n-->\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a comment may end on its first line",
                "<!-- note -->\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a fence after the closing line of a comment opens",
                "<!--\nnote\n-->\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "an HTML tag inside a fence does not start a block",
                "```\n<details>\n```\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "an unclosed comment hides nothing",
                "<!-- unclosed\nAdds `ghost.rs`.\n\nAdds `ghost2.rs`.",
                DIFF,
                &[FilePath, FilePath],
            ),
            (
                "an unclosed pre block hides nothing",
                "<pre>\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
        ];
        assert_kinds(cases);
    }

    #[test]
    fn review_claims_table_containers() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &str, &[ClaimKind])] = &[
            (
                "a comment ends with its list item",
                "- a\n  <!--\n```\n-->\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a details block ends with its list item",
                "- a\n  <details>\n```\n\n```\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "an unclosed pre block ends with its list item",
                "- a\n  <pre>\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a pre block after a blank line ends with its list item",
                "- item\n\n  <pre>\n  log\n\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a fence four columns into a list item is quoted",
                "1. a\n\n    ```\n    Adds `ghost.rs`.\n    ```",
                DIFF,
                &[],
            ),
            (
                "an unclosed fence in a list item runs to the end of it",
                "- a\n    ```\n  Adds `ghost.rs`.",
                DIFF,
                &[],
            ),
            (
                "a tab before a fence in a list item still opens it",
                "- a\n\t```\n  Adds `ghost.rs`.",
                DIFF,
                &[],
            ),
            (
                "a fence opens after a comment the list item closed",
                "- a\n  <!--\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a fence opens after a comment with a blank line in a list item",
                "- a\n\n  <!--\n\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a fence opens after a details block in a list item",
                "1. Run it:\n\n   <details>\n```\nAdds `ghost.rs`.\n```",
                DIFF,
                &[],
            ),
            (
                "a fence in a list item ends with it",
                "- ```\n  Adds `ghost.rs`.\nAdds `ghost2.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a fence in a block quote ends with it",
                "> ```\n> Adds `ghost.rs`.\nAdds `ghost2.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a fence in a footnote is quoted",
                "[^1]: x\n\n    ```\n    Adds `ghost.rs`.\n    ```",
                DIFF,
                &[],
            ),
            (
                "a declaration ends at its first closing bracket",
                "<!X\n<div>\n```\nAdds `ghost.rs`.",
                DIFF,
                &[],
            ),
            (
                "an example inside a comment is hidden",
                "<!--\nExample:\n```\nAdds `ghost.rs`, +9/-9\n```\n-->\nReal text.",
                DIFF,
                &[],
            ),
            (
                "text after the end of a comment is checked",
                "<!--\nAdds `ghost.rs`.\n--> Adds `ghost2.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a script block is quoted",
                "<script>\n```\nAdds `ghost.rs`.\n```\n</script>",
                DIFF,
                &[],
            ),
            (
                "text before a closing pre tag is quoted",
                "<pre>\n```\nAdds `ghost.rs`.</pre>",
                DIFF,
                &[],
            ),
            (
                "a longer tag name is not a pre block",
                "<prelude>\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
            (
                "a pre tag inside another HTML block quotes nothing",
                "<span>\n<pre>\n\nAdds `ghost.rs`.",
                DIFF,
                &[FilePath],
            ),
        ];
        assert_kinds(cases);
    }

    #[test]
    fn mismatch_carries_claim_observed_and_quote() {
        let text = "Notes first.\n  Adds `ghost.rs` for the parser.  ";
        let found = claim_vs_diff(text, DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, "ghost.rs");
        assert_eq!(found[0].observed, "not among the files in the diff");
        assert_eq!(found[0].quote, "Adds `ghost.rs` for the parser.");
    }

    #[test]
    fn quoted_git_paths_count_as_changed_files() {
        let spaced = "diff --git \"a/na me.rs\" \"b/na me.rs\"\n--- \"a/na me.rs\"\n+++ \"b/na me.rs\"\n@@ -1 +1 @@\n-x\n+y\n";
        let accented =
            "diff --git \"a/caf\\303\\251.rs\" \"b/caf\\303\\251.rs\"\n@@ -1 +1 @@\n-x\n+y\n";
        assert!(DiffFacts::parse(spaced).files.contains("na me.rs"));
        assert!(DiffFacts::parse(accented).files.contains("café.rs"));
        assert_eq!(claim_vs_diff("1 file changed.", accented), Vec::new());
    }

    #[test]
    fn unquote_decodes_git_escapes() {
        assert_eq!(unquote_git_path("\"a/na me.rs\""), "a/na me.rs");
        assert_eq!(unquote_git_path("\"a/caf\\303\\251.rs\""), "a/café.rs");
        assert_eq!(unquote_git_path("\"q\\\"x\\\\y\\tz\\n\""), "q\"x\\y\tz\n");
        assert_eq!(unquote_git_path("plain.rs"), "plain.rs");
    }

    #[test]
    fn multi_file_diff_without_git_headers() {
        let diff = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-x\n+y\n--- a/src/b.rs\n+++ b/src/b.rs\n@@ -1 +1 @@\n-p\n+q\n";
        let facts = DiffFacts::parse(diff);
        assert_eq!(facts.files.len(), 2);
        assert_eq!((facts.added, facts.removed), (2, 2));
    }

    #[test]
    fn diff_facts_count_files_and_lines() {
        let facts = DiffFacts::parse(DIFF);
        assert_eq!(facts.files.len(), 2);
        assert_eq!(facts.added, 5);
        assert_eq!(facts.removed, 1);
        assert!(facts.added_lines.iter().any(|l| l == "fn adds_thing() {"));
    }

    fn check_thousands_separator(text: &str, expected_claimed: &str, expected_observed: &str) {
        let found = claim_vs_diff(text, DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, expected_claimed);
        assert_eq!(found[0].observed, expected_observed);
    }

    #[test]
    fn thousands_separator_is_one_number() {
        check_thousands_separator("Adds 1,000 insertions.", "1000 insertions", "5 insertions");
    }

    #[test]
    fn thousands_separator_in_pair_claim_is_checked() {
        let found = claim_vs_diff("Net +1,000/-0 lines.", DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, "+1000/-0");
    }

    #[test]
    fn thousands_separator_in_file_count_is_checked() {
        check_thousands_separator(
            "1,000 files changed.",
            "1000 files changed",
            "2 files in diff",
        );
    }

    fn check_commit_in_a_later_clause_does_not_exempt_the_count(
        text: &str,
        expected_claimed: &str,
        text_2: &str,
        expected_2: &str,
    ) {
        let found = claim_vs_diff(text, DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, expected_claimed);
        let found = claim_vs_diff(text_2, DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, expected_2);
    }

    #[test]
    fn commit_in_a_later_clause_does_not_exempt_the_count() {
        check_commit_in_a_later_clause_does_not_exempt_the_count(
            "Changes 9 files changed; see commit abc1234.",
            "9 files changed",
            "Net +9/-9 overall. Details in commit abc1234.",
            "+9/-9",
        );
    }

    #[test]
    fn commit_clause_is_still_exempt() {
        assert!(claim_vs_diff("9 files changed in commit abc1234.", DIFF).is_empty());
        assert!(claim_vs_diff("2 files changed. Per commit abc1234: +9/-9.", DIFF).is_empty());
    }

    fn check_exempt(text: &str, text_2: &str, text_3: &str) {
        assert!(claim_vs_diff(text, DIFF).is_empty());
        assert!(claim_vs_diff(text_2, DIFF).is_empty());
        assert!(claim_vs_diff(text_3, DIFF).is_empty());
    }

    #[test]
    fn named_commit_without_in_is_still_exempt() {
        // "Commit <sha>" with no "in" before it names one commit, not the PR head.
        check_exempt(
            "Commit abc1234 was +9/-9.",
            "Commit `abc1234` was +9/-9.",
            "commit abc1234 changed 9 files changed.",
        );
    }

    #[test]
    fn hex_words_after_commit_are_not_shas() {
        // "defaced" and "effaced" are made of a-f letters only, so they are prose.
        check_commit_in_a_later_clause_does_not_exempt_the_count(
            "This commit defaced 99 files changed.",
            "99 files changed",
            "commit effaced +99/-99.",
            "+99/-99",
        );
    }

    #[test]
    fn named_commit_exempts_only_its_own_clause() {
        // the comma ends the clause that names the commit: the PR-wide pair is checked
        check_commit_in_a_later_clause_does_not_exempt_the_count(
            "Commit abc1234 was +9/-9. Net +1/-0 overall.",
            "+1/-0",
            "Reverts commit abc1234, +99/-99 overall.",
            "+99/-99",
        );
    }

    #[test]
    fn comma_after_in_commit_phrase_stays_exempt() {
        // A count after a comma that follows "in commit <sha>" or "per commit" describes that commit.
        check_exempt(
            "In commit abc1234, +9/-9.",
            "Per commit, +9/-9.",
            "In commit abc1234: 3 files changed, 10 insertions(+), 2 deletions(-).",
        );
    }

    #[test]
    fn count_before_comma_and_in_commit_phrase_stays_exempt() {
        // The whole clause holding "in commit <sha>" is exempt, as on master: a comma inside it does not split it.
        assert!(claim_vs_diff("+7/-7, in commit abc1234 +9/-9.", DIFF).is_empty());
    }

    #[test]
    fn comma_after_other_commit_phrase_still_checks_the_pr() {
        // "Reverts commit <sha>" is not the in-commit form: the counts after the comma describe the PR.
        let found = claim_vs_diff("Reverts commit abc1234, +99/-99 overall.", DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, "+99/-99");
        let found = claim_vs_diff("commit effaced +99/-99.", DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, "+99/-99");
        let found = claim_vs_diff("This commit defaced 99 files changed.", DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, "99 files changed");
    }

    #[test]
    fn test_name_accepts_tokio_test_attribute() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,3 @@\n+#[tokio::test]\n+async fn runs() {\n+}\n";
        assert!(claim_vs_diff("Adds test `runs`.", diff).is_empty());
    }

    #[test]
    fn test_attr_does_not_carry_over_a_context_line() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -1 +1,3 @@\n+#[test]\n x\n+fn ghost() {\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", diff).len(), 1);
    }

    #[test]
    fn test_attr_carries_over_a_removed_line() {
        // the removed line is not on the new side, where the attribute sits right above the fn
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -1 +1,2 @@\n+#[test]\n-x\n+fn ghost() {\n";
        assert!(claim_vs_diff("Adds test `ghost`.", diff).is_empty());
    }

    #[test]
    fn test_attr_does_not_carry_over_a_hunk_boundary() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1 @@\n+#[test]\n@@ -5,0 +7 @@\n+fn ghost() {\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", diff).len(), 1);
    }

    #[test]
    fn test_name_accepts_attributes_and_comments_between_attr_and_fn() {
        for between in [
            "#[should_panic]",
            "#[ignore]",
            "#[cfg(unix)]",
            "/// docs",
            "// note",
        ] {
            let diff = format!(
                "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,4 @@\n+#[test]\n+{between}\n+fn ghost() {{\n+}}\n"
            );
            assert!(
                claim_vs_diff("Adds test `ghost`.", &diff).is_empty(),
                "{between}"
            );
        }
    }

    #[test]
    fn test_name_ignores_a_comment_that_mentions_the_fn() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,2 @@\n+#[test]\n+// fn ghost() is covered elsewhere\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", diff).len(), 1);
    }

    #[test]
    fn test_name_accepts_rstest_and_one_line_test_fns() {
        let one = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1 @@\n+#[test] fn ghost() {}\n";
        assert!(claim_vs_diff("Adds test `ghost`.", one).is_empty());
        let rs = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,3 @@\n+#[rstest]\n+fn ghost() {\n+}\n";
        assert!(claim_vs_diff("Adds test `ghost`.", rs).is_empty());
    }

    #[test]
    fn test_name_one_line_test_does_not_carry_to_the_next_fn() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,2 @@\n+#[test] fn other() {}\n+fn ghost() {}\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", diff).len(), 1);
    }

    #[test]
    fn test_name_ignores_a_block_comment_that_mentions_the_fn() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,2 @@\n+#[test]\n+/* fn ghost() */\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", diff).len(), 1);
    }

    #[test]
    fn test_name_keeps_the_carry_across_blank_lines() {
        let diff =
            "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,4 @@\n+#[test]\n+\n+\n+fn ghost() {}\n";
        assert!(claim_vs_diff("Adds test `ghost`.", diff).is_empty());
    }

    #[test]
    fn test_name_ignores_a_multi_line_block_comment_that_mentions_the_fn() {
        let diff =
            "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,4 @@\n+#[test]\n+/*\n+fn ghost() {}\n+*/\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", diff).len(), 1);
    }

    #[test]
    fn test_name_resumes_after_a_block_comment_closes() {
        let diff = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -0,0 +1,4 @@\n+#[test]\n+/* note\n+ more */\n+fn ghost() {}\n";
        assert!(claim_vs_diff("Adds test `ghost`.", diff).is_empty());
    }

    /// A one-hunk diff whose body is `lines` (each already prefixed with `+`, ` ` or `-`).
    fn hunk(lines: &[&str]) -> String {
        let new = lines.iter().filter(|l| !l.starts_with('-')).count();
        let old = lines.iter().filter(|l| !l.starts_with('+')).count();
        format!(
            "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -1,{old} +1,{new} @@\n{}\n",
            lines.join("\n")
        )
    }

    #[test]
    fn test_name_follows_the_new_side_of_the_diff() {
        let ghost = "Adds test `ghost`.";
        let flagged: [&[&str]; 5] = [
            &[
                "+#[test]",
                "+#[cfg(any(",
                "+x))] fn helper() {}",
                "+fn ghost() {}",
            ],
            // The item sits on a non-test attribute line; `ghost` is a plain fn after it.
            &["+#[test]", "+#[ignore] fn helper() {}", "+fn ghost() {}"],
            &["+#[rstest::fixture]", "+pub fn ghost() -> u32 { 1 }"],
            &["+#[rstest_reuse::template]", "+fn ghost() {}"],
            &["+#[test]", "+fn real() {}", "+fn ghost() {}"],
        ];
        for lines in flagged {
            assert_eq!(claim_vs_diff(ghost, &hunk(lines)).len(), 1, "{lines:?}");
        }
        let accepted: [(&str, &[&str]); 8] = [
            ("`helper`", &["+#[test]", "+#[ignore] fn helper() {}"]),
            ("`ghost`", &["+#[sqlx::test]", "+async fn ghost() {}"]),
            ("`ghost`", &["+#[rstest]", "+fn ghost() {}"]),
            (
                "`ghost`",
                &["+#[cfg(test)] mod t { #[test] fn ghost() {} }"],
            ),
            // git slid the insertion past the shared attribute, which is now context
            (
                "`ghost`",
                &[
                    " #[test]",
                    "+fn ghost() {}",
                    "+",
                    "+#[test]",
                    " fn old() {}",
                ],
            ),
            ("`ghost`", &["+#[test]", "-fn old() {}", "+fn ghost() {}"]),
            ("`ghost`", &[" #[test]", " #[ignore]", "+fn ghost() {}"]),
            (
                "`ghost`",
                &["+#[test]", "+#[test_case(1)] fn ghost(x: u8) {}"],
            ),
        ];
        for (name, lines) in accepted {
            let claim = format!("Adds test {name}.");
            assert!(claim_vs_diff(&claim, &hunk(lines)).is_empty(), "{lines:?}");
        }
        // a context fn is not an added one
        let context_fn = hunk(&[" #[test]", " fn ghost() {}", "+let x = 1;"]);
        assert_eq!(claim_vs_diff("Adds test `ghost`.", &context_fn).len(), 1);
    }

    #[test]
    fn test_name_ignores_fns_in_files_that_are_not_rust() {
        let doc = "diff --git a/docs/t.md b/docs/t.md\n--- a/docs/t.md\n+++ b/docs/t.md\n@@ -1 +1,3 @@\n+#[test]\n+fn ghost() {}\n+x\n";
        assert_eq!(claim_vs_diff("Adds test `ghost`.", doc).len(), 1);
        let both = format!("{doc}diff --git a/src/t.rs b/src/t.rs\n--- a/src/t.rs\n+++ b/src/t.rs\n@@ -1 +1,2 @@\n+#[test]\n+fn ghost() {{}}\n");
        assert!(claim_vs_diff("Adds test `ghost`.", &both).is_empty());
    }

    #[test]
    fn test_name_counts_only_the_first_fn_after_the_attribute() {
        for lines in [
            &["+#[test]", "+fn real() {} fn ghost() {}"][..],
            &["+#[test]", "+fn real() { fn ghost() {} }"][..],
            &["+#[test] fn real() {} fn ghost() {}"][..],
            &[
                "+#[test]",
                "+#[ignore]",
                "+async fn real() { fn ghost() {} }",
            ][..],
        ] {
            assert_eq!(
                claim_vs_diff("Adds test `ghost`.", &hunk(lines)).len(),
                1,
                "{lines:?}"
            );
        }
        for lines in [
            &["+#[test]", "+fn real() {} fn other() {}"][..],
            &["+#[test] fn one() {} #[test] fn ghost() {}"][..],
            &[
                "+#[tokio::test(flavor = \"multi_thread\")]",
                "+pub async fn ghost() {}",
            ][..],
        ] {
            let claim = if lines[0].contains("one()") || lines[1].contains("ghost") {
                "Adds test `ghost`."
            } else {
                "Adds test `real`."
            };
            assert!(claim_vs_diff(claim, &hunk(lines)).is_empty(), "{lines:?}");
        }
    }

    #[test]
    fn test_name_lexes_c_raw_strings() {
        let diff = hunk(&[
            "+let s = cr\"\\\";",
            "+/*",
            "+\"#[test]",
            "+fn ghost() {}",
            "+*/",
        ]);
        assert_eq!(claim_vs_diff("Adds test `ghost`.", &diff).len(), 1);
        let diff = hunk(&["+let s = cr#\"a\"b\"#;", "+#[test]", "+fn ghost() {}"]);
        assert!(claim_vs_diff("Adds test `ghost`.", &diff).is_empty());
    }

    #[test]
    fn test_name_lexer_state_carries_across_hunks_but_not_files() {
        let open = "--- a/src/t.rs\n+++ b/src/t.rs\n@@ -1,0 +1 @@\n+/*\n";
        let second_hunk = "@@ -9,0 +10,2 @@\n+#[test]\n+fn ghost() {}\n";
        let one_file = format!("{open}{second_hunk}");
        assert_eq!(claim_vs_diff("Adds test `ghost`.", &one_file).len(), 1);
        let git_files =
            format!("diff --git a/src/t.rs b/src/t.rs\n{open}diff --git a/src/u.rs b/src/u.rs\n--- a/src/u.rs\n+++ b/src/u.rs\n{second_hunk}");
        assert!(claim_vs_diff("Adds test `ghost`.", &git_files).is_empty());
        let plain_files = format!("{open}--- a/src/u.rs\n+++ b/src/u.rs\n{second_hunk}");
        assert!(claim_vs_diff("Adds test `ghost`.", &plain_files).is_empty());
    }

    #[test]
    fn test_name_ignores_a_fn_hidden_by_comment_or_string_state() {
        // Each form hides `fn ghost` from the compiler; none may count as a test definition.
        let forms: [(&str, &[&str]); 9] = [
            (
                "inline block comment after the attribute",
                &["+#[test] /* fn ghost() {} */"],
            ),
            (
                "context line inside an open block comment",
                &["+/*", " x", "+#[test]", "+fn ghost() {}", "+*/"],
            ),
            (
                "comment opened mid-line after an attribute",
                &["+#[test]", "+#[ignore] /*", "+fn ghost() {}", "+*/"],
            ),
            (
                "second comment opened on the same line",
                &["+#[test]", "+/* a */ /*", "+fn ghost() {}", "+*/"],
            ),
            (
                "multi-line attribute string",
                &["+#[test]", "+#[ignore = \"", "+fn ghost() {}", "+\"]"],
            ),
            (
                "nested block comment",
                &["+#[test]", "+/* a /* b */", "+fn ghost() {}", "+*/"],
            ),
            (
                "raw string",
                &["+#[test]", "+#[doc = r#\"", "+fn ghost() {}", "+\"#]"],
            ),
            (
                "test attribute inside a comment",
                &["+/*", "+#[test]", "+fn ghost() {}", "+*/"],
            ),
            (
                "multi-line attribute never closed",
                &["+#[test]", "+#[cfg(any(", "+fn ghost() {}"],
            ),
        ];
        for (what, lines) in forms {
            assert_eq!(
                claim_vs_diff("Adds test `ghost`.", &hunk(lines)).len(),
                1,
                "{what}"
            );
        }
    }

    #[test]
    fn test_name_accepts_a_real_fn_after_comment_and_string_state() {
        let forms: [(&str, &[&str]); 8] = [
            (
                "multi-line attribute string",
                &["+#[test]", "+#[ignore = \"one", "+two\"]", "+fn ghost() {}"],
            ),
            (
                "multi-line attribute",
                &[
                    "+#[test]",
                    "+#[cfg(any(",
                    "+unix,",
                    "+))]",
                    "+fn ghost() {}",
                ],
            ),
            (
                "block comment closes on a later added line",
                &["+#[test]", "+/* a", "+ b */", "+fn ghost() {}"],
            ),
            (
                "comment then fn on its own line",
                &["+#[test]", "+/* a */ /* b */", "+fn ghost() {}"],
            ),
            (
                "slash-star inside a string is no comment",
                &["+#[test]", "+#[doc = \"/*\"]", "+fn ghost() {}"],
            ),
            (
                "quote in a char literal is no string",
                &["+#[test]", "+#[doc = \"'\\\"'\"]", "+fn ghost() {}"],
            ),
            (
                "raw string attribute",
                &["+#[test]", "+#[doc = r#\"a\"b\"#]", "+fn ghost() {}"],
            ),
            (
                "one-line test after a closed comment",
                &["+/* a */ #[test] fn ghost() {}"],
            ),
        ];
        for (what, lines) in forms {
            assert!(
                claim_vs_diff("Adds test `ghost`.", &hunk(lines)).is_empty(),
                "{what}"
            );
        }
    }

    /// What the lexer leaves of `text`, with runs of blanks collapsed to one space.
    fn lexed(lx: &mut Lexer, text: &str) -> String {
        lx.scan(text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn lexer_blanks_comments_and_strings_and_carries_state() {
        let mut lx = Lexer::default();
        let steps: [(&str, &str, Lex); 16] = [
            ("let a = \"x\"; // fn b", "let a = ;", Lex::Code),
            ("fn a() /* open", "fn a()", Lex::Block(1)),
            ("fn b /* deeper", "", Lex::Block(2)),
            ("*/ */ fn c()", "fn c()", Lex::Code),
            ("let s = \"open", "let s =", Lex::Str),
            ("fn d\\\" still\"; fn e", "; fn e", Lex::Code),
            ("let r = r##\"a\"# b", "let r =", Lex::Raw(2)),
            ("c\"## fn f", "fn f", Lex::Code),
            ("let q = '\"'; fn g", "let q = ; fn g", Lex::Code),
            ("let t = '\\''; fn h", "let t = ; fn h", Lex::Code),
            ("let n = '\\n'; fn k", "let n = ; fn k", Lex::Code),
            ("fn i<'a>(x: &'a str)", "fn i<'a>(x: &'a str)", Lex::Code),
            ("let u = br#\"x\"#; fn j", "let u = b ; fn j", Lex::Code),
            ("for_r\"x", "for_r", Lex::Str),
            ("end\"; fn m", "; fn m", Lex::Code),
            ("fn n() {} // \"", "fn n() {}", Lex::Code),
        ];
        for (text, want, state) in steps {
            assert_eq!(lexed(&mut lx, text), want, "{text}");
            assert_eq!(lx.state, state, "{text}");
        }
    }

    #[test]
    fn bracket_depth_counts_open_attribute_brackets() {
        assert_eq!(bracket_depth("#[a(b[0])]", 0), 0);
        assert_eq!(bracket_depth("#[cfg(any(", 0), 1);
        assert_eq!(bracket_depth("))]", 1), 0);
        assert_eq!(bracket_depth("]]", 0), 0);
    }

    #[test]
    fn oversized_diff_is_silent() {
        let big = "x".repeat((1 << 20) + 1);
        assert!(claim_vs_diff("Adds `ghost.rs`.", &big).is_empty());
    }

    #[test]
    fn oversized_text_keeps_its_checked_prefix() {
        let text = format!("Adds `ghost.rs`.\n{}", "x".repeat((1 << 20) + 1));
        let found = claim_vs_diff(&text, DIFF);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].claimed, "ghost.rs");
    }

    #[test]
    fn oversized_text_drops_a_claim_past_the_cap() {
        let text = format!("{}\nAdds `ghost.rs`.", "x".repeat(1 << 20));
        assert!(claim_vs_diff(&text, DIFF).is_empty());
    }

    #[test]
    fn review_claims_patterns_all_compile() {
        let patterns: [&LazyLock<Regex>; 17] = [
            &CHANGE_VERBS_RE,
            &CLAUSE_BREAKS_RE,
            &LIST_ITEM_RE,
            &BACKTICK_TOKEN_RE,
            &FN_DEF_RE,
            &COUNT_CLAUSE_BREAKS_RE,
            &COUNT_ITEM_BREAK_RE,
            &IN_COMMIT_SCOPE_RE,
            &COMMIT_SCOPE_RE,
            &INSERTIONS_RE,
            &DELETIONS_RE,
            &PAIR_COUNTS_RE,
            &FILES_CHANGED_RE,
            &TEST_NAME_CLAIM_RE,
            &COUNT_LINE_RE,
            &COLON_CLOSE_RE,
            &ISSUE_CLOSE_RE,
        ];
        for re in patterns {
            assert!(!re.as_str().is_empty());
        }
    }

    /// Nanoseconds this thread has spent on a CPU, from its first `schedstat` field.
    /// `None` when the file is absent or unparsable, e.g. off Linux.
    fn thread_cpu_nanos() -> Option<u64> {
        let text = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        text.split_whitespace().next()?.parse().ok()
    }

    /// One timed run as `(duration, on_cpu)`. CPU time is used only when both
    /// readings exist and the clock advanced; a zero difference means the clock
    /// is not counting (schedstat reads "0 0 0"), so wall time is used instead.
    fn clock_sample(
        cpu_start: Option<u64>,
        cpu_end: Option<u64>,
        wall: std::time::Duration,
    ) -> (std::time::Duration, bool) {
        match (cpu_start, cpu_end) {
            (Some(before), Some(after)) if after > before => {
                (std::time::Duration::from_nanos(after - before), true)
            }
            _ => (wall, false),
        }
    }

    fn clock_label(cpu_only: bool) -> &'static str {
        if cpu_only {
            "thread CPU time"
        } else {
            "wall clock"
        }
    }

    #[test]
    fn review_claims_large_input_compiles_no_pattern_again() {
        const BODY_LINES: [&str; 5] = [
            "Updates `src/a.rs`, `src/b.rs`.\n",
            "Changes +4992/-0 overall, 4992 insertions, 0 deletions.\n",
            "2 files changed in total.\n",
            "Adds test `adds_thing` for coverage.\n",
            "Refactors parser; closes #2218.\n",
        ];
        let mut body = String::with_capacity(2000 * 64);
        for i in 0..1999 {
            body.push_str(BODY_LINES[i % BODY_LINES.len()]);
        }
        body.push_str("Adds `src/ghost.rs`.\n");

        let mut diff = String::with_capacity(5010 * 32);
        diff.push_str("diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -0,0 +1,2495 @@\n");
        diff.push_str("+#[test]\n+fn adds_thing() {}\n");
        for i in 0..2493 {
            diff.push_str(&format!("+fn helper_{i}() {{}}\n"));
        }
        diff.push_str("diff --git a/src/b.rs b/src/b.rs\n--- a/src/b.rs\n+++ b/src/b.rs\n@@ -0,0 +1,2497 @@\n");
        for i in 0..2497 {
            diff.push_str(&format!("+fn other_{i}() {{}}\n"));
        }

        assert_eq!(body.lines().count(), 2000);
        assert_eq!(diff.lines().count(), 5000);
        assert!(diff.len() < MAX_INPUT_BYTES);
        assert!(body.len() < MAX_INPUT_BYTES);

        // The defect this guards compiled the patterns again for every line (#2218).
        // The first call may compile each pattern it uses; the second must compile none.
        claim_vs_diff(&body, &diff);
        let compiled = PATTERNS_COMPILED.with(std::cell::Cell::get);
        claim_vs_diff(&body, &diff);
        let again = PATTERNS_COMPILED.with(std::cell::Cell::get) - compiled;
        assert_eq!(again, 0, "{again} patterns were compiled again");

        // Best of five: scheduler noise from parallel tests can inflate a
        // single run, so the minimum is measured and stops early under the limit.
        // The test binary runs many tests in parallel, so wall time also counts
        // time this thread was descheduled. Where `/proc/thread-self/schedstat`
        // reads, the thread's on-CPU time is measured instead; otherwise wall time.
        //
        // The limit is not a speed target. A healthy run takes 0.1 s on a fast machine
        // and has taken 0.3 s on a busy CI runner; the defect took 51 s (#2218).
        const LIMIT_MS: u64 = 1000;
        let limit = std::time::Duration::from_millis(LIMIT_MS);
        let mut best = std::time::Duration::MAX;
        let mut cpu_only = true;
        let mut mismatches = Vec::new();
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let cpu_start = thread_cpu_nanos();
            mismatches = claim_vs_diff(&body, &diff);
            let wall = start.elapsed();
            let (sample, on_cpu) = clock_sample(cpu_start, thread_cpu_nanos(), wall);
            cpu_only &= on_cpu;
            best = best.min(sample);
            if best < limit {
                break;
            }
        }
        let clock = clock_label(cpu_only);
        let elapsed = best;
        eprintln!(
            "review_claims large input: {:.2} ms best on the {clock} ({} mismatches)",
            elapsed.as_secs_f64() * 1000.0,
            mismatches.len()
        );
        assert_eq!(mismatches.len(), 1);
        assert_eq!(mismatches[0].claimed, "src/ghost.rs");
        assert!(
            elapsed < limit,
            "took {:.2} ms on the {clock} (limit {LIMIT_MS} ms)",
            elapsed.as_secs_f64() * 1000.0
        );
    }

    #[test]
    fn review_claims_2259_regressions() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &[ClaimKind])] = &[
            (
                "comma-prefixed insertion count",
                "Adds 2 files,7 insertions.",
                &[LineCount],
            ),
            (
                "comma-prefixed files changed count",
                "Touches x,3 files changed.",
                &[FileCount],
            ),
            (
                "fix verb does not false-positive on file mention",
                "Fixes the crash seen in `src/main.rs` while parsing.",
                &[],
            ),
            (
                "commit handler prose with line counts is still checked",
                "Refactors the commit handler: +50/-3 total.",
                &[LineCount],
            ),
            (
                "commit hook prose with line counts is still checked",
                "Adds commit hook +50/-3.",
                &[LineCount],
            ),
            (
                "prose fix issue N is not a closing keyword",
                "Fix issue 17 where the parser panics.",
                &[],
            ),
            (
                "closes issue N is still flagged as broken closing keyword",
                "Closes issue 17.",
                &[CloseKeyword],
            ),
            (
                "clause-split list items check second path",
                "Adds `src/cli/handlers/review_claims.rs`, `src/ghost.rs`.",
                &[FilePath],
            ),
            (
                "unicode minus with optional space is parsed",
                "Changes +9/\u{2212} 9 overall.",
                &[LineCount],
            ),
            (
                "unbackticked test name is checked",
                "Adds test nope",
                &[TestName],
            ),
            (
                "prose test phrase does not false-positive",
                "Adds test coverage for the parser.",
                &[],
            ),
        ];
        for (name, body, expected) in cases {
            let got: Vec<ClaimKind> = claim_vs_diff(body, DIFF)
                .into_iter()
                .map(|m| m.kind)
                .collect();
            assert_eq!(got, *expected, "case: {name} (body: {body})");
        }
    }
}
