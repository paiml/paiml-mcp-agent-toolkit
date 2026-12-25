## Summary
They had nothing but `assert!(true)` or `assert_eq!(1, 1)`, or compared a value with itself (`Severity::Low == Severity::Low`). Four files under tests/modules described how recordings should be tested, with every test in a comment, and passed; they are gone. The code that these tests named is as untested as before, but it no longer looks tested.

`pmat analyze vacuous-tests` finds this kind of test.

Refs #2734

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
