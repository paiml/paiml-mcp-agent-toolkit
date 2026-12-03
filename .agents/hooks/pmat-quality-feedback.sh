#!/bin/sh
# pmat quality feedback for agent edits — FEEDBACK, NOT A GATE.
#
# Read this before treating it as enforcement:
#
#   Antigravity, verbatim: "If a hook script crashes (non-zero exit status), an
#   HTTP hook returns a non-2xx status code, or an operation times out or
#   returns unrecognized JSON, the runtime treats it as an approval (allow)."
#
#   Claude Code: exit 2 blocks; exit 1 blocks nothing. A hook binary that fails
#   to launch is not a deny.
#
# So if pmat is missing, slow, or broken, BOTH clients allow the edit. A gate
# that returns "allow" when it crashes is the inverse of Jidoka. The gate is
# `ci / gate` on protected master; this only shortens the feedback loop.
#
# Antigravity additionally lets an agent with write access edit this file.
# Mount `.agents/` read-only if that matters to you.
#
# Usage:  pmat-quality-feedback.sh <mode> <file>
#   mode = claude      -> exit 2 to block, 0 to allow
#   mode = antigravity -> {"decision":"deny"|"allow"} on stdout, always exit 0
#
# What is judged: the content the edit would produce, not the file on disk.
# The hook blocks only when that content has MORE violations than the file has
# now, so an edit that removes a finding, or leaves an existing one alone while
# adding nothing, is allowed. A finding that is already there is printed on
# stderr as a warning. If the edit cannot be built from the hook input, the
# hook allows it and says so on stderr: a hook that cannot judge must not
# deadlock the agent.
set -u

mode="${1:-claude}"
file="${2:-}"

allow() {
    case "$mode" in
        antigravity) printf '{"decision":"allow"}\n' ;;
    esac
    exit 0
}

deny() {
    reason="$1"
    case "$mode" in
        antigravity)
            # JSON-escape the reason: unrecognized JSON is treated as approval.
            esc=$(printf '%s' "$reason" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr -d '\n')
            printf '{"decision":"deny","reason":"%s"}\n' "$esc"
            exit 0
            ;;
        *)
            printf '%s\n' "$reason" >&2
            exit 2   # Claude Code: only exit 2 blocks
            ;;
    esac
}

# One stderr line; the edit is still judged by the caller.
note() {
    printf '%s\n' "$1" >&2
}

# Both clients deliver the tool call as JSON on stdin; the file argument is for
# testing and for direct invocation. Extracted with sed rather than a Node or
# Python shim: adding an interpreter dependency to reach a Rust binary is the
# thing this stack is trying not to do, and the only documented Antigravity
# `command` hook examples are python3.
#
# Claude Code:  {"tool_name": "Edit", "tool_input": {"file_path", "old_string", "new_string", "replace_all"}}
#               {"tool_name": "Write", "tool_input": {"file_path", "content"}}
# Antigravity:  {"tool_call": {"args": {"file_path"|"path": "..."}}}
#
# A crude extractor is acceptable here precisely because failure is ALLOW: a
# path or string this cannot parse is a check that does not run, which is the
# documented fail-open behaviour and not a new hazard.
payload=""
if [ -z "$file" ] && [ ! -t 0 ]; then
    payload=$(cat 2>/dev/null || true)
    file=$(printf '%s' "$payload" \
        | tr ',' '\n' \
        | sed -n 's/.*"\(file_path\|path\|absolute_path\)"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\2/p' \
        | head -1)
fi

# No file, or not a Rust source file: nothing this checker can say.
[ -n "$file" ] || allow
case "$file" in *.rs) ;; *) allow ;; esac

command -v pmat >/dev/null 2>&1 || allow   # fail-open, and it is documented above

# Raw JSON string value of key $1 (escapes kept); empty if absent.
json_str() {
    printf '%s' "$payload" \
        | sed -n 's/.*"'"$1"'"[[:space:]]*:[[:space:]]*"\(\([^"\\]\|\\.\)*\)".*/\1/p' \
        | head -1
}

has_key() {
    printf '%s' "$payload" | grep -q "\"$1\"[[:space:]]*:"
}

# Decode the JSON escapes of one string. A backslash pair is consumed first, so
# an escaped backslash followed by n is not read as a newline.
json_unescape() {
    bs=$(printf '\001')
    printf '%s' "$1" | sed \
        -e 's/\\\\/'"$bs"'/g' \
        -e 's/\\n/\
/g' \
        -e 's/\\t/	/g' \
        -e 's/\\"/"/g' \
        -e 's/'"$bs"'/\\/g'
}

# Count of violations pmat reports for one file. A pmat failure with no
# countable report counts as one violation, as before.
violations() {
    out=$(pmat quality-gate --file "$1" --fail-on-violation --format json 2>/dev/null)
    rc=$?
    [ "$rc" -eq 0 ] && { echo 0; return; }
    n=$(printf '%s' "$out" | tr -d ' \n' | grep -o '"check_type"' | wc -l | tr -d ' ')
    [ "${n:-0}" -gt 0 ] || n=1
    echo "$n"
}

# Build the content the edit would produce into the fixed scratch file, under
# .pmat/ (gitignored) in the project. Overwritten each run, never deleted.
mkdir -p .pmat/hook-judged 2>/dev/null
if [ ! -d .pmat/hook-judged ]; then
    note "pmat-quality-feedback: edit of ${file} could not be judged (no scratch dir); allowed"
    allow
fi
scratch=".pmat/hook-judged/judged.rs"

if has_key content; then
    # Write: the tool input's content is the whole result. A file that does not
    # exist yet has no violations on disk.
    json_unescape "$(json_str content)" > "$scratch"
    disk=0
    [ -f "$file" ] && disk=$(violations "$file")
elif has_key old_string && [ -f "$file" ]; then
    # Edit: the file with old_string replaced by new_string (all occurrences
    # when replace_all is true). awk reads the strings from the environment, so
    # no escape processing touches them; exit 3 means old_string is not there.
    OLDS=$(json_unescape "$(json_str old_string)")
    NEWS=$(json_unescape "$(json_str new_string)")
    if printf '%s' "$payload" | grep -q '"replace_all"[[:space:]]*:[[:space:]]*true'; then
        REPL_ALL=true
    else
        REPL_ALL=false
    fi
    export OLDS NEWS REPL_ALL
    if ! awk '
        BEGIN { RS = "\001"; ORS = "" }
        { buf = $0 }
        END {
            old = ENVIRON["OLDS"]; new = ENVIRON["NEWS"]
            if (old == "") exit 3
            n = index(buf, old)
            if (n == 0) exit 3
            out = ""
            while ((n = index(buf, old)) > 0) {
                out = out substr(buf, 1, n - 1) new
                buf = substr(buf, n + length(old))
                if (ENVIRON["REPL_ALL"] != "true") break
            }
            printf "%s%s", out, buf
        }' "$file" > "$scratch" 2>/dev/null; then
        note "pmat-quality-feedback: edit of ${file} could not be judged (old_string not found or unreadable); allowed"
        allow
    fi
    disk=$(violations "$file")
else
    note "pmat-quality-feedback: edit of ${file} could not be judged (no content in the tool input); allowed"
    allow
fi

new_count=$(violations "$scratch")

[ "$new_count" -eq 0 ] && allow

if [ "$new_count" -le "$disk" ]; then
    note "pmat quality-gate: ${new_count} violation(s) remain in ${file}; this edit adds none"
    allow
fi

deny "pmat quality-gate: ${new_count} violation(s) after this edit in ${file} (${disk} before). Run: pmat quality-gate --file ${file}"
