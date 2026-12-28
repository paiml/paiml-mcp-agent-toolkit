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
