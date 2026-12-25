#![cfg_attr(coverage_nightly, coverage(off))]
//! Kotlin declarations and complexity, found line by line.

use super::line_scan::{
    complexity, count_members, items_of_lines, qualified, scannable, visibility, word_after,
};
use crate::services::context::AstItem;
use std::path::Path;

/// Classes, then functions, then interfaces.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn kotlin_items(source: &str) -> Result<Vec<AstItem>, String> {
    if scannable(source, "Kotlin")?.is_none() {
        return Ok(Vec::new());
    }
    let package = source
        .lines()
        .find_map(|line| line.trim().strip_prefix("package "))
        .map_or("", str::trim);
    let is_member = |line: &str| line.contains("fun ") && !line.contains("class");
    let classes = items_of_lines(source, |line| {
        // A primary constructor stands directly after the name: `class Person(val name: String)`.
        let name = word_after(line, "class")?.split('(').next()?;
        let name = name.trim_end_matches('{').trim_end_matches(':');
        (!name.is_empty()).then(|| AstItem::Struct {
            name: qualified(package, name),
            visibility: "public".to_string(),
            fields_count: count_members(source, name, is_member),
            derives: vec![],
            line: 1,
        })
    });
    let functions = items_of_lines(source, |line| {
        let head = line.contains('(') && !line.contains("class");
        let name = word_after(line, "fun").filter(|_| head)?.split('(').next()?;
        Some(AstItem::Function {
            name: qualified(package, name),
            visibility: visibility(line, "public"),
            is_async: line.contains("suspend"),
            line: 1,
        })
    });
    let interfaces = items_of_lines(source, |line| {
        let name = word_after(line, "interface")?.trim_end_matches('{');
        Some(AstItem::Trait {
            name: qualified(package, name),
            visibility: "public".to_string(),
            line: 1,
        })
    });
    Ok(classes.chain(functions).chain(interfaces).collect())
}

/// Cyclomatic and cognitive complexity of a Kotlin file.
#[provable_contracts_macros::contract("counting-v1.yaml", equation = "cognitive_at_most_cyclomatic")]
pub fn kotlin_complexity(source: &str) -> (u32, u32) {
    complexity(source, &["if ", "while ", "for "], &["when ", "catch "])
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_kotlin_file(file_path: &Path) -> anyhow::Result<Vec<AstItem>> {
    let source = std::fs::read_to_string(file_path)?;
    kotlin_items(&source).map_err(|e| anyhow::anyhow!("{e}"))
}

include!("kotlin_tests.rs");
