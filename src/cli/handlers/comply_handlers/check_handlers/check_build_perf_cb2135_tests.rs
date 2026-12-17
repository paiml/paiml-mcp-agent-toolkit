//! Tests for the CB-2135 allow marker in the unconditional heavy-dependency check.
//! Wired into `check_build_perf.rs` as the `cb2135_tests` module.

use super::*;
use tempfile::TempDir;

fn write_file(root: &Path, rel: &str, content: &str) {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(p, content).expect("write fixture file");
}

#[test]
fn cb2135_allow_marker_exempts_only_the_dep_it_names() {
    let dir = TempDir::new().expect("tempdir");
    // The marker names tonic; wgpu in the same manifest must still Fail.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
    assert!(!res.message.contains("`tonic`"), "{}", res.message);
}

#[test]
fn cb2135_same_line_marker_exempts_only_the_named_dep() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\ntonic = \"0.12\" # cb-2135-allow: tonic\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
    assert!(!res.message.contains("`tonic`"), "{}", res.message);
}

#[test]
fn cb2135_default_feature_check_is_exempted_only_by_a_marker_naming_it() {
    let dir = TempDir::new().expect("tempdir");
    // A marker elsewhere in the file that names a different dep must not
    // switch off the default-feature check.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"]\n[dependencies]\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n",
        );
    let fail = check_unconditional_heavy_deps(dir.path());
    assert_eq!(fail.status, CheckStatus::Fail, "{}", fail.message);
    assert!(
        fail.message.contains("default feature `gpu`"),
        "{}",
        fail.message
    );

    // A marker that names the feature exempts it.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"]\n[dependencies]\n# cb-2135-allow: gpu, tonic -- intentional\ntonic = \"0.12\"\n",
        );
    let pass = check_unconditional_heavy_deps(dir.path());
    assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
}

#[test]
fn cb2135_words_after_the_name_list_exempt_nothing() {
    let dir = TempDir::new().expect("tempdir");
    // `wgpu` appears only in the reason text after the leading name list.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\n# cb-2135-allow: tonic -- wgpu is only used in tests\nwgpu = \"24\"\ntonic = \"0.12\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
    assert!(!res.message.contains("`tonic`"), "{}", res.message);

    // A comma-separated leading list exempts every name in it.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\n# cb-2135-allow: tonic, wgpu\nwgpu = \"24\"\ntonic = \"0.12\"\n",
        );
    let pass = check_unconditional_heavy_deps(dir.path());
    assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
}

#[test]
fn cb2135_reason_without_separator_makes_the_marker_malformed() {
    let dir = TempDir::new().expect("tempdir");
    // Without ` -- `, every comma-separated item must be one name. `wgpu is
    // only used in tests` is not one name, so the marker exempts nothing and
    // wgpu must still be reported.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\n# cb-2135-allow: tonic, wgpu is only used in tests\nwgpu = \"24\"\ntonic = \"0.12\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
    assert!(res.message.contains("`tonic`"), "{}", res.message);
}

#[test]
fn cb2135_marker_inside_a_toml_string_is_not_a_comment() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"# cb-2135-allow: wgpu\"\n[dependencies]\nwgpu = \"24\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
}

#[test]
fn cb2135_marker_inside_a_multiline_basic_string_is_not_a_comment() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"\n# cb-2135-allow: wgpu\n\"\"\"\n[dependencies]\nwgpu = \"24\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
}

#[test]
fn cb2135_marker_inside_a_multiline_literal_string_is_not_a_comment() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = '''\n# cb-2135-allow: wgpu\n'''\n[dependencies]\nwgpu = \"24\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
}

/// Guard against over-rejection by the new string tracking: a comment after the
/// closing `"""` is still a comment. Expected to pass before and after the change.
#[test]
fn cb2135_comment_after_a_multiline_string_close_exempts_the_named_dep() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"\nsome text\n\"\"\" # cb-2135-allow: wgpu\n[dependencies]\nwgpu = \"24\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
}

#[test]
fn cb2135_escaped_quotes_do_not_close_a_basic_multiline_string() {
    let dir = TempDir::new().expect("tempdir");
    // `\"""` is an escaped quote, so the string is still open on the marker line.
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"\nx \\\"\"\" y\n# cb-2135-allow: wgpu\n\"\"\"\n[dependencies]\nwgpu = \"24\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
}

/// Guard against over-rejection by the new string tracking: a single-line
/// `"""..."""` string must not leave string state open for the next line.
/// Expected to pass before and after the change.
#[test]
fn cb2135_single_line_string_leaves_no_state_behind() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"one line\"\"\"\n# cb-2135-allow: wgpu\n[dependencies]\nwgpu = \"24\"\n",
        );
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
}
