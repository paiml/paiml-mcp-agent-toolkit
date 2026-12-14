# ADR-002: Split the single `pmat` crate into layered crates

**Status:** Proposed
**Date:** 2026-12-14
**Tracking issue:** #1017 (files that no build target reaches)

## Context

The repository is one Cargo package, `pmat` (version 3.48.1, `Cargo.toml:2-4`).
Its `[workspace]` table has `resolver = "2"` and no `members` key (`Cargo.toml:1103-1104`).
Issue #1017 reports tracked `.rs` files that no compilation target reaches, and
the analyzers that grade them. This ADR decides the order of work. It changes no code.

Every number below was produced by the command shown, against `origin/master` at
`9666e826148a`. Commands run from the repository root; no compiler was run.

### Measured size

| Measure | Value | Command |
|---|---|---|
| Tracked `Cargo.toml` files | 5 (root plus 4 nested; none is a workspace member) | `git ls-files '*Cargo.toml' \| wc -l` |
| Workspace members | 0 | `grep -c '^members' Cargo.toml` → `0` |
| Tracked `.rs` files | 4,559 | `git ls-files '*.rs' \| wc -l` |
| Tracked `.rs` files by top-level directory | src 4,160; tests 257; examples 117; benches 9; fuzz 7; fixtures 3; at root 6 | `git ls-files '*.rs' \| cut -d/ -f1 \| sort \| uniq -c` |
| `.rs` files directly in `src/` | 18 | `git ls-files 'src/*.rs' \| grep -c '^src/[^/]*\.rs$'` |
| `.rs` files in 38 `src/` subdirectories | 4,142 | `git ls-files 'src/*.rs' \| cut -d/ -f2- \| grep '/' \| cut -d/ -f1 \| sort -u \| wc -l` → 38 directories |
| Largest `src/` directories | services 1,461; cli 1,199; tdg 221; tests 202; models 89; ast 88 | `git ls-files '*.rs' \| cut -d/ -f1-2 \| sort \| uniq -c` |
| Inside `src/cli/` | handlers 889 of 1,199 | `git ls-files 'src/cli/*.rs' \| cut -d/ -f3 \| sort \| uniq -c` |
| Lines of `.rs` under `src/` | 340,596 | `git ls-files 'src/*.rs' \| xargs wc -l` |
| Crate root | `src/lib.rs`, 695 lines, 41 `pub mod` declarations | `wc -l src/lib.rs`; `grep -c '^pub mod' src/lib.rs` → `41` |
| Crate root test-only modules | 8 `#[cfg(test)]` modules, declared in `lib.rs` | read `src/lib.rs:564-695` |
| Binary crates | 2 (`src/bin/pmat.rs`, `src/bin/pmat-agent.rs`; the second needs `mcp-integration`) | `grep -c '^\[\[bin\]\]' Cargo.toml` → `2`; read `Cargo.toml:52-55` |
| Declared targets | 14 `[[test]]`, 29 `[[example]]`, 9 `[[bench]]`; `autotests = false` | `grep -c` on each `[[...]]` header in `Cargo.toml` |
| Feature flags | 71 keys in `[features]` (`Cargo.toml:452-680`) | `head -n 680 Cargo.toml \| tail -n +452 \| grep -cE '^[a-z0-9_-]+ *= *\['` → `71` |
| Default features | 5: `core-languages`, `viz`, `http-client`, `standard-deps`, `mcp-http` | read `Cargo.toml:475` |
| Dependencies | 107 entries in `[dependencies]`; 12 in `[dev-dependencies]` | `head -n 406 Cargo.toml \| tail -n +57 \| grep -cE '^[A-Za-z0-9_-]+ *='` → `107`; same pattern over lines 410-423 → `12` |

Two facts from the crate root shape the split. First, 39 of the 41 `pub mod`
lines carry a `standard-deps` `cfg`; `cli_exit` (`lib.rs:132`) and `self_update`
(`lib.rs:139`) do not. Second, the library re-exports a small public surface
(`lib.rs:535-541`), and the rest of the surface is reached through the 41 module paths.

### Reachability: not measured here

This ADR does not measure reachability. No compile was run, and the analyzer
itself shells out to `cargo metadata`. The issue thread reports a count of
unreached files from a later build; that figure is quoted from the thread, not
re-measured. One case can be checked by reading: `src/tdg/mod.rs:37-38` comments
out `pub mod export;`, so that declaration does not reach `src/tdg/export.rs`.
Whether another declaration reaches it is what the sweep in step 1 must answer.

## Decision

**Step 1: reachability sweep, before any split.** Collect the compiler's dep-info
(`--emit=dep-info`) for every target (library, binaries, tests, benches, examples),
under the default feature set and under all features, and take the union. A
tracked `.rs` file in neither set is unreached. Step 1 reports unreached files and
changes nothing. A file may be pruned or quarantined only if it is unreached under
both feature sets and has zero `#[test]` functions.

**Step 2: split into layered crates, after step 1 has shrunk the tree.** The layers
below come from the module tree and the sizes above. The edges between modules
were not measured, so the layer membership is a hypothesis for the edge inventory
in Wave 3 to test.

| Layer | Provisional crate | Modules (from `lib.rs`) and directories | `.rs` files |
|---|---|---|---|
| 0 | `pmat-core` | `models`, `utils`, `contracts`, `protocol`, `state`, `cli_exit` | 188 (`cli_exit` not counted) |
| 1 | `pmat-analysis` | `ast`, `tdg`, `entropy`, `graph`, `quality`, `unified_quality`, `qdd`, `red_team`, `docs_enforcement`, `roadmap`, `maintenance`, `wasm`, `agents_md`, `explain` | 630 (`explain` not counted) |
| 2 | `pmat-services` | `services` (its largest subdirectories: `mutation` 109, `agent_context` 99, `rust_project_score` 63, `dap` 53, `repo_score` 45, `cache` 45) | 1,461 |
| 3 | `pmat` facade and binaries; `pmat-interfaces` if needed | `cli` (with `handlers` 889), `mcp_pmcp`, `mcp_server`, `mcp`, `mcp_integration`, `handlers`, `demo`, `viz`, `scaffold`, `prompts`, `agent`, `agents`, `modules`, `workflow`, `resources`, `stateless_server`, `unified_protocol`, `test_performance`, `self_update`, `parity` | the rest |

Dependency direction: a crate in layer N may depend only on crates in layers
below N. No lower layer may name a type from the facade or from an interface
module. Cargo rejects dependency cycles between crates, so once the split lands
this rule is enforced by the compiler. Inside today's single crate, Rust allows
cycles, so the edge inventory may find some. A module in a cycle moves down only
after its upward edge is removed.

Layer 2 is too large for one crate at 1,461 files. Its split by subdirectory
follows the edge inventory, and is not part of the first three waves.

## Consequences and risks

- **Published name and public API.** The package `pmat` stays the public crate and
  owns the two binaries. The facade re-exports every path in the current surface
  (the 41 modules and `lib.rs:535-541`), so `use pmat::...` keeps resolving. Moving an
  item without a re-export is a breaking change.
- **Publishing.** Cargo requires a dependency to be published before the crate that
  uses it. Each new layer crate either becomes a published crate (new names, a
  release order by layer) or is folded back into `pmat`. This decision must be made
  before Wave 3 lands.
- **Package size.** The manifest's `exclude` comment records a 9.4 MiB package
  against a 10 MiB crates.io limit (`Cargo.toml:21-27`). That figure is quoted, not
  re-measured. A split moves bytes between packages; it does not remove them. Each
  crate needs its own `exclude` list.
- **Feature flags.** The 71 feature names stay on `pmat`, and each one forwards to
  the crate that owns the code. Cargo unifies features across a dependency graph,
  so a feature combination may compile differently after the split. The check is that
  the set of feature names on `pmat` is unchanged and that the default and
  `--no-default-features` builds both pass.
- **Incremental build and test time: not measured.** Today, an edit to any of the
  4,160 `src/` files rebuilds one crate of 340,596 lines. After the split, an edit
  confined to layer 3 rebuilds layer 3 and the binaries, not layers 0 to 2. No
  percentage is claimed. Each split PR records build and test times before and after,
  with the command, on the same runner.
- **Test time and test identity.** `autotests = false`, so every test binary is one
  of the 14 declared `[[test]]` targets. Moving a test changes which binary runs it.
  Each wave compares the list of test names before and after.
- **`#[path]` and `cfg(test)` modules.** `lib.rs:643-646` includes `build_support.rs`
  by path, and eight test-only modules are declared in `lib.rs`. Moving them changes
  paths and must not change the test-name list.

## Waves

Each wave is one or more PRs. Each PR keeps the tests green and carries the
falsifying check named here.

**Wave 1: the sweep, report only.** Add a command that collects dep-info per
target and lists unreached tracked `.rs` files. It removes nothing and moves nothing.
- Falsifier (a): a planted, undeclared file under `src/` appears in the report.
- Falsifier (b): `src/tdg/export.rs` appears under the default features, unless a
  declaration elsewhere reaches it. If it does not appear, the sweep is wrong and
  the PR must say which declaration reaches it.
- Falsifier (c): no file named in the dep-info of any executed test target appears
  in the report.

**Wave 2: prune or quarantine.** Delete the files Wave 1 reports as unreached under both
feature sets with zero `#[test]` functions. Move the other unreached files to a
quarantine list in the repository, one line per file with its reason.
- Falsifier: `cargo test -- --list` before and after names the same tests, and the same
  target binaries build. A missing test name means the wave removed live code.

**Wave 3: extract layer 0.** Move `models`, `utils`, `contracts`, `protocol`, and `state`
into `pmat-core`, with `pmat` re-exporting them. This wave starts with the edge
inventory for those modules, and it does not start until the publishing decision is made.
- Falsifier (a): `pmat-core` has no dependency on `pmat`, and the edge inventory shows
  no edge from layer 0 to a higher layer. One such edge stops the wave.
- Falsifier (b): a compile-only test file names every re-exported path under `pmat::`
  and compiles.
- Falsifier (c): `cargo test -- --list` for `pmat` is unchanged.

## Not measured

- Reachability of any file. No compile was run.
- Module-to-module dependency edges, and so whether layer 0 has upward edges.
- Results of any feature combination after a split.
- Build and test times, before or after.
- The package size of the current tree (the 9.4 MiB figure is quoted from the manifest).
