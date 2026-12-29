/// Judge the roadmap against the snapshot. Pure; deterministic order.
pub fn check(roadmap: &Roadmap, snapshot: &GithubSnapshot, settings: &Settings) -> SyncReport {
    let open_items: Vec<&RoadmapItem> = roadmap.roadmap.iter().filter(|i| is_open(i)).collect();
    let issues: Vec<&IssueSnapshot> = snapshot.issues.iter().filter(|i| i.in_universe()).collect();

    let mut named_issues: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    for item in &open_items {
        if let Some(n) = item.github_issue {
            named_issues.entry(n).or_default().insert(item.id.clone());
        }
    }
    let mut findings = collisions(&named_issues);

    let collided: BTreeSet<&String> = named_issues.values().filter(|ids| ids.len() >= 2).flatten().collect();
    let mut orphans = Vec::new();
    let mut matched = Vec::new();
    for item in open_items.iter().copied().filter(|item| !collided.contains(&item.id)) {
        match issue_of(item, snapshot) {
            Ok(issue) => matched.push((item, issue)),
            Err(reason) => orphans.push((item, reason)),
        }
    }
    orphans.sort_by_key(|(item, _)| &item.id);
    findings.extend(orphans.into_iter().map(|(item, reason)| Finding::OrphanRoadmap {
        id: item.id.clone(),
        title: item.title.clone(),
        github_issue: item.github_issue,
        reason,
    }));

    let mut unnamed: Vec<_> = issues.iter().filter(|i| !named_issues.contains_key(&i.number)).collect();
    unnamed.sort_by_key(|issue| issue.number);
    findings.extend(unnamed.into_iter().map(|issue| Finding::OrphanGithub {
        number: issue.number,
        title: issue.title.clone(),
        milestone: issue.milestone.clone(),
    }));

    let mut report = SyncReport {
        open_items: open_items.len(),
        open_issues: issues.len(),
        matched: matched.len(),
        ..SyncReport::default()
    };
    matched.sort_by_key(|(item, _)| &item.id);
    for (item, issue) in matched {
        let differs = drift(item, issue);
        let age_minutes = minutes_since_change(item, issue, settings);
        if age_minutes < settings.grace.as_mins() {
            report.tolerated += differs.len();
            continue;
        }
        findings.extend(differs.into_iter().map(|(field, roadmap, github)| Finding::Drift {
            id: item.id.clone(),
            number: issue.number,
            field,
            roadmap,
            github,
            age_minutes,
        }));
    }
    report.findings = findings;
    report
}

/// An issue that several items name.
fn collisions(named_issues: &BTreeMap<u64, BTreeSet<String>>) -> Vec<Finding> {
    let shared = named_issues.iter().filter(|(_, ids)| ids.len() >= 2);
    shared
        .map(|(number, ids)| Finding::Collision {
            number: *number,
            ids: ids.iter().cloned().collect(),
        })
        .collect()
}

/// The open issue of an item, or why it has none.
fn issue_of<'a>(item: &RoadmapItem, snapshot: &'a GithubSnapshot) -> Result<&'a IssueSnapshot, OrphanReason> {
    let number = item.github_issue.ok_or(OrphanReason::NoIssue)?;
    let issue = snapshot.issue(number).ok_or(OrphanReason::IssueAbsent)?;
    if issue.state == IssueState::Closed {
        Err(OrphanReason::IssueClosed)
    } else if !issue.in_universe() {
        Err(OrphanReason::IssueExcluded)
    } else {
        Ok(issue)
    }
}

/// The fields that differ, with the value of the roadmap and the one of GitHub.
fn drift(item: &RoadmapItem, issue: &IssueSnapshot) -> Vec<(DriftField, String, String)> {
    let mut differs = Vec::new();
    if item.title.trim() != issue.title.trim() {
        differs.push((DriftField::Title, item.title.clone(), issue.title.clone()));
    }
    if item.release != issue.milestone {
        let milestone = |m: &Option<String>| m.clone().unwrap_or_default();
        differs.push((DriftField::Release, milestone(&item.release), milestone(&issue.milestone)));
    }
    differs
}

/// How long ago one of the two sides changed. Without a readable date: forever.
fn minutes_since_change(item: &RoadmapItem, issue: &IssueSnapshot, settings: &Settings) -> i64 {
    item.updated.parse::<Timestamp>().map_or(i64::MAX, |updated| {
        (settings.now - updated.max(issue.updated_at)).as_mins()
    })
}

/// Which side the fixers write to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    YamlToGithub,
    GithubToYaml,
    Full,
}

/// One fixer step. The engine lists them; the handler performs them, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum Action {
    /// yaml→github: open an issue for an open item that has none. Performed by
    /// the handler (network); followed by a [`Action::LinkIssue`].
    CreateIssue { id: String, title: String },
    /// Record the number of an issue the handler just created.
    LinkIssue { id: String, number: u64 },
    /// github→yaml: an open issue no item names becomes a `GH-<n>` item.
    CreateItem {
        number: u64,
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        release: Option<String>,
    },
    /// github→yaml: the issue is closed, so the item is terminal (§5.3).
    CloseItem {
        id: String,
        number: u64,
        status: ItemStatus,
    },
    /// github→yaml: project the milestone title into `release` (§4.1).
    SetRelease {
        id: String,
        number: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        release: Option<String>,
    },
    /// Nothing is done, and this is why. Every collided item gets one.
    Skip { id: String, reason: String },
}

/// Plan the fixers for `direction` from a report. Pure.
pub fn plan(
    _roadmap: &Roadmap,
    snapshot: &GithubSnapshot,
    report: &SyncReport,
    direction: Direction,
) -> Vec<Action> {
    let steps = report.findings.iter().map(|finding| match finding {
        Finding::Collision { ids, number } => plan_collision(ids, *number),
        Finding::OrphanRoadmap { id, title, github_issue, reason } => {
            vec![plan_orphan(id, title, *github_issue, *reason, snapshot, direction)]
        }
        Finding::OrphanGithub { number, title, milestone } => vec![if writes_roadmap(direction) {
            Action::CreateItem {
                number: *number,
                title: title.clone(),
                release: milestone.clone(),
            }
        } else {
            skip(&format!("#{number}"), ON_THE_ROADMAP_SIDE)
        }],
        Finding::Drift { id, number, field, .. } => {
            vec![plan_drift(id, *number, *field, snapshot, direction)]
        }
    });
    steps.flatten().collect()
}

const ON_THE_ROADMAP_SIDE: &str = "the fix is on the roadmap side — run --direction github-to-yaml";

fn writes_roadmap(direction: Direction) -> bool {
    matches!(direction, Direction::GithubToYaml | Direction::Full)
}

fn skip(id: &str, reason: impl Into<String>) -> Action {
    Action::Skip {
        id: id.to_string(),
        reason: reason.into(),
    }
}

fn plan_collision(ids: &[String], number: u64) -> Vec<Action> {
    let step = |id: &String| {
        let others: Vec<String> = ids.iter().filter(|x| *x != id).cloned().collect();
        let others = others.join(", ");
        skip(id, format!("COLLISION with #{number} (§5.4): also named by {others}"))
    };
    ids.iter().map(step).collect()
}

fn plan_orphan(
    id: &str,
    title: &str,
    issue: Option<u64>,
    reason: OrphanReason,
    snapshot: &GithubSnapshot,
    direction: Direction,
) -> Action {
    let n = issue.unwrap_or_default();
    match reason {
        OrphanReason::NoIssue if direction == Direction::GithubToYaml => {
            skip(id, "no issue — run --direction yaml-to-github to open one")
        }
        OrphanReason::NoIssue => Action::CreateIssue {
            id: id.to_string(),
            title: title.to_string(),
        },
        OrphanReason::IssueClosed if writes_roadmap(direction) => {
            let state = snapshot.issue(n).and_then(|issue| issue.state_reason);
            Action::CloseItem {
                id: id.to_string(),
                number: n,
                status: match state {
                    Some(CloseReason::NotPlanned) => ItemStatus::Cancelled,
                    _ => ItemStatus::Completed,
                },
            }
        }
        OrphanReason::IssueClosed => skip(
            id,
            format!("#{n} is closed and GitHub is authoritative for state (§5.3) — run --direction github-to-yaml"),
        ),
        OrphanReason::IssueAbsent => skip(
            id,
            format!("#{n} does not exist on GitHub — a human decides whether the number is a typo or the item is stale"),
        ),
        OrphanReason::IssueExcluded => skip(
            id,
            format!("#{n} carries the no-roadmap label, so it is outside the universe (§5.1) — a human removes the label or cancels the item"),
        ),
    }
}

fn plan_drift(
    id: &str,
    number: u64,
    field: DriftField,
    snapshot: &GithubSnapshot,
    direction: Direction,
) -> Action {
    match field {
        DriftField::Release if writes_roadmap(direction) => Action::SetRelease {
            id: id.to_string(),
            number,
            release: snapshot.issue(number).and_then(|issue| issue.milestone.clone()),
        },
        DriftField::Release => skip(id, ON_THE_ROADMAP_SIDE),
        DriftField::Title => skip(
            id,
            "the title differs and no side is authoritative for it (§5.3): reported, never written",
        ),
    }
}

/// Apply the roadmap-side actions (`LinkIssue`, `CreateItem`, `CloseItem`,
/// `SetRelease`) to `roadmap`; `CreateIssue` and `Skip` are no-ops here. Returns
/// how many actions changed something. Every touched item gets `updated = now`.
pub fn apply_to_roadmap(roadmap: &mut Roadmap, actions: &[Action], now: Timestamp) -> usize {
    let mut count = 0;
    let now_str = now.to_string();

    for action in actions {
        match action {
            Action::LinkIssue { id, number } => {
                if let Some(item) = roadmap.roadmap.iter_mut().find(|i| &i.id == id) {
                    item.github_issue = Some(*number);
                    item.updated = now_str.clone();
                    count += 1;
                }
            }
            Action::CreateItem {
                number,
                title,
                release,
            } => {
                let id = format!("GH-{}", number);
                if !roadmap.roadmap.iter().any(|i| i.id == id) {
                    let mut item = RoadmapItem::from_github_issue(*number, title.clone());
                    item.release = release.clone();
                    item.created = now_str.clone();
                    item.updated = now_str.clone();
                    roadmap.roadmap.push(item);
                    count += 1;
                }
            }
            Action::CloseItem {
                id,
                number: _,
                status,
            } => {
                if let Some(item) = roadmap.roadmap.iter_mut().find(|i| &i.id == id) {
                    item.status = *status;
                    item.updated = now_str.clone();
                    count += 1;
                }
            }
            Action::SetRelease {
                id,
                number: _,
                release,
            } => {
                if let Some(item) = roadmap.roadmap.iter_mut().find(|i| &i.id == id) {
                    item.release = release.clone();
                    item.updated = now_str.clone();
                    count += 1;
                }
            }
            Action::CreateIssue { .. } | Action::Skip { .. } => {}
        }
    }
    count
}


