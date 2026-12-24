#!/usr/bin/env bash
# matrix-verdict.sh: what Feature Matrix says about one commit of master.
#
# WHY: Feature Matrix does not run after every merge. A clock starts it for the newest
# commit of master, and release.yml creates no release without a green run on exactly its
# commit. Both ask this script, so they cannot disagree about what "green" means.
#
# Usage:
#   scripts/matrix-verdict.sh SHA         print the verdict on SHA
#   scripts/matrix-verdict.sh --clock     start the matrix if the newest commit of master has no verdict
#   scripts/matrix-verdict.sh --self-test
#
# Verdicts and exit codes for SHA:
#   green    0   the newest run with a result succeeded, and so did its feature-gate job
#   red      1   the newest run with a result did not succeed
#   running  3   a run on SHA is waiting or in progress
#   missing  4   no run on SHA has a result (a cancelled run has none)
# Exit 2 is wrong usage, 5 means GitHub could not be read. Neither is a verdict.
# --clock exits 0 when it started a run or had nothing to do.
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

# busy < runs.json: a run on master, on any commit, is waiting or in progress. Exit 1: none, 5: not a list.
busy() {
  local n
  n=$(jq -er 'if (.workflow_runs | type) != "array" then error("no list") else . end
    | [.workflow_runs[] | select(.head_branch == "master" and .event != "pull_request" and .status != "completed")] | length' 2>/dev/null) || return 5
  [ "$n" -gt 0 ]
}

clock() {
  local sha runs rc
  sha=$(gh api "repos/$REPO/commits/master" --jq .sha) || { echo "matrix-verdict: master could not be read" >&2; return 5; }
  runs=$(read_runs "branch=master") || { echo "matrix-verdict: GitHub could not be read" >&2; return 5; }
  busy <<<"$runs"; rc=$?
  case $rc in
    0) echo "clock: a run on master is not finished, nothing started"; return 0 ;;
    1) ;;
    *) echo "matrix-verdict: the answer of GitHub is not a list of runs" >&2; return 5 ;;
  esac
  verdict "$sha"; rc=$?
  case $rc in
    0 | 1 | 3) echo "clock: nothing started"; return 0 ;;
    4) gh workflow run "$WORKFLOW" -R "$REPO" --ref master || { echo "clock: the run could not be started" >&2; return 5; }
       echo "clock: started Feature Matrix for $sha"; return 0 ;;
    *) return "$rc" ;;
  esac
}

self_test() {
  local dir bad=0 n=0
  dir=$(mktemp -d) || return 5
  # shellcheck disable=SC2064
  trap "rm -rf -- '$dir'" RETURN
  # A stand-in for gh: it answers from files and writes down what would have been started.
  cat >"$dir/gh" <<'SHIM'
#!/usr/bin/env bash
case "$*" in
  "workflow run "*) [ -e "$FIX/nostart" ] && exit 1; echo "$*" >>"$FIX/started" ;;
  *"/commits/master"*) printf 'a%.0s' {1..40} ;;
  *"/runs?head_sha="* | *"/runs?branch="*) cat "$FIX/runs.json" ;;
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
  # c NAME EXPECTED-EXIT STARTED(0|1) RUNS-JSON
  c() {
    : >"$dir/started"; t "clock: $1" --clock "$2" "$4"
    [ "$(grep -c . "$dir/started")" = "$3" ] || { echo "FAIL clock: $1: runs started: $(cat "$dir/started") (want $3)"; bad=1; }
  }
  list() { local IFS=,; printf '{"workflow_runs":[%s]}' "$*"; }
  local A B good from_tag old_red new_red other pr waiting cancelled scheduled busy_other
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
  busy_other=$(run 10 "$B" master workflow_dispatch in_progress null 6)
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
  c "a commit without a run starts one" 0 1 "$(list "$other")"
  c "a cancelled run starts a new one" 0 1 "$(list "$cancelled")"
  c "a green commit starts nothing" 0 0 "$(list "$good")"
  c "a red commit starts nothing" 0 0 "$(list "$new_red")"
  c "a run on an older commit is waited for" 0 0 "$(list "$busy_other")"
  c "an unreadable answer is red and starts nothing" 5 0 '{"message":"Not Found"}'
  : >"$dir/nostart"; c "a run that cannot be started is red" 5 0 "$(list "$other")"; rm -f "$dir/nostart"
  t "no argument is wrong usage" "" 2 "$(list "$good")"
  t "a shortened commit id is wrong usage" aaaaaaa 2 "$(list "$good")"
  [ "$bad" = 0 ] && echo "matrix-verdict: $n cases ok"
  return "$bad"
}

SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
case "${1:-}" in
  --self-test) self_test ;;
  --clock) clock ;;
  *)
    # A shortened id would match no run and read as "missing".
    [[ "${1:-}" =~ ^[0-9a-f]{40}$ ]] || { echo "usage: matrix-verdict.sh FULL-COMMIT-ID | --clock | --self-test" >&2; exit 2; }
    verdict "$1" ;;
esac
