# Project Scaffolding and Maintenance

## Scaffolding

```bash
pmat scaffold list-templates
pmat scaffold agent --name my_agent --template mcp-server
pmat scaffold wasm --name my_wasm
```

- [Agent guide](../../examples/agent-scaffolding.md): the four templates, their files and the options
- [WebAssembly guide](../../examples/wasm-scaffolding.md)

`--dry-run` shows what would be created. With `--force`, pmat writes into an existing directory and
keeps every file it replaces as `<file>.pmat-backup`.

## The Roadmap

`pmat maintain roadmap` compares `ROADMAP.md` with one file for each ticket in `docs/tickets`:

```markdown
### Sprint 1: First release

- [x] TICKET-PMAT-1001: Read the configuration
- [ ] TICKET-PMAT-1002: Write the report
```

A ticket file says in its first ten lines how far the ticket is, for example `**Status**: GREEN`.
The first word counts: `GREEN`, `COMPLETE` and `DONE` are finished; `RED`, `TODO`, `OPEN`,
`PLANNED`, `YELLOW`, `REFACTOR` and `IN PROGRESS` are not. With any other word pmat does not
compare the ticket, and says so.

```bash
# How many tickets of each sprint are finished
pmat maintain roadmap --health

# Compare the checkboxes with the ticket files; a missing file is an error (exit code 1)
pmat maintain roadmap --validate

# Correct the checkboxes, or only show the changes
pmat maintain roadmap --fix --dry-run
pmat maintain roadmap --fix

# Create the ticket files that are missing
pmat maintain roadmap --generate-tickets
```

Without a ticket in the roadmap, `--validate`, `--fix` and `--generate-tickets` fail with exit
code 5. `--roadmap <FILE>` and `--tickets-dir <DIRECTORY>` name other places.

## Project Health

```bash
pmat maintain health                                    # Only the build
pmat maintain health --check-tests --check-complexity   # The checks you name
pmat maintain health --all                              # Build, tests, coverage, complexity, debt
```

The exit code is 1 when a check fails, or when none of them could run.

## Quality Gates

```bash
pmat quality-gates init       # Write .pmat-gates.toml with the default limits
pmat quality-gates show
pmat quality-gates validate
pmat quality-gates            # Run clippy, the tests, coverage and complexity
pmat quality-gates --json
```

## Git Hooks

```bash
pmat hooks install
pmat hooks status
pmat hooks uninstall
```

`hooks install` keeps a hook that pmat did not write, and says so. `--force` replaces it and saves
yours as `<hook>.pmat-backup`; `pmat hooks uninstall --restore-backup` puts it back.

## MCP

The MCP server offers `scaffold_project` and the other tools in the [tool list](../mcp/TOOLS.md).
`pmat maintain` has no MCP tool.
