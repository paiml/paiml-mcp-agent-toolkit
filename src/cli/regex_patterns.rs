#![cfg_attr(coverage_nightly, coverage(off))]
use regex::Regex;
use std::sync::LazyLock;

// Pre-compiled regex patterns for identifier extraction
pub static RUST_FUNCTION_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")
            .expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"impl\s+(?:\w+\s+for\s+)?(\w+)")
            .expect("Hardcoded regex pattern must be valid"),
    ]
});

pub static RUST_TYPE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"(?:pub\s+)?struct\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"(?:pub\s+)?enum\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"(?:pub\s+)?trait\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"(?:pub\s+)?type\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
    ]
});

pub static RUST_VARIABLE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"let\s+(?:mut\s+)?(\w+)").expect("Hardcoded regex pattern must be valid")
});

// JavaScript/TypeScript patterns
pub static JS_FUNCTION_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"function\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(
            r"(?:const|let|var)\s+(\w+)\s*=\s*(?:async\s+)?\s*(?:function|\(.*?\)\s*=>)",
        )
        .expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"(\w+)\s*:\s*(?:async\s+)?function")
            .expect("Hardcoded regex pattern must be valid"),
    ]
});

pub static JS_TYPE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"class\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"interface\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"type\s+(\w+)\s*=").expect("Hardcoded regex pattern must be valid"),
    ]
});

pub static JS_VARIABLE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:const|let|var)\s+(\w+)").expect("Hardcoded regex pattern must be valid")
});

// Python patterns
pub static PYTHON_FUNCTION_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"def\s+(\w+)").expect("Hardcoded regex pattern must be valid"));

pub static PYTHON_CLASS_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"class\s+(\w+)").expect("Hardcoded regex pattern must be valid"));

pub static PYTHON_VARIABLE_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\w+)\s*=").expect("Hardcoded regex pattern must be valid"));

// C/C++ patterns
pub static C_FUNCTION_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:static\s+)?(?:inline\s+)?(?:\w+\s+)*(\w+)\s*\([^)]*\)\s*\{")
        .expect("Hardcoded regex pattern must be valid")
});

pub static C_TYPE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"struct\s+(\w+)").expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"typedef\s+struct\s*\{[^}]*\}\s*(\w+)")
            .expect("Hardcoded regex pattern must be valid"),
        Regex::new(r"typedef\s+(?:struct\s+)?(\w+)")
            .expect("Hardcoded regex pattern must be valid"),
    ]
});
