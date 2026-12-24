#!/usr/bin/env bash
# A pull request that changes the crate version must run the full suite.
#
# WHY: ordinary pull requests skip `ci / test`, coverage and the feature matrix,
# and `gate` still passes. v3.75.0 was released from a commit whose full suite
# was red. Ordinary pull requests stay fast; a release pull request must not
# reach master untested.
#
# Usage:
#   lint-version-bump-full-suite.sh BASE_CARGO_TOML HEAD_CARGO_TOML HEAVY
#   lint-version-bump-full-suite.sh --self-test
#
# HEAVY is the literal `true` when this event runs the full suite.
# Exit 0: allowed. Exit 1: refused, or a version could not be read.
set -euo pipefail

package_version() {
    awk '
        /^[[:space:]]*\[/ { in_package = ($0 ~ /^[[:space:]]*\[package\][[:space:]]*(#.*)?$/); next }
        in_package && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"/ {
            split($0, parts, "\""); print parts[2]; exit
        }
    ' "$1"
}

check() {
    local base head
    if [ ! -r "$1" ] || [ ! -r "$2" ]; then
        echo "version-bump: cannot read '$1' or '$2'; an unread version is not an unchanged one" >&2
        return 1
    fi
    base=$(package_version "$1")
    head=$(package_version "$2")
    if [ -z "$base" ] || [ -z "$head" ]; then
        echo "version-bump: no [package] version found (base='$base' head='$head')" >&2
        return 1
    fi
    if [ "$base" = "$head" ]; then
        echo "version-bump: version unchanged ($head)"
        return 0
    fi
    if [ "$3" = "true" ]; then
        echo "version-bump: $base -> $head, and this event runs the full suite"
        return 0
    fi
    echo "version-bump: $base -> $head, but this pull request skips the full suite." >&2
    echo "  Use a train/* or batch/* branch, or add the full-ci label and push again" >&2
    echo "  (adding the label alone does not start a new run)." >&2
    return 1
}

FAILED=0
expect() { # expected-rc label base head heavy
    local rc=0
    check "$3" "$4" "$5" > /dev/null 2>&1 || rc=$?
    if [ "$rc" -eq "$1" ]; then
        echo "  ok: $2"
    else
        echo "  FAILED: $2 (expected exit $1, got $rc)" >&2
        FAILED=1
    fi
}

self_test() {
    SELF_TEST_DIR=$(mktemp -d)
    trap 'rm -rf "$SELF_TEST_DIR"' EXIT
    local d=$SELF_TEST_DIR
    printf '[package]\nname = "x"\nversion = "1.0.0"\n\n[dependencies.y]\nversion = "7"\n' > "$d/old"
    printf '[package]\nname = "x"\nversion = "1.0.1"\n\n[dependencies.y]\nversion = "7"\n' > "$d/new"
    printf '[package]\nname = "x"\nversion = "1.0.0"\n\n[dependencies.y]\nversion = "8"\n' > "$d/dep"
    printf '[dependencies.y]\nversion = "7"\n' > "$d/none"

    expect 1 "a bump without the full suite is refused" "$d/old" "$d/new" false
    expect 0 "a bump with the full suite is allowed" "$d/old" "$d/new" true
    expect 0 "an unchanged version is allowed" "$d/old" "$d/old" false
    expect 0 "a dependency version is not the crate version" "$d/old" "$d/dep" false
    expect 1 "a missing [package] version is refused" "$d/old" "$d/none" false
    expect 1 "an unreadable base is refused" "$d/absent" "$d/new" true
    expect 1 "an empty HEAVY is not true" "$d/old" "$d/new" ""
    return "$FAILED"
}

if [ "${1:-}" = "--self-test" ]; then
    self_test
elif [ "$#" -eq 3 ]; then
    check "$1" "$2" "$3"
else
    echo "usage: $0 BASE_CARGO_TOML HEAD_CARGO_TOML HEAVY | --self-test" >&2
    exit 1
fi
