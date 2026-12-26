# Semantic Search Architecture

The code is in `src/services/semantic/`. The commands are in `src/cli/semantic_commands.rs`.

```text
source files ── chunker ──> functions ── embedder ──> vectors ──> .pmat/embeddings.db
                                                                        │
query ── embedder ──> vector ── compare ────────────────────────────────┤
query ── ripgrep ──> lines ───────────────────────────── merged list ───┘
```

## Index

- **Chunker** (`chunker*.rs`): splits a file into functions, types and modules. It reads Rust, TypeScript, Python, C, C++, Go, Lua and a few special formats.
- **Embedder** (`search_engine_embedder.rs`): turns text into a vector of 256 numbers. Every word gets a place in the vector through its hash, and counts more the rarer it is in the project. No model and no network are involved, so two words with the same meaning have nothing in common for it.
- **Storage** (`turso_vector_db*.rs`): one JSON file per project, `.pmat/embeddings.db`. The name is older than the format. `pmat embed sync` brings it up to date.

## Search

- **Keyword** (`hybrid_search_engine.rs`): `rg` finds the lines with the words. Without `rg`, pmat searches the files itself.
- **Vector** (`search_engine_core.rs`): compares the vector of the query with every vector in the index.
- **Hybrid**: runs both. A result gets `1 / (60 + rank)` from each list it is in, and the sum decides the order (Reciprocal Rank Fusion).

## Groups and topics

`clustering/` has k-means, hierarchical clustering and DBSCAN, `topic_modeling.rs` the topics. `pmat analyze cluster` and `pmat analyze topics` read the source files directly and do not use the index.

## Limits

- The whole index is in memory, and a search looks at every vector.
- A search finds shared words, not shared meaning.
