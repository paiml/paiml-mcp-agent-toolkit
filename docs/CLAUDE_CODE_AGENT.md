# pmat with Claude Code

Claude Code can call pmat's analyses itself. Connect it once:

```bash
claude mcp add pmat -- pmat --mode mcp
```

Then ask for what you need, for example "Which functions in src/ are the hardest to read?" or "Run the quality gate". Claude Code starts and stops the server itself. [pmat as an MCP server](mcp/README.md) describes the tools, other clients and what to do when no tools appear.

## Check every commit

To check code without being asked, use a git hook or CI instead of a program in the background:

```bash
pmat hooks install
```

- [Check the grade of every commit](guides/ci-cd-tdg-integration.md)
- [pmat in GitHub Actions](guides/github-actions-quality-gate.md)

## Removed agent daemon

Earlier versions of this page described the background agent daemon subcommand (`agent`, gated behind `--features agent-daemon`). It was unfinished and removed in v3.77.0; use `MCP_VERSION=1 pmat` or `pmat --mode mcp` for the MCP server described above.
