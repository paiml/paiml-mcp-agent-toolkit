// Tests for Stack Manifests (Phase 2)
// Spec: docs/specifications/dbc.md §2.5

// === Command restriction tests ===









// === Stack manifest parsing tests ===



#[test]
fn test_parse_manifest_missing_stack_section() {
    let toml = r#"
[[require]]
id = "require.compiles"
check = "make build"
"#;
    assert!(StackManifest::parse(toml).is_err());
}

#[test]
fn test_parse_manifest_missing_check_field() {
    let toml = r#"
[stack]
name = "broken"

[[require]]
id = "require.compiles"
description = "No check field"
"#;
    assert!(StackManifest::parse(toml).is_err());
}

// === Command validation on manifests ===




// === Contract clause conversion ===

#[test]
fn test_to_contract_clauses() {
    let toml = r#"
[stack]
name = "test"

[[require]]
id = "require.compiles"
description = "Compiles"
check = "make build"

[[invariant]]
id = "invariant.lint"
description = "Lint"
check = "make lint"

[[ensure]]
id = "ensure.tests"
description = "Tests pass"
check = "make test"
"#;
    let manifest = StackManifest::parse(toml).unwrap();
    let clauses = manifest.to_contract_clauses();
    assert_eq!(clauses.len(), 3);
    assert_eq!(clauses[0].kind, ClauseKind::Require);
    assert_eq!(clauses[1].kind, ClauseKind::Invariant);
    assert_eq!(clauses[2].kind, ClauseKind::Ensure);

    // Verify source is Stack
    match &clauses[0].source {
        ClauseSource::Stack { manifest_name } => assert_eq!(manifest_name, "test"),
        _ => panic!("Expected Stack source"),
    }
}

#[test]
fn test_stack_threshold_conversion() {
    let toml = r#"
[stack]
name = "test"

[[ensure]]
id = "ensure.coverage"
description = "Coverage"
check = "go test ./..."
threshold = { metric = "coverage_pct", op = "Gte", value = 80.0 }
"#;
    let manifest = StackManifest::parse(toml).unwrap();
    let clauses = manifest.to_contract_clauses();
    assert_eq!(clauses.len(), 1);

    let threshold = clauses[0].threshold.as_ref().unwrap();
    match threshold {
        ClauseThreshold::Numeric { metric, op, value } => {
            assert_eq!(metric, "coverage_pct");
            assert_eq!(*op, ThresholdOp::Gte);
            assert_eq!(*value, 80.0);
        }
        _ => panic!("Expected Numeric threshold"),
    }
}

// === Content hash / TOFU ===







// === Metric extraction ===




// === CommandRestriction display ===


// === what `work start` does with a manifest ===

/// `work start` counted this claim as "checked at completion", and nothing ever ran its command.
#[test]
fn a_claim_that_nothing_would_test_is_refused() {
    let project = tempfile::tempdir().expect("tempdir");
    let refusal = |without: &[&str]| {
        let without: Vec<String> = without.iter().map(ToString::to_string).collect();
        let error = check_contract_settings(project.path(), &without).err()?;
        Some((crate::cli_exit::code_for(&error) as i32, format!("{error:#}")))
    };
    assert_eq!(refusal(&[]), None, "a project without a manifest");

    let manifest = project.path().join(".dbc-stack.toml");
    let stack = "[stack]\nname = \"web\"\nextends = \"rust\"\n";
    std::fs::write(&manifest, stack).expect("write");
    assert_eq!(refusal(&[]), None, "a manifest without claims of its own");

    let claim = "[[ensure]]\nid = \"audit\"\ncheck = \"npm audit\"\n";
    std::fs::write(&manifest, format!("{stack}{claim}")).expect("write");
    let (code, message) = refusal(&[]).expect("nothing runs npm audit");
    assert_eq!(code, 2);
    assert!(message.contains("--without audit"), "{message}");
    assert_eq!(refusal(&["audit"]), None);

    // Both had the default claims instead, without a word.
    for broken in ["not toml [[", "[stack]\nname = \"web\"\nextends = \"rustt\"\n"] {
        std::fs::write(&manifest, broken).expect("write");
        let (code, message) = refusal(&[]).expect("broken");
        assert_eq!(code, 4, "{message}");
        assert!(message.contains(".dbc-stack.toml"), "{message}");
    }
    std::fs::remove_file(&manifest).expect("remove");
    let settings = project.path().join(".pmat-work");
    std::fs::create_dir(&settings).expect("mkdir");
    for broken in ["not toml [[", "[dbc]\nprofile = \"rustt\"", "[dbc.thresholds]\nmax_complexity = \"ten\""] {
        std::fs::write(settings.join("config.toml"), broken).expect("write");
        let (code, message) = refusal(&[]).expect("broken");
        assert_eq!(code, 4, "{message}");
        assert!(message.contains("config.toml"), "{message}");
    }
}
