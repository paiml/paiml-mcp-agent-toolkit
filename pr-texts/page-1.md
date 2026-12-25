## Summary

### Check every WASM file, and count code after a test module (#2739)
`showcase` read the first `.wasm` file and reported its result for the project, so a later file over its budget was not noticed. All files are checked now, and a failure names its file.

The numbers of a source file ended at its first `#[cfg(test)]`. With a `mod tests;` at the top a file had one line and grade A. Only the item with the attribute is left out now.

### Name the grade and the contracts on the page for what they are (#2739)
The page called its own grade "TDG", although it is not the grade of `pmat tdg`, and a file whose contract names a Lean file "LEAN PROVEN", although pmat runs no proof.

The WASM file is rebuilt from this source.

Closes #2739

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
