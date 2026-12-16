#!/usr/bin/env bash
# Falsifier for scripts/query-falsifier.sh: every assertion must be able to FAIL
# against a fake pmat, and an all-good fake must PASS every assertion.
# The fake pmat bodies are single-quoted on purpose: they must expand when the
# stub runs, not here.
# shellcheck disable=SC2016
set -uo pipefail
unset GIT_DIR GIT_INDEX_FILE GIT_WORK_TREE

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
proj=""; q=""; fmt=""
while [ $# -gt 0 ]; do
  case "$1" in
    -p) proj="$2"; shift 2 ;;
    --format) fmt="$2"; shift 2 ;;
    --) shift; q="${1:-}"; break ;;
    *) shift ;;
  esac
done
# --version and other calls without -p do no work, so they must not touch git.
if [ -z "$proj" ]; then echo "pmat 0.0.0-fake"; exit 0; fi
# Log every text-format call (the JSON dirty-edit calls are not timed runs).
[ "$fmt" = json ] || echo "$q" >> "$FALSIFIER_REPO.calls"
common="$(git -C "$proj" rev-parse --path-format=absolute --git-common-dir)"
'
# DB writing, then the load line, the dirty-edit lines and the exit status.
# DB_MODE: small (default), none, big. LOAD_OFF drops the load line.
GOOD_DB='case "${DB_MODE:-small}" in
  none) mkdir -p "$common/.pmat" ;; # bashrs disable-line=SEC010
  big) mkdir -p "$common/.pmat"; truncate -s 101M "$common/.pmat/context.db" ;; # bashrs disable-line=SEC010
  *) mkdir -p "$common/.pmat"; printf "%01024d" 0 > "$common/.pmat/context.db" ;; # bashrs disable-line=SEC010
esac'
GOOD_TAIL='if [ -z "${LOAD_OFF:-}" ]; then echo "  load_index: ${LOAD_MS:-12} ms" >&2; fi
if [ "$fmt" = json ]; then
  sep=""; printf "["
  while IFS= read -r f; do
    if grep -qF -- "$q" "$proj/$f"; then printf "%s{\"file_path\":\"%s\",\"function_name\":\"%s\"}" "$sep" "$f" "$q"; sep=","; fi
  done < <(git -C "$proj" diff --name-only)
  printf "]\n"; exit 0
fi
git -C "$proj" diff --name-only | while IFS= read -r f; do
  if grep -qF -- "$q" "$proj/$f"; then echo "$f: $q"; fi
done
exit 0'
GOOD="$GOOD_DB
$GOOD_TAIL"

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
# Only the beta edit is missing: the beta assertion alone must FAIL.
mkstub betamiss '' 'if [ "$q" = falsifier_marker_beta ]; then exit 0; fi
'"$GOOD"
# Marker reported under the wrong path, for both edits.
mkstub wrongpath '' 'if [ "$q" = falsifier_marker_alpha ] || [ "$q" = falsifier_marker_beta ]; then printf "[{\"file_path\":\"nowhere.txt\",\"function_name\":\"%s\"}]\n" "$q"; exit 0; fi
'"$GOOD"
# Right JSON for both edits, but exit status 1.
mkstub rcnonzero '' 'if [ "$q" = falsifier_marker_alpha ] || [ "$q" = falsifier_marker_beta ]; then printf "[{\"file_path\":\"a.rs\",\"function_name\":\"%s\"},{\"file_path\":\"b.rs\",\"function_name\":\"%s\"}]\n" "$q" "$q"; exit 1; fi
'"$GOOD"
# Path and marker only as separate objects: no single object carries both.
mkstub samereturn '' 'if [ "$q" = falsifier_marker_alpha ] || [ "$q" = falsifier_marker_beta ]; then printf "[{\"file_path\":\"a.rs\",\"function_name\":\"pub_fn_a\"},{\"file_path\":\"b.rs\",\"function_name\":\"pub_fn_b\"},{\"file_path\":\"\",\"function_name\":\"%s\"}]\n" "$q"; exit 0; fi
'"$GOOD"
# The one-line no-match echo from the first reviewer: path and marker share a line, not an object.
mkstub echoline '' 'if [ "$q" = falsifier_marker_alpha ] || [ "$q" = falsifier_marker_beta ]; then echo "No matches for $q (searched: a.rs b.rs)"; exit 0; fi
'"$GOOD"
# Only the first 5 timed runs print a load line: fewer than 20 samples.
mkstub fewsamples '' 'n=$(( $(cat "'"$T"'/fs.cnt" 2>/dev/null || echo 0) + 1 )); echo "$n" > "'"$T"'/fs.cnt"; if [ "$n" -gt 6 ]; then LOAD_OFF=1; fi
'"$GOOD"
# Writes no context.db at all.
mkstub nowrite '' "$GOOD_TAIL"
# Replaces the planted lock with its own content on every call.
mkstub replacelock '' 'printf "replaced\n" > "$common/.pmat/index.lock"
'"$GOOD"
mkstub pmatdir '' 'mkdir -p "$proj/.pmat"
'"$GOOD"
mkstub danglepmat '' 'ln -sfn /nonexistent "$proj/.pmat"
'"$GOOD"
# --version hangs; the harness must not wait for it forever.
mkdir -p "$T/stubs/verhang"
printf '#!/usr/bin/env bash\nif [ "${1:-}" = --version ]; then sleep 30; fi\nexec bash "%s" "$@"\n' "$T/stubs/good/pmat" > "$T/stubs/verhang/pmat"
chmod +x "$T/stubs/verhang/pmat"

run_arm good 30 good
run_arm exit1 30 bad lock_hang query_p95 load_index_p95
run_arm lockhang 3 bad lock_hang
run_arm slowp95 30 bad query_p95
run_arm loadslow 30 bad load_index_p95
run_arm noload 30 bad load_index_p95
run_arm nodb 30 bad index_db_size
run_arm bigdb 30 bad index_db_size
run_arm alphamiss 30 bad dirty_edit_alpha
run_arm betamiss 30 bad dirty_edit_beta
run_arm wrongpath 30 bad dirty_edit_alpha dirty_edit_beta
run_arm rcnonzero 30 bad dirty_edit_alpha dirty_edit_beta
run_arm samereturn 30 bad dirty_edit_alpha dirty_edit_beta
run_arm fewsamples 30 bad load_index_p95
run_arm verhang 3 bad preflight
run_arm pmatdir 30 bad no_worktree_pmat
run_arm danglepmat 30 bad no_worktree_pmat
run_arm echoline 30 bad dirty_edit_alpha dirty_edit_beta

# Exactly 20 timed runs: the good stub logs each text-format call, and the
# first call is the lock probe, so the timed runs are the lines after it.
ncalls="$(tail -n +2 "$T/fx-good.calls" 2>/dev/null | wc -l)"
if [ "$ncalls" -eq 20 ]; then
  echo "ok   samples: exactly 20 timed runs"
else
  echo "FAIL samples: $ncalls timed runs, expected 20" >&2; FAILS=$((FAILS + 1))
fi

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

# A context.db left by an earlier run must not count: this run wrote none.
odb="$(clone_for olddb)" || odb=""
if [ -n "$odb" ]; then
  mkdir -p "$odb/.git/.pmat"
  printf 'old\n' > "$odb/.git/.pmat/context.db"
  touch -d 2020-01-01 "$odb/.git/.pmat/context.db"
  out="$(PMAT_BIN="$T/stubs/nowrite/pmat" FALSIFIER_REPO="$odb" TMPDIR="$T" bash "$HARNESS" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne 0 ] && printf '%s\n' "$out" | grep -q '^FAIL index_db_size'; then
    echo "ok   olddb: stale context.db from an earlier run FAILS index_db_size"
  else
    echo "FAIL olddb: stale context.db counted as this run's index" >&2; printf '%s\n' "$out" >&2; FAILS=$((FAILS + 1))
  fi
else
  echo "FAIL olddb: clone failed" >&2; FAILS=$((FAILS + 1))
fi

# A context.db from an earlier run that carries a future mtime must not count.
fdb="$(clone_for futuredb)" || fdb=""
if [ -n "$fdb" ]; then
  mkdir -p "$fdb/.git/.pmat"
  printf 'future\n' > "$fdb/.git/.pmat/context.db"
  touch -d 2099-01-01 "$fdb/.git/.pmat/context.db"
  out="$(PMAT_BIN="$T/stubs/nowrite/pmat" FALSIFIER_REPO="$fdb" TMPDIR="$T" bash "$HARNESS" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne 0 ] && printf '%s\n' "$out" | grep -q '^FAIL index_db_size'; then
    echo "ok   futuredb: pre-existing context.db with a future mtime FAILS index_db_size"
  else
    echo "FAIL futuredb: future-dated context.db counted as this run's index" >&2; printf '%s\n' "$out" >&2; FAILS=$((FAILS + 1))
  fi
else
  echo "FAIL futuredb: clone failed" >&2; FAILS=$((FAILS + 1))
fi

# A context.db tracked in the repo is present before the run and must not count.
FIXT="$T/fixture-tracked"
git clone -q "$FIX0" "$FIXT" >/dev/null 2>&1
mkdir -p "$FIXT/.pmat"
printf 'tracked\n' > "$FIXT/.pmat/context.db"
git -C "$FIXT" add -- .pmat/context.db
git -C "$FIXT" -c user.name=selftest -c user.email=selftest@invalid commit -qm track-db
tdb="$(git clone -q "$FIXT" "$T/fx-trackdb" >/dev/null 2>&1 && echo "$T/fx-trackdb")" || tdb=""
if [ -n "$tdb" ]; then
  out="$(PMAT_BIN="$T/stubs/nowrite/pmat" FALSIFIER_REPO="$tdb" TMPDIR="$T" bash "$HARNESS" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne 0 ] && printf '%s\n' "$out" | grep -q '^FAIL index_db_size'; then
    echo "ok   trackdb: tracked .pmat/context.db FAILS index_db_size"
  else
    echo "FAIL trackdb: tracked context.db counted as this run's index" >&2; printf '%s\n' "$out" >&2; FAILS=$((FAILS + 1))
  fi
else
  echo "FAIL trackdb: clone failed" >&2; FAILS=$((FAILS + 1))
fi

# The harness removes the lock only while it still holds its own value.
rlk="$(clone_for replacelock_lock)" || rlk=""
if [ -n "$rlk" ]; then
  PMAT_BIN="$T/stubs/replacelock/pmat" FALSIFIER_REPO="$rlk" TMPDIR="$T" bash "$HARNESS" >/dev/null 2>&1 || true
  if [ "$(cat -- "$rlk/.git/.pmat/index.lock" 2>/dev/null)" = replaced ]; then
    echo "ok   lock_owner: replacement lock survives cleanup"
  else
    echo "FAIL lock_owner: harness removed a lock it no longer owned" >&2; FAILS=$((FAILS + 1))
  fi
else
  echo "FAIL lock_owner: clone failed" >&2; FAILS=$((FAILS + 1))
fi

# The harness removes its own planted lock on a normal run.
gl="$(clone_for good_lock)" || gl=""
if [ -n "$gl" ]; then
  PMAT_BIN="$T/stubs/good/pmat" FALSIFIER_REPO="$gl" TMPDIR="$T" bash "$HARNESS" >/dev/null 2>&1 || true
  if [ ! -e "$gl/.git/.pmat/index.lock" ]; then
    echo "ok   good_lock: own planted lock removed on a normal run"
  else
    echo "FAIL good_lock: planted lock left behind after a normal run" >&2; FAILS=$((FAILS + 1))
  fi
else
  echo "FAIL good_lock: clone failed" >&2; FAILS=$((FAILS + 1))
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
