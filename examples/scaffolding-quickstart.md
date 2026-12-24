# Scaffolding Quick Start

## An MCP Agent

```bash
pmat scaffold agent --name my_agent --template mcp-server
cd my_agent
cargo test
```

The [agent guide](./agent-scaffolding.md) describes the four templates and the options.

## A WebAssembly Library

```bash
pmat scaffold wasm --name my_wasm
cd my_wasm
make test
```

The [WASM guide](./wasm-scaffolding.md) shows how to build the module.

## Look First

`--dry-run` shows what would be created and creates nothing:

```bash
pmat scaffold agent --name my_agent --template mcp-server --dry-run
pmat scaffold wasm --name my_wasm --dry-run
```

## Next Steps

```bash
# Write .pmat-gates.toml with the default limits, then run the gates
pmat quality-gates init
pmat quality-gates

# Install the git hooks; a hook that is not from pmat stays
pmat hooks install
```

## Help

```bash
pmat scaffold --help
pmat scaffold agent --help
pmat scaffold wasm --help
pmat scaffold list-templates
```
