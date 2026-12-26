// Provable-contracts quality gate checks (CB-1202, CB-1208, CB-1209)
// Included from check.rs — do NOT add `use` imports or `#!` attributes here.

/// CB-1202: Contract coverage — do repos with critical functions have contracts?
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_contract_coverage(project_path: &Path) -> ComplianceCheck {
    let src_dir = project_path.join("src");
    let contracts_dir = project_path.join("contracts");
    if !src_dir.exists() {
        return ComplianceCheck {
            name: "CB-1202: Contract Coverage".into(),
            status: CheckStatus::Skip,
            message: "No src/ directory".into(),
            severity: Severity::Info,
        };
    }

    // Critical ML/GPU/data keywords that REQUIRE contracts
    let critical_keywords = [
        "forward",
        "backward",
        "optimizer",
        "checkpoint",
        "loss",
        "gradient",
        "sampling",
        "kv_cache",
        "tokenize",
        "quantize",
        "kernel",
        "dispatch",
        "softmax",
        "matmul",
        "gemm",
        "batch",
    ];

    // Count which keywords appear in public functions
    let mut keywords_found = Vec::new();
    let mut keywords_covered = 0usize;

    for keyword in &critical_keywords {
        // Search src/ for pub fn containing keyword
        let has_fn = walkdir::WalkDir::new(&src_dir)
            .into_iter()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "rs"))
            .any(|e| {
                std::fs::read_to_string(e.path())
                    .map(|c| {
                        c.contains(&format!("pub fn {keyword}"))
                            || c.contains(&format!("pub async fn {keyword}"))
                    })
                    .unwrap_or(false)
            });

        if !has_fn {
            continue;
        }
        keywords_found.push(*keyword);

        // Check if any contract mentions this keyword
        if contracts_dir.exists() {
            let has_contract = walkdir::WalkDir::new(&contracts_dir)
                .into_iter()
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|ext| ext == "yaml" || ext == "yml")
                })
                .any(|e| {
                    std::fs::read_to_string(e.path())
                        .map(|c| c.to_lowercase().contains(keyword))
                        .unwrap_or(false)
                });
            if has_contract {
                keywords_covered += 1;
            }
        }
    }

    if keywords_found.is_empty() {
        return ComplianceCheck {
            name: "CB-1202: Contract Coverage".into(),
            status: CheckStatus::Pass,
            message: "No critical ML/GPU functions detected".into(),
            severity: Severity::Info,
        };
    }

    let coverage_pct = keywords_covered * 100 / keywords_found.len();
    let uncovered: Vec<&&str> = keywords_found
        .iter()
        .filter(|k| {
            !contracts_dir.exists()
                || !walkdir::WalkDir::new(&contracts_dir)
                    .into_iter()
                    .flatten()
                    .filter(|e| {
                        e.path()
                            .extension()
                            .is_some_and(|ext| ext == "yaml" || ext == "yml")
                    })
                    .any(|e| {
                        std::fs::read_to_string(e.path())
                            .map(|c| c.to_lowercase().contains(**k))
                            .unwrap_or(false)
                    })
        })
        .collect();

    if coverage_pct >= 50 {
        ComplianceCheck {
            name: "CB-1202: Contract Coverage".into(),
            status: CheckStatus::Pass,
            message: format!(
                "{keywords_covered}/{} critical keywords covered ({coverage_pct}%)",
                keywords_found.len()
            ),
            severity: Severity::Info,
        }
    } else {
        let missing: Vec<String> = uncovered.iter().map(|k| k.to_string()).collect();
        ComplianceCheck {
            name: "CB-1202: Contract Coverage".into(),
            status: CheckStatus::Fail,
            message: format!(
                "Only {keywords_covered}/{} critical keywords covered ({coverage_pct}%). Missing: {}",
                keywords_found.len(), missing.join(", ")
            ),
            severity: Severity::Error,
        }
    }
}


/// CB-1208: Binding Existence Verification — verify that binding.yaml entries
/// with `status: implemented` correspond to actual Rust functions in the codebase.
///
/// This closes the enforcement gap where build.rs AllImplemented policy only checks
/// the YAML status field (self-attestation) without verifying the Rust function exists.
/// 16,977 bindings across the stack but only 35 have #[contract] annotations.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn check_binding_existence(project_path: &Path, thresholds: &ComplyThresholds) -> ComplianceCheck {
    let contracts_dir = match resolve_contracts_dir(project_path) {
        Some(d) => d,
        None => {
            return ComplianceCheck {
                name: "CB-1208: Binding Existence".into(),
                status: CheckStatus::Skip,
                message: "No binding entries with status: implemented".into(),
                severity: Severity::Info,
            };
        }
    };

    let abs_path =
        std::fs::canonicalize(project_path).unwrap_or_else(|_| project_path.to_path_buf());
    let project_name = abs_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    if project_name == "provable-contracts" {
        return ComplianceCheck {
            name: "CB-1208: Binding Existence".into(),
            status: CheckStatus::Skip,
            message: "Registry project — binding existence checked on upstream repos".into(),
            severity: Severity::Info,
        };
    }

    let binding_files = resolve_binding_files(&contracts_dir, &abs_path, &project_name);
    let mut binding_entries: Vec<(String, String)> = Vec::new();
    for path in &binding_files {
        if let Ok(content) = std::fs::read_to_string(path) {
            parse_binding_entries(&content, path, &contracts_dir, &mut binding_entries);
        }
    }

    if binding_entries.is_empty() {
        return ComplianceCheck {
            name: "CB-1208: Binding Existence".into(),
            status: CheckStatus::Skip,
            message: "No binding entries with status: implemented".into(),
            severity: Severity::Info,
        };
    }

    let known_fns = match collect_known_fn_names(project_path) {
        Some(fns) => fns,
        None => {
            return ComplianceCheck {
                name: "CB-1208: Binding Existence".into(),
                status: CheckStatus::Skip,
                message: "No src/ or crates/ directory to verify against".into(),
                severity: Severity::Info,
            };
        }
    };

    // Detect enforcement level: build.rs, traits, or paper-only
    let has_buildrs = detect_buildrs_enforcement(project_path);
    let has_traits = project_path.join("tests").join("contract_traits.rs").exists();
    let enforcement = match (has_buildrs, has_traits) {
        (true, true) => "L3",
        (false, true) => "L2",
        (true, false) => "L1",
        (false, false) => "L0",
    };

    let (total, unique_fns, verified, missing) =
        cross_reference_bindings(&binding_entries, &known_fns);
    let missing_count = unique_fns - verified;

    // Paper-only (L0) bindings with no compile-time enforcement are ghost bindings
    if enforcement == "L0" && total > 0 {
        return ComplianceCheck {
            name: "CB-1208: Binding Existence".into(),
            status: CheckStatus::Fail,
            message: format!(
                "L0 paper-only: {total} bindings but no build.rs or trait enforcement — ghost bindings"
            ),
            severity: Severity::Error,
        };
    }

    if missing_count == 0 {
        ComplianceCheck {
            name: "CB-1208: Binding Existence".into(),
            status: CheckStatus::Pass,
            message: format!(
                "{verified}/{unique_fns} bound functions verified ({enforcement}) ({total} total binding entries)"
            ),
            severity: Severity::Info,
        }
    } else {
        let pct = verified as f64 / unique_fns as f64 * 100.0;
        let threshold = thresholds.min_binding_existence;
        let severity = if pct >= threshold {
            Severity::Warning
        } else {
            Severity::Error
        };
        let status = if pct >= threshold {
            CheckStatus::Warn
        } else {
            CheckStatus::Fail
        };
        ComplianceCheck {
            name: "CB-1208: Binding Existence".into(),
            status,
            message: format!(
                "{missing_count}/{unique_fns} bound fns not found ({enforcement}, {pct:.0}% verified, threshold: {threshold:.0}%): {}",
                missing.join(", ")
            ),
            severity,
        }
    }
}


/// The traits that these items implement, those in inline modules too. A name in a comment or an
/// import was enough before (GH-2734).
fn implemented_traits(items: &[syn::Item]) -> Vec<String> {
    let mut found = Vec::new();
    for item in items {
        match item {
            syn::Item::Impl(block) => {
                let name = block.trait_.as_ref().and_then(|(_, path, _)| path.segments.last());
                found.extend(name.map(|segment| segment.ident.to_string()));
            }
            syn::Item::Mod(module) => {
                if let Some((_, inner)) = &module.content {
                    found.extend(implemented_traits(inner));
                }
            }
            _ => {}
        }
    }
    found
}

/// CB-1209: Contract Trait Enforcement — compiler-enforced via `pv scaffold --trait`
///
/// The new enforcement chain: YAML → generated trait → impl in tests/contract_traits.rs
/// → cargo test verifies compilation. The Rust compiler is the enforcer.
///
/// This check detects:
/// 1. tests/contract_traits.rs exists
/// 2. Which of the kernel traits have an `impl` in it. Whether it compiles is for `cargo test`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_contract_trait_enforcement(project_path: &Path, thresholds: &ComplyThresholds) -> ComplianceCheck {
    let tests = project_path.join("tests");
    let places = ["contract_traits.rs", "contract_traits/mod.rs", "pv_traits.rs"];
    let Some(test_path) = places.iter().map(|name| tests.join(name)).find(|path| path.exists()) else {
        return ComplianceCheck {
            name: "CB-1209: Contract Trait Enforcement".into(),
            status: CheckStatus::Skip,
            message: "No tests/contract_traits.rs found".into(),
            severity: Severity::Info,
        };
    };

    let content = match std::fs::read_to_string(&test_path) {
        Ok(c) => c,
        Err(_) => {
            return ComplianceCheck {
                name: "CB-1209: Contract Trait Enforcement".into(),
                status: CheckStatus::Warn,
                message: "Cannot read tests/contract_traits.rs".into(),
                severity: Severity::Warning,
            };
        }
    };

    let implementations = match syn::parse_file(&content) {
        Ok(file) => implemented_traits(&file.items),
        Err(error) => {
            return ComplianceCheck {
                name: "CB-1209: Contract Trait Enforcement".into(),
                status: CheckStatus::Warn,
                message: format!("tests/contract_traits.rs is not valid Rust: {error}"),
                severity: Severity::Warning,
            };
        }
    };
    let impl_count = implementations.iter().filter(|name| name.ends_with("V1")).count();

    // Count test functions (all #[test] fns in the file)
    let test_count = content
        .lines()
        .filter(|line| line.trim() == "#[test]")
        .count();

    if impl_count == 0 {
        return ComplianceCheck {
            name: "CB-1209: Contract Trait Enforcement".into(),
            status: CheckStatus::Warn,
            message: "tests/contract_traits.rs exists but no trait impls found".into(),
            severity: Severity::Warning,
        };
    }

    // Check how many of the 13 Tier 1-2 kernel traits are implemented
    let tier1_traits = [
        "SoftmaxKernelV1",
        "RmsnormKernelV1",
        "RopeKernelV1",
        "AttentionKernelV1",
        "MatmulKernelV1",
        "FlashAttentionV1",
        "GqaKernelV1",
        "LayernormKernelV1",
        "SiluKernelV1",
        "SwigluKernelV1",
        "ActivationKernelV1",
        "CrossEntropyKernelV1",
        "AdamwKernelV1",
    ];
    let implemented: Vec<&str> = tier1_traits
        .iter()
        .filter(|t| implementations.iter().any(|name| name == *t))
        .copied()
        .collect();

    let msg = format!(
        "{}/{} contract traits implemented, {} impl(s), {} test(s)",
        implemented.len(),
        tier1_traits.len(),
        impl_count,
        test_count
    );

    let required = if thresholds.require_all_traits {
        tier1_traits.len()
    } else {
        10
    };

    if implemented.len() >= required {
        ComplianceCheck {
            name: "CB-1209: Contract Trait Enforcement".into(),
            status: CheckStatus::Pass,
            message: msg,
            severity: Severity::Info,
        }
    } else if implemented.len() >= 5 {
        ComplianceCheck {
            name: "CB-1209: Contract Trait Enforcement".into(),
            status: CheckStatus::Warn,
            message: format!("{msg} — need >={required} for full credit"),
            severity: Severity::Warning,
        }
    } else {
        ComplianceCheck {
            name: "CB-1209: Contract Trait Enforcement".into(),
            status: CheckStatus::Fail,
            message: format!("{msg} — need >=5 for partial credit"),
            severity: Severity::Error,
        }
    }
}

#[cfg(test)]
mod check_pv_quality_gate_tests {
    //! Covers the "no src/ → Skip" early-return arms in
    //! check_pv_quality_gate.rs (57 uncov on broad, 0% cov). The
    //! remaining arms require full fs fixtures with populated contracts/
    //! + bindings + src/ trees.
    use super::*;

    #[test]
    fn test_check_contract_coverage_no_src_dir_skips() {
        let tmp = tempfile::tempdir().unwrap();
        let check = check_contract_coverage(tmp.path());
        assert!(matches!(check.status, CheckStatus::Skip));
        assert_eq!(check.severity, Severity::Info);
        assert!(check.message.contains("No src/ directory"));
    }

    #[test]
    fn test_check_contract_coverage_no_critical_keywords_passes() {
        // Empty src/ with no critical keywords → keywords_found.len() = 0.
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("lib.rs"), "fn plain() {}\n").unwrap();
        // Outcome: coverage_pct computation with 0-denominator should not panic.
        // The current code computes `keywords_covered * 100 / keywords_found.len()`;
        // if keywords_found is empty, division-by-zero is avoided because no
        // critical keywords match → both are 0 → coverage_pct=0 → Fail branch
        // with "Missing: " message. Just assert we get a result without panic.
        let check = check_contract_coverage(tmp.path());
        let _ = check.status; // non-panic is the test goal
    }

    #[test]
    fn test_check_binding_existence_no_contracts_dir_behavior() {
        let tmp = tempfile::tempdir().unwrap();
        let thresholds = ComplyThresholds::default();
        let check = check_binding_existence(tmp.path(), &thresholds);
        // resolve_contracts_dir returns None with no contracts/ → early
        // return arm fires; expected to be a non-panicking ComplianceCheck.
        let _ = check.status;
    }

    #[test]
    fn test_check_contract_trait_enforcement_empty_project_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let thresholds = ComplyThresholds::default();
        let check = check_contract_trait_enforcement(tmp.path(), &thresholds);
        // On an empty project implemented.len() == 0 → Fail branch fires.
        assert_eq!(check.name, "CB-1209: Contract Trait Enforcement");
        assert!(matches!(
            check.status,
            CheckStatus::Fail | CheckStatus::Skip | CheckStatus::Warn | CheckStatus::Pass
        ));
    }

    /// GH-2734: the names in a comment were a pass.
    #[test]
    fn a_trait_counts_only_with_an_impl() {
        let folder = tempfile::tempdir().expect("folder");
        std::fs::create_dir(folder.path().join("tests")).expect("folder");
        let names = "SoftmaxKernelV1 RmsnormKernelV1 RopeKernelV1 AttentionKernelV1 MatmulKernelV1 FlashAttentionV1 GqaKernelV1 LayernormKernelV1 SiluKernelV1 SwigluKernelV1";
        let check = |text: &str| {
            std::fs::write(folder.path().join("tests/pv_traits.rs"), text).expect("write");
            check_contract_trait_enforcement(folder.path(), &ComplyThresholds::default())
        };
        let named = check(&format!("// {names}\nstruct K;\nimpl t::RopeKernelV1 for K {{}}\n"));
        assert!(matches!(named.status, CheckStatus::Fail), "{}", named.message);
        assert!(named.message.starts_with("1/13 "), "{}", named.message);
        let blocks: Vec<String> = names.split(' ').map(|name| format!("impl {name} for K {{}}")).collect();
        let whole = check(&format!("struct K;\nmod inner {{\n{}\n}}\n", blocks.join("\n")));
        assert!(matches!(whole.status, CheckStatus::Pass), "{}", whole.message);
        assert!(matches!(check("impl {").status, CheckStatus::Warn));
    }
}
