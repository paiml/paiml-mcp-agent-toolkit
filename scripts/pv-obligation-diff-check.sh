#!/usr/bin/env bash
# Self-testing anti-vacuity & planted-failure differential verifier for `pv` (#2628).
# Verifies that `pv validate` refuses a planted invalid contract and checks a glob-derived
# minimum contract count floor (never a hardcoded magic constant).
set -euo pipefail

TMP_DIR=""
cleanup() {
    if [[ -n "$TMP_DIR" && "$TMP_DIR" != "/" && -d "$TMP_DIR" ]]; then
        rm -rf "${TMP_DIR:?}"
    fi
}
trap cleanup EXIT

run_self_test() {
    TMP_DIR="$(mktemp -d)"

    cat <<'YAML' > "$TMP_DIR/planted-bad-v1.yaml"
metadata:
  version: 1.0.0
  kind: pattern
  created: '2026-12-20'
  author: self-test
  description: Intentionally missing equations and falsification_tests
YAML

    if pv validate "$TMP_DIR/planted-bad-v1.yaml" >/dev/null 2>&1; then
        echo "ERROR: self-test failed — pv validate accepted planted invalid contract" >&2
        return 1
    fi
    echo "self-test: OK (pv validate refused planted invalid contract)"
}

main() {
    local mode="${1:-check}"
    if ! command -v pv >/dev/null 2>&1; then
        echo "ERROR: pv binary not found in PATH" >&2
        exit 1
    fi

    run_self_test
    if [[ "$mode" == "--self-test" ]]; then
        exit 0
    fi

    local count=0
    local failed=0
    local f
    for f in contracts/*.yaml; do
        [[ -e "$f" ]] || continue
        [[ "$f" == "contracts/binding.yaml" ]] && continue
        count=$((count+1))
        if ! pv validate "$f" >/dev/null 2>&1; then
            echo "FAIL: $f"
            failed=$((failed+1))
        fi
    done

    if [[ "$count" -eq 0 ]]; then
        echo "ERROR: anti-vacuity — found 0 contract YAMLs under contracts/" >&2
        exit 1
    fi
    echo "pv-obligation-diff-check: checked $count contracts ($failed failed)"
    [[ "$failed" -eq 0 ]]
}

main "$@"
