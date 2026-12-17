#!/usr/bin/env bash
# PR-time gate for #2244:
# (a) Every Pmat-Ticket: GH-<N> trailer in PR commits has a roadmap entry in
#     docs/roadmaps/entries/GH-<N>.yaml or docs/roadmaps/roadmap.yaml.
# (b) Literal `.unwrap()` count across tracked `src/*.rs` files does not exceed
#     `[metric.unwrap_calls_src_total].baseline` in `.pmat-ratchet.toml`.
#
# Usage:
#   bash scripts/pr-roadmap-and-ratchet-gate.sh --self-test
#   bash scripts/pr-roadmap-and-ratchet-gate.sh [--base <ref>] [--head <ref>]
set -euo pipefail

fail() {
  printf 'FAIL: pr-roadmap-and-ratchet-gate: %s\n' "$*" >&2
  exit 1
}

read_unwrap_baseline() {
  local toml_file=$1
  [ -f "$toml_file" ] || fail "missing ratchet file: $toml_file"
  awk '
    /^\[metric\.unwrap_calls_src_total\]/ { in_sec = 1; next }
    /^\[/ { in_sec = 0 }
    in_sec && /^baseline[[:space:]]*=/ {
      sub(/^baseline[[:space:]]*=[[:space:]]*/, "")
      gsub(/[[:space:]]/, "")
      print
      exit
    }
  ' "$toml_file"
}

check_unwrap_ratchet() {
  local repo=$1
  local baseline file_count observed
  baseline=$(read_unwrap_baseline "$repo/.pmat-ratchet.toml")
  [ -n "$baseline" ] || fail "could not read unwrap_calls_src_total baseline"

  file_count=$(git -C "$repo" ls-files -- 'src/*.rs' | wc -l | tr -d '[:space:]')
  [ "$file_count" -gt 0 ] || fail "anti-vacuity: 0 tracked src/*.rs files found"

  observed=$( (git -C "$repo" grep -oF '.unwrap()' -- 'src/*.rs' || true) | wc -l | tr -d '[:space:]' )
  if [ "$observed" -gt "$baseline" ]; then
    fail "unwrap_calls_src_total regressed: observed=$observed > baseline=$baseline"
  fi
  printf 'ok: unwrap_calls_src_total %s <= %s (%s tracked src/*.rs files)\n' "$observed" "$baseline" "$file_count"
}

check_ticket_roadmap_entries() {
  local repo=$1
  local base_ref=$2
  local head_ref=$3
  local tickets ticket entry_file roadmap_file
  tickets=$(git -C "$repo" log --format='%(trailers:key=Pmat-Ticket,valueonly)' "${base_ref}..${head_ref}" \
    | tr ' ' '\n' \
    | grep -E '^GH-[0-9]+$' \
    | sort -u || true)

  if [ -z "$tickets" ]; then
    printf 'ok: no GH-* Pmat-Ticket trailers in %s..%s\n' "$base_ref" "$head_ref"
    return 0
  fi

  roadmap_file="$repo/docs/roadmaps/roadmap.yaml"
  for ticket in $tickets; do
    entry_file="$repo/docs/roadmaps/entries/${ticket}.yaml"
    if [ -f "$entry_file" ]; then
      continue
    fi
    if [ -f "$roadmap_file" ] && grep -qE "id:[[:space:]]*['\"]?${ticket}['\"]?[[:space:]]*$" "$roadmap_file"; then
      continue
    fi
    fail "missing roadmap entry for ${ticket} (expected docs/roadmaps/entries/${ticket}.yaml or id in docs/roadmaps/roadmap.yaml)"
  done
  printf 'ok: roadmap entries present for all PR tickets\n'
}

self_test() {
  local tmp
  tmp=$(mktemp -d)
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  git -C "$tmp" init -q
  git -C "$tmp" config core.hooksPath /dev/null
  git -C "$tmp" config user.name "selftest"
  git -C "$tmp" config user.email "selftest@example.invalid"
  git -C "$tmp" config commit.gpgsign false

  mkdir -p "$tmp/src" "$tmp/docs/roadmaps/entries"
  cat <<'EOF' > "$tmp/.pmat-ratchet.toml"
[metric.unwrap_calls_src_total]
baseline = 1
EOF
  printf 'fn ok() { let _ = Some(1).unwrap(); }\n' > "$tmp/src/lib.rs"
  printf 'id: GH-100\nstatus: planned\n' > "$tmp/docs/roadmaps/entries/GH-100.yaml"
  git -C "$tmp" add .
  git -C "$tmp" commit -q -m "base"

  # 1. Good commit passes both checks
  printf '// ok\n' >> "$tmp/src/lib.rs"
  git -C "$tmp" add src/lib.rs
  git -C "$tmp" commit -q -m "$(printf 'feat: good\n\nPmat-Ticket: GH-100\n')"
  check_unwrap_ratchet "$tmp" >/dev/null
  check_ticket_roadmap_entries "$tmp" HEAD~1 HEAD >/dev/null

  # 2. Missing roadmap entry must FAIL
  printf '// missing\n' >> "$tmp/src/lib.rs"
  git -C "$tmp" add src/lib.rs
  git -C "$tmp" commit -q -m "$(printf 'feat: missing entry\n\nPmat-Ticket: GH-999\n')"
  if (check_ticket_roadmap_entries "$tmp" HEAD~1 HEAD) >/dev/null 2>&1; then
    fail "self-test failed: missing roadmap entry GH-999 unexpectedly passed"
  fi

  # 3. Unwrap regression above baseline must FAIL
  printf 'fn bad() { let _ = Some(2).unwrap(); }\n' >> "$tmp/src/lib.rs"
  git -C "$tmp" add src/lib.rs
  git -C "$tmp" commit -q -m "$(printf 'feat: extra unwrap\n\nPmat-Ticket: GH-100\n')"
  if (check_unwrap_ratchet "$tmp") >/dev/null 2>&1; then
    fail "self-test failed: unwrap regression (2 > 1) unexpectedly passed"
  fi

  # 4. Anti-vacuity: 0 tracked src/*.rs files must FAIL
  git -C "$tmp" rm -q src/lib.rs
  if (check_unwrap_ratchet "$tmp") >/dev/null 2>&1; then
    fail "self-test failed: 0 tracked src/*.rs files unexpectedly passed"
  fi

  printf 'self-test PASS (4/4 assertions)\n'
}

main() {
  local base_ref="" head_ref="HEAD"
  while [ $# -gt 0 ]; do
    case "$1" in
      --self-test)
        self_test
        exit 0
        ;;
      --base)
        [ $# -ge 2 ] || fail "--base requires an argument"
        base_ref=$2
        shift 2
        ;;
      --head)
        [ $# -ge 2 ] || fail "--head requires an argument"
        head_ref=$2
        shift 2
        ;;
      *)
        fail "unknown argument: $1"
        ;;
    esac
  done

  check_unwrap_ratchet "."
  if [ -n "$base_ref" ]; then
    check_ticket_roadmap_entries "." "$base_ref" "$head_ref"
  fi
}

main "$@"
