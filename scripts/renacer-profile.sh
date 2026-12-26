#!/usr/bin/env bash
# scripts/renacer-profile.sh — Renacer 0.10.2 syscall & latency regression gate (#2663)
#
# Profiles pmat CLI, TDG, and showcase runtime with `aprender-profile -c -T` and enforces
# anti-vacuity + golden syscall/wall-time budgets.
#
# Usage:
#   scripts/renacer-profile.sh --self-test
#   scripts/renacer-profile.sh [--bin /path/to/pmat] [--repo /path/to/repo]
#
# Budgets (override via env):
#   MAX_VERSION_SYSCALLS   (default: 320)
#   MAX_VERSION_CLONE3     (default: 4)
#   MAX_TDG_FSYNC          (default: 2)
#   MAX_SHOWCASE_MS        (default: 2500)

set -euo pipefail

MAX_VERSION_SYSCALLS="${MAX_VERSION_SYSCALLS:-320}"
MAX_VERSION_CLONE3="${MAX_VERSION_CLONE3:-4}"
MAX_TDG_FSYNC="${MAX_TDG_FSYNC:-2}"
MAX_SHOWCASE_MS="${MAX_SHOWCASE_MS:-2500}"

PMAT_BIN="${PMAT_BIN:-pmat}"
REPO_PATH="${REPO_PATH:-.}"
SELF_TEST=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --self-test)
      SELF_TEST=1
      shift
      ;;
    --bin)
      [ "$#" -ge 2 ] || { echo "ERROR: --bin requires a path" >&2; exit 2; }
      PMAT_BIN="$2"
      shift 2
      ;;
    --repo)
      [ "$#" -ge 2 ] || { echo "ERROR: --repo requires a path" >&2; exit 2; }
      REPO_PATH="$2"
      shift 2
      ;;
    -h|--help)
      sed -n '2,17p' "$0"
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

parse_total_syscalls() {
  awk '$NF == "total" { print $(NF-2) }' "$1" | tail -n 1
}

parse_syscall_count() {
  awk -v name="$2" '$NF == name { print $4 }' "$1" | tail -n 1
}

check_budget() {
  local label="$1"
  local actual="$2"
  local limit="$3"
  if [ -z "$actual" ]; then
    echo "FAIL [anti-vacuity]: missing measurement for $label" >&2
    return 1
  fi
  if [ "$actual" -gt "$limit" ]; then
    echo "FAIL [$label]: measured=$actual exceeds budget=$limit" >&2
    return 1
  fi
  echo "PASS [$label]: measured=$actual <= budget=$limit"
  return 0
}

run_self_test() {
  local tmp
  tmp=$(mktemp)
  trap 'rm -f "$tmp"' RETURN

  # Known-bad fixture: 500 syscalls, 48 clone3 (must FAIL)
  cat >"$tmp" <<'EOF'
 20.61    0.001210          25        48           clone3
------ ----------- ----------- --------- --------- ----------------
100.00    0.006074          13       500         8 total
EOF
  local tot c3
  tot=$(parse_total_syscalls "$tmp")
  c3=$(parse_syscall_count "$tmp" "clone3")
  if check_budget "bad_syscalls" "$tot" 320 >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: bad_syscalls should have failed" >&2
    return 1
  fi
  if check_budget "bad_clone3" "$c3" 4 >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: bad_clone3 should have failed" >&2
    return 1
  fi

  # Empty fixture (anti-vacuity: must FAIL)
  : >"$tmp"
  if check_budget "empty_vacuous" "$(parse_total_syscalls "$tmp")" 320 >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: empty measurement must fail anti-vacuity" >&2
    return 1
  fi

  # Known-good fixture (must PASS)
  cat >"$tmp" <<'EOF'
  1.00    0.000010          10         1           clone3
------ ----------- ----------- --------- --------- ----------------
100.00    0.001000          10       120         0 total
EOF
  tot=$(parse_total_syscalls "$tmp")
  c3=$(parse_syscall_count "$tmp" "clone3")
  check_budget "good_syscalls" "$tot" 320 >/dev/null
  check_budget "good_clone3" "$c3" 4 >/dev/null
  echo "SELF-TEST PASS: renacer-profile.sh verified bad, vacuous, and good cases"
  return 0
}

if [ "$SELF_TEST" -eq 1 ]; then
  run_self_test
  exit 0
fi

if ! command -v aprender-profile >/dev/null 2>&1; then
  echo "ERROR: aprender-profile not found on PATH" >&2
  exit 1
fi
if ! command -v "$PMAT_BIN" >/dev/null 2>&1 && [ ! -x "$PMAT_BIN" ]; then
  echo "ERROR: pmat binary not found: $PMAT_BIN" >&2
  exit 1
fi

TMP_DIR=$(mktemp -d)
cleanup_tmp() {
  if [ -n "${TMP_DIR:-}" ] && [ -d "${TMP_DIR}" ] && [ "${TMP_DIR}" != "/" ]; then
    rm -rf -- "${TMP_DIR:?}"
  fi
}
trap cleanup_tmp EXIT

# 1. Profile `pmat --version`
aprender-profile -c -T -- "$PMAT_BIN" --version >"$TMP_DIR/version.txt" 2>&1
V_TOTAL=$(parse_total_syscalls "$TMP_DIR/version.txt")
V_CLONE3=$(parse_syscall_count "$TMP_DIR/version.txt" "clone3")
V_CLONE3="${V_CLONE3:-0}"

# 2. Profile `pmat tdg` on Cargo.toml or a Rust file
TDG_TARGET="$REPO_PATH/src/lib.rs"
[ -f "$TDG_TARGET" ] || TDG_TARGET="$REPO_PATH"
aprender-profile -c -T -- "$PMAT_BIN" tdg "$TDG_TARGET" >"$TMP_DIR/tdg.txt" 2>&1 || true
T_FSYNC=$(parse_syscall_count "$TMP_DIR/tdg.txt" "fsync")
T_FSYNC="${T_FSYNC:-0}"

# 3. Profile `pmat showcase --webgpu` wall-clock time
T0=$(date +%s%3N)
"$PMAT_BIN" showcase --webgpu "$REPO_PATH" --out "$TMP_DIR/showcase" >/dev/null 2>&1
T1=$(date +%s%3N)
SHOWCASE_MS=$((T1 - T0))

FAILS=0
check_budget "version_syscalls" "$V_TOTAL" "$MAX_VERSION_SYSCALLS" || FAILS=$((FAILS + 1))
check_budget "version_clone3" "$V_CLONE3" "$MAX_VERSION_CLONE3" || FAILS=$((FAILS + 1))
check_budget "tdg_fsync" "$T_FSYNC" "$MAX_TDG_FSYNC" || FAILS=$((FAILS + 1))
check_budget "showcase_ms" "$SHOWCASE_MS" "$MAX_SHOWCASE_MS" || FAILS=$((FAILS + 1))

if [ "$FAILS" -gt 0 ]; then
  echo "RENACER GATE FAILED ($FAILS budget violation(s))" >&2
  exit 1
fi
echo "RENACER GATE PASSED (all 4 syscall & latency budgets within limits)"
