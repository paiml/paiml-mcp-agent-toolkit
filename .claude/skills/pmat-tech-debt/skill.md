---
effort: high          # MACS F4: pinned for reproducible cost/behavior
name: Technical Debt Tracking with PMAT
description: |
  Lists the debt that comments admit (TODO, FIXME, HACK) with pmat, and follows it over time. Use this skill when:
  - User asks about technical debt or TODO comments
  - Planning sprint work and need to prioritize debt repayment
  - Conducting code audits or technical debt assessments
allowed-tools: Bash, Read, Write, Glob, Grep
---

# Technical debt with pmat

| Task | Command |
|---|---|
| List the debt comments | `pmat analyze satd --path .` |
| Only the severe ones | `pmat analyze satd --path . --critical-only` |
| Also in tests | `pmat analyze satd --path . --include-tests` |
| For a script | `pmat analyze satd --path . --format json --output debt.json` |
| Fail on any debt | `pmat analyze satd --path . --fail-on-violation` |
| Where code changes most | `pmat analyze churn --days 90 --top-files 10` |

For example, `pmat analyze satd --path src --critical-only` lists what to read first in `src`.

## Workflow: prioritize
1. List the comments. Read the code around each one: the comment alone does not say how bad it is.
2. Security and data loss first, then debt in files that change often, then the rest.
3. Give each item its file, line and reason.

## Follow it over time
Write `debt.json` for two commits and compare `total_violations` and `files_analyzed`. A lower count
with fewer files analyzed is not progress.

pmat does not estimate hours. If someone needs them, say that the estimate is yours.
