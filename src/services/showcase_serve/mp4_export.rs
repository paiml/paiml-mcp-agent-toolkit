//! Cached 1080p60 MP4 export endpoint for `pmat showcase --serve` (#2632, #2663).

use super::write_empty_status;
use anyhow::Result;
use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

static MP4_RENDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn insights_sha256_and_name(canon_root: &Path) -> (String, String) {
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

pub(crate) fn mp4_cache_matches(mp4_path: &Path, sha_path: &Path, graph_sha: &str) -> bool {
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

/// Serve `/api/export-mp4` with graph-SHA256 cache validation and ETag.
pub(crate) fn handle_export_mp4_request(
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
    use crate::services::showcase_graph_bin::decode_graph_bin;
    use crate::services::showcase_graph_metrics::{CodebaseGraph3d, NodeInsight};
    use crate::services::showcase_mp4::{export_actionable_tour_mp4, TOUR_TOTAL_FRAMES};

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
