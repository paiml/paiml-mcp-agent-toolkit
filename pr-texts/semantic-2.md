## Summary

### List a function once and print JSON for `similar` (#2724)
The mixed search joined its two lists by line on one side and by name on the other, so nothing ever matched and a function that both searches found was listed twice. A line with the words belongs to the function around it now.

`semantic similar --format json` printed text, and it did not know a file whose path was written in another way than in the index (`src/lib.rs` and `./src/lib.rs`).

### Index a file once, however its path is written (#2724)

Closes #2724

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
