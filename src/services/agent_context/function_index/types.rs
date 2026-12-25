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
///
/// `+methods`: an index without it has no methods of Python, TypeScript, JavaScript and C++ classes, and an
/// unchanged file would never get them (GH-2754).
pub const TDG_SCALE: &str = "tdg-0-100-higher-is-better+methods";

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

/// Three-state freshness verdict so non-git directories never falsely claim `stale: false` (#2569).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreshnessStatus {
    Fresh,
    Stale,
    CouldNotDetermine,
}

impl FreshnessStatus {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Stale => "stale",
            Self::CouldNotDetermine => "could_not_determine",
        }
    }
}

/// Snapshot of index age and HEAD commit staleness (#2231, #2569).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexFreshness {
    pub built_at: String,
    pub age: String,
    pub head_sha: Option<String>,
    pub current_head: Option<String>,
    pub stale: bool,
    pub status: FreshnessStatus,
}

/// Pure three-state freshness classification bound to `index-workspace-integrity-v1.yaml`.
#[provable_contracts_macros::contract(
    "index-workspace-integrity-v1.yaml",
    equation = "freshness_status"
)]
#[must_use]
pub fn classify_freshness_status(
    built_at_commit: Option<&str>,
    current_head: Option<&str>,
) -> FreshnessStatus {
    match (built_at_commit, current_head) {
        (Some(built), Some(cur)) if built == cur => FreshnessStatus::Fresh,
        (Some(_), Some(_)) => FreshnessStatus::Stale,
        _ => FreshnessStatus::CouldNotDetermine,
    }
}

/// Verify that an index's `project_root` matches `requested_root` after canonicalization (#2569).
#[provable_contracts_macros::contract(
    "index-workspace-integrity-v1.yaml",
    equation = "verify_workspace_root"
)]
pub fn verify_workspace_root(
    manifest_project_root: &str,
    requested_root: &std::path::Path,
) -> Result<(), String> {
    if manifest_project_root.is_empty() || manifest_project_root == "." {
        return Ok(());
    }
    let manifest_path = std::path::Path::new(manifest_project_root);
    let canon_manifest =
        std::fs::canonicalize(manifest_path).unwrap_or_else(|_| manifest_path.to_path_buf());
    let canon_req =
        std::fs::canonicalize(requested_root).unwrap_or_else(|_| requested_root.to_path_buf());
    if canon_manifest == canon_req || canon_req.starts_with(&canon_manifest) {
        Ok(())
    } else {
        Err(format!(
            "index_workspace_mismatch: index was built for '{}' but query targeted '{}'",
            canon_manifest.display(),
            canon_req.display()
        ))
    }
}

impl IndexManifest {
    /// Verify this manifest belongs to `requested_root` (rejecting cross-repo index poisoning).
    pub fn verify_workspace_root(&self, requested_root: &std::path::Path) -> Result<(), String> {
        verify_workspace_root(&self.project_root, requested_root)
    }

    /// Compute freshness metadata against the current git HEAD of `project_root`.
    #[must_use]
    pub fn freshness(&self) -> IndexFreshness {
        let current_head = git_head_commit(std::path::Path::new(&self.project_root));
        let status =
            classify_freshness_status(self.built_at_commit.as_deref(), current_head.as_deref());
        IndexFreshness {
            built_at: self.built_at.clone(),
            age: format_built_at_age(&self.built_at),
            head_sha: self.built_at_commit.clone(),
            current_head,
            stale: status == FreshnessStatus::Stale,
            status,
        }
    }

    /// Human-readable freshness suffix: `built <age> at <sha7>` (+ stale HEAD note).
    #[must_use]
    pub fn freshness_suffix(&self) -> String {
        let f = self.freshness();
        let mut s = format!("built {}", f.age);
        if let Some(ref sha) = f.head_sha {
            s.push_str(" at ");
            s.push_str(short_sha(sha));
        }
        if f.stale {
            if let Some(ref cur) = f.current_head {
                s.push_str(" (HEAD is now ");
                s.push_str(short_sha(cur));
                s.push(')');
            }
        }
        s
    }
}

fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

fn format_built_at_age(built_at: &str) -> String {
    let Ok(ts) = chrono::DateTime::parse_from_rfc3339(built_at) else {
        return built_at.to_string();
    };
    let secs = chrono::Utc::now()
        .signed_duration_since(ts.with_timezone(&chrono::Utc))
        .num_seconds()
        .max(0);
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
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

/// Cleared so lookups depend only on `project_root`; other vars had no measured effect.
/// `GIT_INDEX_FILE` is cleared for the test repos: a hook env sets it, and a
/// commit with a foreign index fails.
pub(crate) const GIT_DISCOVERY_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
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
    // Strip exactly one line terminator: `--show-toplevel` prints a path, and a
    // folder name may legitimately start or end with whitespace, `\r` or `\n`.
    let text = String::from_utf8_lossy(&output.stdout);
    let out = text.strip_suffix('\n').unwrap_or(&text).to_string();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod built_at_commit_tests {
    fn git(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
        let mut cmd = std::process::Command::new("git");
        for var in super::GIT_DISCOVERY_ENV {
            cmd.env_remove(var);
        }
        let out = cmd.arg("-C").arg(dir).args(args).output();
        let out = out.expect("run git");
        assert!(out.status.success(), "git {args:?}");
        out
    }

    /// Creates a repo at `dir` with one commit carrying `msg`.
    fn init_repo(dir: &std::path::Path, msg: &str) {
        std::fs::create_dir_all(dir).expect("create repo dir");
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.name", "t"]);
        git(dir, &["config", "user.email", "t@example.invalid"]);
        git(dir, &["config", "commit.gpgsign", "false"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", msg]);
    }

    /// Runs `f` with `var` set under a shared lock; unsets `var` even on panic.
    fn with_git_env<T>(var: &str, value: &std::path::Path, f: impl FnOnce() -> T) -> T {
        static GIT_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        struct Unset<'a>(&'a str);
        impl Drop for Unset<'_> {
            fn drop(&mut self) {
                std::env::remove_var(self.0);
            }
        }
        let _lock = GIT_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var(var, value);
        assert_eq!(std::env::var_os(var).as_deref(), Some(value.as_os_str()));
        let _unset = Unset(var);
        f()
    }

    /// Each cleared variable pointing at another repo must not change either result.
    #[test]
    fn git_head_commit_ignores_each_discovery_env() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (outer, own, foreign) = (
            root.path().join("outer"),
            root.path().join("own"),
            root.path().join("foreign"),
        );
        init_repo(&outer, "outer");
        init_repo(&own, "own");
        init_repo(&foreign, "foreign");
        let nested = outer.join("fixtures").join("proj");
        std::fs::create_dir_all(&nested).expect("create nested project");
        let own_sha = String::from_utf8(git(&own, &["rev-parse", "HEAD"]).stdout)
            .expect("utf8 sha")
            .trim()
            .to_string();

        let missing = root.path().join("missing");
        let hostile = [
            ("GIT_DIR", outer.join(".git")),
            ("GIT_WORK_TREE", foreign),
            ("GIT_OBJECT_DIRECTORY", missing.clone()),
            ("GIT_INDEX_FILE", missing.join("index")),
            ("GIT_COMMON_DIR", missing),
        ];
        let covered: Vec<&str> = hostile.iter().map(|(var, _)| *var).collect();
        assert_eq!(
            covered,
            [
                "GIT_DIR",
                "GIT_WORK_TREE",
                "GIT_OBJECT_DIRECTORY",
                "GIT_INDEX_FILE",
                "GIT_COMMON_DIR"
            ]
        );
        let probe = || {
            (
                super::git_head_commit(&nested),
                super::git_head_commit(&own),
            )
        };
        for (var, value) in hostile {
            let (nested_sha, own_now) = with_git_env(var, &value, probe);
            assert_eq!(nested_sha, None, "{var} leaked another repo's HEAD");
            assert_eq!(own_now.as_deref(), Some(own_sha.as_str()), "{var}");
        }
    }

    /// `rev-parse` never reads the index, so a foreign `GIT_INDEX_FILE` is only
    /// observable through a command that does: `ls-files` lists the foreign index.
    #[test]
    fn git_stdout_ignores_foreign_index() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let (own, foreign) = (root.path().join("own"), root.path().join("foreign"));
        init_repo(&own, "own");
        init_repo(&foreign, "foreign");
        std::fs::write(foreign.join("tracked.txt"), "x").expect("write file");
        git(&foreign, &["add", "tracked.txt"]);
        let foreign_index = foreign.join(".git").join("index");
        let listed = with_git_env("GIT_INDEX_FILE", &foreign_index, || {
            super::git_stdout(&own, &["ls-files"])
        });
        assert_eq!(listed, None, "GIT_INDEX_FILE leaked a foreign index");
    }

    /// A project folder whose name ends in a space is still a git root.
    #[test]
    fn git_head_commit_keeps_path_whitespace() {
        let root = tempfile::TempDir::new().expect("tempdir");
        let spaced = root.path().join("proj ");
        init_repo(&spaced, "spaced");
        let head = String::from_utf8(git(&spaced, &["rev-parse", "HEAD"]).stdout)
            .expect("utf8")
            .trim()
            .to_string();
        assert_eq!(super::git_head_commit(&spaced), Some(head));
    }

    /// A project folder whose name ends in a carriage return or a newline is
    /// still a git root: only the one terminator git adds may be stripped.
    #[cfg(unix)]
    #[test]
    fn git_head_commit_keeps_trailing_cr_and_lf_in_path() {
        for name in ["proj\r", "proj\n"] {
            let root = tempfile::TempDir::new().expect("tempdir");
            let odd = root.path().join(name);
            init_repo(&odd, "odd");
            let head = String::from_utf8(git(&odd, &["rev-parse", "HEAD"]).stdout)
                .expect("utf8")
                .trim()
                .to_string();
            assert_eq!(super::git_head_commit(&odd), Some(head), "dir {name:?}");
        }
    }

    #[test]
    fn git_head_commit_ignores_enclosing_repo() {
        let outer = tempfile::TempDir::new().expect("tempdir");
        init_repo(outer.path(), "outer");
        assert!(super::git_head_commit(outer.path()).is_some());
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

#[cfg(test)]
mod freshness_and_sqlite_commit_tests {
    use super::*;
    use crate::services::agent_context::function_index::sqlite_backend;

    fn sample_manifest(root: &std::path::Path, commit: Option<&str>) -> IndexManifest {
        IndexManifest {
            version: "2.0".to_string(),
            built_at: chrono::Utc::now().to_rfc3339(),
            project_root: root.display().to_string(),
            function_count: 1,
            file_count: 1,
            languages: vec!["Rust".to_string()],
            avg_tdg_score: 1.0,
            tdg_scale: crate::services::agent_context::TDG_SCALE.to_string(),
            file_checksums: HashMap::new(),
            last_incremental_changes: 0,
            run_counter: 0,
            built_at_commit: commit.map(str::to_string),
        }
    }

    #[test]
    fn sqlite_metadata_roundtrips_built_at_commit() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let db = dir.path().join("ctx.db");
        let conn = rusqlite::Connection::open(&db).expect("open db");
        sqlite_backend::create_schema(&conn).expect("schema");

        let m_some = sample_manifest(dir.path(), Some("abcdef1234567890"));
        sqlite_backend::insert_metadata(&conn, &m_some).expect("insert some");
        let loaded = sqlite_backend::load_metadata(&conn).expect("load some");
        assert_eq!(loaded.built_at_commit.as_deref(), Some("abcdef1234567890"));

        // Fresh DB with None should read back None
        let db2 = dir.path().join("ctx_none.db");
        let conn2 = rusqlite::Connection::open(&db2).expect("open db2");
        sqlite_backend::create_schema(&conn2).expect("schema2");
        let m_none = sample_manifest(dir.path(), None);
        sqlite_backend::insert_metadata(&conn2, &m_none).expect("insert none");
        let loaded2 = sqlite_backend::load_metadata(&conn2).expect("load none");
        assert_eq!(loaded2.built_at_commit, None);
    }

    #[test]
    fn freshness_detects_stale_head_and_formats_suffix() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let run_git = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            for v in GIT_DISCOVERY_ENV {
                cmd.env_remove(v);
            }
            let st = cmd
                .arg("-C")
                .arg(dir.path())
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .expect("git");
            assert!(st.success(), "git {args:?} failed");
        };
        run_git(&["init", "-q"]);
        run_git(&["commit", "-q", "--allow-empty", "-m", "c1"]);
        let sha1 = git_head_commit(dir.path()).expect("sha1");
        let m = sample_manifest(dir.path(), Some(&sha1));
        assert!(!m.freshness().stale);
        assert!(m.freshness_suffix().contains(&sha1[..7]));

        run_git(&["commit", "-q", "--allow-empty", "-m", "c2"]);
        let sha2 = git_head_commit(dir.path()).expect("sha2");
        let f = m.freshness();
        assert!(f.stale);
        assert_eq!(f.current_head.as_deref(), Some(sha2.as_str()));
        let suffix = m.freshness_suffix();
        assert!(suffix.contains(&sha1[..7]), "{suffix}");
        assert!(suffix.contains(&sha2[..7]), "{suffix}");
    }

    #[test]
    fn non_git_freshness_is_could_not_determine() {
        let dir = tempfile::tempdir().expect("tempdir");
        let m = sample_manifest(dir.path(), None);
        let f = m.freshness();
        assert_eq!(f.status, FreshnessStatus::CouldNotDetermine);
        assert_eq!(f.status.as_str(), "could_not_determine");
        assert!(f.head_sha.is_none());
        assert!(f.current_head.is_none());
    }

    #[test]
    fn workspace_root_mismatch_is_rejected() {
        let dir_a = tempfile::tempdir().expect("dir_a");
        let dir_b = tempfile::tempdir().expect("dir_b");
        let m = sample_manifest(dir_a.path(), None);
        assert!(m.verify_workspace_root(dir_a.path()).is_ok());
        let err = m
            .verify_workspace_root(dir_b.path())
            .expect_err("cross-repo query must fail");
        assert!(err.contains("index_workspace_mismatch"), "{err}");
    }
}
