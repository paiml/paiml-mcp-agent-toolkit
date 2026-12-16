//! Process-unique scratch files for atomic write-then-rename persistence.
//!
//! A fixed scratch name (e.g. `<db>.db.tmp`) lets two concurrent writers
//! build into the same scratch file and rename each other's half-built
//! output into place. Embedding the PID makes the scratch unique per
//! process — but scratch files orphaned by a crashed process then need
//! explicit sweeping, since no later invocation reuses their name.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Stable identifier for this host boot + PID namespace (`<boot_id8>-<pid_ns>`).
///
/// Embedded in scratch filenames so [`sweep_stale_scratch`] only applies its
/// local `/proc/<pid>` liveness check to files created in the same PID
/// namespace on the same host boot. Files from another container or host
/// sharing the directory (or legacy untagged files) fall back to `max_age`.
#[cfg(target_os = "linux")]
fn owner_tag() -> Option<&'static str> {
    use std::sync::OnceLock;
    static TAG: OnceLock<Option<String>> = OnceLock::new();
    TAG.get_or_init(|| {
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        let boot_short: String = boot
            .trim()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect();
        let ns_link = std::fs::read_link("/proc/self/ns/pid").ok()?;
        let ns_str = ns_link.to_string_lossy();
        let ns_id = ns_str
            .split_once('[')
            .and_then(|(_, rest)| rest.strip_suffix(']'))?;
        if boot_short.is_empty() || ns_id.is_empty() {
            return None;
        }
        Some(format!("{boot_short}-{ns_id}"))
    })
    .as_deref()
}

#[cfg(not(target_os = "linux"))]
fn owner_tag() -> Option<&'static str> {
    None
}

/// Build the process-unique scratch path for `target`:
/// `<target_file_name>.tmp.<owner_tag>.<pid>` on Linux (or
/// `<target_file_name>.tmp.<pid>` when no namespace tag is available)
/// in the target's directory.
pub fn scratch_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scratch".to_string());
    let pid = std::process::id();
    let scratch_name = match owner_tag() {
        Some(tag) => format!("{file_name}.tmp.{tag}.{pid}"),
        None => format!("{file_name}.tmp.{pid}"),
    };
    target.with_file_name(scratch_name)
}

/// Whether the writer with `pid` is definitely gone. On Linux a PID with no
/// `/proc/<pid>` entry has exited. Elsewhere this is not checked cheaply, so
/// it answers "alive" and the age guard decides.
#[cfg(target_os = "linux")]
fn pid_is_dead(pid: u32) -> bool {
    !Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(not(target_os = "linux"))]
fn pid_is_dead(_pid: u32) -> bool {
    false
}

/// The PID that [`scratch_path`] embedded in a scratch file name
/// (`<prefix><owner_tag>.<pid>`) when `<owner_tag>` matches `current_tag`.
/// Returns `None` for foreign hosts/namespaces, legacy untagged names, or
/// non-numeric suffixes so the caller falls back to the age guard.
fn scratch_owner_pid(file_name: &str, prefix: &str, current_tag: Option<&str>) -> Option<u32> {
    let tag = current_tag?;
    let rest = file_name.strip_prefix(prefix)?;
    let (file_tag, pid_str) = rest.rsplit_once('.')?;
    if file_tag != tag {
        return None;
    }
    pid_str.parse().ok()
}

/// Remove scratch siblings of `target` (files named `<file_name>.tmp.*`)
/// that are orphaned or stale.
///
/// A scratch file is reclaimed when its writer's PID (in the same host boot
/// and PID namespace) has exited — a killed rebuild otherwise leaves hundreds
/// of MB behind until the age guard expires — or when its mtime is at least
/// `max_age` old. A live writer's scratch, and any fresh scratch written from
/// another host or PID namespace, is spared until `max_age`. Callers sweep
/// before (or after) each save. Best-effort: IO errors are ignored.
pub fn sweep_stale_scratch(target: &Path, max_age: Duration) {
    let Some(file_name) = target.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return;
    };
    let prefix = format!("{file_name}.tmp.");
    let Some(parent) = target.parent() else {
        return;
    };
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let current_tag = owner_tag();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let owner_dead = scratch_owner_pid(&name.to_string_lossy(), &prefix, current_tag)
            .is_some_and(pid_is_dead);
        let is_old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= max_age);
        if owner_dead || is_old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scratch_path_embeds_pid_and_target_name() {
        let p = scratch_path(Path::new("/some/dir/context.db"));
        let name = p
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .to_string();
        assert!(name.starts_with("context.db.tmp."));
        assert!(name.ends_with(&format!(".{}", std::process::id())));
        assert_eq!(p.parent().expect("parent"), Path::new("/some/dir"));
    }

    #[test]
    fn test_sweep_removes_stale_scratch_but_not_target_or_unrelated() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let target = dir.path().join("data.json");
        std::fs::write(&target, "{}").expect("write target");
        let orphan = dir.path().join("data.json.tmp.99999");
        std::fs::write(&orphan, "half-written").expect("write orphan");
        let unrelated = dir.path().join("other.json.tmp.99999");
        std::fs::write(&unrelated, "x").expect("write unrelated");

        // max_age zero treats every matching scratch as stale
        sweep_stale_scratch(&target, Duration::ZERO);

        assert!(!orphan.exists(), "stale scratch must be swept");
        assert!(target.exists(), "target itself must survive");
        assert!(unrelated.exists(), "other targets' scratch must survive");
    }

    #[test]
    fn test_sweep_spares_fresh_scratch_of_a_live_writer() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let target = dir.path().join("data.json");
        // This process is alive, so its scratch is a live writer's.
        let fresh = scratch_path(&target);
        std::fs::write(&fresh, "live writer").expect("write fresh");

        sweep_stale_scratch(&target, Duration::from_secs(3600));

        assert!(fresh.exists(), "fresh scratch (live writer) must be spared");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_sweep_reclaims_fresh_scratch_whose_writer_is_gone() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let target = dir.path().join("context.db");
        let tag = owner_tag().expect("linux /proc should yield an owner tag");
        // Above any kernel pid_max, so no such process can exist in this namespace.
        let orphan = dir.path().join(format!("context.db.tmp.{tag}.4000000000"));
        std::fs::write(&orphan, "killed rebuild").expect("write orphan");

        // Fresh (age guard would spare it), but its writer in this namespace has exited.
        sweep_stale_scratch(&target, Duration::from_secs(3600));

        assert!(
            !orphan.exists(),
            "scratch of a dead writer in the same namespace must be reclaimed"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_sweep_spares_fresh_scratch_from_foreign_namespace_or_host() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let target = dir.path().join("context.db");
        // PID does not exist locally, but tag belongs to a different host/container.
        let foreign = dir
            .path()
            .join("context.db.tmp.deadbeef-9999999999.4000000000");
        std::fs::write(&foreign, "remote container writer").expect("write foreign");

        sweep_stale_scratch(&target, Duration::from_secs(3600));

        assert!(
            foreign.exists(),
            "fresh scratch from another host/namespace must not be deleted by local /proc check"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_sweep_spares_fresh_legacy_untagged_scratch() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let target = dir.path().join("context.db");
        // Legacy format without owner tag: cannot tell if PID is in this namespace.
        let legacy = dir.path().join("context.db.tmp.4000000000");
        std::fs::write(&legacy, "legacy writer").expect("write legacy");

        sweep_stale_scratch(&target, Duration::from_secs(3600));

        assert!(
            legacy.exists(),
            "fresh untagged scratch must fall back to max_age"
        );
    }
}
