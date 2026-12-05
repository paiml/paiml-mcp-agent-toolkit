#!/usr/bin/env bash
# Falsifier for scripts/tests-dont-write-control.sh:
# Proves arm 3 refuses a failed build (0 tests executed) and a 0-test run instead of
# silently reporting GREEN when the working tree did not change.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CTRL="$ROOT/scripts/tests-dont-write-control.sh"

T="$(mktemp -d)"
cleanup() {
  case "${T:-}" in
    "${TMPDIR:-/tmp}"/tmp.*|/tmp/tmp.*) [ -d "$T" ] && rm -rf -- "${T:?}" ;;
  esac
}
trap cleanup EXIT

make_stub() {
  local dir="$1" body="$2"
  mkdir -p "$dir"
  cat > "$dir/cargo" <<EOF
#!/usr/bin/env bash
$body
EOF
  chmod +x "$dir/cargo"
}

FAIL=0

# Case 1: cargo fails to compile (exit 101, 0 tests executed) -> MUST exit non-zero (NOT GREEN).
make_stub "$T/compile-fail" 'echo "error: could not compile pmat (lib test)" >&2; exit 101'
rc=0
out="$(PATH="$T/compile-fail:$PATH" bash "$CTRL" 2>&1)" || rc=$?
if [ "$rc" -eq 0 ]; then
  echo "FAIL case 1: compile failure (0 tests) silently exited 0 (vacuous GREEN)" >&2
  FAIL=1
elif ! printf '%s\n' "$out" | grep -qi 'NOT MEASURED\|0 tests'; then
  echo "FAIL case 1: exited $rc but did not report NOT MEASURED / 0 tests: $out" >&2
  FAIL=1
else
  echo "ok   case 1: compile failure refused (exit $rc)"
fi

# Case 2: cargo exits 0 with 0 tests executed (filtered out / empty suite) -> MUST exit non-zero.
make_stub "$T/zero-tests" 'echo "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 22230 filtered out"; exit 0'
rc=0
out="$(PATH="$T/zero-tests:$PATH" bash "$CTRL" 2>&1)" || rc=$?
if [ "$rc" -eq 0 ]; then
  echo "FAIL case 2: 0-test suite silently exited 0 (vacuous GREEN)" >&2
  FAIL=1
elif ! printf '%s\n' "$out" | grep -qi 'NOT MEASURED\|0 tests'; then
  echo "FAIL case 2: exited $rc but did not report NOT MEASURED / 0 tests: $out" >&2
  FAIL=1
else
  echo "ok   case 2: 0-test suite refused (exit $rc)"
fi

# Case 3: cargo runs real tests (>0 executed) and leaves the tree clean -> MUST exit 0.
make_stub "$T/real-pass" 'echo "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"; exit 0'
rc=0
out="$(PATH="$T/real-pass:$PATH" bash "$CTRL" 2>&1)" || rc=$?
if [ "$rc" -ne 0 ]; then
  echo "FAIL case 3: real passing suite (5 tests, clean tree) exited $rc: $out" >&2
  FAIL=1
else
  echo "ok   case 3: real passing suite accepted (exit 0)"
fi

# Case 4: cargo runs real tests and writes an untracked file -> MUST exit non-zero.
make_stub "$T/dirty-write" 'echo dirty > .tests-dont-write-selftest-dirty; echo "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"; exit 0'
rc=0
out="$(PATH="$T/dirty-write:$PATH" bash "$CTRL" 2>&1)" || rc=$?
rm -f -- "$ROOT/.tests-dont-write-selftest-dirty"
if [ "$rc" -eq 0 ]; then
  echo "FAIL case 4: suite that wrote a file exited 0" >&2
  FAIL=1
else
  echo "ok   case 4: suite that wrote a file refused (exit $rc)"
fi

[ "$FAIL" -eq 0 ] || exit 1
echo "PASS tests-dont-write-control-selftest (4 cases)"
