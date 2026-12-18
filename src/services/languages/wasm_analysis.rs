// WASM analysis implementations - included from wasm.rs
// NO use imports or #! inner attributes allowed (shares parent module scope)

fn wasm_op_stack_delta(op: &wasmparser::Operator<'_>) -> i32 {
    match op {
        wasmparser::Operator::LocalGet { .. }
        | wasmparser::Operator::GlobalGet { .. }
        | wasmparser::Operator::I32Const { .. }
        | wasmparser::Operator::I64Const { .. }
        | wasmparser::Operator::F32Const { .. }
        | wasmparser::Operator::F64Const { .. } => 1,
        wasmparser::Operator::Drop
        | wasmparser::Operator::LocalSet { .. }
        | wasmparser::Operator::GlobalSet { .. }
        | wasmparser::Operator::I32Add
        | wasmparser::Operator::I32Sub
        | wasmparser::Operator::I32Mul
        | wasmparser::Operator::I64Add
        | wasmparser::Operator::I64Sub
        | wasmparser::Operator::I64Mul => -1,
        _ => 0,
    }
}

fn wasm_op_is_branch(op: &wasmparser::Operator<'_>) -> bool {
    matches!(
        op,
        wasmparser::Operator::If { .. }
            | wasmparser::Operator::Loop { .. }
            | wasmparser::Operator::Br { .. }
            | wasmparser::Operator::BrIf { .. }
            | wasmparser::Operator::BrTable { .. }
            | wasmparser::Operator::Select
            | wasmparser::Operator::TypedSelect { .. }
    )
}

impl WasmModuleAnalyzer {
    /// Creates a new WASM module analyzer
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path) -> Self {
        Self {
            items: Vec::new(),
            _file_path: file_path.to_path_buf(),
            module_name: file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string(),
            function_count: 0,
            _import_count: 0,
            _export_count: 0,
        }
    }

    /// Analyzes WASM binary and extracts real AST items per function via `wasmparser` (#2426).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_wasm_binary(mut self, wasm_bytes: &[u8]) -> Result<Vec<AstItem>, String> {
        if wasm_bytes.len() < 8 {
            return Err("Invalid WASM binary: too short".to_string());
        }
        if &wasm_bytes[0..4] != b"\0asm" {
            return Err("Invalid WASM magic number".to_string());
        }

        let mut imported_funcs: u32 = 0;
        let mut defined_funcs: u32 = 0;
        let mut export_names: std::collections::HashMap<u32, String> =
            std::collections::HashMap::new();

        for payload in Parser::new(0).parse_all(wasm_bytes) {
            let payload = payload.map_err(|e| format!("Invalid WASM binary: {e}"))?;
            self.collect_wasm_section(
                payload,
                &mut imported_funcs,
                &mut defined_funcs,
                &mut export_names,
            )?;
        }

        let default_vis = if export_names.is_empty() {
            "export"
        } else {
            "private"
        };
        for local_idx in 0..defined_funcs {
            let func_idx = imported_funcs + local_idx;
            let (raw_name, visibility) = match export_names.get(&func_idx) {
                Some(name) => (name.clone(), "export".to_string()),
                None => (format!("function_{local_idx}"), default_vis.to_string()),
            };
            self.items.push(AstItem::Function {
                name: self.get_qualified_name(&raw_name),
                visibility,
                is_async: false,
                line: (local_idx as usize) + 1,
            });
        }
        self.function_count = defined_funcs as usize;
        Ok(self.items)
    }

    fn collect_imports(
        &mut self,
        reader: wasmparser::ImportSectionReader<'_>,
        imported_funcs: &mut u32,
    ) -> Result<(), String> {
        for import in reader.into_imports() {
            let import = import.map_err(|e| format!("Invalid WASM import: {e}"))?;
            self._import_count += 1;
            if matches!(import.ty, wasmparser::TypeRef::Func(_)) {
                *imported_funcs += 1;
            }
        }
        Ok(())
    }

    fn collect_exports(
        &mut self,
        reader: wasmparser::ExportSectionReader<'_>,
        export_names: &mut std::collections::HashMap<u32, String>,
    ) -> Result<(), String> {
        for export in reader {
            let export = export.map_err(|e| format!("Invalid WASM export: {e}"))?;
            self._export_count += 1;
            if matches!(export.kind, wasmparser::ExternalKind::Func) {
                export_names.insert(export.index, export.name.to_string());
            }
        }
        Ok(())
    }

    fn collect_wasm_section(
        &mut self,
        payload: Payload<'_>,
        imported_funcs: &mut u32,
        defined_funcs: &mut u32,
        export_names: &mut std::collections::HashMap<u32, String>,
    ) -> Result<(), String> {
        match payload {
            Payload::ImportSection(r) => self.collect_imports(r, imported_funcs),
            Payload::FunctionSection(r) => {
                *defined_funcs += r.count();
                Ok(())
            }
            Payload::ExportSection(r) => self.collect_exports(r, export_names),
            _ => Ok(()),
        }
    }

    /// Analyzes WASM text format (.wat) (complexity ≤10)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_wat_text(mut self, wat_source: &str) -> Result<Vec<AstItem>, String> {
        let mut function_count = 0;

        for line in wat_source.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("(func ") {
                let func_name = self.extract_wat_function_name(trimmed);
                let qualified_name = self.get_qualified_name(&func_name);

                self.items.push(AstItem::Function {
                    name: qualified_name,
                    visibility: "export".to_string(),
                    is_async: false,
                    line: function_count + 1,
                });
                function_count += 1;
            }
        }

        self.function_count = function_count;
        Ok(self.items)
    }

    /// Extracts function name from WAT line (complexity ≤10)
    fn extract_wat_function_name(&self, line: &str) -> String {
        if let Some(start) = line.find('$') {
            if let Some(end) = line[start..].find(' ') {
                line[start + 1..start + end].to_string()
            } else {
                format!("function_{}", self.function_count)
            }
        } else {
            format!("function_{}", self.function_count)
        }
    }

    /// Gets qualified name for WASM symbol (complexity ≤10)
    fn get_qualified_name(&self, symbol_name: &str) -> String {
        if self.module_name.is_empty() {
            symbol_name.to_string()
        } else {
            format!("{}::{}", self.module_name, symbol_name)
        }
    }
}

impl WasmStackAnalyzer {
    /// Creates a new WASM stack analyzer
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            max_stack_depth: 0,
            current_depth: 0,
            branch_count: 0,
        }
    }

    /// Analyzes stack depth complexity using LEB128-aware `wasmparser::OperatorsReader` (#2426).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_stack_complexity(&mut self, function_body: &[u8]) -> Result<u32, String> {
        self.current_depth = 0;
        self.max_stack_depth = 0;

        let reader = wasmparser::OperatorsReader::new(wasmparser::BinaryReader::new(
            function_body,
            0,
        ));
        for op in reader.into_iter().flatten() {
            let delta = wasm_op_stack_delta(&op);
            if delta > 0 {
                self.current_depth = self.current_depth.saturating_add(delta as u32);
            } else if delta < 0 {
                self.current_depth = self.current_depth.saturating_sub((-delta) as u32);
            }
            self.max_stack_depth = self.max_stack_depth.max(self.current_depth);
        }

        Ok(self.max_stack_depth)
    }

    /// Analyzes control flow complexity using LEB128-aware `wasmparser::OperatorsReader` (#2426).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_control_flow_complexity(&mut self, function_body: &[u8]) -> Result<u32, String> {
        self.branch_count = 1; // Base complexity

        let reader = wasmparser::OperatorsReader::new(wasmparser::BinaryReader::new(
            function_body,
            0,
        ));
        for op in reader.into_iter().flatten() {
            if wasm_op_is_branch(&op) {
                self.branch_count = self.branch_count.saturating_add(1);
            }
        }

        Ok(self.branch_count)
    }
}
