#![cfg_attr(coverage_nightly, coverage(off))]
//! `pmat demo`: what pmat measures in one project, as text, JSON or a local web page.
//!
//! Every number comes from the functions behind the MCP tools ([`tool_functions`]). A check
//! that fails is shown with its reason and never replaced by a number (GH-2795).

use crate::cli::OutputFormat;
use crate::mcp_pmcp::tool_functions;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Instant;

mod page;
mod source;

#[cfg(test)]
mod tests;

/// The options of `pmat demo`.
#[derive(Debug, Clone, Default)]
pub struct DemoArgs {
    pub path: Option<PathBuf>,
    pub url: Option<String>,
    pub repo: Option<String>,
    pub format: OutputFormat,
    pub no_browser: bool,
    pub port: Option<u16>,
    pub web: bool,
}

/// The results of all checks of one project.
#[derive(Debug, Clone, Serialize)]
pub struct DemoReport {
    pub project: String,
    pub pmat_version: &'static str,
    pub checks: Vec<Check>,
}

/// One check: its result, or the reason that there is none.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub title: &'static str,
    /// The command that shows more of the same.
    pub command: &'static str,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_measured: Option<String>,
    #[serde(skip)]
    view: View,
}

/// The part of a result that people see. JSON has all of it.
#[derive(Debug, Clone, Copy)]
struct View {
    /// A name and where its number is in the result.
    facts: &'static [(&'static str, &'static str)],
    /// A list in the result, and the columns of its table: a heading and a field.
    table: Option<(&'static str, &'static [(&'static str, &'static str)])>,
}

const TDG: View = View {
    facts: &[
        ("Files", "/results/total_files"),
        ("Score", "/results/average_score"),
        ("Grade", "/results/average_grade"),
    ],
    table: None,
};
const COMPLEXITY: View = View {
    facts: &[
        ("Files", "/results/files_analyzed"),
        (
            "Files that could not be read",
            "/results/files_not_analyzed/total",
        ),
    ],
    table: Some((
        "/results/top_files",
        &[
            ("Function", "function"),
            ("File", "file"),
            ("Cyclomatic", "cyclomatic_complexity"),
            ("Cognitive", "cognitive_complexity"),
        ],
    )),
};
const DEBT: View = View {
    facts: &[
        ("Files", "/results/files_analyzed"),
        ("Comments", "/results/total_satd"),
    ],
    table: None,
};
const DEAD_CODE: View = View {
    facts: &[
        ("Files", "/results/files_analyzed"),
        ("Unused items", "/results/total_dead_code"),
    ],
    table: None,
};
const GRAPH: View = View {
    facts: &[
        ("Nodes", "/results/node_count"),
        ("Edges", "/results/edge_count"),
        ("Note", "/results/empty_reason"),
    ],
    table: None,
};
const CHURN: View = View {
    facts: &[
        ("Commits in 30 days", "/results/total_commits"),
        ("Changed files", "/results/total_files_changed"),
    ],
    table: Some((
        "/results/files",
        &[
            ("File", "path"),
            ("Commits", "commit_count"),
            ("Authors", "unique_authors"),
        ],
    )),
};

/// Runs every check on the project.
pub async fn measure(project: &Path) -> DemoReport {
    use tool_functions as tools;
    let paths = [project.to_path_buf()];
    let top = Some(10);
    let checks = vec![
        run("Technical debt grade", "pmat tdg", TDG, async {
            tools::analyze_tdg(&paths, None, None, None, None).await
        })
        .await,
        run("Complexity", "pmat analyze complexity", COMPLEXITY, async {
            tools::analyze_complexity(&paths, top, None).await
        })
        .await,
        run(
            "Comments that admit debt",
            "pmat analyze satd",
            DEBT,
            async { tools::analyze_satd(&paths, false, false).await },
        )
        .await,
        run("Dead code", "pmat analyze dead-code", DEAD_CODE, async {
            tools::analyze_dead_code(&paths, false).await
        })
        .await,
        run("Dependency graph", "pmat analyze dag", GRAPH, async {
            tools::analyze_dag(&paths, None).await
        })
        .await,
        run("Changes", "pmat analyze churn", CHURN, async {
            tools::analyze_churn(&paths, Some(30), Some(10)).await
        })
        .await,
    ];
    DemoReport {
        project: project.display().to_string(),
        pmat_version: env!("CARGO_PKG_VERSION"),
        checks,
    }
}

async fn run(
    title: &'static str,
    command: &'static str,
    view: View,
    check: impl Future<Output = Result<Value>>,
) -> Check {
    let started = Instant::now();
    let (result, not_measured) = match check.await {
        Ok(result) => (Some(result), None),
        Err(why) => (None, Some(format!("{why:#}"))),
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    Check {
        title,
        command,
        duration_ms,
        result,
        not_measured,
        view,
    }
}

/// A value of a result as a person reads it: a string without its quotes, `None` for null.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(n) if n.is_f64() => n.as_f64().map(|n| format!("{n:.1}")),
        other => Some(other.to_string()),
    }
}

impl Check {
    /// The facts to show, without those that the result does not have.
    fn facts(&self) -> Vec<(&'static str, String)> {
        let value = |at: &str| text(self.result.as_ref()?.pointer(at)?);
        let facts = self.view.facts.iter();
        facts
            .filter_map(|(name, at)| Some((*name, value(at)?)))
            .collect()
    }

    /// The headings and the rows of the table, if there is a row.
    fn table(&self) -> Option<(Vec<&'static str>, Vec<Vec<String>>)> {
        let (at, columns) = self.view.table?;
        let rows = self.result.as_ref()?.pointer(at)?.as_array()?;
        let cell = |row: &Value, field: &str| row.get(field).and_then(text).unwrap_or_default();
        let row = |row: &Value| columns.iter().map(|(_, field)| cell(row, field)).collect();
        let headings = columns.iter().map(|(heading, _)| *heading).collect();
        (!rows.is_empty()).then(|| (headings, rows.iter().map(row).collect()))
    }
}

impl DemoReport {
    /// The report for a terminal.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!("pmat {} on {}\n", self.pmat_version, self.project);
        for check in &self.checks {
            out += &format!("\n{} ({} ms)\n", check.title, check.duration_ms);
            if let Some(why) = &check.not_measured {
                out += &format!("  Not measured: {why}\n");
            }
            for (name, value) in check.facts() {
                out += &format!("  {name}: {value}\n");
            }
            if let Some((headings, rows)) = check.table() {
                out += &format!("  {}\n", headings.join(" | "));
                for row in rows {
                    out += &format!("  {}\n", row.join(" | "));
                }
            }
            out += &format!("  More: {}\n", check.command);
        }
        out
    }

    fn render(&self, format: &OutputFormat) -> Result<String> {
        match format {
            OutputFormat::Table | OutputFormat::Text => Ok(self.to_text()),
            OutputFormat::Json => Ok(serde_json::to_string_pretty(self)?),
            OutputFormat::Yaml => Ok(crate::utils::yaml::to_string(self)?),
            other => check_format(other).map(|()| String::new()),
        }
    }
}

fn check_format(format: &OutputFormat) -> Result<()> {
    use OutputFormat::{Json, Table, Text, Yaml};
    if !matches!(format, Table | Text | Json | Yaml) {
        bail!("`pmat demo` writes table, text, json or yaml, not {format}");
    }
    Ok(())
}

/// Measures the project, then prints the report or shows it as a page until Ctrl+C.
pub async fn run_demo(args: DemoArgs) -> Result<()> {
    if !args.web {
        // Before the work, so that a format that is not there fails at once.
        check_format(&args.format)?;
    }
    let project = source::project(args.path, args.url, args.repo)?;
    if args.web {
        eprintln!("Measuring {} ...", project.path().display());
    }
    let report = measure(project.path()).await;
    if args.web {
        return page::serve(report, args.port, !args.no_browser).await;
    }
    println!("{}", report.render(&args.format)?);
    let failed = |check: &Check| check.not_measured.is_some();
    if report.checks.iter().all(failed) {
        return Err(crate::cli_exit::analysis_error(anyhow::anyhow!(
            "nothing in {} could be measured",
            project.path().display()
        )));
    }
    Ok(())
}
