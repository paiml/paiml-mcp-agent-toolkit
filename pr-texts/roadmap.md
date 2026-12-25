## Summary

### Put the changelog entry under Unreleased (#2726)
`pmat work complete` wrote its entry at the end of CHANGELOG.md when the section was missing or empty, so also in a changelog that pmat had just made. It also removed the last line break and turned Windows line endings into Unix ones.

The entry now goes under its heading in "Unreleased", and a missing heading is added there. Every other byte stays.

### Print the format that was asked for, refuse an empty ticket name (#2726)
`roadmap status` replaced every format except json by the table before the code for yaml, csv, markdown and summary was reached. junit is refused now.

`maintain roadmap --health` has a table, json and yaml. It printed the table for any other format; it refuses those now, before --fix writes something.

`work start ""` made a ticket with an empty id.

Closes #2726

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
