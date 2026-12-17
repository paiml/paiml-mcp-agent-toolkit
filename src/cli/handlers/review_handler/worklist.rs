//! Changed-function worklist for `pmat review --worklist` (#2217).
//!
//! Joins `AddedLine` entries from the unified diff against the read-only SQLite
//! function index (`.pmat/context.db`) to emit a deterministic worklist of
//! changed functions sorted by `added_lines` desc then path, plus unattributed
//! lines outside any indexed function.

use super::AddedLine;
use std::collections::BTreeMap;
use std::path::Path;

/// Minimal indexed function span read from `.pmat/context.db`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedFunction {
    pub file: String,
    pub function: String,
    pub start_line: usize,
    pub end_line: usize,
    pub is_test: bool,
}

/// One changed function in the reviewer worklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFunction {
    pub file: String,
    pub function: String,
    pub start_line: usize,
    pub end_line: usize,
    pub added_lines: usize,
    pub is_test: bool,
}

/// Added lines in a file that did not fall inside any indexed function span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnattributedFile {
    pub file: String,
    pub added_lines: usize,
}

/// Complete worklist emitted when `--worklist` is requested.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worklist {
    pub changed_functions: Vec<ChangedFunction>,
    pub unattributed: Vec<UnattributedFile>,
    pub index_status: Option<String>,
}

fn match_function_span<'a>(
    by_file: &BTreeMap<&str, Vec<&'a IndexedFunction>>,
    line: &AddedLine,
) -> Option<&'a IndexedFunction> {
    by_file.get(line.file.as_str()).and_then(|spans| {
        spans
            .iter()
            .filter(|f| line.line >= f.start_line && line.line <= f.end_line)
            .min_by_key(|f| f.end_line.saturating_sub(f.start_line))
            .copied()
    })
}

/// Join added diff lines with indexed function spans. Pure over its inputs.
#[must_use]
pub fn build_worklist(added: &[AddedLine], functions: &[IndexedFunction]) -> Worklist {
    let mut by_file: BTreeMap<&str, Vec<&IndexedFunction>> = BTreeMap::new();
    for func in functions {
        by_file.entry(func.file.as_str()).or_default().push(func);
    }

    let mut fn_counts: BTreeMap<(&str, &str, usize, usize, bool), usize> = BTreeMap::new();
    let mut unattributed: BTreeMap<&str, usize> = BTreeMap::new();

    for line in added {
        if let Some(f) = match_function_span(&by_file, line) {
            let key = (
                f.file.as_str(),
                f.function.as_str(),
                f.start_line,
                f.end_line,
                f.is_test,
            );
            *fn_counts.entry(key).or_default() += 1;
        } else {
            *unattributed.entry(line.file.as_str()).or_default() += 1;
        }
    }

    Worklist {
        changed_functions: sort_changed_functions(fn_counts),
        unattributed: sort_unattributed(unattributed),
        index_status: None,
    }
}

fn sort_changed_functions(
    fn_counts: BTreeMap<(&str, &str, usize, usize, bool), usize>,
) -> Vec<ChangedFunction> {
    let mut out: Vec<ChangedFunction> = fn_counts
        .into_iter()
        .map(
            |((file, function, start_line, end_line, is_test), added_lines)| ChangedFunction {
                file: file.to_string(),
                function: function.to_string(),
                start_line,
                end_line,
                added_lines,
                is_test,
            },
        )
        .collect();
    out.sort_by(|a, b| {
        b.added_lines
            .cmp(&a.added_lines)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.start_line.cmp(&b.start_line))
            .then_with(|| a.function.cmp(&b.function))
    });
    out
}

fn sort_unattributed(unattributed: BTreeMap<&str, usize>) -> Vec<UnattributedFile> {
    let mut out: Vec<UnattributedFile> = unattributed
        .into_iter()
        .map(|(file, added_lines)| UnattributedFile {
            file: file.to_string(),
            added_lines,
        })
        .collect();
    out.sort_by(|a, b| {
        b.added_lines
            .cmp(&a.added_lines)
            .then_with(|| a.file.cmp(&b.file))
    });
    out
}

/// Load function spans read-only from `<repo>/.pmat/context.db` for the touched files.
/// Never triggers an index build; returns an explanatory `index_status` when absent.
#[must_use]
pub fn build_worklist_from_repo(repo_dir: &Path, added: &[AddedLine]) -> Worklist {
    let db_path = repo_dir.join(".pmat").join("context.db");
    if !db_path.exists() {
        let mut wl = build_worklist(added, &[]);
        wl.index_status = Some("index missing (.pmat/context.db not found)".to_string());
        return wl;
    }
    match load_indexed_functions(&db_path) {
        Ok(funcs) => build_worklist(added, &funcs),
        Err(err) => {
            let mut wl = build_worklist(added, &[]);
            wl.index_status = Some(format!("index unreadable: {err}"));
            wl
        }
    }
}

fn load_indexed_functions(db_path: &Path) -> Result<Vec<IndexedFunction>, String> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = rusqlite::Connection::open_with_flags(db_path, flags)
        .map_err(|e| format!("sqlite open failed: {e}"))?;
    let mut stmt = conn
        .prepare("SELECT file_path, function_name, start_line, end_line FROM functions")
        .map_err(|e| format!("sqlite prepare failed: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            let file: String = row.get(0)?;
            let function: String = row.get(1)?;
            let start_line: i64 = row.get(2)?;
            let end_line: i64 = row.get(3)?;
            let is_test = infer_is_test(&file, &function);
            Ok(IndexedFunction {
                file,
                function,
                start_line: usize::try_from(start_line).unwrap_or(0),
                end_line: usize::try_from(end_line).unwrap_or(0),
                is_test,
            })
        })
        .map_err(|e| format!("sqlite query failed: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("sqlite row failed: {e}"))?);
    }
    Ok(out)
}

fn infer_is_test(file: &str, function: &str) -> bool {
    super::is_exempt_path(file) || function.starts_with("test_")
}

/// Render worklist as a Markdown table.
#[must_use]
pub fn render_worklist_md(wl: &Worklist) -> String {
    let mut lines = vec!["\n## Changed Functions Worklist".to_string()];
    if let Some(status) = &wl.index_status {
        lines.push(format!("_Note: {status}_"));
    }
    if wl.changed_functions.is_empty() {
        lines.push("No indexed functions matched.".to_string());
    } else {
        lines.push("| File | Function | Span | Added | Test |".to_string());
        lines.push("|---|---|---|---:|---|".to_string());
        for f in &wl.changed_functions {
            lines.push(format!(
                "| {} | {} | {}-{} | {} | {} |",
                f.file, f.function, f.start_line, f.end_line, f.added_lines, f.is_test
            ));
        }
    }
    if !wl.unattributed.is_empty() {
        lines.push("\n### Unattributed Added Lines".to_string());
        for u in &wl.unattributed {
            lines.push(format!("- {}: {} lines", u.file, u.added_lines));
        }
    }
    lines.join("\n")
}

/// Serialize worklist into JSON fields.
#[must_use]
pub fn worklist_json(wl: &Worklist) -> serde_json::Value {
    let changed: Vec<serde_json::Value> = wl
        .changed_functions
        .iter()
        .map(|f| {
            serde_json::json!({
                "file": f.file,
                "function": f.function,
                "start_line": f.start_line,
                "end_line": f.end_line,
                "added_lines": f.added_lines,
                "is_test": f.is_test,
            })
        })
        .collect();
    let unattributed: Vec<serde_json::Value> = wl
        .unattributed
        .iter()
        .map(|u| {
            serde_json::json!({
                "file": u.file,
                "added_lines": u.added_lines,
            })
        })
        .collect();
    serde_json::json!({
        "changed_functions": changed,
        "unattributed": unattributed,
        "index_status": wl.index_status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(file: &str, n: usize) -> AddedLine {
        AddedLine {
            file: file.to_string(),
            line: n,
            text: "let x = 1;".to_string(),
        }
    }

    #[test]
    fn worklist_joins_spans_sorts_desc_and_tracks_unattributed() {
        let funcs = vec![
            IndexedFunction {
                file: "src/a.rs".to_string(),
                function: "alpha".to_string(),
                start_line: 10,
                end_line: 20,
                is_test: false,
            },
            IndexedFunction {
                file: "src/b.rs".to_string(),
                function: "beta".to_string(),
                start_line: 1,
                end_line: 30,
                is_test: true,
            },
        ];
        let added = vec![
            line("src/a.rs", 12),
            line("src/b.rs", 5),
            line("src/b.rs", 6),
            line("src/b.rs", 7),
            line("src/a.rs", 2),
        ];
        let wl = build_worklist(&added, &funcs);
        assert_eq!(wl.changed_functions.len(), 2);
        assert_eq!(wl.changed_functions[0].function, "beta");
        assert_eq!(wl.changed_functions[0].added_lines, 3);
        assert!(wl.changed_functions[0].is_test);
        assert_eq!(wl.changed_functions[1].function, "alpha");
        assert_eq!(wl.changed_functions[1].added_lines, 1);
        assert_eq!(wl.unattributed.len(), 1);
        assert_eq!(wl.unattributed[0].file, "src/a.rs");
        assert_eq!(wl.unattributed[0].added_lines, 1);
    }

    #[test]
    fn worklist_missing_index_degrades_gracefully() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let wl = build_worklist_from_repo(dir.path(), &[line("src/lib.rs", 4)]);
        assert!(wl.changed_functions.is_empty());
        assert_eq!(wl.unattributed.len(), 1);
        assert!(wl
            .index_status
            .as_deref()
            .unwrap_or("")
            .contains("index missing"));
    }

    #[test]
    fn worklist_reads_real_functions_schema_from_sqlite() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pmat_dir = dir.path().join(".pmat");
        std::fs::create_dir_all(&pmat_dir).expect("mkdir .pmat");
        let db_path = pmat_dir.join("context.db");
        let conn = rusqlite::Connection::open(&db_path).expect("open sqlite");
        conn.execute_batch(
            "CREATE TABLE functions (
                id INTEGER PRIMARY KEY,
                file_path TEXT NOT NULL,
                function_name TEXT NOT NULL,
                signature TEXT NOT NULL,
                definition_type TEXT NOT NULL DEFAULT 'Function',
                doc_comment TEXT,
                source TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                language TEXT NOT NULL,
                checksum TEXT NOT NULL
            );
            INSERT INTO functions (file_path, function_name, signature, source, start_line, end_line, language, checksum)
            VALUES ('src/lib.rs', 'parse_input', 'fn parse_input()', 'fn parse_input() {}', 10, 25, 'rust', 'abc');
            INSERT INTO functions (file_path, function_name, signature, source, start_line, end_line, language, checksum)
            VALUES ('tests/it.rs', 'test_parse', 'fn test_parse()', 'fn test_parse() {}', 1, 15, 'rust', 'def');",
        )
        .expect("seed functions table");
        drop(conn);

        let wl = build_worklist_from_repo(
            dir.path(),
            &[
                line("src/lib.rs", 12),
                line("src/lib.rs", 14),
                line("tests/it.rs", 5),
            ],
        );
        assert_eq!(wl.index_status, None);
        assert_eq!(wl.changed_functions.len(), 2);
        assert_eq!(wl.changed_functions[0].function, "parse_input");
        assert!(!wl.changed_functions[0].is_test);
        assert_eq!(wl.changed_functions[0].added_lines, 2);
        assert_eq!(wl.changed_functions[1].function, "test_parse");
        assert!(wl.changed_functions[1].is_test);
    }
}
