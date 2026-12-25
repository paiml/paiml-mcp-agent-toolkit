## Summary
CI scripts look for a line like this, with `set -o pipefail`:

```bash
if printf '%s\n' "$text" | grep -qE 'continue-on-error'; then err ...; fi
```

`grep -q` stops at the first hit. If `printf` still writes then, it fails with "Broken pipe", and the test says "not found" although the line is there. So a check can pass on a forbidden line, or fail on a correct file. The second happened today on #2790.

- **The ten scripts that CI and the Makefile run read their whole input now**, with a small function `has` in each. So does the self-test of the reachability check in `ci.yml`.
- **A failing `git diff` now fails the step that decides whether the roadmap check runs.** That step has no `pipefail`, so it answered "roadmap not touched" when git could not compare.
- **The self-test of the release policy lint has two new cases:** a long `ci.yml` that follows the policy passes, and a forbidden `continue-on-error` in line 1 of a long `release.yml` is found.

Scripts that are only started by hand and one step in `docsrs.yml` have the same pattern. They are not part of this PR, #2797 stays open for them.

This replaces #2800. The change is the same, only the commit message differs: the old one had a blank line in the wrong place, so CI did not find the ticket.

What is checked less: nothing. The patterns are the same.

Refs #2797

## Test plan
- [x] With the old way, both new cases fail: the correct file is refused and the forbidden line is missed. With `has`, all 18 cases pass.
- [x] 200 tries each with 20, 2,000 and 20,000 lines: the old way missed the first line 1, 1 and 174 times, `has` never.
- [x] `mutation-lab-control.sh`, `reusable-pins-selftest.sh`, `gate.sh --list` and the lint itself pass.
- [x] `gate-control.sh`, `spec-review-control.sh` (27 cases) and the self-tests of `issue-closure-gate.sh`, `release-check.sh` and `file-ticket.sh` pass. `dogfood-use.sh` has no self-test and did not run.
- [ ] CI green on this PR.

GATE CHANGE: yes. The same rules, but the answer no longer depends on timing.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
