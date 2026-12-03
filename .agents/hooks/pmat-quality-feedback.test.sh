#!/bin/sh
# Tests for pmat-quality-feedback.sh. Run: sh .agents/hooks/pmat-quality-feedback.test.sh
#
# A stub pmat on PATH reports one violation per line that contains MARKER, so
# each row is decided by the content the hook judges, not by the real checker.
# Fixtures are overwritten on each run; nothing is deleted.
set -u

here=$(cd "$(dirname "$0")" && pwd)
hook="$here/pmat-quality-feedback.sh"
work="$HOME/.cache/pmat-quality-feedback-test"
mkdir -p "$work/bin" || exit 1

cat > "$work/bin/pmat" <<'EOF'
#!/bin/sh
f=""
while [ $# -gt 0 ]; do
    if [ "$1" = "--file" ]; then f="$2"; shift; fi
    shift
done
n=$(grep -c MARKER "$f" 2>/dev/null)
n=${n:-0}
if [ "$n" -eq 0 ]; then
    printf '{"checks":[]}\n'
    exit 0
fi
printf '{"checks":['
i=0
while [ "$i" -lt "$n" ]; do
    [ "$i" -gt 0 ] && printf ','
    printf '{"check_type":"stub"}'
    i=$((i + 1))
done
printf ']}\n'
exit 1
EOF
chmod +x "$work/bin/pmat"

dirty="$work/dirty.rs"
clean="$work/clean.rs"
absent="$work/absent.rs"
printf 'fn a() {\n// MARKER\n}\n' > "$dirty"
printf 'fn a() {\n}\n' > "$clean"

edit_json() { # file old_json new_json
    printf '{"tool_name":"Edit","tool_input":{"file_path":"%s","old_string":"%s","new_string":"%s"}}' "$1" "$2" "$3"
}

write_json() { # file content_json
    printf '{"tool_name":"Write","tool_input":{"file_path":"%s","content":"%s"}}' "$1" "$2"
}

pass=0
fail=0

run_hook() { # mode payload -> sets rc, out, err
    printf '%s' "$2" | PATH="$work/bin:$PATH" sh "$hook" "$1" > "$work/out" 2> "$work/err"
    rc=$?
    out=$(cat "$work/out")
    err=$(cat "$work/err")
}

expect_rc() { # name want got
    if [ "$2" = "$3" ]; then
        pass=$((pass + 1))
    else
        fail=$((fail + 1))
        echo "FAIL $1: rc want $2 got $3 (out=$out err=$err)"
    fi
}

expect_in() { # name needle haystack
    case "$3" in
        *"$2"*) pass=$((pass + 1)) ;;
        *) fail=$((fail + 1)); echo "FAIL $1: wanted '$2' in '$3'" ;;
    esac
}

expect_empty() { # name haystack
    if [ -z "$2" ]; then
        pass=$((pass + 1))
    else
        fail=$((fail + 1)); echo "FAIL $1: wanted empty, got '$2'"
    fi
}

# Row a: the file on disk holds the finding and the edit removes it. ALLOW.
run_hook claude "$(edit_json "$dirty" '// MARKER' '// fixed')"
expect_rc "a claude removes finding" 0 "$rc"

# Row b: the file is clean and the edit adds the finding. BLOCK (exit 2).
run_hook claude "$(edit_json "$clean" 'fn a() {' 'fn a() {\n// MARKER')"
expect_rc "b claude adds finding" 2 "$rc"
expect_in "b claude adds finding message" "after this edit" "$err"

# Row c: the file holds the finding and the edit adds nothing new. ALLOW, with
# the remaining finding printed as a warning on stderr.
run_hook claude "$(edit_json "$dirty" 'fn a() {' 'fn a() { let x = 1;')"
expect_rc "c claude keeps finding, adds none" 0 "$rc"
expect_in "c claude warning" "adds none" "$err"

# Row d: clean file, clean edit. ALLOW, silent.
run_hook claude "$(edit_json "$clean" 'fn a() {' 'fn a() { 1 }')"
expect_rc "d clean edit" 0 "$rc"
expect_empty "d clean edit silent" "$err"

# Antigravity mode: deny is a JSON decision on stdout with exit 0.
run_hook antigravity "$(edit_json "$clean" 'fn a() {' 'fn a() {\n// MARKER')"
expect_rc "b antigravity exit" 0 "$rc"
expect_in "b antigravity deny" '"decision":"deny"' "$out"

run_hook antigravity "$(edit_json "$dirty" '// MARKER' '// fixed')"
expect_rc "a antigravity exit" 0 "$rc"
expect_in "a antigravity allow" '{"decision":"allow"}' "$out"

# Fallback: old_string is not in the file, so the edit cannot be judged. ALLOW,
# with one stderr line.
run_hook claude "$(edit_json "$dirty" 'no such text' 'x')"
expect_rc "fallback old_string absent" 0 "$rc"
expect_in "fallback message" "could not be judged" "$err"

# Write of a file that does not exist yet: the content is the result.
run_hook claude "$(write_json "$absent" 'fn a() {\n// MARKER\n}\n')"
expect_rc "write new file with finding" 2 "$rc"

run_hook claude "$(write_json "$absent" 'fn a() {\n}\n')"
expect_rc "write new file clean" 0 "$rc"

echo "pmat-quality-feedback tests: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
