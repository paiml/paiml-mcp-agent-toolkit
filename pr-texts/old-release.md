## Summary
Deletes the old way to release: about 2,000 lines that nobody uses since `make publish-from-tag` exists.

- `make release-patch`, `-minor`, `-major` and `-auto` bumped the version, tagged and published in one go from the working folder, and `make crate-release` published from there as well. The rules say the opposite: a version bump is a pull request, and the crate is published only from its tag.
- With them go `scripts/create-release.ts` with its helpers and tests, `scripts/release-checklist.sh`, and two workflows that were already switched off (`*.yml.disabled`).
- `make release-ready` checks what a release needs, for exactly one commit.
- The release guide described jobs that `release.yml` no longer has, and the list of workflows named nine files that do not exist. Both now describe what is there.

**No successor:** the old checklist called `cargo outdated` and `cargo semver-checks`. Both printed a hint and never stopped a release.

What is checked less: these two hints.

Refs #2742

## Test plan
- [x] `make -n` works for the changed targets, and no target calls a deleted file.
- [x] No workflow, script or guide names a deleted file. Old audits, archived bug reports and roadmap entries still do.
- [ ] `actionlint` on the workflows: no new remark.
- [ ] CI green on this PR.

GATE CHANGE: yes

🤖 Generated with [Claude Code](https://claude.com/claude-code)
