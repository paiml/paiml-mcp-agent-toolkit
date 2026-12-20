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
fn passes_for_capability_hosted_and_ignores_dotfiles_and_non_yaml() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  build:\n    runs-on: [self-hosted, Linux, X64, ci] # host-01\n  rel:\n    runs-on: [self-hosted, release]\n  accel:\n    runs-on: [self-hosted, gpu]\n  arm:\n    runs-on: [self-hosted, arm64]\n  apple:\n    runs-on: [self-hosted, macos]\n  win:\n    runs-on: [self-hosted, windows, x64, ci]\n  cont:\n    runs-on: [self-hosted, ci, docker]\n  hosted:\n    runs-on: ubuntu-latest\n  hosted_mat:\n    strategy:\n      matrix:\n        os: [ubuntu-latest, macos-latest]\n    runs-on: ${{ matrix.os }}\n  dyn:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"ci\"]') }}\n  grp:\n    runs-on: { labels: [ci] }\n",
    );
    let wf = dir.path().join(".github/workflows");
    std::fs::write(
        wf.join("extra.yaml"),
        "name: e\non: [push]\njobs:\n  ok:\n    runs-on: windows-2022\n",
    )
    .expect("write extra.yaml");
    std::fs::write(
        wf.join(".hidden.yml"),
        "name: h\non: [push]\njobs:\n  bad:\n    runs-on: build-box-01\n",
    )
    .expect("write .hidden.yml");
    std::fs::write(
        wf.join("README.txt"),
        "jobs:\n  bad:\n    runs-on: build-box-01\n",
    )
    .expect("write README.txt");
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    assert!(res.message.contains("2 workflows"), "{}", res.message);
}

#[test]
fn fails_on_hosted_prefix_spoofing() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  a:\n    runs-on: macos-mini-01\n  b:\n    runs-on: [windows-build-02]\n  c:\n    runs-on: ubuntu-build-box-01\n  d:\n    runs-on: [ubuntu-latest, ubuntu-pool-7]\n  e:\n    strategy:\n      matrix:\n        os: [windows-box-02]\n    runs-on: ${{ matrix.os }}\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    for bad in [
        "macos-mini-01",
        "windows-build-02",
        "ubuntu-build-box-01",
        "ubuntu-pool-7",
        "windows-box-02",
    ] {
        assert!(res.message.contains(bad), "missing {bad}: {}", res.message);
    }
}

#[test]
fn fails_on_inline_and_multiline_pool_labels() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  build:\n    runs-on: [self-hosted, build-box-01]\n  test:\n    runs-on:\n      - self-hosted\n      - custom-pool\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("custom-pool"), "{}", res.message);
}

#[test]
fn fails_on_from_json_non_array_non_literal_and_trailing_fallback() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  a:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"special-pool\"]') }}\n  b:\n    runs-on: ${{ fromJSON(vars.RUNNER_POOL) }}\n  c:\n    runs-on: ${{ fromJSON('\"build-box-01\"') }}\n  d:\n    runs-on: ${{ fromJSON('{\"group\":\"pool\"}') }}\n  e:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"ci\"]') || 'build-box-02' }}\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("special-pool"), "{}", res.message);
    assert!(
        res.message.contains("non-literal fromJSON"),
        "{}",
        res.message
    );
    assert!(
        res.message.contains("non-array fromJSON"),
        "{}",
        res.message
    );
    assert!(res.message.contains("trailing fallback"), "{}", res.message);
}

#[test]
fn fails_on_matrix_scalar_object_and_dynamic_expr() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  mat:\n    strategy:\n      matrix:\n        runner:\n          - [self-hosted, build-box-01]\n    runs-on: ${{ matrix.runner }}\n  mat_scalar:\n    strategy:\n      matrix:\n        runner: [scalar-box-02]\n    runs-on: ${{ matrix.runner }}\n  mat_obj:\n    strategy:\n      matrix:\n        runner: [{ os: build-box-03 }]\n    runs-on: ${{ matrix.runner }}\n  dyn:\n    runs-on: [self-hosted, ${{ matrix.host }}]\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("scalar-box-02"), "{}", res.message);
    assert!(
        res.message.contains("unsupported runs-on"),
        "{}",
        res.message
    );
    assert!(
        res.message.contains("dynamic expression"),
        "{}",
        res.message
    );
}

#[test]
fn fails_on_plain_string_list_without_sh_object_group_and_reusable_uses() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  scalar:\n    runs-on: build-box-01\n  no_sh:\n    runs-on: [linux, build-box-02]\n  grp_only:\n    runs-on: { group: build-box-03 }\n  grp_and_ci:\n    runs-on: { group: pool-a, labels: [ci] }\n  reusable:\n    uses: org/repo/.github/workflows/ci.yml@main\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("build-box-02"), "{}", res.message);
    assert!(res.message.contains("pins runner group"), "{}", res.message);
    assert!(res.message.contains("missing labels"), "{}", res.message);
    assert!(res.message.contains("reusable uses:"), "{}", res.message);
}

#[test]
fn fails_closed_on_unparseable_workflow_yaml() {
    let dir = mk_repo("bad.yml", "jobs:\n  broken: [unclosed\n");
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("bad.yml"), "{}", res.message);
}
