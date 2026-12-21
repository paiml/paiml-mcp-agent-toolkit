//! Comprehensive unit tests for `showcase_serve` (>=95% line coverage, #2663).

use super::mp4_export::{insights_sha256_and_name, mp4_cache_matches};
use super::rag_query::{extract_query_param, percent_decode_query, RagIndex};
use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

#[test]
fn test_mime_types_all_known_and_fallback() {
    assert_eq!(mime_type_for_path(Path::new("a.wasm")), "application/wasm");
    assert_eq!(
        mime_type_for_path(Path::new("a.js")),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        mime_type_for_path(Path::new("a.mjs")),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        mime_type_for_path(Path::new("a.html")),
        "text/html; charset=utf-8"
    );
    assert_eq!(
        mime_type_for_path(Path::new("a.json")),
        "application/json; charset=utf-8"
    );
    assert_eq!(
        mime_type_for_path(Path::new("a.md")),
        "text/markdown; charset=utf-8"
    );
    assert_eq!(mime_type_for_path(Path::new("a.mp4")), "video/mp4");
    assert_eq!(mime_type_for_path(Path::new("a.svg")), "image/svg+xml");
    assert_eq!(
        mime_type_for_path(Path::new("a.bin")),
        "application/octet-stream"
    );
}

#[test]
fn test_safe_resolve_static_path_blocks_traversal() {
    let root = Path::new("/tmp/showcase-root");
    assert_eq!(
        safe_resolve_static_path(root, "/"),
        Some(root.join("index.html"))
    );
    assert_eq!(
        safe_resolve_static_path(root, "/boot.js?v=1"),
        Some(root.join("boot.js"))
    );
    assert_eq!(safe_resolve_static_path(root, "/../etc/passwd"), None);
    assert_eq!(safe_resolve_static_path(root, "/%2e%2e/secret"), None);
    assert_eq!(safe_resolve_static_path(root, "/foo%5cbar"), None);
    assert_eq!(safe_resolve_static_path(root, "/foo%00bar"), None);
    assert_eq!(safe_resolve_static_path(root, "/foo\\bar"), None);
}

#[test]
fn test_loopback_host_validation() {
    assert!(is_loopback_host("127.0.0.1"));
    assert!(is_loopback_host("127.0.0.1:8787"));
    assert!(is_loopback_host("localhost:8787"));
    assert!(is_loopback_host("[::1]:8787"));
    assert!(!is_loopback_host("evil.com"));
    assert!(!is_loopback_host("192.168.1.1:8787"));
}

#[test]
fn test_query_param_and_percent_decode() {
    assert_eq!(
        extract_query_param("/api/query?q=hello+world%21&hops=2", "q").as_deref(),
        Some("hello world!")
    );
    assert_eq!(
        extract_query_param("/api/query?q=x&hops=2", "hops").as_deref(),
        Some("2")
    );
    assert_eq!(extract_query_param("/api/query", "q"), None);
    assert_eq!(percent_decode_query("a%ZZb"), "a%ZZb");
}

#[test]
fn test_rag_index_scoring_and_hop_expansion() {
    let sample = serde_json::json!({
        "nodes_insights": [
            {
                "id": 0, "path": "src/tdg/grade.rs", "tdg_grade": "A",
                "action_title": "Healthy grade order", "action_cmd": "pmat tdg src/tdg/grade.rs",
                "pagerank": 0.4, "contract_bound": true, "lean_proven": true,
                "symbols": ["from_score"], "contracts": ["tdg-grade-order-v1.yaml"]
            },
            {
                "id": 1, "path": "src/cli/mod.rs", "tdg_grade": "B",
                "action_title": "CLI entrypoint", "action_cmd": "pmat tdg src/cli/mod.rs",
                "pagerank": 0.2, "contract_bound": false, "lean_proven": false,
                "symbols": ["run_cli"], "contracts": []
            }
        ],
        "edges": [[1, 0]]
    });
    let idx = RagIndex::from_value(&sample);
    let empty = idx.query("", 1);
    assert_eq!(empty["matches"].as_array().map(Vec::len), Some(0));

    let res = idx.query("lean grade", 1);
    assert_eq!(res["matches"].as_array().map(Vec::len), Some(1));
    assert_eq!(res["subgraph_nodes"].as_array().map(Vec::len), Some(2));
    assert_eq!(res["subgraph_edges"].as_array().map(Vec::len), Some(1));

    let unp = idx.query("unproven", 0);
    assert_eq!(unp["matches"][0]["id"], 1);
}

#[test]
fn test_mp4_cache_and_insights_sha() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("showcase-insights.json"),
        r#"{"target_name":"my/repo name"}"#,
    )
    .expect("write");
    let (sha, name) = insights_sha256_and_name(dir.path());
    assert_eq!(sha.len(), 64);
    assert_eq!(name, "my-repo-name");

    let mp4 = dir.path().join("t.mp4");
    let sha_f = dir.path().join("t.mp4.sha256");
    assert!(!mp4_cache_matches(&mp4, &sha_f, &sha));
    std::fs::write(&mp4, b"fake-mp4").expect("mp4");
    std::fs::write(&sha_f, &sha).expect("sha");
    assert!(mp4_cache_matches(&mp4, &sha_f, &sha));
}

#[test]
fn test_http_connection_routes_and_security() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("index.html"), "<h1>ok</h1>").expect("index");
    std::fs::write(
        dir.path().join("showcase-insights.json"),
        r#"{"target_name":"demo","nodes_insights":[{"id":0,"path":"src/a.rs","tdg_grade":"A","action_title":"ok","action_cmd":"pmat tdg src/a.rs","pagerank":0.5,"contract_bound":true,"lean_proven":false,"symbols":["foo"],"contracts":["c.yaml"]}],"edges":[]}"#,
    )
    .expect("ins");
    let cache = ServeCache::load(dir.path().canonicalize().expect("canon"));

    let send = |raw: &str| -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let mut client = TcpStream::connect(addr).expect("conn");
        let (server, _) = listener.accept().expect("accept");
        client.write_all(raw.as_bytes()).expect("write");
        let _ = handle_http_connection(server, &cache);
        let mut resp = String::new();
        let _ = client.read_to_string(&mut resp);
        resp
    };

    assert!(send("GET / HTTP/1.1\r\nHost: 127.0.0.1:8787\r\n\r\n").starts_with("HTTP/1.1 200 OK"));
    assert!(
        send("GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n").starts_with("HTTP/1.1 204")
    );
    assert!(send("POST / HTTP/1.1\r\nHost: localhost\r\n\r\n").starts_with("HTTP/1.1 405"));
    assert!(send("GET / HTTP/1.1\r\nHost: evil.com\r\n\r\n").starts_with("HTTP/1.1 403"));
    assert!(send("GET /../secret HTTP/1.1\r\nHost: localhost\r\n\r\n").starts_with("HTTP/1.1 400"));
    assert!(send("GET /missing.js HTTP/1.1\r\nHost: localhost\r\n\r\n").starts_with("HTTP/1.1 404"));
    let rag = send("GET /api/query?q=contract&hops=1 HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(rag.starts_with("HTTP/1.1 200 OK") && rag.contains("src/a.rs"));
    let long_uri = format!(
        "GET /{} HTTP/1.1\r\nHost: localhost\r\n\r\n",
        "a".repeat(2100)
    );
    assert!(send(&long_uri).starts_with("HTTP/1.1 414"));
}
