#!/usr/bin/env bash
# Falsifier harness for the pmat query index-load path.
#
# Usage: scripts/query-falsifier.sh <repo-dir> <pmat-binary>
#
# Creates a fresh detached worktree in a temp dir, plants a 0-byte
# index.lock (no owner PID, so it is a dead lock) in the git common dir's
# .pmat, adds two dirty edits to tracked source files, then runs
# `pmat query pmat_falsifier_probe` 20 times. Every assertion prints a
# PASS or FAIL line with the measured value. Exit 0 only if all pass.
# A value that cannot be measured is reported as not_measured and fails.
# See docs/query-falsifier.md.
set -uo pipefail

RUNS=20
LOCK_MAX_MS=5000
P95_MAX_MS=500
LOAD_MAX_MS=200
DB_MAX_BYTES=$((100 * 1024 * 1024))
PROBE_QUERY="pmat_falsifier_probe"

FAILS=0
REPO=""
PMAT=""
TMP=""
WT=""
COMMON=""
LOCK=""
MADE_BASE_DIR=0
EXT=""
FILES=()
STAMP=""
WALL_MS=()
LOAD_MS=()
FOUND_RUNS=0

die() {
  printf 'query-falsifier: %s\n' "$*" >&2
  exit 2
}

cleanup() {
  if [ -n "$WT" ] && [ -d "$WT" ]; then
    git -C "$REPO" worktree remove --force "$WT" >/dev/null 2>&1
  fi
  if [ -n "$REPO" ]; then
    git -C "$REPO" worktree prune >/dev/null 2>&1
  fi
  if [ -n "$LOCK" ]; then
    rm -f "$LOCK"
  fi
  if [ "$MADE_BASE_DIR" -eq 1 ]; then
    rm -rf "$COMMON/.pmat"
  fi
  if [ -n "$TMP" ]; then
    rm -rf "$TMP"
  fi
}

# verdict NAME VIOLATED(0|1) MEASURED LIMIT
verdict() {
  local name=$1 violated=$2 measured=$3 limit=$4
  if [ "$violated" -eq 0 ]; then
    printf 'PASS %s: measured=%s limit=%s\n' "$name" "$measured" "$limit"
  else
    printf 'FAIL %s: measured=%s limit=%s\n' "$name" "$measured" "$limit"
    FAILS=$((FAILS + 1))
  fi
}

# lang_ext: print the most common supported extension among tracked files.
lang_ext() {
  local f ext best="" best_n=0 k n
  local -A count=()
  while IFS= read -r f; do
    ext=${f##*.}
    case $ext in
      rs | py | ts | js | go) count[$ext]=$((${count[$ext]:-0} + 1)) ;;
    esac
  done < <(git -C "$REPO" ls-files)
  for k in rs py ts js go; do
    n=${count[$k]:-0}
    if [ "$n" -gt "$best_n" ]; then
      best=$k
      best_n=$n
    fi
  done
  printf '%s' "$best"
}

# probe_snippet EXT NAME: print the unique function appended to a file.
probe_snippet() {
  case $1 in
    rs) printf '\nfn %s() {}\n' "$2" ;;
    py) printf '\ndef %s():\n    pass\n' "$2" ;;
    ts) printf '\nexport function %s() {}\n' "$2" ;;
    js) printf '\nfunction %s() {}\n' "$2" ;;
    go) printf '\nfunc %s() {}\n' "$2" ;;
  esac
}

# p95 VALUES...: nearest-rank 95th percentile of integers.
p95() {
  local n=$# k
  k=$(((95 * n + 99) / 100))
  printf '%s\n' "$@" | sort -n | head -n "$k" | tail -n 1
}

# max_of VALUES...: largest integer.
max_of() {
  printf '%s\n' "$@" | sort -n | tail -n 1
}

setup() {
  local out
  TMP=$(mktemp -d "${TMPDIR:-/tmp}/pmat-falsifier.XXXXXX") || die "mktemp failed"
  WT="$TMP/wt"
  if ! out=$(git -C "$REPO" worktree add --detach "$WT" HEAD 2>&1); then
    die "git worktree add failed: $out"
  fi
  COMMON=$(git -C "$REPO" rev-parse --path-format=absolute --git-common-dir) ||
    die "cannot resolve git common dir"
  if [ ! -d "$COMMON/.pmat" ]; then
    mkdir -p "$COMMON/.pmat" || die "cannot create $COMMON/.pmat"
    MADE_BASE_DIR=1
  fi
  LOCK="$COMMON/.pmat/index.lock"
  : >"$LOCK"
  EXT=$(lang_ext)
  [ -n "$EXT" ] || die "no supported source language (rs, py, ts, js, go) in $REPO"
  mapfile -t ALL < <(git -C "$REPO" ls-files -- "*.$EXT")
  [ "${#ALL[@]}" -ge 2 ] || die "need 2 tracked .$EXT files, found ${#ALL[@]}"
  FILES=("${ALL[0]}" "${ALL[1]}")
  STAMP="$(date +%s)$$"
  local i
  for i in 1 2; do
    probe_snippet "$EXT" "pmat_falsifier_probe_${STAMP}_$i" >>"$WT/${FILES[$((i - 1))]}"
  done
}

# run_probes: run the query RUNS times, recording wall time and output.
run_probes() {
  local i start end out line
  for ((i = 1; i <= RUNS; i++)); do
    out="$TMP/run-$i.out"
    start=$(date +%s%N)
    (cd "$WT" && "$PMAT" query "$PROBE_QUERY" --limit 5 --files-with-matches >"$out" 2>&1)
    end=$(date +%s%N)
    WALL_MS+=("$(((end - start) / 1000000))")
    if grep -Fxq "${FILES[0]}" "$out" && grep -Fxq "${FILES[1]}" "$out"; then
      FOUND_RUNS=$((FOUND_RUNS + 1))
    fi
    while IFS= read -r line; do
      if [[ $line == *"query profile:"* ]] &&
        [[ $line =~ load_index[^0-9]*([0-9]+)(\.[0-9]+)?[[:space:]]*ms ]]; then
        LOAD_MS+=("${BASH_REMATCH[1]}")
      fi
    done <"$out"
  done
}

check_lock_hang() {
  local max
  max=$(max_of "${WALL_MS[@]}")
  verdict lock_hang "$((max >= LOCK_MAX_MS))" "${max}ms(max_of_${RUNS})" "<${LOCK_MAX_MS}ms per run"
}

check_no_worktree_pmat() {
  if [ -e "$WT/.pmat" ]; then
    verdict no_worktree_pmat 1 present absent
  else
    verdict no_worktree_pmat 0 absent absent
  fi
}

check_index_db_size() {
  local db size
  db="$COMMON/.pmat/context.db"
  [ -f "$db" ] || db="$WT/.pmat/context.db"
  if [ ! -f "$db" ]; then
    verdict index_db_size 1 not_measured "<$DB_MAX_BYTES bytes"
    return
  fi
  size=$(stat -c %s "$db")
  verdict index_db_size "$((size >= DB_MAX_BYTES))" "${size}B" "<${DB_MAX_BYTES}B"
}

check_dirty_edits() {
  verdict dirty_edits_found "$((FOUND_RUNS != RUNS))" "${FOUND_RUNS}/${RUNS}_runs_found_both" "${RUNS}/${RUNS}_runs"
}

check_query_p95() {
  local p
  p=$(p95 "${WALL_MS[@]}")
  verdict query_p95 "$((p >= P95_MAX_MS))" "${p}ms" "<${P95_MAX_MS}ms"
}

check_load_index() {
  local p
  if [ "${#LOAD_MS[@]}" -ne "$RUNS" ]; then
    verdict load_index_p95 1 "not_measured(${#LOAD_MS[@]}/${RUNS}_profile_lines)" "<${LOAD_MAX_MS}ms"
    return
  fi
  p=$(p95 "${LOAD_MS[@]}")
  verdict load_index_p95 "$((p >= LOAD_MAX_MS))" "${p}ms" "<${LOAD_MAX_MS}ms"
}

main() {
  [ "$#" -eq 2 ] || die "usage: $0 <repo-dir> <pmat-binary>"
  REPO=$1
  PMAT=$2
  [ -d "$REPO" ] || die "not a directory: $REPO"
  git -C "$REPO" rev-parse --git-dir >/dev/null 2>&1 || die "not a git repo: $REPO"
  [ -x "$PMAT" ] || die "not executable: $PMAT"
  printf 'pmat: %s\n' "$("$PMAT" --version 2>&1 | head -n 1)"
  trap cleanup EXIT
  setup
  printf 'worktree: %s\nlock: %s\nedits: %s, %s\n' "$WT" "$LOCK" "${FILES[0]}" "${FILES[1]}"
  run_probes
  check_lock_hang
  check_no_worktree_pmat
  check_index_db_size
  check_dirty_edits
  check_query_p95
  check_load_index
  if [ "$FAILS" -eq 0 ]; then
    printf 'RESULT PASS (0 failures)\n'
    exit 0
  fi
  printf 'RESULT FAIL (%d failures)\n' "$FAILS"
  exit 1
}

main "$@"
