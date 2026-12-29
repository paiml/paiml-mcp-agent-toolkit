//! What a contract says about its kani harnesses, against this repository.

use std::path::{Path, PathBuf};

/// Does this repository have anything at all that RUNS kani?
///
/// Deliberately generous: a Makefile target, a workflow step, or a script. If
/// none of them mentions kani, no harness in the tree has ever been discharged
/// here, whatever the contract says.
fn has_a_kani_runner() -> bool {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut candidates: Vec<PathBuf> = vec![root.join("Makefile")];
    for dir in ["\u{2e}github/workflows", "scripts"] {
        if let Ok(entries) = std::fs::read_dir(root.join(dir)) {
            candidates.extend(entries.flatten().map(|e| e.path()));
        }
    }
    candidates.iter().any(|p| {
        std::fs::read_to_string(p)
            .map(|t| t.contains("cargo kani") || t.contains("cargo-kani"))
            .unwrap_or(false)
    })
}

/// A contract may say `discharged` only if something here runs kani, and it has to say so then.
pub(crate) fn check_kani_claim(contract: &str) {
    let claims_discharged = contract
        .lines()
        .filter_map(|l| l.trim().strip_prefix("kani_status:"))
        .any(|v| v.trim() == "discharged");
    if claims_discharged {
        assert!(
            has_a_kani_runner(),
            "the contract claims its kani harnesses are discharged, but no Makefile target, \
             workflow step or script in this repository runs kani"
        );
    } else {
        assert!(
            !has_a_kani_runner(),
            "this repository now runs kani; the contract must stop saying its harnesses are \
             not discharged"
        );
    }
}
