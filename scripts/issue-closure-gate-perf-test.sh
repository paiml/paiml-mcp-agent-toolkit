#!/usr/bin/env bash
# Falsifier + invocation-budget test for scripts/issue-closure-gate.sh.
#
# Verifies three properties:
#   1. Invocation budget: a single `gate` run invokes `pmat query` at most 2 times
#      (1 batched call-site regex + 1 batched definition positive-control regex),
#      always passing `--language rust` and `--no-docs` (eliminates 10 redundant
#      86 MB SQLite index reloads + 12 redundant 536-doc scans per CI run).
#   2. Zero weakening: all 8 contract closer patterns (contracts/pmat-issue-closure-v1.yaml)
#      individually trigger `CALL SITE` failures on planted fixtures.
#   3. Fail-closed on corrupt/truncated JSON: malformed JSON or a hit count at the query
#      limit (`>= 1000`) causes the gate to fail loudly rather than passing silently.
#
# Usage: bash scripts/issue-closure-gate-perf-test.sh [PMAT_BIN]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GATE="$ROOT/scripts/issue-closure-gate.sh"
PMAT="${1:-$(command -v pmat)}"
[ -x "$PMAT" ] || { echo "issue-closure-gate-perf-test: PMAT '$PMAT' not executable" >&2; exit 2; }
case "$PMAT" in /*) ;; *) PMAT="$(cd "$(dirname "$PMAT")" && pwd)/$(basename "$PMAT")" ;; esac

T="$(mktemp -d)"
cleanup() {
  case "${T:-}" in
    "${TMPDIR:-/tmp}"/tmp.*|/tmp/tmp.*) [ -d "$T" ] && rm -rf -- "${T:?}" ;;
  esac
}
trap cleanup EXIT

make_fixture() {
  local d="$1"
  mkdir -p "$d/src/services" "$d/scripts"
  cat > "$d/src/services/github_client.rs" <<'RS'
pub struct GitHubClient;
impl GitHubClient {
    pub async fn update_issue(&self, n: u64, state: Option<&str>) -> Result<(), ()> {
        let _ = (n, state == Some("closed"));
        Ok(())
    }
    pub async fn close_issue(&self, n: u64) -> Result<(), ()> {
        self.update_issue(n, Some("closed")).await
    }
    pub async fn reopen_issue(&self, n: u64) -> Result<(), ()> {
        self.update_issue(n, Some("open")).await
    }
}
RS
  cat > "$d/src/services/github_issues_client.rs" <<'RS'
pub async fn update_issue(n: u64) -> u64 { n }
RS
  cat > "$d/src/lib.rs" <<'RS'
pub mod services;
pub fn unrelated() -> u32 { 7 }
RS
  printf 'pub mod github_client;\n' > "$d/src/services/mod.rs"
  printf '#!/usr/bin/env bash\necho ok\n' > "$d/scripts/ok.sh"
  git -C "$d" init -q && git -C "$d" add -A
}

FAIL=0

# ── 1. Invocation count & flags check ──
FX="$T/budget"
LOG="$T/calls.log"
SHIM="$T/pmat-shim"
make_fixture "$FX"
: > "$LOG"
cat > "$SHIM" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >> "$LOG"
exec "$PMAT" "\$@"
EOF
chmod +x "$SHIM"

if ! bash "$GATE" "$SHIM" --root "$FX" >/dev/null 2>&1; then
  echo "FAIL budget: clean fixture did not pass gate" >&2
  FAIL=1
fi
call_count="$(wc -l < "$LOG" | tr -d ' ')"
if [ "$call_count" -gt 2 ]; then
  echo "FAIL budget: pmat query invoked $call_count times (want <= 2)" >&2
  FAIL=1
else
  echo "ok   budget: pmat query invoked $call_count times (<= 2)"
fi
bad_flags=0
while IFS= read -r args; do
  case "$args" in
    *"--no-docs"*) ;;
    *) echo "FAIL flags: missing --no-docs in: $args" >&2; bad_flags=1 ;;
  esac
  case "$args" in
    *"--language rust"*) ;;
    *) echo "FAIL flags: missing --language rust in: $args" >&2; bad_flags=1 ;;
  esac
done < "$LOG"
if [ "$bad_flags" -ne 0 ]; then
  FAIL=1
else
  echo "ok   flags: every pmat query call passes --language rust --no-docs"
fi

# ── 2. All 8 contract closer patterns verified via --self-test ──
# Keeping the literal closer strings inside scripts/issue-closure-gate.sh (which TEXT_PATHSPEC
# already excludes) keeps the real tree's text leg clean with zero exclusion widening.
if ! bash "$GATE" "$PMAT" --self-test >/dev/null 2>&1; then
  echo "FAIL self-test: issue-closure-gate.sh --self-test failed" >&2
  FAIL=1
else
  echo "ok   self-test: all 13 arms (including all 8 closer patterns) passed"
fi

# ── 3. Fail-closed on corrupt JSON and truncated (>= limit) output ──
BADJSON="$T/pmat-badjson"
cat > "$BADJSON" <<'EOF'
#!/usr/bin/env bash
echo 'not-valid-json'
exit 0
EOF
chmod +x "$BADJSON"
rc=0
out="$(bash "$GATE" "$BADJSON" --root "$FX" 2>&1)" || rc=$?
if [ "$rc" -eq 0 ] || ! printf '%s\n' "$out" | grep -qi 'INVALID JSON\|invalid JSON'; then
  echo "FAIL bad-json: rc=$rc did not fail naming invalid JSON" >&2
  FAIL=1
else
  echo "ok   bad-json: corrupt JSON refused (exit $rc)"
fi

TRUNC="$T/pmat-trunc"
cat > "$TRUNC" <<'EOF'
#!/usr/bin/env bash
# Emit 1000 harmless test-like objects to simulate hitting --limit 1000.
jq -n '[range(0; 1000) | {file_path: "src/services/github_client.rs", function_name: "close_issue", start_line: 1}]'
exit 0
EOF
chmod +x "$TRUNC"
rc=0
out="$(bash "$GATE" "$TRUNC" --root "$FX" 2>&1)" || rc=$?
if [ "$rc" -eq 0 ] || ! printf '%s\n' "$out" | grep -qi 'TRUNCATED'; then
  echo "FAIL truncated: rc=$rc did not fail naming TRUNCATED" >&2
  FAIL=1
else
  echo "ok   truncated: limit-hitting output refused (exit $rc)"
fi

[ "$FAIL" -eq 0 ] || exit 1
echo "PASS issue-closure-gate-perf-test (budget + flags + 8/8 patterns + bad-json + truncation)"
