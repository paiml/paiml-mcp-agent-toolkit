#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::scaffold::config::AgentFramework;
    use crate::scaffold::config::WasmFramework;

    #[test]
    fn test_generate_pforge_hook() {
        let config = HookConfig {
            project_type: TemplateType::Agent {
                based_on: AgentFramework::Pforge,
            },
            quality_gates: QualityGateConfig::default(),
        };

        let script = generate_pre_commit_hook(&config).unwrap();

        assert!(script.contains("#!/bin/bash"));
        assert!(script.contains("cargo clippy"));
        assert!(script.contains("cargo test"));
        assert!(script.contains("pforge project"));
    }

    #[test]
    fn test_generate_wasm_hook() {
        let config = HookConfig {
            project_type: TemplateType::Wasm {
                based_on: WasmFramework::WasmLabs,
            },
            quality_gates: QualityGateConfig::default(),
        };

        let script = generate_pre_commit_hook(&config).unwrap();

        assert!(script.contains("#!/bin/bash"));
        assert!(script.contains("cargo clippy"));
        assert!(script.contains("cargo test"));
        assert!(script.contains("wasm32-unknown-unknown"));
        assert!(script.contains("WASM project"));
    }

    #[test]
    fn test_generate_post_commit_hook() {
        let hook = generate_post_commit_hook();

        assert!(hook.starts_with("#!/bin/bash"));
        assert!(hook.contains("TICKET-PMAT-"));
        assert!(hook.contains("pmat maintain update-roadmap"));
    }

    #[test]
    fn test_post_commit_hook_silent_failure() {
        let hook = generate_post_commit_hook();
        // Property: Hook should not block commits on failure
        assert!(hook.contains("|| true"));
        assert!(hook.contains("2>/dev/null"));
    }

}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {
    use super::*;
    use crate::scaffold::config::{AgentFramework, WasmFramework};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_hooks_are_valid_bash(is_agent in any::<bool>()) {
            let project_type = if is_agent {
                TemplateType::Agent { based_on: AgentFramework::Pforge }
            } else {
                TemplateType::Wasm { based_on: WasmFramework::WasmLabs }
            };

            let config = HookConfig {
                project_type,
                quality_gates: QualityGateConfig::default(),
            };

            let script = generate_pre_commit_hook(&config).unwrap();

            // Property: All hooks are valid bash scripts
            prop_assert!(script.starts_with("#!/bin/bash"));
            prop_assert!(script.contains("set -e"));
            prop_assert!(script.contains("exit 0"));
        }

        #[test]
        fn prop_hooks_check_clippy_and_tests(is_agent in any::<bool>()) {
            let project_type = if is_agent {
                TemplateType::Agent { based_on: AgentFramework::Pforge }
            } else {
                TemplateType::Wasm { based_on: WasmFramework::WasmLabs }
            };

            let config = HookConfig {
                project_type,
                quality_gates: QualityGateConfig::default(),
            };

            let script = generate_pre_commit_hook(&config).unwrap();

            // Property: All hooks enforce clippy and tests
            prop_assert!(script.contains("cargo clippy"));
            prop_assert!(script.contains("cargo test"));
        }
    }

    #[test]
    fn prop_wasm_hooks_verify_wasm_build() {
        // Simple property test (not using proptest macro)
        let config = HookConfig {
            project_type: TemplateType::Wasm {
                based_on: WasmFramework::WasmLabs,
            },
            quality_gates: QualityGateConfig::default(),
        };

        let script = generate_pre_commit_hook(&config).unwrap();

        // Property: WASM hooks verify WASM builds
        assert!(script.contains("wasm32-unknown-unknown"));
    }
}
