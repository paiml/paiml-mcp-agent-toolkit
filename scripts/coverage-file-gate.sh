#!/usr/bin/env bash
# Per-file and repo-wide line-coverage ratchet gate for `cargo llvm-cov report --summary-only`.
# Zero external runtime dependencies (pure bash + awk).
# Enforces anti-vacuity (0 files checked = FAIL) and refuses missing/unmeasured files.
set -euo pipefail

SUMMARY_FILE=""
FILES_CSV=""
FILES_FROM=""
MIN_PCT="100.0"
REPO_MIN_PCT=""
SELF_TEST="0"

usage() {
  cat <<'EOF'
Usage:
  scripts/coverage-file-gate.sh --self-test
  scripts/coverage-file-gate.sh --summary <cov-summary.txt> --files <f1,f2,...> [--min-pct 100.0] [--repo-min-pct 86.5]
  scripts/coverage-file-gate.sh --summary <cov-summary.txt> --files-from <list.txt> [--min-pct 100.0] [--repo-min-pct 86.5]
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --self-test)
      SELF_TEST="1"
      shift
      ;;
    --summary)
      SUMMARY_FILE="${2:-}"
      shift 2
      ;;
    --files)
      FILES_CSV="${2:-}"
      shift 2
      ;;
    --files-from)
      FILES_FROM="${2:-}"
      shift 2
      ;;
    --min-pct)
      MIN_PCT="${2:-}"
      shift 2
      ;;
    --repo-min-pct)
      REPO_MIN_PCT="${2:-}"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

normalize_path() {
  local p="$1"
  p="${p#./}"
  p="${p#src/}"
  printf '%s\n' "$p"
}

check_summary() {
  local summary="$1"
  local files_list="$2"
  local min_pct="$3"
  local repo_min="$4"

  if [ ! -f "$summary" ]; then
    echo "FAIL: summary file not found: $summary" >&2
    return 1
  fi

  local checked=0
  local failures=0
  local raw_file=""
  local norm_file=""
  local result=""
  local repo_result=""

  while IFS= read -r raw_file; do
    [ -z "$raw_file" ] && continue
    case "$raw_file" in
      \#*) continue ;;
    esac
    norm_file="$(normalize_path "$raw_file")"
    checked=$((checked + 1))

    result="$(awk -v target="$norm_file" -v min="$min_pct" '
      $1 == target {
        found = 1
        lines_tot = $8 + 0
        lines_miss = $9 + 0
        pct_str = $10
        gsub(/%/, "", pct_str)
        if (lines_tot == 0) {
          printf "PASS %s 100.00%% (0/0 lines)\n", target
          exit 0
        }
        pct = pct_str + 0.0
        if (pct + 1e-9 >= min + 0.0 && (min + 0.0 < 100.0 || lines_miss == 0)) {
          printf "PASS %s %.2f%% (%d/%d lines)\n", target, pct, lines_tot - lines_miss, lines_tot
          exit 0
        } else {
          printf "FAIL %s %.2f%% (%d missed of %d lines, required >= %.2f%%)\n", target, pct, lines_miss, lines_tot, min + 0.0
          exit 1
        }
      }
      END {
        if (!found) {
          printf "FAIL %s NOT_FOUND_IN_SUMMARY\n", target
          exit 2
        }
      }
    ' "$summary")" || failures=$((failures + 1))
    echo "  $result"
  done <<< "$files_list"

  if [ "$checked" -eq 0 ]; then
    echo "FAIL: anti-vacuity violation — 0 files checked" >&2
    return 1
  fi

  if [ -n "$repo_min" ]; then
    repo_result="$(awk -v min="$repo_min" '
      $1 == "TOTAL" {
        found = 1
        lines_tot = $8 + 0
        lines_miss = $9 + 0
        pct_str = $10
        gsub(/%/, "", pct_str)
        pct = pct_str + 0.0
        if (pct + 1e-9 >= min + 0.0) {
          printf "PASS TOTAL %.2f%% (%d/%d lines, required >= %.2f%%)\n", pct, lines_tot - lines_miss, lines_tot, min + 0.0
          exit 0
        } else {
          printf "FAIL TOTAL %.2f%% (%d missed of %d lines, required >= %.2f%%)\n", pct, lines_miss, lines_tot, min + 0.0
          exit 1
        }
      }
      END {
        if (!found) {
          printf "FAIL TOTAL NOT_FOUND_IN_SUMMARY\n"
          exit 2
        }
      }
    ' "$summary")" || failures=$((failures + 1))
    echo "  $repo_result"
  fi

  if [ "$failures" -gt 0 ]; then
    echo "coverage-file-gate: FAIL ($failures failure(s) across $checked file(s))" >&2
    return 1
  fi

  echo "coverage-file-gate: PASS ($checked file(s) >= ${min_pct}%)"
  return 0
}

run_self_test() {
  local tmp_dir=""
  tmp_dir="$(mktemp -d)"
  cleanup_self_test() {
    if [ -n "${tmp_dir:-}" ] && [ -d "${tmp_dir:?}" ]; then
      rm -rf "${tmp_dir:?}"
    fi
  }
  trap cleanup_self_test EXIT

  local fixture="${tmp_dir}/summary.txt"
  cat > "$fixture" <<'EOF'
Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover    Branches   Missed Branches     Cover
--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
foo/perfect.rs                    100                 0   100.00%          10                 0   100.00%         120                 0   100.00%           0                 0         -
foo/almost.rs                     100                 1    99.00%          10                 0   100.00%         200                 1    99.50%           0                 0         -
foo/zero.rs                        50                50     0.00%           5                 5     0.00%          60                60     0.00%           0                 0         -
--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                             250                51    79.60%          25                 5    80.00%         380                61    83.95%           0                 0         -
EOF

  echo "[self-test] 1. 100% file must PASS..."
  check_summary "$fixture" "src/foo/perfect.rs" "100.0" "83.0" >/dev/null

  echo "[self-test] 2. 99.5% file must FAIL under 100.0% gate..."
  if check_summary "$fixture" "src/foo/almost.rs" "100.0" "" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: 99.5% file unexpectedly passed 100% gate" >&2
    exit 1
  fi

  echo "[self-test] 3. 0% file must FAIL..."
  if check_summary "$fixture" "foo/zero.rs" "100.0" "" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: 0% file unexpectedly passed" >&2
    exit 1
  fi

  echo "[self-test] 4. Missing file must FAIL..."
  if check_summary "$fixture" "src/foo/nonexistent.rs" "100.0" "" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: missing file unexpectedly passed" >&2
    exit 1
  fi

  echo "[self-test] 5. Anti-vacuity (0 files) must FAIL..."
  if check_summary "$fixture" "" "100.0" "" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: empty file list unexpectedly passed" >&2
    exit 1
  fi

  echo "[self-test] 6. Repo total below ratchet must FAIL..."
  if check_summary "$fixture" "foo/perfect.rs" "100.0" "85.0" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: repo total 83.95% unexpectedly passed 85.0% ratchet" >&2
    exit 1
  fi

  echo "coverage-file-gate --self-test: ALL 6 ASSERTIONS PASSED"
}

if [ "$SELF_TEST" = "1" ]; then
  run_self_test
  exit 0
fi

if [ -z "$SUMMARY_FILE" ]; then
  echo "ERROR: --summary is required (or pass --self-test)" >&2
  usage >&2
  exit 2
fi

FILES_NL=""
if [ -n "$FILES_CSV" ]; then
  FILES_NL="$(printf '%s\n' "$FILES_CSV" | tr ',' '\n')"
elif [ -n "$FILES_FROM" ]; then
  case "$FILES_FROM" in
    *..*)
      echo "FAIL: path traversal rejected in --files-from: $FILES_FROM" >&2
      exit 1
      ;;
  esac
  if [ ! -f "$FILES_FROM" ]; then
    echo "FAIL: --files-from file not found: $FILES_FROM" >&2
    exit 1
  fi
  FILES_NL="$(<"$FILES_FROM")"
fi

check_summary "$SUMMARY_FILE" "$FILES_NL" "$MIN_PCT" "$REPO_MIN_PCT"
