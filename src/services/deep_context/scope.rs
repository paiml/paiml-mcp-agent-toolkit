//! The single owner of "is this file inside the analysis scope?" for deep
//! context.
//!
//! # Why this module exists (R18)
//!
//! `DeepContextConfig::include_patterns` was a field that every caller set and
//! nobody read:
//!
//! * `pmat analyze deep-context --format sarif --include-pattern '**/*.py'`
//!   (`cli/handlers/advanced_analysis_handlers.rs::deep_context_sarif`) produced
//!   output byte-identical — bar the duration line — to the unfiltered run, and
//!   still reported `.rs` findings.
//! * The MCP `analyze_deep_context` tool was patched to *refuse* the argument
//!   instead of ignoring it, which left two policies for one rule: refuse on one
//!   surface, silently ignore on the other.
//!
//! `FileScope` is the one implementation of that rule. `analyzer_core` consults
//! it in exactly two places — when walking the file tree (so `file_count`
//! shrinks) and when pruning the parallel analysis results (so the findings
//! shrink) — which keeps the count and the findings describing the same set of
//! files.
//!
//! `SimpleDeepContext` (text and json) uses it too, so that every format reads
//! a pattern in the same way (GH-2762).

use anyhow::{Context, Result};
use globset::{Glob, GlobMatcher};
use std::path::Path;

use super::DeepContextConfig;

/// Membership test for the set of files a deep-context run is about.
///
/// A file is in scope when it is not excluded **and** (there is no include
/// filter **or** it matches the include filter).
#[derive(Debug, Clone, Default)]
pub struct FileScope {
    include_patterns: Vec<Pattern>,
    exclude_patterns: Vec<Pattern>,
}

/// One `--include-pattern` or `--exclude-pattern`.
#[derive(Debug, Clone)]
enum Pattern {
    /// `*.py`, `src/*.rs`, `**/tests/**`: in any folder, as in `.gitignore`.
    Glob(GlobMatcher),
    /// `parser`: any path with this text.
    Text(String),
}

impl Pattern {
    fn parse(pattern: &str) -> Result<Self> {
        if !pattern.contains(['*', '?', '[', '{']) {
            return Ok(Self::Text(pattern.to_string()));
        }
        let anywhere = match pattern.starts_with("**/") || pattern.starts_with('/') {
            true => pattern.to_string(),
            false => format!("**/{pattern}"),
        };
        Ok(Self::Glob(Glob::new(&anywhere)?.compile_matcher()))
    }

    /// The patterns that are not empty. One that cannot be read is plain text.
    fn list(patterns: &[String]) -> Vec<Self> {
        let patterns = patterns.iter().filter(|p| !p.trim().is_empty());
        patterns
            .map(|p| Self::parse(p).unwrap_or_else(|_| Self::Text(p.clone())))
            .collect()
    }

    fn matches(&self, path: &Path) -> bool {
        match self {
            Self::Glob(glob) => glob.is_match(path),
            Self::Text(text) => path.to_string_lossy().contains(text.as_str()),
        }
    }
}

impl FileScope {
    /// Build the scope from a `DeepContextConfig`.
    #[must_use]
    pub fn from_config(config: &DeepContextConfig) -> Self {
        Self::new(&config.include_patterns, &config.exclude_patterns)
    }

    /// Build the scope from raw pattern lists.
    #[must_use]
    pub fn new(include_patterns: &[String], exclude_patterns: &[String]) -> Self {
        Self {
            include_patterns: Pattern::list(include_patterns),
            exclude_patterns: Pattern::list(exclude_patterns),
        }
    }

    /// Refuse a pattern that cannot be read, instead of reporting other files than asked for.
    pub fn check(include_patterns: &[String], exclude_patterns: &[String]) -> Result<()> {
        for (option, patterns) in [
            ("--include-pattern", include_patterns),
            ("--exclude-pattern", exclude_patterns),
        ] {
            for pattern in patterns {
                Pattern::parse(pattern).with_context(|| format!("invalid {option} '{pattern}'"))?;
            }
        }
        Ok(())
    }

    /// Whether the user narrowed the scope with `--include-pattern`.
    ///
    /// An empty include list means "every file", never "no files": an empty
    /// collection must not be read as a verdict.
    #[must_use]
    pub fn has_include_filter(&self) -> bool {
        !self.include_patterns.is_empty()
    }

    /// Whether any pattern at all narrows the scope.
    #[must_use]
    pub fn is_unrestricted(&self) -> bool {
        self.include_patterns.is_empty() && self.exclude_patterns.is_empty()
    }

    /// Whether `path` is excluded.
    #[must_use]
    pub fn is_excluded(&self, path: &Path) -> bool {
        self.exclude_patterns.iter().any(|p| p.matches(path))
    }

    /// Whether `path` satisfies the include filter (vacuously true when there
    /// is no include filter).
    #[must_use]
    pub fn matches_include(&self, path: &Path) -> bool {
        self.include_patterns.is_empty() || self.include_patterns.iter().any(|p| p.matches(path))
    }

    /// Whether a **file** is in scope.
    #[must_use]
    pub fn contains_file(&self, path: &Path) -> bool {
        !self.is_excluded(path) && self.matches_include(path)
    }

    /// Whether a **file named by a string** is in scope.
    ///
    /// Analysis results carry their paths as `String` as often as `PathBuf`;
    /// routing both through one predicate is the point of this type.
    #[must_use]
    pub fn contains_file_str(&self, path: &str) -> bool {
        self.contains_file(Path::new(path))
    }

    /// Whether a **directory** may still contain in-scope files.
    ///
    /// Include patterns select files, never directories, so a directory is
    /// pruned only by the exclude rule.
    #[must_use]
    pub fn may_contain_files(&self, path: &Path) -> bool {
        !self.is_excluded(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scope(include: &[&str], exclude: &[&str]) -> FileScope {
        FileScope::new(
            &include.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
            &exclude.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
        )
    }

    #[test]
    fn no_include_filter_admits_everything() {
        let s = scope(&[], &[]);
        assert!(!s.has_include_filter());
        assert!(s.contains_file(&PathBuf::from("/p/hot.rs")));
        assert!(s.contains_file(&PathBuf::from("/p/hot.py")));
    }

    #[test]
    fn extension_shorthand_selects_only_that_extension() {
        let s = scope(&["**/*.py"], &[]);
        assert!(s.has_include_filter());
        assert!(s.contains_file(&PathBuf::from("/p/hot.py")));
        assert!(!s.contains_file(&PathBuf::from("/p/hot.rs")));
    }

    #[test]
    fn exclude_still_wins_over_include() {
        let s = scope(&["**/*.rs"], &["**/target/**"]);
        assert!(s.contains_file(&PathBuf::from("/p/src/lib.rs")));
        assert!(!s.contains_file(&PathBuf::from("/p/target/debug/build.rs")));
    }

    #[test]
    fn whitespace_only_patterns_do_not_narrow_the_scope() {
        let s = scope(&["   "], &[]);
        assert!(!s.has_include_filter());
        assert!(s.contains_file(&PathBuf::from("/p/hot.rs")));
    }

    #[test]
    fn string_and_path_predicates_agree() {
        let s = scope(&["**/*.py"], &[]);
        assert_eq!(
            s.contains_file(&PathBuf::from("/p/hot.rs")),
            s.contains_file_str("/p/hot.rs")
        );
        assert_eq!(
            s.contains_file(&PathBuf::from("/p/hot.py")),
            s.contains_file_str("/p/hot.py")
        );
    }

    #[test]
    fn a_pattern_is_read_like_in_gitignore() {
        let both = |pattern: &str, path: &str| {
            let included = scope(&[pattern], &[]).contains_file(Path::new(path));
            let excluded = scope(&[], &[pattern]).is_excluded(Path::new(path));
            assert_eq!(included, excluded, "{pattern} on {path}");
            included
        };
        for pattern in [
            "*.py",
            "**/*.py",
            "lib/*.py",
            "**/*.{py,rs}",
            "to?l.py",
            "tool",
        ] {
            assert!(both(pattern, "lib/tool.py"), "{pattern}");
            assert!(!both(pattern, "lib/main.js"), "{pattern}");
        }
        assert!(both("*.d.ts", "types/a.d.ts"));
        assert!(!both("*.py", "lib/tool.pyc"));
        // Not a pattern that can be read, so it is plain text.
        assert!(both("lib/[tool", "lib/[tool].py"));
    }
}
