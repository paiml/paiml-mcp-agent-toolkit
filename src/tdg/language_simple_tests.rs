// language_simple_tests.rs — Unit tests and property tests
// Included from language_simple.rs — NO use imports, NO #! inner attributes

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_from_extension() {
        assert_eq!(
            Language::from_extension(Path::new("test.rs")),
            Language::Rust
        );
        assert_eq!(
            Language::from_extension(Path::new("test.py")),
            Language::Python
        );
        assert_eq!(
            Language::from_extension(Path::new("test.js")),
            Language::JavaScript
        );
        assert_eq!(
            Language::from_extension(Path::new("test.ts")),
            Language::TypeScript
        );
        assert_eq!(Language::from_extension(Path::new("test.go")), Language::Go);
        assert_eq!(
            Language::from_extension(Path::new("test.java")),
            Language::Java
        );
        assert_eq!(Language::from_extension(Path::new("test.c")), Language::C);
        assert_eq!(
            Language::from_extension(Path::new("test.cpp")),
            Language::Cpp
        );
        assert_eq!(
            Language::from_extension(Path::new("test.ruchy")),
            Language::Ruchy
        );
        assert_eq!(
            Language::from_extension(Path::new("script.rh")),
            Language::Ruchy
        );
        assert_eq!(
            Language::from_extension(Path::new("test.unknown")),
            Language::Unknown
        );
    }



    #[test]
    fn test_ruchy_language_confidence() {
        assert_eq!(Language::Ruchy.confidence(), 0.95);
        assert!(Language::Ruchy.confidence() > Language::Java.confidence());
        assert!(Language::Ruchy.confidence() == Language::Go.confidence());
    }

    // Additional tests for coverage

    #[test]
    fn test_language_from_extension_jsx() {
        assert_eq!(
            Language::from_extension(Path::new("app.jsx")),
            Language::JavaScript
        );
    }

    #[test]
    fn test_language_from_extension_tsx() {
        assert_eq!(
            Language::from_extension(Path::new("component.tsx")),
            Language::TypeScript
        );
    }

    #[test]
    fn test_language_from_extension_header() {
        assert_eq!(Language::from_extension(Path::new("header.h")), Language::C);
    }

    #[test]
    fn test_language_from_extension_cc() {
        assert_eq!(
            Language::from_extension(Path::new("main.cc")),
            Language::Cpp
        );
    }

    #[test]
    fn test_language_from_extension_cxx() {
        assert_eq!(
            Language::from_extension(Path::new("main.cxx")),
            Language::Cpp
        );
    }

    #[test]
    fn test_language_from_extension_hpp() {
        assert_eq!(
            Language::from_extension(Path::new("header.hpp")),
            Language::Cpp
        );
    }

    #[test]
    fn test_language_from_extension_ruby() {
        assert_eq!(
            Language::from_extension(Path::new("script.rb")),
            Language::Ruby
        );
    }

    #[test]
    fn test_language_from_extension_swift() {
        assert_eq!(
            Language::from_extension(Path::new("app.swift")),
            Language::Swift
        );
    }

    #[test]
    fn test_language_from_extension_kotlin() {
        assert_eq!(
            Language::from_extension(Path::new("Main.kt")),
            Language::Kotlin
        );
    }

    #[test]
    fn test_language_from_extension_kotlin_script() {
        assert_eq!(
            Language::from_extension(Path::new("build.kts")),
            Language::Kotlin
        );
    }

    #[test]
    fn test_language_from_extension_lean() {
        assert_eq!(
            Language::from_extension(Path::new("Basic.lean")),
            Language::Lean
        );
    }

    #[test]
    fn test_language_from_extension_no_extension() {
        assert_eq!(
            Language::from_extension(Path::new("Makefile")),
            Language::Unknown
        );
    }

    #[test]
    fn test_language_display_all() {
        assert_eq!(format!("{}", Language::Rust), "Rust");
        assert_eq!(format!("{}", Language::Python), "Python");
        assert_eq!(format!("{}", Language::JavaScript), "JavaScript");
        assert_eq!(format!("{}", Language::TypeScript), "TypeScript");
        assert_eq!(format!("{}", Language::Go), "Go");
        assert_eq!(format!("{}", Language::Java), "Java");
        assert_eq!(format!("{}", Language::C), "C");
        assert_eq!(format!("{}", Language::Cpp), "C++");
        assert_eq!(format!("{}", Language::Ruby), "Ruby");
        assert_eq!(format!("{}", Language::Swift), "Swift");
        assert_eq!(format!("{}", Language::Kotlin), "Kotlin");
        assert_eq!(format!("{}", Language::Ruchy), "Ruchy");
        assert_eq!(format!("{}", Language::Lean), "Lean");
        assert_eq!(format!("{}", Language::Unknown), "Unknown");
    }

    #[test]
    fn test_language_confidence_all() {
        assert_eq!(Language::Rust.confidence(), 1.0);
        assert_eq!(Language::Python.confidence(), 0.95);
        assert_eq!(Language::JavaScript.confidence(), 0.90);
        assert_eq!(Language::TypeScript.confidence(), 0.90);
        assert_eq!(Language::Go.confidence(), 0.95);
        assert_eq!(Language::Java.confidence(), 0.85);
        assert_eq!(Language::C.confidence(), 0.80);
        assert_eq!(Language::Cpp.confidence(), 0.75);
        assert_eq!(Language::Ruby.confidence(), 0.85);
        assert_eq!(Language::Swift.confidence(), 0.85);
        assert_eq!(Language::Kotlin.confidence(), 0.85);
        assert_eq!(Language::Lean.confidence(), 0.95);
        assert_eq!(Language::Unknown.confidence(), 0.5);
    }

    #[test]
    fn test_language_serialization() {
        let lang = Language::Rust;
        let json = serde_json::to_string(&lang).unwrap();
        let deserialized: Language = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, Language::Rust);
    }

    #[test]
    fn test_language_hash() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        set.insert(Language::Rust);
        set.insert(Language::Python);
        assert!(set.contains(&Language::Rust));
        assert!(set.contains(&Language::Python));
    }









    #[test]
    fn test_lean_language_confidence() {
        assert_eq!(Language::Lean.confidence(), 0.95);
    }



}

