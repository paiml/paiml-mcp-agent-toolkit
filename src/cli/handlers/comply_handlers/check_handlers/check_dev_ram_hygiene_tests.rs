#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod dev_ram_hygiene_tests {
    use super::*;
    use crate::models::comply_config::{CheckSeverity, ComplyConfig};
    use tempfile::TempDir;

    fn write_file(root: &Path, rel: &str, content: &str) {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(p, content).expect("write fixture file");
    }

    fn bin_crate(manifest_extra: &str) -> TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            &format!(
                "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n{manifest_extra}"
            ),
        );
        write_file(dir.path(), "src/main.rs", "fn main() {}\n");
        dir
    }

    // ── Skip / Applicability ─────────────────────────────────────────────────

    #[test]
    fn non_rust_repo_skips_all_four_checks() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(dir.path(), "README.md", "# Python project\n");

        for check in [
            check_dev_ram_dwarf_hygiene(dir.path()),
            check_dev_ram_codegen_hygiene(dir.path()),
            check_dev_ram_ci_parity(dir.path()),
            check_dev_ram_fixture_hygiene(dir.path()),
        ] {
            assert_eq!(
                check.status,
                CheckStatus::Skip,
                "{}: {}",
                check.name,
                check.message
            );
        }
    }

    #[test]
    fn workspace_member_crate_skips_profile_checks() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/sub\"]\n",
        );
        write_file(
            dir.path(),
            "crates/sub/Cargo.toml",
            "[package]\nname = \"sub\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(dir.path(), "crates/sub/src/main.rs", "fn main() {}\n");

        let sub = dir.path().join("crates/sub");
        assert_eq!(check_dev_ram_dwarf_hygiene(&sub).status, CheckStatus::Skip);
        assert_eq!(
            check_dev_ram_codegen_hygiene(&sub).status,
            CheckStatus::Skip
        );
        assert_eq!(check_dev_ram_ci_parity(&sub).status, CheckStatus::Skip);

        // Glob pattern `crates/*` matches direct member, while standalone crate
        // outside `members` must NOT be skipped.
        let glob_ws = tempfile::tempdir().expect("tempdir");
        write_file(
            glob_ws.path(),
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n",
        );
        write_file(
            glob_ws.path(),
            "crates/member/Cargo.toml",
            "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(
            glob_ws.path(),
            "crates/member/src/main.rs",
            "fn main() {}\n",
        );
        write_file(
            glob_ws.path(),
            "standalone/tool/Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(
            glob_ws.path(),
            "standalone/tool/src/main.rs",
            "fn main() {}\n",
        );
        assert_eq!(
            check_dev_ram_dwarf_hygiene(&glob_ws.path().join("crates/member")).status,
            CheckStatus::Skip
        );
        assert_eq!(
            check_dev_ram_dwarf_hygiene(&glob_ws.path().join("standalone/tool")).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn small_library_crate_skips_dwarf_hygiene_gate() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"tiny-lib\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(dir.path(), "src/lib.rs", "pub fn ok() -> u32 { 1 }\n");

        let res = check_dev_ram_dwarf_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Skip, "{}", res.message);
    }

    #[test]
    fn corrupt_cargo_toml_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(dir.path(), "Cargo.toml", "not valid toml = = = [\n");

        assert_eq!(
            check_dev_ram_dwarf_hygiene(dir.path()).status,
            CheckStatus::Fail
        );
        assert_eq!(
            check_dev_ram_codegen_hygiene(dir.path()).status,
            CheckStatus::Fail
        );
        assert_eq!(
            check_dev_ram_ci_parity(dir.path()).status,
            CheckStatus::Fail
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(dir.path()).status,
            CheckStatus::Fail
        );

        let bad_ast = bin_crate("");
        write_file(
            bad_ast.path(),
            "tests/broken.rs",
            "#[test]\nfn broken( { let _ = vec![0u8; 10];\n",
        );
        let ast_res = check_dev_ram_fixture_hygiene(bad_ast.path());
        assert_eq!(ast_res.status, CheckStatus::Warn, "{}", ast_res.message);
        assert!(
            ast_res.message.contains("tests/broken.rs"),
            "{}",
            ast_res.message
        );

        let bad_utf8 = bin_crate("");
        fs::create_dir_all(bad_utf8.path().join("tests")).expect("create tests dir");
        fs::write(
            bad_utf8.path().join("tests/non_utf8.rs"),
            [0xFF, 0xFE, 0x00],
        )
        .expect("write non-utf8");
        let utf8_res = check_dev_ram_fixture_hygiene(bad_utf8.path());
        assert_eq!(utf8_res.status, CheckStatus::Warn, "{}", utf8_res.message);
        assert!(
            utf8_res.message.contains("tests/non_utf8.rs"),
            "{}",
            utf8_res.message
        );
    }

    // ── CB-2130: Dev/Test DWARF Hygiene ──────────────────────────────────────

    #[test]
    fn cb2130_fails_on_rmedia_pmat_baseline_missing_dev_profile() {
        let dir = bin_crate("");
        let res = check_dev_ram_dwarf_hygiene(dir.path());
        assert_eq!(res.name, CB2130_NAME);
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("[profile.dev]"), "{}", res.message);
        assert!(res.message.contains("Remediation:"), "{}", res.message);
    }

    #[test]
    fn cb2130_fails_on_bashrs_explicit_full_dwarf() {
        let dir = bin_crate("[profile.dev]\ndebug = true\n[profile.test]\ndebug = true\n");
        let res = check_dev_ram_dwarf_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("full DWARF"), "{}", res.message);
    }

    #[test]
    fn cb2130_fails_on_numeric_or_limited_dwarf() {
        for val in ["2", "\"full\"", "1", "\"limited\""] {
            let dir = bin_crate(&format!("[profile.dev]\ndebug = {val}\n"));
            let res = check_dev_ram_dwarf_hygiene(dir.path());
            assert_eq!(res.status, CheckStatus::Fail, "val={val}: {}", res.message);
        }
    }

    #[test]
    fn cb2130_fails_on_aprender_whisper_line_tables_without_dep_override() {
        let dir = bin_crate("[profile.dev]\ndebug = \"line-tables-only\"\n");
        let res = check_dev_ram_dwarf_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(
            res.message.contains("[profile.dev.package.\"*\"]"),
            "{}",
            res.message
        );
    }

    #[test]
    fn cb2130_fails_when_test_profile_re_enables_full_dwarf() {
        let dir = bin_crate("[profile.dev]\ndebug = 0\n[profile.test]\ndebug = 2\n");
        let res = check_dev_ram_dwarf_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("[profile.test]"), "{}", res.message);
    }

    #[test]
    fn cb2130_fails_when_wildcard_dep_debug_is_nonzero() {
        let dir = bin_crate(
            "[profile.dev]\ndebug = \"line-tables-only\"\n\
             [profile.dev.package.\"*\"]\ndebug = 1\n",
        );
        let res = check_dev_ram_dwarf_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    }

    #[test]
    fn cb2130_triggers_on_large_workspace_and_large_lockfile() {
        let ws = tempfile::tempdir().expect("tempdir");
        write_file(
            ws.path(),
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n",
        );
        for i in 0..5 {
            write_file(
                ws.path(),
                &format!("crates/m{i}/Cargo.toml"),
                &format!("[package]\nname = \"m{i}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            );
            write_file(
                ws.path(),
                &format!("crates/m{i}/src/lib.rs"),
                "pub fn x() {}\n",
            );
        }
        assert_eq!(
            check_dev_ram_dwarf_hygiene(ws.path()).status,
            CheckStatus::Fail
        );

        let lock_dir = tempfile::tempdir().expect("tempdir");
        write_file(
            lock_dir.path(),
            "Cargo.toml",
            "[package]\nname = \"biglib\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(lock_dir.path(), "src/lib.rs", "pub fn y() {}\n");
        let mut lock = String::new();
        for i in 0..55 {
            lock.push_str(&format!(
                "[[package]]\nname = \"dep{i}\"\nversion = \"0.1.0\"\n\n"
            ));
        }
        write_file(lock_dir.path(), "Cargo.lock", &lock);
        assert_eq!(
            check_dev_ram_dwarf_hygiene(lock_dir.path()).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn cb2130_passes_on_remediated_manifests() {
        let line_tables = bin_crate(
            "[profile.dev]\ndebug = \"line-tables-only\"\nincremental = false\n\
             [profile.dev.package.\"*\"]\ndebug = 0\n\
             [profile.test.package.\"*\"]\ndebug = 0\n",
        );
        let res = check_dev_ram_dwarf_hygiene(line_tables.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);

        for zero in ["0", "false", "\"none\""] {
            let dir = bin_crate(&format!("[profile.dev]\ndebug = {zero}\n"));
            let res = check_dev_ram_dwarf_hygiene(dir.path());
            assert_eq!(
                res.status,
                CheckStatus::Pass,
                "zero={zero}: {}",
                res.message
            );
        }
    }

    // ── CB-2131: Dev/Test Codegen & Opt-Level Hygiene ────────────────────────

    #[test]
    fn cb2131_fails_on_bashrs_codegen_units_1() {
        let dir = bin_crate("[profile.test]\ncodegen-units = 1\n");
        let res = check_dev_ram_codegen_hygiene(dir.path());
        assert_eq!(res.name, CB2131_NAME);
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("codegen-units = 1"), "{}", res.message);
    }

    #[test]
    fn cb2131_fails_on_pmat_ruchy_codegen_units_256() {
        let dir = bin_crate("[profile.test]\ncodegen-units = 256\nincremental = true\n");
        let res = check_dev_ram_codegen_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("256"), "{}", res.message);
    }

    #[test]
    fn cb2131_fails_on_whisper_blanket_test_opt_level() {
        let dir = bin_crate("[profile.test]\nopt-level = 1\n");
        let res = check_dev_ram_codegen_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("opt-level >= 1"), "{}", res.message);

        let dir_s = bin_crate("[profile.dev]\nopt-level = \"s\"\n");
        assert_eq!(
            check_dev_ram_codegen_hygiene(dir_s.path()).status,
            CheckStatus::Fail
        );

        let dir_wild = bin_crate("[profile.test.package.\"*\"]\nopt-level = 2\n");
        assert_eq!(
            check_dev_ram_codegen_hygiene(dir_wild.path()).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn cb2131_fails_on_dev_or_test_lto() {
        let dir = bin_crate("[profile.dev]\nlto = \"thin\"\n");
        let res = check_dev_ram_codegen_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    }

    #[test]
    fn cb2131_passes_with_scoped_hot_crate_or_documented_carveout() {
        let scoped = bin_crate(
            "[profile.dev]\ndebug = \"line-tables-only\"\nincremental = false\n\
             [profile.dev.package.\"*\"]\ndebug = 0\n\
             [profile.dev.package.image]\nopt-level = 3\n\
             [profile.test]\nopt-level = 0\nlto = false\nincremental = false\n\
             [profile.test.package.\"*\"]\nopt-level = 0\ndebug = 0\n",
        );
        let res = check_dev_ram_codegen_hygiene(scoped.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);

        let carveout = bin_crate(
            "[profile.test]\n# cb-2131-allow: SIMD FFT kernel tests time out at opt-level 0\nopt-level = 1\n",
        );
        let res_c = check_dev_ram_codegen_hygiene(carveout.path());
        assert_eq!(res_c.status, CheckStatus::Pass, "{}", res_c.message);

        // Carve-out in `[profile.test]` must NOT excuse `[profile.dev]` or wildcard deps.
        let cross_section = bin_crate(
            "[profile.test]\n# cb-2131-allow: SIMD FFT\nopt-level = 1\n\
             [profile.dev]\nopt-level = 1\n",
        );
        let res_cross = check_dev_ram_codegen_hygiene(cross_section.path());
        assert_eq!(res_cross.status, CheckStatus::Fail, "{}", res_cross.message);
        assert!(
            res_cross.message.contains("[profile.dev]"),
            "{}",
            res_cross.message
        );

        // Undocumented `# dev-ram-allow:` alias must NOT be accepted.
        let legacy_alias = bin_crate(
            "[profile.test]\n# dev-ram-allow: legacy undocumented marker\nopt-level = 1\n",
        );
        assert_eq!(
            check_dev_ram_codegen_hygiene(legacy_alias.path()).status,
            CheckStatus::Fail
        );
    }

    // ── CB-2132: CI-vs-Dev Profile Parity ────────────────────────────────────

    #[test]
    fn cb2132_skips_without_workflows_and_passes_without_ci_overrides() {
        let dir = bin_crate("");
        assert_eq!(
            check_dev_ram_ci_parity(dir.path()).status,
            CheckStatus::Skip
        );

        write_file(
            dir.path(),
            ".github/workflows/ci.yml",
            "name: CI\n# CARGO_PROFILE_DEV_DEBUG: 0\njobs:\n  test:\n    runs-on: ubuntu-latest\n",
        );
        assert_eq!(
            check_dev_ram_ci_parity(dir.path()).status,
            CheckStatus::Pass
        );
    }

    #[test]
    fn cb2132_fails_on_pmat_rmedia_ci_vs_dev_skew() {
        let dir = bin_crate("[profile.test]\nopt-level = 0\n");
        write_file(
            dir.path(),
            ".github/workflows/ci.yml",
            "name: CI\nenv:\n  CARGO_PROFILE_DEV_DEBUG: 0\n  CARGO_PROFILE_TEST_DEBUG: 0\n",
        );
        let res = check_dev_ram_ci_parity(dir.path());
        assert_eq!(res.name, CB2132_NAME);
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("ci.yml"), "{}", res.message);
    }

    #[test]
    fn cb2132_catches_inline_shell_override_and_passes_when_aligned() {
        let dir = bin_crate("[profile.dev]\ndebug = 0\n[profile.test]\ndebug = 2\n");
        write_file(
            dir.path(),
            ".github/workflows/test.yml",
            "jobs:\n  t:\n    steps:\n      - run: CARGO_PROFILE_TEST_DEBUG=0 cargo test\n",
        );
        assert_eq!(
            check_dev_ram_ci_parity(dir.path()).status,
            CheckStatus::Fail
        );

        let aligned = bin_crate(
            "[profile.dev]\ndebug = \"line-tables-only\"\n\
             [profile.dev.package.\"*\"]\ndebug = 0\n",
        );
        write_file(
            aligned.path(),
            ".github/workflows/ci.yml",
            "env:\n  CARGO_PROFILE_DEV_DEBUG: 0\n  CARGO_PROFILE_TEST_DEBUG: 0\n",
        );
        let res = check_dev_ram_ci_parity(aligned.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[test]
    fn cb2132_scans_actions_makefile_scripts_and_respects_quoted_yaml_hashes() {
        let action_dir = bin_crate("");
        write_file(
            action_dir.path(),
            ".github/actions/build/action.yml",
            "runs:\n  steps:\n    - run: CARGO_PROFILE_DEV_DEBUG=0 cargo build\n",
        );
        let action_res = check_dev_ram_ci_parity(action_dir.path());
        assert_eq!(action_res.status, CheckStatus::Fail, "{}", action_res.message);
        assert!(
            action_res.message.contains("action.yml"),
            "{}",
            action_res.message
        );

        let make_dir = bin_crate("");
        write_file(
            make_dir.path(),
            "Makefile",
            "test:\n\tCARGO_PROFILE_TEST_DEBUG=0 cargo test\n",
        );
        let make_res = check_dev_ram_ci_parity(make_dir.path());
        assert_eq!(make_res.status, CheckStatus::Fail, "{}", make_res.message);
        assert!(
            make_res.message.contains("Makefile"),
            "{}",
            make_res.message
        );

        let script_dir = bin_crate("");
        write_file(
            script_dir.path(),
            "scripts/ci.sh",
            "#!/usr/bin/env bash\nexport CARGO_PROFILE_DEV_DEBUG=0\n",
        );
        let script_res = check_dev_ram_ci_parity(script_dir.path());
        assert_eq!(script_res.status, CheckStatus::Fail, "{}", script_res.message);
        assert!(
            script_res.message.contains("scripts/ci.sh"),
            "{}",
            script_res.message
        );

        assert_eq!(
            strip_yaml_comment("run: echo \"a # b\" && CARGO_PROFILE_DEV_DEBUG=0 # trailing"),
            "run: echo \"a # b\" && CARGO_PROFILE_DEV_DEBUG=0"
        );
        assert_eq!(
            strip_yaml_comment("run: echo 'x # y' && CARGO_PROFILE_TEST_DEBUG=0"),
            "run: echo 'x # y' && CARGO_PROFILE_TEST_DEBUG=0"
        );
        let quoted_dir = bin_crate("");
        write_file(
            quoted_dir.path(),
            ".github/workflows/ci.yml",
            "jobs:\n  t:\n    steps:\n      - run: echo \"section # 1\" && CARGO_PROFILE_DEV_DEBUG=0 cargo test\n",
        );
        let quoted_res = check_dev_ram_ci_parity(quoted_dir.path());
        assert_eq!(
            quoted_res.status,
            CheckStatus::Fail,
            "{}",
            quoted_res.message
        );
    }

    // ── CB-2133: Test Fixture Memory Hygiene ─────────────────────────────────

    #[test]
    fn cb2133_warns_on_repeated_large_vec_allocations() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/heavy.rs",
            "#[test]\nfn a() { let _ = vec![0u8; 2_000_000]; }\n\
             #[test]\nfn b() { let _ = vec![0.0f32; 4096 * 512]; }\n\
             #[test]\nfn c() { let _ = vec![0u8; 1 << 20]; }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.name, CB2133_NAME);
        assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
        assert!(
            res.message.contains("3 separate #[test]"),
            "{}",
            res.message
        );
    }

    #[test]
    fn cb2133_fails_on_single_realizar_extreme_vec_allocation() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/realizar_bomb.rs",
            "#[test]\nfn llama2_embedding_bomb() { let _ = vec![0.0f32; 32000 * 2048]; }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.name, CB2133_NAME);
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(
            res.message.contains("llama2_embedding_bomb"),
            "{}",
            res.message
        );
        assert!(res.message.contains("65536000"), "{}", res.message);

        let triple = bin_crate("");
        write_file(
            triple.path(),
            "tests/triple_bomb.rs",
            "#[test]\nfn big_weights() { let _ = vec![0u8; 32000 * 4096 * 2]; }\n",
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(triple.path()).status,
            CheckStatus::Fail
        );

        let via_locals = bin_crate("");
        write_file(
            via_locals.path(),
            "tests/local_dims.rs",
            "#[test]\nfn via_dims() {\n\
                 let vocab_size = 32000;\n\
                 let hidden_dim = 2048;\n\
                 let _ = vec![0.0f32; vocab_size * hidden_dim];\n\
             }\n",
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(via_locals.path()).status,
            CheckStatus::Fail
        );

        let cast_paren = bin_crate("");
        write_file(
            cast_paren.path(),
            "tests/cast_paren.rs",
            "#[test]\nfn cast_bomb() { let _ = vec![0u8; (1024 * 1024 * 16) as usize]; }\n",
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(cast_paren.path()).status,
            CheckStatus::Fail
        );

        let cfg_test_helper = bin_crate("");
        write_file(
            cfg_test_helper.path(),
            "src/helper_bomb.rs",
            "#[cfg(test)]\nmod tests {\n\
                 fn make_huge_weights() -> Vec<f32> { vec![0.0f32; 32000 * 2048] }\n\
                 #[test]\nfn uses_helper() { let _ = make_huge_weights(); }\n\
             }\n",
        );
        let helper_res = check_dev_ram_fixture_hygiene(cfg_test_helper.path());
        assert_eq!(
            helper_res.status,
            CheckStatus::Fail,
            "{}",
            helper_res.message
        );
        assert!(
            helper_res.message.contains("make_huge_weights"),
            "{}",
            helper_res.message
        );
    }

    #[test]
    fn cb2133_passes_when_extreme_test_carries_cb2133_allow_comment() {
        let above = bin_crate("");
        write_file(
            above.path(),
            "tests/allowed_above.rs",
            "// cb-2133-allow: spec-locked Llama-2 shape\n\
             #[test]\nfn llama2_shape() { let _ = vec![0.0f32; 32000 * 2048]; }\n",
        );
        let res_above = check_dev_ram_fixture_hygiene(above.path());
        assert_eq!(res_above.status, CheckStatus::Pass, "{}", res_above.message);

        let inline = bin_crate("");
        write_file(
            inline.path(),
            "tests/allowed_inline.rs",
            "#[test]\nfn llama2_inline() {\n\
                 // cb-2133-allow: spec-locked Llama-2 shape\n\
                 let _ = vec![0.0f32; 32000 * 2048];\n\
             }\n",
        );
        let res_inline = check_dev_ram_fixture_hygiene(inline.path());
        assert_eq!(
            res_inline.status,
            CheckStatus::Pass,
            "{}",
            res_inline.message
        );

        // Allow on test_a must NOT excuse an unallowed bomb in test_b.
        let scoped = bin_crate("");
        write_file(
            scoped.path(),
            "tests/scoped_allow.rs",
            "// cb-2133-allow: spec-locked\n\
             #[test]\nfn test_a() { let _ = vec![0.0f32; 32000 * 2048]; }\n\
             #[test]\nfn test_b() { let _ = vec![0.0f32; 32000 * 2048]; }\n",
        );
        let res_scoped = check_dev_ram_fixture_hygiene(scoped.path());
        assert_eq!(
            res_scoped.status,
            CheckStatus::Fail,
            "{}",
            res_scoped.message
        );
        assert!(
            res_scoped.message.contains("test_b"),
            "{}",
            res_scoped.message
        );
        assert!(
            !res_scoped.message.contains("test_a"),
            "{}",
            res_scoped.message
        );
    }

    #[test]
    fn cb2133_passes_on_single_moderate_2m_vec_allocation() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/single_moderate.rs",
            "#[test]\nfn single_2m() { let _ = vec![0.0f32; 2_000_000]; }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[test]
    fn cb2133_fails_on_prod_scale_synthetic_model_config_unless_allowed() {
        let bad = bin_crate("");
        write_file(
            bad.path(),
            "tests/prod_cfg.rs",
            "#[test]\nfn huge_cfg() {\n\
                 let _cfg = ModelConfig { vocab_size: 32000, hidden_dim: 2048 };\n\
             }\n",
        );
        let res_bad = check_dev_ram_fixture_hygiene(bad.path());
        assert_eq!(res_bad.status, CheckStatus::Fail, "{}", res_bad.message);
        assert!(
            res_bad.message.contains("prod-scale"),
            "{}",
            res_bad.message
        );

        let allowed = bin_crate("");
        write_file(
            allowed.path(),
            "tests/prod_cfg_allowed.rs",
            "#[test]\nfn huge_cfg_ok() {\n\
                 // cb-2133-allow: validates Llama-2 metadata header only\n\
                 let _cfg = ModelConfig { vocab_size: 32000, hidden_dim: 2048 };\n\
             }\n",
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(allowed.path()).status,
            CheckStatus::Pass
        );

        let tiny = bin_crate("");
        write_file(
            tiny.path(),
            "tests/tiny_cfg.rs",
            "#[test]\nfn tiny_cfg() {\n\
                 let _cfg = ModelConfig { vocab_size: 64, hidden_dim: 32 };\n\
             }\n",
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(tiny.path()).status,
            CheckStatus::Pass
        );
    }

    #[test]
    fn cb2133_passes_when_below_threshold_or_commented_out() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/ok.rs",
            "#[test]\nfn a() { let _ = vec![0u8; 2_000_000]; }\n\
             #[test]\nfn b() { let _ = vec![0u8; 1_000_000]; }\n\
             #[test]\nfn c() {\n\
                 // let _ = vec![0u8; 10_000_000];\n\
                 let _ = vec![0u8; 600_000];\n\
                 let _fixture = \"#[test] fn fake() { vec![0u8; 9_000_000]; }\";\n\
             }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[test]
    fn cb2133_warns_on_whisper_uncached_decoder_and_passes_with_lazylock() {
        let bad = bin_crate("");
        write_file(
            bad.path(),
            "src/decoder.rs",
            "#[cfg(test)]\nmod tests {\n\
                 #[test]\nfn t1() { let _ = Decoder::new(&ModelConfig::tiny()); }\n\
                 #[test]\nfn t2() { let _ = Decoder::new(&ModelConfig::tiny()); }\n\
                 #[test]\nfn t3() { let _ = Decoder::new(&ModelConfig::tiny()); }\n\
             }\n",
        );
        let res_bad = check_dev_ram_fixture_hygiene(bad.path());
        assert_eq!(res_bad.status, CheckStatus::Warn, "{}", res_bad.message);

        // An unrelated LazyLock<String> must NOT suppress uncached Decoder::new calls.
        let unrelated = bin_crate("");
        write_file(
            unrelated.path(),
            "src/decoder.rs",
            "#[cfg(test)]\nmod tests {\n\
                 use std::sync::LazyLock;\n\
                 static LABEL: LazyLock<String> = LazyLock::new(|| String::from(\"ok\"));\n\
                 #[test]\nfn t1() { let _ = (&*LABEL, Decoder::new(&ModelConfig::tiny())); }\n\
                 #[test]\nfn t2() { let _ = Decoder::new(&ModelConfig::tiny()); }\n\
                 #[test]\nfn t3() { let _ = Decoder::new(&ModelConfig::tiny()); }\n\
             }\n",
        );
        let res_unrelated = check_dev_ram_fixture_hygiene(unrelated.path());
        assert_eq!(
            res_unrelated.status,
            CheckStatus::Warn,
            "{}",
            res_unrelated.message
        );

        let good = bin_crate("");
        write_file(
            good.path(),
            "src/decoder.rs",
            "#[cfg(test)]\nmod tests {\n\
                 use std::sync::LazyLock;\n\
                 static DEC: LazyLock<Decoder> = LazyLock::new(|| Decoder::new(&ModelConfig::tiny()));\n\
                 #[test]\nfn t1() { let _ = &*DEC; }\n\
                 #[test]\nfn t2() { let _ = &*DEC; }\n\
                 #[test]\nfn t3() { let _ = &*DEC; }\n\
             }\n",
        );
        let res_good = check_dev_ram_fixture_hygiene(good.path());
        assert_eq!(res_good.status, CheckStatus::Pass, "{}", res_good.message);
    }

    #[test]
    fn cb2133_warns_on_parent_read_dir_and_allows_tempdir_parent_read_dir() {
        let bad = bin_crate("");
        write_file(
            bad.path(),
            "tests/siblings.rs",
            "fn scan_siblings(repo_root: &std::path::Path) {\n\
                 let _ = std::fs::read_dir(repo_root.parent().expect(\"p\"));\n\
             }\n",
        );
        let res_bad = check_dev_ram_fixture_hygiene(bad.path());
        assert_eq!(res_bad.status, CheckStatus::Warn, "{}", res_bad.message);
        assert!(
            res_bad.message.contains("scan_siblings"),
            "{}",
            res_bad.message
        );

        let bad_local = bin_crate("");
        write_file(
            bad_local.path(),
            "tests/siblings_local.rs",
            "#[test]\nfn scan_env_parent() {\n\
                 let parent = std::path::Path::new(env!(\"CARGO_MANIFEST_DIR\")).parent().expect(\"p\");\n\
                 let _ = std::fs::read_dir(parent);\n\
             }\n",
        );
        assert_eq!(
            check_dev_ram_fixture_hygiene(bad_local.path()).status,
            CheckStatus::Warn
        );

        let safe = bin_crate("");
        write_file(
            safe.path(),
            "tests/safe_tempdir.rs",
            "#[test]\nfn reads_tempdir_parent() {\n\
                 let dir = tempfile::tempdir().expect(\"tmp\");\n\
                 let path = dir.path().join(\"file.txt\");\n\
                 let _ = std::fs::read_dir(path.parent().expect(\"p\"));\n\
             }\n",
        );
        let res_safe = check_dev_ram_fixture_hygiene(safe.path());
        assert_eq!(res_safe.status, CheckStatus::Pass, "{}", res_safe.message);
    }

    #[test]
    fn cb2133_catches_cfg_test_impl_and_proptest_macro_bombs() {
        let impl_bomb = bin_crate("");
        write_file(
            impl_bomb.path(),
            "src/impl_fixture.rs",
            "struct Helper;\n\
             #[cfg(test)]\n\
             impl Helper {\n\
                 fn huge_buf() -> Vec<u8> { vec![0u8; 16_000_000] }\n\
             }\n",
        );
        let impl_res = check_dev_ram_fixture_hygiene(impl_bomb.path());
        assert_eq!(impl_res.status, CheckStatus::Fail, "{}", impl_res.message);
        assert!(
            impl_res.message.contains("huge_buf"),
            "{}",
            impl_res.message
        );

        let proptest_bomb = bin_crate("");
        write_file(
            proptest_bomb.path(),
            "src/prop_fixture.rs",
            "proptest! {\n\
                 #[test]\n\
                 fn prop_huge_vec(x in 0usize..10usize) {\n\
                     let _ = (x, vec![0u8; 16_000_000]);\n\
                 }\n\
             }\n",
        );
        let prop_res = check_dev_ram_fixture_hygiene(proptest_bomb.path());
        assert_eq!(prop_res.status, CheckStatus::Fail, "{}", prop_res.message);
        assert!(
            prop_res.message.contains("prop_huge_vec"),
            "{}",
            prop_res.message
        );

        let repeat_bomb = bin_crate("");
        write_file(
            repeat_bomb.path(),
            "src/prop_repeat.rs",
            "proptest! {\n\
                 #[test]\n\
                 fn prop_huge_array(_x in 0usize..2usize) {\n\
                     let _ = [0u8; 16_000_000];\n\
                 }\n\
             }\n",
        );
        let repeat_res = check_dev_ram_fixture_hygiene(repeat_bomb.path());
        assert_eq!(
            repeat_res.status,
            CheckStatus::Fail,
            "{}",
            repeat_res.message
        );
        assert!(
            repeat_res.message.contains("prop_huge_array"),
            "{}",
            repeat_res.message
        );
    }

    #[test]
    fn cb2133_resolves_const_static_bindings_and_addition() {
        let mod_const = bin_crate("");
        write_file(
            mod_const.path(),
            "tests/const_bomb.rs",
            "const N: usize = 16_000_000;\n\
             #[test]\n\
             fn uses_const() { let _ = vec![0u8; N]; }\n",
        );
        let const_res = check_dev_ram_fixture_hygiene(mod_const.path());
        assert_eq!(const_res.status, CheckStatus::Fail, "{}", const_res.message);
        assert!(
            const_res.message.contains("16000000"),
            "{}",
            const_res.message
        );

        let mod_static = bin_crate("");
        write_file(
            mod_static.path(),
            "tests/static_bomb.rs",
            "static HALF: usize = 8_000_000;\n\
             #[test]\n\
             fn uses_static_add() {\n\
                 const EXTRA: usize = 8_000_000;\n\
                 let _ = vec![0u8; HALF + EXTRA];\n\
             }\n",
        );
        let static_res = check_dev_ram_fixture_hygiene(mod_static.path());
        assert_eq!(
            static_res.status,
            CheckStatus::Fail,
            "{}",
            static_res.message
        );
        assert!(
            static_res.message.contains("16000000"),
            "{}",
            static_res.message
        );
    }

    #[test]
    fn has_cfg_test_attr_parses_predicates_without_substring_false_positives() {
        let parse_attrs = |src: &str| -> Vec<syn::Attribute> {
            let item: syn::ItemFn = syn::parse_str(src).expect("valid fn");
            item.attrs
        };

        assert!(has_cfg_test_attr(&parse_attrs("#[cfg(test)] fn f() {}")));
        assert!(has_cfg_test_attr(&parse_attrs(
            "#[cfg(all(test, unix))] fn f() {}"
        )));
        assert!(!has_cfg_test_attr(&parse_attrs(
            "#[cfg(not(test))] fn f() {}"
        )));
        assert!(!has_cfg_test_attr(&parse_attrs(
            "#[cfg(feature = \"testing\")] fn f() {}"
        )));
        assert!(!has_cfg_test_attr(&parse_attrs(
            "#[cfg(all(not(test), unix))] fn f() {}"
        )));
    }

    #[test]
    fn cb2133_catches_nested_vec_product() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/nested_vec.rs",
            "#[test]\nfn matrix_bomb() { let _ = vec![vec![0.0f32; 32000]; 2048]; }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("65536000"), "{}", res.message);
    }

    #[test]
    fn cb2133_parent_read_dir_ignores_report_dir_and_manifest_path() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/non_repo_parents.rs",
            "#[test]\nfn reads_report_and_manifest_parents(report_dir: &std::path::Path, manifest_path: &std::path::Path) {\n\
                 let _ = std::fs::read_dir(report_dir.parent().expect(\"p\"));\n\
                 let _ = std::fs::read_dir(manifest_path.parent().expect(\"p\"));\n\
             }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[cfg(unix)]
    #[test]
    fn cb2133_ignores_directory_symlink_loops() {
        let dir = bin_crate("");
        std::os::unix::fs::symlink(dir.path().join("src"), dir.path().join("src/loop_link"))
            .expect("create symlink loop");
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "{}", res.message);
    }

    #[test]
    fn cb2133_scans_out_of_line_tests_rs_and_distinguishes_helpers() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "src/sub/tests.rs",
            "fn helper_a() { let _ = vec![0u8; 2_000_000]; }\n\
             fn helper_b() { let _ = vec![0u8; 2_000_000]; }\n\
             #[test]\n\
             fn test_c() { let _ = vec![0u8; 2_000_000]; }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Warn, "{}", res.message);
        assert!(
            res.message.contains("1 #[test], 2 helper"),
            "{}",
            res.message
        );
    }

    #[test]
    fn cb2133_allow_scopes_by_fn_span_across_same_name_and_brace_literals() {
        let same_name = bin_crate("");
        write_file(
            same_name.path(),
            "tests/same_name.rs",
            "mod a {\n\
                 // cb-2133-allow: justified in mod a\n\
                 #[test]\n\
                 fn foo() { let _ = vec![0u8; 16_000_000]; }\n\
             }\n\
             mod b {\n\
                 #[test]\n\
                 fn foo() { let _ = vec![0u8; 16_000_000]; }\n\
             }\n",
        );
        let res_same = check_dev_ram_fixture_hygiene(same_name.path());
        assert_eq!(res_same.status, CheckStatus::Fail, "{}", res_same.message);
        assert!(res_same.message.contains("foo"), "{}", res_same.message);

        let brace_lit = bin_crate("");
        write_file(
            brace_lit.path(),
            "tests/brace_literal.rs",
            "#[test]\n\
             fn unallowed_with_brace_lit() {\n\
                 let _ = \"{\";\n\
                 let _ = '{';\n\
                 let _ = vec![0u8; 16_000_000];\n\
             }\n\
             #[test]\n\
             fn allowed_next() {\n\
                 // cb-2133-allow: only for allowed_next\n\
                 let _ = vec![0u8; 16_000_000];\n\
             }\n",
        );
        let res_brace = check_dev_ram_fixture_hygiene(brace_lit.path());
        assert_eq!(res_brace.status, CheckStatus::Fail, "{}", res_brace.message);
        assert!(
            res_brace.message.contains("unallowed_with_brace_lit"),
            "{}",
            res_brace.message
        );
        assert!(
            !res_brace.message.contains("allowed_next"),
            "{}",
            res_brace.message
        );
    }

    #[test]
    fn cb2130_workspace_member_handles_relative_paths_and_general_globs() {
        assert!(absolutize_project_path(Path::new(".")).is_absolute());

        let ws = tempfile::tempdir().expect("tempdir");
        write_file(
            ws.path(),
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/foo-*\"]\n",
        );
        for i in 0..5 {
            write_file(
                ws.path(),
                &format!("crates/foo-{i}/Cargo.toml"),
                &format!("[package]\nname = \"foo-{i}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            );
            write_file(
                ws.path(),
                &format!("crates/foo-{i}/src/lib.rs"),
                "pub fn f() {}\n",
            );
        }
        assert_eq!(
            check_dev_ram_dwarf_hygiene(ws.path()).status,
            CheckStatus::Fail
        );

        let sub = ws.path().join("crates/foo-0");
        let cwd = std::env::current_dir().expect("cwd");
        let mut rel = PathBuf::new();
        for _ in cwd.components().skip(1) {
            rel.push("..");
        }
        for comp in sub.components().skip(1) {
            rel.push(comp);
        }
        assert!(!rel.is_absolute());
        assert_eq!(check_dev_ram_dwarf_hygiene(&rel).status, CheckStatus::Skip);
    }

    #[test]
    fn cb2131_allow_above_next_header_does_not_excuse_previous_section() {
        let dir = bin_crate(
            "[profile.dev]\n\
             opt-level = 1\n\
             \n\
             # cb-2131-allow: SIMD FFT\n\
             [profile.test]\n\
             opt-level = 1\n",
        );
        let res = check_dev_ram_codegen_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
        assert!(res.message.contains("[profile.dev]"), "{}", res.message);
        assert!(!res.message.contains("[profile.test]"), "{}", res.message);
    }

    #[test]
    fn cb2133_allow_matches_fn_with_array_types_in_signature() {
        let allowed = bin_crate("");
        write_file(
            allowed.path(),
            "tests/array_sig.rs",
            "// cb-2133-allow: fixed-width array signature\n\
             fn f(buf: [u8; 4]) -> [u8; 4] {\n\
                 let _ = vec![0u8; 16_000_000];\n\
                 buf\n\
             }\n",
        );
        let res_ok = check_dev_ram_fixture_hygiene(allowed.path());
        assert_eq!(res_ok.status, CheckStatus::Pass, "{}", res_ok.message);

        let denied = bin_crate("");
        write_file(
            denied.path(),
            "tests/array_sig_denied.rs",
            "fn f(buf: [u8; 4]) -> [u8; 4] {\n\
                 let _ = vec![0u8; 16_000_000];\n\
                 buf\n\
             }\n",
        );
        let res_fail = check_dev_ram_fixture_hygiene(denied.path());
        assert_eq!(res_fail.status, CheckStatus::Fail, "{}", res_fail.message);
    }

    #[test]
    fn cb2133_prefilter_catches_bare_array_repeat_and_paren_vec() {
        let array_only = bin_crate("");
        write_file(
            array_only.path(),
            "tests/array_repeat.rs",
            "#[test]\nfn array_bomb() { let _ = [0u8; 16_000_000]; }\n",
        );
        let res_arr = check_dev_ram_fixture_hygiene(array_only.path());
        assert_eq!(res_arr.status, CheckStatus::Fail, "{}", res_arr.message);
        assert!(
            res_arr.message.contains("array_bomb"),
            "{}",
            res_arr.message
        );

        let paren_vec = bin_crate("");
        write_file(
            paren_vec.path(),
            "tests/paren_vec.rs",
            "#[test]\nfn paren_vec_bomb() { let _ = vec!(0u8; 16_000_000); }\n",
        );
        let res_vec = check_dev_ram_fixture_hygiene(paren_vec.path());
        assert_eq!(res_vec.status, CheckStatus::Fail, "{}", res_vec.message);
        assert!(
            res_vec.message.contains("paren_vec_bomb"),
            "{}",
            res_vec.message
        );
    }

    #[test]
    fn cb2133_trait_default_method_aligns_fn_occurrence_with_test() {
        let allowed_test = bin_crate("");
        write_file(
            allowed_test.path(),
            "tests/trait_same_name_ok.rs",
            "trait Helper {\n\
                 fn shared(&self) {}\n\
             }\n\
             // cb-2133-allow: applies to test fn shared\n\
             #[test]\n\
             fn shared() { let _ = vec![0u8; 16_000_000]; }\n",
        );
        let res_ok = check_dev_ram_fixture_hygiene(allowed_test.path());
        assert_eq!(res_ok.status, CheckStatus::Pass, "{}", res_ok.message);

        let allowed_trait_only = bin_crate("");
        write_file(
            allowed_trait_only.path(),
            "tests/trait_same_name_fail.rs",
            "trait Helper {\n\
                 // cb-2133-allow: only on trait default method\n\
                 fn shared(&self) {}\n\
             }\n\
             #[test]\n\
             fn shared() { let _ = vec![0u8; 16_000_000]; }\n",
        );
        let res_fail = check_dev_ram_fixture_hygiene(allowed_trait_only.path());
        assert_eq!(res_fail.status, CheckStatus::Fail, "{}", res_fail.message);
        assert!(res_fail.message.contains("shared"), "{}", res_fail.message);
    }

    #[test]
    fn cb2132_handles_same_line_prefix_makefile_ops_and_shell_separators() {
        assert!(line_sets_lean_env(
            "CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test",
            "CARGO_PROFILE_DEV_DEBUG"
        ));
        assert!(!line_sets_lean_env(
            "CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=0 cargo test",
            "CARGO_PROFILE_DEV_DEBUG"
        ));
        assert!(line_sets_lean_env(
            "CARGO_PROFILE_DEV_DEBUG := 0",
            "CARGO_PROFILE_DEV_DEBUG"
        ));
        assert!(line_sets_lean_env(
            "CARGO_PROFILE_TEST_DEBUG ?= 0",
            "CARGO_PROFILE_TEST_DEBUG"
        ));
        assert!(line_sets_lean_env(
            "export CARGO_PROFILE_DEV_DEBUG=0; cargo test",
            "CARGO_PROFILE_DEV_DEBUG"
        ));

        let make_dir = bin_crate("");
        write_file(
            make_dir.path(),
            "Makefile",
            "CARGO_PROFILE_DEV_DEBUG := 0\ntest:\n\tcargo test\n",
        );
        let res = check_dev_ram_ci_parity(make_dir.path());
        assert_eq!(res.status, CheckStatus::Fail, "{}", res.message);
    }

    #[test]
    fn cb2130_workspace_excludes_normalizes_dot_slash_and_trailing_slash() {
        let ws = tempfile::tempdir().expect("tempdir");
        write_file(
            ws.path(),
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"./crates/x/\"]\n",
        );
        write_file(
            ws.path(),
            "crates/member/Cargo.toml",
            "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(ws.path(), "crates/member/src/main.rs", "fn main() {}\n");
        write_file(
            ws.path(),
            "crates/x/Cargo.toml",
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        );
        write_file(ws.path(), "crates/x/src/main.rs", "fn main() {}\n");
        write_file(
            ws.path(),
            "crates/x/tests/excluded_bomb.rs",
            "#[test]\nfn bomb() { let _ = vec![0u8; 16_000_000]; }\n",
        );

        assert_eq!(
            check_dev_ram_dwarf_hygiene(&ws.path().join("crates/member")).status,
            CheckStatus::Skip
        );
        assert_eq!(
            check_dev_ram_dwarf_hygiene(&ws.path().join("crates/x")).status,
            CheckStatus::Fail
        );
        let fixture_res = check_dev_ram_fixture_hygiene(ws.path());
        assert_eq!(
            fixture_res.status,
            CheckStatus::Pass,
            "{}",
            fixture_res.message
        );
    }

    // ── Registry & Dogfood Self-Check ────────────────────────────────────────

    #[test]
    fn cb2130_to_cb2133_registered_with_warning_severity_and_pmat_passes() {
        let cfg = ComplyConfig::default();
        for key in ["cb-2130", "cb-2131", "cb-2132", "cb-2133"] {
            let entry = cfg
                .checks
                .get(key)
                .expect("CB-213x check must be declared in ComplyConfig::default()");
            assert!(entry.enabled, "{key} must be enabled by default");
            assert_eq!(
                entry.severity,
                CheckSeverity::Warning,
                "{key} must default to Warning so CB-2100 gate-effect stays green"
            );
        }

        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let ids =
            crate::cli::handlers::comply_handlers::check_evidence_gates::enumerate_comply_rule_ids(
                root,
            )
            .expect("rule registry enumerable");
        for key in ["cb-2130", "cb-2131", "cb-2132", "cb-2133"] {
            assert!(
                ids.contains(key),
                "{key} missing from enumerate_comply_rule_ids"
            );
        }

        for check in [
            check_dev_ram_dwarf_hygiene(root),
            check_dev_ram_codegen_hygiene(root),
            check_dev_ram_ci_parity(root),
        ] {
            assert_eq!(
                check.status,
                CheckStatus::Pass,
                "pmat itself must pass {}: {}",
                check.name,
                check.message
            );
        }

        let synthetic = bin_crate(
            "[profile.dev]\ndebug = \"line-tables-only\"\nincremental = false\n\
             [profile.dev.package.\"*\"]\ndebug = 0\n\
             [profile.test]\nopt-level = 0\nlto = false\nincremental = false\n\
             [profile.test.package.\"*\"]\nopt-level = 0\ndebug = 0\n",
        );
        write_file(
            synthetic.path(),
            ".github/workflows/ci.yml",
            "env:\n  CARGO_PROFILE_DEV_DEBUG: 0\n  CARGO_PROFILE_TEST_DEBUG: 0\n",
        );
        write_file(
            synthetic.path(),
            "tests/clean_fixture.rs",
            "#[test]\nfn small_fixture() { let _ = vec![0u8; 64]; }\n",
        );
        for check in [
            check_dev_ram_dwarf_hygiene(synthetic.path()),
            check_dev_ram_codegen_hygiene(synthetic.path()),
            check_dev_ram_ci_parity(synthetic.path()),
            check_dev_ram_fixture_hygiene(synthetic.path()),
        ] {
            assert_eq!(
                check.status,
                CheckStatus::Pass,
                "synthetic compliant fixture must pass {}: {}",
                check.name,
                check.message
            );
        }
    }

    #[test]
    fn cb2130_workspace_member_multi_wildcard_glob() {
        assert!(segment_matches_glob("*-*", "foo-bar"));
        assert!(segment_matches_glob("a*b*c", "axxbzzc"));
        assert!(!segment_matches_glob("*-*", "foobar"));
        assert!(member_pattern_matches("crates/*-*", "crates/pmat-core"));
        assert!(!member_pattern_matches("crates/*-*", "crates/pmat"));
    }

    #[test]
    fn cb2133_prefilter_skips_plain_brackets_but_catches_array_repeat() {
        assert!(
            !passes_fixture_prefilter("#[test]\nfn ok() { let s = [1, 2, 3]; let _ = s[0]; }\n"),
            "plain attributes and slice indexing must not bypass prefilter"
        );
        assert!(
            passes_fixture_prefilter("#[test]\nfn big() { let _ = [0u8; 16_000_000]; }\n"),
            "array repeat syntax must pass prefilter"
        );
    }

    #[test]
    fn cb2133_prefilter_tracks_bracket_depth_in_array_repeats() {
        for repeat in [
            "[buf[0]; 16_000_000]",
            "[[0u8; 4]; 16_000_000]",
            "[b']'; 16_000_000]",
            "[\"]\"; 16_000_000]",
            "[/* ] */ 0u8; 16_000_000]",
            "[\n        buf[0];\n        16_000_000\n    ]",
        ] {
            let src = format!("#[test]\nfn big() {{ let _ = {repeat}; }}\n");
            assert!(passes_fixture_prefilter(&src), "must be scanned: {repeat}");
        }
        assert!(
            !passes_fixture_prefilter(
                "#[test]\nfn ok() { let _ = a[b[0]]; let c = '['; let s = \"[;\"; }\n"
            ),
            "brackets closed or quoted before the `;` are not array repeats"
        );
    }

    #[test]
    fn cb2133_included_fragment_skipped_and_standalone_parse_error_warns() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "src/lib.rs",
            "include!(concat!(\"sub/\", \"frag.rs\"));\n",
        );
        write_file(dir.path(), "src/sub/frag.rs", "let _ = vec![0u8; 4];\n");
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(res.status, CheckStatus::Pass, "included fragment skipped: {}", res.message);

        let broken = bin_crate("");
        write_file(
            broken.path(),
            "src/broken.rs",
            "fn bad( { let _ = vec![0u8; 1];\n",
        );
        let warn = check_dev_ram_fixture_hygiene(broken.path());
        assert_eq!(warn.status, CheckStatus::Warn, "parse error warns: {}", warn.message);
        assert!(
            warn.message.contains("failed to parse Rust AST"),
            "expected parse warning, got: {}",
            warn.message
        );
    }

    #[test]
    fn cb2133_typed_let_and_shadowing_clears_stale_int_binding() {
        let fail_dir = bin_crate("");
        write_file(
            fail_dir.path(),
            "tests/typed.rs",
            "#[test]\nfn typed_big() {\n    let n: usize = 32_000_000;\n    let _ = vec![0u8; n];\n}\n",
        );
        let fail_res = check_dev_ram_fixture_hygiene(fail_dir.path());
        assert_eq!(fail_res.status, CheckStatus::Fail, "typed let must trigger: {}", fail_res.message);

        let shadow_dir = bin_crate("");
        write_file(
            shadow_dir.path(),
            "tests/shadow.rs",
            "#[test]\nfn shadowed_small() {\n    let n = 20_000_000;\n    let n = n / 1000;\n    let _ = vec![0u8; n];\n}\n",
        );
        let pass_res = check_dev_ram_fixture_hygiene(shadow_dir.path());
        assert_eq!(
            pass_res.status,
            CheckStatus::Pass,
            "shadowed unevaluable let must clear stale binding: {}",
            pass_res.message
        );
    }

    #[test]
    fn cb2133_inner_cfg_test_attr_scans_non_test_helpers() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "src/helpers.rs",
            "#![cfg(test)]\nfn make_huge() { let _ = vec![0u8; 20_000_000]; }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(
            res.status,
            CheckStatus::Fail,
            "#![cfg(test)] file helpers must be scanned: {}",
            res.message
        );
    }

    #[test]
    fn cb2133_escaped_quote_char_and_macro_rules_do_not_corrupt_allow_span() {
        let dir = bin_crate("");
        write_file(
            dir.path(),
            "tests/spans.rs",
            "macro_rules! trap { () => { fn target() { // cb-2133-allow: inside macro\n } }; }\n\
             #[test]\n\
             fn target() {\n\
                 let _chars = ['\\'', '{'];\n\
                 let _ = vec![0u8; 20_000_000];\n\
             }\n\
             #[test]\n\
             fn unrelated() {\n\
                 // cb-2133-allow: only for unrelated\n\
                 let _ = vec![0u8; 16];\n\
             }\n",
        );
        let res = check_dev_ram_fixture_hygiene(dir.path());
        assert_eq!(
            res.status,
            CheckStatus::Fail,
            "escaped quote char and macro_rules! must not suppress real violation: {}",
            res.message
        );
    }
}
