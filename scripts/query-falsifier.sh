#!/usr/bin/env bash
# Falsifier for pmat query index load time (issue #2200).
# Builds a fresh detached worktree, plants a stale index lock and two dirty
# edits, then prints one PASS or FAIL line per assertion. Exits 1 if any
# assertion fails. A measurement that could not be taken is a FAIL with reason.
set -uo pipefail
unset GIT_DIR GIT_INDEX_FILE GIT_COMMON_DIR GIT_WORK_TREE GIT_OBJECT_DIRECTORY

PMAT_BIN="${PMAT_BIN:-pmat}"
PMAT_TIMEOUT_S="${FALSIFIER_TIMEOUT_S:-60}"
REPO="${FALSIFIER_REPO:-$(cd "$(dirname "$0")/.." && pwd)}"
RUNS=20
MAX_DB_BYTES=$((100 * 1024 * 1024))
FAILS=0
TMP=""
WT=""
LOCK=""
MADE_LOCK=0
MADE_PMAT_DIR=""
DEAD_PID=""

pass() { echo "PASS $1"; }
fail() { echo "FAIL $1: $2"; FAILS=$((FAILS + 1)); }
die() { fail "$1" "$2"; exit 1; }

# Removes only what this run created: the planted lock (only while it still
# holds the value this run wrote), the .pmat dir it made, the worktree it
# added, and its own mktemp directory.
cleanup() {
  local rc=$?
  trap - EXIT INT TERM HUP
  if [ "$MADE_LOCK" = 1 ] && [ "$(cat -- "$LOCK" 2>/dev/null)" = "$DEAD_PID" ]; then rm -f -- "$LOCK"; fi
  if [ -n "$MADE_PMAT_DIR" ]; then rmdir -- "$MADE_PMAT_DIR" 2>/dev/null; fi
  if [ -n "$WT" ] && [ -d "$WT" ]; then
    git -C "$REPO" worktree remove --force "$WT" >/dev/null 2>&1
  fi
  if [ -n "$TMP" ] && [ -d "$TMP" ]; then rm -rf -- "$TMP"; fi
  exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

# Nearest-rank p95 over the arguments: the ceil(0.95 n)-th smallest value.
p95() {
  local n=$# idx
  idx=$(( (n * 95 + 99) / 100 ))
  printf '%s\n' "$@" | sort -n | sed -n "${idx}p"
}

# Every pmat call goes through here: bounded by timeout, output to a file.
query() { # $1 query text, $2 output file
  timeout -k 5 "$PMAT_TIMEOUT_S" "$PMAT_ABS" query -p "$WT" -- "$1" > "$2" 2>&1
}

# Dirty-edit query: JSON on stdout only; stderr goes to its own file.
query_json() { # $1 query text, $2 stdout file, $3 stderr file
  timeout -k 5 "$PMAT_TIMEOUT_S" "$PMAT_ABS" query -p "$WT" --format json -- "$1" > "$2" 2> "$3"
}

# True when the JSON result array holds one object whose file_path is the
# edited file and whose function_name is the marker.
json_hit() { # $1 JSON file, $2 marker, $3 path
  jq -e --arg p "$3" --arg m "$2" \
    'type=="array" and any(.[]; type=="object" and .file_path==$p and .function_name==$m)' \
    "$1" >/dev/null 2>&1
}

# Fingerprint of a candidate context.db: "absent", or inode, size, mtime with
# nanoseconds and a sha256 of the content.
db_fp() { # $1 candidate path
  if [ -f "$1" ]; then
    printf '%s %s %s %s\n' "$(stat -c %i -- "$1")" "$(stat -c %s -- "$1")" \
      "$(stat -c %.9Y -- "$1")" "$(sha256sum -- "$1" | cut -d' ' -f1)"
  else
    echo absent
  fi
}

PMAT_ABS="$(command -v -- "$PMAT_BIN" 2>/dev/null || true)"
if [ -z "$PMAT_ABS" ] || [ ! -x "$PMAT_ABS" ]; then
  die preflight "PMAT_BIN '$PMAT_BIN' is not an executable (not measured)"
fi
command -v jq >/dev/null 2>&1 || die preflight "jq is not installed (not measured)"
VER="$(timeout -k 5 "$PMAT_TIMEOUT_S" "$PMAT_ABS" --version 2>&1)"; vrc=$?
[ "$vrc" -eq 0 ] || die preflight "'$PMAT_BIN --version' rc=$vrc (not measured)"
echo "INFO $(printf '%s\n' "$VER" | head -n 1)"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/query-falsifier.XXXXXX")" || die setup "mktemp failed"
WT="$TMP/wt"
git -C "$REPO" worktree add --detach --quiet "$WT" HEAD >/dev/null 2>&1 \
  || die setup "git worktree add failed for the repo under test (not measured)"
COMMON="$(git -C "$WT" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" \
  || die setup "cannot resolve the git common dir (not measured)"

# Stale lock: owner PID is a process that has already exited. Never overwrite
# an existing lock; refuse instead.
PMAT_DIR="$COMMON/.pmat"
LOCK="$PMAT_DIR/index.lock"
[ -e "$LOCK" ] && die lock_hang "pre-existing $LOCK; refusing to touch it (not measured)"
# mkdir path is under the mktemp-owned checkout's git dir, not user input.
if [ ! -d "$PMAT_DIR" ]; then mkdir -- "$PMAT_DIR" && MADE_PMAT_DIR="$PMAT_DIR"; fi # bashrs disable-line=SEC010
sleep 0 & DEAD_PID=$!
wait "$DEAD_PID"
( set -C; echo "$DEAD_PID" > "$LOCK" ) 2>/dev/null || die lock_hang "could not plant $LOCK (not measured)"
MADE_LOCK=1

# Two dirty edits to tracked Rust files, each with a unique marker.
mapfile -t RS < <(git -C "$WT" ls-files -- '*.rs')
[ "${#RS[@]}" -ge 2 ] || die setup "fewer than 2 tracked .rs files (not measured)"
printf '\npub fn falsifier_marker_alpha() {}\n' >> "$WT/${RS[0]}"
printf '\npub fn falsifier_marker_beta() {}\n' >> "$WT/${RS[1]}"

# Context.db fingerprints, taken after the worktree exists and before any query.
WT_DB="$WT/.pmat/context.db"
CM_DB="$PMAT_DIR/context.db"
FP_WT="$(db_fp "$WT_DB")"
FP_CM="$(db_fp "$CM_DB")"

# 1. No lock hang: pmat finishes on the planted stale lock.
query falsifier_marker_alpha "$TMP/lock.out"; rc=$?
case "$rc" in
  0) pass lock_hang ;;
  124|137) fail lock_hang "pmat timed out or was killed on the stale lock (rc=$rc)" ;;
  *) fail lock_hang "pmat exited rc=$rc on the stale lock" ;;
esac

# 2. Timed runs: query wall time and the load_index line of the profile.
QMS=(); LMS=(); BAD=""
for i in $(seq "$RUNS"); do
  # Wall-clock timing for the log only; nothing built from it is an artifact.
  t0=$(date +%s%N) # bashrs disable-line=DET002
  query falsifier_marker_alpha "$TMP/run.out"; rc=$?
  t1=$(date +%s%N) # bashrs disable-line=DET002
  if [ "$rc" -ne 0 ]; then BAD="run $i rc=$rc"; break; fi
  QMS+=($(( (t1 - t0) / 1000000 )))
  lm="$(sed -n 's/.*load_index: \([0-9][0-9]*\) ms.*/\1/p' "$TMP/run.out" | head -n 1)"
  [ -n "$lm" ] && LMS+=("$lm")
done
if [ -n "$BAD" ]; then
  fail query_p95 "pmat query failed ($BAD); not measured"
  fail load_index_p95 "pmat query failed ($BAD); not measured"
else
  if [ "${#QMS[@]}" -eq "$RUNS" ]; then
    qp="$(p95 "${QMS[@]}")"
    if [ "$qp" -lt 500 ]; then pass "query_p95 (${qp}ms)"; else fail query_p95 "P95 ${qp}ms >= 500ms"; fi
  else
    fail query_p95 "only ${#QMS[@]} of $RUNS runs measured"
  fi
  if [ "${#LMS[@]}" -eq "$RUNS" ]; then
    lp="$(p95 "${LMS[@]}")"
    if [ "$lp" -lt 200 ]; then pass "load_index_p95 (${lp}ms)"; else fail load_index_p95 "P95 ${lp}ms >= 200ms"; fi
  else
    fail load_index_p95 "only ${#LMS[@]} of $RUNS runs printed 'load_index: N ms' (not measured)"
  fi
fi

# 3. Both dirty edits are found by the index: one result line carries the
# file path and the marker, and the exit status is 0.
query_json falsifier_marker_alpha "$TMP/alpha.json" "$TMP/alpha.err"; rc=$?
if [ "$rc" -eq 0 ] && json_hit "$TMP/alpha.json" falsifier_marker_alpha "${RS[0]}"; then
  pass dirty_edit_alpha
else
  fail dirty_edit_alpha "no JSON result object for ${RS[0]} with marker alpha (rc=$rc)"
fi
query_json falsifier_marker_beta "$TMP/beta.json" "$TMP/beta.err"; rc=$?
if [ "$rc" -eq 0 ] && json_hit "$TMP/beta.json" falsifier_marker_beta "${RS[1]}"; then
  pass dirty_edit_beta
else
  fail dirty_edit_beta "no JSON result object for ${RS[1]} with marker beta (rc=$rc)"
fi

# 4. Index DB size: a context.db counts only if this run created it or changed
# it (fingerprint taken before the first query). Worktree .pmat first (where
# pmat writes it), then the common .pmat dir.
DB=""
if [ -f "$WT_DB" ] && [ "$(db_fp "$WT_DB")" != "$FP_WT" ]; then DB="$WT_DB"
elif [ -f "$CM_DB" ] && [ "$(db_fp "$CM_DB")" != "$FP_CM" ]; then DB="$CM_DB"; fi
if [ -z "$DB" ]; then
  fail index_db_size "no context.db written by this run under $WT/.pmat or $PMAT_DIR (not measured)"
else
  db_bytes="$(stat -c %s "$DB")"
  if [ "$db_bytes" -lt "$MAX_DB_BYTES" ]; then pass "index_db_size (${db_bytes}B)"; else fail index_db_size "${db_bytes}B >= 100MB"; fi
fi

# 5. No per-worktree .pmat (dangling symlinks count too).
if [ -e "$WT/.pmat" ] || [ -L "$WT/.pmat" ]; then
  fail no_worktree_pmat "$WT/.pmat exists"
else
  pass no_worktree_pmat
fi

echo "RESULT $([ "$FAILS" -eq 0 ] && echo PASS || echo FAIL) failures=$FAILS"
[ "$FAILS" -eq 0 ]
