#!/usr/bin/env bash
# release-ready.sh: every check that must be green before a version is tagged, on exactly one commit.
#
#   make release-ready      the newest commit of master, checked out here
#   scripts/release-ready.sh --self-test
#
# One line per check. All checks run, so one call names everything that is missing. The last line is
# "READY <commit>" with exit 0 only if every check ran and passed; otherwise "NOT READY" with exit 1.
# It changes nothing: it does not tag, push or publish. It prints the commands that do.
set -uo pipefail

SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
REPO=${GH_REPO:-paiml/paiml-mcp-agent-toolkit}
# In a git hook these name another repository than the one of this script.
# shellcheck disable=SC2046 # a list of names
unset $(git rev-parse --local-env-vars)
missing=()
ok() { echo "ok       $1"; }
no() { echo "MISSING  $1"; missing+=("${1%%:*}"); }

section() { # section VERSION: the changelog entry of one version, without its heading
  awk -v start="## [$1] - " 'index($0, start) == 1 {on = 1; next} on && /^## \[/ {exit} on' CHANGELOG.md
}

check_commit() {
  [ -z "$(git status --porcelain)" ] || { no "commit: the working tree is not clean"; return; }
  # Without tags: `nightly` moves every day, and an older copy of it here would make the fetch fail.
  git fetch -q --no-tags origin master || { no "commit: origin could not be read"; return; }
  [ "$sha" = "$(git rev-parse origin/master)" ] || { no "commit: this is not the newest commit of master"; return; }
  ok "commit: $sha is the newest commit of master"
}

check_version() {
  local code tag
  tag=$(git ls-remote origin "refs/tags/v$version") || { no "version: the tags of origin could not be read"; return; }
  [ -z "$tag" ] && ! git rev-parse -q --verify "refs/tags/v$version" >/dev/null || { no "version: v$version is already tagged"; return; }
  grep -qx "version = \"$version\"" <<<"$(grep -A 1 -x 'name = "pmat"' Cargo.lock)" || { no "version: Cargo.lock does not say $version"; return; }
  code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 20 -A "release-ready" "https://crates.io/api/v1/crates/pmat/$version")
  case $code in
    404) ok "version: $version is new" ;;
    200) no "version: $version is already on crates.io" ;;
    *) no "version: crates.io could not be read (HTTP $code)" ;;
  esac
}

check_changelog() {
  [ -n "$(section "$version" | tr -d '[:space:]')" ] || { no "changelog: no entry '## [$version] - DATE' with text"; return; }
  [ -z "$(awk '/^## \[Unreleased\]/ {on = 1; next} on && /^## \[/ {exit} on' CHANGELOG.md | tr -d '[:space:]')" ] \
    || { no "changelog: [Unreleased] still holds entries that belong to $version"; return; }
  ok "changelog: entry for $version"
}

# Every run a push started on this commit must have succeeded, and these three must be among them.
check_ci() {
  local runs name bad
  runs=$(gh api "repos/$REPO/actions/runs?head_sha=$sha&event=push&per_page=100" \
    --jq '.workflow_runs | group_by(.name) | map(max_by(.run_started_at)) | .[] | "\(.name)\t\(.conclusion // .status)"') \
    || { no "ci: GitHub could not be read"; return; }
  for name in "CI" "Quality Gate" "docs.rs"; do
    grep -q "^$name"$'\t' <<<"$runs" || no "ci: $name never ran on this commit"
  done
  bad=$(awk -F'\t' 'NF && $2 != "success" {printf "%s%s is %s", (n++ ? ", " : ""), $1, $2}' <<<"$runs")
  if [ -n "$bad" ]; then no "ci: $bad"; elif [ -n "$runs" ]; then ok "ci: $(wc -l <<<"$runs") workflows are green"; fi
}

# The nightly mutation run judges the changes of the day. Its newest finished run on master must be green, and
# not older than two days: a schedule that stopped would otherwise stay green for ever.
check_mutants() {
  local last verdict when age
  last=$(gh api "repos/$REPO/actions/workflows/mutation-diff.yml/runs?branch=master&event=schedule&status=completed&per_page=1" \
    --jq '.workflow_runs[0] | "\(.conclusion) \(.created_at) \(.head_sha[0:8])"') || { no "mutants: GitHub could not be read"; return; }
  read -r verdict when _ <<<"$last"
  [ "$verdict" = success ] && [ -n "$when" ] || { no "mutants: the newest nightly run says '$last'"; return; }
  age=$((($(date +%s) - $(date -d "$when" +%s)) / 3600)) || { no "mutants: no date in '$last'"; return; }
  [ "$age" -lt 48 ] || { no "mutants: the newest nightly run is $age hours old"; return; }
  ok "mutants: the newest nightly run is green ($last)"
}

check_script() { # check_script NAME COMMAND...: a check that is a script of its own
  local name=$1 out; shift
  if out=$("$@" 2>&1); then ok "$name: $(tail -n 1 <<<"$out")"
  else no "$name: $(tail -n 1 <<<"$out")"; [ "$(wc -l <<<"$out")" = 1 ] || tail -n 15 <<<"$out" | sed 's/^/           /'; fi
}

main() {
  cd "${RELEASE_READY_ROOT:-$(dirname "$SELF")/..}" || exit 2
  sha=$(git rev-parse HEAD) && version=$(awk -F'"' '/^version *=/ {print $2; exit}' Cargo.toml) && [ -n "$version" ] || exit 2
  echo "pmat $version at $sha"
  check_commit; check_version; check_changelog; check_ci; check_mutants
  check_script matrix bash scripts/matrix-verdict.sh "$sha"
  # The slow ones last, and only once the rest is there: they take most of an hour.
  if [ ${#missing[@]} -gt 0 ]; then no "suite: not run, because of the above"; no "clean room: not run, because of the above"
  else
    check_script suite bash scripts/tests-dont-write-control.sh
    check_script "clean room" bash scripts/clean-room-install.sh "$sha"
  fi
  if [ ${#missing[@]} -gt 0 ]; then
    echo "NOT READY: $(printf '%s\n' "${missing[@]}" | sort -u | paste -sd, | sed 's/,/, /g')"; return 1
  fi
  cat <<NEXT
Next:
  git tag -a v$version -m "pmat $version" $sha && git push origin v$version
  make publish-from-tag TAG=v$version       # after release.yml is green
  make release-check && make dogfood-published VERSION=$version
READY $sha
NEXT
}

# A small project with stand-ins for gh, curl and the three scripts. Each case breaks one thing.
self_test() {
  local dir bad=0 n=0 s
  dir=$(mktemp -d)
  # shellcheck disable=SC2064
  trap "rm -rf -- '$dir'" EXIT
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@example.invalid GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@example.invalid
  mkdir -p "$dir/bin" "$dir/good/scripts"
  # shellcheck disable=SC2016 # the stand-ins read their variables when they run
  printf '#!/usr/bin/env bash\n[ -z "${GH_BAD:-}" ] || exit 1\n[[ "$*" != *mutation-diff* ]] || { echo "${MUTANTS-success $(date -u +%%FT%%TZ) abc}"; exit; }\nprintf "%%b" "${RUNS-CI\\tsuccess\\nQuality Gate\\tsuccess\\ndocs.rs\\tsuccess\\n}"\n' >"$dir/bin/gh"
  # shellcheck disable=SC2016
  printf '#!/usr/bin/env bash\nprintf "%%s" "${HTTP:-404}"\n' >"$dir/bin/curl"
  chmod +x "$dir/bin/gh" "$dir/bin/curl"
  for s in matrix-verdict tests-dont-write-control clean-room-install; do
    # shellcheck disable=SC2016
    printf '#!/usr/bin/env bash\necho "%s said so"; [ "${RED:-}" != %s ]\n' "$s" "$s" >"$dir/good/scripts/$s.sh"
  done
  printf '[package]\nname = "pmat"\nversion = "1.2.3"\n' >"$dir/good/Cargo.toml"
  printf '[[package]]\nname = "pmat"\nversion = "1.2.3"\n' >"$dir/good/Cargo.lock"
  printf '# Changelog\n\n## [Unreleased]\n\n## [1.2.3] - 2026-01-01\n\n- text\n\n## [1.2.2] - 2025-01-01\n\n- old\n' >"$dir/good/CHANGELOG.md"
  (cd "$dir/good" && git init -q -b master . && git add -A && git commit -qm one && git clone -q --bare . "$dir/origin.good" && git remote add origin "$dir/origin.git")
  t() { # NAME WANTED-NAME-OF-THE-MISSING-CHECK("" = ready) CHANGE-IN-THE-PROJECT [VARIABLE=VALUE...]
    local name=$1 want=$2 change=$3 out rc=0 last; shift 3; n=$((n + 1))
    rm -rf -- "$dir/case" "$dir/origin.git"; cp -r "$dir/good" "$dir/case"; cp -r "$dir/origin.good" "$dir/origin.git"
    (cd "$dir/case" && eval "$change") >/dev/null 2>&1
    out=$(env "$@" RELEASE_READY_ROOT="$dir/case" PATH="$dir/bin:$PATH" bash "$SELF" 2>&1) || rc=$?
    last=$(tail -n 1 <<<"$out")
    if [ -z "$want" ] && [ "$rc" = 0 ] && [[ $last = "READY "* ]]; then echo "ok   $name"
    elif [ -n "$want" ] && [ "$rc" = 1 ] && [[ $last = "NOT READY: "* ]] && [[ ", ${last#NOT READY: }," = *", $want,"* ]] \
      && ! grep -q '^READY' <<<"$out"; then echo "ok   $name"
    else echo "FAIL $name: exit $rc, wanted '${want:-READY}'"; echo "$out" | sed 's/^/     /'; bad=1; fi
  }
  local commit='git add -A && git commit -qm two && git push -q origin master'
  t "everything green is ready" "" true
  t "the variables of a git hook are ignored" "" true GIT_DIR=/nowhere
  t "a changed file" commit "echo x >>Cargo.toml"
  t "a commit that is not on master yet" commit "git commit -q --allow-empty -m two"
  t "a version that is tagged here" version "git tag v1.2.3"
  t "a version that is tagged on origin only" version "git push -q origin HEAD:refs/tags/v1.2.3"
  t "an older copy of a tag that moves is no obstacle" "" "git push -q origin HEAD:refs/tags/nightly && git tag nightly \$(git commit-tree HEAD^{tree} -m old)"
  t "an origin that cannot be read" commit "git remote set-url origin /nowhere"
  t "a lock file of another version" version "sed -i s/1.2.3/1.2.2/ Cargo.lock; $commit"
  t "a version that is published" version true HTTP=200
  t "a registry that does not answer" version true HTTP=000
  t "a version without a changelog entry" changelog "sed -i 's/\[1.2.3\]/[1.2.4]/' CHANGELOG.md; $commit"
  t "entries left under Unreleased" changelog "sed -i 's/^## .Unreleased.\$/&\n\n- left/' CHANGELOG.md; $commit"
  t "a red workflow" ci true 'RUNS=CI\tfailure\nQuality Gate\tsuccess\ndocs.rs\tsuccess\n'
  t "a workflow that is still running" ci true 'RUNS=CI\tin_progress\nQuality Gate\tsuccess\ndocs.rs\tsuccess\n'
  t "a workflow that never ran" ci true 'RUNS=CI\tsuccess\ndocs.rs\tsuccess\n'
  t "no workflow at all" ci true RUNS=
  t "GitHub does not answer" ci true GH_BAD=1
  t "a red mutation run" mutants true "MUTANTS=failure $(date -u +%FT%TZ) abc"
  t "a mutation run of last week" mutants true "MUTANTS=success $(date -u -d '-7 days' +%FT%TZ) abc"
  t "a mutation run without a date" mutants true "MUTANTS=success"
  t "no mutation run" mutants true MUTANTS=
  t "a matrix that is not green" matrix true RED=matrix-verdict
  t "a slow check that did not run is missing too" "clean room" true RED=matrix-verdict
  t "a suite that writes into the tree" suite true RED=tests-dont-write-control
  t "a package that does not install" "clean room" true RED=clean-room-install
  [ "$bad" = 0 ] && echo "release-ready: $n cases ok"
  return "$bad"
}

case "${1:-}" in
  --self-test) self_test ;;
  "") main ;;
  *) echo "usage: $0 [--self-test]" >&2; exit 2 ;;
esac
