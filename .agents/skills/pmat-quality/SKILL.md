---
effort: xhigh          # MACS F4: pinned for reproducible cost/behavior
name: Code Quality Analysis with PMAT
description: |
  Measures code quality, complexity and technical debt with pmat. Use this skill when:
  - User mentions "code quality", "complexity", "technical debt", or "maintainability"
  - Reviewing code or conducting code review
  - Modifying or refactoring existing code files
  - Creating pull requests or preparing commits
allowed-tools: Bash, Read, Glob, Grep
---

# Code quality with pmat

Measure before you change something, and again afterwards. Report what the output says, with the
number of files it covers. Never estimate a number that pmat did not print.

| Question | Command |
|---|---|
| How good is this file or folder? | `pmat tdg <path>` |
| Why does it have this grade? | `pmat tdg <file> --explain` |
| Which functions are too complex? | `pmat analyze complexity --path <path> --format full` |
| Which code is unused? | `pmat analyze dead-code --path .` |
| Which TODO, FIXME and HACK comments are there? | `pmat analyze satd --path <path>` |
| Does the project pass its gate? | `pmat quality-gate` |

`--format json` prints the same data for a script, `--output <file>` writes it to a file.

For example, `pmat tdg src/lib.rs --explain` names the functions that cost a file its grade.

## Workflow: review a change
1. `pmat analyze complexity --path <path>` for each changed folder.
2. `pmat analyze satd --path <path>` for new debt comments.
3. `pmat quality-gate --checks complexity,satd`. It ends with an error when a check blocks, and its
   output names the limits it used.

## When a command fails
Read the message and `pmat analyze <command> --help`. A result for 0 files says nothing about quality.
