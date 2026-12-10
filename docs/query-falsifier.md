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
   20 times inside the worktree. Each run is its own process group and runs
   under `timeout -k 5 $FALSIFIER_PMAT_TIMEOUT_S` (default 30 s). Wall time,
   exit status and output are recorded. A timeout ends the loop early.
5. Waits 1 s (the settle time), then looks for stray processes: any process
   left in a run's process group, and any live process whose cwd or command
   line is under the temp dir. This catches `setsid` children, which leave the
   group. It then checks for a `.pmat` entry in the worktree.
6. Runs the remaining checks, waits another 1 s, and repeats the stray-process
   and `.pmat` checks just before cleanup.

Stray processes found are SIGKILLed and counted, and the check fails.

On SIGINT, SIGTERM or SIGHUP the harness kills every run's process group and
every temp-dir process, then removes the temp dir (fixture, worktree, planted
lock). The EXIT trap does the same on normal exit.

Out of scope: a writer that outlives the harness (it survives the final settle
and is killed by cleanup, after the verdicts are printed) is not reported as a
failure. The harness can only judge what is alive at the two settle points.

## Assertions

Each assertion prints `PASS <name>` or `FAIL <name>` with the measured value
and the limit. The script exits 0 only if every assertion passes.

| Name | Passes when |
|------|-------------|
| `lock_hang` | no run timed out, and every run takes under 5000 ms |
| `pmat_exit` | every run exits 0 (a timeout is already a `lock_hang` failure) |
| `stray_children` | after the 1 s settle, no run's process group is still alive |
| `no_worktree_pmat` | after the 1 s settle, the worktree has no `.pmat` entry (a directory or a symlink, dangling or not) |
| `index_db_size` | the index is real: `context.db` is under 100 MB, `context.idx/manifest.json` exists, and `SELECT count(*) FROM functions` on `context.db` is above 0 (checked with the `sqlite3` CLI, which the harness requires) |
| `dirty_edits_found` | both dirty edits are listed in all 20 runs |
| `query_p95` | the 95th percentile wall time is under 500 ms and no run exited non-zero or timed out |
| `query_max` | the slowest single run is under 2000 ms |
| `load_index_p95` | the 95th percentile of per-run `load_index` ms is under 200 ms |
| `stray_children_final` | as `stray_children`, after the final settle |
| `no_worktree_pmat_final` | as `no_worktree_pmat`, after the final settle, just before cleanup |

A value that cannot be measured is printed as `not_measured` and counts as a
failure. A run that exits non-zero contributes no `load_index` value and no
hits, so it cannot make a check pass.

### Why the checks are repeated after a settle

A `.pmat` written by a background process a fraction of a second after the
last query was not visible to a check made right after that query. The settle
waits for such writers, and the final pass catches one that lands later.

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

`--self-test <repo-dir>` runs the harness against nine fake pmat binaries and
checks each gets its expected verdict. Each arm sets its own pmat timeout.
After the arms it checks that no `sleep 1000` from an arm survived.

| Arm | Fake behaviour | Timeout | Expected |
|-----|----------------|---------|----------|
| `exit1` | exits 1 on every query, no output | 2 s | RESULT FAIL with `FAIL pmat_exit` |
| `hang` | sleeps forever | 2 s | RESULT FAIL with `FAIL lock_hang: measured=timeout` (the run is killed by the timeout) |
| `slow1` | run 7 of 20 sleeps 2.5 s, the rest are fast | 10 s | RESULT FAIL with `FAIL query_max` (the slow run finishes, it is not killed) |
| `delayed` | on the last run, backgrounds a writer that creates `.pmat` 0.3 s later | 2 s | RESULT FAIL with `FAIL no_worktree_pmat` |
| `orphan` | leaves a `sleep 1000` child behind after each query | 2 s | RESULT FAIL with `FAIL stray_children` |
| `dangling` | creates `.pmat` as a dangling symlink | 2 s | RESULT FAIL with `FAIL no_worktree_pmat` |
| `emptydb` | touches an empty `context.db` in the common dir | 2 s | RESULT FAIL with `FAIL index_db_size` |
| `setsid` | leaves a `setsid sleep 1000` child (it escapes the process group) | 2 s | RESULT FAIL with `FAIL stray_children`, and the child is killed |
| `healthy` | writes a real SQLite index (manifest and one function row), lists the dirty files | 10 s | RESULT PASS |

The self-test prints `SELF-TEST PASS` only if all nine arms behave as
expected. It takes about 75 s.

Red-first evidence (the previous script): `emptydb` gave `PASS index_db_size`
(`measured=0B`), and `setsid` gave `PASS stray_children`.

Red-first evidence (the pre-change script, which checked `.pmat` once right
after the last query with `[ -e ]`): the `delayed` arm reported
`PASS no_worktree_pmat`, and the `dangling` arm reported
`PASS no_worktree_pmat`. Both are now FAIL.

## Expected result on pmat 3.47.1

On pmat 3.47.1 the index is built per worktree (`<worktree>/.pmat/`), and the
binary prints no `query profile:` lines on small repos. Observed when the
harness was run against this repo (about 4600 indexed files):

- `no_worktree_pmat` and `no_worktree_pmat_final` FAIL (measured `present`)
- `stray_children` and `stray_children_final` PASS
- The first query builds the index, which takes about 30 s on this repo. In
  one run it finished in 29.7 s, and in a later run it hit the 30 s timeout.
  The 30 s timeout is the default, so a timeout ends the loop and fails
  `lock_hang`, `pmat_exit`, `query_p95`, `query_max`, `dirty_edits_found`,
  `index_db_size` and `load_index_p95`. These results depend on the cold build
  time, so they are not a stable baseline for this repo. Use
  `FALSIFIER_PMAT_TIMEOUT_S` above the cold build time to get per-run values.

A run that passes all eleven assertions means the defect is fixed.
