// CB-800: Mutable Collection Usage
// CB-801: Null Usage
// CB-802: Wildcard Import
//
// Included from scala_best_practices.rs — no `use` imports or `#!` attributes.

// =============================================================================
// CB-800: Mutable Collection Usage
// =============================================================================

/// Mutable collection types that should be avoided in non-local scope.
const MUTABLE_COLLECTIONS: &[&str] = &[
    "mutable.Map",
    "mutable.Set",
    "mutable.Buffer",
    "mutable.ListBuffer",
    "mutable.ArrayBuffer",
    "mutable.HashMap",
    "mutable.HashSet",
    "mutable.LinkedHashMap",
    "mutable.LinkedHashSet",
    "mutable.Queue",
    "mutable.Stack",
    "mutable.TreeMap",
    "mutable.TreeSet",
];

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
/// Detect cb800 mutable collection.
pub fn detect_cb800_mutable_collection(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_scala_lines(project_path, "CB-800", Severity::Warning, |line| {
        // Skip import lines (imports are fine)
        if line.starts_with("import ") {
            return None;
        }
        let mc = MUTABLE_COLLECTIONS.iter().find(|mc| line.contains(**mc))?;
        Some(format!(
            "Mutable collection `{mc}` — prefer immutable collections"
        ))
    })
}

// =============================================================================
// CB-801: Null Usage
// =============================================================================

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
/// Detect cb801 null usage.
pub fn detect_cb801_null_usage(project_path: &Path) -> Vec<CbPatternViolation> {
    const JAVA_INTEROP: [&str; 4] = ["@Nullable", "@javax", "@java", "JNI"];
    flag_scala_lines(project_path, "CB-801", Severity::Warning, |line| {
        // Look for `null` as a word (not inside identifiers like "nullable")
        let has_null = positions_of_word(line, "null").next().is_some();
        let is_interop = JAVA_INTEROP.iter().any(|mark| line.contains(mark));
        (has_null && !is_interop).then(|| "Null literal — use Option[T] instead".to_string())
    })
}

// =============================================================================
// CB-802: Unrestricted Wildcard Import
// =============================================================================

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
/// Detect cb802 wildcard import.
pub fn detect_cb802_wildcard_import(project_path: &Path) -> Vec<CbPatternViolation> {
    flag_scala_lines(project_path, "CB-802", Severity::Info, |line| {
        // Scala 2: import pkg._ | Scala 3: import pkg.*
        let is_wildcard =
            line.starts_with("import ") && (line.ends_with("._") || line.ends_with(".*"));
        // Allow standard library wildcards
        (is_wildcard && !is_allowed_wildcard_import(line))
            .then(|| "Wildcard import — import specific members".to_string())
    })
}

/// Wildcard imports from standard library are generally acceptable.
fn is_allowed_wildcard_import(line: &str) -> bool {
    let allowed = [
        "scala.collection.",
        "scala.concurrent.",
        "scala.util.",
        "java.lang.",
        "java.util.",
        "scala.Predef.",
    ];
    allowed.iter().any(|prefix| line.contains(prefix))
}
