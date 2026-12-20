use super::*;

fn mk_repo(wf_name: &str, body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let wf = dir.path().join(".github/workflows");
    std::fs::create_dir_all(&wf).expect("mkdir workflows");
    std::fs::write(wf.join(wf_name), body).expect("write workflow");
    dir
}

#[test]
fn skips_when_no_workflows_exist() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(
        check_cb2163_runner_capabilities(dir.path()).status,
        CheckStatus::Skip
    );
}

#[test]
fn passes_for_capability_and_hosted_labels() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  build:\n    runs-on: [self-hosted, Linux, X64, ci] # host-01\n  rel:\n    runs-on: [self-hosted, release]\n  accel:\n    runs-on: [self-hosted, gpu]\n  arm:\n    runs-on: [self-hosted, arm64]\n  apple:\n    runs-on: [self-hosted, macos]\n  win:\n    runs-on: [self-hosted, windows, x64, ci]\n  cont:\n    runs-on: [self-hosted, ci, docker]\n  hosted:\n    runs-on: ubuntu-latest\n  hosted_mat:\n    strategy:\n      matrix:\n        os: [ubuntu-latest, macos-latest]\n    runs-on: ${{ matrix.os }}\n  dyn:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"ci\"]') }}\n  grp:\n    runs-on: { group: default, labels: [ci] }\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
}

#[test]
fn fails_on_inline_host_or_pool_label() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  build:\n    runs-on: [self-hosted, build-box-01]\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("job 'build'"), "{}", res.message);
}

#[test]
fn fails_on_multiline_sequence_pool_label() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  test:\n    runs-on:\n      - self-hosted\n      - custom-pool\n    steps:\n      - run: echo ok\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("custom-pool"), "{}", res.message);
}

#[test]
fn fails_on_from_json_pool_label_and_non_literal() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  gate:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"special-pool\"]') }}\n  dyn:\n    runs-on: ${{ fromJSON(vars.RUNNER_POOL) }}\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("special-pool"), "{}", res.message);
    assert!(
        res.message.contains("non-literal fromJSON"),
        "{}",
        res.message
    );
}

#[test]
fn fails_on_matrix_and_dynamic_self_hosted_expr() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  mat:\n    strategy:\n      matrix:\n        runner:\n          - [self-hosted, build-box-01]\n    runs-on: ${{ matrix.runner }}\n  mat_scalar:\n    strategy:\n      matrix:\n        runner: [scalar-box-02]\n    runs-on: ${{ matrix.runner }}\n  dyn:\n    runs-on: [self-hosted, ${{ matrix.host }}]\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("scalar-box-02"), "{}", res.message);
    assert!(
        res.message.contains("dynamic expression"),
        "{}",
        res.message
    );
}

#[test]
fn fails_on_plain_string_and_list_without_self_hosted() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  scalar:\n    runs-on: build-box-01\n  no_sh:\n    runs-on: [linux, build-box-02]\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("build-box-02"), "{}", res.message);
}

#[test]
fn fails_on_object_form_pool_label() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  gate:\n    runs-on: { group: pool-a, labels: [pool-gate] }\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("pool-gate"), "{}", res.message);
}
