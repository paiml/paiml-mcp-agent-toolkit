# Workflows

What decides a merge and a release. The comment at the top of each file says why it is the way it is.

| File | Runs | Does |
|---|---|---|
| `ci.yml` | pull request, push to `master` | lint, tests, coverage, security and the quick checks of the repository. `gate` sums it up |
| `quality-gate.yml` | pull request, push to `master`, daily | `pmat score` and the ladder of contracts |
| `docsrs.yml` | push to `master`, weekly; on pull requests only for `train/*`, `batch/*` and `full-ci` | documentation in the environment of docs.rs |
| `pr-checks.yml` | pull request | title, size, conflicts, roadmap entry |
| `pr-gate.yml` | pull request opened | asks whether the author may open pull requests here. It does not start today (`startup_failure`) |
| `feature-matrix.yml` | started by the clock or by hand; on pull requests only for `train/*`, `batch/*` and `full-ci` | every feature by itself, the full test suite, the checks of the finished program |
| `matrix-clock.yml` | every 3 hours | starts Feature Matrix if the newest commit of `master` has no result yet |
| `mutation-diff.yml` | every night | planted defects in changed code. A release needs it green |
| `ratchet-lower.yml` | weekly | lowers recorded limits that have slack |
| `roadmap-orphan-sweep.yml` | every hour | open issues and roadmap entries must match |
| `cancel-queued-predecessors.yml` | new commit on a pull request | cancels queued runs of older commits |
| `docs.yml` | push to `master` | publishes the documentation |
| `nightly-bench.yml` | by hand | benchmarks |
| `release.yml` | tag `v*` | checks the commit of the tag and creates the GitHub release |
| `binary-release.yml` | started by `release.yml` | builds and attaches the binaries |
| `post-release.yml` | started by `release.yml` | compares the tag with `Cargo.toml` and builds with the oldest Rust release that pmat supports |

How to release: [release process](../../docs/release-process.md).
