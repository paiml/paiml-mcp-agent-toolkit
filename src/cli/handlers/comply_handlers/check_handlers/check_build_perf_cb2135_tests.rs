//! Tests for the CB-2135 allow marker in the unconditional heavy-dependency check.
//! Wired into `check_build_perf.rs` as the `cb2135_tests` module.

use super::*;
use crate::test_support::write_file;
use tempfile::TempDir;

fn check_cb2135_3(text: &str, part: &str, absent: &str) {
    let dir = TempDir::new().expect("tempdir");
    write_file(dir.path(), "Cargo.toml", text);
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains(part), "{}", res.message);
    assert!(!res.message.contains(absent), "{}", res.message);
}

/// Guard against over-exemption: a marker naming one dependency must not exempt a
/// different one. Fails on the base commit, which exempts every dependency under a bare
/// marker line; passes with the name-matching rule.
#[test]
fn cb2135_allow_marker_exempts_only_the_dep_it_names() {
    // The marker names tonic; wgpu in the same manifest must still Fail.
    check_cb2135_3("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n", "`wgpu`", "`tonic`");
}

/// Guard against over-exemption: a same-line marker exempts only the dependency on
/// its own line, not the others. Expected to pass before and after the change.
#[test]
fn cb2135_same_line_marker_exempts_only_the_named_dep() {
    check_cb2135_3("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\ntonic = \"0.12\" # cb-2135-allow: tonic\n", "`wgpu`", "`tonic`");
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
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"] # cb-2135-allow: gpu -- intentional\n[dependencies]\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n",
        );
    let pass = check_unconditional_heavy_deps(dir.path());
    assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);
}

#[test]
fn cb2135_dependency_marker_does_not_exempt_a_default_feature_of_the_same_name() {
    // The marker sits in [dependencies] and names `gpu`, so it exempts only the
    // dependency key. The default feature `gpu` is still reported.
    check_cb2135_3("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"]\n[dependencies]\n# cb-2135-allow: gpu -- default feature reviewed\ngpu = { version = \"1.0\", features = [\"otlp\"] }\n", "default feature `gpu`", "`gpu` enables heavy feature");
}

#[test]
fn cb2135_features_marker_does_not_exempt_a_dependency_of_the_same_name() {
    // The marker sits in [features] and names `gpu`, so it exempts only the default
    // feature. The dependency key `gpu` still enables `otlp` and is reported.
    check_cb2135_3("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"] # cb-2135-allow: gpu -- default feature reviewed\n[dependencies]\ngpu = { version = \"1.0\", features = [\"otlp\"] }\n", "`gpu` enables heavy feature `otlp`", "default feature `gpu`");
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

fn check_cb2135_2(text: &str) {
    let dir = TempDir::new().expect("tempdir");
    write_file(dir.path(), "Cargo.toml", text);
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    assert!(res.message.contains("`wgpu`"), "{}", res.message);
}

#[test]
fn cb2135_marker_inside_a_toml_string_is_not_a_comment() {
    check_cb2135_2("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.wgpu]\nversion = \"24\"\ndescription = \"# cb-2135-allow: wgpu -- intentional\"\n");
}

#[test]
fn cb2135_marker_inside_a_multiline_basic_string_is_not_a_comment() {
    check_cb2135_2("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.wgpu]\nversion = \"24\"\ndescription = \"\"\"\n# cb-2135-allow: wgpu\n\"\"\"\n");
}

#[test]
fn cb2135_marker_inside_a_multiline_literal_string_is_not_a_comment() {
    check_cb2135_2("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.wgpu]\nversion = \"24\"\ndescription = '''\n# cb-2135-allow: wgpu\n'''\n");
}

fn check_cb2135(text: &str) {
    let dir = TempDir::new().expect("tempdir");
    write_file(dir.path(), "Cargo.toml", text);
    let res = check_unconditional_heavy_deps(dir.path());
    assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
}

/// Guard against over-rejection by the new string tracking: a comment after the
/// closing `"""` is still a comment. Expected to pass before and after the change.
#[test]
fn cb2135_comment_after_a_multiline_string_close_exempts_the_named_dep() {
    check_cb2135("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.wgpu]\nversion = \"\"\"\n24\n\"\"\" # cb-2135-allow: wgpu\n");
}

#[test]
fn cb2135_escaped_quotes_do_not_close_a_basic_multiline_string() {
    // `\"""` is an escaped quote, so the string is still open on the marker line.
    check_cb2135_2("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.wgpu]\nversion = \"24\"\ndescription = \"\"\"\nx \\\"\"\" y\n# cb-2135-allow: wgpu\n\"\"\"\n");
}

/// Guard against over-rejection by the new string tracking: a single-line
/// `"""..."""` string must not leave string state open for the next line.
/// Expected to pass before and after the change.
#[test]
fn cb2135_single_line_string_leaves_no_state_behind() {
    check_cb2135("[package]\nname = \"demo\"\nversion = \"0.1.0\"\ndescription = \"\"\"one line\"\"\"\n[dependencies]\n# cb-2135-allow: wgpu\nwgpu = \"24\"\n");
}

/// A continuation line of a multi-line array is not a table header, so the marker
/// under `[dependencies]` still exempts `wgpu`.
#[test]
fn cb2135_array_continuation_line_is_not_a_table_header() {
    check_cb2135("[dependencies]\n# cb-2135-allow: wgpu\nx = [\n  [\"a\"],\n]\nwgpu = \"24\"\n");
}

/// The marker follows the array, so the continuation line `["a"],` must not end the
/// `[dependencies]` scope before the marker is read.
#[test]
fn cb2135_array_continuation_line_does_not_end_the_dependencies_scope() {
    check_cb2135("[dependencies]\nx = [\n  [\"a\"],\n]\n# cb-2135-allow: wgpu\nwgpu = \"24\"\n");
}

/// A quoted table header names the same table as its bare form.
#[test]
fn cb2135_quoted_dependencies_header_scopes_its_marker() {
    check_cb2135("[\"dependencies\"]\n# cb-2135-allow: wgpu\nwgpu = \"24\"\n");
}

/// `""""` after `"""a"""` is a closing run: the last three quotes close the string and
/// the first one is content, so the comment after it is still a comment.
#[test]
fn cb2135_basic_multiline_closing_run_of_four_quotes_keeps_the_comment() {
    check_cb2135("[dependencies.wgpu]\ndescription = \"\"\"a\"\"\"\" # cb-2135-allow: wgpu\n");
}

/// The literal form of the closing-run case: `''''` after `'''a'''` keeps the comment.
#[test]
fn cb2135_literal_multiline_closing_run_of_four_quotes_keeps_the_comment() {
    check_cb2135("[dependencies.wgpu]\ndescription = '''a'''' # cb-2135-allow: wgpu\n");
}

/// A quoted table key is one literal name: `["dependencies.wgpu"]` is a table called
/// `dependencies.wgpu`, not the `wgpu` dependency table, and `["features.gpu"]` is not
/// the `gpu` default feature. A marker under either exempts nothing.
#[test]
fn cb2135_quoted_dotted_header_is_one_key_and_exempts_nothing() {
    let dir = TempDir::new().expect("tempdir");
    write_file(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\n[\"dependencies.wgpu\"]\n# cb-2135-allow: wgpu -- reviewed\n",
    );
    let dep = check_unconditional_heavy_deps(dir.path());
    assert_eq!(dep.status, CheckStatus::Fail, "{}", dep.message);
    assert!(dep.message.contains("`wgpu`"), "{}", dep.message);

    write_file(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[features]\ndefault = [\"gpu\"]\n[\"features.gpu\"]\n# cb-2135-allow: gpu -- reviewed\n[dependencies]\n# cb-2135-allow: tonic -- intentional\ntonic = \"0.12\"\n",
    );
    let feat = check_unconditional_heavy_deps(dir.path());
    assert_eq!(feat.status, CheckStatus::Fail, "{}", feat.message);
    assert!(
        feat.message.contains("default feature `gpu`"),
        "{}",
        feat.message
    );
}

/// Whitespace around the dots of a table header is valid TOML, so `[ dependencies . wgpu ]`
/// scopes the marker to `wgpu`.
#[test]
fn cb2135_spaced_dotted_header_scopes_its_marker() {
    check_cb2135("[ dependencies . wgpu ]\n# cb-2135-allow: wgpu -- reviewed\nwgpu = \"24\"\n");
}

/// A quoted name after `dependencies` is the same key as the bare name, so the marker
/// under `[dependencies."wgpu"]` scopes to `wgpu`.
#[test]
fn cb2135_quoted_name_in_dependencies_header_scopes_its_marker() {
    check_cb2135("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.\"wgpu\"]\n# cb-2135-allow: wgpu -- reviewed\nversion = \"24\"\n");
}

/// A trailing comment on a table header is a real comment, so the marker on the header
/// line of `[dependencies.wgpu]` exempts `wgpu`.
#[test]
fn cb2135_marker_on_a_dependency_header_line_scopes_that_dependency() {
    check_cb2135("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies.wgpu] # cb-2135-allow: wgpu -- reviewed\nversion = \"24\"\n");
}

/// `[target.'cfg(unix)'.dependencies.wgpu]` is a target-specific table, not the top-level
/// `[dependencies]` table. A marker under it exempts nothing, so the top-level `wgpu` is
/// still reported.
#[test]
fn cb2135_marker_under_a_target_dependency_header_exempts_nothing() {
    check_cb2135_2("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\n[target.'cfg(unix)'.dependencies.wgpu]\n# cb-2135-allow: wgpu -- reviewed\nversion = \"24\"\n");
}

/// `[[bin]]` is valid TOML, but its header is not a `dependencies` scope that the key
/// parser accepts. A marker under it exempts nothing, and the `[dependencies]` `wgpu` is
/// still reported.
#[test]
fn cb2135_unscoped_array_header_exempts_nothing() {
    check_cb2135_2("[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nwgpu = \"24\"\n[[bin]]\nname = \"tool\"\n# cb-2135-allow: wgpu -- reviewed\n");
}
