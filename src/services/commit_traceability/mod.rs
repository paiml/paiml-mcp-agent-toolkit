//! CB-2113 — commit traceability: every non-merge commit in the range under
//! judgement carries a `Pmat-Ticket:` trailer naming a real, non-terminal
//! roadmap item (`docs/specifications/goal-mode.md` §7, §8.4, §9).
//!
//! The `commit-msg` hook refuses an untrailered commit at the point of action,
//! but a hook only exists where it was installed. This module is the CI
//! backstop for the uninstalled hook: it reads git, not the hook.
//!
//! Which commits are judged is decided by where HEAD sits (§8.4). On a branch
//! that is not the default branch — every pull request, every merge-queue
//! entry — the range is `merge-base(base, HEAD)..HEAD`, the commits the pull
//! request would add. On the default branch itself the commits since the
//! latest `v*` tag are COUNTED and reported but not judged: until merges are
//! restricted to merge commits a squash rewrites the trailers, so master
//! cannot be held to a property its merge method does not preserve. That
//! verdict is `not_applicable`, printed with the count, never a silent pass.
//!
//! Offline by construction (goal-mode.md doctrine 4): `git` and the roadmap
//! file, nothing else.
//!
//! Engine only. The comply check that reports it is
//! `src/cli/handlers/comply_handlers/check_handlers/check_traceability.rs`.

use std::path::Path;
use std::process::Command;

mod git;
mod judge;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_bot;
pub(crate) mod trust;

use git::{resolve_base, run_git, run_git_env, run_git_raw};
use judge::judge_log;
pub use trust::{Trust, GITHUB_WEB_FLOW};

/// The roadmap the trailer ids are resolved against.
pub const ROADMAP_PATH: &str = "docs/roadmaps/roadmap.yaml";

/// The fragments laid over [`ROADMAP_PATH`] (one row per file).
const ENTRIES_DIR: &str = "docs/roadmaps/entries/";

/// The trailer key, exactly as `git interpret-trailers` spells it.
pub const TRAILER_KEY: &str = "Pmat-Ticket";

/// Environment variable GitHub Actions sets on `pull_request` runs, naming
/// the base branch. Read by [`measure`]; [`measure_against`] takes it as an
/// argument so tests never touch the process environment.
pub const BASE_REF_ENV: &str = "GITHUB_BASE_REF";

/// Whether the two inputs exist at all. A project with neither a repository
/// nor a roadmap has nothing for this rule to read, which is a structural
/// absence (Skip), not a measurement failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inputs {
    /// `project_path` is not inside a git work tree.
    NotGit,
    /// A repository that has never committed `docs/roadmaps/roadmap.yaml`: a
    /// structural absence, not a measurement failure.
    NoRoadmap,
    /// `docs/roadmaps/roadmap.yaml` was committed and is now gone — from the
    /// working tree, or removed in history. Deleting a gate's input is not a
    /// way of passing it (the line CB-2102 draws for its own input), so the
    /// check FAILS on this rather than skipping.
    RoadmapDeleted,
    /// Both present; [`measure`] can run.
    Ready,
}

/// Which commits were judged, and against what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Range {
    /// HEAD is not the default branch: the commits `merge_base..HEAD` would add
    /// to `base`.
    PullRequest {
        /// The ref the base was resolved to (`origin/master`, `master`, …).
        base: String,
        /// Full hash of `merge-base(base, HEAD)`.
        merge_base: String,
    },
    /// HEAD is the default branch: `since..HEAD` is counted, not judged (§8.4).
    DefaultBranch {
        /// The latest `v*` tag, or `None` when the repository has none.
        since: Option<String>,
    },
}

/// Why one commit fails the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// No `Pmat-Ticket:` trailer at all.
    NoTrailer,
    /// A trailer names an id the roadmap does not contain.
    UnknownTicket(String),
    /// A trailer names an item that is already `completed` or `cancelled`.
    TerminalTicket { id: String, status: String },
}

/// One commit, one violation. A commit with two bad trailers yields two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Full hash.
    pub hash: String,
    /// First line of the message.
    pub subject: String,
    pub violation: Violation,
}

/// The measurement. `findings` is empty in [`Range::DefaultBranch`] mode by
/// construction — those commits are counted, not judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measurement {
    pub range: Range,
    /// Non-merge commits in the range.
    pub commits: usize,
    /// Of those, how many carry at least one `Pmat-Ticket:` trailer.
    pub trailered: usize,
    /// Of those, how many carry NO trailer and are excused: authored by a
    /// GitHub app and signed by the trust anchor (PMAT-1356). Always 0 in
    /// [`Range::DefaultBranch`] mode.
    pub exempt: usize,
    pub findings: Vec<Finding>,
}

impl Measurement {
    /// True when the range was judged and nothing in it violates the rule. A
    /// default-branch measurement is never `clean` — it was not judged.
    pub fn clean(&self) -> bool {
        matches!(self.range, Range::PullRequest { .. }) && self.findings.is_empty()
    }
}

/// Are the inputs there?
pub fn inputs(project_path: &Path) -> Inputs {
    let out = Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args(["rev-parse", "--is-inside-work-tree"])
        .env("LC_ALL", "C")
        .output();
    if match out {
        Ok(o) => !o.status.success(),
        Err(_) => true,
    } {
        return Inputs::NotGit;
    }
    if !project_path.join(ROADMAP_PATH).exists() {
        // Never committed ⇒ absent by design. Committed at any point ⇒ deleted.
        // An unreadable history is treated as "never": the fail-closed arm
        // belongs to the deletion, and a repository with no history at all has
        // nothing to have deleted.
        return match crate::services::metrics_ratchet::history::was_ever_committed(
            project_path,
            ROADMAP_PATH,
        ) {
            Ok(true) => Inputs::RoadmapDeleted,
            Ok(false) | Err(_) => Inputs::NoRoadmap,
        };
    }
    Inputs::Ready
}

/// Measure, resolving the base from [`BASE_REF_ENV`] when it is set and from
/// the default branch otherwise.
///
/// `Err` is *not measured* — git failed, no base ref resolves, or the roadmap
/// does not parse — and the caller must FAIL on it (goal-mode.md doctrine 2).
pub fn measure(project_path: &Path) -> Result<Measurement, String> {
    let env_base = std::env::var(BASE_REF_ENV)
        .ok()
        .filter(|s| !s.trim().is_empty());
    measure_against(project_path, env_base.as_deref())
}

/// [`measure`] with the base branch named explicitly (`None` = discover it:
/// `origin/HEAD`, then `origin/master`, `origin/main`, `master`, `main`).
pub fn measure_against(project_path: &Path, base: Option<&str>) -> Result<Measurement, String> {
    measure_against_trusting(project_path, base, &GITHUB_WEB_FLOW)
}

/// [`measure_against`] with the trust anchor for the PMAT-1356 exemption named
/// explicitly (tests mint their own key; production pins GitHub's).
pub fn measure_against_trusting(
    project_path: &Path,
    base: Option<&str>,
    trust: &Trust<'_>,
) -> Result<Measurement, String> {
    let resolved_base = resolve_base(project_path, base)?;

    let head_commit = run_git(project_path, &["rev-parse", "HEAD"])?;
    let base_commit = run_git(
        project_path,
        &["rev-parse", &format!("{resolved_base}^{{commit}}")],
    )?;
    let current_branch =
        run_git(project_path, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    let base_short = resolved_base
        .strip_prefix("origin/")
        .unwrap_or(&resolved_base);

    let is_default_branch = head_commit == base_commit || current_branch == base_short;

    if is_default_branch {
        default_branch_mode(project_path)
    } else {
        pr_mode(project_path, resolved_base, trust)
    }
}

/// `(commits, trailered)` over `git log` lines of `\x1f`-separated hash,
/// subject and trailer values: every non-blank line is a commit, and it is
/// trailered when its third field names at least one non-empty ticket id.
fn count_trailered(log: &str) -> (usize, usize) {
    let mut commits = 0;
    let mut trailered = 0;
    for line in log.split('\n').filter(|l| !l.trim().is_empty()) {
        commits += 1;
        let names_a_ticket = line
            .split('\x1f')
            .nth(2)
            .is_some_and(|tr| tr.split(',').any(|id| !id.trim().is_empty()));
        if names_a_ticket {
            trailered += 1;
        }
    }
    (commits, trailered)
}

fn default_branch_mode(project_path: &Path) -> Result<Measurement, String> {
    let since = run_git(
        project_path,
        &["describe", "--tags", "--abbrev=0", "--match", "v*", "HEAD"],
    )
    .ok();

    let range_arg = if let Some(ref s) = since {
        format!("{s}..HEAD")
    } else {
        "HEAD".to_string()
    };

    let commits_out = run_git(
        project_path,
        &[
            "log",
            "--no-merges",
            "--format=%H%x1f%s%x1f%(trailers:key=Pmat-Ticket,valueonly,separator=%x2c)",
            &range_arg,
        ],
    )?;
    let (commits, trailered) = count_trailered(&commits_out);

    Ok(Measurement {
        range: Range::DefaultBranch { since },
        commits,
        trailered,
        exempt: 0,
        findings: vec![],
    })
}

/// `git show rev:path`, byte for byte (a fragment's indent and final newline
/// are part of what `aggregate` checks).
fn show_at(project_path: &Path, rev: &str, path: &str) -> Option<String> {
    run_git_raw(project_path, &["show", &format!("{rev}:{path}")]).ok()
}

/// The roadmap as `RoadmapService::load` reads it, but at `rev`: `roadmap.yaml`
/// with every `entries/` fragment aggregated over it. `None` when the base
/// roadmap or a fragment cannot be read, or the fragments do not aggregate.
fn roadmap_view_at(project_path: &Path, rev: &str) -> Option<String> {
    let base = show_at(project_path, rev, ROADMAP_PATH)?;
    let listing = run_git(project_path, &["ls-tree", "--name-only", rev, ENTRIES_DIR]).ok()?;
    let mut fragments = Vec::new();
    for path in listing.lines().filter(|p| p.ends_with(".yaml")) {
        let id = path.rsplit('/').next()?.trim_end_matches(".yaml");
        fragments.push((id.to_string(), show_at(project_path, rev, path)?));
    }
    crate::services::roadmap_fragments::aggregate(&base, &fragments).ok()
}

/// Ids the roadmap view at `rev` (`roadmap.yaml` overlaid by `entries/`
/// fragments) holds in a non-terminal status; empty when that view cannot be
/// read or parsed.
fn open_ids_at(project_path: &Path, rev: &str) -> std::collections::HashSet<String> {
    use crate::models::roadmap::{ItemStatus, Roadmap};
    roadmap_view_at(project_path, rev)
        .and_then(|text| serde_yaml_ng::from_str::<Roadmap>(&text).ok())
        .map(|rm| {
            rm.roadmap
                .into_iter()
                .filter(|i| !matches!(i.status, ItemStatus::Completed | ItemStatus::Cancelled))
                .map(|i| i.id)
                .collect()
        })
        .unwrap_or_default()
}

fn pr_mode(
    project_path: &Path,
    resolved_base: String,
    trust: &Trust<'_>,
) -> Result<Measurement, String> {
    let merge_base = run_git(project_path, &["merge-base", &resolved_base, "HEAD"])?;
    // PMAT-1356: with the anchor imported, each line also carries the author
    // email and the signature status/primary fingerprint, read against a
    // keyring that holds nothing but the anchor. Without it, nothing is
    // excused and gpg is never consulted.
    let keyring = trust::Keyring::import(trust);
    let format = if keyring.is_some() {
        "--format=%H%x1f%s%x1f%(trailers:key=Pmat-Ticket,valueonly,separator=%x2c)%x1f%ae%x1f%G?%x1f%GP"
    } else {
        "--format=%H%x1f%s%x1f%(trailers:key=Pmat-Ticket,valueonly,separator=%x2c)"
    };
    let envs: Vec<(&str, &std::ffi::OsStr)> = keyring
        .iter()
        .map(|k| ("GNUPGHOME", k.home.as_os_str()))
        .collect();
    let commits_out = run_git_env(
        project_path,
        &["log", "--no-merges", format, &format!("{merge_base}..HEAD")],
        &envs,
    )?;

    let rm_path = project_path.join(ROADMAP_PATH);
    let roadmap = crate::services::roadmap_service::RoadmapService::new(rm_path)
        .load()
        .map_err(|e| format!("roadmap parse error: {}", e))?;
    let roadmap_map: std::collections::HashMap<_, _> = roadmap
        .roadmap
        .into_iter()
        .map(|item| (item.id, item.status))
        .collect();
    let open_at_base = open_ids_at(project_path, &merge_base);

    let excused = |email: &str, status: &str, fpr: &str| {
        keyring
            .as_ref()
            .is_some_and(|k| trust::is_app_noreply(email) && k.signed_by_anchor(status, fpr))
    };
    let j = judge_log(&commits_out, &roadmap_map, &open_at_base, &excused);

    Ok(Measurement {
        range: Range::PullRequest {
            base: resolved_base,
            merge_base,
        },
        commits: j.commits,
        trailered: j.trailered,
        exempt: j.exempt,
        findings: j.findings,
    })
}
