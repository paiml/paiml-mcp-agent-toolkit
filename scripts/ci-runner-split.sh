#!/usr/bin/env bash
# ORDER 146: PR-path jobs run on the general pool (tier2); clean-room is kept for
# release, signing and publishing. Reads .github/workflows/*.yml as text (no YAML
# parser, no Python). Exit 0 = split holds; exit 1 = one violation per line.
#
# Rules:
#   R1  a job in a workflow with a pull_request trigger never has clean-room in runs-on;
#   R2  a PR-triggered caller of sovereign-ci.yml (whose runs_on default is clean-room)
#       sets `with: runs_on:` to a tier2 list with no clean-room;
#   R3  the release jobs listed in RELEASE_JOBS keep clean-room in runs-on.
set -u
root="${1:-.}"
RELEASE_JOBS="release.yml:create-release release.yml:verify"
CLEAN_DEFAULT_REUSABLE="sovereign-ci.yml"
bad=0

parse() {
  awk -v wf="$1" '
    function emit() { printf "%s|%s|%d|%s|%s|%s\n", wf, job, pr, inl, wr, uses }
    /^on:/ { inon = 1 }
    /^jobs:/ { inon = 0; injobs = 1 }
    inon && /^  pull_request(_target)?:/ { pr = 1 }
    injobs && /^  [A-Za-z0-9_-]+:[ \t]*$/ {
      if (job != "") emit()
      job = $0; sub(/^  /, "", job); sub(/:[ \t]*$/, "", job)
      inl = ""; wr = ""; uses = ""; next
    }
    injobs && /^    runs-on:/ { v = $0; sub(/^    runs-on:[ \t]*/, "", v); inl = v; next }
    injobs && /^    uses:/ { v = $0; sub(/^    uses:[ \t]*/, "", v); uses = v; next }
    injobs && /^      runs_on:/ { v = $0; sub(/^      runs_on:[ \t]*/, "", v); wr = v; next }
    END { if (job != "") emit() }
  ' "$2"
}

rows=""
for wf in "$root"/.github/workflows/*.yml; do
  [ -f "$wf" ] || continue
  rows="$rows$(parse "$(basename "$wf")" "$wf")
"
done

while IFS='|' read -r wf job pr inl wr uses; do
  [ -n "$wf" ] || continue
  if [ "$pr" = 1 ] && printf '%s' "$inl" | grep -q 'clean-room'; then
    echo "R1 FAIL $wf $job: PR-triggered job still runs on clean-room"; bad=1
  fi
  case "$uses" in
    *"/sovereign-ci.yml@"*)
      if [ "$pr" = 1 ]; then
        if ! printf '%s' "$wr" | grep -q 'tier2' || printf '%s' "$wr" | grep -q 'clean-room'; then
          echo "R2 FAIL $wf $job: PR caller of $CLEAN_DEFAULT_REUSABLE lacks runs_on tier2 (default is clean-room)"; bad=1
        fi
      fi ;;
  esac
done <<EOF_ROWS
$rows
EOF_ROWS

for want in $RELEASE_JOBS; do
  wf=${want%%:*}; job=${want#*:}
  line=$(printf '%s' "$rows" | grep "^$wf|$job|" | head -n 1)
  if [ -z "$line" ]; then
    echo "R3 FAIL $wf $job: release job not found"; bad=1
  elif ! printf '%s' "$line" | cut -d'|' -f4 | grep -q 'clean-room'; then
    echo "R3 FAIL $wf $job: release job lost clean-room"; bad=1
  fi
done

[ "$bad" = 0 ] && echo "ci-runner-split: ok"
exit "$bad"
