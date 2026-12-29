
/// Get staged files from git diff --cached --name-only.
/// Returns relative file paths. Falls back to empty vec if git not available.
fn get_staged_files(project_path: &Path) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(project_path)
        .output();

    match output {
        Ok(o) if o.status.success() => {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect()
        }
        _ => Vec::new(),
    }
}

/// CB-1351: Binding Index Freshness
///
/// Checks that `.pmat/binding-index.json` exists and is not stale.
/// Staleness: >7 days = warning, >30 days = error.
/// Freshness is essential for O(1) differential obligation checks.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_binding_index_freshness(project_path: &Path) -> ComplianceCheck {
    let idx_path = project_path.join(".pmat/binding-index.json");
    let alt_path = project_path.join("contracts/binding-index.json");

    let path = if idx_path.exists() {
        idx_path
    } else if alt_path.exists() {
        alt_path
    } else {
        return ComplianceCheck {
            name: "CB-1351: Binding Index Freshness".into(),
            status: CheckStatus::Skip,
            message: "No binding-index.json found".into(),
            severity: Severity::Info,
        };
    };

    let metadata = match fs::metadata(&path) {
        Ok(m) => m,
        Err(_) => {
            return ComplianceCheck {
                name: "CB-1351: Binding Index Freshness".into(),
                status: CheckStatus::Warn,
                message: "Could not read binding-index.json metadata".into(),
                severity: Severity::Warning,
            };
        }
    };

    let modified = match metadata.modified() {
        Ok(t) => t,
        Err(_) => {
            return ComplianceCheck {
                name: "CB-1351: Binding Index Freshness".into(),
                status: CheckStatus::Warn,
                message: "Could not determine binding-index.json age".into(),
                severity: Severity::Warning,
            };
        }
    };

    let age = std::time::SystemTime::now()
        .duration_since(modified)
        .unwrap_or_default();
    let days = age.as_secs() / 86400;

    if days > 30 {
        ComplianceCheck {
            name: "CB-1351: Binding Index Freshness".into(),
            status: CheckStatus::Fail,
            message: format!(
                "binding-index.json is {} days old (>30 days, run pmat comply refresh-bindings)",
                days
            ),
            severity: Severity::Error,
        }
    } else if days > 7 {
        ComplianceCheck {
            name: "CB-1351: Binding Index Freshness".into(),
            status: CheckStatus::Warn,
            message: format!(
                "binding-index.json is {} days old (>7 days, consider refreshing)",
                days
            ),
            severity: Severity::Warning,
        }
    } else {
        ComplianceCheck {
            name: "CB-1351: Binding Index Freshness".into(),
            status: CheckStatus::Pass,
            message: format!("binding-index.json fresh ({} day(s) old)", days),
            severity: Severity::Info,
        }
    }
}

/// CB-1352: Assume-Guarantee Chain Validation
///
/// When multiple work items touch overlapping code, one commit can break
/// another's assumptions. Scans active work contracts for `assumes` and
/// `guarantees` fields, builds a dependency DAG, and checks if staged
/// changes would break any guarantee that another work item assumes.
///
/// Spec: Phase 5 of commit-level-contract-enforcement.md
/// Basis: Pacti (ACM TCPS 2025); Dewes & Dimitrova (AAAI 2025)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_assume_guarantee_chains(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1352: Assume-Guarantee Chains";
    let contracts = match assume_guarantee_contracts(project_path) {
        Ok(contracts) => contracts,
        Err(reason) => return ComplianceCheck::skip(name, reason),
    };
    if contracts.is_empty() {
        return ComplianceCheck::pass(name, "No work contracts with assume-guarantee declarations");
    }

    let staged = get_staged_files(project_path);
    if staged.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!("{} A/G contract(s), no staged files", contracts.len()),
        );
    }

    // For each contract with a staged file: another contract may assume what it guarantees.
    let is_staged = |file: &String| staged.iter().any(|s| s.contains(file) || file.contains(s));
    let touched = contracts.iter().filter(|c| c.files.iter().any(is_staged));
    let broken: Vec<String> = touched.flat_map(|c| assumed_by(c, &contracts)).collect();

    if broken.is_empty() {
        ComplianceCheck::pass(
            name,
            format!(
                "{} A/G contract(s), no broken chains for {} staged file(s)",
                contracts.len(),
                staged.len()
            ),
        )
    } else {
        ComplianceCheck::warn(
            name,
            format!("{} broken chain(s): {}", broken.len(), broken.join("; ")),
        )
    }
}

/// One line for each other contract that assumes a guarantee of `contract`.
fn assumed_by(contract: &AgContract, all: &[AgContract]) -> Vec<String> {
    let mut found = Vec::new();
    for guarantee in &contract.guarantees {
        let others = all.iter().filter(|other| other.id != contract.id);
        let dependents = others.filter(|other| other.assumes.contains(guarantee));
        found.extend(dependents.map(|other| {
            format!(
                "{} guarantees '{guarantee}' assumed by {}",
                contract.id, other.id
            )
        }));
    }
    found
}

/// The work contracts that assume or guarantee something, or why none can be read.
fn assume_guarantee_contracts(project_path: &Path) -> Result<Vec<AgContract>, &'static str> {
    let work_dir = project_path.join(".pmat-work");
    if !work_dir.exists() {
        return Err("No .pmat-work/ directory");
    }
    let entries = fs::read_dir(&work_dir).map_err(|_| "Could not read .pmat-work/")?;
    let contracts = entries
        .flatten()
        .filter_map(|entry| AgContract::of_ticket(&entry.path()));
    Ok(contracts
        .filter(|c| !c.assumes.is_empty() || !c.guarantees.is_empty())
        .collect())
}

impl AgContract {
    fn of_ticket(ticket: &Path) -> Option<Self> {
        let content = fs::read_to_string(ticket.join("contract.json")).ok()?;
        let v: serde_json::Value = serde_json::from_str(&content).ok()?;
        let id = v.get("work_item_id").and_then(|w| w.as_str());
        let mut files = extract_string_array(&v, "files");
        files.extend(extract_string_array(&v, "touched_files"));
        Some(Self {
            id: id.map_or_else(|| file_name_of(ticket), str::to_string),
            assumes: extract_string_array(&v, "assumes"),
            guarantees: extract_string_array(&v, "guarantees"),
            files,
        })
    }
}

/// Internal struct for assume-guarantee contract parsing.
struct AgContract {
    id: String,
    assumes: Vec<String>,
    guarantees: Vec<String>,
    files: Vec<String>,
}

/// Extract a JSON array of strings from a field.
fn extract_string_array(v: &serde_json::Value, field: &str) -> Vec<String> {
    v.get(field)
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// CB-1353: Assume-Guarantee Cycle Detection
///
/// The work contract dependency DAG (assumes → guarantees) must be acyclic.
/// Cycles create circular proof obligations that can never be resolved.
/// Uses DFS-based cycle detection on the assumes→guarantees graph.
///
/// Basis: Dardik & Kang (2025) compositional inductive invariant inference
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_ag_cycle_detection(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1353: A/G Cycle Detection";
    let contracts = match assume_guarantee_contracts(project_path) {
        Ok(contracts) => contracts,
        Err(reason) => return ComplianceCheck::skip(name, reason),
    };
    if contracts.is_empty() {
        return ComplianceCheck::pass(name, "No assume-guarantee relationships to check");
    }

    let owner_of: std::collections::HashMap<&str, &str> = contracts
        .iter()
        .flat_map(|c| c.guarantees.iter().map(|g| (g.as_str(), c.id.as_str())))
        .collect();
    // Build adjacency: item → [items it depends on]
    let mut adj: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for contract in &contracts {
        let owners = contract.assumes.iter().filter_map(|a| owner_of.get(a.as_str()));
        for owner in owners.filter(|owner| **owner != contract.id) {
            let depends_on = adj.entry(contract.id.clone()).or_default();
            depends_on.push(owner.to_string());
        }
    }

    // DFS cycle detection
    let mut visited: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut in_stack: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut cycles: Vec<String> = Vec::new();
    for node in adj.keys() {
        if !visited.contains(node) {
            dfs_cycle_check(node, &adj, &mut visited, &mut in_stack, &mut cycles);
        }
    }

    if cycles.is_empty() {
        ComplianceCheck::pass(
            name,
            format!("{} A/G relationship(s), DAG is acyclic", owner_of.len()),
        )
    } else {
        ComplianceCheck::fail(name, format!("Cycle(s) in A/G DAG: {}", cycles.join(", ")))
    }
}

/// DFS cycle detection helper.
fn dfs_cycle_check(
    node: &str,
    adj: &std::collections::HashMap<String, Vec<String>>,
    visited: &mut std::collections::HashSet<String>,
    in_stack: &mut std::collections::HashSet<String>,
    cycles: &mut Vec<String>,
) {
    visited.insert(node.to_string());
    in_stack.insert(node.to_string());

    if let Some(neighbors) = adj.get(node) {
        for neighbor in neighbors {
            if !visited.contains(neighbor.as_str()) {
                dfs_cycle_check(neighbor, adj, visited, in_stack, cycles);
            } else if in_stack.contains(neighbor.as_str()) {
                cycles.push(format!("{} → {}", node, neighbor));
            }
        }
    }

    in_stack.remove(node);
}
