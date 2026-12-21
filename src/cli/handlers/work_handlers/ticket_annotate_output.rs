/// Format and print specification, TDG, churn, and coverage annotations (`pmat work annotate`).
fn tdg_color(score: f64) -> crate::cli::colors::Sgr {
    use crate::cli::colors as c;
    if score <= 2.0 {
        c::GREEN
    } else if score <= 3.5 {
        c::YELLOW
    } else {
        c::RED
    }
}

fn pass_fail_badge(passed: bool) -> String {
    use crate::cli::colors as c;
    if passed {
        format!("{}✅{}", c::GREEN, c::RESET)
    } else {
        format!("{}❌{}", c::RED, c::RESET)
    }
}

fn print_text_spec_section(ann: &TicketAnnotations) {
    use crate::cli::colors as c;
    println!("{}", c::subheader("📋 SPECIFICATION"));
    if let Some(ref spec) = ann.spec_path {
        println!("   {} {}", c::label("Path:"), c::path(&spec.display().to_string()));
        if let Some(score) = ann.spec_score {
            println!(
                "   {} {} {}",
                c::label("Score:"),
                c::number(&format!("{score:.1}/100")),
                pass_fail_badge(score >= 95.0)
            );
        }
    } else {
        println!("   {}", c::warn("No specification linked"));
    }
    println!();
}

fn print_text_tdg_section(ann: &TicketAnnotations) {
    use crate::cli::colors as c;
    println!("{}", c::subheader("📈 TDG (Technical Debt Gradient)"));
    if let Some(tdg) = ann.avg_tdg {
        let severity = tdg_severity_label(tdg);
        let sev_color = tdg_color(tdg);
        println!(
            "   {} {} ({}{}{})",
            c::label("Avg Score:"),
            c::number(&format!("{tdg:.2}/5.0")),
            sev_color,
            severity,
            c::RESET
        );
        for ft in &ann.file_tdg_scores {
            let ft_color = tdg_color(ft.score);
            println!(
                "     {}{:.2}{} [{}] {}",
                ft_color,
                ft.score,
                c::RESET,
                ft.severity,
                c::path(&ft.file)
            );
        }
    } else {
        println!("   {}", c::dim("Not calculated (no files)"));
    }
    println!();
}

fn print_text_churn_section(ann: &TicketAnnotations) {
    use crate::cli::colors as c;
    println!("{}", c::subheader("🔄 CHURN ANALYSIS"));
    if let Some(churn) = ann.total_churn {
        println!("   {} {}", c::label("Total Commits:"), c::number(&churn.to_string()));
        for h in &ann.churn_hotspots {
            println!("     {}", c::warn(h));
        }
    } else {
        println!("   {}", c::dim("Run with --with-churn to analyze"));
    }
    println!();
}

fn print_text_fault_coverage_section(ann: &TicketAnnotations) {
    use crate::cli::colors as c;
    println!("{}", c::subheader("🔴 TARANTULA FAULT DETECTION"));
    if ann.repeated_fixes.is_empty() {
        println!("   {}", c::pass("No repeated fix patterns detected"));
    } else {
        for fix in &ann.repeated_fixes {
            println!("   {} {}: {}", c::warn(""), c::path(&fix.file), fix.description);
        }
    }
    println!();

    println!("{}", c::subheader("📊 COVERAGE"));
    if let Some(cov) = ann.coverage_percent {
        println!(
            "   {} {}",
            c::number(&format!("{cov:.1}%")),
            pass_fail_badge(cov >= 95.0)
        );
    } else {
        println!("   {}", c::dim("Not available (run coverage analysis)"));
    }
}

fn print_annotations_text(ann: &TicketAnnotations) {
    use crate::cli::colors as c;
    println!("{} Quality Annotations for {}\n", c::subheader("📊"), c::path(&ann.ticket_id));
    println!("{}", c::rule());
    println!("{}    {}", c::label("Title:"), ann.title);
    println!("{}   {}", c::label("Status:"), ann.status);
    println!("{} {}", c::label("Priority:"), ann.priority);
    println!();

    print_text_spec_section(ann);

    println!("{} RELATED FILES ({})", c::subheader("📁"), c::number(&ann.files.len().to_string()));
    if ann.files.is_empty() {
        println!("   {}", c::dim("No files detected"));
    } else {
        for f in &ann.files {
            println!("   • {}", c::path(&f.display().to_string()));
        }
    }
    println!();

    print_text_tdg_section(ann);
    print_text_churn_section(ann);
    print_text_fault_coverage_section(ann);
}

fn print_annotations_json(ann: &TicketAnnotations) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(ann)?);
    Ok(())
}

fn print_annotations_markdown(ann: &TicketAnnotations) {
    println!("# Quality Annotations: {}\n", ann.ticket_id);
    println!("**Title:** {}", ann.title);
    println!("**Status:** {} | **Priority:** {}\n", ann.status, ann.priority);

    println!("## Specification");
    if let Some(ref spec) = ann.spec_path {
        let score_str = ann.spec_score.map(|s| format!("{s:.1}/100")).unwrap_or_else(|| "N/A".to_string());
        println!("| Metric | Value |");
        println!("|--------|-------|");
        println!("| Path | {} |", spec.display());
        println!("| Score | {score_str} |");
    } else {
        println!("⚠️ No specification linked\n");
    }

    println!("\n## Metrics Summary");
    println!("| Metric | Value | Status |");
    println!("|--------|-------|--------|");
    println!("| Files | {} | - |", ann.files.len());
    println!(
        "| TDG (avg) | {} | {} |",
        ann.avg_tdg.map(|t| format!("{t:.2}/5.0")).unwrap_or_else(|| "N/A".to_string()),
        ann.avg_tdg.map(|t| if t <= 2.0 { "✅" } else { "⚠️" }).unwrap_or("⚠️")
    );
    println!(
        "| Coverage | {} | {} |",
        ann.coverage_percent.map(|c| format!("{c:.1}%")).unwrap_or_else(|| "N/A".to_string()),
        ann.coverage_percent.map(|c| if c >= 95.0 { "✅" } else { "❌" }).unwrap_or("⚠️")
    );
    println!(
        "| Churn | {} | {} |",
        ann.total_churn.map(|c| c.to_string()).unwrap_or_else(|| "N/A".to_string()),
        if ann.total_churn.map(|c| c < 10).unwrap_or(true) { "✅" } else { "⚠️" }
    );
    println!(
        "| Repeated Fixes | {} | {} |",
        ann.repeated_fixes.len(),
        if ann.repeated_fixes.is_empty() { "✅" } else { "🔴" }
    );

    if !ann.file_tdg_scores.is_empty() {
        println!("\n## TDG Per-File Breakdown");
        println!("| File | Score | Severity |");
        println!("|------|-------|----------|");
        for ft in &ann.file_tdg_scores {
            println!("| {} | {:.2} | {} |", ft.file, ft.score, ft.severity);
        }
    }
}
