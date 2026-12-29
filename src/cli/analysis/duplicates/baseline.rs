//! The copied functions that a project already knows, for the check CB-306.
//!
//! An entry is the content of a function without its own name and without the names of its
//! variables. So a copy that moves or gets another name is no new copy.

use crate::services::baseline_file::{read_known, write_known};
use crate::services::duplicate_functions::project::{measure, DuplicateBlock, Paths};
use crate::services::duplicate_functions::{Options, Scope};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

pub(crate) const BASELINE_FILE: &str = ".pmat-duplicates.toml";

const HEADER: &str = "\
# Copied functions that were here before the check CB-306. Only new copies fail.
# Written by `pmat analyze duplicates --write-baseline`, which removes entries and never adds one.
# `name` is one of the functions, for the reader. The check compares `content` and `copies`.
";

/// How often one function stands in the project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Copies {
    pub content: String,
    pub copies: usize,
    pub name: String,
    /// `path:line` of every copy. The list does not hold it, because it changes with every edit.
    #[serde(skip)]
    pub places: Vec<String>,
}

impl Copies {
    fn of(block: &DuplicateBlock, root: &Path) -> Self {
        let place = |file: &str, line: usize| {
            let path = Path::new(file);
            let short = path.strip_prefix(root).unwrap_or(path);
            format!("{}:{line}", short.display())
        };
        let locations = block.locations.iter();
        Self {
            content: block.hash.clone(),
            copies: block.locations.len(),
            name: block.locations[0].name.clone(),
            places: locations.map(|l| place(&l.file, l.start_line)).collect(),
        }
    }
}

/// Every copied function of the project, exact or with other names of variables and other values.
pub(crate) fn copies(root: &Path) -> Result<Vec<Copies>> {
    let options = Options {
        scope: Scope::Renamed,
        ..Options::default()
    };
    let report = measure(root, &Paths::default(), Some(&options));
    anyhow::ensure!(
        !report.file_statistics.is_empty(),
        "no source file in a language that pmat parses"
    );
    let copied = report.duplicate_blocks.iter();
    Ok(copied.map(|block| Copies::of(block, root)).collect())
}

/// `None` if the project has no baseline.
pub(crate) fn read_copies(root: &Path) -> Result<Option<Vec<Copies>>> {
    read_known(root, BASELINE_FILE)
}

/// What stands in `found` more often than in `known`.
pub(crate) fn more_than(found: &[Copies], known: &[Copies]) -> Vec<Copies> {
    let known: HashMap<&str, usize> = known.iter().map(|c| (&*c.content, c.copies)).collect();
    let is_new = |c: &&Copies| c.copies > known.get(&*c.content).copied().unwrap_or(0);
    found.iter().filter(is_new).cloned().collect()
}

/// `--write-baseline`: accept today's copies once. After that the list only gets shorter.
pub(crate) fn write_copies(root: &Path) -> Result<()> {
    crate::cli::ensure_analysis_path_exists(root)?;
    let found = copies(root)?;
    let known = read_copies(root)?;
    let new = known.map_or_else(Vec::new, |known| more_than(&found, &known));
    if let Some(first) = new.first() {
        anyhow::bail!(
            "{} copied function(s) are new, such as {} in {}. {BASELINE_FILE} does not grow: merge \
             the copies. To accept them, delete the file first",
            new.len(),
            first.name,
            first.places.join(", ")
        );
    }
    let count = found.len();
    write_known(root, BASELINE_FILE, HEADER, found)?;
    println!("wrote {BASELINE_FILE} with {count} copied function(s)");
    Ok(())
}
