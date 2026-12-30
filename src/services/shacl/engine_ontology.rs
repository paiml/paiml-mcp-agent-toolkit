//! In-process [`ShaclEngine`] backed by `provable_contracts::ontology`.

use std::path::Path;

use provable_contracts::ontology::{ntriples, shapes, turtle};
use sha2::{Digest, Sha256};

use super::{
    ShaclBudgets, ShaclEngine, ShaclFinding, ShaclReport, ShaclSeverity as Sev, ShaclStats,
    ShaclVerdict as V,
};

#[derive(Debug, Clone, Default)]
pub struct OntologyShaclEngine {
    pub budgets: ShaclBudgets,
}

impl OntologyShaclEngine {
    #[must_use]
    pub fn new(budgets: ShaclBudgets) -> Self {
        Self { budgets }
    }
}

fn err(v: V, m: impl Into<String>) -> ShaclReport {
    ShaclReport::error(v, m)
}

fn is_ttl(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ttl"))
}

fn stem_of(p: &Path) -> &str {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("shapes")
}

fn read_text(p: &Path, kind: &str) -> Result<String, String> {
    std::fs::read_to_string(p).map_err(|e| format!("read {kind} `{}`: {e}", p.display()))
}

fn ok_report(shapes: usize) -> ShaclReport {
    ShaclReport {
        verdict: V::Conforms,
        findings: Vec::new(),
        stats: ShaclStats {
            shapes,
            ..ShaclStats::default()
        },
        diagnostic: None,
    }
}

fn dx3_tokens(text: &str) -> Vec<String> {
    let (b, mut out, mut i, mut q, mut iri) = (text.as_bytes(), Vec::new(), 0, None::<u8>, false);
    while i < b.len() {
        let c = b[i];
        match (q, c) {
            (Some(_), b'\\') if i + 1 < b.len() => i += 2,
            (Some(qc), c) if c == qc => {
                q = None;
                i += 1;
            }
            (None, b'#') if !iri => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            (None, b'"' | b'\'') => {
                q = Some(c);
                i += 1;
            }
            (None, b'<' | b'>') => {
                iri = c == b'<';
                if iri {
                    out.push("<".into());
                }
                i += 1;
            }
            (_, c) if c.is_ascii_alphanumeric() || c == b'_' => {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                out.push(text[s..i].to_ascii_uppercase());
            }
            (_, b'<' | b'{' | b'?' | b'*') => {
                out.push((c as char).to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

pub(crate) fn find_forbidden_dx3_keyword(text: &str) -> Option<&'static str> {
    dx3_tokens(text)
        .windows(2)
        .find_map(|p| match (p[0].as_str(), p[1].as_str()) {
            ("SERVICE", "<" | "?" | "SILENT") => Some("SERVICE"),
            ("INSERT", "DATA" | "{") => Some("INSERT"),
            ("DELETE", "DATA" | "WHERE" | "{") => Some("DELETE"),
            ("LOAD", "<" | "SILENT") => Some("LOAD"),
            ("CLEAR", "GRAPH" | "DEFAULT" | "NAMED" | "ALL" | "SILENT") => Some("CLEAR"),
            ("DROP", "GRAPH" | "DEFAULT" | "NAMED" | "ALL" | "SILENT") => Some("DROP"),
            ("CONSTRUCT", "{" | "WHERE") => Some("CONSTRUCT"),
            ("DESCRIBE", "?" | "<" | "*") => Some("DESCRIBE"),
            _ => None,
        })
}

fn check_yaml(stem: &str, text: &str) -> Result<Vec<shapes::NodeShape>, (V, String)> {
    if let Some(kw) = find_forbidden_dx3_keyword(text) {
        return Err((
            V::Refused,
            format!("DX-3 refused `{kw}` in shapes `{stem}`"),
        ));
    }
    match shapes::parse_shapes_str(stem, text) {
        Ok(p) if p.is_empty() => Err((
            V::Refused,
            format!("shapes `{stem}` defines zero NodeShapes"),
        )),
        Ok(p) => Ok(p),
        Err(m) if m.contains("unsupported") || m.contains("Unsupported") => Err((V::Refused, m)),
        Err(m) => Err((V::Malformed, m)),
    }
}

fn evaluate(
    node_shapes: &[shapes::NodeShape],
    data_nt: &str,
    strict: bool,
    b: ShaclBudgets,
) -> ShaclReport {
    if b.max_depth == 0 {
        return err(V::Malformed, "max_depth budget must be > 0");
    }
    let graph = match ntriples::parse(data_nt) {
        Ok(g) => g,
        Err(e) => return err(V::Malformed, format!("malformed N-Triples: {e}")),
    };
    if graph.is_empty() {
        return err(V::Refused, "refused empty RDF data graph");
    }
    if graph.len() > b.max_steps || node_shapes.len() > b.max_steps {
        return err(
            V::Malformed,
            format!("max_steps budget {} exceeded", b.max_steps),
        );
    }
    let raw = shapes::validate(&graph, node_shapes);
    if raw.results.len() > b.max_rows {
        return err(
            V::Malformed,
            format!("max_rows budget {} exceeded", b.max_rows),
        );
    }
    let mut findings: Vec<ShaclFinding> = raw
        .results
        .into_iter()
        .map(|r| ShaclFinding {
            severity: match r.severity {
                shapes::Severity::Info => Sev::Info,
                shapes::Severity::Warning => Sev::Warning,
                shapes::Severity::Violation => Sev::Violation,
            },
            focus: r.focus,
            shape: r.shape,
            path: r.path,
            component: r.component.to_string(),
            message: r.message,
        })
        .collect();
    findings.sort();
    let cnt = |s| findings.iter().filter(|f| f.severity == s).count();
    let (v, w, inf) = (cnt(Sev::Violation), cnt(Sev::Warning), cnt(Sev::Info));
    let verdict = if v > 0 || (strict && (w > 0 || inf > 0)) {
        V::Violation
    } else {
        V::Conforms
    };
    let nt_sha256: String = Sha256::digest(graph.to_ntriples().as_bytes())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    let stats = ShaclStats {
        triples: graph.len(),
        shapes: node_shapes.len(),
        focus_nodes: raw.focus_nodes_n,
        violations: v,
        warnings: w,
        infos: inf,
        nt_sha256,
    };
    ShaclReport {
        verdict,
        findings,
        stats,
        diagnostic: None,
    }
}

impl ShaclEngine for OntologyShaclEngine {
    fn check_shapes(&self, p: &Path) -> ShaclReport {
        let text = match read_text(p, "shapes") {
            Ok(s) => s,
            Err(m) => return err(V::Malformed, m),
        };
        if let Some(kw) = find_forbidden_dx3_keyword(&text) {
            return err(
                V::Refused,
                format!("DX-3 refused `{kw}` in `{}`", p.display()),
            );
        }
        if is_ttl(p) {
            return match turtle::lex(&text) {
                Ok(t) if t.is_empty() => err(V::Refused, format!("empty Turtle `{}`", p.display())),
                Ok(_) => ok_report(0),
                Err(e) => err(V::Malformed, format!("Turtle lex `{}`: {e:?}", p.display())),
            };
        }
        match check_yaml(stem_of(p), &text) {
            Ok(parsed) => ok_report(parsed.len()),
            Err((v, m)) => err(v, m),
        }
    }

    fn validate_pair(&self, shapes_path: &Path, data_path: &Path, strict: bool) -> ShaclReport {
        if is_ttl(shapes_path) {
            return err(
                V::Refused,
                format!(
                    "native Turtle `{}` requires PVSHACL-001 R1",
                    shapes_path.display()
                ),
            );
        }
        let (s, d) = match (
            read_text(shapes_path, "shapes"),
            read_text(data_path, "data"),
        ) {
            (Ok(s), Ok(d)) => (s, d),
            (Err(m), _) | (_, Err(m)) => return err(V::Malformed, m),
        };
        self.validate_strings(stem_of(shapes_path), &s, &d, strict)
    }

    fn validate_strings(
        &self,
        stem: &str,
        shapes_yaml: &str,
        data_nt: &str,
        strict: bool,
    ) -> ShaclReport {
        match check_yaml(stem, shapes_yaml) {
            Ok(s) => evaluate(&s, data_nt, strict, self.budgets),
            Err((v, m)) => err(v, m),
        }
    }
}
