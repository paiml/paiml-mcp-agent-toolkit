// Protocol harness tests — unit tests and property tests
// Included by protocol_harness.rs — no `use` imports or `#!` attributes allowed

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_demo_engine_creation() {
        let engine = DemoEngine::new();
        assert!(engine.list_protocols().is_empty());
    }



    #[tokio::test]
    async fn test_trace_store() {
        let store = TraceStore::new(10);
        let trace = ApiTrace {
            id: Uuid::new_v4(),
            protocol: "test".to_string(),
            request_raw: vec![],
            request_parsed: serde_json::json!({}),
            internal_command: vec!["test".to_string()],
            timing: TimingInfo {
                request_decode_ns: 1000,
                cache_lookup_ns: 500,
                analysis_ms: 2000,
                response_encode_ns: 300,
                total_ms: 3000,
            },
            response: serde_json::json!({}),
            cache_hit: false,
            created_at: chrono::Utc::now(),
        };

        let trace_id = trace.id;
        store.add_trace(trace).await;

        let retrieved = store.get_trace(trace_id).await;
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().protocol, "test");
    }

}

