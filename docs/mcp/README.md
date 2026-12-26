---
schema_version: "1.0"
kind: spec
entrypoints: [docs/mcp/TOOLS.md]
contract_count: 194
---

# pmat as an MCP server

An AI assistant can call pmat's analyses itself over the Model Context Protocol (MCP): search functions, measure complexity, run the quality gate.

## Connect

The client starts pmat and talks to it over stdin and stdout. There is no port. In the settings of the client:

```json
{
  "mcpServers": {
    "pmat": {
      "command": "pmat",
      "args": ["--mode", "mcp"]
    }
  }
}
```

In Claude Code, one command does the same:

```console
claude mcp add pmat -- pmat --mode mcp
```

To see whether the server answers, without a client:

```console
echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}' | pmat --mode mcp
```

## Tools

[TOOLS.md](TOOLS.md) lists every tool with its inputs. A test compares its numbers with the server. The most useful ones to start with:

| Tool | What for |
|---|---|
| `pmat_query_code` | find functions by what they do |
| `pmat_get_function` | read one function with its measurements |
| `analyze_complexity` | find the functions that are hard to read |
| `quality_gate` | pass or fail for the project |

## Problems

- The client shows no tools: run the test above. If it prints nothing, the client may find another `pmat` first; use the full path from `which pmat`.
- `pmat agent mcp-server` is a different server with four tools, and it needs a build with `--features agent-daemon`.

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](../../contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --readme docs/mcp/README.md --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

## Contracts

pmat carries <!-- CONTRACT_COUNT_START -->194<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](../../contracts/). `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.
