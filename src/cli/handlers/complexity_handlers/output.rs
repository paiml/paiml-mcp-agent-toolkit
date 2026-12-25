//! Output formatting and display for complexity and SATD analysis results.

use crate::cli::ComplexityOutputFormat;
use crate::services::complexity::{ComplexityReport, FileComplexityMetrics};
use anyhow::Result;
use std::path::PathBuf;

/// What the emitted `files` list is a slice of.
///
/// Exists so a capped list can never be mistaken for the whole analysis:
/// `summary.total_files` describes what the aggregates were computed over,
/// `files_listed` describes the array itself.
pub(super) struct ListingDisclosure {
    pub top_files: usize,
    pub files_listed: usize,
    pub files_analyzed: usize,
    pub files_discovered: usize,
    /// Issue #1050 P3: what the walk saw and did not measure, per reason.
    /// `None` where there was no population to compare against (single-file
    /// and explicit-file modes) — which is NOT the same as "nothing was
    /// skipped", and serialises as `null` rather than an empty breakdown.
    pub skipped_note: Option<SkipCensus>,
    pub truncated: bool,
    /// Issue #1068: how the analysed population splits between the AST
    /// analyzer, a language's own heuristic analyzer, a deliberately skipped
    /// `include!()` fragment, and a Rust file whose AST parse FAILED. The last
    /// of those was a stderr warning and nothing else, so a regex-guessed
    /// count was shaped in the document exactly like a parsed one.
    pub provenance: crate::cli::language_analyzer::ast_fallback::ProvenanceTally,
    /// The same fact per file, keyed by `FileComplexityMetrics::path`, so the
    /// listed entries can each carry their own marker.
    pub per_file_provenance:
        std::collections::BTreeMap<String, crate::cli::language_analyzer::ast_fallback::Provenance>,
}

/// The walk's skip breakdown, in the units the human note already prints.
pub(super) struct SkipCensus {
    pub not_analyzed: usize,
    pub no_analyzer: std::collections::BTreeMap<String, usize>,
    pub unmeasured_supported: std::collections::BTreeMap<String, usize>,
    pub excluded_by_ignore: std::collections::BTreeMap<String, usize>,
}

/// Format and write complexity analysis output
pub(super) async fn format_and_write_output(
    summary: &ComplexityReport,
    _file_metrics: &[FileComplexityMetrics],
    format: ComplexityOutputFormat,
    output: Option<PathBuf>,
    listing: ListingDisclosure,
) -> Result<()> {
    use crate::services::complexity::{
        format_as_sarif, format_complexity_report, format_complexity_summary,
    };

    let formatted_output = match format {
        ComplexityOutputFormat::Summary => Ok(format_complexity_summary(summary)),
        ComplexityOutputFormat::Full => Ok(format_complexity_report(summary)),
        ComplexityOutputFormat::Sarif => {
            format_as_sarif(summary).map_err(|e| anyhow::anyhow!("SARIF serialization failed: {e}"))
        }
        ComplexityOutputFormat::Json => {
            let mut json_output = serde_json::to_value(summary)
                .map_err(|e| anyhow::anyhow!("JSON conversion failed: {e}"))?;

            if let Some(obj) = json_output.as_object_mut() {
                if listing.top_files > 0 {
                    obj.insert(
                        "top_files_limit".to_string(),
                        serde_json::json!(listing.top_files),
                    );
                }
                // Name both numbers: the array is a slice, the summary is not.
                obj.insert(
                    "files_listed".to_string(),
                    serde_json::json!(listing.files_listed),
                );
                obj.insert(
                    "files_analyzed".to_string(),
                    serde_json::json!(listing.files_analyzed),
                );
                obj.insert(
                    "files_discovered".to_string(),
                    serde_json::json!(listing.files_discovered),
                );
                obj.insert(
                    "files_truncated".to_string(),
                    serde_json::json!(listing.truncated),
                );
                // Issue #1050 P3. `files_discovered` above is now the walk's
                // count, not the metrics vector's length; this is the rest of
                // the sentence the human formatter already prints, so a
                // consumer can act on the gap instead of only seeing it.
                obj.insert(
                    "files_not_analyzed".to_string(),
                    match &listing.skipped_note {
                        Some(c) => serde_json::json!({
                            "total": c.not_analyzed,
                            "no_complexity_analyzer": c.no_analyzer,
                            "supported_but_unmeasured": c.unmeasured_supported,
                            "excluded_by_ignore_rules": c.excluded_by_ignore,
                        }),
                        // Not `{"total": 0}`: no census means no population was
                        // compared, and a fabricated zero is exactly the
                        // "absence rendered as success" this field exists to
                        // stop.
                        None => serde_json::Value::Null,
                    },
                );
                // Issue #1068. `analyze complexity` prefers `syn` for Rust and
                // silently drops to the regex counter when the parse fails.
                // The document said nothing: a fallback file's entry was
                // shaped identically to a parsed one, and the only disclosure
                // — a stderr warning — is discarded by `--format json` and by
                // `--output FILE` alike.
                //
                // Named against the population it partitions, per the rule the
                // fields above already follow: `files_analyzed` is repeated
                // here so the buckets are never read as a fraction of the
                // LISTED slice, which is a different, smaller number whenever
                // `files_truncated` is true.
                obj.insert(
                    "analysis_provenance".to_string(),
                    serde_json::json!({
                        "ast": listing.provenance.ast,
                        // Not a degradation: the only complexity analyzer this
                        // build has for that language.
                        "heuristic": listing.provenance.heuristic,
                        // Also not a degradation, and a different fact:
                        // Rust that pmat has an AST analyzer for and
                        // deliberately skips because the file is an
                        // `include!()` fragment rather than standalone.
                        "heuristic_include_fragment": listing.provenance.heuristic_include_fragment,
                        // A degradation: Rust that `syn` refused, counted by
                        // regex instead. These numbers may be wrong — on one
                        // real bashrs file the fallback was over by 2.4x.
                        "heuristic_fallback": listing.provenance.heuristic_fallback,
                        // Published rather than assumed 0: if the join between
                        // the ledger and the metrics ever stops matching, that
                        // shows up here as a number instead of as four
                        // plausible buckets that quietly do not add up.
                        "unrecorded": listing.provenance.unrecorded(),
                        "files_analyzed": listing.provenance.analyzed,
                    }),
                );
            }

            // Per-file, on the entries the document actually lists. Injected
            // rather than added to `FileComplexityMetrics`, which is shared
            // with the MCP tools, the TDG analyzer and the deep-context walker
            // — none of which have this disclosure to make.
            if let Some(files) = json_output.get_mut("files").and_then(|f| f.as_array_mut()) {
                for file in files.iter_mut() {
                    let provenance = file
                        .get("path")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|p| listing.per_file_provenance.get(p))
                        .map(|p| serde_json::json!(p.as_str()))
                        // Null, not "ast": a file whose provenance was not
                        // recorded is unknown, and defaulting it to the good
                        // case is how a fallback would go back to being
                        // invisible.
                        .unwrap_or(serde_json::Value::Null);
                    if let Some(obj) = file.as_object_mut() {
                        obj.insert("analysis".to_string(), provenance);
                    }
                }
            }

            serde_json::to_string_pretty(&json_output)
                .map_err(|e| anyhow::anyhow!("JSON serialization failed: {e}"))
        }
    }?;

    if listing.truncated {
        crate::status_eprintln!(
            "ℹ️  Listing the {} most complex of {} analyzed files (--top-files {}); \
             the summary covers all {}.",
            listing.files_listed,
            listing.files_analyzed,
            listing.top_files,
            listing.files_analyzed
        );
    }

    if let Some(output_path) = output {
        tokio::fs::write(&output_path, &formatted_output).await?;
        crate::status_eprintln!("📝 Results written to: {}", output_path.display());
    } else {
        println!("{formatted_output}");
    }

    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod output_tests {
    use super::*;

    #[tokio::test]
    async fn test_format_and_write_output_all_formats() {
        use crate::cli::language_analyzer::ast_fallback::{Provenance, ProvenanceTally};
        use crate::cli::ComplexityOutputFormat;
        use crate::services::complexity::{
            ComplexityMetrics, ComplexityReport, ComplexitySummary, FileComplexityMetrics,
            FunctionComplexity,
        };
        use std::collections::BTreeMap;

        let report = ComplexityReport {
            summary: ComplexitySummary {
                total_files: 1,
                total_functions: 1,
                median_cyclomatic: 3.0,
                median_cognitive: 2.0,
                max_cyclomatic: 3,
                max_cognitive: 2,
                p90_cyclomatic: 3,
                p90_cognitive: 2,
                technical_debt_hours: 0.5,
            },
            violations: vec![],
            hotspots: vec![],
            files: vec![FileComplexityMetrics {
                path: "src/demo.rs".to_string(),
                total_complexity: ComplexityMetrics::new(3, 2, 1, 10),
                functions: vec![FunctionComplexity {
                    name: "demo_fn".to_string(),
                    line_start: 1,
                    line_end: 10,
                    metrics: ComplexityMetrics::new(3, 2, 1, 10),
                }],
                classes: vec![],
            }],
        };

        let dir = tempfile::tempdir().expect("tempdir");
        let out_json = dir.path().join("complexity.json");

        for (fmt, out_path, with_census) in [
            (ComplexityOutputFormat::Summary, None, false),
            (ComplexityOutputFormat::Full, None, false),
            (ComplexityOutputFormat::Sarif, None, false),
            (ComplexityOutputFormat::Json, Some(out_json.clone()), true),
        ] {
            let mut per_file = BTreeMap::new();
            per_file.insert("src/demo.rs".to_string(), Provenance::Ast);
            let listing = ListingDisclosure {
                top_files: 10,
                files_listed: 1,
                files_analyzed: 1,
                files_discovered: 2,
                skipped_note: with_census.then(|| SkipCensus {
                    not_analyzed: 1,
                    no_analyzer: BTreeMap::from([("md".to_string(), 1)]),
                    unmeasured_supported: BTreeMap::new(),
                    excluded_by_ignore: BTreeMap::new(),
                }),
                truncated: with_census,
                provenance: ProvenanceTally {
                    ast: 1,
                    heuristic: 0,
                    heuristic_include_fragment: 0,
                    heuristic_fallback: 0,
                    analyzed: 1,
                },
                per_file_provenance: per_file,
            };
            format_and_write_output(&report, &report.files, fmt, out_path, listing)
                .await
                .expect("format_and_write_output succeeds");
        }
        let written_json = std::fs::read_to_string(&out_json).expect("read complexity.json");
        assert!(written_json.contains("analysis_provenance"));
        assert!(written_json.contains("files_not_analyzed"));
    }
}
