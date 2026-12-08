// CB-2133 AST visitors & size-expression helpers.
// Included from check_dev_ram_hygiene.rs — do NOT add inner `#!` attributes here.

const MIN_LARGE_VEC_ELEMENTS: u64 = 1_000_000;
const EXTREME_SINGLE_TEST_VEC_ELEMENTS: u64 = 16_000_000;
const PROD_SCALE_VOCAB_SIZE: u64 = 10_000;
const PROD_SCALE_HIDDEN_DIM: u64 = 1024;
const MIN_REPEATED_HEAVY_TESTS: usize = 3;

fn has_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "test")
    })
}

fn consume_cfg_predicate_tail(meta: syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
    if meta.input.peek(syn::Token![=]) {
        let _ = meta.value()?.parse::<syn::Expr>()?;
    } else if meta.input.peek(syn::token::Paren) {
        let _content;
        syn::parenthesized!(_content in meta.input);
    }
    Ok(())
}

fn cfg_predicate_is_test(meta: syn::meta::ParseNestedMeta<'_>) -> syn::Result<bool> {
    if meta.path.is_ident("test")
        && !meta.input.peek(syn::Token![=])
        && !meta.input.peek(syn::token::Paren)
    {
        return Ok(true);
    }
    if meta.path.is_ident("all") || meta.path.is_ident("any") {
        let mut found = false;
        meta.parse_nested_meta(|nested| {
            if cfg_predicate_is_test(nested)? {
                found = true;
            }
            Ok(())
        })?;
        return Ok(found);
    }
    consume_cfg_predicate_tail(meta)?;
    Ok(false)
}

fn attr_is_cfg_test(attr: &syn::Attribute) -> bool {
    if !attr.path().is_ident("cfg") {
        return false;
    }
    let mut found = false;
    let _ = attr.parse_nested_meta(|meta| {
        if cfg_predicate_is_test(meta)? {
            found = true;
        }
        Ok(())
    });
    found
}

fn has_cfg_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(attr_is_cfg_test)
}

fn is_once_cache_ident(ident: &syn::Ident) -> bool {
    matches!(
        ident.to_string().as_str(),
        "LazyLock" | "OnceLock" | "OnceCell"
    )
}

fn heavy_builder_type_name(ident: &syn::Ident) -> Option<&'static str> {
    match ident.to_string().as_str() {
        "ContractIndex" => Some("ContractIndex"),
        "CrossProjectIndex" => Some("CrossProjectIndex"),
        "Decoder" => Some("Decoder"),
        "Encoder" => Some("Encoder"),
        _ => None,
    }
}

fn collect_cached_builders(ast: &syn::File) -> HashSet<&'static str> {
    let mut visitor = CachedBuildersDetector {
        found: HashSet::new(),
    };
    syn::visit::visit_file(&mut visitor, ast);
    visitor.found
}

struct HeavyBuilderTypeDetector<'a> {
    found: &'a mut HashSet<&'static str>,
}

impl<'ast> syn::visit::Visit<'ast> for HeavyBuilderTypeDetector<'_> {
    fn visit_ident(&mut self, ident: &'ast syn::Ident) {
        if let Some(kind) = heavy_builder_type_name(ident) {
            self.found.insert(kind);
        }
    }
}

struct HeavyBuilderCallDetector<'a> {
    found: &'a mut HashSet<&'static str>,
}

impl<'ast> syn::visit::Visit<'ast> for HeavyBuilderCallDetector<'_> {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Some((prev, last)) = call_path_tail(call) {
            if let Some(kind) = heavy_fixture_builder_kind(prev.as_deref(), last.as_deref(), call) {
                self.found.insert(kind);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

struct CachedBuildersDetector {
    found: HashSet<&'static str>,
}

impl<'ast> syn::visit::Visit<'ast> for CachedBuildersDetector {
    fn visit_type_path(&mut self, tp: &'ast syn::TypePath) {
        for seg in &tp.path.segments {
            if is_once_cache_ident(&seg.ident) {
                let mut detector = HeavyBuilderTypeDetector {
                    found: &mut self.found,
                };
                syn::visit::visit_path_arguments(&mut detector, &seg.arguments);
            }
        }
        syn::visit::visit_type_path(self, tp);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(ep) = call.func.as_ref() {
            if ep
                .path
                .segments
                .iter()
                .any(|s| is_once_cache_ident(&s.ident))
            {
                let mut detector = HeavyBuilderCallDetector {
                    found: &mut self.found,
                };
                for arg in &call.args {
                    syn::visit::visit_expr(&mut detector, arg);
                }
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(
            call.method.to_string().as_str(),
            "get_or_init" | "get_or_try_init"
        ) {
            let mut detector = HeavyBuilderCallDetector {
                found: &mut self.found,
            };
            for arg in &call.args {
                syn::visit::visit_expr(&mut detector, arg);
            }
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

#[derive(Default)]
struct FnBodyScanner {
    max_vec_elements: u64,
    heavy_builders: HashSet<&'static str>,
    has_parent_read_dir: bool,
    uses_tempdir: bool,
    has_prod_vocab: bool,
    has_prod_hidden: bool,
    parent_bindings: Vec<String>,
    int_bindings: HashMap<String, u64>,
}

impl FnBodyScanner {
    fn with_bindings(env: &HashMap<String, u64>) -> Self {
        Self {
            int_bindings: env.clone(),
            ..Self::default()
        }
    }

    fn has_prod_model_config(&self) -> bool {
        self.has_prod_vocab && self.has_prod_hidden
    }

    fn record_model_field(&mut self, field_name: &str, expr: &syn::Expr) {
        let Some(val) = eval_int_expr(expr, &self.int_bindings) else {
            return;
        };
        if matches!(field_name, "vocab_size" | "n_vocab") && val >= PROD_SCALE_VOCAB_SIZE {
            self.has_prod_vocab = true;
        }
        if matches!(
            field_name,
            "hidden_dim" | "hidden_size" | "n_embd" | "d_model"
        ) && val >= PROD_SCALE_HIDDEN_DIM
        {
            self.has_prod_hidden = true;
        }
    }
}

impl<'ast> syn::visit::Visit<'ast> for FnBodyScanner {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("vec") {
            let tokens = mac.tokens.to_string();
            if let Some(n) = vec_macro_elements(&tokens, &self.int_bindings) {
                self.max_vec_elements = self.max_vec_elements.max(n);
            }
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_expr_repeat(&mut self, rep: &'ast syn::ExprRepeat) {
        if let Some(n) = eval_repeat_elements(&rep.expr, &rep.len, &self.int_bindings) {
            self.max_vec_elements = self.max_vec_elements.max(n);
        }
        syn::visit::visit_expr_repeat(self, rep);
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if let Some(val) = eval_int_expr(&item.expr, &self.int_bindings) {
            self.int_bindings.insert(item.ident.to_string(), val);
        }
        syn::visit::visit_item_const(self, item);
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        if let Some(val) = eval_int_expr(&item.expr, &self.int_bindings) {
            self.int_bindings.insert(item.ident.to_string(), val);
        }
        syn::visit::visit_item_static(self, item);
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let (Some(name), Some(init)) = (local_pat_ident(&local.pat), &local.init) {
            if expr_is_repo_parent(&init.expr) {
                self.parent_bindings.push(name.clone());
            }
            if let Some(val) = eval_int_expr(&init.expr, &self.int_bindings) {
                self.int_bindings.insert(name, val);
            } else {
                self.int_bindings.remove(&name);
            }
        }
        syn::visit::visit_local(self, local);
    }

    fn visit_expr_struct(&mut self, expr_struct: &'ast syn::ExprStruct) {
        for field in &expr_struct.fields {
            if let syn::Member::Named(ident) = &field.member {
                self.record_model_field(&ident.to_string(), &field.expr);
            }
        }
        syn::visit::visit_expr_struct(self, expr_struct);
    }

    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        if let syn::Expr::Field(ef) = assign.left.as_ref() {
            if let syn::Member::Named(ident) = &ef.member {
                self.record_model_field(&ident.to_string(), &assign.right);
            }
        }
        syn::visit::visit_expr_assign(self, assign);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Some((prev, last)) = call_path_tail(call) {
            let prev_ref = prev.as_deref();
            let last_ref = last.as_deref();
            if last_ref == Some("read_dir") && call_reads_repo_parent(call, &self.parent_bindings) {
                self.has_parent_read_dir = true;
            }
            if is_tempdir_call(prev_ref, last_ref) {
                self.uses_tempdir = true;
            }
            if let Some(kind) = heavy_fixture_builder_kind(prev_ref, last_ref, call) {
                self.heavy_builders.insert(kind);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(call.method.to_string().as_str(), "tempdir" | "tempdir_in") {
            self.uses_tempdir = true;
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

fn local_pat_ident(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Ident(pi) => Some(pi.ident.to_string()),
        syn::Pat::Type(pt) => local_pat_ident(&pt.pat),
        _ => None,
    }
}

fn is_tempdir_call(prev: Option<&str>, last: Option<&str>) -> bool {
    matches!(last, Some("tempdir" | "tempdir_in"))
        || (prev == Some("TempDir") && matches!(last, Some("new" | "new_in")))
}

fn call_path_tail(call: &syn::ExprCall) -> Option<(Option<String>, Option<String>)> {
    let syn::Expr::Path(ep) = call.func.as_ref() else {
        return None;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    let last = segs.last().cloned();
    let prev = segs.len().checked_sub(2).and_then(|i| segs.get(i)).cloned();
    Some((prev, last))
}

fn index_builder_kind(prev: Option<&str>, last: Option<&str>) -> Option<&'static str> {
    if prev == Some("ContractIndex") && matches!(last, Some("from_directory" | "build" | "load" | "new")) {
        return Some("ContractIndex");
    }
    if prev == Some("CrossProjectIndex") && matches!(last, Some("build" | "new")) {
        return Some("CrossProjectIndex");
    }
    None
}

fn heavy_fixture_builder_kind(
    prev: Option<&str>,
    last: Option<&str>,
    call: &syn::ExprCall,
) -> Option<&'static str> {
    if let Some(kind) = index_builder_kind(prev, last) {
        return Some(kind);
    }
    if last == Some("new") && args_mention_model_config(call) {
        if prev == Some("Decoder") {
            return Some("Decoder");
        }
        if prev == Some("Encoder") {
            return Some("Encoder");
        }
    }
    if prev.is_none() && last == Some("test_index") && call.args.is_empty() {
        return Some("test_index");
    }
    None
}

fn args_mention_model_config(call: &syn::ExprCall) -> bool {
    let mut detector = IdentDetector {
        target: "ModelConfig",
        found: false,
    };
    for arg in &call.args {
        syn::visit::visit_expr(&mut detector, arg);
    }
    detector.found
}

struct IdentDetector {
    target: &'static str,
    found: bool,
}

impl<'ast> syn::visit::Visit<'ast> for IdentDetector {
    fn visit_ident(&mut self, ident: &'ast syn::Ident) {
        if ident == self.target {
            self.found = true;
        }
    }
}

fn call_reads_repo_parent(call: &syn::ExprCall, parent_bindings: &[String]) -> bool {
    let Some(first_arg) = call.args.first() else {
        return false;
    };
    let unwrapped = unwrap_path_expr(first_arg);
    if expr_is_repo_parent(unwrapped) {
        return true;
    }
    if let syn::Expr::Path(ep) = unwrapped {
        if let Some(ident) = ep.path.get_ident() {
            return parent_bindings.iter().any(|b| ident == b.as_str());
        }
    }
    false
}

fn is_path_passthrough_method(mc: &syn::ExprMethodCall) -> bool {
    matches!(
        mc.method.to_string().as_str(),
        "unwrap" | "expect" | "as_path" | "to_path_buf" | "unwrap_or"
    )
}

fn peel_simple_path_wrapper(expr: &syn::Expr) -> Option<&syn::Expr> {
    match expr {
        syn::Expr::Reference(r) => Some(&r.expr),
        syn::Expr::Try(t) => Some(&t.expr),
        syn::Expr::Paren(p) => Some(&p.expr),
        _ => None,
    }
}

fn peel_path_wrapper(expr: &syn::Expr) -> Option<&syn::Expr> {
    if let syn::Expr::MethodCall(mc) = expr {
        return is_path_passthrough_method(mc).then_some(mc.receiver.as_ref());
    }
    peel_simple_path_wrapper(expr)
}

fn unwrap_path_expr(mut expr: &syn::Expr) -> &syn::Expr {
    while let Some(inner) = peel_path_wrapper(expr) {
        expr = inner;
    }
    expr
}

fn is_parent_str_lit(expr_lit: &syn::ExprLit) -> bool {
    let syn::Lit::Str(s) = &expr_lit.lit else {
        return false;
    };
    let val = s.value();
    val == ".." || val.starts_with("../")
}

fn is_path_ctor_of_parent(call: &syn::ExprCall) -> bool {
    let syn::Expr::Path(ep) = call.func.as_ref() else {
        return false;
    };
    let is_ctor = ep
        .path
        .segments
        .last()
        .is_some_and(|s| s.ident == "new" || s.ident == "from");
    is_ctor && call.args.first().is_some_and(expr_is_repo_parent)
}

fn is_repo_parent_method(mc: &syn::ExprMethodCall) -> bool {
    mc.method == "parent" && expr_mentions_repo_root(&mc.receiver)
}

fn expr_is_repo_parent(expr: &syn::Expr) -> bool {
    match unwrap_path_expr(expr) {
        syn::Expr::Lit(expr_lit) => is_parent_str_lit(expr_lit),
        syn::Expr::Call(call) => is_path_ctor_of_parent(call),
        syn::Expr::MethodCall(mc) => is_repo_parent_method(mc),
        _ => false,
    }
}

fn expr_mentions_repo_root(expr: &syn::Expr) -> bool {
    let mut detector = RepoRootDetector { found: false };
    syn::visit::visit_expr(&mut detector, expr);
    detector.found
}

struct RepoRootDetector {
    found: bool,
}

fn is_repo_root_ident(ident: &syn::Ident) -> bool {
    let lower = ident.to_string().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "repo"
            | "repo_root"
            | "repo_dir"
            | "repo_path"
            | "workspace"
            | "workspace_root"
            | "workspace_dir"
            | "project_root"
            | "crate_root"
            | "manifest_dir"
            | "cargo_manifest_dir"
    )
}

impl<'ast> syn::visit::Visit<'ast> for RepoRootDetector {
    fn visit_ident(&mut self, ident: &'ast syn::Ident) {
        if is_repo_root_ident(ident) {
            self.found = true;
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("env") && mac.tokens.to_string().contains("CARGO_MANIFEST_DIR") {
            self.found = true;
        }
        syn::visit::visit_macro(self, mac);
    }
}

fn eval_int_lit(lit: &syn::ExprLit) -> Option<u64> {
    let syn::Lit::Int(i) = &lit.lit else {
        return None;
    };
    i.base10_parse::<u64>().ok()
}

fn eval_int_binary(bin: &syn::ExprBinary, env: &HashMap<String, u64>) -> Option<u64> {
    let lhs = eval_int_expr(&bin.left, env)?;
    let rhs = eval_int_expr(&bin.right, env)?;
    match bin.op {
        syn::BinOp::Add(_) => lhs.checked_add(rhs),
        syn::BinOp::Mul(_) => lhs.checked_mul(rhs),
        syn::BinOp::Shl(_) => u32::try_from(rhs).ok().and_then(|s| lhs.checked_shl(s)),
        _ => None,
    }
}

fn eval_int_atom(expr: &syn::Expr, env: &HashMap<String, u64>) -> Option<u64> {
    match expr {
        syn::Expr::Lit(lit) => eval_int_lit(lit),
        syn::Expr::Path(ep) => ep
            .path
            .get_ident()
            .and_then(|id| env.get(&id.to_string()).copied()),
        _ => None,
    }
}

fn eval_int_expr(expr: &syn::Expr, env: &HashMap<String, u64>) -> Option<u64> {
    match expr {
        syn::Expr::Paren(p) => eval_int_expr(&p.expr, env),
        syn::Expr::Group(g) => eval_int_expr(&g.expr, env),
        syn::Expr::Cast(c) => eval_int_expr(&c.expr, env),
        syn::Expr::Binary(bin) => eval_int_binary(bin, env),
        other => eval_int_atom(other, env),
    }
}

fn peel_expr_grouping(mut expr: &syn::Expr) -> &syn::Expr {
    loop {
        match expr {
            syn::Expr::Paren(p) => expr = &p.expr,
            syn::Expr::Group(g) => expr = &g.expr,
            _ => return expr,
        }
    }
}

fn eval_elem_multiplicity(expr: &syn::Expr, env: &HashMap<String, u64>) -> u64 {
    match peel_expr_grouping(expr) {
        syn::Expr::Repeat(rep) => eval_repeat_elements(&rep.expr, &rep.len, env).unwrap_or(1),
        syn::Expr::Macro(em) if em.mac.path.is_ident("vec") => {
            vec_macro_elements(&em.mac.tokens.to_string(), env).unwrap_or(1)
        }
        _ => 1,
    }
}

fn eval_repeat_elements(
    elem: &syn::Expr,
    len: &syn::Expr,
    env: &HashMap<String, u64>,
) -> Option<u64> {
    let outer = eval_int_expr(len, env)?;
    let inner = eval_elem_multiplicity(elem, env);
    outer.checked_mul(inner)
}

fn vec_macro_elements(tokens: &str, env: &HashMap<String, u64>) -> Option<u64> {
    let bracketed = format!("[{tokens}]");
    let rep = syn::parse_str::<syn::ExprRepeat>(&bracketed).ok()?;
    eval_repeat_elements(&rep.expr, &rep.len, env)
}
