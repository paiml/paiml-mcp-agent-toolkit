#!/usr/bin/env bash
# lint-dp1-dp5-release.sh — Enforce DP-1 (no tag-time ceremony / R311a / R283)
# and DP-5 (visible --latest releases, no nightly/build-* publisher / R297 / R298a)
# in paiml/paiml-mcp-agent-toolkit.
#
# Pure POSIX shell + bash + awk/grep/sed (ZERO Python, ZERO external parsers).
# Anti-vacuity: 0 workflow files or missing release.yml fails loudly (exit 1).
#
# Usage:
#   bash scripts/lint-dp1-dp5-release.sh [--root DIR]
#   bash scripts/lint-dp1-dp5-release.sh --self-test
#
# Exit codes:
#   0 — all invariants hold (or all --self-test arms behaved as expected)
#   1 — policy breach, anti-vacuity failure, or self-test arm mismatch
#   2 — invalid CLI usage
# No pipefail: the rules ask `printf | grep -q`, and grep leaves at the first match. A busy machine then
# stops printf with SIGPIPE, and pipefail would report the match as "not found".
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
DEFAULT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

# The step that asks for Feature Matrix, exactly as release.yml must have it.
matrix_step() {
  cat <<'YAML'
      - name: Feature Matrix is green on this commit
        env:
          GH_TOKEN: ${{ github.token }}
          TAG_SHA: ${{ steps.validate.outputs.sha }}
        shell: bash
        run: bash scripts/matrix-verdict.sh "$TAG_SHA"
YAML
}

strip_comments() {
  # Remove full-line YAML/shell comments (preserving in-line strings like ${TAG#v}).
  sed -E '/^[[:space:]]*#/d' "$1"
}

join_continuations() {
  # Collapse trailing backslash line continuations so multi-line `gh release create`
  # commands can be inspected as single logical lines.
  awk '
    /\\[[:space:]]*$/ {
      sub(/\\[[:space:]]*$/, " ")
      printf "%s", $0
      next
    }
    { print }
  '
}

extract_ci_job_block() {
  # Extract the YAML block for a top-level job `  <job>:` inside .github/workflows/ci.yml.
  local file="$1"
  local job="$2"
  awk -v job="$job" '
    BEGIN { in_job = 0 }
    $0 == "  " job ":" { in_job = 1; print; next }
    in_job && /^  [A-Za-z0-9_-]+:[[:space:]]*$/ { exit }
    in_job { print }
  ' "$file"
}

check_repo() {
  local root="$1"
  local fail=0
  local wf_dir="${root}/.github/workflows"
  local rel="${wf_dir}/release.yml"
  local ci="${wf_dir}/ci.yml"

  err() {
    printf 'FAIL [%s]: %s\n' "$1" "$2" >&2
    fail=1
  }

  if [ ! -d "$root" ]; then
    err "ANTI-VACUITY" "root directory does not exist: ${root}"
    return 1
  fi

  if [ ! -d "$wf_dir" ]; then
    err "ANTI-VACUITY" "missing workflow directory: ${wf_dir}"
    return 1
  fi

  # Anti-vacuity: must find at least one active workflow file.
  local wf_count=0
  local wf_file=""
  while IFS= read -r wf_file; do
    [ -n "$wf_file" ] || continue
    wf_count=$((wf_count + 1))
  done < <(find "$wf_dir" -maxdepth 1 -type f \( -name '*.yml' -o -name '*.yaml' \) | sort)

  if [ "$wf_count" -lt 1 ]; then
    err "ANTI-VACUITY" "found 0 workflow files in ${wf_dir} (vacuous pass refused)"
    return 1
  fi

  if [ ! -s "$rel" ]; then
    err "ANTI-VACUITY" "missing or empty ${rel}"
    return 1
  fi

  # ── R297 / R298a: No nightly.yml and no workflow publishing nightly*/build-* releases ──
  if [ -e "${wf_dir}/nightly.yml" ] || [ -e "${wf_dir}/nightly.yaml" ]; then
    err "R297/R298a" "retired nightly workflow still present (.github/workflows/nightly.yml)"
  fi

  while IFS= read -r wf_file; do
    [ -n "$wf_file" ] || continue
    local base=""
    base="$(basename "$wf_file")"
    local active=""
    active="$(strip_comments "$wf_file")"

    # Reject any workflow declaring a nightly* or build-* release tag_name or gh release command.
    if printf '%s\n' "$active" | grep -qE 'tag_name:[[:space:]]*["'\'']?(nightly|build-)'; then
      err "R297/R298a" "${base} publishes a nightly*/build-* release via tag_name"
    fi
    if printf '%s\n' "$active" | join_continuations | grep -qE 'gh[[:space:]]+release[[:space:]]+(create|upload|edit|delete)[[:space:]]+["'\'']?(nightly|build-)'; then
      err "R297/R298a" "${base} manages a nightly*/build-* GitHub release via gh release"
    fi
    # Reject any scheduled (cron) workflow that publishes a GitHub Release.
    if printf '%s\n' "$active" | grep -qE '^[[:space:]]*schedule:[[:space:]]*$' \
      && printf '%s\n' "$active" | grep -qE '(softprops/action-gh-release|gh[[:space:]]+release[[:space:]]+create)'; then
      err "R297/R298a" "${base} combines schedule: with GitHub Release publishing"
    fi
  done < <(find "$wf_dir" -maxdepth 1 -type f \( -name '*.yml' -o -name '*.yaml' \) | sort)

  # ── Prepare active (non-comment) content of release.yml ──
  local rel_active=""
  rel_active="$(strip_comments "$rel")"
  local rel_joined=""
  rel_joined="$(printf '%s\n' "$rel_active" | join_continuations)"

  # ── DP-1 / R311a: ZERO tag-time verification/test/lint/package ceremony ──
  if printf '%s\n' "$rel_active" | grep -qE 'cargo[[:space:]]+(\+[^[:space:]]+[[:space:]]+)?(test|nextest|clippy|fmt|package|check|llvm-cov|mutants|publish)([^[:alnum:]_-]|$)'; then
    err "DP-1/R311a" "release.yml runs forbidden cargo ceremony at tag time (test/nextest/clippy/fmt/package/check/publish)"
  fi
  if printf '%s\n' "$rel_active" | grep -qE '(unified-gate\.yml|sovereign-ci\.yml)'; then
    err "DP-1/R311a" "release.yml re-invokes reusable CI/gate workflow at tag time (use R283 provenance instead)"
  fi
  if printf '%s\n' "$rel_active" | grep -qE '(CARGO_REGISTRY_TOKEN|crates-io-auth-action|id-token|--allow-dirty)'; then
    err "POLICY" "release.yml carries forbidden crates.io credential/publish directive"
  fi

  # ── R283: Provenance check (tagged SHA on origin/master + clean-room CI gate passed on master) ──
  if ! printf '%s\n' "$rel_active" | grep -qE 'git[[:space:]]+merge-base[[:space:]]+--is-ancestor.*master'; then
    err "R283" "release.yml missing origin/master ancestry check (git merge-base --is-ancestor ... master)"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE 'fetch-depth:[[:space:]]*0'; then
    err "R283" "release.yml must checkout with fetch-depth: 0 so master ancestry check is not defeated by shallow history"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE 'gh[[:space:]]+api.*actions/workflows/ci\.yml/runs' \
    && ! printf '%s\n' "$rel_active" | grep -qE 'gh[[:space:]]+api.*check-runs'; then
    err "R283" "release.yml missing GitHub API clean-room CI/gate provenance query"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE 'gh[[:space:]]+api.*/(jobs|check-runs)'; then
    err "R283" "release.yml must verify the 'gate' job/check-run concluded success"
  fi
  # Feature Matrix is asked in a step of its own in the job `provenance`: exactly these lines, then the next
  # step or job. One command has nothing around it that could lose its exit code, and one more key (`if:`,
  # `continue-on-error:`) or a continued line is no longer the same step.
  local want="" body=""
  want="$(matrix_step)"
  # Anything at the level of a job ends the job before it, also `"name":` and `name: # comment`.
  body="$(printf '%s\n' "$rel_active" | awk '/^[^[:space:]]/ {jobs = ($1 == "jobs:"); on = 0}
    /^  [^[:space:]#]/ {on = (jobs && $0 ~ /^  provenance:[[:space:]]*$/)} on && NF')"
  if [[ "$body" != *$'\n'"$want"$'\n      - '* && "$body" != *$'\n'"$want" ]]; then
    err "R283" "the job provenance of release.yml must hold this step, unchanged: ${want}"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE '["'\'']gate["'\'']'; then
    err "R283" "release.yml provenance check does not assert the 'gate' check/job name"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE 'conclusion.*success|!= "success"'; then
    err "R283" "release.yml provenance check does not assert conclusion == success"
  fi

  # Ensure the release-creating job depends on provenance (has `needs:`) and has NO `if: always()`.
  if printf '%s\n' "$rel_active" | grep -qE '^[[:space:]]*if:.*always\(\)'; then
    err "R283" "release.yml uses always() condition (may create release on failed provenance)"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE '^[[:space:]]*needs:[[:space:]]*\[?[[:space:]]*provenance'; then
    err "R283" "release.yml release job must declare needs: [provenance]"
  fi

  # ── DP-5: Full GitHub Release marked --latest for stable vX.Y.Z, reject nightly*/build-* ──
  if printf '%s\n' "$rel_active" | grep -qE '^[[:space:]]*prerelease:[[:space:]]*(true)?[[:space:]]*$'; then
    err "DP-5" "release.yml declares a prerelease job or prerelease: true directive"
  fi
  if ! (printf '%s\n' "$rel_active" | grep -qE 'nightly' && printf '%s\n' "$rel_active" | grep -qE 'build-'); then
    err "DP-5" "release.yml must explicitly reject nightly* and build-* tags"
  fi

  # Inspect every logical `gh release create` invocation in release.yml.
  local create_cmds=""
  create_cmds="$(printf '%s\n' "$rel_joined" | grep -E 'gh[[:space:]]+release[[:space:]]+create' || true)"
  if [ -z "$create_cmds" ]; then
    err "DP-5" "release.yml contains no 'gh release create' command"
  else
    local stable_latest_count=0
    local bad_prerelease=0
    local missing_verify_tag=0
    local cmd=""
    while IFS= read -r cmd; do
      [ -n "$cmd" ] || continue
      if ! printf '%s\n' "$cmd" | grep -qE -- '--verify-tag([^[:alnum:]_-]|$)'; then
        missing_verify_tag=1
      fi
      if printf '%s\n' "$cmd" | grep -qE -- '(^|[[:space:]])(--prerelease|-p)([^[:alnum:]_-]|$)'; then
        # Any prerelease invocation MUST explicitly pass --latest=false and NEVER --latest.
        if ! printf '%s\n' "$cmd" | grep -qE -- '--latest=false([^[:alnum:]_-]|$)'; then
          bad_prerelease=1
        fi
        if printf '%s\n' "$cmd" | grep -qE -- '--latest([[:space:]]|$)'; then
          bad_prerelease=1
        fi
      else
        # Stable release invocation MUST explicitly pass --latest (and not --latest=false).
        if printf '%s\n' "$cmd" | grep -qE -- '--latest([[:space:]]|$)' \
          && ! printf '%s\n' "$cmd" | grep -qE -- '--latest=false'; then
          stable_latest_count=$((stable_latest_count + 1))
        fi
      fi
    done <<< "$create_cmds"

    if [ "$missing_verify_tag" -ne 0 ]; then
      err "DP-5" "every 'gh release create' in release.yml must pass --verify-tag"
    fi
    if [ "$stable_latest_count" -lt 1 ]; then
      err "DP-5" "release.yml must have a stable 'gh release create ... --latest' path without --prerelease"
    fi
    if [ "$bad_prerelease" -ne 0 ]; then
      err "DP-5" "prerelease 'gh release create' in release.yml must pass --latest=false (never --latest)"
    fi
    # If --prerelease appears at all, release.yml must gate it strictly on -rc./-alpha/-beta tags.
    if printf '%s\n' "$create_cmds" | grep -qE -- '(^|[[:space:]])(--prerelease|-p)([^[:alnum:]_-]|$)'; then
      if ! printf '%s\n' "$rel_active" | grep -qE 'rc\\\.|alpha|beta'; then
        err "DP-5" "release.yml uses --prerelease without gating it on -rc./-alpha/-beta tag pattern"
      fi
    fi
  fi

  # ── Runner policy: ZERO GitHub-hosted runners in release.yml; self-hosted + clean-room required ──
  local runs_on_lines=""
  runs_on_lines="$(printf '%s\n' "$rel_active" | grep -E '^[[:space:]]*runs-on:' || true)"
  if [ -z "$runs_on_lines" ]; then
    err "RUNNER" "release.yml has 0 runs-on declarations (anti-vacuity)"
  else
    local line=""
    while IFS= read -r line; do
      [ -n "$line" ] || continue
      if printf '%s\n' "$line" | grep -qE '(ubuntu-|macos-|windows-)'; then
        err "RUNNER" "release.yml uses GitHub-hosted runner: ${line}"
      fi
      if ! (printf '%s\n' "$line" | grep -q 'self-hosted' && printf '%s\n' "$line" | grep -q 'clean-room'); then
        err "RUNNER" "release.yml job must run on [self-hosted, clean-room, ...]: ${line}"
      fi
    done <<< "$runs_on_lines"
  fi
  if printf '%s\n' "$rel_active" | grep -qE '(ubuntu-|macos-|windows-)'; then
    err "RUNNER" "release.yml references GitHub-hosted runner label (ubuntu-/macos-/windows-)"
  fi

  # ── Fail-closed: zero continue-on-error or || true / || : / || echo swallowing errors ──
  if printf '%s\n' "$rel_active" | grep -qE 'continue-on-error'; then
    err "FAIL-CLOSED" "release.yml contains forbidden continue-on-error"
  fi
  if printf '%s\n' "$rel_active" | grep -qE '\|\|[[:space:]]*(true|:|echo([^[:alnum:]_-]|$))'; then
    err "FAIL-CLOSED" "release.yml swallows command errors with || true / || : / || echo"
  fi
  if ! printf '%s\n' "$rel_active" | grep -qE 'set -euo pipefail'; then
    err "FAIL-CLOSED" "release.yml scripts must enforce 'set -euo pipefail'"
  fi

  # ── CI wiring: ci.yml must run lint-dp1-dp5-release.sh (--self-test + live) on self-hosted runner inside gate ──
  if [ -f "$ci" ]; then
    local ci_active=""
    ci_active="$(strip_comments "$ci")"
    local lint_job=""
    lint_job="$(extract_ci_job_block "$ci" "dp1-dp5-release-lint")"
    if [ -z "$lint_job" ]; then
      err "CI-WIRE" "ci.yml missing 'dp1-dp5-release-lint' job"
    else
      local lint_job_active=""
      lint_job_active="$(printf '%s\n' "$lint_job" | sed -E '/^[[:space:]]*#/d')"
      if printf '%s\n' "$lint_job_active" | grep -qE '(ubuntu-|macos-|windows-)'; then
        err "CI-WIRE" "ci.yml dp1-dp5-release-lint job must NOT use GitHub-hosted runners"
      fi
      if ! (printf '%s\n' "$lint_job_active" | grep -q 'self-hosted' && printf '%s\n' "$lint_job_active" | grep -q 'clean-room'); then
        err "CI-WIRE" "ci.yml dp1-dp5-release-lint job must run on [self-hosted, clean-room]"
      fi
      if ! printf '%s\n' "$lint_job_active" | grep -qF 'scripts/lint-dp1-dp5-release.sh --self-test'; then
        err "CI-WIRE" "ci.yml dp1-dp5-release-lint must run scripts/lint-dp1-dp5-release.sh --self-test"
      fi
      if ! printf '%s\n' "$lint_job_active" | grep -qE 'scripts/lint-dp1-dp5-release\.sh([[:space:]]*$|[[:space:]]*&&)'; then
        err "CI-WIRE" "ci.yml dp1-dp5-release-lint must run scripts/lint-dp1-dp5-release.sh against the repo"
      fi
      if printf '%s\n' "$lint_job_active" | grep -qE 'continue-on-error'; then
        err "CI-WIRE" "ci.yml dp1-dp5-release-lint must not use continue-on-error"
      fi
    fi

    local gate_job=""
    gate_job="$(extract_ci_job_block "$ci" "gate")"
    if ! printf '%s\n' "$gate_job" | grep -qE '^[[:space:]]*needs:.*dp1-dp5-release-lint'; then
      err "CI-WIRE" "ci.yml gate job needs: must include dp1-dp5-release-lint"
    fi
    if ! printf '%s\n' "$ci_active" | grep -qF 'dp1-dp5-release-lint:${{ needs.dp1-dp5-release-lint.result }}'; then
      err "CI-WIRE" "ci.yml gate job result loop must check dp1-dp5-release-lint result"
    fi
  else
    err "ANTI-VACUITY" "missing ${ci}"
  fi

  return "$fail"
}

write_clean_fixture() {
  local dir="$1"
  mkdir -p "${dir}/.github/workflows"

  cat <<'EOF' > "${dir}/.github/workflows/release.yml"
name: Release
on:
  push:
    tags: ['v*']
  workflow_dispatch:
    inputs:
      tag:
        required: true
        type: string
permissions:
  contents: read
jobs:
  provenance:
    runs-on: [self-hosted, clean-room, release]
    timeout-minutes: 10
    permissions:
      contents: read
      checks: read
      actions: read
    outputs:
      tag: ${{ steps.validate.outputs.tag }}
      is_prerelease: ${{ steps.validate.outputs.is_prerelease }}
    steps:
      - name: Validate tag shape
        id: validate_tag
        env:
          RAW_TAG: ${{ github.event.inputs.tag || github.ref_name }}
        run: |
          set -euo pipefail
          TAG="$RAW_TAG"
          case "$TAG" in
            nightly|nightly*|build-*) exit 1 ;;
          esac
          IS_PRERELEASE="false"
          if [[ "$TAG" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then
            IS_PRERELEASE="false"
          elif [[ "$TAG" =~ ^v([0-9]+\.[0-9]+\.[0-9]+-(rc\.[0-9]+|alpha([.-][0-9A-Za-z]+)*|beta([.-][0-9A-Za-z]+)*))$ ]]; then
            IS_PRERELEASE="true"
          else
            exit 1
          fi
          { echo "tag=$TAG"; echo "is_prerelease=$IS_PRERELEASE"; } >> "$GITHUB_OUTPUT"
      - name: Feature Matrix is green on this commit
        env:
          GH_TOKEN: ${{ github.token }}
          TAG_SHA: ${{ steps.validate.outputs.sha }}
        shell: bash
        run: bash scripts/matrix-verdict.sh "$TAG_SHA"
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683
        with:
          ref: refs/tags/${{ steps.validate_tag.outputs.tag }}
          fetch-depth: 0
      - name: Verify provenance
        id: validate
        env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          TAG: ${{ steps.validate_tag.outputs.tag }}
          IS_PRERELEASE: ${{ steps.validate_tag.outputs.is_prerelease }}
        run: |
          set -euo pipefail
          TAG_SHA=$(git rev-parse HEAD)
          git fetch --no-tags origin refs/heads/master:refs/remotes/origin/master
          git merge-base --is-ancestor "$TAG_SHA" refs/remotes/origin/master
          CI_RUN=$(gh api --paginate "repos/${GITHUB_REPOSITORY}/actions/workflows/ci.yml/runs?head_sha=${TAG_SHA}&branch=master&per_page=100" | jq -rs '[.[].workflow_runs[] | select(.status == "completed")] | last')
          CI_CONCLUSION=$(printf '%s\n' "$CI_RUN" | jq -r '.conclusion // "missing"')
          [ "$CI_CONCLUSION" = "success" ] || exit 1
          RUN_ID=$(printf '%s\n' "$CI_RUN" | jq -r '.id')
          GATE_CONCLUSION=$(gh api --paginate "repos/${GITHUB_REPOSITORY}/actions/runs/${RUN_ID}/jobs?per_page=100" | jq -rs '[.[].jobs[] | select(.name == "gate" and .status == "completed")] | last | .conclusion // "missing"')
          if [ "$GATE_CONCLUSION" != "success" ]; then exit 1; fi
          { echo "tag=$TAG"; echo "is_prerelease=$IS_PRERELEASE"; } >> "$GITHUB_OUTPUT"

  create-release:
    needs: [provenance]
    runs-on: [self-hosted, clean-room, release]
    timeout-minutes: 10
    permissions:
      contents: write
      actions: write
    steps:
      - name: Create GitHub Release
        env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          TAG: ${{ needs.provenance.outputs.tag }}
          IS_PRERELEASE: ${{ needs.provenance.outputs.is_prerelease }}
        run: |
          set -euo pipefail
          if [ "$IS_PRERELEASE" = "true" ]; then
            gh release create "$TAG" --prerelease --latest=false --verify-tag --title "pmat ${TAG#v}" --generate-notes
          else
            gh release create "$TAG" --latest --verify-tag --title "pmat ${TAG#v}" --generate-notes
          fi
EOF

  cat <<'EOF' > "${dir}/.github/workflows/ci.yml"
name: CI
on:
  push:
    branches: [master]
jobs:
  dp1-dp5-release-lint:
    runs-on: [self-hosted, clean-room]
    steps:
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683
      - run: bash scripts/lint-dp1-dp5-release.sh --self-test
      - run: bash scripts/lint-dp1-dp5-release.sh
  gate:
    needs: [dp1-dp5-release-lint]
    runs-on: [self-hosted, clean-room]
    steps:
      - run: |
          for j in "dp1-dp5-release-lint:${{ needs.dp1-dp5-release-lint.result }}"; do
            [ "${j#*:}" = "success" ] || exit 1
          done
EOF
}

run_self_test() {
  local tmp=""
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '${tmp}'" EXIT

  local fail=0

  expect_green() {
    local label="$1"
    local dir="$2"
    if check_repo "$dir" >/dev/null 2>&1; then
      printf 'self-test GREEN: %s\n' "$label"
    else
      printf 'self-test ERROR (expected GREEN, got RED): %s\n' "$label" >&2
      check_repo "$dir" >&2 || true
      fail=1
    fi
  }

  expect_red() {
    local label="$1"
    local dir="$2"
    if check_repo "$dir" >/dev/null 2>&1; then
      printf 'self-test ERROR (expected RED, got GREEN): %s\n' "$label" >&2
      fail=1
    else
      printf 'self-test RED:   %s\n' "$label"
    fi
  }

  # 1. Clean baseline fixture must be GREEN.
  write_clean_fixture "${tmp}/clean"
  expect_green "clean DP-1/DP-5 fixture passes" "${tmp}/clean"

  # 2. Anti-vacuity: empty workflows directory must be RED.
  mkdir -p "${tmp}/empty/.github/workflows"
  expect_red "anti-vacuity: 0 workflow files refused" "${tmp}/empty"

  # 3. Anti-vacuity: missing release.yml must be RED.
  write_clean_fixture "${tmp}/no-release"
  rm -f "${tmp}/no-release/.github/workflows/release.yml"
  expect_red "anti-vacuity: missing release.yml refused" "${tmp}/no-release"

  # 4. R297/R298a: nightly.yml present must be RED.
  write_clean_fixture "${tmp}/nightly-file"
  printf 'name: Nightly\non:\n  schedule:\n    - cron: "0 4 * * *"\n' > "${tmp}/nightly-file/.github/workflows/nightly.yml"
  expect_red "R297/R298a: .github/workflows/nightly.yml refused" "${tmp}/nightly-file"

  # 5. R297/R298a: another workflow publishing build-* release must be RED.
  write_clean_fixture "${tmp}/build-rel"
  printf 'name: Snap\non: workflow_dispatch\njobs:\n  snap:\n    runs-on: [self-hosted, clean-room]\n    steps:\n      - run: gh release create build-123\n' > "${tmp}/build-rel/.github/workflows/snap.yml"
  expect_red "R297/R298a: workflow publishing build-* release refused" "${tmp}/build-rel"

  # 6. ONE-LINE REVERT FALSIFIER (DP-1/R311a): adding `cargo test` to release.yml turns RED.
  write_clean_fixture "${tmp}/revert-cargo-test"
  printf '      - run: cargo test --locked\n' >> "${tmp}/revert-cargo-test/.github/workflows/release.yml"
  expect_red "one-line revert falsifier (DP-1): adding 'cargo test' to release.yml refused" "${tmp}/revert-cargo-test"

  # 7. DP-1/R311a: adding `cargo clippy` or `cargo package` or `unified-gate.yml` turns RED.
  write_clean_fixture "${tmp}/revert-cargo-clippy"
  printf '      - run: cargo clippy -- -D warnings\n' >> "${tmp}/revert-cargo-clippy/.github/workflows/release.yml"
  expect_red "DP-1: adding 'cargo clippy' to release.yml refused" "${tmp}/revert-cargo-clippy"

  write_clean_fixture "${tmp}/revert-unified-gate"
  printf '  old-gate:\n    uses: paiml/.github/.github/workflows/unified-gate.yml@main\n' >> "${tmp}/revert-unified-gate/.github/workflows/release.yml"
  expect_red "DP-1: re-adding unified-gate.yml at tag time refused" "${tmp}/revert-unified-gate"

  # 8. ONE-LINE REVERT FALSIFIER (DP-5): replacing --latest with --prerelease unconditionally turns RED.
  write_clean_fixture "${tmp}/revert-prerelease"
  sed -i 's/gh release create "\$TAG" --latest --verify-tag/gh release create "$TAG" --prerelease --verify-tag/' "${tmp}/revert-prerelease/.github/workflows/release.yml"
  expect_red "one-line revert falsifier (DP-5): unconditional --prerelease refused" "${tmp}/revert-prerelease"

  # 9. R283: removing origin/master ancestry check turns RED.
  write_clean_fixture "${tmp}/no-ancestry"
  sed -i '/git merge-base --is-ancestor/d' "${tmp}/no-ancestry/.github/workflows/release.yml"
  expect_red "R283: removing origin/master ancestry check refused" "${tmp}/no-ancestry"

  # 10. R283: removing CI gate provenance check turns RED.
  write_clean_fixture "${tmp}/no-gate-api"
  sed -i '/actions\/workflows\/ci\.yml\/runs/d; /actions\/runs\/.*\/jobs/d' "${tmp}/no-gate-api/.github/workflows/release.yml"
  expect_red "R283: removing clean-room CI gate provenance query refused" "${tmp}/no-gate-api"

  # 10b. R283: a release.yml that does not ask for the matrix, or can go on after a refusal, turns RED.
  # Each edit works on the step: dropped, skipped, tolerated, wrapped, continued, another shell, another job.
  local how
  for how in '/matrix-verdict\.sh/d' \
    's/^\( *\)shell: bash$/&\n\1if: false/' \
    's/^\( *\)shell: bash$/&\n\1continue-on-error: ${{ true }}/' \
    's/run: bash scripts.matrix-verdict/run: true || bash scripts\/matrix-verdict/' \
    's/^.*matrix-verdict.*$/&\n          || true/' \
    's/^\( *\)shell: bash$/\1shell: bash -c "bash {0}; true"/' \
    's/^      - name: Feature Matrix is green.*$/  nobody-needs-this:\n    steps:\n&/' \
    's/^      - name: Feature Matrix is green.*$/  nobody-needs-this: # side job\n    steps:\n&/' \
    's/^      - name: Feature Matrix is green.*$/  "nobody-needs-this":\n    steps:\n&/' \
    's/^      - name: Feature Matrix is green.*$/defaults:\n  provenance2:\n&/'; do
    write_clean_fixture "${tmp}/matrix-ignored"
    sed -i "$how" "${tmp}/matrix-ignored/.github/workflows/release.yml"
    expect_red "R283: Feature Matrix step changed by: $how" "${tmp}/matrix-ignored"
  done

  # 11. Runner policy: GitHub-hosted runner ubuntu-24.04 in release.yml turns RED.
  write_clean_fixture "${tmp}/hosted-runner"
  sed -i 's/runs-on: \[self-hosted, clean-room, release\]/runs-on: ubuntu-24.04/' "${tmp}/hosted-runner/.github/workflows/release.yml"
  expect_red "runner policy: ubuntu-24.04 in release.yml refused" "${tmp}/hosted-runner"

  # 12. Fail-closed: continue-on-error or || true in release.yml turns RED.
  write_clean_fixture "${tmp}/coe"
  printf '        continue-on-error: true\n' >> "${tmp}/coe/.github/workflows/release.yml"
  expect_red "fail-closed: continue-on-error in release.yml refused" "${tmp}/coe"

  write_clean_fixture "${tmp}/or-true"
  printf '          echo ok || true\n' >> "${tmp}/or-true/.github/workflows/release.yml"
  expect_red "fail-closed: '|| true' in release.yml refused" "${tmp}/or-true"

  # 13. CI wiring: removing dp1-dp5-release-lint from ci.yml turns RED.
  write_clean_fixture "${tmp}/no-ci-wire"
  sed -i '/dp1-dp5-release-lint/d' "${tmp}/no-ci-wire/.github/workflows/ci.yml"
  expect_red "CI wiring: removing dp1-dp5-release-lint from ci.yml refused" "${tmp}/no-ci-wire"

  # 14. CI wiring runner policy: putting dp1-dp5-release-lint on ubuntu-24.04 turns RED.
  write_clean_fixture "${tmp}/ci-hosted"
  sed -i 's/runs-on: \[self-hosted, clean-room\]/runs-on: ubuntu-24.04/' "${tmp}/ci-hosted/.github/workflows/ci.yml"
  expect_red "CI wiring: ubuntu-24.04 on dp1-dp5-release-lint refused" "${tmp}/ci-hosted"

  if [ "$fail" -ne 0 ]; then
    printf 'lint-dp1-dp5-release.sh: --self-test FAILED\n' >&2
    return 1
  fi
  printf 'lint-dp1-dp5-release.sh: all 26 self-test arms PASSED\n'
  return 0
}

main() {
  local mode="check"
  local root="$DEFAULT_ROOT"

  while [ "$#" -gt 0 ]; do
    case "$1" in
      --self-test)
        mode="self-test"
        shift
        ;;
      --root)
        if [ "$#" -lt 2 ] || [ -z "$2" ]; then
          printf 'Usage: %s [--root DIR | --self-test]\n' "$0" >&2
          exit 2
        fi
        root="$2"
        shift 2
        ;;
      -h|--help)
        printf 'Usage: %s [--root DIR | --self-test]\n' "$0"
        exit 0
        ;;
      *)
        printf 'Unknown argument: %s\nUsage: %s [--root DIR | --self-test]\n' "$1" "$0" >&2
        exit 2
        ;;
    esac
  done

  if [ "$mode" = "self-test" ]; then
    run_self_test
    return $?
  fi

  if check_repo "$root"; then
    printf 'PASS: DP-1/DP-5 release policy verified for %s\n' "$root"
    return 0
  else
    printf 'FAIL: DP-1/DP-5 release policy breached in %s\n' "$root" >&2
    return 1
  fi
}

main "$@"
