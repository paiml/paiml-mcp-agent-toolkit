# Query falsifier harness

`scripts/query-falsifier.sh` checks the `pmat query` index-load path against a
fresh worktree. It is a falsifier: it is expected to FAIL on pmat versions
that still have the defects it probes.

## Usage

```bash
scripts/query-falsifier.sh <repo-dir> <pmat-binary>
scripts/query-falsifier.sh --self-test <repo-dir>
```

`<pmat-binary>` may be a bare name on `PATH` or a path. It is resolved to an
absolute path before the harness changes directory.

The script:

1. Copies HEAD of `<repo-dir>` (`git archive`) into a throwaway git fixture
   under a temp dir, and creates a detached worktree of that fixture. The
   real repo is only read; it is never written, locked or cleaned up.
2. Plants a 0-byte `index.lock` in the fixture's git common dir `.pmat/`. A
   0-byte lock records no owner PID, so it is a dead lock. A lock that exists
   in the real repo is left alone.
3. Adds one unique function (`pmat_falsifier_probe_<stamp>_<n>`) to each of
   two tracked source files of the fixture's dominant language (rs, py, ts, js
   or go, by extension). These are the dirty edits.
4. Runs `pmat query pmat_falsifier_probe --limit 5 --files-with-matches`
   20 times inside the worktree, each under `timeout -k 5 $FALSIFIER_PMAT_TIMEOUT_S`
   (default 30 s), measuring wall time, exit status and output. A timeout
   ends the loop early.

The temp dir (fixture, worktree, planted lock) is removed on exit.

## Assertions

Each assertion prints `PASS <name>` or `FAIL <name>` with the measured value
and the limit. The script exits 0 only if every assertion passes.

| Name | Passes when |
|------|-------------|
| `lock_hang` | no run timed out, and every run takes under 5000 ms |
| `pmat_exit` | every run exits 0 (a timeout is already a `lock_hang` failure) |
| `no_worktree_pmat` | the fresh worktree has no `.pmat` directory |
| `index_db_size` | the index DB (`context.db`) is under 100 MB |
| `dirty_edits_found` | both dirty edits are listed in all 20 runs |
| `query_p95` | the 95th percentile wall time is under 500 ms and no run exited non-zero or timed out |
| `query_max` | the slowest single run is under 2000 ms |
| `load_index_p95` | the 95th percentile of per-run `load_index` ms is under 200 ms |

A value that cannot be measured is printed as `not_measured` and counts as a
failure. A run that exits non-zero contributes no `load_index` value and no
hits, so it cannot make a check pass.

### Why `query_max` exists

With 20 runs, nearest-rank p95 is the 19th value, so the single slowest run is
ignored by `query_p95`. One run that took 6 s passed `query_p95`. `query_max`
caps any single run at 2000 ms (four times the p95 limit), so one slow run
fails the harness.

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

The `ANDON` suffix is optional. The value is written as `Nms` with no space
before `ms`; the parser matches that form. The only switch is `-q` (quiet),
which suppresses the block. No environment variable enables it, so the harness
does not set one.

Per run, the harness takes `load_index` ms as follows:

- If a `load_index: Nms` line is present, the value is N.
- If no block is printed and the run's wall time is under 200 ms, the value is
  the wall time. `load_index` cannot exceed wall time, so this is an upper
  bound. The absent block only means every phase was at most 500 ms, which
  alone does not bound `load_index` below 200 ms.
- Otherwise the run is unmeasurable. If any run is unmeasurable,
  `load_index_p95` is `not_measured` and fails.

The index DB is read from the fixture's git common dir `.pmat/` if present,
otherwise from the worktree's `.pmat/`.

Exit codes: 0 all pass; 1 at least one assertion failed; 2 bad arguments or
setup failure (not a git repo, fewer than two tracked files of one language,
pmat not found or not executable).

## Self-test (control arms)

`--self-test <repo-dir>` runs the harness against four fake pmat binaries and
checks each gets its expected verdict:

| Arm | Fake behaviour | Expected |
|-----|----------------|----------|
| `exit1` | exits 1 on every query, no output | RESULT FAIL with `FAIL pmat_exit` |
| `hang` | sleeps forever (timeout set to 2 s) | RESULT FAIL with `FAIL lock_hang: measured=timeout` |
| `slow1` | run 7 of 20 sleeps 2.5 s, the rest are fast | RESULT FAIL with `FAIL query_max` |
| `healthy` | lists the dirty files, writes a DB | RESULT PASS |

The self-test prints `SELF-TEST PASS` only if all four arms behave as
expected. It takes about 20 s.

## Expected result on pmat 3.47.1

On pmat 3.47.1 the index is built per worktree (`<worktree>/.pmat/`), and the
binary prints no `query profile:` lines on small repos. Observed when the
harness was run against this repo (about 4600 indexed files):

- `no_worktree_pmat` FAIL (measured `present`)
- `lock_hang` and `query_max` FAIL: the first query builds the index and took
  about 30 s; the later runs are fast
- `load_index_p95` FAIL (`not_measured`) because the cold run is unmeasurable
- `pmat_exit`, `query_p95`, `dirty_edits_found`, `index_db_size` PASS

A run that passes all eight assertions means the defect is fixed.
