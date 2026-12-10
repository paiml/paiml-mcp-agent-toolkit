#!/usr/bin/env bash
# Falsifier harness for the pmat query index-load path.
#
# Usage: scripts/query-falsifier.sh <repo-dir> <pmat-binary>
#        scripts/query-falsifier.sh --self-test <repo-dir>
#
# Copies HEAD of <repo-dir> into a throwaway git fixture under a temp dir.
# The real repo is only read (git archive); nothing is written or locked
# there. In the fixture a fresh detached worktree is created, a dead 0-byte
# index.lock (no owner PID) is planted in the fixture's git common dir .pmat,
# and two dirty edits are added to tracked source files. Then
# `pmat query pmat_falsifier_probe` runs 20 times, each under
# `timeout $FALSIFIER_PMAT_TIMEOUT_S` (default 30). Every assertion prints
# PASS or FAIL with the measured value. Exit 0 only if all pass. A value that
# cannot be measured is reported as not_measured and fails.
#
# --self-test runs control arms with fake pmat binaries (exit 1, hang, one
# slow run among 20, healthy) and checks that each arm gets its expected
# verdict. See docs/query-falsifier.md.
set -uo pipefail

SCRIPT=$(realpath -- "$0")
RUNS=20
LOCK_MAX_MS=5000
P95_MAX_MS=500
MAX_CAP_MS=2000
LOAD_MAX_MS=200
DB_MAX_BYTES=$((100 * 1024 * 1024))
PROBE_QUERY="pmat_falsifier_probe"
PMAT_TIMEOUT_S=${FALSIFIER_PMAT_TIMEOUT_S:-30}

FAILS=0
REPO=""
PMAT=""
TMP=""
FIX=""
WT=""
COMMON=""
EXT=""
FILES=()
STAMP=""
WALL_MS=()
LOAD_MS=()
FOUND_RUNS=0
BAD_RUNS=0
HUNG=0
RC_LAST=0
WALL_LAST=0

die() {
  printf 'query-falsifier: %s\n' "$*" >&2
  exit 2
}

cleanup() {
  if [ -n "$TMP" ]; then
    rm -rf "${TMP:?}"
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

# lang_ext: print the most common supported extension among fixture files.
lang_ext() {
  local f ext best="" best_n=0 k n
  local -A count=()
  while IFS= read -r f; do
    ext=${f##*.}
    case $ext in
      rs | py | ts | js | go) count[$ext]=$((${count[$ext]:-0} + 1)) ;;
    esac
  done < <(git -C "$FIX" ls-files)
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
# Over 20 runs this is the 19th value, so one slow run is hidden here; the
# query_max check (MAX_CAP_MS) is what catches a single slow run.
p95() {
  local n=$# k
  k=$(((95 * n + 99) / 100))
  printf '%s\n' "$@" | sort -n | head -n "$k" | tail -n 1
}

# max_of VALUES...: largest integer.
max_of() {
  printf '%s\n' "$@" | sort -n | tail -n 1
}

# setup: build the fixture, the worktree, the dead lock and the dirty edits.
setup() {
  local i out
  TMP=$(mktemp -d "${TMPDIR:-/tmp}/pmat-falsifier.XXXXXX") || die "mktemp failed"
  FIX="$TMP/fixture"
  WT="$TMP/wt"
  mkdir "$FIX" || die "cannot create $FIX"
  git -C "$REPO" archive HEAD | tar -x -C "$FIX" || die "git archive of $REPO failed"
  git -C "$FIX" init -q || die "git init failed in fixture"
  git -C "$FIX" add -A || die "git add failed in fixture"
  git -C "$FIX" -c user.name=falsifier -c user.email=falsifier@localhost \
    -c commit.gpgsign=false commit -q --no-verify -m fixture || die "fixture commit failed"
  if ! out=$(git -C "$FIX" worktree add --detach "$WT" HEAD 2>&1); then
    die "git worktree add failed: $out"
  fi
  COMMON=$(git -C "$FIX" rev-parse --path-format=absolute --git-common-dir) ||
    die "cannot resolve git common dir"
  mkdir -p "$COMMON/.pmat" || die "cannot create $COMMON/.pmat"
  : >"$COMMON/.pmat/index.lock" || die "cannot plant lock in fixture"
  EXT=$(lang_ext)
  [ -n "$EXT" ] || die "no supported source language (rs, py, ts, js, go) in $REPO"
  mapfile -t ALL < <(git -C "$FIX" ls-files -- "*.$EXT")
  [ "${#ALL[@]}" -ge 2 ] || die "need 2 tracked .$EXT files, found ${#ALL[@]}"
  FILES=("${ALL[0]}" "${ALL[1]}")
  STAMP="$(date +%s)$$"
  for i in 1 2; do
    probe_snippet "$EXT" "pmat_falsifier_probe_${STAMP}_$i" >>"$WT/${FILES[$((i - 1))]}"
  done
}

# parse_load_ms OUT WALL_MS: print the load_index value for one run, or nothing.
# pmat prints the profile block (header "query profile: N ms total", then
# indented "  load_index: Nms [ANDON]") only when some phase exceeds 500 ms
# (ANDON_THRESHOLD_MS). With no block, every phase is <= 500 ms, which does not
# bound load_index below LOAD_MAX_MS. The run's wall time does: load_index is
# at most the wall time. So a missing block counts as load_index <= wall time
# when wall < LOAD_MAX_MS, and is otherwise unmeasured.
parse_load_ms() {
  local out=$1 wall=$2 value
  value=$(sed -e 's/\x1b\[[0-9;]*m//g' "$out" |
    sed -n 's/^[[:space:]]*load_index: \([0-9][0-9]*\)ms.*/\1/p' | head -n 1)
  if [ -n "$value" ]; then
    printf '%s' "$value"
  elif ! grep -Fq "query profile:" "$out" && [ "$wall" -lt "$LOAD_MAX_MS" ]; then
    printf '%s' "$wall"
  fi
}

# run_one OUT: run the probe once in the worktree under timeout.
# Sets RC_LAST (exit status; 124 or 137 = timed out) and WALL_LAST (ms).
run_one() {
  local out=$1 start end
  start=$(date +%s%N)
  (cd "$WT" && timeout -k 5 "$PMAT_TIMEOUT_S" "$PMAT" query "$PROBE_QUERY" \
    --limit 5 --files-with-matches >"$out" 2>&1)
  RC_LAST=$?
  end=$(date +%s%N)
  WALL_LAST=$(((end - start) / 1000000))
}

# run_probes: run the query RUNS times. A timeout stops the loop (a hang
# is a verdict already); a non-zero exit counts as a bad run and its output
# is not trusted for hits or load_index.
run_probes() {
  local i out value
  for ((i = 1; i <= RUNS; i++)); do
    out="$TMP/run-$i.out"
    run_one "$out"
    WALL_MS+=("$WALL_LAST")
    if [ "$RC_LAST" -eq 124 ] || [ "$RC_LAST" -eq 137 ]; then
      HUNG=1
      break
    fi
    if [ "$RC_LAST" -ne 0 ]; then
      BAD_RUNS=$((BAD_RUNS + 1))
      continue
    fi
    if grep -Fxq "${FILES[0]}" "$out" && grep -Fxq "${FILES[1]}" "$out"; then
      FOUND_RUNS=$((FOUND_RUNS + 1))
    fi
    value=$(parse_load_ms "$out" "$WALL_LAST")
    if [ -n "$value" ]; then
      LOAD_MS+=("$value")
    fi
  done
}

check_lock_hang() {
  local max
  if [ "$HUNG" -eq 1 ]; then
    verdict lock_hang 1 "timeout(${PMAT_TIMEOUT_S}s)" "<${LOCK_MAX_MS}ms per run"
    return
  fi
  max=$(max_of "${WALL_MS[@]}")
  verdict lock_hang "$((max >= LOCK_MAX_MS))" "${max}ms(max_of_${RUNS})" "<${LOCK_MAX_MS}ms per run"
}

check_pmat_exit() {
  verdict pmat_exit "$((BAD_RUNS > 0 || HUNG == 1))" "${BAD_RUNS}_nonzero_exit_runs" "0/${RUNS}_runs"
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
  verdict query_p95 "$((p >= P95_MAX_MS || BAD_RUNS > 0 || HUNG == 1))" "${p}ms" "<${P95_MAX_MS}ms"
}

# query_max: hard cap on any single run, because p95 over 20 runs ignores the
# slowest one. Chosen at 2000 ms (4x the p95 limit).
check_query_max() {
  local m
  m=$(max_of "${WALL_MS[@]}")
  verdict query_max "$((m >= MAX_CAP_MS))" "${m}ms" "<${MAX_CAP_MS}ms per run"
}

check_load_index() {
  local p
  if [ "${#LOAD_MS[@]}" -ne "$RUNS" ]; then
    verdict load_index_p95 1 "not_measured(${#LOAD_MS[@]}/${RUNS}_runs_measurable)" "<${LOAD_MAX_MS}ms"
    return
  fi
  p=$(p95 "${LOAD_MS[@]}")
  verdict load_index_p95 "$((p >= LOAD_MAX_MS))" "${p}ms" "<${LOAD_MAX_MS}ms"
}

# write_fakes DIR: control-arm pmat binaries.
write_fakes() {
  local d=$1
  cat >"$d/exit1" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "pmat fake-exit1"; exit 0; fi
exit 1
EOF
  cat >"$d/hang" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "pmat fake-hang"; exit 0; fi
exec sleep 100000
EOF
  cat >"$d/slow1" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "pmat fake-slow1"; exit 0; fi
C=$(git rev-parse --git-common-dir)/fake-count
n=$(cat "$C" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" >"$C"
if [ "$n" -eq 7 ]; then sleep 2.5; fi
git diff --name-only
EOF
  cat >"$d/healthy" <<'EOF'
#!/usr/bin/env bash
if [ "$1" = "--version" ]; then echo "pmat fake-healthy"; exit 0; fi
d=$(git rev-parse --path-format=absolute --git-common-dir)/.pmat
mkdir -p "$d" && : >"$d/context.db"
git diff --name-only
EOF
  chmod +x "$d/exit1" "$d/hang" "$d/slow1" "$d/healthy"
}

# self_arm DIR NAME WANT_RC PATTERN: run one control arm, check rc and output.
self_arm() {
  local dir=$1 name=$2 want=$3 pat=$4 rc=0 out
  out="$dir/$name.out"
  FALSIFIER_PMAT_TIMEOUT_S=2 "$SCRIPT" "$REPO" "$dir/$name" >"$out" 2>&1 || rc=$?
  if [ "$rc" -eq "$want" ] && grep -Fq "$pat" "$out"; then
    printf 'ARM ok   %s: rc=%s saw "%s"\n' "$name" "$rc" "$pat"
  else
    printf 'ARM BAD  %s: rc=%s want %s, missing "%s"\n' "$name" "$rc" "$want" "$pat"
    SELF_FAILS=$((SELF_FAILS + 1))
  fi
}

# self_test REPO: control arms. Each fake must produce its expected verdict.
self_test() {
  local dir
  SELF_FAILS=0
  dir=$(mktemp -d "${TMPDIR:-/tmp}/pmat-falsifier-self.XXXXXX") || die "mktemp failed"
  write_fakes "$dir"
  self_arm "$dir" exit1 1 "FAIL pmat_exit"
  self_arm "$dir" hang 1 "FAIL lock_hang: measured=timeout"
  self_arm "$dir" slow1 1 "FAIL query_max"
  self_arm "$dir" healthy 0 "RESULT PASS"
  rm -rf "${dir:?}"
  if [ "$SELF_FAILS" -eq 0 ]; then
    printf 'SELF-TEST PASS (4 control arms)\n'
    return 0
  fi
  printf 'SELF-TEST FAIL (%d arms)\n' "$SELF_FAILS"
  return 1
}

main() {
  local pmat_arg resolved
  if [ "${1:-}" = "--self-test" ]; then
    [ "$#" -eq 2 ] || die "usage: $0 --self-test <repo-dir>"
    REPO=$(realpath -- "$2") || die "cannot resolve $2"
    git -C "$REPO" rev-parse --git-dir >/dev/null 2>&1 || die "not a git repo: $REPO"
    self_test
    exit $?
  fi
  [ "$#" -eq 2 ] || die "usage: $0 <repo-dir> <pmat-binary>"
  [ -d "$1" ] || die "not a directory: $1"
  REPO=$(realpath -- "$1") || die "cannot resolve $1"
  git -C "$REPO" rev-parse --git-dir >/dev/null 2>&1 || die "not a git repo: $REPO"
  pmat_arg=$2
  resolved=$(command -v -- "$pmat_arg") || die "not found: $pmat_arg"
  PMAT=$(realpath -e -- "$resolved") || die "cannot resolve $pmat_arg"
  [ -x "$PMAT" ] || die "not executable: $PMAT"
  printf 'pmat: %s\n' "$(timeout -k 5 "$PMAT_TIMEOUT_S" "$PMAT" --version 2>&1 | head -n 1)"
  trap cleanup EXIT
  setup
  printf 'worktree: %s\nlock: %s\nedits: %s, %s\n' "$WT" "$COMMON/.pmat/index.lock" "${FILES[0]}" "${FILES[1]}"
  run_probes
  check_lock_hang
  check_pmat_exit
  check_no_worktree_pmat
  check_index_db_size
  check_dirty_edits
  check_query_p95
  check_query_max
  check_load_index
  if [ "$FAILS" -eq 0 ]; then
    printf 'RESULT PASS (0 failures)\n'
    exit 0
  fi
  printf 'RESULT FAIL (%d failures)\n' "$FAILS"
  exit 1
}

main "$@"
