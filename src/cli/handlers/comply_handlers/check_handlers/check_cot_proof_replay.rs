// CB-1644 — Agent run replayable. Validates `.pmat-work/<ID>/agent-runs/*.json`
// entries carry the replay schema (`prompt_sha`, `tool_calls`, `commit_sha`).
// Included from `check_cot_proof.rs` — do NOT add `use` imports or `#!` attributes here.

// ─── CB-164x check implementations (all active, skip-if-absent) ──────────────

/// CB-1644 (L1): Replayability hinges on three fields per recorded agent run:
///   - `prompt_sha` — content hash of the prompt that produced the run
///   - `tool_calls` — ordered trace of tool invocations (array)
///   - `commit_sha` — git commit the run was anchored against
///
/// We scan `.pmat-work/<ID>/agent-runs/*.json`. Entries missing any required
/// field are reported. The check skips cleanly when no `agent-runs/` folder
/// exists for any ticket — Component 10's writer hasn't emitted traces yet.
pub(crate) fn check_agent_run_replayable(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1644: Agent Run Replayable";
    let work_dir = project_path.join(".pmat-work");
    if !work_dir.exists() {
        return ComplianceCheck::skip(
            name,
            "No `.pmat-work/` directory — agent run writer hasn't executed yet",
        );
    }
    let Ok(entries) = std::fs::read_dir(&work_dir) else {
        return ComplianceCheck::skip(
            name,
            "`.pmat-work/` unreadable — agent run writer hasn't executed yet",
        );
    };

    let tickets = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|id| !id.starts_with('.') && id != "ledger");
    let runs: Vec<(String, std::path::PathBuf)> = tickets
        .flat_map(|ticket| {
            let runs = std::fs::read_dir(work_dir.join(&ticket).join("agent-runs"));
            let paths = runs.into_iter().flatten().flatten().map(|run| run.path());
            let json = paths.filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "json"));
            json.map(move |path| {
                let run = path.file_stem().unwrap_or_default().to_string_lossy();
                (format!("{ticket}:{run}"), path.clone())
            })
        })
        .collect();
    if runs.is_empty() {
        return ComplianceCheck::skip(
            name,
            "No `.pmat-work/<ID>/agent-runs/*.json` files — Component 10 writer hasn't emitted runs yet",
        );
    }

    let mut malformed: Vec<String> = Vec::new();
    let mut incomplete: Vec<String> = Vec::new();
    for (run, path) in &runs {
        match gap_in_run(path) {
            Ok(None) => {}
            Ok(Some(gap)) => incomplete.push(format!("{run} {gap}")),
            Err(fault) => malformed.push(format!("{run}{fault}")),
        }
    }

    if malformed.is_empty() && incomplete.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{} agent run(s) carry prompt_sha/tool_calls/commit_sha",
                runs.len()
            ),
        );
    }
    let mut msg = String::new();
    if !malformed.is_empty() {
        msg.push_str(&format!(
            "{} unreadable run(s): {}\n",
            malformed.len(),
            malformed.join(", ")
        ));
    }
    if !incomplete.is_empty() {
        msg.push_str(&format!(
            "{} run(s) incomplete:\n  {}",
            incomplete.len(),
            incomplete.join("\n  ")
        ));
    }
    ComplianceCheck::fail(name, msg)
}

/// What a recorded run lacks to be replayed, or why it cannot be read.
fn gap_in_run(path: &Path) -> Result<Option<String>, &'static str> {
    let bytes = std::fs::read(path).map_err(|_| "")?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "")?;
    let run = value.as_object().ok_or(" (not an object)")?;

    let is_absent = |field: &&str| run.get(*field).is_none_or(|v| v.is_null());
    let missing: Vec<&str> = ["prompt_sha", "tool_calls", "commit_sha"]
        .into_iter()
        .filter(is_absent)
        .collect();
    if !missing.is_empty() {
        return Ok(Some(format!("missing {}", missing.join(", "))));
    }
    // `tool_calls` must specifically be an array, not any non-null shape
    let is_array = run.get("tool_calls").is_some_and(|v| v.is_array());
    Ok((!is_array).then(|| "tool_calls is not an array".to_string()))
}
