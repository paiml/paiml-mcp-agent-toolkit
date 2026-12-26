# Technical Debt Grading (TDG) Guide

`pmat tdg` gives a file or a project a score from 0 to 100 and a grade from A+ to F.

## Use it

```bash
pmat tdg src/main.rs                        # one file
pmat tdg . --include-components             # the project, with the six parts of the score
pmat tdg . --format json                    # also: markdown, sarif
pmat tdg . --quiet                          # only the number
pmat tdg compare src/old.rs src/new.rs      # two files or folders
```

## Stop a build

`--min-grade` ends with an error when the grade is lower:

```bash
pmat tdg . --min-grade B
```

To refuse only what gets worse, save the state first and compare with it later:

```bash
pmat tdg baseline create --path . --output .pmat/tdg-baseline.json
pmat tdg check-regression --path . --baseline .pmat/tdg-baseline.json --fail-on-regression
pmat tdg check-quality --path . --min-grade B --new-files-only --baseline .pmat/tdg-baseline.json
```

`check-regression` looks only at files that were there when the state was saved. The last command looks at the new ones.

## The score

| Part | Points | What costs points |
|---|---|---|
| Structural | 25 | functions with many paths |
| Semantic | 20 | deep nesting and long conditions |
| Duplication | 20 | repeated code |
| Coupling | 15 | many imports |
| Documentation | 10 | public items without a comment |
| Consistency | 10 | mixed indentation and naming |

| Grade | From | Grade | From | Grade | From |
|---|---|---|---|---|---|
| A+ | 95 | B+ | 80 | C+ | 65 |
| A | 90 | B | 75 | C | 60 |
| A- | 85 | B- | 70 | C- | 55 |

D starts at 50. Everything below is F.

## Settings

`pmat tdg . --config tdg.toml` uses your own weights and limits. The file must contain all of these fields; the values here are the defaults:

```toml
[weights]
structural_complexity = 25.0
semantic_complexity = 20.0
duplication = 20.0
coupling = 15.0
documentation = 10.0
consistency = 10.0

[thresholds]
max_cyclomatic_complexity = 30
max_cognitive_complexity = 25
max_nesting_depth = 4
min_token_sequence = 50
similarity_threshold = 0.85
max_coupling = 15
min_doc_coverage = 0.75

[penalties]
complexity_penalty_base = "Logarithmic"
duplication_penalty_curve = "Linear"
coupling_penalty_curve = "Quadratic"

[language_overrides]
```

## More

- [All options](cli-reference.md)
- `pmat tdg history --path src/main.rs` shows saved results of earlier commits.
- `pmat tdg dashboard` needs a build with `--features http-server`.
