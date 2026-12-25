## Summary

### Refuse a metric or a format that does not exist (#2723)
`show-metrics --metric NAME` printed the heading of a table with exit code 0 when nobody had recorded NAME, or not within `--days`. Every format except `json` printed the table. `yaml` prints YAML now, and the others are refused.

A metric whose file cannot be read is named on stderr instead of left out.

### Need a Cargo.lock, and do not count the project itself (#2723)
Without a `Cargo.lock` the report said "Transitive Deps: 0" and called every dependency an orphan that is easy to remove. That is an error now.

With one, no dependency was ever an orphan: the audited package is in the lock file, too, and it needs each of its dependencies. It is left out now, so orphans are the dependencies that no other package needs, and the totals no longer count the project. A lock file above the folder is found with the default path, too.

The sizes come from a table in the source code, and the report says so. `--pareto` obeys `--format`, and an unknown `--format` or `--sort-by` is refused.

Refs #2723

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
