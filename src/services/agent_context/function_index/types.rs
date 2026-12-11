#![cfg_attr(coverage_nightly, coverage(off))]
//! Type definitions for the Function Index.
//!
//! Contains all struct and enum definitions used by the agent context index.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Identifier of the TDG scale persisted `tdg_score` values were written under.
///
/// Stored in `IndexManifest::tdg_scale` (blob) and in the SQLite `metadata`
/// table under the `tdg_scale` key. An index whose marker is absent or
/// different was written under a DIFFERENT scale — before v3.30.0 the index
/// stored a 0-10 LOWER-is-better debt number — and must be REBUILT, never
/// reinterpreted: reading a stored `0.12` as 0.12/100 would turn the best
/// possible legacy score into an F. Absent is not "fine", it is unknown.
pub const TDG_SCALE: &str = "tdg-0-100-higher-is-better";

/// Quality metrics for a function
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QualityMetrics {
    /// TDG score on the 0-100 HIGHER-is-better scale `pmat tdg` reports.
    ///
    /// Was a 0-10 lower-is-better debt number before v3.30.0; see [`TDG_SCALE`].
    pub tdg_score: f32,
    /// TDG grade, one of `crate::tdg::Grade` (`A+`, `A`, `A-`, … `D`, `F`)
    pub tdg_grade: String,
    /// Cyclomatic complexity
    pub complexity: u32,
    /// Cognitive complexity
    pub cognitive_complexity: u32,
    /// Big-O runtime estimate
    pub big_o: String,
    /// SATD marker count (TODO, FIXME, HACK)
    pub satd_count: u32,
    /// Lines of code
    pub loc: u32,
    /// Git commit count for the file (churn indicator)
    #[serde(default)]
    pub commit_count: u32,
    /// Churn score (0.0-1.0, higher = more volatile)
    #[serde(default)]
    pub churn_score: f32,
    /// Contract verification level (L0-L5, None if no contract)
    #[serde(default)]
    pub contract_level: Option<String>,
    /// Contract equation name (from #[contract] attribute)
    #[serde(default)]
    pub contract_equation: Option<String>,
}

/// Definition type for indexed items (issue #150)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DefinitionType {
    #[default]
    Function,
    Struct,
    Enum,
    Trait,
    TypeAlias,
    /// C/C++ forward declaration (header file prototype)
    Declaration,
}

/// A function/type entry in the index
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionEntry {
    /// File path relative to project root
    pub file_path: String,
    /// Function/type name
    pub function_name: String,
    /// Full signature/definition
    pub signature: String,
    /// Type of definition (function, struct, enum, trait, type alias)
    #[serde(default)]
    pub definition_type: DefinitionType,
    /// Documentation comment (if any)
    pub doc_comment: Option<String>,
    /// Full function source code
    pub source: String,
    /// Starting line number (1-indexed)
    pub start_line: usize,
    /// Ending line number
    pub end_line: usize,
    /// Programming language
    pub language: String,
    /// Quality metrics
    pub quality: QualityMetrics,
    /// Content checksum for incremental updates
    pub checksum: String,
    // === Cached annotations (computed at build time, not query time) ===
    /// Git commit count for this file
    #[serde(default)]
    pub commit_count: u32,
    /// Churn score 0.0-1.0 (higher = more volatile)
    #[serde(default)]
    pub churn_score: f32,
    /// Number of code clones/duplicates
    #[serde(default)]
    pub clone_count: u32,
    /// Pattern diversity 0.0-1.0 (lower = more repetitive)
    #[serde(default)]
    pub pattern_diversity: f32,
    /// Fault pattern annotations from batuta
    #[serde(default)]
    pub fault_annotations: Vec<String>,
    /// Linked definition file:line for declarations (e.g., header → implementation)
    #[serde(default)]
    pub linked_definition: Option<String>,
}

/// What the index recorded about a source file the last time it read it.
///
/// The checksum alone cannot decide whether a file changed without reading it:
/// the mtime fast path skips the read entirely, and mtime is writable by any
/// process (`touch -d`, `os.utime`, a tarball restore), so a rewrite can carry
/// an mtime that predates the index and be silently served from a stale
/// checksum. `len` and (on unix) `ctime` are the two stat fields a rewrite
/// cannot hold still: truncating and writing advances ctime, and content of a
/// different size changes len. Both are compared before the read is skipped.
///
/// `len == 0 && ctime == 0` means UNKNOWN, not "an empty file created at the
/// epoch" — that is what every manifest written before this record existed
/// deserialises to (see the `Deserialize` impl below), and unknown stats must
/// force a re-hash rather than authorise a skip.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct FileRecord {
    /// SHA256 of the file contents as of the last read
    pub checksum: String,
    /// File length in bytes as of the last read (0 = unknown)
    pub len: u64,
    /// Unix ctime (inode change time), NANOSECONDS since the epoch, as of the
    /// last read (0 = unknown). See `file_stat_fields` for why not seconds.
    pub ctime: i64,
}

impl FileRecord {
    /// A record carrying only a checksum — stats unknown, so no skip is allowed.
    pub fn from_checksum(checksum: String) -> Self {
        Self {
            checksum,
            len: 0,
            ctime: 0,
        }
    }

    /// True when this record carries stat evidence a skip decision may rest on.
    pub fn has_stats(&self) -> bool {
        self.len != 0 || self.ctime != 0
    }
}

impl<'de> Deserialize<'de> for FileRecord {
    /// Accepts both the current object form and the bare-checksum string every
    /// pre-CRUX-07 manifest holds. A legacy entry loads with unknown stats, so
    /// the file is re-hashed once and rewritten with stats on the next save.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Legacy(String),
            Full {
                checksum: String,
                #[serde(default)]
                len: u64,
                #[serde(default)]
                ctime: i64,
            },
        }
        Ok(match Repr::deserialize(deserializer)? {
            Repr::Legacy(checksum) => Self::from_checksum(checksum),
            Repr::Full {
                checksum,
                len,
                ctime,
            } => Self {
                checksum,
                len,
                ctime,
            },
        })
    }
}

/// Index manifest with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexManifest {
    /// Version of the index format
    pub version: String,
    /// Timestamp when index was built
    pub built_at: String,
    /// Project root path
    pub project_root: String,
    /// Number of functions indexed
    pub function_count: usize,
    /// Number of files processed
    pub file_count: usize,
    /// Languages detected
    pub languages: Vec<String>,
    /// Average TDG score (0-100, higher is better)
    pub avg_tdg_score: f32,
    /// Scale the persisted `tdg_score` values were written under.
    ///
    /// Empty (the serde default, which is what every pre-v3.30.0 index
    /// deserialises to) means UNKNOWN, and unknown must fail loudly rather
    /// than be read on today's scale. See [`TDG_SCALE`].
    #[serde(default)]
    pub tdg_scale: String,
    /// Per-file record (checksum + stat evidence) for incremental updates.
    ///
    /// Values written before CRUX-07 were bare checksum strings; they still
    /// load, with unknown stats. See [`FileRecord`].
    #[serde(default)]
    pub file_checksums: HashMap<String, FileRecord>,
    /// Number of files reparsed in last incremental update (0 = no changes)
    #[serde(default)]
    pub last_incremental_changes: usize,
    /// How many incremental updates have been applied to this index.
    ///
    /// Names the rotating verification slice: the incremental build re-hashes
    /// every file whose path falls in slice `run_counter % 64` even when the
    /// stat fast path would have skipped it, so a checksum laundered into the
    /// index (matching len + backdated ctime + a stale recorded digest) is
    /// caught within 64 incremental runs instead of never. Pre-PMAT-665
    /// manifests deserialise to 0, which is a valid slice, not a sentinel.
    #[serde(default)]
    pub run_counter: u64,
    /// Git commit (`git rev-parse HEAD`) the index was built at. `None` when
    /// the project is not a git checkout or the manifest predates this field:
    /// the reader must report that age as unknown, never as fresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_at_commit: Option<String>,
}

/// `git rev-parse HEAD` in `project_root`, or `None` unless `project_root`
/// is itself the git toplevel (or when git cannot run). A project nested in
/// an enclosing checkout reports `None`, never the outer repo's HEAD.
/// Read at build time for `built_at_commit`.
#[must_use]
pub(crate) fn git_head_commit(project_root: &std::path::Path) -> Option<String> {
    if !is_git_toplevel(project_root) {
        return None;
    }
    git_stdout(project_root, &["rev-parse", "HEAD"])
}

fn is_git_toplevel(project_root: &std::path::Path) -> bool {
    let Ok(root) = std::fs::canonicalize(project_root) else {
        return false;
    };
    git_stdout(project_root, &["rev-parse", "--show-toplevel"])
        .and_then(|top| std::fs::canonicalize(top).ok())
        .is_some_and(|top| top == root)
}

/// Variables that point git at a repository other than the one `-C` names.
/// Cleared so the lookup depends only on `project_root`, never the caller's env.
const GIT_DISCOVERY_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
];

fn git_stdout(dir: &std::path::Path, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    for var in GIT_DISCOVERY_ENV {
        cmd.env_remove(var);
    }
    let output = cmd.arg("-C").arg(dir).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod built_at_commit_tests {
    use super::IndexManifest;

    const PRE_FIELD_MANIFEST: &str = r#"{
        "version": "1.4.0",
        "built_at": "2026-12-01T00:00:00Z",
        "project_root": "/tmp/p",
        "function_count": 0,
        "file_count": 0,
        "languages": [],
        "avg_tdg_score": 0.0
    }"#;

    #[test]
    fn manifest_without_built_at_commit_loads_as_none() {
        let m: IndexManifest =
            serde_json::from_str(PRE_FIELD_MANIFEST).expect("old manifest loads");
        assert_eq!(
            m.built_at_commit, None,
            "an old manifest must read as age unknown"
        );
    }

    #[test]
    fn built_at_commit_round_trips_and_is_omitted_when_none() {
        let mut m: IndexManifest =
            serde_json::from_str(PRE_FIELD_MANIFEST).expect("old manifest loads");
        let without = serde_json::to_string(&m).expect("serialize");
        assert!(
            !without.contains("built_at_commit"),
            "None must not be written"
        );
        m.built_at_commit = Some("abc123".to_string());
        let with = serde_json::to_string(&m).expect("serialize");
        let back: IndexManifest = serde_json::from_str(&with).expect("round trip");
        assert_eq!(back.built_at_commit.as_deref(), Some("abc123"));
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed");
    }

    /// Creates a repo at `dir` with one commit whose message is `msg`, so each
    /// repo's HEAD SHA differs from the others.
    fn init_repo_with_commit(dir: &std::path::Path, msg: &str) {
        std::fs::create_dir_all(dir).expect("create repo dir");
        git(dir, &["init", "-q"]);
        git(
            dir,
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                msg,
            ],
        );
    }

    /// Sets `var` for the duration of `f`. Holds the lock that serialises every
    /// test touching process-wide git variables, and unsets `var` on unwind too.
    fn with_git_env<T>(var: &'static str, value: &std::ffi::OsStr, f: impl FnOnce() -> T) -> T {
        static GIT_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        struct Unset(&'static str);
        impl Drop for Unset {
            fn drop(&mut self) {
                std::env::remove_var(self.0);
            }
        }
        let _lock = GIT_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var(var, value);
        let _unset = Unset(var);
        f()
    }

    /// Every variable `git_head_commit` clears gets a hostile row: it points at
    /// another repo, an empty store or a path that does not exist. The nested
    /// project must still report no commit and the own repo its own HEAD.
    #[test]
    fn git_head_commit_ignores_each_discovery_env() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let outer = root.path().join("outer");
        let own = root.path().join("own");
        let foreign = root.path().join("foreign");
        let empty = root.path().join("empty");
        let nested = outer.join("fixtures").join("proj");
        init_repo_with_commit(&outer, "outer");
        init_repo_with_commit(&own, "own");
        init_repo_with_commit(&foreign, "foreign");
        std::fs::create_dir_all(&nested).expect("create nested project");
        std::fs::create_dir_all(&empty).expect("create empty store");
        let own_sha = super::git_head_commit(&own).expect("own repo HEAD");

        let hostile: [(&'static str, std::ffi::OsString); 8] = [
            ("GIT_DIR", outer.join(".git").into_os_string()),
            ("GIT_WORK_TREE", foreign.clone().into_os_string()),
            (
                "GIT_INDEX_FILE",
                foreign.join("missing-index").into_os_string(),
            ),
            ("GIT_COMMON_DIR", foreign.join(".git").into_os_string()),
            ("GIT_OBJECT_DIRECTORY", empty.clone().into_os_string()),
            (
                "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                empty.clone().into_os_string(),
            ),
            ("GIT_NAMESPACE", "hostile".into()),
            ("GIT_CEILING_DIRECTORIES", outer.clone().into_os_string()),
        ];
        let covered: Vec<&str> = hostile.iter().map(|(var, _)| *var).collect();
        assert_eq!(
            covered,
            super::GIT_DISCOVERY_ENV,
            "every cleared variable needs a hostile row"
        );

        for (var, value) in &hostile {
            let (nested_sha, own_now) = with_git_env(var, value, || {
                (
                    super::git_head_commit(&nested),
                    super::git_head_commit(&own),
                )
            });
            assert_eq!(nested_sha, None, "{var} leaked another repo's HEAD");
            assert_eq!(
                own_now.as_deref(),
                Some(own_sha.as_str()),
                "{var} replaced the project's own HEAD"
            );
        }
    }

    #[test]
    fn git_head_commit_ignores_enclosing_repo() {
        let outer = tempfile::TempDir::new().expect("tempdir");
        git(outer.path(), &["init", "-q"]);
        git(
            outer.path(),
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ],
        );
        assert!(
            super::git_head_commit(outer.path()).is_some(),
            "precondition: the enclosing checkout has a HEAD"
        );

        let nested = outer.path().join("fixtures").join("proj");
        std::fs::create_dir_all(&nested).expect("create nested project");
        assert_eq!(
            super::git_head_commit(&nested),
            None,
            "a non-git project inside a git checkout must report no commit"
        );
    }
}

/// Serialized payload for the index (v1.4.0 with cached indices)
///
/// v1.3.0: Added cached indices (name_index, file_index, graph_metrics, corpus_lower, name_frequency)
/// v1.4.0: corpus_lower no longer persisted (computed lazily on load, saves ~50MB)
#[derive(Serialize, Deserialize)]
pub(super) struct IndexPayload {
    pub(super) functions: Vec<FunctionEntry>,
    pub(super) corpus: Vec<String>,
    pub(super) calls: HashMap<usize, Vec<usize>>,
    pub(super) called_by: HashMap<usize, Vec<usize>>,
    // v1.3.0+: Cached indices to avoid rebuild on load
    #[serde(default)]
    pub(super) name_index: HashMap<String, Vec<usize>>,
    #[serde(default)]
    pub(super) file_index: HashMap<String, Vec<usize>>,
    #[serde(default)]
    pub(super) graph_metrics: Vec<GraphMetrics>,
    /// v1.4.0: Empty on save, computed lazily on load from `corpus`
    #[serde(default)]
    pub(super) corpus_lower: Vec<String>,
    #[serde(default)]
    pub(super) name_frequency: HashMap<String, f32>,
}

/// Result of build_indices function
#[derive(Debug, Clone, Default)]
pub(crate) struct BuildIndicesResult {
    pub name_index: HashMap<String, Vec<usize>>,
    pub file_index: HashMap<String, Vec<usize>>,
    pub corpus: Vec<String>,
}

/// Index statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexStats {
    /// Total functions indexed
    pub total_functions: usize,
    /// Functions by language
    pub by_language: HashMap<String, usize>,
    /// Functions by TDG grade
    pub by_grade: HashMap<String, usize>,
    /// Average complexity
    pub avg_complexity: f32,
    /// Index size in bytes
    pub index_size_bytes: u64,
}

/// Graph metrics for ranking functions by importance
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct GraphMetrics {
    /// PageRank score (higher = more important, transitively called)
    pub pagerank: f32,
    /// Degree centrality (direct callers + callees)
    pub centrality: f32,
    /// In-degree (number of direct callers)
    pub in_degree: u32,
    /// Out-degree (number of direct callees)
    pub out_degree: u32,
}

/// Agent Context Index - searchable function database
#[derive(Clone)]
pub struct AgentContextIndex {
    /// All indexed functions
    pub(crate) functions: Vec<FunctionEntry>,
    /// Function name -> indices for O(1) lookup
    pub(crate) name_index: HashMap<String, Vec<usize>>,
    /// File path -> indices
    pub(crate) file_index: HashMap<String, Vec<usize>>,
    /// Document corpus for BM25-style search
    pub(crate) corpus: Vec<String>,
    /// Pre-computed lowercase corpus (avoids per-query lowercasing of 42K+ docs)
    pub(crate) corpus_lower: Vec<String>,
    /// Name frequency for generic name demotion (name -> fraction of total functions)
    pub(crate) name_frequency: HashMap<String, f32>,
    /// Caller graph: func_idx -> indices of functions it calls
    pub(crate) calls: HashMap<usize, Vec<usize>>,
    /// Callee graph: func_idx -> indices of functions that call it
    pub(crate) called_by: HashMap<usize, Vec<usize>>,
    /// Graph metrics per function (PageRank, centrality)
    pub(crate) graph_metrics: Vec<GraphMetrics>,
    /// Project root
    pub(crate) project_root: PathBuf,
    /// Manifest
    pub(crate) manifest: IndexManifest,
    /// Path to SQLite FTS5 database (if available)
    pub(crate) db_path: Option<PathBuf>,
    /// Files with module-level `coverage(off)` annotation (cached from index build)
    pub(crate) coverage_off_files: HashSet<String>,
}
