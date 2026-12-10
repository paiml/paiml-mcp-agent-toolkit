# Phase 0b: top-10 statically detectable signal classes

Reachable failed reviews: 5770 (lower bound; see COUNT.md). Rebuild command: see README.md, "Rebuild".

Population: the newest 2500 failed reviews of the reachable union (disk receipts plus GitHub-only FAIL comments; see COUNT.md),
8741 parsed finding items. 14 items were labelled `non_finding` (sub-bullets, "Repro:" lines, headings) and are excluded;
the denominator for "% of all" is 8727 findings. "% of reviews" divides by the 2500 selected reviews (reviews with no parsed finding stay in the denominator).
Classification is a single-label, first-match-wins rule set (classes.tsv, priority order) over the first 260 characters of each finding. It is a rule classifier, not a model.

## Top 10 (statically detectable = yes or partly), ranked by findings caught

| rank | signal class | definition (implementable as a static diff check) | findings caught (n, % of all) | failed reviews touched (n, %) | detectable statically | real example (repo#pr file:line, quote) | false-red risk |
|---|---|---|---|---|---|---|---|
| 1 | claim_vs_diff | PR body, title or commit message states a checkable fact (file/line/test/row/mutant counts, "+N/-M", a head SHA, a file path, a named function, flag or variable, "closes #N") and the diff at head disagrees or lacks it. Static check: extract numerals next to files\|lines\|tests\|rows\|cases\|mutants\|hunks, 7-40 hex tokens and backticked identifiers from the body; compare with `git diff --numstat`, the head SHA and the identifiers present in added lines; flag every unmatched claim. Numeric and SHA claims are exact; prose claims ("fails closed", "one bounded retry") are not. | 1228 (14.1%) | 770 (30.8%) | partly | forjar#1855 src/core/neutral/mq_manifest.rs:134 "The description says unprefixed, misspelled, and cross-type keys fail closed for typed resources" | Run the claim extractor over N merged PR diffs (N=200 recommended) and count flags per PR; every flag on a merged PR is a candidate false red until read. not_measured. |
| 2 | test_untested | A production branch, function, flag, `case` arm, exit code or script added or changed in the PR is referenced by no test, fixture row or self-test row in the same PR. Static check: for each added `fn`, `--flag`, `exit N`, `case` arm and new script in non-test files, search the PR's test files and self-test tables for the identifier, flag or code; flag if absent. Misses indirect coverage (a test that reaches the code through a wrapper), so partly. | 865 (9.9%) | 636 (25.4%) | partly | <private-repo> (PR and path withheld) "The `--socket-path` option of `pane_args` is new behaviour with no test" | Run over N clean merged PR diffs; count flags on PRs whose tests did cover the item indirectly. not_measured. |
| 3 | test_vacuous_weak | An added test or guard self-test cannot fail: no assertion, `assert!(true)`, a lone `.is_ok()`, `let _ =` on the result under test, an assertion on a value computed from the test's own input, `\|\| true` after the check, a mutant row that is never killed, or a fixture that does not reach the code (wrong depth, wrong path). Static check on added test hunks: no-assert test, tautology patterns, `let _ =` on the call under test, assertion operand derived only from literals. Mutation runs (delete the guarded line, expect red) catch the rest but are dynamic. | 524 (6.0%) | 441 (17.6%) | partly | aprender#7895 crates/apr-cli/tests/paiml_line_7667.rs:83 "`version_json_is_untouched` only asserts `!out.contains("paiml.com")`; empty or non-JSON stdout would still pass." | Run the tautology detector over N clean merged PR diffs; count flags on tests that do discriminate. not_measured. |
| 4 | gate_ci_wiring | A new or changed script, test, guard or contract file is referenced by no workflow, Makefile target, CI step-list file or test-list file, or its step has an event, path or `if:` condition that excludes pull requests, or a step runs before its prerequisite (`git ls-remote` before checkout). Static check: for every added `*.sh`, `*test*`, `check_*` path, search .github/workflows, Makefile, CI step-list directories and tests lists for the path; parse each referencing workflow's `on:` and `if:` for pull_request. | 280 (3.2%) | 161 (6.4%) | yes | aprender#8116 crates/aprender-simulate-yaml/tests/coverage_edges.rs:1 "not wired in `ci/explicit-test-commands.d/`" | Run the reference-search over N clean merged PR diffs; count new files flagged that were wired by a later PR on purpose. not_measured. |
| 5 | input_edge | Changed parsing or handling code has no case for an input shape that the code can receive: empty or unset value (`$HOME` under `set -u`), CR or LF in a token, a trailing slash, non-ASCII bytes, a quote or escape, an overflowing integer, an unterminated construct, a symlink. Static check: lint patterns only (bare `$1`/`$HOME` read under `set -u` without a default, `[ "$n" -ge N ]` on unvalidated input, `splitn` or `split` with no empty-segment guard, byte indexing of a `str`); the specific missed input needs a fixture, so partly. | 243 (2.8%) | 215 (8.6%) | partly | aprender#8116 url_codec.rs:206 "`parse_decimal_f64` rejects the finite literal `0e400` because `pow10_f64(400)` is infinity and `0 * inf` is NaN" | Run the lint patterns over N clean merged PR diffs; count flags. not_measured. |
| 6 | doc_stale | A comment, docstring, header, README, spec text or `--help` text states a count, name or behaviour that the diff changes or that adjacent code contradicts. Static check: numerals in comments next to nouns compared with the counted items in the same file ("each of the 4 guards" vs 7 calls), `contract_count`-style values vs the number of files, flag names in help text vs the flag parser, identifiers in comments that no longer exist. | 200 (2.3%) | 183 (7.3%) | partly | <private-repo> (PR and path withheld) "The header comment says the mutant killer covers "each of the 4 guards"" | Run the comment-vs-count check over N clean merged PR diffs; count flags. not_measured. |
| 7 | error_handling | A failure is swallowed or mis-coded: `\|\| true` or `2>/dev/null` on the check itself, `unwrap_or`/`unwrap_or_default` on a required value, `?` early return inside a per-item loop, `exit 0` on an error path, a missing `set -e`/`pipefail`, an empty value treated as absent, the exit code of a pipeline ignored. Static check: shellcheck/bashrs/clippy-class patterns plus the listed shapes; whether the swallow is intended needs the spec, so partly. | 190 (2.2%) | 170 (6.8%) | partly | aprender#8145 crates/aprender-notebook/src/report.rs:225 "`hash.as_str().unwrap_or("")` prints an empty value for a non-string output hash, hiding the malformed hash" | Run the pattern set over N clean merged PR diffs; count flags on intentional swallows. not_measured. |
| 8 | shell_safety | Shell hazards that shellcheck, bashrs or a fixed pattern list detect in the added lines: unquoted expansion, `set -u` with a variable that can be unset, a pipe into `head` under pipefail (SIGPIPE, exit 141), `trap "...$var..."` interpolation (SC2064), GNU-only sed or awk syntax (`\\|` alternation, `1{...}`), missing `--` before a user path, a heredoc sharing fd 0 with the loop. Static check: run shellcheck and bashrs lint on the changed shell files at head, plus the pipefail+head and trap-interpolation patterns. | 139 (1.6%) | 117 (4.7%) | yes | aprender#7928 scripts/guard_cargo_home.sh:1 "Missing `# shellcheck shell=bash` (or `sh`) directive causes `shellcheck -S error` to fail with `SC2148 (error)`" | Run shellcheck and the extra patterns over N clean merged PR diffs; count warnings on lines the PR adds. not_measured. |
| 9 | concurrency_race | Shared state is read, rewritten and moved into place with no `flock` or atomic rename; a workflow with `contents: write` has no `concurrency:` group, or its cancel condition can cancel a newer run; a check-then-act on a path (TOCTOU). Static check: a script that writes a state path with `>`, `>>` or `mv` and contains no `flock`; workflows with write permission and no `concurrency:`; `cancel-in-progress` expressions. Races between processes need a stress run, so partly. | 83 (1.0%) | 69 (2.8%) | partly | <private-repo> (PR and path withheld) "Two runs can now push metrics to the same ref at once and race or fail to push" | Run the pattern set over N clean merged PR diffs; count flags on state files that are single-writer by design. not_measured. |
| 10 | lint_compile | The change does not compile or fails fmt or clippy at head: a missing `use`, a type mismatch, an unused variable, an import-grouping or line-width fmt violation, a crate-level `deny` lint. Static check: `cargo check`, `cargo fmt --check` and `cargo clippy -D warnings` on the PR head. CI already runs these, so the value is earlier signal, not new coverage. | 31 (0.4%) | 28 (1.1%) | yes | <private-repo> (PR and path withheld) "line is 101 characters, over rustfmt's default limit" | Run cargo check, fmt and clippy at the head of N merged PRs; the false-red rate is the fraction red on a PR that merged green (expected near zero, as these are the CI commands). not_measured. |

False-red is `not_measured` for every class. No detector exists yet, so no false-red rate exists. The concrete measurement per class is in its last column:
run the detector over N clean merged PR diffs (a clean merged PR is one with no FAIL review at its merged head) and count flags; every flag on such a PR is a candidate false red until a person reads it.

## Cumulative coverage of the top 10

| top-k classes | findings caught (n, % of all) | failed reviews touched (n, % of 2500) |
|---|---|---|
| top 3 | 2617 (30.0%) | 1395 (55.8%) |
| top 5 | 3140 (36.0%) | 1512 (60.5%) |
| top 10 | 3783 (43.3%) | 1638 (65.5%) |

## Classes outside the top 10

| class | findings (n, % of all) | failed reviews touched (n, %) | why it is outside |
|---|---|---|---|
| logic_semantic | 2938 (33.7%) | 1423 (56.9%) | not statically detectable. Genuine defect in program logic (wrong value, wrong order, lost state, truncation, wrong scope) that matched no other rule. |
| unclassified | 1381 (15.8%) | 920 (36.8%) | unclassified: genuine findings that matched no rule |
| guard_evasion | 542 (6.2%) | 414 (16.6%) | not statically detectable. A guard, hook, lint or parser accepts an input it must refuse or refuses one it must accept (bypass, fail-open, false deny, missing attached-flag form, indented fence). |
| spec_review | 61 (0.7%) | 46 (1.8%) | not statically detectable. Contradiction between spec sections, spec section and code, or spec-quoted lines. |
| security | 13 (0.1%) | 12 (0.5%) | too few findings to rank, and precision is below 80%. Injection, traversal, SSRF, credential leak or unauthenticated path. |
| data_schema | 6 (0.1%) | 6 (0.2%) | too few findings to rank, and precision is below 80%. Invalid or inconsistent structured data: invalid TOML/YAML/JSON, ordinal collision, schema mismatch between two files. |
| scope_size | 3 (0.0%) | 3 (0.1%) | too few findings to rank, and precision is below 80%. PR exceeds a size ceiling or bundles unrelated files. |

`non_finding` (14 items) is outside the table and outside the denominator.
Reading the two big buckets: `logic_semantic` is the catch-all for genuine defects that needed reading the code (not statically detectable). `unclassified` holds genuine findings the rules did not label.
In the hand sample every unclassified item was a real finding, and about 3 of 8 would fit a named class with better rules, so the named-class counts above are lower bounds.

## Rule precision (hand-read stratified random sample)

Method: for each class, a random draw (`shuf -n N --random-source=<(yes SEED)`, fixed seeds; 3 to 12 findings per class, 145 in all) from work/findings.cls.tsv, read by the agent that wrote the rules, and judged
"does the finding belong to this class as defined". It is not an independent judge: the rule author read the sample, which biases precision up. n per class is small (3 to 12), so each figure has a wide interval.
Rules were edited in several rounds between samples (rule history work/classes.v3..v7.bak). A later check of each sampled finding against the final rules showed that the old security, scope_size and non_finding samples, and three error_handling rows, had changed class;
those classes were re-drawn under the final rules and the table uses the re-draws. test_vacuous_weak gained four phrases after its sample and was not re-drawn. The check cannot be re-run from hand-sample.tsv alone (it has no per-finding index), so it is recorded here, not reproduced.
Judgment file: work/hand-sample.tsv (class, y/n, sample file:row, repo#pr).

| class | correct / sampled | precision | status |
|---|---|---|---|
| unclassified | 8 / 8 | 100% | ok |
| claim_vs_diff | 7 / 8 | 88% | ok |
| guard_evasion | 7 / 8 | 88% | ok |
| input_edge | 7 / 8 | 88% | ok |
| lint_compile | 7 / 8 | 88% | ok |
| test_untested | 7 / 8 | 88% | ok |
| test_vacuous_weak | 7 / 8 | 88% | ok |
| error_handling | 8 / 10 | 80% | ok |
| non_finding | 8 / 10 | 80% | ok |
| concurrency_race | 6 / 8 | 75% | BELOW 80%: flagged, not fixed |
| doc_stale | 6 / 8 | 75% | BELOW 80%: flagged, not fixed |
| gate_ci_wiring | 6 / 8 | 75% | BELOW 80%: flagged, not fixed |
| logic_semantic | 6 / 8 | 75% | BELOW 80%: flagged, not fixed |
| shell_safety | 6 / 8 | 75% | BELOW 80%: flagged, not fixed |
| spec_review | 6 / 8 | 75% | BELOW 80%: flagged, not fixed |
| security | 7 / 12 | 58% | BELOW 80%: flagged, not fixed |
| data_schema | 2 / 6 | 33% | BELOW 80%: flagged, not fixed |
| scope_size | 1 / 3 | 33% | BELOW 80%: flagged, not fixed |

All classes: 112 / 145 correct (77%) over 145 sampled findings.

Classes under 80%: the ones marked BELOW 80%. Four of them are in the top 10 (gate_ci_wiring, doc_stale, shell_safety, concurrency_race, all at 6 of 8): the sample is 8 items, so one more miss gives 63% and one fewer gives 88%; the figure cannot separate 75% from 80%. `security` has 13 items in all and 12 were read, so its 58% is close to the full-population figure. `data_schema` (6 items) and `scope_size` (3 items) are too small to rank.
They are flagged rather than fixed; fixing them needs a larger independent sample, which was not done in the time allowed.

## What is measured and what is inferred

- Measured by script from cached inputs: all counts, percentages, cumulative coverage, per-class review sets.
- Inferred: the class assigned to each finding (rule classifier, precision above), the detectable-statically verdicts (reasoned from the finding text, no detector built or run), every false-red entry (not_measured).
