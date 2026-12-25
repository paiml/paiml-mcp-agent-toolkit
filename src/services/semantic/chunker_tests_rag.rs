    // TRUENO-RAG-3-CHUNKER: RecursiveChunker Integration Tests
    // RED Phase: These tests define expected behavior for RAG chunking









    /// Test that trueno-rag Chunker trait can be used
    #[test]
    fn test_aprender_rag_chunker_integration() {
        use aprender_rag::chunk::{Chunker, RecursiveChunker};
        use aprender_rag::Document;

        let chunker = RecursiveChunker::new(50, 10);
        let doc = Document::new(
            "First paragraph content.\n\nSecond paragraph content.\n\nThird paragraph content.",
        );

        let result = chunker.chunk(&doc);
        assert!(result.is_ok(), "trueno-rag RecursiveChunker should work");

        let chunks = result.unwrap();
        assert!(!chunks.is_empty(), "Should produce chunks");

        // Verify chunk metadata
        for chunk in &chunks {
            assert!(!chunk.content.is_empty());
            assert!(chunk.start_offset < chunk.end_offset);
        }
    }
