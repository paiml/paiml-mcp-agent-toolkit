## Summary
This deletes the experiments that no release of pmat contained, about 60,000 lines. Each was behind a feature that is off by default and in no bundle: `agent-daemon`, `agents-md`, `mcp-integration` and `unified-protocol`.

**What a user can notice**
- `pmat agent` is gone from the help and from the program. An installed pmat listed it as not available, and every subcommand ended with an error.
- The program `pmat-agent` is gone. Only a build with `--features mcp-integration` made it.
- `cargo install pmat --features agent-daemon`, and the other three, fail now.

The MCP server that ships, `pmat serve`, and all other commands do not change.

| Folder | Lines | What it was |
|---|---|---|
| `src/mcp_integration` | 13,369 | a second MCP server |
| `src/unified_protocol` | 7,634 | one service layer for command line, HTTP and MCP |
| `src/agent` | 7,504 | a background daemon |
| `src/agents` | 7,471 | actors and messages between agents |
| `src/agents_md` | 7,432 | read and run `AGENTS.md` files |
| `src/workflow` | 5,838 | a workflow engine |
| `src/resources` | 2,627 | limits for CPU, memory and network |
| `src/modules` | 980 | a module system |

Their tests, two documents, three configuration files and seven packages in `Cargo.lock` (`actix`, `crossbeam` and theirs) go with them. The code stays in the git history.

## What changes in CI
- `feature-tests` in the matrix ran three builds: `full`, `mcp-integration` and `unified-protocol`. The last two have nothing left to test. In their place comes the default build: three tests exist only there, because they check what pmat says about a feature it does not have.
- **`the_tests_that_do_run_are_not_flagged` wants more than 24,000 tests that run. It was 25,000.** The deleted features had about 1,300 tests of their own, so 24,303 remain. The number is a floor for the analysis of unrun tests, so that it does not pass on an empty list.
- The limits fall with the code: `.unwrap()` in `src` 15,770 → 14,593 (outside test modules 5,746 → 5,407), `panic!` 497 → 401, `allow` attributes 471 → 436, debt markers 254 → 252. Tests that no job compiles: 1,021 → 430.

**Eight Kani proofs can run now.** Kani could not build pmat because of `pmat-agent` and a dependency of it. I ran all eight by hand: seven succeed, and `verify_reachable_matches_transitive_closure` needs more than 24 GB of memory. The three contracts say so. They still count as not proved, because no CI job runs Kani.

Refs #2730

GATE CHANGE: yes

## Test plan
- [x] The tests about contracts, limits and traceability, after the last change to three contract files: 1,065 passed, 0 failed. CB-200: 1,526 definitions below grade A, 69 fewer; the limit follows.
- [x] The help pages of all commands and subcommands, compared with 3.75.1: 307 of 317 are still there. The ten missing ones are `agent` and its nine subcommands.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
