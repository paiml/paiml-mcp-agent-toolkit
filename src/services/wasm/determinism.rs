#![cfg_attr(coverage_nightly, coverage(off))]
//! Static WASM determinism & baked-simulation verifier (`#2429`).
//!
//! Analyzes raw `.wasm` bytes using `wasmparser` without requiring DWARF or a
//! `name` custom section:
//! - Import-level nondeterminism detection with `wasm-bindgen` hash suffix
//!   normalization (`__wbg_<ident>_<hex>` -> `<ident>`).
//! - Opcode-level nondeterminism detection (relaxed-SIMD, threads/atomics,
//!   shared memory).
//! - Always returns a concrete `Deterministic` or `Nondeterministic` verdict
//!   on both stripped and named binaries; `name_section_present` separately
//!   records whether internal symbol names were present.
//! - Baked-simulation manifest SHA-256 & seed-declaration verifier.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use wasmparser::{Operator, Parser, Payload};

/// Concrete determinism verdict for a WASM binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasmDeterminismVerdict {
    Deterministic,
    Nondeterministic,
}

/// Source category of a nondeterminism finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NondeterminismKind {
    RngImport,
    ClockImport,
    HostEnvImport,
    RelaxedSimdOpcode,
    ThreadsAtomicsOpcode,
    SharedMemory,
}

/// Single nondeterminism finding with normalized symbol and remediation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NondeterminismFinding {
    pub kind: NondeterminismKind,
    pub module: String,
    pub symbol: String,
    pub normalized_symbol: String,
    pub reason: String,
    pub remediation: String,
}

/// Complete determinism report for a `.wasm` binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WasmDeterminismReport {
    pub verdict: WasmDeterminismVerdict,
    pub artifact_sha256: String,
    pub name_section_present: bool,
    pub import_count: usize,
    pub relaxed_simd_detected: bool,
    pub threads_atomics_detected: bool,
    pub shared_memory_detected: bool,
    pub findings: Vec<NondeterminismFinding>,
}

/// Baked-simulation manifest structure (`wasm-manifest.json` or similar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakedSimManifest {
    pub wasm_sha256: String,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub seeds: Vec<u64>,
    #[serde(default)]
    pub artifact: Option<String>,
}

/// Result of verifying a `.wasm` binary against a baked-simulation manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakedSimVerification {
    pub passed: bool,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub sha256_matches: bool,
    pub seed_declared: bool,
    pub issues: Vec<String>,
}

/// Normalize `wasm-bindgen` hashed import names to their base JS identifier.
///
/// Examples:
/// - `__wbg_random_2c3e1a9b` -> `random`
/// - `__wbg_now_8f4a21c0` -> `now`
/// - `__wbg_getRandomValues_3aa56aa6edec874c` -> `getRandomValues`
/// - `__wbindgen_describe_1234abcd` -> `describe`
/// - `Math.random` -> `Math.random`
#[must_use]
pub fn normalize_bindgen_import(name: &str) -> String {
    let stripped = name
        .strip_prefix("__wbg_")
        .or_else(|| name.strip_prefix("__wbindgen_"));
    let Some(rest) = stripped else {
        return name.to_string();
    };
    if let Some((head, tail)) = rest.rsplit_once('_') {
        if !head.is_empty() && tail.len() >= 4 && tail.bytes().all(|b| b.is_ascii_hexdigit()) {
            return head.to_string();
        }
    }
    rest.to_string()
}

fn classify_import(module: &str, name: &str) -> Option<NondeterminismFinding> {
    let normalized = normalize_bindgen_import(name);
    let lower = normalized.to_ascii_lowercase();
    let full = format!("{module}.{normalized}").to_ascii_lowercase();

    let (kind, reason, remediation) = if is_rng_import(&lower, &full) {
        (
            NondeterminismKind::RngImport,
            format!("Nondeterministic entropy/RNG import `{module}::{name}` (normalized `{normalized}`)"),
            "Inject an explicit seeded PRNG (e.g., ChaCha8/PCG) instead of host RNG",
        )
    } else if is_clock_import(&lower, &full) {
        (
            NondeterminismKind::ClockImport,
            format!("Nondeterministic wall-clock/timer import `{module}::{name}` (normalized `{normalized}`)"),
            "Pass simulation ticks/timestamps as explicit inputs instead of reading host clocks",
        )
    } else if is_host_env_import(&lower) {
        (
            NondeterminismKind::HostEnvImport,
            format!("Host environment import `{module}::{name}` (normalized `{normalized}`)"),
            "Pass configuration explicitly rather than reading host environment variables",
        )
    } else {
        return None;
    };

    Some(NondeterminismFinding {
        kind,
        module: module.to_string(),
        symbol: name.to_string(),
        normalized_symbol: normalized,
        reason,
        remediation: remediation.to_string(),
    })
}

fn is_rng_import(lower: &str, full: &str) -> bool {
    matches!(
        lower,
        "random" | "getrandomvalues" | "getrandom" | "random_get" | "math.random"
    ) || full.contains("math.random")
        || full.contains("crypto.getrandomvalues")
}

fn is_clock_import(lower: &str, full: &str) -> bool {
    matches!(
        lower,
        "now" | "date.now" | "performance.now" | "clock_time_get" | "gettime"
    ) || full.contains("date.now")
        || full.contains("performance.now")
}

fn is_host_env_import(lower: &str) -> bool {
    matches!(lower, "environ_get" | "environ_sizes_get")
}

fn is_relaxed_simd_op(op: &Operator<'_>) -> bool {
    matches!(
        op,
        Operator::I8x16RelaxedSwizzle
            | Operator::I32x4RelaxedTruncF32x4S
            | Operator::I32x4RelaxedTruncF32x4U
            | Operator::I32x4RelaxedTruncF64x2SZero
            | Operator::I32x4RelaxedTruncF64x2UZero
            | Operator::F32x4RelaxedMadd
            | Operator::F32x4RelaxedNmadd
            | Operator::F64x2RelaxedMadd
            | Operator::F64x2RelaxedNmadd
            | Operator::I8x16RelaxedLaneselect
            | Operator::I16x8RelaxedLaneselect
            | Operator::I32x4RelaxedLaneselect
            | Operator::I64x2RelaxedLaneselect
            | Operator::F32x4RelaxedMin
            | Operator::F32x4RelaxedMax
            | Operator::F64x2RelaxedMin
            | Operator::F64x2RelaxedMax
            | Operator::I16x8RelaxedQ15mulrS
            | Operator::I16x8RelaxedDotI8x16I7x16S
            | Operator::I32x4RelaxedDotI8x16I7x16AddS
    )
}

fn is_atomic_op(op: &Operator<'_>) -> bool {
    matches!(
        op,
        Operator::MemoryAtomicNotify { .. }
            | Operator::MemoryAtomicWait32 { .. }
            | Operator::MemoryAtomicWait64 { .. }
            | Operator::AtomicFence { .. }
            | Operator::I32AtomicLoad { .. }
            | Operator::I64AtomicLoad { .. }
            | Operator::I32AtomicLoad8U { .. }
            | Operator::I32AtomicLoad16U { .. }
            | Operator::I64AtomicLoad8U { .. }
            | Operator::I64AtomicLoad16U { .. }
            | Operator::I64AtomicLoad32U { .. }
            | Operator::I32AtomicStore { .. }
            | Operator::I64AtomicStore { .. }
            | Operator::I32AtomicStore8 { .. }
            | Operator::I32AtomicStore16 { .. }
            | Operator::I64AtomicStore8 { .. }
            | Operator::I64AtomicStore16 { .. }
            | Operator::I64AtomicStore32 { .. }
            | Operator::I32AtomicRmwAdd { .. }
            | Operator::I64AtomicRmwAdd { .. }
            | Operator::I32AtomicRmwSub { .. }
            | Operator::I64AtomicRmwSub { .. }
            | Operator::I32AtomicRmwAnd { .. }
            | Operator::I64AtomicRmwAnd { .. }
            | Operator::I32AtomicRmwOr { .. }
            | Operator::I64AtomicRmwOr { .. }
            | Operator::I32AtomicRmwXor { .. }
            | Operator::I64AtomicRmwXor { .. }
            | Operator::I32AtomicRmwXchg { .. }
            | Operator::I64AtomicRmwXchg { .. }
            | Operator::I32AtomicRmwCmpxchg { .. }
            | Operator::I64AtomicRmwCmpxchg { .. }
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

struct DeterminismScanState {
    name_section_present: bool,
    import_count: usize,
    relaxed_simd_detected: bool,
    threads_atomics_detected: bool,
    shared_memory_detected: bool,
    findings: Vec<NondeterminismFinding>,
}

impl DeterminismScanState {
    fn new() -> Self {
        Self {
            name_section_present: false,
            import_count: 0,
            relaxed_simd_detected: false,
            threads_atomics_detected: false,
            shared_memory_detected: false,
            findings: Vec::new(),
        }
    }

    fn scan_body(&mut self, body: wasmparser::FunctionBody<'_>) -> Result<()> {
        let mut reader = body
            .get_operators_reader()
            .map_err(|e| anyhow!("invalid wasm function body: {e}"))?;
        while !reader.eof() {
            let op = reader
                .read()
                .map_err(|e| anyhow!("invalid wasm opcode: {e}"))?;
            if is_relaxed_simd_op(&op) {
                self.relaxed_simd_detected = true;
            }
            if is_atomic_op(&op) {
                self.threads_atomics_detected = true;
            }
        }
        Ok(())
    }

    fn push_opcode_findings(&mut self) {
        if self.relaxed_simd_detected {
            self.findings.push(NondeterminismFinding {
                kind: NondeterminismKind::RelaxedSimdOpcode,
                module: "<opcode>".to_string(),
                symbol: "relaxed_simd".to_string(),
                normalized_symbol: "relaxed_simd".to_string(),
                reason: "Relaxed-SIMD opcodes have architecture-dependent NaN/rounding semantics"
                    .to_string(),
                remediation: "Compile without +relaxed-simd for bit-exact cross-CPU determinism"
                    .to_string(),
            });
        }
        if self.threads_atomics_detected {
            self.findings.push(NondeterminismFinding {
                kind: NondeterminismKind::ThreadsAtomicsOpcode,
                module: "<opcode>".to_string(),
                symbol: "atomics".to_string(),
                normalized_symbol: "atomics".to_string(),
                reason:
                    "WebAssembly atomic/thread opcodes introduce thread scheduling nondeterminism"
                        .to_string(),
                remediation: "Run baked simulations single-threaded without +atomics".to_string(),
            });
        }
        if self.shared_memory_detected {
            self.findings.push(NondeterminismFinding {
                kind: NondeterminismKind::SharedMemory,
                module: "<memory>".to_string(),
                symbol: "shared_memory".to_string(),
                normalized_symbol: "shared_memory".to_string(),
                reason: "Shared linear memory enables concurrent cross-worker mutations"
                    .to_string(),
                remediation: "Use non-shared linear memory for deterministic simulations"
                    .to_string(),
            });
        }
    }
    fn scan_imports(&mut self, reader: wasmparser::ImportSectionReader<'_>) -> Result<()> {
        for imp in reader.into_imports() {
            let imp = imp.map_err(|e| anyhow!("wasm import error: {e}"))?;
            self.import_count += 1;
            if let Some(finding) = classify_import(imp.module, imp.name) {
                self.findings.push(finding);
            }
        }
        Ok(())
    }

    fn scan_memories(&mut self, reader: wasmparser::MemorySectionReader<'_>) -> Result<()> {
        for mem in reader {
            let mem = mem.map_err(|e| anyhow!("wasm memory error: {e}"))?;
            if mem.shared {
                self.shared_memory_detected = true;
            }
        }
        Ok(())
    }

    fn scan_custom(&mut self, reader: wasmparser::CustomSectionReader<'_>) {
        if reader.name() == "name" {
            self.name_section_present = true;
        }
    }

    fn scan_payload(&mut self, payload: Payload<'_>) -> Result<()> {
        match payload {
            Payload::ImportSection(reader) => self.scan_imports(reader),
            Payload::MemorySection(reader) => self.scan_memories(reader),
            Payload::CustomSection(reader) => {
                self.scan_custom(reader);
                Ok(())
            }
            Payload::CodeSectionEntry(body) => self.scan_body(body),
            _ => Ok(()),
        }
    }
}

/// Analyze a raw `.wasm` binary for static determinism.
///
/// Works identically on stripped binaries (without a `name` custom section)
/// and named binaries because imports and opcodes always survive stripping.
pub fn analyze_determinism(bytes: &[u8]) -> Result<WasmDeterminismReport> {
    wasmparser::validate(bytes).map_err(|e| anyhow!("invalid wasm binary: {e}"))?;

    let mut state = DeterminismScanState::new();
    for payload in Parser::new(0).parse_all(bytes) {
        let payload = payload.map_err(|e| anyhow!("wasm parse error: {e}"))?;
        state.scan_payload(payload)?;
    }

    state.push_opcode_findings();
    let verdict = if state.findings.is_empty() {
        WasmDeterminismVerdict::Deterministic
    } else {
        WasmDeterminismVerdict::Nondeterministic
    };

    Ok(WasmDeterminismReport {
        verdict,
        artifact_sha256: sha256_hex(bytes),
        name_section_present: state.name_section_present,
        import_count: state.import_count,
        relaxed_simd_detected: state.relaxed_simd_detected,
        threads_atomics_detected: state.threads_atomics_detected,
        shared_memory_detected: state.shared_memory_detected,
        findings: state.findings,
    })
}

/// Verify a `.wasm` binary against a baked-simulation JSON manifest.
pub fn verify_baked_sim_manifest(
    manifest_path: &Path,
    wasm_bytes: &[u8],
) -> Result<BakedSimVerification> {
    let raw = std::fs::read_to_string(manifest_path)
        .map_err(|e| anyhow!("failed to read manifest {}: {e}", manifest_path.display()))?;
    let manifest: BakedSimManifest = serde_json::from_str(&raw)
        .map_err(|e| anyhow!("invalid manifest JSON {}: {e}", manifest_path.display()))?;
    Ok(verify_baked_sim_manifest_struct(&manifest, wasm_bytes))
}

/// Pure manifest verification helper (usable without filesystem I/O).
#[must_use]
pub fn verify_baked_sim_manifest_struct(
    manifest: &BakedSimManifest,
    wasm_bytes: &[u8],
) -> BakedSimVerification {
    let actual_sha256 = sha256_hex(wasm_bytes);
    let expected_sha256 = manifest.wasm_sha256.to_ascii_lowercase();
    let sha256_matches = actual_sha256 == expected_sha256;
    let seed_declared = manifest.seed.is_some() || !manifest.seeds.is_empty();

    let mut issues = Vec::new();
    if !sha256_matches {
        issues.push(format!(
            "SHA-256 mismatch: manifest expects `{expected_sha256}`, binary is `{actual_sha256}`"
        ));
    }
    if !seed_declared {
        issues.push("Manifest declares neither `seed` nor non-empty `seeds`".to_string());
    }

    BakedSimVerification {
        passed: sha256_matches && seed_declared,
        expected_sha256,
        actual_sha256,
        sha256_matches,
        seed_declared,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_u32_leb(mut val: u32, out: &mut Vec<u8>) {
        loop {
            let mut byte = (val & 0x7f) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn push_section(buf: &mut Vec<u8>, id: u8, payload: &[u8]) {
        buf.push(id);
        encode_u32_leb(payload.len() as u32, buf);
        buf.extend_from_slice(payload);
    }

    fn encode_str(s: &str, out: &mut Vec<u8>) {
        encode_u32_leb(s.len() as u32, out);
        out.extend_from_slice(s.as_bytes());
    }

    /// Build a minimal valid stripped `.wasm` module with the given `(module, name)` func imports.
    fn build_wasm_with_imports(imports: &[(&str, &str)], extra_body_ops: &[u8]) -> Vec<u8> {
        let mut buf = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        // Type section: 1 type `() -> ()`
        push_section(&mut buf, 1, &[0x01, 0x60, 0x00, 0x00]);
        if !imports.is_empty() {
            let mut imp = Vec::new();
            encode_u32_leb(imports.len() as u32, &mut imp);
            for (m, n) in imports {
                encode_str(m, &mut imp);
                encode_str(n, &mut imp);
                imp.push(0x00); // func import
                imp.push(0x00); // type idx 0
            }
            push_section(&mut buf, 2, &imp);
        }
        // Function section: 1 local function of type 0
        push_section(&mut buf, 3, &[0x01, 0x00]);
        // Code section: 1 body
        let mut body = vec![0x00]; // 0 locals
        body.extend_from_slice(extra_body_ops);
        body.push(0x0b); // end
        let mut code = vec![0x01];
        encode_u32_leb(body.len() as u32, &mut code);
        code.extend_from_slice(&body);
        push_section(&mut buf, 10, &code);
        buf
    }

    #[test]
    fn normalize_bindgen_import_strips_hex_suffixes() {
        assert_eq!(normalize_bindgen_import("__wbg_random_2c3e1a9b"), "random");
        assert_eq!(normalize_bindgen_import("__wbg_now_8f4a21c0"), "now");
        assert_eq!(
            normalize_bindgen_import("__wbg_getRandomValues_3aa56aa6edec874c"),
            "getRandomValues"
        );
        assert_eq!(normalize_bindgen_import("Math.random"), "Math.random");
    }

    #[test]
    fn stripped_clean_wasm_is_concrete_deterministic() {
        let wasm = build_wasm_with_imports(&[("env", "log_i32")], &[0x01]); // nop
        let report = analyze_determinism(&wasm).expect("valid wasm");
        assert_eq!(report.verdict, WasmDeterminismVerdict::Deterministic);
        assert!(!report.name_section_present);
        assert!(report.findings.is_empty());
        assert_eq!(report.import_count, 1);
    }

    #[test]
    fn stripped_wasm_bindgen_hashed_imports_detected_as_nondeterministic() {
        let wasm = build_wasm_with_imports(
            &[
                ("./app_bg.js", "__wbg_random_2c3e1a9b"),
                ("./app_bg.js", "__wbg_now_8f4a21c0"),
                ("./app_bg.js", "__wbg_getRandomValues_3aa56aa6edec874c"),
            ],
            &[],
        );
        let report = analyze_determinism(&wasm).expect("valid wasm");
        assert_eq!(report.verdict, WasmDeterminismVerdict::Nondeterministic);
        assert!(!report.name_section_present);
        assert_eq!(report.findings.len(), 3);
        assert_eq!(report.findings[0].kind, NondeterminismKind::RngImport);
        assert_eq!(report.findings[1].kind, NondeterminismKind::ClockImport);
        assert_eq!(report.findings[2].kind, NondeterminismKind::RngImport);
    }

    #[test]
    fn wasi_clock_and_random_imports_detected() {
        let wasm = build_wasm_with_imports(
            &[
                ("wasi_snapshot_preview1", "clock_time_get"),
                ("wasi_snapshot_preview1", "random_get"),
            ],
            &[],
        );
        let report = analyze_determinism(&wasm).expect("valid wasm");
        assert_eq!(report.verdict, WasmDeterminismVerdict::Nondeterministic);
        assert_eq!(report.findings.len(), 2);
    }

    #[test]
    fn baked_sim_manifest_verification_checks_sha256_and_seed() {
        let wasm = build_wasm_with_imports(&[], &[]);
        let digest = sha256_hex(&wasm);
        let ok_manifest = BakedSimManifest {
            wasm_sha256: digest,
            seed: Some(42),
            seeds: vec![],
            artifact: Some("sim.wasm".to_string()),
        };
        let ok = verify_baked_sim_manifest_struct(&ok_manifest, &wasm);
        assert!(ok.passed);
        assert!(ok.sha256_matches);
        assert!(ok.seed_declared);

        let bad_manifest = BakedSimManifest {
            wasm_sha256: "0000".to_string(),
            seed: None,
            seeds: vec![],
            artifact: None,
        };
        let bad = verify_baked_sim_manifest_struct(&bad_manifest, &wasm);
        assert!(!bad.passed);
        assert!(!bad.sha256_matches);
        assert!(!bad.seed_declared);
        assert_eq!(bad.issues.len(), 2);
    }
}
