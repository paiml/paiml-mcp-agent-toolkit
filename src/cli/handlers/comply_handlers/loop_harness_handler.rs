// GH #2065 & #2066: `pmat comply loop` and `pmat comply harness` handlers.
// include!()'d into comply_handlers/mod.rs scope.

pub(crate) fn handle_loop_comply(
    dir: &Path,
    format: crate::cli::commands::GithubComplyFormat,
    rules: &[String],
    list: bool,
) -> Result<()> {
    use crate::services::loop_comply::{
        evaluate_loop, parse_loop_rules, LoopRule, SystemRunner,
    };

    if list {
        for &r in LoopRule::ALL {
            println!("{}: {}", r.id(), r.summary());
        }
        return Ok(());
    }
    let selected = parse_loop_rules(rules)?;
    let now_epoch = jiff::Timestamp::now().as_second().max(0) as u64;
    let report = evaluate_loop(dir, &selected, &SystemRunner, now_epoch);
    match format {
        crate::cli::commands::GithubComplyFormat::Text => print!("{}", report.render_text()),
        crate::cli::commands::GithubComplyFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&report)?)
        }
    }
    if !report.ok() {
        std::process::exit(1);
    }
    Ok(())
}

pub(crate) fn handle_harness_comply(
    dir: &Path,
    format: crate::cli::commands::GithubComplyFormat,
    rules: &[String],
    list: bool,
) -> Result<()> {
    use crate::services::harness_comply::{
        evaluate_harness, parse_harness_rules, HarnessRule,
    };
    use crate::services::loop_comply::SystemRunner;

    if list {
        for &r in HarnessRule::ALL {
            println!("{}: {}", r.id(), r.summary());
        }
        return Ok(());
    }
    let selected = parse_harness_rules(rules)?;
    let report = evaluate_harness(dir, &selected, &SystemRunner);
    match format {
        crate::cli::commands::GithubComplyFormat::Text => print!("{}", report.render_text()),
        crate::cli::commands::GithubComplyFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&report)?)
        }
    }
    if !report.ok() {
        std::process::exit(1);
    }
    Ok(())
}
