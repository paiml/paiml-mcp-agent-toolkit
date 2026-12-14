# ADR-002: Split the single `pmat` crate into layered crates

**Status:** Proposed
**Date:** 2026-12-14
**Tracking issue:** #1017 (files that no build target reaches)
**Amends:** no (see "Relation to ADR-001")

## Context

The repository is one Cargo package, `pmat` (version 3.48.1, `Cargo.toml:2-4`).
Its `[workspace]` table has `resolver = "2"` and no `members` key (`Cargo.toml:1103-1104`).
Issue #1017 reports tracked `.rs` files that no compilation target reaches. This ADR
decides the order of work. It changes no code and runs no compiler.

Tags: `[cmd]` = run against `origin/master` (`9666e826148a`), command shown; `[read]` =
counted or read by hand, not re-run here; `[quoted]` = from a source, not re-measured.

### Measured size

| Measure | Value | Tag | Command or source |
|---|---|---|---|
| Tracked `Cargo.toml` | 5: the root, plus `examples/rust-mutation-testing/`, `fixtures/rust/`, `fuzz/`, `test_coverage/`; none is a workspace member | cmd | `git ls-files '*Cargo.toml'` |
| Tracked `.rs` files | 4,559 | cmd | `git ls-files '*.rs' \| wc -l` |
| By top-level entry | src 4,160; tests 257; examples 117; benches 9; fuzz 7; fixtures 3; at the root 3 files (`build.rs`, `build_support.rs`, `test_exclude.rs`) and 3 single-file directories (`benchmarks/`, `comprehensive_language_test/`, `test_coverage/`) | cmd | `git ls-files '*.rs' \| cut -d/ -f1 \| sort \| uniq -c` |
| `.rs` directly in `src/`; `src/` subdirectories | 18; 38 | cmd | `git ls-files 'src/*.rs' \| awk -F/ 'NF==2' \| wc -l`; `... \| awk -F/ 'NF>2{print $2}' \| sort -u \| wc -l` |
| `src/services`, `src/cli`, `src/cli/handlers` | 1,461; 1,199; 889 | cmd | `git ls-files 'src/services/*.rs' \| wc -l`, and the same for `src/cli/*.rs` and `src/cli/handlers/*.rs` |
| Lines under `src/` | 340,596 | cmd | `git ls-files 'src/*.rs' \| xargs wc -l \| tail -n1` |
| Layer 0 files (table below) | 188, with `cli_exit.rs` not counted | cmd | `git ls-files 'src/models/*.rs' 'src/utils/*.rs' 'src/contracts/*.rs' 'src/protocol/*.rs' 'src/state/*.rs' \| wc -l` |
| Layer 1 files | 630, with `explain.rs` not counted | cmd | same pattern over the 13 layer-1 directories |
| `src/lib.rs` | 695 lines; 41 `pub mod` declarations; 8 `#[cfg(test)]` modules at `lib.rs:564-695` | cmd for lines; read for the rest | `wc -l src/lib.rs`; the declarations were read |
| Binaries, targets, features, dependencies | 2 bins (`Cargo.toml:52-55`); 14 `[[test]]`, 29 `[[example]]`, 9 `[[bench]]`; 71 features; 5 defaults (`Cargo.toml:475`); 107 + 12 dependencies | read / not re-run | the counts were read by reviewers; not re-run here |

### Reachability: not measured

No compile was run. The unreached-file count in the issue thread is [quoted]. One case
is read: `src/tdg/mod.rs:37-38` comments out `pub mod export;` ("Temporarily disable export
to fix circular dependency") [read]. Whether another declaration reaches
`src/tdg/export.rs` is what the Wave 1 sweep must answer.

## Decision

### Step 1: reachability sweep, report only, before any split

Terms:
- **Cell**: one build configuration. The cells are the feature sets (default,
  `--no-default-features`, `--all-features`), the two modes (`cargo build`, and
  `cargo test --no-run`, which adds `cfg(test)`), and each OS in the CI test matrix.
- **Live set**: the union, over every cell and every target (lib, both bins, every
  declared test, bench and example), of the source paths in `--emit=dep-info` output.
  The `build.rs` run is a cell too.
- **Unreached**: a tracked `.rs` file in no cell's live set.
- **Candidate set**: tracked `.rs` files under `src/` of the root package, minus:
  (i) every directory with its own `Cargo.toml` (`fuzz/`, `fixtures/rust/`,
  `examples/rust-mutation-testing/`, `test_coverage/`); (ii) `fixtures/`, read as data;
  (iii) every `build.rs` (the root one and the three under `src/services/`) and every
  file one reaches by `include!` or `#[path]` (`build_support.rs`, via `build.rs:11`
  and `src/lib.rs:643-646`); (iv) `tests/`, `benches/`, `examples/`, `src/bin/`.
  A file under `tests/` that no `[[test]]` declares is reported as `UNDECLARED`, never
  pruned: `autotests = false` means it compiles nowhere.
- **Stop rule**: if any cell fails to build, the sweep prints `INCOMPLETE <cell>`,
  reports no unreached file, and deletes nothing. This includes `--all-features`.
  A failed build is never read as "unreached".
- **Platform**: a file gated to one OS is live in that OS's cell. A file is unreached
  only if it is absent from every CI OS cell. A sweep run on one host prints
  `UNREACHED-ON-HOST`, which cannot be pruned.

### Prune rule (Wave 2)

A candidate may be pruned only if it is unreached in every cell and has zero test items
of any form: every attribute whose last path segment is `test` (`#[test]`,
`#[tokio::test]`, as at `lib.rs:575`), every `rstest` or `test_case` attribute, and
every macro invocation that expands to test items. A literal `#[test]` count is not
enough. The attribute count is [not measured]; Wave 2's test-name check is the
authoritative guard.

### Live-set guard

Before the first change, save the sorted live set `L0`. After each wave, recompute it
as `L1`. `comm -23 L0 L1` must print nothing unless the PR's rename map lists the path.
The guard is red when a live file is moved or deleted. Wave 1 proves it can fail: it
plants a live file (a declared module), moves it, and requires the guard to print that path.

### Step 2: split into layered crates, after step 1 has shrunk the tree

The layers come from the module tree and the sizes above. The edges between modules
were not measured, so the layer membership is a hypothesis for the Wave 3 edge check.

| Layer | Provisional crate | Modules and directories | `.rs` files |
|---|---|---|---|
| 0 | `pmat-core` | `models`, `utils`, `contracts`, `protocol`, `state`, `cli_exit` | 188 (+ `cli_exit`) |
| 1 | `pmat-analysis` | `ast`, `tdg`, `entropy`, `graph`, `quality`, `unified_quality`, `qdd`, `red_team`, `docs_enforcement`, `roadmap`, `maintenance`, `wasm`, `agents_md`, `explain` | 630 (+ `explain`) |
| 2 | `pmat-services` | `services` (largest: `mutation` 109, `agent_context` 99, `rust_project_score` 63, `dap` 53, `repo_score` 45, `cache` 45) | 1,461 [cmd] |
| 3 | `pmat` facade and binaries | `cli` (with `handlers` 889), `mcp*`, `handlers`, `demo`, `viz`, `scaffold`, `prompts`, `agent`, `agents`, `modules`, `workflow`, `resources`, `stateless_server`, `unified_protocol`, `test_performance`, `self_update`, `parity` | the rest |

Dependency direction: layer N depends only on layers below N. Cargo rejects crate cycles,
so after the split an upward edge is a compile error. Inside today's crate, a module in a
cycle moves down only after its upward edge is removed.

### Layer 0 upward edges: what the search found, not a proof

Method: `pmat query "use crate::cli" --path src/contracts --language rust --limit 40 --timeout 0`
(the default 60-second index deadline fails here; one run took about 5.5 minutes). `pmat query`
is ranked semantic search, not a match list, so an absent result proves nothing. It cannot
see inline qualified paths (`crate::cli::X` with no `use`), `super::`/`self::` chains,
re-exports, or macro-generated paths. The two edges below were confirmed by reading the files.

- `src/contracts/cli_impl.rs:9`: `use crate::cli::{commands::AnalyzeCommands, Commands};` (points to layer 3)
- `src/contracts/cli_mapping.rs:5`: `use crate::cli::commands::AnalyzeCommands;` (points to layer 3)

Not searched: `models`, `utils`, `protocol`, `state`, and every `crate::` path in
`contracts` other than `crate::cli`. "No other edge" is not established.

- **Blocker B1 (stops Wave 3):** break `contracts` to `cli` first. Move the two files
  to the facade, or replace `AnalyzeCommands` with a type that lives in layer 0.
- **Blocker B2 (not inventoried):** `src/tdg/mod.rs:37-38` disables `export` for a
  "circular dependency". That cycle sits inside layer 1, so this ADR's table does not
  describe it. It blocks the layer-1 split, not Wave 3, unless the cycle includes layer 0.

## Waves

Each wave is one or more PRs. Each PR states the falsifier's command and the output
that makes it fail.

**Wave 1: the sweep, report only.** Adds `scripts/reach-sweep.sh`. It prints
`UNREACHED <path>`, `UNDECLARED <path>`, `INCOMPLETE <cell>`, and, with `--explain`,
`REACHED <path> via <target> <module path>`. It removes and moves nothing.
- (a) Plant `src/zz_planted_unused.rs` with no declaration. Red if the output lacks
  `UNREACHED src/zz_planted_unused.rs`.
- (b) `src/tdg/export.rs`. The expected line is `UNREACHED src/tdg/export.rs` in the
  default cell, because `tdg/mod.rs:37-38` is the only declaration read and it is
  commented out. This is a prediction. Red if the sweep prints
  `REACHED src/tdg/export.rs` without a chain; the record must not call it measured
  until the sweep prints it.
- (c) No path in the dep-info of any executed test target may appear in `UNREACHED`.
  Red if one does.
- Live-set guard: the planted-move check above must go red.
- Not wired to CI or `pmat verify` in this wave; the Wave 1 PR says so, or wires it.

**Wave 2: prune or quarantine.** Deletes only files that pass the prune rule. Other
unreached files go to `quarantine.txt`, one line per path with its reason.
- (a) **Test-name comparison across the workspace.** For each cell and each target
  (`--lib`, `--bin pmat`, `--test NAME`, and so on), run
  `cargo test <target> -- --list --format terse` and write sorted `cell target name`
  lines. Compare before and after with `diff`. Red on any `-` line not covered by the
  rename map. A test moved to another file is the only permitted change, and it shows as
  `-` and `+` lines with the same name and target.
- (b) The live-set guard (above).
- (c) `cargo test --no-run` in every cell builds. Red on any failure.
- Not wired to CI or `pmat verify` at the time of this ADR.

**Wave 3: extract layer 0.** Moves `models`, `utils`, `contracts`, `protocol`, and `state`
into `pmat-core`; `pmat` re-exports them. Blocked by B1, and by the publishing decision
in "Consequences".
- (a) `cargo tree -p pmat-core --edges normal --prefix none` must not list `pmat`, and
  `cargo check -p pmat-core` must pass. Red on either. This is the compile proof of
  "no upward edge". The crate does not exist yet, so the check cannot run; Wave 3 stays
  blocked.
- (b) A compile-only test, `tests/reexport_paths.rs`, registered as a `[[test]]` (since
  `autotests = false`), names every re-exported path (the 41 modules and `lib.rs:535-541`)
  under `pmat::`. Red if any path fails to compile.
- (c) The Wave 2 test-name comparison, with `pmat` as the target.

### Relation to ADR-001

ADR-001 (Accepted, 2025-12-09) places the Popper scorer at
`server/src/services/popper_score/` (`ADR-001:108`). That directory is absent from the
tree (`git ls-files server` prints nothing), so ADR-001's Implementation section is
stale. Its requirement R4 ("Must support Cargo workspaces (code in members, docs at
root)", `ADR-001:22`) assumes workspace members that do not exist today. This ADR does
not amend ADR-001: it neither cites nor changes R4 or the scorer's design. The Wave 3 PR
must state whether R4 holds after the split. The stale path is a separate fix.

## Consequences and risks

- **Public API.** `pmat` keeps both binaries and re-exports the 41 modules and
  `lib.rs:535-541`. Moving an item without a re-export breaks `use pmat::...`.
- **Publishing.** Cargo requires dependencies to be published first. Each layer crate is
  either published (new names, a release order by layer) or folded back into `pmat`.
  This decision precedes Wave 3.
- **Package size.** The manifest comment records a 9.4 MiB package against a 10 MiB limit
  (`Cargo.toml:21-27`) [quoted]. A split moves bytes between packages and does not remove
  them. Each crate needs its own `exclude` list.
- **Feature flags.** The 71 feature names stay on `pmat` and forward to the crate that owns
  the code. Cargo unifies features across the graph, so a combination can compile
  differently after a split. The check: the feature-name set on `pmat` is unchanged, and
  the default and `--no-default-features` builds pass.
- **Build time and test identity.** Build and test time: [not measured]; each split PR
  records before and after on one runner. `autotests = false` (`Cargo.toml:30`) means a
  moved test may change binaries; the Wave 2 test-name comparison is the check.
- **`#[path]` and cfg(test) modules.** `lib.rs:643-646` includes `build_support.rs` by
  path; eight cfg(test) modules sit in `lib.rs`. Moving them must not change the test-name list.

## Not measured

- Reachability of any file (no compile was run); upward edges other than the two above;
  edges in layers 1 to 3; module cycles other than `tdg/mod.rs:37`.
- Test-attribute counts; feature-combination results after a split; build and test times;
  the current package size. Figures tagged `[read]` or `[quoted]` are not re-run here.
