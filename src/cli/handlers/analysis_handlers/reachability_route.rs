/// Report tracked `.rs` files that no compilation unit reaches.
async fn route_reachability(cmd: cli::AnalyzeCommands) -> anyhow::Result<()> {
    use crate::services::reachability;
    use crate::services::reachability_ledger as ledger;
    let cli::AnalyzeCommands::Reachability {
        path,
        format,
        fail_on_orphan,
        write_ledger,
        allow_dirty,
        check_ledger,
    } = cmd
    else {
        unreachable!("Expected Reachability command")
    };

    let (roots, tracked) = reachability::discover(&path)?;
    if roots.is_empty() {
        // Refuse rather than report "0 orphans" over a tree we never walked:
        // an unmeasured run must not look like a clean one.
        anyhow::bail!(
            "no cargo targets found under {} — `cargo metadata --no-deps` returned none, \
             so reachability could not be measured (this is not a clean result)",
            path.display()
        );
    }
    let report = reachability::analyze(&path, &roots, &tracked);

    if write_ledger {
        ledger::write(&path, &report, allow_dirty).map_err(anyhow::Error::msg)?;
        println!("wrote {}", ledger::LEDGER_PATH);
        return Ok(());
    }

    if format == "json" {
        println!(
            "{}",
            serde_json::json!({
                "reachable": report.reachable,
                "roots": report.roots,
                "orphan_count": report.orphans.len(),
                "orphan_lines": report.orphan_lines(),
                "orphan_tests": report.orphan_tests(),
                // Quarantined files are their own key, never folded into
                // `reachable` or `orphan_*`. A consumer that only knows the old
                // keys keeps reading exactly what it read before; one that wants
                // the third state has to ask for it by name.
                "quarantined_count": report.quarantined.len(),
                "quarantined_lines": report.quarantined_lines(),
                "quarantined_tests": report.quarantined_tests(),
                "unresolved_mods": report.unresolved.len(),
                "summary": report.summary(),
                "orphans": report.orphans.iter().map(|o| serde_json::json!({
                    "file": o.path, "lines": o.lines, "tests": o.tests
                })).collect::<Vec<_>>(),
                "quarantined": report.quarantined.iter().map(|o| serde_json::json!({
                    "file": o.path, "lines": o.lines, "tests": o.tests
                })).collect::<Vec<_>>(),
            })
        );
    } else {
        println!("{}", h_headline(&report.summary()));
        for o in report.orphans.iter().take(40) {
            println!("{}", h_orphan_row(&o.path, o.lines, o.tests));
        }
        if report.orphans.len() > 40 {
            println!(
                "{}",
                h_aside(&format!("  … and {} more", report.orphans.len() - 40))
            );
        }
        if !report.quarantined.is_empty() {
            println!(
                "{}",
                h_headline(&format!(
                    "quarantined behind `pmat_broken_tests` — declared, never compiled ({} files, {} #[test] fns)",
                    report.quarantined.len(),
                    report.quarantined_tests()
                ))
            );
            for o in report.quarantined.iter().take(40) {
                println!("{}", h_orphan_row(&o.path, o.lines, o.tests));
            }
            if report.quarantined.len() > 40 {
                println!(
                    "{}",
                    h_aside(&format!("  … and {} more", report.quarantined.len() - 40))
                );
            }
        }
        for u in report.unresolved.iter().take(10) {
            println!("{}", h_aside(&format!("  unresolved: {u}")));
        }
    }

    let mut failed = fail_on_orphan && !report.orphans.is_empty();
    if check_ledger {
        let drift = ledger::check(&path, &report);
        if drift.is_clean() {
            println!("ledger is current: {}", ledger::LEDGER_PATH);
        } else {
            report_reachability_ledger_drift(&drift);
            failed = true;
        }
    }
    if failed {
        std::process::exit(1);
    }
    Ok(())
}

fn report_reachability_ledger_drift(drift: &crate::services::reachability_ledger::Drift) {
    use crate::services::reachability_ledger::LEDGER_PATH;
    eprintln!("{LEDGER_PATH} has drifted from the tree:");
    for p in &drift.added {
        eprintln!("  NEWLY UNREACHABLE  {p} — add a `pending-#<issue>` row, or register the file");
    }
    for p in &drift.removed {
        eprintln!("  STALE ROW  {p} — no longer unreachable; mark it registered-<target> or deleted-<reason>");
    }
    for r in &drift.refuted {
        eprintln!("  REFUTED  {r}");
    }
    for l in &drift.malformed {
        eprintln!("  MALFORMED  {l}");
    }
    if drift.added.is_empty()
        && drift.removed.is_empty()
        && drift.refuted.is_empty()
        && drift.malformed.is_empty()
        && drift.text_differs
    {
        eprintln!("  the rendered ledger differs from the committed copy — re-run --write-ledger");
    }
}

#[cfg(test)]
pub(crate) use advanced_routes::{convert_cache_strategy, convert_deep_context_dag_type};
#[cfg(test)]
pub(crate) use entropy_semantic::{
    create_entropy_config, format_markdown_violations, format_violation_list, get_top_violations,
    output_entropy_results,
};

