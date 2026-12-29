// help_generator_utils.rs — included by help_generator.rs
// Contains free utility functions: levenshtein distance and string truncation.

/// Truncate string to max length with ellipsis
fn truncate_str(s: &str, max_len: usize) -> String {
    batuta_common::display::truncate_str(s, max_len)
}
