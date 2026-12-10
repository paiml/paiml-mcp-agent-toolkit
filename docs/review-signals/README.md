# Failed-review survey: signal set v1

Survey of failed PR reviews (5770 reachable, lower bound) and the top-10
statically detectable signal classes over the newest 2500 of them.
Tracks paiml/paiml-mcp-agent-toolkit#2175 (slice of #2174).

## Files

- `COUNT.md`: the reachable failed-review count, the per-repo split, the
  disk-versus-GitHub gap and the method notes.
- `top10.md`: the top-10 signal table (findings caught, reviews touched,
  statically detectable verdict, a real example), the cumulative coverage,
  the rule precision sample and what is measured versus inferred.
- `signals-v1.tsv`: one row per signal class. Columns:
  - `class`: the class name used in `top10.md` and `COUNT.md`.
  - `first_rule_row`: row number in the classifier's `classes.tsv` where the
    class first appears. The classifier is first-match-wins in that order.
    `fallback` marks `unclassified`, which has no rule.
  - `rule_count`: number of classifier rules for the class.
  - `static_detectable`: the first verdict field of the class's entry in
    `class-meta.txt` (`yes` or `no`). The source does not label this field;
    the name is ours, and the value is copied as written.
  - `static_fully`: the second verdict field of the same entry (`yes` or
    `partly`, or `no` where no static check exists). Same caveat.
  - `definition`: what the class means, from `class-meta.txt`. For
    `non_finding` it is taken from `top10.md`.
  - `example_ref`: `repo#pr` and `file:line` of a real finding. A private
    repo is shown as `<private-repo>`.
  - `example_quote`: the quoted finding text.
  - `false_red_measurement`: how the false-red rate would be measured. It is
    `not_measured` for every class: no detector has been run.
  - `rules`: the classifier regexes for the class, joined with ` <OR> ` in
    `classes.tsv` order. This is a reading aid. The authoritative rule list is
    the `classes.tsv` file in the host directory below.

## Rebuild

The table is rebuilt by the host-local pipeline, not by anything in this
repo:

    bash <survey-host-dir>/collect.sh

`<survey-host-dir>` is the host-local survey directory (not in this repo).
`collect.sh` runs `parse-disk.sh`, `build-tables.sh`, `gh-parse.sh`, the
`classify.awk` classifier and `stats.sh`, and writes `COUNT.md` and
`top10.md` in that directory. It contacts GitHub only when run with
`FETCH=1` (GraphQL reads, about 31 points).

This is NOT reproducible from this repository alone. Its inputs are
host-local:

- the host's disk review-receipt store (top level only)
- the host's REVIEW-FAIL inbox lines, used for the cross-check
- the `cache/` directory of saved GraphQL responses
- `work/hand-sample.tsv`: the hand-judged precision sample
- the scripts, `classes.tsv` and `class-meta.txt`, all in `<survey-host-dir>`

The scripts and raw data are not committed here. The raw data contains
private review text.

`signals-v1.tsv` is not produced by `collect.sh`. It was converted once from
`classes.tsv` and `class-meta.txt` by a one-off script that is not committed.

## Redaction

`COUNT.md` and `top10.md` are copies of the host files with three changes:

- Private repository names are replaced by `<private-repo>` in the repo
  list and the example references.
- An example taken from a private repository keeps its quoted finding text
  but not its PR number or file path (`PR and path withheld`).
- The per-repo table in `COUNT.md` is grouped: five public repositories keep
  their own row, the 7 private repositories are one summed row, and the 42
  remaining parsed names (small repositories and junk names from free-text
  headers) are one summed row. The host file has one row per name.

- The `gate_ci_wiring` definition names "CI step-list" files where the host
  text names one private repository's directory.

Every other count and percentage is unchanged. The `rules` column of
`signals-v1.tsv` is copied as written, except one private directory-name
alternative in the `gate_ci_wiring` rule, shown as `<redacted-term>`.
