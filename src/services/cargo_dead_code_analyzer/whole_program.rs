//! Dead code in a Rust package, decided by the compiler over the whole package.
//!
//! The library and every program and example are compiled as one program (see [`super::shadow`]),
//! once for each set of features. An item is dead if the compiler calls it dead in one set, and
//! in no other set and in no other copy of its file it is used. A second compilation with the
//! tests says which dead items only tests use.

use super::inactive::inactive_lines;
use super::left_out::take_uncertain;
use super::rustc_call::{CrateKind, Features, RustcCall};
use super::shadow::{module_tree, Library, Public, Shadow};
use super::{dead_items_in, isolated_target_dir, CargoDeadCodeAnalyzer, DeadItem};
use crate::models::dead_code::CompilerScanReport;
use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

pub(super) struct Judged {
    pub items: Vec<(PathBuf, DeadItem)>,
    pub scan: CompilerScanReport,
}

/// What stopped a measurement. It goes into the report.
type Reason = String;

impl CargoDeadCodeAnalyzer {
    /// The inner error says why the package cannot be read as one program.
    pub(super) async fn judge_whole_program(
        &self,
        deadline: Instant,
    ) -> Result<std::result::Result<Judged, Reason>> {
        if std::env::var("PMAT_DEAD_CODE_SKIP").is_ok() {
            return Ok(Err("PMAT_DEAD_CODE_SKIP is set".to_string()));
        }
        // Cargo may write the lockfile. This puts it back.
        let guard = super::LockfileGuard::acquire(&self.cargo_root);
        let judged = self.judge(deadline).await;
        if let super::LockfileRestore::Failed(detail) = guard.restore() {
            anyhow::bail!(
                "dead-code analysis modified the analysed project and could not undo it: {detail}"
            );
        }
        judged
    }

    async fn judge(&self, deadline: Instant) -> Result<std::result::Result<Judged, Reason>> {
        let package = match Package::read(&self.cargo_root) {
            Ok(package) => package,
            Err(reason) => return Ok(Err(reason)),
        };
        let run = Run {
            analyzer: self,
            package: &package,
            target_dir: isolated_target_dir(&self.cargo_root),
            deadline,
        };
        let measured = match run.measure_sets().await? {
            Ok(measured) => measured,
            Err(reason) => return Ok(Err(reason)),
        };
        let Measured {
            sets,
            mut unmeasured,
        } = measured;
        if sets.is_empty() {
            return Ok(Err(unmeasured.join("; ")));
        }
        if let Some(program) = package.program_in_no_set(&sets) {
            return Ok(Err(format!(
                "no set of features that compiles builds the program {program}"
            )));
        }
        let tests = match run.compile_tests(&sets).await? {
            Ok(compiled) => {
                if compiled.dropped > 0 {
                    let count = compiled.dropped;
                    unmeasured.push(format!("what examples and tests use that do not compile in one program with the rest ({count})"));
                }
                Some(compiled)
            }
            Err(reason) => {
                unmeasured.push(format!("which items only tests use ({reason})"));
                None
            }
        };
        let names: Vec<_> = sets.iter().map(|(features, ..)| features.name()).collect();
        let detail = package.describe(&names, &unmeasured);
        let sets: Vec<Compiled> = sets.into_iter().map(|(.., compiled)| compiled).collect();
        let mut items = dead_in(&sets, tests.as_ref(), !self.exclude_tests);
        let uncertain = take_uncertain(&mut items, &package.files(), |file| {
            let read_by = sets.iter().chain(&tests);
            let read_by = read_by.filter(|set| set.copies.contains_key(file));
            // What only `cfg(test)` leaves out is a test, not another platform.
            let with_tests = |set: &Compiled| {
                let mut cfgs = set.cfgs.clone();
                cfgs.insert("test".to_string());
                [set.cfgs.clone(), cfgs]
            };
            read_by.flat_map(with_tests).collect()
        });
        let describe = |(file, item): (PathBuf, DeadItem)| {
            let file = file.strip_prefix(&self.cargo_root).unwrap_or(&file);
            format!("{}:{} {}", file.display(), item.line, item.name)
        };
        let uncertain = uncertain
            .into_iter()
            .filter_map(|item| self.in_scope_finding(item));
        let uncertain = uncertain.map(describe).collect();
        let built = module_tree(&self.cargo_root.join("build.rs"));
        let judged = items
            .into_iter()
            // The build script can use an item of a file that it includes.
            .filter(|(file, _)| !built.contains_key(file))
            // Nobody edits what the build script wrote.
            .filter(|(file, _)| !file.starts_with(&run.target_dir))
            .filter_map(|item| self.in_scope_finding(item));
        Ok(Ok(Judged {
            items: judged.collect(),
            scan: CompilerScanReport {
                detail,
                uncertain,
                ..CompilerScanReport::full()
            },
        }))
    }
}

/// The targets of the package, and who may use the public items of its library.
struct Package {
    folder: PathBuf,
    workspace: PathBuf,
    targets: Vec<Value>,
    /// Why every public item counts as used, if it does.
    public_because: Option<String>,
    /// The items of the library root that the project calls its public API.
    public_api: Vec<String>,
}

impl Package {
    fn read(folder: &Path) -> std::result::Result<Self, Reason> {
        let output = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .current_dir(folder)
            .output()
            .map_err(|e| e.to_string())?;
        let metadata: Value = serde_json::from_slice(&output.stdout)
            .map_err(|_| String::from_utf8_lossy(&output.stderr).trim().to_string())?;
        let manifest = folder.join("Cargo.toml");
        let is_this = |p: &&Value| p["manifest_path"].as_str().map(Path::new) == Some(&manifest);
        let packages = metadata["packages"].as_array().into_iter().flatten();
        let package = packages.clone().find(is_this);
        let package = package.ok_or("cargo metadata does not name the package")?;
        let targets = package["targets"].as_array().cloned().unwrap_or_default();
        let users = packages.filter(|p| depends_on(p, folder));
        let users: Vec<&str> = users.filter_map(|p| p["name"].as_str()).collect();
        let workspace = metadata["workspace_root"].as_str().unwrap_or_default();
        Ok(Self {
            folder: folder.to_path_buf(),
            workspace: PathBuf::from(workspace),
            public_because: why_public(&targets, &users),
            public_api: listed_public_api(folder),
            targets,
        })
    }

    fn library(&self) -> Option<&Value> {
        let is_library = |t: &&Value| t["kind"].as_array().is_some_and(|k| k.iter().any(is_lib));
        self.targets.iter().find(is_library)
    }

    /// The target whose call of rustc is repeated.
    fn main_target(&self) -> Option<&Value> {
        let mut plain = self.programs().filter(|t| t["required-features"].is_null());
        let program = plain.next().or_else(|| self.programs().next());
        self.library().or(program)
    }

    fn program_in_no_set(&self, sets: &[(Features, RustcCall, Compiled)]) -> Option<&str> {
        let is_built = |program: &Value| {
            let mut calls = sets.iter().map(|(_, call, _)| call);
            calls.any(|call| call.has_features(&program["required-features"]))
        };
        let program = self.programs().find(|p| !is_built(p))?;
        program["name"].as_str()
    }

    fn programs(&self) -> impl Iterator<Item = &Value> {
        self.targets.iter().filter(|t| t["kind"][0] == "bin")
    }

    /// What went wrong, and which examples and tests to leave out next time. A program that does
    /// not compile is never left out: without it, live code looks dead.
    fn failure(&self, messages: &str, shadow: &Shadow, entries: &[PathBuf]) -> Failure {
        let messages = messages.lines();
        let messages = messages.filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let errors = messages.filter(|m| m["level"] == "error" && m["spans"][0].is_object());
        let errors: Vec<Value> = errors.collect();
        let Some(first) = errors.first() else {
            return Failure::because("rustc failed without a message".to_string());
        };
        let programs: Vec<PathBuf> = self.programs().filter_map(source_of).collect();
        let entry_of = |error: &Value| {
            let file = error["spans"][0]["file_name"].as_str()?;
            let entry = shadow.entry_of(Path::new(file))?;
            (!programs.contains(entries.get(entry)?)).then_some(entry)
        };
        let reason = describe_error(first, shadow);
        Failure {
            reason,
            entries: errors.iter().filter_map(entry_of).collect(),
        }
    }

    fn kind(&self) -> CrateKind {
        match self.public_because {
            Some(_) => CrateKind::Library,
            None => CrateKind::Program,
        }
    }

    /// The root files of the programs and examples, and for tests also of the tests and benches.
    fn entries(&self, call: &RustcCall, kind: CrateKind) -> Vec<PathBuf> {
        let is_entry = |t: &&Value| match t["kind"][0].as_str() {
            Some("bin" | "example") => true,
            Some("test" | "bench") => kind == CrateKind::Tests,
            _ => false,
        };
        let targets = self.targets.iter().filter(is_entry);
        let built = targets.filter(|t| call.has_features(&t["required-features"]));
        built.filter_map(source_of).collect()
    }

    /// The files of the library, the programs and the examples, with their text.
    fn files(&self) -> BTreeMap<PathBuf, String> {
        let is_test = |t: &Value| t["kind"][0] == "test" || t["kind"][0] == "custom-build";
        let targets = self.targets.iter().filter(|t| !is_test(t));
        let roots = targets.filter_map(source_of);
        roots.flat_map(|root| module_tree(&root)).collect()
    }

    fn describe(&self, sets: &[&str], unmeasured: &[String]) -> String {
        let mut text = format!(
            "rustc read the package as one program with {}. ",
            sets.join(", ")
        );
        match &self.public_because {
            Some(reason) => text.push_str(&format!("Public items count as used: {reason}")),
            None => text.push_str("A public item that no program and no example reaches is dead"),
        }
        if !unmeasured.is_empty() {
            text.push_str(&format!(". Not measured: {}", unmeasured.join("; ")));
        }
        text
    }
}

fn is_lib(kind: &Value) -> bool {
    let kinds = ["lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"];
    kind.as_str().is_some_and(|k| kinds.contains(&k))
}

fn source_of(target: &Value) -> Option<PathBuf> {
    target["src_path"].as_str().map(PathBuf::from)
}

fn depends_on(package: &Value, folder: &Path) -> bool {
    let mut dependencies = package["dependencies"].as_array().into_iter().flatten();
    dependencies.any(|d| d["path"].as_str().map(Path::new) == Some(folder))
}

/// Can code outside the package use its public items?
fn why_public(targets: &[Value], users: &[&str]) -> Option<String> {
    let has = |kind: &str| {
        let kinds = targets.iter().filter_map(|t| t["kind"].as_array());
        kinds.flatten().any(|k| k == kind)
    };
    let foreign = ["dylib", "cdylib", "staticlib", "proc-macro"];
    if let Some(kind) = foreign.iter().find(|kind| has(kind)) {
        Some(format!("the library is a {kind}, which other code loads"))
    } else if !users.is_empty() {
        Some(format!(
            "the workspace uses the library in {}",
            users.join(", ")
        ))
    } else if !has("bin") {
        Some("the package has no program, so its library is for others".to_string())
    } else {
        None
    }
}

/// `public_api` in the section `[dead_code]` of `.pmat-gates.toml`.
fn listed_public_api(folder: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(folder.join(".pmat-gates.toml")).unwrap_or_default();
    let table: toml::Table = text.parse().unwrap_or_default();
    let listed = table.get("dead_code").and_then(|t| t.get("public_api"));
    let names = listed.and_then(toml::Value::as_array).into_iter().flatten();
    names.filter_map(|n| n.as_str().map(String::from)).collect()
}

struct Run<'a> {
    analyzer: &'a CargoDeadCodeAnalyzer,
    package: &'a Package,
    target_dir: PathBuf,
    deadline: Instant,
}

impl Run<'_> {
    async fn measure_sets(&self) -> Result<std::result::Result<Measured, Reason>> {
        let mut sets: Vec<(Features, RustcCall, Compiled)> = Vec::new();
        let mut unmeasured = Vec::new();
        for features in Features::EVERY {
            let reason = match self.capture(features).await? {
                Ok(call) if sets.iter().any(|(_, c, _)| c.cfgs() == call.cfgs()) => continue,
                Ok(call) => match self.compile(&call, self.package.kind()).await? {
                    Ok(compiled) => {
                        sets.push((features, call, compiled));
                        continue;
                    }
                    Err(reason) => reason,
                },
                Err(reason) => reason,
            };
            // Without this set, the items that only it uses would look dead.
            if self.cargo_builds(features).await? {
                return Ok(Err(format!("{}: {reason}", features.name())));
            }
            unmeasured.push(format!("{}, which do not compile", features.name()));
        }
        Ok(Ok(Measured { sets, unmeasured }))
    }

    /// With the most features that compile, because tests stand behind features too.
    async fn compile_tests(
        &self,
        sets: &[(Features, RustcCall, Compiled)],
    ) -> Result<std::result::Result<Compiled, Reason>> {
        let mut calls: Vec<&RustcCall> = sets.iter().map(|(_, call, _)| call).collect();
        calls.sort_by_key(|call| std::cmp::Reverse(call.cfgs().len()));
        let mut result = Err("there is no set of features".to_string());
        for call in calls {
            result = self.compile(call, CrateKind::Tests).await?;
            if result.is_ok() {
                break;
            }
        }
        Ok(result)
    }

    async fn cargo_builds(&self, features: Features) -> Result<bool> {
        let mut cargo = features.cargo_check(&self.target_dir);
        cargo.current_dir(&self.package.folder);
        let output = self.analyzer.output_before(cargo, self.deadline).await?;
        Ok(output.status.success())
    }

    async fn capture(&self, features: Features) -> Result<std::result::Result<RustcCall, Reason>> {
        let Some(target) = self.package.main_target() else {
            return Ok(Err("the package has no library and no program".to_string()));
        };
        let mut cargo = RustcCall::capture(target, features, &self.target_dir);
        cargo.current_dir(&self.package.folder);
        let output = self.analyzer.output_before(cargo, self.deadline).await?;
        Ok(RustcCall::parse(&String::from_utf8_lossy(&output.stderr)))
    }

    /// Compile the package. An example or a test that does not compile with these features is
    /// left out, because cargo cannot build it either.
    async fn compile(
        &self,
        call: &RustcCall,
        kind: CrateKind,
    ) -> Result<std::result::Result<Compiled, Reason>> {
        let mut entries = self.package.entries(call, kind);
        let all = entries.len();
        loop {
            match self.compile_with(call, kind, &entries).await? {
                Ok(mut compiled) => {
                    compiled.dropped = all - entries.len();
                    return Ok(Ok(compiled));
                }
                Err(failure) if failure.entries.is_empty() => return Ok(Err(failure.reason)),
                Err(failure) => {
                    tracing::debug!("left out {:?}: {}", failure.entries, failure.reason);
                    let mut n = 0..;
                    entries.retain(|_| !n.next().is_some_and(|n| failure.entries.contains(&n)));
                }
            }
        }
    }

    async fn compile_with(
        &self,
        call: &RustcCall,
        kind: CrateKind,
        entries: &[PathBuf],
    ) -> Result<std::result::Result<Compiled, Failure>> {
        std::fs::create_dir_all(&self.target_dir)?;
        let folder = tempfile::Builder::new()
            .prefix("copy-")
            .tempdir_in(&self.target_dir)?;
        let shadow = match self.copy_package(folder.path(), kind, entries) {
            Ok(shadow) => shadow,
            Err(error) => return Ok(Err(Failure::because(format!("{error:#}")))),
        };
        let mut rustc = call.check(&shadow.root, folder.path(), kind);
        rustc.current_dir(&self.package.workspace);
        for program in self.package.programs() {
            let name = program["name"].as_str().unwrap_or_default();
            rustc.env(format!("CARGO_BIN_EXE_{name}"), name);
        }
        let output = self.analyzer.output_before(rustc, self.deadline).await?;
        let messages = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Ok(Err(self.package.failure(&messages, &shadow, entries)));
        }
        let mut cfgs = call.cfgs();
        let platform = call.platform_cfgs();
        let platform = self.analyzer.output_before(platform, self.deadline).await?;
        let platform = String::from_utf8_lossy(&platform.stdout);
        cfgs.extend(platform.lines().map(String::from));
        cfgs.extend((kind == CrateKind::Tests).then(|| "test".to_string()));
        Ok(Ok(Compiled {
            copies: copies(folder.path(), &shadow),
            dead: dead_copies(&messages, &shadow, self.analyzer),
            cfgs,
            dropped: 0,
        }))
    }

    fn copy_package(&self, folder: &Path, kind: CrateKind, entries: &[PathBuf]) -> Result<Shadow> {
        let library = self.package.library();
        let root = library.and_then(source_of);
        let library = library.zip(root.as_deref()).map(|(target, root)| Library {
            name: target["name"].as_str().unwrap_or_default(),
            root,
            public: match self.package.public_because {
                Some(_) => Public::Everything,
                None => Public::Items(&self.package.public_api),
            },
        });
        Shadow::build(
            folder,
            &self.package.folder,
            library.as_ref(),
            entries,
            kind,
        )
    }
}

struct Measured {
    sets: Vec<(Features, RustcCall, Compiled)>,
    unmeasured: Vec<String>,
}

/// A compilation with errors.
struct Failure {
    reason: Reason,
    /// The examples and tests with errors.
    entries: BTreeSet<usize>,
}

impl Failure {
    fn because(reason: Reason) -> Self {
        Self {
            reason,
            entries: BTreeSet::new(),
        }
    }
}

fn describe_error(error: &Value, shadow: &Shadow) -> Reason {
    let text = error["message"].as_str().unwrap_or_default();
    let span = &error["spans"][0];
    match span["file_name"].as_str() {
        Some(file) => {
            let file = shadow.original(Path::new(file));
            format!("{text}, {}:{}", file.display(), span["line_start"])
        }
        None => text.to_string(),
    }
}

/// File, line and name.
type Key = (PathBuf, usize, String);

/// One compilation of the package.
struct Compiled {
    /// How many copies of each file were compiled.
    copies: BTreeMap<PathBuf, usize>,
    /// The dead items, and in how many copies of the file they are dead.
    dead: BTreeMap<Key, (DeadItem, usize)>,
    cfgs: BTreeSet<String>,
    /// How many examples and tests are left out, because they do not compile.
    dropped: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Dead,
    Used,
    /// This compilation left the item out.
    Absent,
}

impl Compiled {
    fn state(&self, key: &Key, sources: &mut Sources) -> State {
        let copies = self.copies.get(&key.0).copied().unwrap_or(0);
        let dead = self.dead.get(key).map_or(0, |(_, n)| *n);
        if copies == 0 {
            State::Absent
        } else if dead >= copies {
            State::Dead
        } else if dead == 0 && self.leaves_out(key, sources) {
            State::Absent
        } else {
            State::Used
        }
    }

    fn leaves_out(&self, (file, line, _): &Key, sources: &mut Sources) -> bool {
        let source = sources
            .entry(file.clone())
            .or_insert_with(|| std::fs::read_to_string(file).unwrap_or_default());
        let inactive = inactive_lines(source, &self.cfgs);
        inactive.iter().any(|lines| lines.contains(line))
    }
}

type Sources = BTreeMap<PathBuf, String>;

/// The items that are dead in one set of features and used in none.
fn dead_in(
    sets: &[Compiled],
    tests: Option<&Compiled>,
    include_tests: bool,
) -> Vec<(PathBuf, DeadItem)> {
    let mut sources = Sources::new();
    let mut found: BTreeMap<&Key, DeadItem> = BTreeMap::new();
    for (key, (item, _)) in sets.iter().flat_map(|set| &set.dead) {
        let mut is_used = |set: &Compiled| set.state(key, &mut sources) == State::Used;
        if found.contains_key(key) || sets.iter().any(&mut is_used) {
            continue;
        }
        let mut item = item.clone();
        item.only_tests = tests.is_some_and(is_used);
        if item.only_tests {
            item.message.push_str("; only tests use it");
        }
        found.insert(key, item);
    }
    let in_tests = tests.filter(|_| include_tests);
    for (key, (item, _)) in in_tests.into_iter().flat_map(|set| &set.dead) {
        let mut is_absent = |set: &Compiled| set.state(key, &mut sources) == State::Absent;
        let is_dead =
            in_tests.is_some_and(|set| set.state(key, &mut Sources::new()) == State::Dead);
        if is_dead && sets.iter().all(&mut is_absent) {
            found.insert(key, item.clone());
        }
    }
    let items = found.into_iter();
    items.map(|(key, item)| (key.0.clone(), item)).collect()
}

/// The files that rustc read, from the list that it writes for `make`.
fn copies(folder: &Path, shadow: &Shadow) -> BTreeMap<PathBuf, usize> {
    let mut copies = BTreeMap::new();
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let lists = entries.filter(|e| e.path().extension().is_some_and(|x| x == "d"));
    for list in lists.filter_map(|e| std::fs::read_to_string(e.path()).ok()) {
        let files = list.lines().filter_map(|line| line.strip_suffix(':'));
        for file in files.map(|f| PathBuf::from(f.replace("\\ ", " "))) {
            *copies.entry(shadow.original(&file)).or_insert(0) += 1;
        }
    }
    copies
}

fn dead_copies(
    messages: &str,
    shadow: &Shadow,
    analyzer: &CargoDeadCodeAnalyzer,
) -> BTreeMap<Key, (DeadItem, usize)> {
    let mut dead: BTreeMap<Key, (DeadItem, BTreeSet<PathBuf>)> = BTreeMap::new();
    let messages = messages
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    for message in messages.filter(is_written_by_hand) {
        let items = match message["code"]["code"].as_str() {
            Some("dead_code") => dead_items_in(&message),
            Some("unreachable_code") => Vec::from_iter(analyzer.extract_unreachable_item(&message)),
            _ => Vec::new(),
        };
        for (copy, item) in items {
            let key = (shadow.original(&copy), item.line, item.name.clone());
            let (_, copies) = dead.entry(key).or_insert((item, BTreeSet::new()));
            copies.insert(copy);
        }
    }
    let dead = dead.into_iter();
    dead.map(|(key, (item, copies))| (key, (item, copies.len())))
        .collect()
}

/// Code that a macro wrote is not the user's to delete.
fn is_written_by_hand(message: &Value) -> bool {
    let mut spans = message["spans"].as_array().into_iter().flatten();
    !spans.any(|s| s["is_primary"] == true && !s["expansion"].is_null())
}

#[cfg(test)]
#[path = "whole_program_tests.rs"]
mod tests;
