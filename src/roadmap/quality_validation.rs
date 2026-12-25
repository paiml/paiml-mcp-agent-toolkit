// TaskQualityGate async validation methods and coverage parsing
// Included from quality.rs - no `use` imports or `#!` attributes




/// Without `--fail-on-violation` it exits with 0 whatever it finds.
pub(crate) const SATD_GATE: [&str; 4] = ["analyze", "satd", "--strict", "--fail-on-violation"];

/// Ends like pmat in a project with open debt: `analyze satd` fails only when it is told to.
#[cfg(test)]
pub(crate) fn pmat_with_debt(args: &[&str]) -> std::io::Result<std::process::Output> {
    let args = ["pmat"].iter().chain(args);
    let args: Vec<String> = args.map(ToString::to_string).collect();
    let fails = crate::cli::commands::on_big_stack(move || {
        let cli = <crate::cli::Cli as clap::Parser>::try_parse_from(args).expect("arguments");
        format!("{:?}", cli.command).contains("fail_on_violation: true")
    });
    std::process::Command::new(if fails { "false" } else { "true" }).output()
}



#[cfg(test)]
mod quality_validation_coverage_tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    struct MockRoadmapRunner {
        code: i32,
        stdout: &'static str,
    }


}
