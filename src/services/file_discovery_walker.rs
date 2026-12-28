// File discovery walker: discover_files() and create_walk_builder() methods
// Included by file_discovery.rs - no `use` imports or `#!` inner attributes allowed

impl ProjectFileDiscovery {
    /// Discover all analyzable files in the project
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn discover_files(&self) -> Result<Vec<PathBuf>> {
        self.walk(ExtensionPolicy::AnalyzableOnly)
    }

    /// Discover every file the project's ignore policy admits, WITHOUT the
    /// source-extension whitelist [`discover_files`](Self::discover_files)
    /// applies.
    ///
    /// This exists so that an analyzer whose file types are not in that
    /// whitelist — `.cu`, `.ptx`, `.wgsl`, `.wasm`, `.wat`, `.md` — does not
    /// have to hand-roll its own walk to see them. Four did, and all four
    /// walked straight into this repository's gitignored `.claude/worktrees/`:
    /// 48 checkouts of the project inside the project. `pmat cuda-tdg .`
    /// reported **205,607 files** and graded the tree C, `validate-docs`
    /// scanned **30,897** Markdown files, and `analyze assembly-script` found
    /// 48 copies of one file. The ignore policy — .gitignore, .ignore,
    /// .pmatignore, hidden entries, build artifacts — belongs in one place; the
    /// extension policy belongs to the caller.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn discover_all_files(&self) -> Result<Vec<PathBuf>> {
        self.walk(ExtensionPolicy::AnyExtension)
    }

    fn walk(&self, extensions: ExtensionPolicy) -> Result<Vec<PathBuf>> {
        let start = std::time::Instant::now();
        debug!("Starting file discovery at: {}", self.root.display());

        let mut builder = self.create_walk_builder()?;

        // Apply custom ignore patterns using process-specific ignore file
        if !self.config.custom_ignore_patterns.is_empty() {
            let temp_ignore_file =
                std::env::temp_dir().join(format!("paiml_ignore_{}", std::process::id()));
            if let Ok(mut file) = std::fs::File::create(&temp_ignore_file) {
                use std::io::Write;
                for pattern in &self.config.custom_ignore_patterns {
                    let _ = writeln!(file, "{pattern}");
                }
                let _ = file.flush();
                builder.add_ignore(&temp_ignore_file);
                // Process-specific ignore file is automatically cleaned on exit
            }
        }

        // Apply additional ignore patterns using process-specific ignore file
        if !ADDITIONAL_IGNORE_PATTERNS.is_empty() {
            let temp_ignore_file2 = std::env::temp_dir()
                .join(format!("paiml_additional_ignore_{}", std::process::id()));
            if let Ok(mut file) = std::fs::File::create(&temp_ignore_file2) {
                use std::io::Write;
                for pattern in ADDITIONAL_IGNORE_PATTERNS.iter() {
                    let _ = writeln!(file, "{pattern}");
                }
                let _ = file.flush();
                builder.add_ignore(&temp_ignore_file2);
                // Process-specific ignore file is automatically cleaned on exit
            }
        }

        let walker = builder.build_parallel();

        // Use parallel walker for performance
        let (tx, rx) = std::sync::mpsc::channel();
        let filter_external = self.config.filter_external_repos;

        walker.run(|| {
            let tx = tx.clone();
            let classifier = self.classifier.clone();

            Box::new(move |result| {
                if let Ok(entry) = result {
                    if Self::should_include_entry(&entry, filter_external, &classifier, extensions)
                    {
                        let _ = tx.send(entry.into_path());
                    }
                }

                WalkState::Continue
            })
        });

        drop(tx); // Close sender

        // Sorted before the limit: the threads of the walk find the files in a new order each run.
        let mut files: Vec<PathBuf> = rx.into_iter().collect();
        files.sort_unstable();
        self.keep_the_first(&mut files);

        let elapsed = start.elapsed();
        debug!(
            "File discovery completed in {:?}. Found {} files",
            elapsed,
            files.len()
        );

        Ok(files)
    }

    /// Applies `max_files`, and says so: a verdict on a part of the project must not look whole.
    fn keep_the_first(&self, files: &mut Vec<PathBuf>) {
        let found = files.len();
        files.truncate(self.config.max_files.unwrap_or(found));
        if files.len() < found {
            eprintln!(
                "warning: read the first {} of {found} files under {}",
                files.len(),
                self.root.display()
            );
        }
    }

    /// Create the `WalkBuilder` with appropriate configuration
    fn create_walk_builder(&self) -> Result<WalkBuilder> {
        let mut builder = WalkBuilder::new(&self.root);

        // Configure ripgrep-style filtering
        builder
            .standard_filters(true) // Enables .gitignore, .ignore, etc.
            .hidden(!self.config.follow_links) // Skip hidden files unless following links
            .parents(true) // Check parent directories for ignore files
            .ignore(self.config.respect_gitignore)
            .git_ignore(self.config.respect_gitignore)
            .git_global(self.config.respect_gitignore)
            .git_exclude(self.config.respect_gitignore)
            // Honour a .gitignore even when the walked tree is not itself a
            // checkout. `ignore` defaults to require_git(true), which makes the
            // single most important rule in this walk conditional on whether a
            // `.git` happens to sit above the path — an unexported source tree
            // or a `git worktree` child would silently have its ignore file
            // disregarded. A directory is ignored because it is not part of the
            // project, and that does not depend on the presence of `.git`.
            .require_git(false)
            .follow_links(self.config.follow_links)
            .max_depth(self.config.max_depth)
            // UX Fix: Support both .pmatignore (users expect this) AND .paimlignore (legacy)
            .add_custom_ignore_filename(".pmatignore")
            .add_custom_ignore_filename(".paimlignore");

        // Add build artifact filters
        builder.filter_entry(|entry| !Self::is_build_artifact(entry.path()));

        Ok(builder)
    }
}
