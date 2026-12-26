---
effort: high          # MACS F4: pinned for reproducible cost/behavior
name: Refactoring with PMAT
description: |
  Finds the code that is worth refactoring with pmat, and measures whether it got better. Use this skill when:
  - User requests code refactoring, optimization, or improvement
  - Complexity analysis reveals complex functions
  - Code review identifies maintainability issues
  - Preparing legacy code for modernization
allowed-tools: Bash, Read, Write, Edit, Glob, Grep
---

# Refactoring with pmat

pmat measures, you change the code. The workflow:

1. **Baseline:** `pmat tdg baseline create --output before.json`. The tests must be green first.
2. **Choose a target.** Complex code that changes often comes first:
   - `pmat analyze complexity --path <path> --format full`
   - `pmat analyze churn --days 90 --top-files 5`
   - `pmat analyze duplicates --path <path>`
   - `pmat analyze dead-code --path .`
3. **Change one thing at a time:** extract a function, return early instead of nesting, merge a
   duplicate, delete unused code. Search for other uses before you delete something
   (`git grep -n "<name>"`): a library function can have users outside the project.
4. **Run the tests** after each step.
5. **Compare:** `pmat tdg baseline compare --baseline before.json`, and
   `pmat analyze complexity --path <file>` for the function you changed.

Report the numbers before and after as pmat printed them. If they did not improve, say so.
