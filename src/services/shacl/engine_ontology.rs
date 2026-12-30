//! In-process [`ShaclEngine`] backed by `provable_contracts::ontology`.

use std::path::Path;

use provable_contracts::ontology::{
    ntriples,
    rdf::{BlankAllocator, Graph},
    shacl_rdf,
    shapes::{self, NodeShape, ShapeError},
    sparql::parse::{parse_constraint_select, OWL_IMPORTS},
    turtle_parse::{self, Source, Texts},
};
use sha2::{Digest, Sha256};

use super::{
    ShaclBudgets, ShaclCheckReport, ShaclEngine, ShaclFinding, ShaclSeverity as Sev, ShaclStats,
    ShaclValidationReport, ShaclVerdict as V,
};

const SH_SELECT: &str = "http://www.w3.org/ns/shacl#select";
const SH_ASK: &str = "http://www.w3.org/ns/shacl#ask";

/// In-process SHACL static checker and validator over `provable_contracts::ontology`.
#[derive(Debug, Clone, Copy, Default)]
pub struct OntologyShaclEngine {
    budgets: ShaclBudgets,
}

impl OntologyShaclEngine {
    #[must_use]
    pub const fn new(budgets: ShaclBudgets) -> Self {
        Self { budgets }
    }
}

fn is_ttl(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ttl"))
}

fn stem_of(path: &Path) -> &str {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("shapes")
}

fn check_turtle_dx3(graph: &Graph) -> Result<(), String> {
    for triple in graph.iter() {
        if triple.predicate == OWL_IMPORTS {
            return Err("DX-3 refused owl:imports".into());
        }
        if triple.predicate == SH_ASK {
            return Err("DX-3 refused sh:ask (only closed-subset SELECT supported)".into());
        }
        if triple.predicate == SH_SELECT {
            let (query, _) = triple
                .object
                .as_literal()
                .ok_or("DX-3 refused non-literal sh:select")?;
            parse_constraint_select(graph, &triple.subject, query)
                .map_err(|e| format!("DX-3 refused SPARQL: {e}"))?;
        }
    }
    Ok(())
}

fn load_turtle(path: &Path, text: &str) -> Result<Vec<NodeShape>, (V, String)> {
    let mut alloc = BlankAllocator::new();
    let name = path.display().to_string();
    let graph = turtle_parse::read(text, &name, Source::Turtle(None), Texts::Any, &mut alloc)
        .map_err(|e| (V::Malformed, format!("Turtle parse: {e}")))?;
    if graph.is_empty() {
        return Err((V::Refused, "Turtle graph is empty".into()));
    }
    check_turtle_dx3(&graph).map_err(|m| (V::Refused, m))?;
    match shacl_rdf::shapes_from_graph(&graph) {
        Ok(s) => Ok(s),
        Err(e @ ShapeError::Unsupported { .. }) => Err((V::Refused, e.to_string())),
        Err(e) => Err((V::Malformed, e.to_string())),
    }
}

fn is_refused_yaml_err(msg: &str) -> bool {
    (msg.contains(" uses unsupported ") && !msg.contains(" is malformed: "))
        || msg.starts_with("unknown top-level key")
}

fn load_yaml(stem: &str, text: &str) -> Result<Vec<NodeShape>, (V, String)> {
    let parsed = shapes::parse_shapes_str(stem, text).map_err(|m| {
        let verdict = if is_refused_yaml_err(&m) {
            V::Refused
        } else {
            V::Malformed
        };
        (verdict, m)
    })?;
    if parsed.is_empty() {
        return Err((V::Refused, format!("shapes `{stem}` defines zero shapes")));
    }
    Ok(parsed)
}

fn shape_depth(s: &NodeShape) -> usize {
    let or_d = s.or.iter().map(shape_depth).max().unwrap_or(0);
    let not_d = s.not.as_deref().map_or(0, shape_depth);
    1 + or_d.max(not_d)
}

fn to_finding(r: shapes::ValidationResult) -> ShaclFinding {
    let severity = match r.severity {
        shapes::Severity::Info => Sev::Info,
        shapes::Severity::Warning => Sev::Warning,
        shapes::Severity::Violation => Sev::Violation,
    };
    ShaclFinding {
        severity,
        focus: r.focus,
        shape: r.shape,
        path: r.path,
        component: r.component.to_string(),
        message: r.message,
    }
}

fn canonical_sha256(graph: &Graph) -> String {
    Sha256::digest(graph.to_ntriples().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn build_validation_report(
    graph: &Graph,
    shapes_n: usize,
    focus_nodes: usize,
    mut findings: Vec<ShaclFinding>,
    strict: bool,
) -> ShaclValidationReport {
    findings.sort();
    let cnt = |s| findings.iter().filter(|f| f.severity == s).count();
    let (v, w, i) = (cnt(Sev::Violation), cnt(Sev::Warning), cnt(Sev::Info));
    let verdict = if v > 0 || (strict && (w > 0 || i > 0)) {
        V::Violation
    } else {
        V::Conforms
    };
    let stats = ShaclStats {
        triples: graph.len(),
        shapes: shapes_n,
        focus_nodes,
        violations: v,
        warnings: w,
        infos: i,
        nt_sha256: canonical_sha256(graph),
    };
    ShaclValidationReport {
        verdict,
        findings,
        stats,
        diagnostic: None,
    }
}

fn val_err(v: V, msg: impl Into<String>) -> ShaclValidationReport {
    ShaclValidationReport::error(v, msg)
}

fn evaluate_graph(
    ns: &[NodeShape],
    data_nt: &str,
    strict: bool,
    b: ShaclBudgets,
) -> ShaclValidationReport {
    if ns.iter().map(shape_depth).max().unwrap_or(0) > b.max_depth {
        return val_err(V::Malformed, format!("max_depth {} exceeded", b.max_depth));
    }
    let graph = match ntriples::parse(data_nt) {
        Ok(g) => g,
        Err(e) => return val_err(V::Malformed, format!("N-Triples: {e}")),
    };
    if graph.is_empty() {
        return val_err(V::Refused, "refused empty RDF data graph");
    }
    if graph.len().saturating_mul(ns.len()) > b.max_steps {
        return val_err(V::Malformed, format!("max_steps {} exceeded", b.max_steps));
    }
    let raw = shapes::validate(&graph, ns);
    if raw.results.len() > b.max_rows {
        return val_err(V::Malformed, format!("max_rows {} exceeded", b.max_rows));
    }
    let findings = raw.results.into_iter().map(to_finding).collect();
    build_validation_report(&graph, ns.len(), raw.focus_nodes_n, findings, strict)
}

impl ShaclEngine for OntologyShaclEngine {
    fn check_shapes(&self, shapes_path: &Path) -> ShaclCheckReport {
        let text = match std::fs::read_to_string(shapes_path) {
            Ok(s) => s,
            Err(e) => {
                return ShaclCheckReport::error(
                    V::Malformed,
                    format!("read `{}`: {e}", shapes_path.display()),
                );
            }
        };
        let loaded = if is_ttl(shapes_path) {
            load_turtle(shapes_path, &text)
        } else {
            load_yaml(stem_of(shapes_path), &text)
        };
        match loaded {
            Ok(shapes) => ShaclCheckReport::ok(shapes.len()),
            Err((verdict, msg)) => ShaclCheckReport::error(verdict, msg),
        }
    }

    fn validate_pair(&self, sp: &Path, dp: &Path, strict: bool) -> ShaclValidationReport {
        let (Ok(s), Ok(d)) = (std::fs::read_to_string(sp), std::fs::read_to_string(dp)) else {
            return val_err(
                V::Malformed,
                format!("read `{}`/`{}` failed", sp.display(), dp.display()),
            );
        };
        if is_ttl(sp) {
            return match load_turtle(sp, &s) {
                Ok(ns) => evaluate_graph(&ns, &d, strict, self.budgets),
                Err((v, m)) => val_err(v, m),
            };
        }
        self.validate_strings(stem_of(sp), &s, &d, strict)
    }

    fn validate_strings(
        &self,
        stem: &str,
        shapes_yaml: &str,
        data_nt: &str,
        strict: bool,
    ) -> ShaclValidationReport {
        match load_yaml(stem, shapes_yaml) {
            Ok(ns) => evaluate_graph(&ns, data_nt, strict, self.budgets),
            Err((v, m)) => val_err(v, m),
        }
    }
}
