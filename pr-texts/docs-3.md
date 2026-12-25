## Summary

### Remove the targets that cannot work, correct the others (#2727)
Seven targets called pmat with options it refuses. The targets of "Triple Interface Testing" asked `pmat serve` for /api/v1/..., which answers 404: the server speaks MCP and has no such addresses. The four `test-mutation-pmat-*` targets needed a command that a normal build lacks.

These targets and compare_mutation_results.sh are gone. The others use options that exist, and a test now gives every pmat command of the Makefile to the argument parser.

### Two short guides to CI and git hooks, all commands tested (#2727)
pmat refuses 11 of the 19 commands of ci-cd-tdg-integration.md, and the page listed settings that do not exist. github-actions-quality-gate.md had the same problem. Both are rewritten; the test of documented commands reads them now.

No command wrote the three files in templates/ci, and nothing filled in their placeholders. All 31 tests about them and about the hooks were marked `ignore` and called nothing: the hooks have real tests in hook_script_tests.rs.

### Connect Claude Code to the server that a normal build has (#2727)
CLAUDE_CODE_AGENT.md described `pmat agent` as production ready. A normal build refuses the command, and with `--features agent-daemon` the service runs in the foreground and its own `status` and `stop` do not find it. The page is now short: connect with `pmat --mode mcp`, and use a git hook or CI for checks that run without being asked.

The files for Homebrew, the AUR, Chocolatey and Debian named the same server and `quality-gate --strict`, which does not exist. The test of the Homebrew formula now asks the server for an answer.

### Correct the commands in fourteen short guides (#2727)
Each named an option or a command that pmat refuses, such as `context --include-churn` or `mcp-server`. The test that reads the documented commands covers these guides now. In the CUDA guide the hook gave all files to a command that takes one.

### Replace ten guides with short ones that were measured (#2727)
The pages about Java, Kotlin, Scala, WebAssembly, big-O, provability, deep context, the demo, clippy and stored grades listed commands, options and numbers that did not exist. The new ones hold only output that pmat really printed. The test of the documented commands reads them too.

Refs #2727

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
