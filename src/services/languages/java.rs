#![cfg_attr(coverage_nightly, coverage(off))]
//! Java declarations, found line by line.

use super::line_scan::{
    count_members, items_of_lines, method_name, public_or, qualified, scannable, visibility,
    word_after,
};
use crate::services::context::AstItem;

/// Classes, then methods, then interfaces.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn java_items(source: &str) -> Result<Vec<AstItem>, String> {
    if scannable(source, "Java")?.is_none() {
        return Ok(Vec::new());
    }
    let package = source
        .lines()
        .find_map(|line| line.trim().strip_prefix("package ")?.strip_suffix(';'))
        .map_or("", str::trim);
    let is_member = |line: &str| {
        line.contains('(')
            && line.contains(')')
            && !visibility(line, "").is_empty()
            && !line.contains("class")
    };
    let classes = items_of_lines(source, |line| {
        let name = type_name(line, "class")?;
        Some(AstItem::Struct {
            name: qualified(package, name),
            visibility: public_or(line, "package"),
            fields_count: count_members(source, name, is_member),
            derives: vec![],
            line: 1,
        })
    });
    let methods = items_of_lines(source, |line| {
        let call = line.contains(')') && !line.contains("class");
        let name = method_name(line).filter(|_| call)?;
        Some(AstItem::Function {
            name: qualified(package, name),
            visibility: visibility(line, "package"),
            is_async: false,
            line: 1,
        })
    });
    let interfaces = items_of_lines(source, |line| {
        Some(AstItem::Trait {
            name: qualified(package, type_name(line, "interface")?),
            visibility: public_or(line, "package"),
            line: 1,
        })
    });
    Ok(classes.chain(methods).chain(interfaces).collect())
}

fn type_name<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let name = word_after(line, keyword).filter(|_| line.contains('{'))?;
    Some(name.trim_end_matches('{'))
}

include!("java_tests.rs");
