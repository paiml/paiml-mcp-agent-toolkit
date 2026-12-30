//! Falsification suite for CB-2100 (gate-effect verification).
//!
//! Every fixture here is a workflow that a naive implementation calls
//! compliant. Each one must FAIL. A test that only shows the happy path passing
//! proves nothing about a rule whose entire job is to refuse to be fooled.

use super::required::{ContextSource, RequiredContexts};
use super::resolve::{resolve_context, Resolution};
use super::workflow::{load_workflows, parse_workflow, TriState};
use super::{analyze_with_contexts, error_severity_rules, GateEffectReport};
use crate::models::comply_config::ComplyConfig;
use std::path::Path;
use tempfile::TempDir;

fn fixture(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    for (rel, body) in files {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, body).expect("write");
    }
    dir
}

fn required(contexts: &[&str]) -> RequiredContexts {
    RequiredContexts {
        contexts: contexts.iter().map(|s| (*s).to_string()).collect(),
        source: ContextSource::Env,
    }
}

fn run(dir: &TempDir, contexts: &[&str]) -> GateEffectReport {
    analyze_with_contexts(dir.path(), &ComplyConfig::default(), &required(contexts))
}

fn why(report: &GateEffectReport) -> String {
    format!(
        "holes={:?} unreachable={:?} enforcing={:?}",
        report.holes,
        report.unreachable_rules,
        report.enforcing().collect::<Vec<_>>()
    )
}

/// The control. Without a fixture that PASSES, every FAIL below could be an
/// implementation that always fails, which would prove nothing at all.
const HEALTHY: &str = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: comply
        run: pmat comply check
"#;

#[test]
fn control_a_plain_enforcing_job_passes() {
    let dir = fixture(&[(".github/workflows/ci.yml", HEALTHY)]);
    let report = run(&dir, &["quality"]);
    assert!(report.passed(), "control must pass: {}", why(&report));
    assert_eq!(report.enforcing().count(), 1, "{}", why(&report));
}

#[test]
fn control_roster_is_not_empty() {
    // If the roster were empty, INV-2100-1 would be vacuous and every fixture
    // below would "pass" for the wrong reason.
    let rules = error_severity_rules(&ComplyConfig::default());
    assert!(
        rules.len() >= 2,
        "expected a non-trivial error-severity roster, got {rules:?}"
    );
}

// ── FALSIFY-2100-1: job carries continue-on-error ───────────────────────────

fn check_falsify_2100_level_continue_on_error_fails(wf: &str, part: &str, message: &str) {
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    let cited = report
        .neutered()
        .flat_map(|i| i.suppressions.iter())
        .any(|s| s.contains(part) && s.contains("continue-on-error"));
    assert!(cited, "must cite the {message}: {}", why(&report));
}

#[test]
fn falsify_2100_1_job_level_continue_on_error_fails() {
    check_falsify_2100_level_continue_on_error_fails(
        r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    continue-on-error: true
    steps:
      - name: comply
        run: pmat comply check
"#,
        "job `quality`",
        "job and the key",
    );
}

#[test]
fn falsify_2100_1b_step_level_continue_on_error_fails() {
    check_falsify_2100_level_continue_on_error_fails(
        r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: Ladder gate
        continue-on-error: true
        run: pmat comply check --failures-only
"#,
        "Ladder gate",
        "step",
    );
}

fn check_continue_on_error_expression_is_not_proof_of_propagation(wf: &str, text: &str) {
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &[text]);
    assert!(!report.passed(), "{}", why(&report));
}

#[test]
fn continue_on_error_expression_is_not_proof_of_propagation() {
    // `${{ ... }}` cannot be evaluated statically. "Might be false" is not
    // "provably propagates".
    check_continue_on_error_expression_is_not_proof_of_propagation(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    continue-on-error: ${{ github.event_name == 'push' }}
    steps:
      - run: pmat comply check
"#,
        "quality",
    );
}

// ── FALSIFY-2100-2: `pmat comply check || true` ─────────────────────────────

#[test]
fn falsify_2100_2_or_true_fails() {
    let wf = r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: pmat comply check || true
"#;
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert!(
        report
            .neutered()
            .flat_map(|i| i.suppressions.iter())
            .any(|s| s.contains("|| true")),
        "{}",
        why(&report)
    );
}

#[test]
fn falsify_2100_2b_exit_code_captured_never_compared_fails() {
    check_continue_on_error_expression_is_not_proof_of_propagation(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: |
          set +e
          pmat comply check
          echo "comply finished"
"#,
        "quality",
    );
}

#[test]
fn falsify_2100_2c_piped_invocation_loses_its_status() {
    // GitHub runs `run:` under `bash -e`, which does NOT set pipefail.
    check_continue_on_error_expression_is_not_proof_of_propagation(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: pmat comply check | tee comply.log
"#,
        "quality",
    );
}

fn check_a_pipeline_with_pipefail_still_propagates(wf: &str, text: &str) {
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &[text]);
    assert!(report.passed(), "{}", why(&report));
}

#[test]
fn a_pipeline_with_pipefail_still_propagates() {
    check_a_pipeline_with_pipefail_still_propagates(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: |
          set -o pipefail
          pmat comply check | tee comply.log
"#,
        "quality",
    );
}

/// The control for INV-2100-5, and the one that keeps it honest: `exit 1`
/// inside an `if` is a working gate, not a job that can never succeed. Without
/// this, the detector would fail every correctly-written workflow in the fleet.
#[test]
fn inv_2100_5_a_guarded_exit_is_a_gate_not_an_impossibility() {
    check_a_pipeline_with_pipefail_still_propagates(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: |
          pmat comply check
          if [ ! -f report.json ]; then
            exit 1
          fi
"#,
        "quality",
    );
}

#[test]
fn an_if_wrapper_that_exits_nonzero_still_propagates() {
    check_a_pipeline_with_pipefail_still_propagates(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: |
          if ! pmat comply check; then
            echo "::error::comply failed"
            exit 1
          fi
"#,
        "quality",
    );
}

// ── FALSIFY-2100-3: display name vs context string (INV-2100-3) ─────────────

/// The subtle one, and this repository is the proof.
///
/// A top-level job whose *display name* is `gate` reports as `gate`. The
/// required context is `ci / quality`, produced by a job inside the reusable
/// workflow that job `ci` calls. Matching display names finds the enforcing
/// `gate` job and calls the repo compliant — on a check nobody requires.
#[test]
fn falsify_2100_3_display_name_match_is_not_context_match() {
    let caller = r#"
name: CI
jobs:
  ci:
    uses: ./.github/workflows/reusable.yml
  gate:
    name: gate
    runs-on: ubuntu-latest
    needs: [ci]
    steps:
      - run: pmat comply check
"#;
    let callee = r#"
name: Reusable
on:
  workflow_call:
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - run: cargo test --lib
"#;
    let dir = fixture(&[
        (".github/workflows/ci.yml", caller),
        (".github/workflows/reusable.yml", callee),
    ]);

    // The naive answer: a job whose display name is `gate` runs comply, enforcing.
    let set = load_workflows(dir.path());
    let by_display = set
        .jobs()
        .find(|j| j.context() == "gate")
        .expect("a job named `gate` exists");
    assert!(
        by_display
            .run_scripts()
            .any(|s| s.contains("pmat comply check")),
        "the display-name match really does look compliant — that is the trap"
    );

    // The correct answer: `ci / quality` is a different job, in a different
    // file, and it never runs comply.
    let report = run(&dir, &["ci / quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert_eq!(
        resolve_context(&set, "ci / quality"),
        Resolution::Job {
            workflow: Path::new(".github/workflows/reusable.yml").to_path_buf(),
            job_id: "quality".into(),
        }
    );
    // ...and the unrequired top-level job is a *different* context.
    assert_eq!(
        resolve_context(&set, "gate"),
        Resolution::Job {
            workflow: Path::new(".github/workflows/ci.yml").to_path_buf(),
            job_id: "gate".into(),
        }
    );
}

#[test]
fn falsify_2100_3b_external_reusable_workflow_is_opaque_not_compliant() {
    let wf = r#"
name: CI
jobs:
  ci:
    uses: paiml/.github/.github/workflows/sovereign-ci.yml@main
  gate:
    runs-on: ubuntu-latest
    needs: [ci]
    steps:
      - run: pmat comply check
"#;
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &["ci / gate"]);
    assert!(!report.passed(), "{}", why(&report));
    assert!(
        report.holes.iter().any(|h| h.contains("not readable")),
        "an unreadable callee must be a hole, never a pass: {}",
        why(&report)
    );
}

// ── FALSIFY-2100-4: zero jobs ───────────────────────────────────────────────

fn check_falsify_2100_4_workflow_with_zero_jobs_fails(text: &str) {
    let dir = fixture(&[(".github/workflows/ci.yml", "name: CI\non:\n  push: {}\n")]);
    let report = run(&dir, &[text]);
    assert!(!report.passed(), "{}", why(&report));
    assert!(
        report.holes.iter().any(|h| h.contains("zero jobs")),
        "{}",
        why(&report)
    );
}

#[test]
fn falsify_2100_4_workflow_with_zero_jobs_fails() {
    check_falsify_2100_4_workflow_with_zero_jobs_fails("ci / gate");
}

#[test]
fn f4_zero_jobs_fails_closed() {
    check_falsify_2100_4_workflow_with_zero_jobs_fails("anything");
}

#[test]
fn a_phantom_required_context_fails() {
    let dir = fixture(&[(".github/workflows/ci.yml", HEALTHY)]);
    let report = run(&dir, &["a-check-nothing-reports"]);
    assert!(!report.passed(), "{}", why(&report));
    assert!(
        report.holes.iter().any(|h| h.contains("phantom gate")),
        "{}",
        why(&report)
    );
}

#[test]
fn an_unparsable_workflow_is_a_hole() {
    let dir = fixture(&[
        (".github/workflows/ci.yml", HEALTHY),
        (".github/workflows/broken.yml", "jobs:\n  - [unbalanced\n"),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert!(
        report.holes.iter().any(|h| h.contains("did not parse")),
        "{}",
        why(&report)
    );
}

// ── needs-closure and `if: always()` ────────────────────────────────────────

#[test]
fn a_needed_job_carries_the_gate_when_the_edge_propagates() {
    check_a_pipeline_with_pipefail_still_propagates(
        r#"
name: CI
jobs:
  comply:
    runs-on: ubuntu-latest
    steps:
      - run: pmat comply check
  gate:
    runs-on: ubuntu-latest
    needs: [comply]
    steps:
      - run: echo ok
"#,
        "gate",
    );
}

#[test]
fn if_always_without_a_result_check_breaks_the_edge() {
    check_continue_on_error_expression_is_not_proof_of_propagation(
        r#"
name: CI
jobs:
  comply:
    runs-on: ubuntu-latest
    steps:
      - run: pmat comply check
  gate:
    runs-on: ubuntu-latest
    needs: [comply]
    if: always()
    steps:
      - run: echo "always green"
"#,
        "gate",
    );
}

#[test]
fn if_always_that_inspects_the_result_keeps_the_edge() {
    check_a_pipeline_with_pipefail_still_propagates(
        r#"
name: CI
jobs:
  comply:
    runs-on: ubuntu-latest
    steps:
      - run: pmat comply check
  gate:
    runs-on: ubuntu-latest
    needs: [comply]
    if: always()
    steps:
      - run: |
          if [ "${{ needs.comply.result }}" != "success" ]; then
            exit 1
          fi
"#,
        "gate",
    );
}

// ── one hop of indirection ──────────────────────────────────────────────────

#[test]
fn a_makefile_hop_is_followed() {
    let dir = fixture(&[
        (
            ".github/workflows/ci.yml",
            r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: make comply
"#,
        ),
        ("Makefile", "comply:\n\t@pmat comply check\n"),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(report.passed(), "{}", why(&report));
    // Not just "it passed" — it passed *through the hop*. Without this the
    // fixture is equally green when the hop is never followed and the gate is
    // found some other way.
    assert!(
        report.enforcing().any(|i| i.via == "indirect"),
        "the hop must be what carried the rule: {}",
        why(&report)
    );
}

#[test]
fn a_makefile_hop_with_a_dash_prefix_is_neutered() {
    let dir = fixture(&[
        (
            ".github/workflows/ci.yml",
            r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: make comply
"#,
        ),
        ("Makefile", "comply:\n\t-pmat comply check\n"),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    // The dash here is on the TARGET. Asserting the recorded reason keeps this
    // fixture honest: it must fail because the recipe line was judged, not
    // because the hop was never followed. The hop-side dash is a different
    // fixture — `a_suppression_on_a_make_to_make_hop_is_not_enforcement`.
    assert!(
        neutered_reasons(&report)
            .iter()
            .any(|r| r.contains("prefixed with `-`")),
        "expected the dash to be the named reason: {}",
        why(&report)
    );
}

#[test]
fn a_rule_subsetting_invocation_cannot_stand_for_the_whole_roster() {
    check_continue_on_error_expression_is_not_proof_of_propagation(
        r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: pmat comply check --checks cb-050
"#,
        "quality",
    );
}

#[test]
fn a_commented_out_invocation_is_not_an_invocation() {
    let wf = r#"
name: CI
jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - run: |
          # pmat comply check
          echo skipped
"#;
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert_eq!(report.invocations.len(), 0, "{}", why(&report));
}

// ── parser ──────────────────────────────────────────────────────────────────

#[test]
fn parser_reads_needs_as_string_or_sequence() {
    let wf = parse_workflow(
        Path::new("x.yml"),
        "jobs:\n  a:\n    needs: b\n  c:\n    needs: [b, a]\n",
    )
    .expect("parse");
    let a = wf.jobs.iter().find(|j| j.id == "a").expect("a");
    let c = wf.jobs.iter().find(|j| j.id == "c").expect("c");
    assert_eq!(a.needs, vec!["b".to_string()]);
    assert_eq!(c.needs, vec!["b".to_string(), "a".to_string()]);
}

#[test]
fn parser_distinguishes_the_three_continue_on_error_states() {
    let wf = parse_workflow(
        Path::new("x.yml"),
        "jobs:\n  a: {}\n  b:\n    continue-on-error: true\n  c:\n    continue-on-error: ${{ x }}\n",
    )
    .expect("parse");
    let get = |id: &str| {
        wf.jobs
            .iter()
            .find(|j| j.id == id)
            .expect("job")
            .continue_on_error
    };
    assert_eq!(get("a"), TriState::No);
    assert_eq!(get("b"), TriState::Yes);
    assert_eq!(get("c"), TriState::Unknown);
}

// ── PMAT-630: suppression on the HOP, not on the target ─────────────────────
//
// INV-2100-2 makes failure propagation a property of EVERY EDGE on the path
// from a required context to an invocation, not a property of the terminal
// node. `make gate || true` neuters the gate exactly as surely as
// `pmat comply check || true` does, and judging only the line the needle lands
// on judges only the last edge.
//
// The two hop fixtures that shipped above this comment both used a bare
// `run: make comply` — the one shape in which a hop-line suppression cannot
// appear — so the detector for neutered gates was itself blind to neutering on
// the hop. Every hop fixture below therefore carries the suppression ON THE
// HOP, and the target it reaches is healthy.

/// Every reason CB-2100 recorded for an invocation it found but would not
/// credit.
///
/// Asserting on this, rather than on `passed()` alone, is the whole lesson of
/// this defect. `passed()` is false both when a hop was FOLLOWED AND JUDGED
/// suppressed and when the hop was never followed at all — and the second is
/// the right verdict for the wrong reason. A fixture that checks only the
/// verdict cannot tell them apart, so it goes green the day the hop stops being
/// followed, which is the failure mode that let `make comply || true` be
/// credited as enforcement.
fn neutered_reasons(report: &GateEffectReport) -> Vec<String> {
    report
        .neutered()
        .flat_map(|i| i.suppressions.iter().cloned())
        .collect()
}

/// A healthy Makefile: whatever verdict a fixture gets, it is the hop's doing.
const HEALTHY_MAKEFILE: &str = "comply:\n\t@pmat comply check\n";

/// One job, one step, reaching the gate through `make`.
fn hop_fixture(run_block: &str, makefile: &str) -> TempDir {
    let wf = format!(
        "name: CI\njobs:\n  quality:\n    name: quality\n    runs-on: ubuntu-latest\n    \
         steps:\n      - name: gate\n        run: |\n{run_block}\n"
    );
    fixture(&[
        (".github/workflows/ci.yml", wf.as_str()),
        ("Makefile", makefile),
    ])
}

#[test]
fn a_suppression_on_the_hop_line_is_not_enforcement() {
    // (what the hop does, the `run:` block it does it in)
    let cases: &[(&str, &str)] = &[
        ("|| true", "          make comply || true"),
        ("|| :", "          make comply || :"),
        ("|| echo", "          make comply || echo skipped"),
        ("|| exit 0", "          make comply || exit 0"),
        (
            "consumed by if",
            "          if make comply; then echo ok; fi",
        ),
        ("captured into a variable", "          OUT=$(make comply)"),
        (
            "piped without pipefail",
            "          make comply | tee log.txt",
        ),
        ("set +e", "          set +e\n          make comply"),
        ("--dry-run", "          make --dry-run comply"),
        ("make -n", "          make -n comply"),
        (
            "dead after `false`",
            "          false\n          make comply",
        ),
    ];
    for (name, run_block) in cases {
        let dir = hop_fixture(run_block, HEALTHY_MAKEFILE);
        let report = run(&dir, &["quality"]);
        assert!(
            !report.passed(),
            "a hop suppressed with `{name}` was credited as enforcement: {}",
            why(&report)
        );
        assert!(
            !neutered_reasons(&report).is_empty(),
            "hop `{name}` gave the right verdict for the wrong reason — the hop was never \
             followed, so no edge was judged: {}",
            why(&report)
        );
    }
}

#[test]
fn a_suppression_on_a_make_to_make_hop_is_not_enforcement() {
    // The suppression is on the MIDDLE edge: the workflow step is bare and the
    // final recipe is healthy, so only a per-edge walk can see it.
    let cases: &[(&str, &str)] = &[
        (
            "dash prefix",
            "outer:\n\t-$(MAKE) comply\n\ncomply:\n\t@pmat comply check\n",
        ),
        (
            "|| true",
            "outer:\n\t@$(MAKE) comply || true\n\ncomply:\n\t@pmat comply check\n",
        ),
    ];
    for (name, makefile) in cases {
        let dir = hop_fixture("          make outer", makefile);
        let report = run(&dir, &["quality"]);
        assert!(
            !report.passed(),
            "a make->make hop suppressed with `{name}` was credited: {}",
            why(&report)
        );
        assert!(
            !neutered_reasons(&report).is_empty(),
            "make->make hop `{name}` gave the right verdict for the wrong reason: {}",
            why(&report)
        );
    }
}

/// The counter-test. Passes before AND after the fix, so a "fix" that simply
/// reports every hop unreachable is caught here rather than in production.
#[test]
fn counter_an_unsuppressed_hop_is_still_enforcement() {
    let dir = hop_fixture("          make comply", HEALTHY_MAKEFILE);
    let report = run(&dir, &["quality"]);
    assert!(
        report.passed(),
        "a healthy hop must still be enforcement: {}",
        why(&report)
    );
    assert_eq!(report.enforcing().count(), 1, "{}", why(&report));
}

/// The counter-test for the two-hop walk: two live edges are still one live
/// path.
#[test]
fn counter_an_unsuppressed_make_to_make_hop_is_still_enforcement() {
    let dir = hop_fixture(
        "          make outer",
        "outer:\n\t@$(MAKE) comply\n\ncomply:\n\t@pmat comply check\n",
    );
    let report = run(&dir, &["quality"]);
    assert!(report.passed(), "{}", why(&report));
}

// ── PMAT-719: a `--checks` subset run enforces the rules it names ───────────
//
// goal-mode.md §7.1 wires one rule into `gate` through
// `pmat comply check --checks CB-2113`. Before this, an invocation naming a
// subset was a suppression on the whole roster and nothing more, so the ledger
// wrote the rule it DID carry as NEUTERED — a gate reported as theater while it
// was failing builds. The roster-level verdict must not change: a subset run
// still cannot stand in for every error-severity rule
// (`a_rule_subsetting_invocation_cannot_stand_for_the_whole_roster`, above).

const SUBSET_WORKFLOW: &str = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: one rule
        run: pmat comply check --checks CB-2100
"#;

#[test]
fn a_rule_subsetting_invocation_enforces_exactly_the_rules_it_names() {
    let dir = fixture(&[(".github/workflows/ci.yml", SUBSET_WORKFLOW)]);
    let report = run(&dir, &["quality"]);
    assert!(
        !report.passed(),
        "a subset run never enforces the whole roster: {}",
        why(&report)
    );
    assert!(
        !report.unreachable_rules.iter().any(|r| r == "CB-2100"),
        "CB-2100 is named by the invocation and reachable from the root: {}",
        why(&report)
    );
    assert!(
        report.unreachable_rules.iter().any(|r| r == "CB-2102"),
        "CB-2102 is not named, so nothing reaches it: {}",
        why(&report)
    );
}

#[test]
fn a_subset_invocation_behind_continue_on_error_enforces_nothing() {
    let wf = SUBSET_WORKFLOW.replace(
        "      - name: one rule\n",
        "      - name: one rule\n        continue-on-error: true\n",
    );
    let dir = fixture(&[(".github/workflows/ci.yml", &wf)]);
    let report = run(&dir, &["quality"]);
    assert!(
        report.unreachable_rules.iter().any(|r| r == "CB-2100"),
        "naming a rule on a step whose failure cannot fail the job enforces it no more \
         than not naming it: {}",
        why(&report)
    );
}

#[test]
fn the_ledger_attributes_a_subset_invocation_to_the_rules_it_names() {
    use super::ledger::{self, Status};
    let dir = fixture(&[(".github/workflows/ci.yml", SUBSET_WORKFLOW)]);
    let report = run(&dir, &["quality"]);
    let rows = ledger::rows(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        &report,
        &ComplyConfig::default(),
    )
    .expect("roster is not empty");
    let row = |id: &str| rows.iter().find(|r| r.rule.id == id).expect(id);
    assert_eq!(
        row("CB-2100").status,
        Status::Enforced,
        "{:?}",
        row("CB-2100")
    );
    assert!(
        row("CB-2100").carrier.contains("quality") && row("CB-2100").carrier.contains("CB-2100"),
        "the carrier names the job and the selection: {}",
        row("CB-2100").carrier
    );
    assert_ne!(
        row("CB-2102").status,
        Status::Enforced,
        "{:?}",
        row("CB-2102")
    );
}

#[test]
fn a_root_that_reaches_only_a_subset_invocation_carries_it() {
    let dir = fixture(&[(".github/workflows/ci.yml", SUBSET_WORKFLOW)]);
    let report = run(&dir, &["quality"]);
    let effects = report.context_effects();
    assert_eq!(effects.len(), 1);
    assert!(
        effects[0].1.carries(),
        "a required check that reaches a rule invocation, however narrow, carries it: {:?}",
        effects[0]
    );
}

#[test]
fn checks_ids_are_parsed_in_every_spelling_the_job_might_use() {
    let cases: &[(&str, &[&str])] = &[
        (
            "pmat comply check --checks=CB-2100,CB-2102",
            &["CB-2100", "CB-2102"],
        ),
        (
            "pmat comply check --checks cb-2100 --checks CB-2102",
            &["CB-2100", "CB-2102"],
        ),
        (
            "pmat comply check --checks CB-2100 CB-2102 --strict",
            &["CB-2100", "CB-2102"],
        ),
    ];
    for (line, want) in cases {
        let wf = format!(
            "name: CI\njobs:\n  quality:\n    runs-on: ubuntu-latest\n    steps:\n      - run: {line}\n"
        );
        let dir = fixture(&[(".github/workflows/ci.yml", &wf)]);
        let report = run(&dir, &["quality"]);
        let inv = report.invocations.first().expect("one invocation");
        let want: Vec<String> = want.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(inv.selected.as_deref(), Some(want.as_slice()), "{line}");
        assert!(inv.enforces_rule("cb-2100"), "case-insensitive: {line}");
        assert!(
            !inv.is_enforcing(),
            "a subset run never stands for the roster: {line}"
        );
    }
}

#[test]
fn a_bare_checks_flag_restricts_the_roster_and_names_nothing() {
    let wf = "name: CI\njobs:\n  quality:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pmat comply check --checks\n";
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &["quality"]);
    let inv = report.invocations.first().expect("one invocation");
    assert_eq!(
        inv.selected.as_deref(),
        Some(&[][..]),
        "restricted, attribution unknown"
    );
    assert!(!inv.enforces_rule("CB-2100"));
    assert!(
        report.unreachable_rules.iter().any(|r| r == "CB-2100"),
        "{}",
        why(&report)
    );
}

#[test]
fn the_ledger_names_the_direct_step_over_a_control_hop_that_runs_the_same_rule() {
    use super::ledger::{self, Status};
    // The traceability job's shape: a control step that reaches the rule
    // through a script (against a fixture), then the step that runs it on the
    // tree. Both enforce CB-2100 here; the carrier must be the direct one.
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: control
        run: bash scripts/control.sh
      - name: the rule
        run: pmat comply check --checks CB-2100
"#;
    let script = "#!/usr/bin/env bash\nset -uo pipefail\nrc=0\npmat comply check --checks CB-2100 --path \"$1\" || rc=$?\n[ \"$rc\" -eq 1 ] || exit 1\n";
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/control.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(
        report.invocations.len() >= 2,
        "both the hop and the direct step must be discovered: {}",
        why(&report)
    );
    assert!(
        report
            .invocations
            .iter()
            .any(|i| i.via == "indirect" && !i.enforces_rule("CB-2100")),
        "the control's fixture run is discovered and NOT credited: {}",
        why(&report)
    );
    let rows = ledger::rows(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        &report,
        &ComplyConfig::default(),
    )
    .expect("roster is not empty");
    let row = rows
        .iter()
        .find(|r| r.rule.id == "CB-2100")
        .expect("CB-2100");
    assert_eq!(row.status, Status::Enforced, "{row:?}");
    assert!(
        row.carrier.contains("step `the rule` (run") && !row.carrier.contains("control.sh"),
        "the direct step is the carrier, not the fixture run inside the control: {}",
        row.carrier
    );
}

// ── PMAT-719 quorum findings (3/3 FAIL, adjudicated in the receipt) ─────────

#[test]
fn enforces_rule_needs_more_than_coverage() {
    // Quorum lane 2: the mutant `enforces_rule == covers_rule` survived every
    // fixture because the graph drops a suppressed leaf before the ledger ever
    // asks. Pin the method itself.
    use super::invocation::Invocation;
    let inv = Invocation {
        workflow: std::path::PathBuf::from(".github/workflows/ci.yml"),
        job_id: "quality".into(),
        step: "one rule".into(),
        via: "run".into(),
        suppressions: vec![
            "step `one rule` carries continue-on-error, so its failure never fails the job".into(),
        ],
        selected: Some(vec!["CB-2100".into()]),
    };
    assert!(inv.covers_rule("CB-2100"));
    assert!(
        !inv.enforces_rule("CB-2100"),
        "a covered rule behind a real suppression is not enforced"
    );
    assert!(!inv.is_enforcing());
}

fn check_an_invocation_that_points_comply_at_another_tree_is_not_evidence_for_this_one(
    script: &str,
    part: &str,
) {
    // Quorum lanes 1-3: the control step runs the same `--checks CB-2113` line
    // against a planted fixture (`--path "$repo"`). If the direct step were
    // deleted, `rule_status`'s fallback would credit that fixture run with
    // enforcing the rule on the repository. A `--path` that is not this tree
    // is a suppression, so the hop is NEUTERED and the fallback cannot see it.
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: control only
        run: bash scripts/control.sh
"#;
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/control.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert_eq!(report.invocations.len(), 1, "{}", why(&report));
    let inv = &report.invocations[0];
    assert!(
        inv.suppressions.iter().any(|s| s.contains(part)),
        "the --path to a fixture must be named as the reason: {:?}",
        inv.suppressions
    );
    assert!(
        report.unreachable_rules.iter().any(|r| r == "CB-2100"),
        "a fixture run enforces nothing on this repository: {}",
        why(&report)
    );
    // `--path .` and the workspace itself are this tree, not another one.
    for here in [
        "--path .",
        "-p .",
        "--path \"$GITHUB_WORKSPACE\"",
        "--path=.",
    ] {
        let wf = format!(
            "name: CI\njobs:\n  quality:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pmat comply check --checks CB-2100 {here}\n"
        );
        let dir = fixture(&[(".github/workflows/ci.yml", &wf)]);
        let report = run(&dir, &["quality"]);
        assert!(
            !report.unreachable_rules.iter().any(|r| r == "CB-2100"),
            "{here} is this tree: {}",
            why(&report)
        );
    }
}

#[test]
fn an_invocation_that_points_comply_at_another_tree_is_not_evidence_for_this_one() {
    check_an_invocation_that_points_comply_at_another_tree_is_not_evidence_for_this_one("#!/usr/bin/env bash\nset -uo pipefail\nrepo=$(mktemp -d)\nrc=0\npmat comply check --checks CB-2100 --path \"$repo\" || rc=$?\n[ \"$rc\" -eq 1 ] || exit 1\n", "another tree");
}

/// PMAT-722: `--github-snapshot FILE` judges CB-2115 from a fixture, not
/// GitHub. A CI line carrying it on the real tree must not be credited as
/// enforcing the rule, exactly as a `--path` into another tree is not.
#[test]
fn a_line_judging_from_a_snapshot_file_is_not_evidence_for_the_repository() {
    check_an_invocation_that_points_comply_at_another_tree_is_not_evidence_for_this_one("#!/usr/bin/env bash\nset -uo pipefail\nrepo=$(mktemp -d)\nrc=0\npmat comply check --checks CB-2100 --github-snapshot fixtures/happy.json --path . || rc=$?\n[ \"$rc\" -eq 1 ] || exit 1\n", "snapshot file");
}

/// GH-2847: a workflow step running `scripts/x.sh --self-test` exercises the
/// script's fixture self-tests, never the repository, so it must not be
/// credited as enforcing the CB roster.
#[test]
fn gh_2847_script_self_test_hop_is_not_enforcement() {
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: Self-test install script
        run: bash scripts/clean-room-install.sh --self-test
"#;
    let script = "#!/usr/bin/env bash\nset -euo pipefail\npmat comply check\n";
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/clean-room-install.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert_eq!(report.enforcing().count(), 0, "{}", why(&report));
    assert!(
        report
            .neutered()
            .flat_map(|i| i.suppressions.iter())
            .any(|s| s.contains("--self-test")),
        "must cite --self-test suppression: {}",
        why(&report)
    );
}

/// GH-2847: a script that mentions `pmat comply check` only inside quoted
/// strings, `grep` patterns, or a test-harness helper (`try ...`) without
/// executing `pmat comply check` must not count as an invocation at all.
#[test]
fn gh_2847_script_naming_comply_without_running_it_is_not_an_invocation() {
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - name: Check install script
        run: bash scripts/helper.sh
"#;
    let script = r#"#!/usr/bin/env bash
set -euo pipefail
echo "pmat comply check"
grep -q '^OK comply check\|^BAD' "$log"
whole "a package that installs and works passes" 0 "OK comply check"
try "comply check" 1 "check(s) failed -> exit 1" "$pmat" comply check
"#;
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/helper.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert_eq!(
        report.invocations.len(),
        0,
        "mentions of comply in strings/grep/try must not register as invocations: {}",
        why(&report)
    );
}

#[test]
fn gh_2847_wrappers_flags_and_makefile_vars_still_count_as_enforcing() {
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - run: timeout 60 env -i pmat comply check
"#;
    let dir = fixture(&[(".github/workflows/ci.yml", wf)]);
    let report = run(&dir, &["quality"]);
    assert!(report.passed(), "{}", why(&report));
    assert_eq!(report.enforcing().count(), 1, "{}", why(&report));
}

#[test]
fn gh_2847_bash_n_lint_plus_self_test_and_quoted_pipe_stay_neutered() {
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - run: bash -n scripts/clean-room-install.sh && bash scripts/clean-room-install.sh --filter "a|b" --self-test
"#;
    let script = "#!/usr/bin/env bash\nset -euo pipefail\npmat comply check\n";
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/clean-room-install.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert_eq!(report.enforcing().count(), 0, "{}", why(&report));
}

#[test]
fn gh_2847_quoted_heredoc_ansi_c_and_array_are_not_invocations() {
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - run: |
          echo $'don\'t; pmat comply check'
          cmd=(pmat comply check --strict)
          cat <<'EOF' > /dev/null
          pmat comply check
          bash scripts/clean-room-install.sh
          EOF
          bash -eo noexec scripts/clean-room-install.sh
          bash scripts/clean-room-install.sh 2>&1 --self-test
"#;
    let script = "#!/usr/bin/env bash\nset -euo pipefail\npmat comply check\n";
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/clean-room-install.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(!report.passed(), "{}", why(&report));
    assert_eq!(report.enforcing().count(), 0, "{}", why(&report));
}

#[test]
fn gh_2847_escaped_heredoc_arith_and_default_var_still_enforce() {
    let wf = r#"
name: CI
jobs:
  quality:
    name: quality
    runs-on: ubuntu-latest
    steps:
      - run: |
          echo ok # Windows path C:\foo\
          cat <<\EOF > /dev/null
          banner \
          EOF
          mask=$(( 1 << shift ))
          RUSTFLAGS="-D warnings" bash scripts/check.sh
"#;
    let script = "#!/usr/bin/env bash\nset -euo pipefail\n/usr/bin/timeout --signal TERM 60 \"${PMAT:-./target/release/pmat}\" comply check\n";
    let dir = fixture(&[
        (".github/workflows/ci.yml", wf),
        ("scripts/check.sh", script),
    ]);
    let report = run(&dir, &["quality"]);
    assert!(report.passed(), "{}", why(&report));
    assert_eq!(report.enforcing().count(), 1, "{}", why(&report));
}

#[test]
fn gh_2847_makefile_pmat_var_and_multiline_quote_heredoc_work() {
    let dir = hop_fixture(
        "          make comply",
        "comply:\n\t@$(PMAT) comply check\n",
    );
    let report = run(&dir, &["quality"]);
    assert!(report.passed(), "{}", why(&report));
    assert_eq!(report.enforcing().count(), 1, "{}", why(&report));
}
