/// Find machine-specific absolute paths baked into source.
async fn route_hardcoded_paths(cmd: cli::AnalyzeCommands) -> anyhow::Result<()> {
    use crate::services::hardcoded_paths::{self, Site};
    let cli::AnalyzeCommands::HardcodedPaths {
        path,
        format,
        fail_on_shipped,
        fail_on_any,
    } = cmd
    else {
        unreachable!("Expected HardcodedPaths command")
    };

    let files = hardcoded_paths::tracked_files(&path)?;
    if files.is_empty() {
        // Refuse rather than print "0 findings" over a tree we never opened.
        // An unmeasured run must not be indistinguishable from a clean one
        // (#1015) — that confusion is the exact defect this command hunts.
        anyhow::bail!(
            "no scannable tracked files under {} — `git ls-files` returned none, so no path \
             scan was performed (this is not a clean result)",
            path.display()
        );
    }
    let report = hardcoded_paths::analyze(&path, &files);

    if format == "json" {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "summary": report.summary(),
                "files_scanned": report.files_scanned,
                "literals_scanned": report.literals_scanned,
                "finding_count": report.findings.len(),
                "shipped_count": report.shipped(),
                "by_kind": report.by_kind(),
                "skipped": report.skipped,
                "findings": report.findings,
            }))?
        );
    } else {
        println!("{}", h_headline(&report.summary()));
        const MAX_SHOWN: usize = 40;
        for f in report.findings.iter().take(MAX_SHOWN) {
            println!(
                "{}",
                h_hardcoded_row(f.site.as_str(), &f.file, f.line, &f.path, f.kind.reason())
            );
        }
        if let Some(hidden) = report.findings.len().checked_sub(MAX_SHOWN) {
            if hidden > 0 {
                println!("{}", h_aside(&format!("  … and {hidden} more")));
            }
        }
        for s in report
            .skipped
            .unreadable
            .iter()
            .chain(&report.skipped.not_utf8)
        {
            println!("{}", h_aside(&format!("  skipped: {s}")));
        }
    }

    let shipped = report
        .findings
        .iter()
        .filter(|f| f.site == Site::Shipped)
        .count();
    if (fail_on_any && !report.findings.is_empty()) || (fail_on_shipped && shipped > 0) {
        std::process::exit(1);
    }
    Ok(())
}

/// Report tests that no CI leg executes.
async fn route_unrun_tests(cmd: cli::AnalyzeCommands) -> anyhow::Result<()> {
    use crate::services::unrun_tests::{self, ledger};
    let cli::AnalyzeCommands::UnrunTests {
        path,
        format,
        executed,
        write_ledger,
        allow_dirty,
        check_ledger,
        fail_on_any,
    } = cmd
    else {
        unreachable!("Expected UnrunTests command")
    };

    let report = unrun_tests::analyze(&path, &executed).map_err(anyhow::Error::msg)?;
    if write_ledger {
        ledger::write(&path, &report, allow_dirty).map_err(anyhow::Error::msg)?;
        println!("wrote {}", ledger::LEDGER_PATH);
        return Ok(());
    }
    print_unrun_report(&report, &format)?;

    let mut failed = fail_on_any && !report.unrun.is_empty();
    if check_ledger {
        let drift = ledger::check(&path, &report);
        if drift.is_clean() {
            println!("ledger is current: {}", ledger::LEDGER_PATH);
        } else {
            report_ledger_drift(&drift);
            failed = true;
        }
    }
    // A predicate this analysis cannot decide is a finding, never a pass.
    if !report.undeterminable.is_empty() || !report.unparsed.is_empty() {
        failed = true;
    }
    if failed {
        std::process::exit(1);
    }
    Ok(())
}

fn print_unrun_report(
    report: &crate::services::unrun_tests::Report,
    format: &str,
) -> anyhow::Result<()> {
    use crate::services::unrun_tests::ledger;
    match format {
        "ledger" => print!("{}", ledger::render(report)),
        "json" => println!("{}", serde_json::to_string_pretty(&json_of(report))?),
        _ => {
            println!("{}", h_headline(&report.summary()));
            for leg in &report.legs {
                println!("{}", h_aside(&format!("  leg: {leg}")));
            }
            for (bucket, members) in report.buckets() {
                println!("{}", h_bucket_header(&bucket, members.len()));
                for m in members.iter().take(5) {
                    println!("{}", h_member_row(&m.path));
                }
                if members.len() > 5 {
                    println!(
                        "{}",
                        h_aside(&format!("      … and {} more", members.len() - 5))
                    );
                }
            }
            for f in &report.undeterminable {
                println!(
                    "{}",
                    h_aside(&format!("  [undeterminable] {}  cfg: {}", f.path, f.cfg))
                );
            }
        }
    }
    Ok(())
}

fn json_of(report: &crate::services::unrun_tests::Report) -> serde_json::Value {
    let rows = |v: &[crate::services::unrun_tests::Finding]| {
        v.iter()
            .map(|f| {
                serde_json::json!({
                    "path": f.path, "file": f.file, "bucket": f.bucket, "cfg": f.cfg,
                })
            })
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "legs": report.legs,
        "total_tests": report.total_tests,
        "executed": report.executed,
        "ignored": report.ignored,
        "unrun": rows(&report.unrun),
        "undeterminable": rows(&report.undeterminable),
        "unresolved": report.unresolved,
        "unparsed": report.unparsed,
        "summary": report.summary(),
    })
}

fn report_ledger_drift(drift: &crate::services::unrun_tests::ledger::Drift) {
    use crate::services::unrun_tests::ledger::LEDGER_PATH;
    eprintln!("{LEDGER_PATH} has drifted from the tree:");
    for p in &drift.added {
        eprintln!("  NEWLY UNRUN  {p}");
    }
    for p in &drift.removed {
        eprintln!("  NO LONGER UNRUN  {p}");
    }
    for b in &drift.unexplained {
        eprintln!("  NO RECORDED REASON for bucket `{b}` — add one to src/services/unrun_tests/reasons.rs");
    }
    for b in &drift.stale_reasons {
        eprintln!("  STALE REASON for bucket `{b}` — nothing is unrun for it any more");
    }
    if drift.added.is_empty() && drift.removed.is_empty() && drift.text_differs {
        eprintln!("  the rendered ledger differs from the committed copy");
    }
}

/// Find `#[test]` functions that cannot fail.
async fn route_vacuous_tests(cmd: cli::AnalyzeCommands) -> anyhow::Result<()> {
    use crate::services::vacuous_tests;
    let cli::AnalyzeCommands::VacuousTests {
        path,
        format,
        max_rate,
        fail_on_any,
        include_dead_assertions,
    } = cmd
    else {
        unreachable!("Expected VacuousTests command")
    };

    let files = vacuous_tests::tracked_rust_files(&path)?;
    if files.is_empty() {
        anyhow::bail!(
            "no tracked .rs files under {} — `git ls-files` returned none, so no test was \
             examined (this is not a clean result)",
            path.display()
        );
    }
    let mut report = vacuous_tests::analyze(&path, &files);
    if include_dead_assertions {
        report.dead_assertions = Some(vacuous_tests::find_dead_assertions(&path, &files));
    }
    if report.tests_examined == 0 {
        // Zero vacuous tests out of zero tests is not a pass. Say so.
        anyhow::bail!(
            "no #[test] functions found in {} parsed file(s) under {} — nothing was judged, \
             so this is not a clean result",
            report.files_parsed,
            path.display()
        );
    }

    if format == "json" {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", h_headline(&report.summary()));
        for v in report.vacuous.iter().take(40) {
            let detail = v
                .detail
                .as_deref()
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            println!(
                "{}",
                h_vacuous_row(v.kind.as_str(), &v.file, v.line, &v.name, &detail)
            );
        }
        if report.vacuous.len() > 40 {
            println!(
                "{}",
                h_aside(&format!("  … and {} more", report.vacuous.len() - 40))
            );
        }
        for t in report.not_known.iter().take(10) {
            let detail = format!(" — calls {}", t.calls.join(", "));
            println!("{}", h_vacuous_row("not-known", &t.file, t.line, &t.name, &detail));
        }
        if report.not_known.len() > 10 {
            let more = report.not_known.len() - 10;
            println!("{}", h_aside(&format!("  … and {more} more of which the answer is not known")));
        }
        for s in report.conditional_skips.iter().take(10) {
            println!(
                "{}",
                h_vacuous_row(
                    "silent-skip",
                    &s.file,
                    s.line,
                    &s.name,
                    &format!("  if {}", s.guard)
                )
            );
        }
        if report.conditional_skips.len() > 10 {
            println!(
                "{}",
                h_aside(&format!(
                    "  … and {} more silent skips",
                    report.conditional_skips.len() - 10
                ))
            );
        }
        if let Some(dead) = &report.dead_assertions {
            print_dead_assertions(dead);
        }
    }

    let over_rate = max_rate.is_some_and(|m| report.rate() > m);
    if (fail_on_any && !report.vacuous.is_empty()) || over_rate {
        std::process::exit(1);
    }
    Ok(())
}

fn print_dead_assertions(dead: &[crate::services::vacuous_tests::DeadAssertion]) {
    println!(
        "{}",
        h_aside(&format!("  {} dead assertion function(s) found", dead.len()))
    );
    for d in dead.iter().take(20) {
        let detail = format!(" ({}, {} assertion(s))", d.visibility, d.assertion_count);
        println!(
            "{}",
            h_vacuous_row("dead-assertion", &d.file, d.line, &d.name, &detail)
        );
    }
    if dead.len() > 20 {
        println!(
            "{}",
            h_aside(&format!("  … and {} more dead assertions", dead.len() - 20))
        );
    }
}

#[cfg(test)]
mod ml_refusal_tests {
    //! `analyze complexity --ml` and `analyze tdg --ml` are the same defect:
    //! both promised "trained ML models instead of heuristic weighted sums" and
    //! both threw the flag away, so each printed the heuristic numbers under an
    //! ML banner. The refusal is one function so the two cannot drift.
    use super::reject_unimplemented_ml;

    #[test]
    fn an_unset_flag_is_not_refused() {
        assert!(reject_unimplemented_ml(false, "analyze tdg", "TDG scores").is_ok());
    }

    #[test]
    fn tdg_ml_is_refused_rather_than_relabelled() {
        let err = reject_unimplemented_ml(true, "analyze tdg", "TDG scores")
            .expect_err("--ml returned heuristic scores, so it must not be accepted");
        let err = err.to_string();
        assert!(err.contains("--ml is not implemented"), "{err}");
        assert!(err.contains("TDG scores"), "{err}");
        assert!(err.contains("analyze tdg"), "{err}");
    }

    #[test]
    fn complexity_ml_keeps_its_own_wording() {
        let err = reject_unimplemented_ml(true, "analyze complexity", "complexity scores")
            .unwrap_err()
            .to_string();
        assert!(err.contains("complexity scores"), "{err}");
        assert!(err.contains("analyze complexity"), "{err}");
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod human_colour_tests {
    use super::*;
    use crate::cli::colors::{ForcedColor, ESC};

    /// Every helper, under both colour states, in one table.
    ///
    /// `(what it renders, the exact bytes it must produce with colour OFF)`.
    /// The expected strings are pinned literally so a future refactor cannot
    /// quietly change what a piped or redirected run prints — that output is
    /// what `| grep`, `| wc` and every script downstream actually consume.
    fn cases() -> Vec<(&'static str, String, String)> {
        let on = |f: &dyn Fn() -> String| {
            let _g = ForcedColor::on();
            f()
        };
        let off = |f: &dyn Fn() -> String| {
            let _g = ForcedColor::off();
            f()
        };
        let mk = |name: &'static str, f: &dyn Fn() -> String| (name, on(f), off(f));
        vec![
            mk("headline", &|| h_headline("3 of 4 files are reachable")),
            mk("orphan_row", &|| h_orphan_row("src/dead.rs", 12, 3)),
            mk("hardcoded_row", &|| {
                h_hardcoded_row("shipped", "src/a.rs", 42, "/home/x", "absolute path")
            }),
            mk("bucket_header", &|| h_bucket_header("cfg(feature)", 7)),
            mk("member_row", &|| h_member_row("src/t.rs")),
            mk("vacuous_row", &|| {
                h_vacuous_row("no-assert", "src/t.rs", 9, "test_thing", " — nothing")
            }),
            mk("aside", &|| h_aside("  skipped: src/x.rs")),
        ]
    }

    /// With `--color always`, every human row must actually carry colour.
    ///
    /// Measured at HEAD before this change: `pmat --color always analyze
    /// {reachability,hardcoded-paths,unrun-tests,vacuous-tests} --path .`
    /// produced 52, 42, 184 and 53 lines and ZERO escapes — the flag was
    /// accepted and inert.
    #[test]
    fn every_human_row_is_coloured_when_colour_is_on() {
        for (name, coloured, _) in cases() {
            assert!(
                coloured.contains(ESC),
                "{name} emits no escape with colour forced ON: {coloured:?}"
            );
        }
    }

    /// ...and none of them carries colour when it is off. This is the half that
    /// keeps `--format json`, pipes and redirects parseable.
    #[test]
    fn no_human_row_is_coloured_when_colour_is_off() {
        for (name, _, plain) in cases() {
            assert!(
                !plain.contains(ESC),
                "{name} emitted an escape with colour forced OFF: {plain:?}"
            );
        }
    }

    /// The plain rendering is byte-for-byte what it was before colour existed.
    ///
    /// Without this, "add colour" is free to reformat the piped output, and the
    /// two assertions above would both still pass.
    #[test]
    fn the_plain_rendering_is_unchanged() {
        let _g = ForcedColor::off();
        assert_eq!(
            h_headline("3 of 4 files are reachable"),
            "3 of 4 files are reachable"
        );
        assert_eq!(
            h_orphan_row("src/dead.rs", 12, 3),
            "  src/dead.rs  (12 lines, 3 tests)"
        );
        assert_eq!(
            h_hardcoded_row("shipped", "src/a.rs", 42, "/home/x", "absolute path"),
            "  [shipped] src/a.rs:42  /home/x  (absolute path)"
        );
        assert_eq!(
            h_bucket_header("cfg(feature)", 7),
            "  [cfg(feature)] 7 test(s)"
        );
        assert_eq!(h_member_row("src/t.rs"), "      src/t.rs");
        assert_eq!(
            h_vacuous_row("no-assert", "src/t.rs", 9, "test_thing", " — nothing"),
            "  [no-assert] src/t.rs:9  test_thing — nothing"
        );
        assert_eq!(h_aside("  skipped: src/x.rs"), "  skipped: src/x.rs");
    }
}
