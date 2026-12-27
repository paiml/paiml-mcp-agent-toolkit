# ADR-003: Do not build `pmat-surface` as specified

**Status:** Proposed. The maintainer decides
**Date:** 2026-12-27
**Tracking issue:** #2687 (epic: one `Operation` trait, three adapters, one emitted contract)

## Question

#2687 wants each operation written once, as a Rust trait, with thin adapters for the command
line, HTTP and MCP. It names `tdg` as the first domain and four reasons to abort. One is enough:

1. hand-written lines fall by less than 20 % after step 0
2. more than 0 escape hatches on `tdg`, or more than 1 on `comply`
3. any new transitive crate
4. any difference in JSON from the output of today

Step 0, one MCP dispatcher, is done.

## What was measured

On the branch of step 0, 2026-12-26.

| Reason to abort | Result | Fires |
|---|---|---|
| 1. Lines | Not measured. The others decide | unknown |
| 2. Escape hatches on `tdg` | At least 1, because of 4 | yes |
| 3. New crates | 4: `schemars`, `schemars_derive`, `serde_derive_internals`, `dyn-clone` | yes |
| 4. JSON | The two outputs share one field name | yes |

**Crates.** The plan gives `pmat-surface-types` the dependencies `serde` and `schemars`. `schemars`
is not in `Cargo.lock`. A new package with those two dependencies locks four crates that ours does
not have. So the plan breaks its own rule 3 before the first line of code.

**JSON.** The same one-file project, once through `pmat tdg . --format json`, once through
`tool_functions::analyze_tdg`, which is what the MCP handler calls:

- the command has `score.total`, `score.grade`, `files_analyzed`, `duplication.*`, `not_measured`, …
- the function has `status`, `message`, `result_type`, `results.average_score`, `results.files[]`, …
- only `git_context` is in both

One operation has one output. Either one of the two changes, which is reason 4, or an adapter
rewrites it, which is reason 2.

**The domain has only one live surface.** The MCP server advertises 21 tools and none is for `tdg`.
`TdgTool`, `TdgCompareTool` and six `tdg_*` handlers exist in `src/mcp_pmcp`, but nothing registers
them. `analyze_tdg` also reads `threshold`, `top_files` and `include_components` and ignores them.
There is nothing to unify for `tdg` until somebody wants it on MCP.

## Decision

Stop here. Do not add the trait, the crate or `pmat surface emit`.

Instead, in this order:

1. Remove the MCP handlers that nothing registers, or register them with options that work.
2. When a command and a tool should give the same answer, let both call one function that returns one
   result. `analyze_dead_code` works like that today: the tool and the command both call
   `run_dead_code_suite`.
3. Keep the tests that compare the advertised schemas with the arguments
   (`advertised_schema_parity_tests.rs`). They find what an emitted contract would find.

## What would prove this wrong

- A domain with two live surfaces and the same JSON on both, where a trait removes at least 20 % of
  the hand-written lines. `analyze dead-code` is the best candidate.
- `schemars` comes into the tree through another dependency, such as `pmcp`. Then reason 3 is gone.
- The maintainer accepts a new JSON for one of the two `tdg` outputs. Then 2 and 4 are gone.
