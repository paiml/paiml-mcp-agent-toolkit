//! The choices for `pmat scaffold agent`, step by step, for a course exercise.
//!
//! The command has no interactive mode. This example shows the choices and the command that
//! creates the agent.

use pmat::scaffold::agent::{QualityLevel, TemplateRegistry};

fn main() {
    println!("Step 1: a name");
    println!("  letters, digits and underscores, for example code_quality_analyzer");

    println!("\nStep 2: a template");
    let mut templates = TemplateRegistry::new().list_available();
    templates.sort();
    for template in &templates {
        println!("  {template}");
    }

    println!("\nStep 3: a quality level, for the template mcp-server");
    for level in [
        QualityLevel::Standard,
        QualityLevel::Strict,
        QualityLevel::Extreme,
    ] {
        println!("  {level:?}: {}", limits(&level));
    }

    println!("\nStep 4: look at the files, then create them");
    let command = "pmat scaffold agent --name code_quality_analyzer --template mcp-server";
    println!("  {command} --dry-run");
    println!("  {command}");
}

fn limits(level: &QualityLevel) -> String {
    format!(
        "complexity up to {}, line coverage from {}%",
        level.max_complexity(),
        level.min_line_coverage()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stricter_levels_allow_less() {
        let expected = "complexity up to 10, line coverage from 90%";
        assert_eq!(limits(&QualityLevel::Extreme), expected);
    }
}
