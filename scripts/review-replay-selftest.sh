#!/usr/bin/env bash
# review-replay-selftest.sh — offline self-test for scripts/review-replay.sh (#2195).
#
# Fixtures live in a temp dir: a local git repo whose commits exist so no fetch
# is needed, a canned GraphQL reply (GH_BIN stub) and canned `pmat review` JSON
# per PR number (PMAT_BIN stub). Nothing touches the network.
#
#   case 1 mixed    #101 clean, #102 flagged (claim-line-count), #103 not measured
#                   (exit 2), #104 size-cap only (clean). #100, the oldest merged
#                   PR, must be left out by N=4. Expect measured=3 flagged=1
#                   clean=2 not_measured=1, rate 33.3%, exit 0.
#   case 2 zero     every PR unmeasured (exit 2, or claim-check-skipped). Expect
#                   exit 3 and no percentage printed.
#   case 3 read     the GitHub read fails. Expect exit 1, not_measured.
#   case 4 usage    N=0 and N=abc. Expect exit 1.
#   case 5 shapes   pmat output that is not one report (null, {}, two documents,
#                   truncated, verdict not_measured, findings not an array), on
#                   exit 0 and 1. Expect not_measured.
#   case 6 partial  a reply with PR nodes and an errors key, #102 with commits
#                   null, gh exit 0 and 1. Expect exit 0, #102 not_measured,
#                   measured=2 flagged=1 clean=1, rate 50.0%.
#   case 7 no nodes a reply without usable nodes. Expect exit 1.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
replay="${script_dir}/review-replay.sh"
if [ ! -x "${replay}" ]; then
  echo "review-replay-selftest: ${replay} not found or not executable" >&2
  exit 1
fi

work="$(mktemp -d "${TMPDIR:?set TMPDIR}/review-replay-selftest.XXXXXX")"
repo="${work}/repo"
mkdir -p "${repo}" "${work}/bin"
git -C "${repo}" init -q

# Commits made with commit-tree: plumbing that runs no hooks.
empty_tree="$(git -C "${repo}" mktree </dev/null)"
c0="$(git -C "${repo}" -c user.name=fixture -c user.email=fixture@example.invalid commit-tree "${empty_tree}" -m c0)"
c1="$(git -C "${repo}" -c user.name=fixture -c user.email=fixture@example.invalid commit-tree "${empty_tree}" -p "${c0}" -m c1)"
c2="$(git -C "${repo}" -c user.name=fixture -c user.email=fixture@example.invalid commit-tree "${empty_tree}" -p "${c1}" -m c2)"
c3="$(git -C "${repo}" -c user.name=fixture -c user.email=fixture@example.invalid commit-tree "${empty_tree}" -p "${c2}" -m c3)"
c4="$(git -C "${repo}" -c user.name=fixture -c user.email=fixture@example.invalid commit-tree "${empty_tree}" -p "${c3}" -m c4)"

# Stub gh: refuses any call that is not `gh api graphql`, so a write fails the run.
cat >"${work}/bin/gh" <<EOF
#!/usr/bin/env bash
if [ "\$1" != api ] || [ "\$2" != graphql ]; then echo "stub gh: only read calls allowed: \$*" >&2; exit 9; fi
if [ "\$(cat "${work}/gh-mode")" = fail ]; then echo "stub gh: HTTP 502" >&2; exit 1; fi
cat "${work}/graphql.json"
exit "\$(cat "${work}/gh-rc")"
EOF

# Stub pmat: answers `pmat review ... --pr N` from pmat-N.json and pmat-N.rc.
cat >"${work}/bin/pmat" <<EOF
#!/usr/bin/env bash
if [ "\$1" != review ]; then echo "stub pmat: only review allowed: \$*" >&2; exit 9; fi
pr=""; prev=""
for a in "\$@"; do [ "\${prev}" = "--pr" ] && pr="\${a}"; prev="\${a}"; done
echo "\${pr}" >>"${work}/pmat-calls.log"
cat "${work}/pmat-\${pr}.json"
exit "\$(cat "${work}/pmat-\${pr}.rc")"
EOF
chmod +x "${work}/bin/gh" "${work}/bin/pmat"
# gh stub mode: "ok" or "fail" (HTTP 502). Each case that changes it resets it.
printf '%s' ok >"${work}/gh-mode"
# Exit status of the gh stub on a reply it did print; 1 mimics gh on a GraphQL error.
printf '%s' 0 >"${work}/gh-rc"

# GraphQL reply: five merged PRs, listed out of order. #100 is the oldest.
write_graphql() {
  cat >"${work}/graphql.json" <<EOF
{"data":{"repository":{"pullRequests":{"nodes":[
{"number":101,"title":"fixture clean","body":"Adds \`a.rs\`.","mergedAt":"2026-12-10T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c1}","commits":{"nodes":[{"commit":{"message":"fixture 101"}}]}},
{"number":100,"title":"fixture oldest","body":"","mergedAt":"2026-12-01T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c1}","commits":{"nodes":[{"commit":{"message":"fixture 100"}}]}},
{"number":103,"title":"fixture unmeasurable","body":"","mergedAt":"2026-12-12T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c3}","commits":{"nodes":[{"commit":{"message":"fixture 103"}}]}},
{"number":102,"title":"fixture flagged","body":"+9/-9","mergedAt":"2026-12-11T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c2}","commits":{"nodes":[{"commit":{"message":"fixture 102"}}]}},
{"number":104,"title":"fixture size-cap","body":"","mergedAt":"2026-12-13T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c4}","commits":{"nodes":[{"commit":{"message":"fixture 104"}}]}}
]}}}}
EOF
}

CLEAN='{"schema_version":1,"verdict":"pass","exit_code":0,"checks_run":["size-cap"],"findings":[]}'
FLAGGED='{"schema_version":1,"verdict":"blocked","exit_code":1,"checks_run":["size-cap"],"findings":[{"class":"claim-line-count","file":"","line":0,"message":"claims +9/-9 but the diff shows +3/-0","blocking":true}]}'
UNMEASURED='{"schema_version":1,"verdict":"not_measured","exit_code":2,"checks_run":[],"findings":[{"class":"not-measured","file":"","line":0,"message":"empty diff: nothing to review","blocking":false}]}'
SIZE_ONLY='{"schema_version":1,"verdict":"blocked","exit_code":1,"checks_run":["size-cap"],"findings":[{"class":"size-cap","file":"","line":0,"message":"479 added non-test source lines exceed the cap of 200","blocking":true}]}'
SKIPPED='{"schema_version":1,"verdict":"pass","exit_code":0,"checks_run":["size-cap"],"findings":[{"class":"claim-check-skipped","file":"","line":0,"message":"no --claims-file","blocking":false}]}'

set_pmat() { # PR JSON RC
  printf '%s\n' "$2" >"${work}/pmat-$1.json"
  printf '%s' "$3" >"${work}/pmat-$1.rc"
}

failures=0
fail() { echo "FAIL: $*" >&2; failures=$((failures + 1)); }
pass() { echo "PASS: $*"; }

run_replay() { # args: replay arguments; sets out, rc, err
  set +e
  out="$(cd "${repo}" && env PATH="${work}/bin:${PATH}" GH_BIN="${work}/bin/gh" PMAT_BIN="${work}/bin/pmat" "${replay}" "$@" 2>"${work}/stderr")"
  rc=$?
  set -e
  err="$(cat "${work}/stderr")"
}

# Case 1: mixed.
write_graphql
: >"${work}/pmat-calls.log"
set_pmat 101 "${CLEAN}" 0
set_pmat 102 "${FLAGGED}" 1
set_pmat 103 "${UNMEASURED}" 2
set_pmat 104 "${SIZE_ONLY}" 1
set_pmat 100 "${CLEAN}" 0
run_replay 4
if [ "${rc}" -eq 0 ]; then pass "mixed: exit 0"; else fail "mixed: exit ${rc}, want 0 (${err})"; fi
for want in "measured=3" "flagged=1" "clean=2" "not_measured=1" "33.3%"; do
  case "${out}" in *"${want}"*) pass "mixed: prints ${want}" ;; *) fail "mixed: missing ${want} in: ${out}" ;; esac
done
if grep -qx 100 "${work}/pmat-calls.log"; then fail "mixed: PR #100 was replayed; N=4 must leave it out"; else pass "mixed: #100 left out"; fi

# Case 2: zero measured. N=2 picks #104 and #103, both unmeasured.
write_graphql
set_pmat 104 "${UNMEASURED}" 2
set_pmat 103 "${SKIPPED}" 0
run_replay 2
if [ "${rc}" -eq 3 ]; then pass "zero: exit 3"; else fail "zero: exit ${rc}, want 3"; fi
case "${out}" in *%*) fail "zero: printed a rate: ${out}" ;; *) pass "zero: no rate printed" ;; esac
case "${out}" in *not_measured*) pass "zero: reports not_measured" ;; *) fail "zero: no not_measured in: ${out}" ;; esac

# Case 3: the GitHub read fails.
write_graphql
printf '%s' fail >"${work}/gh-mode"
run_replay 3
if [ "${rc}" -eq 1 ]; then pass "read-fail: exit 1"; else fail "read-fail: exit ${rc}, want 1"; fi
case "${out}${err}" in *not_measured*) pass "read-fail: reports not_measured" ;; *) fail "read-fail: no not_measured" ;; esac
printf '%s' ok >"${work}/gh-mode"

# Case 4: bad N.
for bad in 0 abc; do
  run_replay "${bad}"
  if [ "${rc}" -eq 1 ]; then pass "usage: N=${bad} exit 1"; else fail "usage: N=${bad} exit ${rc}, want 1"; fi
done

# Case 5: pmat output that is not exactly one valid report is not_measured, even
# on exit 0. PR #104 is the newest merged PR, so N=1 replays only it.
shape_case() { # label pmat-exit body
  write_graphql
  printf '%s\n' "$3" >"${work}/pmat-104.json"
  printf '%s' "$2" >"${work}/pmat-104.rc"
  run_replay 1
  case "${out}" in
    *"PR #104 not_measured"*) pass "shape $1: not_measured" ;;
    *) fail "shape $1: want PR #104 not_measured, got: ${out} (exit ${rc})" ;;
  esac
}
shape_case null-exit0 0 'null'
shape_case empty-object-exit0 0 '{}'
shape_case empty-object-exit1 1 '{}'
shape_case two-documents-exit0 0 '{"findings":[]} {"findings":['
shape_case truncated-exit0 0 '{"findings":['
shape_case not-measured-verdict-exit0 0 '{"verdict":"not_measured","findings":[]}'
shape_case findings-not-array-exit0 0 '{"verdict":"pass","findings":{}}'

# Case 6: a reply with PR nodes and an errors key, where #102 has commits null.
# The run goes on: #102 is not_measured, #101 and #100 are measured. Run with
# gh exiting 0 and with gh exiting 1 (real gh does that on a GraphQL error).
partial_case() { # gh exit
  printf '%s' "$1" >"${work}/gh-rc"
  cat >"${work}/graphql.json" <<EOF
{"errors":[{"message":"fixture: partial reply"}],"data":{"repository":{"pullRequests":{"nodes":[
{"number":102,"title":"fixture null commits","body":"","mergedAt":"2026-12-12T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c2}","commits":null},
{"number":101,"title":"fixture clean","body":"","mergedAt":"2026-12-10T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c1}","commits":{"nodes":[{"commit":{"message":"fixture 101"}}]}},
{"number":100,"title":"fixture flagged","body":"+9/-9","mergedAt":"2026-12-01T10:00:00Z","baseRefOid":"${c0}","headRefOid":"${c2}","commits":{"nodes":[{"commit":{"message":"fixture 100"}}]}}
]}}}}
EOF
  : >"${work}/pmat-calls.log"
  set_pmat 100 "${FLAGGED}" 1
  set_pmat 101 "${CLEAN}" 0
  set_pmat 102 "${CLEAN}" 0
  run_replay 3
  if [ "${rc}" -eq 0 ]; then pass "partial gh-exit $1: exit 0"; else fail "partial gh-exit $1: exit ${rc}, want 0 (${err})"; fi
  for want in "PR #102 not_measured" "totals: considered=3 measured=2 flagged=1 clean=1 not_measured=1" "50.0%"; do
    case "${out}" in *"${want}"*) pass "partial gh-exit $1: prints ${want}" ;; *) fail "partial gh-exit $1: missing ${want} in: ${out}" ;; esac
  done
  if grep -qx 102 "${work}/pmat-calls.log"; then fail "partial gh-exit $1: pmat ran on #102 with no commit list"; else pass "partial gh-exit $1: #102 not sent to pmat"; fi
}
partial_case 0
partial_case 1
printf '%s' 0 >"${work}/gh-rc"

# Case 7: a reply with no usable PR nodes keeps exit 1.
for nodes_body in \
  '{"errors":[{"message":"fixture: no repository"}],"data":{"repository":null}}' \
  '{"errors":[{"message":"fixture: no nodes"}],"data":{"repository":{"pullRequests":{"nodes":null}}}}'; do
  printf '%s\n' "${nodes_body}" >"${work}/graphql.json"
  run_replay 3
  if [ "${rc}" -eq 1 ]; then pass "no usable nodes: exit 1"; else fail "no usable nodes: exit ${rc}, want 1 (${err})"; fi
done

if [ "${failures}" -ne 0 ]; then
  echo "review-replay-selftest: ${failures} failure(s)" >&2
  exit 1
fi
echo "review-replay-selftest: all cases pass"
