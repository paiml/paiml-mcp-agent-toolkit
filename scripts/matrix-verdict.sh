#!/usr/bin/env bash
# matrix-verdict.sh: what Feature Matrix says about one commit of master.
#
# WHY: release.yml asks this script before it creates a release, so that no version goes out
# whose commit has no green Feature Matrix run.
#
# Usage:
#   scripts/matrix-verdict.sh SHA         print the verdict on SHA
#   scripts/matrix-verdict.sh --self-test
#
# Verdicts and exit codes for SHA:
#   green    0   the newest run with a result succeeded, and so did its feature-gate job
#   red      1   the newest run with a result did not succeed
#   running  3   a run on SHA is waiting or in progress
#   missing  4   no run on SHA has a result (a cancelled run has none)
# Exit 2 is wrong usage, 5 means GitHub could not be read. Neither is a verdict.
#
# Runs of pull requests never count: they judge a merge that is not on master. The branch or tag
# a run was started from does not matter, the commit does.
set -uo pipefail

REPO="${GH_REPO:-${GITHUB_REPOSITORY:-paiml/paiml-mcp-agent-toolkit}}"
WORKFLOW=feature-matrix.yml

# judge SHA < runs.json: "green|red ID", "running" or "missing". Exit 5 on input that is not a list of runs.
judge() {
  jq -er --arg sha "$1" '
    if (.workflow_runs | type) != "array" then error("no list of runs") else . end
    | [.workflow_runs[] | select(.head_sha == $sha and .event != "pull_request")] as $runs
    | ([$runs[] | select(.status == "completed" and .conclusion != "cancelled" and .conclusion != "skipped")]
       | sort_by(.run_started_at) | last) as $newest
    | if any($runs[]; .status != "completed") then "running"
      elif $newest == null then "missing"
      elif $newest.conclusion == "success" then "green \($newest.id)"
      else "red \($newest.id)" end' 2>/dev/null || return 5
}

# gate_ok < jobs.json: the run really had a feature-gate job and it succeeded.
gate_ok() { # the answer is compared as text: jq 1.6 exits 0 on empty input
  [ "$(jq -r '[.jobs[]? | select(.name == "feature-gate")] | length == 1 and .[0].conclusion == "success"' 2>/dev/null)" = true ]
}

read_runs() { gh api "repos/$REPO/actions/workflows/$WORKFLOW/runs?$1&per_page=100"; }

verdict() { # verdict SHA: prints one line, returns the exit code of the table above
  local sha=$1 runs line id jobs
  runs=$(read_runs "head_sha=$sha") || { echo "matrix-verdict: GitHub could not be read" >&2; return 5; }
  line=$(judge "$sha" <<<"$runs") || { echo "matrix-verdict: the answer of GitHub is not a list of runs" >&2; return 5; }
  id=${line#* }
  case "$line" in
    green*)
      jobs=$(gh api "repos/$REPO/actions/runs/$id/jobs?per_page=100") || { echo "matrix-verdict: the jobs of run $id could not be read" >&2; return 5; }
      if ! gate_ok <<<"$jobs"; then echo "red: Feature Matrix run $id has no successful feature-gate job"; return 1; fi
      echo "green: Feature Matrix run $id on $sha"; return 0 ;;
    red*) echo "red: Feature Matrix run $id on $sha. Repair master, then release the new commit"; return 1 ;;
    running) echo "running: Feature Matrix has no result on $sha yet. Wait for it, then ask again"; return 3 ;;
    missing) echo "missing: Feature Matrix never finished on $sha. Start it with: gh workflow run $WORKFLOW --ref REF, where REF is master or a tag that points at this commit"; return 4 ;;
  esac
  echo "matrix-verdict: unknown verdict '$line'" >&2; return 5
}

self_test() {
  local dir bad=0 n=0
  dir=$(mktemp -d) || return 5
  # shellcheck disable=SC2064
  trap "rm -rf -- '$dir'" RETURN
  # A stand-in for gh: it answers from files.
  cat >"$dir/gh" <<'SHIM'
#!/usr/bin/env bash
case "$*" in
  *"/runs?head_sha="*) cat "$FIX/runs.json" ;;
  *"/jobs?"*) cat "$FIX/jobs.json" ;;
  *) exit 9 ;;
esac
SHIM
  chmod +x "$dir/gh"
  run() { printf '{"id":%s,"head_sha":"%s","head_branch":"%s","event":"%s","status":"%s","conclusion":%s,"run_started_at":"2026-01-01T00:0%s:00Z"}' "$@"; }
  local ok='{"jobs":[{"name":"feature-gate","conclusion":"success"}]}'
  # t NAME COMMIT EXPECTED-EXIT RUNS-JSON [JOBS-JSON]
  t() {
    local out rc
    n=$((n + 1))
    printf '%s' "$4" >"$dir/runs.json"; printf '%s' "${5:-$ok}" >"$dir/jobs.json"
    [ "$4" = unreadable ] && rm -f "$dir/runs.json"; [ "${5:-}" = unreadable ] && rm -f "$dir/jobs.json"
    [ "${5:-}" = empty ] && : >"$dir/jobs.json"
    out=$(FIX="$dir" PATH="$dir:$PATH" GH_REPO=o/r bash "$SELF" "$2" 2>&1); rc=$?
    if [ "$rc" != "$3" ]; then echo "FAIL $1: exit $rc (want $3): $out"; bad=1
    else echo "ok   $1"; fi
  }
  list() { local IFS=,; printf '{"workflow_runs":[%s]}' "$*"; }
  local A B good from_tag old_red new_red other pr waiting cancelled scheduled
  A=$(printf 'a%.0s' {1..40}); B=$(printf 'b%.0s' {1..40})
  good=$(run 1 "$A" master workflow_dispatch completed '"success"' 1)
  scheduled=$(run 8 "$A" master push completed '"success"' 1)
  from_tag=$(run 9 "$A" v1.2.3 workflow_dispatch completed '"success"' 1)
  old_red=$(run 2 "$A" master push completed '"failure"' 0)
  new_red=$(run 3 "$A" master push completed '"failure"' 5)
  other=$(run 4 "$B" master workflow_dispatch completed '"success"' 1)
  pr=$(run 5 "$A" master pull_request completed '"success"' 1)
  waiting=$(run 6 "$A" master workflow_dispatch queued null 6)
  cancelled=$(run 7 "$A" master workflow_dispatch completed '"cancelled"' 7)
  t "a green run is green" "$A" 0 "$(list "$good")"
  t "a run after a merge counts too" "$A" 0 "$(list "$scheduled")"
  t "a run started from a tag counts too" "$A" 0 "$(list "$from_tag")"
  t "a green run after a red one is green" "$A" 0 "$(list "$old_red" "$good")"
  t "a red run after a green one is red" "$A" 1 "$(list "$good" "$new_red")"
  t "a green run without a feature-gate job is red" "$A" 1 "$(list "$good")" '{"jobs":[]}'
  t "a green run whose feature-gate was skipped is red" "$A" 1 "$(list "$good")" '{"jobs":[{"name":"feature-gate","conclusion":"skipped"}]}'
  t "another commit does not count" "$A" 4 "$(list "$other")"
  t "a pull request does not count" "$A" 4 "$(list "$pr")"
  t "a cancelled run is no verdict" "$A" 4 "$(list "$cancelled")"
  t "a cancelled run does not hide a green one" "$A" 0 "$(list "$good" "$cancelled")"
  t "a waiting run is not green" "$A" 3 "$(list "$good" "$waiting")"
  t "no run at all is missing" "$A" 4 "$(list)"
  t "an answer that is no list is an error" "$A" 5 '{"message":"Not Found"}'
  t "an empty answer is an error" "$A" 5 ''
  t "a failed read of the runs is an error" "$A" 5 unreadable
  t "a failed read of the jobs is an error" "$A" 5 "$(list "$good")" unreadable
  t "an empty list of jobs is not green" "$A" 1 "$(list "$good")" empty
  t "no argument is wrong usage" "" 2 "$(list "$good")"
  t "a shortened commit id is wrong usage" aaaaaaa 2 "$(list "$good")"
  [ "$bad" = 0 ] && echo "matrix-verdict: $n cases ok"
  return "$bad"
}

SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
case "${1:-}" in
  --self-test) self_test ;;
  *)
    # A shortened id would match no run and read as "missing".
    [[ "${1:-}" =~ ^[0-9a-f]{40}$ ]] || { echo "usage: matrix-verdict.sh FULL-COMMIT-ID | --self-test" >&2; exit 2; }
    verdict "$1" ;;
esac
