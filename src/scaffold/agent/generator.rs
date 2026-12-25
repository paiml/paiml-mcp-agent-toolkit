#![cfg_attr(coverage_nightly, coverage(off))]
//! Template generation trait and utilities.

use super::context::AgentContext;
use anyhow::Result;
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::fs;

/// Trait for template generation.
#[async_trait]
pub trait TemplateGenerator: Send + Sync {
    /// Generate files from the agent context.
    fn generate(&self, ctx: &AgentContext) -> Result<GeneratedFiles>;

    /// Validate the agent context before generation.
    fn validate_context(&self, ctx: &AgentContext) -> Result<()>;

    /// Post-generation hooks (e.g., running formatters, installing dependencies).
    fn post_generation_hooks(&self, _path: &Path) -> Result<()> {
        // Default implementation does nothing
        Ok(())
    }

    /// Get the name of this template generator.
    fn name(&self) -> &str;

    /// Get a description of what this generator creates.
    fn description(&self) -> &str;
}

/// Collection of generated files.
pub struct GeneratedFiles {
    /// Map of file paths to their contents.
    pub files: HashMap<PathBuf, FileContent>,
    /// Map of file paths to their permissions (Unix only).
    pub permissions: HashMap<PathBuf, u32>,
    /// List of symlinks to create (source, target).
    pub symlinks: Vec<(PathBuf, PathBuf)>,
}

impl GeneratedFiles {
    /// Create a new empty collection of generated files.
    #[must_use]
    pub fn new() -> Self {
        Self {
            files: HashMap::new(),
            permissions: HashMap::new(),
            symlinks: Vec::new(),
        }
    }

    /// Add a text file to the collection.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn add_text_file(&mut self, path: impl Into<PathBuf>, content: impl Into<String>) {
        self.files
            .insert(path.into(), FileContent::Text(content.into()));
    }

    /// Write all files to disk.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn write_to_disk(&self, base_path: &Path) -> Result<()> {
        // Create base directory if it doesn't exist
        fs::create_dir_all(base_path).await?;

        // Write all files
        for (relative_path, content) in &self.files {
            let full_path = base_path.join(relative_path);

            // Create parent directories
            if let Some(parent) = full_path.parent() {
                fs::create_dir_all(parent).await?;
            }

            // Write file content. With `--force` there can be another file in its place.
            let content = match content {
                FileContent::Text(text) | FileContent::Template(text) => text.as_bytes(),
                FileContent::Binary(bytes) => bytes,
            };
            crate::services::hook_files::replace_file(&full_path, content)?;

            // Set permissions if specified (Unix only)
            #[cfg(unix)]
            if let Some(&perms) = self.permissions.get(relative_path) {
                use std::os::unix::fs::PermissionsExt;
                let permissions = std::fs::Permissions::from_mode(perms);
                fs::set_permissions(&full_path, permissions).await?;
            }
        }

        // Create symlinks
        #[cfg(unix)]
        for (source, target) in &self.symlinks {
            let source_path = base_path.join(source);
            let target_path = base_path.join(target);
            if source_path.exists() {
                std::os::unix::fs::symlink(&source_path, &target_path)?;
            }
        }

        Ok(())
    }
}

impl Default for GeneratedFiles {
    fn default() -> Self {
        Self::new()
    }
}

/// Content of a generated file.
#[derive(Debug, Clone)]
pub enum FileContent {
    /// Plain text content.
    Text(String),
    /// Binary content.
    Binary(Vec<u8>),
    /// Template content (for further processing).
    Template(String),
}

/// Only tests need these.
#[cfg(test)]
impl GeneratedFiles {
    /// Add a binary file to the collection.
    pub fn add_binary_file(&mut self, path: impl Into<PathBuf>, content: Vec<u8>) {
        self.files.insert(path.into(), FileContent::Binary(content));
    }

    /// Add a symlink to create.
    pub fn add_symlink(&mut self, source: impl Into<PathBuf>, target: impl Into<PathBuf>) {
        self.symlinks.push((source.into(), target.into()));
    }

    /// Add a template file to the collection.
    pub fn add_template_file(&mut self, path: impl Into<PathBuf>, template: impl Into<String>) {
        self.files
            .insert(path.into(), FileContent::Template(template.into()));
    }

    /// Set permissions for a file (Unix only).
    pub fn set_permissions(&mut self, path: impl Into<PathBuf>, permissions: u32) {
        self.permissions.insert(path.into(), permissions);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    impl GeneratedFiles {
        pub(in crate::scaffold) fn contains_file(&self, path: &Path) -> bool {
            self.files.contains_key(path)
        }

        pub(in crate::scaffold) fn file_count(&self) -> usize {
            self.files.len()
        }
    }

    impl FileContent {
        pub(in crate::scaffold) fn as_str(&self) -> Option<&str> {
            match self {
                Self::Text(s) | Self::Template(s) => Some(s),
                Self::Binary(_) => None,
            }
        }
    }

    #[test]
    fn test_generated_files_creation() {
        let mut files = GeneratedFiles::new();
        files.add_text_file("src/main.rs", "fn main() {}");
        files.add_binary_file("data.bin", vec![0, 1, 2, 3]);
        files.set_permissions("script.sh", 0o755);

        assert_eq!(files.file_count(), 2);
        assert!(files.contains_file(Path::new("src/main.rs")));
        assert!(files.contains_file(Path::new("data.bin")));
    }

    #[tokio::test]
    async fn test_write_to_disk() {
        let temp_dir = TempDir::new().unwrap();
        let mut files = GeneratedFiles::new();
        files.add_text_file("src/main.rs", "fn main() { println!(\"Hello\"); }");
        files.add_text_file("Cargo.toml", "[package]\nname = \"test\"");

        files.write_to_disk(temp_dir.path()).await.unwrap();

        let main_path = temp_dir.path().join("src/main.rs");
        assert!(main_path.exists());
        let content = fs::read_to_string(main_path).await.unwrap();
        assert_eq!(content, "fn main() { println!(\"Hello\"); }");

        let cargo_path = temp_dir.path().join("Cargo.toml");
        assert!(cargo_path.exists());
    }

    // --- PMAT-640 additions: cover untested surface ---

    /// Minimal concrete TemplateGenerator impl that does NOT override
    /// `post_generation_hooks`, so calling it exercises the default trait impl.
    struct MinimalGenerator;

    #[async_trait]
    impl TemplateGenerator for MinimalGenerator {
        fn generate(&self, _ctx: &AgentContext) -> Result<GeneratedFiles> {
            Ok(GeneratedFiles::new())
        }
        fn validate_context(&self, _ctx: &AgentContext) -> Result<()> {
            Ok(())
        }
        fn name(&self) -> &str {
            "minimal"
        }
        fn description(&self) -> &str {
            "minimal test generator"
        }
    }

    #[test]
    fn test_post_generation_hooks_default_returns_ok() {
        let g = MinimalGenerator;
        let tmp = TempDir::new().unwrap();
        g.post_generation_hooks(tmp.path()).expect("default Ok");
    }

    #[test]
    fn test_generated_files_default_matches_new() {
        let a = GeneratedFiles::default();
        let b = GeneratedFiles::new();
        assert_eq!(a.file_count(), b.file_count());
        assert_eq!(a.permissions.len(), b.permissions.len());
        assert_eq!(a.symlinks.len(), b.symlinks.len());
    }

    #[test]
    fn test_empty_collection_file_count_and_contains() {
        let files = GeneratedFiles::new();
        assert_eq!(files.file_count(), 0);
        assert!(!files.contains_file(Path::new("missing.txt")));

        #[tokio::test]
        async fn test_write_to_disk_writes_binary_and_template_variants() {
            let tmp = TempDir::new().unwrap();
            let mut files = GeneratedFiles::new();
            files.add_binary_file("data.bin", vec![0xDE, 0xAD, 0xBE, 0xEF]);
            files.add_template_file("tpl.txt", "raw template content");

            files.write_to_disk(tmp.path()).await.expect("write");

            let bin = fs::read(tmp.path().join("data.bin"))
                .await
                .expect("read bin");
            assert_eq!(bin, vec![0xDE, 0xAD, 0xBE, 0xEF]);

            let tpl = fs::read_to_string(tmp.path().join("tpl.txt"))
                .await
                .expect("read tpl");
            assert_eq!(tpl, "raw template content");
        }

        #[cfg(unix)]
        #[tokio::test]
        async fn test_write_to_disk_applies_permissions_on_unix() {
            use std::os::unix::fs::PermissionsExt;
            let tmp = TempDir::new().unwrap();
            let mut files = GeneratedFiles::new();
            files.add_text_file("run.sh", "#!/bin/sh\necho hi");
            files.set_permissions("run.sh", 0o755);

            files.write_to_disk(tmp.path()).await.expect("write");

            let meta = std::fs::metadata(tmp.path().join("run.sh")).expect("meta");
            let mode = meta.permissions().mode() & 0o777;
            assert_eq!(mode, 0o755, "expected 0o755, got 0o{:o}", mode);
        }

        #[cfg(unix)]
        #[tokio::test]
        async fn test_write_to_disk_creates_symlinks_when_source_exists() {
            let tmp = TempDir::new().unwrap();
            let mut files = GeneratedFiles::new();
            files.add_text_file("real.txt", "the real file");
            files.add_symlink("real.txt", "alias.txt");

            files.write_to_disk(tmp.path()).await.expect("write");

            let alias = tmp.path().join("alias.txt");
            // symlink_metadata follows symlinks only when called via metadata() —
            // use symlink_metadata to distinguish a link from a regular file.
            let sym_meta = std::fs::symlink_metadata(&alias).expect("symlink metadata");
            assert!(
                sym_meta.file_type().is_symlink(),
                "alias.txt is not a symlink: {:?}",
                sym_meta.file_type()
            );
            // Reading through the symlink returns the real content.
            let read_through = std::fs::read_to_string(&alias).expect("read through symlink");
            assert_eq!(read_through, "the real file");
        }

        #[cfg(unix)]
        #[tokio::test]
        async fn test_write_to_disk_skips_symlink_when_source_missing() {
            // Covers the `if source_path.exists()` guard: when source does not exist,
            // no symlink should be created and no error should bubble up.
            let tmp = TempDir::new().unwrap();
            let mut files = GeneratedFiles::new();
            files.add_symlink("does-not-exist", "alias.txt");

            files.write_to_disk(tmp.path()).await.expect("write");
            assert!(!tmp.path().join("alias.txt").exists());
        }
    }

    #[tokio::test]
    async fn test_write_to_disk_on_existing_directory_is_ok() {
        // create_dir_all on an existing dir is a no-op — exercise that branch.
        let tmp = TempDir::new().unwrap();
        // Pre-create the target so fs::create_dir_all has "nothing to do".
        std::fs::create_dir_all(tmp.path().join("sub")).unwrap();
        let mut files = GeneratedFiles::new();
        files.add_text_file("sub/hello.txt", "hi");

        files
            .write_to_disk(tmp.path())
            .await
            .expect("write over existing dir");
        let content = fs::read_to_string(tmp.path().join("sub/hello.txt"))
            .await
            .expect("read");
        assert_eq!(content, "hi");
    }
}
