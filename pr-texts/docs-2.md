## Summary

### Remove links that lead nowhere, and two documents without evidence (#2727)
docs/BENCHMARKS.md and docs/ml/REPRODUCIBILITY.md held numbers that no script measures; the maintainer decided on 2026-12-24 to delete them. 25 links to files and pages that do not exist are corrected or removed.

### Replace the complexity example with a short one (#2727)
The old one had 550 lines, recommended `--ml`, which pmat refuses, and stated a complexity of "~25+" where pmat measures 39. One function was over the limit, so the complexity check refused every change to the file. The new example stays below it.

### One short guide to semantic search, without OpenAI (#2727)
Seven pages described a service pmat does not use, with prices and an API key, and 32 of their commands were refused. The guide lists what the commands do today, the architecture page describes the code that exists, and the test for documented commands reads both.

### A TDG guide in which every command and setting works (#2727)
20 of its 31 commands were refused, it described six MCP tools that do not exist, and its settings file was refused for a missing field.

### Describe the server that runs, and link its tested tool list (#2727)
The page named four tools that do not exist, missed five that do, and started a server that a normal build does not contain.

### List the interfaces pmat has (#2727)
The overview described a REST interface, logins and a terminal interface that do not exist, and gave speeds nobody measured.

Refs #2727

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
