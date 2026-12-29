// CB-1637: every L2+ ticket's modified `pub fn`-bearing file carries a matching
// `#[pmat_work_contract(id = ...)]` attribute.
// Included from check_codegen.rs — do NOT add `use` imports or `#!` attributes here.

/// CB-1637 (L2+): every modified `.rs` file under `src/` that declares a
/// `pub fn` must carry at least one `#[pmat_work_contract(id = "<ticket-id>")]`
/// attribute in that same file. This is the coverage gate for Component 30's
/// planned `work codegen` output: once codegen wraps target functions, every
/// public surface touched by an L2+ ticket should be contracted.
///
/// The check is file-level rather than function-level: as long as the file
/// contains *one* matching attribute, every `pub fn` in it is presumed
/// covered. A later check (when codegen lands proper AST awareness) can
/// tighten this to per-function matching.
///
/// # Skip semantics (tiered)
///
/// * `.pmat-work/` absent                                   → Skip
/// * no `.pmat-work/<ID>/contract.json` tickets present     → Skip
/// * no ticket targets L2 or higher                         → Skip
/// * no L2+ ticket has `modified-files.json`                → Skip
/// * no modified file under `src/**/*.rs` declares `pub fn` → Skip
///
/// # Pass
///
/// Every in-scope `pub fn`-bearing modified file has a matching attribute.
///
/// # Fail
///
/// Any in-scope file declares `pub fn` but lacks a matching
/// `#[pmat_work_contract(id = "<ticket-id>")]` attribute.
pub(crate) fn check_l2_public_fn_coverage(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1637: L2+ Public Function Coverage";
    let contracts = match ticket_contracts(project_path) {
        Ok(contracts) => contracts,
        Err(reason) => return ComplianceCheck::skip(name, reason),
    };
    let l2: Vec<&String> = contracts
        .iter()
        .filter(|(_, contract)| contract_level_at_least(contract, 2))
        .map(|(ticket, _)| ticket)
        .collect();
    if l2.is_empty() {
        return ComplianceCheck::skip(name, "No ticket targets L2 or higher");
    }
    let modified: Vec<(&String, Vec<String>)> = l2
        .into_iter()
        .filter_map(|ticket| Some((ticket, load_modified_files(project_path, ticket)?)))
        .collect();
    if modified.is_empty() {
        return ComplianceCheck::skip(
            name,
            "No L2+ ticket has `modified-files.json` — work CLI has not emitted diff receipts yet",
        );
    }

    let mut evaluated_files = 0usize;
    let mut violations: Vec<String> = Vec::new();
    for (ticket, files) in &modified {
        for file in files {
            let Some(text) = source_with_pub_fn(project_path, file) else {
                continue;
            };
            evaluated_files += 1;
            if !file_has_attribute_for_ticket(&text, ticket) {
                violations.push(format!("  {ticket} → {file}"));
            }
        }
    }
    if evaluated_files == 0 {
        return ComplianceCheck::skip(
            name,
            "No L2+ ticket modified a `src/**/*.rs` file declaring `pub fn`",
        );
    }
    if !violations.is_empty() {
        return ComplianceCheck::fail(
            name,
            listed_first_five(
                &violations,
                "file(s) declare `pub fn` without matching `#[pmat_work_contract(id = ...)]`",
            ),
        );
    }
    ComplianceCheck::pass(
        name,
        format!(
            "{evaluated_files} file(s): every `pub fn`-bearing modified file has a matching contract attribute"
        ),
    )
}

/// The text of a Rust file in `src/` that declares a `pub fn`.
fn source_with_pub_fn(project_path: &Path, file: &str) -> Option<String> {
    if !file.starts_with("src/") || !file.ends_with(".rs") {
        return None;
    }
    let text = std::fs::read_to_string(project_path.join(file)).ok()?;
    file_has_pub_fn(&text).then_some(text)
}

/// Line-anchored scan for a public function signature. Matches `pub fn`,
/// `pub(crate) fn`, `pub(super) fn`, and modifier combinations such as
/// `pub async fn`, `pub unsafe fn`, `pub const fn`, `pub extern "C" fn`.
/// The character class `[ \t]` (not `\s`) keeps the match on a single line
/// so signatures split across lines do not false-positive off of arbitrary
/// tokens on adjacent lines.
///
/// The pattern is a compile-time literal, so its compilation cannot depend on
/// runtime input. `LazyLock` compiles it once for the process (the previous
/// form rebuilt it on every call) and `pub_fn_regex_compiles` forces the cell
/// so a malformed edit to the literal fails the test suite rather than the
/// production run. Returning `false` on a compile error was not an option: it
/// would report "this file declares no public function", turning a broken
/// checker into a gate that passes everything.
fn file_has_pub_fn(text: &str) -> bool {
    static PUB_FN_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r#"(?m)^[ \t]*pub(\([^)]*\))?(?:[ \t]+(?:async|unsafe|const|safe|extern(?:[ \t]+"[^"]*")?))*[ \t]+fn[ \t]+\w+"#,
        )
        .expect("CB-1637 pub-fn regex is a literal; compilation is proven by pub_fn_regex_compiles")
    });
    PUB_FN_RE.is_match(text)
}

/// Return true iff `text` contains at least one
/// `#[pmat_work_contract(id = "<ticket_id>", …)]` attribute. Uses the same
/// line-anchored regex as `collect_attribute_usages` so raw-string fixtures
/// are ignored.
fn file_has_attribute_for_ticket(text: &str, ticket_id: &str) -> bool {
    let (attr_rx, id_rx, _, _) = attribute_parser();
    for cap in attr_rx.captures_iter(text) {
        let Some(body) = cap.get(1) else { continue };
        if let Some(idcap) = id_rx.captures(body.as_str()) {
            if idcap.get(1).map(|m| m.as_str()) == Some(ticket_id) {
                return true;
            }
        }
    }
    false
}
