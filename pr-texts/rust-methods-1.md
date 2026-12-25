## Summary
`pmat context` listed no method of a Rust type, and printed the complete source text of each `impl` block as its name, at line 0. The methods are there now as `Type::method`, and so are the default methods of a trait.

The lookup of lines gave a method the line of its declaration in the trait, when both are in one file, also in `analyze complexity`. A function with a `;` in its signature, as in `key: [u8; 4]`, ended on its first line. Both are right now.

Refs #2747

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
