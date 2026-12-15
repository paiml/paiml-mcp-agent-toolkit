# ADR-002: Split the single `pmat` crate into layered crates

**Status:** Proposed
**Date:** 2026-12-14
**Tracking issue:** #1017 (tracked files that no build target reaches)
**Amends:** no (see "Relation to ADR-001")

## Context

The repository is one Cargo package, `pmat`, with no workspace members
(`Cargo.toml:1093-1094` and `Cargo.toml:1107-1108` [read]). This ADR decides
the order of work on #1017.
It changes no code.

Tags: `[cmd]` = run on commit `48f6568` (the PR head before this fix, whose only
later change is this ADR), command shown; `[read]` =
read in the cited file; `[quoted]` = from the cited file, not re-measured.

## What already exists

The repo has a reachability gate. Wave 1 builds on it.

- **Tool:** `pmat analyze reachability` reports tracked `.rs` files that no `mod`,
  `#[path]` or `include!` reaches from any target root in `cargo metadata`. It is
  syntactic: no compiler runs.
- **CI:** job `orphan-files-ledger` runs `pmat analyze reachability --check-ledger`
  (`.github/workflows/ci.yml:188-229`). It is in `gate`'s `needs` (`ci.yml:114`)
  [read]. Its control plants an unledgered file and requires exit 1 and a
  `NEWLY UNREACHABLE` line (`ci.yml:204-227`) [read].
- **Ledger on this head:** exit 0, "ledger is current" [cmd:
  `pmat analyze reachability --path . --check-ledger`].
- **Result on this head:** 4,078 of 4,560 tracked `.rs` files reachable; 407
  orphans; 75 quarantined behind `pmat_broken_tests`; 35 `mod` declarations
  unresolved, so every count is a floor [cmd:
  `pmat analyze reachability --path . --format json`].

**What it does not cover:**
- **Gated files.** A file behind a `target_arch` or OS `cfg` is pruned only after
  `cargo test` passes on that target (Wave 2).
- **Run-time reads.** A file a test opens by path is invisible to the tool.
  `Cargo.toml:31-36` names three tests that read files at run time [read].
- **Cells.** No feature set, OS or target is built.
- **Separate packages.** It lists `fuzz/`, `fixtures/rust/` and
  `examples/rust-mutation-testing/` files as orphans. `test_coverage/` has its own
  `Cargo.toml` too. Wave 2 never prunes files in any of these four (by rule).

## Decision

### Step 1: Wave 1, report only

Wave 1 adds no sweep and no new check. It runs the existing tool and records its
JSON output as the candidate list. Falsifiers:

- (a) The control at `ci.yml:204-227` already runs on every PR. Wave 1 does not
  change it.
- (b) The named orphan must appear. Red on non-zero exit, so silent output is red:
  `pmat analyze reachability --path . --format json | jq -e '.orphans[] | select(.file=="src/tdg/export.rs")'`.
  Green on this head [cmd].
- (c) Targets covered: each declared target root file (the lib, and the `path` of
  each `[[test]]`, `[[example]]`, `[[bench]]` and `[[bin]]` in the root
  `Cargo.toml`; a missing `path` defaults to `<dir>/<name>.rs`) must be absent from
  the JSON `orphans[].file` list. The JSON gives a root count, not a root list, so a
  dropped root is caught as the orphan it becomes. Comments are stripped before
  `yq` reads the manifest, which rejects them:

  ```
  yq -p toml -o json '.' <(sed 's/#.*$//' Cargo.toml) | jq -r '(.lib.path // "src/lib.rs"), (.test[]?|(.path // ("tests/"+.name+".rs"))), (.example[]?|(.path // ("examples/"+.name+".rs"))), (.bench[]?|(.path // ("benches/"+.name+".rs"))), (.bin[]?|(.path // ("src/bin/"+.name+".rs")))' | sort > roots.txt
  test -s roots.txt && [ -z "$(comm -12 roots.txt <(pmat analyze reachability --path . --format json | jq -r '.orphans[].file' | sort))" ]
  ```

Wave 1 cannot find run-time-read files. Wave 2 does.

### Step 2: Wave 2, delete or quarantine

A file is deleted only after `cargo test` (run, not `--no-run`) passes in every
cell with an identical test-name list. A build-only check misses a file that a
test reads at run time; only running the test finds it.

- **Cells:** feature sets (default, `--no-default-features`, `--all-features`)
  times the OS matrix. The matrix comes from the reusable workflow pinned at
  `.github/workflows/ci.yml:30`; this record does not read its OS list.
- **Test-name list:** for each cell and target, `cargo test <target> -- --list
  --format terse`, sorted into `cell target name` lines. Compare with `diff`; only
  a rename-map move may appear.
- **Prune candidates:** unreached in the tool; absent from the dep-info of every
  cell; no test attribute (`#[test]`, `#[tokio::test]`, `rstest`, `test_case`) and
  no macro that expands to tests; not a nested-package file, `build.rs`, or an
  `include!`/`#[path]` target; not under a fixture directory (`tests/fixtures/**`
  and the like). A test may read a fixture directory as a set, so no file in one is
  pruned by this rule.
- **Gated files:** a file gated by `target_arch` or an OS `cfg` is pruned only after
  `cargo test` passes on that target. Build on other targets is not proof.
- Other unreached files go to `quarantine.txt`, one line each, with a reason.

Falsifiers: (a) the test-name diff is red on any `-` line outside the rename map;
(b) a planted test that reads a planted file must fail once that file is deleted;
(c) `cargo test` passes in every cell.

### Layer 0 upward edges: found, not complete

Found by search and reading:

- `src/contracts/adapter.rs:12`: `use crate::cli::commands::AnalyzeCommands;`
- `src/contracts/cli_impl.rs:9`: `use crate::cli::{commands::AnalyzeCommands, Commands};`
- `src/contracts/cli_mapping.rs:5`: `use crate::cli::commands::AnalyzeCommands;`

All three modules are declared unconditionally at `src/contracts/mod.rs:6-8` [read].
`pmat query` is ranked search, so an absent hit proves nothing. Not searched:
`crate::` paths in `models`, `utils`, `protocol` and `state`; inline qualified
paths; `super::` chains; macro-generated paths. "No other edge" is not established.

**The check that must report zero upward edges before any layer is split out** is
Wave 3 (a), run per layer crate: `cargo tree -p <layer crate> --edges normal` lists
no higher-layer crate, and `cargo check -p <layer crate> --all-features --all-targets`
passes. Default features alone would miss a `cfg(test)` or feature-gated edge. The
compile is the proof; the search list is not.

- **B1 (blocks Wave 3):** move the three files to the facade, or retype
  `AnalyzeCommands` in layer 0.
- **B2 (blocks the layer-1 split):** `src/tdg/mod.rs:37-38` comments out
  `pub mod export;` for a "circular dependency" [read]. The tool lists
  `src/tdg/export.rs` as an orphan [cmd]. The cycle itself is not measured.

### Layers (hypothesis)

| Layer | Provisional crate | Modules |
|---|---|---|
| 0 | `pmat-core` | `models`, `utils`, `contracts`, `protocol`, `state`, `cli_exit` |
| 1 | `pmat-analysis` | `ast`, `tdg`, `entropy`, `graph`, `quality`, `unified_quality`, `qdd`, `red_team`, `docs_enforcement`, `roadmap`, `maintenance`, `wasm`, `agents_md`, `explain` |
| 2 | `pmat-services` | `services` |
| 3 | `pmat` facade and binaries | `cli`, `mcp*`, `handlers`, and the rest |

Layer N depends only on layers below N. Cargo rejects crate cycles, so after the
split an upward edge is a compile error. Wave 3 path maps must tell `src/tdg/`
(layer 1) from `src/models/tdg*.rs` (layer 0).

### Wave 3: extract layer 0

Moves `models`, `utils`, `contracts`, `protocol` and `state` into `pmat-core`;
`pmat` re-exports them. Blocked by B1 and by the publishing decision.

- (a) The zero-upward-edge check above, per layer crate.
- (b) `tests/reexport_paths.rs`, registered as a `[[test]]` (`autotests = false`,
  `Cargo.toml:45` [read]), names every re-exported path under `pmat::`. Red if any
  fails to compile.
- (c) The Wave 2 test-name diff, with target `pmat`.

## Relation to ADR-001

ADR-001 places the Popper scorer at `server/src/services/popper_score/`
(`ADR-001:108`). `git ls-files server` is empty [cmd], so that path is stale. Its
requirement R4 (`ADR-001:22`, workspace members) assumes members that do not exist.
This ADR does not amend ADR-001. The Wave 3 PR states whether R4 holds after the split.

## Consequences

- **Public API:** `pmat` keeps both binaries and re-exports every public module.
  Moving an item without a re-export breaks `use pmat::...`.
- **Publishing:** dependencies publish first. Each layer crate is either published
  in layer order or folded back into `pmat`. This is decided before Wave 3.
- **Package size:** a split moves bytes between packages. Each crate needs its own
  `exclude` list (see the size note at `Cargo.toml:21-27` [quoted]).
- **Feature flags:** the feature names stay on `pmat` and forward to the owning
  crate. The default and `--no-default-features` builds must pass after each step.
- **Build and test time:** not measured. Each split PR records before and after on
  one runner.

## Not measured

Reachability by cell or target; upward edges beyond the three above; module cycles
beyond `tdg`; build and test times; feature-combination results after a split.
