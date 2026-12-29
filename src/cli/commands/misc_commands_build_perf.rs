/// Subcommands of `pmat build-perf`
#[derive(Debug, Clone, Subcommand)]
#[cfg_attr(test, derive(PartialEq))]
pub enum BuildPerfCommands {
    /// Find work that builds and CI pipelines do twice, without building anything
    ///
    /// Reads manifests, the configuration of cargo and nextest, the Makefile, scripts and GitHub
    /// workflows. Every finding names the file and line, the cause and the fix. The exit code is
    /// 0 even with findings.
    Scan {
        /// Project path
        #[arg(short = 'p', long, default_value = ".")]
        path: PathBuf,
        /// Output format
        #[arg(short = 'f', long, value_enum, default_value = "text")]
        format: BuildPerfFormat,
    },
}

/// Output formats of `pmat build-perf scan`
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum BuildPerfFormat {
    Text,
    Json,
}
