// LeanAstVisitor implementation methods
// Extracts Lean 4 AST items from source code: definitions, theorems, types, instances, axioms

enum LeanScopeEntry {
    Namespace(String),
    Block(Option<String>),
}

fn find_matching_lean_bracket(s: &str) -> Option<usize> {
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

fn strip_lean_attrs(mut trimmed: &str) -> &str {
    while trimmed.starts_with("@[") {
        let Some(close) = find_matching_lean_bracket(&trimmed[1..]) else {
            break;
        };
        trimmed = trimmed[close + 2..].trim_start();
    }
    trimmed
}

fn pop_one_scope_segment(scopes: &mut Vec<LeanScopeEntry>, seg: &str) {
    if let Some(LeanScopeEntry::Namespace(ns)) = scopes.last_mut() {
        if let Some(prefix) = ns.strip_suffix(&format!(".{seg}")) {
            *ns = prefix.to_string();
            return;
        }
    }
    let pos = scopes.iter().rposition(|entry| match entry {
        LeanScopeEntry::Namespace(n) => n == seg,
        LeanScopeEntry::Block(Some(n)) => n == seg,
        LeanScopeEntry::Block(None) => false,
    });
    if let Some(idx) = pos {
        scopes.truncate(idx);
    } else {
        scopes.pop();
    }
}

fn pop_anonymous_scope(scopes: &mut Vec<LeanScopeEntry>) {
    if let Some(LeanScopeEntry::Namespace(ns)) = scopes.last_mut() {
        if let Some((prefix, _)) = ns.rsplit_once('.') {
            *ns = prefix.to_string();
            return;
        }
    }
    scopes.pop();
}

fn pop_lean_scope(scopes: &mut Vec<LeanScopeEntry>, target: Option<&str>) {
    let Some(name) = target else {
        pop_anonymous_scope(scopes);
        return;
    };
    for seg in name.rsplit('.') {
        pop_one_scope_segment(scopes, seg);
    }
}

fn strip_section_modifiers(mut s: &str) -> &str {
    loop {
        if let Some(after) = s
            .strip_prefix("noncomputable ")
            .or_else(|| s.strip_prefix("public "))
            .or_else(|| s.strip_prefix("meta "))
        {
            s = after.trim_start();
        } else {
            return s;
        }
    }
}

fn push_section_scopes(sec: &str, scopes: &mut Vec<LeanScopeEntry>) {
    if let Some(name) = sec.split_whitespace().nth(1) {
        for seg in name.split('.').filter(|s| !s.is_empty()) {
            scopes.push(LeanScopeEntry::Block(Some(seg.to_string())));
        }
    } else {
        scopes.push(LeanScopeEntry::Block(None));
    }
}

impl LeanAstVisitor {
    /// Creates a new Lean AST visitor
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path) -> Self {
        Self {
            items: Vec::new(),
            _file_path: file_path.to_path_buf(),
            namespace: String::new(),
        }
    }

    /// Track the innermost active namespace entry (preserves `lean_tests::test_multiple_namespaces`).
    fn refresh_namespace(&mut self, scopes: &[LeanScopeEntry]) {
        self.namespace = scopes
            .iter()
            .rev()
            .find_map(|e| match e {
                LeanScopeEntry::Namespace(ns) => Some(ns.clone()),
                LeanScopeEntry::Block(_) => None,
            })
            .unwrap_or_default();
    }

    fn handle_scope_directive(&mut self, trimmed: &str, scopes: &mut Vec<LeanScopeEntry>) -> bool {
        if let Some(rest) = trimmed.strip_prefix("namespace ") {
            if let Some(ns) = rest.split_whitespace().next() {
                scopes.push(LeanScopeEntry::Namespace(ns.to_string()));
                self.refresh_namespace(scopes);
            }
            return true;
        }
        let sec = strip_section_modifiers(trimmed);
        if sec == "section" || sec.starts_with("section ") {
            push_section_scopes(sec, scopes);
            return true;
        }
        if trimmed == "mutual" {
            scopes.push(LeanScopeEntry::Block(None));
            return true;
        }
        if trimmed == "end" || trimmed.starts_with("end ") {
            pop_lean_scope(scopes, trimmed.split_whitespace().nth(1));
            self.refresh_namespace(scopes);
            return true;
        }
        false
    }

    /// Analyzes Lean 4 source code and extracts AST items (single-pass, complexity <=10)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_lean_source(mut self, source: &str) -> Result<Vec<AstItem>, String> {
        if source.trim().is_empty() {
            return Ok(vec![]);
        }

        let mut block_depth = 0i32;
        let mut scopes: Vec<LeanScopeEntry> = Vec::new();
        for (line_num, line) in source.lines().enumerate() {
            let code =
                crate::services::lean_text::strip_lean_comments_and_strings(line, &mut block_depth);
            let trimmed = strip_lean_attrs(code.trim());
            if trimmed.is_empty() || self.handle_scope_directive(trimmed, &mut scopes) {
                continue;
            }
            self.extract_line(trimmed, line_num);
        }

        Ok(self.items)
    }

    /// Extracts AST items from a single line (complexity <=10)
    fn extract_line(&mut self, trimmed: &str, line_num: usize) {
        // Try definitions first
        if let Some(item) = self.try_extract_definition(trimmed, line_num) {
            self.items.push(item);
            return;
        }
        // Try theorems/lemmas
        if let Some(item) = self.try_extract_theorem(trimmed, line_num) {
            self.items.push(item);
            return;
        }
        // Try types (structure, class, inductive)
        if let Some(item) = self.try_extract_type(trimmed, line_num) {
            self.items.push(item);
            return;
        }
        // Try instances
        if let Some(item) = self.try_extract_instance(trimmed, line_num) {
            self.items.push(item);
            return;
        }
        // Try axioms/opaque
        if let Some(item) = self.try_extract_axiom(trimmed, line_num) {
            self.items.push(item);
        }
    }

    /// Tries to extract a def/abbrev from a line (complexity <=10)
    fn try_extract_definition(&self, trimmed: &str, line_num: usize) -> Option<AstItem> {
        let name = if trimmed.starts_with("def ") {
            Self::extract_name_after_keyword(trimmed, "def")
        } else if trimmed.starts_with("noncomputable def ") {
            Self::extract_name_after_keyword(trimmed, "def")
        } else if trimmed.starts_with("abbrev ") {
            Self::extract_name_after_keyword(trimmed, "abbrev")
        } else if trimmed.starts_with("partial def ") {
            Self::extract_name_after_keyword(trimmed, "def")
        } else if trimmed.starts_with("private def ") {
            Self::extract_name_after_keyword(trimmed, "def")
        } else if trimmed.starts_with("protected def ") {
            Self::extract_name_after_keyword(trimmed, "def")
        } else {
            None
        }?;

        let qualified = self.get_qualified_name(&name);
        let visibility = if trimmed.starts_with("private ") {
            "private"
        } else {
            "public"
        };
        Some(AstItem::Function {
            name: qualified,
            visibility: visibility.to_string(),
            is_async: false,
            line: line_num + 1,
        })
    }

    /// Tries to extract a theorem/lemma from a line (complexity <=10)
    fn try_extract_theorem(&self, trimmed: &str, line_num: usize) -> Option<AstItem> {
        let name = if trimmed.starts_with("theorem ") {
            Self::extract_name_after_keyword(trimmed, "theorem")
        } else if trimmed.starts_with("lemma ") {
            Self::extract_name_after_keyword(trimmed, "lemma")
        } else if trimmed.starts_with("private theorem ") {
            Self::extract_name_after_keyword(trimmed, "theorem")
        } else if trimmed.starts_with("private lemma ") {
            Self::extract_name_after_keyword(trimmed, "lemma")
        } else {
            None
        }?;

        let qualified = self.get_qualified_name(&name);
        Some(AstItem::Function {
            name: qualified,
            visibility: "public".to_string(),
            is_async: false,
            line: line_num + 1,
        })
    }

    /// Tries to extract a structure/class/inductive from a line (complexity <=10)
    fn try_extract_type(&self, trimmed: &str, line_num: usize) -> Option<AstItem> {
        let name = if trimmed.starts_with("structure ") {
            Self::extract_name_after_keyword(trimmed, "structure")
        } else if trimmed.starts_with("class ") {
            Self::extract_name_after_keyword(trimmed, "class")
        } else if trimmed.starts_with("inductive ") {
            Self::extract_name_after_keyword(trimmed, "inductive")
        } else {
            None
        }?;

        let qualified = self.get_qualified_name(&name);
        Some(AstItem::Struct {
            name: qualified,
            visibility: "public".to_string(),
            fields_count: 0,
            derives: vec![],
            line: line_num + 1,
        })
    }

    /// Tries to extract an instance from a line (complexity <=10)
    fn try_extract_instance(&self, trimmed: &str, line_num: usize) -> Option<AstItem> {
        if !trimmed.starts_with("instance ") {
            return None;
        }
        let name = Self::extract_name_after_keyword(trimmed, "instance")?;
        let qualified = self.get_qualified_name(&name);
        Some(AstItem::Function {
            name: qualified,
            visibility: "public".to_string(),
            is_async: false,
            line: line_num + 1,
        })
    }

    /// Tries to extract an axiom/opaque from a line (complexity <=10)
    fn try_extract_axiom(&self, trimmed: &str, line_num: usize) -> Option<AstItem> {
        let name = if trimmed.starts_with("axiom ") {
            Self::extract_name_after_keyword(trimmed, "axiom")
        } else if trimmed.starts_with("opaque ") {
            Self::extract_name_after_keyword(trimmed, "opaque")
        } else {
            None
        }?;

        let qualified = self.get_qualified_name(&name);
        Some(AstItem::Function {
            name: qualified,
            visibility: "public".to_string(),
            is_async: false,
            line: line_num + 1,
        })
    }

    /// Extracts name after a keyword (complexity <=10)
    fn extract_name_after_keyword(line: &str, keyword: &str) -> Option<String> {
        // Find the keyword position and get the word after it
        if let Some(pos) = line.find(keyword) {
            let after = &line[pos + keyword.len()..].trim_start();
            let name = after
                .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
                .next()
                .unwrap_or("");
            if !name.is_empty() {
                Some(name.to_string())
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Gets qualified name for a symbol (complexity <=10)
    fn get_qualified_name(&self, name: &str) -> String {
        if self.namespace.is_empty() {
            name.to_string()
        } else {
            format!("{}::{}", self.namespace, name)
        }
    }
}
