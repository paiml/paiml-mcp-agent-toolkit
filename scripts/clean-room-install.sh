#!/usr/bin/env bash
# clean-room-install.sh: package a commit, install the package the way a stranger does, and use it.
#
#   scripts/clean-room-install.sh [COMMIT]             default: HEAD
#   scripts/clean-room-install.sh --crate FILE         install and use one .crate
#   scripts/clean-room-install.sh --use PMAT VERSION   only the use checks, on an installed binary
#   scripts/clean-room-install.sh --self-test          a broken pmat and a broken machine are noticed
#
# The container is the official Rust image: a compiler, git and common C libraries. It has no cargo
# cache and no checkout. CPUS (a whole number, default 8, at most what the machine has) and MEMORY
# (default 20g) bound it. IMAGE is the compiler image. CLEAN_ROOM_WRAP names a command to run the
# container under, for a machine with shared build slots.
# Exit 0: installed and every use check passed. 1: a check failed. 2: wrong usage or not measured.
set -euo pipefail

SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
CPUS=${CPUS:-8} MEMORY=${MEMORY:-20g} IMAGE=${IMAGE:-rust:1-bookworm} CLEAN_ROOM_WRAP=${CLEAN_ROOM_WRAP:-}
# In a git hook these name the caller's repository, and the checks would commit into it.
# shellcheck disable=SC2046 # a list of names
unset $(git rev-parse --local-env-vars)
die() { echo "clean-room: $*" >&2; exit 2; }
[[ $CPUS =~ ^[1-9][0-9]{0,3}$ ]] || die "CPUS must be a whole number, not '$CPUS'"
[ "$CPUS" -le "$(nproc)" ] || CPUS=$(nproc) # docker refuses more than there are

# use PMAT VERSION: a small new project, and the commands a first user tries on it.
use() {
  local pmat want=$2 bad=0 dir
  pmat=$(command -v -- "$1") && pmat=$(realpath -s -- "$pmat") || die "no such program: $1"
  try() { # LABEL EXIT TEXT COMMAND...: the text is never part of the command, so an echo cannot satisfy it
    local label=$1 exit=$2 text=$3 out rc=0; shift 3
    out=$(timeout 120 "$@" 2>&1) || rc=$?
    if [ "$rc" = "$exit" ] && grep -qF -- "$text" <<<"$out"; then echo "OK $label"; return; fi
    echo "BAD $label: exit $rc (want $exit), expected the text '$text'"; bad=1
    tail -n 12 <<<"$out" | sed 's/^/    /'
  }
  dir=$(mktemp -d) && cd "$dir" && git init -q --template= . || die "no temporary project could be made"
  git config user.email a@example.invalid; git config user.name a
  git config core.hooksPath /dev/null # hooks of this machine are not part of the check
  mkdir src; printf '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n' >Cargo.toml
  printf 'pub fn alpha(x: i32) -> i32 {\n    if x > 0 {\n        x\n    } else {\n        -x\n    }\n}\n\npub fn beta() -> i32 {\n    alpha(-3)\n}\n' >src/lib.rs
  git add -A && git commit -qm init || die "no temporary project could be made"
  try "--version" 0 "[pmat $want]" bash -c 'set -o pipefail; "$1" --version | sed "1s/.*/[&]/"' - "$pmat"
  try "--help" 0 "Usage" "$pmat" --help
  try "query by meaning" 0 "src/lib.rs" "$pmat" query "alpha" --limit 5
  try "query --literal" 0 "src/lib.rs" "$pmat" query --literal "pub fn alpha"
  try "query --regex" 0 "src/lib.rs" "$pmat" query --regex "pub fn b.*a"
  try "analyze complexity" 0 '"files_analyzed": 1' "$pmat" analyze complexity --format json
  try "context names the function" 0 '"alpha"' "$pmat" context --format json
  # A new project has no Cargo.lock and no deny.toml, so a red verdict with this line is right.
  try "comply check" 1 "check(s) failed -> exit 1" "$pmat" comply check
  cd /; rm -rf -- "$dir"
  return "$bad"
}

# inside: runs in the container.
inside() {
  mkdir -p /tmp/home /tmp/cargo /tmp/x; tar -C /tmp/x -xzf /crate/*.crate; cd /tmp/x/pmat-*
  local want=${PWD##*/pmat-} start=$SECONDS
  echo "INFO $(rustc --version), $(uname -m), entries in CARGO_HOME: $(find /tmp/cargo -mindepth 1 | wc -l)"
  # As the README says, without --locked: a new version of a dependency can break the install.
  cargo install --path . --root /tmp/inst || { echo "BAD cargo install"; return 1; }
  echo "OK cargo install, $((SECONDS - start)) s"
  use /tmp/inst/bin/pmat "$want"
}

# room FILE.crate: one container for one package.
room() {
  local crate log rc=0
  [ -s "$1" ] || die "no such package: $1"
  crate=$(realpath -- "$1"); log=$(mktemp) || die "no temporary file could be made"
  docker image inspect "$IMAGE" >/dev/null 2>&1 || docker pull -q "$IMAGE" || die "no image $IMAGE"
  # shellcheck disable=SC2086 # CLEAN_ROOM_WRAP is a command with arguments
  $CLEAN_ROOM_WRAP docker run --rm --cpus "$CPUS" --memory "$MEMORY" --memory-swap "$MEMORY" \
    --user "$(id -u):$(id -g)" -e HOME=/tmp/home -e CARGO_HOME=/tmp/cargo -e CARGO_BUILD_JOBS="$CPUS" \
    -v "$crate:/crate/$(basename "$crate"):ro" -v "$SELF:/clean-room.sh:ro" \
    "$IMAGE" bash /clean-room.sh --inside >"$log" 2>&1 || rc=$?
  grep -E '^(OK|BAD|INFO|    )' "$log" || true
  # No use check ran: nothing was measured, whatever the exit code says.
  grep -q '^OK comply check\|^BAD' "$log" || { tail -n 30 "$log"; rm -f "$log"; die "the container never got to the use checks (exit $rc)"; }
  rm -f "$log"; [ "$rc" = 0 ] || return 1
}

main() {
  local commit work crate
  commit=$(git rev-parse --verify "$1^{commit}") || die "no such commit: $1"
  work=$(mktemp -d) || die "no temporary folder could be made"
  # shellcheck disable=SC2064
  trap "git worktree remove --force '$work/tree' >/dev/null 2>&1 || true; rm -rf -- '$work'" EXIT
  git worktree add -q --detach "$work/tree" "$commit" || die "no checkout of $commit"
  (cd "$work/tree" && CARGO_TARGET_DIR="$work/target" cargo package --locked --no-verify) >"$work/log" 2>&1 \
    || { tail -n 20 "$work/log"; die "cargo package failed"; }
  crate=$(find "$work/target/package" -maxdepth 1 -name 'pmat-*.crate'); [ -s "$crate" ] || die "no package was written"
  echo "commit $commit, $(basename "$crate"), $(stat -c %s "$crate") bytes, sha256 $(sha256sum "$crate" | cut -d' ' -f1)"
  room "$crate"
}

# Stand-ins for pmat, cargo and docker that answer well; each case then breaks one answer.
self_test() {
  local dir bad=0 n=0 key
  dir=$(mktemp -d)
  # shellcheck disable=SC2064
  trap "rm -rf -- '$dir'" EXIT
  mkdir "$dir/bin"; cd "$dir"
  cat >pmat <<'SHIM'
#!/usr/bin/env bash
exit=0
case "$1 ${2:-}" in
  --version*) key=--version text="pmat 1.2.3" ;;
  --help*) key=--help text="Usage: pmat" ;;
  "query --"*) key=$2 text="src/lib.rs:1" ;;
  query*) key=query text="src/lib.rs:1" ;;
  analyze*) key=analyze text='{"files_analyzed": 1}' ;;
  context*) key=context text='{"name": "alpha"}' ;;
  comply*) key=comply text="2 check(s) failed -> exit 1" exit=1 ;;
esac
[ "${SILENT:-}" != "$key" ] || text=$*
[ "${CRASH:-}" != "$key" ] || exit=101
echo "$text"; exit "$exit"
SHIM
  printf '#!/bin/bash\nmkdir -p "$CARGO_TARGET_DIR/package"; echo x >"$CARGO_TARGET_DIR/package/pmat-1.2.3.crate"\n' >bin/cargo
  cat >bin/docker <<'SHIM'
#!/bin/bash
[ "$1" = run ] || exit "${NO_IMAGE:-0}"
[[ "$*" != *"--cpus 9999"* ]] || exit 125
echo "$ROOM"; [[ "$ROOM" = OK* ]]
SHIM
  chmod +x pmat bin/*
  git init -q --template= repo; git -C repo -c user.name=a -c user.email=a@example.invalid commit -q --allow-empty -m kept
  t() { # NAME WANTED-EXIT COMMAND...
    local name=$1 want=$2 out rc=0; shift 2; n=$((n + 1))
    out=$(env "$@" 2>&1) || rc=$?
    if [ "$rc" = "$want" ]; then echo "ok   $name"; else echo "FAIL $name: exit $rc (want $want)"; echo "$out"; bad=1; fi
  }
  t "a pmat that answers everything passes, also by a relative path" 0 bash "$SELF" --use ./pmat 1.2.3
  t "another version is noticed" 1 bash "$SELF" --use ./pmat 1.2
  for key in --version --help query --literal --regex analyze context comply; do
    t "$key with another answer is noticed" 1 SILENT="$key" bash "$SELF" --use ./pmat 1.2.3
    t "$key with the right answer and a crash is noticed" 1 CRASH="$key" bash "$SELF" --use ./pmat 1.2.3
  done
  t "the variables of a git hook are ignored" 0 GIT_DIR="$dir/repo/.git" bash "$SELF" --use ./pmat 1.2.3
  t "and the repository of the caller stays as it was" 0 bash -c '[ "$(git -C repo log --format=%s)" = kept ] && ! git -C repo config core.hooksPath'
  whole() { t "$1" "$2" PATH="$dir/bin:$PATH" ROOM="$3" "${@:4}" bash -c 'cd repo && bash "$1" HEAD' - "$SELF"; }
  whole "a package that installs and works passes" 0 "OK comply check"
  whole "a failed check in the container fails" 1 "BAD comply check"
  whole "a container that measured nothing is not a pass" 2 ""
  whole "nor is a missing image" 2 "OK comply check" NO_IMAGE=1
  whole "nor is a machine without a temporary folder" 2 "OK comply check" TMPDIR=/nowhere
  whole "more CPUs than the machine has are cut" 0 "OK comply check" CPUS=9999
  whole "a part of a CPU is refused" 2 "OK comply check" CPUS=1.5
  [ "$bad" = 0 ] && echo "clean-room: $n cases ok"
  return "$bad"
}

case "${1:-}" in
  --inside) inside ;;
  --use) [ $# = 3 ] || die "usage: --use PMAT VERSION"; use "$2" "$3" ;;
  --crate) [ $# = 2 ] || die "usage: --crate FILE"; room "$2" ;;
  --self-test) self_test ;;
  -*) die "unknown option $1" ;;
  *) [ $# -le 1 ] || die "one commit at a time"; main "${1:-HEAD}" ;;
esac
