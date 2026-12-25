# Deep context

`pmat analyze deep-context` gives a short report about a project: its size, its most complex files,
and what to look at first.

```bash
pmat analyze deep-context
```

```text
  Files Analyzed:         2
  Total Functions:        5
  High Complexity Funcs:  0
  Average Complexity:     2.6

Top Files by Complexity
  1. /small/./tool.py - 4.0 avg complexity (1 functions, 0 high complexity)
  2. /small/./src/lib.rs - 2.2 avg complexity (4 functions, 0 high complexity)
```

| Option | Effect |
|---|---|
| `--format json`, `--format markdown` | the same data for programs and reports |
| `--format sarif` | findings with their lines, for CI |
| `--include-pattern '*.py'` | only these files |
| `--exclude-pattern '**/tests/**'` | not these files |
| `--top-files 20` | how many files to list |
| `-o report.md` | write to a file |

For the functions of a project with their signatures, use `pmat context`.
