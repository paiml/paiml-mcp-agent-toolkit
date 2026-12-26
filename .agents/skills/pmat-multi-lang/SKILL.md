---
effort: medium          # MACS F4: pinned for reproducible cost/behavior
name: Multi-Language Project Analysis with PMAT
description: |
  Measures projects with several programming languages with pmat. Use this skill when:
  - Working with projects containing multiple programming languages
  - Comparing quality metrics across languages
  - Understanding which language is used where
allowed-tools: Bash, Read, Write, Glob, Grep
---

# Multi-language projects

pmat finds the languages by itself. It has no command that compares languages, so measure each
folder on its own. The workflow, for example for a project with a Rust server and a Python client:

1. **Which languages, and where:** `git ls-files | sed 's/.*\.//' | sort | uniq -c | sort -rn`
2. **Complexity:** `pmat analyze complexity --path <folder> --format json` for each folder. Compare the
   median, not the maximum.
3. **Grade:** `pmat tdg <folder>` for each folder.
4. **Overview:** `pmat context --languages rust,python --output context.md`
5. **Search in one language:** `pmat query "<what it does>" --language python --limit 10`

## Before you compare
- Check that the number of files in the output fits the number from step 1. Files that pmat cannot
  read are not in the result.
- The same number does not mean the same in every language. Compare a language with itself over time.
- pmat does not follow calls from one language into another. Read those places yourself: FFI, HTTP
  interfaces, shared file formats.
