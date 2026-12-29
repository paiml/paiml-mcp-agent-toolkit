//! Pure-Rust Lean 4 reference graph and dead-code analysis (#2859).
//!
//! Policy (F-LEAN-12):
//! - Exported `theorem`, `lemma`, `def`, `abbrev`, `structure`, `inductive`,
//!   `class`, `instance`, and `axiom` declarations in reachable modules are
//!   NEVER flagged as dead code (proof libraries exist to export theorems).
//! - Unreferenced `private def` / `private lemma` / `private theorem` /
//!   `private abbrev` declarations ARE flagged as dead code.
//! - Orphan `.lean` modules (neither a Lake package root nor imported by any
//!   other `.lean` file in a multi-file workspace) ARE flagged as dead code.

use super::mentions::{self, Text};
use super::project::{is_copied, is_generated, Language, Package, Report, Strings};
use super::{Definition, Kind, Reference, SourceFile, Target};
use crate::services::lean_text::strip_lean_comments_and_strings;
use crate::services::lean_workspace::LeanWorkspace;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Analyze every `.lean` file in the project around `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &Lean)
}

struct Lean;

impl Language for Lean {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        let lean = dir.join("lakefile.lean");
        if lean.is_file() {
            return Some(lean);
        }
        let toml = dir.join("lakefile.toml");
        if toml.is_file() {
            return Some(toml);
        }
        let tc = dir.join("lean-toolchain");
        tc.is_file().then_some(tc)
    }

    fn is_source(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "lean")
            && path.file_name().is_none_or(|n| n != "lakefile.lean")
    }

    fn bases_know_subclasses(&self) -> bool {
        false
    }

    fn skipped(&self) -> &'static [&'static str] {
        &[".lake", "lake-packages", "build", "target", "node_modules"]
    }

    fn text_kind(&self, path: &Path) -> Option<Text> {
        mentions::kind_of(path)
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read_lean_source(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
        judge_lean(root, files, strings)
    }
}

fn module_name_of(relative: &Path) -> String {
    relative
        .with_extension("")
        .iter()
        .filter_map(|p| p.to_str())
        .collect::<Vec<_>>()
        .join(".")
}

fn is_lean_test(relative: &Path) -> bool {
    relative.iter().filter_map(|p| p.to_str()).any(|seg| {
        let lower = seg.to_ascii_lowercase();
        matches!(lower.as_str(), "test" | "tests" | "fixtures")
    })
}

fn strip_leading_attrs(mut s: &str) -> &str {
    while s.starts_with("@[") {
        let Some(close) = s.find(']') else {
            break;
        };
        s = s[close + 1..].trim_start();
    }
    s
}

struct DeclHeader {
    name: String,
    is_private: bool,
    kind: Kind,
}

fn parse_decl_header(trimmed: &str) -> Option<DeclHeader> {
    let mut rest = strip_leading_attrs(trimmed);
    let mut is_private = false;
    loop {
        if let Some(after) = rest.strip_prefix("private ") {
            is_private = true;
            rest = after.trim_start();
        } else if let Some(after) = rest
            .strip_prefix("protected ")
            .or_else(|| rest.strip_prefix("noncomputable "))
            .or_else(|| rest.strip_prefix("partial "))
            .or_else(|| rest.strip_prefix("unsafe "))
            .or_else(|| rest.strip_prefix("scoped "))
            .or_else(|| rest.strip_prefix("local "))
        {
            rest = after.trim_start();
        } else {
            break;
        }
    }

    let (kw, kind) = [
        ("theorem ", Kind::Function),
        ("lemma ", Kind::Function),
        ("def ", Kind::Function),
        ("abbrev ", Kind::Function),
        ("structure ", Kind::Class),
        ("inductive ", Kind::Class),
        ("class ", Kind::Class),
        ("axiom ", Kind::Function),
    ]
    .into_iter()
    .find(|(kw, _)| rest.starts_with(kw))?;

    let after = rest[kw.len()..].trim_start();
    let raw_name = after
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | '{' | '[' | '<'))
        .next()
        .unwrap_or("");
    if raw_name.is_empty() {
        return None;
    }
    let short_name = raw_name.rsplit('.').next().unwrap_or(raw_name).to_string();
    Some(DeclHeader {
        name: short_name,
        is_private,
        kind,
    })
}

fn extract_ident_refs(
    line: &str,
    def_idx: Option<usize>,
    skip_name: Option<&str>,
    out: &mut Vec<Reference>,
) {
    for tok in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '\'') {
        if tok.is_empty() || tok.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if skip_name == Some(tok) {
            continue;
        }
        out.push(Reference {
            by: def_idx,
            to: Target::Name(tok.to_string()),
        });
    }
}

fn push_lean_decl(
    file: &mut SourceFile,
    header: DeclHeader,
    line_no: usize,
    trimmed: &str,
    current_def: &mut Option<usize>,
) {
    if let Some(prev) = *current_def {
        file.definitions[prev].end_line =
            line_no.saturating_sub(1).max(file.definitions[prev].line);
    }
    let def_idx = file.definitions.len();
    let name_clone = header.name.clone();
    file.definitions.push(Definition {
        kind: header.kind,
        name: header.name,
        line: line_no,
        end_line: line_no,
        parent: None,
        bases: Vec::new(),
        public: !header.is_private,
        hook: None,
        implicit: false,
        picks_methods: None,
        unwritten: false,
    });
    *current_def = Some(def_idx);
    extract_ident_refs(
        trimmed,
        Some(def_idx),
        Some(&name_clone),
        &mut file.references,
    );
}

fn process_lean_source_line(
    raw_line: &str,
    trimmed: &str,
    line_no: usize,
    file: &mut SourceFile,
    strings: &mut Strings,
    current_def: &mut Option<usize>,
) {
    if trimmed.is_empty() {
        return;
    }
    if let Some(rest) = trimmed.strip_prefix("import ") {
        if let Some(mod_name) = rest.split_whitespace().next() {
            strings.modules.push(mod_name.to_string());
        }
        return;
    }
    if !raw_line.starts_with(char::is_whitespace) {
        if let Some(header) = parse_decl_header(trimmed) {
            push_lean_decl(file, header, line_no, trimmed, current_def);
            return;
        }
    }
    extract_ident_refs(trimmed, *current_def, None, &mut file.references);
    if let Some(cur) = *current_def {
        file.definitions[cur].end_line = line_no;
    }
}

fn read_lean_source(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let source = String::from_utf8_lossy(&bytes);
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: module_name_of(relative),
        is_test: is_lean_test(relative),
        reference_only: is_generated(&source) || is_copied(relative),
        hides_names: true,
        sealed: true,
        ..SourceFile::default()
    };
    let mut strings = Strings::default();
    let mut depth = 0i32;
    let mut current_def: Option<usize> = None;

    for (idx, raw_line) in source.lines().enumerate() {
        let code = strip_lean_comments_and_strings(raw_line, &mut depth);
        process_lean_source_line(
            raw_line,
            code.trim(),
            idx + 1,
            &mut file,
            &mut strings,
            &mut current_def,
        );
    }
    Some((file, strings))
}

fn collect_root_modules(root: &Path) -> HashSet<String> {
    let mut roots = HashSet::new();
    let ws = LeanWorkspace::discover(root);
    for pkg in &ws.packages {
        for lib in &pkg.lean_libs {
            roots.insert(lib.name.clone());
            for r in &lib.roots {
                roots.insert(r.clone());
            }
        }
    }
    roots.insert("Main".to_string());
    roots
}

fn is_module_imported(module: &str, imported: &HashSet<String>) -> bool {
    if imported.contains(module) {
        return true;
    }
    imported
        .iter()
        .any(|imp| module.ends_with(&format!(".{imp}")) || imp.ends_with(&format!(".{module}")))
}

fn export_reachable_public_decls(
    file: &mut SourceFile,
    root_mods: &HashSet<String>,
    imported: &HashSet<String>,
    multi_file: bool,
) {
    let top_seg = file.module.split('.').next().unwrap_or(&file.module);
    let is_root = !file.module.contains('.')
        || root_mods.contains(&file.module)
        || root_mods.contains(top_seg);
    if !multi_file || is_root || is_module_imported(&file.module, imported) {
        let names = file
            .definitions
            .iter()
            .filter(|d| d.public)
            .map(|d| Target::Name(d.name.clone()));
        file.exports.extend(names);
    }
}

fn judge_lean(root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
    let imported: HashSet<String> = strings
        .iter()
        .flat_map(|s| s.modules.iter().cloned())
        .collect();
    let root_mods = collect_root_modules(root);
    let multi_file = files.len() > 1;

    for file in files.iter_mut() {
        export_reachable_public_decls(file, &root_mods, &imported, multi_file);
    }

    let manifest = Lean
        .manifest_in(root)
        .unwrap_or_else(|| root.join("lakefile.toml"));
    vec![Package {
        manifest,
        program: false,
        listed: false,
        ..Package::default()
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn f_lean_12_exported_theorems_never_dead_private_unused_is_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("Proofs.lean"),
            "private lemma usedHelper : True := trivial\n\
             private lemma unusedHelper : True := trivial\n\
             theorem mainExport : True := usedHelper\n",
        )
        .expect("lean");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        assert!(
            dead_names.contains(&"unusedHelper"),
            "unreferenced private lemma must be flagged dead: {dead_names:?}"
        );
        assert!(
            !dead_names.contains(&"usedHelper"),
            "referenced private lemma must not be flagged dead: {dead_names:?}"
        );
        assert!(
            !dead_names.contains(&"mainExport"),
            "exported theorem must NEVER be flagged dead: {dead_names:?}"
        );
    }

    #[test]
    fn f_lean_12_orphan_module_is_flagged_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("Sub")).expect("mkdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("Proofs.lean"),
            "theorem rootThm : True := trivial\n",
        )
        .expect("root");
        std::fs::write(
            dir.path().join("Sub/Orphan.lean"),
            "theorem orphanThm : True := trivial\n",
        )
        .expect("orphan");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        assert!(
            dead_names.contains(&"orphanThm"),
            "orphan module theorem must be flagged dead: {dead_names:?}"
        );
        assert!(
            !dead_names.contains(&"rootThm"),
            "root exported theorem must NEVER be flagged dead: {dead_names:?}"
        );
    }
}
