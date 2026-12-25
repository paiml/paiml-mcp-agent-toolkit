// UnifiedDetectionProcessor — high-level detection orchestrator
// Included from mod.rs — shares parent module scope

/// High-level unified detection processor
pub struct UnifiedDetectionProcessor {
    registry: DetectionRegistry,
}

impl UnifiedDetectionProcessor {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            registry: DetectionRegistry::new(),
        }
    }

    /// Detect SATD in project
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn detect_satd(&self, project_path: &Path) -> Result<satd::SATDAnalysisResult> {
        let input = DetectionInput::ProjectDirectory(project_path.to_path_buf());
        let config = DetectionConfig {
            detector_specific: DetectorSpecificConfig::SATD(satd::SATDConfig::default()),
            ..Default::default()
        };

        match self.registry.detect("satd", input, config).await? {
            DetectionOutput::SATD(result) => Ok(result),
            _ => Err(anyhow::anyhow!("Invalid output type for SATD detector")),
        }
    }
}

impl Default for UnifiedDetectionProcessor {
    fn default() -> Self {
        Self::new()
    }
}
