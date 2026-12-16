#!/usr/bin/env bash
# Falsifier for scripts/query-falsifier.sh: every assertion must be able to FAIL
# against a fake pmat, and an all-good fake must PASS every assertion.
# The fake pmat bodies are single-quoted on purpose: they must expand when the
# stub runs, not here.
# shellcheck disable=SC2016
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HARNESS="$ROOT/scripts/query-falsifier.sh"
T="$(mktemp -d "${TMPDIR:-/tmp}/query-falsifier-selftest.XXXXXX")" || exit 1
cleanup() {
  trap - EXIT
  # Remove only this run's own mktemp directory.
  case "${T:-}" in
    "${TMPDIR:-/tmp}"/query-falsifier-selftest.*) [ -d "$T" ] && rm -rf -- "$T" ;;
  esac
}
trap cleanup EXIT

# Fixture repo with two tracked .rs files. Every arm gets its own clone, so a
# DB or lock left by one arm cannot leak into another, and the real repo is
# never touched.
FIX0="$T/fixture"
mkdir -p "$FIX0" # bashrs disable-line=SEC010
git -C "$FIX0" init -q
printf 'pub fn a() {}\n' > "$FIX0/a.rs"
printf 'pub fn b() {}\n' > "$FIX0/b.rs"
git -C "$FIX0" add a.rs b.rs
git -C "$FIX0" -c user.name=selftest -c user.email=selftest@invalid commit -qm init
clone_for() { # $1 arm name; prints the clone path
  git clone -q "$FIX0" "$T/fx-$1" >/dev/null 2>&1 && echo "$T/fx-$1"
}

# Fake pmat: parses `query -p <dir> -- <text>`, then runs its body.
# $common is the git common dir, where the harness plants its lock and DB.
PRE='#!/usr/bin/env bash
proj=""; q=""
while [ $# -gt 0 ]; do
  case "$1" in
    -p) proj="$2"; shift 2 ;;
    --) shift; q="${1:-}"; break ;;
    *) shift ;;
  esac
done
# --version and other calls without -p do no work, so they must not touch git.
if [ -z "$proj" ]; then echo "pmat 0.0.0-fake"; exit 0; fi
common="$(git -C "$proj" rev-parse --path-format=absolute --git-common-dir)"
'
# All-good body. DB_MODE: small (default), none, big. LOAD_OFF drops the load line.
GOOD='case "${DB_MODE:-small}" in
  none) mkdir -p "$common/.pmat" ;; # bashrs disable-line=SEC010
  big) mkdir -p "$common/.pmat"; truncate -s 101M "$common/.pmat/context.db" ;; # bashrs disable-line=SEC010
  *) mkdir -p "$common/.pmat"; printf "%01024d" 0 > "$common/.pmat/context.db" ;; # bashrs disable-line=SEC010
esac
if [ -z "${LOAD_OFF:-}" ]; then echo "  load_index: ${LOAD_MS:-12} ms" >&2; fi
git -C "$proj" diff --name-only | while IFS= read -r f; do
  if grep -qF -- "$q" "$proj/$f"; then echo "$f: $q"; fi
done
exit 0'

FAILS=0
mkstub() { # $1 name, $2 prefix, $3 body
  mkdir -p "$T/stubs/$1"
  printf '%s%s\n%s\n' "$PRE" "$2" "$3" > "$T/stubs/$1/pmat"
  chmod +x "$T/stubs/$1/pmat"
}

# run_arm NAME TIMEOUT_S good|bad [FAIL_TOKEN...]
run_arm() {
  local name="$1" to="$2" want="$3" fx out rc=0 tok
  shift 3
  fx="$(clone_for "$name")" || { echo "FAIL $name: clone failed" >&2; FAILS=$((FAILS + 1)); return; }
  out="$(PMAT_BIN="$T/stubs/$name/pmat" FALSIFIER_REPO="$fx" FALSIFIER_TIMEOUT_S="$to" \
    TMPDIR="$T" bash "$HARNESS" 2>&1)" || rc=$?
  if [ "$want" = good ]; then
    if [ "$rc" -eq 0 ] && ! printf '%s\n' "$out" | grep -q '^FAIL' \
      && [ "$(printf '%s\n' "$out" | grep -c '^PASS')" -eq 7 ]; then
      echo "ok   $name: all 7 assertions PASS (rc=0)"
    else
      echo "FAIL $name: expected all PASS, rc=$rc" >&2; printf '%s\n' "$out" >&2; FAILS=$((FAILS + 1))
    fi
    return
  fi
  if [ "$rc" -eq 0 ]; then
    echo "FAIL $name: harness exited 0 on a bad fake (vacuous PASS)" >&2; FAILS=$((FAILS + 1)); return
  fi
  for tok in "$@"; do
    if printf '%s\n' "$out" | grep -q "^FAIL $tok"; then
      echo "ok   $name: $tok FAILS (rc=$rc)"
    else
      echo "FAIL $name: expected 'FAIL $tok'" >&2; printf '%s\n' "$out" >&2; FAILS=$((FAILS + 1))
    fi
  done
}

mkstub good '' "$GOOD"
mkstub exit1 '' 'echo "error: boom" >&2; exit 1'
mkstub lockhang '' '[ -e "$common/.pmat/index.lock" ] && exec sleep 100
'"$GOOD"
mkstub slowp95 '' 'sleep 0.6; '"$GOOD"
mkstub loadslow 'LOAD_MS=250; ' "$GOOD"
mkstub noload 'LOAD_OFF=1; ' "$GOOD"
mkstub nodb 'DB_MODE=none; ' "$GOOD"
mkstub bigdb 'DB_MODE=big; ' "$GOOD"
mkstub alphamiss '' 'if [ "$q" = falsifier_marker_alpha ]; then exit 0; fi
'"$GOOD"
mkstub pmatdir '' 'mkdir -p "$proj/.pmat"
'"$GOOD"
mkstub danglepmat '' 'ln -sfn /nonexistent "$proj/.pmat"
'"$GOOD"

run_arm good 30 good
run_arm exit1 30 bad lock_hang query_p95 load_index_p95
run_arm lockhang 3 bad lock_hang
run_arm slowp95 30 bad query_p95
run_arm loadslow 30 bad load_index_p95
run_arm noload 30 bad load_index_p95
run_arm nodb 30 bad index_db_size
run_arm bigdb 30 bad index_db_size
run_arm alphamiss 30 bad dirty_edit_alpha
run_arm pmatdir 30 bad no_worktree_pmat
run_arm danglepmat 30 bad no_worktree_pmat

# A pre-existing lock must be refused and left in place.
pfx="$(clone_for prelock)" || pfx=""
if [ -n "$pfx" ]; then
  mkdir -p "$pfx/.git/.pmat"
  printf 'live\n' > "$pfx/.git/.pmat/index.lock"
  out="$(PMAT_BIN="$T/stubs/good/pmat" FALSIFIER_REPO="$pfx" TMPDIR="$T" bash "$HARNESS" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne 0 ] && printf '%s\n' "$out" | grep -q '^FAIL lock_hang' \
    && [ "$(< "$pfx/.git/.pmat/index.lock")" = live ]; then
    echo "ok   prelock: pre-existing lock refused and untouched"
  else
    echo "FAIL prelock: lock not refused or was modified" >&2; FAILS=$((FAILS + 1))
  fi
else
  echo "FAIL prelock: clone failed" >&2; FAILS=$((FAILS + 1))
fi

# A missing binary is a FAIL, not a pass.
out="$(PMAT_BIN="$T/nope/pmat" FALSIFIER_REPO="$FIX0" TMPDIR="$T" bash "$HARNESS" 2>&1)" && rc=0 || rc=$?
if [ "$rc" -ne 0 ] && printf '%s\n' "$out" | grep -q '^FAIL preflight'; then
  echo "ok   preflight: missing PMAT_BIN FAILS"
else
  echo "FAIL preflight: missing PMAT_BIN did not FAIL" >&2; FAILS=$((FAILS + 1))
fi

echo "selftest failures=$FAILS"
[ "$FAILS" -eq 0 ]
