# Query falsifier harness

`scripts/query-falsifier.sh` checks the `pmat query` index-load path against a
fresh worktree. It is a falsifier: it is expected to FAIL on pmat versions
that still have the defects it probes.

## Usage

```bash
scripts/query-falsifier.sh <repo-dir> <pmat-binary>
```

The script:

1. Creates a detached worktree (`git worktree add --detach`) in a temp dir.
   The worktree, the temp dir and any planted files are removed on exit.
2. Plants a 0-byte `index.lock` in the git common dir's `.pmat/`. A 0-byte
   lock records no owner PID, so it is a dead lock.
3. Adds one unique function (`pmat_falsifier_probe_<stamp>_<n>`) to each of
   two tracked source files of the repo's dominant language (rs, py, ts, js
   or go, by extension). These are the dirty edits.
4. Runs `pmat query pmat_falsifier_probe --limit 5 --files-with-matches`
   20 times inside the worktree, measuring wall time and capturing output.

## Assertions

Each assertion prints `PASS <name>` or `FAIL <name>` with the measured value
and the limit. The script exits 0 only if every assertion passes.

| Name | Passes when |
|------|-------------|
| `lock_hang` | every run takes under 5000 ms |
| `no_worktree_pmat` | the fresh worktree has no `.pmat` directory |
| `index_db_size` | the index DB (`context.db`) is under 100 MB |
| `dirty_edits_found` | both dirty edits are listed in all 20 runs |
| `query_p95` | the 95th percentile wall time is under 500 ms |
| `load_index_p95` | the 95th percentile of `load_index` ms from `query profile:` lines is under 200 ms |

A value that cannot be measured is printed as `not_measured` and counts as a
failure. For example, `load_index_p95` is `not_measured` when fewer than 20
runs print a `query profile:` line with a `load_index ... ms` value.

The index DB is read from the git common dir's `.pmat/` if present, otherwise
from the worktree's `.pmat/`.

Exit codes: 0 all pass; 1 at least one assertion failed; 2 bad arguments or
setup failure (not a git repo, fewer than two tracked files of one language).

## Expected result on pmat 3.47.1

On pmat 3.47.1 the index is built per worktree (`<worktree>/.pmat/`), and the
binary prints no `query profile:` lines. The expected result is:

- `no_worktree_pmat` FAIL (measured `present`)
- `load_index_p95` FAIL (measured `not_measured`)
- the other four assertions PASS on a small repo

A run that passes all six assertions means the defect is fixed.
