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

#[cfg(test)]
impl FileContent {
    /// Get the content as a string, if possible.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) | Self::Template(s) => Some(s),
            Self::Binary(_) => None,
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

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
