#!/usr/bin/env bash
# ORDER 146 selftest: ci-runner-split.sh must pass the good fixture tree and go red
# (exit 1, the named rule in its output) on each bad fixture. Run by `make ci-runner-split`
# before the real tree check, so a checker that stops catching a violation fails CI.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
split="$here/ci-runner-split.sh"
fx="$here/ci-runner-split-fixtures"
fail=0

# check <case> <want-exit> <required-output-substring>
check() {
  out=$(bash "$split" "$fx/$1" 2>&1)
  rc=$?
  if [ "$rc" != "$2" ]; then
    echo "selftest FAIL $1: exit $rc, want $2"
    printf '%s\n' "$out"
    fail=1
    return
  fi
  if ! printf '%s' "$out" | grep -qF -- "$3"; then
    echo "selftest FAIL $1: output lacks '$3'"
    printf '%s\n' "$out"
    fail=1
    return
  fi
  echo "selftest ok $1"
}

check good 0 "ci-runner-split: ok"
check bad-r1 1 "R1 FAIL pr.yml checks: PR-triggered job still runs on clean-room"
check bad-r2 1 "R2 FAIL pr.yml ci: PR caller of sovereign-ci.yml lacks runs_on tier2"
check bad-r3-lost 1 "R3 FAIL release.yml create-release: release job lost clean-room"
check bad-r3-missing 1 "R3 FAIL release.yml verify: release job not found"

[ "$fail" = 0 ] && echo "ci-runner-split selftest: ok"
exit "$fail"
