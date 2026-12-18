#!/bin/sh
# readme-shape-falsifier — prove `pv-readme --check` passes on README.md + all docs/**/README.md
# and can FAIL on planted defects (#2433, Pillar D).
#
# Run from the repository root:  sh tests/readme-shape-falsifier.sh
# Exit: 0 every case behaved; 1 a case did not; 2 it could not measure.
set -u

command -v pv-readme >/dev/null 2>&1 || {
    echo "NO-GO readme-shape-falsifier: pv-readme is not installed" >&2
    exit 2
}
[ -f README.md ] && [ -f contracts/readme-root.yaml ] || {
    echo "NO-GO readme-shape-falsifier: run from the repository root" >&2
    exit 2
}

work=$(mktemp -d) || exit 2
[ -n "$work" ] && [ -d "$work" ] && [ "$work" != "/" ] || exit 2
trap 'rm -rf "${work:?}"' EXIT INT TERM
failed=0
cases=0

# expect <want-rc> <needle-or-empty> <label> <readme>
expect() {
    want=$1
    needle=$2
    label=$3
    file=$4
    cases=$((cases + 1))
    out=$(pv-readme --check --readme "$file" --contracts contracts 2>&1)
    got=$?
    if [ "$got" -ne "$want" ]; then
        echo "FAIL  $label: exit $got, want $want"
        echo "$out" | head -n 5
        failed=$((failed + 1))
        return
    fi
    if [ -n "$needle" ]; then
        case "$out" in
            *"$needle"*) ;;
            *)
                echo "FAIL  $label: exit $got but the message does not name '$needle'"
                echo "$out" | head -n 5
                failed=$((failed + 1))
                return
                ;;
        esac
    fi
    echo "ok    $label (exit $got)"
}

# 0. Root README.md and every docs/**/README.md conform.
graded=0
for doc in README.md \
    docs/README.md \
    docs/architecture/README.md \
    docs/audits/2026-09-crux/README.md \
    docs/dogfooding/README.md \
    docs/features/README.md \
    docs/mcp/README.md \
    docs/release_notes/README.md \
    docs/semantic-search/README.md; do
    [ -f "$doc" ] || {
        echo "NO-GO readme-shape-falsifier: missing expected README $doc" >&2
        exit 2
    }
    graded=$((graded + 1))
    expect 0 "" "committed $doc conforms" "$doc"
done
[ "$graded" -gt 0 ] || {
    echo "NO-GO readme-shape-falsifier: zero READMEs graded" >&2
    exit 2
}

# 1. A bash fence whose command no merge-path workflow runs.
cp README.md "$work/unrun.md"
printf '\n```bash\npmat-readme-falsifier-never-run --planted\n```\n' >>"$work/unrun.md"
expect 1 "readme:verifiedCommand unresolved: pmat-readme-falsifier-never-run --planted" \
    "an unrun bash claim is refused by name" "$work/unrun.md"

# 2. The same command in a text fence is illustration, not a claim.
cp README.md "$work/text.md"
printf '\n```text\npmat-readme-falsifier-never-run --planted\n```\n' >>"$work/text.md"
expect 0 "" "the same command in a text fence passes" "$work/text.md"

# 3. Frontmatter without `kind:`.
grep -v '^kind:' README.md >"$work/nokind.md"
expect 1 "" "a README without kind: is refused" "$work/nokind.md"

# 4. An entrypoint that does not exist.
sed 's|^entrypoints: .*$|entrypoints: [src/readme-falsifier-absent.rs]|' README.md >"$work/noentry.md"
cmp -s README.md "$work/noentry.md" && {
    echo "NO-GO readme-shape-falsifier: the entrypoint plant changed nothing" >&2
    exit 2
}
expect 1 "" "an entrypoint that does not exist is refused" "$work/noentry.md"

# 5. A contract count that is not the census.
sed 's|^contract_count: .*$|contract_count: 1|' README.md >"$work/count.md"
cmp -s README.md "$work/count.md" && {
    echo "NO-GO readme-shape-falsifier: the count plant changed nothing" >&2
    exit 2
}
expect 1 "" "a contract count that is not the census is refused" "$work/count.md"

echo "readme-shape-falsifier: $cases case(s) run, $failed failed"
[ "$cases" -eq 14 ] || {
    echo "NO-GO readme-shape-falsifier: ran $cases case(s), want 14" >&2
    exit 2
}
[ "$failed" -eq 0 ]
