//! Claim-versus-diff check for `pmat review` (#2177, slice of #2174).
//!
//! Pure: no I/O, no git, no network. The caller passes the PR text (title,
//! body and commit messages) and the unified diff at head. Each checkable
//! claim in the text that the diff does not bear out becomes one `Mismatch`.
//! Fenced code blocks are quoted material and are never checked. Where a
//! line is ambiguous the check stays silent: a false red is worse than a miss.

use std::collections::BTreeSet;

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
    /// "adds test `name`" where no added line defines `fn name`.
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
    let facts = DiffFacts::parse(diff);
    let mut out = Vec::new();
    for line in prose_lines(text) {
        check_file_paths(line, &facts, &mut out);
        check_line_counts(line, &facts, &mut out);
        check_file_count(line, &facts, &mut out);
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

/// Closing keywords, without the colon or issue forms that the check looks for.
const CLOSE_WORDS: &str = r"(?:closes?|closed|close|fix(?:es|ed)?|resolves?|resolved)";

/// Lines outside fenced code blocks.
fn prose_lines(text: &str) -> Vec<&str> {
    let mut in_fence = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            out.push(line);
        }
    }
    out
}

/// Facts read from a unified diff: changed files, added and removed line counts, added lines.
#[derive(Debug, Default)]
struct DiffFacts {
    files: BTreeSet<String>,
    added: usize,
    removed: usize,
    added_lines: Vec<String>,
}

impl DiffFacts {
    fn parse(diff: &str) -> Self {
        let mut facts = Self::default();
        let mut in_hunk = false;
        // The `--- a/` path of the current file. It counts only when the file is
        // deleted (`+++ /dev/null`); otherwise the `+++ b/` path names the same
        // file, and a rename would count it twice.
        let mut pending_old: Option<String> = None;
        for line in diff.lines() {
            if let Some(rest) = line.strip_prefix("diff --git ") {
                in_hunk = false;
                flush_old(&mut facts, &mut pending_old);
                facts.add_git_header(rest);
            } else if line.starts_with("@@") {
                in_hunk = true;
            } else if !in_hunk {
                read_file_header(&mut facts, &mut pending_old, line);
            } else {
                facts.add_hunk_line(line);
            }
        }
        flush_old(&mut facts, &mut pending_old);
        facts
    }

    /// Record the `b/` path of a `diff --git` header line.
    fn add_git_header(&mut self, rest: &str) {
        if let Some((_, b_path)) = rest.rsplit_once(" b/") {
            self.files.insert(b_path.to_string());
        }
    }

    /// Count one hunk body line: `+` adds a line, `-` removes one.
    fn add_hunk_line(&mut self, line: &str) {
        if let Some(added) = line.strip_prefix('+') {
            self.added += 1;
            self.added_lines.push(added.to_string());
        } else if line.starts_with('-') {
            self.removed += 1;
        }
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
    if let Some(path) = line.strip_prefix("--- a/") {
        flush_old(facts, pending_old);
        *pending_old = Some(header_path(path));
    } else if let Some(path) = line.strip_prefix("+++ b/") {
        *pending_old = None;
        facts.files.insert(header_path(path));
    } else if line.starts_with("+++ /dev/null") {
        flush_old(facts, pending_old);
    }
}

fn flush_old(facts: &mut DiffFacts, pending_old: &mut Option<String>) {
    if let Some(old) = pending_old.take() {
        facts.files.insert(old);
    }
}

fn header_path(path: &str) -> String {
    path.split('\t').next().unwrap_or(path).to_string()
}

fn compile(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

fn group_number(cap: &Captures<'_>, idx: usize) -> Option<usize> {
    cap.get(idx)?.as_str().parse().ok()
}

fn push(out: &mut Vec<Mismatch>, kind: ClaimKind, claimed: String, observed: String, line: &str) {
    out.push(Mismatch {
        kind,
        claimed,
        observed,
        quote: line.trim().to_string(),
    });
}

fn check_file_paths(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    let Some(verbs) = compile(CHANGE_VERBS) else {
        return;
    };
    if !verbs.is_match(line) {
        return;
    }
    let Some(re) = compile(r"`([^`\s]+)`") else {
        return;
    };
    for cap in re.captures_iter(line) {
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

fn check_line_counts(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    // A line about one commit ("+3/-0 in commit abc") describes that commit, not the PR head.
    if line.to_ascii_lowercase().contains("commit") {
        return;
    }
    check_pair_counts(line, facts, out);
    check_word_count(
        line,
        r"(?i)\b(\d+)\s+insertions?\b",
        "insertions",
        facts.added,
        out,
    );
    check_word_count(
        line,
        r"(?i)\b(\d+)\s+deletions?\b",
        "deletions",
        facts.removed,
        out,
    );
}

/// `+N/-M` claims against the diff's added and removed counts.
fn check_pair_counts(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    let observed_pair = format!("+{}/-{} in diff", facts.added, facts.removed);
    let Some(re) = compile(r"(?:^|[^\w+])\+(\d+)\s*/\s*-(\d+)(?:[^\w]|$)") else {
        return;
    };
    for cap in re.captures_iter(line) {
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
fn check_word_count(
    line: &str,
    pattern: &str,
    noun: &str,
    observed: usize,
    out: &mut Vec<Mismatch>,
) {
    let Some(re) = compile(pattern) else {
        return;
    };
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

fn check_file_count(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    let Some(re) = compile(r"(?i)\b(\d+)\s+files?\s+changed\b") else {
        return;
    };
    for cap in re.captures_iter(line) {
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

fn check_test_names(line: &str, facts: &DiffFacts, out: &mut Vec<Mismatch>) {
    let Some(claim) = compile(
        r"(?i)\b(?:adds?|added|new|introduces?|introduced)\s+(?:an?\s+|the\s+)?(?:unit\s+)?tests?\s+(?:named\s+|called\s+)?`([A-Za-z_][A-Za-z0-9_]*)`",
    ) else {
        return;
    };
    for cap in claim.captures_iter(line) {
        let Some(name) = cap.get(1).map(|m| m.as_str()) else {
            continue;
        };
        if !defines_fn(facts, name) {
            push(
                out,
                ClaimKind::TestName,
                name.to_string(),
                format!("no added line defines `fn {name}`"),
                line,
            );
        }
    }
}

fn defines_fn(facts: &DiffFacts, name: &str) -> bool {
    let Some(def) = compile(&format!(r"\bfn\s+{}\b", regex::escape(name))) else {
        return false;
    };
    facts.added_lines.iter().any(|l| def.is_match(l))
}

fn check_close_keywords(line: &str, out: &mut Vec<Mismatch>) {
    // "closes: 2177" at the end of a line: a bare number after a colon is never a reference.
    let Some(colon_form) = compile(&format!(r"(?i)\b{CLOSE_WORDS}\s*:\s*\d+\s*[.;,]?\s*$")) else {
        return;
    };
    // "close issue 2177": the word "issue" is never part of GitHub's closing syntax.
    let Some(issue_form) = compile(&format!(r"(?i)\b{CLOSE_WORDS}\s+issues?\s+#?\d+\b")) else {
        return;
    };
    if let Some(m) = colon_form.find(line).or_else(|| issue_form.find(line)) {
        push(
            out,
            ClaimKind::CloseKeyword,
            m.as_str().trim().to_string(),
            "not a closing keyword GitHub parses (needs `closes #N`)".to_string(),
            line,
        );
    }
}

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
 pub mod x;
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

    #[test]
    fn review_claims_table() {
        use ClaimKind::*;
        let cases: &[(&str, &str, &str, &[ClaimKind])] = &[
            ("empty text and empty diff", "", "", &[]),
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
                "commit-scoped count not checked",
                "Previous commit was +9/-9.",
                DIFF,
                &[],
            ),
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
                "New test `alpha` covers it.",
                DIFF,
                &[],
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
                "fenced block is quoted, not checked",
                "```\nAdds `ghost.rs`, +9/-9, 9 files changed, adds test `nope`, closes: 1\n```",
                DIFF,
                &[],
            ),
        ];
        for &(label, text, diff, expect) in cases {
            let kinds: Vec<ClaimKind> = claim_vs_diff(text, diff).iter().map(|m| m.kind).collect();
            assert_eq!(kinds.as_slice(), expect, "{label}");
        }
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
    fn diff_facts_count_files_and_lines() {
        let facts = DiffFacts::parse(DIFF);
        assert_eq!(facts.files.len(), 2);
        assert_eq!(facts.added, 5);
        assert_eq!(facts.removed, 1);
        assert!(facts.added_lines.iter().any(|l| l == "fn adds_thing() {"));
    }
}
