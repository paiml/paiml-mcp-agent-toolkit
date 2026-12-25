## Summary
Since v3.73.0 the program of the 3D showcase page knew only one of its seven sliders. All of them filter again, "Clear Filters" puts everything back, and a text in the search field stays when you click a file. The rules are already in the model; this part connects them to the page.

The page shows this only after the shipped WASM file is rebuilt. That happens in the last PR of this ticket, together with the lists, the graph and the tour.

What is checked less: nothing.

Refs #2758

## Test plan
- [x] The tests of the small crate.
- [x] clippy for the small crate, also for the WASM target: nothing new. Six older remarks are on `master` as well; no CI job lints this crate.
- [x] Commit hooks: format, SATD and clippy.
- [ ] CI green on this PR.

Not tried in a browser: this part alone. With all parts of the ticket together, all 65 actions I tried in Chrome worked.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
