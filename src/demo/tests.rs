use super::*;
use tower::ServiceExt;

fn git(dir: &Path, args: &[&str]) {
    let mut git = std::process::Command::new("git");
    git.args(["-c", "user.name=t", "-c", "user.email=t@example.com"]);
    let status = git.args(args).current_dir(dir).status();
    assert!(status.expect("git runs").success(), "git {args:?}");
}

/// Two functions in one file, with one commit.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a folder");
    let code = "// TODO: later\npub fn branchy(x: i32) -> i32 {\n    if x > 0 { if x > 9 { 9 } \
                else { x } } else { 0 }\n}\n\npub fn plain() {}\n";
    std::fs::write(dir.path().join("lib.rs"), code).expect("a file");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "lib.rs"]);
    git(dir.path(), &["commit", "-qm", "first"]);
    dir
}

fn fact<'a>(report: &'a DemoReport, title: &str, at: &str) -> &'a Value {
    let mut checks = report.checks.iter();
    let check = checks.find(|c| c.title == title).expect("the check");
    let result = check.result.as_ref().expect("a result");
    result.pointer(at).expect("the value")
}

/// The report said 50 files, 25 functions and a score of 0.85 for every project (GH-2795).
#[tokio::test]
async fn the_numbers_are_those_of_the_project() {
    let dir = project();
    let report = measure(dir.path()).await;
    assert_eq!(fact(&report, "Complexity", "/results/files_analyzed"), 1);
    let functions = fact(&report, "Complexity", "/results/top_files");
    assert_eq!(functions.as_array().map(Vec::len), Some(2));
    assert_eq!(functions[0]["function"], "branchy");
    assert_eq!(fact(&report, "Changes", "/results/total_commits"), 1);
    // Every fact and every table that the report can show is there.
    for check in &report.checks {
        assert_eq!(check.not_measured, None, "{}", check.title);
        let missing = |(_, at): &&(&str, &str)| {
            check
                .result
                .as_ref()
                .is_some_and(|r| r.pointer(at).is_none())
        };
        let missing: Vec<_> = check.view.facts.iter().filter(missing).collect();
        assert!(missing.is_empty(), "{}: {missing:?}", check.title);
        assert_eq!(check.table().is_some(), check.view.table.is_some());
    }
}

/// An empty project got the functions of pmat itself as its most complex ones (GH-2795).
#[tokio::test]
async fn an_empty_project_has_reasons_and_no_numbers() {
    let dir = tempfile::tempdir().expect("a folder");
    let report = measure(dir.path()).await;
    for title in ["Complexity", "Changes"] {
        let check = report.checks.iter().find(|c| c.title == title);
        let check = check.expect("the check");
        assert!(check.not_measured.is_some(), "{check:?}");
        assert!(check.facts().is_empty() && check.table().is_none());
    }
    assert!(report.to_text().contains("Not measured: "));
    assert!(page::html(&report).contains("Not measured: "));
}

async fn get(router: axum::Router, path: &str) -> (u16, String) {
    let request = axum::http::Request::get(path).body(axum::body::Body::empty());
    let response = router.oneshot(request.expect("a request")).await;
    let response = response.expect("an answer");
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await;
    let body = body.expect("a body").to_vec();
    (status, String::from_utf8(body).expect("text"))
}

#[tokio::test]
async fn the_page_and_its_json_have_the_same_report() {
    let dir = project();
    let report = measure(dir.path()).await;
    let router = page::router(report.clone());
    let (status, html) = get(router.clone(), "/").await;
    assert_eq!(status, 200);
    assert!(html.contains("<td>branchy</td>"), "{html}");
    let (status, json) = get(router.clone(), "/report.json").await;
    assert_eq!(status, 200);
    let json: Value = serde_json::from_str(&json).expect("JSON");
    assert_eq!(json, serde_json::to_value(&report).expect("JSON"));
    assert_eq!(get(router, "/api/polyglot").await.0, 404);
}

#[test]
fn names_from_the_project_are_escaped() {
    let report = DemoReport {
        project: "<script>alert(1)</script>".to_string(),
        pmat_version: "0",
        checks: vec![],
    };
    assert!(!page::html(&report).contains("<script>"));
}

#[test]
fn a_repository_can_be_named_in_four_ways() {
    let url = Some("https://github.com/owner/na.me".to_string());
    assert_eq!(source::clone_url("gh:owner/na.me"), url);
    assert_eq!(source::clone_url("owner/na.me"), url);
    assert_eq!(source::clone_url("https://github.com/owner/na.me"), url);
    let ssh = "git@example.com:owner/name.git";
    assert_eq!(source::clone_url(ssh).as_deref(), Some(ssh));
    for folder in [".", "name", "../name", "a/b/c", "--x/y"] {
        assert_eq!(source::clone_url(folder), None, "{folder}");
    }
}

#[test]
fn a_clone_has_the_history_and_goes_away() {
    let dir = project();
    let url = format!("file://{}", dir.path().display());
    let clone = source::project(None, Some(url), None).expect("a clone");
    let path = clone.path().to_path_buf();
    assert!(path.join("lib.rs").exists() && path.join(".git").exists());
    drop(clone);
    assert!(!path.exists());
}

#[test]
fn a_folder_that_is_not_there_is_an_error() {
    let missing = source::project(Some("/no/such/folder".into()), None, None);
    let error = missing.expect_err("an error").to_string();
    assert!(error.contains("/no/such/folder"), "{error}");
}

#[test]
fn a_format_that_the_demo_does_not_have_is_an_error() {
    let report = DemoReport {
        project: String::new(),
        pmat_version: "0",
        checks: vec![],
    };
    assert!(report.render(&OutputFormat::Csv).is_err());
    assert!(report.render(&OutputFormat::Yaml).is_ok());
}
