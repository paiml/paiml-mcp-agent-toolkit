## Summary
CB-900 and `validate-docs` skipped the lines with ``` and read what is between them, so a link in an example was reported as broken. Links in inline code were read as well.

Seven places had their own idea of where a code block ends. They share one now: only a fence of the same character that is at least as long ends a block. With it `repo-score --update-badge` no longer takes a comment in a longer block, or in an indented one, for the title.

Refs #2739

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
