// Tests for unified protocol service
// Extracted for file health compliance (CB-040)
// Split into submodules via include!() for PMAT file size compliance

use super::*;

mod tests {
    use super::*;

    include!("service_tests_core.rs");
    include!("service_tests_requests.rs");
}
