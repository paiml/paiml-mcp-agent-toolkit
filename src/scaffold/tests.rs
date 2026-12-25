// Unit tests for ScaffoldEngine
// Part of TICKET-PMAT-5001 - RED Phase

use super::*;
use crate::scaffold::config::AgentFramework;
use tempfile::TempDir;

#[test]
fn test_scaffold_engine_creation() {
    let engine = ScaffoldEngine::new();
    assert!(engine.is_ok());
}

#[test]
fn test_validate_config_valid() {
    let config = ScaffoldConfig {
        project_name: "valid-project".into(),
        template_type: TemplateType::Agent {
            based_on: AgentFramework::Pforge,
        },
        features: vec![],
        quality_gates: QualityGateConfig::default(),
    };

    let engine = ScaffoldEngine::new().unwrap();
    assert!(engine.validate_config(&config).is_ok());
}

#[test]
fn test_validate_config_invalid_empty_name() {
    let config = ScaffoldConfig {
        project_name: "".into(),
        template_type: TemplateType::Agent {
            based_on: AgentFramework::Pforge,
        },
        features: vec![],
        quality_gates: QualityGateConfig::default(),
    };

    let engine = ScaffoldEngine::new().unwrap();
    assert!(engine.validate_config(&config).is_err());
}

#[test]
fn test_validate_config_invalid_slash_in_name() {
    let config = ScaffoldConfig {
        project_name: "invalid/project".into(),
        template_type: TemplateType::Agent {
            based_on: AgentFramework::Pforge,
        },
        features: vec![],
        quality_gates: QualityGateConfig::default(),
    };

    let engine = ScaffoldEngine::new().unwrap();
    assert!(engine.validate_config(&config).is_err());
}

#[test]
fn test_validate_config_invalid_too_long() {
    let config = ScaffoldConfig {
        project_name: "a".repeat(300),
        template_type: TemplateType::Agent {
            based_on: AgentFramework::Pforge,
        },
        features: vec![],
        quality_gates: QualityGateConfig::default(),
    };

    let engine = ScaffoldEngine::new().unwrap();
    assert!(engine.validate_config(&config).is_err());
}

#[test]
fn test_init_git_success() {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("git-project");
    std::fs::create_dir_all(&project_dir).unwrap();

    let engine = ScaffoldEngine::new().unwrap();
    let result = engine.init_git(&project_dir);

    assert!(result.is_ok());
    assert!(project_dir.join(".git").exists());
}

// TICKET-PMAT-5004: Project structure generation tests

#[test]
fn test_create_project_structure_agent() {
    let temp_dir = TempDir::new().unwrap();
    let engine = ScaffoldEngine::new().unwrap();

    let template_type = TemplateType::Agent {
        based_on: AgentFramework::Pforge,
    };
    engine
        .create_project_structure(temp_dir.path(), &template_type)
        .unwrap();

    assert!(temp_dir.path().join("src/handlers").exists());
    assert!(temp_dir.path().join("tests").exists());
    assert!(temp_dir.path().join("docs").exists());
}

#[test]
fn test_create_project_structure_wasm() {
    let temp_dir = TempDir::new().unwrap();
    let engine = ScaffoldEngine::new().unwrap();

    let template_type = TemplateType::Wasm {
        based_on: WasmFramework::WasmLabs,
    };
    engine
        .create_project_structure(temp_dir.path(), &template_type)
        .unwrap();

    assert!(temp_dir.path().join("src").exists());
    assert!(temp_dir.path().join("tests").exists());
    assert!(temp_dir.path().join("benches").exists());
}

#[test]
fn test_write_file() {
    let temp_dir = TempDir::new().unwrap();
    let engine = ScaffoldEngine::new().unwrap();

    let file_path = temp_dir.path().join("nested/dir/test.txt");
    let content = "Hello, World!";

    engine.write_file(&file_path, content).unwrap();

    assert!(file_path.exists());
    let read_content = std::fs::read_to_string(&file_path).unwrap();
    assert_eq!(read_content, content);
}

// TICKET-PMAT-5005: Pre-commit hook installation tests

/// `git init` makes no `hooks` folder when the user has a template without one.
#[test]
fn test_a_hook_is_installed_when_git_made_no_hooks_folder() {
    let dir = TempDir::new().expect("tempdir");
    std::fs::create_dir(dir.path().join(".git")).expect(".git");
    let config = ScaffoldConfig {
        project_name: "no-hooks-folder".into(),
        template_type: TemplateType::Wasm {
            based_on: WasmFramework::WasmLabs,
        },
        features: vec![],
        quality_gates: QualityGateConfig::default(),
    };
    let engine = ScaffoldEngine::new().expect("engine");
    engine.install_hooks(dir.path(), &config).expect("hook");
    assert!(dir.path().join(".git/hooks/pre-commit").is_file());
}

/// Scaffolds `template_type` as `name` into a temporary folder.
fn scaffolded(name: &str, template_type: TemplateType) -> TempDir {
    let dir = TempDir::new().unwrap();
    let config = ScaffoldConfig {
        project_name: name.into(),
        template_type,
        features: vec![],
        quality_gates: QualityGateConfig::default(),
    };
    let engine = ScaffoldEngine::new().unwrap();
    engine.scaffold_in(&config, dir.path()).unwrap();
    dir
}

fn assert_files(dir: &TempDir, files: &[&str]) {
    let missing: Vec<_> = files
        .iter()
        .filter(|f| !dir.path().join(f).exists())
        .collect();
    assert!(missing.is_empty(), "not written: {missing:?}");
}

/// The pre-commit hook of `dir`; it has to be executable.
fn pre_commit_hook(dir: &TempDir) -> String {
    let path = dir.path().join(".git/hooks/pre-commit");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert!(mode & 0o111 != 0, "the hook is not executable: {mode:o}");
    }
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_scaffolded_agent_has_its_files_and_an_executable_hook() {
    let dir = scaffolded(
        "my-agent",
        TemplateType::Agent {
            based_on: AgentFramework::Pforge,
        },
    );
    assert_files(
        &dir,
        &[
            ".git",
            "tests",
            "docs",
            "pforge.yaml",
            "Cargo.toml",
            "README.md",
            "src/handlers/example.rs",
        ],
    );
    let cargo_toml = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("name = \"my-agent\""), "{cargo_toml}");
    let hook = pre_commit_hook(&dir);
    for part in ["#!/bin/bash", "cargo clippy", "cargo test"] {
        assert!(hook.contains(part), "{part} is missing: {hook}");
    }
}

#[test]
fn a_scaffolded_wasm_project_has_its_files_and_a_wasm_hook() {
    let dir = scaffolded(
        "my-wasm",
        TemplateType::Wasm {
            based_on: WasmFramework::WasmLabs,
        },
    );
    assert_files(
        &dir,
        &[
            ".git",
            "tests",
            "benches",
            "Cargo.toml",
            "Makefile",
            "src/lib.rs",
            "src/vfs.rs",
        ],
    );
    let cargo_toml = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("name = \"my-wasm\""), "{cargo_toml}");
    assert!(cargo_toml.contains("cdylib"), "{cargo_toml}");
    let hook = pre_commit_hook(&dir);
    assert!(hook.contains("wasm32-unknown-unknown"), "{hook}");
}
