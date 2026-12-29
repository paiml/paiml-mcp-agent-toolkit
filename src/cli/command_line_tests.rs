//! Command lines that users have in scripts keep their form.

use crate::cli::commands::on_big_stack;

const COMMAND_LINES: &[&[&str]] = &[
    &["analyze", "churn"],
    &["analyze", "complexity"],
    &["analyze", "dead-code"],
    &["analyze", "satd"],
    &["analyze", "tdg"],
    &["analyze", "lint-hotspot"],
    &["analyze", "reachability"],
    &["analyze", "hardcoded-paths"],
    &["analyze", "vacuous-tests"],
    &["analyze", "deep-context"],
    &["analyze", "comprehensive"],
    &["analyze", "defect-prediction"],
    &["analyze", "duplicates"],
    &["analyze", "big-o"],
    &["analyze", "dag"],
    &["analyze", "graph-metrics"],
    &["analyze", "symbol-table"],
    &["analyze", "name-similarity", "foo"],
    &["analyze", "makefile", "Makefile"],
    &["analyze", "provability"],
    &["analyze", "proof-annotations"],
    &["analyze", "incremental-coverage"],
    &["analyze", "assembly-script"],
    &["analyze", "web-assembly"],
    &["generate", "makefile", "rust/cli"],
    &["scaffold", "agent", "--name", "a", "--template", "x"],
    &["quality-gate"],
    &["report"],
    &["five-whys", "boom"],
    &["serve"],
    &["cache", "stats"],
    &["memory", "stats"],
    &["telemetry"],
    &["refactor", "docs"],
    &["test"],
    &["roadmap", "init", "--version", "1", "--title", "t"],
    &["validate", "template://x"],
    &["maintain", "health"],
    &["hooks", "status"],
    &["work", "list"],
    &["list"],
    &["search", "foo"],
    &["context"],
    &["diagnose"],
    &["debug", "replay", "rec.pmat"],
    &["init"],
    &["mcp", "manifest"],
    &["agy", "sync"],
    &["config"],
    &["agent", "status"],
    &["tdg"],
    &["demo"],
    &["enforce", "extreme"],
    &["analyze", "bottleneck"],
    &["analyze", "defects"],
    &["analyze", "build-tdg"],
    &["analyze", "clippy"],
    &["analyze", "entropy"],
    &["analyze", "coverage-improve"],
    &["analyze", "wasm", "mod.wasm"],
    &["analyze", "cluster", "--method", "kmeans"],
    &["analyze", "topics", "--num-topics", "3"],
    &["analyze", "models"],
    &["query", "cache"],
    &["verify"],
    &["explain", "satd"],
    &["comply", "check"],
    &["quality-gates", "show"],
    &["score"],
    &["repo-score"],
    &["rust-project-score"],
    &["popper-score"],
    &["demo-score"],
    &["brick-score"],
    &["infra-score"],
    &["perfection-score"],
    &["deps-audit"],
    &["validate-docs"],
    &[
        "validate-readme",
        "--targets",
        "README.md",
        "--deep-context",
        "ctx.md",
    ],
    &["red-team", "analyze", "--message", "m"],
    &[
        "org",
        "localize",
        "--passed-coverage",
        "a",
        "--failed-coverage",
        "b",
        "--passed-count",
        "1",
        "--failed-count",
        "1",
    ],
    &["prompt", "show"],
    &["embed", "status"],
    &["semantic", "search", "foo"],
    &["show-metrics"],
    &["predict-quality"],
    &["record-metric", "lint", "1"],
    &["project-diag"],
    &["test-discovery", "run"],
    &["test-stability"],
    &[
        "localize",
        "--passed-coverage",
        "a",
        "--failed-coverage",
        "b",
        "--passed-count",
        "1",
        "--failed-count",
        "1",
    ],
    &["cuda-tdg", "score"],
    &["falsify", "spec.md"],
    &["sql", "select 1"],
    &["oracle", "status"],
    &["qa-work", "validate", "T-1"],
    &["spec", "list"],
    &["kaizen"],
    &["extract", "--list", "a.rs"],
    &["split", "a.rs"],
    &["ci-local"],
    &["stack", "status"],
    &["build-perf", "scan"],
];

fn refused(argv: &[&str]) -> Option<String> {
    let owned: Vec<String> = ["pmat"]
        .iter()
        .chain(argv)
        .map(ToString::to_string)
        .collect();
    on_big_stack(move || {
        let error = <crate::cli::Cli as clap::Parser>::try_parse_from(&owned).err()?;
        let first = error
            .to_string()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        Some(format!("{} => {first}", owned.join(" ")))
    })
}

#[test]
fn every_command_line_parses() {
    let refused: Vec<String> = COMMAND_LINES
        .iter()
        .filter_map(|argv| refused(argv))
        .collect();
    assert!(refused.is_empty(), "{}", refused.join("\n"));
    assert!(
        refused_is_noticed(),
        "a command that does not exist is refused"
    );
}

fn refused_is_noticed() -> bool {
    refused(&["no-such-command"]).is_some()
}
