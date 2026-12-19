#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Opt-in live `antt check` proof-status verifier with strict confinement (`#2574`).
//!
//! Security invariants:
//! - Disabled by default; requires explicit `allow_native_extensions = true`.
//! - Resolves `antt` strictly from `PATH` entries **outside** the audited repository
//!   (never executes `./antt` or any binary inside `repo_root`).
//! - Verifies target file canonical path stays confined inside `repo_root`
//!   (refuses escaping symlinks).

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Configuration for opt-in live `antt check` verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnttVerifierOptions {
    /// Must be explicitly enabled (`--allow-native-extensions`); off by default.
    pub allow_native_extensions: bool,
    /// Timeout in seconds for external `antt check` invocation.
    pub timeout_secs: u64,
}

impl Default for AnttVerifierOptions {
    fn default() -> Self {
        Self {
            allow_native_extensions: false,
            timeout_secs: 30,
        }
    }
}

/// Outcome of an opt-in `antt_proof_status` check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AnttVerifyStatus {
    DisabledByDefault,
    BinaryNotFoundInPath,
    UntrustedRepoBinaryRefused { path: String },
    SymlinkEscapeRefused { path: String },
    Passed { stdout: String },
    Failed { exit_code: i32, stderr: String },
}

/// Verify that `target` resolves inside `repo_root` after canonicalization.
pub fn verify_symlink_confined(
    repo_root: &Path,
    target: &Path,
) -> Result<PathBuf, AnttVerifyStatus> {
    let canon_root = std::fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let canon_target =
        std::fs::canonicalize(target).map_err(|_| AnttVerifyStatus::SymlinkEscapeRefused {
            path: target.display().to_string(),
        })?;
    if !canon_target.starts_with(&canon_root) {
        return Err(AnttVerifyStatus::SymlinkEscapeRefused {
            path: canon_target.display().to_string(),
        });
    }
    Ok(canon_target)
}

/// Resolve `antt` from `path_env`, refusing any binary located inside `repo_root`.
pub fn resolve_external_antt_binary(
    repo_root: &Path,
    path_env: Option<&OsStr>,
) -> Result<PathBuf, AnttVerifyStatus> {
    let canon_root = std::fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let Some(paths) = path_env else {
        return Err(AnttVerifyStatus::BinaryNotFoundInPath);
    };
    let mut refused_in_repo: Option<PathBuf> = None;
    for dir in std::env::split_paths(paths) {
        let candidate = dir.join("antt");
        if !candidate.is_file() {
            continue;
        }
        let canon = std::fs::canonicalize(&candidate).unwrap_or(candidate);
        if canon.starts_with(&canon_root) {
            refused_in_repo = Some(canon);
            continue;
        }
        return Ok(canon);
    }
    if let Some(in_repo) = refused_in_repo {
        return Err(AnttVerifyStatus::UntrustedRepoBinaryRefused {
            path: in_repo.display().to_string(),
        });
    }
    Err(AnttVerifyStatus::BinaryNotFoundInPath)
}

/// Run opt-in live `antt check` on `target_file` under strict confinement.
#[provable_contracts_macros::contract(
    "verifying-trace-cache-v1.yaml",
    equation = "antt_live_verifier_confinement"
)]
#[must_use]
pub fn antt_proof_status(
    repo_root: &Path,
    target_file: &Path,
    opts: &AnttVerifierOptions,
) -> AnttVerifyStatus {
    if !opts.allow_native_extensions {
        return AnttVerifyStatus::DisabledByDefault;
    }
    let confined_target = match verify_symlink_confined(repo_root, target_file) {
        Ok(p) => p,
        Err(status) => return status,
    };
    let bin = match resolve_external_antt_binary(repo_root, std::env::var_os("PATH").as_deref()) {
        Ok(p) => p,
        Err(status) => return status,
    };
    invoke_antt_check(&bin, &confined_target)
}

fn invoke_antt_check(bin: &Path, target: &Path) -> AnttVerifyStatus {
    match Command::new(bin).arg("check").arg(target).output() {
        Ok(out) if out.status.success() => AnttVerifyStatus::Passed {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        },
        Ok(out) => AnttVerifyStatus::Failed {
            exit_code: out.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        },
        Err(e) => AnttVerifyStatus::Failed {
            exit_code: -1,
            stderr: e.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confinement_refuses_default_in_repo_binary_and_escaping_symlink() {
        let repo = tempfile::tempdir().expect("repo tempdir");
        let outside = tempfile::tempdir().expect("outside tempdir");
        let proof = repo.path().join("proof.antt");
        std::fs::write(&proof, "theorem ok : Unit = unit\n").expect("write proof");

        // 1. Off by default.
        let status = antt_proof_status(repo.path(), &proof, &AnttVerifierOptions::default());
        assert_eq!(status, AnttVerifyStatus::DisabledByDefault);

        // 2. Refuses an `antt` binary inside the audited repository even when on PATH.
        let repo_antt = repo.path().join("antt");
        std::fs::write(&repo_antt, "#!/bin/sh\nexit 0\n").expect("write repo antt");
        let resolved = resolve_external_antt_binary(repo.path(), Some(repo.path().as_os_str()));
        assert!(matches!(
            resolved,
            Err(AnttVerifyStatus::UntrustedRepoBinaryRefused { .. })
        ));

        // 3. Refuses a symlink escaping the repository root.
        let secret = outside.path().join("secret.antt");
        std::fs::write(&secret, "theorem secret : Unit = unit\n").expect("write secret");
        let escape_link = repo.path().join("escape.antt");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, &escape_link).expect("create symlink");
            let confined = verify_symlink_confined(repo.path(), &escape_link);
            assert!(matches!(
                confined,
                Err(AnttVerifyStatus::SymlinkEscapeRefused { .. })
            ));
        }
    }
}
