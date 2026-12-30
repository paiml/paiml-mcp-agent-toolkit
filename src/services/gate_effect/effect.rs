//! INV-2100-2: "a reachable invocation whose failure cannot propagate is NOT
//! reachable".
//!
//! Running a gate is not the same as being gated by it. This module decides,
//! for one shell line that invokes the rule, whether a non-zero exit from that
//! line can still fail the job. The ways it cannot:
//!
//! 1. `continue-on-error` at job or step level (handled by the caller, which
//!    owns the YAML);
//! 2. the exit code is **suppressed** on the spot — `|| true`, `|| :`,
//!    `|| echo …`, a leading `-` in a Makefile recipe;
//! 3. the exit code is **captured but never compared** — assigned to a
//!    variable, consumed by `if`, swallowed by a pipeline without `pipefail`,
//!    or disarmed by `set +e`, with nothing downstream that exits non-zero;
//! 4. the wrapper **prints a failure verdict and then exits 0** (INV-2100-4);
//! 5. the line is **dead**: an earlier line in the same script fails
//!    unconditionally under errexit, so the invocation never runs (INV-2100-5);
//! 6. the invocation **compiles without executing** — `--no-run` and friends
//!    build the thing whose execution was supposed to be the evidence
//!    (INV-2100-6).
//!
//! GitHub runs `run:` blocks under `bash -e` by default — errexit on, but
//! **pipefail off** — so a piped invocation loses its status unless the script
//! turns pipefail on itself.

/// Why an invocation's failure cannot reach the required check.
/// Empty vector ⇒ the failure propagates.
pub type Suppressions = Vec<String>;

/// Assess the line at `idx` of `script`, which is known to contain the rule
/// invocation. Returns every reason the exit code cannot propagate.
#[provable_contracts_macros::contract(
    "comply-gate-effect-v1.yaml",
    equation = "failure_propagation"
)]
pub fn assess(script: &str, idx: usize) -> Suppressions {
    let lines: Vec<&str> = script.lines().collect();
    let Some(line) = lines.get(idx) else {
        return vec!["invocation line index out of range".into()];
    };
    let mut reasons = Suppressions::new();
    if let Some(r) = suppressed_on_the_spot(line) {
        reasons.push(r);
    }
    if let Some(r) = captured_never_compared(&lines, idx) {
        reasons.push(r);
    }
    if let Some(r) = compiles_without_executing(line) {
        reasons.push(r);
    }
    if let Some(r) = dead_after_unconditional_failure(&lines, idx) {
        reasons.push(r);
    }
    if let Some(r) = prints_failure_but_exits_zero(&lines, idx) {
        reasons.push(r);
    }
    reasons
}

/// INV-2100-6: flags that build the thing without running it. A job that
/// *compiles* a test suite establishes that it compiles, and nothing else — it
/// is not evidence that any assertion in it ever executed.
const COMPILE_ONLY_FLAGS: &[&str] = &["--no-run", "--dry-run", "--list"];

fn compiles_without_executing(line: &str) -> Option<String> {
    let code = line.split('#').next().unwrap_or("");
    let flag = COMPILE_ONLY_FLAGS.iter().find(|f| {
        code.split_whitespace()
            .any(|t| t.trim_end_matches(',') == **f)
    })?;
    Some(format!(
        "`{flag}` builds the invocation without executing it, so it cannot be evidence that the \
         rule ran"
    ))
}

/// INV-2100-5: an invocation that can never be reached can never fail anything.
/// Under `bash -e` an unconditional `false` or a non-zero `exit` ends the
/// script, so everything after it is decoration.
fn dead_after_unconditional_failure(lines: &[&str], idx: usize) -> Option<String> {
    if errexit_disabled_before(lines, idx) {
        return None; // handled, and named differently, by `captured_never_compared`
    }
    let (n, killer) = first_unconditional_failure_in(&lines[..idx])?;
    Some(format!(
        "line {} (`{killer}`) always fails and errexit is on, so the invocation on line {} never \
         runs",
        n + 1,
        idx + 1
    ))
}

/// The first line of `script` that fails every time it is reached, at the
/// script's **top level**.
///
/// Depth matters, and getting it wrong is the failure mode that would discredit
/// the whole rule: `if …; then exit 1; fi` is a working gate, not a job that
/// can never succeed. Only a failure nothing guards counts.
pub fn first_unconditional_failure(script: &str) -> Option<(usize, String)> {
    let lines: Vec<&str> = script.lines().collect();
    first_unconditional_failure_in(&lines)
}

fn first_unconditional_failure_in(lines: &[&str]) -> Option<(usize, String)> {
    let mut depth: usize = 0;
    for (n, raw) in lines.iter().enumerate() {
        let t = raw.split('#').next().unwrap_or("").trim();
        if t.is_empty() {
            continue;
        }
        // A line that opens a block is itself conditional, even when it also
        // closes it: `if …; then exit 1; fi` is a gate, not a dead job.
        let opens = openers(t);
        let guarded = depth > 0 || opens > 0;
        depth = (depth + opens).saturating_sub(closers(t));
        if guarded || t.contains("||") || t.contains("&&") {
            continue;
        }
        if t == "false" || exit_nonzero(t) {
            return Some((n, t.to_string()));
        }
    }
    None
}

fn openers(t: &str) -> usize {
    t.split_whitespace()
        .filter(|w| matches!(*w, "if" | "for" | "while" | "until" | "case"))
        .count()
}

fn closers(t: &str) -> usize {
    t.split_whitespace()
        .filter(|w| matches!(*w, "fi" | "done" | "esac"))
        .count()
}

/// INV-2100-4: the wrapper announces a failure and then exits 0.
///
/// This is the shape the `pmat quality-gate --perf` defect had: the verdict was
/// printed, the exit code was 0, and the job went green. Only an *explicit*
/// `exit 0` counts — a script that merely ends after printing may still be
/// carrying a non-zero status from the invocation itself.
fn prints_failure_but_exits_zero(lines: &[&str], idx: usize) -> Option<String> {
    let tail = &lines[idx..];
    if downstream_exits_nonzero(lines, idx) {
        return None;
    }
    let verdict = tail.iter().find(|l| prints_failure_verdict(l))?;
    if !tail.iter().any(|l| l.trim().starts_with("exit 0")) {
        return None;
    }
    Some(format!(
        "the script prints a failure verdict (`{}`) and then exits 0, so a failed run reports \
         success",
        verdict.trim()
    ))
}

/// Tokens a command uses to say it failed. Deliberately narrow: a false
/// positive here would call a working gate broken, and this rule's credibility
/// rests on never doing that.
const FAILURE_VERDICT_MARKERS: &[&str] =
    &["FAILED", "❌", "::error::", "NOT COMPLIANT", "VIOLATION"];

fn prints_failure_verdict(line: &str) -> bool {
    let code = line.split('#').next().unwrap_or("");
    let printing = ["echo", "printf", "cat"]
        .iter()
        .any(|c| code.trim_start().starts_with(c));
    printing && FAILURE_VERDICT_MARKERS.iter().any(|m| code.contains(m))
}

/// `|| true`, `|| :`, `|| echo …`, `|| exit 0`, or a Makefile recipe's leading `-`.
fn suppressed_on_the_spot(line: &str) -> Option<String> {
    let t = line.trim();
    if t.starts_with('-') && !t.starts_with("--") {
        return Some(
            "Makefile recipe line is prefixed with `-`, which ignores its exit code".into(),
        );
    }
    let after = t.split("||").nth(1)?.trim();
    let head = after.split_whitespace().next().unwrap_or("");
    let benign = matches!(head, "true" | ":" | "echo" | "printf" | "warn" | "cat");
    if benign {
        return Some(format!("exit code suppressed by `|| {head}`"));
    }
    if after.starts_with("exit 0") {
        return Some("exit code suppressed by `|| exit 0`".into());
    }
    None
}

/// The exit code is taken somewhere it stops being fatal, and nothing
/// downstream turns it back into a non-zero exit.
fn captured_never_compared(lines: &[&str], idx: usize) -> Option<String> {
    let line = lines[idx].trim();
    let kind = capture_kind(line, lines, idx)?;
    if downstream_exits_nonzero(lines, idx) {
        return None;
    }
    Some(format!("{kind}, and no later line exits non-zero on it"))
}

fn capture_kind(line: &str, lines: &[&str], idx: usize) -> Option<&'static str> {
    if is_assignment_capture(line) {
        return Some("exit code captured into a variable");
    }
    if line.starts_with("if ") || line.starts_with("if(") {
        return Some("exit code consumed by `if`");
    }
    if piped_without_pipefail(line, lines) {
        return Some("exit code lost to a pipeline (bash -e does not set pipefail)");
    }
    if errexit_disabled_before(lines, idx) {
        return Some("errexit disabled by an earlier `set +e`");
    }
    None
}

/// `VAR=$(cmd)` / `VAR=`cmd`` / `export VAR=$(cmd)`.
fn is_assignment_capture(line: &str) -> bool {
    let t = line
        .trim_start_matches("export ")
        .trim_start_matches("local ");
    let Some(eq) = t.find('=') else { return false };
    let name = &t[..eq];
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && (t[eq..].contains("$(") || t[eq..].contains('`'))
}

fn piped_without_pipefail(line: &str, lines: &[&str]) -> bool {
    let piped = line.split("||").next().unwrap_or(line).split('|').count() > 1;
    piped && !lines.iter().any(|l| l.contains("pipefail"))
}

fn errexit_disabled_before(lines: &[&str], idx: usize) -> bool {
    lines[..idx].iter().any(|l| {
        let t = l.trim();
        t == "set +e" || t.starts_with("set +e ") || t.contains("set +eo") || t == "set +ex"
    })
}

/// Something after the invocation can still end the job non-zero: an explicit
/// `exit <non-zero>`, a `$?` test, or a `::error::` annotation paired with an
/// exit. Conservative on purpose — a false "it propagates" is the failure mode
/// this whole rule exists to catch, so only literal non-zero exits count.
fn downstream_exits_nonzero(lines: &[&str], idx: usize) -> bool {
    lines[idx..].iter().skip(1).any(|l| {
        let t = l.trim();
        exit_nonzero(t) || t.starts_with("false") || t.contains("&& exit 1")
    })
}

fn exit_nonzero(t: &str) -> bool {
    let Some(rest) = t.strip_prefix("exit") else {
        return false;
    };
    let arg = rest.trim().trim_end_matches(';').trim();
    !arg.is_empty() && arg != "0"
}

fn has_odd_trailing_backslashes(s: &str) -> bool {
    s.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1
}

fn is_comment_boundary(out: &str) -> bool {
    out.is_empty()
        || out.ends_with(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '('))
}

fn step_cmdsub_byte_quoted(iq: u8, b: u8, len: usize, i: &mut usize, inner_q: &mut Option<u8>) {
    if iq == b'"' && b == b'\\' && *i < len {
        *i += 1;
    } else if b == iq {
        *inner_q = None;
    }
}

fn step_cmdsub_byte(bytes: &[u8], i: &mut usize, inner_q: &mut Option<u8>, depth: &mut usize) {
    let b = bytes[*i];
    *i += 1;
    if let Some(iq) = *inner_q {
        step_cmdsub_byte_quoted(iq, b, bytes.len(), i, inner_q);
        return;
    }
    if b == b'\\' && *i < bytes.len() {
        *i += 1;
    } else if b == b'\'' || b == b'"' {
        *inner_q = Some(b);
    } else if b == b'(' {
        *depth += 1;
    } else if b == b')' {
        *depth -= 1;
    }
}

fn skip_nested_cmdsub_bytes(bytes: &[u8], i: &mut usize) -> bool {
    *i += 1;
    let mut depth = 1usize;
    let mut inner_q: Option<u8> = None;
    while *i < bytes.len() && depth > 0 {
        step_cmdsub_byte(bytes, i, &mut inner_q, &mut depth);
    }
    depth == 0
}

fn skip_quoted_body(bytes: &[u8], i: &mut usize, q: u8, allow_bs: bool) {
    while *i < bytes.len() {
        let b = bytes[*i];
        *i += 1;
        if allow_bs && b == b'\\' && *i < bytes.len() {
            *i += 1;
        } else if q == b'"' && b == b'$' && bytes.get(*i) == Some(&b'(') {
            skip_nested_cmdsub_bytes(bytes, i);
        } else if b == q {
            break;
        }
    }
}

fn skip_quoted_bytes(bytes: &[u8], i: &mut usize, q: u8, allow_bs: bool) {
    *i += 1;
    skip_quoted_body(bytes, i, q, allow_bs);
}

fn skip_arith_parens(bytes: &[u8], i: &mut usize) {
    let mut depth = 0usize;
    while *i < bytes.len() {
        if bytes[*i] == b'(' {
            depth += 1;
        } else if bytes[*i] == b')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                *i += 1;
                return;
            }
        }
        *i += 1;
    }
}

fn try_skip_heredoc_non_op(bytes: &[u8], i: &mut usize) -> bool {
    let b = bytes[*i];
    if b == b'\\' {
        *i = (*i + 2).min(bytes.len());
        return true;
    }
    if b == b'$' && bytes.get(*i + 1) == Some(&b'\'') {
        *i += 1;
        skip_quoted_bytes(bytes, i, b'\'', true);
        return true;
    }
    if b == b'\'' || b == b'"' {
        skip_quoted_bytes(bytes, i, b, b == b'"');
        return true;
    }
    if b == b'(' && bytes.get(*i + 1) == Some(&b'(') {
        skip_arith_parens(bytes, i);
        return true;
    }
    false
}

fn is_heredoc_op_at(bytes: &[u8], i: usize) -> bool {
    bytes[i] == b'<'
        && bytes.get(i + 1) == Some(&b'<')
        && !matches!(bytes.get(i + 2), Some(b'<' | b'='))
}

fn find_unquoted_heredoc_tail(line: &str, open_before: Option<(char, bool)>) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    if let Some((q, allow_bs)) = open_before {
        skip_quoted_body(bytes, &mut i, q as u8, allow_bs);
    }
    while i < bytes.len() {
        if try_skip_heredoc_non_op(bytes, &mut i) {
            continue;
        }
        if bytes[i] == b'#' && is_comment_boundary(&line[..i]) {
            return None;
        }
        if is_heredoc_op_at(bytes, i) {
            return Some(&line[i + 2..]);
        }
        i += if bytes[i] == b'<' && bytes.get(i + 1) == Some(&b'<') {
            3
        } else {
            1
        };
    }
    None
}

fn step_delim_char(
    c: char,
    chars: &mut std::str::Chars<'_>,
    quote: &mut Option<char>,
    delim: &mut String,
) -> bool {
    if let Some(q) = *quote {
        if c == q {
            *quote = None;
        } else {
            delim.push(c);
        }
        return true;
    }
    if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '>' | '<' | ')') {
        return false;
    }
    if c == '\\' {
        if let Some(esc) = chars.next() {
            delim.push(esc);
        }
    } else if c == '\'' || c == '"' {
        *quote = Some(c);
    } else {
        delim.push(c);
    }
    true
}

fn parse_heredoc_delim_word(rest: &str) -> Option<String> {
    let mut delim = String::new();
    let mut chars = rest.trim_start().chars();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if !step_delim_char(c, &mut chars, &mut quote, &mut delim) {
            break;
        }
    }
    let valid = !delim.is_empty() && !delim.starts_with(|c: char| c.is_ascii_digit());
    valid.then_some(delim)
}

pub(super) fn raw_heredoc_delimiter(
    line: &str,
    open_before: Option<(char, bool)>,
) -> Option<(String, bool)> {
    let tail = find_unquoted_heredoc_tail(line, open_before)?;
    let (strip_tabs, rest) = tail.strip_prefix('-').map_or((false, tail), |r| (true, r));
    let delim = parse_heredoc_delim_word(rest)?;
    Some((delim, strip_tabs))
}

pub(super) fn matches_heredoc_end(line: &str, delim: &str, strip_tabs: bool) -> bool {
    let candidate = if strip_tabs {
        line.trim_start_matches('\t')
    } else {
        line
    };
    candidate.trim_end_matches('\r') == delim
}

pub(super) fn line_has_unquoted_comment(line: &str, open_before: Option<(char, bool)>) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    if let Some((q, allow_bs)) = open_before {
        skip_quoted_body(bytes, &mut i, q as u8, allow_bs);
    }
    while i < bytes.len() {
        if try_skip_heredoc_non_op(bytes, &mut i) {
            continue;
        }
        if bytes[i] == b'#' && is_comment_boundary(&line[..i]) {
            return true;
        }
        i += 1;
    }
    false
}

fn push_logical_line(
    raw: &str,
    idx: usize,
    open_quote: Option<(char, bool)>,
    start: &mut usize,
    cur: &mut String,
) -> Option<(usize, String)> {
    if cur.is_empty() {
        *start = idx;
    }
    let has_comment = if cur.is_empty() {
        line_has_unquoted_comment(raw, open_quote)
    } else {
        let mut combined = String::with_capacity(cur.len() + raw.len());
        combined.push_str(cur);
        combined.push_str(raw);
        line_has_unquoted_comment(&combined, open_quote)
    };
    let trimmed_end = raw.trim_end();
    if !has_comment && has_odd_trailing_backslashes(trimmed_end) {
        cur.push_str(&trimmed_end[..trimmed_end.len() - 1]);
        cur.push(' ');
        return None;
    }
    cur.push_str(raw);
    Some((*start, std::mem::take(cur)))
}

pub fn find_line(script: &str, needle: &str) -> Option<usize> {
    let mut heredoc: Option<(String, bool)> = None;
    let mut open_quote: Option<(char, bool)> = None;
    let mut cur = String::new();
    let mut start = 0usize;
    for (idx, raw) in script.lines().enumerate() {
        if let Some((ref delim, strip_tabs)) = heredoc {
            if matches_heredoc_end(raw, delim, strip_tabs) {
                heredoc = None;
            }
            continue;
        }
        let Some((line_idx, logical)) =
            push_logical_line(raw, idx, open_quote, &mut start, &mut cur)
        else {
            continue;
        };
        let open_before = open_quote;
        let code = unquoted_code_with_state(&logical, &mut open_quote);
        if code_invokes(&code, needle) {
            return Some(line_idx);
        }
        if open_quote.is_none() {
            heredoc = raw_heredoc_delimiter(&logical, open_before);
        }
    }
    if !cur.is_empty() && code_invokes(&unquoted_code_with_state(&cur, &mut open_quote), needle) {
        return Some(start);
    }
    None
}

pub(super) fn is_single_cmdsub(t: &str) -> bool {
    if !t.starts_with("$(") || !t.ends_with(')') {
        return false;
    }
    let bytes = t.as_bytes();
    let mut i = 1usize;
    skip_nested_cmdsub_bytes(bytes, &mut i) && i == bytes.len()
}

fn quoted_placeholder(inner: &str, quote_char: char, has_real_cmdsub: bool) -> String {
    if quote_char == '\'' {
        return "__QSTR__".to_string();
    }
    let t = inner.trim();
    if has_real_cmdsub && is_single_cmdsub(t) {
        let inner_code = unquoted_code_with_state(&t[2..t.len() - 1], &mut None);
        return format!("$({inner_code})");
    }
    if is_pmat_or_cargo_head(t) {
        let base = t.rsplit('/').next().unwrap_or(t);
        return if base.to_ascii_lowercase().contains("cargo") {
            "cargo".to_string()
        } else {
            "pmat".to_string()
        };
    }
    "__QSTR__".to_string()
}

fn step_cmdsub_quoted(
    iq: char,
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    inner_q: &mut Option<char>,
    out: &mut String,
) {
    if iq == '"' && c == '\\' {
        if let Some(esc) = chars.next() {
            out.push(esc);
        }
    } else if c == iq {
        *inner_q = None;
    }
}

fn step_cmdsub_char(
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    inner_q: &mut Option<char>,
    depth: &mut usize,
    out: &mut String,
) -> bool {
    if let Some(iq) = *inner_q {
        step_cmdsub_quoted(iq, c, chars, inner_q, out);
        return true;
    }
    if c == '\\' {
        if let Some(esc) = chars.next() {
            out.push(esc);
        }
    } else if c == '\'' || c == '"' {
        *inner_q = Some(c);
    } else if c == '(' {
        *depth += 1;
    } else if c == ')' {
        *depth -= 1;
        return *depth > 0;
    }
    true
}

pub(super) fn consume_nested_cmdsub(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    out: &mut String,
) {
    if let Some(open) = chars.next() {
        out.push(open);
    }
    let mut depth = 1usize;
    let mut inner_q: Option<char> = None;
    while let Some(c) = chars.next() {
        out.push(c);
        if !step_cmdsub_char(c, chars, &mut inner_q, &mut depth, out) {
            return;
        }
    }
}

fn read_quoted_literal(
    q: char,
    allow_bs: bool,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    open_quote: &mut Option<(char, bool)>,
) -> String {
    let mut inner = String::new();
    let mut has_real_cmdsub = false;
    while let Some(c) = chars.next() {
        if allow_bs && c == '\\' {
            if let Some(esc) = chars.next() {
                inner.push(esc);
            }
        } else if q == '"' && c == '$' && chars.peek() == Some(&'(') {
            if inner.trim().is_empty() {
                has_real_cmdsub = true;
            }
            inner.push('$');
            consume_nested_cmdsub(chars, &mut inner);
        } else if c == q {
            *open_quote = None;
            return quoted_placeholder(&inner, q, has_real_cmdsub);
        } else {
            inner.push(c);
        }
    }
    *open_quote = Some((q, allow_bs));
    "__QSTR__".to_string()
}

fn step_unquoted_char(
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    out: &mut String,
    open_quote: &mut Option<(char, bool)>,
) -> bool {
    if c == '\\' {
        chars.next();
        out.push(' ');
        return true;
    }
    if c == '$' && chars.peek() == Some(&'\'') {
        chars.next();
        out.push_str(&read_quoted_literal('\'', true, chars, open_quote));
        return true;
    }
    if c == '\'' || c == '"' {
        out.push_str(&read_quoted_literal(c, c == '"', chars, open_quote));
        return true;
    }
    if c == '#' && is_comment_boundary(out) {
        return false;
    }
    out.push(c);
    true
}

fn unquoted_code_with_state(line: &str, open_quote: &mut Option<(char, bool)>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    if let Some((q, allow_bs)) = *open_quote {
        let _ = read_quoted_literal(q, allow_bs, &mut chars, open_quote);
        out.push_str("__QSTR__");
    }
    while let Some(c) = chars.next() {
        if !step_unquoted_char(c, &mut chars, &mut out, open_quote) {
            break;
        }
    }
    out
}

fn is_pure_env_assignment(tok: &str) -> bool {
    let Some((lhs, rhs)) = tok.split_once('=') else {
        return false;
    };
    !lhs.is_empty()
        && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !rhs.starts_with('(')
        && !rhs.contains("$(")
        && !rhs.contains('`')
}

pub(super) fn is_shell_wrapper(tok: &str) -> bool {
    let base = tok.rsplit('/').next().unwrap_or(tok);
    matches!(
        base,
        "if" | "!"
            | "then"
            | "do"
            | "else"
            | "elif"
            | "exec"
            | "env"
            | "time"
            | "nice"
            | "nohup"
            | "command"
    )
}

fn is_value_taking_flag(tok: &str) -> bool {
    matches!(
        tok,
        "-n" | "-u" | "-C" | "-k" | "-s" | "--signal" | "--kill-after"
    )
}

struct PrefixScan {
    skip_next: bool,
    in_timeout: bool,
    saw_wrapper: bool,
}

fn scan_wrapper_or_cmd<'a>(tok: &'a str, st: &mut PrefixScan) -> Option<&'a str> {
    if st.in_timeout {
        st.in_timeout = false;
        return None;
    }
    let base = tok.rsplit('/').next().unwrap_or(tok);
    if base == "timeout" {
        st.in_timeout = true;
        st.saw_wrapper = true;
        return None;
    }
    if is_shell_wrapper(tok) {
        st.saw_wrapper = true;
        return None;
    }
    Some(tok)
}

fn is_skippable_prefix_tok(tok: &str) -> bool {
    tok.is_empty()
        || tok.contains('>')
        || tok.contains('<')
        || (tok.ends_with(')') && !tok.starts_with("$("))
        || is_pure_env_assignment(tok)
}

fn scan_prefix_token<'a>(raw: &'a str, st: &mut PrefixScan) -> Option<&'a str> {
    if st.skip_next {
        st.skip_next = false;
        return None;
    }
    if st.saw_wrapper && raw.starts_with('-') {
        st.skip_next = is_value_taking_flag(raw);
        return None;
    }
    let tok = raw.trim_start_matches(['@', '-', '+', '(', '{']);
    if is_skippable_prefix_tok(tok) {
        return None;
    }
    scan_wrapper_or_cmd(tok, st)
}

fn replace_closed_cmdsubs(prefix: &str) -> String {
    let mut out = String::with_capacity(prefix.len());
    let mut rest = prefix;
    while let Some(pos) = rest.find("=$(") {
        let bytes = rest.as_bytes();
        let mut i = pos + 2;
        if !skip_nested_cmdsub_bytes(bytes, &mut i) {
            out.push_str(&rest[..pos + 3]);
            rest = &rest[pos + 3..];
            continue;
        }
        out.push_str(&rest[..pos + 1]);
        out.push_str("__SUB__");
        rest = &rest[i..];
    }
    out.push_str(rest);
    out
}

pub(super) fn collapse_gha_exprs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find("${{") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 3..];
        let Some(close) = after.find("}}") else {
            out.push_str(&rest[pos..]);
            return out;
        };
        out.push_str("__GHA__");
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out
}

fn first_command_head(prefix: &str) -> Option<String> {
    let collapsed = collapse_gha_exprs(prefix);
    let normalized = replace_closed_cmdsubs(&collapsed);
    let mut st = PrefixScan {
        skip_next: false,
        in_timeout: false,
        saw_wrapper: false,
    };
    for raw in normalized.split_whitespace() {
        if let Some(tok) = scan_prefix_token(raw, &mut st) {
            return Some(tok.to_string());
        }
    }
    None
}

fn is_pmat_default_expr(h: &str) -> bool {
    h.starts_with("${PMAT:-")
        || h.starts_with("${PMAT_BIN:-")
        || h.starts_with("${pmat:-")
        || h.starts_with("${CARGO:-")
        || h.starts_with("${cargo:-")
}

fn is_pmat_or_cargo_head(raw_h: &str) -> bool {
    if raw_h.contains("=(") {
        return false;
    }
    let h = raw_h.strip_prefix("$$").map_or(raw_h, |_| &raw_h[1..]);
    if is_pmat_default_expr(h) {
        return true;
    }
    let base = h.rsplit('/').next().unwrap_or(h);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    matches!(
        stem,
        "pmat"
            | "cargo"
            | "$pmat"
            | "${pmat}"
            | "$(pmat)"
            | "$PMAT"
            | "${PMAT}"
            | "$(PMAT)"
            | "$PMAT_BIN"
            | "${PMAT_BIN}"
            | "$(PMAT_BIN)"
            | "$cargo"
            | "${cargo}"
            | "$(cargo)"
            | "$CARGO"
            | "${CARGO}"
            | "$(CARGO)"
    )
}

fn unwrap_assign_cmdsub(prefix: &str) -> &str {
    let Some((before, after)) = prefix.rsplit_once("$(") else {
        return prefix;
    };
    if before.ends_with('=') && !after.contains(')') {
        after
    } else {
        prefix
    }
}

fn stmt_head_runs_needle(stmt: &str, needle: &str) -> bool {
    let Some(pos) = stmt.find(needle) else {
        return false;
    };
    let closed = replace_closed_cmdsubs(stmt[..pos].trim());
    let unwrapped = unwrap_assign_cmdsub(&closed);
    let inner_stmts;
    let prefix = if unwrapped.len() < closed.len() {
        inner_stmts = split_code_stmts(unwrapped);
        inner_stmts.last().map_or(unwrapped, String::as_str)
    } else {
        unwrapped
    };
    match first_command_head(prefix) {
        None => true,
        Some(h) => is_pmat_or_cargo_head(&h),
    }
}

fn split_code_stmts(code: &str) -> Vec<String> {
    let mut stmts = Vec::new();
    let mut cur = String::new();
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' && cur.ends_with('=') && chars.peek() == Some(&'(') {
            cur.push(c);
            consume_nested_cmdsub(&mut chars, &mut cur);
            continue;
        }
        let is_redir_amp = c == '&' && (cur.ends_with(['>', '<']) || chars.peek() == Some(&'>'));
        if !is_redir_amp && matches!(c, ';' | '|' | '&') {
            stmts.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    stmts.push(cur);
    stmts
}

fn code_invokes(code: &str, needle: &str) -> bool {
    if !code.contains(needle) {
        return false;
    }
    let collapsed = collapse_gha_exprs(code);
    split_code_stmts(&collapsed)
        .iter()
        .any(|stmt| stmt_head_runs_needle(stmt, needle))
}
