# Review replay: the false-alarm rate of the claim-versus-diff check

`scripts/review-replay.sh` replays the most recent merged PRs of a repository
through the claim-versus-diff check that `pmat review` runs when given
`--claims-file` (#2177, under #2174). It prints the false-alarm rate, the share
of measured PRs that the check flagged.

Tracking issue: #2195.

## Run it

From a clone of the repository being measured:

```bash
export TMPDIR=/path/to/a/scratch/dir
scripts/review-replay.sh [N] [OWNER/REPO]
```

- `N` is 1 to 100 and defaults to 3. The script takes the N most recent merged
  PRs by `mergedAt` (GraphQL cannot order by that field, so the sort is local,
  over the 100 most recently updated merged PRs).
- `OWNER/REPO` defaults to `paiml/paiml-mcp-agent-toolkit`.
- It needs `gh` (authenticated for reads), `jq` and `pmat` on `PATH`.
- GitHub is read-only here: one GraphQL query. Nothing is written to GitHub.

Each PR runs through `pmat review --format json --claims-file`, with the PR's
base and head commits (GitHub's `baseRefOid` and `headRefOid`) as `--base` and
`--head`. `pmat` computes the diff from the merge base to head, read from the
local clone. The claims text is the PR title, body and commit messages.

Every run that reaches a result or a failed read names the log path. The log
holds the `gh` and `pmat` stderr, and the per-PR JSON is kept beside it. The
scratch directory is not removed, so the evidence stays for audit.

## What the status means

| Status | Meaning | In the rate |
|---|---|---|
| `flagged` | `pmat review` reported a blocking `claim-*` finding: the PR text says something the diff does not bear out | numerator and denominator |
| `clean` | no claim finding; a size-cap block alone counts as clean | denominator only |
| `not_measured` | `pmat` exited other than 0 or 1, its output is not exactly one JSON report (an object with a `findings` array and a `verdict` of `pass` or `blocked`), it reported a not-measured finding, skipped the claim check, or the base or head commit is not in the clone; or the GitHub reply has no commit list for the PR | excluded |

The rate is `flagged / measured`. Size-cap blocks are not claim findings, so a
large PR does not raise the rate.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | the rate was printed |
| 1 | usage error (N out of range, bad `OWNER/REPO`, `jq` missing) or the GitHub read failed |
| 3 | zero PRs were measured. No rate is printed; a 0% rate is never reported for an empty measurement |

## What the rate means, and does not

A flag on a merged PR is an upper bound on false alarms, not a measurement of
them. A merged PR can contain a claim that is really false and still merge, and
a flag can be right. To know whether a flag is a false alarm, read the flagged
finding against the diff. The script does not do that step.

The rate also depends on the sample. A small N is noisy: one flag in three PRs
is 33.3%, and one more flag moves it by a third.

## Self-test

```bash
export TMPDIR=/path/to/a/scratch/dir
scripts/review-replay-selftest.sh
```

It runs offline. `gh` and `pmat` are stubs, and the fixture commits are made
with `git commit-tree`, so no hooks run and no network is used. The cases are a
mixed set (clean, flagged, not measured, size-cap only, and an older PR that N
must exclude), zero measured (exit 3, no percentage printed), a failed GitHub
read (exit 1), bad N (exit 1), malformed or non-report `pmat` output (not
measured), a reply with an `errors` key where one PR has no commit list (that PR
not measured, the others measured), and a reply with no usable PR nodes (exit 1).

## Status of the measurement

### 50-PR replay (2026-12-17, `pmat 3.48.2`, commit `47cceac1241`)

Command run:

```bash
TMPDIR=/mnt/nvme-raid0/tmp bash scripts/review-replay.sh 50 paiml/paiml-mcp-agent-toolkit
```

Result across the 50 most recent merged PRs (`#2324`..`#2403`):

- `considered=50`, `measured=50`, `flagged=14`, `clean=36`, `not_measured=0`
- Flagged PRs (14): `#2379`, `#2378`, `#2376`, `#2370`, `#2365`, `#2361`, `#2359`, `#2358`, `#2357`, `#2356`, `#2347`, `#2341`, `#2318`, `#2328`
- Upper-bound flag rate: **28.0%** (`14 / 50`, `n=50`).

As noted in "What the rate means, and does not", 28.0% is an upper bound on false alarms until each of the 14 flagged findings is audited against its diff.

### Prior smoke run (N=3)

- #2370: flagged (`claim-file-path` on `index.lock`).
- #2368 and #2366: clean.
- 3 measured, 1 flagged (33.3%, n=3).
