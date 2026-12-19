#![cfg_attr(coverage_nightly, coverage(off))]

//! FTS5 search and on-demand call graph queries.
//!
//! Provides BM25-ranked full-text search via FTS5 and per-function
//! call graph lookups for lazy loading.

use super::helpers::is_keyword;
use rusqlite::{params, Connection};

/// Execute a BM25 search query using FTS5.
///
/// Returns (function_id (0-based), bm25_score) pairs sorted by relevance.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn fts5_search(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<Vec<(usize, f32)>, String> {
    // Implicit AND first: functions holding every term rank first.
    let and_query = tokenize_query_for_fts5(query);
    if and_query.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits = match_fts5(conn, &and_query, limit)?;

    // Fewer than `limit` AND hits: top up with the OR form (#2222), so terms
    // that live in different functions still return results.
    if hits.len() < limit {
        let or_query = tokenize_query_for_fts5_or(query);
        if or_query != and_query {
            let extra = match_fts5(conn, &or_query, limit)?;
            append_unseen_hits(&mut hits, extra, limit);
        }
    }

    Ok(normalise_hit_scores(hits))
}

/// Run one FTS5 MATCH expression; `(0-based id, positive BM25 score)` in rank order.
#[allow(clippy::cast_possible_truncation)]
fn match_fts5(
    conn: &Connection,
    fts_query: &str,
    limit: usize,
) -> Result<Vec<(usize, f32)>, String> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT rowid, rank
             FROM functions_fts
             WHERE functions_fts MATCH ?1
             ORDER BY rank
             LIMIT ?2",
        )
        .map_err(|e| format!("FTS5 query failed: {e}"))?;

    let results = stmt
        .query_map(params![fts_query, limit as i64], |row| {
            let rowid: i64 = row.get(0)?;
            let rank: f64 = row.get(1)?;
            // FTS5 rank is negative (lower = better), convert to positive score
            Ok((
                (rowid - 1) as usize, // Convert 1-based to 0-based
                (-rank) as f32,
            ))
        })
        .map_err(|e| format!("FTS5 query_map failed: {e}"))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(results)
}

/// Append hits from `extra` whose ids are not already in `hits`, up to `limit`.
fn append_unseen_hits(hits: &mut Vec<(usize, f32)>, extra: Vec<(usize, f32)>, limit: usize) {
    for hit in extra {
        if hits.len() >= limit {
            break;
        }
        if !hits.iter().any(|(idx, _)| *idx == hit.0) {
            hits.push(hit);
        }
    }
}

/// Scale scores to 0-1 by the best hit.
fn normalise_hit_scores(hits: Vec<(usize, f32)>) -> Vec<(usize, f32)> {
    let max_score = hits.iter().map(|(_, s)| *s).fold(0.0f32, f32::max);
    if max_score > 0.0 {
        hits.into_iter()
            .map(|(idx, s)| (idx, s / max_score))
            .collect()
    } else {
        hits
    }
}

/// Quoted, lowercased FTS5 terms of a natural language query (keywords and
/// one-character tokens dropped).
fn fts5_terms(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| s.len() >= 2 && !is_keyword(s))
        .map(|s| format!("\"{}\"", s.to_lowercase()))
        .collect()
}

/// Convert a natural language query to FTS5 match syntax.
///
/// Splits into tokens, filters keywords/stop words, joins with implicit AND.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn tokenize_query_for_fts5(query: &str) -> String {
    fts5_terms(query).join(" ")
}

/// OR form of [`tokenize_query_for_fts5`]: matches any term, BM25 ranks the
/// functions holding more of them first.
fn tokenize_query_for_fts5_or(query: &str) -> String {
    fts5_terms(query).join(" OR ")
}

/// Query call graph for a single function from SQLite (on-demand).
///
/// Returns 0-based callee indices for `get_calls()`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn query_callees(conn: &Connection, func_idx: usize) -> Result<Vec<usize>, String> {
    let caller_id = (func_idx + 1) as i64;
    let mut stmt = conn
        .prepare_cached("SELECT callee_id FROM call_graph WHERE caller_id = ?1")
        .map_err(|e| format!("Failed to prepare callees query: {e}"))?;
    let rows = stmt
        .query_map(params![caller_id], |row| {
            let id: i64 = row.get(0)?;
            Ok((id - 1) as usize)
        })
        .map_err(|e| format!("Failed to query callees: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Bad callee row: {e}"))
}

/// Query call graph for a single function from SQLite (on-demand).
///
/// Returns 0-based caller indices for `get_called_by()`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn query_callers(conn: &Connection, func_idx: usize) -> Result<Vec<usize>, String> {
    let callee_id = (func_idx + 1) as i64;
    let mut stmt = conn
        .prepare_cached("SELECT caller_id FROM call_graph WHERE callee_id = ?1")
        .map_err(|e| format!("Failed to prepare callers query: {e}"))?;
    let rows = stmt
        .query_map(params![callee_id], |row| {
            let id: i64 = row.get(0)?;
            Ok((id - 1) as usize)
        })
        .map_err(|e| format!("Failed to query callers: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Bad caller row: {e}"))
}

/// True when `query` consists solely of plain identifier/word terms (no regex
/// metacharacters, glob wildcards, quotes, or boolean operators) so an FTS5
/// rowid-subquery prefilter is semantics-preserving (#2525).
#[must_use]
pub(crate) fn is_plain_term_query(query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed
        .chars()
        .any(|c| !c.is_alphanumeric() && c != '_' && !c.is_whitespace())
    {
        return false;
    }
    !trimmed
        .split_whitespace()
        .any(|tok| matches!(tok, "AND" | "OR" | "NOT" | "NEAR"))
}

/// Bounded FTS5 candidate prefilter (`JOIN`/subquery on `functions_fts` rowids)
/// for plain-term queries (#2525).
///
/// Returns `Ok(None)` when `query` uses regex/operator syntax or produces no
/// FTS5 tokens, signalling the caller to fall back to a full scan.
pub(crate) fn fts5_prefilter_ids(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<Option<Vec<usize>>, String> {
    if !is_plain_term_query(query) || limit == 0 {
        return Ok(None);
    }
    let fts_query = tokenize_query_for_fts5(query);
    if fts_query.is_empty() {
        return Ok(None);
    }
    let hits = match_fts5(conn, &fts_query, limit)?;
    Ok(Some(hits.into_iter().map(|(id, _)| id).collect()))
}

#[cfg(test)]
mod prefilter_tests {
    use super::*;

    #[test]
    fn plain_term_classifier_rejects_regex_and_operators() {
        assert!(is_plain_term_query("parse json config"));
        assert!(is_plain_term_query("sqlite_backend"));
        assert!(!is_plain_term_query(""));
        assert!(!is_plain_term_query("foo.*bar"));
        assert!(!is_plain_term_query("parse OR serialize"));
        assert!(!is_plain_term_query("\"exact phrase\""));
    }

    #[test]
    fn prefilter_returns_none_for_regex_syntax() {
        let conn = Connection::open_in_memory().expect("in-memory sqlite");
        let res = fts5_prefilter_ids(&conn, "fn_.*", 10).expect("no error");
        assert!(res.is_none());
    }
}
