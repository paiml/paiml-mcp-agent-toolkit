## Summary

### Refuse or apply the options that did nothing (#2721)
`--changed-since REV` with no changed file showed the whole repository, because an empty list of files means "no filter". It shows nothing now.

A `--coverage-file` that cannot be read left every function at 0 % coverage with exit code 0, and `--uncovered-only` looked like a project that is covered completely. Both are errors now, and the JSON has coverage numbers only for a function that was measured. The file may be LCOV, which was refused without a word.

`--min-pagerank` works without a text, too.

### Compare the line coverage with the limit (#2728)
`pmat quality-gates` compared `min_coverage` with the first percentage in the report of `cargo llvm-cov`, which is the coverage of regions. Every other command of pmat means lines, and so does the message now. A report without that number is a failure of its own, not a coverage of 0 %.

The documentation listed exit codes that pmat does not use: 3 for a missing template and 5 for an I/O error. It has the ones that pmat returns now.

### Describe every parameter and its default (#2728)
25 parameters of the MCP tools had no useful description, or did not say what happens without them. Two said something else than the tool does: `strict` of `quality_gate` asks for a score of 70 and grade B, and `top_files` of `analyze_big_o` and `analyze_complexity` counts functions.

The test that asks every tool for a description, which CI runs, asks every parameter as well now. `zero_satd_tolerance` of `pdmt_deterministic_todos` had no effect and has one.

Closes #2721
Closes #2728

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
