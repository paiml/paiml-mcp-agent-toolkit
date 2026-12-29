#![cfg_attr(coverage_nightly, coverage(off))]
//! Shared Lean 4 / Lake workspace discovery (`lakefile.toml` + `lakefile.lean`).
//!
//! Used by `CB-040`, `CB-304`, `CB-1050..CB-1059`, `language_registry_impl`,
//! `formal_verification_lean`, `orchestrator`, and `pmat query` so modern
//! Reservoir `lakefile.toml` packages and multi-package `srcDir` layouts
//! (e.g., `core/`, `math/`, `contracts/lean/`) are discovered uniformly.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Reservoir package metadata from `lakefile.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReservoirMetadata {
    pub license: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub homepage: Option<String>,
}

/// A `[[lean_lib]]` target declared in a Lake manifest.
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
    /// Directory containing `lakefile.toml` or `lakefile.lean`.
    pub dir: PathBuf,
    /// Path to the manifest file (`lakefile.toml` preferred over `lakefile.lean`).
    pub manifest_path: PathBuf,
    /// True if manifest is `lakefile.toml`; false if `lakefile.lean`.
    pub is_toml: bool,
    /// True if this package sits at the repository root (standalone Lean repo).
    pub is_root: bool,
    pub name: Option<String>,
    pub version: Option<String>,
    pub reservoir: ReservoirMetadata,
    pub lean_libs: Vec<LeanLibTarget>,
    pub lean_options: LeanOptionsConfig,
    pub requires: Vec<String>,
    pub toolchain: Option<String>,
    pub has_lake_manifest: bool,
    pub lake_manifest_has_mathlib: bool,
}

impl LeanPackage {
    /// Resolved `.lean` source directories for this package.
    #[must_use]
    pub fn source_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = BTreeSet::new();
        for lib in &self.lean_libs {
            if let Some(src) = &lib.src_dir {
                let candidate = self.dir.join(src);
                if candidate.is_dir() {
                    dirs.insert(candidate);
                }
            }
            let lib_dir = self.dir.join(&lib.name);
            if lib_dir.is_dir() {
                dirs.insert(lib_dir);
            }
        }
        if dirs.is_empty() {
            dirs.insert(self.dir.clone());
        }
        dirs.into_iter().collect()
    }
}

/// All Lean 4 packages discovered within a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeanWorkspace {
    pub root: PathBuf,
    pub packages: Vec<LeanPackage>,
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
];

impl LeanWorkspace {
    /// Discover all Lean 4 packages under `project_root` (max depth 3).
    #[must_use]
    pub fn discover(project_root: &Path) -> Self {
        let mut packages = Vec::new();
        let mut dirs = Vec::new();
        collect_candidate_dirs(project_root, 0, 3, &mut dirs);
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

    /// Deduplicated list of all Lean source directories across discovered packages.
    #[must_use]
    pub fn source_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = BTreeSet::new();
        for pkg in &self.packages {
            for d in pkg.source_dirs() {
                dirs.insert(d);
            }
        }
        dirs.into_iter().collect()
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
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| !name.starts_with('.') && !SKIP_SCAN_DIRS.contains(&name))
        })
        .collect();
    children.sort();
    for child in children {
        collect_candidate_dirs(&child, depth + 1, max_depth, out);
    }
}

fn parse_package(dir: &Path, is_root: bool) -> Option<LeanPackage> {
    let toml_path = dir.join("lakefile.toml");
    let lean_path = dir.join("lakefile.lean");
    let (manifest_path, is_toml) = if toml_path.is_file() {
        (toml_path, true)
    } else if lean_path.is_file() {
        (lean_path, false)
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
    if let Some(libs) = val.get("lean_lib").and_then(toml::Value::as_array) {
        pkg.lean_libs = libs.iter().filter_map(parse_toml_lean_lib).collect();
    }
    if let Some(reqs) = val.get("require").and_then(toml::Value::as_array) {
        pkg.requires = reqs.iter().filter_map(|r| get_str(r, "name")).collect();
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

fn populate_from_lean_dsl(pkg: &mut LeanPackage, content: &str) {
    for line in content.lines() {
        let t = line.trim();
        if t.contains("autoImplicit") && t.contains("false") {
            pkg.lean_options.auto_implicit = Some(false);
        } else if t.contains("autoImplicit") && t.contains("true") {
            pkg.lean_options.auto_implicit = Some(true);
        }
        if t.contains("relaxedAutoImplicit") && t.contains("false") {
            pkg.lean_options.relaxed_auto_implicit = Some(false);
        } else if t.contains("relaxedAutoImplicit") && t.contains("true") {
            pkg.lean_options.relaxed_auto_implicit = Some(true);
        }
        if let Some(rest) = t.strip_prefix("lean_lib ") {
            let name = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(['«', '»', '{', '}']);
            if !name.is_empty() {
                pkg.lean_libs.push(LeanLibTarget {
                    name: name.to_string(),
                    src_dir: None,
                    roots: Vec::new(),
                });
            }
        }
    }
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
    fn discovers_embedded_contracts_lean_subpackage() {
        let dir = TempDir::new().expect("tempdir");
        let sub = dir.path().join("contracts/lean");
        fs::create_dir_all(sub.join("Theorems")).expect("test");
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
        assert!(ws.source_dirs().contains(&sub.join("Theorems")));
    }

    #[test]
    fn discovers_lakefile_lean_fallback() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("lakefile.lean"),
            "package foo where\n  leanOptions := #[⟨`autoImplicit, false⟩]\nlean_lib Foo\n",
        )
        .expect("test");

        let ws = LeanWorkspace::discover(dir.path());
        assert!(ws.has_lean_packages());
        assert!(!ws.packages[0].is_toml);
        assert_eq!(ws.packages[0].lean_options.auto_implicit, Some(false));
        assert_eq!(ws.packages[0].lean_libs.len(), 1);
    }
}
