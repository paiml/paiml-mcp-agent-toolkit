#![cfg_attr(coverage_nightly, coverage(off))]
//! Template generation and rendering service.
//!
//! This module provides code generation capabilities through a flexible template
//! system. It supports multiple languages and project types, with intelligent
//! context generation and parameter validation.
//!
//! # Template Categories
//!
//! - **Project Templates**: Full project scaffolding (CLI, library, web)
//! - **Context Templates**: AI-ready code context generation
//! - **Configuration Templates**: CI/CD, Docker, deployment configs
//! - **Code Templates**: Common patterns and boilerplate
//!
//! # Example
//!
//! ```ignore
//! use pmat::services::template_service::{generate_template, TemplateServerTrait};
//! use serde_json::{Map, Value};
//!
//! # async fn example<T: TemplateServerTrait>(server: &T) -> Result<(), Box<dyn std::error::Error>> {
//! // Generate a Rust CLI project template
//! let mut params = Map::new();
//! params.insert("project_name".to_string(), Value::String("my_app".to_string()));
//! params.insert("description".to_string(), Value::String("My CLI app".to_string()));
//!
//! let template = generate_template(
//!     server,
//!     "project/rust/cli",
//!     params
//! ).await?;
//!
//! println!("Generated: {}", template.filename);
//! println!("Checksum: {}", template.checksum);
//! # Ok(())
//! # }
//! ```ignore

use crate::models::error::TemplateError;
use crate::models::template::{GeneratedTemplate, TemplateResource};
use crate::services::context::{analyze_project, format_context_as_markdown};
use crate::services::renderer;
use crate::TemplateServerTrait;
use serde_json::Map;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;

// Result types for CLI operations

#[derive(Debug)]
/// Result of scaffold operation.
pub struct ScaffoldResult {
    pub files: Vec<GeneratedFile>,
    pub errors: Vec<ScaffoldError>,
}

#[derive(Debug)]
/// Generated file.
pub struct GeneratedFile {
    pub path: String,
    pub content: String,
    pub checksum: String,
}

#[derive(Debug)]
/// Error type for scaffold operations.
pub struct ScaffoldError {
    pub template: String,
    pub error: String,
}

#[derive(Debug)]
/// Result of search operation.
pub struct SearchResult {
    pub template: crate::models::template::TemplateResource,
    pub relevance: f32,
    pub matches: Vec<String>,
}

#[derive(Debug)]
/// Result of validation operation.
pub struct ValidationResult {
    pub valid: bool,
    pub errors: Vec<ValidationError>,
}

#[derive(Debug)]
/// Error type for validation operations.
pub struct ValidationError {
    pub field: String,
    pub message: String,
}

// Template generation: generate_template, generate_context, get_template_content, scaffold_project
include!("template_service_generation.rs");

// Template listing and search: list_templates, list_all_resources, search_templates
include!("template_service_search.rs");

// URI parsing and parameter validation: parse_template_uri, validate_parameters, validate_template
include!("template_service_validation.rs");

// Unit tests and property tests
include!("template_service_tests.rs");

#[cfg(test)]
mod template_generation_coverage_tests {
    use super::*;
    use crate::stateless_server::StatelessTemplateServer;
    use serde_json::json;

    #[tokio::test]
    async fn test_template_generation_context_and_scaffold_all_branches() {
        let server = Arc::new(StatelessTemplateServer::new().expect("server"));
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("lib.rs"), "pub fn hi() {}\n").expect("lib.rs");

        // get_template_content: found & not found
        assert!(
            get_template_content(server.as_ref(), "template://makefile/rust/cli")
                .await
                .is_ok()
        );
        assert!(
            get_template_content(server.as_ref(), "template://missing/rust/cli")
                .await
                .is_err()
        );

        // generate_template: real template + missing metadata
        let mut params = Map::new();
        params.insert("project_name".into(), json!("demo_proj"));
        let gen = generate_template(
            server.as_ref(),
            "template://makefile/rust/cli",
            params.clone(),
        )
        .await
        .expect("generate makefile");
        assert!(gen.filename.starts_with("demo_proj/"));
        assert!(!gen.checksum.is_empty());
        assert!(generate_template(
            server.as_ref(),
            "template://missing/rust/cli",
            params.clone()
        )
        .await
        .is_err());

        // generate_context via generate_template: rust, deno, python-uv, unknown toolchain
        let mut ctx_params = Map::new();
        ctx_params.insert(
            "project_path".into(),
            json!(dir.path().to_string_lossy().to_string()),
        );
        for tc in ["rust", "deno", "python-uv"] {
            let uri = format!("template://context/{tc}/ast");
            let res = generate_template(server.as_ref(), &uri, ctx_params.clone())
                .await
                .expect("context");
            assert_eq!(res.filename, "CONTEXT.md");
        }
        assert!(generate_template(
            server.as_ref(),
            "template://context/unknown/ast",
            ctx_params
        )
        .await
        .is_err());

        // scaffold_project: non-object error, valid templates + unknown template + unknown toolchain + error case
        assert!(
            scaffold_project(server.clone(), "rust", vec!["makefile".into()], json!(42))
                .await
                .is_err()
        );
        let ok = scaffold_project(
            server.clone(),
            "rust",
            vec!["makefile".into(), "unknown_tpl".into()],
            json!({"project_name": "demo_proj"}),
        )
        .await
        .expect("scaffold rust");
        assert_eq!(ok.files.len(), 1);
        assert_eq!(ok.errors[0].template, "unknown_tpl");
        let skip_tc = scaffold_project(server.clone(), "cobol", vec!["makefile".into()], json!({}))
            .await
            .expect("scaffold cobol");
        assert!(skip_tc.files.is_empty());
        assert_eq!(skip_tc.errors.len(), 1);
        // Missing required parameter triggers ScaffoldError push
        let with_err = scaffold_project(server, "rust", vec!["makefile".into()], json!({}))
            .await
            .expect("scaffold err list");
        assert!(!with_err.errors.is_empty());
    }
}
