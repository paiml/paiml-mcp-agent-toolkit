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
    const TABLE: [(&str, &str); 6] = [
        ("wasm", "application/wasm"),
        ("js", "text/javascript; charset=utf-8"),
        ("mjs", "text/javascript; charset=utf-8"),
        ("html", "text/html; charset=utf-8"),
        ("json", "application/json; charset=utf-8"),
        ("svg", "image/svg+xml"),
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    TABLE
        .iter()
        .find(|&&(k, _)| k == ext)
        .map_or("application/octet-stream", |&(_, v)| v)
}

/// Resolve a request URI path strictly inside `root_dir` (prevents `..` path traversal).
#[must_use]
pub fn safe_resolve_static_path(root_dir: &Path, req_path: &str) -> Option<PathBuf> {
    let clean = req_path.split('?').next().unwrap_or("/");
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
pub fn serve_showcase_loopback(root_dir: &Path, port: u16) -> Result<()> {
    let canon_root = root_dir.canonicalize()?;
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let addr = listener.local_addr()?;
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

fn handle_http_connection(mut stream: TcpStream, canon_root: &Path) -> Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let (method, req_path, host_ok) = parse_request_head(&stream)?;
    if method != "GET" || !host_ok {
        return write_empty_status(&mut stream, "403 Forbidden");
    }
    if req_path == "/favicon.ico" {
        return write_empty_status(&mut stream, "204 No Content");
    }
    let Some(candidate) = safe_resolve_static_path(canon_root, &req_path) else {
        return write_empty_status(&mut stream, "400 Bad Request");
    };
    let Ok(canon_file) = candidate.canonicalize() else {
        return write_empty_status(&mut stream, "404 Not Found");
    };
    if !canon_file.starts_with(canon_root) {
        return write_empty_status(&mut stream, "403 Forbidden");
    }
    match std::fs::read(&canon_file) {
        Ok(body) => {
            let mime = mime_type_for_path(&canon_file);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline'\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes())?;
            stream.write_all(&body)?;
        }
        Err(_) => write_empty_status(&mut stream, "404 Not Found")?,
    }
    Ok(())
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
