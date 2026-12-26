//! Find `#[test]` functions that cannot fail.
//!
//! # Why this exists
//!
//! A stack-wide audit counted ~933 tests across the fleet whose bodies contain
//! nothing that can fail. 714 of forjar's 802 live in files named `tests_cov_*`,
//! and 584 of them use `let _ = <fallible call>;` — the minimum edit that
//! executes a line without checking anything.
//!
//! That is not carelessness, it is the predictable response to an incentive.
//! Line coverage is the only metric in the fleet with a hard floor (copia
//! `coverage_min: 95.0`, forjar `--fail-under-lines 95`, whisper
//! `COV_THRESHOLD ?= 95`). Line coverage measures **execution**, not
//! **verification**, so under a hard floor `let _ = call();` is the cheapest
//! way to comply. The metric that would oppose it — mutation kill rate — is
//! what `cargo mutants` measures, one run of the tests per mutant.
//!
//! In the pass/fail vocabulary a test that executes code and discards the result
//! IS a passing test. Nothing distinguishes "the assertion held" from "there was
//! no assertion". This module makes that distinction expressible.
//!
//! # Why this parses Rust rather than grepping it
//!
//! The question "does this test body contain an assertion?" is not answerable by
//! line matching: bodies span lines, `assert` appears inside strings and
//! comments, and helper functions defined inside a test body have their own
//! bodies. Every text-based draft of a detector in this crate has needed several
//! rounds of false-positive removal for exactly those reasons. `syn` answers the
//! question directly, so the failure modes that remain are semantic ones worth
//! arguing about rather than lexical accidents.
//!
//! # What is deliberately NOT flagged
//!
//! - `#[should_panic]` tests — the attribute IS the assertion.
//! - Tests returning `Result` that use `?` — a propagated error fails the test.
//! - `.unwrap()` / `.expect()` — a panic on the unhappy path is a real failure
//!   mode, weaker than an assertion but not vacuous.
//! - Tests that call a helper which asserts, through any number of calls (see `calls`).
//!   When a call leaves the project the answer is "not known", and the report says so.

mod calls;

use super::source_line_index::FunctionSpans;
use calls::{Answer, CallGraph, Function};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use syn::visit::Visit;

/// Why a test cannot fail.
///
/// # The objection worth answering
///
/// forjar's `test_stdout_writer_does_not_panic` calls five methods and asserts
/// nothing, and its name argues that not panicking IS the assertion. That is
/// true as far as it goes — but it is true of *every* test ever written, so if
/// incidental panic-catching counts as a failure mode then no test is vacuous
/// and the word means nothing.
///
/// The distinction this type draws is therefore narrower and stateable: a
/// `NoFailureMode` test can still catch a panic in the code it calls. What it
/// cannot do is notice a **wrong answer**. It is a smoke test, and reporting it
/// as one is the point — a suite of them satisfies a line-coverage floor while
/// leaving every computed value unchecked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Vacuity {
    /// The body contains no assertion, no panic, no `?` and no unwrap. It runs
    /// code and discards the outcome: it would catch a panic, but not a wrong
    /// answer.
    NoFailureMode,
    /// The body asserts something that is true for every input:
    /// `assert!(true)`, `assert!(r.is_ok() || r.is_err())`, `assert_eq!(x, x)`.
    Tautology,
}

impl Vacuity {
    pub fn as_str(self) -> &'static str {
        match self {
            Vacuity::NoFailureMode => "no-failure-mode",
            Vacuity::Tautology => "tautology",
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Vacuity::NoFailureMode => "smoke test: catches a panic, not a wrong answer",
            Vacuity::Tautology => "asserts something true for every input",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VacuousTest {
    pub file: String,
    pub line: usize,
    pub name: String,
    pub kind: Vacuity,
    /// For a tautology, the offending assertion as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// A test without a failure mode of its own that calls something which is not in the project, or
/// has the name of several functions of which some can fail (GH-2784).
#[derive(Debug, Clone, Serialize)]
pub struct UnknownTest {
    pub file: String,
    pub line: usize,
    pub name: String,
    pub calls: Vec<String>,
}

/// A test that returns early when its fixture is missing. Not vacuous by
/// construction — it may assert plenty when the fixture is present — but it
/// reports PASS on a machine where it checked nothing, and unlike `#[ignore]`
/// that is invisible in the test output.
#[derive(Debug, Clone, Serialize)]
pub struct ConditionalSkip {
    pub file: String,
    pub line: usize,
    pub name: String,
    /// The guard that triggers the early return, as written.
    pub guard: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Skipped {
    pub unreadable: Vec<String>,
    /// Files `syn::parse_file` rejects. In this tree they are all legitimate:
    /// `include!` fragments, which are deliberately not balanced because their
    /// closing brace lives in the includer (`work_tests_part1.rs` has 56 `{`
    /// and 53 `}`), and non-Rust content carrying a `.rs` extension (the demo
    /// HTML templates). Neither is a defect — but the tests inside them are
    /// real and go unjudged, so they are counted, not merely listed.
    pub unparseable: Vec<String>,
    /// `#[test]` markers found textually in files that could not be parsed.
    /// This is what makes the FLOOR a magnitude instead of an apology.
    pub unmeasured_tests: usize,
}

impl Skipped {
    pub fn total(&self) -> usize {
        self.unreadable.len() + self.unparseable.len()
    }
}

/// Count `#[test]`-ish attributes in text, for files that will not parse.
fn count_test_markers(src: &str) -> usize {
    src.lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.starts_with("//")
                && (t.starts_with("#[test]")
                    || t.starts_with("#[tokio::test")
                    || t.starts_with("#[rstest")
                    || t.starts_with("#[test_case"))
        })
        .count()
}

/// A private or `pub(crate)` non-test function that contains assertions or a
/// `#[contract]` attribute, yet has zero call sites across the analyzed crate
/// (Rattle proof-theater transfer, `#2571`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeadAssertion {
    pub file: String,
    pub line: usize,
    pub name: String,
    pub visibility: String,
    pub assertion_count: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub vacuous: Vec<VacuousTest>,
    /// Neither "can fail" nor "cannot fail" is known of these.
    pub not_known: Vec<UnknownTest>,
    pub conditional_skips: Vec<ConditionalSkip>,
    /// Uncalled private/`pub(crate)` assertion-bearing functions (`--include-dead-assertions`).
    /// `None` when the scan was not requested, which is not the same as finding none.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub dead_assertions: Option<Vec<DeadAssertion>>,
    /// Denominator: `#[test]` functions actually examined.
    pub tests_examined: usize,
    /// Denominator: files actually parsed.
    pub files_parsed: usize,
    pub skipped: Skipped,
}

impl Report {
    pub fn by_kind(&self) -> BTreeMap<&'static str, usize> {
        let mut m = BTreeMap::new();
        for v in &self.vacuous {
            *m.entry(v.kind.as_str()).or_insert(0) += 1;
        }
        m
    }

    /// The rate, which is the number that actually means something: 800 vacuous
    /// tests out of 17,000 is a different problem from 800 out of 900.
    pub fn rate(&self) -> f64 {
        if self.tests_examined == 0 {
            return 0.0;
        }
        self.vacuous.len() as f64 / self.tests_examined as f64 * 100.0
    }

    pub fn summary(&self) -> String {
        let mut s = format!(
            "{} of {} #[test] fns cannot fail ({:.1}%) across {} parsed file(s); \
             {} not known; {} more skip silently when a fixture is missing",
            self.vacuous.len(),
            self.tests_examined,
            self.rate(),
            self.files_parsed,
            self.not_known.len(),
            self.conditional_skips.len(),
        );
        if self.skipped.total() > 0 {
            s.push_str(&format!(
                " — FLOOR ONLY: {} file(s) not analysed ({} unreadable, {} unparseable), \
                 holding {} unjudged #[test] fn(s)",
                self.skipped.total(),
                self.skipped.unreadable.len(),
                self.skipped.unparseable.len(),
                self.skipped.unmeasured_tests,
            ));
        }
        s
    }
}

/// What a function body does that could make a test fail.
#[derive(Debug, Default, Clone, Copy)]
struct FailureModes {
    asserts: usize,
    /// Assertions that hold for every input.
    tautologies: usize,
    panics: usize,
    /// `?`, `.unwrap()`, `.expect()`
    propagates: usize,
}

impl FailureModes {
    /// An assertion that can discriminate, or any other way to fail.
    fn can_fail(self) -> bool {
        self.asserts > self.tautologies || self.panics > 0 || self.propagates > 0
    }
}

/// `name(..)`, `Owner::name(..)` or `x.name(..)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Call {
    /// The first name of the path: `fs` in `fs::write(..)`.
    root: Option<String>,
    owner: Option<String>,
    name: String,
    is_method: bool,
}

impl Call {
    fn method(name: String) -> Self {
        Self {
            root: None,
            owner: None,
            name,
            is_method: true,
        }
    }

    /// `None` for `Some(..)` and the like, which run nothing.
    fn path(path: &syn::Path) -> Option<Self> {
        let is_type = |name: &str| name.starts_with(char::is_uppercase) || is_primitive(name);
        let mut names = path.segments.iter().rev().map(|s| s.ident.to_string());
        let name = names.next()?;
        let owner = names.next().filter(|owner| is_type(owner));
        (!is_type(&name)).then_some(Self {
            root: path.segments.first().map(|s| s.ident.to_string()),
            owner,
            name,
            is_method: false,
        })
    }
}

fn is_primitive(name: &str) -> bool {
    matches!(
        name,
        "str" | "char" | "bool" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
    ) || matches!(
        name,
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "f32" | "f64"
    )
}

/// Walks a function body counting the ways it could fail, and records what it calls.
#[derive(Default)]
struct BodyFacts {
    modes: FailureModes,
    calls: BTreeSet<Call>,
    /// Names given as an argument: calls if a function has the name.
    passed: BTreeSet<Call>,
    variables: HashSet<String>,
    /// The variables that are closures: what they do is counted here already.
    closures: HashSet<String>,
    /// The first tautological assertion seen, for the report.
    first_tautology: Option<String>,
    /// A guard that returns early, e.g. `if !path.exists() { return; }`.
    skip_guard: Option<String>,
}

fn macro_name(mac: &syn::Macro) -> String {
    mac.path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

/// Normalise a token stream to a comparable string: no whitespace differences.
fn toks(mac: &syn::Macro) -> String {
    mac.tokens
        .to_string()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Is this assertion true for every input?
///
/// Only syntactic tautologies are recognised. Proving an arbitrary assertion
/// vacuous is undecidable; these three forms cover what the audit actually
/// found, and anything less certain is left alone rather than guessed at.
fn tautology_of(name: &str, args: &str) -> Option<String> {
    let a = args.trim();
    match name {
        // `assert!(true)`
        "assert" if a == "true" => Some(a.to_string()),
        // `assert!(x.is_ok() || x.is_err())` — the wos `poppian_*` form. Any
        // `Result` satisfies exactly one, so the disjunction is always true.
        "assert" if is_ok_or_is_err(a) => Some(a.to_string()),
        // `assert_eq!(x, x)` / `assert_ne!` of a value with itself.
        "assert_eq" | "assert_ne" => {
            let (l, r) = split_top_comma(a)?;
            (l == r && !l.is_empty()).then(|| format!("{l}, {r}"))
        }
        _ => None,
    }
}

/// `<e>.is_ok() || <e>.is_err()` in either order, for the same receiver.
/// Compared after removing ALL whitespace, because the input is a `syn` token
/// stream rendered back to text: `assert!(r.is_ok() || r.is_err())` arrives as
/// `r . is_ok () || r . is_err ()`. Matching the source spelling instead silently
/// matched nothing.
fn is_ok_or_is_err(a: &str) -> bool {
    let dense: String = a.chars().filter(|c| !c.is_whitespace()).collect();
    let Some((l, r)) = dense.split_once("||") else {
        return false;
    };
    let strip = |s: &str| -> Option<(String, bool)> {
        s.strip_suffix(".is_ok()")
            .map(|b| (b.to_string(), true))
            .or_else(|| s.strip_suffix(".is_err()").map(|b| (b.to_string(), false)))
    };
    match (strip(l), strip(r)) {
        (Some((lb, l_ok)), Some((rb, r_ok))) => lb == rb && !lb.is_empty() && l_ok != r_ok,
        _ => false,
    }
}

/// Split `a, b` at the top-level comma, respecting nesting and strings.
fn split_top_comma(s: &str) -> Option<(String, String)> {
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, c) in s.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        match c {
            '\\' if in_str => esc = true,
            '"' => in_str = !in_str,
            _ if in_str => {}
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                return Some((s[..i].trim().to_string(), s[i + 1..].trim().to_string()))
            }
            _ => {}
        }
    }
    None
}

impl BodyFacts {
    /// `for_each(check)` calls `check`.
    fn pass_on(&mut self, arguments: &syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>) {
        for argument in arguments {
            if let syn::Expr::Path(p) = argument {
                self.passed.extend(Call::path(&p.path));
            }
        }
    }
}

impl<'ast> Visit<'ast> for BodyFacts {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let name = macro_name(mac);
        let args = toks(mac);
        match name.as_str() {
            n if n.starts_with("assert") || n == "debug_assert" => {
                self.modes.asserts += 1;
                // `assert_eq!(a, b, "msg")` — only the compared operands matter.
                let cmp = args.rsplit_once(" , \"").map_or(args.as_str(), |(l, _)| l);
                if let Some(t) = tautology_of(&name, cmp) {
                    self.modes.tautologies += 1;
                    self.first_tautology.get_or_insert(format!("{name}!({t})"));
                }
            }
            "panic" | "unreachable" | "todo" | "unimplemented" => self.modes.panics += 1,
            // A macro we do not understand may contain assertions — most
            // commonly a project's own `assert_matches!`-style helper. Count it
            // as a failure mode rather than call the test vacuous on a guess.
            n if n.contains("assert") || n.contains("expect") || n.contains("verify") => {
                self.modes.asserts += 1;
            }
            _ => {}
        }
        // `println!("{}", check(x))` calls `check`, too.
        type Arguments = syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>;
        for argument in mac
            .parse_body_with(Arguments::parse_terminated)
            .iter()
            .flatten()
        {
            BodyFacts::visit_expr(self, &argument.clone());
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        let value = node.init.as_ref().map(|init| &*init.expr);
        if let (syn::Pat::Ident(name), Some(syn::Expr::Closure(_))) = (&node.pat, value) {
            self.closures.insert(name.ident.to_string());
        }
        syn::visit::visit_local(self, node);
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        self.variables.insert(node.ident.to_string());
        syn::visit::visit_pat_ident(self, node);
    }

    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        self.modes.propagates += 1;
        syn::visit::visit_expr_try(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let m = node.method.to_string();
        if m == "unwrap" || m == "expect" || m == "unwrap_err" || m == "expect_err" {
            self.modes.propagates += 1;
        }
        self.calls.insert(Call::method(m));
        self.pass_on(&node.args);
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = &*node.func {
            self.calls.extend(Call::path(&p.path));
        }
        self.pass_on(&node.args);
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        // `if <guard> { return; }` — a silent skip. Only a bare `return` with no
        // value counts; `return Ok(())` in a Result test is ordinary control
        // flow, and an early return that yields a value is not a skip.
        let bare_return = node.then_branch.stmts.len() == 1
            && matches!(
                node.then_branch.stmts.first(),
                Some(syn::Stmt::Expr(
                    syn::Expr::Return(syn::ExprReturn { expr: None, .. }),
                    _
                ))
            );
        if bare_return {
            use quote::ToTokens;
            let cond = node.cond.to_token_stream().to_string();
            if looks_environmental(&cond) {
                self.skip_guard.get_or_insert(cond);
            }
        }
        syn::visit::visit_expr_if(self, node);
    }
}

/// Does this guard depend on the machine rather than on the code under test?
///
/// The distinction matters: `if v.is_empty() { return; }` is a legitimate early
/// exit from a loop body, while `if !Path::new(p).exists() { return; }` means
/// the test silently did nothing on this host. Only the latter is reported.
fn looks_environmental(cond: &str) -> bool {
    const MARKERS: &[&str] = &[
        "exists",
        "env :: var",
        "env::var",
        "var_os",
        "which",
        "is_err",
        "is_none",
        "metadata",
        "Command :: new",
        "Command::new",
    ];
    MARKERS.iter().any(|m| cond.contains(m))
}

/// `#[test]`, `#[tokio::test]`, `#[test_case(..)]`, `#[rstest]` — anything whose
/// attribute path ends in a test marker. Matching on the last segment rather
/// than a per-framework list means a new harness is picked up without an edit
/// here; the cost is that an unrelated attribute named `test` would match, which
/// has no realistic instance.
fn is_test_fn(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "test" || s.ident == "test_case" || s.ident == "rstest")
    })
}

/// `#[should_panic]` is itself the assertion.
fn has_should_panic(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("should_panic"))
}

fn is_ignored(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("ignore"))
}

/// Whether the attributes have a `#[cfg(test)]`.
fn is_cfg_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Path>()
                .is_ok_and(|condition| condition.is_ident("test"))
    })
}

/// A `#[test]` as it was found, not judged yet.
struct Test {
    function: usize,
    line: usize,
    /// `#[should_panic]` and `#[ignore]` are both explicit: the first IS an assertion, the second
    /// is an honestly declared non-run. Neither is the silent pass that this command hunts.
    is_explicit: bool,
}

/// All functions of a project, and what is needed to tell where a call goes.
#[derive(Default)]
struct Project {
    files: Vec<String>,
    functions: Vec<Function>,
    tests: Vec<Test>,
    /// Names from `std` that some file has in a `use`.
    names_of_std: HashSet<String>,
}

impl Project {
    /// Add a file; `false` if it can't be parsed.
    fn add(&mut self, rel: &str, src: &str) -> bool {
        let Ok(file) = syn::parse_file(src) else {
            return false;
        };
        self.files.push(rel.to_string());
        let is_test_code =
            super::showcase_graph_metrics::is_test_path(rel) || is_cfg_test(&file.attrs);
        let mut visitor = FileVisitor {
            project: self,
            spans: FunctionSpans::from_source(src),
            owner: None,
            in_trait: false,
            is_test_code,
        };
        visitor.visit_file(&file);
        true
    }

    /// What is passed on is a call if a function has the name; a closure is none.
    fn settle_calls(&mut self) {
        let of_project: HashSet<String> = self.functions.iter().map(|f| f.name.clone()).collect();
        for BodyFacts {
            calls,
            passed,
            closures,
            variables,
            ..
        } in self.functions.iter_mut().map(|f| &mut f.facts)
        {
            passed
                .retain(|call| of_project.contains(&call.name) && !variables.contains(&call.name));
            calls.append(passed);
            calls.retain(|call| {
                call.is_method || call.owner.is_some() || !closures.contains(&call.name)
            });
        }
    }

    fn judge(mut self, report: &mut Report) {
        self.settle_calls();
        let graph = CallGraph::new(&self.functions, &self.names_of_std);
        for test in &self.tests {
            let function = &self.functions[test.function];
            let (file, name) = (self.files[function.file].clone(), function.name.clone());
            let line = test.line;
            report.tests_examined += 1;
            if let Some(guard) = function.facts.skip_guard.clone() {
                let (file, name) = (file.clone(), name.clone());
                report.conditional_skips.push(ConditionalSkip {
                    file,
                    line,
                    name,
                    guard,
                });
            }
            if test.is_explicit {
                continue;
            }
            match graph.answer(test.function) {
                Answer::CanFail => {}
                Answer::NotKnown => {
                    let calls = graph.unknown_calls(test.function);
                    report.not_known.push(UnknownTest {
                        file,
                        line,
                        name,
                        calls,
                    });
                }
                Answer::CannotFail => {
                    let detail = function.facts.first_tautology.clone();
                    let kind = match detail {
                        Some(_) => Vacuity::Tautology,
                        None => Vacuity::NoFailureMode,
                    };
                    report.vacuous.push(VacuousTest {
                        file,
                        line,
                        name,
                        kind,
                        detail,
                    });
                }
            }
        }
        report
            .vacuous
            .sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        report
            .not_known
            .sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        report
            .conditional_skips
            .sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    }
}

/// Walks a parsed file and collects its functions.
struct FileVisitor<'a> {
    project: &'a mut Project,
    spans: FunctionSpans,
    owner: Option<String>,
    in_trait: bool,
    is_test_code: bool,
}

impl FileVisitor<'_> {
    /// `syn` visits functions in the order of the text, which is what [`FunctionSpans`] needs.
    fn add(&mut self, sig: &syn::Signature, attrs: &[syn::Attribute], block: &syn::Block) {
        let name = sig.ident.to_string();
        let line = self.spans.take(&name).unwrap_or_default().start as usize;
        let mut facts = BodyFacts::default();
        facts.visit_signature(sig);
        facts.visit_block(block);
        let is_test = is_test_fn(attrs);
        if is_test {
            self.project.tests.push(Test {
                function: self.project.functions.len(),
                line,
                is_explicit: has_should_panic(attrs) || is_ignored(attrs),
            });
        }
        self.project.functions.push(Function {
            file: self.project.files.len() - 1,
            name,
            owner: self.owner.clone(),
            in_trait: self.in_trait,
            is_test_code: self.is_test_code || is_test || is_cfg_test(attrs),
            facts,
        });
    }

    /// Run `visit` for what belongs to `owner`: a type, a trait, or none.
    fn inside(&mut self, owner: Option<String>, in_trait: bool, visit: impl FnOnce(&mut Self)) {
        let outer = (std::mem::replace(&mut self.owner, owner), self.in_trait);
        self.in_trait = in_trait;
        visit(self);
        (self.owner, self.in_trait) = outer;
    }
}

impl<'ast> Visit<'ast> for FileVisitor<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let outer = self.is_test_code;
        self.is_test_code |= is_cfg_test(&node.attrs);
        syn::visit::visit_item_mod(self, node);
        self.is_test_code = outer;
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let owner = match &*node.self_ty {
            syn::Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        };
        let owner = Some(owner.unwrap_or_default());
        self.inside(owner, false, |v| syn::visit::visit_item_impl(v, node));
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        let owner = Some(node.ident.to_string());
        self.inside(owner, true, |v| syn::visit::visit_item_trait(v, node));
    }

    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.inside(None, false, |v| {
            v.add(&f.sig, &f.attrs, &f.block);
            syn::visit::visit_item_fn(v, f);
        });
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.add(&f.sig, &f.attrs, &f.block);
        syn::visit::visit_impl_item_fn(self, f);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if let Some(block) = &f.default {
            self.add(&f.sig, &f.attrs, block);
        }
        syn::visit::visit_trait_item_fn(self, f);
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        if let syn::UseTree::Path(path) = &node.tree {
            if path.ident == "std" || path.ident == "core" {
                names_of_use(&path.tree, &mut self.project.names_of_std);
            }
        }
    }
}

fn names_of_use(tree: &syn::UseTree, names: &mut HashSet<String>) {
    match tree {
        syn::UseTree::Path(path) => names_of_use(&path.tree, names),
        syn::UseTree::Name(name) => drop(names.insert(name.ident.to_string())),
        syn::UseTree::Rename(name) => drop(names.insert(name.rename.to_string())),
        syn::UseTree::Group(group) => group.items.iter().for_each(|t| names_of_use(t, names)),
        syn::UseTree::Glob(_) => {}
    }
}

/// Tracked `.rs` files, so the scan matches what is actually in the repo.
pub fn tracked_rust_files(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "*.rs"])
        .output()?;
    if !out.status.success() {
        anyhow::bail!(
            "git ls-files failed in {} — cannot enumerate tracked files, so the scan would \
             have no denominator",
            root.display()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect())
}

pub fn analyze(root: &Path, files: &[PathBuf]) -> Report {
    let mut report = Report::default();
    let mut project = Project::default();
    for rel in files {
        let rel_s = rel.to_string_lossy().to_string();
        match std::fs::read_to_string(root.join(rel)) {
            Ok(src) => read_file(&mut project, &mut report, &rel_s, &src),
            Err(_) => report.skipped.unreadable.push(rel_s),
        }
    }
    project.judge(&mut report);
    report
}

fn read_file(project: &mut Project, report: &mut Report, rel: &str, src: &str) {
    if project.add(rel, src) {
        report.files_parsed += 1;
    } else {
        // A file syn cannot parse is reported, never silently treated as
        // containing no tests — that would be the exact "absence rendered
        // as success" this analyzer exists to expose.
        report.skipped.unmeasured_tests += count_test_markers(src);
        report.skipped.unparseable.push(rel.to_string());
    }
}

fn has_contract_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path()
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "contract")
    })
}

fn non_public_visibility_label(vis: &syn::Visibility) -> Option<&'static str> {
    match vis {
        syn::Visibility::Public(_) => None,
        syn::Visibility::Inherited => Some("private"),
        syn::Visibility::Restricted(_) => Some("pub(restricted)"),
    }
}

#[derive(Default)]
struct DeadAssertionCollector<'a> {
    rel: &'a str,
    spans: FunctionSpans,
    candidates: Vec<DeadAssertion>,
    referenced: HashSet<String>,
}

impl<'ast> Visit<'ast> for DeadAssertionCollector<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        let name = f.sig.ident.to_string();
        let line = self.spans.take(&name).unwrap_or_default().start as usize;

        if let Some(vis_label) = non_public_visibility_label(&f.vis) {
            let is_entry = name == "main" || is_test_fn(&f.attrs);
            if !is_entry {
                let mut bv = BodyFacts::default();
                bv.visit_block(&f.block);
                let has_contract = has_contract_attr(&f.attrs);
                let count = bv.modes.asserts + usize::from(has_contract);
                if count > 0 {
                    self.candidates.push(DeadAssertion {
                        file: self.rel.to_string(),
                        line,
                        name,
                        visibility: vis_label.to_string(),
                        assertion_count: count,
                    });
                }
            }
        }
        syn::visit::visit_item_fn(self, f);
    }

    // No candidates, but they take their place in the order of the text.
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.spans.take(&f.sig.ident.to_string());
        syn::visit::visit_impl_item_fn(self, f);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if f.default.is_some() {
            self.spans.take(&f.sig.ident.to_string());
        }
        syn::visit::visit_trait_item_fn(self, f);
    }

    fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
        if let Some(seg) = p.path.segments.last() {
            self.referenced.insert(seg.ident.to_string());
        }
        syn::visit::visit_expr_path(self, p);
    }

    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        self.referenced.insert(m.method.to_string());
        syn::visit::visit_expr_method_call(self, m);
    }
}

/// Find private or `pub(crate)` non-test functions containing assertions or
/// `#[contract]` attributes that have zero references across `sources`.
#[must_use]
pub fn find_dead_assertions_in_sources(sources: &[(&str, &str)]) -> Vec<DeadAssertion> {
    let mut all_candidates = Vec::new();
    let mut all_referenced: HashSet<String> = HashSet::new();

    for &(rel, src) in sources {
        let Ok(file) = syn::parse_file(src) else {
            continue;
        };
        let mut collector = DeadAssertionCollector {
            rel,
            spans: FunctionSpans::from_source(src),
            candidates: Vec::new(),
            referenced: HashSet::new(),
        };
        collector.visit_file(&file);
        all_candidates.extend(collector.candidates);
        all_referenced.extend(collector.referenced);
    }

    let mut dead: Vec<DeadAssertion> = all_candidates
        .into_iter()
        .filter(|c| !all_referenced.contains(&c.name))
        .collect();
    dead.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.name.cmp(&b.name))
    });
    dead
}

/// Scan `files` under `root` for uncalled private/`pub(crate)` assertion-bearing
/// functions (proof theater).
#[must_use]
pub fn find_dead_assertions(root: &Path, files: &[PathBuf]) -> Vec<DeadAssertion> {
    let loaded: Vec<(String, String)> = files
        .iter()
        .filter_map(|rel| {
            let src = std::fs::read_to_string(root.join(rel)).ok()?;
            Some((rel.to_string_lossy().to_string(), src))
        })
        .collect();
    let refs: Vec<(&str, &str)> = loaded
        .iter()
        .map(|(rel, src)| (rel.as_str(), src.as_str()))
        .collect();
    find_dead_assertions_in_sources(&refs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report_of(files: &[(&str, &str)]) -> Report {
        let (mut project, mut report) = (Project::default(), Report::default());
        for (rel, src) in files {
            read_file(&mut project, &mut report, rel, src);
        }
        project.judge(&mut report);
        report
    }

    fn scan(src: &str) -> (Vec<VacuousTest>, Vec<ConditionalSkip>, usize) {
        let report = report_of(&[("src/lib.rs", &format!("{src}\n{UNDER_TEST}"))]);
        assert_eq!(
            (report.files_parsed, report.not_known.len()),
            (1, 0),
            "{report:?}"
        );
        (
            report.vacuous,
            report.conditional_skips,
            report.tests_examined,
        )
    }

    /// What the tests call; without it the answer is "not known".
    const UNDER_TEST: &str =
        "fn compute(a: u8, b: u8) {} fn dispatch_syscall(p: &str) {} fn boom() {} fn f() {}";

    /// The `let _ = call();` form — 584 of forjar's 802.
    #[test]
    fn a_test_that_discards_its_result_cannot_fail() {
        let (v, _, n) = scan(
            r#"
#[test]
fn t() {
    let _ = compute(1, 2);
}
"#,
        );
        assert_eq!(n, 1);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(v[0].kind, Vacuity::NoFailureMode);
        assert_eq!(v[0].name, "t");
    }

    /// wos's `poppian_41_path_traversal`, verbatim in shape. Every `Result`
    /// satisfies exactly one arm, so the disjunction holds for all inputs.
    #[test]
    fn is_ok_or_is_err_is_a_tautology() {
        let (v, _, _) = scan(
            r#"
#[test]
fn poppian_41() {
    let result = dispatch_syscall("/home/../../../etc/shadow");
    assert!(result.is_ok() || result.is_err());
}
"#,
        );
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(v[0].kind, Vacuity::Tautology);
        assert!(v[0].detail.as_deref().unwrap_or("").contains("is_ok"));
    }

    #[test]
    fn assert_true_and_self_comparison_are_tautologies() {
        for body in ["assert!(true);", "assert_eq!(x, x);", "assert_ne!(y, y);"] {
            let (v, _, _) = scan(&format!(
                "#[test]\nfn t() {{ let x = 1; let y = 2; {body} }}"
            ));
            assert_eq!(v.len(), 1, "{body} was not caught: {v:?}");
            assert_eq!(v[0].kind, Vacuity::Tautology, "{body}");
        }
    }

    /// The false-negative floor: a real assertion must never be called vacuous.
    #[test]
    fn a_real_assertion_is_not_vacuous() {
        for body in [
            "assert_eq!(add(2, 2), 4);",
            "assert!(v.len() > 3);",
            "assert!(r.is_ok());",
            "assert_ne!(a, b);",
        ] {
            let (v, _, _) = scan(&format!("#[test]\nfn t() {{ {body} }}"));
            assert!(v.is_empty(), "{body} was wrongly called vacuous: {v:?}");
        }
    }

    /// Panicking IS failing. These tests can fail, so they are not vacuous.
    #[test]
    fn unwrap_expect_try_and_panic_are_failure_modes() {
        for body in [
            "let _ = f().unwrap();",
            "let _ = f().expect(\"boom\");",
            "if !ok() { panic!(\"no\"); }",
            "unreachable!();",
        ] {
            let (v, _, _) = scan(&format!("#[test]\nfn t() {{ {body} }}"));
            assert!(v.is_empty(), "{body} was wrongly called vacuous: {v:?}");
        }
        let (v, _, _) = scan("#[test]\nfn t() -> Result<(), E> { f()?; Ok(()) }");
        assert!(v.is_empty(), "`?` is a failure mode: {v:?}");
    }

    /// `#[should_panic]` is the assertion. An empty-looking body under it is
    /// checking something real.
    #[test]
    fn should_panic_is_an_assertion() {
        let (v, _, _) = scan("#[test]\n#[should_panic]\nfn t() { let _ = boom(); }");
        assert!(v.is_empty(), "{v:?}");
    }

    /// `#[ignore]` is an honest declaration that the test does not run. It is a
    /// different problem (an unmeasured test) and is not silently green, so it
    /// is not reported here.
    #[test]
    fn an_ignored_test_is_not_reported_as_vacuous() {
        let (v, _, _) = scan("#[test]\n#[ignore]\nfn t() { let _ = f(); }");
        assert!(v.is_empty(), "{v:?}");
    }

    /// The single most likely false positive: a test whose whole body is a call
    /// to a helper that does the asserting.
    #[test]
    fn a_helper_that_asserts_is_credited_to_its_caller() {
        let (v, _, _) = scan(
            r#"
fn check_roundtrip(x: u32) {
    assert_eq!(decode(encode(x)), x);
}

#[test]
fn t() {
    check_roundtrip(7);
}
"#,
        );
        assert!(
            v.is_empty(),
            "a test delegating to an asserting helper was called vacuous: {v:?}"
        );
    }

    /// …but a helper that itself checks nothing must not launder the test.
    #[test]
    fn a_helper_that_asserts_nothing_does_not_launder_the_test() {
        let (v, _, _) = scan(
            r#"
fn just_runs(x: u32) -> u32 { x + 1 }

#[test]
fn t() {
    just_runs(7);
}
"#,
        );
        assert_eq!(v.len(), 1, "{v:?}");
    }

    /// GH-2784: the assertion can be any number of calls away, in a circle as well.
    #[test]
    fn helpers_are_followed_through_all_calls() {
        let src = "
            fn one() { assert!(compute(1, 2)); }
            fn two() { one() }
            fn three() { println!(\"{:?}\", two()) }
            fn ping(n: u8) { if n > 0 { pong(n - 1) } }
            fn pong(n: u8) { ping(n); one() }
            fn round(n: u8) { if n > 0 { about(n - 1) } }
            fn about(n: u8) { round(n) }
            struct Case; impl Case { fn new() -> Self { Case } fn check(&self) { Self::all() } fn all() { two() } }
            #[test] fn level_1() { one() }
            #[test] fn level_2() { two() }
            #[test] fn level_3() { three() }
            #[test] fn circle() { ping(3) }
            #[test] fn method() { Case::new().check() }
            #[test] fn argument() { [1].iter().for_each(ping) }
            #[test] fn closure() { let one = |x: u8| x; one(1); }
            #[test] fn empty_circle() { round(3) }
        ";
        let (vacuous, _, examined) = scan(src);
        let names: Vec<&str> = vacuous.iter().map(|v| v.name.as_str()).collect();
        assert_eq!((names, examined), (vec!["closure", "empty_circle"], 8));
    }

    /// Helpers in other files count, the code under test does not: a call of it is a smoke test.
    #[test]
    fn only_helpers_count_from_other_files() {
        let report = report_of(&[
            ("src/a.rs", "pub fn load() { read().expect(X); } pub fn assert_loaded() { panic!() }"),
            ("tests/common/mod.rs", "pub fn check() { deeper() } fn deeper() { assert!(ok()) } fn ok() {}"),
            ("tests/b.rs", "#[test] fn a() { load() } #[test] fn b() { check() } #[test] fn c() { assert_loaded() }"),
        ]);
        let names: Vec<&str> = report.vacuous.iter().map(|v| v.name.as_str()).collect();
        assert_eq!((names, report.not_known.len()), (vec!["a"], 0));
    }

    /// GH-2784: "cannot fail" was a guess about calls that nobody could follow.
    #[test]
    fn a_call_that_can_not_be_resolved_is_not_known() {
        let report = report_of(&[
            ("tests/a.rs", "pub fn check() { assert!(false) }"),
            ("tests/b.rs", "pub fn check() {}"),
            (
                "tests/c.rs",
                "
                use std::{fs, thread::sleep};
                fn wrapped() { insta::snapshot(1) }
                #[test] fn other_crate() { insta::snapshot(1) }
                #[test] fn below_a_helper() { wrapped() }
                #[test] fn one_of_two() { check() }
                #[test] fn method() { cmd().assert(); }
                #[test] fn std_only() { sleep(D); fs::write(P, P); std::mem::size_of_val(&P); drop(String::new().len()); }
                fn cmd() {}
            ",
            ),
        ]);
        let unknown = report
            .not_known
            .iter()
            .map(|t| (t.name.as_str(), t.line, t.calls.join(",")));
        let expected = [
            ("other_crate", 4, "snapshot"),
            ("below_a_helper", 5, "wrapped"),
            ("one_of_two", 6, "check"),
            ("method", 7, "assert"),
        ];
        assert_eq!(
            unknown.collect::<Vec<_>>(),
            expected.map(|(n, l, c)| (n, l, c.to_string()))
        );
        assert_eq!(report.vacuous.len(), 1, "{:?}", report.vacuous);
        assert!(
            report.summary().contains("4 not known"),
            "{}",
            report.summary()
        );
    }

    /// The environment-dependent variant: ~97 in aprender, 95 in whisper.apr,
    /// none of them `#[ignore]`d. It reports PASS having checked nothing, and
    /// unlike `#[ignore]` that is invisible in the output.
    #[test]
    fn a_fixture_guard_that_returns_early_is_reported_as_a_silent_skip() {
        let (_, s, _) = scan(
            r#"
#[test]
fn t() {
    if !std::path::Path::new("/opt/model.gguf").exists() { return; }
    assert_eq!(load("/opt/model.gguf").len(), 42);
}
"#,
        );
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(s[0].guard.contains("exists"), "{:?}", s[0].guard);
    }

    /// An ordinary early return on the data under test is control flow, not a
    /// silent skip. Without this distinction every `if x.is_empty() { return; }`
    /// would be reported.
    #[test]
    fn an_ordinary_early_return_is_not_a_silent_skip() {
        let (_, s, _) = scan(
            r#"
#[test]
fn t() {
    let v = build();
    if v.len() == 0 { return; }
    assert!(v[0] > 0);
}
"#,
        );
        assert!(
            s.is_empty(),
            "ordinary control flow reported as skip: {s:?}"
        );
    }

    /// The report must never let an unparsed file look like a file with no
    /// vacuous tests (#1015).
    #[test]
    fn an_unparseable_file_downgrades_the_claim_to_a_floor() {
        let broken = report_of(&[("x.rs", "fn broken( {")]);
        assert_eq!(broken.skipped.unparseable, ["x.rs"]);

        let mut r = Report {
            tests_examined: 10,
            files_parsed: 3,
            ..Default::default()
        };
        assert!(!r.summary().contains("FLOOR"));
        r.skipped.unparseable.push("x.rs".into());
        r.skipped.unmeasured_tests = 7;
        let s = r.summary();
        assert!(
            s.contains("FLOOR ONLY"),
            "partial scan reported as complete: {s}"
        );
        // The magnitude, not just the fact: "some files were skipped" is the
        // kind of caveat a reader walks past.
        assert!(s.contains("7 unjudged"), "{s}");
    }

    /// A rate needs a denominator: 800 of 17,000 is a different problem from
    /// 800 of 900, and the bare count cannot tell them apart.
    #[test]
    fn the_summary_carries_the_rate_and_its_denominator() {
        let r = Report {
            vacuous: vec![VacuousTest {
                file: "a.rs".into(),
                line: 1,
                name: "t".into(),
                kind: Vacuity::NoFailureMode,
                detail: None,
            }],
            tests_examined: 4,
            files_parsed: 1,
            ..Default::default()
        };
        let s = r.summary();
        assert!(s.contains("1 of 4"), "{s}");
        assert!(s.contains("25.0%"), "{s}");
    }

    /// Line numbers come from `syn` spans, which silently degrade to 0 when
    /// proc-macro2's span-locations are unavailable. A report that points every
    /// finding at line 1 is worse than useless, so the behaviour is asserted
    /// rather than assumed.
    #[test]
    fn test_markers_are_counted_in_files_that_will_not_parse() {
        // An `include!` fragment: unbalanced on purpose, so it cannot parse.
        let frag = "use super::*;\nmod t {\n#[test]\nfn a() { assert!(x); }\n#[test]\nfn b() {}\n";
        let report = report_of(&[("frag.rs", frag)]);
        assert_eq!(
            (report.files_parsed, report.skipped.unmeasured_tests),
            (0, 2)
        );
        assert_eq!(count_test_markers(frag), 2);
        // Commented-out attributes are not tests.
        assert_eq!(count_test_markers("// #[test]\n#[test]\n"), 1);
    }

    #[test]
    fn reported_line_numbers_are_real() {
        let src = "\n\n\n\n#[test]\nfn t() { let _ = f(); }\n";
        let (v, _, _) = scan(src);
        assert_eq!(v.len(), 1);
        assert_eq!(
            v[0].line, 6,
            "span-derived line numbers are not resolving (got {})",
            v[0].line
        );
    }

    /// A helper with the name of a test took its line, and so did a text in a string.
    #[test]
    fn functions_of_the_same_name_have_their_own_lines() {
        let src = "mod a { fn t() {} }\nconst C: &str = \"\nfn t() {}\n\";\ntrait T {\n fn t();\n}\n#[test]\nfn t() {}\n";
        let (vacuous, _, _) = scan(src);
        assert_eq!(vacuous[0].line, 9);
        let src = "impl A {\n fn t() {}\n}\nfn t() { assert!(x) }\n";
        assert_eq!(find_dead_assertions_in_sources(&[("a.rs", src)])[0].line, 4);
    }

    #[test]
    fn tokio_tests_are_examined_too() {
        let (v, _, n) = scan("#[tokio::test]\nasync fn t() { let _ = f().await; }");
        assert_eq!(n, 1, "a #[tokio::test] was not examined");
        assert_eq!(v.len(), 1, "{v:?}");
    }

    #[test]
    fn dead_assertions_flags_uncalled_private_and_pub_crate_but_excludes_pub_api() {
        let src = r#"
            fn dead_proof_theater(x: i32) {
                assert!(x > 0);
            }
            pub(crate) fn dead_crate_contract(x: i32) {
                debug_assert_eq!(x, x);
            }
            pub fn public_api_with_assert(x: i32) {
                assert!(x > 0);
            }
            fn called_helper(x: i32) {
                assert!(x > 0);
            }
            fn dead_without_asserts(x: i32) -> i32 {
                x + 1
            }
            #[test]
            fn real_test() {
                called_helper(1);
            }
        "#;
        let dead = find_dead_assertions_in_sources(&[("src/lib.rs", src)]);
        let names: Vec<&str> = dead.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["dead_proof_theater", "dead_crate_contract"]);
    }
}
