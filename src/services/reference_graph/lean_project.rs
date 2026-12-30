//! Pure-Rust Lean 4 reference graph and dead-code analysis (#2859).
//!
//! Policy (F-LEAN-12):
//! - Exported `theorem`, `lemma`, `def`, `abbrev`, `structure`, `inductive`,
//!   `class`, `instance`, `opaque`, and `axiom` declarations in reachable modules
//!   are NEVER flagged as dead code (proof libraries exist to export theorems).
//! - Unreferenced `private def` / `private lemma` / `private theorem` /
//!   `private abbrev` declarations ARE flagged as dead code.
//! - Orphan `.lean` modules (neither a Lake package root nor transitively
//!   imported from a package root in a multi-file workspace) ARE flagged as dead.

use super::mentions::{self, Text};
use super::project::{is_copied, is_generated, Language, Package, Report, Strings};
use super::{Definition, Kind, Reference, SourceFile, Target};
use crate::services::lean_text::strip_lean_comments_and_strings;
use crate::services::lean_workspace::{LeanPackage, LeanWorkspace};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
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

fn find_matching_bracket(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn strip_leading_attrs(mut s: &str) -> &str {
    while s.starts_with("@[") {
        let Some(close) = find_matching_bracket(&s[1..]) else {
            break;
        };
        s = s[close + 2..].trim_start();
    }
    s
}

fn strip_one_modifier(rest: &str) -> Option<(bool, &str)> {
    if let Some(after) = rest.strip_prefix("private ") {
        return Some((true, after.trim_start()));
    }
    const OTHER_MODS: &[&str] = &[
        "protected ",
        "public ",
        "meta ",
        "noncomputable ",
        "partial ",
        "unsafe ",
        "scoped ",
        "local ",
    ];
    OTHER_MODS
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .map(|after| (false, after.trim_start()))
}

struct DeclHeader {
    name: String,
    is_private: bool,
    is_implicit_hook: bool,
    kind: Kind,
}

fn attr_body_is_implicit_hook(body: &str) -> bool {
    ["simp", "csimp", "ext", "instance", "aesop", "norm_cast"]
        .iter()
        .any(|kw| body.contains(kw))
}

fn has_implicit_attr(mut rest: &str) -> bool {
    while rest.starts_with("@[") {
        match find_matching_bracket(&rest[1..]) {
            Some(close) => {
                if attr_body_is_implicit_hook(&rest[2..close + 1]) {
                    return true;
                }
                rest = rest[close + 2..].trim_start();
            }
            None => return attr_body_is_implicit_hook(&rest[2..]),
        }
    }
    false
}

fn extract_decl_keyword(rest: &str) -> Option<(&'static str, Kind)> {
    const KEYWORDS: &[(&str, Kind)] = &[
        ("class inductive ", Kind::Class),
        ("theorem ", Kind::Function),
        ("lemma ", Kind::Function),
        ("def ", Kind::Function),
        ("abbrev ", Kind::Function),
        ("structure ", Kind::Class),
        ("inductive ", Kind::Class),
        ("class ", Kind::Class),
        ("instance ", Kind::Function),
        ("opaque ", Kind::Function),
        ("axiom ", Kind::Function),
    ];
    KEYWORDS
        .iter()
        .copied()
        .find(|(kw, _)| rest.starts_with(kw))
}

fn parse_decl_header(trimmed: &str) -> Option<DeclHeader> {
    let inline_hook = has_implicit_attr(trimmed);
    let mut rest = strip_leading_attrs(trimmed);
    let mut is_private = false;
    while let Some((priv_flag, next)) = strip_one_modifier(rest) {
        is_private |= priv_flag;
        rest = next;
    }
    let (kw, kind) = extract_decl_keyword(rest)?;
    let after = rest[kw.len()..].trim_start();
    let raw_name = after
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | '{' | '[' | '<'))
        .next()
        .unwrap_or("");
    let clean = raw_name.trim_end_matches('.');
    let short_name = clean.rsplit('.').next().unwrap_or(clean);
    (!short_name.is_empty()).then(|| DeclHeader {
        name: short_name.to_string(),
        is_private,
        is_implicit_hook: inline_hook || kw == "instance ",
        kind,
    })
}

fn strip_attrs_and_modifiers(trimmed: &str) -> &str {
    let mut rest = strip_leading_attrs(trimmed);
    while let Some((_, next)) = strip_one_modifier(rest) {
        rest = next;
    }
    rest
}

fn is_scoped_open_expr(rest: &str) -> bool {
    rest.starts_with("open ") && (rest.ends_with(" in") || rest.contains(" in "))
}

fn is_scope_reset_line(trimmed: &str) -> bool {
    if trimmed.starts_with("@[") {
        return true;
    }
    let rest = strip_attrs_and_modifiers(trimmed);
    if is_scoped_open_expr(rest) {
        return false;
    }
    if matches!(
        rest,
        "end" | "mutual" | "section" | "instance" | "initialize" | "builtin_initialize"
    ) {
        return true;
    }
    const RESETS: &[&str] = &[
        "end ",
        "instance.",
        "namespace ",
        "section ",
        "open ",
        "variable ",
        "universe ",
        "example",
        "instance ",
        "instance:",
        "attribute ",
        "initialize ",
        "builtin_initialize ",
        "infix",
        "prefix",
        "postfix",
        "notation ",
        "macro",
        "elab",
        "deriving ",
        "export ",
        "#",
    ];
    RESETS.iter().any(|p| rest.starts_with(p))
}

fn parse_lean_import(trimmed: &str) -> Option<&str> {
    let mut iter = trimmed.split_whitespace().peekable();
    while iter.peek().is_some_and(|t| matches!(*t, "public" | "meta")) {
        iter.next();
    }
    if iter.next()? != "import" {
        return None;
    }
    let next = iter.next()?;
    if next == "all" {
        iter.next()
    } else {
        Some(next)
    }
}

fn extract_ident_refs(
    line: &str,
    def_idx: Option<usize>,
    skip_name: Option<&str>,
    out: &mut Vec<Reference>,
) {
    for raw in line.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '\'' | '?' | '!')) {
        let tok = raw.trim_start_matches(['!', '?']);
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
        public: !header.is_private || header.is_implicit_hook,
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

fn leading_indent(raw_line: &str) -> usize {
    raw_line.len() - raw_line.trim_start().len()
}

fn update_pending_hook(raw_line: &str, trimmed: &str, pending_hook: &mut bool) {
    if trimmed.starts_with("@[") {
        *pending_hook |= has_implicit_attr(trimmed);
    } else if !raw_line.starts_with(char::is_whitespace) || is_scope_reset_line(trimmed) {
        *pending_hook = false;
    }
}

fn process_lean_source_line(
    raw_line: &str,
    trimmed: &str,
    line_no: usize,
    file: &mut SourceFile,
    strings: &mut Strings,
    current_def: &mut Option<(usize, usize)>,
    pending_hook: &mut bool,
) {
    if trimmed.is_empty() {
        return;
    }
    if let Some(mod_name) = parse_lean_import(trimmed) {
        strings.modules.push(mod_name.to_string());
        return;
    }
    let indent = leading_indent(raw_line);
    if let Some(mut header) = parse_decl_header(trimmed) {
        header.is_implicit_hook |= std::mem::take(pending_hook);
        let mut prev_idx = current_def.map(|(i, _)| i);
        push_lean_decl(file, header, line_no, trimmed, &mut prev_idx);
        *current_def = prev_idx.map(|i| (i, indent));
        return;
    }
    update_pending_hook(raw_line, trimmed, pending_hook);
    if current_def.is_some_and(|(_, def_indent)| indent <= def_indent)
        && is_scope_reset_line(trimmed)
    {
        *current_def = None;
    }
    let cur_idx = current_def.map(|(i, _)| i);
    extract_ident_refs(trimmed, cur_idx, None, &mut file.references);
    if let Some(cur) = cur_idx {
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
    let mut current_def: Option<(usize, usize)> = None;
    let mut pending_hook = false;

    for (idx, raw_line) in source.lines().enumerate() {
        let code = strip_lean_comments_and_strings(raw_line, &mut depth);
        process_lean_source_line(
            raw_line,
            code.trim(),
            idx + 1,
            &mut file,
            &mut strings,
            &mut current_def,
            &mut pending_hook,
        );
    }
    Some((file, strings))
}

fn owning_pkg_index(path: &Path, ws: &LeanWorkspace) -> Option<usize> {
    ws.packages
        .iter()
        .enumerate()
        .filter(|(_, pkg)| path.starts_with(&pkg.dir))
        .max_by_key(|(_, pkg)| pkg.dir.components().count())
        .map(|(idx, _)| idx)
}

fn logical_module_for(path: &Path, root: &Path, pkg: Option<&LeanPackage>) -> String {
    if let Some(p) = pkg {
        let src_dirs = p.source_dirs();
        let best_base = src_dirs
            .iter()
            .filter(|d| path.starts_with(d))
            .max_by_key(|d| d.components().count())
            .map(PathBuf::as_path)
            .unwrap_or(&p.dir);
        let rel = path.strip_prefix(best_base).unwrap_or(path);
        return module_name_of(rel);
    }
    let rel = path.strip_prefix(root).unwrap_or(path);
    module_name_of(rel)
}

fn extra_dsl_exe_roots(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let t = line.trim();
            let after = t.strip_prefix("root")?.trim_start().strip_prefix(":=")?;
            let tok = after.trim_start().trim_start_matches('`');
            let name = tok
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | '}' | ')'))
                .next()
                .unwrap_or("");
            (!name.is_empty()).then(|| name.to_string())
        })
        .collect()
}

fn extra_exe_roots(pkg: &LeanPackage) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(&pkg.manifest_path) else {
        return Vec::new();
    };
    if !pkg.is_toml {
        return extra_dsl_exe_roots(&text);
    }
    let Ok(val) = toml::from_str::<toml::Value>(&text) else {
        return Vec::new();
    };
    val.get("lean_exe")
        .and_then(toml::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    t.get("root")
                        .or_else(|| t.get("name"))
                        .and_then(toml::Value::as_str)
                })
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn declared_roots_for(pkg: Option<&LeanPackage>) -> (bool, HashSet<String>, Vec<String>) {
    let mut exact = HashSet::new();
    let mut glob_candidates = Vec::new();
    exact.insert("Main".to_string());
    let Some(p) = pkg else {
        return (false, exact, glob_candidates);
    };
    let exe_roots = extra_exe_roots(p);
    let has_targets = !p.lean_libs.is_empty() || !exe_roots.is_empty();
    for lib in &p.lean_libs {
        if lib.roots.is_empty() {
            exact.insert(lib.name.clone());
            glob_candidates.push(lib.name.clone());
        } else {
            for r in &lib.roots {
                exact.insert(r.clone());
                glob_candidates.push(r.clone());
            }
        }
    }
    exact.extend(exe_roots);
    (has_targets, exact, glob_candidates)
}

fn find_group_roots(
    group_indices: &[usize],
    logical_mods: &[String],
    pkg: Option<&LeanPackage>,
) -> Vec<usize> {
    if group_indices.len() <= 1 {
        return group_indices.to_vec();
    }
    let (has_libs, declared, glob_candidates) = declared_roots_for(pkg);
    let min_dots = group_indices
        .iter()
        .map(|&i| logical_mods[i].matches('.').count())
        .min()
        .unwrap_or(0);
    let present: HashSet<&str> = group_indices
        .iter()
        .map(|&i| logical_mods[i].as_str())
        .collect();
    let glob_prefixes: Vec<String> = glob_candidates
        .iter()
        .filter(|name| !present.contains(name.as_str()))
        .map(|name| format!("{name}."))
        .collect();
    group_indices
        .iter()
        .copied()
        .filter(|&i| {
            let m = &logical_mods[i];
            declared.contains(m)
                || (!has_libs && m.matches('.').count() == min_dots)
                || glob_prefixes.iter().any(|p| m.starts_with(p))
        })
        .collect()
}

fn enqueue_imported_files(
    imports: &[String],
    mod_to_indices: &HashMap<&str, Vec<usize>>,
    reachable: &mut HashSet<usize>,
    queue: &mut VecDeque<usize>,
) {
    for imp in imports {
        let Some(targets) = mod_to_indices.get(imp.as_str()) else {
            continue;
        };
        for &t in targets {
            if reachable.insert(t) {
                queue.push_back(t);
            }
        }
    }
}

fn reachable_in_group(
    group_indices: &[usize],
    logical_mods: &[String],
    strings: &[Strings],
    pkg: Option<&LeanPackage>,
) -> HashSet<usize> {
    let mut mod_to_indices: HashMap<&str, Vec<usize>> = HashMap::new();
    for &idx in group_indices {
        mod_to_indices
            .entry(logical_mods[idx].as_str())
            .or_default()
            .push(idx);
    }
    let mut reachable = HashSet::new();
    let mut queue = VecDeque::new();
    for root_idx in find_group_roots(group_indices, logical_mods, pkg) {
        if reachable.insert(root_idx) {
            queue.push_back(root_idx);
        }
    }
    while let Some(cur) = queue.pop_front() {
        enqueue_imported_files(
            &strings[cur].modules,
            &mod_to_indices,
            &mut reachable,
            &mut queue,
        );
    }
    reachable
}

fn export_public_decls(file: &mut SourceFile) {
    let names = file
        .definitions
        .iter()
        .filter(|d| d.public)
        .map(|d| Target::Name(d.name.clone()));
    file.exports.extend(names);
}

fn judge_lean(root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
    let ws = LeanWorkspace::discover(root);
    let pkg_ids: Vec<Option<usize>> = files
        .iter()
        .map(|f| owning_pkg_index(&f.path, &ws))
        .collect();
    let logical_mods: Vec<String> = files
        .iter()
        .zip(&pkg_ids)
        .map(|(f, pid)| logical_module_for(&f.path, root, pid.map(|i| &ws.packages[i])))
        .collect();

    let groups: BTreeSet<Option<usize>> = pkg_ids.iter().copied().collect();
    for group in groups {
        let indices: Vec<usize> = pkg_ids
            .iter()
            .enumerate()
            .filter_map(|(i, &pid)| (pid == group).then_some(i))
            .collect();
        let pkg = group.map(|i| &ws.packages[i]);
        for idx in reachable_in_group(&indices, &logical_mods, strings, pkg) {
            export_public_decls(&mut files[idx]);
        }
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
             private lemma h₁ : True := trivial\n\
             private def myId.{u} {α : Type u} (a : α) : α := a\n\
             private lemma usedByInst : Nat := 42\n\
             private lemma unusedHelper : True := trivial\n\
             instance : Inhabited Nat := ⟨usedByInst⟩\n\
             theorem mainExport : True := by\n\
               have _ := h₁\n\
               have _ := myId 0\n\
               exact usedHelper\n",
        )
        .expect("lean");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        assert!(
            dead_names.contains(&"unusedHelper"),
            "unreferenced private lemma must be flagged dead: {dead_names:?}"
        );
        for live in ["usedHelper", "h₁", "myId", "usedByInst", "mainExport"] {
            assert!(
                !dead_names.contains(&live),
                "live declaration `{live}` must not be flagged dead: {dead_names:?}"
            );
        }
    }

    #[test]
    fn f_lean_12_orphan_modules_including_lib_subdir_and_top_level_flagged_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("Proofs")).expect("mkdir");
        std::fs::create_dir_all(dir.path().join("Sub")).expect("mkdir");
        std::fs::create_dir_all(dir.path().join("Data")).expect("mkdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("Proofs.lean"),
            "import Mathlib.Data.Basic\n\
             theorem rootThm : True := trivial\n",
        )
        .expect("root");
        std::fs::write(
            dir.path().join("Proofs/Orphan.lean"),
            "theorem libSubOrphan : True := trivial\n",
        )
        .expect("lib orphan");
        std::fs::write(
            dir.path().join("Orphan.lean"),
            "theorem topOrphan : True := trivial\n",
        )
        .expect("top orphan");
        std::fs::write(
            dir.path().join("Sub/A.lean"),
            "import Sub.B\ntheorem orphanA : True := trivial\n",
        )
        .expect("orphan a");
        std::fs::write(
            dir.path().join("Sub/B.lean"),
            "theorem orphanB : True := trivial\n",
        )
        .expect("orphan b");
        std::fs::write(
            dir.path().join("Data/Basic.lean"),
            "theorem suffixOrphan : True := trivial\n",
        )
        .expect("suffix orphan");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        for dead in [
            "libSubOrphan",
            "topOrphan",
            "orphanA",
            "orphanB",
            "suffixOrphan",
        ] {
            assert!(
                dead_names.contains(&dead),
                "orphan `{dead}` must be flagged dead: {dead_names:?}"
            );
        }
        assert!(
            !dead_names.contains(&"rootThm"),
            "root exported theorem must NEVER be flagged dead: {dead_names:?}"
        );
    }

    #[test]
    fn f_lean_12_srcdir_and_embedded_contracts_lean_roots_never_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\nsrcDir = \"src\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("src/Proofs.lean"),
            "theorem srcRootThm : True := trivial\n",
        )
        .expect("root");
        std::fs::write(
            dir.path().join("src/Orphan.lean"),
            "theorem srcOrphanThm : True := trivial\n",
        )
        .expect("orphan");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        assert!(!dead_names.contains(&"srcRootThm"));
        assert!(dead_names.contains(&"srcOrphanThm"));
    }
}
