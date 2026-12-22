#!/usr/bin/env bash
# Which features have to be compiled so that every feature declared in the
# [features] table of Cargo.toml is proven to compile?
#
# WHY: `cargo check --features F` for every F compiled the whole crate once per
# feature, and a third of those builds were the same build. A feature that
# enables no optional dependency, is named by no source file and is required by
# no target cannot change what is compiled.
#
# Two features are EQUIVALENT when `default + F` resolves to the same set of
#   - dependency switches (`dep:x`, `x/feature`), and
#   - features that a tracked file names, or a target requires.
# One feature per equivalence class is compiled. Every feature is in exactly one
# class, and the output says which build covers it.
#
# "Names" is deliberately loose: any quoted "F" on a line that says `feature`, in
# any tracked file except Cargo.toml, documents and workflows, plus any
# CARGO_FEATURE_F. A false match only costs an extra build.
#
# `cargo metadata` also lists one implicit feature per optional dependency. Those
# are not declared, so they are not planned; a declared feature still reaches them.
#
# Usage:
#   feature-build-plan.sh            # REPRESENTATIVE<TAB>every feature it covers
#   feature-build-plan.sh --self-test
set -euo pipefail

# declared MANIFEST
declared() {
    awk '/^\[/ { on = ($0 ~ /^\[features\]/); next }
         on && match($0, /^[A-Za-z0-9_-]+[ \t]*=/) { sub(/[ \t]*=.*/, ""); print }' "$1"
}

# plan METADATA_JSON NAMED_FILE DECLARED_FILE
plan() {
    jq -er --rawfile named "$2" --rawfile declared "$3" '
        ($declared | split("\n") | map(select(length > 0))) as $declared
        | ($named | split("\n") | map(select(length > 0)) | map({key: ., value: true}) | from_entries) as $named
        | .packages[] | select(.name == "pmat")
        | .features as $features
        | ([.targets[]."required-features" // [] | .[]] | map({key: ., value: true}) | from_entries) as $required
        | def env_name: "CARGO_FEATURE_" + (ascii_upcase | gsub("-"; "_"));
          def closure($queue; $seen):
              if ($queue | length) == 0 then $seen
              elif $seen[$queue[0]] then closure($queue[1:]; $seen)
              else closure($queue[1:] + ($features[$queue[0]] // []); $seen + {($queue[0]): true})
              end;
          def effective($f):
              closure((if $features.default then ["default"] else [] end) + [$f]; {})
              | keys
              | map(select(
                    ($features[.] == null) or $named[.] or $required[.] or $named[env_name]
                ));
          [$declared | unique[] | {name: ., effective: effective(.)}]
        | group_by(.effective)[]
        | map(.name)
        | (if index("default") then "default" else .[0] end) + "\t" + join(" ")
    ' "$1"
}

named_features() {
    git grep -hIE 'feature|CARGO_FEATURE_' -- . \
        ':!Cargo.toml' ':!Cargo.lock' ':!*.md' ':!.github' |
        grep -oE '"[A-Za-z0-9_+.-]+"|CARGO_FEATURE_[A-Z0-9_]+' | tr -d '"' | sort -u
}

run() {
    local dir
    dir=$(mktemp -d)
    # shellcheck disable=SC2064
    trap "rm -rf '$dir'" EXIT
    cargo metadata --no-deps --format-version 1 --locked > "$dir/metadata.json"
    named_features > "$dir/named"
    declared Cargo.toml > "$dir/declared"
    plan "$dir/metadata.json" "$dir/named" "$dir/declared" > "$dir/plan"

    # Every declared feature must be covered exactly once, or the plan is wrong
    # and no build it lists means anything. cargo is the second reader: a feature
    # it knows is declared unless it only switches on the dependency of its name.
    jq -r '.packages[] | select(.name == "pmat") | .features | to_entries[]
        | select(.value != ["dep:" + .key]) | .key' "$dir/metadata.json" | sort > "$dir/cargo"
    sort "$dir/declared" > "$dir/want"
    if [ -n "$(comm -23 "$dir/cargo" "$dir/want")" ]; then
        echo "feature-build-plan: cargo knows declared features this script did not read:" >&2
        comm -23 "$dir/cargo" "$dir/want" >&2
        return 1
    fi
    cut -f2 "$dir/plan" | tr ' ' '\n' | sort > "$dir/got"
    if ! cmp -s "$dir/want" "$dir/got"; then
        echo "feature-build-plan: the plan does not cover every feature exactly once" >&2
        diff "$dir/want" "$dir/got" >&2 || true
        return 1
    fi
    cat "$dir/plan"
}

self_test() {
    local dir failed=0 out
    dir=$(mktemp -d)
    # shellcheck disable=SC2064
    trap "rm -rf '$dir'" EXIT
    cat > "$dir/metadata.json" <<'JSON'
{"packages":[{"name":"pmat",
 "targets":[{"name":"t","required-features":["target-only"]}],
 "features":{"default":["base"],"base":[],"empty":[],"alias":["empty"],
  "named":[],"wraps-named":["named"],"by-env":[],"target-only":[],
  "with-dep":["dep:x"],"same-dep":["dep:x"],"dep-feature":["x/fast"],
  "implicit":["dep:implicit"],
  "loop-a":["loop-b"],"loop-b":["loop-a"]}}]}
JSON
    printf '%s\n' '[dependencies]' 'not-a-feature = "1"' '[features]' '# comment = []' \
        'default = ["base"]' 'base = []' 'empty=[]' 'alias = [' '  "empty",' ']' \
        'named = []' 'wraps-named = ["named"]' 'by-env = []' 'target-only = []' \
        'with-dep = ["dep:x"]' 'same-dep = ["dep:x"]' 'dep-feature = ["x/fast"]' \
        'loop-a = ["loop-b"]' 'loop-b = ["loop-a"]' '[lib]' 'name = "t"' > "$dir/Cargo.toml"
    declared "$dir/Cargo.toml" > "$dir/declared"
    printf 'named\nCARGO_FEATURE_BY_ENV\n' > "$dir/named"
    out=$(plan "$dir/metadata.json" "$dir/named" "$dir/declared")

    expect() { # label exact-line
        if grep -qxF "$2" <<< "$out"; then
            echo "  ok: $1"
        else
            echo "  FAILED: $1" >&2
            failed=1
        fi
    }
    expect "features that change nothing share the default build" $'default\talias base default empty loop-a loop-b'
    expect "a feature named in source gets a build, shared with its alias" $'named\tnamed wraps-named'
    expect "a feature build.rs reads gets a build" $'by-env\tby-env'
    expect "a feature a target requires gets a build" $'target-only\ttarget-only'
    expect "features enabling the same dependency share a build" $'same-dep\tsame-dep with-dep'
    expect "a dependency feature gets a build" $'dep-feature\tdep-feature'
    if grep -qE 'implicit|not-a-feature|name' <<< "${out//named/}"; then
        echo "  FAILED: only declared features are planned" >&2
        failed=1
    else
        echo "  ok: only declared features are planned"
    fi
    [ "$failed" -eq 0 ] || printf '%s\n' "$out" >&2
    return "$failed"
}

case "${1:-}" in
    --self-test) self_test ;;
    "") run ;;
    *) echo "usage: $0 [--self-test]" >&2; exit 1 ;;
esac
