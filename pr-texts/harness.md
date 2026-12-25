## Summary
`make gate-flag-efficacy` looks for options that do nothing. The tests that prove it can find one ran in no CI job, and one of them was broken from v3.73.0 to v3.75.0 without anybody noticing.

They now run first, in the same CI job (`falsification`), together with the six tests of `--strict-exits`, which no job ran either. If one of them fails, the job is red. As before, `falsification` does not run on an ordinary pull request. It runs every 3 hours on the newest commit of `master`, before every release, and with the label `full-ci`. The maintainer decided to add both; #2698 holds the decision about the harness.

A filter that matches nothing exits 0 in cargo. So the targets also demand that `noop_detection_is_load_bearing` and all six tests of `--strict-exits` were seen to pass.

What is checked less: nothing.

Closes #2698

## Test plan
- [x] On arm64: `make test-flag-efficacy-harness` 18 passed in 9 s, `make test-strict-exits` 6 passed in 1 s, both without the build.
- [x] Both targets are red with a filter that matches nothing, and `test-strict-exits` is red when it expects one test more than there are.
- [x] `make gate-flag-efficacy` as a whole on arm64: green in 31 minutes on a busy machine, all but 6 seconds of them in the sweep that ran before too.
- [ ] Full Feature Matrix on this commit, started by hand.
- [ ] CI green on this PR.

GATE CHANGE: yes

🤖 Generated with [Claude Code](https://claude.com/claude-code)
