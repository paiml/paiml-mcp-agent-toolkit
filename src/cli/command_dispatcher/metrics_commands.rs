//! Metrics Command Handlers for CommandDispatcher
//!
//! Extracted from command_dispatcher mod.rs for file health compliance (CB-040).
//! Contains show-metrics and record-metric command execution.

#![cfg_attr(coverage_nightly, coverage(off))]

use super::CommandDispatcher;
use crate::cli::colors as c;
use crate::cli::OutputFormat;
use crate::services::metric_trends::{
    metric_limit, MetricTrendStore, TrendAnalysis, TrendDirection,
};
use std::path::Path;

impl CommandDispatcher {
    /// Execute show-metrics command (Phase 3.1 O(1) Quality Gates)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) async fn execute_show_metrics_command(
        trend: bool,
        days: usize,
        metric: Option<String>,
        format: OutputFormat,
        failures_only: bool,
    ) -> anyhow::Result<()> {
        let mut store = crate::services::metric_trends::MetricTrendStore::new()?;
        let (project, metric) = (Path::new("."), metric.as_deref());
        let report = Self::metrics_report(
            &mut store,
            project,
            trend,
            days,
            metric,
            format,
            failures_only,
        )?;
        println!("{report}");
        Ok(())
    }

    /// The text of `show-metrics`.
    ///
    /// GH-2723: a metric nobody recorded is an error, and so is a format this command does not
    /// have. Both printed the heading of the table and ended with exit code 0.
    fn metrics_report(
        store: &mut MetricTrendStore,
        project: &Path,
        trend: bool,
        days: usize,
        metric: Option<&str>,
        format: OutputFormat,
        failures_only: bool,
    ) -> anyhow::Result<String> {
        use OutputFormat::{Json, Plain, Table, Text, Yaml};
        if !matches!(format, Table | Text | Plain | Json | Yaml) {
            anyhow::bail!(
                "show-metrics has no format `{format}`; use table, text, plain, json or yaml"
            );
        }
        let recorded = store.metrics()?;
        let wanted = match metric {
            Some(name) if !recorded.iter().any(|known| known == name) => {
                anyhow::bail!(
                    "no measurements of `{name}`; recorded: [{}]",
                    recorded.join(", ")
                )
            }
            Some(name) => vec![name.to_string()],
            None => recorded,
        };

        let mut analyses = Vec::with_capacity(wanted.len());
        for name in wanted {
            match store.trend(&name, days) {
                Ok(analysis) => analyses.push(analysis),
                Err(e) if metric.is_some() => return Err(e.context(format!("metric `{name}`"))),
                Err(e) => eprintln!("{} {name}: {e:#}", c::warn("")),
            }
        }
        // The graph for PageRank has the measurements that `trend` loaded.
        store.update_hotness()?;
        let hot = store.hot_metrics();
        if failures_only {
            analyses.retain(|a| a.direction == TrendDirection::Regressing);
        }

        match format {
            Json => Ok(serde_json::to_string_pretty(&Self::metrics_map(
                &hot, &analyses, trend,
            )?)?),
            Yaml => Ok(crate::yaml::to_string(&Self::metrics_map(
                &hot, &analyses, trend,
            )?)?),
            _ => Ok(Self::metrics_table(project, &hot, analyses, trend, days)),
        }
    }

    /// The report for `--format json` and `yaml`; without `--trend` only the observations.
    fn metrics_map(
        hot: &[(String, f32)],
        analyses: &[TrendAnalysis],
        trend: bool,
    ) -> anyhow::Result<serde_json::Map<String, serde_json::Value>> {
        let ranking: serde_json::Map<_, _> = hot
            .iter()
            .map(|(name, score)| (name.clone(), serde_json::json!(score)))
            .collect();
        let mut results = serde_json::Map::new();
        results.insert("hot_metrics".to_string(), ranking.into());
        for a in analyses {
            let value = if trend {
                serde_json::to_value(a)?
            } else {
                serde_json::json!({
                    "metric": a.metric, "count": a.count, "mean": a.mean, "min": a.min, "max": a.max,
                })
            };
            results.insert(a.metric.clone(), value);
        }
        Ok(results)
    }

    /// The report for people, the hottest metric first.
    fn metrics_table(
        project: &Path,
        hot: &[(String, f32)],
        mut analyses: Vec<TrendAnalysis>,
        trend: bool,
        days: usize,
    ) -> String {
        let heading = if trend {
            "Quality Metrics Trends"
        } else {
            "Quality Metrics"
        };
        let mut out = format!("\n{}{heading} ({days} days){}\n\n", c::BOLD_BLUE, c::RESET);
        if !hot.is_empty() {
            out += &format!("{}Hot Metrics (PageRank){}\n", c::BOLD_YELLOW, c::RESET);
            for (idx, (name, score)) in hot.iter().enumerate().take(5) {
                out += &format!("  {}. {name} (score: {score:.4})\n", idx + 1);
            }
            out.push('\n');
        }
        if analyses.is_empty() {
            out += "Nothing to show. `pmat record-metric NAME VALUE` records a measurement.\n";
        }
        let score = |a: &TrendAnalysis| {
            hot.iter()
                .find(|(n, _)| *n == a.metric)
                .map_or(0.0, |h| h.1)
        };
        analyses.sort_by(|a, b| score(b).total_cmp(&score(a)));
        for a in &analyses {
            out +=
                &Self::render_metric_block(&a.metric, a, metric_limit(project, &a.metric), trend);
        }
        out
    }

    /// Whether the last measurement is over the limit, or gets there within 30 days.
    fn limit_warning(analysis: &TrendAnalysis, limit: f64) -> Option<String> {
        let last = analysis.last;
        if last > limit {
            return Some(format!(
                "WARNING: {last:.0} is over the limit of {limit:.0}"
            ));
        }
        let days = (limit - last) / analysis.slope;
        (analysis.direction == TrendDirection::Regressing && days < 30.0).then(|| {
            format!("WARNING: {last:.0} now, over the limit of {limit:.0} in ~{days:.0} days")
        })
    }

    /// Render one metric's block for the table view.
    ///
    /// `trend` is `show-metrics --trend`. The trend view is direction, spread,
    /// slope and the regression recommendations (that is what the workflow docs
    /// show `--trend` printing); without the flag the block states only what was
    /// observed. Both views used to be the same text, which is what made the
    /// flag inert.
    pub(crate) fn render_metric_block(
        metric_name: &str,
        analysis: &TrendAnalysis,
        limit: Option<f64>,
        trend: bool,
    ) -> String {
        use std::fmt::Write as _;

        let mut out = String::new();
        let _ = writeln!(out, "{}{}{}", c::BOLD, metric_name, c::RESET);

        if trend {
            let direction_symbol = match analysis.direction {
                TrendDirection::Improving => format!("{}Improving{}", c::GREEN, c::RESET),
                TrendDirection::Stable => format!("{}Stable{}", c::YELLOW, c::RESET),
                TrendDirection::Regressing => format!("{}Regressing{}", c::RED, c::RESET),
            };
            let _ = writeln!(out, "  Direction: {direction_symbol}");
        }

        let _ = writeln!(out, "  Mean: {:.2}", analysis.mean);
        if trend {
            let _ = writeln!(out, "  Std Dev: {:.2}", analysis.std_dev);
        }
        let _ = writeln!(out, "  Min/Max: {:.2} / {:.2}", analysis.min, analysis.max);
        if trend {
            let _ = writeln!(out, "  Slope: {:.2}/day", analysis.slope);
        }
        let _ = writeln!(out, "  Observations: {}", analysis.count);
        let warning = limit
            .filter(|_| trend)
            .and_then(|limit| Self::limit_warning(analysis, limit));
        if let Some(warning) = warning {
            let _ = writeln!(out, "  {}{warning}{}", c::BOLD_YELLOW, c::RESET);
        }

        // Recommendations answer "this is regressing, now what" — part of the
        // trend report, not of a plain observation listing.
        if trend && analysis.direction == TrendDirection::Regressing {
            let recommendations = Self::generate_metric_recommendations(metric_name);
            if !recommendations.is_empty() {
                let _ = writeln!(out, "  {}Recommendations:{}", c::BOLD_YELLOW, c::RESET);
                for rec in recommendations {
                    let _ = writeln!(out, "    - {rec}");
                }
            }
        }

        out.push('\n');
        out
    }

    /// Execute record-metric command (Phase 3.4 O(1) Quality Gates - CI/CD)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) async fn execute_record_metric_command(
        metric: String,
        value: f64,
        timestamp: Option<i64>,
    ) -> anyhow::Result<()> {
        let mut store = MetricTrendStore::new()?;

        // Use provided timestamp or current time
        let ts = timestamp.unwrap_or_else(|| jiff::Timestamp::now().as_second());

        // Record the observation
        store.record(&metric, value, ts)?;

        println!("Recorded {} = {:.2} at timestamp {}", metric, value, ts);

        // Show quick stats
        if let Ok(trend_analysis) = store.trend(&metric, 30) {
            println!(
                "   Last 30 days: mean={:.2}, slope={:.2}/day",
                trend_analysis.mean, trend_analysis.slope
            );
        }

        Ok(())
    }

    /// Generate metric-specific recommendations
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn generate_metric_recommendations(metric: &str) -> Vec<String> {
        let mut recommendations = Vec::new();

        match metric {
            "lint" => {
                recommendations.push("Remove unused dependencies (saves ~2-3s)".to_string());
                recommendations.push("Enable incremental clippy analysis".to_string());
                recommendations
                    .push("Review enabled lints (disable pedantic if not needed)".to_string());
            }
            "test-fast" => {
                recommendations.push("Add #[ignore] to slow integration tests".to_string());
                recommendations.push("Use proptest with reduced cases for CI".to_string());
                recommendations.push("Parallelize test execution with nextest".to_string());
            }
            "coverage" => {
                recommendations.push("Exclude slow tests from coverage run".to_string());
                recommendations.push("Use cargo-llvm-cov with --skip-functions flag".to_string());
                recommendations
                    .push("Consider sampling-based coverage for large projects".to_string());
            }
            "build-release" => {
                recommendations.push(
                    "Enable sccache with CARGO_INCREMENTAL=0 (required for cache hits)".to_string(),
                );
                recommendations.push(
                    "Use per-project target dirs (avoid shared CARGO_TARGET_DIR lock contention)"
                        .to_string(),
                );
                recommendations
                    .push("Review feature flags (disable optional features)".to_string());
                recommendations.push("Use mold/lld linker for faster linking".to_string());
            }
            _ => {}
        }

        recommendations
    }
}

#[cfg(test)]
mod trend_flag_tests {
    use super::*;

    fn regressing_lint() -> TrendAnalysis {
        TrendAnalysis {
            metric: "lint".to_string(),
            count: 12,
            mean: 23_390.5,
            std_dev: 2156.3,
            min: 20_000.0,
            max: 25_500.0,
            direction: TrendDirection::Regressing,
            slope: 235.46,
            p_value: 0.01,
            last: 25_500.0,
        }
    }

    /// `--trend` was `let _ = trend`: `show-metrics` and `show-metrics --trend`
    /// printed byte-identical reports, so the documented opt-in changed nothing.
    #[test]
    fn trend_flag_selects_the_trend_view() {
        let analysis = regressing_lint();
        let plain = CommandDispatcher::render_metric_block("lint", &analysis, None, false);
        let with_trend = CommandDispatcher::render_metric_block("lint", &analysis, None, true);

        assert_ne!(plain, with_trend, "--trend must change the report");

        for trend_only in ["Direction", "Std Dev", "Slope", "Recommendations"] {
            assert!(
                with_trend.contains(trend_only),
                "--trend must report {trend_only}"
            );
            assert!(
                !plain.contains(trend_only),
                "{trend_only} belongs to the trend view, not the default listing"
            );
        }
    }

    /// The observations themselves are not the trend report; both views state them.
    #[test]
    fn observations_are_reported_either_way() {
        let analysis = regressing_lint();
        for trend in [false, true] {
            let block = CommandDispatcher::render_metric_block("lint", &analysis, None, trend);
            assert!(block.contains("Observations: 12"));
            assert!(block.contains("Mean: 23390.50"));
            assert!(block.contains("Min/Max: 20000.00 / 25500.00"));
        }
    }

    /// A store with one measurement of `lint` a day, the last one yesterday.
    fn store_with(dir: &Path, values: &[f64]) -> MetricTrendStore {
        let mut store = MetricTrendStore::from_path(dir.join("trends")).expect("store");
        for (days, value) in (1i64..)
            .zip(values.iter().rev())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            let at = jiff::Timestamp::now().as_second() - days * 86_400;
            store.record("lint", *value, at).expect("record");
        }
        store
    }

    /// GH-2723: the warning was calculated from a "current value" and a limit in the source code.
    #[test]
    fn the_warning_uses_the_last_measurement_and_the_limit_of_the_project() {
        let dir = tempfile::tempdir().expect("tempdir");
        let limits = "[thresholds]\ntest_fast_max_ms = 26_000\nbinary_max_bytes = 5\n";
        std::fs::write(dir.path().join(".pmat-metrics.toml"), limits).expect("write");
        assert_eq!(metric_limit(dir.path(), "test-fast"), Some(26_000.0));
        assert_eq!(metric_limit(dir.path(), "binary"), Some(5.0));
        assert_eq!(metric_limit(dir.path(), "lint"), None);

        let mut analysis = regressing_lint();
        let block = |analysis: &TrendAnalysis, limit: Option<f64>, trend: bool| {
            CommandDispatcher::render_metric_block("lint", analysis, limit, trend)
        };
        let soon = block(&analysis, Some(26_000.0), true);
        assert!(
            soon.contains("25500 now, over the limit of 26000 in ~2 days"),
            "{soon}"
        );
        for quiet in [
            block(&analysis, None, true),
            block(&analysis, Some(90_000.0), true),
            block(&analysis, Some(26_000.0), false),
        ] {
            assert!(!quiet.contains("WARNING"), "{quiet}");
        }
        analysis.direction = TrendDirection::Stable;
        let over = block(&analysis, Some(25_000.0), true);
        assert!(over.contains("25500 is over the limit of 25000"), "{over}");
    }

    /// GH-2723: both printed an empty table with exit code 0.
    #[test]
    fn an_unknown_metric_or_format_is_an_error() {
        use OutputFormat::{Csv, Junit, Markdown, Summary, Table, Yaml};
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = store_with(dir.path(), &[1.0, 2.0]);
        let mut report = |metric: &str, days: usize, format: OutputFormat| {
            CommandDispatcher::metrics_report(
                &mut store,
                dir.path(),
                false,
                days,
                Some(metric),
                format,
                false,
            )
        };
        let unknown = report("lnt", 30, Table)
            .expect_err("not recorded")
            .to_string();
        assert!(
            unknown.contains("`lnt`") && unknown.contains("[lint]"),
            "{unknown}"
        );
        assert!(
            report("lint", 0, Table).is_err(),
            "nothing measured since then"
        );
        for format in [Csv, Junit, Markdown, Summary] {
            assert!(report("lint", 30, format).is_err(), "it printed the table");
        }
        let yaml = report("lint", 30, Yaml).expect("yaml");
        assert!(
            yaml.contains("count: 2") && !yaml.contains("Observations"),
            "{yaml}"
        );
        assert!(report("lint", 30, Table)
            .expect("table")
            .contains("Observations: 2"));
    }
}
