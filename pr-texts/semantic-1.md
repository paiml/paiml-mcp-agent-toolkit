## Summary

### Save the word statistics that a vector search needs (#2724)
`semantic search --search-mode vector` gave every result the score 0. The vector of a query is weighted by how rare its words are in the index, and these numbers existed only in the process that built the index. They are saved with it now. An index of 3.75.1 or older is not used; `pmat embed sync` builds a new one.

- `add_two` and `addTwo` are two words each, so "add two" finds them.
- A word that is in every function keeps some weight; in a small project that is nearly every word.
- `embed sync` updates a function that has changed or moved. It kept the old vector and lines, because the name was known.

### Measure AssemblyScript files instead of printing constants (#2717)
`analyze assembly-script` printed the same numbers for every file: cyclomatic 5, cognitive 5, loop depth 1, memory pressure 1.00 and 5000 gas. Its functions are now counted like those of a TypeScript file, whose syntax it has. The values that nothing measured are gone from the text, the JSON and the SARIF report.

`analyze web-assembly --complexity` made its numbers for a text module out of the number of lines and the word `func`. It counts the branches and loops now.

The total of a file without a branch had cognitive 1 in every language but Rust, while each of its functions had 0. It is the sum now.

Refs #2724
Refs #2717

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
