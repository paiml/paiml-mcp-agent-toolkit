# pmat with Claude Code

Claude Code can call pmat's analyses itself. Connect it once:

```bash
claude mcp add pmat -- pmat --mode mcp
```

Then ask for what you need, for example "Which functions in src/ are the hardest to read?" or "Run the quality gate". Claude Code starts and stops the server itself. [pmat as an MCP server](https://github.com/paiml/paiml-mcp-agent-toolkit/blob/master/docs/mcp/README.md) describes the tools, other clients and what to do when no tools appear.

## Check every commit

To check code without being asked, use a git hook or CI instead of a program in the background:

```bash
pmat hooks install
```

- [Check the grade of every commit](https://github.com/paiml/paiml-mcp-agent-toolkit/blob/master/docs/guides/ci-cd-tdg-integration.md)
- [pmat in GitHub Actions](https://github.com/paiml/paiml-mcp-agent-toolkit/blob/master/docs/guides/github-actions-quality-gate.md)

## `pmat agent`

Earlier versions of this page described `pmat agent`, a service that watches a project in the background. It is not finished, and a normal build refuses it. With `--features agent-daemon`, `pmat agent start` runs in the foreground, and `pmat agent status` and `stop` do not find it. Its server, `pmat --mode mcp`, is not the one above.
