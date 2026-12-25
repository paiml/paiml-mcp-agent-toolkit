## Summary

### Check the staged version of a file, whatever its name (#2729)
The pre-commit hooks read the files in the working tree. A finding that was staged and then corrected there got through, a file staged and then deleted was skipped, and an untracked file could stop a commit it is not part of. When the working tree has anything that is not staged, the checks now read a copy of the index. For the 76 MB of pmat itself the copy takes 0.6 seconds.

The post-commit hook of `--tdg-enforcement` wrote untracked files into the baseline, so they were not new later. It now measures the commit.

git puts a name with a quote or a backslash in quotes, and no file has that name. The hooks ask for the names with -z.

### Give every setting of tdg-rules.toml an effect, or refuse it (#2729)
The hook of `hooks install --tdg-enforcement` asked for grade B+ in every language. `min_grades`, `rust_min_grade`, `typescript_min_grade` and `python_min_grade` were read and not used. They now reach the hook: `tdg check-quality --min-grade` accepts `B+,rust=A,python=B`.

`auto_update_on_merge`, everything in `[ci_cd]` and unknown names had no effect either. A file that has them is refused with their names, so that nobody relies on them.

Closes #2729

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
