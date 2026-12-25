// Debug reporter for tracking file classification decisions
// Included from file_classifier.rs - do NOT add `use` imports or `#!` attributes here.

struct VendorRules {
    path_patterns: Vec<&'static str>,
    file_patterns: Vec<&'static str>,
    content_signatures: Vec<&'static [u8]>,
}
