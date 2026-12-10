# COUNT: failed PR reviews reachable from the survey host (Phase 0b)

Date of run: 2026-12-09. All numbers are computed by stats.sh from the cached inputs in this directory; collect.sh rebuilds them.

## Reachable count

- **Reachable failed reviews (disk plus GitHub, deduped, planted drills and PR-less receipts excluded): 5770.** This is a lower bound: GitHub was read only for up to the 300 most recently updated PRs per repo (see Gap).
- Disk: 14427 top-level files read from the host's receipt store (subdirectories not walked; recounted: 14427 files with mtime before the parse run). 4632 FAIL/BLOCK receipts (not re-derived: the verdict parser is the only authority; plain grep gives 4374 to 5068 depending on the pattern), 4147 after dedupe on (repo, pr, head7, lane, model), of which 3478 eligible (124 planted or seeded drills excluded, 545 with no PR number excluded).
- GitHub: 2442 `NON-AUTHOR REVIEW ... FAIL` comments in the cache, 2292 of them with no disk receipt for the same repo, PR and head7. These are added to the union.
- Date ranges: disk eligible receipts 2026-11-12T01:04 to 2026-12-09T15:21 (file mtime, UTC; not review time); GitHub FAIL comments 2026-11-29T12:17:56Z to 2026-12-09T15:53:31Z (createdAt).
- Used for classification: the newest 2500 of the 5770 by date, 356 from disk and 2144 from GitHub, spanning 2026-12-04T12:52 to 2026-12-09T15:53. Disk dates are mtimes, so the order within the window is approximate.

## Per-repo split

| repo | disk eligible (deduped) | GitHub-only FAIL comments | union | in newest 2500 |
|---|---|---|---|---|
| aprender | 488 | 360 | 848 | 451 |
| forjar | 195 | 161 | 356 | 144 |
| paiml-mcp-agent-toolkit | 81 | 51 | 132 | 45 |
| bashrs | 54 | 61 | 115 | 39 |
| copia | 28 | 22 | 50 | 23 |
| private repositories (7, names withheld) | 2478 | 1637 | 4115 | 1785 |
| other names (42 rows) | 154 | 0 | 154 | 13 |
| total | 3478 | 2292 | 5770 | 2500 |

The committed copy groups rows; the host file has one row per parsed repo name (54 rows).
"private repositories" is the sum of the 7 rows whose repository is private. "other names" is the
sum of the 42 remaining rows: small repositories, and junk names that the parser took from
free-text receipt headers (see Notes). Each grouped figure is a sum of host-file rows; the
totals equal the reachable count above.

## Unparsed and excluded (never silently dropped)

- Of the 2500 selected reviews, parsed-finding counts by source (source, selected, with at least one parsed finding, with none):
  - disk: 356 selected, 343 with findings, 13 with none parsed (text-only or unrecognised format)
  - github: 2144 selected, 1699 with findings, 445 with none parsed (text-only or unrecognised format)
- Disk, all deduped eligible receipts: 392 have no finding item parsed (verdict FAIL with prose the parser did not split, or no finding list).
- Disk excluded from the union: 124 planted or seeded-drill receipts, 545 receipts with no PR number recoverable from header or filename.
- Not read: subdirectories of the receipt store (about 1.4M packet files), files other than *.md, *.txt, *.out, *.raw.
- Parsing is by format heuristics over heterogeneous receipts; a finding list in an unrecognised format yields zero items for that review, counted above.

## Disk versus GitHub gap (measured on the GitHub sample)

Sample: the 2442 FAIL comments found in up to the 300 most recently updated PRs per repo (8 repos: aprender, <private-repo>, <private-repo>, forjar, paiml-mcp-agent-toolkit, bashrs, copia, <private-repo>; comments(last:100) per PR), 2026-11-29T12:17:56Z to 2026-12-09T15:53:31Z.

- With a disk FAIL receipt for the same repo, PR and head7: 150 (6.1%).
- With a disk receipt for the same PR but a different head: 343.
- With no disk receipt for the PR at all: 1949 (79.8%).
- So the disk store holds about 6% of the failed reviews GitHub shows for the same window. Disk-only coverage understates the count by a factor of about 16.
- Reverse direction (disk receipts with no GitHub comment): not_measured. The GitHub sample is the newest-updated PRs per repo (up to 300), so an older PR with a disk receipt cannot be called absent from GitHub.
- A GitHub FAIL comment is counted as the same review as a disk receipt when repo, PR and head7 match, whatever the model; this can undercount when two distinct reviewers failed the same head.

By day of GitHub comment (FAIL comments, of which matched to disk by head):

| day | GitHub FAIL | matched on disk |
|---|---|---|
| 2026-11-29 | 3 | 0 |
| 2026-11-30 | 2 | 0 |
| 2026-12-01 | 5 | 0 |
| 2026-12-02 | 4 | 1 |
| 2026-12-03 | 52 | 5 |
| 2026-12-04 | 234 | 49 |
| 2026-12-05 | 50 | 24 |
| 2026-12-06 | 152 | 19 |
| 2026-12-07 | 618 | 27 |
| 2026-12-08 | 620 | 25 |
| 2026-12-09 | 702 | 0 |

GitHub window limit: older GitHub reviews were not fetched (3 pages of 100 PRs per repo, UPDATED_AT descending; the page count was a points choice, not a stop condition). A PR with more than 100 comments loses its oldest ones.

## Cross-check against inbox.md

- Distinct REVIEW-FAIL <repo>#<pr>@<sha> keys in inbox.md: 101; present in the union by repo, PR and head7: 79. Keys absent from the union are PRs whose review was not read into either store in this window, or older than the GitHub window.

## GraphQL points spent

- cache/gh-points.txt (gh-fetch.sh, 8 repos x 1 query): 8.
- cache/ghp-points.txt (gh-fetch-deep.sh, up to 3 pages x 100 PRs per repo): 22.
- One rateLimit read before fetching: 1 (taken from the session record, not re-measured by this script).
- Total: 31 of the 2,000 allowed. Reads only; no REST search; no GitHub writes.

## Notes

- Receipt dates are file mtimes, not review times; the GitHub dates are createdAt.
- The repo field of a disk receipt is parsed from free-text headers. A few receipts carry a junk repo name (for example , , , , , ); their PR number and head were still taken, and they are counted in the union under that junk name, not dropped. Not measured: how many of those PR numbers belong to a real repo.
- BLOCK verdicts are counted as FAIL. A receipt that quotes a `VERDICT: PASS|FAIL` template is read by its first real verdict line.
- failed-reviews.tsv lists every deduped failed review from both sources with columns source, repo, pr, head, reviewer_model, date, text_only, finding_count, receipt_or_comment, lane, planted, gh_dup_of_disk, in_newest_2500. GitHub rows that duplicate a disk row are kept and flagged gh_dup_of_disk=yes; they are not in the union.
- findings.tsv: one row per parsed finding item of the selected reviews (non_finding rows included with their class), text cut to 300 characters.
