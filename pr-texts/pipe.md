## Summary
The MCP tool `proof_status` and the checks CB-1700 to CB-1702 waited for the end of a command and read its output afterwards. A pipe holds 64 KB, so a command that prints more never ended. pmat killed it at the time limit and reported "timed out", or "no commits sampled" after 20 seconds.

For pmat itself, `pv proof-status` prints 63,332 bytes and the `git log` of CB-1702 54,565, just below the limit.

- **`src/utils/bounded_command.rs` runs a command with a time limit.** It reads both pipes meanwhile and ends everything the command started. The code comes from `deny_refresh.rs`, and its three tests moved with it.
- **It no longer waits without a limit** when the command ends but leaves something running that holds the pipe. This changes `cargo deny`, clippy and the quality proxy, which used the old version: after 2 seconds they report an error instead of hanging.
- **`proof_status` and CB-1700 to CB-1702 use it.** `git`, `gh` and `pv` now run in a process group of their own. Ctrl-C reaches pmat but not them, they end at their next write or at the limit.

Three more places have their own copy of this code without the defect. They follow in the work on duplicates (#2779).

What is checked less: nothing.

Closes #2801

## Test plan
- [x] The old functions, copied unchanged from master: 60,000 bytes arrive, 200,000 bytes end in a timeout, in both places.
- [ ] New tests with 200 KB for both places and for the shared module, and one with a pipe that stays open. RESULT
- [ ] CI green on this PR.

GATE CHANGE: no.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
