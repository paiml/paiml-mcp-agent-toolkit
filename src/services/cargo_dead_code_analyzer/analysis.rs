// Core analysis methods for CargoDeadCodeAnalyzer
// Included from cargo_dead_code_analyzer.rs - shares parent module scope

impl CargoDeadCodeAnalyzer {
    /// Perform accurate dead code analysis using cargo with O(1) caching
    ///
    /// Uses a four-layer detection strategy:
    /// 1. SUPPRESSION_SCAN: Detect  attributes (explicit admissions)
    /// 2. COMPILER_LINT: Run cargo check with -W dead_code
    /// 3. REFERENCE_GRAPH: (future) Build call graph for unreachable code
    /// 4. HEURISTICS: (future) Pattern-based detection
    ///
    /// # Timeout
    ///
    /// The budget (`with_timeout`, default 90s) is enforced by *killing the
    /// cargo child process*, not by a timer around the future. It used to be a
    /// `tokio::time::timeout` wrapped around this whole block while the work
    /// inside was a blocking `std::process::Command::output()`: a blocking call
    /// never yields, so the timer could not fire and neither this 90s bound nor
    /// the CLI's `--timeout` ever elapsed. `--timeout 1` ran to completion in
    /// 20.2s and exited 0.
    ///
    /// The deadline is checked at each stage boundary and, crucially, *inside*
    /// `run_cargo_check`, which owns the child and can kill it. One timer, at
    /// the only place that can actually stop the work.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn analyze(&self) -> Result<AccurateDeadCodeReport> {
        // Try cache first for O(1) performance
        if let Some(cached) = self.try_load_cache() {
            return Ok(cached);
        }

        let deadline = std::time::Instant::now() + self.timeout;

        let (dead_items, scan) = self.find_dead_items(deadline).await?;
        let files_with_dead_code = self.group_by_file(dead_items);
        let mut report = self.calculate_metrics(files_with_dead_code).await?;
        // Whether Layer 2 ran travels WITH the numbers it did or did not
        // contribute to. Without it a lockfile-less crate reports the same
        // SHAPE over a suppression scan alone, and `0 dead items` reads as a
        // clean bill of health for a search that never happened.
        let scanned_fully = scan.is_full();
        report.compiler_scan = Some(scan);
        self.check_deadline(deadline)?;

        // Save to cache for next time -- but only a FULL scan. The cache key is
        // the git tree hash and an absent `Cargo.lock` is untracked, so writing
        // one does not change the hash: a cached reduced report would outlive
        // the condition that produced it and go on understating a tree that can
        // now be scanned properly. A reduced scan ran no `cargo check`, so
        // there is no expensive work to preserve.
        let written = if scanned_fully {
            self.save_cache(&report)
        } else {
            None
        };
        // The run says whether it was replayed (it was not) and what it is
        // keyed on, so a cold pass and a warm replay are never byte-identical.
        report.cache = Some(crate::models::dead_code::DeadCodeCacheReport {
            hit: false,
            tree_hash: written
                .as_ref()
                .map(|(h, _)| h.clone())
                .or_else(|| self.get_tree_hash())
                .unwrap_or_default(),
            written_at: written.map(|(_, t)| t),
            pmat_version: env!("CARGO_PKG_VERSION").to_string(),
        });
        Ok(report)
    }

    /// Stop here if the analysis budget is already spent.
    /// The compiler reads the package as one program. If it cannot, it reads the targets one by
    /// one: then every public item of a library counts as used, and an item that carries
    /// `allow(dead_code)` counts as dead.
    async fn find_dead_items(
        &self,
        deadline: std::time::Instant,
    ) -> Result<(
        Vec<(PathBuf, DeadItem)>,
        crate::models::dead_code::CompilerScanReport,
    )> {
        let reason = match self.judge_whole_program(deadline).await? {
            Ok(judged) => return Ok((judged.items, judged.scan)),
            Err(reason) => reason,
        };
        let mut items = self.scan_for_suppression_attributes()?;
        self.check_deadline(deadline)?;
        let mut cargo = self.run_cargo_check(deadline).await?;
        items.extend(self.parse_cargo_warnings(&cargo.json)?);
        cargo.scan.detail.push_str(&format!(
            ". The package could not be read as one program, so public items count as used: {reason}"
        ));
        Ok((items, cargo.scan))
    }

    fn check_deadline(&self, deadline: std::time::Instant) -> Result<()> {
        if std::time::Instant::now() >= deadline {
            return Err(self.timeout_error());
        }
        Ok(())
    }

    /// The one message this analyzer reports a spent budget with, so the CLI's
    /// `--timeout` and the library default read identically.
    fn timeout_error(&self) -> anyhow::Error {
        anyhow::anyhow!(
            "Dead code analysis timed out after {} seconds",
            self.timeout.as_secs()
        )
    }

    /// Layer 1: Scan for  attributes
    ///
    /// These attributes are explicit admissions that code is unused.
    /// Detecting them is fast (~10ms for large projects) and catches
    /// code that developers knowingly left as dead.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    fn scan_for_suppression_attributes(&self) -> Result<Vec<(PathBuf, DeadItem)>> {
        use regex::Regex;
        use std::fs;

        let mut suppressed_items = Vec::new();

        // Patterns for dead_code suppression
        // Matches: #[allow(dead_code)], #[allow(unused)], #![allow(dead_code)]
        let suppression_re =
            Regex::new(r#"#!?\[allow\((dead_code|unused)\)\]"#).expect("Invalid regex");

        // Pattern to extract the item name on the following line
        let item_re = Regex::new(
            r#"^\s*(?:pub\s+)?(?:async\s+)?(?:const\s+)?(?:static\s+)?(?:unsafe\s+)?(fn|struct|enum|type|trait|mod|const|static)\s+(\w+)"#
        ).expect("Invalid regex");

        // Walk through all Rust files. Use ignore::WalkBuilder (not raw walkdir)
        // so the walk respects .gitignore and skips hidden directories — matching
        // the complexity/function-index analyzers. The raw walkdir only skipped
        // `target/`, so it descended into hidden trees like `.claude/worktrees/`
        // (git-worktree copies), inflating the analyzed file count ~60x and
        // surfacing worktree duplicates as dead code.
        for entry in ignore::WalkBuilder::new(&self.project_path)
            .max_depth(Some(self.max_depth))
            .hidden(true)
            .git_ignore(true)
            .git_global(true)
            .build()
            .filter_map(std::result::Result::ok)
        {
            let path = entry.path();

            // Belt-and-suspenders: also skip target/ explicitly (covered by
            // git_ignore inside a repo, but harmless otherwise).
            if path.starts_with(self.project_path.join("target")) {
                continue;
            }

            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }

            // Honour the include_tests/examples/benches flags. This layer used
            // to walk EVERY .rs file regardless — only `run_cargo_check`
            // consulted them — so `analyze dead-code` reported `tests/it.rs` by
            // default on a crate never analysed before, and `--include-tests`
            // could not add anything because nothing had been excluded.
            if self.is_excluded_source(path) {
                continue;
            }

            // Read file content
            let content = match fs::read_to_string(path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            let lines: Vec<&str> = content.lines().collect();

            // Scan for suppression attributes
            self.scan_file_for_suppressions(
                path,
                &lines,
                &suppression_re,
                &item_re,
                &mut suppressed_items,
            );
        }

        tracing::debug!(
            "Layer 1 (suppression scan): found {} items with ",
            suppressed_items.len()
        );

        Ok(suppressed_items)
    }

    /// Is this source file outside the scope the analyzer was configured with?
    ///
    /// Mirrors what `--include-tests` promises: with the flag absent, the test
    /// tree contributes nothing to the report. `examples/` and `benches/` are
    /// NOT excluded by default — this comment used to claim an
    /// `--include-examples` / `--include-benches` pair that does not exist on
    /// any surface, so those arms could only ever fire, and the two trees fell
    /// out of the report entirely.
    fn is_excluded_source(&self, path: &Path) -> bool {
        let relative = path.strip_prefix(&self.project_path).unwrap_or(path);
        let under = |dir: &str| {
            relative
                .components()
                .any(|c| c.as_os_str().to_string_lossy() == dir)
        };

        if self.exclude_tests && (under("tests") || is_test_file_name(relative)) {
            return true;
        }
        if self.exclude_examples && under("examples") {
            return true;
        }
        if self.exclude_benches && (under("benches") || under("benchmarks")) {
            return true;
        }
        false
    }

    /// Scan a single file's lines for suppression attributes
    fn scan_file_for_suppressions(
        &self,
        path: &Path,
        lines: &[&str],
        suppression_re: &regex::Regex,
        item_re: &regex::Regex,
        suppressed_items: &mut Vec<(PathBuf, DeadItem)>,
    ) {
        let relative_path = path
            .strip_prefix(&self.project_path)
            .unwrap_or(path)
            .to_path_buf();
        for (i, line) in lines.iter().enumerate() {
            if !suppression_re.is_match(line) {
                continue;
            }
            if let Some((item_line, kind_str, name)) = first_item_after(lines, i + 1, item_re) {
                suppressed_items.push((
                    relative_path.clone(),
                    DeadItem {
                        kind: suppressed_item_kind(kind_str),
                        name: name.to_string(),
                        line: item_line + 1, // 1-indexed
                        column: 1,
                        message: format!(
                            "{kind_str} `{name}` carries an allow(dead_code) \
                             suppression (explicit dead code admission)"
                        ), only_tests: false,
                    },
                ));
            }
        }
    }

    /// Run cargo check and capture JSON output, killing the child at `deadline`.
    ///
    /// Returns what the compiler layer produced AND whether it produced it, so
    /// a run that could not compile the crate is distinguishable from a run
    /// that compiled it and found nothing.
    async fn run_cargo_check(&self, deadline: std::time::Instant) -> Result<CargoCheckOutcome> {
        // THIS is what makes "read-only" true of the lockfile, and it is taken
        // BEFORE `build_cargo_check_command` on purpose. That builder is not
        // inert: it shells out to `cargo metadata` twice (`isolated_target_dir`
        // and `named_targets`). Both pass `--no-deps` and so resolve nothing
        // today, but the guard's promise is "no cargo this analysis runs can
        // leave the lockfile changed", and a snapshot taken after some of those
        // cargos would silently narrow it to "no cargo AFTER the ones we forgot
        // about". Taken here, the snapshot precedes every cargo process the
        // analysis starts, so the promise cannot be narrowed by a future edit
        // to the builder.
        let guard = LockfileGuard::acquire(&self.cargo_root);

        // ONE exit, deliberately, and no `?` before the restore.
        //
        // `PMAT_DEAD_CODE_SKIP` used to `return Ok(...)` from here. The guard
        // was then dropped, and `Drop` can only DISCARD what `restore` returns
        // -- so on that path a failed restore became a successful, clean-looking
        // read-only run, which is the exact shape this ticket exists to remove
        // (found by quorum review, lane 1). A single exit makes that class of
        // mistake unavailable rather than merely absent: every way out of the
        // work below -- suppressed, `Ok`, a cargo failure, the deadline kill --
        // reaches the same `restore` and the same reporting rule. `Drop` is
        // left as the belt for a panic only.
        //
        // The single exit is the whole guarantee here, and it is structural
        // rather than tested: pinning it end to end would mean setting
        // `PMAT_DEAD_CODE_SKIP`, which is process-wide state in a suite
        // `ci / test` runs as ONE process -- a test that sets it failed three
        // unrelated tests beside it, measured. The rule every path routes
        // through, `cargo_outcome_or_restore_failure`, is unit-tested on all
        // four combinations, the suppressed-scan one included.
        let outcome = match self.build_cargo_check_command() {
            None => Ok(CargoCheckOutcome::suppressed_by_env()),
            Some(cmd) => self.wait_for_cargo_check(cmd, deadline).await,
        };
        let restored = guard.restore();

        // A cargo failure must not cost the tree its lockfile, and it must not
        // HIDE that the tree kept a change either.
        cargo_outcome_or_restore_failure(outcome, restored)
    }

    /// Build the `cargo check` invocation, or `None` when the scan is skipped.
    fn build_cargo_check_command(&self) -> Option<Command> {
        // PMAT_DEAD_CODE_SKIP=1 can be used to skip in specific test scenarios
        // Removed CI bypass per CB-128 spec - dead code detection must work everywhere
        if std::env::var("PMAT_DEAD_CODE_SKIP").is_ok() {
            return None;
        }

        // THE CRATE, not the directory the caller pointed at. rustc cannot
        // type-check half a crate, so a subdirectory request compiles the whole
        // crate and the findings are restricted to the subdirectory afterwards
        // (`scoped_report_path`). This used to be `self.project_path`, which
        // left cargo to walk up for the manifest by itself while every
        // target-shape decision below was still made from the subdirectory —
        // and that is how `--lib` came to be dropped for a library crate,
        // leaving `cargo check --bins` with no target to build at all.
        let mut cmd = Command::new("cargo");
        cmd.current_dir(&self.cargo_root)
            .arg("check")
            // NO `--locked`. It was added, measured and reverted (2bdc6b90c),
            // and it must not come back: cargo then REFUSES on any repo whose
            // lockfile is absent or stale, and rustc's dead-code lint goes with
            // it -- 80 dead functions became 0 on the differential corpus, and
            // seven `analyze dead-code` leaves went identical-for-empty-and-
            // large. Trading "writes a Cargo.lock" for "silently reports no
            // dead code on most libraries" is the worse deal, and it is the
            // exact absence-rendered-as-success shape that release removed.
            //
            // What keeps the tree clean instead is `LockfileGuard`, acquired in
            // `run_cargo_check` before this command is ever spawned: cargo is
            // allowed to write the lockfile, at full fidelity, and the bytes
            // are put back afterwards on every path out -- including the
            // deadline kill. A failed restore is an ERROR, not a caveat.
            //
            // Deliberately a restore rather than a delete: a `Present` snapshot
            // undoes a REWRITE (an ambient `[patch]`, a stale resolution) as
            // well as a creation, and deleting would only ever have handled the
            // second. The residual hole is a `SIGKILL` of pmat itself, which
            // reaches no destructor -- and which `--locked` closes only by not
            // scanning.
            .arg("--message-format=json")
            // A target directory only this workspace root builds into (#1305).
            // Inherited, it could be shared with a same-named crate elsewhere,
            // whose newer fingerprint makes cargo exit 0 on a crate that does
            // not compile. It sits inside the target directory cargo already
            // uses — `<root>/target` by default — and cargo writes no
            // `.gitignore` there (only `CACHEDIR.TAG`, measured on cargo 1.98),
            // so it is as ignored, or not, as `target/` already was.
            .arg("--target-dir")
            .arg(isolated_target_dir(&self.cargo_root));

        // Don't modify RUSTFLAGS — changing flags forces full recompilation
        // of all deps (including cc, which fails with extra warnings).
        // Dead code detection uses heuristic source scanning instead.
        // The compiler-level dead_code lint is only useful for catching
        // items the heuristic misses, but the cost (full recompile) is too high.

        // Wave 39 release-prep: detect target shape before passing flags.
        // Bin-only crates (no src/lib.rs and no `[lib]` section) fail
        // `cargo check --lib` with "no library targets found". Match the
        // cargo metadata: --lib only when a lib exists; otherwise --bins.
        // Asked of the CRATE. Asked of the requested path it answered "no
        // library" for every subdirectory of every crate on earth, because a
        // subdirectory holds neither a Cargo.toml nor a src/lib.rs.
        let has_lib = project_has_library(&self.cargo_root);

        // The cargo target set MUST be the same scope `is_excluded_source`
        // walks, or the report's numerator and denominator describe different
        // file sets. `examples/` and `benches/` are in scope by default (see
        // `CargoDeadCodeAnalyzer::new`) and were entering the totals walk, but
        // this builder only ever asked cargo for `--lib`/`--bins`: rustc never
        // compiled them, so their unused items could not be reported and a
        // crate whose only dead code lived in `examples/` read `0 dead lines`
        // over `3 files analyzed`. `--include-tests` had the mirror-image bug —
        // it dropped `--bins` and never added `--tests`, so turning it on
        // narrowed the compile instead of widening it.
        if has_lib {
            cmd.arg("--lib");
        }
        cmd.arg("--bins");
        if !self.exclude_tests {
            cmd.arg("--tests");
        }
        // Named targets, not the blanket `--examples`/`--benches`: a library
        // carries IMPLICIT test and bench targets, so `--benches` compiles the
        // lib a second time with `cfg(test)` on and drags every `#[cfg(test)]`
        // item into the report even when `--include-tests` is off. Selecting
        // each real target by name keeps the compile scope equal to the walk
        // scope in both directions.
        if !self.exclude_examples {
            for name in named_targets(&self.cargo_root, "example") {
                cmd.arg("--example").arg(name);
            }
        }
        if !self.exclude_benches {
            for name in named_targets(&self.cargo_root, "bench") {
                cmd.arg("--bench").arg(name);
            }
        }

        Some(cmd)
    }

    /// Run `cargo check` to completion, or kill it when `deadline` passes.
    ///
    /// This is the whole of `--timeout`. It was `cmd.output()` — a BLOCKING
    /// call sitting inside an `async` block — so the two `tokio::time::timeout`
    /// wrappers around it (the analyzer's hardcoded 90s and the CLI's
    /// `--timeout`) were both timers on a future that never yields. Neither
    /// could fire, and neither could have stopped `cargo` if it had: dropping a
    /// `std::process::Child` does not kill the process.
    ///
    /// So the child is spawned rather than waited on, the deadline is polled
    /// between `try_wait`s at a real `.await` point, and the child is KILLED
    /// when the budget is spent. What it started may live on for a while: a
    /// build script, or the real `cargo` when the one on the PATH is a wrapper
    /// script. The command returns at the deadline all the same.
    ///
    /// stdout and stderr are drained by threads because `cargo check
    /// --message-format=json` writes far more than a pipe buffer holds, and a
    /// full pipe would block the child forever while we poll it.
    async fn wait_for_cargo_check(
        &self,
        mut cmd: Command,
        deadline: std::time::Instant,
    ) -> Result<CargoCheckOutcome> {
        cmd.current_dir(&self.cargo_root);
        let output = self.output_before(cmd, deadline).await?;
        let (stdout, stderr) = (output.stdout, output.stderr);

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&stderr);
            // The one failure that is NOT an error: cargo refusing to write the
            // lockfile we told it it may not write. Analysing less is the
            // correct outcome there -- but only if it is said out loud.
            if let Some(refusal) = lockfile_refusal_line(&stderr) {
                return Ok(CargoCheckOutcome::lockfile_refused(
                    &self.cargo_root,
                    &refusal,
                ));
            }
            return Err(anyhow::anyhow!("Cargo check failed: {stderr}"));
        }

        // Cargo outputs JSON messages to stdout
        Ok(CargoCheckOutcome::completed(
            String::from_utf8_lossy(&stdout).to_string(),
        ))
    }

    /// Run a command to its end, or stop it at the deadline.
    pub(super) async fn output_before(
        &self,
        mut cmd: Command,
        deadline: std::time::Instant,
    ) -> Result<std::process::Output> {
        use std::io::Read;
        use std::process::Stdio;

        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Failed to run the compiler")?;

        let mut stdout_pipe = child.stdout.take().expect("stdout was piped");
        let mut stderr_pipe = child.stderr.take().expect("stderr was piped");
        let stdout_reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout_pipe.read_to_end(&mut buf);
            buf
        });
        let stderr_reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr_pipe.read_to_end(&mut buf);
            buf
        });

        let status = loop {
            match child.try_wait().context("Failed to run the compiler")? {
                Some(status) => break status,
                None => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        // Not joined: a surviving grandchild holds the pipes
                        // open, and the drain threads end only when it does.
                        return Err(self.timeout_error());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
            }
        };

        let stdout = stdout_reader.join().unwrap_or_default();
        let stderr = stderr_reader.join().unwrap_or_default();
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }
}

/// What `run_cargo_check` returns, given how cargo went AND how the restore went.
///
/// Pure, and separate from the cargo run, because the interesting cases are the
/// ones that need both halves to go wrong at once and a test would otherwise
/// have to manufacture a failing cargo and an unwritable directory together.
///
/// A failed restore OUTRANKS a cargo failure. The tree having kept a change the
/// analysis could not undo is the more serious fact and the more surprising
/// one: cargo failing is visible the next time the user builds, while a
/// silently rewritten `Cargo.lock` is exactly the thing that shipped in
/// v3.41.0. The cargo error is carried along rather than discarded.
pub(crate) fn cargo_outcome_or_restore_failure(
    outcome: Result<CargoCheckOutcome>,
    restored: LockfileRestore,
) -> Result<CargoCheckOutcome> {
    let LockfileRestore::Failed(detail) = restored else {
        return outcome;
    };
    Err(match outcome {
        Ok(_) => anyhow::anyhow!(
            "dead-code analysis modified the analysed project and could not undo it: {detail}"
        ),
        Err(cargo) => anyhow::anyhow!(
            "dead-code analysis modified the analysed project and could not undo it: {detail} \
             (the cargo run also failed: {cargo})"
        ),
    })
}

/// A `cargo check` whose stdout may or may not have been produced, carried
/// together with the record of which of those two it was.
///
/// The two used to be one `String`: an empty-but-successful JSON stream and a
/// stream that was never produced are byte-identical downstream, so every
/// caller of `parse_cargo_warnings` saw "no compiler findings" for both.
pub(crate) struct CargoCheckOutcome {
    /// `cargo check --message-format=json` stdout, or a synthetic
    /// build-finished record when the compiler layer did not run.
    pub json: String,
    /// Whether that stdout came from a real compile.
    pub scan: crate::models::dead_code::CompilerScanReport,
}

/// What `parse_cargo_warnings` is handed when no compile happened: a
/// well-formed, EMPTY message stream. It carries no findings by construction,
/// which is why the outcome beside it has to say so.
const NO_CARGO_MESSAGES: &str = r#"{"reason":"build-finished","success":true}"#;

impl CargoCheckOutcome {
    /// `cargo check` ran to completion.
    fn completed(json: String) -> Self {
        Self {
            json,
            scan: crate::models::dead_code::CompilerScanReport::full(),
        }
    }

    /// `PMAT_DEAD_CODE_SKIP` suppressed the compiler layer.
    fn suppressed_by_env() -> Self {
        Self {
            json: NO_CARGO_MESSAGES.to_string(),
            scan: crate::models::dead_code::CompilerScanReport::reduced(
                crate::models::dead_code::COMPILER_SCAN_REASON_ENV_SKIP,
                "PMAT_DEAD_CODE_SKIP is set, so cargo check did not run and \
rustc's dead-code lint contributed nothing; only explicit allow(dead_code) \
admissions could be found"
                    .to_string(),
            ),
        }
    }

    /// `cargo check --locked` refused rather than write the analysed repo's
    /// lockfile.
    fn lockfile_refused(cargo_root: &std::path::Path, refusal: &str) -> Self {
        Self {
            json: NO_CARGO_MESSAGES.to_string(),
            scan: crate::models::dead_code::CompilerScanReport::reduced(
                crate::models::dead_code::COMPILER_SCAN_REASON_LOCKFILE,
                format!(
                    "rustc's dead-code lint did NOT run: compiling {} would have \
created or updated its Cargo.lock, and pmat will not write into a repository it \
was asked to measure. Only explicit allow(dead_code) admissions were searched \
for, so a low count here is not evidence of little dead code. Run `cargo \
generate-lockfile` in that crate (a decision only the project can make) and \
re-run for a full scan. cargo said: {}",
                    cargo_root.display(),
                    refusal.trim()
                ),
            ),
        }
    }
}

/// The line from a failed `cargo check --locked` that says cargo refused to
/// touch the lockfile, or `None` when the failure was something else.
///
/// Matched on `--locked was passed`, which is the substring common to every
/// wording cargo has used for this ("cannot create the lock file ... because
/// --locked was passed to prevent this", "cannot update the lock file ...",
/// and the older "the lock file ... needs to be updated but --locked was
/// passed to prevent this"). A genuine compile error is still an error: only
/// cargo's own refusal is downgraded to a disclosed reduction.
pub(crate) fn lockfile_refusal_line(stderr: &str) -> Option<String> {
    stderr
        .lines()
        .find(|line| line.contains("--locked was passed"))
        .map(str::to_string)
}

/// The `DeadCodeKind` behind a suppression attribute, from the keyword the item
/// is declared with.
///
/// The keywords are exactly the alternation the item regex captures, so the
/// `Other` arm is unreachable from that call site and is there to keep an
/// unknown keyword identifiable instead of collapsing it into a wrong category.
fn suppressed_item_kind(kind_str: &str) -> DeadCodeKind {
    match kind_str {
        "fn" => DeadCodeKind::Function,
        "struct" => DeadCodeKind::Struct,
        "enum" => DeadCodeKind::Enum,
        "type" => DeadCodeKind::TypeAlias,
        "trait" => DeadCodeKind::Trait,
        "mod" => DeadCodeKind::Module,
        "const" => DeadCodeKind::Constant,
        "static" => DeadCodeKind::Static,
        other => DeadCodeKind::Other(other.to_string()),
    }
}

/// Is this file name a test module by convention (`tests.rs`, `foo_test.rs`,
/// `foo_tests.rs`, `test_foo.rs`)?
///
/// The repo's own `src/services/cargo_dead_code_analyzer/tests.rs` headed the
/// dead-code list with `--include-tests` absent, which is what the flag exists
/// to prevent.
fn is_test_file_name(path: &std::path::Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    stem == "tests"
        || stem == "test"
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem.starts_with("test_")
}

/// Return `true` when the project at `project_path` has a library target.
///
/// A library is present when *either* the conventional `src/lib.rs` file
/// exists *or* `Cargo.toml` declares an explicit `[lib]` table. The check is
/// cheap (one stat + one read) and runs once per analysis.
///
/// `pub(crate)` because the multi-language engine — the one that answers when
/// there is no cargo — asks the same question to decide whether a crate's `pub`
/// items are its public API. Two copies of "is this a library" would be two
/// answers, and the two engines disagreeing about what a crate IS is how a
/// library's whole public API came to be reported dead on one of them.
//
// Wave 39 release-prep: contract added — output is bool determined by a
// stat + a substring check on Cargo.toml. Deterministic.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn project_has_library(project_path: &std::path::Path) -> bool {
    if project_path.join("src/lib.rs").exists() {
        return true;
    }
    let cargo_toml = project_path.join("Cargo.toml");
    if let Ok(content) = std::fs::read_to_string(&cargo_toml) {
        // Look for an explicit `[lib]` section (with optional whitespace).
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("[lib]") || trimmed.starts_with("[lib.") {
                return true;
            }
        }
    }
    false
}

/// The first item declaration at or after `start`, skipping attribute and
/// blank lines: (0-indexed line, kind, name). `None` when the next
/// non-attribute line is not an item.
fn first_item_after<'a>(
    lines: &[&'a str],
    start: usize,
    item_re: &regex::Regex,
) -> Option<(usize, &'a str, &'a str)> {
    let mut item_line = start;
    while item_line < lines.len() {
        let next = lines[item_line].trim();
        if next.starts_with("#[") || next.starts_with("#![") || next.is_empty() {
            item_line += 1;
            continue;
        }
        let caps = item_re.captures(lines[item_line])?;
        let kind = caps.get(1).map_or("unknown", |m| m.as_str());
        let name = caps.get(2).map_or("unknown", |m| m.as_str());
        return Some((item_line, kind, name));
    }
    None
}

/// Cargo targets of `kind` ("example" / "bench") belonging to the package at
/// `project_path`, excluding any that need features this check does not enable.
///
/// Named targets rather than the blanket `--examples`/`--benches` flags,
/// because a library carries IMPLICIT test and bench targets: `--benches`
/// compiles the lib a second time with `cfg(test)` on and drags every
/// `#[cfg(test)]` item into the report even when `--include-tests` is off.
///
/// Targets with `required-features` are skipped: naming one whose features are
/// off is a hard cargo error ("target `x` requires the features: `demo`"),
/// which would abort the whole analysis. Returned sorted so the argument list —
/// and therefore the cargo invocation — is deterministic.
fn named_targets(project_path: &std::path::Path, kind: &str) -> Vec<String> {
    let Ok(output) = Command::new("cargo")
        .current_dir(project_path)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let Ok(meta) = serde_json::from_slice::<Value>(&output.stdout) else {
        return Vec::new();
    };
    let manifest = project_path.join("Cargo.toml");
    let mut names: Vec<String> = meta["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|package| {
            package["manifest_path"].as_str().map(std::path::Path::new) == Some(manifest.as_path())
        })
        .flat_map(|package| package["targets"].as_array().into_iter().flatten())
        .filter(|target| is_plain_target_of_kind(target, kind))
        .filter_map(|target| target["name"].as_str().map(str::to_string))
        .collect();
    names.sort();
    names
}

/// A target of `kind` that needs no feature to build — the only kind a plain
/// `cargo check` compiles.
fn is_plain_target_of_kind(target: &Value, kind: &str) -> bool {
    let is_kind = target["kind"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|k| k.as_str() == Some(kind));
    let needs_features = target["required-features"]
        .as_array()
        .is_some_and(|f| !f.is_empty());
    is_kind && !needs_features
}

#[cfg(test)]
mod project_has_library_tests {
    use super::project_has_library;

    #[test]
    fn test_detects_src_lib_rs() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("src")).unwrap();
        std::fs::write(tmp.path().join("src/lib.rs"), "pub fn x() {}").unwrap();
        assert!(project_has_library(tmp.path()));
    }

    #[test]
    fn test_detects_explicit_lib_section() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\n[lib]\nname = \"x\"\npath = \"src/x.rs\"\n",
        )
        .unwrap();
        assert!(project_has_library(tmp.path()));
    }

    #[test]
    fn test_bin_only_returns_false() {
        // PIN: bin-only crate with no src/lib.rs and no [lib] section → false.
        // This is the bug-#4 case from release-prep bug hunt.
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[package]\nname = \"bin-only\"\nversion = \"0.1.0\"\n[[bin]]\nname = \"bin-only\"\npath = \"src/main.rs\"\n",
        )
        .unwrap();
        std::fs::create_dir(tmp.path().join("src")).unwrap();
        std::fs::write(tmp.path().join("src/main.rs"), "fn main() {}").unwrap();
        assert!(!project_has_library(tmp.path()));
    }

    #[test]
    fn test_no_cargo_toml_returns_false() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!project_has_library(tmp.path()));
    }

    #[test]
    fn test_lib_section_with_dotted_target_detected() {
        // PIN: `[lib.something]` (dotted form) is also recognized as a lib section.
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\n[lib.foo]\n",
        )
        .unwrap();
        assert!(project_has_library(tmp.path()));
    }
}

/// `--include-tests` used to be inert: Layer 1 walked every `.rs` file in the
/// project whatever the flag said, so a brand-new crate reported `tests/it.rs`
/// with the flag absent and the flag could add nothing.
#[cfg(test)]
mod include_tests_flag_tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        // Non-hidden prefix: the walk skips hidden directories, and tempfile's
        // default prefix is `.tmp`.
        let tmp = tempfile::Builder::new()
            .prefix("dcx")
            .tempdir()
            .expect("tempdir");
        let root = tmp.path();
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::create_dir_all(root.join("tests")).expect("mkdir tests");
        std::fs::create_dir_all(root.join("examples")).expect("mkdir examples");
        std::fs::create_dir_all(root.join("benches")).expect("mkdir benches");
        let body = |name: &str| format!("#[allow(dead_code)]\nfn {name}() {{}}\n");
        std::fs::write(root.join("src/lib.rs"), body("in_lib")).expect("write lib");
        std::fs::write(root.join("src/helpers_tests.rs"), body("in_src_tests")).expect("write");
        std::fs::write(root.join("tests/it.rs"), body("in_it")).expect("write it");
        std::fs::write(root.join("examples/demo.rs"), body("in_demo")).expect("write demo");
        std::fs::write(root.join("benches/bench.rs"), body("in_bench")).expect("write bench");
        tmp
    }

    fn names(items: &[(PathBuf, DeadItem)]) -> Vec<String> {
        let mut v: Vec<String> = items.iter().map(|(_, i)| i.name.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn test_suppression_scan_excludes_tests_by_default() {
        let tmp = fixture();
        let analyzer = CargoDeadCodeAnalyzer::new(tmp.path());
        let found = names(&analyzer.scan_for_suppression_attributes().expect("scan"));
        // `--include-tests` gates the test tree and nothing else. This used to
        // demand `["in_lib"]`, which pinned the defect: examples and benches
        // have no flag of their own, so excluding them by default removed them
        // from every possible invocation.
        assert_eq!(
            found,
            vec![
                "in_bench".to_string(),
                "in_demo".to_string(),
                "in_lib".to_string()
            ],
            "only the test tree is out of scope without --include-tests"
        );
    }

    #[test]
    fn test_include_tests_adds_the_test_trees() {
        let tmp = fixture();
        let analyzer = CargoDeadCodeAnalyzer::new(tmp.path()).include_tests();
        let found = names(&analyzer.scan_for_suppression_attributes().expect("scan"));
        assert!(found.contains(&"in_it".to_string()), "{found:?}");
        assert!(found.contains(&"in_src_tests".to_string()), "{found:?}");
        assert!(found.contains(&"in_lib".to_string()), "{found:?}");
        // Examples and benches are in scope with or without the flag; the flag
        // adds the test tree on top of them rather than swapping one for another.
        assert!(found.contains(&"in_demo".to_string()), "{found:?}");
        assert!(found.contains(&"in_bench".to_string()), "{found:?}");
    }

    /// 3.30.0 reported `src/lib.rs` alone on a crate whose `examples/`,
    /// `benches/` and `tests/` trees held identical suppressed items, and no
    /// flag put the first two back — not `--include-tests`, not `-u`, and not
    /// `--include 'examples/**'`, which came back EMPTY because the glob ran
    /// over a set the tree had already been cut from. Constructing the
    /// analyzer with no builder at all is the case that regressed.
    #[test]
    fn test_examples_and_benches_are_in_scope_without_any_flag() {
        let tmp = fixture();
        let analyzer = CargoDeadCodeAnalyzer::new(tmp.path());
        let found = names(&analyzer.scan_for_suppression_attributes().expect("scan"));
        assert!(found.contains(&"in_demo".to_string()), "{found:?}");
        assert!(found.contains(&"in_bench".to_string()), "{found:?}");
        // The test tree is still gated on --include-tests.
        assert!(!found.contains(&"in_it".to_string()), "{found:?}");
    }

    #[test]
    fn test_is_test_file_name_conventions() {
        for name in ["tests.rs", "foo_tests.rs", "foo_test.rs", "test_foo.rs"] {
            assert!(is_test_file_name(Path::new(name)), "{name}");
        }
        for name in ["lib.rs", "attestation.rs", "contest.rs"] {
            assert!(!is_test_file_name(Path::new(name)), "{name}");
        }
    }
}
