//! The report of `pmat analyze duplicates` in its six formats.
//!
//! `--top-files` limits what is listed and never what is measured.

use super::{CloneType, DuplicateBlock, DuplicateReport, FileStats};
use crate::cli::{colors as c, DuplicateOutputFormat as Format};
use crate::services::duplicate_functions::project::share;
use anyhow::Result;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

/// Blocks that `--format human` shows. `detailed` shows all, `summary` none.
const HUMAN_BLOCK_LIMIT: usize = 20;

pub(super) fn render(
    report: &DuplicateReport,
    format: &Format,
    top_files: usize,
) -> Result<String> {
    let listing = Listing::of(report, top_files);
    match format {
        Format::Json => Ok(serde_json::to_string_pretty(&as_json(report, &listing))?),
        Format::Sarif => Ok(serde_json::to_string_pretty(&as_sarif(&listing))?),
        Format::Csv => Ok(as_csv(&listing)),
        Format::Summary => as_text(report, &listing, 0),
        Format::Human => as_text(report, &listing, HUMAN_BLOCK_LIMIT),
        Format::Detailed => as_text(report, &listing, usize::MAX),
    }
}

/// The files with the most copies, and the blocks with a place in them.
struct Listing<'a> {
    files: Vec<(&'a String, &'a FileStats)>,
    copies: Vec<&'a DuplicateBlock>,
    similar: Vec<&'a DuplicateBlock>,
    top_files: usize,
}

impl<'a> Listing<'a> {
    fn of(report: &'a DuplicateReport, top_files: usize) -> Self {
        let mut files: Vec<_> = report.file_statistics.iter().collect();
        files.sort_by(|a, b| {
            let (one, other) = (a.1.duplication_percentage, b.1.duplication_percentage);
            other.total_cmp(&one).then_with(|| a.0.cmp(b.0))
        });
        let files = crate::cli::top_files_slice(&files, top_files).to_vec();
        let named: HashSet<&str> = files.iter().map(|(file, _)| file.as_str()).collect();
        let listed = |blocks: &'a [DuplicateBlock]| {
            let has_place = |b: &&DuplicateBlock| {
                let mut places = b.locations.iter();
                places.any(|place| named.contains(place.file.as_str()))
            };
            blocks.iter().filter(has_place).collect()
        };
        Self {
            copies: listed(&report.duplicate_blocks),
            similar: listed(&report.similar_blocks),
            files,
            top_files,
        }
    }

    fn blocks(&self) -> impl Iterator<Item = &'a DuplicateBlock> + '_ {
        self.copies.iter().chain(&self.similar).copied()
    }
}

fn as_json(report: &DuplicateReport, listing: &Listing<'_>) -> serde_json::Value {
    let count = |kind: CloneType| {
        let blocks = report.duplicate_blocks.iter();
        blocks.filter(|b| b.clone_type == kind).count()
    };
    let files: BTreeMap<_, _> = listing.files.iter().copied().collect();
    let (copies, similar) = (report.duplicate_blocks.len(), report.similar_blocks.len());
    json!({
        "total_duplicates": copies,
        "duplicate_lines": report.duplicate_lines,
        "total_lines": report.total_lines,
        "duplication_percentage": report.duplication_percentage,
        "duplicate_blocks": listing.copies,
        "similar_blocks": listing.similar,
        "file_statistics": files,
        "listing": {
            "top_files": listing.top_files,
            "files_total": report.file_statistics.len(),
            "files_listed": listing.files.len(),
            "files_truncated": listing.files.len() < report.file_statistics.len(),
            "blocks_total": copies,
            "blocks_listed": listing.copies.len(),
            "blocks_truncated": listing.copies.len() < copies,
            "similar_total": similar,
            "similar_listed": listing.similar.len(),
        },
        "exact_duplicates": count(CloneType::Exact),
        "renamed_duplicates": count(CloneType::Renamed),
        "structural_similarities": similar,
        "not_measured": report.not_measured,
        "metrics": {
            "files_processed": report.file_statistics.len(),
            "blocks_analyzed": copies,
        },
    })
}

fn as_sarif(listing: &Listing<'_>) -> serde_json::Value {
    let results = listing.blocks().map(|block| {
        let places = block.locations.iter().map(|place| {
            json!({"physicalLocation": {
                "artifactLocation": {"uri": place.file},
                "region": {"startLine": place.start_line, "endLine": place.end_line},
            }})
        });
        let (rule, level) = match block.clone_type {
            CloneType::NearMiss => ("similar-code", "note"),
            _ => ("duplicate-code", "warning"),
        };
        json!({
            "ruleId": rule,
            "level": level,
            "message": {"text": title(block)},
            "locations": places.collect::<Vec<_>>(),
        })
    });
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {"driver": {
                "name": "pmat-duplicates",
                "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/paiml/paiml-mcp-agent-toolkit",
                "semanticVersion": env!("CARGO_PKG_VERSION"),
            }},
            "results": results.collect::<Vec<_>>(),
        }],
    })
}

/// One row for every function but the first of its block, next to the first.
fn as_csv(listing: &Listing<'_>) -> String {
    let mut csv = String::from("Type,File1,Start1,End1,File2,Start2,End2\n");
    for block in listing.blocks() {
        let mut places = block
            .locations
            .iter()
            .map(|place| format!("{},{},{}", place.file, place.start_line, place.end_line));
        let first = places.next().unwrap_or_default();
        for other in places {
            csv += &format!("{},{first},{other}\n", block.clone_type.label());
        }
    }
    csv
}

fn title(block: &DuplicateBlock) -> String {
    let (count, lines) = (block.locations.len(), block.lines);
    match block.clone_type {
        CloneType::NearMiss => format!(
            "{count} similar functions, {:.0}%, up to {lines} lines",
            100.0 * block.similarity
        ),
        kind => format!(
            "{count} {} copies of a function, {lines} lines",
            kind.label()
        ),
    }
}

fn as_text(report: &DuplicateReport, listing: &Listing<'_>, limit: usize) -> Result<String> {
    let mut out = format!("{}\n\n", c::header("Duplicate Code Analysis"));
    writeln!(out, "{}", c::subheader("Summary"))?;
    let number = |n: usize| c::number(&n.to_string());
    let copies = report.duplicate_blocks.len();
    writeln!(out, "  Copied functions: {} group(s)", number(copies))?;
    let (lines, total) = (report.duplicate_lines, report.total_lines);
    writeln!(
        out,
        "  Duplicate lines: {} / {}",
        number(lines),
        number(total)
    )?;
    let percentage = c::pct(share(lines, total), 5.0, 15.0);
    writeln!(out, "  Duplication percentage: {percentage}")?;
    let similar = number(report.similar_blocks.len());
    writeln!(out, "  Similar functions, a hint: {similar} group(s)")?;
    for (why, files) in &report.not_measured {
        writeln!(
            out,
            "  Not measured: {} file(s), {why}",
            number(files.len())
        )?;
    }
    writeln!(out, "\n{}\n", c::subheader("Top Files by Duplication"))?;
    for (i, (file, stats)) in listing.files.iter().enumerate() {
        writeln!(
            out,
            "  {}. {} - {} duplication ({} / {} lines)",
            number(i + 1),
            c::path(crate::cli::report_paths::report_path(file)),
            c::pct(stats.duplication_percentage, 5.0, 15.0),
            number(stats.duplicate_lines),
            number(stats.total_lines),
        )?;
    }
    if limit > 0 {
        write_blocks(
            &mut out,
            "Copied Functions",
            &report.duplicate_blocks,
            limit,
        )?;
        write_blocks(&mut out, "Similar Functions", &report.similar_blocks, limit)?;
    }
    Ok(out)
}

fn write_blocks(
    out: &mut String,
    heading: &str,
    blocks: &[DuplicateBlock],
    limit: usize,
) -> Result<()> {
    if blocks.is_empty() {
        return Ok(());
    }
    writeln!(out, "\n{}\n", c::subheader(heading))?;
    for (i, block) in blocks.iter().enumerate().take(limit) {
        writeln!(out, "  {}. {}", i + 1, title(block))?;
        for place in &block.locations {
            let file = c::path(crate::cli::report_paths::report_path(&place.file));
            let (start, end, name) = (place.start_line, place.end_line, &place.name);
            writeln!(out, "    {file}:{start}-{end} {name}")?;
        }
    }
    if blocks.len() > limit {
        writeln!(out, "  ... and {} more", blocks.len() - limit)?;
    }
    Ok(())
}
