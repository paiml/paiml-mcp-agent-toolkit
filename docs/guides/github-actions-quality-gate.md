# pmat in GitHub Actions

`cargo install pmat --locked` compiles pmat, which takes several minutes. The cache in these examples keeps the program between runs.

## The whole project

```yaml
name: Quality
on: [push, pull_request]

jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/cache@v4
        with:
          path: ~/.cargo/bin/pmat
          key: pmat-3.75.1-${{ runner.os }}
      - name: Install pmat
        run: command -v pmat || cargo install pmat --version 3.75.1 --locked
      - name: Quality gate
        run: |
          pmat quality-gate
```

`pmat quality-gate` ends with exit code 1 when it finds something that blocks. Two options for a project that does not pass yet:

```bash
pmat quality-gate --checks complexity,satd    # only these checks
pmat quality-gate --report-only               # show everything, never fail
```

## Only what a pull request makes worse

This measures the target branch and compares the pull request with it. Older problems do not stop anybody.

```yaml
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - name: Measure the target branch
        run: |
          git worktree add ../base "origin/${{ github.base_ref }}"
          cd ../base
          pmat tdg baseline create --path . --output "$RUNNER_TEMP/base.json"
      - name: Compare
        run: |
          pmat tdg check-regression --path . --baseline "$RUNNER_TEMP/base.json" --fail-on-regression
          pmat tdg check-quality --path . --baseline "$RUNNER_TEMP/base.json" --new-files-only --min-grade B
```

The first command judges the files that changed, the second one the new files. The [TDG guide](../TDG_GUIDE.md) explains the grades.

## Findings in the "Security" tab

GitHub shows findings in SARIF format next to the code. The job needs the permission `security-events: write`.

```yaml
      - name: Complexity
        run: |
          pmat analyze complexity --format sarif --output complexity.sarif
      - uses: github/codeql-action/upload-sarif@v3
        with:
          sarif_file: complexity.sarif
```

With `--fail-on-violation` the step also fails when a function is over the limit.
