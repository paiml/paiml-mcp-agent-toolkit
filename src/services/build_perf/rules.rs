//! The rules. Each takes what was read and says which work is done twice.

use super::cargo_call::{CargoCall, Kind};
use super::features;
use super::pipeline::{Call, Inputs, Job, Workflow};
use super::shell::{self, Command};
use super::{cargo_call, Finding, Place};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn check(inputs: &mut Inputs) -> Vec<Finding> {
    let mut findings = same_feature_builds(inputs);
    for workflow in &inputs.workflows {
        findings.extend(program_built_in_several_jobs(workflow));
        for job in &workflow.jobs {
            findings.extend(rebuilt_in_a_job(job));
            findings.extend(cache_without_use(job, inputs.configured_wrapper));
        }
        findings.extend(tests_run_twice(workflow));
    }
    findings.extend(repeated_when_red(inputs));
    findings
}

fn finding(rule: &str, place: &Place, cause: String, fix: &str) -> Finding {
    Finding {
        rule: rule.to_string(),
        file: place.file.clone(),
        line: place.line,
        cause,
        fix: fix.to_string(),
    }
}

// ---- BP-01 ----------------------------------------------------------------------------------

/// BP-01: a loop or a matrix compiles every feature, although some of them are one build.
fn same_feature_builds(inputs: &mut Inputs) -> Vec<Finding> {
    let mut loops = Vec::new();
    for script in &inputs.scripts {
        let commands = shell::commands(&script.text);
        for command in &commands {
            let Some(call) = cargo_call::parse(command, &inputs.aliases) else {
                continue;
            };
            if compiles_every_feature(&call, &script.text) {
                loops.push(script.place(command.line));
            }
        }
    }
    if loops.is_empty() {
        return Vec::new();
    }
    let Some(manifest) = manifest(inputs) else {
        return Vec::new();
    };
    let groups = features::same_builds(&inputs.root, &manifest);
    let declared: usize = groups.iter().map(Vec::len).sum();
    let Some(example) = groups
        .iter()
        .filter(|g| g.len() > 1)
        .max_by_key(|g| g.len())
    else {
        return Vec::new();
    };
    let names = example
        .iter()
        .take(3)
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let cause = format!(
        "compiles each of {declared} features, but they are only {} different builds; {names} \
         compile the same code",
        groups.len()
    );
    let fix = "compile one feature of each group that switches on the same dependencies and code";
    loops
        .iter()
        .map(|place| finding("BP-01", place, cause.clone(), fix))
        .collect()
}

fn manifest(inputs: &mut Inputs) -> Option<toml::Value> {
    let text = std::fs::read_to_string(inputs.root.join("Cargo.toml")).ok()?;
    match text.parse::<toml::Table>() {
        Ok(table) => Some(toml::Value::Table(table)),
        Err(e) => {
            inputs.missing("Cargo.toml", &format!("is no valid TOML: {}", e.message()));
            None
        }
    }
}

/// `cargo hack --each-feature`, or `--features "$f"` in a script that reads the names from the
/// table `[features]`.
fn compiles_every_feature(call: &CargoCall, script: &str) -> bool {
    let from_a_variable = |f: &String| f.starts_with('$') && !f.contains("${{");
    let reads_the_table = script.contains("[features]")
        || script.contains("\\[features\\]")
        || (script.contains("cargo metadata") && script.contains(".features"));
    call.settings.each_feature
        || (call.settings.features.iter().any(from_a_variable) && reads_the_table)
}

// ---- BP-02 ----------------------------------------------------------------------------------

/// BP-02: several jobs build the same program with the same settings.
fn program_built_in_several_jobs(workflow: &Workflow) -> Vec<Finding> {
    let mut builds: BTreeMap<String, Vec<(&Job, &Call)>> = BTreeMap::new();
    for job in &workflow.jobs {
        let builds_here =
            |c: &&Call| c.cargo.kind == Kind::Build && c.env_is_plain() && job.is_fixed(c);
        for call in job.calls.iter().filter(builds_here) {
            let known = builds.entry(build_key(job, call)).or_default();
            if known.iter().all(|(other, _)| can_run_together(other, job)) && !in_job(known, job) {
                known.push((job, call));
            }
        }
    }
    let repeated = builds.values().filter(|calls| calls.len() > 1);
    repeated.map(|calls| same_program(calls)).collect()
}

fn in_job(known: &[(&Job, &Call)], job: &Job) -> bool {
    known.iter().any(|(other, _)| other.id == job.id)
}

fn same_program(calls: &[(&Job, &Call)]) -> Finding {
    let (_, second) = calls[1];
    let jobs = calls
        .iter()
        .map(|(job, _)| format!("`{}`", job.id))
        .collect::<Vec<_>>();
    let cause = format!(
        "{} jobs build the same program with the same settings: {} (first at {})",
        calls.len(),
        jobs.join(", "),
        calls[0].1.place
    );
    let fix = "build it in one job, upload it with actions/upload-artifact, and download it in the others";
    finding("BP-02", &second.place, cause, fix)
}

/// Two calls with the same key write the same file.
fn build_key(job: &Job, call: &Call) -> String {
    let cargo = &call.cargo;
    let flags = compiler_flags(&call.env);
    format!(
        "{:?}|{:?}|{}|{}|{flags:?}",
        cargo.settings, cargo.scope, job.system, job.toolchain
    )
}

/// Two jobs with different conditions may never run in the same pipeline.
fn can_run_together(a: &Job, b: &Job) -> bool {
    same_condition(a.condition.as_deref(), b.condition.as_deref())
}

fn same_condition(a: Option<&str>, b: Option<&str>) -> bool {
    match (a.map(always), b.map(always)) {
        (Some(false), Some(false)) => a == b,
        _ => true,
    }
}

fn always(condition: &str) -> bool {
    let inner = condition
        .trim()
        .trim_start_matches("${{")
        .trim_end_matches("}}")
        .trim();
    matches!(inner, "always()" | "!cancelled()" | "success()" | "true")
}

/// The variables that make cargo compile everything again.
fn compiler_flags(env: &BTreeMap<String, String>) -> BTreeMap<&str, &str> {
    env.iter()
        .filter(|(name, _)| {
            matches!(
                name.as_str(),
                "RUSTFLAGS" | "CARGO_ENCODED_RUSTFLAGS" | "RUSTC"
            ) || name.starts_with("CARGO_PROFILE_")
        })
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

impl Job {
    /// True if the workflow says in plain text where and what the call builds.
    fn is_fixed(&self, call: &Call) -> bool {
        call.cargo.is_fixed() && !self.system.contains("${{") && !self.toolchain.contains("${{")
    }
}

impl Call {
    /// False if the call builds into a folder of its own, which is meant to be apart.
    fn env_is_plain(&self) -> bool {
        !self.env.contains_key("CARGO_TARGET_DIR")
            && !self
                .command
                .words
                .iter()
                .any(|w| w.starts_with("--target-dir"))
    }

    /// True if one run of the job can reach both calls.
    fn with(&self, other: &Self) -> bool {
        let shell = self.text != other.text || !self.command.excludes(&other.command);
        shell && same_condition(self.condition.as_deref(), other.condition.as_deref())
    }
}

// ---- BP-03 ----------------------------------------------------------------------------------

/// BP-03: two calls of a job compile the same code with other flags or another profile.
fn rebuilt_in_a_job(job: &Job) -> Vec<Finding> {
    let calls: Vec<&Call> = job
        .calls
        .iter()
        .filter(|c| c.cargo.kind != Kind::Coverage && c.env_is_plain())
        .collect();
    let mut findings = Vec::new();
    for (i, second) in calls.iter().enumerate() {
        let change = calls[..i]
            .iter()
            .rev()
            .filter(|first| first.with(second))
            .find_map(|first| Some((first, what_changed(first, second)?)));
        if let Some((first, change)) = change {
            let cause = format!(
                "compiles again what {} compiled, because {change}",
                first.place
            );
            let fix = "use the same flags and the same profile in both steps";
            findings.push(finding("BP-03", &second.place, cause, fix));
            // The calls behind this one would only repeat it.
            break;
        }
    }
    findings
}

fn what_changed(first: &Call, second: &Call) -> Option<String> {
    let (a, b) = (&first.cargo, &second.cargo);
    let (flags_a, flags_b) = (compiler_flags(&first.env), compiler_flags(&second.env));
    let same_profile =
        a.settings.release == b.settings.release && a.settings.profile == b.settings.profile;
    if same_profile && a.settings.target == b.settings.target && flags_a != flags_b {
        let names = flags_a
            .keys()
            .chain(flags_b.keys())
            .collect::<BTreeSet<_>>();
        let changed: Vec<_> = names
            .into_iter()
            .filter(|name| flags_a.get(**name) != flags_b.get(**name))
            .map(|name| format!("`{name}`"))
            .collect();
        return Some(format!("{} changed", changed.join(" and ")));
    }
    let same_work = a.kind == b.kind && a.scope == b.scope && a.filter == b.filter;
    let same_code =
        a.settings.features == b.settings.features && a.settings.target == b.settings.target;
    (same_work && same_code && !same_profile).then(|| "the profile changed".to_string())
}

// ---- BP-04 and BP-06 ------------------------------------------------------------------------

/// BP-04: a workflow runs the same tests twice. BP-06: one of the two measures coverage.
fn tests_run_twice(workflow: &Workflow) -> Vec<Finding> {
    let runs: Vec<(&Job, &Call)> = workflow
        .jobs
        .iter()
        .flat_map(|job| job.calls.iter().map(move |call| (job, call)))
        .filter(|(_, call)| call.cargo.runs_tests())
        .collect();
    let mut findings = Vec::new();
    for (i, second) in runs.iter().enumerate() {
        if let Some(first) = runs[..i].iter().find(|first| is_repeated(first, second)) {
            findings.push(repeated_run(first, second));
        }
    }
    findings
}

fn is_repeated(first: &(&Job, &Call), second: &(&Job, &Call)) -> bool {
    let ((job_a, a), (job_b, b)) = (first, second);
    // BP-05 reports a run that only starts because the one before it failed.
    let retry = a.text == b.text && a.command.list == b.command.list;
    let known = job_a.id == job_b.id || (job_a.is_fixed(a) && job_b.is_fixed(b));
    let together =
        known && job_a.system == job_b.system && can_run_together(job_a, job_b) && a.with(b);
    together
        && !retry
        && toolchain(job_a, a) == toolchain(job_b, b)
        && (a.cargo.covers(&b.cargo) || b.cargo.covers(&a.cargo))
}

/// Coverage may need another compiler than the tests; that is no reason to run both.
fn toolchain(job: &Job, call: &Call) -> String {
    match call.cargo.kind {
        Kind::Coverage => String::new(),
        _ if call.cargo.settings.toolchain.is_empty() => job.toolchain.clone(),
        _ => call.cargo.settings.toolchain.clone(),
    }
}

fn repeated_run(first: &(&Job, &Call), second: &(&Job, &Call)) -> Finding {
    let coverage = |run: &(&Job, &Call)| run.1.cargo.kind == Kind::Coverage;
    let (rule, cause, fix) = match (coverage(first), coverage(second)) {
        (true, false) => (
            "BP-06",
            format!(
                "runs tests that the coverage run at {} runs too",
                first.1.place
            ),
            "let the coverage run be the test run",
        ),
        (false, true) => (
            "BP-06",
            format!(
                "measures coverage with tests that {} runs too",
                first.1.place
            ),
            "let the coverage run be the test run",
        ),
        _ => (
            "BP-04",
            format!("runs the same tests as {}", first.1.place),
            "remove one of the two runs, or give each its own part of the tests",
        ),
    };
    finding(rule, &second.1.place, cause, fix)
}

// ---- BP-05 ----------------------------------------------------------------------------------

/// BP-05: `cargo test .. || cargo test ..` runs the tests again when one of them fails.
fn repeated_when_red(inputs: &Inputs) -> Vec<Finding> {
    let mut findings = Vec::new();
    for script in &inputs.scripts {
        let commands = shell::commands(&script.text);
        let runs: Vec<&Command> = commands
            .iter()
            .filter(|c| cargo_call::parse(c, &inputs.aliases).is_some_and(|call| call.runs_tests()))
            .collect();
        for (i, first) in runs.iter().enumerate() {
            let starts_a_list = !runs[..i].iter().any(|c| c.list == first.list);
            let repeats = runs[i + 1..]
                .iter()
                .filter(|c| c.list == first.list && c.fallback);
            let repeats: Vec<_> = repeats.filter(|c| !c.excludes(first)).collect();
            if let (true, Some(second)) = (starts_a_list, repeats.first()) {
                let cause = format!(
                    "runs tests up to {} more times if the run at {} fails, so a test that fails \
                     once can end green",
                    repeats.len(),
                    script.place(first.line)
                );
                let fix = "choose the command before the run, and let one failed run be the result";
                findings.push(finding("BP-05", &script.place(second.line), cause, fix));
            }
        }
    }
    findings
}

// ---- BP-07 ----------------------------------------------------------------------------------

/// Programs that do not call cargo.
const PLAIN_PROGRAMS: &[&str] = &[
    "awk", "break", "cat", "cd", "chmod", "cmp", "continue", "cp", "curl", "cut", "date", "diff",
    "echo", "exit", "export", "false", "find", "for", "gh", "git", "grep", "head", "jq", "local",
    "ls", "mkdir", "mktemp", "mv", "printf", "pwd", "read", "return", "rm", "rustc", "rustup",
    "sed", "set", "shift", "sleep", "sort", "tail", "tar", "tee", "test", "touch", "tr", "trap",
    "true", "uniq", "unzip", "wc", "wget", "xargs", "zip", "[", "[[", ":",
];

/// BP-07: a cache for compiled code in a job that compiles nothing, or an sccache that cargo is
/// not told about.
fn cache_without_use(job: &Job, configured_wrapper: bool) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (action, place) in &job.actions {
        if action.starts_with("Swatinem/rust-cache@") && compiles_nothing(job) {
            let cause = format!(
                "job `{}` restores and saves a cache for cargo, but compiles nothing",
                job.id
            );
            findings.push(finding("BP-07", place, cause, "remove the cache step"));
        }
        let told = configured_wrapper || job.raw.contains("RUSTC_WRAPPER") || sets_wrapper(job);
        if action.contains("sccache-action@") && !told {
            let cause = format!("job `{}` installs sccache, but nothing sets RUSTC_WRAPPER, so cargo does not use it", job.id);
            findings.push(finding(
                "BP-07",
                place,
                cause,
                "set RUSTC_WRAPPER: sccache for the job",
            ));
        }
    }
    findings
}

fn sets_wrapper(job: &Job) -> bool {
    job.env.contains_key("RUSTC_WRAPPER") || job.env.contains_key("CARGO_BUILD_RUSTC_WRAPPER")
}

fn compiles_nothing(job: &Job) -> bool {
    let plain = |program: &String| PLAIN_PROGRAMS.contains(&program.as_str());
    job.calls.is_empty() && !job.raw.contains("cargo") && job.unknown_programs.iter().all(plain)
}
