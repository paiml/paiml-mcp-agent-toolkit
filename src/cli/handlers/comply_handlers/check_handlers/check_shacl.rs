//! SHACL & in-process ontology compliance checks (CB-2200..CB-2203, PMAT-SHACL-001).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use provable_contracts::ontology::readme;

use super::types::*;
use crate::services::shacl::engine_ontology::OntologyShaclEngine;
use crate::services::shacl::{
    ShaclBudgets, ShaclEngine, ShaclFinding, ShaclValidationReport, ShaclVerdict,
};

fn is_shape_name(name: &str, ttl_only: bool) -> bool {
    if ttl_only {
        name.ends_with(".ttl")
    } else {
        name.ends_with(".shapes.yaml")
            || name.ends_with(".shapes.yml")
            || name.ends_with(".shapes.ttl")
    }
}

fn discover_shape_files(root: &Path) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    for (rel, ttl_only) in [
        ("contracts", false),
        ("contracts/shapes", true),
        (".pmat/shapes", true),
    ] {
        let dir = root.join(rel);
        for entry in walkdir::WalkDir::new(&dir)
            .max_depth(3)
            .into_iter()
            .flatten()
        {
            let path = entry.path();
            let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
            if path.is_file() && is_shape_name(name, ttl_only) {
                found.insert(path.to_path_buf());
            }
        }
    }
    found.into_iter().collect()
}

fn companion_nt(root: &Path, shapes: &Path) -> Option<PathBuf> {
    let name = shapes.file_name()?.to_str()?;
    let stem = [".shapes.yaml", ".shapes.yml", ".shapes.ttl", ".ttl"]
        .into_iter()
        .find_map(|s| name.strip_suffix(s))?;
    [
        shapes.with_file_name(format!("{stem}.nt")),
        root.join("build").join(format!("{stem}.nt")),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn discover_paired_shapes(root: &Path, files: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    files
        .iter()
        .filter_map(|s| companion_nt(root, s).map(|d| (s.clone(), d)))
        .collect()
}

fn shacl_required(root: &Path) -> bool {
    std::fs::read_to_string(root.join("pmat.toml"))
        .ok()
        .and_then(|t| toml::from_str::<toml::Value>(&t).ok())
        .and_then(|v| v.get("shacl")?.get("required")?.as_bool())
        .unwrap_or(false)
}

fn empty_shapes_check(project_path: &Path, name: &str) -> ComplianceCheck {
    if shacl_required(project_path) {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Fail,
            message: "Refused (exit 3): shacl.required = true in pmat.toml but 0 shapes found"
                .into(),
            severity: Severity::Error,
        }
    } else {
        skip_check(
            name,
            "No SHACL shape files found under contracts/ or .pmat/shapes/",
        )
    }
}

fn pass_or_fail(name: &str, ok: bool, msg: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.into(),
        status: if ok {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        message: msg,
        severity: if ok { Severity::Info } else { Severity::Error },
    }
}

fn format_finding(f: &ShaclFinding) -> String {
    let p = f.path.as_deref().unwrap_or("-");
    format!(
        "{:?} {} {} {} [{}]: {}",
        f.severity, f.shape, f.focus, p, f.component, f.message
    )
}

fn format_validation_detail(rep: &ShaclValidationReport) -> String {
    if let Some(d) = &rep.diagnostic {
        return d.clone();
    }
    let first = rep.findings.first().map(format_finding).unwrap_or_default();
    let s = &rep.stats;
    let sha = &s.nt_sha256[..8.min(s.nt_sha256.len())];
    format!(
        "v={} w={} i={} t={} sh={} f={} sha={} ({first})",
        s.violations, s.warnings, s.infos, s.triples, s.shapes, s.focus_nodes, sha
    )
}

/// CB-2200: DX-3 static safety check on all discovered SHACL shapes.
pub(crate) fn check_shacl_static_safety(project_path: &Path) -> ComplianceCheck {
    let name = "CB-2200: SHACL Static Safety (DX-3)";
    let files = discover_shape_files(project_path);
    if files.is_empty() {
        return empty_shapes_check(project_path, name);
    }
    let engine = OntologyShaclEngine::new(ShaclBudgets::default());
    let (mut total_shapes, mut failures) = (0usize, Vec::new());
    for path in &files {
        let rep = engine.check_shapes(path);
        total_shapes += rep.shapes;
        if rep.verdict != ShaclVerdict::Conforms {
            let detail = rep.diagnostic.as_deref().unwrap_or("DX-3 failed");
            failures.push(format!(
                "{} (exit {}): {detail}",
                path.display(),
                rep.verdict.exit_code()
            ));
        }
    }
    let ok = failures.is_empty();
    let msg = if ok {
        format!(
            "{} SHACL shape file(s) ({total_shapes} NodeShape(s)) passed DX-3",
            files.len()
        )
    } else {
        format!("DX-3 failed: {}", failures.join("; "))
    };
    pass_or_fail(name, ok, msg)
}

/// CB-2201: Validate discovered `(shapes, data)` pairs using the 4-level fail-closed lattice.
pub(crate) fn check_shacl_artifact_validation(project_path: &Path) -> ComplianceCheck {
    let name = "CB-2201: Repo SHACL Artifact Validation";
    let files = discover_shape_files(project_path);
    if files.is_empty() {
        return empty_shapes_check(project_path, name);
    }
    let paired = discover_paired_shapes(project_path, &files);
    if paired.is_empty() {
        return skip_check(
            name,
            &format!("{} shape file(s) have no companion .nt graphs", files.len()),
        );
    }
    let engine = OntologyShaclEngine::new(ShaclBudgets::default());
    let (mut worst, mut issues) = (ShaclVerdict::Conforms, Vec::new());
    for (shapes, data) in &paired {
        let rep = engine.validate_pair(shapes, data, false);
        worst = worst.worst(rep.verdict);
        if rep.verdict != ShaclVerdict::Conforms {
            issues.push(format!(
                "{} (exit {}): {}",
                shapes.display(),
                rep.verdict.exit_code(),
                format_validation_detail(&rep)
            ));
        }
    }
    let ok = worst == ShaclVerdict::Conforms;
    let msg = if ok {
        format!("{} SHACL pair(s) conformed (exit 0)", paired.len())
    } else {
        format!(
            "SHACL failed (exit {}): {}",
            worst.exit_code(),
            issues.join("; ")
        )
    };
    pass_or_fail(name, ok, msg)
}

/// CB-2202: Enforce non-vacuous focus-node coverage (`focus_nodes > 0`) and dual-run determinism.
pub(crate) fn check_shacl_anti_vacuity_determinism(project_path: &Path) -> ComplianceCheck {
    let name = "CB-2202: SHACL Anti-Vacuity & Determinism";
    let files = discover_shape_files(project_path);
    if files.is_empty() {
        return empty_shapes_check(project_path, name);
    }
    let paired = discover_paired_shapes(project_path, &files);
    if paired.is_empty() {
        return skip_check(
            name,
            "No paired (shapes, .nt) graphs to check for vacuity/determinism",
        );
    }
    let engine = OntologyShaclEngine::new(ShaclBudgets::default());
    let mut issues = Vec::new();
    for (shapes, data) in &paired {
        let r1 = engine.validate_pair(shapes, data, false);
        let r2 = engine.validate_pair(shapes, data, false);
        if r1.stats.nt_sha256 != r2.stats.nt_sha256 || r1.findings != r2.findings {
            issues.push(format!(
                "{}: non-deterministic SHACL output",
                shapes.display()
            ));
        } else if r1.verdict == ShaclVerdict::Conforms && r1.stats.focus_nodes == 0 {
            issues.push(format!(
                "{}: vacuous shape (focus_nodes == 0)",
                shapes.display()
            ));
        }
    }
    let ok = issues.is_empty();
    let msg = if ok {
        format!(
            "{} SHACL pair(s) verified non-vacuous and byte-deterministic",
            paired.len()
        )
    } else {
        issues.join("; ")
    };
    pass_or_fail(name, ok, msg)
}

/// CB-2203: In-process `provable_contracts::ontology::readme::audit_tree` check (zero `pv` subprocess).
pub(crate) fn check_shacl_in_process_ontology(project_path: &Path) -> ComplianceCheck {
    let name = "CB-2203: In-Process Ontology Parity";
    if !project_path.join("Cargo.toml").is_file() {
        return skip_check(name, "No Cargo.toml found at project root");
    }
    let audit = readme::audit_tree(project_path);
    let scanned = audit.readmes.len() + audit.manifests.len();
    if audit.findings.is_empty() {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Pass,
            message: format!("In-process ontology audit clean ({scanned} file(s), 0 violations)"),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Warn,
            message: format!(
                "In-process ontology audit found {} finding(s)",
                audit.findings.len()
            ),
            severity: Severity::Warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb2200_to_cb2202_skip_unless_required_in_pmat_toml() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Skip
        );
        assert_eq!(
            check_shacl_artifact_validation(dir.path()).status,
            CheckStatus::Skip
        );
        assert_eq!(
            check_shacl_anti_vacuity_determinism(dir.path()).status,
            CheckStatus::Skip
        );
        assert_eq!(
            check_shacl_in_process_ontology(dir.path()).status,
            CheckStatus::Skip
        );

        std::fs::write(dir.path().join("pmat.toml"), "[shacl]\nrequired = true\n").expect("write");
        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Fail
        );
        assert_eq!(
            check_shacl_artifact_validation(dir.path()).status,
            CheckStatus::Fail
        );
        assert_eq!(
            check_shacl_anti_vacuity_determinism(dir.path()).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn cb2200_cb2201_cb2202_validate_pairs_and_catch_defects() {
        let dir = tempfile::tempdir().expect("tempdir");
        let c = dir.path().join("contracts");
        std::fs::create_dir_all(&c).expect("mkdir");
        let shape = "shapes:\n  - id: S\n    targetClass: \"https://paiml.com/ns/pmat#C\"\n    properties:\n      - path: \"https://paiml.com/ns/pmat#v\"\n        minCount: 1\n";
        let good = "<https://paiml.com/id/1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#C> .\n<https://paiml.com/id/1> <https://paiml.com/ns/pmat#v> \"1\" .\n";
        std::fs::write(c.join("demo.shapes.yaml"), shape).expect("write shape");
        std::fs::write(c.join("demo.nt"), good).expect("write nt");

        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Pass
        );
        assert_eq!(
            check_shacl_artifact_validation(dir.path()).status,
            CheckStatus::Pass
        );
        assert_eq!(
            check_shacl_anti_vacuity_determinism(dir.path()).status,
            CheckStatus::Pass
        );

        let bad = "<https://paiml.com/id/1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#C> .\n";
        std::fs::write(c.join("demo.nt"), bad).expect("write bad nt");
        assert_eq!(
            check_shacl_artifact_validation(dir.path()).status,
            CheckStatus::Fail
        );

        let vacuous = "<https://paiml.com/id/1> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://paiml.com/ns/pmat#Other> .\n";
        std::fs::write(c.join("demo.nt"), vacuous).expect("write vacuous nt");
        assert_eq!(
            check_shacl_anti_vacuity_determinism(dir.path()).status,
            CheckStatus::Fail
        );

        std::fs::write(
            c.join("evil.shapes.ttl"),
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<https://paiml.com/g> owl:imports <https://evil.example/a.ttl> .\n",
        )
        .expect("write evil ttl");
        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Fail
        );
    }
}
