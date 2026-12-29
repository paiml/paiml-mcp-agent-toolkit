---
schema_version: "1.0"
kind: cli
entrypoints: [src/bin/pmat.rs]
contract_count: 190
---

<h1 align="center">PMAT</h1>

<p align="center">
  <img src="docs/images/pmat-logo.svg" alt="PMAT" width="500">
</p>

<p align="center">
  <strong>Zero-configuration AI context generation for any codebase</strong>
</p>

<div align="center">

[![Crates.io](https://img.shields.io/crates/v/pmat.svg)](https://crates.io/crates/pmat)
[![Documentation](https://docs.rs/pmat/badge.svg)](https://docs.rs/pmat)
[![CI](https://github.com/paiml/paiml-mcp-agent-toolkit/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/paiml/paiml-mcp-agent-toolkit/actions/workflows/ci.yml?query=branch%3Amaster)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![MSRV](https://img.shields.io/badge/MSRV-1.91-orange.svg)](https://www.rust-lang.org)
[![CHANGELOG](https://img.shields.io/badge/changelog-Keep%20a%20Changelog-blue)](CHANGELOG.md)

[Installation](#installation) | [MCP Server](#mcp-server) | [Usage](#usage) | [Features](#features) | [Examples](#examples) | [Documentation](https://paiml.github.io/pmat-book/)

</div>

<p align="center">
  <img src="docs/images/pmat-showcase-3d.png" alt="PMAT 3D WebGPU/WebGL2 Codebase Visualization powered by pure-Rust aprender-present WASM" width="100%">
</p>

```console
# Explore any repository in 3D (WebGPU, WebGL2 or Canvas2D, drawn by pure-Rust WASM)
pmat showcase --webgpu --out ./showcase && pmat showcase --serve ./showcase
```

---

## Table of Contents

- [What is PMAT?](#what-is-pmat)
- [Installation](#installation)
- [MCP Server](#mcp-server)
- [Usage](#usage)
- [Features](#features)
- [Architecture](#architecture)

## What is PMAT?

**PMAT** (Pragmatic Multi-language Agent Toolkit) provides everything needed to analyze code quality and generate AI-ready context:

- **Context Generation** - Deep analysis for Claude, GPT, and other LLMs
- **Technical Debt Grading** - A+ through F scoring with six weighted metrics
- **Repository Scoring** - `pmat repo-score` (0-100) for any repository, `pmat rust-project-score` (11 categories) for Rust projects
- **Git History RAG** - Search across commit history, fused with the code results (RRF)
- **Semantic Search** - Natural language code discovery with local TF-IDF embeddings
- **Compliance Governance** - More than 200 checks across code quality, best practices, and reproducibility
- **Design by Contract** - Toyota Way contract profiles with checkpoint validation and rescue protocols
- **Autonomous Kaizen** - Toyota Way continuous improvement: auto-fix, commit, and a GitHub issue for what is left
- **MCP Integration** - 21 tools for Claude Code, Cline, and AI agents over **stdio and HTTP** (identical surfaces) — see [MCP Server](#mcp-server)
- **Quality Gates** - Pre-commit hooks, CI/CD integration, `.pmat-gates.toml` config
- **Languages** - Rust, Python, TypeScript, JavaScript, C, C++, Lua and Lean; Go, Java, C# and others in part, see [Supported Languages](#supported-languages)

Part of the [PAIML Stack](https://github.com/paiml), following Toyota Way quality principles (Jidoka, Genchi Genbutsu, Kaizen).

### Annotated Code Search

<div align="center">
  <img src="docs/images/pmat-query-screenshot.png" alt="Search results in a terminal: two functions with their grade, complexity, callers and source" width="800">
  <p><em><code>pmat query "cache invalidation" --churn --duplicates --entropy --faults --limit 2</code></em></p>
</div>

Every result shows its TDG grade, Big-O complexity, callers and callees, and syntax-highlighted source, plus git churn, code clones, pattern diversity, and fault annotations where there are any.

## Installation

```console
# Install from crates.io
cargo install pmat
```

> **Note for macOS Users:** If you experience issues installing via `rustup`, we recommend installing/updating Rust using Homebrew: `brew install rust` before running `cargo install pmat`.

```console
# Or from source (latest)
git clone https://github.com/paiml/paiml-mcp-agent-toolkit
cd paiml-mcp-agent-toolkit && cargo install --path .
```

## MCP Server

One binary serves **three surfaces**. The two MCP surfaces share one tool registry, so they
offer the same 21 tools. The CLI has more commands than that.

| Surface | Start it with | Use it when |
|---------|---------------|-------------|
| **CLI** | `pmat analyze complexity --path .` | A human or a shell script reads the output. |
| **MCP over stdio** | `pmat --mode mcp` | An MCP client launches `pmat` itself as a subprocess — Claude Code, Claude Desktop, Cline. One client, one process, no port, no token. |
| **MCP over HTTP** | `pmat serve --transport http --port 8765` | One long-lived server that several clients — or another machine — talk to. Streamable HTTP, bearer auth. |

> **New in 3.32.0:** `mcp-http` moved into the **default** feature set. `cargo install pmat`
> now gives you the HTTP transport; the old `--features mcp-http` dance is gone. Compiling
> the transport in does not open a socket — only `pmat serve` binds one.

### Quickstart — stdio

Claude Code launches `pmat` as a subprocess. Nothing to keep running, nothing to authenticate.

```console
cargo install pmat
claude mcp add --scope user pmat -- pmat --mode mcp
claude mcp list
# pmat: pmat --mode mcp - ✔ Connected
```

Claude Desktop takes the same command as JSON, in its own `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "pmat": { "command": "pmat", "args": ["--mode", "mcp"] }
  }
}
```

For clients that cannot pass flags, `MCP_VERSION=1 pmat` starts the identical server.
Smoke-test the stdio surface without any client at all:

```console
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}' \
  | pmat --mode mcp 2>/dev/null | jq -r '.result.tools | length'
# 21
```

### Quickstart — HTTP

One server, many clients. Copy-paste the whole block:

```console
cargo install pmat

export PMAT_MCP_HTTP_TOKEN='pmat-mcp-demo-token-0123456789'   # >= 16 chars; use your own
pmat serve --transport http --port 8765 &
#   pmat MCP (streamable HTTP) listening on http://127.0.0.1:8765/
#     auth: Bearer, from PMAT_MCP_HTTP_TOKEN; unauthenticated requests get 401
#     tools: 21
sleep 2

claude mcp add --scope user --transport http pmat http://127.0.0.1:8765/ \
  --header "Authorization: Bearer $PMAT_MCP_HTTP_TOKEN"
claude mcp list
# pmat: http://127.0.0.1:8765/ (HTTP) - ✔ Connected
```

The server binds `127.0.0.1` unless you pass `--host`. To reach it from another machine, bind an
externally routable address and treat `PMAT_MCP_HTTP_TOKEN` as a real secret — the tool
surface can read and analyse any path the server process can read.

### Four gotchas that cost an hour each

**1. MCP is served at the root path `/`, not `/mcp`.** There is no path prefix.

```console
for p in / /mcp /health; do
  printf '%-7s %s\n' "$p" "$(curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:8765$p" \
    -H "Authorization: Bearer $PMAT_MCP_HTTP_TOKEN" \
    -H "Content-Type: application/json" \
    -H "Accept: application/json, text/event-stream" \
    -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}')"
done
# /       200
# /mcp    404
# /health 404
```

The health endpoint is `GET /healthz`. It needs no token and answers `ok` while the process
is serving. On Ctrl-C or `SIGTERM` the server lets running requests finish, for up to 10
seconds, and exits.

**2. Every request needs a bearer token of at least 16 characters.** Set
`PMAT_MCP_HTTP_TOKEN`; with a shorter value the server refuses to start. With no value, a
server on `127.0.0.1` makes one up for that process and prints it, and a server on any
other address refuses to start (`pmat mcp token` prints a fresh one). There is no way to
serve without a token. Requests with no token, or a wrong one, get `401`.

```console
PMAT_MCP_HTTP_TOKEN=too-short-123 pmat serve --transport http --port 8765
# Error: PMAT_MCP_HTTP_TOKEN must be at least 16 characters; got 13
```

**3. Hand-rolled clients must send `Accept: application/json, text/event-stream`.** The
streamable transport rejects the request without it, and `curl -f` turns that into an
empty string with no message — so probe with plain `curl -s` while debugging.

```console
curl -s -w '\n-> HTTP %{http_code}\n' -X POST http://127.0.0.1:8765/ \
  -H "Authorization: Bearer $PMAT_MCP_HTTP_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
# {"jsonrpc":"2.0","error":{"code":-32700,"message":"Accept header must include application/json or text/event-stream"},"id":null}
# -> HTTP 406
```

**4. The readiness probe is `/healthz`.** `GET /health` is a `404`, so a `curl -f
.../health` readiness loop never turns green and never says why. To check that MCP
itself answers, probe with a real `tools/list` call:

```console
curl -s -X POST http://127.0.0.1:8765/ \
  -H "Authorization: Bearer $PMAT_MCP_HTTP_TOKEN" \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}' \
  | jq -r '.result.tools | length'
# 21
```

No MCP session id is involved: `initialize` returns no `Mcp-Session-Id` header, and
`tools/call` works directly — with or without a preceding `initialize`.

### HTTP is not a reduced surface

Both transports are built from the same registry, so HTTP serves **all 21 tools, not a
subset**. The `tools/list` payloads are byte-identical:

```console
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"p","version":"1"}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
  | pmat --mode mcp 2>/dev/null \
  | jq -Sc 'select(.id==2)|.result.tools|sort_by(.name)' > /tmp/pmat-stdio-tools.json

curl -s -X POST http://127.0.0.1:8765/ \
  -H "Authorization: Bearer $PMAT_MCP_HTTP_TOKEN" \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}' \
  | jq -Sc '.result.tools|sort_by(.name)' > /tmp/pmat-http-tools.json

cmp /tmp/pmat-stdio-tools.json /tmp/pmat-http-tools.json && echo "identical"
# identical
```

The 21, in the order of the manifest:

- **Code search**: `pmat_query_code`, `pmat_get_function`, `pmat_find_similar`, `pmat_index_stats`
- **Proofs**: `proof_status`
- **Analysis**: `analyze_complexity`, `analyze_satd`, `analyze_dead_code`, `analyze_dag`,
  `analyze_deep_context`, `analyze_big_o`, `analyze_reachability`, `analyze_hardcoded_paths`,
  `analyze_vacuous_tests`
- **Quality**: `quality_gate`, `quality_check_content`, `quality_proxy` (the old name of
  `quality_check_content`, kept for one release)
- **Planning, git and generation**: `pdmt_deterministic_todos`, `git_operation`,
  `generate_context`, `context_summary`

Names and descriptions are also committed as [`mcp.json`](mcp.json) at the repository root,
written from the server's own registrations by `pmat mcp manifest --write`. `pmat comply check`
(CB-1656) fails when the names in that file and the tools the server registers differ.

### Transports that are not implemented

`--transport` also accepts `web-socket`, `http-sse`, `both` and `all`. None of them are
implemented; each exits `2` with a message saying so. `http` is the only value that
serves.

```console
pmat serve --transport web-socket --port 8765
# error: pmat serve --transport websocket is not yet implemented
```

There is no `stdio` value for `--transport` — passing one is a clap error. Stdio is
`pmat --mode mcp`.

## Usage

```console
# Generate AI-ready context
pmat context --output context.md --format llm-optimized

# Analyze code complexity
pmat analyze complexity

# Grade technical debt (A+ through F)
pmat analyze tdg

# Score repository health
pmat repo-score

# Pre-flight check before committing: format, complexity, satd, clippy, tests
pmat verify --format json

# Start the MCP server over stdio, for Claude Code, Cline, etc. (see "MCP Server" above)
pmat --mode mcp
```

### Autonomous-agent pre-flight (`pmat verify`)

`pmat verify` runs five stages — **format, complexity, satd, clippy, tests** — and stops at the first one that fails, with machine-readable output, so an agent finds these failures before it commits. Your CI may check more than this. The canonical loop: edit, run `pmat verify --format json`, fix what is red, commit when it is green. See [`docs/agent-instructions/autonomous-verify-loop.md`](docs/agent-instructions/autonomous-verify-loop.md).

## Features

### Context Generation

Generate comprehensive context for AI assistants:

```console
pmat context                           # Basic analysis
pmat context --format llm-optimized    # AI-optimized output
```

### Technical Debt Grading (TDG)

Six metrics, weighted by default as structural complexity 25, semantic complexity 20, duplication 20,
coupling 15, documentation 10 and consistency 10:

```console
pmat analyze tdg                       # Project-wide grade
pmat analyze tdg --include-components  # Per-component breakdown
pmat tdg baseline create               # Write a baseline to .pmat-baseline.json
pmat tdg check-regression --baseline .pmat-baseline.json  # Compare with it
```

**Grading Scale:**
- **A+/A**: Excellent quality, minimal debt
- **B+/B**: Good quality, manageable debt
- **C+/C**: Needs improvement
- **D/F**: Significant technical debt

### Supported Languages

What a normal `cargo install pmat` finds in each language:

| Language | `context` and `query` | `analyze complexity` | `analyze satd` |
|---|---|---|---|
| Rust, Python, TypeScript, JavaScript, Go, C, C++ | yes | yes | yes |
| Lua, Lean | yes | yes | no |
| Java, C#, Kotlin, Swift, Ruby, PHP | no | yes | yes |
| Scala, Haskell, OCaml | no | no | yes |

`cargo install pmat --features java-ast,csharp-ast,shell-ast` adds Java, C# and Bash to `context`.

`analyze complexity` reads Rust, Python, TypeScript, JavaScript, Go, C, C++ and Lua from the syntax tree. The
other languages are read word by word, and the JSON calls such a file `"analysis": "heuristic"`.

### Repository Health Scoring

`repo-score` grades any repository from 0 to 100. `rust-project-score` grades a Rust project in 11
categories and leaves out the ones that do not apply to it:

```console
pmat repo-score                        # Scan HEAD only
pmat repo-score --deep                 # Scan the whole git history
pmat rust-project-score                # Fast mode, skips the expensive checks
pmat rust-project-score --full         # Includes the expensive checks
```

### Workflow Prompts

Pre-configured AI prompts enforcing EXTREME TDD:

```console
pmat prompt show --list                # Available prompts
pmat prompt show code-coverage         # 85%+ coverage enforcement
pmat prompt show debug                 # Five Whys analysis
pmat prompt show quality-enforcement   # All quality gates
```

### Git History RAG

Search git history by intent, with local TF-IDF embeddings:

```console
# Fuse git history into code search
pmat query "fix memory leak" -G

# Search with churn, clones, entropy, faults
pmat query "error handling" --churn --duplicates --entropy --faults
```

```console
# Run the example
cargo run --example git_history_demo
```

### Git Hooks

Automatic quality enforcement:

```console
pmat hooks install                     # Install pre-commit hooks
pmat hooks install --tdg-enforcement   # With TDG quality gates
pmat hooks status                      # Check hook status
```

### Compliance Governance (`pmat comply`)

More than 200 automated checks across code quality, best practices, and governance:

```console
pmat comply check                      # Run all compliance checks, exit 1 if one fails
pmat comply check --strict             # Also exit 2 when there are only warnings
pmat comply check --format json        # Machine-readable output
pmat comply migrate                    # Update to latest version
```

**Key Checks:**
- **CB-200**: TDG Grade Gate — blocks on definitions below the minimum grade (default `A`). Reads the index `pmat query` built in `.pmat/context.db`; when there is none it builds its own in your user cache directory, never in the project
- **CB-304**: No dead code, except what `.pmat-dead-code.toml` lists. The compiler judges Rust, so there it runs with `--checks CB-304`
- **CB-305**: Limit for Rust code that is commented out
- **CB-306**: No function that stands in the project twice, also with other names of variables, except what `.pmat-duplicates.toml` lists
- **CB-400**: Shell/Makefile quality via bashrs
- **CB-500**: Rust best practices (30+ patterns)
- **CB-600**: Lua best practices
- **CB-900**: Markdown link validation
- **CB-1000**: MLOps model quality

**Provable-Contracts Enforcement (CB-1200..1210):**
- **CB-1208**: Binding existence — verifies `binding.yaml` functions exist in `src/`, detects ghost bindings (L0-L3 enforcement levels)
- **CB-1209**: Contract trait enforcement — needs an `impl` of each of the 13 kernel traits in `tests/contract_traits.rs`
- **CB-1210**: Precondition quality — flags mass-generated boilerplate, and names contracts without postconditions

Configure via `.pmat.yaml`:

```yaml
comply:
  thresholds:
    min_tdg_grade: "A"          # CB-200 floor; `.pmat-gates.toml` [tdg] min_grade overrides this
    pv_lint_is_error: true        # CB-1201: FAIL on pv lint failure
    min_binding_existence: 95     # CB-1208: 95% binding verification
    require_all_traits: true      # CB-1209: 13/13 traits required
    min_kani_coverage: 20         # CB-1206: minimum Kani proof %
```

### Infrastructure Score (`pmat infra-score`)

CI/CD quality scoring (0-100 + 12 bonus for provable-contracts):

```console
pmat infra-score                       # Text output
pmat infra-score --format json         # Machine-readable
pmat infra-score -v --failures-only    # Show only failing checks
```

**Categories:** Workflow Architecture (25pts), Build Reliability (25pts),
Quality Pipeline (20pts), Deployment & Release (15pts), Supply Chain (15pts),
Provable Contracts bonus (12pts).

### Document Search (`pmat query`)

`pmat query` searches documentation files (Markdown, text, YAML) alongside code:

```console
pmat query "authentication"                 # Code and documents
pmat query "deployment" --docs-only         # Only documentation
pmat query "API endpoints" --no-docs        # Only code
```

### Autonomous Kaizen (`pmat kaizen`)

Toyota Way continuous improvement — scan, fix, commit, and file GitHub issues for what is left. Your own uncommitted changes are neither undone nor committed:

```console
pmat kaizen --dry-run                  # Scan only (no changes)
pmat kaizen                            # Fix, commit, file issues (--no-commit, --no-issues)
pmat kaizen --push                     # Also push the commit
pmat kaizen --format json -o report.json  # CI/CD integration

# Cross-stack mode: scan all crates of the stack in one invocation
pmat kaizen --cross-stack --dry-run    # Scan all crates
pmat kaizen --cross-stack              # Fix and commit per crate
pmat kaizen --cross-stack -f json      # Grouped JSON report
```

### Function Extraction (`pmat extract`)

Extract function boundaries with metadata:

```console
pmat extract --list src/lib.rs         # Function/struct/enum/trait boundaries, as JSON
```

## Examples

### Generate Context for AI

```console
# For Claude Code
pmat context --output context.md --format llm-optimized

# With semantic search
pmat embed sync --path ./src
pmat semantic search "error handling patterns"
```

### CI/CD Integration

```yaml
# Add to your CI pipeline
steps:
  - uses: actions/checkout@v4
  - run: cargo install pmat
  - run: pmat tdg check-quality --min-grade B --fail-on-violation
```

### Quality Baseline Workflow

```console
# 1. Create baseline
pmat tdg baseline create --output .pmat/baseline.json

# 2. Check for regressions
pmat tdg check-regression \
  --baseline .pmat/baseline.json \
  --max-score-drop 5.0 \
  --fail-on-regression
```

## Architecture

```
pmat/
├── src/
│   ├── cli/          Command handlers and dispatchers
│   ├── services/     Analysis engines (TDG, SATD, complexity, agent context)
│   ├── mcp_pmcp/     MCP server, over stdio and HTTP
│   └── models/       Configuration and data models
├── examples/         113 examples
└── docs/
    └── specifications/  Technical specs
```

## Quality

| Metric | Value |
|--------|-------|
| Tests | Run on every pull request and every change to `master`; the CI badge at the top shows the latest result |
| Coverage | CI fails when line coverage drops below the floor in [`.coverage-baseline.txt`](.coverage-baseline.txt) |
| Binary size | Checked on every change to `master` against the band in [`binary_size_band.rs`](https://github.com/paiml/paiml-mcp-agent-toolkit/blob/master/tests/modules/binary_size_band.rs) |
| Languages | [8 for context and search, more for complexity and debt markers](#supported-languages) |
| MCP Tools | 21 available |

## Sovereign Stack

PMAT is built on the PAIML Sovereign Stack, a set of Rust libraries. [`Cargo.toml`](Cargo.toml) has the versions:

| Library | Used for |
|---------|----------|
| [aprender](https://crates.io/crates/aprender) | Machine learning: text similarity, clustering, classification |
| [aprender-graph](https://crates.io/crates/aprender-graph) | CSR graph database (PageRank, Louvain) |
| [aprender-rag](https://crates.io/crates/aprender-rag) | Vector store and rank fusion for search |
| [aprender-present-scene3d](https://crates.io/crates/aprender-present-scene3d) | 3D view of `pmat showcase` |
| [aprender-contracts](https://crates.io/crates/aprender-contracts) | Provable contracts (with `aprender-contracts-macros`) |
| [aprender-compute](https://crates.io/crates/aprender-compute) | SIMD and GPU compute (lib `trueno`, optional) |
| [pmcp](https://crates.io/crates/pmcp) | MCP protocol SDK (streamable HTTP transport) |

## Documentation

- [PMAT Book](https://paiml.github.io/pmat-book/) - Complete guide
- [API Reference](https://docs.rs/pmat) - Rust API docs
- [MCP Tools](docs/mcp/TOOLS.md) - MCP integration guide
- [Specifications](docs/specifications/) - Technical specs
- 🤖 [Coursera Hugging Face AI Development Specialization](https://www.coursera.org/specializations/hugging-face-ai-development) - Build Production AI systems with Hugging Face in Pure Rust

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, testing, and pull request guidelines.

## See Also

- [Cookbook](examples/) — 113 examples

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

The test suite reads this file too: `src/cli/readme_commands_tests.rs` gives every `pmat` command shown here to the real argument parser, and compares the MCP tool counts and names with the ones the server registers.

## Contracts

`pmat` carries <!-- CONTRACT_COUNT_START -->190<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](contracts/) in its repository. `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.

## License

MIT License - see [LICENSE](LICENSE) for details.

---

<div align="center">
  <sub>Built with Extreme TDD | Part of <a href="https://github.com/paiml">PAIML</a></sub>
</div>
