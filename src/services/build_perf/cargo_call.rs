//! One call of cargo, taken apart: what it compiles, what it runs, and with which settings.

use super::shell::Command;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Build,
    Check,
    /// Runs tests.
    Test,
    /// Runs tests and measures coverage. It builds in a directory of its own.
    Coverage,
}

/// What a call compiles, apart from the choice of targets.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Settings {
    pub toolchain: String,
    pub release: bool,
    pub profile: Option<String>,
    pub features: BTreeSet<String>,
    pub all_features: bool,
    pub no_default_features: bool,
    /// `cargo hack --each-feature`.
    pub each_feature: bool,
    pub target: Option<String>,
    pub manifest: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct CargoCall {
    pub kind: Kind,
    pub settings: Settings,
    /// `--lib`, `--bin=x`, `--package=y`. Empty: all of the default package.
    pub scope: BTreeSet<String>,
    /// Test names and other words that choose tests. Empty: every test.
    pub filter: BTreeSet<String>,
    pub nextest: bool,
    pub nextest_profile: Option<String>,
    /// The assignments in front of the call.
    pub env: BTreeMap<String, String>,
}

impl CargoCall {
    pub(super) fn runs_tests(&self) -> bool {
        matches!(self.kind, Kind::Test | Kind::Coverage)
    }

    /// True if this call runs every test that `other` runs, compiled the same way.
    pub(super) fn covers(&self, other: &Self) -> bool {
        let scope = self.scope == other.scope || (self.scope.is_empty() && !other.leaves_package());
        let docs = other.scope.contains("--doc") && (self.nextest || self.kind == Kind::Coverage);
        let filter = self.filter.is_empty() || self.filter == other.filter;
        self.same_code(other) && scope && filter && !docs
    }

    /// False if an expression decides what is built: two jobs may fill it in differently.
    pub(super) fn is_fixed(&self) -> bool {
        let expression = |word: &String| word.contains("${{");
        let settings = &self.settings;
        let single = [&settings.profile, &settings.target, &settings.manifest];
        !settings.features.iter().any(expression)
            && !self.scope.iter().any(expression)
            && !self.filter.iter().any(expression)
            && !single.into_iter().flatten().any(expression)
            && !expression(&settings.toolchain)
    }

    fn leaves_package(&self) -> bool {
        let other_package = |s: &String| s.starts_with("--package") || s == "--workspace";
        self.scope.iter().any(other_package)
    }

    /// The same features for the same target. Coverage has a profile of its own.
    fn same_code(&self, other: &Self) -> bool {
        let key = |call: &Self| Settings {
            release: false,
            profile: None,
            toolchain: String::new(),
            ..call.settings.clone()
        };
        key(self) == key(other)
    }
}

/// Cargo flags that take a value and change neither what is built nor what is run.
const VALUE_FLAGS: &[&str] = &[
    "--jobs",
    "-j",
    "--message-format",
    "--color",
    "--target-dir",
    "--config",
    "--output-path",
    "--test-threads",
    "--retries",
    "--timings",
    "--ignore-filename-regex",
    "--partition",
    "--fail-under-lines",
    "--status-level",
    "--final-status-level",
    "--failure-output",
    "--success-output",
    "--output-dir",
    "-Z",
    "--root",
    "--artifact-dir",
];

/// Splits the words of a command into the assignments in front of it and the program with its
/// arguments. Programs that only start another one, such as `timeout 60`, are left out.
pub(super) fn program(words: &[String]) -> (BTreeMap<String, String>, &[String]) {
    let mut env = BTreeMap::new();
    let mut at = 0;
    while let Some(word) = words.get(at) {
        let word = word.trim_start_matches(['@', '-', '+']);
        if let Some((name, value)) = assignment(word) {
            env.insert(name.to_string(), value.to_string());
            at += 1;
        } else if let Some(skip) = wrapper(word, &words[at + 1..]) {
            at += 1 + skip;
        } else {
            break;
        }
    }
    (env, &words[at.min(words.len())..])
}

fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let is_name = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    is_name.then_some((name, value))
}

/// How many words behind the wrapper belong to it.
fn wrapper(word: &str, rest: &[String]) -> Option<usize> {
    let flags = rest.iter().take_while(|w| w.starts_with('-')).count();
    match word {
        "sudo" | "nohup" | "exec" | "command" | "time" | "stdbuf" | "ionice" => Some(flags),
        // `env -u NAME`
        "env" if rest.first().is_some_and(|w| w == "-u") => Some(2),
        "env" => Some(flags),
        "nice" if rest.first().is_some_and(|w| w == "-n") => Some(2),
        "nice" => Some(flags),
        "timeout" => Some(flags + 1),
        _ => None,
    }
}

/// Reads a command as a call of cargo that compiles something. `aliases` come from
/// `.cargo/config.toml`.
pub(super) fn parse(
    command: &Command,
    aliases: &BTreeMap<String, Vec<String>>,
) -> Option<CargoCall> {
    let (env, words) = program(&command.words);
    let (name, mut args) = words.split_first()?;
    let name = name.trim_start_matches(['@', '-', '+']);
    if !matches!(name, "cargo" | "${CARGO}" | "$CARGO") {
        return None;
    }
    let mut settings = Settings::default();
    if let Some((first, rest)) = args.split_first() {
        if let Some(toolchain) = first.strip_prefix('+') {
            settings.toolchain = toolchain.to_string();
            args = rest;
        }
    }
    let args = without_redirections(args);
    let args = expand_alias(args, aliases);
    let (kind, nextest, args) = subcommand(&args, &mut settings)?;
    let mut call = CargoCall {
        kind,
        settings,
        scope: BTreeSet::new(),
        filter: BTreeSet::new(),
        nextest,
        nextest_profile: None,
        env,
    };
    read_arguments(&mut call, args).then_some(call)
}

fn without_redirections(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let bare = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
        if !bare.starts_with(['<', '>']) {
            out.push(word.clone());
        } else if bare.trim_start_matches(['<', '>']).is_empty() {
            words.next();
        }
    }
    out
}

fn expand_alias(args: Vec<String>, aliases: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    match args
        .split_first()
        .and_then(|(name, rest)| Some((aliases.get(name)?, rest)))
    {
        Some((alias, rest)) => alias.iter().chain(rest).cloned().collect(),
        None => args,
    }
}

/// The kind of call, whether nextest runs it, and the arguments behind the subcommand.
fn subcommand<'a>(
    args: &'a [String],
    settings: &mut Settings,
) -> Option<(Kind, bool, &'a [String])> {
    let at = args.iter().position(|a| !a.starts_with('-'))?;
    let rest = &args[at + 1..];
    match args[at].as_str() {
        "build" | "b" | "rustc" => Some((Kind::Build, false, rest)),
        "check" | "c" | "clippy" => Some((Kind::Check, false, rest)),
        "test" | "t" => Some((Kind::Test, false, rest)),
        "nextest" => {
            let (first, rest) = rest.split_first()?;
            matches!(first.as_str(), "run" | "r").then_some((Kind::Test, true, rest))
        }
        "llvm-cov" | "tarpaulin" => coverage(rest),
        "hack" => {
            settings.each_feature = rest.iter().any(|a| a == "--each-feature");
            subcommand(rest, settings)
        }
        _ => None,
    }
}

fn coverage(args: &[String]) -> Option<(Kind, bool, &[String])> {
    match args.first().map(String::as_str) {
        Some("report" | "clean" | "show-env" | "run" | "setup") => None,
        Some("nextest") => Some((Kind::Coverage, true, &args[1..])),
        Some("test") => Some((Kind::Coverage, false, &args[1..])),
        _ => Some((Kind::Coverage, false, args)),
    }
}

/// Reads the arguments. False if the call runs nothing and builds nothing, as with `-- --list`.
fn read_arguments(call: &mut CargoCall, args: &[String]) -> bool {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let (own, behind) = args.split_at(end);
    let mut words = own.iter();
    while let Some(word) = words.next() {
        let (flag, value) = match word.split_once('=') {
            Some((flag, value)) if flag.starts_with('-') => (flag, Some(value.to_string())),
            _ => (word.as_str(), None),
        };
        let mut value = || {
            value
                .clone()
                .or_else(|| words.next().cloned())
                .unwrap_or_default()
        };
        if call.nextest && matches!(flag, "--profile" | "-P") {
            call.nextest_profile = Some(value());
        } else if !read_setting(&mut call.settings, flag, &mut value)
            && !read_scope(call, flag, &mut value)
        {
            if VALUE_FLAGS.contains(&flag) {
                value();
            } else if !flag.starts_with('-') {
                call.filter.insert(word.clone());
            }
        }
    }
    let only_builds = own.iter().any(|a| a == "--no-run");
    if only_builds {
        call.kind = Kind::Build;
        call.scope.insert("--tests".to_string());
    }
    if call.runs_tests() {
        read_test_arguments(call, behind.get(1..).unwrap_or_default());
    }
    !behind.iter().any(|a| a == "--list")
}

fn read_setting(settings: &mut Settings, flag: &str, value: &mut dyn FnMut() -> String) -> bool {
    match flag {
        "--release" | "-r" => settings.release = true,
        "--profile" | "--cargo-profile" => settings.profile = Some(value()),
        "--features" | "-F" => {
            let list = value();
            let names = list.split([',', ' ']).filter(|f| !f.is_empty());
            // An expression such as `${{ matrix.feature }}` is one name.
            if list.contains("${{") {
                settings.features.insert(list);
            } else {
                settings.features.extend(names.map(str::to_string));
            }
        }
        "--all-features" => settings.all_features = true,
        "--no-default-features" => settings.no_default_features = true,
        "--target" => settings.target = Some(value()),
        "--manifest-path" => {
            settings.manifest = Some(value()).filter(|m| m != "Cargo.toml" && m != "./Cargo.toml");
        }
        _ => return false,
    }
    true
}

fn read_scope(call: &mut CargoCall, flag: &str, value: &mut dyn FnMut() -> String) -> bool {
    match flag {
        "--lib" | "--bins" | "--tests" | "--examples" | "--benches" | "--all-targets" | "--doc" => {
            call.scope.insert(flag.to_string());
        }
        "--workspace" | "--all" => {
            call.scope.insert("--workspace".to_string());
        }
        "--bin" | "--test" | "--example" | "--bench" | "--exclude" => {
            call.scope.insert(format!("{flag}={}", value()));
        }
        "--package" | "-p" => {
            call.scope.insert(format!("--package={}", value()));
        }
        "--filter-expr" | "-E" | "--filterset" => {
            call.filter.insert(value());
        }
        _ => return false,
    }
    true
}

/// The arguments of the test program. A few that only change the output or leave tests out do
/// not count: a second run without one test is a second run.
fn read_test_arguments(call: &mut CargoCall, args: &[String]) {
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--test-threads" | "--skip" | "--format" | "--color" => {
                words.next();
            }
            "--ignored" => {
                call.filter.insert(word.clone());
            }
            w if w.starts_with('-') => {}
            _ => {
                call.filter.insert(word.clone());
            }
        }
    }
}
