# PMAT Examples

This directory contains 80+ runnable examples and guides for PMAT features.

## Quick Links

- [Agent Scaffolding Guide](./agent-scaffolding.md) - Create MCP agents
- [WASM Scaffolding Guide](./wasm-scaffolding.md) - Create WASM projects
- [Quick Start Guide](./scaffolding-quickstart.md) - Get started in 5 minutes

## Runnable Examples

### Kaizen (Continuous Improvement)

```bash
# Cross-stack kaizen: scan all batuta stack crates
cargo run --example kaizen_cross_stack_demo
```

### Document Search

```bash
# Search code + documentation with semantic ranking
cargo run --example doc_search_demo
```

### Code Quality

```bash
cargo run --example comply_demo              # Compliance checks
cargo run --example five_whys_demo           # Root cause analysis
cargo run --example perfection_score_demo    # Quality scoring
cargo run --example rust_mutation_workflow   # Mutation testing
```

### Code Analysis

```bash
cargo run --example semantic_search_demo     # Semantic code search
cargo run --example git_history_demo         # Git history RAG
cargo run --example complexity_demo          # Complexity analysis
cargo run --example split_demo              # Function extraction
```

## Scaffolding Commands

```bash
pmat scaffold agent --name my_agent --template mcp-server   # An MCP agent
pmat scaffold wasm --name my_wasm                           # A WebAssembly library
```

The agent templates are `mcp-server`, `state-machine`, `hybrid` and `calculator`. The guides at the
top of this page describe the files and the options.

## Support

- [PMAT Documentation](../README.md)
- [Quality Gates](../docs/quality-gates.md)
- [Dogfooding Report](../docs/dogfooding/SPRINT-19-FINDINGS.md)
