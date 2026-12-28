//! The dead code that a project already knows, so that a check can fail on new dead code only.
//!
//! An entry is a file and the full name of the item, because a line number changes with every edit
//! above it.

use crate::models::dead_code::{DeadCodeItem, FileDeadCodeMetrics};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) const BASELINE_FILE: &str = ".pmat-dead-code.toml";

const HEADER: &str = "\
# Dead code that was here before the check CB-304. Only dead code that is not in this list fails.
# Written by `pmat analyze dead-code --write-baseline`, which removes entries and never adds one.
";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub file: String,
    pub name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Baseline {
    #[serde(default)]
    known: Vec<Entry>,
}

/// `None` if the project has no baseline.
pub(crate) fn read_baseline(root: &Path) -> Result<Option<Vec<Entry>>> {
    let path = root.join(BASELINE_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)?;
    let baseline: Baseline =
        toml::from_str(&text).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Some(baseline.known))
}

pub(crate) fn write_baseline(root: &Path, mut entries: Vec<Entry>) -> Result<()> {
    entries.sort();
    let text = toml::to_string(&Baseline { known: entries })?;
    let path = root.join(BASELINE_FILE);
    std::fs::write(&path, format!("{HEADER}\n{text}"))
        .with_context(|| format!("cannot write {}", path.display()))
}

/// The entries of `left` that `right` does not have. A name can stand in one file twice.
pub(crate) fn missing_in(left: &[Entry], right: &[Entry]) -> Vec<Entry> {
    let mut counts: BTreeMap<&Entry, usize> = BTreeMap::new();
    for entry in right {
        *counts.entry(entry).or_default() += 1;
    }
    let mut missing = Vec::new();
    for entry in left {
        match counts.get_mut(entry) {
            Some(count) if *count > 0 => *count -= 1,
            _ => missing.push(entry.clone()),
        }
    }
    missing
}

/// Every dead item of a report.
pub(crate) fn entries(root: &Path, files: &[FileDeadCodeMetrics]) -> Vec<Entry> {
    let entries_of = |file: &FileDeadCodeMetrics| -> Vec<Entry> {
        let bytes = std::fs::read(root.join(&file.path)).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let items = file.items.iter();
        let items = items.map(|item| Entry {
            file: below(root, &file.path),
            name: full_name(&lines, item),
        });
        items.collect()
    };
    let mut all: Vec<Entry> = files.iter().flat_map(entries_of).collect();
    all.sort();
    all
}

/// The path from the root on, the same on every machine
fn below(root: &Path, file: &str) -> String {
    let path = Path::new(file);
    let short = path.strip_prefix(root).unwrap_or(path);
    short.to_string_lossy().replace('\\', "/")
}

/// `Car.stop` for `stop` in `impl Car` or in `class Car`
fn full_name(lines: &[&str], item: &DeadCodeItem) -> String {
    let at = (item.line as usize).saturating_sub(1);
    let owner = lines.get(at).and_then(|line| {
        let start = line.find(&item.name)?;
        owner_before(&line[..start]).or_else(|| owner_above(&lines[..at], indent(line)))
    });
    match owner {
        Some(owner) => format!("{owner}.{}", item.name),
        None => item.name.clone(),
    }
}

/// `Car::stop`, `Car.stop`, `Car:stop` and `func (c *Car) stop`
fn owner_before(text: &str) -> Option<String> {
    let owner = match text.trim_end().strip_suffix(')') {
        Some(receiver) => receiver,
        None => text
            .strip_suffix("::")
            .or_else(|| text.strip_suffix(['.', ':']))?,
    };
    words(owner).last().map(|word| word.to_string())
}

const HOLDERS: &[&str] = &[
    "impl",
    "trait",
    "struct",
    "enum",
    "union",
    "class",
    "interface",
    "namespace",
];

/// The type around the item: the next line above that is less far to the right
fn owner_above(above: &[&str], mut limit: usize) -> Option<String> {
    for line in above.iter().rev().filter(|line| !line.trim().is_empty()) {
        if indent(line) >= limit {
            continue;
        }
        limit = indent(line);
        if let Some(owner) = held_by(line) {
            return Some(owner);
        }
    }
    None
}

/// `Car` in `impl<T> Stop for Car<T> {` and in `class Car(Vehicle):`
fn held_by(line: &str) -> Option<String> {
    let all = words(line);
    let at = all.iter().position(|word| HOLDERS.contains(word))?;
    let is_impl = all[at] == "impl";
    let after_for = all.iter().rposition(|word| is_impl && *word == "for");
    if let Some(at) = after_for {
        return all.get(at + 1).map(|word| word.to_string());
    }
    let rest = line.split_once(all[at])?.1;
    let rest = match rest.strip_prefix('<') {
        Some(generics) => after_generics(generics),
        None => rest,
    };
    words(rest).first().map(|word| word.to_string())
}

/// The text behind `T: Into<u8>>`
fn after_generics(text: &str) -> &str {
    let mut depth = 1;
    let end = text.char_indices().find(|(_, letter)| {
        depth += i32::from(*letter == '<') - i32::from(*letter == '>');
        depth == 0
    });
    end.map_or("", |(at, _)| &text[at + 1..])
}

fn words(text: &str) -> Vec<&str> {
    let is_word = |letter: char| letter.is_alphanumeric() || letter == '_';
    let all = text.split(|letter| !is_word(letter));
    all.filter(|word| !word.is_empty()).collect()
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(text: &str, name: &str) -> String {
        let lines: Vec<&str> = text.lines().collect();
        let line = lines.iter().position(|line| line.contains(name));
        let item = DeadCodeItem {
            item_type: crate::models::dead_code::DeadCodeType::Function,
            name: name.to_string(),
            line: line.expect("the name is there") as u32 + 1,
            reason: String::new(),
        };
        full_name(&lines, &item)
    }

    #[test]
    fn the_type_is_a_part_of_the_name() {
        let cases = [
            ("fn stop() {}", "stop"),
            (
                "impl Car {\n    fn go() {}\n\n    fn stop() {}\n}",
                "Car.stop",
            ),
            (
                "impl<T: Into<u8>> Car<T> {\n    fn stop() {}\n}",
                "Car.stop",
            ),
            ("impl Stop for Car {\n    fn stop() {}\n}", "Car.stop"),
            ("mod a {\n    fn stop() {}\n}", "stop"),
            ("class Car(Vehicle):\n    def stop(self):", "Car.stop"),
            ("func (c *Car) stop() {}", "Car.stop"),
            ("void Car::stop() {}", "Car.stop"),
            ("function Car:stop() end", "Car.stop"),
            ("local function stop() end", "stop"),
        ];
        for (text, expected) in cases {
            assert_eq!(named(text, "stop"), expected, "{text}");
        }
    }

    #[test]
    fn what_is_new_and_what_is_gone() {
        let entry = |name: &str| Entry {
            file: "a.rs".to_string(),
            name: name.to_string(),
        };
        let known = [entry("old"), entry("twice")];
        let found = [entry("new"), entry("twice"), entry("twice")];
        let new = missing_in(&found, &known);
        assert_eq!(new, [entry("new"), entry("twice")]);
        assert_eq!(missing_in(&known, &found), [entry("old")]);
    }

    #[test]
    fn a_baseline_that_is_written_can_be_read() {
        let project = tempfile::tempdir().expect("a folder");
        assert_eq!(
            read_baseline(project.path()).expect("nothing to read"),
            None
        );
        write_baseline(project.path(), Vec::new()).expect("write no entry");
        assert_eq!(
            read_baseline(project.path()).expect("no entry"),
            Some(Vec::new())
        );
        let entry = Entry {
            file: "src/a \"b\".rs".to_string(),
            name: "Car.stop".to_string(),
        };
        write_baseline(project.path(), vec![entry.clone()]).expect("write");
        assert_eq!(
            read_baseline(project.path()).expect("read"),
            Some(vec![entry])
        );
        std::fs::write(project.path().join(BASELINE_FILE), "known = 3").expect("break it");
        read_baseline(project.path()).expect_err("a broken list is no empty list");
    }
}
