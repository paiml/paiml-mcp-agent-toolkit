#!/bin/sh
# PMAT Work Enforcement Hook (master-plan-pmat-work-system.md W-001)
# This hook blocks commits without an active work ticket: a ticket in progress,
# or the one that the branch work/PMAT-<number> names.

case "$(git symbolic-ref --short -q HEAD)" in
    work/PMAT- | work/PMAT-*[!0-9]*) ;;
    work/PMAT-*) exit 0 ;;
esac

# The number of tickets in progress. When pmat cannot count them, it says why on stderr.
case "$(pmat work list --status inprogress --count)" in
    "" | 0 | *[!0-9]*) ;;
    *) exit 0 ;;
esac

echo "COMPLIANCE VIOLATION"
echo ""
echo "Action blocked: git commit"
echo "Reason: No active work ticket"
echo ""
echo "To fix:"
echo "  Start work: pmat work start <ticket-id>"
echo ""
echo "Bypass (NOT RECOMMENDED):"
echo "  git commit --no-verify"
exit 1
