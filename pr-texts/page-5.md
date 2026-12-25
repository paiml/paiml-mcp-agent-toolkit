## Summary
With this, every control of the page does something again. The shipped WASM file is rebuilt from this source. `tests/showcase_controls.mjs` operates every control in Chrome and fails when one changes nothing that a user can see.

Refs #2758

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
