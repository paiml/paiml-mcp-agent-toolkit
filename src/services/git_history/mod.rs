// Git History RAG Integration
// Spec: docs/specifications/git-history-rag-integration.md
// Toyota Way: Genchi Genbutsu - Go and see actual git data

mod commit_embedder;
mod git_history_index;
mod rrf_fusion;
mod search_engine;

// Always export from git_history_index (no git2 dependency)
pub use commit_embedder::CommitEmbedder;
pub use git_history_index::{ChangeType, CommitInfo, FileChange, GitHistoryError, GitHistoryIndex};
pub use rrf_fusion::{DocumentMetadata, FusedResult, RankedDocument, RrfFusion};
pub use search_engine::{GitHistorySearchEngine, GitSearchOptions, GitSearchResult};

#[cfg(test)]
mod tests;
