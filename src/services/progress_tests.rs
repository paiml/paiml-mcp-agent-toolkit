// Included from progress.rs — unit tests and property tests
// NO use imports or #! inner attributes allowed (shares parent module scope)

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hidden_progress() {
        let progress = ProgressTracker::new(false);

        let spinner = progress.create_spinner("Test");
        assert!(spinner.is_hidden());

        let file_progress = progress.create_file_progress(100, "Files");
        assert!(file_progress.is_hidden());
    }

    #[test]
    fn test_progress_bar_spinner_and_style() {
        let spinner = SimpleProgressBar::new_spinner();
        assert_eq!(spinner.length(), None); // Spinner has no length

        spinner.enable_steady_tick(std::time::Duration::from_millis(100));
        spinner.tick();

        let style = SimpleProgressStyle::default_spinner();
        spinner.set_style(style);
    }

    #[test]
    fn test_tracker_additional_methods() {
        let tracker = ProgressTracker::new(true);

        // Test sub_progress
        let sub = tracker.create_sub_progress("Sub task", 50);
        assert!(!sub.is_hidden());

        // Test log_skipped_file
        tracker.log_skipped_file(std::path::Path::new("test.rs"), "test reason");

        // Test clear
        tracker.clear();
    }

    #[test]
    fn test_tracker_disabled_sub_progress() {
        let tracker = ProgressTracker::new(false);
        let sub = tracker.create_sub_progress("Sub task", 50);
        assert!(sub.is_hidden());
    }


/// Test that progress tracker methods work
    #[test]
    fn test_progress_tracker_methods() {
        let progress = ProgressTracker::new(true);

        let spinner = progress.create_spinner("Test");
        assert!(!spinner.is_hidden());

        let file_progress = progress.create_file_progress(100, "Files");
        assert!(!file_progress.is_hidden());

        }

#[test]
    fn test_progress_bar_operations() {
        let pb = SimpleProgressBar::new(100);
        pb.set_message("Testing");
        assert_eq!(pb.message(), "Testing");

        pb.set_position(50);
        pb.inc(10);
        }

#[test]
    fn test_hidden_progress_bar_no_output() {
        let pb = SimpleProgressBar::hidden();
        assert!(pb.is_hidden());

        // These should not print anything when hidden
        pb.finish_with_message("Should not print");
        }

#[test]
    fn test_progress_bar_clone() {
        let pb = SimpleProgressBar::new(100);
        pb.set_message("Original");
        pb.set_position(50);

        let cloned = pb.clone();
        assert_eq!(cloned.message(), "Original");
        assert_eq!(cloned.is_hidden(), pb.is_hidden());
    }
}

/// `pmat context --quiet` was byte-identical to `pmat context`, and `pmat
/// score --quiet` to `pmat score`.
///
/// Neither handler printed the surviving chatter itself: it came out of this
/// module. `ProgressTracker::create_spinner` announced "⏳ Analyzing
/// project..." and `SimpleProgressBar::finish_with_message` printed "Analyses
/// complete" / "Analysis complete!" (context) and "✅ Analysis complete"
/// (score, via the rust-project-score orchestrator) with an unguarded stderr
/// macro. Every consumer of a progress bar inherited that, which is why fixing
/// it per-handler would have been the wrong shape: the emitters now route
/// through `status_eprintln!`, so the existing `hidden` rule and the `--quiet`
/// rule are both honoured in the one place that prints.
#[cfg(test)]
mod progress_quiet_chatter_tests {
    use crate::cli::handlers::bottleneck_handler::quiet_chatter_tests::unguarded_stderr_lines;

    #[test]
    fn progress_emitters_obey_quiet() {
        for (what, source) in [
            ("progress bar", include_str!("progress_bar.rs")),
            ("progress tracker", include_str!("progress_tracking.rs")),
        ] {
            let leaking = unguarded_stderr_lines(source);
            assert!(
                leaking.is_empty(),
                "{what}: a progress bar prints nothing but chatter, so every \
                 line must be suppressible; unguarded: {leaking:?}"
            );
        }
    }
}
