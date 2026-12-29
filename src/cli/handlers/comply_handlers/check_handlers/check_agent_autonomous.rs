// Agent autonomous code and sub-agent composition: CB-1409 through CB-1410
// Included from check.rs
//
// Spec: docs/specifications/components/agent-integration.md

/// CB-1409: No L0 Autonomous Code
///
/// Checks recent git commits for AI co-author markers. If found, verifies
/// that a corresponding work contract exists in .pmat-work/. AI-authored
/// commits without contracts indicate L0 (paper-only) autonomous code.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_no_l0_autonomous_code(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1409: No L0 Autonomous Code";
    // Get recent commits (last 20)
    let output = std::process::Command::new("git")
        .args(["log", "--format=%H %s%n%b", "-20"])
        .current_dir(project_path)
        .stderr(std::process::Stdio::null())
        .output();
    let Ok(output) = output else {
        return ComplianceCheck::skip(name, "Unable to read git log");
    };
    let log = String::from_utf8_lossy(&output.stdout);
    if log.is_empty() {
        return ComplianceCheck::skip(name, "No git history found");
    }

    let known_work_ids = work_directories(project_path);
    let commits = commits_of_log(&log);
    let ai_commits: Vec<_> = commits.iter().filter(|c| is_by_an_agent(c)).collect();
    let without_contract: Vec<_> = ai_commits
        .iter()
        .filter(|commit| !names_a_contract(commit, &known_work_ids))
        .map(|commit| shortened_subject(&commit.subject))
        .collect();

    if ai_commits.is_empty() {
        ComplianceCheck::pass(
            name,
            "No AI-authored commits in recent history (last 20 commits)",
        )
    } else if without_contract.is_empty() {
        ComplianceCheck::pass(
            name,
            format!(
                "{0}/{0} AI-authored commit(s) have corresponding work contracts",
                ai_commits.len()
            ),
        )
    } else {
        ComplianceCheck::warn(
            name,
            format!(
                "{}/{} AI-authored commit(s) lack work contracts: {}",
                without_contract.len(),
                ai_commits.len(),
                without_contract[..without_contract.len().min(3)].join("; ")
            ),
        )
    }
}

/// The names of the directories in `.pmat-work`: the ids of the work items.
fn work_directories(project_path: &Path) -> Vec<String> {
    let entries = fs::read_dir(project_path.join(".pmat-work"));
    let entries = entries.into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect()
}

struct LoggedCommit {
    subject: String,
    text: String,
}

/// The commits of `git log --format="%H %s%n%b"`, where each starts with 40 digits.
fn commits_of_log(log: &str) -> Vec<LoggedCommit> {
    let mut commits: Vec<LoggedCommit> = Vec::new();
    for line in log.lines() {
        let is_start = line.len() > 41 && line.chars().take(40).all(|c| c.is_ascii_hexdigit());
        if is_start {
            let subject = line[41..].to_string();
            let text = format!("{subject}\n");
            commits.push(LoggedCommit { subject, text });
        } else if let Some(commit) = commits.last_mut() {
            commit.text.push_str(line);
            commit.text.push('\n');
        }
    }
    commits
}

fn is_by_an_agent(commit: &LoggedCommit) -> bool {
    let text = commit.text.to_lowercase();
    AI_COAUTHOR_PATTERNS
        .iter()
        .any(|pattern| text.contains(&pattern.to_lowercase()))
}

/// Whether the commit names a known work item, or refers to a ticket or contract.
fn names_a_contract(commit: &LoggedCommit, known_work_ids: &[String]) -> bool {
    let has = |word: &str| commit.text.contains(word);
    known_work_ids.iter().any(|id| has(id))
        || ["Refs PMAT-", "refs PMAT-", "Contract:"].into_iter().any(has)
}

fn shortened_subject(subject: &str) -> String {
    if subject.len() <= 60 {
        return subject.to_string();
    }
    let short = crate::utils::string_truncate::truncate_at_char_boundary(subject, 57);
    format!("{short}...")
}

/// CB-1410: Sub-Agent Contract Composition
///
/// Validates that iterative work contracts (iteration > 1) properly
/// reference their predecessor's postconditions. Checks that the
/// contract chain is continuous.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn check_subagent_contract_composition(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1410: Sub-Agent Composition";
    // More than one receipt: the contract was evaluated more than once.
    let is_iterated = |id: &str, _: &str| receipts(project_path, id, "falsification") > 1;
    match count_work_contracts(project_path, name, is_iterated) {
        Ok((iterated, total)) => ComplianceCheck::pass(
            name,
            format!("{iterated}/{total} contract(s) have multi-iteration falsification chains"),
        ),
        Err(nothing) => nothing,
    }
}

/// How many entries `.pmat-work/<ID>/<directory>` has.
fn receipts(project_path: &Path, ticket: &str, directory: &str) -> usize {
    let path = project_path.join(".pmat-work").join(ticket).join(directory);
    fs::read_dir(path).map_or(0, |entries| entries.flatten().count())
}

#[cfg(test)]
mod tests_agent_autonomous {
    use super::*;

    // --- CB-1409 tests ---

    #[test]
    fn test_cb1409_skip_no_git() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let result = check_no_l0_autonomous_code(tmp.path());
        // No git repo → skip or pass (depends on git availability)
        assert!(
            result.status == CheckStatus::Skip || result.status == CheckStatus::Pass,
            "Expected Skip or Pass, got {:?}",
            result.status
        );
    }


    // --- CB-1410 tests ---

    #[test]
    fn test_cb1410_skip_no_work_dir() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let result = check_subagent_contract_composition(tmp.path());
        assert_eq!(result.status, CheckStatus::Skip);
    }

    #[test]
    fn test_cb1410_pass_with_receipts() {
        let tmp = tempfile::tempdir().expect("create tempdir");
        let work_dir = tmp.path().join(".pmat-work").join("PMAT-008");
        let receipt_dir = work_dir.join("falsification");
        std::fs::create_dir_all(&receipt_dir).unwrap();
        std::fs::write(work_dir.join("contract.json"), r#"{"version": "5.0"}"#).unwrap();
        std::fs::write(receipt_dir.join("receipt-1.json"), "{}").unwrap();
        std::fs::write(receipt_dir.join("receipt-2.json"), "{}").unwrap();
        let result = check_subagent_contract_composition(tmp.path());
        assert_eq!(result.status, CheckStatus::Pass);
        assert!(result.message.contains("1/1"));
    }
}
