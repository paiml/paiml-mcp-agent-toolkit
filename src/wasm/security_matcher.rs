// Operator matching logic for WASM security pattern detection.
// Included from security.rs -- shares parent module scope (no `use` imports here).

impl OperatorMatcher {
    /// Check if operator matches pattern
    fn matches(&self, op: &Operator) -> bool {
        use Operator::{
            BrIf, CallIndirect, I32Add, I32And, I32Load, I32LtU, I32RemU, I32Store, MemoryGrow,
        };
        use OperatorMatcher as M;

        #[allow(clippy::match_like_matches_macro)]
        match (self, op) {
            (M::I32Add, I32Add) => true,
            (M::I32RemU, I32RemU) => true,
            (M::I32And, I32And) => true,
            (M::I32LtU, I32LtU) => true,
            (M::I32Load, I32Load { .. }) => true,
            (M::I32Store, I32Store { .. }) => true,
            (M::BrIf, BrIf { .. }) => true,
            (M::CallIndirect, CallIndirect { .. }) => true,
            (M::MemoryGrow, MemoryGrow { .. }) => true,
            _ => false,
        }
    }
}
