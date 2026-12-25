## Summary

### Give each function its own complexity (#2718)
`context` and `analyze deep-context` counted keywords in the whole file and wrote the result to every function of it. `if (…) {` was a function in JavaScript.

The three hand-written counters are gone. JavaScript, TypeScript, Python and, in builds with `go-ast`, Go use the one behind `analyze complexity`. So does Lua, which showed the average of the file.

A function is looked up by its line, because a method is `m` in one list and `K::m` in the other. A file with the same name in another folder is another file now.

`[big-o: …]` was read off the cyclomatic complexity, and a file without a history had `[churn: low(1)]`. Both were not measured and are gone (Refs: GH-2747).

### Keep each function with its own score (#2716)
`analyze provability --high-confidence-only` removed the low scores but not the functions they belong to, and every report pairs the two lists by position. A function with 0.45 was shown with the 1.0 of another one, which was missing.

Both leave together now, in all five formats, and `total_functions` counts the functions in the report. A second copy of the handler with the same defect, used by a test only, calls the real one.

### Draw the calls between functions in `tdg --viz` (#2719)
The picture linked every function with every later one of the same file and called that a dependency, so the ranking of "critical" functions followed from the order in the file. The links are the calls that the function index finds now, also between files.

### Put the findings into the SARIF output (#2720)
`context --format sarif` had an empty list of results in every project, with `"executionSuccessful": true`. It is the output of `analyze deep-context` now: complexity, technical debt and dead code, only from the files of `--language`.

Closes #2716
Closes #2718
Closes #2719
Refs #2720

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
