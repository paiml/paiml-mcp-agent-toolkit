---
schema_version: "1.0"
kind: spec
entrypoints: [docs/features/README.md]
contract_count: 194
---

# PMAT Features Documentation

*Feature implementation details aligned with [SPECIFICATION.md](../SPECIFICATION.md)*  
*Version 2.5.0 - Toyota Way Quality Standards*

This directory contains comprehensive documentation for all PMAT features, cross-referenced with the complete system specification.

## 📚 Feature Categories

### 🔧 Build & Quality Tools
- [**Makefile Linter**](./makefile-linter.md) - Automated Makefile quality analysis with 50+ rules
- [**Excellence Tracker**](./excellence-tracker.md) - Code quality metrics and tracking system
- [**Documentation Enforcement**](./documentation-enforcement.md) - ✨ NEW v2.142.0 - Automated CLI/MCP documentation quality validation ⭐

### 🚀 Refactoring & Optimization
- [**Refactor Auto**](./refactor-auto.md) - Not implemented: a plan for automated refactoring
- [**Single File Mode**](./single-file-mode.md) - Targeted quality improvements following Toyota Way principles ⭐
- [**Emit-Refactor Engine**](./emit-refactor-engine.md) - Not implemented: a plan for interactive refactoring
### 📊 Analysis Tools
- [**Deep Context Analysis**](./deep-context-analysis.md) - Comprehensive codebase analysis with AST
- [**Technical Debt Gradient (TDG)**](./technical-debt-gradient.md) - Quantitative technical debt measurement
- [**SATD Detection**](./satd-detection.md) - Self-Admitted Technical Debt identification
<!-- TODO: Add dedicated documentation files for Complexity Analysis -->

### 🧬 Multi-Language Mutation Testing
Production-ready AST-based mutation testing quantifying test suite quality across 5 languages:
- [**TypeScript Mutation Testing**](./TYPESCRIPT-MUTATION-TESTING.md) - 11 operators including optional chaining, strict equality ⭐
- [**Python Mutation Testing**](./PYTHON-MUTATION-TESTING.md) - 9 operators including list comprehensions, decorators ⭐
- [**Go Mutation Testing**](./GO-MUTATION-TESTING.md) - 7 operators including defer, goroutines, channels ⭐
- [**C++ Mutation Testing**](./CPP-MUTATION-TESTING.md) - 7 operators including pointers, member access ⭐
- [**Rust Mutation Testing**](./RUST-MUTATION-TESTING.md) - 8 operators including ranges, patterns, borrows 🦀 **NEW!**

**Status:** 100% Complete - All 5 languages implemented with tree-sitter AST parsing

### 🌐 Protocol Support
- [**MCP Protocol**](./mcp-protocol.md) - Model Context Protocol implementation
- [**HTTP API**](../../rust-docs/http-api.md) - Not available: `pmat serve` serves MCP over HTTP
- [**CLI Interface**](../../rust-docs/cli-reference.md) - Command-line interface reference

### 📈 Visualization & Reporting
<!-- TODO: Add dedicated documentation for Mermaid Diagram Generation -->
<!-- TODO: Add dedicated documentation for DAG Visualization -->
<!-- TODO: Add dedicated documentation for Demo Mode -->

### 🏗️ Project Management
<!-- TODO: Add dedicated documentation for Scaffolding -->
<!-- TODO: Add dedicated documentation for Git Integration -->

### 🌐 Language Support
- **Rust** - Complete AST analysis with syn
- **TypeScript/JavaScript** - Full parsing via SWC
- **Python** - AST analysis with rustpython-parser
- **C/C++** - Tree-sitter based parsing with goto tracking
- **Kotlin** - Full AST support via tree-sitter-kotlin (with memory safety guarantees)
- **WebAssembly** - Binary (.wasm) and text format (.wat) analysis (v0.26.2)
- **AssemblyScript** - TypeScript-like syntax for WebAssembly (v0.26.2)
- **Cython** - Hybrid Python/C analysis

#### 🛡️ Memory Safety (v0.26.0)
All language parsers now include comprehensive memory safety protections:
- **Bounded parsing**: Maximum nodes, time limits, and file size restrictions
- **Iterative processing**: Prevents stack overflow in large codebases
- **Toyota Way methodology**: Five Whys root cause analysis for reliability

## 🚀 Quick Start

Each feature document includes:
- Overview and purpose
- Installation/setup (if needed)
- Usage examples
- Configuration options
- API reference
- Best practices
- Troubleshooting

## 📋 Index

| Feature | Status | Version | Description |
|---------|--------|---------|-------------|
| Refactor Auto | ✅ Stable | 0.26.3 | AI-powered automated refactoring |
| Single File Mode | ✅ Stable | 0.26.3 | Targeted incremental improvements |
| Makefile Linter | ✅ Stable | 0.26.1 | 50+ rules for Makefile quality |
| Emit-Refactor Engine | ✅ Stable | 0.26.1 | Dual-mode refactoring system |
| Deep Context | ✅ Stable | 0.26.0 | AST-based analysis |
| TDG Calculator | ✅ Stable | 0.26.0 | Technical debt metrics |
| Provability Analysis | ✅ Stable | 0.26.1 | Formal verification |
| MCP Protocol | ✅ Stable | 0.26.0 | AI agent integration |
| Kotlin AST Parser | ✅ Stable | 0.26.0 | Full AST with memory safety |
| Memory Safety | ✅ Stable | 0.26.0 | System stability guarantees |
| WebAssembly Support | ✅ Stable | 0.26.2 | WASM and AssemblyScript analysis |

## 🔗 Related Documentation

- [**Architecture Overview**](../architecture/ARCHITECTURE.md)
- [**Contributing Guide**](../../CONTRIBUTING.md)
- [**API Reference**](../api-guide.md)
- [Examples](../examples/)

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](../../contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --readme docs/features/README.md --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

## Contracts

pmat carries <!-- CONTRACT_COUNT_START -->194<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](../../contracts/). `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.
