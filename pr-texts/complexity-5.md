## Summary

### Say which files are left out because of their language (#2733)
`context` and `analyze satd` left out files in some languages without a word, so a project in Kotlin looked like one without functions. They name the languages and the number of files on stderr now, and `query` does it when it builds its index.

The table in the README is compared with what the commands find in one small file per language. The default build keeps its languages.

### End Kotlin and Swift functions at their own end (#2756)
A method without a body, as in an interface or a protocol, took all the code up to the end of the next function. It is no longer listed. Neither is `fun interface`, and a default argument no longer counts as the body.

Closes #2733
Refs #2756

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
