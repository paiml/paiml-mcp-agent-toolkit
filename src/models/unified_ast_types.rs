// Unified AST representation for cross-language code analysis
//
// This module provides a language-agnostic AST representation that enables
// consistent analysis across Rust, TypeScript/JavaScript, and Python codebases.
// Enhanced with formal verification metadata for proof-enriched ASTs.
//
// Split for file health (CB-040):
// - unified_ast_proof.rs: ProofAnnotation system
// - unified_ast_location.rs: Location, Span, BytePos, QualifiedName

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

/// Unique identifier for AST nodes
pub type NodeKey = u32;

/// Type alias for proof mappings
pub type ProofMap = HashMap<Location, Vec<ProofAnnotation>>;

include!("unified_ast_proof.rs");
include!("unified_ast_location.rs");
