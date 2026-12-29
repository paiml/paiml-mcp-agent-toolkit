fn process_changed_file(
    content: &str,
    relative_path: &str,
    language: crate::services::semantic::Language,
    functions: &mut Vec<FunctionEntry>,
    languages_seen: &mut HashMap<String, usize>,
) {
    let chunks = match chunk_code(content, language) {
        Ok(c) => c,
        Err(_) => return,
    };

    let lang_str = format!("{language:?}");
    *languages_seen.entry(lang_str.clone()).or_insert(0) += 1;

    for chunk in chunks {
        use crate::services::semantic::ChunkType;
        let definition_type = match &chunk.chunk_type {
            ChunkType::Function => DefinitionType::Function,
            ChunkType::Struct => DefinitionType::Struct,
            ChunkType::Enum => DefinitionType::Enum,
            ChunkType::Trait => DefinitionType::Trait,
            ChunkType::TypeAlias => DefinitionType::TypeAlias,
            _ => continue,
        };

        if is_test_chunk(&chunk.chunk_name, relative_path) {
            continue;
        }

        let quality = extract_quality_metrics(&chunk, content);
        let signature = chunk
            .content
            .lines()
            .next()
            .unwrap_or(&chunk.chunk_name)
            .to_string();
        let doc_comment = extract_doc_comment(content, chunk.start_line);

        functions.push(FunctionEntry {
            file_path: relative_path.to_string(),
            function_name: chunk.chunk_name.clone(),
            signature,
            doc_comment,
            source: chunk.content.clone(),
            start_line: chunk.start_line,
            end_line: chunk.end_line,
            language: lang_str.clone(),
            quality,
            checksum: chunk.content_checksum,
            definition_type,
            commit_count: 0,
            churn_score: 0.0,
            clone_count: 0,
            pattern_diversity: 0.0,
            fault_annotations: Vec::new(),
            linked_definition: None,
        });
    }
}

fn reuse_existing_functions(
    existing: &AgentContextIndex,
    relative_path: &str,
    functions: &mut Vec<FunctionEntry>,
) {
    if let Some(indices) = existing.file_index.get(relative_path) {
        for &idx in indices {
            functions.push(existing.functions[idx].clone());
        }
    }
}

fn finalize_incremental_index(
    functions: Vec<FunctionEntry>,
    project_root: PathBuf,
    file_count: usize,
    // Files that must be persisted: re-parsed plus stat-refreshed. Named for
    // the decision it drives (`last_incremental_changes` gates the save), not
    // for one of its two sources.
    files_changed: usize,
    mut languages_seen: HashMap<String, usize>,
    file_checksums: HashMap<String, FileRecord>,
    coverage_off_files: HashSet<String>,
    db_path: Option<PathBuf>,
    // The slice this run re-verified; persisted so the NEXT run takes the next
    // slice. A run whose changes fall under the save threshold is not written,
    // so the counter advances with saves, not with reads.
    run_counter: u64,
) -> AgentContextIndex {
    let indices = build_indices(&functions);
    let name_frequency = compute_name_frequency(&indices.name_index, functions.len());
    let corpus_lower: Vec<String> = indices.corpus.iter().map(|d| d.to_lowercase()).collect();

    let avg_tdg = if functions.is_empty() {
        0.0
    } else {
        functions.iter().map(|f| f.quality.tdg_score).sum::<f32>() / functions.len() as f32
    };

    for f in &functions {
        *languages_seen.entry(f.language.clone()).or_insert(0) += 1;
    }

    let manifest = IndexManifest {
        version: "1.4.0".to_string(),
        built_at: jiff::Timestamp::now().to_string(),
        project_root: project_root.to_string_lossy().to_string(),
        function_count: functions.len(),
        file_count,
        languages: languages_seen.keys().cloned().collect(),
        avg_tdg_score: avg_tdg,
        tdg_scale: crate::services::agent_context::TDG_SCALE.to_string(),
        file_checksums,
        last_incremental_changes: files_changed,
        run_counter,
        built_at_commit: git_head_commit(&project_root),
    };

    let mut index = AgentContextIndex {
        functions,
        name_index: indices.name_index,
        file_index: indices.file_index,
        corpus: indices.corpus,
        corpus_lower,
        name_frequency,
        calls: HashMap::new(),
        called_by: HashMap::new(),
        graph_metrics: Vec::new(),
        project_root,
        manifest,
        // Keep the db_path the existing index loaded from: reused entries have
        // deferred (empty) source that is backfilled on-demand from this DB.
        // Dropping it here broke source retrieval after every incremental
        // update (backfill assumed a blob-loaded index already had source).
        db_path,
        coverage_off_files,
    };
    // The graph is read out of the source, and entries of files that did not
    // change came from the database without it (GH-2823).
    index.load_all_source();
    index.link_calls();
    index
}

/// Deferred per-file outcome from the incremental directory walk.
///
/// Storing `Reuse(relative_path)` instead of eagerly cloning every `FunctionEntry`
/// allows a zero-change walk to short-circuit without cloning 26K+ functions or
/// rebuilding an empty call graph over deferred `source: ""` entries.
enum IncrementalFileEntry {
    Reuse(String),
    Reparsed(Vec<FunctionEntry>),
}

/// Accumulated state from walking the project tree during an incremental check.
struct IncrementalWalkState {
    entries: Vec<IncrementalFileEntry>,
    file_count: usize,
    languages_seen: HashMap<String, usize>,
    file_checksums: HashMap<String, FileRecord>,
    coverage_off_files: HashSet<String>,
    files_reused: usize,
    files_stat_refreshed: usize,
    files_reparsed: usize,
    files_mtime_skipped: usize,
}

impl IncrementalWalkState {
    fn is_unchanged(&self, existing: &AgentContextIndex) -> bool {
        self.files_reparsed == 0
            && self.files_stat_refreshed == 0
            && self.file_count == existing.manifest.file_checksums.len()
    }

    /// Changes the save must persist: re-parsed and stat-refreshed files, plus
    /// every file the persisted index holds that this walk no longer reads
    /// (grown past the limit, gained a NUL, or deleted). Dropped files are
    /// detected here and nowhere else.
    fn changed_files(&self, existing: &AgentContextIndex) -> usize {
        let dropped = existing
            .manifest
            .file_checksums
            .keys()
            .filter(|path| !self.file_checksums.contains_key(*path))
            .count();
        self.files_reparsed + self.files_stat_refreshed + dropped
    }

    fn log_summary(&self) {
        let stat_note = if self.files_stat_refreshed > 0 {
            format!(" ({} stat-refreshed)", self.files_stat_refreshed)
        } else {
            String::new()
        };
        crate::status_eprintln!(
            "Incremental update: {} mtime-skipped, {} checksum-reused, {} re-parsed{stat_note}",
            self.files_mtime_skipped, self.files_reused, self.files_reparsed
        );
    }
}

fn process_rehashed_file(
    path: &Path,
    relative_path: String,
    mut language: crate::services::semantic::Language,
    existing: &AgentContextIndex,
    state: &mut IncrementalWalkState,
) {
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    if language == crate::services::semantic::Language::C
        && path.extension().and_then(|e| e.to_str()) == Some("h")
    {
        language = classify_header_language(&content);
    }

    let checksum = compute_file_sha256(&content);
    let record = file_record(path, checksum.clone());
    let old_record = existing.manifest.file_checksums.get(&relative_path);
    let stats_drifted =
        old_record.is_none_or(|old| old.len != record.len || old.ctime != record.ctime);
    let unchanged = old_record.is_some_and(|old| old.checksum == checksum);

    state.file_checksums.insert(relative_path.clone(), record);
    if has_coverage_off(&content) {
        state.coverage_off_files.insert(relative_path.clone());
    }

    if unchanged {
        state
            .entries
            .push(IncrementalFileEntry::Reuse(relative_path));
        state.files_reused += 1;
        state.files_stat_refreshed += usize::from(stats_drifted);
    } else {
        let mut parsed = Vec::new();
        process_changed_file(
            &content,
            &relative_path,
            language,
            &mut parsed,
            &mut state.languages_seen,
        );
        state.entries.push(IncrementalFileEntry::Reparsed(parsed));
        state.files_reparsed += 1;
    }
    state.file_count += 1;
}

fn process_one_incremental_file(
    path: &Path,
    project_root: &Path,
    index_built_at: &Option<std::time::SystemTime>,
    existing: &AgentContextIndex,
    run_counter: u64,
    state: &mut IncrementalWalkState,
) {
    let Some(language) = detect_language(path) else {
        return;
    };
    // Before the mtime fast path: a file the full build would skip is never
    // reused, re-hashed or indexed, and one that grew or gained a NUL drops out.
    if !is_indexable_file(path) {
        return;
    }
    let relative_path = path
        .strip_prefix(project_root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string();

    if let Some(reuse) =
        check_mtime_reusable(path, &relative_path, index_built_at, existing, run_counter)
    {
        state
            .entries
            .push(IncrementalFileEntry::Reuse(relative_path.clone()));
        state
            .file_checksums
            .insert(relative_path.clone(), reuse.checksum);
        if reuse.coverage_off {
            state.coverage_off_files.insert(relative_path);
        }
        state.files_mtime_skipped += 1;
        state.file_count += 1;
        return;
    }

    process_rehashed_file(path, relative_path, language, existing, state);
}

fn walk_incremental_files(
    project_root: &Path,
    existing: &AgentContextIndex,
    run_counter: u64,
    max_files: usize,
) -> Result<IncrementalWalkState, String> {
    let mut state = IncrementalWalkState {
        entries: Vec::new(),
        file_count: 0,
        languages_seen: HashMap::new(),
        file_checksums: HashMap::new(),
        coverage_off_files: HashSet::new(),
        files_reused: 0,
        files_stat_refreshed: 0,
        files_reparsed: 0,
        files_mtime_skipped: 0,
    };
    let index_built_at = parse_built_at(&existing.manifest.built_at);

    // Sorted walk: the order files are visited is the order functions are
    // persisted and, on tied scores, the order results come back in.
    for entry in WalkBuilder::new(project_root)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .filter_entry(|e| !is_ignored_dir(e.path()))
        .sort_by_file_path(std::path::Path::cmp)
        .build()
        .filter_map(|e| e.ok())
    {
        if entry.path().is_file() {
            process_one_incremental_file(
                entry.path(),
                project_root,
                &index_built_at,
                existing,
                run_counter,
                &mut state,
            );
            if max_files > 0 && state.file_count > max_files {
                return Err(format!(
                    "refusing to index more than {max_files} source files in {} (FS-2026-PMAT); \
                     pass --max-files <N> (or --max-files 0 for unlimited) or narrow --project-path",
                    project_root.display()
                ));
            }
        }
    }
    Ok(state)
}

fn materialize_incremental_functions(
    existing: &AgentContextIndex,
    entries: Vec<IncrementalFileEntry>,
) -> Vec<FunctionEntry> {
    let mut functions = Vec::with_capacity(existing.functions.len());
    for entry in entries {
        match entry {
            IncrementalFileEntry::Reuse(path) => {
                reuse_existing_functions(existing, &path, &mut functions);
            }
            IncrementalFileEntry::Reparsed(parsed) => {
                functions.extend(parsed);
            }
        }
    }
    functions
}

impl AgentContextIndex {
    /// Find who calls whom, and rank the functions by it. Needs their source.
    fn link_calls(&mut self) {
        let (calls, called_by) = build_call_graph(&self.functions, &self.name_index);
        self.graph_metrics = compute_graph_metrics(self.functions.len(), &calls, &called_by);
        self.calls = calls;
        self.called_by = called_by;
    }


    /// Freshness probe for an index that has no on-disk marker (an in-memory
    /// index of an unindexed workspace): walk `project_path` with the same
    /// stat-first change detection as `build_incremental`, and return
    /// `Ok(None)` when no source file was added, edited or deleted, so the
    /// caller keeps sharing `existing` without cloning it. `Ok(Some(updated))`
    /// carries the re-parsed index. Unlike `build_incremental` this logs
    /// nothing, because it runs on every cache lookup.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn build_incremental_if_changed(
        project_path: &Path,
        existing: &Self,
    ) -> Result<Option<Self>, String> {
        let env_val = std::env::var("PMAT_QUERY_MAX_FILES").ok();
        let max_files = Self::resolve_max_files_env(env_val.as_deref());
        let project_root = project_path
            .canonicalize()
            .map_err(|e| format!("Invalid project path: {e}"))?;
        let run_counter = existing.manifest.run_counter.wrapping_add(1);
        let state = walk_incremental_files(&project_root, existing, run_counter, max_files)?;
        if state.is_unchanged(existing) {
            return Ok(None);
        }
        let changes = state.changed_files(existing);
        let functions = materialize_incremental_functions(existing, state.entries);
        let updated = finalize_incremental_index(
            functions,
            project_root,
            state.file_count,
            changes,
            state.languages_seen,
            state.file_checksums,
            state.coverage_off_files,
            existing.db_path.clone(),
            run_counter,
        );
        Ok(Some(updated))
    }



    /// Ownership-taking incremental update enforcing `max_files` (`0` = unlimited).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn build_incremental_owned_with_max_files(
        project_path: &Path,
        existing: Self,
        max_files: usize,
    ) -> Result<Self, String> {
        let Ok(project_root) = project_path.canonicalize() else {
            return Ok(existing);
        };
        let run_counter = existing.manifest.run_counter.wrapping_add(1);
        let state = walk_incremental_files(&project_root, &existing, run_counter, max_files)?;
        Ok(Self::finish_incremental_owned(
            project_root,
            existing,
            state,
            run_counter,
        ))
    }

    fn finish_incremental_owned(
        project_root: PathBuf,
        mut existing: Self,
        state: IncrementalWalkState,
        run_counter: u64,
    ) -> Self {
        state.log_summary();
        if state.is_unchanged(&existing) {
            existing.manifest.last_incremental_changes = 0;
            existing.manifest.run_counter = run_counter;
            existing.manifest.built_at_commit = git_head_commit(&project_root);
            return existing;
        }
        let changes = state.changed_files(&existing);
        let functions = materialize_incremental_functions(&existing, state.entries);
        finalize_incremental_index(
            functions,
            project_root,
            state.file_count,
            changes,
            state.languages_seen,
            state.file_checksums,
            state.coverage_off_files,
            existing.db_path.clone(),
            run_counter,
        )
    }
}

impl AgentContextIndex {
    /// True when the persisted function rows no longer match the in-memory list.
    ///
    /// The save trigger asks the same question search asks
    /// (`persisted_rows_match`), so a save happens whenever search would refuse
    /// the stored rows. A count alone misses a rename.
    pub(crate) fn persisted_rows_differ(&self) -> bool {
        let Some(db_path) = self.db_path.as_ref() else {
            return false;
        };
        !self.persisted_rows_match(db_path)
    }

    /// True when the rows SQLite holds, read in rowid order, are this list one
    /// function at a time: rowid `position + 1` with the same file and name.
    /// Any read failure counts as a mismatch. Search reads the persisted rows by
    /// position, so after a drop or a rename the old rows name other functions
    /// until the next save.
    pub(crate) fn persisted_rows_match(&self, db_path: &std::path::Path) -> bool {
        use crate::services::agent_context::function_index::sqlite_backend::open_db_readonly;

        let Ok(conn) = open_db_readonly(db_path) else {
            return false;
        };
        let Ok(mut stmt) = conn
            .prepare("SELECT rowid, file_path, function_name FROM functions ORDER BY rowid")
        else {
            return false;
        };
        let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) else {
            return false;
        };
        let mut expected = self.functions.iter().enumerate();
        for row in rows {
            let Ok((rowid, file_path, function_name)) = row else {
                return false;
            };
            let Some((idx, func)) = expected.next() else {
                return false;
            };
            if usize::try_from(rowid).ok() != Some(idx + 1)
                || func.file_path != file_path
                || func.function_name != function_name
            {
                return false;
            }
        }
        expected.next().is_none()
    }
}



#[cfg(test)]
impl AgentContextIndex {
    /// Build an incremental index update, re-parsing only changed files.
    ///
    /// Uses a two-tier change detection strategy:
    /// 1. **Mtime fast path**: If file mtime < index built_at, skip read+SHA256 entirely
    /// 2. **SHA256 fallback**: For files with newer mtime, read and compare checksums
    ///
    /// When 0 files were re-parsed, 0 stats drifted, and no files were deleted,
    /// short-circuits directly without rebuilding the call graph or overwriting
    /// persisted PageRank / `in_degree` / `out_degree` graph metrics (GH-2157).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn build_incremental(project_path: &Path, existing: &Self) -> Result<Self, String> {
        let env_val = std::env::var("PMAT_QUERY_MAX_FILES").ok();
        let max_files = Self::resolve_max_files_env(env_val.as_deref());
        let project_root = project_path
            .canonicalize()
            .map_err(|e| format!("Invalid project path: {e}"))?;
        let run_counter = existing.manifest.run_counter.wrapping_add(1);
        let state = walk_incremental_files(&project_root, existing, run_counter, max_files)?;
        state.log_summary();
        if state.is_unchanged(existing) {
            let mut unchanged = existing.clone();
            unchanged.manifest.last_incremental_changes = 0;
            unchanged.manifest.run_counter = run_counter;
            // The walk proved the content unchanged, not that the index was
            // rebuilt: `built_at` keeps the build time, HEAD is what moved.
            unchanged.manifest.built_at_commit = git_head_commit(&project_root);
            return Ok(unchanged);
        }
        let changes = state.changed_files(existing);
        let functions = materialize_incremental_functions(existing, state.entries);
        Ok(finalize_incremental_index(
            functions,
            project_root,
            state.file_count,
            changes,
            state.languages_seen,
            state.file_checksums,
            state.coverage_off_files,
            existing.db_path.clone(),
            run_counter,
        ))
    }

    /// Ownership-taking variant of `build_incremental`: returns `existing`
    /// directly with zero cloning when no files changed, were added, or deleted.
    ///
    /// Preserves its infallible signature for legacy library callers: if an
    /// explicit `PMAT_QUERY_MAX_FILES` cap is exceeded, logs a warning to stderr
    /// and returns `existing` unchanged. CLI `pmat query` calls
    /// [`Self::build_incremental_owned_with_max_files`] so cap breaches fail loudly.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn build_incremental_owned(project_path: &Path, existing: Self) -> Self {
        let env_val = std::env::var("PMAT_QUERY_MAX_FILES").ok();
        Self::build_incremental_owned_with_env(project_path, existing, env_val.as_deref())
    }

    pub(crate) fn build_incremental_owned_with_env(
        project_path: &Path,
        existing: Self,
        env_raw: Option<&str>,
    ) -> Self {
        let Ok(project_root) = project_path.canonicalize() else {
            return existing;
        };
        let max_files = Self::resolve_max_files_env(env_raw);
        let run_counter = existing.manifest.run_counter.wrapping_add(1);
        let state = match walk_incremental_files(&project_root, &existing, run_counter, max_files) {
            Ok(state) => state,
            Err(err) => {
                eprintln!(
                    "Warning: incremental index update skipped ({err}); returning previous index"
                );
                return existing;
            }
        };
        Self::finish_incremental_owned(project_root, existing, state, run_counter)
    }
}

#[cfg(test)]
mod unchanged_run_counter_tests {
    use super::*;

    #[test]
    fn test_unchanged_incremental_builds_advance_run_counter() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        std::fs::write(src_dir.join("lib.rs"), "pub fn stable_fn() -> u32 { 7 }\n")
            .expect("write lib.rs");

        let idx0 = AgentContextIndex::build(dir.path()).expect("build initial index");
        assert_eq!(idx0.manifest.run_counter, 0);

        // Consecutive unchanged calls to build_incremental() must increment run_counter
        let idx1 =
            AgentContextIndex::build_incremental(dir.path(), &idx0).expect("first incremental");
        assert_eq!(idx1.manifest.last_incremental_changes, 0);
        assert_eq!(idx1.manifest.run_counter, 1);

        let idx2 =
            AgentContextIndex::build_incremental(dir.path(), &idx1).expect("second incremental");
        assert_eq!(idx2.manifest.last_incremental_changes, 0);
        assert_eq!(idx2.manifest.run_counter, 2);

        // Consecutive unchanged calls to build_incremental_owned() must also increment run_counter
        let idx3 = AgentContextIndex::build_incremental_owned(dir.path(), idx2);
        assert_eq!(idx3.manifest.last_incremental_changes, 0);
        assert_eq!(idx3.manifest.run_counter, 3);

        let idx4 = AgentContextIndex::build_incremental_owned(dir.path(), idx3);
        assert_eq!(idx4.manifest.last_incremental_changes, 0);
        assert_eq!(idx4.manifest.run_counter, 4);
    }
}

#[cfg(test)]
mod if_changed_source_tests {
    use super::*;

    /// The refreshed index of an unindexed workspace is cached and served as is:
    /// reused entries must carry their source, never the deferred empty string.
    #[test]
    fn if_changed_refresh_keeps_source_of_unchanged_functions() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        std::fs::write(src_dir.join("a.rs"), "pub fn stable_alpha() -> u32 { 7 }\n")
            .expect("write a.rs");
        std::fs::write(src_dir.join("b.rs"), "pub fn edited_beta() -> u32 { 1 }\n")
            .expect("write b.rs");

        let mut existing = AgentContextIndex::build(dir.path()).expect("build initial index");
        // An index carrying deferred (empty) source, as a loaded index does.
        for f in &mut existing.functions {
            f.source.clear();
        }
        existing.db_path = None;

        std::fs::write(
            src_dir.join("b.rs"),
            "pub fn edited_beta() -> u32 { 2 }\npub fn gamma() {}\n",
        )
        .expect("edit b.rs");

        let updated = AgentContextIndex::build_incremental_if_changed(dir.path(), &existing)
            .expect("incremental probe")
            .expect("the edit must produce a refreshed index");
        let alpha = updated
            .functions
            .iter()
            .find(|f| f.function_name == "stable_alpha")
            .expect("unchanged function is still indexed");
        assert!(
            alpha.source.contains("stable_alpha"),
            "unchanged function lost its source: {:?}",
            alpha.source
        );
        assert!(updated.functions.iter().all(|f| !f.source.is_empty()));
    }
}

#[cfg(test)]
mod unchanged_freshness_tests {
    use super::*;

    const GIT_DISCOVERY_VARS: &[&str] = &[
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
    ];

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut cmd = std::process::Command::new("git");
        for var in GIT_DISCOVERY_VARS {
            cmd.env_remove(var);
        }
        let out = cmd.arg("-C").arg(dir).args(args).output().expect("run git");
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// Indexes a one-file repo at HEAD1, edits the file and re-indexes it, then
    /// moves HEAD to HEAD2 with an empty commit: the tree content is unchanged.
    fn index_then_move_head(dir: &Path) -> AgentContextIndex {
        let src_dir = dir.join("src");
        std::fs::create_dir_all(&src_dir).expect("create src dir");
        std::fs::write(src_dir.join("lib.rs"), "pub fn stable_fn() -> u32 { 7 }\n")
            .expect("write lib.rs");
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.name", "t"]);
        git(dir, &["config", "user.email", "t@example.invalid"]);
        git(dir, &["config", "commit.gpgsign", "false"]);
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", "one"]);
        let idx0 = AgentContextIndex::build(dir).expect("build initial index");
        std::fs::write(src_dir.join("lib.rs"), "pub fn stable_fn() -> u32 { 8 }\n")
            .expect("edit lib.rs");
        let idx1 = AgentContextIndex::build_incremental(dir, &idx0).expect("query after edit");
        git(dir, &["commit", "-q", "--allow-empty", "-m", "two"]);
        idx1
    }

    fn assert_index_reported_current(before: &AgentContextIndex, after: &AgentContextIndex, head: &str) {
        let fresh = after.manifest.freshness();
        assert!(!fresh.stale, "index matches the tree but reports stale: {fresh:?}");
        assert_eq!(fresh.current_head.as_deref(), Some(head));
        assert_eq!(fresh.head_sha.as_deref(), Some(head));
        assert_eq!(
            after.manifest.built_at, before.manifest.built_at,
            "built_at must keep the time the index was built"
        );
    }

    #[test]
    fn unchanged_walk_reports_moved_head_as_current() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let idx1 = index_then_move_head(dir.path());
        let head2 = git(dir.path(), &["rev-parse", "HEAD"]);
        let idx2 =
            AgentContextIndex::build_incremental(dir.path(), &idx1).expect("query after HEAD moved");
        assert_index_reported_current(&idx1, &idx2, &head2);
    }

    #[test]
    fn owned_unchanged_walk_reports_moved_head_as_current() {
        let dir = tempfile::tempdir().expect("create tempdir");
        let idx1 = index_then_move_head(dir.path());
        let head2 = git(dir.path(), &["rev-parse", "HEAD"]);
        let idx2 = AgentContextIndex::build_incremental_owned_with_max_files(
            dir.path(),
            idx1.clone(),
            0,
        )
        .expect("owned query after HEAD moved");
        assert_index_reported_current(&idx1, &idx2, &head2);
    }
}
