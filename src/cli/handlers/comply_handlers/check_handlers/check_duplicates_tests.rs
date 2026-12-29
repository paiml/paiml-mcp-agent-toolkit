use super::*;
use crate::cli::analysis::duplicates::baseline::write_copies;

const TALLY: &str = "\
pub fn tally(values: &[i64], limit: i64) -> i64 {
    let mut total = 0i64;
    let mut seen = 0usize;
    for value in values {
        if *value > limit {
            total = total.wrapping_add(value * 3);
            seen += 1;
        } else {
            total = total.wrapping_sub(value / 2);
        }
    }
    total + seen as i64
}
";

struct Project(tempfile::TempDir);

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let project = Self(tempfile::tempdir().expect("a folder"));
        for (name, text) in files {
            project.put(name, text);
        }
        project
    }

    fn put(&self, name: &str, text: &str) {
        std::fs::write(self.0.path().join(name), text).expect("write");
    }

    fn check(&self) -> (CheckStatus, String) {
        let check = check_duplicates(self.0.path());
        (check.status, check.message)
    }
}

#[test]
fn without_a_list_a_copy_is_a_warning() {
    let project = Project::new(&[("a.rs", TALLY)]);
    assert_eq!(project.check().0, CheckStatus::Pass);
    project.put("b.rs", TALLY);
    let (status, message) = project.check();
    assert_eq!(status, CheckStatus::Warn, "{message}");
    assert!(
        message.contains("tally (2 copies: a.rs:1, b.rs:1)"),
        "{message}"
    );
}

/// The ticket: a duplicate is known by its content, so a move or a new name does not fail.
#[test]
fn a_known_copy_may_move_and_change_its_name_and_not_multiply() {
    let project = Project::new(&[("a.rs", TALLY), ("b.rs", TALLY)]);
    write_copies(project.0.path()).expect("the first list");
    let renamed = TALLY.replace("tally", "count").replace("total", "sum");
    std::fs::remove_file(project.0.path().join("b.rs")).expect("remove");
    project.put("c.rs", &format!("// moved\n\n{renamed}"));
    let (status, message) = project.check();
    assert_eq!(status, CheckStatus::Pass, "{message}");

    project.put("d.rs", TALLY);
    let (status, message) = project.check();
    assert_eq!(status, CheckStatus::Fail, "{message}");
    assert!(message.contains("3 copies"), "{message}");
    let error = write_copies(project.0.path()).expect_err("the list does not grow");
    assert!(error.to_string().contains("does not grow"), "{error}");
}

#[test]
fn an_entry_that_is_gone_passes_and_can_be_removed() {
    let project = Project::new(&[("a.rs", TALLY), ("b.rs", TALLY)]);
    write_copies(project.0.path()).expect("the first list");
    project.put("b.rs", "fn main() {}\n");
    let (status, message) = project.check();
    assert_eq!(status, CheckStatus::Pass, "{message}");
    assert!(message.contains("1 of its entries"), "{message}");
    write_copies(project.0.path()).expect("a shorter list");
    let (_, message) = project.check();
    assert!(
        message.starts_with("no new copy, 0 function(s)"),
        "{message}"
    );
    assert!(!message.contains("entries"), "{message}");
}

#[test]
fn a_broken_list_fails_and_a_project_without_code_is_not_measured() {
    let project = Project::new(&[("a.rs", TALLY)]);
    project.put(BASELINE_FILE, "known = 3");
    assert_eq!(project.check().0, CheckStatus::Fail);
    let (status, message) = Project::new(&[("a.java", "class A {}")]).check();
    assert_eq!(status, CheckStatus::Skip);
    assert!(message.starts_with("not measured"), "{message}");
}
