use super::*;

#[cfg(test)]
mod analysis_budget_tests {
    //! `--timeout` must be a bound, not a banner. See
    //! `run_within_analysis_budget`.
    use super::run_within_analysis_budget;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn work_that_finishes_inside_the_budget_returns_its_value() {
        let got: u32 = run_within_analysis_budget("Test analysis", 30, async { Ok(7) })
            .await
            .expect("work well inside the budget must not be cancelled");
        assert_eq!(got, 7);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn work_that_outlives_the_budget_fails_and_names_the_budget() {
        let started = std::time::Instant::now();
        let err = run_within_analysis_budget("Test analysis", 1, async {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            Ok(())
        })
        .await
        .expect_err("30s of work under a 1s budget must not report success");

        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(10),
            "the budget must cut the work short, took {elapsed:?}"
        );
        let msg = err.to_string();
        assert!(
            msg.contains("timed out after 1 seconds"),
            "the error must name the budget that was exceeded, got: {msg}"
        );
        assert!(
            msg.contains("--timeout"),
            "the error must name the knob that moves the budget, got: {msg}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_zero_budget_fails_rather_than_meaning_unlimited() {
        let err = run_within_analysis_budget("Test analysis", 0, async {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            Ok(())
        })
        .await
        .expect_err("--timeout 0 must not silently mean 'no limit'");
        assert!(
            err.to_string().contains("timed out after 0 seconds"),
            "got: {err}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_panicking_analysis_is_reported_as_a_panic_not_a_timeout() {
        let err = run_within_analysis_budget("Test analysis", 30, async {
            panic!("boom");
            #[allow(unreachable_code)]
            Ok(())
        })
        .await
        .expect_err("a panicking analysis must not be reported as success");
        let msg = err.to_string();
        assert!(msg.contains("panicked"), "got: {msg}");
        assert!(
            !msg.contains("timed out"),
            "a panic must not be dressed up as a timeout, got: {msg}"
        );
    }
}

#[cfg(test)]
mod include_flags_are_switches_tests {
    //! `#[arg(long, default_value = "true")]` on a `bool` makes clap emit
    //! `ArgAction::SetTrue` for a value that is already `true`: the flag is a
    //! no-op when passed and `--flag=false` is a parse error. Seven flags
    //! documented as "Enable/Include X" behaved that way — `analyze
    //! comprehensive --include-tdg --include-duplicates` produced byte-identical
    //! JSON to no flags at all, and `analyze web-assembly --include-text` could
    //! not stop `.wasm` files being collected.
    use super::AnalyzeCommands;
    use clap::Parser;

    #[derive(Parser)]
    struct Harness {
        #[command(subcommand)]
        cmd: AnalyzeCommands,
    }

    fn parse(args: &[&str]) -> AnalyzeCommands {
        // 8MB stack, on its own thread: clap's generated parser recurses deeply
        // enough over this command tree to overflow the default 2MB test stack,
        // the same reason every other clap parsing test in this crate spawns a
        // thread (see `cli::commands::tests_cli_parsing`). Parsing inline aborts
        // the whole test binary with SIGABRT — invisible under
        // `RUST_MIN_STACK=8388608`, which is how `pmat verify` runs the suite,
        // but fatal in CI's coverage job, which sets no such variable.
        let argv: Vec<String> = std::iter::once("pmat".to_string())
            .chain(args.iter().map(|s| (*s).to_string()))
            .collect();
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                Harness::try_parse_from(&argv)
                    .unwrap_or_else(|e| panic!("failed to parse {argv:?}: {e}"))
                    .cmd
            })
            .expect("spawn clap parse thread")
            .join()
            .expect("clap parse thread panicked")
    }

    fn comprehensive_flags(args: &[&str]) -> (bool, bool, bool, bool, bool) {
        match parse(args) {
            AnalyzeCommands::Comprehensive {
                include_duplicates,
                include_dead_code,
                include_defects,
                include_complexity,
                include_tdg,
                ..
            } => (
                include_duplicates,
                include_dead_code,
                include_defects,
                include_complexity,
                include_tdg,
            ),
            other => panic!("expected Comprehensive, got {other:?}"),
        }
    }

    fn wasm_flags(args: &[&str]) -> (bool, bool) {
        match parse(args) {
            AnalyzeCommands::WebAssembly {
                include_binary,
                include_text,
                ..
            } => (include_binary, include_text),
            other => panic!("expected WebAssembly, got {other:?}"),
        }
    }

    #[test]
    fn comprehensive_include_flags_default_on() {
        assert_eq!(
            comprehensive_flags(&["comprehensive"]),
            (true, true, true, true, true)
        );
    }

    #[test]
    fn comprehensive_include_flags_can_be_turned_off() {
        assert!(
            !comprehensive_flags(&["comprehensive", "--include-tdg=false"]).4,
            "--include-tdg=false must disable it"
        );
        assert!(
            !comprehensive_flags(&["comprehensive", "--include-duplicates=false"]).0,
            "--include-duplicates=false must disable it"
        );
        assert_eq!(
            comprehensive_flags(&[
                "comprehensive",
                "--include-dead-code=false",
                "--include-defects=false",
                "--include-complexity=false",
            ]),
            (true, false, false, false, true)
        );
    }

    #[test]
    fn comprehensive_bare_flag_still_means_enabled() {
        assert_eq!(
            comprehensive_flags(&["comprehensive", "--include-tdg", "--include-duplicates"]),
            (true, true, true, true, true)
        );
    }

    #[test]
    fn web_assembly_kind_flags_can_select_one_kind() {
        assert_eq!(wasm_flags(&["web-assembly"]), (true, true));
        assert_eq!(
            wasm_flags(&["web-assembly", "--include-binary=false"]),
            (false, true),
            "--include-binary=false must select .wat only"
        );
        assert_eq!(
            wasm_flags(&["web-assembly", "--include-text=false"]),
            (true, false),
            "--include-text=false must select .wasm only"
        );
    }
}
