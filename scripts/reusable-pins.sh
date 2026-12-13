#!/usr/bin/env bash
# Every reusable workflow this repo calls is pinned at exactly one ref.
#
#   exit 0  every reusable workflow is referenced at exactly one ref
#   exit 1  a workflow is pinned at two refs, or no `uses:` reference was found
#   exit 2  the committed tree could not be read at all
#
# The references are read from the COMMITTED tree (`git grep ... HEAD`), not from
# the work tree. On a reused runner the work tree can be stale or half-populated;
# the old `grep .github/workflows/*.yml | ... | sort` pipeline then died under
# `bash -e -o pipefail` with exit 1 and no output before diagnostics could run.
#
# usage: scripts/reusable-pins.sh [repo-dir]
set -uo pipefail

repo="${1:-.}"
[ -d "$repo" ] || { echo "::error::cannot enter $repo"; exit 2; }

raw=$(mktemp)
refs_file=$(mktemp)
trap 'rm -f "${raw:-}" "${refs_file:-}"' EXIT

diagnose() {
  echo "  HEAD=$(git -C "$repo" rev-parse HEAD 2>&1) GITHUB_SHA=${GITHUB_SHA:-unset}"
  echo "  workflow files in HEAD:"
  git -C "$repo" ls-tree --name-only HEAD .github/workflows/ 2>&1 | head -n 40 | sed 's/^/    /' || true
  echo "  work tree .github/workflows:"
  ls "$repo/.github/workflows" 2>&1 | head -n 40 | sed 's/^/    /' || true
  echo "  git status (first 10):"
  git -C "$repo" status --short 2>&1 | head -n 10 | sed 's/^/    /' || true
}

grc=0
git -C "$repo" grep -hoE -e "^[[:space:]]*uses:[[:space:]]*['\"]?[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/\.github/workflows/[A-Za-z0-9_.-]+\.ya?ml@[A-Za-z0-9_./-]+" \
  HEAD -- ':(glob).github/workflows/*.yml' ':(glob).github/workflows/*.yaml' > "$raw" || grc=$?

# git grep: 0 = matched, 1 = no match, anything else = it failed.
if [ "$grc" -gt 1 ]; then
  echo "::error::git grep over HEAD failed with exit $grc; the committed tree is unreadable"
  diagnose
  exit 2
fi

sed -E "s/^[[:space:]]*uses:[[:space:]]*['\"]?//" "$raw" | sort -u > "$refs_file"
total=$(wc -l < "$refs_file")

# Under-discovery is a finding, not a pass. If the pattern stops matching (a
# renamed directory, a reformatted `uses:` line) this must say so rather than
# certify a tree it never looked at.
if [ "$total" -lt 1 ]; then
  echo "::error::no reusable-workflow 'uses:' reference matched in .github/workflows/ of HEAD; this check is measuring nothing"
  diagnose
  exit 1
fi
echo "$total distinct reusable-workflow reference(s) found:"
sed 's/^/  /' "$refs_file"

rc=0
while read -r path; do
  n=$(awk -F@ -v p="$path" '$1 == p { c++ } END { print c + 0 }' "$refs_file")
  if [ "$n" -gt 1 ]; then
    echo "::error::${path} is referenced at ${n} different refs by this repo's workflows:"
    awk -F@ -v p="$path" '$1 == p { print "    " $0 }' "$refs_file"
    echo "    Pin every consumer to the same ref, in one commit. A stale ref freezes that consumer's GATES, not just its behaviour."
    rc=1
  fi
done < <(sed -E 's|@[A-Za-z0-9_./-]+$||' "$refs_file" | sort -u)

if [ "$rc" -ne 0 ]; then
  exit 1
fi
echo "every reusable workflow is referenced at exactly one ref"
