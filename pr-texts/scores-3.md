## Summary

### Count the findings of CB-1226 instead of assuming one (#2723)
CB-1226 and `comply check --actionability-report` say how many findings of a rule `.pmat.yaml` suppresses. Every rule counted as one finding, whatever it had found, so a rule with two suppressions was always over the limit. The checks of the suppressed rules count their findings now.

The age of a suppression was the age of the newest commit that changed it: git applies `-n 1` before `--reverse`. It is the first commit that names the rule in `.pmat.yaml` now. When git fails, the clone is shallow or pmat does not count the findings of a rule, the report names the rule and the reason. The age was 0 days.

### Say in the name of CB-304 what it counts (#2736)
"Dead Code Percentage" counts what is marked `allow(dead_code)` or `allow(unused…)`, and code in comments. A function that nobody calls does not count, which is what the name promised. The check is called "Code Marked as Unused" now, and its message says the same.

Its test had a file without any of these marks, and asked only for the name.

Closes #2723
Refs #2736

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
