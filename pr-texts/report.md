## Summary

### Name the checks that `pmat report` did not do (#2720)
A check that took more than 30 seconds, and the search for circular dependencies, which does not exist, looked like checks that found nothing. The report names each one with the reason now, in all four formats, and a check that fails does not end the report.

- `--analyses` and `--confidence-threshold` have an effect.
- `total_files_analyzed` was the number of files with a defect.

### Find dead code (#2720)
The check got an empty graph, so no project had dead code. It is the analysis of `pmat analyze dead-code` now, with at most 25 seconds. The metric `debt_category`, which was always 0, is gone; the category is in the rule.

### Return at the time limit when cargo is a wrapper script (#2759)
pmat stopped the process it had started and then waited until the output was closed. Every child of cargo holds that open. With a script as cargo on the PATH, a check of 20 seconds with a limit of 1 took 22 seconds. pmat no longer waits for the output after the limit.

Closes #2720
Refs #2759

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
