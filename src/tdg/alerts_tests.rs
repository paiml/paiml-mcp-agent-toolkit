// Tests for TDG alerts
// Extracted to separate file for file health compliance (CB-040)

use super::*;

mod tests {
    use super::*;
}

mod property_tests {
    use proptest::prelude::*;

    include!("alerts_tests_property.rs");
}

mod comprehensive_tests {
    use super::*;
}
