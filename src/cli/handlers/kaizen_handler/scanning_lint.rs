// Kaizen scanning: clippy and rustfmt scanners
// Included from scanning.rs — no `use` imports, shares parent scope.

/// Scan for clippy warnings using JSON output. A project clippy cannot check is an error.
pub(crate) fn scan_clippy(path: &Path, tools: Tools) -> Result<Vec<KaizenFinding>> {
    let mut clippy = tools("cargo");
    clippy
        .args(["clippy", "--message-format=json", "--quiet"])
        .current_dir(path);
    let output = crate::utils::own_cargo::output(&clippy)
        .context("Failed to run cargo clippy")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let reason = first_error(&stdout)
            .unwrap_or_else(|| first_line(&String::from_utf8_lossy(&output.stderr)));
        bail!(
            "cargo clippy failed ({}): {reason} (--skip-clippy scans without it)",
            output.status
        );
    }
    let mut findings = Vec::new();

    for line in stdout.lines() {
        let json: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if json.get("reason").and_then(|r| r.as_str()) != Some("compiler-message") {
            continue;
        }
        let Some(message) = json.get("message") else {
            continue;
        };
        let level = message.get("level").and_then(|l| l.as_str()).unwrap_or("");
        if level != "warning" {
            continue;
        }

        let code = message
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(|c| c.as_str())
            .unwrap_or("unknown");

        let rendered = message
            .get("rendered")
            .and_then(|r| r.as_str())
            .unwrap_or("");

        let file = extract_file_from_message(message);

        findings.push(KaizenFinding {
            source: FindingSource::Clippy,
            severity: FindingSeverity::Medium,
            category: format!("clippy::{code}"),
            message: first_line(rendered),
            file,
            auto_fixable: true,
            agent_fixable: false,
            fix_applied: false,
            agent_prompt: None,
            suspiciousness_score: None,
            crate_name: None,
        });
    }

    Ok(findings)
}

/// The first error in clippy's JSON output.
fn first_error(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|json| json["message"]["level"] == "error")
        .and_then(|json| json["message"]["rendered"].as_str().map(first_line))
}

/// Scan for unformatted files. Files rustfmt cannot parse are an error.
pub(crate) fn scan_rustfmt(path: &Path, tools: Tools) -> Result<Vec<KaizenFinding>> {
    let output = tools("cargo")
        .args(["fmt", "--", "--check", "-l"])
        .current_dir(path)
        .output()
        .context("Failed to run cargo fmt --check")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    // It also exits 1 for files that need formatting, but then it lists them.
    if !output.status.success() && stdout.trim().is_empty() {
        bail!(
            "cargo fmt --check failed ({}): {} (--skip-fmt scans without it)",
            output.status,
            first_line(&String::from_utf8_lossy(&output.stderr))
        );
    }
    let mut findings = Vec::new();

    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        findings.push(KaizenFinding {
            source: FindingSource::Rustfmt,
            severity: FindingSeverity::Low,
            category: "rustfmt::unformatted".to_string(),
            message: format!("File needs formatting: {line}"),
            file: Some(line.to_string()),
            auto_fixable: true,
            agent_fixable: false,
            fix_applied: false,
            agent_prompt: None,
            suspiciousness_score: None,
            crate_name: None,
        });
    }

    Ok(findings)
}
