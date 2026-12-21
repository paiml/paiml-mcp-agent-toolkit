//! Pre-indexed in-memory RAG subgraph query engine for `pmat showcase --serve` (#2663).
//!
//! Pre-parses `showcase-insights.json` once at server startup so `/api/query`
//! executes with zero disk I/O and zero JSON deserialization per request.

use anyhow::Result;
use std::collections::BTreeSet;
use std::io::Write;
use std::net::TcpStream;

/// Pre-lowercased node entry stored in `RagIndex`.
pub(crate) struct IndexedNode {
    pub(crate) path: String,
    pub(crate) path_lower: String,
    pub(crate) action_lower: String,
    pub(crate) tdg_grade: String,
    pub(crate) action_cmd: String,
    pub(crate) pagerank: f64,
    pub(crate) contract_bound: bool,
    pub(crate) lean_proven: bool,
    pub(crate) symbols: Vec<(String, String)>,
    pub(crate) contracts: Vec<(String, String)>,
}

/// Immutable in-memory RAG index built once when `--serve` starts.
pub(crate) struct RagIndex {
    pub(crate) nodes: Vec<IndexedNode>,
    pub(crate) edges: Vec<(usize, usize)>,
}

impl RagIndex {
    /// Parse `showcase-insights.json` bytes into an indexed search structure.
    #[must_use]
    pub(crate) fn from_json_bytes(bytes: &[u8]) -> Self {
        let parsed: serde_json::Value = serde_json::from_slice(bytes).unwrap_or_default();
        Self::from_value(&parsed)
    }

    /// Build `RagIndex` from a parsed `serde_json::Value`.
    #[must_use]
    pub(crate) fn from_value(parsed: &serde_json::Value) -> Self {
        let nodes = parsed["nodes_insights"]
            .as_array()
            .map(|arr| arr.iter().map(index_single_node).collect())
            .unwrap_or_default();
        let edges = parsed["edges"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| Some((e[0].as_u64()? as usize, e[1].as_u64()? as usize)))
                    .collect()
            })
            .unwrap_or_default();
        Self { nodes, edges }
    }

    /// Execute a hybrid RRF keyword + proof + subgraph expansion query.
    #[must_use]
    pub(crate) fn query(&self, query: &str, hops: usize) -> serde_json::Value {
        let terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .map(str::to_ascii_lowercase)
            .filter(|t| t.len() >= 2)
            .collect();
        if terms.is_empty() || self.nodes.is_empty() {
            return serde_json::json!({
                "query": query,
                "engine": "aprender-rag-rrf",
                "matches": [],
                "subgraph_nodes": [],
                "subgraph_edges": [],
            });
        }
        let mut scored: Vec<(f64, usize, Vec<String>)> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(idx, n)| score_indexed_node(idx, n, &terms))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.truncate(20);

        let match_ids: BTreeSet<usize> = scored.iter().map(|&(_, id, _)| id).collect();
        let (subgraph_nodes, subgraph_edges) = expand_subgraph(&match_ids, &self.edges, hops);
        let matches: Vec<serde_json::Value> = scored
            .into_iter()
            .map(|(score, id, hit_syms)| {
                let n = &self.nodes[id];
                serde_json::json!({
                    "id": id,
                    "path": n.path,
                    "tdg_grade": n.tdg_grade,
                    "score": (score * 100.0).round() / 100.0,
                    "matched_symbols": hit_syms,
                    "action_cmd": n.action_cmd,
                })
            })
            .collect();

        serde_json::json!({
            "query": query,
            "hops": hops,
            "engine": "pmat-query-aprender-rag-rrf",
            "cli_cmd": format!("pmat query '{}' --limit 20", query.replace('\'', "'\\''")),
            "matches": matches,
            "subgraph_nodes": subgraph_nodes,
            "subgraph_edges": subgraph_edges,
        })
    }
}

fn json_str_pairs(val: &serde_json::Value) -> Vec<(String, String)> {
    val.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| {
                    let s = v.as_str()?;
                    Some((s.to_string(), s.to_ascii_lowercase()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn index_single_node(n: &serde_json::Value) -> IndexedNode {
    let path = n["path"].as_str().unwrap_or("").to_string();
    let action_lower = n["action_title"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    IndexedNode {
        path_lower: path.to_ascii_lowercase(),
        path,
        action_lower,
        tdg_grade: n["tdg_grade"].as_str().unwrap_or("A").to_string(),
        action_cmd: n["action_cmd"].as_str().unwrap_or("").to_string(),
        pagerank: n["pagerank"].as_f64().unwrap_or(0.0),
        contract_bound: n["contract_bound"].as_bool().unwrap_or(false),
        lean_proven: n["lean_proven"].as_bool().unwrap_or(false),
        symbols: json_str_pairs(&n["symbols"]),
        contracts: json_str_pairs(&n["contracts"]),
    }
}

fn score_pair_list(
    items: &[(String, String)],
    term: &str,
    weight: f64,
    hit_syms: &mut Vec<String>,
) -> f64 {
    let mut s = 0.0;
    for (orig, lower) in items {
        if lower.contains(term) {
            s += weight;
            if hit_syms.len() < 4 && !hit_syms.contains(orig) {
                hit_syms.push(orig.clone());
            }
        }
    }
    s
}

fn score_indexed_node(
    idx: usize,
    n: &IndexedNode,
    terms: &[String],
) -> Option<(f64, usize, Vec<String>)> {
    let mut hit_syms = Vec::new();
    let mut score = 0.0_f64;
    for term in terms {
        score += f64::from(u8::from(n.path_lower.contains(term))) * 3.0;
        score += f64::from(u8::from(n.action_lower.contains(term))) * 1.2;
        score += f64::from(u8::from(
            n.contract_bound && matches!(term.as_str(), "contract" | "contracts" | "proven"),
        )) * 3.5;
        score += f64::from(u8::from(
            n.lean_proven && matches!(term.as_str(), "lean" | "lean4" | "theorem" | "proof"),
        )) * 4.5;
        score += f64::from(u8::from(
            term == "unproven" && !n.contract_bound && !n.lean_proven,
        )) * 2.0;
        score += score_pair_list(&n.contracts, term, 3.0, &mut hit_syms);
        score += score_pair_list(&n.symbols, term, 2.5, &mut hit_syms);
    }
    if score <= 0.0 {
        return None;
    }
    Some((
        score / (1.0 + score * 0.25) + n.pagerank * 0.35,
        idx,
        hit_syms,
    ))
}

fn expand_subgraph(
    match_ids: &BTreeSet<usize>,
    edges: &[(usize, usize)],
    hops: usize,
) -> (Vec<usize>, Vec<[usize; 2]>) {
    let mut nodes = match_ids.clone();
    for _ in 0..hops {
        let frontier = nodes.clone();
        for &(u, v) in edges {
            if frontier.contains(&u) || frontier.contains(&v) {
                nodes.insert(u);
                nodes.insert(v);
            }
        }
    }
    let sub_edges = edges
        .iter()
        .copied()
        .filter(|&(u, v)| nodes.contains(&u) && nodes.contains(&v))
        .map(|(u, v)| [u, v])
        .collect();
    (nodes.into_iter().collect(), sub_edges)
}

/// Serve `/api/query?q=...&hops=...` directly from the in-memory `RagIndex`.
pub(crate) fn handle_rag_query_request(
    stream: &mut TcpStream,
    index: &RagIndex,
    req_path: &str,
    is_head: bool,
) -> Result<()> {
    let query = extract_query_param(req_path, "q").unwrap_or_default();
    let hops = extract_query_param(req_path, "hops")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1)
        .min(2);
    let payload = index.query(&query, hops);
    let body = serde_json::to_vec(&payload)?;
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !is_head {
        stream.write_all(&body)?;
    }
    Ok(())
}

pub(crate) fn extract_query_param(req_path: &str, key: &str) -> Option<String> {
    let qs = req_path.split_once('?')?.1;
    for pair in qs.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode_query(v));
            }
        }
    }
    None
}

fn decode_hex_pair(bytes: &[u8], i: usize) -> Option<u8> {
    let slice = bytes.get(i + 1..i + 3)?;
    let s = std::str::from_utf8(slice).ok()?;
    u8::from_str_radix(s, 16).ok()
}

pub(crate) fn percent_decode_query(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' {
            if let Some(val) = decode_hex_pair(bytes, i) {
                out.push(val);
                i += 3;
                continue;
            }
            out.push(b'%');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
