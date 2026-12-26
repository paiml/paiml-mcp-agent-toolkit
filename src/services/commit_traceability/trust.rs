//! PMAT-1356: which untrailered commits CB-2113 excuses.
//!
//! A GitHub app (dependabot) composes its own commit message and cannot add a
//! `Pmat-Ticket:` trailer, so a rule that demands one holds every bot PR red
//! forever. The absence is excused for a commit that BOTH
//! * names a GitHub app as its author (`<id>+<slug>[bot]@users.noreply.github.com`), and
//! * carries a good signature by a pinned trust anchor — in production
//!   GitHub's web-flow key, vendored as `github-web-flow.asc`.
//!
//! The author alone is free to forge (`git commit --author=…`); the signature
//! is not. Verification is offline: the vendored key is imported into a
//! throwaway GNUPGHOME and `git log` reads `%G?`/`%GP` against it. When gpg
//! is missing or the import fails, nothing is excused (fail closed).

use std::path::{Path, PathBuf};
use std::process::Command;

/// A trust anchor: armored public keys and the primary fingerprints pinned
/// out of them. A key in the armor that is not pinned is not trusted.
#[derive(Debug, Clone, Copy)]
pub struct Trust<'a> {
    pub armored_keys: &'a str,
    pub fingerprints: &'a [&'a str],
}

/// GitHub's web-flow signing key (`https://github.com/web-flow.gpg`). The
/// current key is pinned; the one that expired 2024-01-16 is in the armor
/// but not pinned.
pub const GITHUB_WEB_FLOW: Trust<'static> = Trust {
    armored_keys: include_str!("github-web-flow.asc"),
    fingerprints: &["968479A1AFF927E37D1A566BB5690EEEBB952194"],
};

/// `<digits>+<slug>[bot]@users.noreply.github.com`, the address GitHub mints
/// for app accounts only.
pub(crate) fn is_app_noreply(email: &str) -> bool {
    let Some(local) = email.strip_suffix("[bot]@users.noreply.github.com") else {
        return false;
    };
    let Some((id, slug)) = local.split_once('+') else {
        return false;
    };
    !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
        && !slug.is_empty()
        && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A GNUPGHOME holding only the anchor's keys, removed on drop.
pub(super) struct Keyring {
    pub(super) home: PathBuf,
    fingerprints: Vec<String>,
}

impl Drop for Keyring {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Keyring {
    /// Import `trust` into a fresh GNUPGHOME; `None` when gpg cannot.
    pub(super) fn import(trust: &Trust<'_>) -> Option<Keyring> {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("pmat-cb2113-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).ok()?;
        let ring = Keyring {
            home,
            fingerprints: trust
                .fingerprints
                .iter()
                .map(|f| f.to_ascii_uppercase())
                .collect(),
        };
        restrict(&ring.home);
        let key = ring.home.join("anchor.asc");
        std::fs::write(&key, trust.armored_keys).ok()?;
        // Public keys need no agent, and one would outlive a pmat that is killed (GH-2704).
        let ok = Command::new("gpg")
            .env("GNUPGHOME", &ring.home)
            .args(["--batch", "--quiet", "--no-autostart", "--import"])
            .arg(&key)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        ok.then_some(ring)
    }

    /// A good signature (`G`, or `U`: good, owner trust unset) by a pinned key.
    pub(super) fn signed_by_anchor(&self, status: &str, primary_fpr: &str) -> bool {
        matches!(status, "G" | "U")
            && self
                .fingerprints
                .iter()
                .any(|f| f.eq_ignore_ascii_case(primary_fpr))
    }
}

#[cfg(unix)]
fn restrict(home: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(home, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn restrict(_home: &Path) {}
