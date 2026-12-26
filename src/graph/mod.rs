// Graph analysis module for PMAT
// Following extreme TDD with zero SATD tolerance

pub mod aprender_adapter;
pub mod builder;
pub mod centrality;
pub mod community;
pub mod context_annotator;
pub mod pagerank;
pub mod structure;
pub mod symbol_table;
pub mod types;

pub use builder::*;
pub use centrality::*;
pub use community::*;
pub use context_annotator::*;
pub use pagerank::*;
pub use structure::*;
pub use types::*;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
