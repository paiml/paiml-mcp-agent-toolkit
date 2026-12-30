//! Unit tests & 1-triple planted-defect red falsifiers for PMAT-SHACL-001 Slice S1.

use super::engine_ontology::OntologyShaclEngine;
use super::{ShaclBudgets, ShaclEngine, ShaclVerdict};

const VALID_SHAPE_YAML: &str = r#"
shapes:
  - id: ContractShape
    targetClass: "https://paiml.com/ns/pmat#Contract"
    properties:
      - path: "https://paiml.com/ns/pmat#version"
        minCount: 1
        maxCount: 1
"#;

const VALID_SHAPE_TTL: &str = r#"
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix pmat: <https://paiml.com/ns/pmat#> .

pmat:ContractShape a sh:NodeShape ;
  sh:targetClass pmat:Contract ;
  sh:property [
    sh:path pmat:version ;
    sh:minCount 1 ;
    sh:maxCount 1 ;
  ] .
"#;

const CONFORMING_DATA_NT: &str = "\
<https://paiml.com/id/c1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#Contract> .\n\
<https://paiml.com/id/c1> <https://paiml.com/ns/pmat#version> \"1.0.0\" .\n";

const PLANTED_DEFECT_DATA_NT: &str = "\
<https://paiml.com/id/c1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#Contract> .\n";

#[test]
fn valid_yaml_and_turtle_shapes_pass_dx3() {
    let dir = tempfile::tempdir().expect("tempdir");
    let yaml_path = dir.path().join("contract.shapes.yaml");
    let ttl_path = dir.path().join("contract.shapes.ttl");
    std::fs::write(&yaml_path, VALID_SHAPE_YAML).expect("write yaml");
    std::fs::write(&ttl_path, VALID_SHAPE_TTL).expect("write ttl");

    let engine = OntologyShaclEngine::default();
    let y = engine.check_shapes(&yaml_path);
    assert_eq!(y.verdict, ShaclVerdict::Conforms);
    assert_eq!(y.verdict.exit_code(), 0);
    assert_eq!(y.shapes, 1);

    let t = engine.check_shapes(&ttl_path);
    assert_eq!(t.verdict, ShaclVerdict::Conforms);
    assert_eq!(t.shapes, 1);
}

#[test]
fn yaml_and_native_turtle_validate_and_planted_defect_flips_verdict() {
    let engine = OntologyShaclEngine::default();
    let pass = engine.validate_strings("contract", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    assert_eq!(pass.verdict, ShaclVerdict::Conforms);
    assert_eq!(pass.stats.focus_nodes, 1);
    assert_eq!(pass.stats.nt_sha256.len(), 64);

    let fail = engine.validate_strings("contract", VALID_SHAPE_YAML, PLANTED_DEFECT_DATA_NT, false);
    assert_eq!(fail.verdict, ShaclVerdict::Violation);
    assert_eq!(fail.verdict.exit_code(), 1);
    assert_eq!(fail.stats.violations, 1);
    assert!(fail
        .findings
        .iter()
        .any(|f| f.component.to_ascii_lowercase().contains("mincount")));

    let dir = tempfile::tempdir().expect("tempdir");
    let ttl = dir.path().join("contract.shapes.ttl");
    let good = dir.path().join("good.nt");
    let bad = dir.path().join("bad.nt");
    std::fs::write(&ttl, VALID_SHAPE_TTL).expect("write ttl");
    std::fs::write(&good, CONFORMING_DATA_NT).expect("write good");
    std::fs::write(&bad, PLANTED_DEFECT_DATA_NT).expect("write bad");
    assert_eq!(
        engine.validate_pair(&ttl, &good, false).verdict,
        ShaclVerdict::Conforms
    );
    let ttl_fail = engine.validate_pair(&ttl, &bad, false);
    assert_eq!(ttl_fail.verdict, ShaclVerdict::Violation);
    assert_eq!(ttl_fail.stats.violations, 1);
}

#[test]
fn dx3_refuses_adversarial_turtle_sparql_and_owl_imports() {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = OntologyShaclEngine::default();
    let cases = [
        (
            "multiline_quote.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:select \"\"\"SELECT $this WHERE { $this ?p \"#\" . SERVICE <http://evil.example> { $this ?p ?o } }\"\"\" .\n",
        ),
        (
            "inline_comment.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:select \"DELETE # c\\nWHERE { ?s ?p ?o }\" .\n",
        ),
        (
            "unicode_escape.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:select \"SELECT $this WHERE { \\u0053ERVICE <http://evil.example> { $this ?p ?o } }\" .\n",
        ),
        (
            "dollar_service.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:select \"SELECT $this WHERE { SERVICE $ep { $this ?p ?o } }\" .\n",
        ),
        (
            "this_rebind.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:select \"SELECT $this WHERE { BIND(\\\"x\\\" AS $this) }\" .\n",
        ),
        (
            "sh_ask.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n[] sh:ask \"ASK { ?s ?p ?o }\" .\n",
        ),
        (
            "owl_imports.ttl",
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<https://paiml.com/g> owl:imports <https://evil.example/a.ttl> .\n",
        ),
    ];
    for (name, body) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, body).expect("write case");
        let rep = engine.check_shapes(&path);
        assert_eq!(rep.verdict, ShaclVerdict::Refused, "case {name}: {rep:?}");
        assert_eq!(rep.verdict.exit_code(), 3);
    }
}

#[test]
fn malformed_and_empty_turtle_fail_closed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = OntologyShaclEngine::default();
    for (name, body) in [
        ("broken_parens.ttl", "((("),
        (
            "missing_obj.ttl",
            "<https://example.org/s> <https://example.org/p> .",
        ),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, body).expect("write ttl");
        let rep = engine.check_shapes(&path);
        assert_eq!(rep.verdict, ShaclVerdict::Malformed, "case {name}: {rep:?}");
        assert_eq!(rep.verdict.exit_code(), 2);
    }
    for (name, body) in [
        ("empty.ttl", ""),
        (
            "prefix_only.ttl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> .\n",
        ),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, body).expect("write empty ttl");
        let rep = engine.check_shapes(&path);
        assert_eq!(rep.verdict, ShaclVerdict::Refused, "case {name}: {rep:?}");
        assert_eq!(rep.verdict.exit_code(), 3);
    }
}

#[test]
fn yaml_allows_benign_keywords_and_classifies_errors_accurately() {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = OntologyShaclEngine::default();

    let benign_path = dir.path().join("benign.shapes.yaml");
    std::fs::write(
        &benign_path,
        "shapes:\n  - id: insert-data\n    targetClass: \"https://paiml.com/ns/pmat#Contract\"\n    properties:\n      - path: \"https://paiml.com/ns/pmat#delete-data\"\n        minCount: 1\n        pattern: \"^(GET|POST|DELETE){1}$\"\n",
    )
    .expect("write benign");
    assert_eq!(
        engine.check_shapes(&benign_path).verdict,
        ShaclVerdict::Conforms
    );

    let bad_min_path = dir.path().join("unsupported_case.shapes.yaml");
    std::fs::write(
        &bad_min_path,
        "shapes:\n  - id: S\n    targetClass: \"https://paiml.com/ns/pmat#C\"\n    properties:\n      - path: \"https://paiml.com/ns/pmat#v\"\n        minCount: \"bad\"\n",
    )
    .expect("write bad min");
    assert_eq!(
        engine.check_shapes(&bad_min_path).verdict,
        ShaclVerdict::Malformed
    );

    let unknown_key_path = dir.path().join("unknown_key.shapes.yaml");
    std::fs::write(
        &unknown_key_path,
        format!("{VALID_SHAPE_YAML}\nselect: \"SELECT * WHERE {{ ?s ?p ?o }}\"\n"),
    )
    .expect("write unknown key");
    assert_eq!(
        engine.check_shapes(&unknown_key_path).verdict,
        ShaclVerdict::Refused
    );

    let empty_list_path = dir.path().join("empty_list.shapes.yaml");
    std::fs::write(&empty_list_path, "shapes: []\n").expect("write empty list");
    assert_eq!(
        engine.check_shapes(&empty_list_path).verdict,
        ShaclVerdict::Malformed
    );

    let empty_map_path = dir.path().join("empty_map.shapes.yaml");
    std::fs::write(&empty_map_path, "{}\n").expect("write empty map");
    assert_eq!(
        engine.check_shapes(&empty_map_path).verdict,
        ShaclVerdict::Refused
    );
}

#[test]
fn budgets_strict_severity_empty_data_and_determinism() {
    let engine = OntologyShaclEngine::default();
    assert_eq!(
        engine
            .validate_strings("c", VALID_SHAPE_YAML, "bad nt", false)
            .verdict,
        ShaclVerdict::Malformed
    );
    assert_eq!(
        engine
            .validate_strings("c", VALID_SHAPE_YAML, "", false)
            .verdict,
        ShaclVerdict::Refused
    );
    let step_lim = OntologyShaclEngine::new(ShaclBudgets {
        max_steps: 1,
        ..Default::default()
    });
    assert_eq!(
        step_lim
            .validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false)
            .verdict,
        ShaclVerdict::Malformed
    );
    let row_lim = OntologyShaclEngine::new(ShaclBudgets {
        max_rows: 0,
        ..Default::default()
    });
    assert_eq!(
        row_lim
            .validate_strings("c", VALID_SHAPE_YAML, PLANTED_DEFECT_DATA_NT, false)
            .verdict,
        ShaclVerdict::Malformed
    );
    let depth_lim = OntologyShaclEngine::new(ShaclBudgets {
        max_depth: 0,
        ..Default::default()
    });
    assert_eq!(
        depth_lim
            .validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false)
            .verdict,
        ShaclVerdict::Malformed
    );

    // Nested .ttl (sh:node) and nested YAML (node:) shapes exceed max_depth: 1, pass at max_depth: 2.
    let dir = tempfile::tempdir().expect("tempdir");
    let nested_ttl = dir.path().join("nested.shapes.ttl");
    let nt_path = dir.path().join("data.nt");
    std::fs::write(
        &nested_ttl,
        "@prefix sh: <http://www.w3.org/ns/shacl#> .\n@prefix pmat: <https://paiml.com/ns/pmat#> .\npmat:S a sh:NodeShape ; sh:targetClass pmat:Contract ; sh:node [ sh:property [ sh:path pmat:version ; sh:minCount 1 ] ] .\n",
    )
    .expect("write nested ttl");
    std::fs::write(&nt_path, CONFORMING_DATA_NT).expect("write nt");
    let d1 = OntologyShaclEngine::new(ShaclBudgets {
        max_depth: 1,
        ..Default::default()
    });
    let d2 = OntologyShaclEngine::new(ShaclBudgets {
        max_depth: 2,
        ..Default::default()
    });
    assert_eq!(
        d1.validate_pair(&nested_ttl, &nt_path, false).verdict,
        ShaclVerdict::Malformed
    );
    assert_eq!(
        d2.validate_pair(&nested_ttl, &nt_path, false).verdict,
        ShaclVerdict::Conforms
    );

    let nested_yaml = "shapes:\n  - id: Outer\n    targetClass: \"https://paiml.com/ns/pmat#Contract\"\n    properties:\n      - path: \"https://paiml.com/ns/pmat#child\"\n        node:\n          properties:\n            - path: \"https://paiml.com/ns/pmat#version\"\n              minCount: 1\n";
    assert_eq!(
        d1.validate_strings("n", nested_yaml, CONFORMING_DATA_NT, false)
            .verdict,
        ShaclVerdict::Malformed
    );
    assert_eq!(
        d2.validate_strings("n", nested_yaml, CONFORMING_DATA_NT, false)
            .verdict,
        ShaclVerdict::Conforms
    );

    let warn_shape = "shapes:\n  - id: W\n    targetClass: \"https://paiml.com/ns/pmat#Contract\"\n    properties:\n      - path: \"https://paiml.com/ns/pmat#version\"\n        minCount: 1\n        severity: warning\n";
    assert_eq!(
        engine
            .validate_strings("w", warn_shape, PLANTED_DEFECT_DATA_NT, false)
            .verdict,
        ShaclVerdict::Conforms
    );
    assert_eq!(
        engine
            .validate_strings("w", warn_shape, PLANTED_DEFECT_DATA_NT, true)
            .verdict,
        ShaclVerdict::Violation
    );

    let r1 = engine.validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    let r2 = engine.validate_strings("c", VALID_SHAPE_YAML, CONFORMING_DATA_NT, false);
    assert_eq!(r1.stats.nt_sha256, r2.stats.nt_sha256);
    assert_eq!(r1.findings, r2.findings);
    assert_eq!(
        ShaclVerdict::Violation.worst(ShaclVerdict::Refused),
        ShaclVerdict::Refused
    );
}
