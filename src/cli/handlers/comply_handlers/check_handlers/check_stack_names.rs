#![cfg_attr(coverage_nightly, coverage(off))]
//! `CB-2164`: a project depends on a deprecated stack crate, starts its program, or tells people
//! to install it (GH-2696). A warning only.
//!
//! `use trueno::…` is fine: that is still the library name inside of `aprender-compute`. So are
//! the facades that publish an old name, and changelogs, which tell what was.
use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use crate::services::stack_crates::{dependencies, new_name, old_names};
use regex::Regex;
use std::path::Path;

const NAME: &str = "CB-2164: Current Stack Crate Names";
const SHOWN: usize = 8;

/// `CB-2164`: no deprecated name of a stack crate in dependencies, commands and advice.
pub(crate) fn check_cb2164_stack_names(project_path: &Path) -> ComplianceCheck {
    let Some(files) = crate::services::git_snapshot::tracked_files(project_path) else {
        return skip_check(NAME, "Not measured: git does not list the files");
    };
    let use_of_old_name = use_of_old_name();
    let mut hits = Vec::new();
    for file in files.iter().filter(|file| tells_about_today(file)) {
        // Not every tracked file is text, and one can be deleted in the working tree.
        let Ok(text) = std::fs::read_to_string(project_path.join(file)) else {
            continue;
        };
        if file.ends_with("Cargo.toml") {
            hits.extend(old_dependencies(file, &text));
        } else {
            hits.extend(old_commands(file, &text, &use_of_old_name));
        }
    }
    verdict(&hits)
}

/// History names the crates of its time, and test data has whatever a test needs.
fn tells_about_today(file: &str) -> bool {
    let lower = file.to_lowercase();
    let past = [
        "changelog",
        "history",
        "archive",
        "release-notes",
        "fixtures",
    ];
    let kinds = [
        ".rs",
        ".sh",
        ".md",
        ".yml",
        ".yaml",
        "makefile",
        ".mk",
        "cargo.toml",
    ];
    let report = lower.ends_with(".md") && lower.contains("report");
    !report
        && !past.iter().any(|word| lower.contains(word))
        && kinds.iter().any(|end| lower.ends_with(end))
}

fn old_dependencies(file: &str, manifest: &str) -> Vec<String> {
    let package = manifest.parse::<toml::Table>().ok();
    let package = package
        .as_ref()
        .and_then(|m| m.get("package")?.get("name")?.as_str());
    if package.is_some_and(|name| new_name(name).is_some()) {
        return Vec::new();
    }
    let names = dependencies(manifest).into_iter();
    names
        .filter_map(|old| Some(format!("{file}: depends on {old}, now {}", new_name(&old)?)))
        .collect()
}

/// A `cargo install`, a `Command::new`, and a line of a script that starts with the name of the
/// program.
fn use_of_old_name() -> Regex {
    let names: Vec<_> = old_names().map(regex::escape).collect();
    let names = names.join("|");
    let cargo = format!(r"cargo (?:install|add|binstall)(?: +-[\w-]+)* +({names})(?:[^\w-]|$)");
    let command = format!(r#"Command::new\("({names})"\)"#);
    let line = format!(r"^\s*(?:- run: |run: |[-@+]*)({names}) +(?:-|[a-z])");
    Regex::new(&format!("{cargo}|{command}|{line}")).expect("the names are plain text")
}

fn old_commands(file: &str, text: &str, use_of_old_name: &Regex) -> Vec<String> {
    let is_yaml = file.ends_with(".yml") || file.ends_with(".yaml");
    let is_prose =
        file.ends_with(".md") || file.ends_with(".rs") || is_yaml && !file.starts_with(".github/");
    let hit = |(number, line): (usize, &str)| {
        let found = use_of_old_name.captures(line)?;
        // "batuta is …" at the start of a line of prose starts nothing.
        let old = found.get(1).or(found.get(2));
        let old = old.or(found.get(3).filter(|_| !is_prose))?.as_str();
        let new = new_name(old)?;
        Some(format!("{file}:{}: uses {old}, now {new}", number + 1))
    };
    text.lines().enumerate().filter_map(hit).collect()
}

fn verdict(hits: &[String]) -> ComplianceCheck {
    let (status, severity, message) = if hits.is_empty() {
        let message = "No deprecated stack crate".to_string();
        (CheckStatus::Pass, Severity::Info, message)
    } else {
        let shown: Vec<_> = hits.iter().take(SHOWN).map(String::as_str).collect();
        let more = match hits.len().saturating_sub(SHOWN) {
            0 => String::new(),
            more => format!("; and {more} more"),
        };
        let message = format!("{} use(s): {}{more}", hits.len(), shown.join("; "));
        (CheckStatus::Warn, Severity::Warning, message)
    };
    ComplianceCheck {
        name: NAME.into(),
        status,
        message,
        severity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apart from the commands below, or CB-2164 would report this file.
    const OLD: &str = "renacer";

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, text).expect("write");
        }
        for args in [&["init", "-q"][..], &["add", "-A"]] {
            let git = std::process::Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .status();
            assert!(git.expect("git").success());
        }
        dir
    }

    #[test]
    fn it_names_every_use_of_an_old_name() {
        let dir = project(&[
            (
                "Cargo.toml",
                "[package]\nname = \"a\"\n[dependencies]\ntrueno = \"0.16\"\n",
            ),
            (
                "README.md",
                &format!("Run `cargo install --locked {OLD}` first.\n"),
            ),
            (
                "src/lib.rs",
                &format!("fn f() {{ Command::new(\"{OLD}\"); }}\n"),
            ),
            ("run.sh", "#!/bin/sh\nrenacer validate --baseline x\n"),
        ]);
        let check = check_cb2164_stack_names(dir.path());
        assert_eq!(check.status, CheckStatus::Warn);
        for hit in [
            "4 use(s)",
            "Cargo.toml: depends on trueno, now aprender-compute",
            "README.md:1: uses renacer, now aprender-profile",
            "src/lib.rs:1: uses renacer, now aprender-profile",
            "run.sh:2: uses renacer, now aprender-profile",
        ] {
            assert!(check.message.contains(hit), "{hit}: {}", check.message);
        }
    }

    #[test]
    fn valid_uses_stay_silent() {
        let compute =
            "[dependencies]\ntrueno = { package = \"aprender-compute\", version = \"1\" }\n";
        let facade = "[package]\nname = \"trueno-db\"\n[dependencies]\ntrueno = \"0.19\"\n";
        let advice = format!("- `cargo install {OLD}`\n");
        let dir = project(&[
            ("Cargo.toml", compute),
            ("facade/Cargo.toml", facade),
            ("src/lib.rs", "use trueno::Vector;\n// trueno is fast\n"),
            ("CHANGELOG.md", &advice),
            ("docs/report-2025.md", &advice),
            ("docs/plan.yaml", "text: >\n  trueno-db pulls arrow\n"),
            (
                "README.md",
                "batuta is the old name.\nSee renacer.toml. cargo install trueno-top\n",
            ),
        ]);
        let check = check_cb2164_stack_names(dir.path());
        assert_eq!(check.status, CheckStatus::Pass, "{}", check.message);
    }
}
