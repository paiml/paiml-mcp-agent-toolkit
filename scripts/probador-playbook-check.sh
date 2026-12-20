#!/usr/bin/env bash
# Self-testing anti-vacuity schema validator for `playbooks/*.yaml` via `probador` (#2629).
# Note: `probador playbook --validate` checks YAML state-machine schema integrity,
# not runtime execution.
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

    cat <<'YAML' > "$TMP_DIR/planted-bad-playbook.yaml"
version: "1.0"
machine:
  id: planted_bad
  initial: missing_state
  states: {}
  transitions: []
YAML

    if probador playbook "$TMP_DIR/planted-bad-playbook.yaml" --validate >/dev/null 2>&1; then
        echo "ERROR: self-test failed — probador accepted planted invalid playbook" >&2
        return 1
    fi
    echo "self-test: OK (probador refused planted invalid playbook)"
}

main() {
    local mode="${1:-check}"
    if ! command -v probador >/dev/null 2>&1; then
        echo "ERROR: probador binary not found in PATH" >&2
        exit 1
    fi

    run_self_test
    if [[ "$mode" == "--self-test" ]]; then
        exit 0
    fi

    local count=0
    local failed=0
    local f
    for f in playbooks/*.yaml; do
        [[ -e "$f" ]] || continue
        count=$((count+1))
        if ! probador playbook "$f" --validate >/dev/null 2>&1; then
            echo "FAIL: $f"
            failed=$((failed+1))
        fi
    done

    if [[ "$count" -lt 5 ]]; then
        echo "ERROR: anti-vacuity — found $count playbooks under playbooks/ (floor: >= 5)" >&2
        exit 1
    fi
    echo "probador-playbook-check: schema-validated $count playbooks ($failed failed)"
    [[ "$failed" -eq 0 ]]
}

main "$@"
