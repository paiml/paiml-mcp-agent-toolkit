// CB-2133: Test Fixture Memory Hygiene scanner.
// Included from check_dev_ram_hygiene.rs — do NOT add inner `#!` attributes here.

const CB2133_ALLOW_MARKER: &str = "// cb-2133-allow:";

/// CB-2133: Test Fixture Memory Hygiene.
///
/// Emits `CheckStatus::Fail` when any single `#[test]` allocates an extreme
/// fixture (`vec![...; >= 16_000_000]` or prod-scale model config
/// `vocab_size >= 10_000` + `hidden_dim >= 1024`) without an explicit
/// `// cb-2133-allow: <reason>` justification. Emits `CheckStatus::Warn` for
/// moderate repeated fixtures (`>= 3` tests/file at `>= 1_000_000`, uncached
/// corpus/model builders without `LazyLock`/`OnceLock`, or `read_dir` on a
/// repo parent outside `tempfile::tempdir()`), and for a standalone `.rs` file
/// that cannot be read or parsed, which is not an allocation finding.
pub(crate) fn check_dev_ram_fixture_hygiene(project_path: &Path) -> ComplianceCheck {
    let manifest_path = project_path.join("Cargo.toml");
    if !manifest_path.is_file() {
        return skip_check(CB2133_NAME, "No Cargo.toml found (not a Rust project)");
    }
    let table = match read_cargo_manifest_table(&manifest_path, CB2133_NAME) {
        Ok(t) => t,
        Err(check) => return check,
    };
    let scan_roots = collect_fixture_scan_roots(project_path, &table);
    let mut rs_files = Vec::new();
    for root in &scan_roots {
        collect_rs_files(root, &mut rs_files);
    }
    rs_files.sort();
    rs_files.dedup();

    let mut hard_failures = Vec::new();
    let mut warnings = Vec::new();
    for path in &rs_files {
        scan_file_for_fixture_hygiene(project_path, path, &mut hard_failures, &mut warnings);
    }

    build_fixture_hygiene_result(rs_files.len(), &hard_failures, &warnings)
}

fn build_fixture_hygiene_result(
    file_count: usize,
    hard_failures: &[String],
    warnings: &[String],
) -> ComplianceCheck {
    if !hard_failures.is_empty() {
        let mut details = hard_failures.join("; ");
        if !warnings.is_empty() {
            details.push_str(&format!("; warnings: {}", warnings.join("; ")));
        }
        return fail_check(
            CB2133_NAME,
            format!(
                "{} extreme test allocation failure(s): {details}\n\nRemediation: shrink \
                 synthetic test model dimensions (e.g., vocab_size <= 256, hidden_dim <= 64), \
                 share read-only fixtures via `std::sync::LazyLock`, or document \
                 `// cb-2133-allow: <reason>` on the test.",
                hard_failures.len()
            ),
        );
    }
    if !warnings.is_empty() {
        return ComplianceCheck {
            name: CB2133_NAME.to_string(),
            status: CheckStatus::Warn,
            message: format!(
                "{} test memory hygiene finding(s): {}\n\nRemediation: share read-only test \
                 fixtures via `std::sync::LazyLock`/`OnceLock` and confine filesystem scans to \
                 `tempfile::tempdir()`.",
                warnings.len(),
                warnings.join("; ")
            ),
            severity: Severity::Warning,
        };
    }
    pass_check(
        CB2133_NAME,
        format!(
            "Scanned {file_count} Rust source/test file(s): no extreme single-test allocations, \
             repeated uncached heavy fixtures, or unbounded parent-dir scans"
        ),
    )
}

fn read_cargo_manifest_table(
    manifest_path: &Path,
    check_name: &str,
) -> Result<toml::Table, ComplianceCheck> {
    let raw = fs::read_to_string(manifest_path)
        .map_err(|e| fail_check(check_name, format!("Failed to read Cargo.toml: {e}")))?;
    raw.parse::<toml::Table>()
        .map_err(|e| fail_check(check_name, format!("Failed to parse Cargo.toml: {e}")))
}

fn collect_fixture_scan_roots(project_path: &Path, table: &toml::Table) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for sub in ["src", "tests"] {
        let dir = project_path.join(sub);
        if dir.is_dir() {
            roots.push(dir);
        }
    }
    for member in resolve_workspace_members(project_path, table) {
        for sub in ["src", "tests"] {
            let dir = member.join(sub);
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    roots
}

fn should_skip_rs_entry(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "vendor" | "node_modules" | "fixtures")
}

fn visit_rs_dir_entry(entry: fs::DirEntry, out: &mut Vec<PathBuf>) {
    let Ok(file_type) = entry.file_type() else {
        return;
    };
    if file_type.is_symlink() {
        return;
    }
    let path = entry.path();
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    if should_skip_rs_entry(name) {
        return;
    }
    if file_type.is_dir() {
        collect_rs_files(&path, out);
    } else if file_type.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
        out.push(path);
    }
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        visit_rs_dir_entry(entry, out);
    }
}

const FIXTURE_PREFILTER_TOKENS: &[&str] = &[
    "vec![",
    "vec!(",
    "proptest!",
    "read_dir",
    "vocab_size",
    "n_vocab",
    "ContractIndex::",
    "CrossProjectIndex::",
    "ModelConfig",
    "test_index(",
];

fn step_repeat_byte(b: u8, depth: &mut usize) -> bool {
    match b {
        b'[' => *depth += 1,
        b']' => *depth = depth.saturating_sub(1),
        _ => return b == b';' && *depth > 0,
    }
    false
}

/// True when a `;` sits inside `[...]` at any depth, ignoring comments and
/// string/char literals.
fn has_array_repeat_hint(content: &str) -> bool {
    let bytes = content.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_rust_non_code(bytes, i) {
            i = next;
            continue;
        }
        if step_repeat_byte(bytes[i], &mut depth) {
            return true;
        }
        i += 1;
    }
    false
}

fn passes_fixture_prefilter(content: &str) -> bool {
    FIXTURE_PREFILTER_TOKENS
        .iter()
        .any(|tok| content.contains(tok))
        || has_array_repeat_hint(content)
}

fn is_integration_test_path(project_path: &Path, file_path: &Path) -> bool {
    let rel = file_path.strip_prefix(project_path).unwrap_or(file_path);
    rel.components().any(|c| c.as_os_str() == "tests")
        || file_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                n == "tests.rs" || n.ends_with("_tests.rs") || n.starts_with("tests_")
            })
}

fn src_includes_filename(src: &str, file_name: &str) -> bool {
    if !src.contains("include!(") {
        return false;
    }
    let quoted = format!("\"{file_name}\"");
    let slashed = format!("/{file_name}\"");
    src.contains(&quoted) || src.contains(&slashed)
}

fn dir_includes_filename(dir: &Path, file_name: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let p = entry.path();
        p.is_file()
            && p.extension().and_then(|e| e.to_str()) == Some("rs")
            && fs::read_to_string(&p).is_ok_and(|src| src_includes_filename(&src, file_name))
    })
}

fn is_included_fragment(file_path: &Path) -> bool {
    let Some(file_name) = file_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let mut cur = file_path.parent();
    for _ in 0..4 {
        let Some(dir) = cur else {
            break;
        };
        if dir_includes_filename(dir, file_name) {
            return true;
        }
        cur = dir.parent();
    }
    false
}

fn read_and_parse_fixture_file(file_path: &Path) -> Result<Option<(String, syn::File)>, String> {
    let content =
        fs::read_to_string(file_path).map_err(|err| format!("failed to read file ({err})"))?;
    if !passes_fixture_prefilter(&content) {
        return Ok(None);
    }
    match syn::parse_file(&content) {
        Ok(ast) => Ok(Some((content, ast))),
        Err(_) if is_included_fragment(file_path) => Ok(None),
        Err(err) => Err(format!("failed to parse Rust AST ({err})")),
    }
}

fn scan_file_for_fixture_hygiene(
    project_path: &Path,
    file_path: &Path,
    hard_failures: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let rel = file_path
        .strip_prefix(project_path)
        .unwrap_or(file_path)
        .display()
        .to_string();
    let (content, ast) = match read_and_parse_fixture_file(file_path) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => return,
        Err(reason) => {
            warnings.push(format!("{rel}: {reason}"));
            return;
        }
    };
    let in_test_file =
        is_integration_test_path(project_path, file_path) || has_cfg_test_attr(&ast.attrs);
    let cached_builders = collect_cached_builders(&ast);

    let mut summary = FileFixtureSummary::default();
    let empty_env = HashMap::new();
    walk_items_for_fixtures(&ast.items, &content, in_test_file, &empty_env, &mut summary);
    append_file_fixture_findings(&rel, &cached_builders, &summary, hard_failures, warnings);
}

fn format_test_fn_count(tests: usize, helpers: usize) -> String {
    if helpers == 0 {
        format!("{tests} separate #[test] functions")
    } else {
        let total = tests + helpers;
        format!("{total} test/helper functions ({tests} #[test], {helpers} helper)")
    }
}

fn append_file_fixture_findings(
    rel: &str,
    cached_builders: &HashSet<&'static str>,
    summary: &FileFixtureSummary,
    hard_failures: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    for (fn_name, reason) in &summary.extreme_tests {
        hard_failures.push(format!("{rel}::{fn_name}: {reason}"));
    }
    let total_large = summary.large_vec_tests + summary.large_vec_helpers;
    if total_large >= MIN_REPEATED_HEAVY_TESTS {
        let label = format_test_fn_count(summary.large_vec_tests, summary.large_vec_helpers);
        warnings.push(format!(
            "{rel}: {label} allocate `vec![...; >= 1_000_000]` (share via LazyLock)"
        ));
    }
    for (&builder, &(tests, helpers)) in &summary.heavy_builder_counts {
        if !cached_builders.contains(builder) && tests + helpers >= MIN_REPEATED_HEAVY_TESTS {
            let label = format_test_fn_count(tests, helpers);
            warnings.push(format!(
                "{rel}: {label} construct uncached corpus/model fixtures ({builder}) without \
                 LazyLock/OnceLock"
            ));
        }
    }
    for fn_name in &summary.parent_read_dir_fns {
        warnings.push(format!(
            "{rel}::{fn_name}: calls `read_dir` on repo/workspace parent outside `tempfile::tempdir()`"
        ));
    }
}

#[derive(Default)]
struct FileFixtureSummary {
    extreme_tests: Vec<(String, String)>,
    large_vec_tests: usize,
    large_vec_helpers: usize,
    heavy_builder_counts: BTreeMap<&'static str, (usize, usize)>,
    parent_read_dir_fns: Vec<String>,
    fn_occurrences: HashMap<String, usize>,
}

fn item_int_binding(item: &syn::Item) -> Option<(String, &syn::Expr)> {
    match item {
        syn::Item::Const(c) => Some((c.ident.to_string(), &c.expr)),
        syn::Item::Static(s) => Some((s.ident.to_string(), &s.expr)),
        _ => None,
    }
}

fn collect_scope_int_bindings(
    items: &[syn::Item],
    parent_env: &HashMap<String, u64>,
) -> HashMap<String, u64> {
    let mut env = parent_env.clone();
    for item in items {
        if let Some((name, expr)) = item_int_binding(item) {
            if let Some(val) = eval_int_expr(expr, &env) {
                env.insert(name, val);
            }
        }
    }
    env
}

fn next_fn_occurrence(summary: &mut FileFixtureSummary, fn_name: &str) -> usize {
    let slot = summary
        .fn_occurrences
        .entry(fn_name.to_string())
        .or_insert(0);
    let idx = *slot;
    *slot += 1;
    idx
}

fn scan_block_for_fixtures(
    fn_name: &str,
    occurrence: usize,
    is_test_fn: bool,
    block: &syn::Block,
    content: &str,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let mut body_scan = FnBodyScanner::with_bindings(env);
    syn::visit::visit_block(&mut body_scan, block);

    record_test_allocations(
        content,
        fn_name,
        occurrence,
        is_test_fn,
        &body_scan,
        summary,
    );
    if body_scan.has_parent_read_dir && !body_scan.uses_tempdir {
        summary.parent_read_dir_fns.push(fn_name.to_string());
    }
}

fn walk_mod_item_for_fixtures(
    item_mod: &syn::ItemMod,
    content: &str,
    in_test_scope: bool,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let child_test_scope = in_test_scope || has_cfg_test_attr(&item_mod.attrs);
    if let Some((_, child_items)) = &item_mod.content {
        walk_items_for_fixtures(child_items, content, child_test_scope, env, summary);
    }
}

fn scan_fn_item_for_fixtures(
    item_fn: &syn::ItemFn,
    content: &str,
    in_test_scope: bool,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let fn_name = item_fn.sig.ident.to_string();
    let occurrence = next_fn_occurrence(summary, &fn_name);
    let is_test_fn = has_test_attr(&item_fn.attrs);
    let is_test_scope = in_test_scope || is_test_fn || has_cfg_test_attr(&item_fn.attrs);
    if !is_test_scope {
        return;
    }
    scan_block_for_fixtures(
        &fn_name,
        occurrence,
        is_test_fn,
        &item_fn.block,
        content,
        env,
        summary,
    );
}

fn collect_impl_int_bindings(
    items: &[syn::ImplItem],
    parent_env: &HashMap<String, u64>,
) -> HashMap<String, u64> {
    let mut env = parent_env.clone();
    for item in items {
        if let syn::ImplItem::Const(c) = item {
            if let Some(val) = eval_int_expr(&c.expr, &env) {
                env.insert(c.ident.to_string(), val);
            }
        }
    }
    env
}

fn walk_impl_item_for_fixtures(
    item_impl: &syn::ItemImpl,
    content: &str,
    in_test_scope: bool,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let impl_test_scope = in_test_scope || has_cfg_test_attr(&item_impl.attrs);
    let impl_env = collect_impl_int_bindings(&item_impl.items, env);
    for impl_item in &item_impl.items {
        let syn::ImplItem::Fn(method) = impl_item else {
            continue;
        };
        let fn_name = method.sig.ident.to_string();
        let occurrence = next_fn_occurrence(summary, &fn_name);
        let is_test_fn = has_test_attr(&method.attrs);
        if impl_test_scope || is_test_fn || has_cfg_test_attr(&method.attrs) {
            scan_block_for_fixtures(
                &fn_name,
                occurrence,
                is_test_fn,
                &method.block,
                content,
                &impl_env,
                summary,
            );
        }
    }
}

fn is_test_attr_tokens(trees: &[proc_macro2::TokenTree], idx: usize) -> bool {
    let Some(proc_macro2::TokenTree::Punct(p)) = trees.get(idx) else {
        return false;
    };
    if p.as_char() != '#' {
        return false;
    }
    let Some(proc_macro2::TokenTree::Group(g)) = trees.get(idx + 1) else {
        return false;
    };
    if g.delimiter() != proc_macro2::Delimiter::Bracket {
        return false;
    }
    g.stream()
        .into_iter()
        .filter_map(|tt| match tt {
            proc_macro2::TokenTree::Ident(id) => Some(id),
            _ => None,
        })
        .last()
        .is_some_and(|id| id == "test")
}

fn find_next_brace_group(trees: &[proc_macro2::TokenTree], start: usize) -> Option<usize> {
    (start..trees.len()).find(|&j| {
        matches!(
            &trees[j],
            proc_macro2::TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Brace
        )
    })
}

fn match_macro_fn_header(trees: &[proc_macro2::TokenTree], i: usize) -> Option<(String, usize)> {
    let proc_macro2::TokenTree::Ident(kw) = trees.get(i)? else {
        return None;
    };
    if kw != "fn" {
        return None;
    }
    let proc_macro2::TokenTree::Ident(fn_ident) = trees.get(i + 1)? else {
        return None;
    };
    let brace_idx = find_next_brace_group(trees, i + 2)?;
    Some((fn_ident.to_string(), brace_idx))
}

fn scan_macro_fn_body(
    fn_name: &str,
    brace_tree: &proc_macro2::TokenTree,
    in_scope: bool,
    is_test_fn: bool,
    content: &str,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let occurrence = next_fn_occurrence(summary, fn_name);
    if !in_scope {
        return;
    }
    let stream = proc_macro2::TokenStream::from(brace_tree.clone());
    if let Ok(block) = syn::parse2::<syn::Block>(stream) {
        scan_block_for_fixtures(fn_name, occurrence, is_test_fn, &block, content, env, summary);
    }
}

fn scan_macro_token_fns(
    tokens: &proc_macro2::TokenStream,
    content: &str,
    macro_test_scope: bool,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let trees: Vec<proc_macro2::TokenTree> = tokens.clone().into_iter().collect();
    let mut saw_test_attr = false;
    let mut i = 0;
    while i < trees.len() {
        if is_test_attr_tokens(&trees, i) {
            saw_test_attr = true;
            i += 2;
            continue;
        }
        if let Some((fn_name, brace_idx)) = match_macro_fn_header(&trees, i) {
            let in_scope = macro_test_scope || saw_test_attr;
            scan_macro_fn_body(
                &fn_name,
                &trees[brace_idx],
                in_scope,
                saw_test_attr,
                content,
                env,
                summary,
            );
            saw_test_attr = false;
            i = brace_idx + 1;
            continue;
        }
        i += 1;
    }
}

fn walk_macro_item_for_fixtures(
    item_macro: &syn::ItemMacro,
    content: &str,
    in_test_scope: bool,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let macro_test_scope = in_test_scope || has_cfg_test_attr(&item_macro.attrs);
    if let Ok(inner_file) = syn::parse2::<syn::File>(item_macro.mac.tokens.clone()) {
        walk_items_for_fixtures(&inner_file.items, content, macro_test_scope, env, summary);
        return;
    }
    scan_macro_token_fns(
        &item_macro.mac.tokens,
        content,
        macro_test_scope,
        env,
        summary,
    );
}

fn collect_trait_int_bindings(
    items: &[syn::TraitItem],
    parent_env: &HashMap<String, u64>,
) -> HashMap<String, u64> {
    let mut env = parent_env.clone();
    for item in items {
        if let syn::TraitItem::Const(c) = item {
            if let Some((_, expr)) = &c.default {
                if let Some(val) = eval_int_expr(expr, &env) {
                    env.insert(c.ident.to_string(), val);
                }
            }
        }
    }
    env
}

fn walk_trait_item_for_fixtures(
    item_trait: &syn::ItemTrait,
    content: &str,
    in_test_scope: bool,
    env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let trait_test_scope = in_test_scope || has_cfg_test_attr(&item_trait.attrs);
    let trait_env = collect_trait_int_bindings(&item_trait.items, env);
    for trait_item in &item_trait.items {
        let syn::TraitItem::Fn(method) = trait_item else {
            continue;
        };
        let Some(block) = &method.default else {
            continue;
        };
        let fn_name = method.sig.ident.to_string();
        let occurrence = next_fn_occurrence(summary, &fn_name);
        let is_test_fn = has_test_attr(&method.attrs);
        if trait_test_scope || is_test_fn || has_cfg_test_attr(&method.attrs) {
            scan_block_for_fixtures(
                &fn_name, occurrence, is_test_fn, block, content, &trait_env, summary,
            );
        }
    }
}

fn walk_container_item_for_fixtures(
    item: &syn::Item,
    content: &str,
    in_test_scope: bool,
    scope_env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) -> bool {
    if let syn::Item::Mod(item_mod) = item {
        walk_mod_item_for_fixtures(item_mod, content, in_test_scope, scope_env, summary);
        return true;
    }
    if let syn::Item::Impl(item_impl) = item {
        walk_impl_item_for_fixtures(item_impl, content, in_test_scope, scope_env, summary);
        return true;
    }
    if let syn::Item::Trait(item_trait) = item {
        walk_trait_item_for_fixtures(item_trait, content, in_test_scope, scope_env, summary);
        return true;
    }
    false
}

fn walk_single_item_for_fixtures(
    item: &syn::Item,
    content: &str,
    in_test_scope: bool,
    scope_env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    if walk_container_item_for_fixtures(item, content, in_test_scope, scope_env, summary) {
        return;
    }
    if let syn::Item::Fn(item_fn) = item {
        scan_fn_item_for_fixtures(item_fn, content, in_test_scope, scope_env, summary);
    } else if let syn::Item::Macro(item_macro) = item {
        walk_macro_item_for_fixtures(item_macro, content, in_test_scope, scope_env, summary);
    }
}

fn walk_items_for_fixtures(
    items: &[syn::Item],
    content: &str,
    in_test_scope: bool,
    parent_env: &HashMap<String, u64>,
    summary: &mut FileFixtureSummary,
) {
    let scope_env = collect_scope_int_bindings(items, parent_env);
    for item in items {
        walk_single_item_for_fixtures(item, content, in_test_scope, &scope_env, summary);
    }
}

fn record_extreme_finding(
    fn_name: &str,
    body_scan: &FnBodyScanner,
    summary: &mut FileFixtureSummary,
) {
    if body_scan.max_vec_elements >= EXTREME_SINGLE_TEST_VEC_ELEMENTS {
        summary.extreme_tests.push((
            fn_name.to_string(),
            format!(
                "allocates `vec![...; {}]` (>= {EXTREME_SINGLE_TEST_VEC_ELEMENTS} elements) \
                 without `{CB2133_ALLOW_MARKER}`",
                body_scan.max_vec_elements
            ),
        ));
    } else if body_scan.has_prod_model_config() {
        summary.extreme_tests.push((
            fn_name.to_string(),
            format!(
                "constructs prod-scale synthetic model config (vocab_size >= \
                 {PROD_SCALE_VOCAB_SIZE}, hidden_dim >= {PROD_SCALE_HIDDEN_DIM}) without \
                 `{CB2133_ALLOW_MARKER}`"
            ),
        ));
    }
}

fn bump_test_or_helper(is_test_fn: bool, tests: &mut usize, helpers: &mut usize) {
    if is_test_fn {
        *tests += 1;
    } else {
        *helpers += 1;
    }
}

fn record_test_allocations(
    content: &str,
    fn_name: &str,
    occurrence: usize,
    is_test_fn: bool,
    body_scan: &FnBodyScanner,
    summary: &mut FileFixtureSummary,
) {
    let allowed = fn_has_cb2133_allow(content, fn_name, occurrence);
    if !allowed {
        record_extreme_finding(fn_name, body_scan, summary);
        if body_scan.max_vec_elements >= MIN_LARGE_VEC_ELEMENTS {
            bump_test_or_helper(
                is_test_fn,
                &mut summary.large_vec_tests,
                &mut summary.large_vec_helpers,
            );
        }
    }
    if !body_scan.uses_tempdir {
        for &builder in &body_scan.heavy_builders {
            let (tests, helpers) = summary.heavy_builder_counts.entry(builder).or_default();
            bump_test_or_helper(is_test_fn, tests, helpers);
        }
    }
}

fn skip_line_comment(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn skip_block_comment(bytes: &[u8], mut i: usize) -> usize {
    let mut depth = 1usize;
    i += 2;
    while i + 1 < bytes.len() && depth > 0 {
        if bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    i
}

fn skip_quoted_string(bytes: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            return i + 1;
        }
        i += 1;
    }
    i
}

fn raw_string_closes_at(bytes: &[u8], i: usize, hashes: usize) -> bool {
    let end = i + 1 + hashes;
    bytes[i] == b'"' && end <= bytes.len() && bytes[i + 1..end].iter().all(|&b| b == b'#')
}

fn try_skip_raw_string(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'r') {
        return None;
    }
    let mut i = start + 1;
    while bytes.get(i) == Some(&b'#') {
        i += 1;
    }
    let hashes = i - (start + 1);
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    let body_start = i + 1;
    let close = (body_start..bytes.len()).find(|&pos| raw_string_closes_at(bytes, pos, hashes));
    Some(close.map_or(bytes.len(), |pos| pos + 1 + hashes))
}

fn try_skip_escaped_char(bytes: &[u8], start: usize) -> Option<usize> {
    let limit = (start + 10).min(bytes.len());
    (start + 3..limit)
        .find(|&i| bytes[i] == b'\'')
        .map(|i| i + 1)
}

fn try_skip_char_literal(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'\'') {
        return None;
    }
    if bytes.get(start + 1) == Some(&b'\\') {
        return try_skip_escaped_char(bytes, start);
    }
    let ch = std::str::from_utf8(bytes.get(start + 1..)?)
        .ok()?
        .chars()
        .next()?;
    let close = start + 1 + ch.len_utf8();
    (bytes.get(close) == Some(&b'\'')).then_some(close + 1)
}

fn skip_rust_non_code(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'/') {
        return Some(skip_line_comment(bytes, i));
    }
    if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'*') {
        return Some(skip_block_comment(bytes, i));
    }
    if bytes.get(i) == Some(&b'"') {
        return Some(skip_quoted_string(bytes, i));
    }
    if let Some(next) = try_skip_raw_string(bytes, i) {
        return Some(next);
    }
    try_skip_char_literal(bytes, i)
}

fn find_matching_body_end(bytes: &[u8], open_brace: usize) -> usize {
    let mut depth = 0i32;
    let mut i = open_brace;
    while i < bytes.len() {
        if let Some(next) = skip_rust_non_code(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'{' {
            depth += 1;
        } else if bytes[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    bytes.len()
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn read_fn_decl_name(bytes: &[u8], fn_pos: usize) -> Option<(&str, usize)> {
    if fn_pos > 0 && is_ident_byte(bytes[fn_pos - 1]) {
        return None;
    }
    if bytes.get(fn_pos..fn_pos + 2) != Some(b"fn") {
        return None;
    }
    let mut i = fn_pos + 2;
    if !bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        return None;
    }
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    let name_start = i;
    while bytes.get(i).is_some_and(|&b| is_ident_byte(b)) {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let name = std::str::from_utf8(&bytes[name_start..i]).ok()?;
    Some((name, i))
}

enum SigBraceStep {
    OpenBrace,
    NoBody,
    Continue,
}

fn update_sig_delim_depth(b: u8, depth: &mut usize) {
    if b == b'(' || b == b'[' {
        *depth += 1;
    } else if b == b')' || b == b']' {
        *depth = depth.saturating_sub(1);
    }
}

fn step_fn_sig_byte(b: u8, depth: &mut usize) -> SigBraceStep {
    update_sig_delim_depth(b, depth);
    if *depth != 0 {
        return SigBraceStep::Continue;
    }
    if b == b'{' {
        return SigBraceStep::OpenBrace;
    }
    if b == b';' {
        return SigBraceStep::NoBody;
    }
    SigBraceStep::Continue
}

fn find_fn_body_open_brace(bytes: &[u8], mut i: usize) -> Option<usize> {
    let mut depth = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_rust_non_code(bytes, i) {
            i = next;
            continue;
        }
        match step_fn_sig_byte(bytes[i], &mut depth) {
            SigBraceStep::OpenBrace => return Some(i),
            SigBraceStep::NoBody => return None,
            SigBraceStep::Continue => i += 1,
        }
    }
    None
}

fn try_read_fn_span_at(bytes: &[u8], i: usize) -> Option<(&str, usize)> {
    let (name, after_name) = read_fn_decl_name(bytes, i)?;
    let open_brace = find_fn_body_open_brace(bytes, after_name)?;
    let body_end = find_matching_body_end(bytes, open_brace);
    Some((name, body_end))
}

enum FnSpanStep {
    Found(usize, usize),
    Advance(usize),
}

fn try_skip_macro_rules_def(bytes: &[u8], i: usize) -> Option<usize> {
    const KW: &[u8] = b"macro_rules!";
    if i > 0 && is_ident_byte(bytes[i - 1]) {
        return None;
    }
    if bytes.get(i..i + KW.len()) != Some(KW) {
        return None;
    }
    let open = find_fn_body_open_brace(bytes, i + KW.len())?;
    Some(find_matching_body_end(bytes, open))
}

fn step_fn_span_scan(
    bytes: &[u8],
    i: usize,
    fn_name: &str,
    occurrence: usize,
    seen: &mut usize,
) -> FnSpanStep {
    if let Some(next) = skip_rust_non_code(bytes, i) {
        return FnSpanStep::Advance(next);
    }
    if let Some(next) = try_skip_macro_rules_def(bytes, i) {
        return FnSpanStep::Advance(next);
    }
    let Some((name, body_end)) = try_read_fn_span_at(bytes, i) else {
        return FnSpanStep::Advance(i + 1);
    };
    if name == fn_name && *seen == occurrence {
        return FnSpanStep::Found(i, body_end);
    }
    if name == fn_name {
        *seen += 1;
    }
    FnSpanStep::Advance(body_end)
}

fn find_nth_fn_span(content: &str, fn_name: &str, occurrence: usize) -> Option<(usize, usize)> {
    let bytes = content.as_bytes();
    let mut seen = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match step_fn_span_scan(bytes, i, fn_name, occurrence, &mut seen) {
            FnSpanStep::Found(start, end) => return Some((start, end)),
            FnSpanStep::Advance(next) => i = next,
        }
    }
    None
}

fn fn_has_cb2133_allow(content: &str, fn_name: &str, occurrence: usize) -> bool {
    let Some((fn_start, body_end)) = find_nth_fn_span(content, fn_name, occurrence) else {
        return false;
    };
    if content[fn_start..body_end].contains(CB2133_ALLOW_MARKER) {
        return true;
    }
    let fn_line_idx = content[..fn_start].bytes().filter(|&b| b == b'\n').count();
    let lines: Vec<&str> = content.lines().collect();
    lines_above_have_allow(&lines, fn_line_idx)
}

fn lines_above_have_allow(lines: &[&str], fn_idx: usize) -> bool {
    let start = fn_idx.saturating_sub(8);
    for i in (start..fn_idx).rev() {
        let trimmed = lines[i].trim();
        if trimmed.contains(CB2133_ALLOW_MARKER) {
            return true;
        }
        if trimmed.ends_with('}') || trimmed.ends_with(';') {
            break;
        }
    }
    false
}
