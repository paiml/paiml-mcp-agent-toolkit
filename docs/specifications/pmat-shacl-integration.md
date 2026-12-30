---
epic: null
status: active
vendors: []
---

# PMAT-SHACL-001: In-Process W3C SHACL 1.0 & SHACL-SPARQL Code-Quality Enforcement

- **Spec ID:** PMAT-SHACL-001
- **Tracking Issue:** `#2884` (`v3.78.0 — Next Minor`)
- **Target Crate:** `pmat` (`paiml-mcp-agent-toolkit`)
- **Upstream Engine:** `aprender-contracts` (`provable_contracts::ontology`, PVSHACL-001)
- **Status:** Approved Design (Slice S0 — Specification & Roadmap)

---

## 1. Executive Summary

`pmat` already depends on `aprender-contracts` and `aprender-contracts-macros` in `Cargo.toml`, yet its `CB-12xx` / `score` / `infra-score` checks still shell out to `Command::new("pv")`, degrading silently when `pv` is absent and lacking structured graph validation. Meanwhile, `pmat` computes rich whole-repository facts (TDG grades, AST/reference graphs, `#[contract]` bindings, Lean 4 `0-sorry` proofs, dead code, roadmap-to-GitHub bijection, `Cargo.toml` dependencies, and CLI/README metadata) that cannot easily be cross-checked across files with isolated per-file Rust checks.

**PMAT-SHACL-001** integrates `aprender-contracts`'s pure-Rust W3C SHACL 1.0 Core + SHACL-SPARQL engine **in-process** into `pmat` across two phases:

1. **Phase 1 (Repo SHACL Artifacts & In-Process Migration):** Validate repository-authored SHACL shapes and data graphs (`.shapes.yaml`, `.ttl`, `.nt`) directly via `provable_contracts::ontology` with DX-3 static safety checks, and replace existing `pv` subprocess wrappers in `CB-12xx` / README / receipt checks.
2. **Phase 2 (`pmat:` Codebase Quality RDF Graph):** Lazily project `pmat`'s 4-domain code-quality graph into canonical in-memory RDF (`https://paiml.com/ns/pmat#`), enabling built-in and custom user-authored W3C SHACL Core + SHACL-SPARQL cross-file quality invariants across `pmat comply`, `pmat score`, CLI, and MCP.

---

## 2. Non-Negotiable Architectural Invariants

Every slice implementing this specification must enforce all seven invariants (mirroring PVSHACL-001):

1. **In-Process Engine & TCB Isolation:** Call `provable_contracts::ontology` directly in-process. Zero `Command::new("pv")` subprocesses on the SHACL gate path, zero Java / Apache Jena dependencies, and zero external RDF/SPARQL crates (`oxigraph`, `sophia`, `rio_*`, `spargebra`, `oxttl` remain banned from `Cargo.toml`).
2. **Read-Only, Offline Gate Path:** `pmat comply`, `pmat shacl check|validate|explain|stats`, `pmat query --sparql`, and all SHACL MCP tools perform zero disk writes (outside explicit opt-in cache / `export-graph`) and zero network I/O. Remote `owl:imports` IRIs fail closed unless explicitly mapped to a local offline bundle.
3. **Byte-Identical Determinism:** Never iterate over `HashMap` or `HashSet` when constructing RDF triples, projection tables, SPARQL rows, or `sh:ValidationReport` graphs. Use `BTreeMap` / `BTreeSet` and canonical sorting via `Term::cmp_canonical`. Running validation twice must yield identical N-Triples SHA-256 hashes.
4. **Fail-Closed 4-Level Exit Lattice (`ShaclVerdict` / `verdict.rs`):** Mirror PVSHACL-001's exact exit lattice whenever shapes are present (on `aprender-contracts 0.83`, where `ontology::verdict::Verdict` is the 3-level `Pass=0 | Fail=1 | Unknown=2` lattice, `src/services/shacl/mod.rs` adapts `Unknown(Reason)` into `2 Malformed` vs `3 Refused` until PVSHACL-001 lands upstream):
   - `0 — Conforms`: zero `sh:Violation` results (`sh:Warning` and `sh:Info` map to `Warn` in `pmat comply`, or `Fail` under `--strict-severity`).
   - `1 — Violation`: one or more `sh:Violation` results → `Fail`.
   - `2 — Malformed`: syntax error, malformed/cyclic RDF list, invalid regex, I/O error, or step/recursion/row budget exhaustion → `Fail` (hard error).
   - `3 — Refused`: unsupported construct, static DX-3 safety violation (`SERVICE`, Update, `$this` rebinding), empty graph, or `shacl.required = true` with zero discovered shapes → `Fail` (hard error).
   - Repositories with zero discovered shapes emit `Skip` when `shacl.required = false` (default).
   - **Reconciliation with `src/cli_exit.rs`:** `pmat comply` maps all four `ShaclVerdict` outcomes into `pmat`'s standard `ExitCode` taxonomy (`Pass=0`, `Fail=1`, `AnalysisError=5` under `--strict-exits` when `Malformed`/`Refused` cannot judge conformance). Standalone `pmat shacl` subcommands expose the PVSHACL-001 4-level exit lattice (`0|1|2|3`) directly and explicitly refuse `--strict-exits` with `ExitCode::MisuseError (2)` per `contracts/verdict-hygiene-v1.yaml`.
5. **Bounded Resource Safety:** Kleene property paths (`*` / `+`), recursive shapes (`sh:node` / `sh:and` / `sh:or` / `sh:xone`), regexes, and SPARQL joins enforce deterministic step, depth, and row-count budgets, failing closed as `Malformed` rather than panicking or hanging.
6. **Anti-Gaming & Non-Vacuity:** Scoring (`pmat score`, `rust-project-score`, `infra-score`) awards SHACL credit **only** when DX-3 (`shape-check`) passes, validation returns `Conforms`, and DX-5 telemetry proves non-vacuous focus-node coverage (`focus_nodes > 0`).
7. **Slice Hygiene & Popperian Falsification:** Keep every implementation PR at or under `400 LOC` of production code. Every built-in check and shape ships with both a positive test and a 1-triple planted-defect red falsifier proving that a single-triple mutation flips `sh:conforms` from `true` to `false` with the exact expected `sh:sourceConstraintComponent`.

---

## 3. Integration Architecture & Adapter Seam

Introduce `src/services/shacl/` behind a thin trait seam (`ShaclEngine`) so `pmat` compiles cleanly against `aprender-contracts 0.83` today and upgrades seamlessly as `aprender` publishes PVSHACL-001 Phase R1 (Full Core + native `.ttl`) and Phase R2 (Full SHACL-SPARQL + DX-1/3/5):

```
src/services/shacl/
├── mod.rs              # ShaclEngine trait, Verdict, ValidationOutput, Budgets, Config
├── engine_ontology.rs  # In-process adapter over provable_contracts::ontology
├── discovery.rs        # Convention + pmat.toml [shacl] shape/data discovery
├── projector/
│   ├── mod.rs          # Lazy slice-scoped pmat: RDF projector + content-addressed cache
│   ├── contracts.rs    # contracts slice (YAML, #[contract], Lean 4, Kani, L1-L5)
│   ├── code.rs         # code slice (crates, modules, functions, TDG, dead code, deps)
│   ├── governance.rs   # governance slice (roadmap YAML, issues, milestones, work contracts)
│   └── artifacts.rs    # artifacts slice (README, clap CLI AST, receipts, .apr metadata)
├── builtin_shapes/     # Canonical .ttl shapes for CB-2204..CB-2207 + planted-defect fixtures
└── telemetry.rs        # DX-1 explain, DX-3 static check, DX-5 deterministic JSON stats
```

### Capability Progression Across `aprender-contracts` Versions

| `aprender-contracts` Milestone | Capabilities Enabled in `pmat` |
| :--- | :--- |
| **`0.83` (Current)** | In-process `rdf`, `ntriples`, `turtle`, `shapes` (ONT-001 YAML subset), `verdict`, `readme`, `receipts`, `extract`, `sigma`; replaces `pv` subprocesses in `CB-12xx`. |
| **PVSHACL-001 R1 (`0.84+`)** | All 29 W3C §4 SHACL Core components, native `.ttl` shapes, `index.rs` SPO/POS/OSP + RDFS closure, `path.rs` all 7 property paths (`sh:oneOrMorePath` etc.), canonical W3C `sh:ValidationReport`. |
| **PVSHACL-001 R2 (`0.84+`)** | Full W3C SHACL-SPARQL (`SELECT`/`ASK`, Appendix A `$this`/`$PATH` pre-binding, §6 `sh:ConstraintComponent`), DX-1 `shape-explain`, DX-3 `shape-check`, DX-5 `shape-stats`. |

---

## 4. The `pmat:` RDF Vocabulary (`https://paiml.com/ns/pmat#`)

Phase 2 projects `pmat`'s existing indices lazily on demand. Before projecting, `ShaclEngine` inspects the target classes and predicates referenced by active shapes and projects **only** the required namespace slices, backed by a content-addressed cache keyed by file hashes. `pmat shacl export-graph [--slices ...] [--format nt|ttl]` emits deterministic graph snapshots for CI inspection and debugging.

| Slice | RDF Classes | Key Predicates |
| :--- | :--- | :--- |
| **`contracts`** | `pmat:Contract`, `pmat:Equation`, `pmat:Binding`, `pmat:LeanTheorem`, `pmat:KaniHarness` | `pmat:bindsFunction`, `pmat:bindsEquation`, `pmat:verificationLevel`, `pmat:provedBy`, `pmat:hasSorry`, `pmat:axiomClean`, `pmat:mustContract`, `pmat:contractPath` |
| **`code`** | `pmat:Crate`, `pmat:Module`, `pmat:Function` | `pmat:tdgGrade`, `pmat:tdgScore`, `pmat:cyclomatic`, `pmat:cognitive`, `pmat:isDeadCode`, `pmat:isPublic`, `pmat:calls`, `pmat:dependsOn`, `pmat:layerTier`, `pmat:sourceFile` |
| **`governance`** | `pmat:RoadmapItem`, `pmat:WorkContract`, `pmat:Issue`, `pmat:Milestone` | `pmat:status`, `pmat:milestone`, `pmat:hasFalsifier`, `pmat:hasAllowSuppression`, `pmat:workspaceVersion`, `pmat:tracksIssue` |
| **`artifacts`** | `pmat:ReadmeDoc`, `pmat:CliCommand`, `pmat:ReleaseReceipt`, `pmat:AprModel` | `pmat:documentsCommand`, `pmat:definesCommand`, `pmat:declaredVersion`, `pmat:repoUrl`, `pmat:sha256`, `pmat:artifactPath` |

---

## 5. `pmat comply` Check Catalog (`CB-2200`–`CB-2209`)

Existing fast Rust `CB-*` checks remain intact. `CB-2200`–`CB-2209` add declarative SHACL gates and replace fragile `pv` subprocess wrappers:

| Check ID | Name | Phase | Behavior & Fail-Closed Semantics |
| :--- | :--- | :--- | :--- |
| `CB-2200` | SHACL Static Safety (DX-3) | Phase 1 | Runs `shape-check` on all discovered shapes: syntax, RDF list well-formedness, prefixes, regex compilation, Appendix A pre-binding safety (`SERVICE`/Update/`$this` mutation → `3 Refused` → `Fail`). |
| `CB-2201` | Repo SHACL Artifact Validation | Phase 1 | Validates discovered `(shapes, data)` pairs (`.shapes.yaml`, `.ttl`, `.nt`) via `ShaclEngine` using the strict 4-level exit lattice. |
| `CB-2202` | SHACL Anti-Vacuity & Determinism | Phase 1 | Enforces `DX-5 focus_nodes > 0` for active shapes and verifies dual-run N-Triples SHA-256 byte-identity. |
| `CB-2203` | In-Process Ontology Parity | Phase 1 | Migrates `CB-12xx` / README / release-receipt checks from `Command::new("pv")` to direct `provable_contracts::ontology` calls (zero external binary required). |
| `CB-2204` | Contract-to-Proof-to-Symbol Closure | Phase 2 | Built-in SHACL-SPARQL rule: every L4+ `#[contract]` / `#[must_contract]` function binds to a live (`pmat:isDeadCode false`) symbol, an existing YAML equation, and a `0-sorry` Lean 4 theorem (`pmat:hasSorry false`). |
| `CB-2205` | Architecture & Dependency Layering | Phase 2 | Built-in SHACL Core (`sh:oneOrMorePath pmat:dependsOn`) rule: no lower-tier crate transitively depends on a higher-tier crate or any banned TCB crate (e.g., `oxigraph`, `sophia`). |
| `CB-2206` | Docs & CLI Surface Honesty | Phase 2 | Built-in SHACL-SPARQL rule: every CLI subcommand/flag documented in `README.md` exists in the live `pmat:CliCommand` graph, and crate README/Cargo metadata match workspace version & repo URL. |
| `CB-2207` | Roadmap-Ticket-Contract Coherence | Phase 2 | Built-in SHACL-SPARQL rule: every active roadmap/work contract links to a valid milestone, carries a non-vacuous falsifier, and meets TDG/complexity thresholds without `#[allow]` suppression drift. |
| `CB-2208` | Custom Repo Policy Shapes | Phase 2 | Evaluates user-authored `.pmat/shapes/*.ttl` shapes against the lazily-projected `pmat:` codebase graph. |
| `CB-2209` | Planted-Defect Falsifier Audit | Phase 2 | Verifies that built-in and registered custom shapes carry 1-triple planted-defect fixtures that flip `sh:conforms` from `true` to `false`. |

---

## 6. Discovery, Configuration & Scoring

### 6.1 Discovery (`contracts/` + `.pmat/` + `pmat.toml`)

1. **Convention paths (auto-discovered):**
   - Repo artifact shapes: `contracts/**/*.shapes.yaml`, `contracts/**/*.shapes.ttl`, `contracts/shapes/*.ttl`
   - Codebase quality policy shapes: `.pmat/shapes/*.ttl`
2. **Explicit overrides (`pmat.toml`):**
   ```toml
   [shacl]
   required = false           # true => fail instead of Skip when 0 shapes exist
   strict_severity = false    # true => sh:Warning and sh:Info fail the gate
   max_steps = 100000         # Kleene path & join budget
   max_depth = 32             # recursive sh:node / logical shape depth cap
   max_rows = 50000           # SPARQL solution row cap

   [[shacl.targets]]
   shapes = "contracts/site.shapes.yaml"
   data = "build/site.nt"
   ```

### 6.2 Scoring Integration (`pmat score`, `rust-project-score`, `infra-score`)

- Full SHACL score credit requires: `CB-2200` (`DX-3`) PASS + `CB-2201` (`Conforms`) PASS + `CB-2202` (`focus_nodes > 0`) PASS.
- Vacuous shapes (`focus_nodes == 0`) award **0 points**.
- Any `Violation` (`1`), `Malformed` (`2`), or `Refused` (`3`) deducts points and surfaces the exact `sh:sourceShape` and `sh:sourceConstraintComponent` in score diagnostics.

---

## 7. CLI & MCP Surfaces

### 7.1 CLI Subcommands

```sh
# Static safety & Appendix A pre-binding check (DX-3)
pmat shacl check [--shapes <path>]

# Validate repo artifacts or projected pmat: codebase graph
pmat shacl validate [--shapes <path>] [--data <path> | --codebase] \
  [--format nt|ttl|json] [--strict-severity]

# Deterministic target, path, and SPARQL BGP join plan (DX-1)
pmat shacl explain --shapes <path> [--data <path> | --codebase]

# Deterministic JSON graph & evaluation telemetry (DX-5)
pmat shacl stats --shapes <path> [--data <path> | --codebase]

# Export canonical lazily-projected pmat: RDF graph snapshot
pmat shacl export-graph [--slices contracts,code,governance,artifacts] \
  [--format nt|ttl] [--output <path>]

# Bounded read-only SPARQL SELECT/ASK over the pmat: codebase graph
pmat query --sparql "<SELECT|ASK query>" [--format json|table]
```

### 7.2 Read-Only Budgeted MCP Tools

All four MCP tools are strictly **read-only, offline, and bounded** by `[shacl]` step/depth/row budgets, and run DX-3 static validation before execution:

| MCP Tool | Purpose | Output |
| :--- | :--- | :--- |
| `pmat_shacl_check` | Run DX-3 static safety & pre-binding validation on shapes | Exit code (`0\|2\|3`), structured diagnostics |
| `pmat_shacl_validate` | Validate repo data graph or projected `pmat:` codebase graph | Exit code (`0\|1\|2\|3`), JSON `ValidationReport`, DX-5 stats |
| `pmat_shacl_explain` | Emit DX-1 target resolution, path plan, and BGP join order | Deterministic plan JSON |
| `pmat_shacl_query` | Execute bounded `SELECT`/`ASK` over `pmat:` graph (refuses `SERVICE`/Update) | Deterministic sorted rows JSON + DX-5 telemetry |

---

## 8. Built-In Starter Shapes & Planted-Defect Falsification Matrix

Every built-in shape ships with a positive fixture (`sh:conforms true`) and a 1-triple planted-defect red falsifier (`sh:conforms false` with exact `sh:sourceConstraintComponent`):

| Check | Built-In Shape (`builtin_shapes/`) | Key W3C Mechanism | 1-Triple Planted Defect | Expected Component |
| :--- | :--- | :--- | :--- | :--- |
| `CB-2204` | `contract-proof-closure.ttl` | `sh:sparql` (`SELECT` + `$this`) | Flip `pmat:hasSorry` from `false` to `true` (or `pmat:isDeadCode` to `true`) | `sh:SPARQLConstraintComponent` |
| `CB-2205` | `architecture-layering.ttl` | `sh:oneOrMorePath pmat:dependsOn` + `sh:not` / `sh:in` | Add 1 transitive `pmat:dependsOn` edge to a higher tier or banned TCB crate | `sh:NotConstraintComponent` |
| `CB-2206` | `docs-cli-honesty.ttl` | `sh:sparql` (`FILTER NOT EXISTS`) | Add 1 `pmat:documentsCommand` triple for a nonexistent CLI flag | `sh:SPARQLConstraintComponent` |
| `CB-2207` | `roadmap-coherence.ttl` | `sh:minCount 1` + `sh:sparql` | Remove `pmat:milestone` or flip `pmat:hasFalsifier` to `false` | `sh:MinCountConstraintComponent` / `sh:SPARQLConstraintComponent` |

---

## 9. Phased Delivery Plan (Ordered Slices, `<= 400 LOC` Prod / PR)

Do not begin Slice S1 until `pmat 3.77.0` is tagged/published and Slice S1 is explicitly authorized.

| Slice | Target `aprender-contracts` | Scope | Exit Gate |
| :--- | :--- | :--- | :--- |
| **S0** | `0.83` | Author `docs/specifications/pmat-shacl-integration.md` + roadmap issue `#2884` (`v3.78.0 — Next Minor`) + synced `docs/roadmaps/entries/GH-2884.yaml`. | `pmat comply check --checks CB-2115` PASS; 2/2 independent reviews PASS. |
| **S1** | `0.83` | Implement `src/services/shacl/{mod,engine_ontology,discovery}.rs` adapter seam over `provable_contracts::ontology`; land `CB-2200`–`CB-2203`; replace `Command::new("pv")` wrappers in `CB-12xx`. | Offline tests pass with `PATH` stripped of `pv`; 1-triple red tests verify `0\|1\|2\|3` exit lattice. |
| **S2** | `0.83` → R1 | Add `pmat shacl check\|validate\|explain\|stats` CLI, `pmat.toml` `[shacl]` config, and anti-gaming scoring hooks in `pmat score` / `rust-project-score` / `infra-score`. | Dual-run SHA-256 determinism test passes; vacuous shape scores 0. |
| **S3** | R1 (`0.84+`) | Upgrade `engine_ontology.rs` to full PVSHACL-001 R1 (29 Core components, native `.ttl`, `path.rs`); implement lazy 4-domain `pmat:` projector + content-addressed cache + `export-graph`; land `CB-2205` & `CB-2208`. | Byte-identical `.nt` export across runs; `CB-2205` transitive path falsifier flips `Conforms` → `Violation`. |
| **S4** | R2 (`0.84+`) | Upgrade `engine_ontology.rs` to full PVSHACL-001 R2 (SHACL-SPARQL, Appendix A pre-binding, DX-1/3/5); land `CB-2204`, `CB-2206`, `CB-2207`, `CB-2209` + `pmat query --sparql`. | All 4 built-in shapes pass positive + 1-triple red falsifiers asserting exact `sh:sourceConstraintComponent`. |
| **S5** | R2 | Wire the 4 read-only offline budgeted MCP tools (`pmat_shacl_check`, `pmat_shacl_validate`, `pmat_shacl_explain`, `pmat_shacl_query`). | MCP tests prove zero writes, zero network, and exit `3 Refused` on `SERVICE`/Update/`$this` rebinding. |

---

## 10. Verification & Definition of Done

PMAT-SHACL-001 is complete when all commands below exit `0` on `master` with zero warnings and zero skipped tests:

```sh
# 1. Zero external RDF/SPARQL crate leakage in pmat TCB
! git grep -n -E 'oxigraph|sophia|rio_|spargebra|oxttl' Cargo.toml

# 2. Zero pv subprocesses remaining in SHACL or migrated CB-12xx ontology gate paths
! git grep -n 'Command::new("pv")' src/services/shacl/ src/cli/handlers/comply_handlers/check_handlers/check_provable_contracts.rs

# 3. Full SHACL adapter, projector, built-in shape, falsifier, and MCP tests
cargo test --lib services::shacl
cargo test --lib comply_handlers::check_handlers::check_shacl

# 4. Self-compliance & determinism check
pmat comply check --checks CB-2200,CB-2201,CB-2202,CB-2203,CB-2204,CB-2205,CB-2206,CB-2207,CB-2208,CB-2209
pmat shacl export-graph --format nt --output g1.nt && \
  pmat shacl export-graph --format nt --output g2.nt && \
  cmp -s g1.nt g2.nt
```
