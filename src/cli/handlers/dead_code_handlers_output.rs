// Dead code output formatting - included from dead_code_handlers.rs
// NO `use` imports or `#!` inner attributes allowed here.

/// Format dead code result based on output format
fn format_dead_code_result(
    result: &crate::models::dead_code::DeadCodeResult,
    format: &DeadCodeOutputFormat,
    scope: DeadCodeReportScope,
) -> Result<String> {
    match format {
        DeadCodeOutputFormat::Json => format_dead_code_as_json_scoped(result, scope),
        DeadCodeOutputFormat::Sarif => format_dead_code_as_sarif(result),
        DeadCodeOutputFormat::Summary => format_dead_code_as_summary_scoped(result, scope),
        DeadCodeOutputFormat::Markdown => format_dead_code_as_markdown(result),
    }
}


/// Format result as JSON, including what the report's own filters removed.
///
/// The bare `to_string_pretty(result)` this replaces published
/// `"files_with_dead_code": 0` and `"files": []` beside
/// `"files_with_dead_code_found": 1` — one object stating both that a file with
/// dead code was found and that none exists — while the text renderer beside it
/// spelled the omission out. JSON is the surface agents and CI read, so it is
/// the one that must not require a reader to already know about
/// `--min-dead-lines`. `omitted` is always present: "nothing was dropped" is a
/// claim worth being able to read, and an absent field is not one.
fn format_dead_code_as_json_scoped(
    result: &crate::models::dead_code::DeadCodeResult,
    scope: DeadCodeReportScope,
) -> Result<String> {
    let mut value = serde_json::to_value(result)?;
    let omitted = scope.omitted;
    if let Some(object) = value.as_object_mut() {
        // Issue #1058. This document names its counts `total_files` (what the
        // walk discovered) and `analyzed_files` (what the engine read). The MCP
        // payload for the SAME analysis named the second `files_analyzed` and
        // had no counterpart for the first, so asking both transports for
        // "dead-code files" got 38 here and 29 there — on copia, where the two
        // agree exactly at 29. `analyze complexity` already publishes the pair
        // as `files_analyzed` / `files_discovered`; both spellings now exist on
        // both surfaces, so one reader works on either. The original keys stay:
        // clients read them.
        object.insert(
            "files_analyzed".to_string(),
            serde_json::json!(result.analyzed_files),
        );
        object.insert(
            "files_discovered".to_string(),
            serde_json::json!(result.total_files),
        );
        object.insert(
            "omitted".to_string(),
            serde_json::json!({
                "files": omitted.files,
                "dead_lines": omitted.dead_lines,
                "dead_functions": omitted.dead_functions,
                "dead_classes": omitted.dead_classes,
                "dead_modules": omitted.dead_modules,
                "unreachable_blocks": omitted.unreachable_blocks,
                "reasons": omission_reasons(result, scope),
            }),
        );
    }
    Ok(serde_json::to_string_pretty(&value)?)
}

/// Which of the report's filters could account for what is missing from the
/// list.
///
/// Empty when nothing was omitted — a reason for an omission that did not happen
/// is itself a false claim. A file dropped by `--exclude 'src/**'` used to be
/// reported as "below --min-dead-lines", blaming a threshold that had nothing to
/// do with it.
fn omission_reasons(
    result: &crate::models::dead_code::DeadCodeResult,
    scope: DeadCodeReportScope,
) -> Vec<&'static str> {
    if scope.omitted.is_empty() && result.files_omitted() == 0 {
        return Vec::new();
    }
    let mut reasons = vec!["below --min-dead-lines"];
    if result.files_truncated {
        reasons.push("beyond --top-files");
    }
    if scope.list_filtered {
        reasons.push("removed by --include/--exclude");
    }
    reasons
}

/// Format result as SARIF
fn format_dead_code_as_sarif(result: &crate::models::dead_code::DeadCodeResult) -> Result<String> {
    use crate::models::dead_code::{ConfidenceLevel, DeadCodeType};
    use serde_json::json;

    let sarif = json!({
        "version": "2.1.0",
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "pmat",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/paiml/paiml-mcp-agent-toolkit",
                    "rules": [{
                        "id": "dead-code",
                        "name": "Dead Code Detection",
                        "shortDescription": {
                            "text": "Code that is never executed or referenced"
                        },
                        "fullDescription": {
                            "text": "Detects functions, classes, and code blocks that are not reachable from any entry point"
                        },
                        "defaultConfiguration": {
                            "level": "warning"
                        }
                    }]
                }
            },
            // The library verdict, at RUN level: it is a property of the
            // analysis, not of any one result, and a SARIF consumer that cannot
            // read it cannot tell a library's exported API from dead code. This
            // is the format a CI pipeline ingests, so the caveat has to survive
            // the conversion. `null` when the analyzer did not record one.
            "properties": {
                "libraryTarget": result.library_target,
                // Whether rustc's dead-code lint ran at all. A CI pipeline
                // ingesting an empty SARIF has no other way to tell "clean"
                // from "the compiler layer was refused" (#1076).
                "compilerScan": result.compiler_scan,
                // Whether this SARIF is a replay from the dead-code cache
                // (`hit`) and which working tree it is keyed on (CRUX-04).
                "cache": result.cache,
            },
            "results": result.files.iter().flat_map(|file| {
                file.items.iter().map(|item| {
                    let level = match file.confidence {
                        ConfidenceLevel::High => "error",
                        ConfidenceLevel::Medium => "warning",
                        ConfidenceLevel::Low => "note",
                    };
                    json!({
                        "ruleId": "dead-code",
                        "level": level,
                        "message": {
                            "text": format!("{}: {}",
                                match item.item_type {
                                    DeadCodeType::Function => "Dead function",
                                    DeadCodeType::Class => "Dead class",
                                    DeadCodeType::Variable => "Dead variable",
                                    DeadCodeType::Module => "Dead module",
                                    DeadCodeType::UnreachableCode => "Unreachable code",
                                    DeadCodeType::Other => "Dead item",
                                },
                                item.reason
                            )
                        },
                        "locations": [{
                            "physicalLocation": {
                                "artifactLocation": {
                                    "uri": &file.path
                                },
                                "region": {
                                    "startLine": item.line
                                }
                            }
                        }]
                    })
                }).collect::<Vec<_>>()
            }).collect::<Vec<_>>()
        }]
    });
    Ok(serde_json::to_string_pretty(&sarif)?)
}


/// Format result as summary, told what the analyzer could and could not measure.
fn format_dead_code_as_summary_scoped(
    result: &crate::models::dead_code::DeadCodeResult,
    scope: DeadCodeReportScope,
) -> Result<String> {
    let mut output = String::new();

    write_dead_code_header(&mut output, result, scope)?;

    // Print the breakdown whenever there is anything to break down. Gating on
    // `dead_functions > 0` hid it exactly when it was needed: a report of 26
    // dead lines made entirely of dead fields showed no types at all.
    if result.summary.total_dead_lines > 0 || !result.files.is_empty() {
        write_dead_code_by_type_section(&mut output, result)?;
    }

    if !result.files.is_empty() {
        write_top_files_section(&mut output, &result.files)?;
    }

    Ok(output)
}

/// Write dead code analysis header section
/// "Files skipped (out of scope)", when the scan covered less than the tree.
///
/// Without this line a repo whose only dead code lives in test code got an
/// all-zero report headed by the project's whole file count — a clean bill of
/// health for files the scan never opened.
///
/// The parenthetical comes from the analyzer that did the skipping. It used to
/// be one hardcoded phrase naming the test tree AND the example and benchmark
/// trees, neither of which the cargo scan skips — and the Top Files list
/// directly beneath it was made of `examples/`.
fn write_skipped_line(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
    scope: DeadCodeReportScope,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;
    if result.total_files <= result.analyzed_files {
        return Ok(());
    }
    writeln!(
        output,
        "  {} {} ({})",
        c::label("Files skipped (out of scope):"),
        c::number(&(result.total_files - result.analyzed_files).to_string()),
        scope
            .skipped_kind
            .unwrap_or("the analyzer did not say which files")
    )?;
    Ok(())
}

/// The note that `--include`/`--exclude` filter the REPORT, not the walk.
///
/// Saying so is the difference between "Files analyzed: 2" being a fact about
/// the scan and it reading as a claim that the filter narrowed the scan — which
/// it does not: `--include 'examples/**'` on a two-file crate still analyzes
/// both files and still divides by the whole project's lines.
fn write_filter_note(output: &mut String, scope: DeadCodeReportScope) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;
    if !scope.list_filtered {
        return Ok(());
    }
    writeln!(
        output,
        "  {} --include/--exclude filter this report, not the scan; \
         the counts above and the percentage below cover every scanned file",
        c::label("Note:")
    )?;
    Ok(())
}

/// "Files found with dead code", naming every cut that removed the rest.
///
/// The file count alone left the categories below reading as measurements of
/// the project: "Dead functions: 0" over three dead functions the threshold had
/// just cut is the same contradiction #928 fixed inside the list, one level up.
fn write_omitted_line(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
    scope: DeadCodeReportScope,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;
    let omitted = result.files_omitted();
    if omitted == 0 {
        return Ok(());
    }
    writeln!(
        output,
        "  {} {} ({} not listed{}: {})",
        c::label("Files found with dead code:"),
        c::number(&result.files_with_dead_code_found.to_string()),
        c::number(&omitted.to_string()),
        omitted_items_note(scope.omitted),
        omission_reasons(result, scope).join(" or ")
    )?;
    Ok(())
}

fn write_dead_code_header(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
    scope: DeadCodeReportScope,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;

    writeln!(output, "{}\n", c::header("Dead Code Analysis Summary"))?;
    writeln!(
        output,
        "  {} {}",
        c::label("Files analyzed:"),
        c::number(&result.analyzed_files.to_string())
    )?;
    // Name the narrowing. Without it, a repo whose only dead code lives in test
    // code got an all-zero report headed by the project's whole file count -- a
    // clean bill of health for files the scan never opened.
    //
    // The parenthetical comes from the analyzer that did the skipping. It used
    // to be one hardcoded phrase naming the test tree AND the example and
    // benchmark trees, neither of which the cargo scan skips -- and the Top
    // Files list directly beneath it was made of `examples/`.
    write_skipped_line(output, result, scope)?;
    writeln!(
        output,
        "  {} {}",
        c::label("Files with dead code:"),
        c::number(&result.summary.files_with_dead_code.to_string())
    )?;
    // Name the cap instead of letting the reported count stand for the total:
    // `files_with_dead_code: 26` used to head a list of 4.
    // `--include`/`--exclude` filter the REPORT, not the walk. Saying so is the
    // difference between "Files analyzed: 2" being a fact about the scan and it
    // reading as a claim that the filter narrowed the scan -- which it does not:
    // `--include 'examples/**'` on a two-file crate still analyzes both files
    // and still divides by the whole project's lines.
    write_filter_note(output, scope)?;
    write_omitted_line(output, result, scope)?;
    writeln!(
        output,
        "  {} {}",
        c::label("Total dead lines:"),
        c::number(&result.summary.total_dead_lines.to_string())
    )?;
    // Named for its scope. Both this and the figure `--fail-on-violation`
    // compares are real, but they measure different sets — this one covers the
    // files actually LISTED (which `--min-dead-lines` and `--top-files` shrink),
    // the gate's covers every line walked. Printing this one as plain "Dead code
    // percentage" made them look like one number disagreeing with itself: a run
    // could report 0.0% here while the gate failed the same run at 100%.
    //
    // When there is NO project-wide figure at all — the multi-language analyzer
    // never counts total project lines — the note says so. It used to print a
    // bare "Dead code percentage: 100.0%" and then, in the same run,
    // `--fail-on-violation` bailed with "no project-wide dead-code percentage
    // was measured for this project": the report both stated a measurement and
    // denied making one.
    let scope_note = match scope.project_dead_percentage {
        Some(project) if result.files_omitted() > 0 || scope.list_filtered => {
            format!(" (listed files only; project-wide: {project:.1}%)")
        }
        Some(_) => String::new(),
        None => {
            " (listed files only; no project-wide figure was measured for this project)".to_string()
        }
    };
    writeln!(
        output,
        "  {}{} {}\n",
        c::label("Dead code percentage:"),
        c::dim(&scope_note),
        c::pct(f64::from(result.summary.dead_percentage), 5.0, 15.0)
    )?;

    write_library_target_line(output, result)?;
    write_compiler_scan_line(output, result)?;
    if !result.uncertain.is_empty() {
        let text = uncertain_without_compiler(result);
        writeln!(output, "  {} {text}\n", c::label("Uncertain:"))?;
    }

    Ok(())
}

/// State whether rustc's dead-code lint actually contributed to the list.
///
/// This is the second half of the same contract `write_library_target_line`
/// serves. A run whose `cargo check` was refused -- because compiling the crate
/// would have written a `Cargo.lock` into a repository pmat was only asked to
/// READ (#1076) -- searches for explicit `allow(dead_code)` admissions and
/// nothing else. That produces the identical report SHAPE over a far smaller
/// search, so "Total dead lines: 0" would read as a clean bill of health for a
/// scan that never looked. Printed on every cargo run, not only the reduced
/// ones: "the compiler layer ran" is a claim a reader should be able to SEE,
/// and an absent line is not one.
fn write_compiler_scan_line(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;

    let Some(scan) = &result.compiler_scan else {
        return Ok(());
    };
    writeln!(
        output,
        "  {} {} ({}) — {}\n",
        c::label("Compiler scan:"),
        scan.verdict,
        scan.reason,
        c::dim(&scan.detail)
    )?;
    if !scan.uncertain.is_empty() {
        writeln!(output, "  {} {}\n", c::label("Uncertain:"), uncertain_text(scan))?;
    }
    write_cache_line(output, result)?;

    Ok(())
}

/// State whether the analyzer decided this target was a library — the decision
/// that says whether an un-called export is above or below the line.
///
/// The `undetermined` verdict is the one that has to be readable: it means the
/// list DOES contain exported items, listed as dead because nothing calls them
/// rather than because they are known to be unreachable. The percentage printed
/// directly above it was "100.0%" over a Python package's entire public API.
fn write_library_target_line(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;

    let Some(library) = &result.library_target else {
        return Ok(());
    };
    writeln!(
        output,
        "  {} {} — {}",
        c::label("Library target:"),
        library.verdict,
        c::dim(&library.detail)
    )?;
    if let Some(roots) = library.exported_roots {
        if roots > 0 {
            writeln!(
                output,
                "  {} {} (exported items kept as entry points, not listed below)",
                c::label("Exported roots:"),
                c::number(&roots.to_string())
            )?;
        }
    }
    writeln!(output)?;

    Ok(())
}

/// What the omitted files took with them, in the categories the breakdown
/// section prints, so the two can be read against each other.
///
/// Empty when the caller has no item-level figures to offer (the renderer is
/// public and can be handed a default scope) rather than printing a zero it did
/// not measure.
fn omitted_items_note(omitted: DeadCodeFindingTotals) -> String {
    // Both spellings are written out: "class" does not pluralise by appending
    // an "s", and a report that prints "2 dead classs" undermines the figure
    // beside it.
    let counted = [
        ("dead function", "dead functions", omitted.dead_functions),
        ("dead class", "dead classes", omitted.dead_classes),
        ("dead module", "dead modules", omitted.dead_modules),
        (
            "unreachable block",
            "unreachable blocks",
            omitted.unreachable_blocks,
        ),
    ];
    let parts: Vec<String> = counted
        .iter()
        .filter(|(_, _, n)| *n > 0)
        .map(|(one, many, n)| {
            let label = if *n == 1 { one } else { many };
            format!("{n} {label}")
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(", holding {}", parts.join(", "))
    }
}

/// Write dead code by type breakdown section.
///
/// Every reported dead item lands in exactly one row. The "Dead variables" row
/// used to print `summary.dead_modules` — a module count under a variable label
/// — and fields, constants and statics were counted in no row at all, so a
/// report of 26 dead lines could show four zeros beneath it.
fn write_dead_code_by_type_section(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;

    let summary = &result.summary;
    let other_items = count_other_items(result);

    writeln!(output, "{}\n", c::subheader("Dead Code by Type"))?;
    for (label, value) in [
        ("Dead functions:", summary.dead_functions),
        ("Dead classes:", summary.dead_classes),
        ("Dead modules:", summary.dead_modules),
        ("Other (fields, constants, statics):", other_items),
        ("Unreachable blocks:", summary.unreachable_blocks),
    ] {
        writeln!(
            output,
            "  {} {}",
            c::label(label),
            c::number(&value.to_string())
        )?;
    }

    Ok(())
}

/// The items that belong in the "Other" row: bindings (fields, constants,
/// statics, variants) and anything whose kind the producer could not name.
///
/// ONE implementation, called by both renderers. #928: this predicate used to
/// be written out twice as `matches!(item.item_type, DeadCodeType::Variable)`,
/// and because a dead MODULE was also typed `Variable` back then, every module
/// was counted in BOTH the "Dead modules" row and this one — the two rows
/// summed to more items than the report listed.
fn count_other_items(result: &crate::models::dead_code::DeadCodeResult) -> usize {
    use crate::models::dead_code::DeadCodeType;

    result
        .files
        .iter()
        .flat_map(|f| f.items.iter())
        .filter(|item| matches!(item.item_type, DeadCodeType::Variable | DeadCodeType::Other))
        .count()
}

/// Write top files with dead code section
fn write_top_files_section(
    output: &mut String,
    files: &[crate::models::dead_code::FileDeadCodeMetrics],
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;

    writeln!(output, "\n{}\n", c::subheader("Top Files with Dead Code"))?;
    for (i, file) in files.iter().take(10).enumerate() {
        writeln!(
            output,
            "  {}. {} - {} dead ({} lines)",
            c::number(&(i + 1).to_string()),
            c::path(&file.path),
            c::pct(f64::from(file.dead_percentage), 5.0, 15.0),
            c::number(&file.dead_lines.to_string())
        )?;
    }

    Ok(())
}

/// Format result as markdown
fn format_dead_code_as_markdown(
    result: &crate::models::dead_code::DeadCodeResult,
) -> Result<String> {
    let mut sections = Vec::new();

    // Build summary section
    sections.push(format_dead_code_summary_section(result));

    // Build breakdown section if needed
    if result.summary.dead_functions > 0 {
        sections.push(format_dead_code_breakdown_section(result));
    }

    // Build file details section if needed
    if !result.files.is_empty() {
        sections.push(format_dead_code_file_details_section(&result.files));
    }

    // Build recommendations section
    sections.push(format_dead_code_recommendations_section());

    Ok(sections.join("\n"))
}

fn format_dead_code_summary_section(result: &crate::models::dead_code::DeadCodeResult) -> String {
    // Every row below the first two is scoped to the LISTED files. When the
    // report's filters removed files, saying so is the difference between
    // "Files with Dead Code | 0" being a measurement and it being a filter
    // artefact that reads as a clean bill of health.
    let omitted = result.files_omitted();
    let omission_row = if omitted > 0 {
        format!(
            "| Files Found with Dead Code | {} |\n\
             | Files Not Listed (filtered) | {} |\n",
            result.files_with_dead_code_found, omitted
        )
    } else {
        String::new()
    };

    let library_row = markdown_library_row(result);
    let compiler_row = match result.uncertain.is_empty() {
        true => markdown_compiler_scan_row(result),
        false => format!("| Uncertain | {} |\n", uncertain_without_compiler(result)),
    };
    let cache_row = markdown_cache_row(result);

    format!(
        "# Dead Code Analysis Report\n\n\
         ## Summary\n\n\
         | Metric | Value |\n\
         |--------|-------|\n\
         | Files Analyzed | {} |\n\
         | Files Skipped (out of scope) | {} |\n\
         | Files with Dead Code | {} |\n\
         {omission_row}\
         | Total Dead Lines | {} |\n\
         | Dead Code Percentage | {:.2}% |\n\
         {library_row}\
         {compiler_row}\
         {cache_row}",
        result.analyzed_files,
        result.total_files.saturating_sub(result.analyzed_files),
        result.summary.files_with_dead_code,
        result.summary.total_dead_lines,
        result.summary.dead_percentage
    )
}

/// The library verdict as a markdown table row, empty when the analyzer
/// recorded none.
///
/// It sits directly under the percentage because that is the figure it
/// qualifies: "100.00%" over a library's whole public API is a different
/// statement from "100.00%" over three abandoned helpers, and the table gave a
/// reader no way to tell which they were looking at.
fn markdown_library_row(result: &crate::models::dead_code::DeadCodeResult) -> String {
    match &result.library_target {
        Some(library) => format!(
            "| Library Target | {} — {} |\n",
            library.verdict,
            // Pipes would break the row; the detail is prose and contains none
            // today, but a future reason must not be able to corrupt the table.
            library.detail.replace('|', "\\|")
        ),
        None => String::new(),
    }
}

/// Whether rustc's dead-code lint ran, as a markdown table row.
///
/// Beside the percentage for the same reason the library row is: a `0.00%` from
/// a full compile and a `0.00%` from a suppression scan alone are the same
/// characters and different facts (#1076).
fn markdown_compiler_scan_row(result: &crate::models::dead_code::DeadCodeResult) -> String {
    match &result.compiler_scan {
        Some(scan) => format!(
            "| Compiler Scan | {} ({}) — {} |\n",
            scan.verdict,
            scan.reason,
            // Pipes would break the row.
            scan.detail.replace('|', "\\|")
        ) + &match scan.uncertain.is_empty() {
            true => String::new(),
            false => format!("| Uncertain | {} |\n", uncertain_text(scan)),
        },
        None => String::new(),
    }
}

/// The same for an analyzer that reads the source without a compiler.
fn uncertain_without_compiler(result: &crate::models::dead_code::DeadCodeResult) -> String {
    format!(
        "{} more items look dead, but something this analysis cannot see may use them \
         (`--format json` lists them with the reason)",
        result.uncertain.len()
    )
}

/// The items that are not in the list of dead ones, although they look dead here.
fn uncertain_text(scan: &crate::models::dead_code::CompilerScanReport) -> String {
    format!(
        "{} more items look dead in this build, but code for another platform or feature names \
         them (`--format json` lists them)",
        scan.uncertain.len()
    )
}

/// Write the markdown breakdown table.
///
/// The `Modules` row prints `summary.dead_modules`, which is a MODULE count on
/// the cargo path. It was labelled `Variables` here -- the same mislabel the
/// text renderer carried (#721) -- so a cargo run reported its dead modules
/// under a row heading no producer fills. Fields, constants and statics are
/// counted from the items themselves, exactly as the text renderer does, so
/// every reported dead item lands in one row.
fn format_dead_code_breakdown_section(result: &crate::models::dead_code::DeadCodeResult) -> String {
    let summary = &result.summary;
    let other_items = count_other_items(result);

    format!(
        "## Dead Code Breakdown\n\n\
         | Type | Count |\n\
         |------|-------|\n\
         | Functions | {} |\n\
         | Classes | {} |\n\
         | Modules | {} |\n\
         | Other (fields, constants, statics) | {} |\n\
         | Unreachable Blocks | {} |\n",
        summary.dead_functions,
        summary.dead_classes,
        summary.dead_modules,
        other_items,
        summary.unreachable_blocks
    )
}

fn format_dead_code_file_details_section(
    files: &[crate::models::dead_code::FileDeadCodeMetrics],
) -> String {
    let mut output = String::from(
        "## File Details\n\n\
         | File | Dead % | Dead Lines | Confidence | Items |\n\
         |------|--------|------------|------------|-------|\n",
    );

    for file in files.iter().take(20) {
        output.push_str(&format!(
            "| {} | {:.1}% | {} | {:?} | {} |\n",
            file.path,
            file.dead_percentage,
            file.dead_lines,
            file.confidence,
            file.items.len()
        ));
    }

    output
}

fn format_dead_code_recommendations_section() -> String {
    "## Recommendations\n\n\
     1. **Review High Confidence Dead Code**: Start with files marked as high confidence.\n\
     2. **Check Test Coverage**: Dead code often indicates missing tests.\n\
     3. **Consider Refactoring**: Large amounts of dead code may indicate design issues.\n\
     4. **Remove Carefully**: Ensure code is truly dead before removal.\n"
        .to_string()
}

/// Write dead code output to file or stdout
async fn write_dead_code_output(content: String, output: Option<PathBuf>) -> Result<()> {
    match output {
        Some(path) => {
            tokio::fs::write(&path, content).await?;
            crate::status_eprintln!("📝 Results written to: {}", path.display());
        }
        None => {
            println!("{content}");
        }
    }
    Ok(())
}

/// Decline to measure, in a shape the requested format's reader can parse.
///
/// Issue #1050 P7. `analyze dead-code --format json` over a cargo WORKSPACE
/// root wrote a full, actionable refusal to stderr — naming the virtual
/// manifest and every member crate — and **zero bytes** to stdout, at exit 1.
/// For a machine consumer that is indistinguishable from an empty result, a
/// crash, or a process killed before it wrote anything: `json.load()` raises
/// `JSONDecodeError` and there is no field to test.
///
/// `tdg` already answers this class of failure with `{"not_measured": true,
/// "score": {"total": null, …}}` at exit 5, and one tool must not answer the
/// same question two ways. So:
///
/// * the machine formats (`json`, `sarif`) get a BODY, carrying the same
///   sentence stderr carries and nulls — never zeros, never `[]` — everywhere a
///   measurement would have been. `dead_functions: 0` and `files: []` are what
///   a CLEAN crate reports, and a refusal must not be readable as a clean bill
///   of health;
/// * every format, text included, exits [`ExitCode::AnalysisError`] (5). The
///   code is a property of the FAILURE, not of the rendering — see
///   `crate::cli_exit` — so `--format summary` and `--format json` cannot
///   disagree about whether a measurement happened.
async fn refuse_dead_code_measurement(
    path: &Path,
    format: &DeadCodeOutputFormat,
    output: Option<PathBuf>,
    error: anyhow::Error,
) -> Result<()> {
    let body = match format {
        DeadCodeOutputFormat::Json => Some(dead_code_refusal_json(path, &error)),
        DeadCodeOutputFormat::Sarif => Some(dead_code_refusal_sarif(path, &error)),
        // The text renderings already say all of this, in prose, on stderr.
        DeadCodeOutputFormat::Summary | DeadCodeOutputFormat::Markdown => None,
    };
    if let Some(body) = body {
        write_dead_code_output(body, output).await?;
    }
    Err(crate::cli_exit::analysis_error(error))
}

/// The refusal as JSON: every key a successful run publishes, with `null` where
/// a number would be, plus the two fields that say what happened.
fn dead_code_refusal_json(path: &Path, error: &anyhow::Error) -> String {
    let document = serde_json::json!({
        // The field a consumer branches on, named as `tdg` names it.
        "not_measured": true,
        // The same sentence stderr carries, verbatim. A reason a machine can
        // read is the difference between "retry" and "point --path elsewhere".
        "reason": format!("{error:#}"),
        "path": path.display().to_string(),
        // Nulls, not zeros: `0` here is what a crate with no dead code reports.
        "summary": {
            "total_files_analyzed": serde_json::Value::Null,
            "files_with_dead_code": serde_json::Value::Null,
            "total_dead_lines": serde_json::Value::Null,
            "dead_percentage": serde_json::Value::Null,
            "dead_functions": serde_json::Value::Null,
            "dead_classes": serde_json::Value::Null,
            "dead_modules": serde_json::Value::Null,
            "unreachable_blocks": serde_json::Value::Null,
        },
        // Null, not `[]`. An empty array is a measured claim that nothing was
        // found; nothing was looked at.
        "files": serde_json::Value::Null,
        "files_analyzed": serde_json::Value::Null,
        "files_discovered": serde_json::Value::Null,
        "total_files": serde_json::Value::Null,
    });
    serde_json::to_string_pretty(&document).unwrap_or_else(|_| {
        // Serialising three nulls and a string cannot fail, but a refusal that
        // fell back to zero bytes would reintroduce the whole defect.
        format!(
            "{{\"not_measured\":true,\"reason\":\"{}\"}}",
            error.to_string().escape_default()
        )
    })
}

/// The refusal as SARIF: a run with no results is a clean scan, so the reason
/// travels as a tool execution NOTIFICATION with `executionSuccessful: false` —
/// the shape SARIF has for "this tool declined", rather than a silent pass.
fn dead_code_refusal_sarif(path: &Path, error: &anyhow::Error) -> String {
    let document = serde_json::json!({
        "version": "2.1.0",
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "pmat",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/paiml/paiml-mcp-agent-toolkit",
                }
            },
            "invocations": [{
                "executionSuccessful": false,
                "workingDirectory": { "uri": path.display().to_string() },
                "toolExecutionNotifications": [{
                    "level": "error",
                    "message": { "text": format!("{error:#}") }
                }]
            }],
            "results": serde_json::Value::Null,
        }]
    });
    serde_json::to_string_pretty(&document).unwrap_or_else(|_| {
        format!(
            "{{\"executionSuccessful\":false,\"reason\":\"{}\"}}",
            error.to_string().escape_default()
        )
    })
}

/// Say whether the findings were replayed from the dead-code cache and which
/// working tree they are keyed on — the line that makes a 0.2 s replay
/// distinguishable from a 50 s compiler pass (CRUX-04, #1153).
fn write_cache_line(
    output: &mut String,
    result: &crate::models::dead_code::DeadCodeResult,
) -> Result<()> {
    use crate::cli::colors as c;
    use std::fmt::Write;
    let Some(cache) = &result.cache else {
        return Ok(());
    };
    let when = cache
        .written_at
        .map_or_else(|| "nothing written".to_string(), |t| t.to_rfc3339());
    writeln!(
        output,
        "  {} {} (working tree {}, entry {})\n",
        c::label("Cache:"),
        if cache.hit {
            "hit — findings replayed"
        } else {
            "miss — analyzer ran"
        },
        &cache.tree_hash[..cache.tree_hash.len().min(12)],
        when
    )?;
    Ok(())
}

/// The cache row beside the compiler-scan row (CRUX-04, #1153).
fn markdown_cache_row(result: &crate::models::dead_code::DeadCodeResult) -> String {
    match &result.cache {
        Some(cache) => format!(
            "| Cache | {} (working tree {}, entry {}) |\n",
            if cache.hit {
                "hit — findings replayed"
            } else {
                "miss — analyzer ran"
            },
            &cache.tree_hash[..cache.tree_hash.len().min(12)],
            cache
                .written_at
                .map_or_else(|| "nothing written".to_string(), |t| t.to_rfc3339())
        ),
        None => String::new(),
    }
}

/// Format result as JSON, with no analyzer scope information.
#[cfg(test)]
fn format_dead_code_as_json(result: &crate::models::dead_code::DeadCodeResult) -> Result<String> {
    format_dead_code_as_json_scoped(result, DeadCodeReportScope::default())
}

/// Format result as summary, with no analyzer scope information.
///
/// Every figure the renderer cannot verify is then reported as unknown rather
/// than guessed: no project-wide percentage, no name for the skipped files.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
#[cfg(test)]
pub fn format_dead_code_as_summary(
    result: &crate::models::dead_code::DeadCodeResult,
) -> Result<String> {
    format_dead_code_as_summary_scoped(result, DeadCodeReportScope::default())
}

