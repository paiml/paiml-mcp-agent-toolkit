//! WASM binary section/bloat budgets, exhaustive proposal checks, profile policies,
//! baseline deltas, and panic/Zero-JS boundary analysis (#2428).

use anyhow::{Context, Result};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use wasmparser::{BinaryReader, Name, NameSectionReader, Operator, Parser, Payload};

/// Schema version for deterministic JSON output.
pub const BUDGET_SCHEMA_VERSION: &str = "1.0.0";

/// Explicit gating profile for WASM binary analysis (#2428, adversarial review #7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WasmProfile {
    /// Default: fails only on invalid WASM or explicit budget breaches.
    #[default]
    Generic,
    /// Browser `wasm-bindgen` app (e.g. `rmedia-alc-web`, `interactive.paiml.com`).
    BrowserBindgen,
    /// Zero-JS / Brick / WASI-free pure WASM (forbids all JS glue imports).
    ZeroJs,
    /// WASI module (allows `wasi_snapshot_preview1` / `wasi:*` namespaces).
    Wasi,
    /// Deterministic baked simulation (forbids time/random imports, relaxed-SIMD, threads).
    BakedSim,
    /// Debug build (gates on DWARF or source map presence).
    Debug,
}

const PROFILE_TABLE: &[(&str, WasmProfile)] = &[
    ("generic", WasmProfile::Generic),
    ("browser-bindgen", WasmProfile::BrowserBindgen),
    ("bindgen", WasmProfile::BrowserBindgen),
    ("zero-js", WasmProfile::ZeroJs),
    ("zerojs", WasmProfile::ZeroJs),
    ("wasi", WasmProfile::Wasi),
    ("baked-sim", WasmProfile::BakedSim),
    ("baked_sim", WasmProfile::BakedSim),
    ("debug", WasmProfile::Debug),
];

impl WasmProfile {
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let key = s.to_ascii_lowercase();
        PROFILE_TABLE
            .iter()
            .find_map(|(k, v)| (*k == key).then_some(*v))
    }
}

/// Exact per-section byte breakdown (headers + payloads sum to `total_bytes`) (#2428).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WasmSectionBreakdown {
    pub total_bytes: usize,
    pub preamble_bytes: usize,
    pub gzip_bytes: usize,
    pub code_bytes: usize,
    pub data_bytes: usize,
    pub custom_bytes: usize,
    pub dwarf_bytes: usize,
    pub name_bytes: usize,
    pub other_bytes: usize,
}

/// Shallow code-size attribution for a single WASM function.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionSizeEntry {
    pub index: u32,
    pub name: Option<String>,
    pub size_bytes: usize,
}

/// Detected WebAssembly post-MVP proposals (#2428, adversarial review #8).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WasmProposalReport {
    pub uses_simd: bool,
    pub uses_relaxed_simd: bool,
    pub uses_bulk_memory: bool,
    pub uses_threads_atomics: bool,
    pub has_shared_memory: bool,
    pub shared_memory_missing_max: bool,
    pub target_features: Vec<String>,
}

/// Host import allowlist and Zero-JS enforcement policy (#2428).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostImportPolicy {
    pub zero_js: bool,
    pub allowlist: Vec<String>,
}

/// Panic/abort, indirect-call, and host-import boundary facts (#2428).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WasmBoundaryReport {
    pub unreachable_count: usize,
    pub call_indirect_count: usize,
    pub has_name_section: bool,
    pub has_dwarf: bool,
    pub has_source_map: bool,
    pub source_map_status: String,
    pub imports: Vec<String>,
    pub panic_symbols: Vec<String>,
    pub forbidden_imports: Vec<String>,
}

/// Policy finding (separated from raw `facts` per adversarial review §2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmFinding {
    pub id: String,
    pub severity: String,
    pub gating: bool,
    pub message: String,
    pub remediation: String,
}

/// Complete deterministic WASM budget, proposal, and policy report (#2428).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WasmBudgetReport {
    pub schema_version: String,
    pub artifact_sha256: String,
    pub profile: WasmProfile,
    pub passed: bool,
    pub sections: WasmSectionBreakdown,
    pub top_functions: Vec<FunctionSizeEntry>,
    pub proposals: WasmProposalReport,
    pub boundaries: WasmBoundaryReport,
    pub findings: Vec<WasmFinding>,
}

/// Delta against a prior `--baseline <old.json>` report (for before/after PR receipts).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmBudgetDelta {
    pub baseline_sha256: String,
    pub current_sha256: String,
    pub total_bytes_delta: i64,
    pub gzip_bytes_delta: i64,
    pub code_bytes_delta: i64,
    pub data_bytes_delta: i64,
    pub unreachable_delta: i64,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn gzip_size(bytes: &[u8]) -> usize {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(bytes).is_err() {
        return bytes.len();
    }
    encoder.finish().map(|v| v.len()).unwrap_or(bytes.len())
}

fn is_js_glue_import(module: &str, name: &str) -> bool {
    let m = module.to_ascii_lowercase();
    let n = name.to_ascii_lowercase();
    m == "wbg"
        || m == "js"
        || m == "window"
        || m == "document"
        || m.starts_with("__wbindgen")
        || n.starts_with("__wbg_")
        || n.starts_with("__wbindgen_")
}

fn is_wasi_module(module: &str) -> bool {
    module == "wasi_snapshot_preview1" || module.starts_with("wasi:")
}

fn is_panic_symbol(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("core::panicking")
        || lower.contains("__wbg_throw")
        || lower.contains("rust_begin_unwind")
        || lower == "abort"
        || lower == "panic"
}

fn classify_operator_proposals(op: &Operator<'_>, proposals: &mut WasmProposalReport) {
    let dbg = format!("{op:?}");
    let head = dbg.split([' ', '{', '(']).next().unwrap_or("");
    if head.contains("Relaxed") {
        proposals.uses_relaxed_simd = true;
        proposals.uses_simd = true;
    } else if head.starts_with("V128")
        || head.starts_with("I8x16")
        || head.starts_with("I16x8")
        || head.starts_with("I32x4")
        || head.starts_with("I64x2")
        || head.starts_with("F32x4")
        || head.starts_with("F64x2")
    {
        proposals.uses_simd = true;
    }
    if matches!(
        op,
        Operator::MemoryCopy { .. }
            | Operator::MemoryFill { .. }
            | Operator::MemoryInit { .. }
            | Operator::DataDrop { .. }
    ) {
        proposals.uses_bulk_memory = true;
    }
    if head.contains("Atomic") {
        proposals.uses_threads_atomics = true;
    }
}

fn parse_name_section(data: &[u8], offset: u64, func_names: &mut HashMap<u32, String>) {
    let reader = NameSectionReader::new(BinaryReader::new(data, offset));
    for section in reader.into_iter().flatten() {
        if let Name::Function(map) = section {
            for naming in map.into_iter().flatten() {
                func_names.insert(naming.index, naming.name.to_string());
            }
        }
    }
}

fn parse_target_features_section(data: &[u8], features: &mut Vec<String>) {
    let mut reader = BinaryReader::new(data, 0);
    let Ok(count) = reader.read_var_u32() else {
        return;
    };
    for _ in 0..count {
        let Ok(prefix) = reader.read_u8() else {
            break;
        };
        let Ok(name) = reader.read_string() else {
            break;
        };
        let sign = char::from(prefix);
        features.push(format!("{sign}{name}"));
    }
    features.sort();
    features.dedup();
}

fn inspect_body_ops(
    body: &wasmparser::FunctionBody<'_>,
    proposals: &mut WasmProposalReport,
    boundaries: &mut WasmBoundaryReport,
) {
    let Ok(reader) = body.get_operators_reader() else {
        return;
    };
    for op in reader.into_iter().flatten() {
        if matches!(op, Operator::Unreachable) {
            boundaries.unreachable_count += 1;
        }
        if matches!(op, Operator::CallIndirect { .. }) {
            boundaries.call_indirect_count += 1;
        }
        classify_operator_proposals(&op, proposals);
    }
}

fn check_import_policy(
    module: &str,
    name: &str,
    policy: &HostImportPolicy,
    boundaries: &mut WasmBoundaryReport,
) {
    let full = format!("{module}::{name}");
    boundaries.imports.push(full.clone());
    if is_panic_symbol(name) {
        boundaries.panic_symbols.push(full.clone());
    }
    if policy.zero_js && is_js_glue_import(module, name) {
        boundaries.forbidden_imports.push(full);
        return;
    }
    if !policy.allowlist.is_empty() && !policy.allowlist.iter().any(|a| a == module) {
        boundaries.forbidden_imports.push(full);
    }
}

fn handle_custom_section(
    reader: wasmparser::CustomSectionReader<'_>,
    sections: &mut WasmSectionBreakdown,
    boundaries: &mut WasmBoundaryReport,
    proposals: &mut WasmProposalReport,
    func_names: &mut HashMap<u32, String>,
) {
    let len = reader.data().len();
    if reader.name().starts_with(".debug_") {
        sections.dwarf_bytes += len;
        boundaries.has_dwarf = true;
    } else if reader.name() == "sourceMappingURL" {
        boundaries.has_source_map = true;
    } else if reader.name() == "name" {
        sections.name_bytes += len;
        boundaries.has_name_section = true;
        parse_name_section(reader.data(), reader.data_offset(), func_names);
    } else if reader.name() == "target_features" {
        parse_target_features_section(reader.data(), &mut proposals.target_features);
    }
}

fn add_section_span(sections: &mut WasmSectionBreakdown, id: u8, span: usize) {
    match id {
        0 => sections.custom_bytes += span,
        10 => sections.code_bytes += span,
        11 => sections.data_bytes += span,
        _ => sections.other_bytes += span,
    }
}

fn read_next_section_span(reader: &mut BinaryReader<'_>) -> Option<(u8, usize)> {
    let start = reader.original_position();
    let id = reader.read_u8().ok()?;
    let size = reader.read_var_u32().ok()?;
    reader.read_bytes(size as usize).ok()?;
    Some((
        id,
        reader.original_position().saturating_sub(start) as usize,
    ))
}

fn count_raw_sections(wasm_bytes: &[u8], sections: &mut WasmSectionBreakdown) {
    sections.preamble_bytes = 8;
    let mut reader = BinaryReader::new(&wasm_bytes[8..], 8);
    while let Some((id, span)) = read_next_section_span(&mut reader) {
        add_section_span(sections, id, span);
    }
}

fn range_len(r: std::ops::Range<u64>) -> usize {
    r.end.saturating_sub(r.start) as usize
}

fn observe_import_section(
    r: wasmparser::ImportSectionReader<'_>,
    policy: &HostImportPolicy,
    report: &mut WasmBudgetReport,
    imported_funcs: &mut u32,
) -> Result<()> {
    for imp in r.into_imports() {
        let imp = imp.context("Invalid WASM import")?;
        if matches!(imp.ty, wasmparser::TypeRef::Func(_)) {
            *imported_funcs += 1;
        }
        check_import_policy(imp.module, imp.name, policy, &mut report.boundaries);
    }
    Ok(())
}

fn observe_memory_section(
    r: wasmparser::MemorySectionReader<'_>,
    report: &mut WasmBudgetReport,
) -> Result<()> {
    for mem in r {
        let mem = mem.context("Invalid WASM memory")?;
        if mem.shared {
            report.proposals.has_shared_memory = true;
            report.proposals.shared_memory_missing_max |= mem.maximum.is_none();
        }
    }
    Ok(())
}

fn push_finding(
    findings: &mut Vec<WasmFinding>,
    id: &str,
    severity: &str,
    gating: bool,
    message: String,
    remediation: &str,
) {
    findings.push(WasmFinding {
        id: id.to_string(),
        severity: severity.to_string(),
        gating,
        message,
        remediation: remediation.to_string(),
    });
}

fn apply_import_findings(report: &mut WasmBudgetReport) {
    if !report.boundaries.forbidden_imports.is_empty() {
        let msg = format!(
            "{} forbidden host import(s): {}",
            report.boundaries.forbidden_imports.len(),
            report.boundaries.forbidden_imports.join(", ")
        );
        push_finding(
            &mut report.findings,
            "WASM-IMPORT-001",
            "error",
            true,
            msg,
            "Remove forbidden host imports or switch to the appropriate --profile",
        );
    }
    if report.profile == WasmProfile::Wasi {
        let non_wasi: Vec<&str> = report
            .boundaries
            .imports
            .iter()
            .filter(|imp| !is_wasi_module(imp.split("::").next().unwrap_or("")))
            .map(String::as_str)
            .collect();
        if !non_wasi.is_empty() {
            push_finding(
                &mut report.findings,
                "WASM-WASI-001",
                "error",
                true,
                format!("Non-WASI imports detected: {}", non_wasi.join(", ")),
                "Restrict imports to wasi_snapshot_preview1 / wasi:* namespaces",
            );
        }
    }
}

fn apply_diagnostic_findings(report: &mut WasmBudgetReport) {
    if report.profile == WasmProfile::Debug
        && !report.boundaries.has_dwarf
        && !report.boundaries.has_source_map
    {
        push_finding(
            &mut report.findings,
            "WASM-DEBUG-001",
            "error",
            true,
            "Debug profile requires DWARF (.debug_*) or sourceMappingURL section".to_string(),
            "Build with debuginfo enabled or supply --source-map",
        );
    }
    if report.proposals.shared_memory_missing_max {
        push_finding(
            &mut report.findings,
            "WASM-MEM-001",
            "error",
            true,
            "Shared linear memory declared without a maximum page limit".to_string(),
            "Specify a maximum page bound on shared memory",
        );
    }
    if report.boundaries.unreachable_count > 0 {
        let msg = format!(
            "{} `unreachable` trap instruction(s) present (informational; release Rust emits these for panic/bounds paths)",
            report.boundaries.unreachable_count
        );
        push_finding(
            &mut report.findings,
            "WASM-TRAP-001",
            "info",
            false,
            msg,
            "Track delta via --baseline; compile with panic=abort and opt-level=z to shrink panic glue",
        );
    }
    if report.boundaries.call_indirect_count > 0 {
        let msg = format!(
            "Static call-stack depth unbounded: indirect calls ({} `call_indirect` site(s))",
            report.boundaries.call_indirect_count
        );
        push_finding(
            &mut report.findings,
            "WASM-STACK-001",
            "info",
            false,
            msg,
            "Prefer static dispatch on hot simulation/audio paths",
        );
    }
}

fn apply_profile_findings(report: &mut WasmBudgetReport) {
    apply_import_findings(report);
    apply_diagnostic_findings(report);
    report.passed = !report.findings.iter().any(|f| f.gating);
}

/// Compare current report against a prior baseline JSON report (#2428).
#[must_use]
pub fn diff_budget_reports(
    baseline: &WasmBudgetReport,
    current: &WasmBudgetReport,
) -> WasmBudgetDelta {
    WasmBudgetDelta {
        baseline_sha256: baseline.artifact_sha256.clone(),
        current_sha256: current.artifact_sha256.clone(),
        total_bytes_delta: current.sections.total_bytes as i64
            - baseline.sections.total_bytes as i64,
        gzip_bytes_delta: current.sections.gzip_bytes as i64 - baseline.sections.gzip_bytes as i64,
        code_bytes_delta: current.sections.code_bytes as i64 - baseline.sections.code_bytes as i64,
        data_bytes_delta: current.sections.data_bytes as i64 - baseline.sections.data_bytes as i64,
        unreachable_delta: current.boundaries.unreachable_count as i64
            - baseline.boundaries.unreachable_count as i64,
    }
}

fn finalize_budget_report(
    report: &mut WasmBudgetReport,
    mut raw_sizes: Vec<(u32, usize)>,
    func_names: &HashMap<u32, String>,
    top_n: usize,
) {
    report.boundaries.source_map_status =
        if report.boundaries.has_source_map || report.boundaries.has_dwarf {
            "present".to_string()
        } else {
            "not_applicable".to_string()
        };
    for name in func_names.values() {
        if is_panic_symbol(name) {
            report.boundaries.panic_symbols.push(name.clone());
        }
    }
    report.boundaries.imports.sort();
    report.boundaries.panic_symbols.sort();
    report.boundaries.panic_symbols.dedup();
    report.boundaries.forbidden_imports.sort();

    raw_sizes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    report.top_functions = raw_sizes
        .into_iter()
        .take(top_n)
        .map(|(index, size_bytes)| FunctionSizeEntry {
            index,
            name: func_names.get(&index).cloned(),
            size_bytes,
        })
        .collect();
    apply_profile_findings(report);
}

struct BudgetWalkState {
    imported_funcs: u32,
    local_idx: u32,
    raw_sizes: Vec<(u32, usize)>,
    func_names: HashMap<u32, String>,
}

fn observe_budget_payload(
    payload: Payload<'_>,
    policy: &HostImportPolicy,
    report: &mut WasmBudgetReport,
    state: &mut BudgetWalkState,
) -> Result<()> {
    match payload {
        Payload::ImportSection(r) => {
            observe_import_section(r, policy, report, &mut state.imported_funcs)?;
        }
        Payload::MemorySection(r) => observe_memory_section(r, report)?,
        Payload::CodeSectionEntry(body) => {
            state.raw_sizes.push((
                state.imported_funcs + state.local_idx,
                range_len(body.range()),
            ));
            state.local_idx += 1;
            inspect_body_ops(&body, &mut report.proposals, &mut report.boundaries);
        }
        Payload::CustomSection(r) => {
            handle_custom_section(
                r,
                &mut report.sections,
                &mut report.boundaries,
                &mut report.proposals,
                &mut state.func_names,
            );
        }
        _ => {}
    }
    Ok(())
}

/// Analyze a WASM binary with explicit profile policy (#2428).
pub fn analyze_wasm_budgets_with_profile(
    wasm_bytes: &[u8],
    profile: WasmProfile,
    policy: &HostImportPolicy,
    top_n: usize,
) -> Result<WasmBudgetReport> {
    if wasm_bytes.len() < 8 || &wasm_bytes[0..4] != b"\0asm" {
        anyhow::bail!("Invalid WASM binary header");
    }

    let mut effective_policy = policy.clone();
    effective_policy.zero_js |= profile == WasmProfile::ZeroJs;

    let mut report = WasmBudgetReport {
        schema_version: BUDGET_SCHEMA_VERSION.to_string(),
        artifact_sha256: sha256_hex(wasm_bytes),
        profile,
        passed: true,
        sections: WasmSectionBreakdown {
            total_bytes: wasm_bytes.len(),
            gzip_bytes: gzip_size(wasm_bytes),
            ..Default::default()
        },
        ..Default::default()
    };
    count_raw_sections(wasm_bytes, &mut report.sections);

    let mut state = BudgetWalkState {
        imported_funcs: 0,
        local_idx: 0,
        raw_sizes: Vec::new(),
        func_names: HashMap::new(),
    };
    for payload in Parser::new(0).parse_all(wasm_bytes) {
        let payload = payload.context("Failed to parse WASM payload")?;
        observe_budget_payload(payload, &effective_policy, &mut report, &mut state)?;
    }

    finalize_budget_report(&mut report, state.raw_sizes, &state.func_names, top_n);
    Ok(report)
}

/// Analyze a WASM binary using the given `HostImportPolicy` under `Generic` (or `ZeroJs` if `policy.zero_js`) (#2428).
pub fn analyze_wasm_budgets(
    wasm_bytes: &[u8],
    policy: &HostImportPolicy,
    top_n: usize,
) -> Result<WasmBudgetReport> {
    let profile = if policy.zero_js {
        WasmProfile::ZeroJs
    } else {
        WasmProfile::Generic
    };
    analyze_wasm_budgets_with_profile(wasm_bytes, profile, policy, top_n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_u32_leb(mut n: u32, out: &mut Vec<u8>) {
        loop {
            let mut byte = (n & 0x7f) as u8;
            n >>= 7;
            if n != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if n == 0 {
                break;
            }
        }
    }

    fn push_section(wasm: &mut Vec<u8>, id: u8, payload: &[u8]) {
        wasm.push(id);
        encode_u32_leb(payload.len() as u32, wasm);
        wasm.extend_from_slice(payload);
    }

    fn wasm_header() -> Vec<u8> {
        vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]
    }

    #[test]
    fn test_section_breakdown_and_zero_js_violation_on_real_wasm() {
        let mut wasm = wasm_header();
        push_section(&mut wasm, 1, &[0x01, 0x60, 0x00, 0x00]); // type () -> ()
        let mut imp = vec![0x01]; // 1 import
        imp.push(3);
        imp.extend_from_slice(b"wbg");
        let name = b"__wbindgen_throw";
        imp.push(name.len() as u8);
        imp.extend_from_slice(name);
        imp.extend_from_slice(&[0x00, 0x00]); // func, type 0
        push_section(&mut wasm, 2, &imp);
        push_section(&mut wasm, 3, &[0x01, 0x00]); // 1 func, type 0
        push_section(&mut wasm, 10, &[0x01, 0x03, 0x00, 0x00, 0x0b]); // body: 0 locals, unreachable, end

        let policy = HostImportPolicy {
            zero_js: true,
            allowlist: vec![],
        };
        let report = analyze_wasm_budgets(&wasm, &policy, 5).expect("analyze_wasm_budgets");
        // Exact byte accounting: preamble + all sections == total_bytes
        assert_eq!(
            report.sections.preamble_bytes
                + report.sections.code_bytes
                + report.sections.data_bytes
                + report.sections.custom_bytes
                + report.sections.other_bytes,
            report.sections.total_bytes
        );
        assert_eq!(report.sections.total_bytes, wasm.len());
        assert_eq!(report.artifact_sha256.len(), 64);
        assert!(report.sections.gzip_bytes > 0);
        assert_eq!(report.top_functions.len(), 1);
        assert_eq!(report.top_functions[0].index, 1); // offset by 1 imported func
        assert_eq!(report.boundaries.unreachable_count, 1);
        assert_eq!(report.boundaries.source_map_status, "not_applicable");
        assert!(!report.passed);
        assert!(report
            .boundaries
            .forbidden_imports
            .iter()
            .any(|s| s == "wbg::__wbindgen_throw"));

        // Under browser-bindgen profile, the same module PASSES (no Zero-JS false positive)
        let bindgen_report = analyze_wasm_budgets_with_profile(
            &wasm,
            WasmProfile::BrowserBindgen,
            &HostImportPolicy::default(),
            5,
        )
        .expect("browser-bindgen");
        assert!(bindgen_report.passed);
    }

    #[test]
    fn test_clean_zero_js_module_with_simd_and_bulk_memory() {
        let mut wasm = wasm_header();
        push_section(&mut wasm, 1, &[0x01, 0x60, 0x00, 0x00]);
        push_section(&mut wasm, 3, &[0x01, 0x00]);
        push_section(&mut wasm, 5, &[0x01, 0x00, 0x01]); // memory min 1
        let mut body = vec![0x00]; // 0 locals
        body.extend_from_slice(&[0xfd, 0x0c]); // v128.const
        body.extend_from_slice(&[0u8; 16]);
        body.push(0x1a); // drop
        body.extend_from_slice(&[0x41, 0x00, 0x41, 0x00, 0x41, 0x00]); // i32.const 0 x3
        body.extend_from_slice(&[0xfc, 0x0b, 0x00]); // memory.fill 0
        body.push(0x0b); // end
        let mut code = vec![0x01];
        encode_u32_leb(body.len() as u32, &mut code);
        code.extend_from_slice(&body);
        push_section(&mut wasm, 10, &code);

        let policy = HostImportPolicy {
            zero_js: true,
            allowlist: vec![],
        };
        let report = analyze_wasm_budgets(&wasm, &policy, 5).expect("analyze_wasm_budgets");
        assert!(report.passed);
        assert!(report.proposals.uses_simd);
        assert!(report.proposals.uses_bulk_memory);
        assert!(!report.proposals.uses_threads_atomics);
        assert!(report.boundaries.forbidden_imports.is_empty());
        assert_eq!(report.boundaries.unreachable_count, 0);

        // Two runs are byte-identical JSON
        let j1 = serde_json::to_string(&report).expect("json 1");
        let report2 = analyze_wasm_budgets(&wasm, &policy, 5).expect("second run");
        let j2 = serde_json::to_string(&report2).expect("json 2");
        assert_eq!(j1, j2);
    }
}
