# Release Process

How pmat reaches users. Source of truth: `.github/workflows/release.yml` (header
comment), `scripts/publish-from-tag.sh`, `scripts/release-check.sh`, `CHANGELOG.md`.
Last verified against v3.75.1.

## Policy

- No workflow ever publishes the crate. The crates.io token never enters GitHub
  secrets, and `--allow-dirty` is never used.
- The crate is published from a detached worktree of the tag, on the release
  workstation, with `make publish-from-tag`.
- Nothing is tagged before `make release-ready` says `READY` for that commit.

## Channels

1. **Git tag** `vX.Y.Z` on `master`.
2. **GitHub release** `pmat X.Y.Z`, created by `release.yml` and marked "Latest", with
   binaries attached by `binary-release.yml`.
3. **crates.io** `pmat`, published by `make publish-from-tag`.

## Steps

### 1. Version bump PR

Branch off `master` (`master` is protected; no direct pushes). In one PR:

- `Cargo.toml` `[package] version`, and `Cargo.lock` to match.
- `CHANGELOG.md`: move `[Unreleased]` entries under `## [X.Y.Z] - YYYY-MM-DD`.
- `docs/roadmaps/entries/GH-<n>.yaml` for the ticket (CB-2115 turns master red
  without it).
- The lock must honor `rust-version` in `Cargo.toml`. v3.45.0 failed here: a
  lock needing rustc 1.95 did not build on 1.93.

Give the PR the label `full-ci` before the first push, or use a `train/*` or `batch/*` branch: a version
bump must run the full suite, and CI refuses it otherwise. A label alone starts no new run.

Merge it through the normal gates (`ci / gate`, `workspace-test`), squash.

### 2. Pre-tag checks

On the merged commit, with a clean checkout of the newest `master`:

```bash
make release-ready
```

It checks exactly this commit and names everything that is missing in one call:

- the commit is the newest one of `master`, and the version is new and has a changelog entry;
- every workflow a push started is green, and `CI`, `Quality Gate` and `docs.rs` are among them;
- Feature Matrix is green (`scripts/matrix-verdict.sh`; `release.yml` asks the same script and refuses the tag otherwise).
  It runs every 3 hours on the newest commit. To start it now: `gh workflow run matrix-clock.yml`;
- the newest nightly mutation run is green (BSE-06);
- the test suite leaves the working tree clean;
- the package installs in a fresh container and works there (`make clean-room-install`).

The last line is `READY <commit>` or `NOT READY: <checks>`. A check that did not run is missing, not passed.
Tag only the commit it names.

### 3. Tag

```bash
git checkout master && git pull --ff-only origin master
git tag -a vX.Y.Z -m "pmat X.Y.Z"
git push origin vX.Y.Z
```

The tag version must equal `Cargo.toml` (release.yml and `publish-from-tag.sh`
both refuse a mismatch) and the tagged commit must be on `origin/master`.
A published tag is never deleted, moved or re-cut. If a tag's release fails,
fix forward with the next patch version (v3.45.0 was tagged, never published,
and superseded by v3.45.1).

### 4. release.yml (triggered by the tag)

It tests and packages nothing again; that happened before the tag. Two jobs:

1. `provenance`: the tag is `vX.Y.Z` and equals the version in `Cargo.toml`, the commit is on
   `origin/master`, `ci.yml` and its `gate` are green on it, and so is Feature Matrix. A red,
   unfinished or missing run is refused.
2. `create-release`: creates the GitHub release and marks it "Latest" (`-rc`, `-alpha` and `-beta`
   become prereleases), then starts `binary-release.yml` (builds and attaches the binaries) and
   `post-release.yml`. A release made with `GITHUB_TOKEN` starts no other workflow by itself.

To run it again for an existing tag: `gh workflow run release.yml -f tag=vX.Y.Z`.

### 5. Publish from the tag

On the release workstation, after `release.yml` is green:

```bash
make publish-from-tag TAG=vX.Y.Z DRY_RUN=1   # dry run: packages, publishes nothing
make publish-from-tag TAG=vX.Y.Z             # real publish
```

The script refuses (exit 2) a malformed or missing tag, a tag not on
`origin/master`, or a version mismatch, and exits 3 on a dirty worktree. It runs
under `env -u CARGO_REGISTRY_TOKEN` and uses cargo's own credentials file.

### 6. Verify

```bash
make release-check                       # version in Cargo.toml: tagged, released, on crates.io
gh release list --limit 3                # vX.Y.Z must read "Latest", not "Pre-release"
gh release view vX.Y.Z --json isPrerelease,isDraft   # both false
cargo search pmat | head -1              # crates.io shows X.Y.Z
cargo install pmat --locked --force && pmat --version
make dogfood-published VERSION=X.Y.Z     # install from crates.io, run the release gate on it
```

`release-check` exits 1 naming the first missing channel (tag, GitHub release,
crates.io) and 3 when a read failed (not measured, never "missing").

## Failure handling

- **`provenance` red:** no release exists. If a check was still running, start `release.yml`
  again with the tag. Otherwise fix it on `master` through a PR and tag the next patch version.
- **Published version is broken:** a bad version cannot be un-published. Fix
  forward with a patch release. Yanking follows the standing operator rules
  (`cargo yank --version X.Y.Z`), not this document.
- **Binaries missing from the release:** `gh workflow run binary-release.yml -f
  tag=vX.Y.Z`.

## Version naming

`X.Y.Z` stable. Patch for fixes, minor for features, major for breaking changes.
