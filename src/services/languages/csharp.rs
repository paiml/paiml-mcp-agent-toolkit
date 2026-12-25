#![cfg_attr(coverage_nightly, coverage(off))]
//! C# declarations and complexity, found line by line.

use super::line_scan::{
    complexity, count_members, items_of_lines, method_name, public_or, qualified, scannable,
    visibility, word_after,
};
use crate::services::context::AstItem;

/// Classes, then methods and `=>` properties, then interfaces.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn csharp_items(source: &str) -> Result<Vec<AstItem>, String> {
    if scannable(source, "C#")?.is_none() {
        return Ok(Vec::new());
    }
    let namespace = source
        .lines()
        .find_map(|line| line.trim().strip_prefix("namespace ").filter(|rest| !rest.ends_with(';')))
        .map_or("", |rest| rest.split('{').next().unwrap_or(rest).trim());
    let in_type = |line: &str| line.contains("class") || line.contains("interface");
    let has_call = |line: &str| line.contains('(') && line.contains(')');
    let is_member = |line: &str| {
        (has_call(line) || line.contains(" => ")) && !visibility(line, "").is_empty() && !in_type(line)
    };
    let classes = items_of_lines(source, |line| {
        let name = word_after(line, "class")?.trim_end_matches('{');
        Some(AstItem::Struct {
            name: qualified(namespace, name),
            visibility: public_or(line, "internal"),
            fields_count: count_members(source, name, is_member),
            derives: vec![],
            line: 1,
        })
    });
    let methods = items_of_lines(source, |line| {
        let name = if in_type(line) {
            None
        } else if has_call(line) {
            method_name(line)
        } else {
            let (before, _) = line.split_once(" => ")?;
            before.split_whitespace().last()
        };
        Some(AstItem::Function {
            name: qualified(namespace, name?),
            visibility: visibility(line, "internal"),
            is_async: line.contains("async"),
            line: 1,
        })
    });
    let interfaces = items_of_lines(source, |line| {
        let name = word_after(line, "interface")?.trim_end_matches('{');
        Some(AstItem::Trait {
            name: qualified(namespace, name),
            visibility: public_or(line, "internal"),
            line: 1,
        })
    });
    Ok(classes.chain(methods).chain(interfaces).collect())
}

/// Cyclomatic and cognitive complexity of a C# file.
#[provable_contracts_macros::contract("counting-v1.yaml", equation = "cognitive_at_most_cyclomatic")]
pub fn csharp_complexity(source: &str) -> (u32, u32) {
    let branches = ["if ", "while ", "for ", "foreach "];
    complexity(source, &branches, &["case ", "catch ", "switch "])
}

include!("csharp_tests.rs");

include!("csharp_property_tests.rs");
