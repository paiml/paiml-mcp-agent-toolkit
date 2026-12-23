// Barrier detection and CUDA memory pattern analysis
// Included into detection.rs via include!()

const BARRIERS: [&str; 6] = [
    "__syncthreads",
    "__syncwarp",
    "bar.sync",
    "workgroupBarrier",
    "storageBarrier",
    "textureBarrier",
];

/// The words of a line of code.
fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
}

/// Whether a thread can leave the function in one of the lines before the barrier. The way
/// back goes through every block, up to the start of the function.
fn has_early_return(before: &[String], ptx: bool) -> bool {
    let leaves = |word: &str| word == "return" || (ptx && matches!(word, "ret" | "exit"));
    let mut closed = 0;
    for (number, line) in before.iter().enumerate().rev() {
        if words(line).any(leaves) {
            return true;
        }
        closed += line.matches('}').count();
        let opened = line.matches('{').count();
        if opened > closed && starts_function(before, number) {
            return false;
        }
        closed = closed.saturating_sub(opened);
    }
    false
}

/// Whether the block that opens in this line is a function, not a loop, an `if` or a bare block.
fn starts_function(lines: &[String], number: usize) -> bool {
    let before = lines[number].split('{').next().unwrap_or_default();
    let before = before.trim_matches(|c: char| c == '}' || c.is_whitespace());
    let head = if before.is_empty() {
        let mut above = lines[..number].iter().map(|line| line.trim());
        above.rfind(|line| !line.is_empty()).unwrap_or_default()
    } else {
        before
    };
    let block = ["if", "else", "for", "while", "do", "switch", "case", "default", "loop"];
    let is_block = words(head).next().is_some_and(|word| block.contains(&word));
    !is_block && !head.ends_with([';', '{', '}'])
}

impl CudaSimdAnalyzer {

    /// Count the barriers of CUDA, PTX and WGSL code, and report those a thread can miss.
    fn detect_barrier_issues(&self, content: &str, path: &Path, analysis: &mut FileAnalysis) {
        let code = |line: &'_ str| line.split("//").next().unwrap_or_default().to_string();
        let lines: Vec<String> = content.lines().map(code).collect();

        for (line_num, line) in lines.iter().enumerate() {
            let Some(barrier) = BARRIERS.iter().find(|barrier| line.contains(*barrier)) else {
                continue;
            };
            analysis.barrier_safety.total_barriers += 1;
            if has_early_return(&lines[..line_num], *barrier == "bar.sync") {
                self.report_barrier_issue(barrier, line, line_num, path, analysis);
            } else {
                analysis.barrier_safety.safe_barriers += 1;
            }
        }

        if analysis.barrier_safety.total_barriers > 0 {
            analysis.barrier_safety.safety_score = analysis.barrier_safety.safe_barriers as f64
                / analysis.barrier_safety.total_barriers as f64;
        }
    }

    /// Report an unsafe barrier issue with defect
    fn report_barrier_issue(
        &self,
        barrier_type: &str,
        line: &str,
        line_num: usize,
        path: &Path,
        analysis: &mut FileAnalysis,
    ) {
        analysis.barrier_safety.unsafe_barriers.push(BarrierIssue {
            line: line_num + 1,
            barrier_type: barrier_type.to_string(),
            issue: "PARITY-114: Possible thread exit before barrier".to_string(),
            exit_paths: vec!["Early return detected before barrier".to_string()],
        });
        if let Some(defect_class) = self.taxonomy.get("PARITY-114") {
            analysis.defects.push(DetectedDefect {
                defect_class: defect_class.clone(),
                file_path: path.to_path_buf(),
                line: Some(line_num + 1),
                snippet: Some(line.trim().to_string()),
                suggestion: Some("Ensure all threads reach barrier or use cooperative groups".to_string()),
            });
        }
    }

    fn detect_memory_patterns(&self, content: &str, path: &Path, analysis: &mut FileAnalysis) {
        let is_ptx = path.extension().is_some_and(|e| e == "ptx");

        if is_ptx {
            self.detect_ptx_memory_patterns(content, path, analysis);
            return;
        }

        for (line_num, line) in content.lines().enumerate() {
            if line.contains("[threadIdx.x") || line.contains("[tid") || line.contains("global_mem[") {
                Self::record_indexed_access(line_num, line, &mut analysis.coalescing);
            }
            if line.contains("__shared__") && line.contains("[threadIdx") {
                if line.contains("% 32") || line.contains("& 31") {
                    analysis.coalescing.coalesced_operations += 1;
                }
            }
        }

        if analysis.coalescing.total_operations > 0 {
            analysis.coalescing.efficiency = analysis.coalescing.coalesced_operations as f64
                / analysis.coalescing.total_operations as f64;
        }
    }

    /// Count one thread-indexed memory access; strided accesses are flagged, the rest coalesce.
    fn record_indexed_access(line_num: usize, line: &str, coalescing: &mut CoalescingResult) {
        coalescing.total_operations += 1;
        if line.contains("* stride") || line.contains("* STRIDE") {
            coalescing.problematic_accesses.push(MemoryAccessIssue {
                line: line_num + 1,
                pattern: AccessPattern::Strided { stride: 0 },
                impact: "Strided access may reduce memory throughput".to_string(),
            });
        } else {
            coalescing.coalesced_operations += 1;
        }
    }
}
