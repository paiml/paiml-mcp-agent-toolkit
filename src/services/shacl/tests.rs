//! Unit tests & 1-triple planted-defect red falsifiers for PMAT-SHACL-001 Slice S1a.

use super::engine_ontology::OntologyShaclEngine;
use super::{ShaclBudgets, ShaclEngine, ShaclVerdict};
use provable_contracts::ontology::verdict::{Reason, Verdict as OntologyVerdict};

const VALID_SHAPE_YAML: &str = r#"
shapes:
  - id: ContractShape
    targetClass: "https://paiml.com/ns/pmat#Contract"
    properties:
      - path: "https://paiml.com/ns/pmat#version"
        minCount: 1
        maxCount: 1
"#;

const CONFORMING_DATA_NT: &str = "\
<https://paiml.com/id/c1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#Contract> .\n\
<https://paiml.com/id/c1> <https://paiml.com/ns/pmat#version> \"1.0.0\" .\n";

const PLANTED_DEFECT_DATA_NT: &str = "\
<https://paiml.com/id/c1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#Contract> .\n";

#[test]
fn shacl_conforms_and_planted_defect_flips_to_violation() {
    let engine = OntologyShaclEngine::default();
    let pass = engine.validate_strings("contract", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    assert_eq!(pass.verdict, ShaclVerdict::Conforms);
    assert_eq!(pass.verdict.exit_code(), 0);
    assert_eq!(pass.stats.focus_nodes, 1);
    assert_eq!(pass.stats.violations, 0);
    assert!(!pass.stats.nt_sha256.is_empty());

    // Planted 1-triple defect: remove the required version triple -> flips Conforms to Violation.
    let fail = engine.validate_strings("contract", VALID_SHAPE_YAML, PLANTED_DEFECT_DATA_NT, false);
    assert_eq!(fail.verdict, ShaclVerdict::Violation);
    assert_eq!(fail.verdict.exit_code(), 1);
    assert_eq!(fail.stats.focus_nodes, 1);
    assert_eq!(fail.stats.violations, 1);
    assert!(
        fail.findings
            .iter()
            .any(|f| f.component.to_ascii_lowercase().contains("mincount")),
        "expected minCount constraint component, got {:?}",
        fail.findings
    );
}

#[test]
fn shacl_exit_lattice_malformed_and_refused() {
    let engine = OntologyShaclEngine::default();

    // Exit 2 (Malformed): broken N-Triples syntax.
    let bad_nt = engine.validate_strings("contract", VALID_SHAPE_YAML, "not valid ntriples", false);
    assert_eq!(bad_nt.verdict, ShaclVerdict::Malformed);
    assert_eq!(bad_nt.verdict.exit_code(), 2);

    // Exit 3 (Refused): empty data graph.
    let empty = engine.validate_strings("contract", VALID_SHAPE_YAML, "", false);
    assert_eq!(empty.verdict, ShaclVerdict::Refused);
    assert_eq!(empty.verdict.exit_code(), 3);

    // Exit 3 (Refused): forbidden DX-3 SPARQL SERVICE keyword.
    let service_yaml = format!(
        "{VALID_SHAPE_YAML}\n# query\nselect: \"SELECT * WHERE {{ SERVICE <http://x> {{ ?s ?p ?o }} }}\"\n"
    );
    let refused = engine.validate_strings("contract", &service_yaml, CONFORMING_DATA_NT, false);
    assert_eq!(refused.verdict, ShaclVerdict::Refused);
    assert_eq!(refused.verdict.exit_code(), 3);
}

#[test]
fn dx3_allows_benign_delete_iri_and_refuses_ttl_sparql_update() {
    let engine = OntologyShaclEngine::default();
    let benign_shape = r#"
shapes:
  - id: ClearCacheShape
    targetClass: "https://paiml.com/ns/pmat#Contract"
    properties:
      - path: "https://paiml.com/ns/pmat#delete"
        minCount: 1
"#;
    let benign_nt = "\
<https://paiml.com/id/c1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#Contract> .\n\
<https://paiml.com/id/c1> <https://paiml.com/ns/pmat#delete> \"ok\" .\n";
    let ok = engine.validate_strings("benign", benign_shape, benign_nt, false);
    assert_eq!(ok.verdict, ShaclVerdict::Conforms);

    let dir = tempfile::tempdir().expect("tempdir");
    let bad_ttl = dir.path().join("bad.shapes.ttl");
    std::fs::write(
        &bad_ttl,
        "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:select \"DELETE WHERE { ?s ?p ?o }\" .\n",
    )
    .expect("write ttl");
    let refused = engine.check_shapes(&bad_ttl);
    assert_eq!(refused.verdict, ShaclVerdict::Refused);
    assert_eq!(refused.verdict.exit_code(), 3);
}

#[test]
fn budgets_fail_closed_as_malformed() {
    let step_limited = OntologyShaclEngine::new(ShaclBudgets {
        max_steps: 1,
        ..Default::default()
    });
    let r_steps = step_limited.validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    assert_eq!(r_steps.verdict, ShaclVerdict::Malformed);

    let row_limited = OntologyShaclEngine::new(ShaclBudgets {
        max_rows: 0,
        ..Default::default()
    });
    let r_rows = row_limited.validate_strings("c", VALID_SHAPE_YAML, PLANTED_DEFECT_DATA_NT, false);
    assert_eq!(r_rows.verdict, ShaclVerdict::Malformed);

    let depth_limited = OntologyShaclEngine::new(ShaclBudgets {
        max_depth: 0,
        ..Default::default()
    });
    let r_depth = depth_limited.validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    assert_eq!(r_depth.verdict, ShaclVerdict::Malformed);
}

#[test]
fn strict_severity_and_dual_run_determinism() {
    let warn_shape = r#"
shapes:
  - id: WarnShape
    targetClass: "https://paiml.com/ns/pmat#Contract"
    properties:
      - path: "https://paiml.com/ns/pmat#version"
        minCount: 1
        severity: warning
"#;
    let engine = OntologyShaclEngine::default();
    let lenient = engine.validate_strings("w", warn_shape, PLANTED_DEFECT_DATA_NT, false);
    assert_eq!(lenient.verdict, ShaclVerdict::Conforms);
    assert_eq!(lenient.stats.warnings, 1);

    let strict = engine.validate_strings("w", warn_shape, PLANTED_DEFECT_DATA_NT, true);
    assert_eq!(strict.verdict, ShaclVerdict::Violation);

    let r1 = engine.validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    let r2 = engine.validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    assert_eq!(r1.stats.nt_sha256, r2.stats.nt_sha256);
    assert_eq!(r1.findings, r2.findings);
}

#[test]
fn shacl_verdict_adapts_083_ontology_verdict() {
    assert_eq!(
        ShaclVerdict::from_ontology_verdict(OntologyVerdict::Pass),
        ShaclVerdict::Conforms
    );
    assert_eq!(
        ShaclVerdict::from_ontology_verdict(OntologyVerdict::Fail),
        ShaclVerdict::Violation
    );
    assert_eq!(
        ShaclVerdict::from_ontology_verdict(OntologyVerdict::Unknown(Reason::ALL[0])),
        ShaclVerdict::Refused
    );
    assert_eq!(
        ShaclVerdict::Violation.worst(ShaclVerdict::Refused),
        ShaclVerdict::Refused
    );
}

#[test]
fn file_pair_check_and_validate_from_disk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let shape_path = dir.path().join("site.shapes.yaml");
    let data_path = dir.path().join("site.nt");
    let ttl_path = dir.path().join("site.shapes.ttl");
    std::fs::write(&shape_path, VALID_SHAPE_YAML).expect("write shape");
    std::fs::write(&data_path, CONFORMING_DATA_NT).expect("write nt");
    std::fs::write(&ttl_path, "@prefix sh: <http://www.w3.org/ns/shacl#> .\n").expect("write ttl");

    let engine = OntologyShaclEngine::default();
    assert_eq!(
        engine.check_shapes(&shape_path).verdict,
        ShaclVerdict::Conforms
    );
    assert_eq!(
        engine.validate_pair(&shape_path, &data_path, false).verdict,
        ShaclVerdict::Conforms
    );
    assert_eq!(
        engine.check_shapes(&ttl_path).verdict,
        ShaclVerdict::Conforms
    );
    assert_eq!(
        engine.validate_pair(&ttl_path, &data_path, false).verdict,
        ShaclVerdict::Refused
    );
}
