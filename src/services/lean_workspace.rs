#![cfg_attr(coverage_nightly, coverage(off))]
//! Shared Lean 4 / Lake workspace discovery (`lakefile.toml` + `lakefile.lean`).
//!
//! Used by `CB-040`, `CB-304`, `CB-1050..CB-1059`, `language_registry_impl`,
//! `formal_verification_lean`, `orchestrator`, and `pmat query` so modern
//! Reservoir `lakefile.toml` packages and multi-package `srcDir` layouts
//! (e.g., `core/`, `math/`, `contracts/lean/`) are discovered uniformly.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Reservoir package metadata from `lakefile.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReservoirMetadata {
    pub license: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub homepage: Option<String>,
}

/// A `[[lean_lib]]` or `[[lean_exe]]` target declared in a Lake manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeanLibTarget {
    pub name: String,
    pub src_dir: Option<String>,
    pub roots: Vec<String>,
}

/// `[leanOptions]` relevant to proof soundness checks (`CB-1054`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeanOptionsConfig {
    pub auto_implicit: Option<bool>,
    pub relaxed_auto_implicit: Option<bool>,
}

/// One discovered Lean 4 / Lake package (root or sub-package).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeanPackage {
    /// Directory containing `lakefile.lean` or `lakefile.toml`.
    pub dir: PathBuf,
    /// Path to the manifest file (`lakefile.lean` preferred over `lakefile.toml`, matching Lake 4).
    pub manifest_path: PathBuf,
    /// True if manifest is `lakefile.toml`; false if `lakefile.lean`.
    pub is_toml: bool,
    /// True if this package sits at the repository root (standalone Lean repo).
    pub is_root: bool,
    pub name: Option<String>,
    pub version: Option<String>,
    /// Package-level `srcDir` (inherited by `[[lean_lib]]` / `[[lean_exe]]` targets).
    pub src_dir: Option<String>,
    pub reservoir: ReservoirMetadata,
    pub lean_libs: Vec<LeanLibTarget>,
    pub lean_options: LeanOptionsConfig,
    pub requires: Vec<String>,
    pub toolchain: Option<String>,
    pub has_lake_manifest: bool,
    pub lake_manifest_has_mathlib: bool,
}

const SKIP_SCAN_DIRS: &[&str] = &[
    ".git",
    ".lake",
    "lake-packages",
    "target",
    "node_modules",
    ".pmat",
    ".claude",
    "build",
    "fixtures",
    "tests",
    "testdata",
    "examples",
    "benches",
    "vendor",
    "third_party",
    "docs",
];

impl LeanPackage {
    /// Raw (unpruned) validated `.lean` source directories for this package.
    fn raw_source_dirs(&self) -> BTreeSet<PathBuf> {
        let mut dirs = BTreeSet::new();
        let pkg_base = self
            .src_dir
            .as_deref()
            .and_then(|s| safe_join_within(&self.dir, s, &self.dir))
            .unwrap_or_else(|| self.dir.clone());

        if self.lean_libs.is_empty() {
            dirs.insert(pkg_base);
            return dirs;
        }

        for target in &self.lean_libs {
            if let Some(src) = &target.src_dir {
                let resolved = safe_join_within(&pkg_base, src, &self.dir)
                    .or_else(|| safe_join_within(&self.dir, src, &self.dir));
                if let Some(valid) = resolved {
                    dirs.insert(valid);
                }
            } else {
                dirs.insert(pkg_base.clone());
            }
        }
        if dirs.is_empty() {
            dirs.insert(pkg_base);
        }
        dirs
    }

    /// Resolved `.lean` source directories for this package, following Lake 4
    /// `srcDir` semantics and guaranteed to stay strictly inside `self.dir`
    /// without traversing skipped build/dependency dirs or symlinks.
    #[must_use]
    pub fn source_dirs(&self) -> Vec<PathBuf> {
        prune_descendant_dirs(self.raw_source_dirs())
    }
}

fn is_safe_component(comp: Component<'_>) -> bool {
    match comp {
        Component::CurDir => true,
        Component::Normal(seg) => seg
            .to_str()
            .is_some_and(|s| !s.starts_with('.') && !SKIP_SCAN_DIRS.contains(&s)),
        Component::ParentDir | Component::RootDir | Component::Prefix(_) => false,
    }
}

fn is_safe_rel_path(rel_path: &Path) -> bool {
    !rel_path.is_absolute() && rel_path.components().all(is_safe_component)
}

/// Safely join a relative path `rel` onto `base`, enforcing pre- and
/// post-canonicalization safety and normalizing self-symlinks to `boundary_root`.
fn safe_join_within(base: &Path, rel: &str, boundary_root: &Path) -> Option<PathBuf> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return None;
    }
    let rel_path = Path::new(trimmed);
    if !is_safe_rel_path(rel_path) {
        return None;
    }
    let candidate = base.join(rel_path);
    if !candidate.is_dir() {
        return None;
    }
    let canon_root = fs::canonicalize(boundary_root).ok()?;
    let canon_cand = fs::canonicalize(&candidate).ok()?;
    let canon_rel = canon_cand.strip_prefix(&canon_root).ok()?;
    if !is_safe_rel_path(canon_rel) {
        return None;
    }
    Some(if canon_rel.as_os_str().is_empty() {
        boundary_root.to_path_buf()
    } else {
        boundary_root.join(canon_rel)
    })
}

/// Remove directories that are descendants of another directory already in the set.
#[must_use]
pub fn prune_descendant_dirs(dirs: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let sorted: BTreeSet<PathBuf> = dirs.into_iter().collect();
    let mut kept: Vec<PathBuf> = Vec::with_capacity(sorted.len());
    for dir in sorted {
        if !kept.iter().any(|ancestor| dir.starts_with(ancestor)) {
            kept.push(dir);
        }
    }
    kept
}

/// All Lean 4 packages discovered within a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeanWorkspace {
    pub root: PathBuf,
    pub packages: Vec<LeanPackage>,
}

impl LeanWorkspace {
    /// Discover all Lean 4 packages under `project_root` (max depth 4, no symlink following).
    #[must_use]
    pub fn discover(project_root: &Path) -> Self {
        let mut packages = Vec::new();
        let mut dirs = Vec::new();
        collect_candidate_dirs(project_root, 0, 4, &mut dirs);
        for dir in dirs {
            if let Some(pkg) = parse_package(&dir, dir == project_root) {
                packages.push(pkg);
            }
        }
        Self {
            root: project_root.to_path_buf(),
            packages,
        }
    }

    /// True when at least one `lakefile.toml` or `lakefile.lean` was found.
    #[must_use]
    pub fn has_lean_packages(&self) -> bool {
        !self.packages.is_empty()
    }

    /// True when the repository root itself is a Lean 4 package (standalone repo).
    #[must_use]
    pub fn is_standalone_lean_repo(&self) -> bool {
        self.packages.iter().any(|p| p.is_root)
    }

    /// All Lean source directories across discovered packages before root-level pruning
    /// (excluding `exclude_root` if provided, so hybrid Rust+Lean repos keep explicit `srcDir`s).
    #[must_use]
    pub fn source_dirs_excluding(&self, exclude_root: Option<&Path>) -> Vec<PathBuf> {
        let mut dirs = BTreeSet::new();
        for pkg in &self.packages {
            for d in pkg.raw_source_dirs() {
                if exclude_root.is_none_or(|ex| d != ex) {
                    dirs.insert(d);
                }
            }
        }
        prune_descendant_dirs(dirs)
    }

    /// Deduplicated, ancestor-pruned list of all Lean source directories across discovered packages.
    #[must_use]
    pub fn source_dirs(&self) -> Vec<PathBuf> {
        self.source_dirs_excluding(None)
    }
}

fn collect_candidate_dirs(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    out.push(dir.to_path_buf());
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| {
            e.file_type().ok().is_some_and(|ft| ft.is_dir())
                && e.file_name()
                    .to_str()
                    .is_some_and(|name| !name.starts_with('.') && !SKIP_SCAN_DIRS.contains(&name))
        })
        .map(|e| e.path())
        .collect();
    children.sort();
    for child in children {
        collect_candidate_dirs(&child, depth + 1, max_depth, out);
    }
}

fn parse_package(dir: &Path, is_root: bool) -> Option<LeanPackage> {
    let toml_path = dir.join("lakefile.toml");
    let lean_path = dir.join("lakefile.lean");
    // Lake 4 (`Lake/Load/Package.lean`) loads `lakefile.lean` over `lakefile.toml`
    // whenever both exist in the same package directory.
    let (manifest_path, is_toml) = if lean_path.is_file() {
        (lean_path, false)
    } else if toml_path.is_file() {
        (toml_path, true)
    } else {
        return None;
    };

    let mut pkg = LeanPackage {
        dir: dir.to_path_buf(),
        manifest_path: manifest_path.clone(),
        is_toml,
        is_root,
        toolchain: read_trimmed(&dir.join("lean-toolchain")),
        has_lake_manifest: dir.join("lake-manifest.json").is_file(),
        lake_manifest_has_mathlib: lake_manifest_mentions_mathlib(&dir.join("lake-manifest.json")),
        ..LeanPackage::default()
    };

    if let Ok(content) = fs::read_to_string(&manifest_path) {
        if is_toml {
            populate_from_toml(&mut pkg, &content);
        } else {
            populate_from_lean_dsl(&mut pkg, &content);
        }
    }
    Some(pkg)
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn lake_manifest_mentions_mathlib(path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) else {
        return content.contains("\"mathlib\"");
    };
    val.get("packages")
        .and_then(|p| p.as_array())
        .is_some_and(|arr| {
            arr.iter().any(|item| {
                item.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("mathlib"))
            })
        })
}

fn populate_from_toml(pkg: &mut LeanPackage, content: &str) {
    let Ok(val) = toml::from_str::<toml::Value>(content) else {
        return;
    };
    pkg.name = get_str(&val, "name");
    pkg.version = get_str(&val, "version");
    pkg.src_dir = get_str(&val, "srcDir");
    pkg.reservoir = ReservoirMetadata {
        license: get_str(&val, "license"),
        description: get_str(&val, "description"),
        keywords: get_str_vec(&val, "keywords"),
        homepage: get_str(&val, "homepage"),
    };
    if let Some(opts) = val.get("leanOptions") {
        pkg.lean_options = LeanOptionsConfig {
            auto_implicit: opts.get("autoImplicit").and_then(toml::Value::as_bool),
            relaxed_auto_implicit: opts
                .get("relaxedAutoImplicit")
                .and_then(toml::Value::as_bool),
        };
    }
    for key in ["lean_lib", "lean_exe"] {
        if let Some(targets) = val.get(key).and_then(toml::Value::as_array) {
            for t in targets {
                merge_target_lean_options(&mut pkg.lean_options, t);
                if let Some(lib) = parse_toml_lean_lib(t) {
                    pkg.lean_libs.push(lib);
                }
            }
        }
    }
    if let Some(reqs) = val.get("require").and_then(toml::Value::as_array) {
        pkg.requires = reqs.iter().filter_map(|r| get_str(r, "name")).collect();
    }
}

fn merge_target_lean_options(dst: &mut LeanOptionsConfig, target: &toml::Value) {
    let Some(opts) = target.get("leanOptions") else {
        return;
    };
    if opts.get("autoImplicit").and_then(toml::Value::as_bool) == Some(true) {
        dst.auto_implicit = Some(true);
    }
    if opts
        .get("relaxedAutoImplicit")
        .and_then(toml::Value::as_bool)
        == Some(true)
    {
        dst.relaxed_auto_implicit = Some(true);
    }
}

fn parse_toml_lean_lib(v: &toml::Value) -> Option<LeanLibTarget> {
    let name = get_str(v, "name")?;
    Some(LeanLibTarget {
        name,
        src_dir: get_str(v, "srcDir"),
        roots: get_str_vec(v, "roots"),
    })
}

fn get_str(v: &toml::Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn get_str_vec(v: &toml::Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(toml::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn char_literal_len(rest: &str) -> Option<usize> {
    let mut chars = rest.chars();
    let first = chars.next()?;
    if first == '\\' {
        let esc = chars.next()?;
        return (chars.next() == Some('\'')).then_some(3 + esc.len_utf8());
    }
    (first != '\'' && first != '\n' && chars.next() == Some('\'')).then_some(2 + first.len_utf8())
}

struct LeanCommentStripper<'a> {
    content: &'a str,
    bytes: &'a [u8],
    out: String,
    i: usize,
    block_depth: usize,
    in_string: bool,
    strip_strings: bool,
}

impl<'a> LeanCommentStripper<'a> {
    fn new(content: &'a str, strip_strings: bool) -> Self {
        Self {
            content,
            bytes: content.as_bytes(),
            out: String::with_capacity(content.len()),
            i: 0,
            block_depth: 0,
            in_string: false,
            strip_strings,
        }
    }

    fn starts_pair(&self, a: u8, b: u8) -> bool {
        self.i + 1 < self.bytes.len() && self.bytes[self.i] == a && self.bytes[self.i + 1] == b
    }

    fn next_char(&mut self) -> char {
        let ch = self.content[self.i..].chars().next().unwrap_or('\0');
        self.i += ch.len_utf8();
        ch
    }

    fn emit_string_char(&mut self, ch: char) {
        if !self.strip_strings || ch == '\n' {
            self.out.push(ch);
        } else {
            self.out.push(' ');
        }
    }

    fn try_skip_char_literal(&mut self) -> bool {
        if self.bytes[self.i] != b'\'' {
            return false;
        }
        let Some(len) = char_literal_len(&self.content[self.i + 1..]) else {
            return false;
        };
        if !self.strip_strings {
            self.out.push_str(&self.content[self.i..self.i + len]);
        } else {
            self.out.push(' ');
        }
        self.i += len;
        true
    }

    fn step_string(&mut self) {
        let ch = self.next_char();
        self.emit_string_char(ch);
        if ch == '\\' && self.i < self.bytes.len() {
            let esc = self.next_char();
            self.emit_string_char(esc);
        } else if ch == '"' {
            self.in_string = false;
        }
    }

    fn step_block_comment(&mut self) {
        if self.starts_pair(b'/', b'-') {
            self.block_depth += 1;
            self.i += 2;
        } else if self.starts_pair(b'-', b'/') {
            self.block_depth -= 1;
            self.i += 2;
        } else {
            if self.bytes[self.i] == b'\n' {
                self.out.push('\n');
            }
            self.i += 1;
        }
    }

    fn step_code(&mut self) {
        if self.try_skip_char_literal() {
            return;
        }
        if self.bytes[self.i] == b'"' {
            self.in_string = true;
            self.emit_string_char('"');
            self.i += 1;
        } else if self.starts_pair(b'/', b'-') {
            self.block_depth = 1;
            self.i += 2;
        } else if self.starts_pair(b'-', b'-') {
            while self.i < self.bytes.len() && self.bytes[self.i] != b'\n' {
                self.i += 1;
            }
        } else {
            let ch = self.next_char();
            self.out.push(ch);
        }
    }

    fn run(mut self) -> String {
        while self.i < self.bytes.len() {
            if self.in_string {
                self.step_string();
            } else if self.block_depth > 0 {
                self.step_block_comment();
            } else {
                self.step_code();
            }
        }
        self.out
    }
}

fn is_ident_boundary(ch: Option<char>) -> bool {
    ch.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '.')
}

fn slice_option_segment(tail: &str) -> &str {
    let end = tail.find(['⟩', ']', ')']).unwrap_or_else(|| {
        tail.char_indices()
            .nth(80)
            .map_or(tail.len(), |(idx, _)| idx)
    });
    &tail[..end]
}

fn find_bool_word(segment: &str) -> Option<bool> {
    if segment.contains('!') {
        return Some(true);
    }
    let mut saw_false = false;
    for token in segment.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if token == "true" {
            return Some(true);
        }
        if token == "false" {
            saw_false = true;
        }
    }
    saw_false.then_some(false)
}

/// Extract the boolean value bound to `key` inside a Lean `leanOptions` block.
/// Fails closed: any `true` (or `!`) wins over `false`; dotted names (`pp.autoImplicit`
/// or `autoImplicit.foo`) are ignored; multi-line tuples `⟨`autoImplicit,\n true⟩` are parsed.
fn extract_lean_bool_option(code: &str, key: &str) -> Option<bool> {
    let mut result = None;
    let mut search_from = 0;
    while let Some(rel_pos) = code[search_from..].find(key) {
        let start = search_from + rel_pos;
        let end = start + key.len();
        search_from = end;
        if !is_ident_boundary(code[..start].chars().next_back())
            || !is_ident_boundary(code[end..].chars().next())
        {
            continue;
        }
        match find_bool_word(slice_option_segment(&code[end..])) {
            Some(true) => return Some(true),
            Some(false) => result = Some(false),
            None => {}
        }
    }
    result
}

fn parse_quoted_value(line: &str, key: &str) -> Option<String> {
    let pos = line.find(key)?;
    let rest = &line[pos + key.len()..];
    let q1 = rest.find('"')?;
    let after = &rest[q1 + 1..];
    let q2 = after.find('"')?;
    let val = after[..q2].trim();
    (!val.is_empty()).then(|| val.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DslSection {
    Package,
    Target,
    Other,
}

fn is_top_level_other_decl(line: &str) -> bool {
    !line.starts_with(char::is_whitespace)
        && [
            "extern_lib ",
            "script ",
            "def ",
            "theorem ",
            "lemma ",
            "require ",
            "meta ",
            "import ",
        ]
        .iter()
        .any(|kw| line.starts_with(kw))
}

fn classify_dsl_section(line: &str, current: DslSection) -> DslSection {
    let t = line.trim();
    if t.starts_with("package ") {
        DslSection::Package
    } else if strip_lean_target_decl(t).is_some() {
        DslSection::Target
    } else if is_top_level_other_decl(line) {
        DslSection::Other
    } else {
        current
    }
}

fn resolve_dsl_option(pkg_code: &str, target_code: &str, key: &str) -> Option<bool> {
    if extract_lean_bool_option(target_code, key) == Some(true) {
        return Some(true);
    }
    extract_lean_bool_option(pkg_code, key)
}

fn apply_dsl_srcdir(pkg: &mut LeanPackage, section: DslSection, trimmed: &str) {
    if !trimmed.starts_with("srcDir") {
        return;
    }
    let Some(val) = parse_quoted_value(trimmed, "srcDir") else {
        return;
    };
    match section {
        DslSection::Target => {
            if let Some(last_target) = pkg.lean_libs.last_mut() {
                if last_target.src_dir.is_none() {
                    last_target.src_dir = Some(val);
                }
            }
        }
        DslSection::Package if pkg.src_dir.is_none() => pkg.src_dir = Some(val),
        _ => {}
    }
}

fn collect_dsl_option_sections(code_only: &str) -> (String, String) {
    let mut pkg_code = String::new();
    let mut target_code = String::new();
    let mut section = DslSection::Other;
    for line in code_only.lines() {
        section = classify_dsl_section(line, section);
        let t = line.trim();
        if t.starts_with("set_option ") {
            continue;
        }
        match section {
            DslSection::Package => {
                pkg_code.push_str(line);
                pkg_code.push('\n');
            }
            DslSection::Target => {
                target_code.push_str(line);
                target_code.push('\n');
            }
            DslSection::Other => {}
        }
    }
    (pkg_code, target_code)
}

fn populate_from_lean_dsl(pkg: &mut LeanPackage, content: &str) {
    // Strip comments AND multi-line strings with cross-line state for CB-1054 soundness.
    let code_only = LeanCommentStripper::new(content, true).run();
    let (pkg_code, target_code) = collect_dsl_option_sections(&code_only);
    pkg.lean_options.auto_implicit = resolve_dsl_option(&pkg_code, &target_code, "autoImplicit");
    pkg.lean_options.relaxed_auto_implicit =
        resolve_dsl_option(&pkg_code, &target_code, "relaxedAutoImplicit");

    // Preserve string literals (while stripping comments) for `srcDir := "..."` parsing.
    let stripped = LeanCommentStripper::new(content, false).run();
    let mut section = DslSection::Other;
    for line in stripped.lines() {
        section = classify_dsl_section(line, section);
        let t = line.trim();
        if let Some(rest) = strip_lean_target_decl(t) {
            let name = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(['«', '»', '{', '}', '"', ':']);
            if !name.is_empty() {
                pkg.lean_libs.push(LeanLibTarget {
                    name: name.to_string(),
                    src_dir: None,
                    roots: Vec::new(),
                });
            }
        }
        apply_dsl_srcdir(pkg, section, t);
    }
}

fn strip_lean_target_decl(line: &str) -> Option<&str> {
    let mut rest = line;
    while rest.starts_with("@[") {
        let close = rest.find(']')?;
        rest = rest[close + 1..].trim_start();
    }
    rest.strip_prefix("lean_lib ")
        .or_else(|| rest.strip_prefix("lean_exe "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn discovers_lakefile_toml_with_srcdir_and_options() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("core")).expect("test");
        fs::create_dir_all(dir.path().join("math")).expect("test");
        fs::write(
            dir.path().join("lean-toolchain"),
            "leanprover/lean4:v4.16.0\n",
        )
        .expect("test");
        fs::write(
            dir.path().join("lakefile.toml"),
            r#"
name = "demo-lean"
version = "0.1.0"
license = "MIT"
description = "Demo proofs"
keywords = ["lean4", "proofs"]
homepage = "https://example.org/demo"

[leanOptions]
autoImplicit = false
relaxedAutoImplicit = false

[[lean_lib]]
name = "Core"
srcDir = "core"
roots = ["Core"]

[[lean_lib]]
name = "Math"
srcDir = "math"
roots = ["Math"]

[[require]]
name = "mathlib"
"#,
        )
        .expect("test");
        fs::write(
            dir.path().join("lake-manifest.json"),
            r#"{"packages":[{"name":"mathlib"}]}"#,
        )
        .expect("test");

        let ws = LeanWorkspace::discover(dir.path());
        assert!(ws.has_lean_packages());
        assert!(ws.is_standalone_lean_repo());
        assert_eq!(ws.packages.len(), 1);
        let pkg = &ws.packages[0];
        assert!(pkg.is_toml);
        assert_eq!(pkg.name.as_deref(), Some("demo-lean"));
        assert_eq!(pkg.lean_options.auto_implicit, Some(false));
        assert_eq!(pkg.lean_options.relaxed_auto_implicit, Some(false));
        assert_eq!(pkg.requires, vec!["mathlib"]);
        assert!(pkg.has_lake_manifest);
        assert!(pkg.lake_manifest_has_mathlib);
        assert_eq!(pkg.toolchain.as_deref(), Some("leanprover/lean4:v4.16.0"));
        let dirs = ws.source_dirs();
        assert!(dirs.contains(&dir.path().join("core")));
        assert!(dirs.contains(&dir.path().join("math")));
    }

    #[test]
    fn discovers_embedded_contracts_lean_subpackage_without_dropping_root_module() {
        let dir = TempDir::new().expect("tempdir");
        let sub = dir.path().join("contracts/lean");
        fs::create_dir_all(sub.join("Theorems")).expect("test");
        fs::write(sub.join("Theorems.lean"), "import Theorems.Basic\n").expect("test");
        fs::write(
            sub.join("lakefile.toml"),
            "name = \"provable\"\n[[lean_lib]]\nname = \"Theorems\"\n",
        )
        .expect("test");

        let ws = LeanWorkspace::discover(dir.path());
        assert!(ws.has_lean_packages());
        assert!(!ws.is_standalone_lean_repo());
        assert_eq!(ws.packages.len(), 1);
        assert_eq!(ws.packages[0].dir, sub);
        assert_eq!(ws.source_dirs(), vec![sub]);
    }

    #[test]
    fn discovers_lakefile_lean_multi_target_and_blocks_comment_and_string_spoofing() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("core")).expect("core");
        fs::create_dir_all(dir.path().join("math")).expect("math");
        fs::write(
            dir.path().join("lakefile.lean"),
            "-- autoImplicit false\n/- relaxedAutoImplicit false -/\npackage foo where\n  description := \"autoImplicit false\"\n  leanOptions := #[⟨`pp.unicode.fun, false⟩, ⟨`autoImplicit, true⟩]\n@[default_target] lean_lib \"Core\" where\n  srcDir := \"core\"\nlean_lib Math where\n  srcDir := \"math\"\n",
        )
        .expect("test");

        let ws = LeanWorkspace::discover(dir.path());
        assert!(ws.has_lean_packages());
        assert!(!ws.packages[0].is_toml);
        assert_eq!(ws.packages[0].lean_options.auto_implicit, Some(true));
        assert_eq!(ws.packages[0].lean_options.relaxed_auto_implicit, None);
        assert_eq!(ws.packages[0].lean_libs.len(), 2);
        assert_eq!(
            ws.source_dirs(),
            vec![dir.path().join("core"), dir.path().join("math")]
        );
    }

    #[test]
    fn lakefile_lean_takes_precedence_and_blocks_multiline_string_and_target_only_false() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"decoy\"\n[leanOptions]\nautoImplicit = false\n",
        )
        .expect("toml");
        fs::write(
            dir.path().join("lakefile.lean"),
            "set_option autoImplicit false\npackage real where\n  description := \"line1\nautoImplicit false\nline3\"\nlean_lib Safe where\n  leanOptions := #[⟨`autoImplicit, false⟩]\n",
        )
        .expect("lean");

        let ws = LeanWorkspace::discover(dir.path());
        assert!(
            !ws.packages[0].is_toml,
            "lakefile.lean must beat lakefile.toml"
        );
        assert_eq!(
            ws.packages[0].lean_options.auto_implicit, None,
            "set_option, multiline string, and target-only false must not satisfy CB-1054"
        );
    }

    #[test]
    fn multiline_tuple_true_fails_closed_in_lakefile_lean() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("lakefile.lean"),
            "package foo where\n  leanOptions := #[⟨`autoImplicit, false⟩]\nlean_lib Bad where\n  leanOptions := #[⟨`autoImplicit,\n    true⟩]\n",
        )
        .expect("lean");

        let ws = LeanWorkspace::discover(dir.path());
        assert_eq!(ws.packages[0].lean_options.auto_implicit, Some(true));
    }

    #[test]
    fn rejects_path_traversal_and_skipped_dirs_in_srcdir() {
        let outer = TempDir::new().expect("outer");
        let project = outer.path().join("repo");
        fs::create_dir_all(project.join("target")).expect("target");
        fs::create_dir_all(outer.path().join("victim")).expect("victim");
        fs::write(
            project.join("lakefile.toml"),
            "name = \"evil\"\n[[lean_lib]]\nname = \"Abs\"\nsrcDir = \"/\"\n[[lean_lib]]\nname = \"DotDot\"\nsrcDir = \"../victim\"\n[[lean_lib]]\nname = \"Tgt\"\nsrcDir = \"target\"\n",
        )
        .expect("toml");

        let ws = LeanWorkspace::discover(&project);
        let dirs = ws.source_dirs();
        assert_eq!(dirs, vec![project]);
    }

    #[test]
    fn ignores_test_fixture_lakefiles_in_rust_repos() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("tests/fixtures/lean_case")).expect("mkdir");
        fs::write(
            dir.path().join("tests/fixtures/lean_case/lakefile.toml"),
            "name = \"fixture\"\n",
        )
        .expect("fixture");

        let ws = LeanWorkspace::discover(dir.path());
        assert!(!ws.has_lean_packages());
    }

    #[test]
    fn supports_top_level_and_nested_srcdir_in_lakefile_toml() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("src/core")).expect("mkdir");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"mylib\"\nsrcDir = \"src\"\n[[lean_lib]]\nname = \"Core\"\nsrcDir = \"core\"\n",
        )
        .expect("toml");

        let ws = LeanWorkspace::discover(dir.path());
        assert_eq!(ws.source_dirs(), vec![dir.path().join("src/core")]);
    }

    #[cfg(unix)]
    #[test]
    fn blocks_in_repo_symlink_to_skipped_dir_and_normalizes_self_symlink() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("target")).expect("target");
        symlink(dir.path().join("target"), dir.path().join("alias_target")).expect("sym1");
        symlink(dir.path(), dir.path().join("alias_self")).expect("sym2");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"sym\"\n[[lean_lib]]\nname = \"Bad\"\nsrcDir = \"alias_target\"\n[[lean_lib]]\nname = \"Self\"\nsrcDir = \"alias_self\"\n",
        )
        .expect("toml");

        let ws = LeanWorkspace::discover(dir.path());
        assert_eq!(ws.source_dirs(), vec![dir.path().to_path_buf()]);
    }
}
