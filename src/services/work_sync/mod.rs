//! Work sync engine (goal-mode.md §4.1, §5; PMAT-720).
//!
//! Judges a [`Roadmap`] against a [`GithubSnapshot`] and plans the fixers. It is
//! pure: nothing here touches the network or the file system. The handler fetches
//! the snapshot (or reads one from a file) and executes the plan, so every verdict
//! is reproducible from a JSON file and every fixer is a listed [`Action`] before
//! it is a side effect.
//!
//! The set predicate (§5.1) has tolerance ZERO and three finding classes, reported
//! separately because they have different fixes:
//!
//! * `ORPHAN-ROADMAP` — an open item with no issue, or naming a closed or absent
//!   one. Fixed by `--direction yaml-to-github` (no issue) or `github-to-yaml`
//!   (closed issue: GitHub is authoritative for state, §5.3).
//! * `ORPHAN-GITHUB` — an open issue, not labelled `no-roadmap`, that no open item
//!   names. Fixed by `--direction github-to-yaml`.
//! * `COLLISION` — one issue named by two or more open items. **Never fixed by
//!   the sync** (§5.4): which item is really the issue is a judgement, and a sync
//!   that guesses is how 13 items came to name #612.
//!
//! The field predicate (§5.2) has tolerance TIME: a matched pair whose title or
//! release disagrees is a finding only once `now − max(item.updated,
//! issue.updated_at)` exceeds the grace window. A bound in time, not a count —
//! "up to 3 may disagree" means three items may be wrong forever.
//!
//! "Open" here is every non-terminal status — `planned`, `inprogress`, `blocked`
//! and `review` — because a `blocked` item with no issue is exactly as invisible
//! to GitHub as a `planned` one. The specification names the first two; the enum
//! has four, and a bijection that ignores two of them has a hole.

use crate::models::roadmap::{ItemStatus, Roadmap, RoadmapItem};
use jiff::SignedDuration;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub mod github;
pub mod linkage;

/// Issues carrying this label are outside the roadmap's universe (§5.1, §9).
pub const NO_ROADMAP_LABEL: &str = "no-roadmap";
/// §5.2's default grace window.
pub const DEFAULT_GRACE_MINUTES: i64 = 60;

/// GitHub's open/closed state, as the snapshot records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IssueState {
    Open,
    Closed,
}

/// Why a closed issue was closed (GitHub's `stateReason`). `NotPlanned` maps to a
/// `cancelled` item (§9: closed `wontfix` is terminal and legal); anything else
/// to `completed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    Completed,
    NotPlanned,
    Duplicate,
}

/// One issue as the snapshot saw it. Pull requests are never in a snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueSnapshot {
    pub number: u64,
    pub title: String,
    pub state: IssueState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_reason: Option<CloseReason>,
    #[serde(default)]
    pub labels: Vec<String>,
    /// The milestone's exact title — the release key (§4.1), never prefixed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    pub updated_at: Timestamp,
    /// How many sub-issues the issue has — GitHub's native relation, the only
    /// epic membership goal-mode.md §4.3 accepts. The live reader measures it
    /// for issues labelled `epic`; `None` is "not measured", never zero
    /// (doctrine 2), and a snapshot written before the field reads as `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_issues: Option<u64>,
}

impl IssueSnapshot {
    /// Member of **G** (§5.1): open and not labelled `no-roadmap`.
    pub fn in_universe(&self) -> bool {
        self.state == IssueState::Open && !self.labels.iter().any(|l| l == NO_ROADMAP_LABEL)
    }

    /// Labelled `epic` (§4.3) — open or closed; the epic leg judges the state.
    pub fn is_epic(&self) -> bool {
        self.labels
            .iter()
            .any(|l| l == crate::services::spec_epic::EPIC_LABEL)
    }
}

/// One milestone as the snapshot saw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MilestoneSnapshot {
    pub title: String,
    pub state: IssueState,
}

/// Everything the engine needs from GitHub, taken at one instant. Written and
/// read as JSON so a run can be replayed without the network.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GithubSnapshot {
    pub repo: String,
    pub taken_at: Timestamp,
    pub issues: Vec<IssueSnapshot>,
    #[serde(default)]
    pub milestones: Vec<MilestoneSnapshot>,
}

impl GithubSnapshot {
    /// Parse a snapshot written by [`GithubSnapshot::to_json`] (or by hand, for a control).
    pub fn from_json(text: &str) -> anyhow::Result<Self> {
        serde_json::from_str(text).map_err(|e| anyhow::anyhow!("snapshot is not valid JSON: {e}"))
    }

    /// Serialize for replay.
    pub fn to_json(&self) -> anyhow::Result<String> {
        serde_json::to_string_pretty(self).map_err(Into::into)
    }

    /// The issue with this number, open or closed.
    pub fn issue(&self, number: u64) -> Option<&IssueSnapshot> {
        self.issues.iter().find(|i| i.number == number)
    }

    /// The numbers of every issue labelled `epic`, ascending — the ones whose
    /// sub-issue counts the live reader measures.
    pub fn epic_numbers(&self) -> Vec<u64> {
        let mut out: Vec<u64> = self
            .issues
            .iter()
            .filter(|i| i.is_epic())
            .map(|i| i.number)
            .collect();
        out.sort_unstable();
        out
    }

    /// Record measured sub-issue counts on the issues they name; an issue the
    /// map does not name keeps `None`.
    pub fn fill_sub_issues(&mut self, counts: &BTreeMap<u64, u64>) {
        for issue in &mut self.issues {
            if let Some(n) = counts.get(&issue.number) {
                issue.sub_issues = Some(*n);
            }
        }
    }
}

/// The clock and the grace window (§5.2). Passed in, never read from the wall
/// inside the engine, so a verdict can be replayed.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub now: Timestamp,
    pub grace: SignedDuration,
}

impl Settings {
    pub fn new(now: Timestamp, grace_minutes: i64) -> Self {
        Self {
            now,
            grace: SignedDuration::from_mins(grace_minutes),
        }
    }
}

/// Why an open item is an `ORPHAN-ROADMAP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OrphanReason {
    /// `github_issue: null`.
    NoIssue,
    /// The issue exists and is closed.
    IssueClosed,
    /// No issue with that number is in the snapshot.
    IssueAbsent,
    /// The issue is open but carries the `no-roadmap` label, so it is outside
    /// **G** (§5.1): the item points out of the universe. Quorum finding, PMAT-720.
    IssueExcluded,
}

/// Which field of a matched pair disagrees (§5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriftField {
    Title,
    /// `item.release` vs the issue's milestone title — the projection is stale (§4.1).
    Release,
}

impl DriftField {
    /// The field as the spec and the roadmap spell it.
    pub fn name(&self) -> &'static str {
        match self {
            DriftField::Title => "title",
            DriftField::Release => "release",
        }
    }
}

/// One finding. The JSON `class` tag is the spec's name for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "class", rename_all = "SCREAMING-KEBAB-CASE")]
pub enum Finding {
    OrphanRoadmap {
        id: String,
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        github_issue: Option<u64>,
        reason: OrphanReason,
    },
    OrphanGithub {
        number: u64,
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        milestone: Option<String>,
    },
    Collision {
        number: u64,
        ids: Vec<String>,
    },
    Drift {
        id: String,
        number: u64,
        field: DriftField,
        roadmap: String,
        github: String,
        age_minutes: i64,
    },
}

impl Finding {
    /// One line of plain text, the same wording wherever the finding is shown:
    /// the class word first, then the item id and/or `#number`, then the reason.
    /// No colour and no padding here — this engine is pure, and a comply
    /// message or a JSON report must never carry a terminal escape; the
    /// `pmat work sync` printer paints the class word itself.
    pub fn render(&self) -> String {
        match self {
            Finding::Collision { number, ids } => format!(
                "COLLISION #{number} is named by {} ({} items)",
                ids.join(", "),
                ids.len()
            ),
            Finding::OrphanRoadmap {
                id,
                github_issue,
                reason,
                ..
            } => {
                let why = Self::orphan_reason_text(*reason, *github_issue);
                format!("ORPHAN-ROADMAP {id}: {why}")
            }
            Finding::OrphanGithub { number, title, .. } => {
                format!("ORPHAN-GITHUB #{number}: {title}")
            }
            Finding::Drift {
                id,
                number,
                field,
                roadmap,
                github,
                age_minutes,
            } => format!(
                "DRIFT {id} <-> #{number} {}: roadmap {roadmap:?} vs GitHub {github:?} ({age_minutes} min, past the grace window)",
                field.name()
            ),
        }
    }

    /// Why an item is an orphan, naming its issue as `#n` (or `?` when it has
    /// none).
    fn orphan_reason_text(reason: OrphanReason, github_issue: Option<u64>) -> String {
        let issue = github_issue.map_or_else(|| "?".to_string(), |n| format!("#{n}"));
        match reason {
            OrphanReason::NoIssue => "no issue".to_string(),
            OrphanReason::IssueClosed => format!("{issue} is closed"),
            OrphanReason::IssueAbsent => format!("{issue} does not exist on GitHub"),
            OrphanReason::IssueExcluded => format!("{issue} is labelled no-roadmap"),
        }
    }

    /// The spec's class name: `ORPHAN-ROADMAP`, `ORPHAN-GITHUB`, `COLLISION`, `DRIFT`.
    pub fn class(&self) -> &'static str {
        match self {
            Finding::OrphanRoadmap { .. } => "ORPHAN-ROADMAP",
            Finding::OrphanGithub { .. } => "ORPHAN-GITHUB",
            Finding::Collision { .. } => "COLLISION",
            Finding::Drift { .. } => "DRIFT",
        }
    }
}

/// The verdict of one [`check`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncReport {
    /// |R|: items with a non-terminal status.
    pub open_items: usize,
    /// |G|: open issues not labelled `no-roadmap`.
    pub open_issues: usize,
    /// Pairs (open item, open issue) with exactly one owner.
    pub matched: usize,
    /// Field disagreements inside the grace window: counted, not findings.
    pub tolerated: usize,
    pub findings: Vec<Finding>,
}

impl SyncReport {
    /// §5.1 and §5.2 both hold.
    pub fn is_coherent(&self) -> bool {
        self.findings.is_empty()
    }

    /// How many findings carry this class (see [`Finding::class`]).
    pub fn count(&self, class: &str) -> usize {
        self.findings.iter().filter(|f| f.class() == class).count()
    }
}

/// Member of **R** (§5.1): every non-terminal status.
pub fn is_open(item: &RoadmapItem) -> bool {
    !matches!(item.status, ItemStatus::Completed | ItemStatus::Cancelled)
}

include!("reconcile.rs");

#[cfg(test)]
mod tests;

#[cfg(test)]
mod linkage_tests;
