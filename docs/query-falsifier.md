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
| `load_index_p95` | the 95th percentile of per-run `load_index` ms is under 200 ms |

A value that cannot be measured is printed as `not_measured` and counts as a
failure.

### How `load_index` is read

pmat prints a profile block to stderr only when some query phase takes longer
than `ANDON_THRESHOLD_MS` (500 ms, `src/cli/handlers/query_handler/options.rs`).
The block is:

```
query profile: 1111ms total
  load_index: 1107ms ANDON
  query: 4ms
  ...
```

The `ANDON` suffix is optional. The only switch is `-q` (quiet), which
suppresses the block. No environment variable enables it, so the harness does
not set one.

Per run, the harness takes `load_index` ms as follows:

- If a `load_index: N ms` line is present, the value is N.
- If no block is printed and the run's wall time is under 200 ms, the value is
  the wall time. `load_index` cannot exceed wall time, so this is an upper
  bound. The absent block only means every phase was at most 500 ms, which
  alone does not bound `load_index` below 200 ms.
- Otherwise the run is unmeasurable. If any run is unmeasurable,
  `load_index_p95` is `not_measured` and fails.

The index DB is read from the git common dir's `.pmat/` if present, otherwise
from the worktree's `.pmat/`.

Exit codes: 0 all pass; 1 at least one assertion failed; 2 bad arguments or
setup failure (not a git repo, fewer than two tracked files of one language).

## Expected result on pmat 3.47.1

On pmat 3.47.1 the index is built per worktree (`<worktree>/.pmat/`), and the
binary prints no `query profile:` lines. The expected result is:

- `no_worktree_pmat` FAIL (measured `present`)
- the other five assertions PASS on a small repo, because every query there
  is fast and no profile block is printed (`load_index_p95` is bounded by the
  wall time)

On a large repo whose first query rebuilds the index, the block appears
(`load_index` over 500 ms) and `load_index_p95` FAILs with the measured value.

A run that passes all six assertions means the defect is fixed.
