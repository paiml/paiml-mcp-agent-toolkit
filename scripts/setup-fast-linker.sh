#!/bin/sh
# setup-fast-linker.sh — Opt-in local fast linker (mold/lld) + sccache env helper (#2430, Pillar A1).
#
# Never edits repo `.cargo/config.toml` (keeps default builds portable across hosts/CI).
# Usage:
#   sh scripts/setup-fast-linker.sh
#   sh scripts/setup-fast-linker.sh --self-test
set -u

if [ "${1:-}" = "--self-test" ]; then
    # Self-test: verify helper emits valid POSIX shell assignments and refuses unknown flags.
    out=$(sh "$0" 2>&1) || {
        echo "FAIL setup-fast-linker self-test: default invocation failed" >&2
        exit 1
    }
    case "$out" in
        *CARGO_TARGET_*|*INFO:*) ;;
        *)
            echo "FAIL setup-fast-linker self-test: unexpected output: $out" >&2
            exit 1
            ;;
    esac
    if sh "$0" --bogus-flag >/dev/null 2>&1; then
        echo "FAIL setup-fast-linker self-test: bogus flag was not rejected" >&2
        exit 1
    fi
    echo "ok setup-fast-linker --self-test"
    exit 0
fi

if [ -n "${1:-}" ]; then
    echo "usage: sh scripts/setup-fast-linker.sh [--self-test]" >&2
    exit 2
fi

arch=$(uname -m)
case "$arch" in
    x86_64) target_env="CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS" ;;
    aarch64|arm64) target_env="CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS" ;;
    *) target_env="" ;;
esac

if [ -n "$target_env" ] && command -v mold >/dev/null 2>&1; then
    echo "export ${target_env}=\"-C link-arg=-fuse-ld=mold\""
elif [ -n "$target_env" ] && command -v lld >/dev/null 2>&1; then
    echo "export ${target_env}=\"-C link-arg=-fuse-ld=lld\""
else
    echo "# INFO: neither mold nor lld found on PATH; using default linker"
fi

if command -v sccache >/dev/null 2>&1; then
    echo "export RUSTC_WRAPPER=sccache"
fi
