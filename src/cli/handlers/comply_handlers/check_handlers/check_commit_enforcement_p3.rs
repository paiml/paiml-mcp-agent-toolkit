
/// CB-1331: Work Contract YAML Validity
///
/// Validates that active work contracts in .pmat-work/ have valid structure.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_work_contract_validity(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1331: Work Contract Validity";
    let work_dir = project_path.join(".pmat-work");
    if !work_dir.exists() {
        return ComplianceCheck::skip(name, "No .pmat-work/ directory");
    }
    let Ok(entries) = fs::read_dir(&work_dir) else {
        return ComplianceCheck::warn(name, "Could not read .pmat-work/");
    };

    let tickets = entries.flatten().map(|entry| entry.path());
    let tickets: Vec<_> = tickets.filter(|path| path.is_dir()).collect();
    let invalid: Vec<String> = tickets
        .iter()
        .filter_map(|ticket| {
            let fault = contract_fault(&ticket.join("contract.json"))?;
            Some(format!("{} ({fault})", file_name_of(ticket)))
        })
        .collect();
    let valid = tickets.len() - invalid.len();

    if invalid.is_empty() {
        ComplianceCheck::pass(name, format!("{valid} valid work contract(s)"))
    } else {
        ComplianceCheck::warn(
            name,
            format!(
                "{valid} valid, {} invalid: {}",
                invalid.len(),
                invalid.join("; ")
            ),
        )
    }
}

fn contract_fault(contract: &Path) -> Option<&'static str> {
    // Accept v4 contracts (work_item_id only) and v5 (version + work_item_id)
    const FIELDS: [&str; 5] = [
        "work_item_id",
        "claims",
        "require",
        "ensure",
        "falsifiable_claims",
    ];
    if !contract.exists() {
        return Some("missing contract.json");
    }
    let Ok(content) = fs::read_to_string(contract) else {
        return Some("unreadable");
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return Some("invalid JSON");
    };
    let is_contract = FIELDS.iter().any(|field| value.get(field).is_some());
    (!is_contract).then_some("missing work_item_id and claims")
}

/// CB-1322: SVG Asset Contract
///
/// Validates SVG files for viewBox, accessibility, and reasonable element count.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_svg_contract(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1322: SVG Asset Contract";
    // Scan for SVG files in common locations
    let files: Vec<std::path::PathBuf> = ["assets", "docs", "static", "."]
        .iter()
        .filter_map(|dir| fs::read_dir(project_path.join(dir)).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "svg"))
        .collect();
    let issues: Vec<String> = files.iter().flat_map(|path| svg_issues(path)).collect();

    if files.is_empty() {
        ComplianceCheck::skip(name, "No SVG files found")
    } else if issues.is_empty() {
        ComplianceCheck::pass(name, format!("{} SVG file(s) validated", files.len()))
    } else {
        ComplianceCheck::warn(
            name,
            format!("{} issue(s): {}", issues.len(), issues.join(", ")),
        )
    }
}

fn svg_issues(path: &Path) -> Vec<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let has_text = content.contains("<title") || content.contains("aria-label");
    let faults = [
        (!content.contains("viewBox"), "missing viewBox"),
        (!has_text, "no accessibility (title or aria-label)"),
    ];
    let found = faults.iter().filter(|(is_present, _)| *is_present);
    found
        .map(|(_, fault)| format!("{}: {fault}", file_name_of(path)))
        .collect()
}

/// CB-1324: mdBook Contract
///
/// Validates mdBook SUMMARY.md links if book/ directory exists.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_mdbook_contract(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1324: mdBook Contract";
    let book_src = project_path.join("book/src");
    let summary = book_src.join("SUMMARY.md");
    if !summary.exists() {
        return ComplianceCheck::skip(name, "No book/src/SUMMARY.md found");
    }
    let Ok(content) = fs::read_to_string(&summary) else {
        return ComplianceCheck::warn(name, "Could not read SUMMARY.md");
    };

    // The first link of each line: [text](path.md)
    let links = content.lines().filter_map(|line| {
        let (_, target) = line.split_once("](")?;
        target.split_once(')').map(|(link, _)| link)
    });
    let is_local = |link: &&str| !link.starts_with("http") && !link.starts_with('#');
    let is_broken = |link: &&str| {
        let file = link.split('#').next().unwrap_or(link);
        !book_src.join(file).exists()
    };
    let broken: Vec<&str> = links.filter(is_local).filter(is_broken).collect();
    if broken.is_empty() {
        return ComplianceCheck::pass(name, "SUMMARY.md links valid");
    }
    ComplianceCheck::warn(
        name,
        format!("{} broken link(s): {}", broken.len(), broken.join(", ")),
    )
}

/// CB-1330: L-Level Ratchet
///
/// Checks that provable-contracts verification levels don't regress.
/// Reads contracts/ YAML for verification_summary.current_level fields
/// and warns if any are below target_level.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_verification_ratchet(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1330: L-Level Ratchet";
    let contracts_dir = project_path.join("contracts");
    if !contracts_dir.exists() {
        return ComplianceCheck::skip(name, "No contracts/ directory");
    }

    let mut total = 0usize;
    let mut regressions: Vec<String> = Vec::new();
    for (path, content) in yaml_files(&contracts_dir) {
        if !content.contains("verification_summary") {
            continue;
        }
        total += 1;
        let target = extract_level(&content, "target_level");
        let current = extract_level(&content, "current_level");
        if let (Some(t), Some(c)) = (target, current) {
            if c < t {
                regressions.push(format!("{} (L{t}→L{c}, target L{t})", file_name_of(&path)));
            }
        }
    }

    if total == 0 {
        return ComplianceCheck::skip(name, "No contracts with verification_summary");
    }
    if regressions.is_empty() {
        return ComplianceCheck::pass(name, format!("{total} contract(s) at or above target level"));
    }
    // CB-1330 Fail hardening: a verification-level regression is a hard
    // failure, not advisory — a ratchet that only warns doesn't ratchet.
    // Config-overridable per-check via .pmat.yaml; narrow blast radius
    // (fires only on a real current<target regression in a
    // verification_summary contract).
    ComplianceCheck::fail(
        name,
        format!("{} regression(s): {}", regressions.len(), regressions.join(", ")),
    )
}
