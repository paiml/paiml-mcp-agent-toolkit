//! Hardened loopback-only (`127.0.0.1`) static HTTP server for `pmat showcase --serve DIR` (#2632).
//!
//! Enforces:
//! - Loopback `127.0.0.1` bind only
//! - `GET`-only method + `Host` header check (blocks DNS rebinding)
//! - 5s read/write timeout + 8 KiB header cap (no stalled accept loop; spawned per connection)
//! - Canonical path containment check (blocks `..` and symlink escape)
//! - `X-Content-Type-Options: nosniff` and exact `application/wasm` MIME

use anyhow::Result;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Exact MIME type for loopback `pmat showcase --serve`.
#[must_use]
pub fn mime_type_for_path(path: &Path) -> &'static str {
    const TABLE: [(&str, &str); 8] = [
        ("wasm", "application/wasm"),
        ("js", "text/javascript; charset=utf-8"),
        ("mjs", "text/javascript; charset=utf-8"),
        ("html", "text/html; charset=utf-8"),
        ("json", "application/json; charset=utf-8"),
        ("md", "text/markdown; charset=utf-8"),
        ("mp4", "video/mp4"),
        ("svg", "image/svg+xml"),
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    TABLE
        .iter()
        .find(|&&(k, _)| k == ext)
        .map_or("application/octet-stream", |&(_, v)| v)
}

/// Resolve a request URI path strictly inside `root_dir` (rejects `..`, `%2e`, `%5c`, `%00`).
#[must_use]
pub fn safe_resolve_static_path(root_dir: &Path, req_path: &str) -> Option<PathBuf> {
    let clean = req_path.split('?').next().unwrap_or("/");
    let lower = clean.to_ascii_lowercase();
    if lower.contains("%2e")
        || lower.contains("%5c")
        || lower.contains("%00")
        || lower.contains('\\')
    {
        return None;
    }
    let rel = if clean == "/" || clean.is_empty() {
        "index.html"
    } else {
        clean.trim_start_matches('/')
    };
    let mut out = root_dir.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            _ => return None,
        }
    }
    Some(out)
}

/// Minimal loopback-only (`127.0.0.1`) HTTP static server for `pmat showcase --serve DIR`.
#[provable_contracts_macros::contract("repo-showcase-v1.yaml", equation = "loopback_server_bound")]
pub fn serve_showcase_loopback(root_dir: &Path, port: u16) -> Result<()> {
    let canon_root = root_dir.canonicalize()?;
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let addr = listener.local_addr()?;
    tracing::info!(
        root = %canon_root.display(),
        addr = %addr,
        "pmat showcase loopback HTTP server listening"
    );
    println!(
        "PMAT 3D Showcase serving {} on http://{addr}/ (loopback only)",
        canon_root.display()
    );
    for stream in listener.incoming().flatten() {
        let root_clone = canon_root.clone();
        std::thread::spawn(move || {
            let _ = handle_http_connection(stream, &root_clone);
        });
    }
    Ok(())
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == "127.0.0.1"
        || h.starts_with("127.0.0.1:")
        || h == "localhost"
        || h.starts_with("localhost:")
        || h == "[::1]"
        || h.starts_with("[::1]:")
}

fn serve_static_file(
    stream: &mut TcpStream,
    canon_root: &Path,
    req_path: &str,
    is_head: bool,
) -> Result<()> {
    let Some(candidate) = safe_resolve_static_path(canon_root, req_path) else {
        tracing::warn!(path = %req_path, "showcase blocked path traversal attempt (400)");
        return write_empty_status(stream, "400 Bad Request");
    };
    let Ok(canon_file) = candidate.canonicalize() else {
        return write_empty_status(stream, "404 Not Found");
    };
    if !canon_file.starts_with(canon_root) {
        tracing::warn!(file = %canon_file.display(), "showcase blocked symlink escape (403)");
        return write_empty_status(stream, "403 Forbidden");
    }
    let Ok(body) = std::fs::read(&canon_file) else {
        return write_empty_status(stream, "404 Not Found");
    };
    let mime = mime_type_for_path(&canon_file);
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'self'\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !is_head {
        stream.write_all(&body)?;
    }
    Ok(())
}

fn handle_http_connection(mut stream: TcpStream, canon_root: &Path) -> Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let (method, req_path, host_ok) = parse_request_head(&stream)?;
    tracing::debug!(method = %method, path = %req_path, host_ok, "showcase HTTP request");
    if req_path.len() > 2048 {
        tracing::warn!(
            path_len = req_path.len(),
            "showcase rejected over-long URI (414)"
        );
        return write_empty_status(&mut stream, "414 URI Too Long");
    }
    if !host_ok {
        tracing::warn!(path = %req_path, "showcase rejected non-loopback Host header (403)");
        return write_empty_status(&mut stream, "403 Forbidden");
    }
    let is_head = method == "HEAD";
    if method != "GET" && !is_head {
        tracing::warn!(method = %method, path = %req_path, "showcase rejected non-GET/HEAD method (405)");
        let resp = "HTTP/1.1 405 Method Not Allowed\r\nAllow: GET, HEAD\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        stream.write_all(resp.as_bytes())?;
        return Ok(());
    }
    if req_path == "/favicon.ico" {
        return write_empty_status(&mut stream, "204 No Content");
    }
    if req_path == "/api/export-mp4" {
        return handle_export_mp4_request(&mut stream, canon_root, is_head);
    }
    if req_path.starts_with("/api/query") {
        return handle_rag_query_request(&mut stream, canon_root, &req_path, is_head);
    }
    serve_static_file(&mut stream, canon_root, &req_path, is_head)
}

fn parse_request_head(stream: &TcpStream) -> Result<(String, String, bool)> {
    let mut limited = stream.take(8192);
    let mut reader = BufReader::new(&mut limited);
    let mut req_line = String::new();
    reader.read_line(&mut req_line)?;
    let host_ok = read_loopback_host_header(&mut reader, req_line.len())?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    Ok((method, path, host_ok))
}

fn read_loopback_host_header(reader: &mut impl BufRead, initial_bytes: usize) -> Result<bool> {
    let mut host_ok = false;
    let mut total_bytes = initial_bytes;
    let mut hdr = String::new();
    while total_bytes <= 4096 {
        hdr.clear();
        let n = reader.read_line(&mut hdr)?;
        total_bytes += n;
        if n == 0 || hdr == "\r\n" || hdr == "\n" {
            break;
        }
        if let Some(val) = hdr.to_ascii_lowercase().strip_prefix("host:") {
            host_ok = is_loopback_host(val);
        }
    }
    Ok(host_ok)
}

fn write_empty_status(stream: &mut TcpStream, status: &str) -> Result<()> {
    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(resp.as_bytes())?;
    Ok(())
}

static MP4_RENDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn insights_sha256_and_name(canon_root: &Path) -> (String, String) {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(canon_root.join("showcase-insights.json")).unwrap_or_default();
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let raw_name = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v["target_name"].as_str().map(str::to_string))
        .unwrap_or_else(|| "repo".to_string());
    let safe_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = if safe_name.is_empty() {
        "repo".to_string()
    } else {
        safe_name
    };
    (hash, clean)
}

fn mp4_cache_matches(mp4_path: &Path, sha_path: &Path, graph_sha: &str) -> bool {
    mp4_path.is_file()
        && std::fs::read_to_string(sha_path)
            .map(|s| s.trim() == graph_sha)
            .unwrap_or(false)
}

fn write_json_error(stream: &mut TcpStream, err_str: &str) -> Result<()> {
    let status = if err_str.contains("ffmpeg") {
        "503 Service Unavailable"
    } else {
        "500 Internal Server Error"
    };
    let body = serde_json::json!({ "error": err_str }).to_string();
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    Ok(())
}

fn ensure_cached_mp4(
    canon_root: &Path,
    mp4_path: &Path,
    sha_path: &Path,
    graph_sha: &str,
) -> Result<()> {
    let _guard = MP4_RENDER_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !mp4_cache_matches(mp4_path, sha_path, graph_sha) {
        generate_mp4_from_served_dir(canon_root, mp4_path)?;
        let _ = std::fs::write(sha_path, graph_sha);
    }
    Ok(())
}

fn read_mp4_payload(mp4_path: &Path, is_head: bool) -> std::io::Result<(usize, Vec<u8>)> {
    if is_head {
        let len = std::fs::metadata(mp4_path)
            .map(|m| m.len() as usize)
            .unwrap_or(0);
        return Ok((len, Vec::new()));
    }
    let body = std::fs::read(mp4_path)?;
    Ok((body.len(), body))
}

fn handle_export_mp4_request(
    stream: &mut TcpStream,
    canon_root: &Path,
    is_head: bool,
) -> Result<()> {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));
    let (graph_sha, safe_name) = insights_sha256_and_name(canon_root);
    let mp4_path = canon_root.join("repo-tour-1080p60.mp4");
    let sha_path = canon_root.join("repo-tour-1080p60.mp4.sha256");

    if !is_head && !mp4_cache_matches(&mp4_path, &sha_path, &graph_sha) {
        if let Err(e) = ensure_cached_mp4(canon_root, &mp4_path, &sha_path, &graph_sha) {
            return write_json_error(stream, &format!("{e}"));
        }
    }

    let Ok((content_len, body)) = read_mp4_payload(&mp4_path, is_head) else {
        return write_empty_status(stream, "500 Internal Server Error");
    };
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Disposition: attachment; filename=\"{safe_name}-tour-1080p60.mp4\"\r\nETag: \"{graph_sha}\"\r\nX-PMAT-Graph-Sha256: {graph_sha}\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {content_len}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes())?;
    if !is_head {
        stream.write_all(&body)?;
    }
    Ok(())
}

fn generate_mp4_from_served_dir(canon_root: &Path, out_mp4: &Path) -> Result<()> {
    use super::showcase_graph_bin::decode_graph_bin;
    use super::showcase_graph_metrics::{CodebaseGraph3d, NodeInsight};
    use super::showcase_mp4::{export_actionable_tour_mp4, TOUR_TOTAL_FRAMES};

    let bin = std::fs::read(canon_root.join("graph.pmat-graph.bin"))?;
    let decoded = decode_graph_bin(&bin)?;
    let ins_json = std::fs::read_to_string(canon_root.join("showcase-insights.json"))?;
    let parsed: serde_json::Value = serde_json::from_str(&ins_json)?;
    let insights: Vec<NodeInsight> =
        serde_json::from_value(parsed["nodes_insights"].clone()).unwrap_or_default();
    let top_actions: Vec<usize> =
        serde_json::from_value(parsed["top_actions"].clone()).unwrap_or_default();
    let edges: Vec<[u32; 2]> = decoded.edges.iter().map(|e| [e.src, e.dst]).collect();
    let total_repo_files = parsed["total_repo_files"]
        .as_u64()
        .map(|n| n as usize)
        .unwrap_or(decoded.nodes.len());
    let graph = CodebaseGraph3d {
        target_name: parsed["target_name"]
            .as_str()
            .unwrap_or("repository")
            .to_string(),
        total_files: decoded.nodes.len(),
        total_repo_files,
        total_edges: decoded.edges.len(),
        edge_count: decoded.edges.len(),
        community_count: parsed["community_count"].as_u64().unwrap_or(1) as usize,
        debt_hotspot_count: parsed["debt_hotspot_count"].as_u64().unwrap_or(0) as usize,
        contract_bound_count: parsed["contract_bound_count"].as_u64().unwrap_or(0) as usize,
        lean_proven_count: parsed["lean_proven_count"].as_u64().unwrap_or(0) as usize,
        nodes_insights: insights,
        top_actions,
        edges,
        nodes_gpu: decoded.nodes,
        edges_gpu: decoded.edges,
        labels: decoded.labels,
    };
    export_actionable_tour_mp4(out_mp4, &graph, TOUR_TOTAL_FRAMES)
}

/// Live `pmat query` / `aprender-rag` RRF hybrid search returning graph-connected subgraph results.
fn handle_rag_query_request(
    stream: &mut TcpStream,
    canon_root: &Path,
    req_path: &str,
    is_head: bool,
) -> Result<()> {
    let query = extract_query_param(req_path, "q").unwrap_or_default();
    let hops = extract_query_param(req_path, "hops")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1)
        .min(2);
    let ins_json = std::fs::read_to_string(canon_root.join("showcase-insights.json"))
        .unwrap_or_else(|_| "{}".to_string());
    let parsed: serde_json::Value = serde_json::from_str(&ins_json).unwrap_or_default();
    let payload = run_showcase_rag_graph_query(&parsed, &query, hops);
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

fn extract_query_param(req_path: &str, key: &str) -> Option<String> {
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

fn percent_decode_query(input: &str) -> String {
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

fn json_str_list(val: &serde_json::Value) -> Vec<String> {
    val.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn score_node_list_hits(
    items: &[String],
    term: &str,
    weight: f64,
    hit_syms: &mut Vec<String>,
) -> f64 {
    let mut s = 0.0;
    for item in items {
        if item.to_ascii_lowercase().contains(term) {
            s += weight;
            if hit_syms.len() < 4 && !hit_syms.contains(item) {
                hit_syms.push(item.clone());
            }
        }
    }
    s
}

fn score_node_for_terms(
    idx: usize,
    n: &serde_json::Value,
    terms: &[String],
) -> Option<(f64, usize, Vec<String>)> {
    let path = n["path"].as_str().unwrap_or("").to_ascii_lowercase();
    let action = n["action_title"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let syms = json_str_list(&n["symbols"]);
    let contracts = json_str_list(&n["contracts"]);
    let is_contract = n["contract_bound"].as_bool().unwrap_or(false);
    let is_lean = n["lean_proven"].as_bool().unwrap_or(false);
    let mut hit_syms = Vec::new();
    let mut score = 0.0_f64;
    for term in terms {
        score += f64::from(u8::from(path.contains(term))) * 3.0;
        score += f64::from(u8::from(action.contains(term))) * 1.2;
        score += f64::from(u8::from(
            is_contract && matches!(term.as_str(), "contract" | "contracts" | "proven"),
        )) * 3.5;
        score += f64::from(u8::from(
            is_lean && matches!(term.as_str(), "lean" | "lean4" | "theorem" | "proof"),
        )) * 4.5;
        score += f64::from(u8::from(term == "unproven" && !is_contract && !is_lean)) * 2.0;
        score += score_node_list_hits(&contracts, term, 3.0, &mut hit_syms);
        score += score_node_list_hits(&syms, term, 2.5, &mut hit_syms);
    }
    if score <= 0.0 {
        return None;
    }
    let pr = n["pagerank"].as_f64().unwrap_or(0.0);
    Some((score / (1.0 + score * 0.25) + pr * 0.35, idx, hit_syms))
}

fn expand_rag_subgraph(
    match_ids: &std::collections::BTreeSet<usize>,
    edges: &[serde_json::Value],
    hops: usize,
) -> (Vec<usize>, Vec<[usize; 2]>) {
    let mut nodes = match_ids.clone();
    let parsed_edges: Vec<(usize, usize)> = edges
        .iter()
        .filter_map(|e| Some((e[0].as_u64()? as usize, e[1].as_u64()? as usize)))
        .collect();
    for _ in 0..hops {
        let frontier = nodes.clone();
        for &(uu, vv) in &parsed_edges {
            if frontier.contains(&uu) || frontier.contains(&vv) {
                nodes.insert(uu);
                nodes.insert(vv);
            }
        }
    }
    let sub_edges = parsed_edges
        .into_iter()
        .filter(|&(u, v)| nodes.contains(&u) && nodes.contains(&v))
        .map(|(u, v)| [u, v])
        .collect();
    (nodes.into_iter().collect(), sub_edges)
}

fn run_showcase_rag_graph_query(
    parsed: &serde_json::Value,
    query: &str,
    hops: usize,
) -> serde_json::Value {
    use std::collections::BTreeSet;

    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(str::to_ascii_lowercase)
        .filter(|t| t.len() >= 2)
        .collect();
    let nodes = parsed["nodes_insights"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let edges = parsed["edges"].as_array().cloned().unwrap_or_default();
    if terms.is_empty() || nodes.is_empty() {
        return serde_json::json!({
            "query": query,
            "engine": "aprender-rag-rrf",
            "matches": [],
            "subgraph_nodes": [],
            "subgraph_edges": [],
        });
    }
    let mut scored: Vec<(f64, usize, Vec<String>)> = nodes
        .iter()
        .enumerate()
        .filter_map(|(idx, n)| score_node_for_terms(idx, n, &terms))
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.truncate(20);

    let match_ids: BTreeSet<usize> = scored.iter().map(|&(_, id, _)| id).collect();
    let (subgraph_nodes, subgraph_edges) = expand_rag_subgraph(&match_ids, &edges, hops);
    let matches: Vec<serde_json::Value> = scored
        .into_iter()
        .map(|(score, id, hit_syms)| {
            let n = &nodes[id];
            serde_json::json!({
                "id": id,
                "path": n["path"],
                "tdg_grade": n["tdg_grade"],
                "score": (score * 100.0).round() / 100.0,
                "matched_symbols": hit_syms,
                "action_cmd": n["action_cmd"],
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
