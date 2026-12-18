#!/usr/bin/env bash
# Orchestrates OIP + 8-Haiku fault mining via `pmat comply mine` (GH #2507).
# Supports `--self-test` to assert failure modes against known-bad inputs.
set -euo pipefail

PMAT_BIN="${PMAT_BIN:-pmat}"
SHARDS="${SHARDS:-8}"
OVERLAP_PCT="${OVERLAP_PCT:-10}"
MIN_KAPPA="${MIN_KAPPA:-0.70}"

usage() {
  cat <<'EOF'
Usage:
  scripts/mine-tarantula-faults.sh --self-test
  scripts/mine-tarantula-faults.sh --out <dir> --repo <path> [--repo <path> ...]
EOF
}

run_self_test() {
  local tmp
  tmp="$(mktemp -d)"
  if [ -z "$tmp" ] || [ "$tmp" = "/" ] || [ ! -d "$tmp" ]; then
    echo "SELF-TEST FAIL: invalid tempdir" >&2
    return 1
  fi
  trap 'if [ -n "${tmp:-}" ] && [ "${tmp}" != "/" ]; then rm -rf "${tmp:?}"; fi' EXIT

  # 1. Anti-vacuity: empty directory must fail loudly
  if "$PMAT_BIN" comply mine --aggregate "$tmp" \
       --oip-out "$tmp/oip.yaml" \
       --gaps-out "$tmp/gaps.json" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: empty aggregate directory succeeded" >&2
    return 1
  fi

  # 2. Low Cohen's kappa must fail loudly
  cat > "$tmp/bad_kappa.jsonl" <<'JSONL'
{"repo":"r","sha":"1111111111111111111111111111111111111111","worker_id":0,"oip_category":"ConfigurationErrors","fault_class":"A","quoted_hunk":"x","is_fix":true}
{"repo":"r","sha":"1111111111111111111111111111111111111111","worker_id":1,"oip_category":"ApiMisuse","fault_class":"B","quoted_hunk":"x","is_fix":true}
{"repo":"r","sha":"2222222222222222222222222222222222222222","worker_id":0,"oip_category":"ApiMisuse","fault_class":"B","quoted_hunk":"y","is_fix":true}
{"repo":"r","sha":"2222222222222222222222222222222222222222","worker_id":1,"oip_category":"ConfigurationErrors","fault_class":"A","quoted_hunk":"y","is_fix":true}
JSONL
  if "$PMAT_BIN" comply mine --aggregate "$tmp" \
       --oip-out "$tmp/oip.yaml" \
       --gaps-out "$tmp/gaps.json" \
       --min-kappa "$MIN_KAPPA" >/dev/null 2>&1; then
    echo "SELF-TEST FAIL: kappa < $MIN_KAPPA succeeded" >&2
    return 1
  fi

  echo "mine-tarantula-faults.sh --self-test: PASS"
}

main() {
  local out_dir=""
  local repos=()
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --self-test)
        run_self_test
        exit 0
        ;;
      --out)
        out_dir="${2:-}"
        shift 2
        ;;
      --repo)
        repos+=("${2:-}")
        shift 2
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        echo "Unknown argument: $1" >&2
        usage >&2
        exit 2
        ;;
    esac
  done

  if [ -z "$out_dir" ] || [ "${#repos[@]}" -eq 0 ]; then
    echo "ERROR: --out and at least one --repo are required" >&2
    usage >&2
    exit 2
  fi

  local repo_args=()
  local r
  for r in "${repos[@]}"; do
    repo_args+=(--repo "$r")
  done

  "$PMAT_BIN" comply mine \
    --extract "$out_dir/shards" \
    --shards "$SHARDS" \
    --overlap-pct "$OVERLAP_PCT" \
    "${repo_args[@]}"
}

main "$@"
