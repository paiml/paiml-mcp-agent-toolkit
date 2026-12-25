# Big-O analysis

`pmat analyze big-o` estimates how the running time of each function grows with its input. It counts
nested loops and looks for recursion, sorting and iterators. It does not know how often a loop runs,
so read the result as a hint where to look.

```bash
pmat analyze big-o
```

For a project with five functions:

```text
Total Functions Analyzed: 4
High Complexity Functions: 2

Complexity Distribution:
  O(1)       :    1 functions
  O(n)       :    1 functions
  O(n²)      :    2 functions
```

The fifth function is `first`. It calls `items.first()`, which may be recursion, so its class is
unknown and the confidence is below the limit of 50. `--confidence-threshold 0` shows it as unknown.

## Options

| Option | Effect |
|---|---|
| `--format detailed` | lists the functions with O(n²) and more, with the reason |
| `--format json`, `--format markdown` | the same data for programs and reports |
| `--high-complexity-only` | only O(n²) and more |
| `--confidence-threshold 80` | leaves out what is less certain; the default is 50 |
| `--include '**/*.rs'`, `--exclude '**/tests/**'` | which files to read |

## In CI

The command ends with 0 whatever it finds. To fail a job, read the JSON:

```bash
pmat analyze big-o --high-complexity-only --format json > big-o.json
jq -e '.summary.high_complexity_count == 0' big-o.json
```

## What is recognised

| Code | Result |
|---|---|
| no loop | O(1) |
| one loop, or an iterator | O(n) |
| a loop inside a loop | O(n²) |
| three loops inside each other | O(n³) |
| a call to sort | O(n log n) |
| recursion without a loop | unknown |
