---
schema_version: "1.0"
kind: spec
entrypoints: [docs/SPECIFICATION.md]
contract_count: 194
---

# PMAT Documentation

Welcome to the PMAT (Pragmatic AI MCP Agent Toolkit) documentation.

## 📚 Documentation Structure

### Core Documentation
- **[SPECIFICATION.md](./SPECIFICATION.md)** - Complete system specification (source of truth)
- **[CLAUDE_CODE_AGENT.md](./CLAUDE_CODE_AGENT.md)** - pmat with Claude Code
- **[DOCUMENTATION_STRUCTURE.md](./DOCUMENTATION_STRUCTURE.md)** - Documentation organization guide

### Active Documentation

#### Architecture & Design
- **[architecture/](./architecture/)** - System architecture and design decisions
  - [ARCHITECTURE.md](./architecture/ARCHITECTURE.md) - High-level architecture overview
  - [decisions/](./architecture/decisions/) - Architecture Decision Records (ADRs)

#### Development
- **[execution/](./execution/)** - Sprint planning and execution
  - [roadmap.md](./execution/roadmap.md) - Development roadmap with task tracking
  - [quality-gates.md](./execution/quality-gates.md) - Quality enforcement standards
  - [velocity.json](./execution/velocity.json) - Sprint velocity metrics

#### Features
- **[features/](./features/)** - Feature documentation
  - [README.md](./features/README.md) - Feature overview
  - **[SCAFFOLDING-AND-MAINTENANCE.md](./features/SCAFFOLDING-AND-MAINTENANCE.md)** - Project scaffolding and maintenance
  - [SEMANTIC-SEARCH-GUIDE.md](./SEMANTIC-SEARCH-GUIDE.md) - Semantic code search
  - [claude-agent-sdk-guide.md](./claude-agent-sdk-guide.md) - Claude Agent SDK Integration Guide
  - [deep-wasm-usage.md](./deep-wasm-usage.md) - Deep WASM Pipeline Inspection (Phases 1-2.7 Complete)
  - Individual feature guides for each major capability

#### User Guides
- **[guides/](./guides/)** - User and integration guides
  - [interfaces-overview.md](./guides/interfaces-overview.md) - Command line, MCP and library
  - [refactor-auto-guide.md](./guides/refactor-auto-guide.md) - Automated refactoring guide
  - [github-actions-quality-gate.md](./guides/github-actions-quality-gate.md) - pmat in GitHub Actions
  - [ci-cd-tdg-integration.md](./guides/ci-cd-tdg-integration.md) - Git hooks and CI that check the grade of every commit

#### Dogfooding
- **[dogfooding/](./dogfooding/)** - Real-world validation of PMAT features
  - [README.md](./dogfooding/README.md) - Dogfooding overview and command reference
  - [v2.139.0-INTEGRATION-SHOWCASE.md](./dogfooding/v2.139.0-INTEGRATION-SHOWCASE.md) - **🆕** Complete v2.139.0 integration showcase
  - [SPRINT-19-DOGFOODING-RESULTS.md](./dogfooding/SPRINT-19-DOGFOODING-RESULTS.md) - Sprint 19 findings

#### Operations
- **[operations/](./operations/)** - Operational documentation
  - [error-handling.md](./operations/error-handling.md) - Error handling patterns
  - [telemetry.md](./operations/telemetry.md) - Monitoring and telemetry

#### Quality & Testing
- **[quality/](./quality/)** - Quality standards and metrics
  - [standards.md](./quality/standards.md) - Code quality standards
- **[testing/](./testing/)** - Testing documentation
  - [property-based.md](./testing/property-based.md) - Property-based testing guide
  - [integration.md](./testing/integration.md) - Integration testing
  - [performance.md](./testing/performance.md) - Performance testing

#### Specifications
- **[specifications/](./specifications/)** - Feature specifications
  - [roadmap-todo-quality-gate-spec.md](./specifications/components/work-management.md) - Roadmap management spec
  - [publish-mcp-registry.md](./specifications/components/mcp-protocol.md) - MCP Registry publishing specification

### Release Information
- **[release-process.md](./release-process.md)** - Release workflow and procedures
- **[release_notes/](./release_notes/)** - Recent release notes (v2.x+)
- **[/CHANGELOG.md](../CHANGELOG.md)** - Complete version history

### Development Planning
- **[todo/](./todo/)** - Future development specifications
  - Active specifications for upcoming features
  - [archive/](./todo/archive/) - Completed or deprecated specs

### Reference
- **[cli-reference.md](./cli-reference.md)** - CLI command reference
- **[bugs/](./bugs/)** - Known issues and bug reports
  - [archived/](./bugs/archived/) - Resolved issues

## 🚀 Quick Start

1. **New Users**: Start with [SPECIFICATION.md](./SPECIFICATION.md) for system overview
2. **Developers**: Check [execution/roadmap.md](./execution/roadmap.md) for current tasks
3. **Contributors**: Review [quality/standards.md](./quality/standards.md) for quality requirements
4. **Integrators**: See [guides/interfaces-overview.md](./guides/interfaces-overview.md) for API details

## 📖 Getting Started with PMAT

PMAT (Pragmatic Multi-language Analysis Tool) analyzes codebases across 14+ languages to provide:

- **Technical Debt Grading (TDG)**: Letter grades (A+ to F) for code quality
- **Complexity Analysis**: Cyclomatic complexity, cognitive complexity, nesting depth
- **Dead Code Detection**: Unused functions, variables, imports
- **SATD Analysis**: Self-Admitted Technical Debt annotations (TODO, FIXME, HACK)
- **Architecture Insights**: Dependency graphs, module relationships
- **MCP Integration**: AI-powered code analysis via Model Context Protocol
- **Quality Gates**: Pre-commit hooks enforcing quality standards

### Quick Start Commands

```console
# Find the most complex functions
pmat analyze complexity --path .

# Get Technical Debt Grade
pmat tdg .

# Generate comprehensive context for AI assistants
pmat context

# Run quality gate checks
pmat quality-gate
```

### 📚 Comprehensive User Documentation

For detailed guides, examples, and best practices, see the **[PMAT Book](https://github.com/paiml/pmat-book)** - the official comprehensive documentation with 28 chapters covering all PMAT features, including:

- Installation and setup guides
- Complete command reference
- Real-world examples with TDD validation
- Multi-language project tutorials
- MCP integration guides
- Quality-driven development workflows

**New users should start with the PMAT Book for step-by-step tutorials and practical examples.**

## 📖 Documentation Standards

All documentation follows these principles:
- **Single Source of Truth**: SPECIFICATION.md is the authoritative reference
- **Version Synchronized**: Documentation updates required with code changes
- **Quality Enforced**: Pre-commit hooks ensure documentation quality
- **Toyota Way Aligned**: Continuous improvement (Kaizen) approach

## 🔗 External Resources

- **Repository**: [github.com/paiml/paiml-mcp-agent-toolkit](https://github.com/paiml/paiml-mcp-agent-toolkit)
<!-- PMAT not yet published to crates.io: - **Crates.io**: <!-- PMAT not yet published to crates.io: [crates.io/crates/pmat](https://crates.io/crates/pmat) --> -->
- **MCP Registry**: [registry.modelcontextprotocol.io (io.github.paiml/pmat-agent)](https://registry.modelcontextprotocol.io/v0/servers?search=pmat)
- **Homepage**: [paiml.com](https://paiml.com)

## 🎯 Featured Capabilities

### Deep WASM Pipeline Inspection
Complete Rust/Ruchy → WebAssembly analysis pipeline with bidirectional tracing. **[Full Guide →](./deep-wasm-usage.md)**

- ✅ **Phase 1-2.7 Complete**: WASM binary parsing, DWARF correlation, mutation testing, unified parser
- 🔬 WASM binary parser with zero-copy analysis (wasmparser)
- 🗺️ DWARF v5 bidirectional source mapping (gimli)
- 🧬 WASM mutation testing with 3 operators (180 tests passing)
- ⚡ Unified WASM parser with 40-50% performance improvement
- 🎭 Ruchy language support for actor systems
- 📋 Phase 3 scoped: Runtime analysis, profiling, security scanning

### Semantic Code Search
Find functions by the words in them, compare files, and group a project by topic. pmat calculates everything itself, without an API key. **[Guide](./SEMANTIC-SEARCH-GUIDE.md)**

```console
pmat embed sync
pmat semantic search "authentication logic"
pmat analyze cluster --method kmeans --k 5
```

---

*Last Updated: 2025-10-10 | Version: 2.159.0*

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](../contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --readme docs/README.md --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

## Contracts

pmat carries <!-- CONTRACT_COUNT_START -->194<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](../contracts/). `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.
