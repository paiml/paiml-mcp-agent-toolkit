//! Duplicate functions: which functions of a project say the same thing twice?
//!
//! Two functions are DUPLICATES if they are the same text without comments, or
//! differ only in the names of variables and in fixed values. Types, operators,
//! fields and called functions have to match. That answer is exact.
//!
//! Two functions are SIMILAR if the runs of five symbols that they share are at
//! least `threshold` of the average they have. That list is a hint: no check
//! fails because of it.
//!
//! The functions come from the parsers in this build. A language without one,
//! and a file that does not parse, are listed as not measured.

mod bound;
mod measure;
pub mod project;
mod read;
mod read_lean;
mod similar;
mod tokens;

use measure::{similarity, spare_lines, Run};
use rayon::prelude::*;
use read::read_file;
pub use read::{Function, NO_PARSER};
use similar::similar;
use std::collections::{BTreeMap, HashMap};

/// How the functions of a group are related.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Exact,
    Renamed,
    Similar,
}

/// Which groups to look for. Each one includes the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Exact,
    Renamed,
    Similar,
}

/// What counts as a function worth comparing, and how close is similar.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub scope: Scope,
    /// The share of common runs from which two functions are similar.
    pub threshold: f64,
    pub min_lines: usize,
    /// Shorter functions are left out.
    pub min_tokens: usize,
    /// Longer functions are left out.
    pub max_tokens: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scope: Scope::Similar,
            threshold: 0.8,
            min_lines: 5,
            min_tokens: 50,
            max_tokens: None,
        }
    }
}

/// Functions that belong together, as places in [`Report::functions`].
#[derive(Debug, Clone)]
pub struct Group {
    pub kind: Kind,
    /// 1.0 for duplicates, otherwise the lowest similarity to the first member.
    pub similarity: f64,
    pub members: Vec<usize>,
    /// Names the content of the group. It does not change if a copy moves, and
    /// for renamed copies not if a variable gets another name.
    pub fingerprint: u64,
}

/// What [`find`] saw.
#[derive(Debug, Default)]
pub struct Report {
    pub functions: Vec<Function>,
    pub groups: Vec<Group>,
    /// Files without a verdict, with the reason.
    pub not_measured: BTreeMap<String, &'static str>,
}

impl Report {
    /// Lines that would go if every group had one function: all but its longest.
    #[must_use]
    pub fn spare_lines(&self, group: &Group) -> usize {
        let lines: Vec<usize> = group
            .members
            .iter()
            .map(|&i| self.functions[i].lines())
            .collect();
        spare_lines(&lines)
    }
}

/// Every function of `files` (path and source) and the groups among them.
///
/// Test code and other code are compared separately.
#[must_use]
pub fn find(files: &[(String, String)], options: &Options) -> Report {
    let read: Vec<_> = files
        .par_iter()
        .map(|(file, source)| read_file(file, source, options))
        .collect();
    let mut report = Report::default();
    for ((file, _), (functions, note)) in files.iter().zip(read) {
        report.functions.extend(functions);
        report
            .not_measured
            .extend(note.map(|why| (file.clone(), why)));
    }
    report.functions.sort_by(|a, b| {
        (&a.file, a.line, a.end_line, &a.name).cmp(&(&b.file, b.line, b.end_line, &b.name))
    });
    let mut same: BTreeMap<(bool, u64), Vec<usize>> = BTreeMap::new();
    for (i, f) in report.functions.iter().enumerate() {
        let content = [f.renamed, f.exact][usize::from(options.scope == Scope::Exact)];
        same.entry((f.test, content)).or_default().push(i);
    }
    let (contents, classes): (Vec<_>, Vec<_>) = same.into_iter().unzip();
    if options.scope == Scope::Similar {
        report.groups = similar(&report.functions, &classes, options.threshold);
    }
    for ((_, fingerprint), members) in contents.into_iter().zip(classes) {
        let first = report.functions[members[0]].exact;
        let is_exact = members.iter().all(|&i| report.functions[i].exact == first);
        if members.len() > 1 {
            report.groups.push(Group {
                kind: [Kind::Renamed, Kind::Exact][usize::from(is_exact)],
                similarity: 1.0,
                members,
                fingerprint,
            });
        }
    }
    drop_nested(&mut report);
    let mut groups = std::mem::take(&mut report.groups);
    groups.sort_by_key(|g| {
        (
            std::cmp::Reverse(report.spare_lines(g)),
            g.kind,
            g.members[0],
        )
    });
    report.groups = groups;
    report
}

/// How similar the first functions of two sources are. `None` if one of them has
/// no function that `options` lets through.
#[must_use]
pub fn similarity_of(a: (&str, &str), b: (&str, &str), options: &Options) -> Option<f64> {
    let first = |(file, source): (&str, &str)| {
        let functions = read_file(file, source, options).0;
        functions.into_iter().find(|f| f.outer.is_none())
    };
    let (a, b) = (first(a)?, first(b)?);
    if a.renamed == b.renamed {
        return Some(1.0);
    }
    Some(similarity(&Run::all(&a.shingles), &Run::all(&b.shingles)))
}

/// A function inside a copied function is copied too. Only the outer one counts.
fn drop_nested(report: &mut Report) {
    let place: HashMap<(&str, usize, usize), usize> = report
        .functions
        .iter()
        .enumerate()
        .map(|(i, f)| ((f.file.as_str(), f.line, f.end_line), i))
        .collect();
    let outer = |i: &usize| {
        let f = &report.functions[*i];
        f.outer
            .and_then(|(line, end)| place.get(&(f.file.as_str(), line, end)).copied())
    };
    let mut groups_of: HashMap<usize, Vec<usize>> = HashMap::new();
    for (g, group) in report.groups.iter().enumerate() {
        for &member in &group.members {
            groups_of.entry(member).or_default().push(g);
        }
    }
    let covered = |group: &Group| {
        let Some(around) = group.members.iter().map(outer).collect::<Option<Vec<_>>>() else {
            return false;
        };
        let mut places = around.clone();
        places.sort_unstable();
        places.dedup();
        places.len() == around.len()
            && groups_of.get(&around[0]).is_some_and(|candidates| {
                candidates.iter().any(|&g| {
                    report.groups[g].kind <= group.kind
                        && around.iter().all(|a| report.groups[g].members.contains(a))
                })
            })
    };
    let keep: Vec<bool> = report.groups.iter().map(|g| !covered(g)).collect();
    let mut keep = keep.into_iter();
    report.groups.retain(|_| keep.next().unwrap_or(true));
}

#[cfg(test)]
mod tests;
