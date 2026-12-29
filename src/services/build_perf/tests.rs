use super::shell;
use super::{scan, Scan};
use std::path::Path;

/// A project with these files.
fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a folder");
    for (file, text) in files {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    dir
}

fn scan_files(files: &[(&str, &str)]) -> Scan {
    scan(project(files).path())
}

/// `rule file:line` of every finding.
fn found(scan: &Scan) -> Vec<String> {
    let line = |f: &super::Finding| format!("{} {}:{}", f.rule, f.file, f.line);
    scan.findings.iter().map(line).collect()
}

const CI: &str = ".github/workflows/ci.yml";

/// Each case: name, body of `jobs:`, and what the scan has to find in it.
fn check_workflows(cases: &[(&str, &str, &[&str])]) {
    for (name, jobs, expected) in cases {
        let scan = scan_files(&[(CI, &format!("on: push\njobs:\n{jobs}"))]);
        assert_eq!(found(&scan), *expected, "{name}: {scan:#?}");
        assert_eq!(scan.not_measured, [], "{name}");
    }
}

const TWO_FEATURES_ONE_BUILD: &str = "\
[package]
name = \"p\"
version = \"0.1.0\"

[features]
default = []
json = [\"dep:serde\"]
export = [\"json\"]
colour = []
";

/// The loop that compiled every feature of pmat until revision d72be8eac.
const FEATURE_LOOP: &str = r#"
  features:
    runs-on: ubuntu-24.04
    steps:
      - run: |
          mapfile -t feats < <(python3 - <<'PY'
          body = re.search(r'^\[features\]\n(.*?)(?=^\[)', open('Cargo.toml').read(), re.S | re.M)
          PY
          )
          for ((i=0; i<total; i++)); do
            f="${feats[$i]}"
            if cargo check --lib --tests --locked --features "$f"; then
              echo ok
            fi
          done
"#;

#[test]
fn features_that_are_one_build_are_reported_where_they_are_compiled() {
    let workflow = format!("on: push\njobs:{FEATURE_LOOP}");
    let code = "#[cfg(feature = \"colour\")]\nfn f() {}\n";
    let files = [
        ("Cargo.toml", TWO_FEATURES_ONE_BUILD),
        ("src/lib.rs", code),
        (CI, &workflow),
    ];
    let scan = scan_files(&files);
    assert_eq!(found(&scan), [format!("BP-01 {CI}:14")], "{scan:#?}");
    let cause = &scan.findings[0].cause;
    assert!(
        cause.contains("4 features") && cause.contains("3 different builds"),
        "{cause}"
    );
    assert!(cause.contains("`export`, `json`"), "{cause}");

    // As soon as the code asks for `export`, the four are four builds.
    let code = "#[cfg(any(feature = \"colour\", feature = \"export\"))]\nfn f() {}\n";
    let files = [
        ("Cargo.toml", TWO_FEATURES_ONE_BUILD),
        ("src/lib.rs", code),
        (CI, &workflow),
    ];
    assert_eq!(found(&scan_files(&files)), Vec::<String>::new());
}

#[test]
fn jobs_that_build_the_same_program_are_reported() {
    check_workflows(&[
        (
            "three jobs, as in pmat until d72be8eac",
            "  size:
    runs-on: ubuntu-24.04
    steps:
      - uses: dtolnay/rust-toolchain@1.98.1
      - run: cargo build --release --locked --bin pmat
  unrun:
    runs-on: ubuntu-24.04
    steps:
      - uses: dtolnay/rust-toolchain@1.98.1
      - run: |
          set -e
          cargo build --release --locked --bin pmat
  ledger:
    runs-on: ubuntu-24.04
    steps:
      - uses: dtolnay/rust-toolchain@1.98.1
      - run: cargo build --release --locked --bin pmat
",
            &["BP-02 .github/workflows/ci.yml:14"],
        ),
        (
            "another system, other features, a folder of its own",
            "  linux:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --release
  windows:
    runs-on: windows-2025
    steps:
      - run: cargo build --release
  features:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --release --features json
  apart:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --release --target-dir /tmp/apart
",
            &[],
        ),
        (
            "an expression that each job fills in",
            "  one:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --target ${{ matrix.target }}
  two:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --target ${{ matrix.target }}
",
            &[],
        ),
        (
            "jobs of which only one runs",
            "  on_push:
    if: github.event_name == 'push'
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --release
  on_pull_request:
    if: github.event_name == 'pull_request'
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --release
",
            &[],
        ),
    ]);
}

#[test]
fn a_second_compile_with_other_flags_is_reported() {
    check_workflows(&[
        (
            "RUSTFLAGS in one step only",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --locked
      - env:
          RUSTFLAGS: -D warnings
        run: cargo test --locked
",
            &["BP-03 .github/workflows/ci.yml:9"],
        ),
        (
            "two profiles",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo build --bin p
      - run: cargo build --bin p --release
",
            &["BP-03 .github/workflows/ci.yml:7"],
        ),
        (
            "flags for the whole job, and steps of which one runs",
            "  test:
    runs-on: ubuntu-24.04
    env:
      RUSTFLAGS: -D warnings
    steps:
      - run: cargo build --locked
      - run: cargo test --locked
      - if: github.ref == 'refs/heads/main'
        run: cargo build --bin p
      - if: github.ref != 'refs/heads/main'
        run: cargo build --bin p --release
",
            &[],
        ),
    ]);
}

#[test]
fn tests_that_run_twice_are_reported() {
    check_workflows(&[
        (
            "in two steps, and through a part of the suite",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo test --locked
      - run: cargo test --lib
",
            &["BP-04 .github/workflows/ci.yml:7"],
        ),
        (
            "with coverage in another job",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo nextest run --lib
  coverage:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo llvm-cov test --lib --lcov --output-path lcov.info
",
            &["BP-06 .github/workflows/ci.yml:10"],
        ),
        (
            "two parts, a list of tests, a build, and two branches of a script",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo test --lib
      - run: cargo test --test cli
      - run: cargo test --lib -- --list
      - run: cargo test --test api --no-run
      - run: |
          if [ \"$FAST\" = 1 ]; then
            cargo test --test slow
          else
            cargo nextest run --test slow
          fi
",
            &[],
        ),
        (
            "doc tests, which nextest and coverage leave out",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo nextest run
      - run: cargo test --doc
",
            &[],
        ),
    ]);
}

#[test]
fn tests_that_run_again_when_they_fail_are_reported() {
    check_workflows(&[
        (
            "the chain of the shared workflow of paiml at fbee3788a, with a comment in it",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: |
          cargo llvm-cov test $TEST_SCOPE --lcov $TEST_ARGS 2>&1 || \\
          cargo llvm-cov test --lib -p \"$REPO_NAME\" --lcov 2>&1 || \\
          # Purely additive.
          cargo llvm-cov test --lcov 2>&1 || \\
          { echo \"::error::Coverage failed\"; exit 1; }
",
            &["BP-05 .github/workflows/ci.yml:8"],
        ),
        (
            "a second run inside a group",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: |
          cargo nextest run --lib || { echo again; cargo test --lib; }
",
            &["BP-05 .github/workflows/ci.yml:7"],
        ),
        (
            "a failure that only prints",
            "  test:
    runs-on: ubuntu-24.04
    steps:
      - run: |
          cargo test --lib || { echo \"::error::red\"; exit 1; }
          cargo test --test cli || true
",
            &[],
        ),
    ]);
}

#[test]
fn a_cache_that_nothing_uses_is_reported() {
    check_workflows(&[
        (
            "a job that only reads files, and sccache without RUSTC_WRAPPER",
            "  docs:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@v7
      - uses: Swatinem/rust-cache@v2
      - run: grep -rn TODO docs
  test:
    runs-on: ubuntu-24.04
    steps:
      - uses: mozilla-actions/sccache-action@v0.0.9
      - run: cargo test
",
            &[
                "BP-07 .github/workflows/ci.yml:7",
                "BP-07 .github/workflows/ci.yml:12",
            ],
        ),
        (
            "caches that are used, and a program we do not know",
            "  test:
    runs-on: ubuntu-24.04
    env:
      RUSTC_WRAPPER: sccache
    steps:
      - uses: mozilla-actions/sccache-action@v0.0.9
      - uses: Swatinem/rust-cache@v2
      - run: cargo test
  tool:
    runs-on: ubuntu-24.04
    steps:
      - uses: Swatinem/rust-cache@v2
      - run: ./build-everything
",
            &[],
        ),
    ]);
}

#[test]
fn calls_are_followed_through_make_and_scripts() {
    let workflow = "on: push
jobs:
  test:
    runs-on: ubuntu-24.04
    steps:
      - run: make test
      - run: bash scripts/test.sh
";
    let makefile = "CARGO := cargo\n\n.PHONY: test\ntest: lint\n\t@$(CARGO) test --lib\n\nlint:\n\tcargo fmt\n";
    let scan = scan_files(&[
        (CI, workflow),
        ("Makefile", makefile),
        (
            "scripts/test.sh",
            "#!/bin/bash\nset -e\ntimeout 60 cargo test --lib\n",
        ),
    ]);
    assert_eq!(found(&scan), ["BP-04 scripts/test.sh:3"], "{scan:#?}");
    assert!(
        scan.findings[0].cause.contains("Makefile:5"),
        "{}",
        scan.findings[0].cause
    );
}

#[test]
fn aliases_and_the_filter_of_nextest_are_read() {
    let workflow = "on: push
jobs:
  test:
    runs-on: ubuntu-24.04
    steps:
      - run: cargo quick
      - run: cargo test --lib
";
    let alias = (
        ".cargo/config.toml",
        "[alias]\nquick = \"nextest run --lib\"\n",
    );
    let scan = scan_files(&[(CI, workflow), alias]);
    assert_eq!(found(&scan), [format!("BP-04 {CI}:7")], "{scan:#?}");

    // The first run leaves the slow tests out, and the second one is all of them: the fast ones
    // still run twice.
    let filter = (
        ".config/nextest.toml",
        "[profile.default]\ndefault-filter = 'not test(slow)'\n",
    );
    let scan = scan_files(&[(CI, workflow), alias, filter]);
    assert_eq!(found(&scan), [format!("BP-04 {CI}:7")], "{scan:#?}");
}

#[test]
fn what_cannot_be_read_is_not_clean() {
    let elsewhere = "on: push\njobs:\n  ci:\n    uses: org/shared/.github/workflows/ci.yml@v1\n";
    let cases = [
        (CI, "jobs: [\n", "is no valid YAML"),
        (CI, elsewhere, "is in another repository"),
        (".cargo/config.toml", "[alias\n", "is no valid TOML"),
        (".config/nextest.toml", "= 1\n", "is no valid TOML"),
    ];
    for (file, text, reason) in cases {
        let scan = scan_files(&[(file, text)]);
        assert_eq!(scan.verdict(), "not_measured", "{file}: {scan:?}");
        assert!(scan.not_measured[0].reason.contains(reason), "{scan:?}");
        assert!(scan.not_measured[0].input.contains(file), "{scan:?}");
    }
    assert_eq!(
        scan_files(&[("Cargo.toml", "[package]\n")]).verdict(),
        "clean"
    );
}

#[test]
fn a_folder_that_does_not_exist_is_not_clean() {
    assert_eq!(scan(Path::new("/does/not/exist")).verdict(), "not_measured");
}

/// Each case: script, and for every command its line, first word, and whether it is a fallback.
#[test]
fn shell_scripts_are_split_into_commands() {
    let cases: &[(&str, &[(usize, &str, bool)])] = &[
        (
            "a; b && c\nd",
            &[
                (0, "a", false),
                (0, "b", false),
                (0, "c", false),
                (1, "d", false),
            ],
        ),
        (
            "a ||\n  b\nc",
            &[(0, "a", false), (1, "b", true), (2, "c", false)],
        ),
        (
            "(a) || (b; c)\nd",
            &[
                (0, "a", false),
                (0, "b", true),
                (0, "c", true),
                (1, "d", false),
            ],
        ),
        (
            "echo 'x || y' \"$(a)\" # b\nc",
            &[(0, "a", false), (0, "echo", false), (1, "c", false)],
        ),
        (
            "cat <<'E'\na || b\nE\nc",
            &[(0, "cat", false), (3, "c", false)],
        ),
        (
            "case $x in\n  p) a ;;\n  *) b ;;\nesac\nc",
            &[(1, "a", false), (2, "b", false), (4, "c", false)],
        ),
        (
            "while a; do b; done | c",
            &[(0, "a", false), (0, "b", false), (0, "c", false)],
        ),
        (
            "x=(1 2)\na ${{ b || c }}",
            &[(0, "x=(1 2)", false), (1, "a", false)],
        ),
    ];
    for (script, expected) in cases {
        let commands = shell::commands(script);
        let got: Vec<_> = commands
            .iter()
            .map(|c| (c.line, c.words[0].as_str(), c.fallback))
            .collect();
        assert_eq!(got, *expected, "{script}");
    }
}

#[test]
fn branches_exclude_each_other_and_conditions_do_not() {
    let script = "if a; then b; elif c; then d; else e; fi\nf";
    let commands = shell::commands(script);
    let named = |name: &str| {
        let command = commands.iter().find(|c| c.words[0] == name);
        command.expect("the command is there")
    };
    for (one, other, expected) in [
        ("a", "b", false),
        ("b", "d", true),
        ("b", "e", true),
        ("d", "e", true),
        ("c", "d", false),
        ("b", "f", false),
    ] {
        assert_eq!(
            named(one).excludes(named(other)),
            expected,
            "{one} and {other}"
        );
        assert_eq!(
            named(other).excludes(named(one)),
            expected,
            "{other} and {one}"
        );
    }
}
