#!/usr/bin/env bash
# ORDER 146: PR checks run on the general pool; clean-room is kept for release.
#
#   pr-runner-labels-check.sh [WORKFLOWS_DIR]   check the real workflows (default .github/workflows)
#   pr-runner-labels-check.sh --self-test       planted fixtures: each rule must fire, clean files must pass
#
# Rules (plain awk over the YAML, no Python):
#   PR   a pull_request-triggered workflow job must not run on clean-room.
#   PR   a pull_request-triggered caller of sovereign-ci.yml must pass `with: runs_on:`
#        that does not name clean-room (the reusable default is clean-room).
#   REL  a job that runs `cargo publish` must keep clean-room (crates.io release gate).
set -euo pipefail

check_one() {
  # $1 = workflow file. Prints one VIOLATION line per broken rule. Exit status is 0 always.
  local file="$1"
  local is_pr=0
  if awk '/^on:/{on=1;next} /^[^ #]/{on=0} on && /^  pull_request/{f=1} END{exit !f}' "$file"; then
    is_pr=1
  fi
  awk -v mode="$is_pr" -v file="$file" '
    function flush(   ) {
      if (job == "") return
      if (mode == 1) {
        if (hasCR) print "VIOLATION " file ": PR job " job " runs on clean-room"
        if (caller && (!hasRunsOn || runsOnCR))
          print "VIOLATION " file ": PR caller " job " has no runs_on off clean-room (sovereign-ci default is clean-room)"
      } else if (releaseJob && !hasCR) {
        print "VIOLATION " file ": release job " job " lost clean-room"
      }
    }
    /^jobs:/ { injobs = 1; next }
    /^[^ #]/ { injobs = 0 }
    injobs && /^  [A-Za-z0-9_-]+:[ \t]*$/ {
      flush()
      job = $1; sub(/:$/, "", job)
      hasCR = 0; caller = 0; hasRunsOn = 0; runsOnCR = 0; releaseJob = 0
      next
    }
    injobs && job != "" && $0 !~ /^[ \t]*#/ {
      if ($0 ~ /runs-on:/ && $0 ~ /clean-room/) hasCR = 1
      if ($0 ~ /uses:.*sovereign-ci\.yml/) caller = 1
      if ($0 ~ /^[ \t]*runs_on:/) { hasRunsOn = 1; if ($0 ~ /clean-room/) runsOnCR = 1 }
      if ($0 ~ /cargo publish/) releaseJob = 1
    }
    END { flush() }
  ' "$file"
}

check_dir() {
  local dir="$1" out f
  out="$(for f in "$dir"/*.yml; do [ -f "$f" ] && check_one "$f"; done)"
  if [ -n "$out" ]; then
    printf '%s\n' "$out"
    return 1
  fi
  echo "PASS runner labels: PR jobs off clean-room, release jobs keep it ($dir)"
}

self_test() {
  local tmp rc=0 f
  tmp="$(mktemp -d)"
  # Fixture 1: PR workflow, job on clean-room, plus a sovereign-ci caller with no runs_on.
  cat > "$tmp/bad-pr.yml" <<'EOF'
on:
  pull_request:
jobs:
  test:
    runs-on: [self-hosted, clean-room]
    steps:
      - run: echo hi
  ci:
    uses: paiml/.github/.github/workflows/sovereign-ci.yml@abc
EOF
  # Fixture 2: PR workflow, caller pins runs_on to clean-room.
  cat > "$tmp/bad-caller.yml" <<'EOF'
on:
  pull_request:
jobs:
  ci:
    uses: paiml/.github/.github/workflows/sovereign-ci.yml@abc
    with:
      runs_on: '["self-hosted","clean-room"]'
EOF
  # Fixture 3: PR workflow, clean-room-free job and caller with tier2 runs_on. Must pass.
  cat > "$tmp/good-pr.yml" <<'EOF'
on:
  pull_request:
jobs:
  test:
    runs-on: [self-hosted, tier2]
  ci:
    uses: paiml/.github/.github/workflows/sovereign-ci.yml@abc
    with:
      runs_on: '["self-hosted","tier2"]'
EOF
  # Fixture 4: release workflow whose publish job lost clean-room. Must fail.
  cat > "$tmp/bad-release.yml" <<'EOF'
on:
  push:
    tags: ['v*']
jobs:
  publish:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo publish
EOF
  # Fixture 5: release workflow that keeps clean-room on its publish job. Must pass.
  cat > "$tmp/good-release.yml" <<'EOF'
on:
  workflow_dispatch:
jobs:
  publish:
    runs-on: [self-hosted, clean-room]
    steps:
      - run: gh release create "$TAG"
EOF
  for f in bad-pr bad-caller bad-release; do
    if check_one "$tmp/$f.yml" | grep -q VIOLATION; then echo "ok   $f fires"; else echo "FAIL $f did not fire"; rc=1; fi
  done
  for f in good-pr good-release; do
    if check_one "$tmp/$f.yml" | grep -q VIOLATION; then echo "FAIL $f fired on a clean file"; rc=1; else echo "ok   $f passes"; fi
  done
  rm -rf "$tmp"
  return "$rc"
}

case "${1:-}" in
  --self-test) self_test ;;
  *) check_dir "${1:-.github/workflows}" ;;
esac
