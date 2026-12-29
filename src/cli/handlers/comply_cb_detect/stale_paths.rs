// CB-533: Stale Path References
// Detects paths in Makefiles and CI YAML that reference non-existent files/directories.
// Derived from empirical analysis: 20/241 fix commits (8%) were stale path fixes.

use super::types::{CbPatternViolation, Severity};
use std::path::Path;

/// CB-533: Detect stale path references in Makefiles and CI workflows.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb533_stale_path_references(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();

    // 1. Check Makefile
    check_makefile(project_path, &mut violations);

    // 2. Check CI workflows
    check_ci_workflows(project_path, &mut violations);

    violations
}

fn check_makefile(project_path: &Path, violations: &mut Vec<CbPatternViolation>) {
    let Ok(content) = std::fs::read_to_string(project_path.join("Makefile")) else {
        return;
    };
    violations.extend(stale_directories(
        project_path,
        "Makefile",
        &content,
        |line| {
            let dir = directory_after_cd(line)?;
            Some((dir, format!("cd {dir}")))
        },
    ));
}

/// The directory of a `cd <dir>` in a Makefile line, if it is a plain name.
fn directory_after_cd(line: &str) -> Option<&str> {
    if line.starts_with('#') {
        return None;
    }
    let (_, rest) = line.split_once("cd ")?;
    let dir = rest.split([';', '&', ' ', '/']).next()?;
    let is_name = !dir.is_empty() && !dir.starts_with(['$', '-']) && dir != "." && dir != "..";
    is_name.then_some(dir)
}

/// The value of a `working-directory:` in a workflow line, if it is a plain path.
fn working_directory(line: &str) -> Option<&str> {
    let (_, value) = line.split_once("working-directory:")?;
    let dir = value.trim().trim_matches(['\'', '"']);
    (!dir.starts_with(['$', '.'])).then_some(dir)
}

/// One violation for each line that names a directory which does not exist.
/// `named` gives the directory and the words that name it.
fn stale_directories<'a>(
    project_path: &'a Path,
    file: &'a str,
    content: &'a str,
    named: impl Fn(&'a str) -> Option<(&'a str, String)> + 'a,
) -> impl Iterator<Item = CbPatternViolation> + 'a {
    content.lines().enumerate().filter_map(move |(i, line)| {
        let (dir, words) = named(line.trim())?;
        (!project_path.join(dir).exists()).then(|| CbPatternViolation {
            pattern_id: "CB-533".to_string(),
            file: file.to_string(),
            line: i + 1,
            description: format!("Stale path: `{words}` references non-existent directory"),
            severity: Severity::Warning,
        })
    })
}

fn check_ci_workflows(project_path: &Path, violations: &mut Vec<CbPatternViolation>) {
    let Ok(entries) = std::fs::read_dir(project_path.join(".github/workflows")) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "yml" && e != "yaml") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let file = format!(".github/workflows/{}", entry.file_name().to_string_lossy());
        violations.extend(stale_directories(project_path, &file, &content, |line| {
            let dir = working_directory(line)?;
            Some((dir, format!("working-directory: {dir}")))
        }));
    }
}

#[cfg(test)]
mod stale_paths_tests {
    //! Covers detect_cb533_stale_path_references + check_makefile + check_ci_workflows
    //! (81 uncov on broad, 0% cov).
    use super::*;

    // ── project without Makefile or .github: no violations ──

    #[test]
    fn test_detect_empty_project_no_violations() {
        let tmp = tempfile::tempdir().unwrap();
        let v = detect_cb533_stale_path_references(tmp.path());
        assert!(v.is_empty());
    }

    // ── check_makefile: comment/empty/cd . / cd .. / cd $VAR / cd -p all skipped ──

    fn check_makefile_2(content: &str) {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("Makefile"), content).unwrap();
        let mut v = Vec::new();
        check_makefile(tmp.path(), &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_check_makefile_no_cd_no_violations() {
        check_makefile_2("all:\n\techo hello\n");
    }

    #[test]
    fn test_check_makefile_cd_to_missing_dir_flagged() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("Makefile"),
            "build:\n\tcd nonexistent && cargo build\n",
        )
        .unwrap();
        let mut v = Vec::new();
        check_makefile(tmp.path(), &mut v);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].pattern_id, "CB-533");
        assert_eq!(v[0].file, "Makefile");
        assert!(v[0].description.contains("nonexistent"));
    }

    #[test]
    fn test_check_makefile_cd_to_existing_dir_not_flagged() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("src")).unwrap();
        std::fs::write(
            tmp.path().join("Makefile"),
            "build:\n\tcd src && cargo build\n",
        )
        .unwrap();
        let mut v = Vec::new();
        check_makefile(tmp.path(), &mut v);
        assert!(v.is_empty());
    }

    fn check_makefile_cd_skipped(content: &str, message: &str) {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("Makefile"), content).unwrap();
        let mut v = Vec::new();
        check_makefile(tmp.path(), &mut v);
        assert!(v.is_empty(), "{message}");
    }

    #[test]
    fn test_check_makefile_cd_dot_and_dotdot_skipped() {
        check_makefile_cd_skipped(
            "t:\n\tcd . && echo ok\n\tcd .. && echo ok\n",
            "'.' and '..' must be skipped",
        );
    }

    #[test]
    fn test_check_makefile_cd_variable_skipped() {
        check_makefile_cd_skipped(
            "t:\n\tcd $(PROJECT) && echo ok\n",
            "`$` prefix must be skipped",
        );
    }

    #[test]
    fn test_check_makefile_cd_flag_skipped() {
        // `-p` starts with '-' → skipped.
        check_makefile_2("t:\n\tcd -p some/dir\n");
    }

    #[test]
    fn test_check_makefile_comment_lines_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("Makefile"),
            "# cd nonexistent\n\ntarget:\n\techo ok\n",
        )
        .unwrap();
        let mut v = Vec::new();
        check_makefile(tmp.path(), &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_check_makefile_missing_makefile_is_noop() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vec::new();
        check_makefile(tmp.path(), &mut v);
        assert!(v.is_empty());
    }

    // ── check_ci_workflows: missing dir / non-yaml / working-directory ──

    #[test]
    fn test_check_ci_workflows_missing_dir_is_noop() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vec::new();
        check_ci_workflows(tmp.path(), &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_check_ci_workflows_working_directory_to_missing_flagged() {
        let tmp = tempfile::tempdir().unwrap();
        let wf = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "jobs:\n  build:\n    steps:\n      - run: cargo test\n        working-directory: nonexistent_dir\n",
        )
        .unwrap();
        let mut v = Vec::new();
        check_ci_workflows(tmp.path(), &mut v);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].pattern_id, "CB-533");
        assert!(v[0].file.contains("ci.yml"));
    }

    #[test]
    fn test_check_ci_workflows_working_directory_to_existing_not_flagged() {
        let tmp = tempfile::tempdir().unwrap();
        let wf = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::create_dir(tmp.path().join("sub")).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "jobs:\n  build:\n    working-directory: sub\n",
        )
        .unwrap();
        let mut v = Vec::new();
        check_ci_workflows(tmp.path(), &mut v);
        assert!(v.is_empty());
    }

    fn check_ci_workflows_2(file: &str, content: &str, message: &str) {
        let tmp = tempfile::tempdir().unwrap();
        let wf = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(wf.join(file), content).unwrap();
        let mut v = Vec::new();
        check_ci_workflows(tmp.path(), &mut v);
        assert!(v.is_empty(), "{message}");
    }

    #[test]
    fn test_check_ci_workflows_non_yaml_files_ignored() {
        check_ci_workflows_2(
            "README.md",
            "working-directory: missing_dir\n",
            "non-yaml workflow files must be skipped",
        );
    }

    #[test]
    fn test_check_ci_workflows_working_directory_dot_prefix_skipped() {
        check_ci_workflows_2(
            "ci.yaml",
            "working-directory: ./relative\n",
            "'./' prefix must be skipped",
        );
    }

    // ── Integration: detect_cb533 combines both checks ──

    #[test]
    fn test_detect_cb533_combines_makefile_and_ci_violations() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("Makefile"),
            "t:\n\tcd missing_makefile_dir\n",
        )
        .unwrap();
        let wf = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(wf.join("ci.yml"), "working-directory: missing_ci_dir\n").unwrap();
        let violations = detect_cb533_stale_path_references(tmp.path());
        assert_eq!(violations.len(), 2);
        assert!(violations
            .iter()
            .any(|v| v.description.contains("missing_makefile_dir")));
        assert!(violations
            .iter()
            .any(|v| v.description.contains("missing_ci_dir")));
    }
}
