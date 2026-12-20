use super::{check_cb2163_runner_capabilities, S as CheckStatus, V as Severity};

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
    // Empty .github/workflows dir and a subdir named *.yml must both skip (kills then_some & is_file mutants)
    let wf = dir.path().join(".github/workflows");
    std::fs::create_dir_all(&wf).expect("mkdir workflows");
    assert_eq!(
        check_cb2163_runner_capabilities(dir.path()).status,
        CheckStatus::Skip
    );
    std::fs::create_dir_all(wf.join("sub.yml")).expect("mkdir sub.yml");
    assert_eq!(
        check_cb2163_runner_capabilities(dir.path()).status,
        CheckStatus::Skip
    );
}

#[test]
fn passes_for_capability_hosted_and_ignores_dotfiles_and_non_yaml() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  build:\n    runs-on: [self-hosted, Linux, X64, ci] # host-01\n  rel:\n    runs-on: [self-hosted, release]\n  accel:\n    runs-on: [self-hosted, gpu]\n  arm:\n    runs-on: [self-hosted, arm64]\n  apple:\n    runs-on: [self-hosted, macos]\n  win:\n    runs-on: [self-hosted, windows, x64, ci]\n  cont:\n    runs-on: [self-hosted, ci, docker]\n  hosted:\n    runs-on: ubuntu-latest\n  hosted_mat:\n    strategy:\n      matrix:\n        os: [ubuntu-latest, ubuntu-24.04-arm, ubuntu-22.04-arm, macos-latest, macos-15-intel, macos-14-large, macos-13-large, windows-2025, windows-11-arm]\n    runs-on: ${{ matrix.os }}\n  dyn:\n    runs-on: ${{ (startsWith(github.event_name, 'pull_request') && github.event.pull_request.head.repo.full_name != github.repository) && fromJSON('[\"ubuntu-latest\"]') || fromJSON('[\"self-hosted\",\"ci\"]') }}\n  grp:\n    runs-on: { labels: [ci] }\n",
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
fn warns_on_hosted_prefix_spoofing() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  a:\n    runs-on: macos-mini-01\n  b:\n    runs-on: [windows-build-02]\n  c:\n    runs-on: ubuntu-build-box-01\n  d:\n    runs-on: [ubuntu-latest, ubuntu-pool-7]\n  e:\n    strategy:\n      matrix:\n        os: [windows-box-02]\n    runs-on: ${{ matrix.os }}\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn);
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
fn warns_on_inline_and_multiline_pool_labels() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  build:\n    runs-on: [self-hosted, build-box-01]\n  test:\n    runs-on:\n      - self-hosted\n      - custom-pool\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("custom-pool"), "{}", res.message);
}

#[test]
fn warns_on_from_json_non_array_non_literal_and_trailing_fallback() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  a:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"special-pool\"]') }}\n  b:\n    runs-on: ${{ fromJSON(vars.RUNNER_POOL) }}\n  c:\n    runs-on: ${{ fromJSON('\"build-box-01\"') }}\n  d:\n    runs-on: ${{ fromJSON('{\"group\":\"pool\"}') }}\n  e:\n    runs-on: ${{ fromJSON('[\"self-hosted\",\"ci\"]') || 'build-box-02' }}\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn);
    assert!(res.message.contains("special-pool"), "{}", res.message);
    assert!(
        res.message.contains("non-literal/non-array fromJSON"),
        "{}",
        res.message
    );
    assert!(res.message.contains("job 'e'"), "{}", res.message);
}

#[test]
fn warns_on_from_json_leading_operands_and_literal_affixes() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  lead_var:\n    runs-on: ${{ vars.POOL || fromJSON('[\"self-hosted\",\"ci\"]') }}\n  lead_lit:\n    runs-on: ${{ 'build-box-01' || fromJSON('[\"ci\"]') }}\n  prefix:\n    runs-on: macos-mini-01-${{ fromJSON('[\"ci\"]') }}\n  suffix:\n    runs-on: ${{ fromJSON('[\"ci\"]') }}-evil\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
    for job in ["lead_var", "lead_lit", "prefix", "suffix"] {
        assert!(res.message.contains(job), "missing {job}: {}", res.message);
    }
}

#[test]
fn warns_on_matrix_include_and_empty_runs_on() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  inc:\n    strategy:\n      matrix:\n        os: [ubuntu-latest]\n        include:\n          - os: windows-box-02\n          - os: macos-mini-01\n    runs-on: ${{ matrix.os }}\n  empty_mat:\n    strategy:\n      matrix:\n        os: []\n    runs-on: ${{ matrix.os }}\n  dyn_inc:\n    strategy:\n      matrix:\n        os: [ubuntu-latest]\n        include: ${{ fromJSON(vars.X) }}\n    runs-on: ${{ matrix.os }}\n  empty_ro:\n    runs-on: []\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
    for needle in [
        "windows-box-02",
        "macos-mini-01",
        "empty_mat",
        "non-array matrix.include",
        "empty_ro",
    ] {
        assert!(
            res.message.contains(needle),
            "missing {needle}: {}",
            res.message
        );
    }
}

#[test]
fn warns_closed_when_workflows_path_is_not_readable_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gh = dir.path().join(".github");
    std::fs::create_dir_all(&gh).expect("mkdir .github");
    std::fs::write(gh.join("workflows"), "not a directory").expect("write file");
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
    assert!(res.message.contains(".github/workflows"), "{}", res.message);
}

#[test]
fn warns_on_matrix_scalar_object_and_dynamic_expr() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  mat:\n    strategy:\n      matrix:\n        runner:\n          - [self-hosted, build-box-01]\n    runs-on: ${{ matrix.runner }}\n  mat_scalar:\n    strategy:\n      matrix:\n        runner: [scalar-box-02]\n    runs-on: ${{ matrix.runner }}\n  mat_obj:\n    strategy:\n      matrix:\n        runner: [{ os: build-box-03 }]\n    runs-on: ${{ matrix.runner }}\n  dyn:\n    runs-on: [self-hosted, ${{ matrix.host }}]\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("scalar-box-02"), "{}", res.message);
    assert!(
        res.message.contains("unsupported runs-on"),
        "{}",
        res.message
    );
    assert!(
        res.message.contains("non-capability label"),
        "{}",
        res.message
    );
    assert!(res.message.contains("job 'dyn'"), "{}", res.message);
}

#[test]
fn warns_on_plain_string_list_without_sh_object_group_and_reusable_uses() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  scalar:\n    runs-on: build-box-01\n  no_sh:\n    runs-on: [linux, build-box-02]\n  grp_only:\n    runs-on: { group: build-box-03 }\n  grp_and_ci:\n    runs-on: { group: pool-a, labels: [ci] }\n  reusable:\n    uses: org/repo/.github/workflows/ci.yml@main\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn);
    assert!(res.message.contains("build-box-01"), "{}", res.message);
    assert!(res.message.contains("build-box-02"), "{}", res.message);
    assert!(res.message.contains("pins runner group"), "{}", res.message);
    assert!(res.message.contains("missing labels"), "{}", res.message);
    assert!(res.message.contains("reusable uses:"), "{}", res.message);
}

#[test]
fn warns_closed_on_unparseable_workflow_yaml() {
    let dir = mk_repo("bad.yml", "jobs:\n  broken: [unclosed\n");
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
    assert_eq!(res.severity, Severity::Warning, "{}", res.message);
    assert!(res.message.contains("bad.yml"), "{}", res.message);
}

#[test]
fn warns_on_dynamic_expr_and_non_mapping_job() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  dyn_var:\n    runs-on: ${{ vars.POOL }}\n  dyn_pfx:\n    runs-on: prefix-${{ matrix.os }}\n  dyn_nomat:\n    runs-on: ${{ matrix.os }}\n  non_map:\n    - runs-on: build-box-01\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
    assert_eq!(res.severity, Severity::Warning, "{}", res.message);
    for needle in [
        "job 'dyn_var' uses dynamic expression in runs-on",
        "job 'dyn_pfx' uses dynamic expression in runs-on",
        "job 'dyn_nomat' uses dynamic expression in runs-on",
        "job 'non_map' is not a mapping",
    ] {
        assert!(
            res.message.contains(needle),
            "missing {needle}: {}",
            res.message
        );
    }
}

#[test]
fn warns_closed_on_non_mapping_jobs_and_non_array_matrix_key_with_include() {
    let dir_list = mk_repo("list.yml", "name: ci\non: [push]\njobs:\n  - build\n");
    let r_list = check_cb2163_runner_capabilities(dir_list.path());
    assert_eq!(r_list.status, CheckStatus::Warn, "{}", r_list.message);
    assert_eq!(r_list.severity, Severity::Warning, "{}", r_list.message);
    assert!(
        r_list.message.contains("missing or non-mapping jobs"),
        "{}",
        r_list.message
    );

    let dir_null = mk_repo("null.yml", "name: ci\non: [push]\njobs: null\n");
    let r_null = check_cb2163_runner_capabilities(dir_null.path());
    assert_eq!(r_null.status, CheckStatus::Warn, "{}", r_null.message);
    assert!(
        r_null.message.contains("missing or non-mapping jobs"),
        "{}",
        r_null.message
    );

    let dir_mat = mk_repo(
        "mat.yml",
        "name: ci\non: [push]\njobs:\n  a:\n    strategy:\n      matrix:\n        os: ${{ fromJSON(vars.OS) }}\n        include:\n          - os: [self-hosted, ci]\n    runs-on: ${{ matrix.os }}\n",
    );
    let r_mat = check_cb2163_runner_capabilities(dir_mat.path());
    assert_eq!(r_mat.status, CheckStatus::Warn, "{}", r_mat.message);
    assert_eq!(r_mat.severity, Severity::Warning, "{}", r_mat.message);
    assert!(
        r_mat.message.contains("non-array matrix.os"),
        "{}",
        r_mat.message
    );
}

#[test]
fn warns_on_from_json_prefix_multi_expr_and_missing_runs_on() {
    let dir = mk_repo(
        "ci.yml",
        "name: ci\non: [push]\njobs:\n  pfx_in:\n    runs-on: ${{ 'build-box-01' fromJSON('[\"ci\"]') }}\n  multi:\n    runs-on: ${{ 'build-box-01' }} ${{ fromJSON('[\"ci\"]') }}\n  no_ro:\n    steps: []\n",
    );
    let res = check_cb2163_runner_capabilities(dir.path());
    assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
    assert_eq!(res.severity, Severity::Warning, "{}", res.message);
    for needle in [
        "job 'pfx_in' uses non-literal/non-array fromJSON",
        "job 'multi' has literal text around fromJSON",
        "job 'no_ro' missing runs-on",
    ] {
        assert!(
            res.message.contains(needle),
            "missing {needle}: {}",
            res.message
        );
    }
}
