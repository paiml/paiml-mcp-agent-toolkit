## Summary

### Read stored dates in one place, and pin the date formats (#2470)
First step away from chrono. `src/clock.rs` reads the RFC 3339 dates that pmat, git and GitHub store; eleven files did that themselves.

Its tests pin what each format string in `src` produces, and fail when a date format in the source is not in their table. They also pin JSON, `to_rfc3339` and what `{}` prints for a UTC time. So files and output stay the same with another library. A new call that needs no format string, such as `to_rfc2822`, is not noticed; pmat has none today.

Two places that read dates from GitHub also accepted looser forms before, such as `+0000` or spaces. GitHub sends RFC 3339, so they accept only that now.

### Shorten the reason for the chrono permission (#2470)
Date and decision stay as they are.

Refs #2470

## Test plan
- [x] The tests of this change pass.
- [x] Commit hooks: format, SATD and clippy. The full unit tests pass on the combined state of all 3.75.2 changes that contains this one.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
