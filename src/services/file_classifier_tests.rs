// Unit tests for file_classifier
// Included from file_classifier.rs - do NOT add `use` imports or `#!` attributes here.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    fn shared_large_a_bytes() -> &'static [u8] {
        static BUF: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BUF.get_or_init(|| vec![b'a'; DEFAULT_MAX_FILE_SIZE + 1])
    }
}
