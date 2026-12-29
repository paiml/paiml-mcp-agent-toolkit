//! The calls of cargo that a CI workflow makes: directly, through a script, or through make.

use super::cargo_call::{self, CargoCall};
use super::shell::{self, Command};
use super::{NotMeasured, Place};
use crate::yaml::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A script is followed into other scripts and make targets this deep.
const MAX_DEPTH: usize = 5;

/// One call of cargo in a job.
#[derive(Debug, Clone)]
pub(super) struct Call {
    pub cargo: CargoCall,
    pub place: Place,
    /// The `if:` of the step.
    pub condition: Option<String>,
    /// The environment of the step, with the assignments in front of the call.
    pub env: BTreeMap<String, String>,
    pub command: Command,
    /// The text the command is in. Two calls in the same text can exclude each other.
    pub text: usize,
}

#[derive(Debug, Default)]
pub(super) struct Job {
    pub id: String,
    pub condition: Option<String>,
    /// `linux`, `windows`, `macos`, or the expression as it is.
    pub system: String,
    pub toolchain: String,
    pub calls: Vec<Call>,
    /// `uses:` of the steps, with the line.
    pub actions: Vec<(String, Place)>,
    pub env: BTreeMap<String, String>,
    /// Programs that may call cargo without our knowing.
    pub unknown_programs: BTreeSet<String>,
    /// The whole text of the job.
    pub raw: String,
}

#[derive(Debug, Default)]
pub(super) struct Workflow {
    pub jobs: Vec<Job>,
}

/// Every script with its place in a file.
#[derive(Debug, Clone)]
pub(super) struct Script {
    pub file: String,
    /// Line of the file on which the script starts, from 1.
    pub first_line: usize,
    pub text: String,
}

impl Script {
    pub(super) fn place(&self, line: usize) -> Place {
        Place {
            file: self.file.clone(),
            line: self.first_line + line,
        }
    }
}

/// What the scan reads.
#[derive(Debug, Default)]
pub(super) struct Inputs {
    pub root: PathBuf,
    pub workflows: Vec<Workflow>,
    /// Every script: steps of workflows, `*.sh` and make targets.
    pub scripts: Vec<Script>,
    pub not_measured: Vec<NotMeasured>,
    /// `[alias]` of the cargo configuration.
    pub aliases: BTreeMap<String, Vec<String>>,
    /// `build.rustc-wrapper` of the cargo configuration is set.
    pub configured_wrapper: bool,
    /// The profiles of nextest that leave tests out, with their filter.
    pub nextest_filters: BTreeMap<String, String>,
    make_targets: BTreeMap<String, MakeTarget>,
    texts: usize,
}

#[derive(Debug, Clone)]
struct MakeTarget {
    needs: Vec<String>,
    recipe: Script,
}

/// Reads everything below `root` that says how the project is built.
pub(super) fn read(root: &Path) -> Inputs {
    let mut inputs = Inputs {
        root: root.to_path_buf(),
        ..Inputs::default()
    };
    read_cargo_config(&mut inputs);
    read_nextest_config(&mut inputs);
    read_makefile(&mut inputs);
    read_shell_scripts(&mut inputs);
    read_workflows(&mut inputs);
    let nothing = inputs.workflows.is_empty() && inputs.scripts.is_empty();
    if nothing && !root.join("Cargo.toml").is_file() {
        let input = root.display().to_string();
        inputs.missing(&input, "has no Cargo.toml, workflow, script or Makefile");
    }
    inputs
}

impl Inputs {
    /// The text of a file, or `None`. A file that exists and cannot be read is noted.
    fn text(&mut self, file: &str) -> Option<String> {
        match std::fs::read_to_string(self.root.join(file)) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                self.missing(file, &format!("cannot be read: {e}"));
                None
            }
        }
    }

    fn toml(&mut self, file: &str) -> Option<toml::Value> {
        let text = self.text(file)?;
        match text.parse::<toml::Table>() {
            Ok(table) => Some(toml::Value::Table(table)),
            Err(e) => {
                self.missing(file, &format!("is no valid TOML: {}", e.message()));
                None
            }
        }
    }

    pub(super) fn missing(&mut self, input: &str, reason: &str) {
        self.not_measured.push(NotMeasured {
            input: input.to_string(),
            reason: reason.to_string(),
        });
    }

    /// The files with one of the endings directly in a folder or below it, sorted.
    fn files(&mut self, folder: &str, endings: &[&str]) -> Vec<String> {
        let mut found = Vec::new();
        for entry in walkdir::WalkDir::new(self.root.join(folder)).sort_by_file_name() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e)
                    if e.io_error().map(std::io::Error::kind)
                        == Some(std::io::ErrorKind::NotFound) =>
                {
                    continue
                }
                Err(e) => {
                    self.missing(folder, &format!("cannot be read: {e}"));
                    continue;
                }
            };
            let path = entry.path();
            let ending = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if entry.file_type().is_file() && endings.contains(&ending) {
                let relative = path.strip_prefix(&self.root).unwrap_or(path);
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
        found
    }
}

fn read_cargo_config(inputs: &mut Inputs) {
    let Some(config) = inputs.toml(".cargo/config.toml") else {
        return;
    };
    let wrapper = config.get("build").and_then(|b| b.get("rustc-wrapper"));
    inputs.configured_wrapper = wrapper.is_some();
    let aliases = config.get("alias").and_then(toml::Value::as_table);
    for (name, value) in aliases.into_iter().flatten() {
        let words = match value {
            toml::Value::String(text) => text.split_whitespace().map(str::to_string).collect(),
            toml::Value::Array(list) => list
                .iter()
                .filter_map(|w| w.as_str().map(str::to_string))
                .collect(),
            _ => continue,
        };
        inputs.aliases.insert(name.clone(), words);
    }
}

fn read_nextest_config(inputs: &mut Inputs) {
    let Some(config) = inputs.toml(".config/nextest.toml") else {
        return;
    };
    let profiles = config.get("profile").and_then(toml::Value::as_table);
    for (name, profile) in profiles.into_iter().flatten() {
        if let Some(filter) = profile.get("default-filter").and_then(toml::Value::as_str) {
            inputs
                .nextest_filters
                .insert(name.clone(), filter.to_string());
        }
    }
}

fn read_makefile(inputs: &mut Inputs) {
    let Some(text) = inputs.text("Makefile") else {
        return;
    };
    let mut names: Vec<String> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if let Some(recipe) = line.strip_prefix('\t') {
            for name in &names {
                if let Some(target) = inputs.make_targets.get_mut(name) {
                    push_recipe_line(&mut target.recipe, number + 1, recipe);
                }
            }
        } else if let Some((targets, needs)) = make_rule(line) {
            names = targets.split_whitespace().map(str::to_string).collect();
            for name in &names {
                let recipe = Script {
                    file: "Makefile".into(),
                    first_line: 0,
                    text: String::new(),
                };
                let target = inputs.make_targets.entry(name.clone());
                let target = target.or_insert(MakeTarget {
                    needs: Vec::new(),
                    recipe,
                });
                target
                    .needs
                    .extend(needs.split_whitespace().map(str::to_string));
            }
        }
    }
    let recipes = inputs.make_targets.values().map(|t| t.recipe.clone());
    inputs
        .scripts
        .extend(recipes.filter(|r| !r.text.is_empty()));
}

/// `name: needs`. Not an assignment, and not a rule of make itself such as `.PHONY`.
fn make_rule(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(['#', ' ', '.', '\t']) {
        return None;
    }
    let (names, needs) = line.split_once(':')?;
    let needs = needs.trim_start_matches(':');
    let is_assignment = needs.starts_with('=') || names.contains('=');
    (!is_assignment).then(|| (names, needs.split(['#', ';', '=']).next().unwrap_or("")))
}

/// Adds the line and keeps the numbers right: blank lines stand for what lies between.
fn push_recipe_line(recipe: &mut Script, number: usize, line: &str) {
    if recipe.text.is_empty() {
        recipe.first_line = number;
    }
    let have = recipe.text.matches('\n').count();
    let want = number - recipe.first_line;
    for _ in have..want {
        recipe.text.push('\n');
    }
    recipe.text.push_str(&make_variables(line));
    recipe.text.push('\n');
}

/// `$(NAME)` is a variable in make and a command in a shell.
fn make_variables(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("$(") {
        out.push_str(&rest[..at]);
        rest = &rest[at + 2..];
        match rest.split_once(')') {
            Some((name, behind)) if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                out.push_str(&format!("${{{name}}}"));
                rest = behind;
            }
            _ => out.push_str("$("),
        }
    }
    out.push_str(rest);
    out.replace("$$", "$")
}

fn read_shell_scripts(inputs: &mut Inputs) {
    let mut files = inputs.files("scripts", &["sh"]);
    files.extend(inputs.files(".github", &["sh"]));
    for file in files {
        if let Some(text) = inputs.text(&file) {
            inputs.scripts.push(Script {
                file,
                first_line: 1,
                text,
            });
        }
    }
}

fn read_workflows(inputs: &mut Inputs) {
    for file in inputs.files(".github/workflows", &["yml", "yaml"]) {
        let Some(text) = inputs.text(&file) else {
            continue;
        };
        match crate::yaml::from_str::<Value>(&text) {
            Ok(document) => {
                let workflow = read_workflow(inputs, &file, &text, &document);
                inputs.workflows.push(workflow);
            }
            Err(e) => inputs.missing(&file, &format!("is no valid YAML: {e}")),
        }
    }
}

fn read_workflow(inputs: &mut Inputs, file: &str, text: &str, document: &Value) -> Workflow {
    let mut workflow = Workflow { jobs: Vec::new() };
    let env = strings(document.get("env"));
    let lines: Vec<&str> = text.lines().collect();
    let mut from = position(&lines, 0, |l| l.trim_end() == "jobs:").unwrap_or(0);
    for (id, node) in document
        .get("jobs")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let header = format!("{id}:");
        from = position(&lines, from, |l| l.trim() == header).unwrap_or(from);
        let end = position(&lines, from + 1, |l| {
            indent(l) <= indent(lines[from]) && !blank(l)
        });
        let source = Source {
            file,
            lines: &lines[..end.unwrap_or(lines.len())],
        };
        workflow
            .jobs
            .push(read_job(inputs, &source, from, id, node, &env));
    }
    workflow
}

/// The lines of a workflow up to the end of a job.
struct Source<'a> {
    file: &'a str,
    lines: &'a [&'a str],
}

fn blank(line: &str) -> bool {
    line.trim().is_empty() || line.trim_start().starts_with('#')
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn position(lines: &[&str], from: usize, matches: impl Fn(&str) -> bool) -> Option<usize> {
    let found = lines.iter().skip(from).position(|l| matches(l))?;
    Some(found + from)
}

fn strings(node: Option<&Value>) -> BTreeMap<String, String> {
    let entries = node.and_then(Value::as_object).into_iter().flatten();
    entries
        .map(|(name, value)| (name.clone(), scalar(value)))
        .collect()
}

fn scalar(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

fn read_job(
    inputs: &mut Inputs,
    source: &Source<'_>,
    header: usize,
    id: &str,
    node: &Value,
    env: &BTreeMap<String, String>,
) -> Job {
    let mut job = Job {
        id: id.to_string(),
        condition: node.get("if").map(scalar),
        system: system(node.get("runs-on")),
        env: env.clone(),
        raw: source.lines.get(header..).unwrap_or_default().join("\n"),
        ..Job::default()
    };
    job.env.extend(strings(node.get("env")));
    if let Some(uses) = node.get("uses").and_then(Value::as_str) {
        if !uses.starts_with("./") {
            let input = format!("{}: job {id}", source.file);
            inputs.missing(
                &input,
                &format!("runs {uses}, which is in another repository"),
            );
        }
    }
    let mut line = header;
    let steps = node.get("steps").and_then(Value::as_array);
    for step in steps.into_iter().flatten() {
        line = read_step(inputs, source, &mut job, line, step);
    }
    job
}

/// Runners with another operating system build something else.
fn system(runs_on: Option<&Value>) -> String {
    let text = runs_on.map(scalar).unwrap_or_default().to_lowercase();
    let known = ["windows", "macos"]
        .into_iter()
        .find(|name| text.contains(name));
    match known {
        Some(name) => name.to_string(),
        None if text.contains("matrix.") => text,
        None => "linux".to_string(),
    }
}

/// Reads one step and returns the line behind it.
fn read_step(
    inputs: &mut Inputs,
    source: &Source<'_>,
    job: &mut Job,
    from: usize,
    step: &Value,
) -> usize {
    if let Some(uses) = step.get("uses").and_then(Value::as_str) {
        let line = position(source.lines, from, |l| l.contains(uses)).unwrap_or(from);
        if let Some((_, version)) = uses.split_once("rust-toolchain@") {
            let input = step.get("with").and_then(|w| w.get("toolchain"));
            job.toolchain = input.map_or_else(|| version.to_string(), scalar);
        }
        let place = Place {
            file: source.file.to_string(),
            line: line + 1,
        };
        if uses.starts_with("./") {
            job.unknown_programs.insert(uses.to_string());
        }
        job.actions.push((uses.to_string(), place));
        return line + 1;
    }
    let Some(run) = step.get("run").map(scalar) else {
        return from;
    };
    let first = run
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let skipped = run.lines().take_while(|l| l.trim().is_empty()).count();
    let line = position(source.lines, from, |l| l.contains(first)).unwrap_or(from);
    let script = Script {
        file: source.file.to_string(),
        first_line: (line + 1).saturating_sub(skipped),
        text: run,
    };
    let mut env = job.env.clone();
    env.extend(strings(step.get("env")));
    let mut reader = StepReader {
        inputs,
        job,
        env,
        condition: step.get("if").map(scalar),
        seen: BTreeSet::new(),
    };
    reader.read(&script, 0);
    inputs.scripts.push(script);
    line + 1
}

/// Follows the script of one step.
struct StepReader<'a> {
    inputs: &'a mut Inputs,
    job: &'a mut Job,
    env: BTreeMap<String, String>,
    condition: Option<String>,
    /// Scripts and make targets that were followed already.
    seen: BTreeSet<String>,
}

impl StepReader<'_> {
    fn read(&mut self, script: &Script, depth: usize) {
        self.inputs.texts += 1;
        let text = self.inputs.texts;
        for command in shell::commands(&script.text) {
            if let Some(cargo) = cargo_call::parse(&command, &self.inputs.aliases) {
                self.add(cargo, script.place(command.line), command, text);
            } else {
                self.follow(&command, depth);
            }
        }
    }

    fn add(&mut self, mut cargo: CargoCall, place: Place, command: Command, text: usize) {
        let profile = cargo.nextest_profile.as_deref().unwrap_or("default");
        if let (true, Some(filter)) = (cargo.nextest, self.inputs.nextest_filters.get(profile)) {
            cargo.filter.insert(filter.clone());
        }
        let mut env = self.env.clone();
        env.extend(cargo.env.clone());
        self.job.calls.push(Call {
            cargo,
            place,
            condition: self.condition.clone(),
            env,
            command,
            text,
        });
    }

    fn follow(&mut self, command: &Command, depth: usize) {
        let (_, words) = cargo_call::program(&command.words);
        let Some((program, args)) = words.split_first() else {
            return;
        };
        let program = program.trim_start_matches(['@', '-', '+']);
        if depth >= MAX_DEPTH {
            self.job.unknown_programs.insert(program.to_string());
        } else if matches!(program, "make" | "gmake" | "${MAKE}") && self.make(args, depth) {
        } else if let Some(file) = script_file(program, args) {
            self.script(&file, depth);
        } else {
            self.job.unknown_programs.insert(program.to_string());
        }
    }

    /// False if the targets are in another folder or unknown.
    fn make(&mut self, args: &[String], depth: usize) -> bool {
        if args.iter().any(|a| a == "-C" || a == "-f") {
            return false;
        }
        let names = args
            .iter()
            .filter(|a| !a.starts_with('-') && !a.contains('='));
        let mut found = false;
        for name in names {
            found |= self.make_target(name, depth + 1);
        }
        found
    }

    fn make_target(&mut self, name: &str, depth: usize) -> bool {
        let Some(target) = self.inputs.make_targets.get(name).cloned() else {
            return false;
        };
        if depth <= MAX_DEPTH && self.seen.insert(format!("make {name}")) {
            for need in &target.needs {
                self.make_target(need, depth + 1);
            }
            self.read(&target.recipe, depth);
        }
        true
    }

    fn script(&mut self, file: &str, depth: usize) {
        if !self.seen.insert(file.to_string()) {
            return;
        }
        match self.inputs.text(file) {
            Some(text) => {
                let script = Script {
                    file: file.to_string(),
                    first_line: 1,
                    text,
                };
                self.read(&script, depth + 1);
            }
            None => {
                self.job.unknown_programs.insert(file.to_string());
            }
        }
    }
}

/// `bash scripts/x.sh` or `./scripts/x.sh`.
fn script_file(program: &str, args: &[String]) -> Option<String> {
    let file = match program {
        "bash" | "sh" | "source" | "." => args.iter().find(|a| !a.starts_with('-'))?,
        _ => program,
    };
    let file = file.trim_start_matches("./");
    (file.ends_with(".sh") && !file.contains('$')).then(|| file.to_string())
}
