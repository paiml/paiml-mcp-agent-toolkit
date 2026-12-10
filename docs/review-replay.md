# Review replay: false-alarm rate of the claim check

`scripts/review-replay.sh` replays the last N merged PRs of a repository
through the claim-versus-diff check (`claim_vs_diff`, #2177, slice of #2174)
and prints the false-alarm rate. It is bash with `gh` and `jq`; no Python.

## What it reads

- `gh pr list --state merged -L N --json number,title,body,reviews` (one read).
- `gh pr diff <number>` for each PR (one read per PR).

It writes only to a temporary directory (`$TMPDIR`), removed on exit.

## Claim check interface

The check is `pub(crate)` in `src/cli/handlers/review_claims.rs` and is not yet
wired to any CLI entry point, so the script calls an external command and
defines the contract on stdin and stdout:

- Command: `$REPLAY_CLAIMS_CMD`, default `pmat review --claims-only`.
- Stdin: the PR text (title, blank line, body), then a line
  `@@REVIEW-DIFF@@`, then the unified diff at head.
- Stdout: one line per mismatch,
  `MISMATCH<TAB>kind<TAB>claimed<TAB>observed<TAB>quote`.
- Exit: `0` no mismatch, `1` mismatches, any other code means not measured.

Until the entry point exists, the default command fails and every PR reports
`not_measured`. That is the honest result, not a pass.

## Verdicts and the rate

Per PR the script prints `#number approvals=A verdict mismatches=M`, where
verdict is `clean`, `flagged` or `not_measured`.

- Accepted PR: at least 2 distinct reviewers whose latest state is `APPROVED`.
- Denominator: accepted PRs that were measured (not `not_measured`).
- Numerator: accepted, measured PRs with at least one mismatch.
- `false_alarm_rate = numerator / denominator`, printed as a percentage.
  Every flag on an accepted PR is a false alarm by definition.
- Also printed: total mismatches on accepted PRs, and the count of accepted
  PRs that could not be measured.

## Usage

```
scripts/review-replay.sh [-R owner/repo] [-n N]
REPLAY_CLAIMS_CMD=path/to/check TMPDIR=dir scripts/review-replay.sh -n 50
```

The 50-PR run must wait until the query fix is merged. Run `-n 3` as a smoke
test before that.
