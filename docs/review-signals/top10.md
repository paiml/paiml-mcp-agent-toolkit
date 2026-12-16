# Top 10 statically detectable failed-review signal classes

Reachable failed reviews: 5770 (a lower bound: the count covers review records that could be found, not all that existed).

Population: the newest 2500 failed reviews of the reachable set, with 8741 parsed finding items. 14 items were labelled `non_finding` (sub-bullets, repro lines, headings) and are excluded, so the denominator for "% of all" is 8727 findings. "% of reviews" divides by the 2500 selected reviews; reviews with no parsed finding stay in the denominator.

Classification is a single-label, first-match-wins rule set over the first 260 characters of each finding. It is a rule classifier, not a model. The rule set itself is not in this repository.

## Rebuild

Not reproducible from this repository. The counts above come from a private survey pipeline whose inputs (saved review records, cached API responses, and a hand-judged precision sample) are not committed. No command in this repository regenerates this table. Committing the pipeline, or a reduced version over public data, is open work (see the pull request's Remaining list).

## Top 10 (statically detectable = yes or partly), ranked by findings caught

| rank | signal class | definition (as a static diff check) | findings caught (n, % of all) | failed reviews touched (n, %) | detectable statically | example (finding text) | false-red risk |
|---|---|---|---|---|---|---|---|
| 1 | claim_vs_diff | The PR body, title or commit message states a checkable fact (file, line, test or row counts, a head SHA, a path, a named identifier) and the diff does not match it. Numeric and SHA claims can be checked exactly; prose claims cannot. | 1228 (14.1%) | 770 (30.8%) | partly | "The description says unprefixed, misspelled, and cross-type keys fail closed for typed resources" | Not yet measured. Run the claim extractor over merged PRs and count flags. |
| 2 | test_untested | A production branch, function, flag, case arm or exit code added or changed in the PR is referenced by no test in the same PR. Misses indirect coverage. | 865 (9.9%) | 636 (25.4%) | partly | "The `--socket-path` option of `pane_args` is new behaviour with no test" | Not yet measured. |
| 3 | test_vacuous_weak | An added test cannot fail: no assertion, a tautology, a lone `is_ok()`, or a result discarded with `let _ =`. Mutation runs catch more, but are dynamic. | 524 (6.0%) | 441 (17.6%) | partly | "`version_json_is_untouched` only asserts `!out.contains(...)`; empty or non-JSON stdout would still pass." | Not yet measured. |
| 4 | gate_ci_wiring | A new script or test file is referenced by no workflow, Makefile target or test list, or its only reference excludes pull requests. | 280 (3.2%) | 161 (6.4%) | yes | "not wired into the explicit test-command list" | Not yet measured. |
| 5 | input_edge | Changed parsing code has no case for an input it can receive: empty value, NaN or infinity, overflow, non-ASCII bytes, a trailing slash, a symlink. Lint patterns find some; a specific missed input needs a fixture. | 243 (2.8%) | 215 (8.6%) | partly | "`parse_decimal_f64` rejects the finite literal `0e400` because `pow10_f64(400)` is infinity and `0 * inf` is NaN" | Not yet measured. |
| 6 | doc_stale | A comment, docstring, README or help text states a count, name or behaviour that the diff changes or that adjacent code contradicts. | 200 (2.3%) | 183 (7.3%) | partly | "The header comment says the mutant killer covers \"each of the 4 guards\"" | Not yet measured. |
| 7 | error_handling | A failure is swallowed or mis-coded: `\|\| true` or `2>/dev/null` on the check itself, `unwrap_or` on a required value, `exit 0` on an error path, a pipeline's exit code ignored. Whether a swallow is intended needs the spec. | 190 (2.2%) | 170 (6.8%) | partly | "`hash.as_str().unwrap_or(\"\")` prints an empty value for a non-string output hash, hiding the malformed hash" | Not yet measured. |
| 8 | shell_safety | Shell hazards that shellcheck or a fixed pattern list detect in added lines: unquoted expansion, `set -u` on a possibly unset variable, pipe into `head` under pipefail, interpolated `trap`, GNU-only sed or awk syntax. | 139 (1.6%) | 117 (4.7%) | yes | "Missing `# shellcheck shell=bash` directive causes `shellcheck -S error` to fail with SC2148" | Not yet measured. |
| 9 | concurrency_race | Shared state is written with no lock or atomic rename; a workflow with write permission has no `concurrency:` group; a check-then-act on a path. Races need a stress run to confirm. | 83 (1.0%) | 69 (2.8%) | partly | "Two runs can now push metrics to the same ref at once and race or fail to push" | Not yet measured. |
| 10 | lint_compile | The change does not compile or fails fmt or clippy at head. CI already runs these commands, so the value is earlier signal, not new coverage. | 31 (0.4%) | 28 (1.1%) | yes | "line is 101 characters, over rustfmt's default limit" | Expected near zero, since these are the CI commands; not yet measured. |

False-red rates are not yet measured for any class. No detector exists yet. The measurement for each class is: run its detector over a set of clean merged PR diffs (PRs with no failed review at the merged head) and count flags; each flag on such a PR is a candidate false red until a person reads it.

## Cumulative coverage of the top 10

| top-k classes | findings caught (n, % of all) | failed reviews touched (n, % of 2500) |
|---|---|---|
| top 3 | 2617 (30.0%) | 1395 (55.8%) |
| top 5 | 3140 (36.0%) | 1512 (60.5%) |
| top 10 | 3783 (43.3%) | 1638 (65.5%) |

## Classes outside the top 10

| class | findings (n, % of all) | failed reviews touched (n, %) | why it is outside |
|---|---|---|---|
| logic_semantic | 2938 (33.7%) | 1423 (56.9%) | Not statically detectable: a defect in program logic (wrong value, order, state or scope). |
| unclassified | 1381 (15.8%) | 920 (36.8%) | Genuine findings that matched no rule. |
| guard_evasion | 542 (6.2%) | 414 (16.6%) | Not statically detectable: a guard accepts an input it must refuse, or refuses one it must accept. |
| spec_review | 61 (0.7%) | 46 (1.8%) | Not statically detectable: a contradiction between a spec and code. |
| security | 13 (0.1%) | 12 (0.5%) | Too few findings to rank, and precision is below 80%. |
| data_schema | 6 (0.1%) | 6 (0.2%) | Too few findings to rank, and precision is below 80%. |
| scope_size | 3 (0.0%) | 3 (0.1%) | Too few findings to rank, and precision is below 80%. |

`non_finding` (14 items) is outside the table and outside the denominator.

## Rule precision

Method: for each class, a seeded random draw of 3 to 12 findings (145 in all), judged by the person who wrote the rules. This is not an independent judgment, which biases precision upward. Each figure has a wide interval because the samples are small.

All classes: 112 of 145 correct (77%). Classes under 80% precision: gate_ci_wiring, doc_stale, shell_safety, concurrency_race, logic_semantic, spec_review (75% each), security (58%), data_schema (33%), scope_size (33%). These are flagged, not fixed.

## Measured and inferred

- Measured by script from the saved inputs: all counts, percentages and cumulative coverage.
- Inferred: the class of each finding (rule classifier, precision above), the statically-detectable verdicts (reasoned from the finding text; no detector was built or run), and every false-red entry (not yet measured).
