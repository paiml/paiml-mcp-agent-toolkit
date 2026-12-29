#![cfg_attr(coverage_nightly, coverage(off))]

// CC-005: Example code duplication detection

use super::helpers::copies;
use super::types::{CcSeverity, CrateInfo, CrossCrateFinding};
use crate::services::agent_context::FunctionEntry;
use crate::services::duplicate_functions::Options;
use std::path::Path;

/// CC-005: Detect when example code duplicates production source.
///
/// Compares the functions of the files in `examples/` with those of the crate.
/// A copy is no curated demonstration: the example could call the original.
pub(super) fn detect_cc005_example_duplication(
    crate_functions: &[(CrateInfo, Vec<FunctionEntry>)],
    threshold: f64,
) -> Vec<CrossCrateFinding> {
    let options = Options {
        threshold,
        ..Options::default()
    };
    let mut findings = Vec::new();
    for (crate_info, functions) in crate_functions {
        let examples = example_files(&crate_info.path.join("examples"));
        let of_examples = examples.iter().map(|(path, text)| (&**path, &**text));
        let of_crate = functions.iter().map(|f| (&*f.file_path, &*f.source));
        let sources: Vec<_> = of_examples.chain(of_crate).collect();
        for group in copies(&sources, &options) {
            let original = group.functions.iter().find_map(|(source, _)| {
                let function = source.checked_sub(examples.len())?;
                functions.get(function)
            });
            let Some(original) = original else {
                continue;
            };
            let in_examples = group.functions.iter().filter_map(|(source, name)| {
                let (path, _) = examples.get(*source)?;
                Some((path, name))
            });
            findings.extend(in_examples.map(|(path, name)| {
                example_finding(crate_info, (path, name), original, group.similarity)
            }));
        }
    }
    findings
}

fn example_finding(
    crate_info: &CrateInfo,
    (path, name): (&str, &str),
    original: &FunctionEntry,
    similarity: f64,
) -> CrossCrateFinding {
    CrossCrateFinding {
        rule: "CC-005".to_string(),
        severity: CcSeverity::Advisory,
        crate_a: crate_info.name.clone(),
        crate_b: crate_info.name.clone(),
        function_a: name.to_string(),
        function_b: original.function_name.clone(),
        file_a: path.to_string(),
        file_b: original.file_path.clone(),
        similarity: Some(similarity),
        recommendation: format!(
            "`{name}` in '{path}' is {:.0}% similar to {}::{}; consider calling it",
            similarity * 100.0,
            crate_info.name,
            original.function_name
        ),
    }
}

/// The files directly in `examples`, as `examples/<name>`, with their text.
fn example_files(examples: &Path) -> Vec<(String, String)> {
    let entries = std::fs::read_dir(examples).into_iter().flatten().flatten();
    let files = entries.filter_map(|entry| {
        let text = std::fs::read_to_string(entry.path()).ok()?;
        Some((
            format!("examples/{}", entry.file_name().to_string_lossy()),
            text,
        ))
    });
    files.collect()
}
