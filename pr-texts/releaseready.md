## Summary
`make release-ready` says whether a commit can be tagged. It runs every check that must be green before a tag, on exactly one commit, and names everything that is missing in one call:

- the commit is the newest one of `master`, the version is new and has a changelog entry;
- every workflow that the push started is green, and `CI`, `Quality Gate` and `docs.rs` are among them;
- Feature Matrix is green, asked with the same script as in `release.yml`;
- the newest nightly mutation run is green and at most 48 hours old;
- the test suite leaves the working tree clean;
- the package installs in a fresh container and works there (`make clean-room-install`).

The last line is `READY <commit>` or `NOT READY: <checks>`. A check that did not run is missing, not passed. The command does not tag, push or publish.

Before the tag of 3.75.1 these checks were started by hand, one after the other. All of them were green at 06:14 UTC, and the tag came at 07:48.

The clean room covers the architecture of the machine it runs on.

What is checked less: nothing.

Refs #2742

## Test plan
- [x] `scripts/release-ready.sh --self-test`: 26 cases, each with its own origin. I broke the script in eight places, and the self-test noticed each one.
- [x] `shellcheck` and `actionlint`: no remark.
- [x] One real run on `master` while its CI was still running: `NOT READY`. It named the version that is already tagged, the changelog, the running CI and the missing Feature Matrix, and did not start the slow checks.
- [ ] CI green on this PR.

GATE CHANGE: yes

🤖 Generated with [Claude Code](https://claude.com/claude-code)
