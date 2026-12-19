#![cfg_attr(coverage_nightly, coverage(off))]
//! Language Support Module for PMAT
//!
//! This module provides language detection and analysis capabilities
//! for multiple programming languages.

pub mod antt_lexer;
pub mod antt_verifier;
#[cfg(feature = "shell-ast")]
pub mod bash;
#[cfg(feature = "csharp-ast")]
pub mod csharp;
#[cfg(feature = "go-ast")]
pub mod go;
#[cfg(feature = "java-ast")]
pub mod java;
pub mod javascript;
#[cfg(feature = "kotlin-ast")]
pub mod kotlin;
#[cfg(feature = "lean-ast")]
pub mod lean;
#[cfg(feature = "php-ast")]
pub mod php;
pub mod rattle_lexer;
#[cfg(feature = "scala-ast")]
pub mod scala;
#[cfg(feature = "swift-ast")]
pub mod swift;
pub mod typescript;
#[cfg(feature = "wasm-ast")]
pub mod wasm;

use std::path::Path;

/// Supported programming languages
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Ruchy,
    Python,
    JavaScript,
    TypeScript,
    Go,
    Java,
    Kotlin,
    Swift,
    CSharp,
    Cpp,
    Lean,
    Rattle,
    Antt,
    Unknown,
}

const LANGUAGE_TABLE: &[(Language, &str, &[&str])] = &[
    (Language::Rust, "Rust", &["rs"]),
    (Language::Ruchy, "Ruchy", &["ruchy", "rh"]),
    (Language::Python, "Python", &["py", "pyw"]),
    (Language::JavaScript, "JavaScript", &["js", "mjs", "cjs"]),
    (Language::TypeScript, "TypeScript", &["ts", "tsx"]),
    (Language::Go, "Go", &["go"]),
    (Language::Java, "Java", &["java"]),
    (Language::Kotlin, "Kotlin", &["kt", "kts"]),
    (Language::Swift, "Swift", &["swift"]),
    (Language::CSharp, "C#", &["cs"]),
    (
        Language::Cpp,
        "C++",
        &["cpp", "cc", "cxx", "c++", "c", "cu", "cuh"],
    ),
    (Language::Lean, "Lean", &["lean"]),
    (Language::Rattle, "Rattle", &["rt"]),
    (Language::Antt, "AnTT", &["antt"]),
];

impl Language {
    /// Detect language from file extension
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn from_extension(path: &Path) -> Self {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return Language::Unknown;
        };
        let lower = ext.to_lowercase();
        LANGUAGE_TABLE
            .iter()
            .find(|(_, _, exts)| exts.contains(&lower.as_str()))
            .map_or(Language::Unknown, |(lang, _, _)| *lang)
    }

    /// Get the language name as a string
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn name(&self) -> &'static str {
        LANGUAGE_TABLE
            .iter()
            .find(|(lang, _, _)| lang == self)
            .map_or("Unknown", |(_, name, _)| *name)
    }

    /// Get file extensions for this language
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn extensions(&self) -> &'static [&'static str] {
        if *self == Language::Cpp {
            return &["cpp", "cc", "cxx", "c++", "c"];
        }
        LANGUAGE_TABLE
            .iter()
            .find(|(lang, _, _)| lang == self)
            .map_or(&[], |(_, _, exts)| *exts)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_language_detection() {
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.rs")),
            Language::Rust
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.ruchy")),
            Language::Ruchy
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.rh")),
            Language::Ruchy
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.py")),
            Language::Python
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.js")),
            Language::JavaScript
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.ts")),
            Language::TypeScript
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.go")),
            Language::Go
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.java")),
            Language::Java
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.kt")),
            Language::Kotlin
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.swift")),
            Language::Swift
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.cs")),
            Language::CSharp
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.lean")),
            Language::Lean
        );
        assert_eq!(
            Language::from_extension(&PathBuf::from("test.unknown")),
            Language::Unknown
        );
    }

    #[test]
    fn test_language_names() {
        assert_eq!(Language::Ruchy.name(), "Ruchy");
        assert_eq!(Language::Rust.name(), "Rust");
        assert_eq!(Language::Python.name(), "Python");
        assert_eq!(Language::Java.name(), "Java");
        assert_eq!(Language::Kotlin.name(), "Kotlin");
        assert_eq!(Language::Swift.name(), "Swift");
        assert_eq!(Language::CSharp.name(), "C#");
    }

    #[test]
    fn test_language_extensions() {
        assert!(Language::Ruchy.extensions().contains(&"ruchy"));
        assert!(Language::Ruchy.extensions().contains(&"rh"));
        assert!(Language::Rust.extensions().contains(&"rs"));
        assert!(Language::Python.extensions().contains(&"py"));
        assert!(Language::Java.extensions().contains(&"java"));
        assert!(Language::Kotlin.extensions().contains(&"kt"));
        assert!(Language::Kotlin.extensions().contains(&"kts"));
        assert!(Language::Swift.extensions().contains(&"swift"));
        assert!(Language::CSharp.extensions().contains(&"cs"));
    }
}
