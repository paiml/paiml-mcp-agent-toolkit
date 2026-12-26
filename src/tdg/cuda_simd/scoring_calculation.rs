/// The points of a criterion that the project meets, or 0.
fn points(met: bool, points: f64) -> f64 {
    if met {
        points
    } else {
        0.0
    }
}

impl CudaSimdAnalyzer {

    /// `scanned`: the code has barriers or memory operations, so there were bounds to check.
    fn score_falsifiability(
        defects: &[DetectedDefect],
        barrier_safety: &BarrierSafetyResult,
        patterns: &RustProjectPatterns,
        scanned: bool,
    ) -> FalsifiabilityScore {
        let has_p0 = defects
            .iter()
            .any(|d| d.defect_class.severity == DefectSeverity::P0Critical);

        FalsifiabilityScore {
            // Absence of evidence is not evidence of safety: a tree with no
            // barriers at all used to collect full marks here, which is how a
            // plain Rust crate with zero CUDA/SIMD/WGPU code — and a file that
            // does not even parse — scored "Barrier Safety 5.0/5" and passed
            // the gateway. Nothing was verified, so nothing is awarded.
            barrier_safety: if barrier_safety.total_barriers == 0 {
                0.0
            } else if barrier_safety.unsafe_barriers.is_empty() {
                5.0
            } else {
                5.0 * barrier_safety.safety_score
            },
            bounds_verification: match (scanned, has_p0, patterns.has_safety_comments) {
                (false, ..) | (_, true, _) => 0.0,
                (_, _, true) => 5.0,
                (_, _, false) => 4.0,
            },
            divergence_testing: points(patterns.has_proptest_regressions, 5.0),
            memory_race_detection: points(patterns.has_miri_config, 5.0),
            // This analyzer performs no occupancy analysis, so a literal 5.0
            // was awarded to every input including an empty Rust crate. An
            // unmeasured criterion scores nothing.
            occupancy_bounds: 0.0,
        }
    }

    /// What the project has. Half of the points went to projects without any of it (GH-2725).
    fn score_reproducibility(patterns: &RustProjectPatterns) -> ReproducibilityScore {
        ReproducibilityScore {
            deterministic_output: points(patterns.has_golden_traces, 8.0),
            version_pinning: points(patterns.has_cargo_lock, 3.5)
                + points(patterns.has_cargo_lock && patterns.has_rust_toolchain, 1.5),
            hardware_specification: 0.0,
            benchmark_harness: points(patterns.has_criterion_benches, 4.0),
            ci_cd_integration: points(patterns.has_github_ci, 3.0),
        }
    }

    fn score_statistical_rigor(patterns: &RustProjectPatterns) -> StatisticalRigorScore {
        let has_benches = patterns.has_criterion_benches;
        StatisticalRigorScore {
            warmup_iterations: points(has_benches, 4.0),
            sample_count: points(has_benches, 4.0),
            outlier_analysis: points(has_benches, 4.0),
            confidence_intervals: points(has_benches, 3.0),
        }
    }

    fn score_historical_integrity(patterns: &RustProjectPatterns) -> HistoricalIntegrityScore {
        HistoricalIntegrityScore {
            fault_lineage: points(patterns.has_changelog, 4.0),
            regression_tests: points(patterns.has_proptest_regressions, 3.0),
            root_cause_documentation: points(patterns.has_changelog, 3.0),
        }
    }

    /// The criteria that this analyzer cannot judge at all, or not for this code.
    fn criteria_without_evidence(
        barrier_safety: &BarrierSafetyResult,
        coalescing: &CoalescingResult,
    ) -> Vec<UnmeasuredCriterion> {
        let mut missing = vec![
            UnmeasuredCriterion::new("A.5 Occupancy Bounds", 5.0),
            UnmeasuredCriterion::new("B.3 Hardware Specification", 5.0),
            UnmeasuredCriterion::new("C.1 PTX Inspection", 6.0),
            UnmeasuredCriterion::new("C.2 Register Allocation", 5.0),
            UnmeasuredCriterion::new("C.3 Occupancy Calculation", 5.0),
            UnmeasuredCriterion::new("F.1 Warp Efficiency", 2.0),
            UnmeasuredCriterion::new("F.3 Instruction Mix", 1.0),
        ];
        let no_barriers = barrier_safety.total_barriers == 0;
        let no_memory = coalescing.total_operations == 0;
        if no_barriers {
            missing.push(UnmeasuredCriterion::new("A.1 Barrier Safety", 5.0));
        }
        if no_memory {
            missing.push(UnmeasuredCriterion::new("C.4 Memory Layout", 4.0));
            missing.push(UnmeasuredCriterion::new("F.2 Memory Throughput", 2.0));
        }
        if no_barriers && no_memory {
            missing.push(UnmeasuredCriterion::new("A.2 Bounds Verification", 5.0));
        }
        missing.sort_by(|a, b| a.name.cmp(&b.name));
        missing
    }

    fn calculate_score(
        &self,
        defects: &[DetectedDefect],
        barrier_safety: &BarrierSafetyResult,
        coalescing: &CoalescingResult,
        path: &Path,
    ) -> PopperScore {
        let patterns = self.detect_rust_patterns(path);
        let has_memory = coalescing.total_operations > 0;
        let scanned = has_memory || barrier_safety.total_barriers > 0;

        // Transparency used to be four literals {3.0, 2.5, 2.5, 2.0} = exactly
        // the 10.0/20 every run reported — the same 10.0 for a repo with no GPU
        // code as for a source file that does not parse. Nothing in this
        // analyzer inspects PTX, register allocation or SM occupancy, so those
        // three criteria have no evidence behind them and score nothing;
        // memory layout is credited only when the coalescing pass actually
        // examined memory operations.
        let transparency = TransparencyScore {
            ptx_inspection: 0.0,
            register_allocation: 0.0,
            occupancy_calculation: 0.0,
            memory_layout: points(has_memory, 2.0),
        };
        // Same defect in category F: warp efficiency and instruction mix were
        // literals (1.0 and 0.5) that no pass in this analyzer measures.
        // `memory_throughput` is the only member derived from an observation.
        let gpu_simd_specific = GpuSimdSpecificScore {
            warp_efficiency: 0.0,
            memory_throughput: points(has_memory, coalescing.efficiency * 2.0),
            instruction_mix: 0.0,
        };

        PopperScore::calculate(
            Self::score_falsifiability(defects, barrier_safety, &patterns, scanned),
            Self::score_reproducibility(&patterns),
            transparency,
            Self::score_statistical_rigor(&patterns),
            Self::score_historical_integrity(&patterns),
            gpu_simd_specific,
        )
        .without(Self::criteria_without_evidence(barrier_safety, coalescing))
    }

    fn build_kaizen_metrics(&self, defects: &[DetectedDefect]) -> KaizenMetrics {
        let ticket_references: Vec<String> = defects
            .iter()
            .map(|d| d.defect_class.ticket_id.clone())
            .collect();

        let resolved_count = defects.iter().filter(|d| d.defect_class.resolved).count() as u32;

        // `pmat cuda-tdg kaizen` printed "Mean Time to Detect: 24.0 hours /
        // Mean Time to Fix: 48.0 hours / Escape Rate: 5.0% / Regression Rate:
        // 2.0%" for a one-file toy crate, for this 4000-file repo, and for the
        // repo windowed with --since — byte-identical, because those four
        // numbers were literals ("Default estimate") with no reference to any
        // git or issue history. MTTD/MTTF/escape rate/regression rate need
        // defect lifecycle data (when a defect was introduced, detected,
        // fixed, reopened) that nothing in this analyzer collects, so they are
        // reported as not-measured: NaN here, rendered as "not measured" in
        // text/markdown and as JSON null. `tickets_resolved` and
        // `ticket_references` below ARE derived from the scanned sources.
        KaizenMetrics {
            tickets_resolved: resolved_count,
            mttd: f64::NAN,
            mttf: f64::NAN,
            escape_rate: f64::NAN,
            regression_rate: f64::NAN,
            ticket_references,
        }
    }

    /// Check if quality gate passes
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn passes_quality_gate(&self, result: &CudaSimdTdgResult) -> bool {
        if !result.score.gateway_passed {
            return false;
        }

        if self.config.fail_on_p0 {
            let has_p0 = result
                .defects
                .iter()
                .any(|d| d.defect_class.severity == DefectSeverity::P0Critical);
            if has_p0 {
                return false;
            }
        }

        result.score.total >= self.config.min_score
    }
}

#[cfg(test)]
mod unmeasured_subscore_tests {
    //! Regression tests for the Popper sub-scores that were literal constants:
    //! Transparency was always exactly 10.0/20 and category F always 1.5/5, and
    //! Barrier Safety awarded a full 5.0 for a tree containing no barriers — so
    //! a plain Rust crate with zero CUDA/SIMD/WGPU code passed the gateway with
    //! the same 56.5/100 as a source file that does not parse.
    use super::CudaSimdAnalyzer;

    fn score_plain_rust(body: &str) -> super::PopperScore {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("plain.rs");
        std::fs::write(&file, body).unwrap();
        CudaSimdAnalyzer::new().analyze(&file).unwrap().score
    }

    #[test]
    fn test_no_gpu_evidence_scores_no_transparency_points() {
        let score = score_plain_rust("pub fn add(a: i32, b: i32) -> i32 { a + b }\n");

        assert_eq!(
            score.transparency.ptx_inspection, 0.0,
            "no PTX is ever inspected, so PTX inspection cannot score"
        );
        assert_eq!(score.transparency.occupancy_calculation, 0.0);
        assert_eq!(
            score.transparency.total(),
            0.0,
            "transparency was a constant 10.0/20 for every input"
        );
        assert_eq!(
            score.gpu_simd_specific.warp_efficiency, 0.0,
            "no warp analysis is performed, so warp efficiency cannot score"
        );
        assert_eq!(score.gpu_simd_specific.instruction_mix, 0.0);
    }

    #[test]
    fn test_absent_barriers_do_not_pass_the_falsifiability_gateway() {
        let score = score_plain_rust("pub fn add(a: i32, b: i32) -> i32 { a + b }\n");

        assert_eq!(
            score.falsifiability.barrier_safety, 0.0,
            "zero barriers means nothing was verified, not that everything is safe"
        );
        assert_eq!(score.falsifiability.occupancy_bounds, 0.0);
        assert!(
            !score.gateway_passed,
            "a crate with no GPU/SIMD code must not pass the CUDA falsifiability gateway"
        );
    }

    /// GH-2725: a project without lock file, benches, CI or changelog had about half of the
    /// points for reproducibility, statistics and history.
    #[test]
    fn a_project_without_anything_gets_no_points_and_is_told_what_nobody_measured() {
        let score = score_plain_rust("pub fn add(a: i32, b: i32) -> i32 { a + b }\n");
        assert_eq!(score.falsifiability.total(), 0.0);
        assert_eq!(score.reproducibility.total(), 0.0);
        assert_eq!(score.statistical_rigor.total(), 0.0);
        assert_eq!(score.historical_integrity.total(), 0.0);
        let names = score.not_measured.iter().map(|c| c.name.as_str());
        let names = names.collect::<Vec<_>>().join(", ");
        for criterion in ["A.1", "A.2", "B.3", "C.1", "F.2"] {
            assert!(names.contains(criterion), "{criterion}: {names}");
        }
    }

    #[test]
    fn test_a_file_that_does_not_parse_is_not_graded_as_a_pass() {
        let score = score_plain_rust("fn main( { let x = ;;;\n");
        assert!(!score.gateway_passed);
        assert_eq!(score.total, 0.0);
    }
}
