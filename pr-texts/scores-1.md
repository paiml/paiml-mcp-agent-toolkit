## Summary

### Write measured numbers in the summary of `comply mine` (#2723)
`comply mine --aggregate` wrote `confidence: 0.85` for every category, the date 2026-12-18, and 0 TODO comments, 0 changed lines and 0 files for commits it never looked at. The confidence is the share of the commits classified twice where both workers chose the category, and it is absent when there is none. The date is today. The numbers nobody measured are absent, too.

`--min-kappa` was not looked at when no commit was classified twice. Given explicitly, that is an error now. Without it, the command says that the agreement was not measured.

The prompts made from the summary said "TDG: 0.0" when nobody had measured it.

### Warn about the measured value and the limit of the project (#2723)
`show-metrics --trend` said "Approaching threshold in ~9 days" with a current value and a limit from the source code. It uses the last measurement and the limit in `.pmat-metrics.toml` now, and says nothing about a metric without a limit.

### Compare measured values with the baseline (#2723)
`analyze wasm --baseline` compared percentiles that were the maximum plus or minus 2, and a start time of 10 ms that nobody had measured. The percentiles come from the complexity of the functions now. The start time is not compared, and the summary says that it was not measured.

The maximum is compared as well, with the tolerance of 2 that it had: one worse function among many moves no percentile.

A baseline whose 90th percentile is 0 gave a health score of 0 %.

Refs #2723

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
