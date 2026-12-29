/// Generate provable-contracts YAML from .pmat-work/ contract.json files (R-4).
///
/// Maps: claims/falsifiable_claims → preconditions, ensure → postconditions,
/// verification_level → verification_summary.target_level.
fn generate_work_contract_yamls(project_path: &Path) -> anyhow::Result<usize> {
    let work_dir = project_path.join(".pmat-work");
    if !work_dir.exists() {
        return Ok(0);
    }
    let out_dir = project_path.join("contracts/work");
    fs::create_dir_all(&out_dir)?;

    let mut count = 0usize;
    for entry in fs::read_dir(&work_dir)?.flatten() {
        let Ok(content) = fs::read_to_string(entry.path().join("contract.json")) else {
            continue;
        };
        let Ok(contract) = serde_json::from_str::<serde_json::Value>(&content) else {
            continue;
        };
        let id = contract["work_item_id"].as_str().unwrap_or("unknown");
        let file = sanitize_work_id(id);
        let yaml = work_contract_yaml(&contract, id, &file);
        fs::write(out_dir.join(format!("{file}.yaml")), yaml)?;
        count += 1;
    }
    Ok(count)
}

/// The YAML of one contract, written by hand. `file` is its id as a file name.
///
/// The metadata block (KAIZEN-0175): the pv 0.31 schema requires metadata with
/// version/description/references. Deterministic values only — no timestamps, to
/// avoid daily churn in contracts/work/*.yaml.
///
/// `kind: schema` (KAIZEN-0190, SCHEMA-003): pv then treats these as reference
/// documents, not mathematical kernel contracts. Work contracts document
/// work-item obligations, not provable math. Without this, pv's kernel validator
/// demands `equations`, `proof_obligations`, `falsification_tests`, and
/// `kani_harnesses` — none of which apply to work-tracking artifacts.
fn work_contract_yaml(contract: &serde_json::Value, id: &str, file: &str) -> String {
    let clauses = |key: &str| contract[key].as_array().map_or(&[][..], Vec::as_slice);
    // The schema requires the number; without it `pv lint` reports PV-VAL-001.
    let obligations: usize = ["claims", "ensure", "require", "invariant"]
        .iter()
        .map(|key| clauses(key).len())
        .sum();
    let level = contract["verification_level"].as_str().unwrap_or("L1");
    // Quoted: an id may contain colons and other special characters.
    let id = yaml_escape_string(id);
    let mut yaml = format!(
        "# Auto-generated from .pmat-work/{file}/contract.json\n\
         name: \"{id}\"\n\
         metadata:\n  \
           version: \"1.0.0\"\n  \
           kind: schema\n  \
           description: \"Auto-generated work-contract for {id}\"\n  \
           references:\n    \
             - \".pmat-work/{file}/contract.json\"\n\
         surface: work-contract\n\
         verification_summary:\n  \
           target_level: {level}\n  \
           current_level: {level}\n  \
           total_obligations: {obligations}\n"
    );

    let mut add_list = |heading: &str, item: &str, texts: Vec<&str>| {
        if texts.is_empty() {
            return;
        }
        yaml.push_str(&format!("{heading}:\n"));
        for text in texts {
            yaml.push_str(&format!("  - {item}\"{}\"\n", yaml_escape_string(text)));
        }
    };
    let texts = |key: &str, field: &str| -> Vec<&str> {
        clauses(key)
            .iter()
            .filter_map(|clause| clause[field].as_str())
            .collect()
    };
    add_list("preconditions", "", texts("require", "description"));
    // An older format has plain strings.
    let ensured = clauses("ensure").iter();
    let ensured = ensured.filter_map(|c| c["description"].as_str().or_else(|| c.as_str()));
    add_list("postconditions", "", ensured.collect());
    add_list("falsifiable_claims", "id: ", texts("claims", "hypothesis"));
    yaml
}

/// R-7: Override verification level ratchet for a specific binding.
///
/// Records a signed override entry in `.pmat-metrics/ratchet-overrides.jsonl`.
/// The override expires after 14 days. CB-1330 will flag if not recovered.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn handle_ratchet_override(
    project_path: &Path,
    binding: &str,
    from: &str,
    to: &str,
    reason: &str,
    work_item: Option<&str>,
) -> anyhow::Result<()> {
    // #1070: created with its own ignore rule, so recording an override does
    // not also leave `?? .pmat-metrics/` in the project's git status.
    let metrics_dir = crate::utils::pmat_cache_dir::ensure_metrics_dir(project_path);

    let entry = serde_json::json!({
        "timestamp": chrono_free_timestamp(),
        "binding": binding,
        "from_level": from,
        "to_level": to,
        "reason": reason,
        "work_item": work_item,
        "expires_days": 14,
    });

    let log_path = metrics_dir.join("ratchet-overrides.jsonl");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    use std::io::Write;
    writeln!(file, "{}", serde_json::to_string(&entry)?)?;

    crate::status_println!("✅ Ratchet override recorded:");
    crate::status_println!("   Binding: {}", binding);
    crate::status_println!("   {} → {} (reason: {})", from, to, reason);
    if let Some(wi) = work_item {
        crate::status_println!("   Work item: {}", wi);
    }
    crate::status_println!("   Expires in 14 days. Logged to: {}", log_path.display());

    Ok(())
}

/// R-8: Validate non-code asset layout contracts.
///
/// Runs CB-1320..1326 checks on assets and reports results.
/// Can target a specific asset or validate all.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn handle_asset_validate(
    project_path: &Path,
    asset: Option<&str>,
) -> anyhow::Result<()> {
    let checks: Vec<ComplianceCheck> = match asset {
        Some("readme") => vec![check_readme_layout(project_path)],
        Some("dockerfile") => vec![check_dockerfile_contract(project_path)],
        Some("svg") => vec![check_svg_contract(project_path)],
        Some("changelog") => vec![check_changelog_contract(project_path)],
        Some("badges") => vec![check_badge_contract(project_path)],
        Some("book") => vec![check_mdbook_contract(project_path)],
        Some("forjar") => vec![check_forjar_contract(project_path)],
        Some(other) => {
            eprintln!("Unknown asset type: '{}'. Valid: readme, dockerfile, svg, changelog, badges, book, forjar", other);
            std::process::exit(1);
        }
        None => vec![
            check_readme_layout(project_path),
            check_dockerfile_contract(project_path),
            check_svg_contract(project_path),
            check_changelog_contract(project_path),
            check_badge_contract(project_path),
            check_mdbook_contract(project_path),
            check_forjar_contract(project_path),
        ],
    };

    let mut pass = 0usize;
    let mut warn = 0usize;
    let mut skip = 0usize;
    for check in &checks {
        match check.status {
            CheckStatus::Pass => pass += 1,
            // A failing asset contract is counted with the warnings on purpose:
            // this command does not gate. Only the tally is shared — the glyph
            // is not.
            CheckStatus::Warn | CheckStatus::Fail => warn += 1,
            CheckStatus::Skip => skip += 1,
        }
        println!("{}", format_asset_check_line(check));
    }
    println!();
    println!("{}", format_asset_check_totals(pass, warn, skip));

    Ok(())
}

/// One `  <glyph> <name>: <message>` line for an asset contract check.
///
/// The glyph comes from [`check_status_icon`], the one renderer of a
/// `CheckStatus` in this crate. This function used to carry a second, private
/// copy of that table — the same four glyphs as bare `&'static str` literals —
/// so `comply asset-validate --color always` was byte-identical to `--color
/// never` while `comply report --format text`, printing the SAME enum, painted
/// them. A duplicated glyph table cannot be kept in sync with a colour rule it
/// does not know exists; there is now only one table.
fn format_asset_check_line(check: &ComplianceCheck) -> String {
    use crate::cli::colors as c;
    format!(
        "  {} {}: {}",
        check_status_icon(check.status),
        c::label(&check.name),
        check.message
    )
}

/// The `N pass, N warn, N skip` tally under the check list.
fn format_asset_check_totals(pass: usize, warn: usize, skip: usize) -> String {
    use crate::cli::colors as c;
    format!(
        "{} pass, {} warn, {} skip",
        c::colored(c::GREEN, &pass.to_string()),
        c::colored(c::YELLOW, &warn.to_string()),
        c::dim(&skip.to_string())
    )
}

/// Escape a string for safe inclusion in YAML double-quoted values.
/// Handles newlines, quotes, backslashes, and colons.
fn yaml_escape_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// Generate ISO-8601 timestamp using Howard Hinnant's civil date algorithm.
/// Correct for all dates (no leap-year drift).
fn chrono_free_timestamp() -> String {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let days = (secs / 86400) as i64;
    // Howard Hinnant's algorithm (civil_from_days)
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{}-{:02}-{:02}T00:00:00Z", y, m, d)
}

#[cfg(test)]
mod asset_validate_color_tests {
    // `comply asset-validate` must honour `--color`, and must render a
    // CheckStatus the same way every other comply surface does.
    //
    // This handler carried a private second copy of the glyph table — the same
    // four glyphs as bare literals — so `--color always` was byte-identical to
    // `--color never` (645 bytes, 0 escapes) while `comply report --format
    // text`, printing the SAME enum, painted them. The copy is gone; these
    // tests pin that it stays gone.
    use super::*;
    use crate::cli::colors::{assert_honours_color, ForcedColor};

    fn check(status: CheckStatus, name: &str) -> ComplianceCheck {
        ComplianceCheck {
            name: name.to_string(),
            status,
            message: "2 issue(s): missing required section: install".to_string(),
            severity: Severity::Warning,
        }
    }

    const ALL: [CheckStatus; 4] = [
        CheckStatus::Pass,
        CheckStatus::Warn,
        CheckStatus::Fail,
        CheckStatus::Skip,
    ];

    /// Every status must move under `--color`, not just the interesting ones.
    #[test]
    fn every_status_line_honours_color() {
        for status in ALL {
            assert_honours_color(&format!("format_asset_check_line({status:?})"), || {
                format_asset_check_line(&check(status, "CB-1320: README Layout Contract"))
            });
        }
    }

    /// The tally under the list is part of the same report surface.
    #[test]
    fn totals_line_honours_color() {
        assert_honours_color("format_asset_check_totals", || {
            format_asset_check_totals(0, 2, 5)
        });
    }

    /// The glyph must come from the shared renderer, not a private copy. If a
    /// second table ever reappears here, it will disagree with this one.
    #[test]
    fn glyphs_come_from_the_shared_check_status_renderer() {
        let _guard = ForcedColor::off();
        for status in ALL {
            let line = format_asset_check_line(&check(status, "CB-1320"));
            let expected = check_status_icon(status);
            assert!(
                line.starts_with(&format!("  {expected} ")),
                "{status:?}: line {line:?} does not start with the shared glyph {expected:?}"
            );
        }
    }

    /// With colour off the line is exactly what it printed before, so the
    /// documented `  ⚠ CB-1320: …` shape is unchanged.
    #[test]
    fn plain_line_shape_is_unchanged() {
        let _guard = ForcedColor::off();
        assert_eq!(
            format_asset_check_line(&check(CheckStatus::Warn, "CB-1320: README Layout Contract")),
            "  ⚠ CB-1320: README Layout Contract: 2 issue(s): missing required section: install"
        );
        assert_eq!(format_asset_check_totals(0, 2, 5), "0 pass, 2 warn, 5 skip");
    }
}
