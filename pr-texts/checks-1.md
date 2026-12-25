## Summary

### File issues without labels that the repository lacks (#2736)
`kaizen` gave its issues labels like `priority:high`. `gh` refuses a label that the repository does not have, so in most repositories no issue was created, and the command returned 0.

It asks for the labels first, leaves out the others and names them. An issue that is not created makes the command fail.

### Read the attributes of a test with a parser (#2736)
`mark` read the lines above a function as text. A test with only `#[quickcheck]` or `#[cfg_attr(…, test)]`, or with a long attribute that has a line ending in `{` or `;`, was not found, and the attributes of another function could count.

It reads the words of the file with the Rust parser that pmat already has, so a test in `proptest! { … }` is found as before. A reason with quotes is escaped.

### Apply the timeout, resolve a test to its own file (#2736)
`run --timeout` printed the time and never applied it. The run and all it started is stopped now, and the command fails.

`resolve-paths` found only functions whose line begins with `fn `, and took the last file with a function of that name, a copy in `target` too. It looks for tests only, uses the modules in the name to choose, and names the files when several are left.

### Check every crate of a workspace in CB-500 (#2739)
CB-501 to CB-530 read only the `src` folder of the project. A workspace whose code is in its members had no findings, whatever the members contain. They read the `src` of each member as well now, as far as `[workspace] exclude` allows, and name the file as seen from the project.

Closes #2736
Refs #2739

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
