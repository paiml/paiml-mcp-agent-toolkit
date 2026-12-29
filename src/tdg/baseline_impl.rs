impl TdgBaseline {
    /// Create empty baseline
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(git_context: Option<GitContext>) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            name: None,
            created_at: Timestamp::now(),
            git_context,
            files: BTreeMap::new(),
            summary: BaselineSummary {
                total_files: 0,
                avg_score: 0.0,
                grade_distribution: BTreeMap::new(),
                languages: BTreeMap::new(),
            },
        }
    }

    /// Add file entry to baseline
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn add_entry(&mut self, path: PathBuf, entry: BaselineEntry) {
        self.files.insert(path, entry);
        self.recompute_summary();
    }

    /// Recompute summary statistics
    fn recompute_summary(&mut self) {
        self.summary.total_files = self.files.len();

        if self.files.is_empty() {
            self.summary.avg_score = 0.0;
            return;
        }

        // Calculate average score
        let total: f32 = self.files.values().map(|e| e.score.total).sum();
        self.summary.avg_score = total / self.files.len() as f32;

        // Calculate grade distribution
        self.summary.grade_distribution.clear();
        for entry in self.files.values() {
            *self
                .summary
                .grade_distribution
                .entry(entry.score.grade)
                .or_insert(0) += 1;
        }

        // Calculate language distribution
        self.summary.languages.clear();
        for entry in self.files.values() {
            let lang = format!("{:?}", entry.score.language);
            *self.summary.languages.entry(lang).or_insert(0) += 1;
        }
    }

    /// Compare this baseline with another
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn compare(&self, other: &TdgBaseline) -> BaselineComparison {
        let mut improved = Vec::new();
        let mut regressed = Vec::new();
        let mut unchanged = Vec::new();
        let mut added = Vec::new();
        let mut rescored = Vec::new();

        // Check files in current baseline
        for (path, new_entry) in &other.files {
            if let Some(old_entry) = self.files.get(path) {
                let delta = new_entry.score.total - old_entry.score.total;

                if delta.abs() < 0.01 {
                    // Unchanged (within floating point tolerance)
                    unchanged.push(path.clone());
                    continue;
                }
                let comparison = FileComparison {
                    path: path.clone(),
                    old_score: old_entry.score.clone(),
                    new_score: new_entry.score.clone(),
                    delta,
                    grade_change: (old_entry.score.grade, new_entry.score.grade),
                };
                if new_entry.content_hash == old_entry.content_hash {
                    // Same bytes, different score: the scorer moved (#1162).
                    rescored.push(comparison);
                } else if delta > 0.0 {
                    improved.push(comparison);
                } else {
                    regressed.push(comparison);
                }
            } else {
                // File added
                added.push(path.clone());
            }
        }

        // Check for removed files
        let removed = self
            .files
            .keys()
            .filter(|path| !other.files.contains_key(*path))
            .cloned()
            .collect();

        // Sort by delta magnitude
        improved.sort_by(|a, b| b.delta.total_cmp(&a.delta));
        regressed.sort_by(|a, b| a.delta.total_cmp(&b.delta));

        BaselineComparison {
            improved,
            regressed,
            unchanged,
            added,
            removed,
            rescored,
        }
    }

    /// Save baseline to JSON file
    ///
    /// Writes to a process-unique scratch file in the same directory, then
    /// renames into place so concurrent readers never observe a partial file.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let json = serde_json::to_string_pretty(self)?;
        let tmp_path = crate::utils::scratch::scratch_path(path);
        crate::utils::scratch::sweep_stale_scratch(path, std::time::Duration::from_secs(3600));
        std::fs::write(&tmp_path, json)?;
        if let Err(e) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e.into());
        }
        Ok(())
    }

    /// Load baseline from JSON file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read the baseline {}", path.display()))?;
        serde_json::from_str(&json)
            .with_context(|| format!("{} is not a baseline", path.display()))
    }

    /// This baseline with the keys that the same files have in `current`, measured under `roots`.
    ///
    /// Keys are paths as they were typed: `./src/lib.rs` for `--path .` and `/repo/src/lib.rs`
    /// for `--path /repo`. A comparison of the two matched no file, and so it found that nothing
    /// had got worse. When there is nothing to compare, that is an error.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn aligned_with(mut self, current: &TdgBaseline, roots: &[PathBuf]) -> Result<Self> {
        if self.files.is_empty() {
            return Ok(self);
        }
        let real = |path: PathBuf| path.canonicalize().ok();
        let keys = current.files.keys();
        let keys: BTreeMap<_, _> = keys
            .filter_map(|key| Some((real(key.clone())?, key)))
            .collect();
        let mut comparable = false;
        let mut old_places = Vec::new();
        for (path, entry) in std::mem::take(&mut self.files) {
            if current.files.contains_key(&path) {
                comparable = true;
                self.files.insert(path, entry);
                continue;
            }
            let places = roots.iter().map(|root| root.join(&path));
            let places: Vec<_> = std::iter::once(path.clone())
                .chain(places)
                .filter_map(real)
                .collect();
            let key = places.iter().find_map(|place| keys.get(place));
            comparable |= key.is_some();
            old_places.extend(places);
            let key = key.map_or(path, |key| key.to_path_buf());
            self.files.insert(key, entry);
        }
        // A folder in which every file is new has none of the old ones, but it is in the same
        // project. The files of another project tell nothing about these.
        let is_inside = || {
            let folder = common_folder(&old_places);
            folder.is_some_and(|folder| keys.keys().any(|file| file.starts_with(&folder)))
        };
        if current.files.is_empty() || !(comparable || is_inside()) {
            let roots: Vec<_> = roots.iter().map(|root| root.display().to_string()).collect();
            return Err(crate::cli_exit::analysis_error(anyhow::anyhow!(
                "nothing was compared: {} file(s) under {}, and none of the {} file(s) of the \
                 baseline is there",
                current.files.len(),
                roots.join(", "),
                self.files.len()
            )));
        }
        Ok(self)
    }
}

/// The deepest folder that holds all of the files.
fn common_folder(files: &[PathBuf]) -> Option<PathBuf> {
    let mut folder = files.first()?.parent()?;
    while !files.iter().all(|file| file.starts_with(folder)) {
        folder = folder.parent()?;
    }
    Some(folder.to_path_buf())
}
