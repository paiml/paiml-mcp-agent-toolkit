//! SHACL DX-3 static safety compliance check (CB-2200, PMAT-SHACL-001 Slice S1a).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::types::*;
use crate::services::shacl::engine_ontology::OntologyShaclEngine;
use crate::services::shacl::{ShaclEngine, ShaclVerdict};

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

fn format_dx3_result(
    name: &str,
    file_count: usize,
    total_shapes: usize,
    failures: &[String],
) -> ComplianceCheck {
    if failures.is_empty() {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Pass,
            message: format!(
                "{file_count} SHACL shape file(s) ({total_shapes} NodeShape(s)) passed DX-3"
            ),
            severity: Severity::Info,
        }
    } else {
        ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Fail,
            message: format!("DX-3 failed: {}", failures.join("; ")),
            severity: Severity::Error,
        }
    }
}

/// CB-2200: DX-3 static safety check on all discovered SHACL shapes.
pub(crate) fn check_shacl_static_safety(project_path: &Path) -> ComplianceCheck {
    let name = "CB-2200: SHACL Static Safety (DX-3)";
    let files = discover_shape_files(project_path);
    if files.is_empty() {
        return empty_shapes_check(project_path, name);
    }
    let engine = OntologyShaclEngine;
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
    format_dx3_result(name, files.len(), total_shapes, &failures)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb2200_skips_unless_required_in_pmat_toml() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Skip
        );
        std::fs::write(dir.path().join("pmat.toml"), "[shacl]\nrequired = true\n").expect("write");
        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn cb2200_passes_valid_shapes_and_fails_unsafe_turtle() {
        let dir = tempfile::tempdir().expect("tempdir");
        let c = dir.path().join("contracts");
        std::fs::create_dir_all(&c).expect("mkdir");
        let shape = "shapes:\n  - id: S\n    targetClass: \"https://paiml.com/ns/pmat#C\"\n    properties:\n      - path: \"https://paiml.com/ns/pmat#v\"\n        minCount: 1\n";
        std::fs::write(c.join("demo.shapes.yaml"), shape).expect("write shape");
        assert_eq!(
            check_shacl_static_safety(dir.path()).status,
            CheckStatus::Pass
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
