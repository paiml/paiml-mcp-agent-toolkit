// Included from check.rs — do NOT add `use` imports or `#!` attributes here.

/// CB-2111: Spec Reviews (goal-mode.md §6, §7 row CB-2111; invariant E.1 —
/// every `active` spec has a review artifact whose hash matches and whose
/// roles all PASS).
///
/// The rule reads a FILE per active spec, `docs/audits/spec-<slug>-review.json`,
/// and never invokes a model (§6.1), so it runs offline, forks included. The
/// judgement is `services::spec_review::judge`; the specs are `list_specs`, and
/// their front-matter is `services::spec_epic`'s parse leg, so the vendor roles
/// a spec's `vendors:` adds are the ones CB-2110 reads. A spec whose
/// front-matter does not parse cannot say which roles its review needs:
/// UNJUDGEABLE, never skipped. `historical` and `superseded` specs are exempt,
/// and every verdict names them. A `docs/specifications` that was committed
/// and is now gone is `not_measured`, never Skip (§12).
///
/// What it buys, exactly (§6.2): a skipped review becomes an auditable lie
/// somebody wrote down instead of an omission nobody can see. It is not
/// evidence that the review happened.
pub(crate) fn check_spec_reviews(project_path: &Path) -> ComplianceCheck {
    use crate::services::spec_epic::{parse_specs, SpecStatus, SPECS_DIR};
    use crate::services::spec_review::ReviewFinding;

    let name = "CB-2111: Spec Reviews";
    let not_measured = |what: String| {
        ComplianceCheck::fail(
            name,
            format!("not_measured: {what} — an input the rule expected and could not read is a failure, not a pass (goal-mode.md doctrine 2)"),
        )
    };
    let specs = match list_specs(project_path) {
        Ok(specs) => specs,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return not_measured(format!("docs/specifications could not be read: {e}")),
    };
    if specs.is_empty() {
        // The line CB-2110 draws: never committed ⇒ absent by design (Skip);
        // committed and now gone ⇒ deleting a gate's input is not a way of
        // passing it. An unreadable history is treated as "never".
        use crate::services::metrics_ratchet::history::was_ever_committed;
        return if was_ever_committed(project_path, SPECS_DIR).unwrap_or(false) {
            not_measured("docs/specifications was committed and is now gone — deleting a gate's input is not a way of passing it".to_string())
        } else {
            ComplianceCheck::skip(name, "no docs/specifications — this project keeps no specifications, so there is no spec to review")
        };
    }

    let parsed = parse_specs(&specs);
    let exempt = parsed.render_exempt();
    let active = parsed
        .specs
        .iter()
        .filter(|(_, front)| front.status == SpecStatus::Active);
    let active = active.count();
    // One pass in path order (list_specs sorts), so the findings need no sort.
    let judged: Vec<_> = specs
        .iter()
        .map(|input| review_findings(project_path, input, &parsed))
        .collect();
    let without = judged.iter().filter(|found| found.is_empty()).count();
    let reviewed = without - (parsed.specs.len() - active);
    let findings: Vec<ReviewFinding> = judged.into_iter().flatten().collect();

    if findings.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!("{} spec(s) under docs/specifications; {active} active each carry a current review (docs/audits/spec-<slug>-review.json: the spec's sha256 now, a plan sha256, one PASS lane per required role, agreed, partial false — goal-mode.md §6): reviewed {reviewed}; exempt: {exempt}", specs.len()),
        );
    }
    let classes = class_counts(findings.iter().map(ReviewFinding::class));
    let shown = first_eight(findings.iter().map(ReviewFinding::render), findings.len());
    ComplianceCheck::fail(
        name,
        format!("{} finding(s) — {classes}: {shown}; a review is docs/audits/spec-<slug>-review.json (goal-mode.md §6.1): produce it (a quorum, or by hand: it is JSON), then `pmat spec review --record <json>` validates and stages it; editing a spec stales its review; exempt: {exempt}", findings.len()),
    )
}

/// What is wrong with the review of one spec. A spec that is not active needs none.
fn review_findings(
    project_path: &Path,
    input: &crate::services::spec_epic::SpecInput,
    parsed: &crate::services::spec_epic::Parsed,
) -> Vec<crate::services::spec_review::ReviewFinding> {
    use crate::services::spec_epic::SpecStatus;
    use crate::services::spec_review::{artifact_path, judge, ReviewFinding};

    let spec = input.path.clone();
    let Some((_, front)) = parsed.specs.iter().find(|(path, _)| *path == spec) else {
        let finding = parsed.findings.iter().find(|f| f.spec() == spec);
        let why = finding.map_or_else(|| "no front-matter".to_string(), |f| f.render());
        return vec![ReviewFinding::Unjudgeable { spec, why }];
    };
    if front.status != SpecStatus::Active {
        return Vec::new();
    }

    // Two active specs whose paths flatten to one slug share an artifact
    // path, and a review can name only one of them: name the collision
    // rather than judge a review against the wrong spec.
    let artifact = artifact_path(&spec);
    let sharing: Vec<&str> = parsed
        .specs
        .iter()
        .filter(|(path, front)| front.status == SpecStatus::Active && *path != spec)
        .filter(|(path, _)| artifact_path(path) == artifact)
        .map(|(path, _)| path.as_str())
        .collect();
    if !sharing.is_empty() {
        let with = sharing.join(", ");
        return vec![ReviewFinding::SlugCollision {
            spec,
            artifact,
            with,
        }];
    }

    let review = match std::fs::read_to_string(project_path.join(&artifact)) {
        Ok(review) => Some(review),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            let reason = format!("cannot be read: {e}");
            return vec![ReviewFinding::BadReview {
                spec,
                artifact,
                reason,
            }];
        }
    };
    judge(&spec, &input.text, &front.vendors, review.as_deref())
}
