// CB-1633: Manifest SHA drift check.
// Included from check_codegen.rs — do NOT add `use` imports or `#!` attributes here.

/// Parse a manifest JSON Value and return `(path, sha)` tuples. Accepts
/// three plausible shapes the Component 30 codegen writer might emit:
///
/// ```json
/// { "entries": [{ "path": "src/lib.rs", "sha": "..." }] }
/// { "files":   [{ "path": "src/lib.rs", "sha": "..." }] }
/// { "sources": [{ "path": "src/lib.rs", "sha": "..." }] }
/// ```
///
/// Returns `None` if no such array is present — caller treats that as a
/// malformed manifest, not as "no entries to check".
fn manifest_entries(v: &serde_json::Value) -> Option<Vec<(String, String)>> {
    let arr = v
        .get("entries")
        .or_else(|| v.get("files"))
        .or_else(|| v.get("sources"))
        .and_then(|v| v.as_array())?;
    let mut out = Vec::new();
    for item in arr {
        let Some(path) = item.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(sha) = item.get("sha").and_then(|v| v.as_str()) else {
            continue;
        };
        out.push((path.to_string(), sha.to_string()));
    }
    Some(out)
}

/// CB-1633 (L3): `contracts/work/<ID>.manifest.json` is emitted by codegen
/// to pin which source bytes the generated macros were derived from. If
/// the recorded SHA for an entry drifts from the current bytes on disk,
/// someone edited the source without re-running codegen and the generated
/// modules are stale.
///
/// Tiered skip semantics:
///   - no `contracts/work/` directory            → Skip
///   - no `*.manifest.json` files present        → Skip
///   - present but all entries match             → Pass
///   - else                                      → Fail
pub(crate) fn check_manifest_sha_drift(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1633: Manifest SHA Drift";
    let dir = project_path.join("contracts/work");
    if !dir.exists() {
        return ComplianceCheck::skip(
            name,
            "No `contracts/work/` directory — codegen hasn't emitted yet",
        );
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return ComplianceCheck::skip(name, "`contracts/work/` unreadable");
    };
    let manifests: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
        .filter(|(manifest, _)| manifest.ends_with(".manifest.json"))
        .collect();
    if manifests.is_empty() {
        return ComplianceCheck::skip(
            name,
            "No `contracts/work/*.manifest.json` files — codegen hasn't emitted manifests yet",
        );
    }

    let mut found = ManifestFaults::default();
    for (manifest, path) in &manifests {
        match recorded_shas(path) {
            Ok(recorded) => found.add(project_path, manifest, &recorded),
            Err(fault) => found.malformed.push(format!("  {manifest} ({fault})")),
        }
    }

    let faults = [
        listed(&found.drifted, "manifest entry/entries drifted"),
        listed(&found.missing, "referenced file(s) missing"),
        listed(&found.malformed, "malformed manifest(s)"),
    ]
    .concat();
    if faults.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{} manifest(s), {} entry/entries — all SHA(s) match",
                manifests.len(),
                found.entries_checked
            ),
        );
    }
    ComplianceCheck::fail(name, faults)
}

/// Path and SHA of each entry of a manifest, or what is wrong with it.
fn recorded_shas(manifest: &Path) -> Result<Vec<(String, String)>, &'static str> {
    let contents = std::fs::read_to_string(manifest).map_err(|_| "unreadable")?;
    let json: serde_json::Value = serde_json::from_str(&contents).map_err(|_| "not valid JSON")?;
    manifest_entries(&json).ok_or("missing `entries`/`files`/`sources` array")
}

#[derive(Default)]
struct ManifestFaults {
    entries_checked: usize,
    drifted: Vec<String>,
    missing: Vec<String>,
    malformed: Vec<String>,
}

impl ManifestFaults {
    /// Compare the files of one manifest with the SHAs that it records.
    fn add(&mut self, project_path: &Path, manifest: &str, recorded: &[(String, String)]) {
        for (rel_path, recorded_sha) in recorded {
            self.entries_checked += 1;
            let Ok(bytes) = std::fs::read(project_path.join(rel_path)) else {
                self.missing
                    .push(format!("  {manifest} -> {rel_path} (not found)"));
                continue;
            };
            let current = sha256_hex(&bytes);
            if !current.eq_ignore_ascii_case(recorded_sha) {
                self.drifted.push(format!(
                    "  {manifest} -> {rel_path} recorded={}… current={}…",
                    recorded_sha.chars().take(8).collect::<String>(),
                    &current[..8]
                ));
            }
        }
    }
}
