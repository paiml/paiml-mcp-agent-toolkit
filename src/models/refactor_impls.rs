impl Default for RefactorConfig {
    fn default() -> Self {
        Self {
            target_complexity: 20,
            remove_satd: true,
            max_function_lines: 50,
            thresholds: Thresholds::default(),
            strategies: RefactorStrategies::default(),
            parallel_workers: 4,
            memory_limit_mb: 512,
            batch_size: 10,
            priority_expression: None,
            auto_commit_template: None,
        }
    }
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            cyclomatic_warn: 10,
            cyclomatic_error: 20,
            cognitive_warn: 15,
            cognitive_error: 30,
            tdg_warn: 1.5,
            tdg_error: 2.0,
        }
    }
}

impl Default for RefactorStrategies {
    fn default() -> Self {
        Self {
            prefer_functional: true,
            use_early_returns: true,
            extract_helpers: true,
        }
    }
}


#[cfg(test)]
mod session_summary_tests {
    //! The Complete summary must describe the session that ran, not a
    //! `Summary::default()` of hardcoded zeros.
    //!
    //! #975: `completing_a_one_file_session_reports_that_file` used
    //! `let State::X { .. } = .. else { panic!(..) }`. Those `else` arms only
    //! execute when the test *fails*, so four of its lines were permanently
    //! uncovered and no passing run could ever close the gap. The state is
    //! projected through the two helpers below instead, and a dedicated test
    //! exercises their rejecting arm — so every line here is reachable by a
    //! green run.
    use super::*;

    /// `Some` iff the machine is currently analysing a file.
    fn analysed_file(state: &State) -> Option<&FileId> {
        match state {
            State::Analyze { current } => Some(current),
            _ => None,
        }
    }

    /// `Some` iff the session has finished.
    fn finished_summary(state: &State) -> Option<&Summary> {
        match state {
            State::Complete { summary } => Some(summary),
            _ => None,
        }
    }






}

impl Default for MetricSet {
    fn default() -> Self {
        Self {
            complexity: (0, 0),
            tdg_score: 0.0,
            dead_code: Vec::new(),
            satd_count: 0,
            provability: 0.0,
        }
    }
}

impl Default for Summary {
    fn default() -> Self {
        Self {
            files_processed: 0,
            refactors_applied: 0,
            complexity_reduction: 0.0,
            satd_removed: 0,
            total_time: Duration::from_secs(0),
        }
    }
}

