# How to use pmat

| You want to | Use |
|---|---|
| run it in a terminal, a script or CI | the command line |
| let an AI assistant use it on this computer | MCP over stdin and stdout |
| let an assistant on another computer use it | MCP over HTTP |
| call it from a Rust program | the library |

## Command line

```bash
pmat analyze complexity --top-files 10
pmat analyze complexity --format json | jq '.summary'
pmat quality-gate --fail-on-violation
```

`--format json` is the stable form for scripts. `quality-gate` ends with an error when a check fails. All commands: [CLI reference](../cli-reference.md).

## MCP

The assistant starts pmat itself:

```bash
pmat --mode mcp
```

[The MCP page](../mcp/README.md) shows the settings and the tools.

Over HTTP the server offers the same tools. It prints the address, a token and the line that connects Claude Code:

```bash
pmat serve --port 8080
```

It answers only on this computer unless you pass `--host`. For another address you set the token yourself in `PMAT_MCP_HTTP_TOKEN`. There is no REST interface.

## Library

```bash
cargo add pmat
```

The documentation is on [docs.rs](https://docs.rs/pmat). The library is large and changes with every version, so prefer the command line with `--format json` unless you need it.

## Browser

`pmat demo` shows a project in the browser. It needs a build with `--features demo`.
