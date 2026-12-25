#!/usr/bin/env bash
# Falsifiers for scripts/reusable-pins.sh. Each case builds a throwaway git repo,
# runs the check against it and compares the exit code and a message fragment.
# A case that does not give the expected result fails the run.
#
# usage: scripts/reusable-pins-selftest.sh
set -uo pipefail

# Is a line in the input that matches? It reads all of it: `grep -q` alone stops at the first hit, and
# with pipefail the program that still writes then makes the test say no (#2797).
has() { local text; text=$(cat); grep -q "$@" <<<"$text"; }

here=$(cd "$(dirname "$0")" && pwd)
check="$here/reusable-pins.sh"
work=$(mktemp -d)
cleanup() {
  if [ -n "${work:-}" ] && [ "$work" != "/" ] && [ -d "$work" ]; then
    rm -rf "${work:?}"
  fi
}
trap cleanup EXIT
fails=0

mkrepo() {
  local d="$work/$1"
  mkdir -p "$d/.github/workflows"
  git -C "$d" init -q
  printf '%s' "$d"
}
commit() {
  git -C "$1" add -A
  git -C "$1" -c user.name=selftest -c user.email=selftest@invalid commit -q -m fixture
}
expect() {
  local out rc=0
  out=$(bash --noprofile --norc -e -o pipefail "$check" "$4" 2>&1) || rc=$?
  if [ "$rc" -ne "$2" ] || ! printf '%s' "$out" | has -F -- "$3"; then
    echo "FAIL $1: want exit $2 with '$3', got exit $rc:"
    printf '%s\n' "$out" | sed 's/^/    /'
    fails=$((fails + 1))
  else
    echo "ok   $1"
  fi
}

SHA_A=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
SHA_B=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb

# 1. two consumers on the same ref: pass
d=$(mkrepo agree)
printf 'jobs:\n  a:\n    uses: o/r/.github/workflows/x.yml@%s\n' "$SHA_A" > "$d/.github/workflows/a.yml"
printf 'jobs:\n  b:\n    uses: o/r/.github/workflows/x.yml@%s\n' "$SHA_A" > "$d/.github/workflows/b.yml"
commit "$d"
expect "agree" 0 "exactly one ref" "$d"

# 2. the same workflow at two refs: blocked, names both
d=$(mkrepo drift)
printf 'jobs:\n  a:\n    uses: o/r/.github/workflows/x.yml@%s\n' "$SHA_A" > "$d/.github/workflows/a.yml"
printf 'jobs:\n  b:\n    uses: o/r/.github/workflows/x.yml@%s\n' "$SHA_B" > "$d/.github/workflows/b.yml"
commit "$d"
expect "drift" 1 "different refs" "$d"

# 3. no reusable reference at all: blocked, with diagnostics, never silent
d=$(mkrepo none)
printf 'jobs:\n  a:\n    runs-on: ubuntu-latest\n' > "$d/.github/workflows/a.yml"
commit "$d"
expect "none" 1 "measuring nothing" "$d"
expect "none prints diagnostics" 1 "workflow files in HEAD" "$d"

# 4. work tree wiped, commit intact (a clobbered runner checkout): still read from HEAD
d=$(mkrepo wiped)
printf 'jobs:\n  a:\n    uses: o/r/.github/workflows/x.yml@%s\n' "$SHA_A" > "$d/.github/workflows/a.yml"
commit "$d"
rm -f "$d/.github/workflows/a.yml"
expect "wiped work tree" 0 "exactly one ref" "$d"

# 5. not a git repo: exit 2 with a message, never silent
d="$work/plain"
mkdir -p "$d"
expect "not a repo" 2 "unreadable" "$d"

# 6. two different workflows each at one ref: pass
d=$(mkrepo two)
printf 'jobs:\n  a:\n    uses: o/r/.github/workflows/x.yml@%s\n  b:\n    uses: o/r/.github/workflows/y.yml@%s\n' "$SHA_A" "$SHA_B" > "$d/.github/workflows/a.yml"
commit "$d"
expect "two workflows" 0 "exactly one ref" "$d"

# 7. refs containing '/' (e.g. release/v1 vs release/v2): blocked, not truncated
d=$(mkrepo slash-drift)
printf 'jobs:\n  a:\n    uses: o/r/.github/workflows/x.yml@release/v1\n' > "$d/.github/workflows/a.yml"
printf 'jobs:\n  b:\n    uses: o/r/.github/workflows/x.yml@release/v2\n' > "$d/.github/workflows/b.yml"
commit "$d"
expect "slash-ref drift" 1 "different refs" "$d"

# 8. quoted uses: in a .yaml workflow file: discovered and passes
d=$(mkrepo quoted-yaml)
printf 'jobs:\n  a:\n    uses: "o/r/.github/workflows/x.yaml@%s"\n' "$SHA_A" > "$d/.github/workflows/a.yaml"
commit "$d"
expect "quoted yaml" 0 "exactly one ref" "$d"

if [ "$fails" -ne 0 ]; then
  echo "$fails reusable-pins falsifier(s) failed"
  exit 1
fi
echo "all reusable-pins falsifiers hold"
