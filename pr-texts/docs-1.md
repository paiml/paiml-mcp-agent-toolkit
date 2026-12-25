## Summary

### Rewrite the five pmat skills with commands that exist (#2727)
58 of their commands named something pmat does not have, for example `pmat analyze quality`, `pmat compare-debt` and `pmat generate-polyglot-report`, and the examples showed invented results. The new texts are short, and every command in them was run.

### Correct the pmat commands in the agent rules and reference pages (#2727)
The CLI reference listed 42 options that do not exist, and the agent rules and QUALITY.md recommended commands that pmat refuses.

### Give every documented pmat command to the argument parser (#2727)
Covers the skills, the agent rules, CLAUDE.md, README.md, QUALITY.md and the reference pages. A second test compares the option lists of the CLI reference with the program.

### Recommend only commands that pmat has (#2727)
CB-1620 recommended `pmat work migrate --seed-inherited-falsification`, CB-1624 `pmat work unbind`; neither exists. CB-1612, CB-1630 and CB-1636 now say that no command writes the file they wait for. After a blocked completion the advice names the claims that failed, not always `coverage,complexity`.

A test gives the commands in pmat's own messages and comments to the parser.

Refs #2727

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
