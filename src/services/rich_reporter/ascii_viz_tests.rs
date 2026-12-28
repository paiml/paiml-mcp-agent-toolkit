#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progress_bar_render() {
        let bar = ProgressBar::new(10);
        assert_eq!(bar.render(0.0), "[░░░░░░░░░░]");
        assert_eq!(bar.render(0.5), "[█████░░░░░]");
        assert_eq!(bar.render(1.0), "[██████████]");
    }

    #[test]
    fn test_progress_bar_clamp() {
        let bar = ProgressBar::new(10);
        assert_eq!(bar.render(-0.5), "[░░░░░░░░░░]");
        assert_eq!(bar.render(1.5), "[██████████]");
    }

    #[test]
    fn test_sparkline_render() {
        let spark = Sparkline::default();
        assert_eq!(spark.render(&[0, 7]), "▁█");
        assert_eq!(spark.render(&[0, 1, 2, 3, 4, 5, 6, 7]), "▁▂▃▄▅▆▇█");
    }

    #[test]
    fn test_box_drawer_horizontal() {
        let drawer = BoxDrawer::default();
        assert_eq!(drawer.horizontal(5), "─────");
    }

    #[test]
    fn test_table_renderer_header() {
        let table = TableRenderer::new(vec![10, 8, 6]);
        let header = table.render_header(&["File", "Score", "Status"]);
        assert!(header.contains("File"));
        assert!(header.contains("Score"));
        assert!(header.contains('┌'));
        assert!(header.contains('┐'));
    }

}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod comprehensive_coverage_tests {
    use super::*;

    // ==================== ProgressBar Tests ====================

    #[test]
    fn test_progress_bar_default() {
        let bar = ProgressBar::default();
        assert_eq!(bar.width, 20);
        assert_eq!(bar.fill_char, '█');
        assert_eq!(bar.empty_char, '░');
        assert!(!bar.use_color);
    }

    #[test]
    fn test_progress_bar_various_widths() {
        for width in [1, 5, 20, 50, 100] {
            let bar = ProgressBar::new(width);
            let result = bar.render(0.5);
            // Total length = width + 2 (for '[' and ']')
            assert_eq!(result.chars().count(), width + 2);
        }
    }

    #[test]
    fn test_progress_bar_render_small_fractions() {
        let bar = ProgressBar::new(10);
        let result = bar.render(0.05);
        // 5% of 10 = 0.5, rounds to 1
        assert!(result.contains('█'));
    }

    // ==================== Sparkline Tests ====================

    #[test]
    fn test_sparkline_default() {
        let spark = Sparkline::default();
        assert_eq!(spark.chars.len(), 8);
        assert_eq!(spark.chars[0], '▁');
        assert_eq!(spark.chars[7], '█');
    }

    #[test]
    fn test_sparkline_render_empty() {
        let spark = Sparkline::default();
        assert_eq!(spark.render(&[]), "");
    }

    #[test]
    fn test_sparkline_render_clamping() {
        let spark = Sparkline::default();
        // Values > 7 should be clamped to 7
        let result = spark.render(&[10, 15, 255]);
        assert_eq!(result.chars().count(), 3);
        for c in result.chars() {
            assert_eq!(c, '█'); // All should be max
        }
    }

}
