#!/usr/bin/env bash
# Replay the last N merged PRs through the claim-versus-diff check and print
# the false-alarm rate. Design and interface: docs/review-replay.md.
#
# Reads only: gh pr list and gh pr diff. Writes nothing to the repository.
set -euo pipefail

REPO="paiml/paiml-mcp-agent-toolkit"
N=50
MIN_APPROVALS=2
CLAIMS_CMD="${REPLAY_CLAIMS_CMD:-pmat review --claims-only}"
SENTINEL="@@REVIEW-DIFF@@"

usage() {
    cat <<USAGE
Usage: review-replay.sh [-R owner/repo] [-n N] [-h]
  -R  repository (default: $REPO)
  -n  number of most recent merged PRs to replay (default: $N)
Env:
  REPLAY_CLAIMS_CMD  claim check command (default: "pmat review --claims-only")
USAGE
}

# Print the PR text the claim check reads: title, blank line, body.
pr_text() {
    jq -r '.title + "\n\n" + (.body // "")' <<<"$1"
}

# Count distinct reviewers whose latest state is APPROVED.
approvals() {
    jq -r '[.reviews[] | select(.state == "APPROVED") | .author.login] | unique | length' <<<"$1"
}

# Run the claim check on one PR. Prints "<verdict> <mismatch-count>" where
# verdict is clean, flagged or not_measured. Stdin contract of the check:
# PR text, a line "$SENTINEL", then the unified diff. Stdout contract:
# one "MISMATCH<TAB>kind<TAB>claimed<TAB>observed<TAB>quote" line per
# mismatch. Exit 0 = no mismatch, 1 = mismatches, anything else = not measured.
check_pr() {
    local number="$1" work="$2" rc=0 count=0 cmd
    if ! gh pr diff "$number" -R "$REPO" >"$work/diff" 2>"$work/diff.err"; then
        echo "not_measured 0"
        return 0
    fi
    IFS=' ' read -r -a cmd <<<"$CLAIMS_CMD"
    {
        cat "$work/text"
        printf '%s\n' "$SENTINEL"
        cat "$work/diff"
    } | "${cmd[@]}" >"$work/claims.out" 2>"$work/claims.err" || rc=$?
    case "$rc" in
        0 | 1) ;;
        *) echo "not_measured 0"; return 0 ;;
    esac
    count=$(grep -c '^MISMATCH	' "$work/claims.out" || true)
    if [ "$count" -gt 0 ]; then
        echo "flagged $count"
    elif [ "$rc" -eq 1 ]; then
        echo "not_measured 0"
    else
        echo "clean 0"
    fi
}

main() {
    local prs work number pr approved verdict mismatches
    local accepted=0 accepted_flagged=0 accepted_unmeasured=0 total_mismatches=0
    local rate_bp

    prs=$(gh pr list -R "$REPO" --state merged -L "$N" --json number,title,body,reviews) || {
        echo "review-replay: gh pr list failed; nothing measured" >&2
        return 2
    }
    WORK=$(mktemp -d "${TMPDIR:-/tmp}/review-replay.XXXXXX")
    work="$WORK"
    trap 'rm -rf "$WORK"' EXIT

    while IFS= read -r pr; do
        number=$(jq -r '.number' <<<"$pr")
        pr_text "$pr" >"$work/text"
        approved=$(approvals "$pr")
        read -r verdict mismatches < <(check_pr "$number" "$work")
        printf '#%s\tapprovals=%s\t%s\tmismatches=%s\n' "$number" "$approved" "$verdict" "$mismatches"
        [ "$approved" -ge "$MIN_APPROVALS" ] || continue
        case "$verdict" in
            clean | flagged)
                accepted=$((accepted + 1))
                total_mismatches=$((total_mismatches + mismatches))
                [ "$verdict" = flagged ] && accepted_flagged=$((accepted_flagged + 1))
                ;;
            *) accepted_unmeasured=$((accepted_unmeasured + 1)) ;;
        esac
    done < <(jq -c '.[]' <<<"$prs")

    echo "---"
    echo "accepted_by_${MIN_APPROVALS}_reviewers=$accepted measured, $accepted_unmeasured not measured"
    echo "flagged_accepted_prs=$accepted_flagged"
    echo "mismatches_on_accepted_prs=$total_mismatches"
    if [ "$accepted" -eq 0 ]; then
        echo "false_alarm_rate=n/a (no measured accepted PRs)"
    else
        rate_bp=$((accepted_flagged * 10000 / accepted))
        printf 'false_alarm_rate=%d.%02d%%\n' $((rate_bp / 100)) $((rate_bp % 100))
    fi
}

while getopts ":R:n:h" opt; do
    case "$opt" in
        R) REPO="$OPTARG" ;;
        n) N="$OPTARG" ;;
        h) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

main
