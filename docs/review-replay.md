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

Only a smoke run has been done: N=3, on the three most recent merged PRs when
it was run.

- #2370: flagged. The one finding is `claim-file-path` on the backticked token
  `index.lock`. The PR text says that a pre-existing `index.lock` is refused and
  left in place. It does not say the file changed. The reading here is that this
  is probably a false alarm, but it has not been confirmed by a reviewer.
- #2368 and #2366: clean.

That is 3 measured, 1 flagged, a 33.3% rate on n=3. It is not an estimate of
the false-alarm rate across the repository. The 50-PR run that #2195 asks for has not been
done, and the rate should not be quoted until it has.
