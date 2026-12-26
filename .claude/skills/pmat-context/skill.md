---
effort: low          # MACS F4: pinned for reproducible cost/behavior
name: Deep Context Generation with PMAT
description: |
  Describes a codebase for a language model with pmat: files, functions, complexity. Use this skill when:
  - Starting work on unfamiliar codebases
  - Need quick understanding of project architecture
  - Preparing for refactoring or feature implementation
  - Creating documentation or technical specifications
allowed-tools: Bash, Read, Write, Glob, Grep
---

# Codebase context with pmat

| Task | Command |
|---|---|
| Describe the whole project | `pmat context --output context.md` |
| Describe one folder | `pmat context --project-path <folder> --output context.md` |
| Only some languages | `pmat context --languages rust,python --output context.md` |
| Find code by what it does | `pmat query "<what it does>" --limit 10` |
| The same with source code | `pmat query "<what it does>" --limit 3 --include-source` |
| Draw the dependencies | `pmat analyze dag --path . --output graph.mmd` |

For example, `pmat query "parse the settings file" --limit 5` finds the functions that do it.

## Workflow: get to know a project
1. Write the context to a file. It can be long, so read the headings first and then the parts you need.
2. Use `pmat query` for each question that is left, and read the source it names.
3. Answer with file and line. Say so when the context does not contain the answer.

The context is a snapshot. Write it again after a change. `pmat query` updates its index by itself.
