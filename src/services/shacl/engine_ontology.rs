//! In-process [`ShaclEngine`] backed by `provable_contracts::ontology`.

use std::path::Path;

use provable_contracts::ontology::{
    rdf::{BlankAllocator, Graph},
    shacl_rdf,
    shapes::{self, NodeShape, ShapeError},
    sparql::parse::{parse_constraint_select, OWL_IMPORTS},
    turtle_parse::{self, Source, Texts},
};

use super::{ShaclCheckReport, ShaclEngine, ShaclVerdict as V};

const SH_SELECT: &str = "http://www.w3.org/ns/shacl#select";
const SH_ASK: &str = "http://www.w3.org/ns/shacl#ask";

/// Zero-state in-process SHACL static checker over `provable_contracts::ontology`.
#[derive(Debug, Clone, Copy, Default)]
pub struct OntologyShaclEngine;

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
    check_turtle_dx3(&graph).map_err(|m| (V::Refused, m))?;
    match shacl_rdf::shapes_from_graph(&graph) {
        Ok(s) if s.is_empty() => Err((V::Refused, "Turtle graph defines zero NodeShapes".into())),
        Ok(s) => Ok(s),
        Err(e @ ShapeError::Unsupported { .. }) => Err((V::Refused, e.to_string())),
        Err(e) => Err((V::Malformed, e.to_string())),
    }
}

fn is_refused_yaml_err(msg: &str) -> bool {
    msg.contains(" uses unsupported ") || msg.starts_with("unknown top-level key")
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
}
