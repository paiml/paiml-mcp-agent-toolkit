## Summary

### Count what was measured, and name a failed analysis (#2722)
- `analyze complexity` removed the files below the limits before it counted, so its totals were 0 when no function was above them.
- `analyze comprehensive` took the maximum of the functions above its limit, so it was 0 next to an average of 1.2.
- A failed analysis was one line on stderr, and the quality score came from the rest. The report names it now and has no score.

### Nest Python code by its indentation (#2722)
A `:` opened a block that only an empty line closed, so every Python block counted as nested in the one before: six `if` in a row were 27, and 12 in JavaScript. The indentation decides now. An empty line closes nothing any more; it did in every language, which made the numbers there too low.

### List only the methods of a class, not every call in it (#2733)
Inside of a class each line with a parenthesis was a method: a TypeScript class with four methods had twelve, among them `if`, `console.log` and `Error`. The lines inside of a method are no longer searched for methods, a declaration without a body is skipped, and a function in a property has the property's name. C++ uses the same analyzer.

Closes #2722
Refs #2733

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
