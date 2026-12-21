//! Hardened loopback-only (`127.0.0.1`) static HTTP server for `pmat showcase --serve DIR` (#2632, #2663).
//!
//! Enforces loopback bind, `GET`/`HEAD`-only, `Host` loopback check, 5s timeout,
//! canonical path containment, CSP headers, and pre-indexed in-memory caching for
//! sub-millisecond static & `/api/query` serve latency.

mod mp4_export;
mod rag_query;
#[cfg(test)]
mod tests;

use anyhow::Result;
use rag_query::{handle_rag_query_request, RagIndex};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Pre-loaded in-memory static files and pre-parsed RAG index for fast serving.
pub(crate) struct ServeCache {
    pub(crate) canon_root: PathBuf,
    pub(crate) static_files: HashMap<String, (&'static str, Vec<u8>)>,
    pub(crate) rag_index: RagIndex,
}

impl ServeCache {
    /// Load known static showcase assets and pre-index `showcase-insights.json` once.
    pub(crate) fn load(canon_root: PathBuf) -> Self {
        const PRELOAD: [&str; 7] = [
            "index.html",
            "boot.js",
            "pmat_showcase_wasm.js",
            "pmat_showcase_wasm_bg.wasm",
            "graph.pmat-graph.bin",
            "showcase-insights.json",
            "showcase.html",
        ];
        let mut static_files = HashMap::with_capacity(PRELOAD.len());
        for name in PRELOAD {
            let p = canon_root.join(name);
            if let Ok(bytes) = std::fs::read(&p) {
                static_files.insert(name.to_string(), (mime_type_for_path(&p), bytes));
            }
        }
        let ins_bytes = static_files
            .get("showcase-insights.json")
            .map(|(_, b)| b.as_slice())
            .unwrap_or(&[]);
        let rag_index = RagIndex::from_json_bytes(ins_bytes);
        Self {
            canon_root,
            static_files,
            rag_index,
        }
    }
}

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
    let cache = Arc::new(ServeCache::load(canon_root.clone()));
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let addr = listener.local_addr()?;
    tracing::info!(
        root = %canon_root.display(),
        addr = %addr,
        cached_assets = cache.static_files.len(),
        "pmat showcase loopback HTTP server listening"
    );
    println!(
        "PMAT 3D Showcase serving {} on http://{addr}/ (loopback only)",
        canon_root.display()
    );
    for stream in listener.incoming().flatten() {
        let cache_clone = Arc::clone(&cache);
        std::thread::spawn(move || {
            let _ = handle_http_connection(stream, &cache_clone);
        });
    }
    Ok(())
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == "127.0.0.1"
        || h.starts_with("127.0.0.1:")
        || h == "localhost"
        || h.starts_with("localhost:")
        || h == "[::1]"
        || h.starts_with("[::1]:")
}

fn write_static_ok(stream: &mut TcpStream, mime: &str, body: &[u8], is_head: bool) -> Result<()> {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'self'\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !is_head {
        stream.write_all(body)?;
    }
    Ok(())
}

fn serve_static_file(
    stream: &mut TcpStream,
    cache: &ServeCache,
    req_path: &str,
    is_head: bool,
) -> Result<()> {
    let clean = req_path.split('?').next().unwrap_or("/");
    let cache_key = if clean == "/" || clean.is_empty() {
        "index.html"
    } else {
        clean.trim_start_matches('/')
    };
    if let Some((mime, body)) = cache.static_files.get(cache_key) {
        return write_static_ok(stream, mime, body, is_head);
    }
    let Some(candidate) = safe_resolve_static_path(&cache.canon_root, req_path) else {
        tracing::warn!(path = %req_path, "showcase blocked path traversal attempt (400)");
        return write_empty_status(stream, "400 Bad Request");
    };
    let Ok(canon_file) = candidate.canonicalize() else {
        return write_empty_status(stream, "404 Not Found");
    };
    if !canon_file.starts_with(&cache.canon_root) {
        tracing::warn!(file = %canon_file.display(), "showcase blocked symlink escape (403)");
        return write_empty_status(stream, "403 Forbidden");
    }
    let Ok(body) = std::fs::read(&canon_file) else {
        return write_empty_status(stream, "404 Not Found");
    };
    write_static_ok(stream, mime_type_for_path(&canon_file), &body, is_head)
}

pub(crate) fn handle_http_connection(mut stream: TcpStream, cache: &ServeCache) -> Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let (method, req_path, host_ok) = parse_request_head(&stream)?;
    let _span = tracing::info_span!("showcase_http", method = %method, path = %req_path).entered();
    if req_path.len() > 2048 {
        return write_empty_status(&mut stream, "414 URI Too Long");
    }
    if !host_ok {
        return write_empty_status(&mut stream, "403 Forbidden");
    }
    let is_head = method == "HEAD";
    if method != "GET" && !is_head {
        let resp = "HTTP/1.1 405 Method Not Allowed\r\nAllow: GET, HEAD\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        stream.write_all(resp.as_bytes())?;
        return Ok(());
    }
    if req_path == "/favicon.ico" {
        return write_empty_status(&mut stream, "204 No Content");
    }
    if req_path == "/api/export-mp4" {
        return mp4_export::handle_export_mp4_request(&mut stream, &cache.canon_root, is_head);
    }
    if req_path.starts_with("/api/query") {
        return handle_rag_query_request(&mut stream, &cache.rag_index, &req_path, is_head);
    }
    serve_static_file(&mut stream, cache, &req_path, is_head)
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

pub(crate) fn write_empty_status(stream: &mut TcpStream, status: &str) -> Result<()> {
    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(resp.as_bytes())?;
    Ok(())
}
