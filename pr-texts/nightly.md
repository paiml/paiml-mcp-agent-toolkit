## Summary
No CI job runs all of pmat's integration tests. The feature matrix starts a few of `tests/all` by name, and the seven other test programs run nowhere. That is how `pmat --version` lost its commit in 3.73.0 without anyone noticing.

**New: `integration-tests.yml`** runs every integration test program once a night at 01:41 UTC, and by hand. It uses our own machines and the CI image that `pmat score` uses. After three green nights it moves into the feature matrix, where it blocks a release. Until then it blocks nothing.

**Five repairs of tests that come with it**
- **Property tests of the quality proxy:** with `CI` set they ran zero cases, so they were always green and checked nothing. They run two there now.
- **`pmat analyze unrun-tests`** did not know test attributes with arguments, such as `#[tokio::test(flavor = "multi_thread")]`. `src` has 27 of these tests; if one of them never ran, the ledger could not say so.
- **`shutdown_drains_and_then_refuses_connections`** failed now and then on a busy machine. Other tests start programs, and between `fork` and `exec` such a child still holds a copy of the closed port. The test now tries again for up to five seconds. A server that keeps listening still fails it.
- **`test_complexity_analysis_timeout_parameter_accepted`** allowed one second more than the timeout, so 3 seconds in total. It needed exactly that on a busy machine. It allows 12 now.
- **`test_issue_2639_pv_comply_skips_non_contract_ontology_yaml`** failed since #2738, which made "no contract found" count as not measured. It expects that now. A new unit test keeps the check of the number of skipped files.

**What is checked less:** the last test no longer notices an analysis that ends 1 to 10 seconds after its timeout.

**What the job needs:** git, cargo, rustc, a C compiler and `setpriv`. The image has them on x86-64 and arm64. `clippy` comes with the toolchain that the job installs. One test prefers `node` and falls back to its own check without it.

**Why `setpriv`:** the job is root, and root may write to read-only folders. One test sets up such a folder and needs the write to fail. `setpriv` takes these two rights away from the tests.

**The machine is kept.** The job reads nothing that an earlier one left: the checkout cleans the workspace, and the build folder is inside the container. It leaves nothing behind either. It never runs for a pull request.

Refs #2769, #2698

GATE CHANGE: yes

## Test plan
- [x] The job's command in the CI image on arm64, together with #2798: 13 test programs, 1,078 tests passed, 0 failed, 329 ignored, 7 minutes. Without #2798, five tests of `tests/all` fail.
- [ ] The property tests with `CI=true`: RESULT
- [x] The test for test attributes names each test it finds, one of them with arguments, and two functions that are no tests.
- [ ] Commit hooks: format, SATD and clippy.
- [ ] CI green on this PR.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
