#![cfg_attr(coverage_nightly, coverage(off))]
//! Handler for `pmat split --auto`: moves whole items out of oversized Rust files.
//!
//! The moved items are replaced by `include!("<file>_<name>.rs")` in the same place, so they
//! stay in the same module and in the same order. Every other line stays where it is.
//!
//! GH-2710: this used to rewrite the sources without `--execute`. It guessed where an item
//! ends, so a multi-line signature was cut in half, and it dropped the comments at the top.

use crate::cli::colors as c;
use crate::cli_exit::{with_code, ExitCode};
use crate::services::git_snapshot::{Snapshot, RUST_FILES};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::BTreeSet;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use syn::ext::IdentExt;
use walkdir::WalkDir;

// ── Data structures ──────────────────────────────────────────────────────────

/// What `pmat split --auto` is asked to do.
pub struct SplitAutoConfig {
    pub path: PathBuf,
    /// Split this file only.
    pub file: Option<PathBuf>,
    pub max_lines: usize,
    pub min_cluster_lines: usize,
    /// Write the files. Otherwise only the plan is shown.
    pub execute: bool,
    pub commit: bool,
}

/// A file that exceeds the maximum line threshold.
#[derive(Debug, Clone)]
struct OversizedFile {
    path: PathBuf,
    line_count: usize,
}

/// A top-level item of a Rust source file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TopLevelItem {
    /// The keyword: "fn", "impl", "struct", "enum", "trait", "const", "static", "type", "union"
    kind: &'static str,
    name: String,
}

/// Consecutive lines that hold whole items and the comments above them.
struct Chunk {
    lines: Range<usize>,
    /// `None` when the lines have to stay where they are.
    movable: Option<Vec<TopLevelItem>>,
}

/// Consecutive lines that move to a file of their own.
#[derive(Debug)]
struct Cluster {
    lines: Range<usize>,
    items: Vec<TopLevelItem>,
    /// The name of the new file, without `.rs`.
    name: String,
}

/// How a file will be split.
#[derive(Debug)]
struct SplitPlan {
    source: PathBuf,
    content: String,
    clusters: Vec<Cluster>,
}

// ── Entry point ──────────────────────────────────────────────────────────────

/// Handle the `pmat split --auto` command.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_split_auto(config: SplitAutoConfig) -> Result<()> {
    if config.commit && !config.execute {
        return Err(with_code(
            ExitCode::MisuseError,
            anyhow!("--commit needs --execute: without it no file is changed"),
        ));
    }
    let project = config
        .path
        .canonicalize()
        .with_context(|| format!("cannot read {}", config.path.display()))?;
    println!("{}", c::header("Automated File Splitting"));
    println!(
        "{}: {}",
        c::dim("Project"),
        c::path(&project.display().to_string())
    );
    println!(
        "{}: {} lines\n",
        c::dim("Threshold"),
        c::number(&config.max_lines.to_string())
    );

    let oversized = match &config.file {
        Some(file) => oversized(&project.join(file), config.max_lines)?
            .into_iter()
            .collect(),
        None => find_oversized_files(&project, config.max_lines)?,
    };
    if oversized.is_empty() {
        println!(
            "{} Nothing to split: no file exceeds {} lines.",
            c::pass(""),
            c::number(&config.max_lines.to_string()),
        );
        return Ok(());
    }

    print_oversized(&oversized, &project, config.max_lines);
    let mut planned = 0;
    for file in &oversized {
        let rel = file.path.strip_prefix(&project).unwrap_or(&file.path);
        match plan_split(&file.path, &config)? {
            Err(reason) => println!(
                "{} {}: {reason}\n",
                c::dim("SKIP"),
                c::path(&rel.display().to_string())
            ),
            Ok(plan) => {
                planned += 1;
                print_plan(&plan, rel);
                if config.execute {
                    write_split(&plan, config.commit)?;
                    println!("  {}\n", c::pass("Written"));
                }
            }
        }
    }

    if config.execute && planned > 0 {
        println!("{}", c::dim("Run `cargo check` to confirm the result."));
    } else if planned > 0 {
        println!(
            "{}",
            c::dim("Plan only, no file was changed. Add --execute to write it.")
        );
    }
    Ok(())
}

// ── File discovery ───────────────────────────────────────────────────────────

/// The file at `path` if it has more than `max_lines` lines.
fn oversized(path: &Path, max_lines: usize) -> Result<Option<OversizedFile>> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let line_count = content.lines().count();
    Ok((line_count > max_lines).then(|| OversizedFile {
        path: path.to_path_buf(),
        line_count,
    }))
}

/// Walk the project and find all `.rs` files exceeding `max_lines`.
fn find_oversized_files(project_path: &Path, max_lines: usize) -> Result<Vec<OversizedFile>> {
    let mut results = Vec::new();
    for entry in WalkDir::new(project_path)
        .into_iter()
        .filter_entry(|e| !should_skip_dir(e))
    {
        let entry = entry?;
        let path = entry.path();
        let is_rust = entry.file_type().is_file() && path.extension().is_some_and(|e| e == "rs");
        if !is_rust || should_skip_file(path) {
            continue;
        }
        // Unreadable files are skipped
        results.extend(oversized(path, max_lines).ok().flatten());
    }

    // Sort by line count descending (largest files first)
    results.sort_by_key(|b| std::cmp::Reverse(b.line_count));
    Ok(results)
}

/// Returns true if the directory entry should be skipped during traversal.
fn should_skip_dir(entry: &walkdir::DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    matches!(
        name.as_ref(),
        "target" | ".pmat" | ".git" | "node_modules" | ".cargo"
    )
}

/// Returns true if the file should be skipped.
fn should_skip_file(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();

    // Skip mod.rs — it's typically a module aggregator
    if file_name == "mod.rs" {
        return true;
    }

    // Skip files in test directories
    let path_str = path.to_string_lossy();
    if path_str.contains("/tests/") || path_str.contains("/benches/") {
        return true;
    }

    // Skip generated files (common patterns)
    file_name.ends_with(".generated.rs") || file_name.starts_with("generated_")
}

fn estimate_splits(line_count: usize, max_lines: usize) -> usize {
    if max_lines == 0 {
        return 1;
    }
    // The original file stays, everything else is extracted.
    line_count.div_ceil(max_lines).saturating_sub(1).max(1)
}

// ── Split plan ───────────────────────────────────────────────────────────────

/// Plan the split of one file, or say why it is not split.
fn plan_split(path: &Path, config: &SplitAutoConfig) -> Result<Result<SplitPlan, &'static str>> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    if uses_include_pattern(&content) {
        return Ok(Err("uses include!(), so it is already split"));
    }
    let dir_name = dir.file_name().unwrap_or_default().to_string_lossy();
    if ["examples", "tests", "benches", "bin"].contains(&dir_name.as_ref()) {
        return Ok(Err(
            "Cargo would build every new file in its folder as a target of its own",
        ));
    }

    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let min_lines = config.min_cluster_lines.min(config.max_lines / 2);
    let mut clusters = clusters(&chunks(&lines), config.max_lines, min_lines);
    let mut taken = BTreeSet::new();
    for cluster in &mut clusters {
        cluster.lines.start = first_moved_line(&lines, cluster.lines.start);
        cluster.name = free_name(&name_submodule(&cluster.items, path), dir, &taken);
        taken.insert(cluster.name.clone());
    }
    if clusters.is_empty() {
        return Ok(Err("no items that could move to another file"));
    }
    Ok(Ok(SplitPlan {
        source: path.to_path_buf(),
        content,
        clusters,
    }))
}

/// Returns true if the content uses `include!()` pattern (file is already split).
fn uses_include_pattern(content: &str) -> bool {
    content
        .lines()
        .any(|line| line.trim_start().starts_with("include!("))
}

/// Cut a file after every item. It is cut where everything since the last cut parses as
/// complete items, so an item is never cut in half.
fn chunks(lines: &[&str]) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut start = 0;
    for (i, line) in lines.iter().enumerate() {
        // The last line of a formatted item starts at the left margin.
        if line.starts_with(char::is_whitespace) || !line.trim_end().ends_with(['}', ';']) {
            continue;
        }
        let Ok(file) = syn::parse_file(&lines[start..=i].concat()) else {
            continue;
        };
        if !file.items.is_empty() {
            chunks.push(Chunk {
                lines: start..i + 1,
                movable: movable_items(&file),
            });
            start = i + 1;
        }
    }
    chunks
}

/// The items of a chunk that may move. `include!` cannot carry inner attributes, and a file it
/// reads cannot declare `mod x;`. Modules, imports, macros and `main` stay for the reader.
fn movable_items(file: &syn::File) -> Option<Vec<TopLevelItem>> {
    if !file.attrs.is_empty() {
        return None;
    }
    file.items.iter().map(movable_item).collect()
}

fn movable_item(item: &syn::Item) -> Option<TopLevelItem> {
    use syn::Item;
    let (kind, ident) = match item {
        Item::Const(item) => ("const", &item.ident),
        Item::Enum(item) => ("enum", &item.ident),
        Item::Fn(item) if item.sig.ident != "main" => ("fn", &item.sig.ident),
        Item::Impl(item) => match &*item.self_ty {
            syn::Type::Path(of) => ("impl", &of.path.segments.last()?.ident),
            _ => return None,
        },
        Item::Static(item) => ("static", &item.ident),
        Item::Struct(item) => ("struct", &item.ident),
        Item::Trait(item) => ("trait", &item.ident),
        Item::Type(item) => ("type", &item.ident),
        Item::Union(item) => ("union", &item.ident),
        _ => return None,
    };
    Some(TopLevelItem {
        kind,
        name: ident.unraw().to_string(),
    })
}

/// Pack neighbouring items into clusters of at most `max_lines`; a longer item gets its own.
/// A cluster under `min_lines` is not worth a file.
fn clusters(chunks: &[Chunk], max_lines: usize, min_lines: usize) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut neighbours = false;
    for chunk in chunks {
        let Some(items) = &chunk.movable else {
            neighbours = false;
            continue;
        };
        match clusters.last_mut() {
            Some(last) if neighbours && chunk.lines.end - last.lines.start <= max_lines => {
                last.lines.end = chunk.lines.end;
                last.items.extend_from_slice(items);
            }
            _ => clusters.push(Cluster {
                lines: chunk.lines.clone(),
                items: items.clone(),
                name: String::new(),
            }),
        }
        neighbours = true;
    }
    clusters.retain(|cluster| cluster.lines.len() >= min_lines);
    clusters
}

/// Where the text to move starts: after the blank lines above it, and after a comment that
/// heads the whole file.
fn first_moved_line(lines: &[&str], mut start: usize) -> usize {
    let is_blank = |line: &&&str| line.trim().is_empty();
    if start == 0 {
        let is_header = |line: &&&str| line.starts_with("//") && !line.starts_with("///");
        let header = lines.iter().take_while(is_header).count();
        if lines.get(header).as_ref().is_some_and(is_blank) {
            start = header;
        }
    }
    start + lines[start..].iter().take_while(is_blank).count()
}

/// `base`, or `base_2` and so on, so that no file is overwritten.
fn free_name(base: &str, dir: &Path, taken: &BTreeSet<String>) -> String {
    let is_free = |name: &String| {
        let path = dir.join(format!("{name}.rs"));
        !taken.contains(name) && path.symlink_metadata().is_err()
    };
    std::iter::once(base.to_string())
        .chain((2..).map(|n| format!("{base}_{n}")))
        .find(is_free)
        .unwrap_or_default()
}

/// Generate a descriptive submodule name based on the items it contains.
fn name_submodule(items: &[TopLevelItem], file_path: &Path) -> String {
    let stem = file_path
        .file_stem()
        .map_or_else(|| "module".into(), |s| s.to_string_lossy());
    let first = items.first().map_or("", |item| item.kind);
    let kind = if items.iter().all(|item| item.kind == first) {
        first
    } else {
        "" // mixed
    };
    match kind {
        "struct" | "enum" | "type" | "union" => format!("{stem}_types"),
        "trait" => format!("{stem}_traits"),
        "const" | "static" => format!("{stem}_constants"),
        "impl" if items.len() == 1 => format!("{stem}_impl_{}", items[0].name.to_lowercase()),
        "impl" => format!("{stem}_impls"),
        _ => match find_common_prefix(items) {
            Some(prefix) => format!("{stem}_{prefix}"),
            None if kind == "fn" => format!("{stem}_helpers"),
            None => format!("{stem}_part"),
        },
    }
}

/// Find a common name prefix among items (returns None if no useful prefix).
fn find_common_prefix(items: &[TopLevelItem]) -> Option<String> {
    let (first, rest) = items.split_first()?;
    if rest.is_empty() {
        return None;
    }
    // Longest first; it must end at an underscore for readability.
    first
        .name
        .rmatch_indices('_')
        .map(|(at, _)| first.name[..at].trim_end_matches('_'))
        .filter(|prefix| prefix.len() >= 3)
        .find(|prefix| {
            rest.iter()
                .all(|item| item.name.starts_with(&format!("{prefix}_")))
        })
        .map(str::to_string)
}

// ── Plan display ─────────────────────────────────────────────────────────────

fn print_oversized(files: &[OversizedFile], project: &Path, max_lines: usize) {
    println!(
        "{} Found {} oversized file(s):\n",
        c::warn(""),
        c::number(&files.len().to_string()),
    );
    for file in files {
        let rel = file.path.strip_prefix(project).unwrap_or(&file.path);
        println!(
            "  {} {} lines, ~{} split(s)",
            c::path(&rel.display().to_string()),
            c::number(&file.line_count.to_string()),
            c::number(&estimate_splits(file.line_count, max_lines).to_string()),
        );
    }
    println!();
}

fn print_plan(plan: &SplitPlan, rel_path: &Path) {
    let lines = plan.content.lines().count();
    let moved: usize = plan.clusters.iter().map(|cl| cl.lines.len()).sum();
    println!(
        "{} {}",
        c::label("Split Plan:"),
        c::path(&rel_path.display().to_string()),
    );
    println!(
        "  {}: {lines}    {}: {}    {}: {}",
        c::dim("Lines"),
        c::dim("Clusters"),
        plan.clusters.len(),
        c::dim("Lines left in the file"),
        lines - moved + plan.clusters.len(),
    );
    for (i, cluster) in plan.clusters.iter().enumerate() {
        println!(
            "  {} {} (L{}-L{}, {} items)",
            c::dim(&format!("[{}]", i + 1)),
            c::path(&format!("{}.rs", cluster.name)),
            cluster.lines.start + 1,
            cluster.lines.end,
            cluster.items.len(),
        );
        for item in &cluster.items {
            println!("      {} {}", c::dim(item.kind), c::label(&item.name));
        }
    }
    println!();
}

// ── Plan execution ───────────────────────────────────────────────────────────

impl SplitPlan {
    /// The source file with an `include!` in the place of each cluster, and the new files.
    fn texts(&self) -> (String, Vec<(PathBuf, String)>) {
        let lines: Vec<&str> = self.content.split_inclusive('\n').collect();
        let end = if self.content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let (mut source, mut files, mut next) = (String::new(), Vec::new(), 0);
        for cluster in &self.clusters {
            let name = format!("{}.rs", cluster.name);
            source.extend(lines[next..cluster.lines.start].iter().copied());
            source.push_str(&format!("include!(\"{name}\");{end}"));
            let text = lines[cluster.lines.clone()].concat();
            files.push((self.source.with_file_name(name), text));
            next = cluster.lines.end;
        }
        source.extend(lines[next..].iter().copied());
        (source, files)
    }
}

/// Write the new files and the shortened source file, and commit both if asked to.
fn write_split(plan: &SplitPlan, commit: bool) -> Result<()> {
    let source = plan.source.display();
    let (text, files) = plan.texts();
    for text in files.iter().map(|(_, text)| text).chain([&text]) {
        syn::parse_file(text)
            .with_context(|| format!("{source} is not split: the result would not parse"))?;
    }
    let before = if commit {
        let dir = plan.source.parent().unwrap_or(Path::new("."));
        let before = Snapshot::take(dir, RUST_FILES)?;
        if before.had_changes(&plan.source) {
            bail!("{source} has uncommitted changes: commit them first, or leave out --commit");
        }
        Some(before)
    } else {
        None
    };

    for (path, text) in &files {
        std::fs::File::create_new(path)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .with_context(|| format!("cannot write {}", path.display()))?;
    }
    std::fs::write(&plan.source, text).with_context(|| format!("cannot write {source}"))?;

    if let Some(before) = before {
        let message = format!(
            "refactor: move items of {} to {} new files (pmat split --auto)",
            plan.source
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            files.len()
        );
        before
            .commit(&message)
            .with_context(|| format!("{source} is split, but not committed"))?;
    }
    Ok(())
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn items(items: &[(&'static str, &str)]) -> Vec<TopLevelItem> {
        items
            .iter()
            .map(|&(kind, name)| TopLevelItem {
                kind,
                name: name.to_string(),
            })
            .collect()
    }

    #[test]
    fn test_name_submodule() {
        for (file, found, name) in [
            (
                "handler.rs",
                items(&[("struct", "A"), ("struct", "B")]),
                "handler_types",
            ),
            ("a.rs", items(&[("trait", "A")]), "a_traits"),
            (
                "a.rs",
                items(&[("const", "A"), ("const", "B")]),
                "a_constants",
            ),
            ("a.rs", items(&[("impl", "Foo")]), "a_impl_foo"),
            (
                "a.rs",
                items(&[("impl", "Foo"), ("impl", "Bar")]),
                "a_impls",
            ),
            // "do" is too short for a prefix
            (
                "utils.rs",
                items(&[("fn", "do_a"), ("fn", "do_b")]),
                "utils_helpers",
            ),
            (
                "api.rs",
                items(&[("fn", "handle_get"), ("fn", "handle_post")]),
                "api_handle",
            ),
            (
                "a.rs",
                items(&[("fn", "parse_a_b"), ("struct", "parse_a_c")]),
                "a_parse_a",
            ),
            ("a.rs", items(&[("fn", "one"), ("struct", "Two")]), "a_part"),
        ] {
            assert_eq!(name_submodule(&found, Path::new(file)), name);
        }
    }

    #[test]
    fn test_find_common_prefix() {
        let found = items(&[("fn", "parse_json"), ("fn", "parse_xml")]);
        assert_eq!(find_common_prefix(&found).as_deref(), Some("parse"));
        let found = items(&[("fn", "alpha"), ("fn", "beta")]);
        assert_eq!(find_common_prefix(&found), None);
        assert_eq!(find_common_prefix(&items(&[("fn", "parse_json")])), None);
    }

    #[test]
    fn test_skip_include_files() {
        let content_with_include = "use foo::bar;\n\ninclude!(\"helpers.rs\");\n\nfn main() {}\n";
        assert!(uses_include_pattern(content_with_include));

        let content_without = "use foo::bar;\n\nfn main() {}\n";
        assert!(!uses_include_pattern(content_without));
    }

    #[test]
    fn test_skip_files() {
        for (path, skipped) in [
            ("/project/tests/integration_test.rs", true),
            ("/project/benches/bench_test.rs", true),
            ("/project/src/mod.rs", true),
            ("/project/src/schema.generated.rs", true),
            ("/project/src/generated_bindings.rs", true),
            ("/project/src/handler.rs", false),
        ] {
            assert_eq!(should_skip_file(Path::new(path)), skipped, "{path}");
        }
    }

    #[test]
    fn test_estimate_splits() {
        assert_eq!(estimate_splits(0, 500), 1);
        assert_eq!(estimate_splits(500, 0), 1);
        assert_eq!(estimate_splits(1000, 500), 1);
        assert_eq!(estimate_splits(1001, 500), 2);
        assert_eq!(estimate_splits(1500, 500), 2);
        assert_eq!(estimate_splits(2000, 500), 3);
    }

    /// Everything the old scanner cut in half or dropped.
    const SOURCE: &str = r##"// Copyright: the authors

//! Module documentation.
#![allow(dead_code)]

use std::collections::{
    BTreeMap,
    BTreeSet,
};

// A comment that belongs to nothing.

/// Adds.
pub fn long_signature(
    a: u32,
    b: u32,
) -> u32
where
    u32: Copy,
{
    a + b
}

pub const TEXT: &str = "
fn not_an_item() {}
}
";

macro_rules! twice {
    ($x:expr) => {
        $x * 2
    };
}

pub(crate) mod out_of_line /* a file of its own */;

// A banner
#[derive(Debug, Default)]
pub struct Counter {
    seen: BTreeMap<String, u32>, // {
}

impl Counter {
    pub fn add(&mut self, name: &str) {
        *self.seen.entry(name.to_string()).or_default() += twice!(1);
    }

    pub fn names(&self) -> BTreeSet<&str> {
        self.seen.keys().map(String::as_str).collect()
    }
}

struct Pair(
    u8,
    char,
);

static OPEN: Pair = Pair(b'{', '{');

fn r#match() -> &'static str {
    r#"}"#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds() {
        assert_eq!(long_signature(1, 2), 3);
    }
}
"##;

    struct Project(tempfile::TempDir);

    impl Project {
        fn new(source: &str) -> Self {
            let tmp = tempfile::tempdir().expect("tempdir");
            std::fs::create_dir_all(tmp.path().join("src/bin")).expect("src");
            std::fs::write(tmp.path().join("src/lib.rs"), source).expect("lib.rs");
            Self(tmp)
        }

        async fn split(&self, max_lines: usize, execute: bool, commit: bool) -> Result<()> {
            let config = SplitAutoConfig {
                path: self.0.path().to_path_buf(),
                file: None,
                max_lines,
                min_cluster_lines: 1,
                execute,
                commit,
            };
            handle_split_auto(config).await
        }

        /// Every file with its text, sorted by name.
        fn files(&self) -> Vec<(String, String)> {
            let mut files: Vec<_> = std::fs::read_dir(self.0.path().join("src"))
                .expect("list")
                .filter_map(|entry| {
                    let path = entry.expect("entry").path();
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    Some((name, std::fs::read_to_string(&path).ok()?))
                })
                .collect();
            files.sort();
            files
        }
    }

    /// The source with every `include!` replaced by the text of its file.
    fn joined(files: &[(String, String)]) -> String {
        let mut source = String::new();
        let (_, lib) = files.iter().find(|(n, _)| n == "lib.rs").expect("lib.rs");
        for line in lib.split_inclusive('\n') {
            match line.trim_end().strip_prefix("include!(\"") {
                Some(rest) => {
                    let name = rest.trim_end_matches("\");");
                    let (_, text) = files.iter().find(|(n, _)| n == name).expect(name);
                    source.push_str(text);
                }
                None => source.push_str(line),
            }
        }
        source
    }

    #[tokio::test]
    async fn a_split_moves_whole_items_and_keeps_every_byte() {
        for source in [SOURCE.to_string(), SOURCE.replace('\n', "\r\n")] {
            let project = Project::new(&source);
            project.split(20, true, false).await.expect("split");
            let files = project.files();
            assert!(files.len() > 3, "{files:?}");
            assert_eq!(joined(&files), source);
            for (name, text) in &files {
                assert!(syn::parse_file(text).is_ok(), "{name}:\n{text}");
                if name != "lib.rs" {
                    for stays in ["#![", "//!", "macro_rules!", "mod ", "Copyright"] {
                        assert!(!text.contains(stays), "{name} has {stays}");
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn nothing_is_written_without_execute() {
        let project = Project::new(SOURCE);
        project.split(20, false, false).await.expect("plan");
        assert_eq!(
            project.files(),
            [("lib.rs".to_string(), SOURCE.to_string())]
        );

        let refusal = project
            .split(20, false, true)
            .await
            .expect_err("--commit alone");
        assert_eq!(crate::cli_exit::code_for(&refusal), ExitCode::MisuseError);
    }

    #[tokio::test]
    async fn a_neighbouring_file_is_not_overwritten() {
        let source = "pub fn one() {\n    // 1\n}\n\npub fn two() {\n    // 2\n}\n";
        let project = Project::new(source);
        let neighbour = project.0.path().join("src/lib_helpers.rs");
        std::fs::write(&neighbour, "// mine\n").expect("neighbour");
        project.split(3, true, false).await.expect("split");
        let files = project.files();
        let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
        let expected = [
            "lib.rs",
            "lib_helpers.rs",
            "lib_helpers_2.rs",
            "lib_helpers_3.rs",
        ];
        assert_eq!(names, expected);
        assert_eq!(files[1].1, "// mine\n");
        assert_eq!(joined(&files), source);
        // A second run finds nothing left to do.
        project.split(3, true, false).await.expect("again");
        assert_eq!(project.files(), files);
    }

    #[test]
    fn a_file_that_cannot_be_split_says_why() {
        let project = Project::new("");
        let config = SplitAutoConfig {
            path: project.0.path().to_path_buf(),
            file: None,
            max_lines: 2,
            min_cluster_lines: 50,
            execute: true,
            commit: false,
        };
        for (file, text, reason) in [
            ("src/a.rs", "include!(\"b.rs\");\n", "already split"),
            (
                "src/bin/tool.rs",
                "fn a() {}\nfn main() {}\n",
                "Cargo would build",
            ),
            ("src/a.rs", "fn main() {\n    a();\n}\n", "no items"),
            ("src/a.rs", "fn a() {\n    let x = ;\n}\n", "no items"),
        ] {
            let path = project.0.path().join(file);
            std::fs::write(&path, text).expect("write");
            let refusal = plan_split(&path, &config).expect("plan").expect_err(text);
            assert!(refusal.contains(reason), "{refusal}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_commit_holds_the_split_and_nothing_else() {
        let project = Project::new(SOURCE);
        let git = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            for var in crate::services::agent_context::function_index::GIT_DISCOVERY_ENV {
                cmd.env_remove(var);
            }
            let out = cmd
                .args(args)
                .current_dir(&project.0)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}: {out:?}");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        git(&["init", "-q", "--template="]);
        for (key, value) in [
            ("user.name", "test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(&["config", key, value]);
        }
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "init"]);
        std::fs::write(project.0.path().join("notes.txt"), "mine\n").expect("notes");
        git(&["add", "notes.txt"]);

        // With the user's own changes in the file, the commit would hold them too.
        let lib = project.0.path().join("src/lib.rs");
        std::fs::write(&lib, format!("{SOURCE}// mine\n")).expect("edit");
        let refusal = project
            .split(20, true, true)
            .await
            .expect_err("uncommitted changes");
        assert!(
            refusal.to_string().contains("uncommitted changes"),
            "{refusal}"
        );
        assert_eq!(project.files().len(), 1, "nothing is written");

        std::fs::write(&lib, SOURCE).expect("undo the edit");
        project.split(20, true, true).await.expect("split");
        assert_eq!(git(&["status", "--porcelain"]), "A  notes.txt\n");
        let committed = git(&["show", "--name-only", "--format=", "HEAD"]);
        assert_eq!(committed.lines().count(), project.files().len());
        assert!(!committed.contains("notes.txt"));
    }
}
