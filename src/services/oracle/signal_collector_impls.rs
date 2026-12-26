// Signal collector implementations for RustcCollector, ClippyCollector, and TestCollector.
// Included by signal_collector.rs - shares parent module scope.

/// Extract the "message" object from a cargo JSON diagnostic line.
/// Returns `None` if the line isn't valid JSON, isn't a "compiler-message",
/// has no "message" field, or only counts the messages before it.
fn extract_compiler_message(line: &str) -> Option<serde_json::Value> {
    let json: serde_json::Value = serde_json::from_str(line).ok()?;
    if json.get("reason").and_then(|r| r.as_str()) != Some("compiler-message") {
        return None;
    }
    let message = json.get("message")?;
    // "aborting due to 2 previous errors" and "2 warnings emitted" are not findings.
    let text = message.get("message").and_then(|text| text.as_str());
    if text.is_some_and(|text| text.starts_with("aborting due to") || text.ends_with(" emitted")) {
        return None;
    }
    Some(message.clone())
}

/// What cargo reported, or an error when it failed without saying why in its output: then
/// nothing was measured, and an empty list would read as "no findings".
fn reported(output: &std::process::Output, signals: Vec<SignalEvidence>) -> Result<Vec<SignalEvidence>> {
    if !output.status.success() && signals.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let error = stderr.lines().find(|line| line.starts_with("error"));
        anyhow::bail!("{}", error.unwrap_or("cargo failed and gave no reason"));
    }
    Ok(signals)
}

/// Extract error code and rendered text from a cargo diagnostic message object.
fn extract_code_and_rendered(message: &serde_json::Value) -> (Option<String>, String) {
    let code = message
        .get("code")
        .and_then(|c| c.get("code"))
        .and_then(|c| c.as_str())
        .map(String::from);

    let rendered = message
        .get("rendered")
        .and_then(|r| r.as_str())
        .unwrap_or("")
        .to_string();

    (code, rendered)
}

/// Compute clippy lint weight based on the error code category.
fn clippy_weight(code: &Option<String>) -> f32 {
    let code_str = match code.as_deref() {
        Some(s) => s,
        None => return 0.5,
    };
    if code_str.starts_with("clippy::correctness") {
        1.0
    } else if code_str.starts_with("clippy::suspicious") {
        0.9
    } else if code_str.starts_with("clippy::complexity") {
        0.7
    } else {
        0.5
    }
}

#[async_trait]
impl SignalCollector for RustcCollector {
    fn source(&self) -> SignalSource {
        SignalSource::Rustc
    }

    async fn collect(&self, project_path: &Path) -> Result<Vec<SignalEvidence>> {
        let mut cargo = Command::new("cargo");
        cargo
            .args(["build", "--message-format=json"])
            .current_dir(project_path);
        let output = own_cargo::output_async(cargo).await?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let signals = stdout
            .lines()
            .filter_map(|line| {
                let message = extract_compiler_message(line)?;
                let level = message.get("level").and_then(|l| l.as_str())?;
                if level != "error" {
                    return None;
                }
                let (code, rendered) = extract_code_and_rendered(&message);
                Some(SignalEvidence {
                    source: SignalSource::Rustc,
                    raw_message: rendered,
                    error_code: code,
                    weight: 1.0,
                })
            })
            .collect();

        reported(&output, signals)
    }
}

#[async_trait]
impl SignalCollector for ClippyCollector {
    fn source(&self) -> SignalSource {
        SignalSource::Clippy
    }

    async fn collect(&self, project_path: &Path) -> Result<Vec<SignalEvidence>> {
        let mut cargo = Command::new("cargo");
        cargo
            .args(["clippy", "--message-format=json", "--", "-D", "warnings"])
            .current_dir(project_path);
        let output = own_cargo::output_async(cargo).await?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let signals = stdout
            .lines()
            .filter_map(|line| {
                let message = extract_compiler_message(line)?;
                let level = message.get("level").and_then(|l| l.as_str())?;
                if level != "warning" && level != "error" {
                    return None;
                }
                let (code, rendered) = extract_code_and_rendered(&message);
                let weight = clippy_weight(&code);
                Some(SignalEvidence {
                    source: SignalSource::Clippy,
                    raw_message: rendered,
                    error_code: code,
                    weight,
                })
            })
            .collect();

        reported(&output, signals)
    }
}

#[async_trait]
impl SignalCollector for TestCollector {
    fn source(&self) -> SignalSource {
        SignalSource::CargoTest
    }

    async fn collect(&self, project_path: &Path) -> Result<Vec<SignalEvidence>> {
        let mut cargo = Command::new("cargo");
        cargo
            .args(["test", "--no-fail-fast"])
            .current_dir(project_path);
        let output = own_cargo::output_async(cargo).await?;

        // `--format=json` needs a nightly compiler, so there was never a failed test.
        let stdout = String::from_utf8_lossy(&output.stdout);
        let signals = stdout
            .lines()
            .filter_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
            .map(|name| SignalEvidence {
                source: SignalSource::CargoTest,
                raw_message: format!("Test failed: {name}"),
                error_code: None,
                weight: 1.0,
            })
            .collect();

        reported(&output, signals)
    }
}
