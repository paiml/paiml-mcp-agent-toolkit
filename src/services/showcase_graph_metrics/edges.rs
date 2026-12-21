//! Module-path dependency edge extraction for `showcase_graph_metrics` (#2643, #2663).

use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Module-path lookup tables for intra-crate, workspace, and sibling imports.
pub(crate) struct ModulePathIndex {
    by_crate_mod: BTreeMap<(String, String), usize>,
    by_workspace_path: BTreeMap<String, usize>,
    by_dir_stem: BTreeMap<(String, String), usize>,
}

impl ModulePathIndex {
    /// Build module lookup maps from repository-relative paths.
    pub(crate) fn build(labels: &[String]) -> Self {
        let mut idx_map = Self {
            by_crate_mod: BTreeMap::new(),
            by_workspace_path: BTreeMap::new(),
            by_dir_stem: BTreeMap::new(),
        };
        for (idx, rel) in labels.iter().enumerate() {
            idx_map.insert_file(idx, rel);
        }
        idx_map
    }

    fn insert_file(&mut self, idx: usize, rel: &str) {
        let (crate_root, crate_ident, mod_path) = split_workspace_mod_path(rel);
        if !mod_path.is_empty() {
            self.by_crate_mod
                .entry((crate_root.clone(), mod_path.clone()))
                .or_insert(idx);
            if crate_root.is_empty() {
                self.by_workspace_path
                    .entry(mod_path.clone())
                    .or_insert(idx);
            }
        }
        if !crate_ident.is_empty() {
            let ws_key = if mod_path.is_empty() || mod_path == "lib" {
                crate_ident
            } else {
                format!("{crate_ident}::{mod_path}")
            };
            self.by_workspace_path.entry(ws_key).or_insert(idx);
        }
        self.insert_dir_stem(idx, rel);
    }

    fn insert_dir_stem(&mut self, idx: usize, rel: &str) {
        let (dir, stem) = split_dir_stem(rel);
        if !stem.is_empty() {
            self.by_dir_stem
                .entry((dir.clone(), stem.clone()))
                .or_insert(idx);
        }
        if matches!(stem.as_str(), "mod" | "index" | "__init__") {
            let (parent, folder) = dir.rsplit_once('/').unwrap_or(("", dir.as_str()));
            if !folder.is_empty() {
                self.by_dir_stem
                    .entry((parent.to_string(), folder.to_string()))
                    .or_insert(idx);
            }
        }
    }

    fn resolve_crate_path(&self, crate_root: &str, raw: &str) -> Option<usize> {
        let parts: Vec<&str> = raw
            .split("::")
            .map(str::trim)
            .take_while(|s| !s.is_empty() && !s.starts_with('{') && *s != "*")
            .collect();
        for len in (1..=parts.len()).rev() {
            let key = parts[..len].join("::");
            if let Some(&idx) = self.by_crate_mod.get(&(crate_root.to_string(), key)) {
                return Some(idx);
            }
        }
        None
    }

    fn resolve_workspace_path(&self, raw: &str) -> Option<usize> {
        let parts: Vec<&str> = raw
            .split("::")
            .map(str::trim)
            .take_while(|s| !s.is_empty() && !s.starts_with('{') && *s != "*")
            .collect();
        for len in (1..=parts.len()).rev() {
            let key = parts[..len].join("::");
            if let Some(&idx) = self.by_workspace_path.get(&key) {
                return Some(idx);
            }
        }
        None
    }

    fn resolve_sibling(&self, dir: &str, name: &str) -> Option<usize> {
        self.by_dir_stem
            .get(&(dir.to_string(), name.to_string()))
            .copied()
    }
}

/// Split `crates/aprender-core/src/foo/bar.rs` into `("crates/aprender-core", "aprender_core", "foo::bar")`.
pub(crate) fn split_workspace_mod_path(rel: &str) -> (String, String, String) {
    let (crate_root, crate_ident, after_src) = if let Some(rest) = rel.strip_prefix("crates/") {
        if let Some((crate_dir, inner)) = rest.split_once("/src/") {
            (
                format!("crates/{crate_dir}"),
                crate_dir.replace('-', "_"),
                inner,
            )
        } else if let Some((crate_dir, inner)) = rest.split_once('/') {
            (
                format!("crates/{crate_dir}"),
                crate_dir.replace('-', "_"),
                inner,
            )
        } else {
            (String::new(), String::new(), rel)
        }
    } else if let Some(inner) = rel
        .strip_prefix("src/")
        .or_else(|| rel.strip_prefix("lib/"))
    {
        (String::new(), String::new(), inner)
    } else {
        (String::new(), String::new(), rel)
    };
    let no_ext = after_src.rsplit_once('.').map_or(after_src, |(b, _)| b);
    let trimmed = no_ext
        .strip_suffix("/mod")
        .or_else(|| no_ext.strip_suffix("/index"))
        .or_else(|| no_ext.strip_suffix("/__init__"))
        .unwrap_or(no_ext);
    let mod_path = if trimmed == "lib" || trimmed == "main" {
        String::new()
    } else {
        trimmed.replace('/', "::")
    };
    (crate_root, crate_ident, mod_path)
}

pub(crate) fn split_dir_stem(rel: &str) -> (String, String) {
    let (dir, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    let stem = file.rsplit_once('.').map_or(file, |(b, _)| b);
    (dir.to_string(), stem.to_string())
}

/// Extract deduplicated directed edges in parallel from pre-loaded file contents.
pub(crate) fn extract_module_path_edges_from_contents(
    contents: &[String],
    labels: &[String],
    index: &ModulePathIndex,
) -> Vec<(u32, u32)> {
    let per_file: Vec<Vec<(u32, u32)>> = contents
        .par_iter()
        .enumerate()
        .map(|(idx, content)| {
            let (dir, _) = split_dir_stem(&labels[idx]);
            let (crate_root, _, _) = split_workspace_mod_path(&labels[idx]);
            let parent_dir = dir.rsplit_once('/').map_or("", |(p, _)| p);
            let mut local = Vec::new();
            for line in content.lines().take(200).map(str::trim) {
                if let Some(target) =
                    resolve_import_line(line, &dir, parent_dir, &crate_root, index)
                {
                    if target != idx {
                        local.push((idx as u32, target as u32));
                    }
                }
            }
            local
        })
        .collect();
    let mut edges = BTreeSet::new();
    for batch in per_file {
        edges.extend(batch);
    }
    edges.into_iter().collect()
}

fn resolve_mod_decl(line: &str, dir: &str, index: &ModulePathIndex) -> Option<usize> {
    let rest = line
        .strip_prefix("mod ")
        .or_else(|| line.strip_prefix("pub mod "))
        .or_else(|| line.strip_prefix("pub(crate) mod "))?;
    let name = rest.trim_end_matches(';').trim();
    name.chars()
        .all(|c| c.is_alphanumeric() || c == '_')
        .then(|| index.resolve_sibling(dir, name))
        .flatten()
}

fn resolve_import_line(
    line: &str,
    dir: &str,
    parent_dir: &str,
    crate_root: &str,
    index: &ModulePathIndex,
) -> Option<usize> {
    if let Some(rest) = line.strip_prefix("use crate::") {
        return index.resolve_crate_path(crate_root, rest.trim_end_matches(';'));
    }
    if let Some(rest) = line.strip_prefix("use super::") {
        let first = rest.split("::").next()?.trim_end_matches(';').trim();
        return index
            .resolve_sibling(parent_dir, first)
            .or_else(|| index.resolve_sibling(dir, first));
    }
    if let Some(rest) = line.strip_prefix("use self::") {
        let first = rest.split("::").next()?.trim_end_matches(';').trim();
        return index.resolve_sibling(dir, first);
    }
    if let Some(target) = resolve_mod_decl(line, dir, index) {
        return Some(target);
    }
    let cleaned = line.strip_prefix("use ")?.trim_end_matches(';').trim();
    index.resolve_workspace_path(cleaned).or_else(|| {
        let first = cleaned.split("::").next()?.trim();
        index.resolve_sibling(dir, first)
    })
}
