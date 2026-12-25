## Summary
`pmat maintain health` counts technical debt in one function now, and the rules behind its numbers are proven.

- **One detour less:** the check used a second detection framework that copied every item into types of its own. It was the only command that did. The framework goes in a later PR.
- **Same result:** same file types, same folders, same counting. A new test counts items, files and skipped files in a small project.
- **Contract with proofs:** `contracts/health-debt-v1.yaml` has four rules, each with a Lean theorem. The severe items and the files are never more than the items. No debt passes, and one severe item fails.

What is checked less: nothing.

Refs #2730

## Test plan
- [ ] RESULT
- [x] `lake build` of all proofs, no `sorry`.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
