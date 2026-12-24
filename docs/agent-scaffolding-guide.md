# Agent Scaffolding

`pmat scaffold agent` creates a Rust project from one of four templates: `mcp-server`,
`state-machine`, `hybrid` or `calculator`.

```bash
pmat scaffold list-templates
pmat scaffold agent --name my_agent --template mcp-server
```

The [agent scaffolding guide](../examples/agent-scaffolding.md) describes the templates, the files
they create and the options.

Not implemented: `--interactive`, `--features` and templates of your own. pmat refuses them with
exit code 2.
