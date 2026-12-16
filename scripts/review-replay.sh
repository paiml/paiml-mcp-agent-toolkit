#!/usr/bin/env bash
# review-replay.sh — replay the last N merged PRs through the claim-versus-diff
# check and print the false-alarm rate (#2195, parent #2174, check #2177).
#
# Usage: scripts/review-replay.sh [N] [OWNER/REPO]
#   N        1..100, default 3 (the most recent merged PRs by mergedAt)
#   REPO     default paiml/paiml-mcp-agent-toolkit
# Run from a clone of REPO: the diffs are read from its git objects.
#
# GitHub is read-only here: one GraphQL query. Each PR is run through
# `pmat review --claims-file`, with the title, body and commit messages as the
# claims text. Its findings decide the status of the PR:
#   flagged      a blocking claim-* finding (the check says the text is false)
#   clean        no claim finding; a size-cap block alone counts as clean
#   not_measured pmat exit other than 0/1, output that is not exactly one
#                pmat report (object, findings array, verdict pass or blocked),
#                a not-measured finding, a claim-check-skipped finding, a
#                failed commit lookup, a PR with no commit list in the reply
# The rate is flagged / measured. Not-measured PRs are left out of it.
#
# Exit: 0 rate printed; 1 usage error or failed GitHub read; 3 zero PRs measured
# (no rate is printed, never 0%).
#
# Env seams for the offline self-test: GH_BIN, PMAT_BIN.
set -euo pipefail

N="${1:-3}"
REPO="${2:-paiml/paiml-mcp-agent-toolkit}"
GH="${GH_BIN:-gh}"
PMAT="${PMAT_BIN:-pmat}"

if ! [[ "${N}" =~ ^[1-9][0-9]*$ ]] || [ "${N}" -gt 100 ]; then
  echo "usage: review-replay.sh [N 1..100] [OWNER/REPO]; got N=${N}" >&2
  exit 1
fi
if ! command -v jq >/dev/null 2>&1; then
  echo "review-replay: jq is required" >&2
  exit 1
fi
if [[ "${REPO}" != */* ]]; then
  echo "usage: OWNER/REPO expected; got ${REPO}" >&2
  exit 1
fi

work="$(mktemp -d "${TMPDIR:?set TMPDIR}/review-replay.XXXXXX")"
log="${work}/replay.log"
: >"${log}"

# pmat's JSON report is exactly one document: an object, findings an array, and
# a verdict of pass or blocked. Anything else (null, {}, two documents, a
# truncated document, verdict not_measured) is not a measurement.
pmat_report_ok() {
  jq -e -s '
    length == 1 and (.[0] | type == "object")
    and ((.[0].findings | type) == "array")
    and ((.[0].verdict == "pass") or (.[0].verdict == "blocked"))
  ' "$1" >/dev/null 2>>"${log}"
}

owner="${REPO%%/*}"
name="${REPO#*/}"
# shellcheck disable=SC2016 # GraphQL variables are passed with -f, not expanded here
query='query($owner:String!,$name:String!){repository(owner:$owner,name:$name){pullRequests(states:MERGED,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number title body mergedAt baseRefOid headRefOid commits(first:100){nodes{commit{message}}}}}}}'

gh_rc=0
reply="$("${GH}" api graphql -f owner="${owner}" -f name="${name}" -f query="${query}" 2>>"${log}")" || gh_rc=$?
# A reply with usable PR nodes is measured even when it carries an errors key
# (gh exits non-zero on a GraphQL error). A reply without nodes is a failed read.
if ! jq -e '.data.repository.pullRequests.nodes | type == "array"' >/dev/null 2>&1 <<<"${reply}"; then
  echo "not_measured: the GitHub read failed; no PR was replayed (log: ${log})" >&2
  exit 1
fi
if [ "${gh_rc}" -ne 0 ]; then
  echo "warning: gh exited ${gh_rc} but the reply has PR nodes; its errors are in the log (${log})" >&2
fi

# Most recent N by mergedAt. GraphQL cannot order by mergedAt, so sort here.
mapfile -t prs < <(jq -c --argjson n "${N}" \
  '[.data.repository.pullRequests.nodes[] | select(.mergedAt != null)] | sort_by(.mergedAt) | reverse | .[:$n] | .[]' \
  <<<"${reply}")

considered=0
clean=0
flagged=0
unmeasured=0

for pr in "${prs[@]}"; do
  [ -n "${pr}" ] || continue
  considered=$((considered + 1))
  num="$(jq -r '.number' <<<"${pr}")"
  base="$(jq -r '.baseRefOid' <<<"${pr}")"
  head="$(jq -r '.headRefOid' <<<"${pr}")"
  if ! jq -e '.commits.nodes | type == "array"' >/dev/null 2>&1 <<<"${pr}"; then
    echo "PR #${num} not_measured (pmat exit -): the GitHub reply has no commit list"
    unmeasured=$((unmeasured + 1))
    continue
  fi
  claims="${work}/claims-${num}.txt"
  jq -r '.title, "", (.body // ""), "", (.commits.nodes[].commit.message)' <<<"${pr}" >"${claims}"

  have_commit() { git cat-file -e "$1^{commit}" 2>/dev/null; }
  if ! have_commit "${base}" || ! have_commit "${head}"; then
    git fetch --quiet origin "refs/pull/${num}/head" >>"${log}" 2>&1 || true
  fi
  if ! have_commit "${base}" || ! have_commit "${head}"; then
    status="not_measured"
    prc="-"
    echo "PR #${num} not_measured: base or head is not in this clone"
    unmeasured=$((unmeasured + 1))
    continue
  fi

  out="${work}/pmat-${num}.json"
  set +e
  "${PMAT}" review --base "${base}" --head "${head}" --pr "${num}" \
    --format json --claims-file "${claims}" >"${out}" 2>>"${log}"
  prc=$?
  set -e

  status=""
  if { [ "${prc}" -eq 0 ] || [ "${prc}" -eq 1 ]; } && pmat_report_ok "${out}"; then
    status="$(jq -r '
      if ([.findings[]? | select(.class == "not-measured" or .class == "claim-check-skipped")] | length) > 0 then "not_measured"
      elif ([.findings[]? | select(.blocking == true and (.class | startswith("claim-")))] | length) > 0 then "flagged"
      else "clean" end' "${out}" 2>>"${log}" || true)"
  fi
  case "${status}" in
    clean) clean=$((clean + 1)) ;;
    flagged) flagged=$((flagged + 1)) ;;
    *)
      status="not_measured"
      unmeasured=$((unmeasured + 1))
      ;;
  esac
  echo "PR #${num} ${status} (pmat exit ${prc})"
done

measured=$((clean + flagged))
echo "totals: considered=${considered} measured=${measured} flagged=${flagged} clean=${clean} not_measured=${unmeasured}"

if [ "${measured}" -eq 0 ]; then
  echo "false-alarm rate: not measured (0 of ${considered} PRs measured; log: ${log})"
  exit 3
fi

tenths=$((flagged * 1000 / measured))
printf 'false-alarm rate: %d.%d%% (flagged / measured, n=%d; log: %s)\n' \
  $((tenths / 10)) $((tenths % 10)) "${measured}" "${log}"
exit 0
