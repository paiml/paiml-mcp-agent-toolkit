// Provable-contracts enforcement checks (CB-1201, CB-1203)
// Included from check.rs — do NOT add `use` imports or `#!` attributes here.

/// CB-1203: Contract-bound functions MUST have #[contract] or #[requires]/#[ensures] macros.
/// Cross-references contract YAML equation names against production source.
/// A production `pub fn <equation_name>` without a contract macro = FAIL.
/// Preferred: `#[contract("yaml-name", equation = "eq")]` — auto-injects from YAML.
/// Legacy: `#[requires(...)]` / `#[ensures(...)]` — hand-written assertions.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn check_annotation_coverage(project_path: &Path) -> ComplianceCheck {
    let contracts_dir = project_path.join("contracts");
    if !contracts_dir.exists() {
        return ComplianceCheck {
            name: "CB-1203: Contract Annotations".into(),
            status: CheckStatus::Skip,
            message: "No contracts/ directory".into(),
            severity: Severity::Info,
        };
    }
    // Support both flat (src/) and workspace (crates/*/src/) layouts
    let src_dir = project_path.join("src");
    let crates_dir = project_path.join("crates");
    if !src_dir.exists() && !crates_dir.exists() {
        return ComplianceCheck {
            name: "CB-1203: Contract Annotations".into(),
            status: CheckStatus::Skip,
            message: "No src/ or crates/ directory".into(),
            severity: Severity::Info,
        };
    }

    // Collect equation names with preconditions/postconditions (Refs #273)
    let eq_names = collect_contract_equation_names(&contracts_dir);

    if eq_names.is_empty() {
        return ComplianceCheck {
            name: "CB-1203: Contract Annotations".into(),
            status: CheckStatus::Pass,
            message: "No contract equations found".into(),
            severity: Severity::Info,
        };
    }

    // For each equation name, find production pub fn and check for macros
    // Function-level check: macro must be in the 10 lines before pub fn
    let mut bound_fns = 0usize;
    let mut with_macro = 0usize;
    let mut missing = Vec::new();

    // Collect all source files — support both src/ and crates/*/src/ layouts
    let mut src_files: Vec<_> = Vec::new();
    let search_dirs: Vec<std::path::PathBuf> = if src_dir.exists() {
        vec![src_dir.clone()]
    } else {
        // Workspace: search all crates/*/src/
        std::fs::read_dir(&crates_dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let s = e.path().join("src");
                s.exists().then_some(s)
            })
            .collect()
    };
    for sdir in &search_dirs {
        src_files.extend(
            walkdir::WalkDir::new(sdir)
                .into_iter()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|ext| ext == "rs"))
                .filter(|e| {
                    let fname = e.file_name().to_string_lossy();
                    !fname.contains("test") && !fname.contains("contract_test")
                }),
        );
    }
    // Sort: blis/ and lib-level files first (kernel implementations)
    src_files.sort_by(|a, b| {
        let a_blis = a.path().to_string_lossy().contains("/blis/");
        let b_blis = b.path().to_string_lossy().contains("/blis/");
        b_blis.cmp(&a_blis)
    });

    let contract_attr_lines = cb1203_collect_contract_attr_lines(&src_files);
    let checked = cb1203_checked_results(&contracts_dir, &src_files);

    for eq in &eq_names {
        match cb1203_classify_equation(eq, &contract_attr_lines, &src_files, project_path) {
            Cb1203EqOutcome::BoundWithMacro => {
                bound_fns += 1;
                with_macro += 1;
            }
            Cb1203EqOutcome::BoundMissing(msg) => {
                bound_fns += 1;
                missing.push(msg);
            }
            // No matching pub fn — not bound (might be test-only or delegated).
            Cb1203EqOutcome::NotFound => {}
        }
    }

    if bound_fns == 0 {
        return ComplianceCheck {
            name: "CB-1203: Contract Annotations".into(),
            status: CheckStatus::Pass,
            message: format!(
                "{} equations, 0 production pub fns found{checked}",
                eq_names.len()
            ),
            severity: Severity::Info,
        };
    }

    if !missing.is_empty() {
        ComplianceCheck {
            name: "CB-1203: Contract Annotations".into(),
            status: CheckStatus::Fail,
            message: format!(
                "{}/{} contract-bound fns missing #[contract(...)] annotation \
                 (add `#[provable_contracts_macros::contract(\"<yaml>\", equation = \"<name>\")]` \
                 within 25 lines above `pub fn`): {}{checked}",
                missing.len(),
                bound_fns,
                missing
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            severity: Severity::Error,
        }
    } else {
        ComplianceCheck {
            name: "CB-1203: Contract Annotations".into(),
            status: CheckStatus::Pass,
            message: format!("{with_macro}/{bound_fns} contract-bound fns have macros{checked}"),
            severity: Severity::Info,
        }
    }
}

/// "; 1 of 3 functions with a contract check their result", or nothing without a contract.
///
/// `#[contract]` checks a result when the equation has postconditions and the build script of
/// the crate passes them on. Without that, the attribute compiles and checks nothing.
fn cb1203_checked_results(contracts_dir: &Path, src_files: &[walkdir::DirEntry]) -> String {
    let promises = cb1203_equations_with_postconditions(contracts_dir);
    let (mut all, mut checked) = (0, 0);
    for entry in src_files {
        let content = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let attributes = cb1203_contract_attributes(&content);
        if attributes.is_empty() {
            continue;
        }
        let mut folders = entry.path().ancestors();
        let package = folders.find(|folder| folder.join("Cargo.toml").exists());
        let script = package.map(|folder| std::fs::read_to_string(folder.join("build.rs")));
        let passed_on = script.is_some_and(|s| s.is_ok_and(|s| s.contains("_POST_COUNT")));
        all += attributes.len();
        checked += attributes
            .iter()
            .filter(|key| {
                key.as_ref()
                    .is_none_or(|key| passed_on && promises.contains(key))
            })
            .count();
    }
    match all {
        0 => String::new(),
        _ => format!("; {checked} of {all} functions with a contract check their result"),
    }
}

/// The contract and the equation of each `#[contract]`, `None` for an `#[ensures]`.
fn cb1203_contract_attributes(content: &str) -> Vec<Option<(String, String)>> {
    let own_line = |at: usize| {
        content[..at]
            .rsplit('\n')
            .next()
            .is_some_and(|l| l.trim().is_empty())
    };
    let starts = content.match_indices("#[").filter(|(at, _)| own_line(*at));
    let attributes = starts.filter_map(|(at, _)| {
        let (path, arguments) = content[at + 2..].split_once('(')?;
        match path.rsplit("::").next()? {
            "ensures" => Some(None),
            "contract" => {
                let mut names = arguments.split('"').skip(1).step_by(2);
                let contract = names.next()?.trim_end_matches(".yaml").to_string();
                Some(Some((contract, names.next()?.to_string())))
            }
            _ => None,
        }
    });
    attributes.collect()
}

fn cb1203_equations_with_postconditions(
    contracts_dir: &Path,
) -> std::collections::HashSet<(String, String)> {
    let mut promises = std::collections::HashSet::new();
    for entry in walkdir::WalkDir::new(contracts_dir).into_iter().flatten() {
        let content = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let contract = crate::utils::yaml::from_str::<serde_json::Value>(&content);
        let contract = contract.unwrap_or_default();
        let name = entry
            .path()
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        for (equation, body) in contract["equations"].as_object().into_iter().flatten() {
            if body["postconditions"]
                .as_array()
                .is_some_and(|p| !p.is_empty())
            {
                promises.insert((name.to_string(), equation.clone()));
            }
        }
    }
    promises
}

/// Collect every source line that is a `#[contract(...)]` attribute (matches both
/// `#[contract(` and `#[provable_contracts_macros::contract(`). Extracted from
/// `check_annotation_coverage` to keep it under the complexity gate.
fn cb1203_collect_contract_attr_lines(src_files: &[walkdir::DirEntry]) -> Vec<String> {
    let mut lines = Vec::new();
    for entry in src_files {
        let Ok(content) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        for line in content.lines() {
            let t = line.trim();
            if t.starts_with("#[contract(") || t.contains("::contract(") {
                lines.push(t.to_string());
            }
        }
    }
    lines
}

/// Outcome of classifying one contract equation against the source tree.
enum Cb1203EqOutcome {
    /// Covered by a `#[contract(... equation = "eq")]` attribute, or a `pub fn`
    /// was found that carries a contract macro / body contract.
    BoundWithMacro,
    /// A `pub fn eq(` was found but it has no contract annotation.
    BoundMissing(String),
    /// No matching `pub fn` — not bound (might be test-only or delegated).
    NotFound,
}

/// Classify a single contract equation. Extracted from `check_annotation_coverage`
/// to keep that function under the complexity gate; logic is preserved
/// (see the `test_cb1203_*` characterization tests).
fn cb1203_classify_equation(
    eq: &str,
    contract_attr_lines: &[String],
    src_files: &[walkdir::DirEntry],
    project_path: &Path,
) -> Cb1203EqOutcome {
    // Strategy 1: a #[contract] attribute references this equation.
    let attr_pattern = format!("equation = \"{eq}\"");
    if contract_attr_lines
        .iter()
        .any(|line| line.contains(&attr_pattern))
    {
        return Cb1203EqOutcome::BoundWithMacro;
    }

    // Strategy 2: find `pub fn <eq>(` and check for a contract macro in the 25
    // preceding lines (GH-271) or a body contract. First match wins.
    let pattern = format!("pub fn {eq}(");
    for entry in src_files {
        let Ok(content) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let Some(pos) = content.find(&pattern) else {
            continue;
        };
        let preceding_lines: Vec<&str> = content[..pos].lines().rev().take(25).collect();
        let has_macro = preceding_lines.iter().any(|line| {
            let t = line.trim();
            t.starts_with("#[contract(")
                || t.contains("::contract(")
                || t.starts_with("#[requires(")
                || t.starts_with("#[ensures(")
                || t.starts_with("#[invariant(")
        });
        let body_snippet: String = content[pos..]
            .lines()
            .take(20)
            .collect::<Vec<_>>()
            .join("\n");
        let has_body_contract = body_snippet.contains("contract_pre_")
            || body_snippet.contains("contract_post_")
            || body_snippet.contains("// Contract:");
        if has_macro || has_body_contract {
            return Cb1203EqOutcome::BoundWithMacro;
        }
        let rel = entry
            .path()
            .strip_prefix(project_path)
            .unwrap_or(entry.path());
        return Cb1203EqOutcome::BoundMissing(format!("{eq} in {}", rel.display()));
    }
    Cb1203EqOutcome::NotFound
}

/// CB-1201: PV Lint + contract fulfillment gate.
/// Checks: (1) pv lint passes, (2) referenced tests EXIST, (3) they PASS.
/// Missing test = unfalsifiable claim = FAIL (like TDG grade F).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_pv_lint(project_path: &Path, thresholds: &ComplyThresholds) -> ComplianceCheck {
    let Some(contracts_dir) = resolve_contracts_dir(project_path) else {
        return pv_lint_row(
            CheckStatus::Skip,
            "No contracts/ directory found".into(),
            Severity::Info,
        );
    };

    // Step 1: Run pv lint on resolved contracts dir — avoids scanning work/ YAMLs.
    let (pv_passed, pv_error_detail) =
        match pv_lint_verdict(run_pv_lint(project_path, &contracts_dir)) {
            Ok(judged) => judged,
            Err(row) => return row,
        };

    // Step 2: Check test fulfillment
    let (total_refs, existing, missing) = count_contract_test_refs(project_path);

    if total_refs > 0 && missing > 0 {
        return pv_lint_row(
            CheckStatus::Fail,
            format!(
                "Unfalsifiable: {missing}/{total_refs} contract tests missing ({}% unfulfilled)",
                missing * 100 / total_refs
            ),
            Severity::Error,
        );
    }

    if !pv_passed {
        let msg = match pv_error_detail {
            Some(detail) => format!("PV Lint failed: {detail}"),
            None => "PV Lint failed".into(),
        };
        let (status, severity) = if thresholds.pv_lint_is_error {
            (CheckStatus::Fail, Severity::Error)
        } else {
            (CheckStatus::Warn, Severity::Warning)
        };
        return pv_lint_row(status, msg, severity);
    }

    pv_lint_row(
        CheckStatus::Pass,
        format!("PV Lint passed, {existing}/{total_refs} tests fulfilled"),
        Severity::Info,
    )
}

/// A judged run's `(passed, detail)`, or the CB-1201 row for a run that
/// judged nothing. An Unknown or an error is a Fail whatever
/// `pv_lint_is_error` says: it is not a verdict, so it can never read as one
/// (ONT-11, #1422).
fn pv_lint_verdict(run: PvLintRun) -> Result<(bool, Option<String>), ComplianceCheck> {
    match run {
        PvLintRun::Judged { passed, detail } => Ok((passed, detail)),
        PvLintRun::Unknown(line) => Err(pv_lint_row(
            CheckStatus::Fail,
            format!("PV Lint could not decide (Unknown, not armed) — {line}"),
            Severity::Error,
        )),
        PvLintRun::Errored(line) => Err(pv_lint_row(
            CheckStatus::Fail,
            format!("PV Lint errored — {line}"),
            Severity::Error,
        )),
    }
}

fn pv_lint_row(status: CheckStatus, message: String, severity: Severity) -> ComplianceCheck {
    ComplianceCheck {
        name: "CB-1201: PV Lint".into(),
        status,
        message,
        severity,
    }
}

/// What one `pv lint` run said. pv's exit code is its verdict: 0 pass,
/// 1 reject, 2 Unknown (a `decline:` line), 3 error (an `error:` line)
/// (ONT-001 R-21, #1422).
#[derive(Debug, Clone, PartialEq)]
enum PvLintRun {
    /// pv judged the contracts; `passed` is its JSON `passed` field.
    Judged {
        passed: bool,
        detail: Option<String>,
    },
    /// pv could not decide (exit 2), or could not be run at all.
    Unknown(String),
    /// pv itself failed (exit 3).
    Errored(String),
}

fn run_pv_lint(project_path: &Path, contracts_dir: &Path) -> PvLintRun {
    match std::process::Command::new("pv")
        .args([
            "lint",
            &contracts_dir.display().to_string(),
            "--format",
            "json",
        ])
        .current_dir(project_path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
    {
        Ok(o) => classify_pv_lint(
            o.status.code(),
            &String::from_utf8_lossy(&o.stdout),
            &String::from_utf8_lossy(&o.stderr),
        ),
        Err(e) => pv_lint_spawn_error(&e),
    }
}

/// A `pv` that cannot be started has decided nothing.
fn pv_lint_spawn_error(e: &std::io::Error) -> PvLintRun {
    if e.kind() == std::io::ErrorKind::NotFound {
        PvLintRun::Unknown("decline: pv not found".into())
    } else {
        PvLintRun::Unknown(format!("decline: pv could not be run: {e}"))
    }
}

fn classify_pv_lint(code: Option<i32>, stdout: &str, stderr: &str) -> PvLintRun {
    match code {
        Some(2) => {
            return PvLintRun::Unknown(
                tagged_line("decline:", stderr, stdout)
                    .unwrap_or_else(|| "decline: pv exited 2 without a decline: line".into()),
            )
        }
        Some(3) => {
            return PvLintRun::Errored(
                tagged_line("error:", stderr, stdout)
                    .unwrap_or_else(|| "error: pv exited 3 without an error: line".into()),
            )
        }
        _ => {}
    }
    let json_val = serde_json::from_str::<serde_json::Value>(stdout).ok();
    let passed = json_val
        .as_ref()
        .and_then(|v| v.get("passed")?.as_bool())
        .unwrap_or(false);
    // Extract first error finding for diagnostics
    let detail = json_val
        .as_ref()
        .and_then(|v| v.get("findings")?.as_array())
        .and_then(|arr| {
            arr.iter().find(|f| {
                f.get("severity").and_then(|s| s.as_str()) == Some("error")
                    || f.get("severity").and_then(|s| s.as_str()) == Some("ERROR")
            })
        })
        .and_then(|f| f.get("message").and_then(|m| m.as_str()))
        .map(|s| s.to_string())
        .or_else(|| {
            // Fallback: first line of stderr
            stderr
                .lines()
                .next()
                .map(|l| l.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    PvLintRun::Judged { passed, detail }
}

/// The first line of stderr, then stdout, that starts with `tag`, verbatim.
fn tagged_line(tag: &str, stderr: &str, stdout: &str) -> Option<String> {
    stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .find(|l| l.starts_with(tag))
        .map(str::to_string)
}
