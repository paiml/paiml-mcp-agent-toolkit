/// Comply subcommands for PMAT compliance checking and migration
#[derive(Debug, Clone, Subcommand)]
pub enum ComplyCommands {
    /// Check project compliance with current PMAT version
    #[command(visible_aliases = &["status"])]
    Check {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Treat warnings as errors (exit 2 on a warnings-only report)
        ///
        /// Exit codes for `comply check` are a tri-state, and `--strict`
        /// changes only the third (#945):
        ///
        /// 0 = no failures, and with --strict no warnings either.
        ///
        /// 1 = one or more checks Failed (with or without --strict).
        ///
        /// 2 = --strict only: 0 failures but 1+ warnings. The report still says
        /// COMPLIANT, and without --strict the same run exits 0.
        ///
        /// Code 2 therefore means "compliant, but not clean". A CI job that
        /// wants the old "fail only on failures" behaviour should drop
        /// --strict rather than special-case the code.
        #[arg(long)]
        strict: bool,

        /// Show only failures (breaking changes/incompatibilities)
        #[arg(long)]
        failures_only: bool,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: ComplyOutputFormat,

        /// Additional project paths to include in cross-stack health checks
        #[arg(long, value_name = "PATH")]
        include_project: Vec<PathBuf>,

        /// Run only these rules, by id (e.g. `CB-2113,CB-030`).
        ///
        /// PMAT-718 (goal-mode.md §7.2 P1). A CI job that gates on one rule
        /// needs to ask for that rule; without this it must run all 166 and
        /// grep the output, which is a gate on a substring.
        ///
        /// A deselected rule reports Skip("not selected"), it does not vanish:
        /// an absent check and a skipped check must not look alike.
        ///
        /// An id matching no rule is an ERROR. Selecting nothing on a typo is
        /// how `CB-21I3` becomes a green gate.
        #[arg(long, value_name = "IDS", value_delimiter = ',')]
        checks: Vec<String>,

        /// Judge GitHub-facing rules (CB-2115) from this snapshot file instead of the live API.
        ///
        /// PMAT-722. For controls and offline runs only: a verdict from a file is
        /// not evidence for the repository, so the enforcement ledger marks an
        /// invocation carrying this flag as neutered, and the same path committed
        /// in .pmat.yaml is refused — a fixture in the tree would be a bypass
        /// token (goal-mode.md §12).
        #[arg(long, value_name = "FILE")]
        github_snapshot: Option<PathBuf>,

        /// List the rules this binary can check, without checking anything.
        ///
        /// ONT-11 (#1422, ONT-001 R-21 (b)). With `--format json`, a JSON array
        /// of `{id, group, name}`, read from the same group registry `--checks`
        /// validates against — a consumer asks the binary which rules exist
        /// instead of keeping its own list.
        #[arg(long)]
        list: bool,

        /// Print CB-1226 per-rule suppression_rate actionability report for mature rules (>= 90d, #2594)
        #[arg(long)]
        actionability_report: bool,

        /// Run `lake build` per discovered Lean 4 package (with fail-fast Mathlib cache guard, #2859)
        #[arg(long)]
        verify_lean: bool,
    },

    /// Migrate project to latest PMAT standards
    Migrate {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Target PMAT version (defaults to current binary version)
        #[arg(long)]
        version: Option<String>,

        /// Dry run (show what would be migrated without changing files)
        #[arg(long)]
        dry_run: bool,

        /// Skip backup creation (NOT RECOMMENDED)
        #[arg(long)]
        no_backup: bool,

        /// Force migration even if breaking changes detected
        #[arg(long)]
        force: bool,
    },

    /// Upgrade project to a specific quality enforcement style (e.g., Popperian):
    /// save the current state as the baseline and install the hooks of `pmat comply enforce`
    Upgrade {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Target style (e.g., "popperian")
        #[arg(short = 't', long = "target", default_value = "popperian")]
        target: String,

        /// Dry run (show what would be upgraded)
        #[arg(long)]
        dry_run: bool,
    },

    /// Show changelog since project's PMAT version
    Diff {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Start version for changelog (defaults to project version)
        #[arg(long)]
        from: Option<String>,

        /// End version for changelog (defaults to current binary)
        #[arg(long)]
        to: Option<String>,

        /// Show only breaking changes
        #[arg(long)]
        breaking_only: bool,
    },

    /// Update hooks and configs to latest versions
    Update {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Update only hooks
        #[arg(long)]
        hooks: bool,

        /// Update only configs
        #[arg(long)]
        config: bool,

        /// Dry run (show what would be updated)
        #[arg(long)]
        dry_run: bool,
    },

    /// Initialize .pmat/project.toml with current version
    Init {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Write a new .pmat/project.toml and save the old one; CLAUDE.md and .pmat.yaml are kept
        #[arg(long)]
        force: bool,
    },

    /// Install git hooks for mandatory work tracking (W-006)
    /// Blocks commits without active tickets per master-plan-pmat-work-system.md
    /// Hooks that PMAT did not write are kept
    #[command(visible_aliases = &["install", "hooks"])]
    Enforce {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Do not list the hooks first
        #[arg(short = 'y', long = "yes")]
        yes: bool,

        /// Remove all PMAT hooks (disable enforcement)
        #[arg(long)]
        disable: bool,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: ComplyOutputFormat,
    },

    /// Generate compliance report (W-009)
    Report {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Include the debt tickets under .pmat-tickets/ in the report
        ///
        /// It used to be read inside the `-f text` arm alone, and there it only
        /// printed "(Work history not yet implemented)" — so with the DEFAULT
        /// markdown format, and with json/sarif, the flag changed nothing. Every
        /// format carries the ticket listing now.
        #[arg(long)]
        include_history: bool,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "markdown")]
        format: ComplyOutputFormat,

        /// Write output to file
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },

    /// CB-2100: generate the comply enforcement ledger.
    ///
    /// One row per CB rule: severity, whether a required status check actually
    /// reaches it, which invocation carries it, and the file:line it is defined
    /// at. Rules whose status cannot be established are written UNREACHABLE —
    /// that is a finding, not a blank.
    ///
    /// Exits non-zero when the committed ledger has drifted, so the same
    /// command serves as the check and as the generator.
    Ledger {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Write the ledger to docs/status/comply-enforcement-ledger.md
        #[arg(long)]
        write: bool,

        /// Write output to this file instead (implies --write)
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },

    /// CB-2102: check the ratchet baselines, or lower them.
    ///
    /// Without `--lower` this is the same judgement CB-2102 makes inside
    /// `pmat comply check`, exiting non-zero when any ratcheted metric has got
    /// worse than the value the repository last agreed to.
    ///
    /// With `--lower` it is the scheduled pass: every baseline the tree has
    /// beaten is rewritten to the measured value, and the entry's
    /// `justification` — which no longer justifies anything — is removed. It
    /// can never raise a baseline: the new numbers come from
    /// `kernel::next_baseline`, which is monotone non-increasing.
    Ratchet {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Rewrite every baseline the tree has beaten.
        #[arg(long)]
        lower: bool,
    },

    /// CB-2101: classify every threshold in `.pmat-metrics.toml`.
    ///
    /// Each one comes back FIRING (live — a plausible regression trips it),
    /// VIOLATED (breached at HEAD while the build is green, which is worse than
    /// having no threshold) or VACUOUS (further from the measurement than the
    /// band, so nothing can ever reach it).
    ///
    /// Same judgement CB-2101 makes inside `pmat comply check`, exiting
    /// non-zero on the same conditions; `--format json` emits the whole report,
    /// including for each threshold the limit as written, the live measurement,
    /// the band that decided FIRING vs VACUOUS, and why.
    Coherence {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: ComplyOutputFormat,
    },

    /// CB-2104: report numbers this repository writes down about itself and
    /// then contradicts.
    ///
    /// Two rules over one corpus of git-tracked `*.md *.rs *.toml *.yaml *.yml
    /// *.json`. R1 REPLICATED DIVERGENT CLAIM finds one sentence repeated
    /// across seven or more files with the number in it disagreeing — at most
    /// one copy can be right. R2 CONTRADICTION finds a NAMED quantity, a config
    /// key or a Rust `const`, whose own trailing comment or the declaration it
    /// says it mirrors holds a different value.
    ///
    /// WARN only. Findings exit 0 and never block. Exit 2 means UNMEASURABLE —
    /// the corpus could not be read, or the check failed its own self-test
    /// against the committed fixture. "We could not measure it" must never read
    /// as "it did not regress", so the two never share an exit code.
    ///
    /// A census is printed on every run, whether or not anything was found: it
    /// says how many files, numerals and named quantities produced the verdict,
    /// so a silent pass still shows its working.
    #[command(alias = "claims")]
    NumericClaims {
        /// Project path (defaults to current directory)
        #[arg(default_value = ".")]
        path: PathBuf,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: NumericClaimsFormat,

        /// Distinct files a template must span before R1 will report it.
        ///
        /// Below the default this prints a precision warning and means it:
        /// `--min-sites 3` measured 1/10 precision on the reference corpus,
        /// against 1/1 at 7. It is the one knob that destroys the check.
        #[arg(long = "min-sites", default_value_t = crate::services::numeric_claims::cohort::DEFAULT_MIN_SITES)]
        min_sites: usize,

        /// Turn guard G1 off and let machine-written files make claims.
        ///
        /// A debugging flag. Every flagship false positive the cohort rule
        /// produced before G1 existed sat in a generated file, and with either
        /// guard off the reference corpus measured 1/3 precision — so this
        /// prints a warning too.
        #[arg(long = "include-generated")]
        include_generated: bool,
    },

    /// Layer 2 (Genchi Genbutsu): Evidence-based review checklist (COMPLY-045)
    /// Generates a reviewer checklist with reproducibility, hypothesis, and trace evidence.
    Review {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "markdown")]
        format: ComplyOutputFormat,

        /// Write output to file
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },

    /// Layer 3 (Governance): Generate audit artifact with sovereign trail (COMPLY-045)
    /// Requires clean git state. Produces UNSIGNED compliance evidence pinned to the HEAD commit.
    //
    // The help used to promise "signed compliance evidence". `AuditArtifact`
    // carries no signature, digest or attestation field of any kind — nothing
    // in the artifact is verifiable after the fact beyond the git SHA it names,
    // so the word "signed" was a claim the command never backed.
    Audit {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "json")]
        format: ComplyOutputFormat,

        /// Write output to file
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },

    /// Generate file health baseline for ratchet enforcement
    /// Scans source files, calculates health metrics, saves to .pmat/file-health-baseline.json
    Baseline {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Preview what would be generated without writing files
        #[arg(long)]
        dry_run: bool,
    },

    /// Generate .pmat/binding-index.json, O(1) caches, and contracts/work/*.yaml
    /// Enables CB-1350 differential obligation verification at commit time.
    #[command(visible_aliases = &["refresh", "rb"])]
    RefreshBindings {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,
    },

    /// Override verification level ratchet for a binding (escape hatch for CB-1330).
    /// Records signed entry in .pmat-metrics/ratchet-overrides.jsonl, expires in 14 days.
    #[command(visible_aliases = &["override"])]
    RatchetOverride {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Binding/function name to override
        #[arg(long)]
        binding: String,

        /// Current (higher) level being overridden from
        #[arg(long)]
        from: String,

        /// Target (lower) level being overridden to
        #[arg(long)]
        to: String,

        /// Reason for the override
        #[arg(long)]
        reason: String,

        /// Associated work item ID
        #[arg(long = "work-item")]
        work_item: Option<String>,
    },

    /// Validate non-code asset layout contracts (README, Dockerfile, SVG, etc.)
    /// Runs CB-1320..1326 checks on a specific asset or all assets.
    #[command(visible_aliases = &["av"])]
    AssetValidate {
        /// Project path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Specific asset to validate (readme, dockerfile, svg, changelog, badges, book, forjar)
        #[arg(long)]
        asset: Option<String>,
    },

    /// Cross-crate duplication detection (CC-001 through CC-005)
    /// Detects copy-paste duplication, API divergence, and churn correlation across workspace crates.
    #[command(visible_aliases = &["cc", "xc"])]
    CrossCrate {
        /// Workspace root path (defaults to current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Explicit crate paths (comma-separated)
        #[arg(long = "crates", value_delimiter = ',', num_args = 1..)]
        crates: Option<Vec<PathBuf>>,

        /// Minimum similarity threshold for clone detection (0.0-1.0)
        #[arg(long = "similarity-threshold", default_value = "0.80")]
        similarity_threshold: f64,

        /// Window in days for churn correlation (CC-004)
        #[arg(long = "churn-window-days", default_value = "7")]
        churn_window_days: u32,

        /// Comma-separated list of rules to run (e.g., "cc001,cc002")
        #[arg(long = "rules")]
        rules: Option<String>,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: ComplyOutputFormat,

        /// Write output to file
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,

        /// Exit with error code 1 if findings detected
        #[arg(long)]
        strict: bool,

        /// Save current finding counts as ratchet baseline
        #[arg(long = "save-baseline")]
        save_baseline: bool,
    },

    /// Judge a GitHub repository against the GHC-001 rules (R1-R6, R4d, R6b)
    ///
    /// Reads open issues and PRs through GraphQL and exits 1 on any violation
    /// (or on anything it could not measure). Without `--pr` it runs the
    /// reconciler set R1, R2, R4, R4d (draft TTL), R6b (finished epic); with `--pr N` it runs the PR check, R3 on the
    /// tickets PR N references and R6 on its body. `--rules` picks rules
    /// explicitly. Policy: `.pmat/github-comply.toml`.
    Github {
        /// Repository as owner/name (default: the checkout's own, via `gh repo view`)
        #[arg(long, value_name = "OWNER/NAME")]
        repo: Option<String>,

        /// Run the PR check (R3, R6) for this pull request number
        #[arg(long, value_name = "N", conflicts_with = "rules")]
        pr: Option<u64>,

        /// Run only these rules, e.g. `R1,R3` (R1 R2 R3 R4 R4d R6 R6b). Default: R1,R2,R4,R4d,R6b
        #[arg(long, value_name = "RULES", value_delimiter = ',')]
        rules: Vec<String>,

        /// Project path holding `.pmat/github-comply.toml`
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,

        /// Output format
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: GithubComplyFormat,

        /// Judge this snapshot file instead of the live API (controls and offline
        /// runs only: a file is not evidence for the repository)
        #[arg(long, value_name = "FILE")]
        snapshot: Option<PathBuf>,

        /// Backfill table instead of the rules: open issues with >= 1 merged referencing
        /// PR, as DONE / PARTIAL / WRONG-LINK. Reads only; closes nothing.
        #[arg(long, conflicts_with_all = ["pr", "rules", "snapshot"])]
        backfill: bool,

        /// Judge every non-archived repository of this GitHub organisation in one run.
        /// One policy, read from `-p`, applies to all.
        #[arg(long, value_name = "ORG", conflicts_with_all = ["repo", "pr", "snapshot", "backfill", "format"])]
        org: Option<String>,
    },

    /// Validate a recurring agent loop directory against its `loop.toml` contract (LC01..LC10, GH #2065)
    Loop {
        /// Loop directory containing `loop.toml`
        #[arg(default_value = ".")]
        dir: PathBuf,

        /// Output format (text or json)
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: GithubComplyFormat,

        /// Run only these rules, e.g. `LC01,LC03` (unknown id is an error)
        #[arg(long, value_name = "RULES", value_delimiter = ',')]
        rules: Vec<String>,

        /// List all LC01..LC10 rules without evaluating
        #[arg(long)]
        list: bool,
    },

    /// Validate an agent harness directory against its `harness.toml` contract (HC01..HC12, GH #2066)
    Harness {
        /// Harness directory containing `harness.toml`
        #[arg(default_value = ".")]
        dir: PathBuf,

        /// Output format (text or json)
        #[arg(short = 'f', long = "format", value_enum, default_value = "text")]
        format: GithubComplyFormat,

        /// Run only these rules, e.g. `HC01,HC03` (unknown id is an error)
        #[arg(long, value_name = "RULES", value_delimiter = ',')]
        rules: Vec<String>,

        /// List all HC01..HC12 rules without evaluating
        #[arg(long)]
        list: bool,
    },

    /// Mine historical fix commits into OIP-compatible YAML and Tarantula gap reports (GH #2507)
    Mine {
        /// Extract sharded JSONL corpus into this directory
        #[arg(long, value_name = "DIR")]
        extract: Option<PathBuf>,

        /// Aggregate classified worker JSONL files from this directory
        #[arg(long, value_name = "DIR")]
        aggregate: Option<PathBuf>,

        /// Repository paths to mine during --extract (repeatable)
        #[arg(long = "repo", value_name = "PATH")]
        repos: Vec<PathBuf>,

        /// Number of balanced worker shards to emit
        #[arg(long, default_value_t = 8)]
        shards: usize,

        /// Percentage of commits copied to overlap.jsonl for Cohen's kappa
        #[arg(long, default_value_t = 10)]
        overlap_pct: usize,

        /// Maximum commits extracted per repository
        #[arg(long, default_value_t = 400)]
        max_commits: usize,

        /// Output path for backward-compatible OipSummary YAML (--aggregate)
        #[arg(long, default_value = "oip-summary.yaml")]
        oip_out: PathBuf,

        /// Output path for companion tarantula-gaps.json (--aggregate)
        #[arg(long, default_value = "tarantula-gaps.json")]
        gaps_out: PathBuf,

        /// Minimum Cohen's kappa of the commits that were classified twice (default 0.70). Given
        /// explicitly, it is an error when no commit was.
        #[arg(long)]
        min_kappa: Option<f64>,
    },
}

/// GHC-001 output formats: text and JSON only, so `--format markdown` is an
/// error rather than text under another name.
#[derive(Debug, Clone, Copy, clap::ValueEnum, PartialEq)]
pub enum GithubComplyFormat {
    /// Human-readable report
    Text,
    /// The Report as JSON
    Json,
}

/// Comply output formats
#[derive(Debug, Clone, clap::ValueEnum, PartialEq)]
pub enum ComplyOutputFormat {
    /// Human-readable text format
    Text,
    /// JSON format for CI/CD
    Json,
    /// Markdown report format
    Markdown,
    /// SARIF format for GitHub Code Scanning (delegates contract checks to pv lint)
    Sarif,
}

/// CB-2104 output formats.
///
/// Deliberately not [`ComplyOutputFormat`]: this check emits text and JSON and
/// nothing else, and accepting `--format markdown` only to render text anyway
/// would be a flag that parses and changes nothing. A separate enum makes it a
/// clap error instead.
#[derive(Debug, Clone, Copy, Default, clap::ValueEnum, PartialEq, Eq)]
pub enum NumericClaimsFormat {
    /// Census first, then every finding with `file:line` for each site.
    #[default]
    Text,
    /// The whole report, including the exit code and the self-test result.
    Json,
}

/// Project diagnostics output formats (lltop Tab 8)
#[derive(Debug, Clone, Copy, Default, clap::ValueEnum, PartialEq, Eq)]
pub enum ProjectDiagOutputFormat {
    /// Human-readable summary with status icons
    #[default]
    Summary,
    /// JSON format for CI/CD
    Json,
    /// Markdown report format
    Markdown,
    /// Andon-style visualization (Toyota Way)
    Andon,
}

/// Output format for perfection score (master-plan-pmat-work-system.md)
#[derive(Debug, Clone, Copy, Default, clap::ValueEnum)]
pub enum PerfectionScoreOutputFormat {
    /// Human-readable text format
    #[default]
    Text,
    /// JSON format for CI/CD
    Json,
    /// Markdown report format
    Markdown,
}
