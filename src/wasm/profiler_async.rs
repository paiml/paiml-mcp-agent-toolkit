/// The first memory of the module, imported or its own.
pub(super) fn declared_memory(binary: &[u8]) -> Result<Option<wasmparser::MemoryType>> {
    Ok(super::verifier::module_memories(binary)?.first().copied())
}

/// Non-blocking profiler using shadow stack instrumentation
pub struct AsyncProfiler {
    shadow_stacks: Arc<RwLock<Vec<ShadowStack>>>,
    
    sample_interval: Duration,
}

impl Default for AsyncProfiler {
    fn default() -> Self {
        Self::new()
    }
}

impl AsyncProfiler {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            shadow_stacks: Arc::new(RwLock::new(Vec::new())),
            sample_interval: Duration::from_millis(10), // 10ms sampling
        }
    }

    /// Profile a WASM module
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn profile_module(&self, binary: &[u8]) -> Result<ProfilingReport> {
        // Parse and analyze the module
        let instruction_mix = self.analyze_instruction_mix(binary)?;
        let hot_functions = self.identify_hot_functions(binary)?;
        let memory_usage = self.analyze_memory_usage(binary)?;

        Ok(ProfilingReport {
            instruction_mix,
            hot_functions,
            memory_usage,
        })
    }

    /// Analyze instruction mix in the module
    fn analyze_instruction_mix(&self, binary: &[u8]) -> Result<InstructionMix> {
        let mut total = 0;
        let mut control_flow = 0;
        let mut memory_ops = 0;
        let mut arithmetic = 0;
        let mut calls = 0;

        for payload in wasmparser::Parser::new(0).parse_all(binary) {
            let payload = payload?;

            if let Payload::CodeSectionEntry(body) = payload {
                let reader = body.get_operators_reader()?;

                for op in reader {
                    let operator = op?;
                    total += 1;

                    match categorize_for_profiling(&operator) {
                        InstructionCategory::ControlFlow => control_flow += 1,
                        InstructionCategory::Memory => memory_ops += 1,
                        InstructionCategory::Arithmetic => arithmetic += 1,
                        InstructionCategory::Call => calls += 1,
                        InstructionCategory::Other => {}
                    }
                }
            }
        }

        Ok(InstructionMix {
            total_instructions: total,
            control_flow,
            memory_ops,
            arithmetic,
            calls,
        })
    }

    /// Identify hot functions through static analysis
    fn identify_hot_functions(&self, binary: &[u8]) -> Result<Vec<HotFunction>> {
        let mut functions = Vec::new();
        let mut function_sizes = Vec::new();
        let mut total_size = 0;

        for payload in wasmparser::Parser::new(0).parse_all(binary) {
            let payload = payload?;

            if let Payload::CodeSectionEntry(body) = payload {
                // wasmparser 0.258 changed `FunctionBody::range()` to
                // `Range<u64>`, and `Range<u64>` has no `len()` — that method
                // comes from `ExactSizeIterator`, which is implemented only for
                // the pointer-sized ranges. Subtracting is the same arithmetic
                // `len()` did, stated explicitly.
                let r = body.range();
                let size = usize::try_from(r.end - r.start).unwrap_or(usize::MAX);
                function_sizes.push(size);
                total_size += size;
            }
        }

        // Identify functions by relative size (heuristic for hot functions)
        for (idx, &size) in function_sizes.iter().enumerate() {
            if size > 0 {
                let percentage = (size as f64 / total_size as f64) * 100.0;

                // Consider functions > 5% of code as potentially hot
                if percentage > 5.0 {
                    functions.push(HotFunction {
                        name: format!("func_{idx}"),
                        samples: size, // Using size as proxy for samples
                        percentage,
                    });
                }
            }
        }

        // Sort by percentage descending
        functions.sort_by(|a, b| {
            b.percentage
                .partial_cmp(&a.percentage)
                .expect("internal error")
        });

        Ok(functions)
    }

    /// The declared size of the memory. No memory is 0 pages.
    fn analyze_memory_usage(&self, binary: &[u8]) -> Result<MemoryProfile> {
        let memory = declared_memory(binary)?;
        let initial_pages = memory.map_or(0, |memory| memory.initial as u32);
        let max_pages = memory.and_then(|memory| memory.maximum).map(|pages| pages as u32);

        Ok(MemoryProfile {
            initial_pages,
            max_pages,
            growth_events: Vec::new(), // Would be populated during runtime
        })
    }


}

/// Only tests need these.
#[cfg(test)]
impl AsyncProfiler {
    /// Snapshot the shadow stacks collected so far by [`Self::start_sampling`].
    pub fn samples(&self) -> Option<Vec<ShadowStack>> {
        self.shadow_stacks.read().ok().map(|s| s.clone())
    }
}

#[cfg(test)]
mod start_sampling_tests {
    //! #974. `start_sampling` had no test at all, and no caller: the samples it
    //! collected went into a private vector nothing could read.
    //!
    //! Every test here runs on a **paused** tokio clock (`start_paused = true`),
    //! so the sample counts are exact rather than timing-dependent — a test that
    //! only asserted "some samples appeared" would still pass if the
    //! `sample_interval` argument were ignored.
    use super::*;







    #[test]
    fn a_poisoned_lock_reports_not_measured_rather_than_empty() {
        let profiler = AsyncProfiler::new();
        let stacks = profiler.shadow_stacks.clone();
        let poisoner = std::thread::spawn(move || {
            let _guard = stacks.write().expect("first write must succeed");
            panic!("poison the shadow stack lock");
        });
        assert!(poisoner.join().is_err(), "the poisoning thread must panic");

        assert!(
            profiler.samples().is_none(),
            "an unreadable lock is `not measured` (None), never an empty sample set"
        );
    }

}
