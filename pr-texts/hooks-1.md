## Summary

### Look for git hooks where git does (#2729)
`repo-score`, `popper-score` and `hooks status --stack` joined `.git/hooks`. In a linked worktree `.git` is a file, and with `core.hooksPath` git uses another folder, so they found nothing and took points off.

### Say when git will not run the hooks that were written (#2729)
`comply enforce`, `work init` and `hooks install --stack` write to the repository's own folder, because `core.hooksPath` may name one that all repositories share. They now say when git does not run the hooks there. The JSON output of `comply enforce` has it as `used_by_git`.

### Changed after the first review
- `hooks install --stack` wrote into the folder of `core.hooksPath`. It writes to the repository's own folder again. The new test `install_stays_out_of_a_shared_folder` fails with that mistake.
- Keeping a copy of an edited hook before it is removed is no longer part of this PR. It gets its own.

Refs #2729

## Test plan
- [x] With the mistake from the first review put back, `install_stays_out_of_a_shared_folder` fails (1 file in the shared folder instead of 0). With the fix it passes.
- [x] Every library test whose name holds `hooks`, `enforce`, `hook_`, `precommit`, `historical_integrity` or `closing_keywords`: 885 passed, 0 failed.
- [x] Commit hooks: format, SATD and clippy.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
