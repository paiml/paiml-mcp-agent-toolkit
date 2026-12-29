// Best practices checks - CB-400, CB-130, CB-500+, CB-600+, CB-700+, CB-800+, CB-900+, CB-950+, CB-1000+, CB-1050+
//
// Originally check_handlers_part2.rs, contains language-specific best practices
// detection functions and the aggregate_violations helper.

use crate::cli::handlers::comply_cb_detect::{self, CbPatternViolation};
use crate::models::comply_config::ComplyConfig;
use std::path::{Path, PathBuf};

use super::check_dev_ram_hygiene::resolve_workspace_members;
use super::types::*;
// Re-export check_tdg_grade_gate and check_custom_scores from their submodules
pub(crate) use super::check_tdg_grade::{check_custom_scores, check_tdg_grade_gate};

fn is_cb_suppressed(v: &CbPatternViolation, config: Option<&ComplyConfig>) -> bool {
    config.is_some_and(|c| c.is_suppressed(&v.pattern_id, &v.file).is_some())
}

/// For CB-1226: how many findings each rule has, and how many of them are suppressed.
fn count_findings(detectors: &[(&str, Vec<CbPatternViolation>)], config: Option<&ComplyConfig>) {
    let Some(counts) = config.and_then(|c| c.finding_counts.as_ref()) else {
        return;
    };
    let mut counts = counts.lock().unwrap_or_else(|e| e.into_inner());
    for (rule, violations) in detectors {
        counts.entry(rule.to_uppercase()).or_default();
        for v in violations {
            let (suppressed, all) = counts.entry(v.pattern_id.to_uppercase()).or_default();
            *suppressed += usize::from(is_cb_suppressed(v, config));
            *all += 1;
        }
    }
}

/// The check that looks for the findings of a rule, with the first rule it looks for.
pub(crate) fn check_of_rule(rule: &str) -> Option<(u32, RuleCheck)> {
    let number: u32 = rule.strip_prefix("CB-")?.parse().ok()?;
    let checks: [(std::ops::RangeInclusive<u32>, RuleCheck); 13] = [
        (500..=530, check_rust_best_practices_with_config),
        (600..=619, check_lua_best_practices_with_config),
        (700..=705, check_sql_best_practices_with_config),
        (800..=805, check_scala_best_practices_with_config),
        (900..=904, check_markdown_best_practices_with_config),
        (950..=954, check_yaml_best_practices_with_config),
        (1000..=1008, check_model_quality_with_config),
        (1050..=1059, check_lean_best_practices_with_config),
        (1060..=1066, check_rattle_antt_best_practices_with_config),
        (1222..=1224, check_concurrency_error_safety_with_config),
        (1225..=1225, check_doc_contract_drift_with_config),
        (1227..=1227, check_cb1227_same_lock_deadlock_with_config),
        (1228..=1228, check_cb1228_float_div_zero_with_config),
    ];
    let found = checks
        .into_iter()
        .find(|(rules, _)| rules.contains(&number));
    found.map(|(rules, check)| (*rules.start(), check))
}

pub(crate) type RuleCheck = fn(&Path, Option<&ComplyConfig>) -> ComplianceCheck;

fn suppression_suffix(count: u32, prefix: &str) -> String {
    if count > 0 {
        format!("{prefix}{count} suppressed via .pmat.yaml")
    } else {
        String::new()
    }
}

fn truncate_issues(issues: Vec<String>) -> Vec<String> {
    if issues.len() <= 20 {
        return issues;
    }
    let extra = issues.len() - 20;
    let mut truncated: Vec<String> = issues.into_iter().take(20).collect();
    truncated.push(format!("    ... and {extra} more"));
    truncated
}

fn aggregate_violations(
    check_name: &str,
    detectors: &[(&str, Vec<CbPatternViolation>)],
    comply_config: Option<&ComplyConfig>,
    fail_on_error: bool,
) -> ComplianceCheck {
    count_findings(detectors, comply_config);
    let mut all_issues: Vec<String> = Vec::new();
    let mut suppressed_count = 0u32;
    let mut counts = [0u32; 3]; // [error, warning, info]
    for (_id, violations) in detectors {
        for v in violations {
            if is_cb_suppressed(v, comply_config) {
                suppressed_count += 1;
                continue;
            }
            all_issues.push(format!(
                "{}: {} ({}:{})",
                v.pattern_id, v.description, v.file, v.line
            ));
            match v.severity {
                comply_cb_detect::Severity::Error => counts[0] += 1,
                comply_cb_detect::Severity::Warning => counts[1] += 1,
                _ => counts[2] += 1,
            }
        }
    }
    let total: u32 = counts.iter().sum();
    if total == 0 {
        let suffix = suppression_suffix(suppressed_count, " (");
        let close = if suppressed_count > 0 { ")" } else { "" };
        return ComplianceCheck {
            name: check_name.into(),
            status: CheckStatus::Pass,
            message: format!("No violations detected{suffix}{close}"),
            severity: Severity::Info,
        };
    }
    let display = truncate_issues(all_issues);
    let suffix = suppression_suffix(suppressed_count, ", ");
    let status = if fail_on_error && counts[0] > 0 {
        CheckStatus::Fail
    } else {
        CheckStatus::Warn
    };
    ComplianceCheck {
        name: check_name.into(),
        status,
        message: format!(
            "[Advisory] {} errors, {} warnings, {} info{}:\n{}",
            counts[0],
            counts[1],
            counts[2],
            suffix,
            display.join("\n")
        ),
        severity: Severity::Warning,
    }
}

/// Splits CB-400/401/402 rows into what is SCORED and what is merely DISCLOSED.
///
/// `Severity::Info` is the disclosure channel: a row the check emits to describe
/// its own scope rather than to accuse the repository of anything. Before #1049
/// every row, whatever its severity, was counted as a violation, so there was no
/// way to say "this file exists, here is what we found in it, and it is not
/// yours" — the only expressible options were to fail the repo for pmat's own
/// generated hook or to drop the file silently.
///
/// Scored rows keep their previous behaviour exactly: Error/Critical fail the
/// check, Warning warns. Nothing that used to fail stops failing.
#[derive(Default)]
struct BashrsTally {
    all_issues: Vec<String>,
    disclosures: Vec<String>,
    warning_count: usize,
    error_count: usize,
}

impl BashrsTally {
    fn absorb(&mut self, violations: &[comply_cb_detect::CbPatternViolation]) {
        for v in violations {
            let row = format!(
                "{}: {} ({}:{})",
                v.pattern_id, v.description, v.file, v.line
            );
            match v.severity {
                comply_cb_detect::Severity::Info => self.disclosures.push(row),
                comply_cb_detect::Severity::Error | comply_cb_detect::Severity::Critical => {
                    self.error_count += 1;
                    self.all_issues.push(row);
                }
                comply_cb_detect::Severity::Warning => {
                    self.warning_count += 1;
                    self.all_issues.push(row);
                }
            }
        }
    }
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_shell_makefile_quality(project_path: &Path) -> ComplianceCheck {
    use comply_cb_detect::{
        detect_cb400_git_hooks_quality, detect_cb401_makefile_quality,
        detect_cb402_shell_script_quality,
    };
    let mut tally = BashrsTally::default();
    tally.absorb(&detect_cb400_git_hooks_quality(project_path));
    tally.absorb(&detect_cb401_makefile_quality(project_path));
    tally.absorb(&detect_cb402_shell_script_quality(project_path));
    let BashrsTally {
        all_issues,
        disclosures,
        warning_count,
        error_count,
    } = tally;
    // Disclosures explain what the check did NOT score and why (#1049, #1020).
    // They ride along in the message on every branch so that an exclusion can
    // never be silent — including on the Pass branch, where a reader would
    // otherwise have no way to tell "nothing was wrong" from "something was not
    // looked at".
    let disclosed = if disclosures.is_empty() {
        String::new()
    } else {
        format!(
            "\nDisclosed, NOT scored ({}):\n{}",
            disclosures.len(),
            format_violation_list(&disclosures)
        )
    };
    let total_violations = all_issues.len();
    if total_violations == 0 {
        ComplianceCheck {
            name: "CB-400: Shell & Makefile Quality".into(),
            status: CheckStatus::Pass,
            // Deliberately not "All shell scripts …". CB-402 lints at most
            // SHELL_SCAN_LIMIT files at SHELL_SCAN_DEPTH, and it reports a
            // CB-402-TRUNCATED row when that bites — so a clean result here
            // means "the files this check reached were clean", and saying
            // "All" made a claim about the repository that the scan never
            // supported.
            message: format!(
                "bashrs: the shell scripts and Makefiles this check reached pass \
                 (see any CB-402-TRUNCATED / CB-402-UNMEASURED rows for what it did \
                 not){disclosed}"
            ),
            severity: Severity::Info,
        }
    } else if error_count > 0 {
        ComplianceCheck {
            name: "CB-400: Shell & Makefile Quality".into(),
            status: CheckStatus::Fail,
            message: format!(
                "bashrs: {} errors, {} warnings:\n{}{}",
                error_count,
                warning_count,
                format_violation_list(&all_issues),
                disclosed
            ),
            severity: Severity::Error,
        }
    } else {
        ComplianceCheck {
            name: "CB-400: Shell & Makefile Quality".into(),
            status: CheckStatus::Warn,
            message: format!(
                "bashrs: {} warnings:\n{}{}",
                warning_count,
                format_violation_list(&all_issues),
                disclosed
            ),
            severity: Severity::Warning,
        }
    }
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_agent_context_adoption(project_path: &Path) -> ComplianceCheck {
    let report = comply_cb_detect::detect_cb130_agent_context_adoption(project_path);
    let mut issues: Vec<String> = Vec::new();
    let mut warning_count = 0;
    if !report.index_exists {
        issues.push(
            "CB-130: No agent context index found at .pmat/context.idx or .pmat/context.db".into(),
        );
        issues.push("  Run 'pmat query \"test\" --rebuild-index' to build the index".into());
        warning_count += 1;
    } else if report.index_stale {
        issues.push(format!(
            "CB-130: Agent context index is stale ({:.0} hours old, threshold: 24h)",
            report.index_age_hours.unwrap_or(0.0)
        ));
        issues.push("  Run 'pmat query \"test\" --rebuild-index' to refresh".into());
        warning_count += 1;
        if report.function_count == 0 {
            issues.push("CB-130: Agent context index has 0 functions".into());
            warning_count += 1;
        }
    } else if report.function_count == 0 {
        issues.push("CB-130: Agent context index has 0 functions".into());
        warning_count += 1;
    }
    if !report.claude_md_configured {
        issues.push("CB-130: CLAUDE.md does not reference pmat_query_code or pmat query".into());
        issues.push("  Add agent context instructions to CLAUDE.md for agent adoption".into());
        warning_count += 1;
    }
    if !report.missing_required_patterns.is_empty() {
        for pattern in &report.missing_required_patterns {
            issues.push(format!(
                "CB-130: CLAUDE.md missing required: \"{}\"",
                pattern
            ));
        }
        issues.push("  Add pmat query decision tree to CLAUDE.md".into());
        warning_count += 1;
    }
    if !report.forbidden_patterns_found.is_empty() {
        for found in &report.forbidden_patterns_found {
            issues.push(format!(
                "CB-130: CLAUDE.md contains forbidden pattern \"{}\" at line {}",
                found.pattern, found.line
            ));
        }
        issues.push("  Remove grep/find examples from CLAUDE.md (use pmat query instead)".into());
        warning_count += 1;
    }
    if issues.is_empty() {
        ComplianceCheck {
            name: "CB-130: Agent Context Adoption".into(),
            status: CheckStatus::Pass,
            message: format!(
                "Agent context index: {} functions, CLAUDE.md configured",
                report.function_count
            ),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: "CB-130: Agent Context Adoption".into(),
            status: CheckStatus::Warn,
            message: format!(
                "{} issues:\n{}",
                warning_count,
                issues
                    .iter()
                    .map(|i| format!("    - {}", i))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            severity: Severity::Warning,
        }
    }
}

/// The folder of the project, then the members of its workspace that are not below its `src`.
fn crate_dirs(project_path: &Path) -> Vec<PathBuf> {
    let manifest = std::fs::read_to_string(project_path.join("Cargo.toml")).unwrap_or_default();
    let members = manifest.parse::<toml::Table>().map_or_else(
        |_| Vec::new(),
        |table| resolve_workspace_members(project_path, &table),
    );
    let src = project_path.join("src");
    let others = members
        .into_iter()
        .filter(|dir| dir != project_path && !dir.starts_with(&src));
    std::iter::once(project_path.to_path_buf())
        .chain(others)
        .collect()
}

/// What `detect` finds in each crate, with the file names seen from the first one, the project.
/// Only its `src` was read, so a workspace with the code in its members had no findings (GH-2739).
fn in_crates(
    crates: &[PathBuf],
    detect: fn(&Path) -> Vec<CbPatternViolation>,
) -> Vec<CbPatternViolation> {
    let mut found = Vec::new();
    for dir in crates {
        let member = dir.strip_prefix(&crates[0]).unwrap_or(dir);
        found.extend(detect(dir).into_iter().map(|mut violation| {
            violation.file = member.join(&violation.file).display().to_string();
            violation
        }));
    }
    found
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_rust_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if !project_path.join("Cargo.toml").exists() {
        return ComplianceCheck {
            name: "CB-500: Rust Best Practices (CB-500 to CB-530)".into(),
            status: CheckStatus::Pass,
            message: "Not a Rust project (no Cargo.toml found)".into(),
            severity: Severity::Info,
        };
    }
    let crates = crate_dirs(project_path);
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-500",
            comply_cb_detect::detect_cb500_publish_hygiene(project_path),
        ),
        (
            "CB-501",
            in_crates(&crates, comply_cb_detect::detect_cb501_unwrap_density),
        ),
        (
            "CB-502",
            in_crates(&crates, comply_cb_detect::detect_cb502_expect_quality),
        ),
        (
            "CB-503",
            comply_cb_detect::detect_cb503_clippy_config(project_path),
        ),
        (
            "CB-504",
            comply_cb_detect::detect_cb504_deny_config(project_path),
        ),
        (
            "CB-505",
            comply_cb_detect::detect_cb505_workspace_lint_hygiene(project_path),
        ),
        (
            "CB-506",
            in_crates(&crates, comply_cb_detect::detect_cb506_string_byte_indexing),
        ),
        (
            "CB-507",
            in_crates(&crates, comply_cb_detect::detect_cb507_panic_macros),
        ),
        (
            "CB-508",
            in_crates(&crates, comply_cb_detect::detect_cb508_lossy_numeric_casts),
        ),
        (
            "CB-509",
            comply_cb_detect::detect_cb509_feature_gate_coverage(project_path),
        ),
        (
            "CB-510",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb510_include_macro_hygiene,
            ),
        ),
        (
            "CB-511",
            in_crates(&crates, comply_cb_detect::detect_cb511_flaky_timing_tests),
        ),
        (
            "CB-512",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb512_error_propagation_gap,
            ),
        ),
        (
            "CB-513",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb513_silent_error_swallowing,
            ),
        ),
        (
            "CB-514",
            in_crates(&crates, comply_cb_detect::detect_cb514_debug_eprintln_leaks),
        ),
        (
            "CB-515",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb515_catch_all_match_default,
            ),
        ),
        (
            "CB-516",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb516_hardcoded_magic_numbers,
            ),
        ),
        (
            "CB-517",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb517_stale_debug_artifacts,
            ),
        ),
        (
            "CB-518",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb518_expensive_clone_in_loop,
            ),
        ),
        (
            "CB-519",
            in_crates(&crates, comply_cb_detect::detect_cb519_lossy_data_pipeline),
        ),
        (
            "CB-520",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb520_expensive_init_in_loop,
            ),
        ),
        (
            "CB-521",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb521_format_without_magic_bytes,
            ),
        ),
        (
            "CB-522",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb522_untested_path_normalization,
            ),
        ),
        (
            "CB-523",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb523_external_config_over_embedded,
            ),
        ),
        (
            "CB-524",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb524_incomplete_enum_match,
            ),
        ),
        (
            "CB-525",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb525_hardcoded_field_names,
            ),
        ),
        (
            "CB-526",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb526_single_path_resolution,
            ),
        ),
        (
            "CB-527",
            in_crates(
                &crates,
                comply_cb_detect::detect_cb527_incomplete_pattern_list,
            ),
        ),
        (
            "CB-528",
            in_crates(&crates, comply_cb_detect::detect_cb528_division_by_length),
        ),
        (
            "CB-529",
            comply_cb_detect::detect_cb529_pmat_tracked_in_git(project_path),
        ),
        (
            "CB-530",
            in_crates(&crates, comply_cb_detect::detect_cb530_log_without_clamp),
        ),
    ];
    aggregate_violations(
        "CB-500: Rust Best Practices (CB-500 to CB-530)",
        &detectors,
        comply_config,
        false,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_lua_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if comply_cb_detect::walkdir_lua_files(project_path).is_empty() {
        return ComplianceCheck {
            name: "CB-600: Lua Best Practices (CB-600 to CB-619)".into(),
            status: CheckStatus::Pass,
            message: "Not a Lua project (no .lua files found)".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-600",
            comply_cb_detect::detect_cb600_implicit_globals(project_path),
        ),
        (
            "CB-601",
            comply_cb_detect::detect_cb601_nil_unsafe_access(project_path),
        ),
        (
            "CB-602",
            comply_cb_detect::detect_cb602_pcall_error_handling(project_path),
        ),
        (
            "CB-603",
            comply_cb_detect::detect_cb603_deprecated_dangerous_api(project_path),
        ),
        (
            "CB-604",
            comply_cb_detect::detect_cb604_unused_variables(project_path),
        ),
        (
            "CB-605",
            comply_cb_detect::detect_cb605_string_concat_in_loop(project_path),
        ),
        (
            "CB-606",
            comply_cb_detect::detect_cb606_missing_module_return(project_path),
        ),
        (
            "CB-607",
            comply_cb_detect::detect_cb607_colon_dot_confusion(project_path),
        ),
        (
            "CB-608",
            comply_cb_detect::detect_cb608_unchecked_nil_err(project_path),
        ),
        (
            "CB-609",
            comply_cb_detect::detect_cb609_assert_in_library(project_path),
        ),
        (
            "CB-610",
            comply_cb_detect::detect_cb610_string_accumulator_in_loop(project_path),
        ),
        (
            "CB-611",
            comply_cb_detect::detect_cb611_weak_table_misuse(project_path),
        ),
        (
            "CB-612",
            comply_cb_detect::detect_cb612_test_framework(project_path),
        ),
        (
            "CB-613",
            comply_cb_detect::detect_cb613_require_cycles(project_path),
        ),
        (
            "CB-614",
            comply_cb_detect::detect_cb614_global_protection(project_path),
        ),
        (
            "CB-615",
            comply_cb_detect::detect_cb615_coroutine_checks(project_path),
        ),
        (
            "CB-616",
            comply_cb_detect::detect_cb616_type_annotations(project_path),
        ),
        (
            "CB-617",
            comply_cb_detect::detect_cb617_openresty_checks(project_path),
        ),
        (
            "CB-618",
            comply_cb_detect::detect_cb618_ffi_safety(project_path),
        ),
        (
            "CB-619",
            comply_cb_detect::detect_cb619_oop_patterns(project_path),
        ),
    ];
    aggregate_violations(
        "CB-600: Lua Best Practices (CB-600 to CB-619)",
        &detectors,
        comply_config,
        false,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_sql_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if comply_cb_detect::walkdir_sql_files(project_path).is_empty() {
        return ComplianceCheck {
            name: "CB-700: SQL Best Practices (CB-700 to CB-705)".into(),
            status: CheckStatus::Pass,
            message: "Not a SQL project (no .sql files found)".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-700",
            comply_cb_detect::detect_cb700_select_star(project_path),
        ),
        (
            "CB-701",
            comply_cb_detect::detect_cb701_missing_where(project_path),
        ),
        (
            "CB-702",
            comply_cb_detect::detect_cb702_implicit_join(project_path),
        ),
        (
            "CB-703",
            comply_cb_detect::detect_cb703_sql_injection(project_path),
        ),
        (
            "CB-704",
            comply_cb_detect::detect_cb704_missing_index_hint(project_path),
        ),
        (
            "CB-705",
            comply_cb_detect::detect_cb705_n_plus_1_query(project_path),
        ),
    ];
    aggregate_violations(
        "CB-700: SQL Best Practices (CB-700 to CB-705)",
        &detectors,
        comply_config,
        true,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_markdown_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if comply_cb_detect::walkdir_markdown_files(project_path).is_empty() {
        return ComplianceCheck {
            name: "CB-900: Markdown Best Practices (CB-900 to CB-904)".into(),
            status: CheckStatus::Pass,
            message: "No Markdown files found".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-900",
            comply_cb_detect::detect_cb900_broken_internal_link(project_path),
        ),
        (
            "CB-901",
            comply_cb_detect::detect_cb901_heading_hierarchy_skip(project_path),
        ),
        (
            "CB-902",
            comply_cb_detect::detect_cb902_missing_alt_text(project_path),
        ),
        (
            "CB-903",
            comply_cb_detect::detect_cb903_bare_url(project_path),
        ),
        (
            "CB-904",
            comply_cb_detect::detect_cb904_long_line(project_path),
        ),
    ];
    aggregate_violations(
        "CB-900: Markdown Best Practices (CB-900 to CB-904)",
        &detectors,
        comply_config,
        false,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_yaml_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if comply_cb_detect::walkdir_yaml_files(project_path).is_empty() {
        return ComplianceCheck {
            name: "CB-950: YAML Best Practices (CB-950 to CB-954)".into(),
            status: CheckStatus::Pass,
            message: "No YAML files found".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-950",
            comply_cb_detect::detect_cb950_truthy_ambiguity(project_path),
        ),
        (
            "CB-951",
            comply_cb_detect::detect_cb951_excessive_nesting(project_path),
        ),
        (
            "CB-952",
            comply_cb_detect::detect_cb952_missing_required_fields(project_path),
        ),
        (
            "CB-953",
            comply_cb_detect::detect_cb953_unpinned_action(project_path),
        ),
        (
            "CB-954",
            comply_cb_detect::detect_cb954_plaintext_secret(project_path),
        ),
    ];
    aggregate_violations(
        "CB-950: YAML Best Practices (CB-950 to CB-954)",
        &detectors,
        comply_config,
        true,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_model_quality_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if comply_cb_detect::walkdir_model_files(project_path).is_empty() {
        return ComplianceCheck {
            name: "CB-1000: MLOps Model Quality (CB-1000 to CB-1008)".into(),
            status: CheckStatus::Pass,
            message: "No model files found (*.gguf, *.apr, *.safetensors)".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-1000",
            comply_cb_detect::detect_cb1000_missing_model_card(project_path),
        ),
        (
            "CB-1001",
            comply_cb_detect::detect_cb1001_oversized_tensor_count(project_path),
        ),
        (
            "CB-1002",
            comply_cb_detect::detect_cb1002_missing_tokenizer(project_path),
        ),
        (
            "CB-1004",
            comply_cb_detect::detect_cb1004_missing_architecture(project_path),
        ),
        (
            "CB-1005",
            comply_cb_detect::detect_cb1005_quantization_mismatch(project_path),
        ),
        (
            "CB-1006",
            comply_cb_detect::detect_cb1006_sharded_without_index(project_path),
        ),
        (
            "CB-1007",
            comply_cb_detect::detect_cb1007_excessive_file_size(project_path),
        ),
        (
            "CB-1008",
            comply_cb_detect::detect_cb1008_apr_missing_crc(project_path),
        ),
    ];
    aggregate_violations(
        "CB-1000: MLOps Model Quality (CB-1000 to CB-1008)",
        &detectors,
        comply_config,
        true,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_scala_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if comply_cb_detect::walkdir_scala_files(project_path).is_empty() {
        return ComplianceCheck {
            name: "CB-800: Scala Best Practices (CB-800 to CB-805)".into(),
            status: CheckStatus::Pass,
            message: "Not a Scala project (no .scala files found)".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-800",
            comply_cb_detect::detect_cb800_mutable_collection(project_path),
        ),
        (
            "CB-801",
            comply_cb_detect::detect_cb801_null_usage(project_path),
        ),
        (
            "CB-802",
            comply_cb_detect::detect_cb802_wildcard_import(project_path),
        ),
        (
            "CB-803",
            comply_cb_detect::detect_cb803_return_statement(project_path),
        ),
        (
            "CB-804",
            comply_cb_detect::detect_cb804_var_declaration(project_path),
        ),
        (
            "CB-805",
            comply_cb_detect::detect_cb805_blocking_in_future(project_path),
        ),
    ];
    aggregate_violations(
        "CB-800: Scala Best Practices (CB-800 to CB-805)",
        &detectors,
        comply_config,
        true,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_lean_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    check_lean_best_practices_with_options(project_path, comply_config, false)
}

fn lean_best_practice_detectors(
    project_path: &Path,
) -> Vec<(&'static str, Vec<CbPatternViolation>)> {
    vec![
        (
            "CB-1050",
            comply_cb_detect::detect_cb1050_sorry_usage(project_path),
        ),
        (
            "CB-1051",
            comply_cb_detect::detect_cb1051_axiom_usage(project_path),
        ),
        (
            "CB-1052",
            comply_cb_detect::detect_cb1052_theorem_coverage(project_path),
        ),
        (
            "CB-1053",
            comply_cb_detect::detect_cb1053_undocumented_theorems(project_path),
        ),
        (
            "CB-1054",
            comply_cb_detect::detect_cb1054_auto_implicit(project_path),
        ),
        (
            "CB-1055",
            comply_cb_detect::detect_cb1055_toolchain_and_manifest(project_path),
        ),
        (
            "CB-1056",
            comply_cb_detect::detect_cb1056_reservoir_metadata(project_path),
        ),
        (
            "CB-1057",
            comply_cb_detect::detect_cb1057_lake_build_hygiene(project_path),
        ),
        (
            "CB-1058",
            comply_cb_detect::detect_cb1058_axioms_bijection(project_path),
        ),
        (
            "CB-1059",
            comply_cb_detect::detect_cb1059_proof_imports_and_hygiene(project_path),
        ),
    ]
}

pub(crate) fn check_lean_verify_workspace(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    let detectors = [(
        "CB-1059-VERIFY",
        comply_cb_detect::verify_lean_workspace(project_path),
    )];
    aggregate_violations(
        "CB-1059-VERIFY: Lean 4 Lake Build Verification",
        &detectors,
        comply_config,
        true,
    )
}

pub(crate) fn check_lean_best_practices_with_options(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
    verify_lean: bool,
) -> ComplianceCheck {
    if !comply_cb_detect::has_lean_project(project_path) {
        return ComplianceCheck {
            name: "CB-1050: Lean 4 Best Practices (CB-1050 to CB-1059)".into(),
            status: CheckStatus::Pass,
            message: "Not a Lean project (no lakefile or .lean files found)".into(),
            severity: Severity::Info,
        };
    }
    let mut detectors = lean_best_practice_detectors(project_path);
    if verify_lean {
        detectors.push((
            "CB-1059-VERIFY",
            comply_cb_detect::verify_lean_workspace(project_path),
        ));
    }
    aggregate_violations(
        "CB-1050: Lean 4 Best Practices (CB-1050 to CB-1059)",
        &detectors,
        comply_config,
        true,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_rattle_antt_best_practices_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    if !comply_cb_detect::has_rattle_or_antt_project(project_path) {
        return ComplianceCheck {
            name: "CB-1060: Rattle & AnTT Best Practices (CB-1060 to CB-1066)".into(),
            status: CheckStatus::Pass,
            message: "Not a Rattle/AnTT project (no .antt files or Rattle markers found)".into(),
            severity: Severity::Info,
        };
    }
    let detectors: Vec<(&str, Vec<CbPatternViolation>)> = vec![
        (
            "CB-1060",
            comply_cb_detect::detect_cb1060_antt_holes(project_path),
        ),
        (
            "CB-1061",
            comply_cb_detect::detect_cb1061_antt_axioms(project_path),
        ),
        (
            "CB-1062",
            comply_cb_detect::detect_cb1062_bazel_proof_bypasses(project_path),
        ),
        (
            "CB-1063",
            comply_cb_detect::detect_cb1063_rattle_ffi_axioms(project_path),
        ),
        (
            "CB-1064",
            comply_cb_detect::detect_cb1064_rattle_contract_coverage(project_path),
        ),
        (
            "CB-1065",
            comply_cb_detect::detect_cb1065_rattle_panic_escapes(project_path),
        ),
        (
            "CB-1066",
            comply_cb_detect::detect_cb1066_antt_native_extensions(project_path),
        ),
    ];
    aggregate_violations(
        "CB-1060: Rattle & AnTT Best Practices (CB-1060 to CB-1066)",
        &detectors,
        comply_config,
        true,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_contracts_folder_hygiene(project_path: &Path) -> ComplianceCheck {
    if !project_path.join("contracts/binding.yaml").is_file() {
        return ComplianceCheck {
            name: "CB-1215: Contracts Folder Hygiene".into(),
            status: CheckStatus::Pass,
            message: "No pv contracts/binding.yaml present".into(),
            severity: Severity::Info,
        };
    }
    let violations = comply_cb_detect::detect_cb1215_contracts_hygiene(project_path);
    if violations.is_empty() {
        ComplianceCheck {
            name: "CB-1215: Contracts Folder Hygiene".into(),
            status: CheckStatus::Pass,
            message: "contracts/ contains only declarative specs".into(),
            severity: Severity::Info,
        }
    } else {
        let preview: Vec<String> = violations
            .iter()
            .take(5)
            .map(|v| format!("{} ({})", v.description, v.file))
            .collect();
        ComplianceCheck {
            name: "CB-1215: Contracts Folder Hygiene".into(),
            status: CheckStatus::Warn,
            message: format!(
                "{} executable artifact(s) in contracts/: {}",
                violations.len(),
                preview.join("; ")
            ),
            severity: Severity::Warning,
        }
    }
}

/// CB-1220: Socio-Technical Ownership Hygiene (LAB advisory, auto-Skips on `<3` human authors).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_cb1220_ownership_hygiene(project_path: &Path) -> ComplianceCheck {
    use crate::services::ownership_signals::{
        analyze_ownership_signals, OwnershipReport, DEFAULT_OWNERSHIP_WINDOW_DAYS,
    };
    let Ok(report) = analyze_ownership_signals(project_path, DEFAULT_OWNERSHIP_WINDOW_DAYS) else {
        return ComplianceCheck {
            name: "CB-1220: Socio-Technical Ownership".into(),
            status: CheckStatus::Skip,
            message: "Skipped: git history unavailable".into(),
            severity: Severity::Info,
        };
    };
    match report {
        OwnershipReport::Skipped { reason, .. } => ComplianceCheck {
            name: "CB-1220: Socio-Technical Ownership".into(),
            status: CheckStatus::Skip,
            message: format!("Skipped: {reason}"),
            severity: Severity::Info,
        },
        OwnershipReport::Measured { hotspots, .. } if hotspots.is_empty() => ComplianceCheck {
            name: "CB-1220: Socio-Technical Ownership".into(),
            status: CheckStatus::Pass,
            message: "No minor-contributor ownership hotspots detected".into(),
            severity: Severity::Info,
        },
        OwnershipReport::Measured { hotspots, .. } => {
            let preview: Vec<String> = hotspots
                .iter()
                .take(5)
                .map(|h| format!("{} ({} minor authors)", h.file, h.minor_contributors))
                .collect();
            ComplianceCheck {
                name: "CB-1220: Socio-Technical Ownership".into(),
                status: CheckStatus::Warn,
                message: format!(
                    "{} ownership hotspot(s): {}",
                    hotspots.len(),
                    preview.join("; ")
                ),
                severity: Severity::Warning,
            }
        }
    }
}

/// CB-1221: Evolutionary Modularity Violations (LAB advisory, excludes `include!()` splits).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_cb1221_modularity_violations(project_path: &Path) -> ComplianceCheck {
    use crate::services::modularity_violations::{
        detect_modularity_violations, DEFAULT_COUPLING_WINDOW_DAYS,
    };
    let found = detect_modularity_violations(project_path, DEFAULT_COUPLING_WINDOW_DAYS);
    let violations = match found {
        Ok(violations) => violations,
        Err(error) => {
            let reason = format!("Not measured: {error}");
            return skip_check("CB-1221: Evolutionary Modularity Violations", &reason);
        }
    };
    if violations.is_empty() {
        ComplianceCheck {
            name: "CB-1221: Evolutionary Modularity Violations".into(),
            status: CheckStatus::Pass,
            message: "No hidden evolutionary modularity violations detected".into(),
            severity: Severity::Info,
        }
    } else {
        let preview: Vec<String> = violations
            .iter()
            .take(5)
            .map(|v| format!("{} <-> {} (support={})", v.file_a, v.file_b, v.support))
            .collect();
        ComplianceCheck {
            name: "CB-1221: Evolutionary Modularity Violations".into(),
            status: CheckStatus::Warn,
            message: format!(
                "{} hidden co-change pair(s): {}",
                violations.len(),
                preview.join("; ")
            ),
            severity: Severity::Warning,
        }
    }
}

/// CB-1222..CB-1224: Concurrency Safety & Error-Path Smell Detection (LAB, #2592)
pub(crate) fn check_concurrency_error_safety_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    let (v1222, v1223, v1224) = comply_cb_detect::detect_cb1222_1224_combined(project_path);
    let detectors = [("CB-1222", v1222), ("CB-1223", v1223), ("CB-1224", v1224)];
    aggregate_violations(
        "CB-1222: Concurrency & Error Safety (LAB)",
        &detectors,
        comply_config,
        false,
    )
}

/// CB-1225: Doc-Contract Drift Detection (LAB, #2593)
pub(crate) fn check_doc_contract_drift_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    let drift = match crate::services::patch_coverage_doc_drift::doc_contract_drift(project_path) {
        Ok(drift) => drift,
        Err(error) => {
            let reason = format!("Not measured: {error}");
            return skip_check("CB-1225: Doc-Contract Drift (LAB)", &reason);
        }
    };
    let detectors = [("CB-1225", drift)];
    aggregate_violations(
        "CB-1225: Doc-Contract Drift (LAB)",
        &detectors,
        comply_config,
        false,
    )
}

/// CB-1227: Same-Lock Re-Entrant Self-Deadlock Detection (LAB, #2678)
pub(crate) fn check_cb1227_same_lock_deadlock_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    let detectors = [(
        "CB-1227",
        comply_cb_detect::detect_cb1227_same_lock_deadlocks(project_path),
    )];
    aggregate_violations(
        "CB-1227: Same-Lock Re-Entrant Self-Deadlock (LAB)",
        &detectors,
        comply_config,
        false,
    )
}

/// CB-1228: Unguarded Collection-Length Division-by-Zero Detection (LAB, #2678)
pub(crate) fn check_cb1228_float_div_zero_with_config(
    project_path: &Path,
    comply_config: Option<&ComplyConfig>,
) -> ComplianceCheck {
    let detectors = [(
        "CB-1228",
        comply_cb_detect::detect_cb1228_float_div_zero(project_path),
    )];
    aggregate_violations(
        "CB-1228: Unguarded Collection-Length Division-by-Zero (LAB)",
        &detectors,
        comply_config,
        false,
    )
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
#[cfg(test)]
pub(crate) fn check_rust_best_practices(project_path: &Path) -> ComplianceCheck {
    check_rust_best_practices_with_config(project_path, None)
}

#[cfg(test)]
mod not_measured_tests {
    use super::*;

    /// CB-1221 and CB-1225 passed when git had failed, "Deprecated Features" always.
    #[test]
    fn a_check_that_measured_nothing_is_skipped() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A file in the place of the repository: no parent directory can stand in for it.
        std::fs::write(dir.path().join(".git"), "gitdir: /nonexistent\n").expect(".git");
        for check in [
            check_cb1221_modularity_violations(dir.path()),
            check_doc_contract_drift_with_config(dir.path(), None),
        ] {
            assert_eq!(check.status, CheckStatus::Skip, "{}", check.name);
            assert!(
                check.message.starts_with("Not measured: "),
                "{}",
                check.message
            );
        }
        let check = crate::cli::handlers::comply_handlers::check_deprecated_features(dir.path());
        assert_eq!(check.status, CheckStatus::Skip);
    }
}

#[cfg(test)]
mod check_best_practices_tests {
    //! Covers pure-compute helpers in check_best_practices.rs (69 uncov on
    //! broad, 0% cov). Skips fs-walking check_*_best_practices detectors.
    use super::*;
    use crate::cli::handlers::comply_cb_detect::{CbPatternViolation, Severity as CbSev};

    fn viol(sev: CbSev, pid: &str, file: &str) -> CbPatternViolation {
        CbPatternViolation {
            pattern_id: pid.to_string(),
            file: file.to_string(),
            line: 1,
            description: "desc".to_string(),
            severity: sev,
        }
    }

    #[test]
    fn test_suppression_suffix_zero_count_empty() {
        assert_eq!(suppression_suffix(0, " ("), "");
        assert_eq!(suppression_suffix(0, ", "), "");
    }

    #[test]
    fn test_suppression_suffix_nonzero_count_has_prefix_and_count() {
        assert_eq!(suppression_suffix(3, " ("), " (3 suppressed via .pmat.yaml");
        assert_eq!(suppression_suffix(1, ", "), ", 1 suppressed via .pmat.yaml");
    }

    #[test]
    fn test_truncate_issues_at_or_below_20_unchanged() {
        let issues: Vec<String> = (0..20).map(|i| format!("item{i}")).collect();
        let out = truncate_issues(issues.clone());
        assert_eq!(out, issues);

        let small: Vec<String> = (0..5).map(|i| format!("i{i}")).collect();
        assert_eq!(truncate_issues(small.clone()), small);
    }

    #[test]
    fn test_truncate_issues_above_20_adds_ellipsis() {
        let issues: Vec<String> = (0..25).map(|i| format!("item{i}")).collect();
        let out = truncate_issues(issues);
        assert_eq!(out.len(), 21);
        assert_eq!(out[20], "    ... and 5 more");
        assert_eq!(out[0], "item0");
        assert_eq!(out[19], "item19");
    }

    #[test]
    fn test_is_cb_suppressed_no_config_returns_false() {
        let v = viol(CbSev::Error, "CB-500", "src/a.rs");
        assert!(!is_cb_suppressed(&v, None));
    }

    #[test]
    fn test_is_cb_suppressed_config_without_matching_rule_returns_false() {
        use crate::models::comply_config::ComplyConfig;
        let cfg = ComplyConfig::default();
        let v = viol(CbSev::Error, "CB-999", "src/a.rs");
        assert!(!is_cb_suppressed(&v, Some(&cfg)));
    }

    #[test]
    fn test_is_cb_suppressed_config_with_matching_rule_returns_true() {
        use crate::models::comply_config::{ComplyConfig, SuppressionYamlRule};
        let cfg = ComplyConfig {
            suppressions: vec![SuppressionYamlRule {
                rules: vec!["CB-500".to_string()],
                files: vec![],
                reason: "test".to_string(),
                expires: None,
            }],
            ..Default::default()
        };
        let v = viol(CbSev::Error, "CB-500", "src/a.rs");
        assert!(is_cb_suppressed(&v, Some(&cfg)));
    }

    #[test]
    fn test_aggregate_violations_no_violations_passes() {
        let check = aggregate_violations("Test", &[], None, true);
        assert!(matches!(check.status, CheckStatus::Pass));
        assert_eq!(check.severity, Severity::Info);
        assert!(check.message.contains("No violations detected"));
    }

    #[test]
    fn test_aggregate_violations_errors_with_fail_on_error_fails() {
        let detectors = vec![(
            "D1",
            vec![
                viol(CbSev::Error, "CB-500", "a.rs"),
                viol(CbSev::Error, "CB-501", "b.rs"),
            ],
        )];
        let check = aggregate_violations("Test", &detectors, None, true);
        assert!(matches!(check.status, CheckStatus::Fail));
        assert!(check.message.contains("2 errors"));
    }

    #[test]
    fn test_aggregate_violations_errors_without_fail_on_error_warns() {
        let detectors = vec![("D1", vec![viol(CbSev::Error, "CB-500", "a.rs")])];
        let check = aggregate_violations("Test", &detectors, None, false);
        assert!(matches!(check.status, CheckStatus::Warn));
    }

    #[test]
    fn test_aggregate_violations_only_warnings_warns() {
        let detectors = vec![(
            "D1",
            vec![
                viol(CbSev::Warning, "CB-500", "a.rs"),
                viol(CbSev::Info, "CB-501", "b.rs"),
            ],
        )];
        let check = aggregate_violations("Test", &detectors, None, true);
        assert!(matches!(check.status, CheckStatus::Warn));
        assert!(check.message.contains("0 errors"));
        assert!(check.message.contains("1 warnings"));
        assert!(check.message.contains("1 info"));
    }

    #[test]
    fn test_aggregate_violations_truncates_at_20_issues() {
        let violations: Vec<CbPatternViolation> = (0..25)
            .map(|i| viol(CbSev::Warning, &format!("CB-{i}"), "a.rs"))
            .collect();
        let detectors = vec![("D1", violations)];
        let check = aggregate_violations("Test", &detectors, None, true);
        assert!(check.message.contains("and 5 more"));
    }

    #[test]
    fn test_aggregate_violations_suppressed_not_counted() {
        use crate::models::comply_config::{ComplyConfig, SuppressionYamlRule};
        let cfg = ComplyConfig {
            suppressions: vec![SuppressionYamlRule {
                rules: vec!["CB-500".to_string()],
                files: vec![],
                reason: "test".to_string(),
                expires: None,
            }],
            ..Default::default()
        };
        let detectors = vec![(
            "D1",
            vec![
                viol(CbSev::Error, "CB-500", "a.rs"),
                viol(CbSev::Warning, "CB-600", "b.rs"),
            ],
        )];
        let check = aggregate_violations("Test", &detectors, Some(&cfg), true);
        assert!(matches!(check.status, CheckStatus::Warn));
        assert!(check.message.contains("0 errors"));
        assert!(check.message.contains("1 suppressed"));
    }

    #[test]
    fn test_aggregate_violations_all_suppressed_still_passes() {
        use crate::models::comply_config::{ComplyConfig, SuppressionYamlRule};
        let cfg = ComplyConfig {
            suppressions: vec![SuppressionYamlRule {
                rules: vec!["CB-500".to_string()],
                files: vec![],
                reason: "test".to_string(),
                expires: None,
            }],
            ..Default::default()
        };
        let detectors = vec![("D1", vec![viol(CbSev::Error, "CB-500", "a.rs")])];
        let check = aggregate_violations("Test", &detectors, Some(&cfg), true);
        assert!(matches!(check.status, CheckStatus::Pass));
        assert!(check.message.contains("No violations detected"));
        assert!(check.message.contains("1 suppressed"));
    }
}

#[cfg(test)]
mod cb400_disclosure_tests {
    //! #1049 / #1020: a hook pmat generated is pmat's output, not the audited
    //! repository's. It must not fail the repository, and it must not vanish.
    use super::*;

    fn hooks(dir: &Path) -> std::path::PathBuf {
        let h = dir.join(".git/hooks");
        std::fs::create_dir_all(&h).expect("hooks dir");
        h
    }

    /// Shell with real bashrs findings, so a clean verdict cannot be an
    /// artefact of clean input.
    const DIRTY: &str = "X=`ls`\nfor f in $X; do rm $f; done\ncd $1\n";

    #[test]
    fn a_pmat_generated_hook_does_not_fail_the_repository() {
        let temp = tempfile::TempDir::new().expect("tempdir");
        std::fs::write(
            hooks(temp.path()).join("pre-commit"),
            format!("#!/bin/bash\n# auto-managed by PMAT — DO NOT EDIT\n{DIRTY}"),
        )
        .expect("write hook");

        let check = check_shell_makefile_quality(temp.path());
        assert_eq!(
            check.status,
            CheckStatus::Pass,
            "pmat's own generated hook must not fail the repo: {}",
            check.message
        );
        assert!(
            check.message.contains("CB-400-PMAT-GENERATED"),
            "the exclusion must be disclosed in the message, not silent: {}",
            check.message
        );
    }

    /// COUNTER-TEST. The over-correction is to route every row through the
    /// disclosure channel, which would make CB-400 unable to fail at all.
    #[test]
    fn a_hook_the_repository_wrote_still_fails_the_repository() {
        let temp = tempfile::TempDir::new().expect("tempdir");
        std::fs::write(
            hooks(temp.path()).join("pre-commit"),
            format!("#!/bin/bash\n# our own gate\n{DIRTY}"),
        )
        .expect("write hook");

        let check = check_shell_makefile_quality(temp.path());
        assert_ne!(
            check.status,
            CheckStatus::Pass,
            "a hook the repo owns must still be scored; CB-400 must stay able to \
             fail: {}",
            check.message
        );
    }
}

#[cfg(test)]
mod workspace_tests {
    use super::*;

    #[test]
    fn every_crate_of_a_workspace_is_read() {
        let folder = tempfile::tempdir().expect("folder");
        let write = |name: &str, text: &str| {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
            std::fs::write(path, text).expect("write");
        };
        let package = "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
        let workspace = "[workspace]\nmembers = [\".\", \"crates/*\", \"src/inner\"]\nexclude = [\"crates/old\"]\n";
        write("Cargo.toml", &format!("{package}{workspace}"));
        let panics = concat!("fn a() {\n    todo", "!(\"no\");\n}\n");
        for dir in ["", "crates/one/", "crates/old/", "src/inner/"] {
            write(&format!("{dir}src/lib.rs"), panics);
            if !dir.is_empty() {
                write(&format!("{dir}Cargo.toml"), package);
            }
        }
        let crates = crate_dirs(folder.path());
        let mut files: Vec<String> =
            in_crates(&crates, comply_cb_detect::detect_cb507_panic_macros)
                .into_iter()
                .map(|violation| violation.file)
                .collect();
        files.sort();
        assert_eq!(
            files,
            [
                "crates/one/src/lib.rs",
                "src/inner/src/lib.rs",
                "src/lib.rs"
            ]
        );
        let message = check_rust_best_practices(folder.path()).message;
        assert!(message.contains("crates/one/src/lib.rs"), "{message}");
    }
}
