## Summary
The second part for `pmat verify` and shared target folders. Cargo also reuses the run of a build script, and does not say so. If another checkout ran the script last, its generated code was compiled here, and broken code passed. This happened even when the other build only got its turn while ours waited for the lock of the target folder.

A run of a build script now counts only in one of three cases:
- cargo compiled the script in this run, so it also ran it;
- `root-output`, the last file that cargo writes in such a run, is newer than the first message of our cargo. From that message on, our cargo holds the lock, so nobody else can have written the file;
- a run of `pmat verify` in this checkout recorded it.

Otherwise the entry files get a new time and cargo runs again, as for compiled results. A missing file means "reused".

**What it costs:** if the output of a build script changed since the last `pmat verify` and the time does not prove who ran it, the project is built once more.

**Still open:** a build of another checkout in the moment between the end of cargo and the reading of the file times, and the other commands that take a verdict from cargo. The ticket lists them.

What is checked less: nothing.

Refs #2767

## Test plan
- [x] Three new tests. In one, a build script of the other checkout runs while our cargo waits for the lock.
- [x] I broke the change in three places, and the tests noticed each one: the time taken at the start instead of at the first message, a script run always trusted, and one never trusted after its compilation.
- [x] The scenario of a reviewer, three parallel builds in one folder, is red for the broken checkout in both stages.
- [x] The commands from the ticket, run with the new program on arm64: clippy and tests are red for the broken checkout and stay green for the good one, 7 of 7.
- [ ] Commit hooks: format, SATD and clippy.
- [ ] CI green on this PR.

GATE CHANGE: yes

🤖 Generated with [Claude Code](https://claude.com/claude-code)
