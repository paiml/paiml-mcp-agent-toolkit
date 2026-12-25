//! Uniform CLI commands that use the contracts system
//! These are the FUTURE commands that will replace the inconsistent ones

#![cfg_attr(coverage_nightly, coverage(off))]
use super::OutputFormat;
use clap::ValueEnum;

/// Uniform output format enum
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
pub enum UniformOutputFormat {
    Table,
    Json,
    Yaml,
    Markdown,
    Csv,
    Summary,
}

impl From<UniformOutputFormat> for OutputFormat {
    fn from(format: UniformOutputFormat) -> Self {
        match format {
            UniformOutputFormat::Table => OutputFormat::Table,
            UniformOutputFormat::Json => OutputFormat::Json,
            UniformOutputFormat::Yaml => OutputFormat::Yaml,
            UniformOutputFormat::Markdown => OutputFormat::Markdown,
            UniformOutputFormat::Csv => OutputFormat::Csv,
            UniformOutputFormat::Summary => OutputFormat::Summary,
        }
    }
}

// Conversion implementations from uniform CLI args to contracts

// Tests extracted to uniform_cli_commands_tests.rs for file health (CB-040).
include!("uniform_cli_commands_tests.rs");
