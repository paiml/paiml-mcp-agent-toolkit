## Summary
`make clean-room-install` installs a commit the way a stranger does. It packages the commit, installs the package in a fresh container of the official Rust image, without a cargo cache or a checkout, and tries the commands a first user tries.

- It installs as the README says, without `--locked`. A new version of a dependency that breaks the install is noticed.
- A failed check is exit 1. If nothing was measured, for example because the image or a temporary folder is missing, it is exit 2 and never a pass. `make` itself turns both into its own exit 2; the last lines say which one it was.
- The self-test runs on every pull request, next to the other release lints. It breaks each of the eight answers of pmat alone, once with another text and once with a crash, and it tries a container that fails or measures nothing. It uses stand-ins, so it needs no container.

Until now this was done with scripts that are not in this repository.

**Limits:** it checks the architecture of the machine it runs on. The Rust image also has git and common C libraries, so a system library that is missing on a bare machine is not noticed here. An install that fails because the network is down counts as a failed check.

What is checked less: nothing. The check is new here and stops no merge; its self-test does.

Refs #2742

## Test plan
- [x] `scripts/clean-room-install.sh --self-test`: 27 cases. I broke the script in twelve places, and the self-test noticed each one.
- [x] The eight checks on the published pmat 3.75.1 pass.
- [ ] One real run with this commit: RESULT
- [ ] CI green on this PR.

GATE CHANGE: yes

🤖 Generated with [Claude Code](https://claude.com/claude-code)
