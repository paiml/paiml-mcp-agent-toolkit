#![cfg_attr(coverage_nightly, coverage(off))]
//! Claude Code sub-agent templates for PMAT.
//!
//! Each sub-agent is an AI specialist for one aspect of code quality. Its
//! template names the MCP tools that it calls, and a test compares those names
//! with the tools that the server has (GH-2740).

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Available PMAT sub-agents for Claude Code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PmatSubAgent {
    /// Complexity analysis specialist (cyclomatic & cognitive complexity).
    ComplexityAnalyst,
    /// Technical debt detector (SATD - TODO, FIXME, HACK comments).
    SATDDetector,
    /// Unused code elimination specialist.
    DeadCodeEliminator,
    /// Generic description detector for documentation enforcement.
    DocumentationEnforcer,
}

impl PmatSubAgent {
    /// Get the display name of the sub-agent.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ComplexityAnalyst => "complexity-analyst",
            Self::SATDDetector => "satd-detector",
            Self::DeadCodeEliminator => "dead-code-eliminator",
            Self::DocumentationEnforcer => "documentation-enforcer",
        }
    }

    /// Get a brief description of the sub-agent.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn description(&self) -> &'static str {
        match self {
            Self::ComplexityAnalyst => {
                "Expert in cyclomatic and cognitive complexity analysis, suggests refactorings"
            }
            Self::SATDDetector => {
                "Technical debt identifier tracking TODO, FIXME, and HACK comments"
            }
            Self::DeadCodeEliminator => {
                "Unused code removal specialist identifying safe-to-delete code"
            }
            Self::DocumentationEnforcer => {
                "Generic description detector enforcing documentation quality standards"
            }
        }
    }

    /// Get the MCP tools that this sub-agent calls, in the order of its template.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn primary_tools(&self) -> Vec<&'static str> {
        match self {
            Self::ComplexityAnalyst => vec!["analyze_complexity", "pmat_get_function"],
            Self::SATDDetector => vec!["analyze_satd", "pmat_query_code"],
            Self::DeadCodeEliminator => {
                vec![
                    "analyze_dead_code",
                    "analyze_reachability",
                    "pmat_query_code",
                ]
            }
            Self::DocumentationEnforcer => vec!["pmat_query_code", "pmat_get_function"],
        }
    }

    /// Get all sub-agents.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn all() -> Vec<Self> {
        vec![
            Self::ComplexityAnalyst,
            Self::SATDDetector,
            Self::DeadCodeEliminator,
            Self::DocumentationEnforcer,
        ]
    }

    /// The definition in markdown format.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn definition(&self) -> &'static str {
        match self {
            Self::ComplexityAnalyst => {
                include_str!("subagent_templates/complexity_analyst.md.tmpl")
            }
            Self::SATDDetector => include_str!("subagent_templates/satd_detector.md.tmpl"),
            Self::DeadCodeEliminator => {
                include_str!("subagent_templates/dead_code_eliminator.md.tmpl")
            }
            Self::DocumentationEnforcer => {
                include_str!("subagent_templates/documentation_enforcer.md.tmpl")
            }
        }
    }
}

impl std::str::FromStr for PmatSubAgent {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let all = Self::all();
        match all.iter().find(|agent| agent.name() == s) {
            Some(agent) => Ok(*agent),
            None => {
                let names: Vec<_> = all.iter().map(Self::name).collect();
                bail!("Unknown sub-agent: {s}. Available: {}", names.join(", "))
            }
        }
    }
}

impl std::fmt::Display for PmatSubAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// Sub-agent generator for Claude Code.
#[derive(Default)]
pub struct SubAgentGenerator;

impl SubAgentGenerator {
    /// Create a new sub-agent generator.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self
    }

    /// Export sub-agent to a file compatible with Claude Code.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn export_for_claude_code(
        &self,
        agent: PmatSubAgent,
        output_dir: &Path,
    ) -> Result<PathBuf> {
        let filename = format!("{}.md", agent.name());
        let output_path = output_dir.join(filename);

        // Create output directory if it doesn't exist
        std::fs::create_dir_all(output_dir)?;

        // Write the sub-agent definition, but not over one that the user has changed
        crate::services::hook_files::write_if_free(&output_path, agent.definition(), |_| false)?;

        Ok(output_path)
    }

    /// Export all sub-agents.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn export_all(&self, output_dir: &Path) -> Result<Vec<PathBuf>> {
        let (paths, failed): (Vec<_>, Vec<_>) = PmatSubAgent::all()
            .into_iter()
            .map(|agent| self.export_for_claude_code(agent, output_dir))
            .partition(Result::is_ok);
        let failed: Vec<_> = failed.into_iter().filter_map(Result::err).collect();
        for error in &failed {
            eprintln!("{error:#}");
        }
        if !failed.is_empty() {
            bail!("{} sub-agent(s) not created", failed.len());
        }
        paths.into_iter().collect()
    }

    /// Get MCP tool mapping for all sub-agents.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_tool_mapping() -> HashMap<PmatSubAgent, Vec<&'static str>> {
        PmatSubAgent::all()
            .into_iter()
            .map(|agent| (agent, agent.primary_tools()))
            .collect()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn captures<'a>(text: &'a str, pattern: &str) -> Vec<&'a str> {
        regex::Regex::new(pattern)
            .expect("static regex")
            .captures_iter(text)
            .map(|c| c.get(1).expect("one group").as_str())
            .collect()
    }

    /// GH-2740: the templates named seven tools that the server did not have.
    #[test]
    fn a_template_names_only_tools_that_the_server_has() {
        let served: BTreeSet<&str> = crate::mcp_pmcp::tool_manifest::LIVE_MCP_TOOLS
            .iter()
            .map(|&(name, _)| name)
            .collect();
        for agent in PmatSubAgent::all() {
            let tools = agent.primary_tools();
            for tool in &tools {
                assert!(served.contains(tool), "{agent}: the server has no `{tool}`");
            }
            let text = agent.definition();
            assert_eq!(captures(text, r"- `(\w+)` \(MCP\)"), tools, "{agent}");
            let called = captures(text, r"\b[Cc]all `(\w+)`");
            assert_eq!(
                called, tools,
                "{agent}: the tools under \"With PMAT MCP Server\""
            );
        }
    }

    /// The templates sent work to sub-agents that nobody could create.
    #[test]
    fn a_template_names_only_sub_agents_that_exist() {
        let titles: BTreeSet<String> = PmatSubAgent::all()
            .iter()
            .map(|agent| format!("{agent:?}"))
            .collect();
        for agent in PmatSubAgent::all() {
            let text = agent.definition();
            let named = captures(text, r"- \*\*(\w+)\*\*: ")
                .into_iter()
                .filter(|name| name.chars().filter(|c| c.is_uppercase()).count() > 1)
                .chain(captures(text, r"(?m)^(?:→ )?(\w+)(?: → \w+)?:"))
                .chain(captures(text, r"→ (\w+):"))
                .filter(|name| !["User", "Agent", "PMAT", "LOC"].contains(name));
            for name in named {
                let is_agent = ["er", "or", "st"].iter().any(|end| name.ends_with(end));
                assert!(
                    !is_agent || titles.contains(name),
                    "{agent} names the sub-agent {name}"
                );
            }
        }
    }

    #[test]
    fn a_name_reads_back_as_its_sub_agent() {
        for agent in PmatSubAgent::all() {
            let parsed: PmatSubAgent = agent.name().parse().expect("round-trip parse");
            assert_eq!(parsed, agent);
            assert_eq!(agent.to_string(), agent.name());
        }
        // `mutation-tester` called tools that never existed, and went with them.
        let error = "mutation-tester".parse::<PmatSubAgent>().expect_err("gone");
        assert_eq!(
            error.to_string(),
            "Unknown sub-agent: mutation-tester. Available: complexity-analyst, \
             satd-detector, dead-code-eliminator, documentation-enforcer"
        );
    }

    #[test]
    fn descriptions_are_unique() {
        let all = PmatSubAgent::all();
        let descriptions: BTreeSet<_> = all.iter().map(PmatSubAgent::description).collect();
        assert_eq!(descriptions.len(), all.len());
    }

    #[test]
    fn test_export_for_claude_code_writes_file_and_returns_path() {
        let tmp = tempfile::TempDir::new().expect("tmp");
        let agent = PmatSubAgent::ComplexityAnalyst;
        let nested = tmp.path().join("does/not/exist/yet");
        let path = SubAgentGenerator::new()
            .export_for_claude_code(agent, &nested)
            .expect("export");
        assert_eq!(path, nested.join("complexity-analyst.md"));
        let disk = std::fs::read_to_string(&path).expect("read");
        assert_eq!(disk, agent.definition());
    }

    /// GH-2710: "Customize if needed" was the advice, and the next run replaced the result.
    #[test]
    fn test_export_keeps_a_customized_sub_agent() {
        let tmp = tempfile::TempDir::new().expect("tmp");
        let mine = tmp.path().join("complexity-analyst.md");
        std::fs::write(&mine, "customized\n").expect("write");
        let gen = SubAgentGenerator::new();
        assert!(gen.export_all(tmp.path()).is_err());
        assert_eq!(
            std::fs::read_to_string(&mine).expect("read"),
            "customized\n"
        );
        let files = std::fs::read_dir(tmp.path()).expect("list").count();
        assert_eq!(files, PmatSubAgent::all().len(), "the others are created");

        std::fs::remove_file(&mine).expect("remove");
        for _ in 0..2 {
            let paths = gen.export_all(tmp.path()).expect("export");
            assert_eq!(paths.len(), files);
        }
    }

    #[test]
    fn test_get_tool_mapping_covers_every_variant() {
        let mapping = SubAgentGenerator::get_tool_mapping();
        assert_eq!(mapping.len(), PmatSubAgent::all().len());
        for agent in PmatSubAgent::all() {
            assert_eq!(mapping[&agent], agent.primary_tools());
        }
    }
}
