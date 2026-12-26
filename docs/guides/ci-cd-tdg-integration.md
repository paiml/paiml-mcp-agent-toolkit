# Check the grade of every commit

`pmat tdg` grades files from A+ to F. With two git hooks, a commit that lowers a grade is stopped on your computer. The same comparison works in every CI system.

## The hooks

```bash
pmat hooks install --tdg-enforcement
```

- `pre-commit` compares the staged files with the last saved state, asks for a minimum grade in new files, and checks the format, the length of Rust files and shell scripts.
- `post-commit` saves the state of the commit in `.pmat/baseline.json`.

A hook of your own stays where it is, and the command says so. `pmat hooks uninstall` removes both hooks again. When you have edited one of them, a copy stays.

## Settings

Without a file, the values below apply. To change some of them, create `.pmat/tdg-rules.toml` and run the command above again, because the hooks contain the settings.

```toml
[quality_gates]
mode = "strict"                 # "warning" lets every commit through, "disabled" checks nothing
max_score_drop = 5.0            # points that a file may lose
allow_grade_drop = false
block_on_regression = true
block_on_new_files_below_threshold = true

[baseline]
baseline_path = ".pmat/baseline.json"
auto_update_on_commit = true
store_in_git = true             # see below
```

New files need B+. Other grades for single languages:

```toml
[quality_gates.min_grades]
rust = "A"
python = "B"
```

pmat refuses a file with a setting that it does not know, and names it.

pmat keeps the folder `.pmat` out of git. To share the saved state with others, add it once; from then on `store_in_git` stages every new state for the next commit:

```bash
git add --force .pmat/baseline.json
```

## In CI

Save the state of the target branch, then compare. The commands are the same everywhere; `../base` is a checkout of that branch:

```bash
pmat tdg baseline create --path ../base --output base.json
pmat tdg check-regression --path . --baseline base.json --fail-on-regression
pmat tdg check-quality --path . --baseline base.json --new-files-only --min-grade B+,rust=A,python=B
```

Both checks end with exit code 1 when they find something. A complete example is in [pmat in GitHub Actions](github-actions-quality-gate.md).

## When a commit is stopped

1. The hook names the file and the grade before and after.
2. `pmat tdg src/main.rs --include-components` shows which part of the score is low.
3. If the change is right as it is, accept the new state: `pmat tdg baseline update --baseline .pmat/baseline.json`
