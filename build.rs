#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::env;
use std::fs;
use std::path::Path;

// #976. The testable core of this build script. `cargo test` never compiles
// `build.rs`, so anything that needs a regression test lives in `build_support.rs`,
// which the library's test target also compiles (see the bottom of `src/lib.rs`).
// These functions exist here once and only once — do not re-inline them.
include!("build_support.rs");

fn main() {
    // Embed the source revision so a binary can be checked against the tree it
    // claims to come from (see `emit_build_provenance`).
    emit_build_provenance();

    // Only watch files that actually exist, and only inside CARGO_MANIFEST_DIR.
    // A declared-but-missing path makes cargo treat this script as permanently
    // stale, so the lib and bin relink on EVERY invocation: `../assets/demo/`
    // sat here from the deleted `server/` layout until 3.36.0 and cost 55 s and
    // 265 CPU-seconds per no-op `cargo build --release` (CRUX-06). The literal
    // paths below are asserted by `rerun_if_changed_paths_exist_inside_the_tree`
    // in build_support.rs, which fails the `--lib` suite if one goes missing.
    //
    // `assets/vendor/` is deliberately NOT watched. This script creates that
    // directory and writes into it (`process_assets`), so watching it re-runs
    // the script on its own output; and it is gitignored, so in a clean CI
    // checkout it does not exist at fingerprint time and the crate rebuilt in
    // full on every run. The gate above caught that on its first CI run.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/demo/");

    // Declare custom cfg flags
    println!("cargo:rustc-check-cfg=cfg(cargo_publish)");
    println!("cargo:rustc-check-cfg=cfg(coverage)");
    println!("cargo:rustc-check-cfg=cfg(coverage_attr_stable)");
    println!("cargo:rustc-check-cfg=cfg(kani)");

    // GH-283: `coverage_attribute` was stabilized in Rust 1.94. Using
    // `#![feature(coverage_attribute)]` on 1.94+ stable triggers E0554.
    // Emit `coverage_attr_stable` so lib/bin headers can skip the feature
    // gate when the attribute is already stabilized.
    if rustc_is_at_least_1_94() {
        println!("cargo:rustc-cfg=coverage_attr_stable");
    }

    // Emit CONTRACT_* env vars from binding.yaml for #[contract] proc macro
    emit_contract_env_vars();

    // KAIZEN-0178: Generate MCP tool schema metadata from JSON files.
    // Walks `mcp_tool_schemas/` and emits one authoritative Rust module so
    // handlers cannot silently advertise empty `inputSchema`. Missing JSON →
    // `include_str!` fails at compile time (the design constraint).
    generate_mcp_tool_schemas();

    // Verify critical dependencies at build time
    verify_dependency_versions();

    // Download and compress assets for demo mode
    // Skip asset downloading during cargo publish to avoid modifying source directory
    if env::var("CARGO_FEATURE_DEMO").is_ok() && !is_publishing() {
        download_and_compress_assets();
        minify_demo_assets();
    }
}

/// GH-283: Return true when the compiler is Rust >= 1.94.
///
/// Parses `rustc --version` output (e.g. `rustc 1.94.1 (e408947bf 2026-03-25)`)
/// and compares the reported `minor` version against the 1.94 cutoff. Returns
/// false on any parse error so older compilers keep the feature gate.
fn rustc_is_at_least_1_94() -> bool {
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let Ok(output) = std::process::Command::new(rustc).arg("--version").output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let Ok(stdout) = std::str::from_utf8(&output.stdout) else {
        return false;
    };
    version_output_is_at_least_1_94(stdout)
}

/// Check if we're in a cargo publish context
fn is_publishing() -> bool {
    // During cargo publish, the package is extracted to a temp directory
    let is_publish = env::var("CARGO_PKG_VERSION").is_ok()
        && env::current_dir()
            .map(|dir| path_is_publish_dir(&dir))
            .unwrap_or(false);

    if is_publish {
        println!("cargo:rustc-cfg=cargo_publish");
    }

    is_publish
}

/// Verifies critical dependencies exist in Cargo.lock
///
/// # Panics
///
/// Panics if Cargo.lock doesn't exist or critical dependencies are missing
fn verify_dependency_versions() {
    // In a workspace, Cargo.lock is in the parent directory
    let lock_path = if Path::new("../Cargo.lock").exists() {
        "../Cargo.lock"
    } else {
        "Cargo.lock"
    };
    let lock_content = fs::read_to_string(lock_path).expect("Cargo.lock must exist");

    // Critical dependencies for your MCP server
    let critical_deps = [
        "tokio",     // Async runtime
        "serde",     // Serialization
        "minijinja", // Template engine
    ];

    for dep in &critical_deps {
        assert!(
            lock_content.contains(&format!("name = \"{dep}\"")),
            "Critical dependency {dep} not found"
        );
    }
}

fn download_and_compress_assets() {
    setup_asset_directories();
    let assets = get_asset_definitions();
    process_assets(&assets);
    set_asset_hash_env();
}

fn setup_asset_directories() {
    let vendor_dir = Path::new("assets/vendor");
    let demo_dir = Path::new("assets/demo");
    let _ = fs::create_dir_all(vendor_dir);
    let _ = fs::create_dir_all(demo_dir);
}

const fn get_asset_definitions() -> [&'static str; 2] {
    ["gridjs.min.js", "gridjs-mermaid.min.css"]
}

fn process_assets(assets: &[&str]) {
    let vendor_dir = Path::new("assets/vendor");

    for filename in assets {
        let path = vendor_dir.join(filename);
        let gz_path = vendor_dir.join(format!("{filename}.gz"));
        let hash_path = vendor_dir.join(format!("{filename}.hash"));

        // Prefer committed pre-compressed vendor assets (offline-safe, zero network calls).
        if gz_path.exists() && !path.exists() {
            continue;
        }

        if should_skip_asset(&path, &gz_path, &hash_path) {
            println!("cargo:warning=Skipping unchanged asset: {filename} (O(1) hash check)");
            continue;
        }

        ensure_asset_present(&path, &gz_path, filename);
        compress_asset(&path, &gz_path, &hash_path, filename);
    }
}

fn ensure_asset_present(path: &Path, gz_path: &Path, filename: &str) {
    if !path.exists() {
        println!("cargo:warning=Asset {filename} not found; using offline placeholder.");
        let _ = fs::write(path, b"/* Asset not present in offline build */");
        if !gz_path.exists() {
            let _ = fs::write(gz_path, b"");
        }
    }
}

fn set_asset_hash_env() {
    let hash = calculate_asset_hash();
    println!("cargo:rustc-env=ASSET_HASH={hash}");
}

fn minify_demo_assets() {
    println!("cargo:warning=Minifying demo assets...");

    let demo_dir = Path::new("../assets/demo");
    let output_dir = Path::new("assets/demo");
    let _ = fs::create_dir_all(output_dir);

    // Minify JavaScript
    minify_js_file(&demo_dir.join("app.js"), &output_dir.join("app.min.js"));

    // Minify CSS
    minify_css_file(
        &demo_dir.join("style.css"),
        &output_dir.join("style.min.css"),
    );

    // Copy other demo assets as-is
    copy_demo_asset(
        &demo_dir.join("favicon.ico"),
        &output_dir.join("favicon.ico"),
    );
}

fn minify_js_file(input_path: &Path, output_path: &Path) {
    if !input_path.exists() {
        println!(
            "cargo:warning=JavaScript file not found: {}",
            input_path.display()
        );
        return;
    }

    // O(1) optimization: Skip if unchanged
    let Some(file_name) = output_path.file_name() else {
        println!("cargo:warning=Invalid output path: no file name");
        return;
    };
    let hash_path = output_path.with_file_name(format!("{}.hash", file_name.to_string_lossy()));
    if output_path.exists() && !has_file_changed(input_path, &hash_path) {
        println!(
            "cargo:warning=Skipping unchanged JavaScript: {} (O(1) hash check)",
            input_path.display()
        );
        return;
    }

    let content = match fs::read_to_string(input_path) {
        Ok(content) => content,
        Err(e) => {
            println!("cargo:warning=Failed to read JS file: {e}");
            return;
        }
    };

    let minified = simple_js_minify(&content);

    if let Err(e) = fs::write(output_path, &minified) {
        println!("cargo:warning=Failed to write minified JS: {e}");
        return;
    }

    // Save hash for O(1) skip detection on next build
    if let Some(hash) = calculate_file_hash(input_path) {
        let _ = write_hash_file(&hash_path, &hash);
    }

    #[allow(clippy::cast_precision_loss)]
    let reduction = (1.0 - minified.len() as f64 / content.len() as f64) * 100.0;
    println!(
        "cargo:warning=Minified JavaScript: {} -> {} bytes ({:.1}% reduction)",
        content.len(),
        minified.len(),
        reduction
    );
}

fn minify_css_file(input_path: &Path, output_path: &Path) {
    if !input_path.exists() {
        println!("cargo:warning=CSS file not found: {}", input_path.display());
        return;
    }

    // O(1) optimization: Skip if unchanged
    let Some(file_name) = output_path.file_name() else {
        println!("cargo:warning=Invalid output path: no file name");
        return;
    };
    let hash_path = output_path.with_file_name(format!("{}.hash", file_name.to_string_lossy()));
    if output_path.exists() && !has_file_changed(input_path, &hash_path) {
        println!(
            "cargo:warning=Skipping unchanged CSS: {} (O(1) hash check)",
            input_path.display()
        );
        return;
    }

    let content = match fs::read_to_string(input_path) {
        Ok(content) => content,
        Err(e) => {
            println!("cargo:warning=Failed to read CSS file: {e}");
            return;
        }
    };

    let minified = simple_css_minify(&content);

    if let Err(e) = fs::write(output_path, &minified) {
        println!("cargo:warning=Failed to write minified CSS: {e}");
        return;
    }

    // Save hash for O(1) skip detection on next build
    if let Some(hash) = calculate_file_hash(input_path) {
        let _ = write_hash_file(&hash_path, &hash);
    }

    #[allow(clippy::cast_precision_loss)]
    let reduction = (1.0 - minified.len() as f64 / content.len() as f64) * 100.0;
    println!(
        "cargo:warning=Minified CSS: {} -> {} bytes ({:.1}% reduction)",
        content.len(),
        minified.len(),
        reduction
    );
}

fn copy_demo_asset(input_path: &Path, output_path: &Path) {
    if input_path.exists() {
        let _ = fs::copy(input_path, output_path);
    }
}

fn simple_js_minify(content: &str) -> String {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .collect::<Vec<_>>()
        .join(" ")
        .replace("; ", ";")
        .replace(", ", ",")
        .replace(" = ", "=")
        .replace(" + ", "+")
        .replace(" { ", "{")
        .replace(" } ", "}")
        .replace("{ ", "{")
        .replace(" }", "}")
}

fn simple_css_minify(content: &str) -> String {
    content
        .lines()
        .map(|line| {
            let line = line.trim();
            // Remove CSS comments
            if line.starts_with("/*") && line.ends_with("*/") {
                ""
            } else {
                line
            }
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("")
        .replace("; ", ";")
        .replace(": ", ":")
        .replace(", ", ",")
        .replace(" { ", "{")
        .replace(" } ", "}")
        .replace("{ ", "{")
        .replace(" }", "}")
}

fn calculate_asset_hash() -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();

    // Hash all asset files
    if let Ok(entries) = fs::read_dir("assets/vendor") {
        for entry in entries.filter_map(Result::ok) {
            if let Ok(content) = fs::read(entry.path()) {
                content.hash(&mut hasher);
            }
        }
    }

    // Also hash demo assets
    if let Ok(entries) = fs::read_dir("assets/demo") {
        for entry in entries.filter_map(Result::ok) {
            if let Ok(content) = fs::read(entry.path()) {
                content.hash(&mut hasher);
            }
        }
    }

    format!("{:x}", hasher.finish())
}

/// Write file only if content changed (avoids triggering recompilation)
fn write_if_changed(path: &Path, content: &str) -> Result<(), std::io::Error> {
    if path.exists() {
        if let Ok(existing) = fs::read_to_string(path) {
            if existing == content {
                // Content unchanged - skip write to preserve mtime
                return Ok(());
            }
        }
    }
    // Content changed or file doesn't exist - write it
    println!("cargo:warning=Writing changed file: {}", path.display());
    fs::write(path, content)
}

/// Emit CONTRACT_* env vars from contracts/binding.yaml.
///
/// Each binding with status=implemented generates a
/// `CONTRACT_<CONTRACT>_<EQUATION>=bound` env var that the
/// `#[contract]` proc macro reads at compile time.
fn emit_contract_env_vars() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    let binding_path = Path::new(&manifest_dir).join("contracts/binding.yaml");
    println!("cargo:rerun-if-changed=contracts/binding.yaml");

    if !binding_path.exists() {
        return;
    }

    let content = match fs::read_to_string(&binding_path) {
        Ok(c) => c,
        Err(_) => return,
    };

    // GH-2517: Enable fail-closed registry checks in `aprender-contracts-macros`
    // 0.80+. Any `#[contract(...)]` site whose `(contract, equation)` pair has
    // no implemented row in `contracts/binding.yaml` now fails at compile time.
    println!("cargo:rustc-env=CONTRACT_BINDING_SOURCE=binding.yaml");

    // Parse YAML manually (no serde_yaml in build.rs)
    let mut current_contract = String::new();
    let mut current_equation = String::new();
    let mut current_status = String::new();
    // AllImplemented gaps: bindings whose status is neither `implemented` nor
    // an acknowledged WIP marker. Any such binding fails the build (L1 poka-yoke).
    let mut gaps: Vec<String> = Vec::new();

    for line in content.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("- contract:") {
            emit_or_record_binding(
                &current_contract,
                &current_equation,
                &current_status,
                &mut gaps,
            );
            current_contract = rest.trim().to_string();
            current_equation.clear();
            current_status.clear();
        } else if let Some(rest) = t.strip_prefix("equation:") {
            current_equation = rest.trim().to_string();
        } else if let Some(rest) = t.strip_prefix("status:") {
            current_status = rest.trim().to_string();
        }
    }
    // Emit last
    emit_or_record_binding(
        &current_contract,
        &current_equation,
        &current_status,
        &mut gaps,
    );

    // AllImplemented (L1 poka-yoke, audit ALADR-008): the live build path now
    // enforces the in-tree `contracts/binding.yaml` on every `cargo build`.
    // This replaces the dead panic that was buried in the fast-build stub
    // branch and targeted the deprecated `../../provable-contracts` path.
    if !gaps.is_empty() {
        for g in &gaps {
            println!("cargo:warning=[contract] AllImplemented gap: {g}");
        }
        panic!(
            "[contract] AllImplemented: {} binding(s) with a disallowed status \
             (expected implemented | pending | partial). Fix the binding, mark \
             it `pending`, or remove it from contracts/binding.yaml.",
            gaps.len()
        );
    }
}

/// Emit a `=bound` env var for an implemented binding, or record an
/// AllImplemented gap for a disallowed status. `pending`/`partial` are
/// acknowledged work-in-progress and neither bind nor fail; any other value
/// (notably `not_implemented` or a typo'd status) is a gap.
fn emit_or_record_binding(contract: &str, equation: &str, status: &str, gaps: &mut Vec<String>) {
    if contract.is_empty() || equation.is_empty() {
        return;
    }
    let key = make_contract_env_key(contract, equation);
    match status {
        "implemented" => {
            println!("cargo:rustc-env={key}=bound");
            // `aprender-contracts-macros` computes the lookup key directly from
            // the literal string passed to `#[contract("<name>", ...)]`, which
            // in pmat includes `.yaml` (e.g. `pmat-core.yaml` -> `_YAML`). Emit
            // the raw `.yaml`-preserving alias alongside the stripped key.
            let raw_c = contract.to_uppercase().replace(['-', '.', ' '], "_");
            let raw_e = equation.to_uppercase().replace(['-', '.', ' '], "_");
            let raw_key = format!("CONTRACT_{raw_c}_{raw_e}");
            if raw_key != key {
                println!("cargo:rustc-env={raw_key}=bound");
            }
        }
        "pending" | "partial" => {}
        other => gaps.push(format!("{key} (status: '{other}')")),
    }
}

/// KAIZEN-0178: Build-time MCP tool schema code generation.
///
/// Reads every `mcp_tool_schemas/*.json` file, validates that it parses as
/// JSON with `{name, description, inputSchema}`, and emits
/// `$OUT_DIR/mcp_tool_schemas_gen.rs`. The emitted code exposes:
///
/// * `pub static MCP_TOOL_SCHEMAS: &[(&str, &str)]` — slice of
///   `(tool_name, raw_json_string)` for every schema file found.
/// * Per-tool `include_str!` constants so the macro layer and any
///   registration audit can reference them by tool name.
///
/// If a schema file referenced by handler code is deleted, the `include_str!`
/// it expanded to will fail with `E0432`/`E0433` style errors at compile time
/// — satisfying the "missing schema = compile error" acceptance constraint.
fn generate_mcp_tool_schemas() {
    let schema_dir = Path::new("mcp_tool_schemas");
    println!("cargo:rerun-if-changed=mcp_tool_schemas");

    if !schema_dir.exists() {
        println!("cargo:warning=mcp_tool_schemas/ not found — skipping codegen");
        return;
    }

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR must be set");
    let dest = Path::new(&out_dir).join("mcp_tool_schemas_gen.rs");

    let mut entries: Vec<(String, std::path::PathBuf)> = Vec::new();

    let Ok(read_dir) = fs::read_dir(schema_dir) else {
        println!("cargo:warning=Failed to read mcp_tool_schemas/");
        return;
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json") {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if stem.is_empty() {
                continue;
            }
            println!("cargo:rerun-if-changed={}", path.display());
            validate_tool_schema(&path, &stem);
            entries.push((stem, path));
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let code = render_tool_schema_module(&entries);
    if let Err(e) = write_if_changed(&dest, &code) {
        panic!("KAIZEN-0178: failed to write generated tool schema module: {e}");
    }
    println!(
        "cargo:warning=KAIZEN-0178: generated {} MCP tool schema(s)",
        entries.len()
    );
}

/// Validate a single schema JSON file at build time.
///
/// Enforces the invariant that every schema declares `name`,
/// `description`, and `inputSchema.type == "object"`. Mismatches panic the
/// build — the whole point is to catch bad schemas before they reach
/// runtime `tools/list`.
fn validate_tool_schema(path: &Path, stem: &str) {
    let content =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let parsed: serde_json::Value = serde_json::from_str(&content)
        .unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", path.display()));

    let name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| panic!("{}: missing `name`", path.display()));
    assert_eq!(
        name,
        stem,
        "{}: `name` field ({name}) must match file stem ({stem})",
        path.display()
    );
    assert!(
        parsed
            .get("description")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty()),
        "{}: `description` must be a non-empty string",
        path.display()
    );
    let input_schema = parsed
        .get("inputSchema")
        .unwrap_or_else(|| panic!("{}: missing `inputSchema`", path.display()));
    let ty = input_schema.get("type").and_then(|v| v.as_str());
    assert_eq!(
        ty,
        Some("object"),
        "{}: `inputSchema.type` must be \"object\"",
        path.display()
    );
}

/// Render the generated module source for a sorted list of schemas.
///
/// Emits two things:
///
/// 1. `MCP_TOOL_SCHEMAS: &[(&str, &str)]` — iterable registry.
/// 2. A `schema_const!` `macro_rules!` that maps a literal tool name to
///    its per-tool `include_str!("…/<name>.json")` constant. Referencing an
///    unknown tool name from a handler via `schema_const!("missing")`
///    expands to a non-existent arm → **compile error**, which satisfies
///    the KAIZEN-0178 acceptance constraint (removing a JSON file must
///    break the build, not degrade silently).
fn render_tool_schema_module(entries: &[(String, std::path::PathBuf)]) -> String {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    let abs_path = |path: &std::path::PathBuf| {
        path.canonicalize()
            .unwrap_or_else(|_| Path::new(&manifest_dir).join(path))
    };
    let mut out = String::new();
    out.push_str(
        "// AUTO-GENERATED by build.rs (KAIZEN-0178). Do not edit.\n\
         //\n\
         // Source of truth: `mcp_tool_schemas/<tool_name>.json`.\n\
         // Deleting a referenced schema JSON triggers a compile error via `include_str!`.\n\n",
    );
    out.push_str("/// Raw JSON contents of every MCP tool schema, keyed by tool name.\n");
    out.push_str("///\n");
    out.push_str("/// Slice entries are sorted by tool name for deterministic iteration.\n");
    out.push_str("pub static MCP_TOOL_SCHEMAS: &[(&str, &str)] = &[\n");
    for (name, path) in entries {
        out.push_str(&format!(
            "    (\"{name}\", include_str!(r\"{}\")),\n",
            abs_path(path).display()
        ));
    }
    out.push_str("];\n\n");

    // Per-tool literal lookup macro. Referencing an unknown name fails to
    // match any arm → compile error ("no rules expected the token …").
    out.push_str("/// Compile-time tool schema lookup by literal tool name.\n");
    out.push_str("///\n");
    out.push_str("/// See [`tool_metadata!`] for the public macro that wraps this.\n");
    out.push_str("#[macro_export]\n");
    out.push_str("macro_rules! __kaizen0178_schema_const {\n");
    for (name, path) in entries {
        out.push_str(&format!(
            "    (\"{name}\") => {{ include_str!(r\"{}\") }};\n",
            abs_path(path).display()
        ));
    }
    out.push_str("}\n");
    out
}

fn make_contract_env_key(contract: &str, equation: &str) -> String {
    let c = contract.to_uppercase().replace(['-', '.', ' '], "_");
    let e = equation.to_uppercase().replace(['-', '.', ' '], "_");
    // Strip .yaml suffix
    let c = c.trim_end_matches("_YAML");
    format!("CONTRACT_{c}_{e}")
}

/// Embed the exact source revision the binary was built from.
///
/// Version numbers repeat across builds, so `pmat --version` alone cannot tell a
/// fresh binary from a stale one. During v3.28.2 three separate measurements were
/// reported against binaries that did not match the tree being tested — a stale
/// artifact, a workspace build, and a lockfile build — and one of those shipped a
/// headline fix that did not work. A commit SHA plus a dirty flag makes the
/// mismatch checkable instead of a matter of trust.
///
/// Emits `unknown` when there is no git metadata, which is the normal case for a
/// crates.io tarball build; verification tooling treats `unknown` as "cannot
/// confirm" rather than as a pass.
fn emit_build_provenance() {
    // A BUILDER CAN SUPPLY THE COMMIT. The `.crate` tarball carries no `.git`,
    // so a registry build has nothing to read and — before #1350 — printed
    // `unknown` twice. `PMAT_BUILD_SHA=<sha>` lets whoever BUILDS the archive
    // supply the one fact it otherwise cannot have.
    //
    // It is the BUILDER'S, not the publisher's, and an earlier version of this
    // comment said otherwise: build.rs runs at the CONSUMER's build, and nothing
    // build.rs writes ends up in the .crate, so a variable set during
    // `cargo publish` reaches nobody. A CI job or a fleet install that builds
    // from the archive CAN set it. Making a PUBLISH bake its own commit needs a
    // committed marker file inside the tarball, which is #1354.
    let baked = std::env::var("PMAT_BUILD_SHA")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let git_sha = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    // `--porcelain` prints one line per modified path; empty means clean.
    let git_dirty = std::process::Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            if String::from_utf8_lossy(&o.stdout).trim().is_empty() {
                "clean"
            } else {
                "dirty"
            }
        });

    // THREE CASES, AND `unknown` IS NOT ONE OF THEM (#1350).
    //
    // `unknown` reads like a field that failed to populate, so a registry build
    // and a broken git build were indistinguishable — and `pmat 3.40.0` names two
    // different CLIs (#1349), which is exactly when the reader needs to tell them
    // apart. Each case now states what is true.
    let (sha, dirty, source) = match (git_sha, baked) {
        (Some(sha), _) => (
            sha,
            git_dirty.unwrap_or("unavailable").to_string(),
            "git checkout".to_string(),
        ),
        (None, Some(sha)) => (
            sha,
            "unavailable (source archive)".to_string(),
            "source archive; commit supplied by the builder (PMAT_BUILD_SHA)".to_string(),
        ),
        (None, None) => (
            "unavailable (source archive: a .crate tarball carries no git metadata)".to_string(),
            "unavailable (source archive)".to_string(),
            "source archive".to_string(),
        ),
    };

    println!("cargo:rustc-env=PMAT_GIT_SHA={sha}");
    println!("cargo:rustc-env=PMAT_GIT_DIRTY={dirty}");
    println!("cargo:rustc-env=PMAT_BUILD_SOURCE={source}");
    println!("cargo:rerun-if-env-changed=PMAT_BUILD_SHA");
    // Rebuild when the checked-out revision changes, so the embedded SHA cannot
    // go stale behind an otherwise-cached build. Resolved through git rather
    // than spelled `.git/HEAD`: in a worktree `.git` is a FILE pointing at
    // `<main>/.git/worktrees/<name>/`, so the literal path does not exist, cargo
    // treats the watch as permanently stale, and every worktree build recompiles
    // the whole crate (CRUX-06 — found by the gate in build_support.rs).
    // Local dev builds watch only HEAD so `git add` does not force a full-crate
    // recompile (#2430, Pillar A2). CI and release builds watch both HEAD and
    // index so PMAT_GIT_DIRTY is exact on every shipped artifact.
    let watch_index =
        std::env::var("CI").is_ok() || std::env::var("PROFILE").as_deref() == Ok("release");
    let git_watches: &[&str] = if watch_index {
        &["HEAD", "index"]
    } else {
        &["HEAD"]
    };
    println!("cargo:rerun-if-env-changed=CI");
    for name in git_watches {
        if let Some(path) = git_path(name) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

/// Where git keeps `name` for THIS checkout — `.git/HEAD` in a normal clone,
/// `<main>/.git/worktrees/<wt>/HEAD` in a worktree. `None` when not a git
/// checkout at all (a crates.io tarball), in which case there is nothing to
/// watch and the provenance is `unknown` anyway.
fn git_path(name: &str) -> Option<std::path::PathBuf> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--git-path", name])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if p.is_empty() {
        return None;
    }
    let p = std::path::PathBuf::from(p);
    p.exists().then_some(p)
}
