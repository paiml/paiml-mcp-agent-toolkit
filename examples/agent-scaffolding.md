# Agent Scaffolding Guide

`pmat scaffold agent` creates a small Rust project for an agent.

## Quick Start

```bash
pmat scaffold agent --name my_agent --template mcp-server
cd my_agent
cargo test
cargo run
```

`my_agent` is an MCP server on standard input and output. It has one example tool, `analyze`.
Your logic goes into `src/agent/core.rs`, more tools go into `src/mcp/tools.rs`, and
`src/mcp/server.rs` registers them.

## Templates

`pmat scaffold list-templates` lists them.

| Template | What you get | Files |
|---|---|---|
| `mcp-server` | An MCP server with one example tool | `Cargo.toml`, `README.md`, `.pmat/`, `src/main.rs`, `src/agent/`, `src/mcp/`, `src/quality/` (not with `--quality standard`), `tests/integration.rs`, `tests/deterministic.rs` |
| `state-machine` | States, transitions and invariants, with tests | `Cargo.toml`, `src/main.rs`, `src/agent/`, `tests/invariants.rs`, `tests/state_transitions.rs` |
| `hybrid` | A deterministic core and a probabilistic wrapper around it | `Cargo.toml`, `src/main.rs`, `src/core.rs`, `src/wrapper.rs` |
| `calculator` | A deterministic calculator | `Cargo.toml`, `src/main.rs` |

`hybrid` needs both of its options. Their text is not used yet:

```bash
pmat scaffold agent --name analyzer --template hybrid \
  --deterministic-core "rules" \
  --probabilistic-wrapper "llm"
```

## Options

- `--name <NAME>`: letters, digits and underscores
- `--template <TEMPLATE>`: one of the four templates
- `--output <PATH>`: the directory of the project; without it, a directory with the name of the agent
- `--dry-run`: show what would be created, and create nothing
- `--force`: write into an existing directory; a file that is replaced is kept as `<file>.pmat-backup`
- `--quality <LEVEL>`: `standard`, `strict` (default) or `extreme`; only for `mcp-server`

`--quality` chooses the limits in `.pmat/quality-gates.toml` of the new project. pmat does not
check them by itself.

| Level | Cyclomatic complexity | Cognitive complexity | Line coverage |
|---|---|---|---|
| `standard` | 20 | 15 | 70% |
| `strict` | 15 | 10 | 80% |
| `extreme` | 10 | 7 | 90% |

`--features`, `--interactive` and templates of your own are not implemented. pmat refuses them
with exit code 2.

## Troubleshooting

- **"Directory already exists"**: choose another `--output`, or use `--force`.
- **"there is no template"**: run `pmat scaffold list-templates`.

## More Information

- [Quick Start Guide](./scaffolding-quickstart.md)
- [Examples README](./README.md)
