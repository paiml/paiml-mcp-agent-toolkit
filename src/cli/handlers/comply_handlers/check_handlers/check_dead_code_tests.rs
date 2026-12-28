use super::*;

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let project = tempfile::tempdir().expect("a folder");
    for (name, text) in files {
        std::fs::write(project.path().join(name), text).expect("a file");
    }
    project
}

fn checked(project: &tempfile::TempDir) -> (CheckStatus, String) {
    let check = check_dead_code(project.path(), &[]);
    (check.status, check.message)
}

const MAIN: &str = "def used():\n    pass\n\ndef old():\n    pass\n\nused()\n";

#[test]
fn only_new_dead_code_fails() {
    let project = project(&[("main.py", MAIN)]);
    let (status, message) = checked(&project);
    assert_eq!(status, CheckStatus::Warn, "{message}");
    assert!(message.contains("old in main.py"), "{message}");

    let old = Entry {
        file: "main.py".to_string(),
        name: "old".to_string(),
    };
    baseline::write_baseline(project.path(), vec![old]).expect("write");
    let (status, message) = checked(&project);
    assert_eq!(status, CheckStatus::Pass, "{message}");

    let more = format!("# A line above moves everything.\n{MAIN}\ndef new():\n    pass\n");
    std::fs::write(project.path().join("main.py"), more).expect("edit");
    let (status, message) = checked(&project);
    assert_eq!(status, CheckStatus::Fail, "{message}");
    assert!(message.starts_with("1 dead item(s)"), "{message}");
    assert!(message.contains("new in main.py"), "{message}");
}

#[test]
fn an_entry_that_is_gone_is_named_and_passes() {
    let project = project(&[("main.py", "def used():\n    pass\n\nused()\n")]);
    let old = Entry {
        file: "main.py".to_string(),
        name: "old".to_string(),
    };
    baseline::write_baseline(project.path(), vec![old]).expect("write");
    let (status, message) = checked(&project);
    assert_eq!(status, CheckStatus::Pass, "{message}");
    assert!(message.contains("1 of its entries are gone"), "{message}");
}

#[test]
fn rust_is_not_compiled_unless_the_check_is_named() {
    let project = project(&[
        (
            "Cargo.toml",
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
        ),
        ("main.rs", "fn main() {}\n"),
    ]);
    let (status, message) = checked(&project);
    assert_eq!(status, CheckStatus::Skip, "{message}");
    assert!(message.contains(COMMAND), "{message}");
    assert!(!project.path().join("target").exists());
}

#[test]
fn a_gate_hears_that_there_is_no_answer() {
    let project = project(&[("main.rs", "fn main() {}\n"), ("lib.rs", "fn a() {}\n")]);
    let selected = [ID.to_string()];
    let check = check_dead_code(project.path(), &selected);
    assert_eq!(check.status, CheckStatus::Skip, "{}", check.message);
    baseline::write_baseline(project.path(), Vec::new()).expect("write");
    let check = check_dead_code(project.path(), &selected);
    assert_eq!(check.status, CheckStatus::Fail, "{}", check.message);
    assert!(
        check.message.starts_with("not measured"),
        "{}",
        check.message
    );
}
