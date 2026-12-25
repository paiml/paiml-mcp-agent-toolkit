## Summary
39 pages described commands or services that pmat does not have or that do not work: `pmat mutate` (21 pages, 19 of them deleted), `pmat unified-quality`, `pmat memory`, `pmat excellence-tracker`, `pmat lint-makefile`, a REST interface, a terminal interface and MCP tools for single languages. The indexes no longer link to them. Old release notes and sprint reports stay as they were written.

The files for Homebrew, Chocolatey, AUR, Debian and Docker go too. None of the packages exists: Homebrew, Chocolatey and Docker Hub answer 404, and AUR finds no result. The files name versions from 2.10 to 2.17x, and the `Dockerfile` copied `server/` and `crates/pmat-dashboard/`, which are not in the project. `docker-publish.yml` goes with its test and its part of the contract. `cargo install pmat` and the archives of each release stay as they are.

The two sample projects for test tools keep their code and get a short README.

Refs #2727

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
