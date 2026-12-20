//! Pure-function renderers for `pmat showcase` (#2631).
//!
//! All outputs — terminal sequential report, Markdown (`showcase.md`), and
//! self-contained zero-JS static HTML (`showcase.html`) — are pure functions
//! of `&ShowcaseReceipt`. No `<script>` tags, no external CDNs, no network I/O.

use super::receipt::{summarize_core_stages, ShowcaseReceipt, StageId, StageResult, StageStatus};

/// Escape HTML special characters for safe static rendering.
#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Render a deterministic, non-TTY-safe sequential terminal report.
#[must_use]
pub fn render_terminal_summary(receipt: &ShowcaseReceipt, canonical_sha256: &str) -> String {
    let gate = summarize_core_stages(receipt);
    let mut out = String::new();
    out.push_str("PMAT REPO SHOWCASE\n");
    out.push_str(&format!(
        "Target: {} | HEAD: {} | Receipt: {}\n",
        receipt.target_name,
        short_sha(&receipt.repo_head_sha),
        short_sha(canonical_sha256)
    ));
    out.push_str(&format!(
        "Core Stages: {}/5 measured, {} not_measured, {} failed\n",
        gate.measured, gate.not_measured, gate.failed
    ));
    out.push_str("------------------------------------------------------------------------\n");

    for (stage_id, res) in &receipt.stages {
        let badge = status_badge(res.status);
        out.push_str(&format!(
            "[{badge:<12}] {:<14} {}\n",
            stage_id.as_str(),
            res.summary
        ));
        if let Some(reason) = &res.reason {
            out.push_str(&format!("               reason: {reason}\n"));
        }
        if let Some(kind) = &res.artifact_kind {
            out.push_str(&format!("               artifact_kind: {kind}\n"));
        }
    }

    if !receipt.external_tools.is_empty() {
        out.push_str("------------------------------------------------------------------------\n");
        out.push_str("External Tools:\n");
        for (name, tool) in &receipt.external_tools {
            let ver = tool.version.as_deref().unwrap_or("absent");
            let loc = tool.path.as_deref().unwrap_or("-");
            out.push_str(&format!(
                "  {name:<10} [{}] {ver} ({loc})\n",
                tool.status.as_str()
            ));
        }
    }

    if let Some(graph_viz) = &receipt.graph_terminal {
        out.push_str("------------------------------------------------------------------------\n");
        out.push_str("Dependency Graph (aprender-graph + aprender-viz):\n");
        out.push_str(graph_viz);
        if !graph_viz.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// Render a deterministic Markdown report (`showcase.md`) purely from `&ShowcaseReceipt`.
#[must_use]
pub fn render_markdown(receipt: &ShowcaseReceipt, canonical_sha256: &str) -> String {
    let gate = summarize_core_stages(receipt);
    let mut md = String::new();
    md.push_str(&format!(
        "# PMAT Repo Showcase — `{}`\n\n",
        receipt.target_name
    ));
    md.push_str(&format!(
        "- **Schema Version:** `{}`\n- **HEAD SHA:** `{}`\n- **Canonical Receipt SHA-256:** `{}`\n- **Core Stages:** `{}/5` measured, `{}` not_measured, `{}` failed\n\n",
        receipt.schema_version,
        receipt.repo_head_sha,
        canonical_sha256,
        gate.measured,
        gate.not_measured,
        gate.failed
    ));
    md.push_str("## Stages\n\n");
    md.push_str("| Stage | Status | Summary | Details |\n");
    md.push_str("| --- | --- | --- | --- |\n");
    for (stage_id, res) in &receipt.stages {
        let details = format_details(res);
        md.push_str(&format!(
            "| `{}` | `{}` | {} | {} |\n",
            stage_id.as_str(),
            res.status.as_str(),
            res.summary.replace('|', "\\|"),
            details.replace('|', "\\|")
        ));
    }

    if !receipt.external_tools.is_empty() {
        md.push_str("\n## External Tools\n\n");
        md.push_str("| Tool | Status | Version | Path |\n");
        md.push_str("| --- | --- | --- | --- |\n");
        for (name, tool) in &receipt.external_tools {
            md.push_str(&format!(
                "| `{name}` | `{}` | `{}` | `{}` |\n",
                tool.status.as_str(),
                tool.version.as_deref().unwrap_or("not_measured"),
                tool.path.as_deref().unwrap_or("-")
            ));
        }
    }

    if let Some(graph_viz) = &receipt.graph_terminal {
        md.push_str("\n## Terminal Graph Visualization\n\n```text\n");
        md.push_str(graph_viz);
        if !graph_viz.ends_with('\n') {
            md.push('\n');
        }
        md.push_str("```\n");
    }
    md
}

/// Render a self-contained, zero-JS static HTML report (`showcase.html`).
///
/// Strictly contains zero `<script>` tags and zero external network/CDN references.
#[must_use]
pub fn render_html(receipt: &ShowcaseReceipt, canonical_sha256: &str) -> String {
    let gate = summarize_core_stages(receipt);
    let mut rows = String::new();
    for (stage_id, res) in &receipt.stages {
        let css_class = match res.status {
            StageStatus::Measured => "badge-ok",
            StageStatus::NotMeasured => "badge-warn",
            StageStatus::Failed => "badge-err",
        };
        let details = format_details(res);
        rows.push_str(&format!(
            "<tr><td><code>{}</code></td><td><span class=\"badge {css_class}\">{}</span></td><td>{}</td><td>{}</td></tr>\n",
            escape_html(stage_id.as_str()),
            escape_html(res.status.as_str()),
            escape_html(&res.summary),
            escape_html(&details)
        ));
    }

    let mut tools_rows = String::new();
    for (name, tool) in &receipt.external_tools {
        tools_rows.push_str(&format!(
            "<tr><td><code>{}</code></td><td>{}</td><td><code>{}</code></td><td><code>{}</code></td></tr>\n",
            escape_html(name),
            escape_html(tool.status.as_str()),
            escape_html(tool.version.as_deref().unwrap_or("absent")),
            escape_html(tool.path.as_deref().unwrap_or("-"))
        ));
    }

    let graph_section = receipt.graph_terminal.as_ref().map_or_else(String::new, |g| {
        format!(
            "<section><h2>Dependency Graph (aprender-graph + aprender-viz)</h2><pre class=\"graph\">{}</pre></section>",
            escape_html(g)
        )
    });

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>PMAT Repo Showcase — {title}</title>
<style>
:root {{ color-scheme: dark; }}
body {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; background: #0f172a; color: #e2e8f0; margin: 0; padding: 2rem; line-height: 1.5; }}
main {{ max-width: 1080px; margin: 0 auto; }}
h1, h2 {{ color: #f8fafc; }}
.meta {{ display: flex; flex-wrap: wrap; gap: 1rem; margin: 1rem 0 2rem; padding: 1rem; background: #1e293b; border-radius: 8px; }}
table {{ width: 100%; border-collapse: collapse; margin: 1rem 0 2rem; background: #1e293b; border-radius: 8px; overflow: hidden; }}
th, td {{ text-align: left; padding: 0.75rem 1rem; border-bottom: 1px solid #334155; }}
th {{ background: #0b1220; color: #94a3b8; font-size: 0.85rem; text-transform: uppercase; }}
.badge {{ display: inline-block; padding: 0.15rem 0.5rem; border-radius: 4px; font-weight: 700; font-size: 0.8rem; }}
.badge-ok {{ background: #064e3b; color: #6ee7b7; }}
.badge-warn {{ background: #78350f; color: #fcd34d; }}
.badge-err {{ background: #7f1d1d; color: #fca5a5; }}
pre.graph {{ background: #020617; border: 1px solid #334155; padding: 1rem; border-radius: 8px; overflow-x: auto; }}
</style>
</head>
<body>
<main>
<h1>PMAT Repo Showcase &mdash; {title}</h1>
<div class="meta">
  <div><strong>Schema:</strong> v{schema}</div>
  <div><strong>HEAD:</strong> <code>{sha}</code></div>
  <div><strong>Canonical SHA-256:</strong> <code>{digest}</code></div>
  <div><strong>Core Stages:</strong> {measured}/5 measured, {not_measured} not_measured, {failed} failed</div>
</div>
<section>
<h2>Stages</h2>
<table>
<thead><tr><th>Stage</th><th>Status</th><th>Summary</th><th>Details</th></tr></thead>
<tbody>
{rows}</tbody>
</table>
</section>
<section>
<h2>External Tools</h2>
<table>
<thead><tr><th>Tool</th><th>Status</th><th>Version</th><th>Path</th></tr></thead>
<tbody>
{tools_rows}</tbody>
</table>
</section>
{graph_section}
</main>
</body>
</html>
"#,
        title = escape_html(&receipt.target_name),
        schema = receipt.schema_version,
        sha = escape_html(short_sha(&receipt.repo_head_sha)),
        digest = escape_html(short_sha(canonical_sha256)),
        measured = gate.measured,
        not_measured = gate.not_measured,
        failed = gate.failed,
        rows = rows,
        tools_rows = tools_rows,
        graph_section = graph_section,
    )
}

fn short_sha(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

const fn status_badge(status: StageStatus) -> &'static str {
    match status {
        StageStatus::Measured => "MEASURED",
        StageStatus::NotMeasured => "NOT_MEASURED",
        StageStatus::Failed => "FAILED",
    }
}

fn format_details(res: &StageResult) -> String {
    let mut parts = Vec::new();
    if let Some(reason) = &res.reason {
        parts.push(format!("reason={reason}"));
    }
    if let Some(kind) = &res.artifact_kind {
        parts.push(format!("artifact_kind={kind}"));
    }
    for (k, v) in &res.metrics {
        parts.push(format!("{k}={v}"));
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(", ")
    }
}

/// Helper to build a deterministic canonical projection string for MCP parity comparison.
#[must_use]
pub fn canonical_stage_projection(receipt: &ShowcaseReceipt) -> String {
    let mut lines = Vec::with_capacity(StageId::CORE.len());
    for stage in StageId::CORE {
        let status = receipt
            .stages
            .get(&stage)
            .map_or("missing", |r| r.status.as_str());
        lines.push(format!("{}={status}", stage.as_str()));
    }
    lines.join("\n")
}
